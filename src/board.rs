//! Board geometry, built from a `MapDef` (see `map_def.rs`).
//!
//! `Board::from_def` deals the random parts of a map (terrain, number tokens, harbour kinds), builds the
//! hex/vertex/edge geometry and places the harbours. Anything wrong with the map comes back as a
//! `MapError`: generation never panics on a bad map and never loops forever. The two built-in maps
//! (Standard and Earth) are `MapDef`s too (see `builtin.rs`).
//!
//! Vertices and edges are derived from hex corner coordinates, so the same
//! numeric ids are used by the server rules and by the browser renderer.

use crate::map_def::*;
use crate::types::Resource;
use crate::validate;
use rand::seq::SliceRandom;
use rand::Rng;
use rustc_hash::{FxBuildHasher, FxHashMap};
use serde::Serialize;

pub use crate::terrain::Terrain;
use crate::terrain::{SpotRule, TokenPriority};

// `Hex`, `Vertex` and `Edge` are not `Serialize` on purpose: the browser is never sent them one by one. It is
// sent a board in a short form (`impl Serialize for Board`, in board_wire.rs) and works out where the hexes are
// drawn and what the corners and sides are numbered from the hexes' `q` and `r`.

#[derive(Clone)]
pub struct Hex {
    pub q: i32,
    pub r: i32,
    /// Where the hex is drawn. The rules never read this and the browser is not sent it (it works the same
    /// numbers out from `q` and `r`); the tests check the browser's against these.
    #[cfg(test)]
    pub x: f64,
    #[cfg(test)]
    pub y: f64,
    pub terrain: Terrain,
    pub number: Option<u8>,
    /// Hidden from the players' view of the board (see `HexDef::mist`). What it is is still dealt and kept here;
    /// `Game` keeps track of which of these have been turned over.
    pub mist: bool,
    pub vertices: [usize; 6],
}

impl Hex {
    /// The resource a building on corner `v` collects from this hex; `None` if `v` is not one of its corners or gets nothing.
    pub fn resource_at(&self, v: usize) -> Option<Resource> {
        self.vertices.iter().position(|&x| x == v).and_then(|c| self.terrain.resource_at(c))
    }
}

/// Fixed-capacity inline list of board indices (`u16`), avoiding per-vertex heap allocations.
/// `MAX_HEXES = 500` keeps all hex, vertex, and edge indices well within `u16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineIndices<const N: usize> {
    items: [u16; N],
    len: u8,
}

impl<const N: usize> Default for InlineIndices<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> InlineIndices<N> {
    pub const fn new() -> Self {
        Self { items: [0; N], len: 0 }
    }

    pub fn push(&mut self, value: usize) {
        let idx = self.len as usize;
        assert!(idx < N, "vertex adjacency exceeded inline capacity {N}");
        self.items[idx] = u16::try_from(value).expect("board index fits in u16");
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn at(&self, index: usize) -> usize {
        usize::from(self.items[..self.len as usize][index])
    }

    pub fn iter(&self) -> std::iter::Map<std::iter::Copied<std::slice::Iter<'_, u16>>, fn(u16) -> usize> {
        self.items[..self.len as usize].iter().copied().map(usize::from)
    }

    pub fn contains(&self, value: usize) -> bool {
        u16::try_from(value).map_or(false, |v| self.items[..self.len as usize].contains(&v))
    }

    pub fn to_vec(&self) -> Vec<usize> {
        self.iter().collect()
    }
}

impl<'a, const N: usize> IntoIterator for &'a InlineIndices<N> {
    type Item = usize;
    type IntoIter = std::iter::Map<std::iter::Copied<std::slice::Iter<'a, u16>>, fn(u16) -> usize>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<const N: usize> IntoIterator for InlineIndices<N> {
    type Item = usize;
    type IntoIter = std::iter::Map<std::iter::Take<std::array::IntoIter<u16, N>>, fn(u16) -> usize>;

    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter().take(self.len as usize).map(usize::from)
    }
}

#[derive(Clone)]
pub struct Vertex {
    #[cfg(test)]
    pub x: f64,
    #[cfg(test)]
    pub y: f64,
    pub hexes: InlineIndices<3>,
    pub neighbors: InlineIndices<3>,
    pub edges: InlineIndices<6>,
}

#[derive(Clone)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    /// A bridge site: a sea edge joining two land corners. Only a bridge can be built here (and only when the
    /// game's `bridges` rule is on). Land and coast edges have `false`. The browser is sent the bridge sites
    /// as a list of their corners and works out the land edges itself (see board_wire.rs).
    pub bridge: bool,
}

#[derive(Clone, Serialize)]
pub struct Port {
    pub a: usize,
    pub b: usize,
    /// `None` = 3:1 any resource, `Some(r)` = 2:1 for resource `r`.
    pub resource: Option<Resource>,
}

/// The board of a game. It is sent to the browser in a short form: see `impl Serialize for Board` in board_wire.rs.
#[derive(Clone)]
pub struct Board {
    /// Which map this is a board of: its id in the map registry (`"standard"`, `"earth"`, ...).
    pub map: String,
    /// The map's drawing hints, passed through for the browser (`MapDef::style`). Nothing in the rules reads them.
    pub style: MapStyle,
    pub hexes: Vec<Hex>,
    pub vertices: Vec<Vertex>,
    pub edges: Vec<Edge>,
    pub ports: Vec<Port>,
    /// The hex the robber starts on: the map's `robber_start`, else a random hex of a terrain the robber may start on
    /// (`TerrainSpec::robber_start_eligible`: the desert). (Named for the desert, and so on the wire, for what it was.)
    pub desert: usize,
}

impl Edge {
    pub fn other(&self, v: usize) -> usize {
        if self.a == v {
            self.b
        } else {
            self.a
        }
    }
}

fn key(x: f64, y: f64) -> (i64, i64) {
    ((x * 100.0).round() as i64, (y * 100.0).round() as i64)
}

#[cfg(test)]
pub(crate) fn hex_distance(a: (i32, i32), b: (i32, i32)) -> i32 {
    let dq = a.0 - b.0;
    let dr = a.1 - b.1;
    (dq.abs() + dr.abs() + (dq + dr).abs()) / 2
}

// ----------------------------------------------------------------------
// Dealing the random parts of a map
// ----------------------------------------------------------------------

/// The dealt terrain and number token of every hex, in the order of the map's `hexes`.
struct Layout {
    terrains: Vec<Terrain>,
    numbers: Vec<Option<u8>>,
}

pub(crate) fn is_hot(n: Option<u8>) -> bool {
    matches!(n, Some(6) | Some(8))
}

/// Two tokens may not sit on touching hexes if they are the same number, or if both are a 6 or 8.
pub(crate) fn tokens_clash(a: u8, b: u8) -> bool {
    a == b || (is_hot(Some(a)) && is_hot(Some(b)))
}

/// Number tokens are 2-12 and never 7 (a 7 is the robber, not a harvest).
pub(crate) fn valid_token(n: u8) -> bool {
    (2..=12).contains(&n) && n != 7
}

/// Total of a pool, summed so that huge counts in a hostile file cannot overflow. Always check this
/// against the number of hexes *before* expanding a pool into a list.
pub(crate) fn pool_total<K>(pool: &std::collections::BTreeMap<K, u32>) -> u64 {
    pool.values().map(|&c| c as u64).sum()
}

/// Fresh deals `deal_tokens` tries before giving up.
///
/// The limits are measured, not guessed. Standard and Earth are dealt on the first try with under one
/// swap per token (at most 22 in 1000 runs), and a deliberately hard pool (4 different numbers across
/// 250 touching hexes) needed at most about 12 swaps per token. A map that blows through
/// `DEAL_RESTARTS * DEAL_SWAPS_PER_TOKEN` swaps per token almost certainly can't be dealt at all, and the
/// server is stuck waiting while it tries, so failing fast matters more than trying harder: at these
/// limits a hopeless 500-hex map is refused in about a hundredth of a second (release build).
const DEAL_RESTARTS: usize = 3;
/// Swaps tried per token on each deal before starting that deal over.
const DEAL_SWAPS_PER_TOKEN: usize = 25;

/// Add `i` to a set of positions kept as bits.
fn set_bit(set: &mut [u64], i: usize) {
    set[i / 64] |= 1 << (i % 64);
}

/// Take `i` out of a set of positions kept as bits.
fn clear_bit(set: &mut [u64], i: usize) {
    set[i / 64] &= !(1 << (i % 64));
}

/// The `n`th smallest position in a set (counting from 0). The set must hold more than `n`.
fn nth_bit(set: &[u64], mut n: usize) -> usize {
    for (w, &word) in set.iter().enumerate() {
        let ones = word.count_ones() as usize;
        if n < ones {
            let mut left = word;
            for _ in 0..n {
                left &= left - 1; // drops the lowest set bit
            }
            return w * 64 + left.trailing_zeros() as usize;
        }
        n -= ones;
    }
    unreachable!("the set holds more than n positions")
}

/// The most counts of clashing neighbours a hex can have, plus one: 0 to 6.
const NEAR_LEVELS: usize = 7;

/// The swap partners of `deal_tokens`, sorted into buckets so the best ones are found without looking at
/// every hex. For each number `a` that might be moved away, a position `j` sits in one bucket, chosen by the
/// token it holds (`b`) and by how many of its neighbours clash with an `a` (`near[j * nv + a]`). Everything
/// in a bucket therefore scores the same as a partner (but for the hexes that touch the one being moved).
/// Each bucket is a set of bits, so it is changed in O(1) and read in ascending order.
struct Buckets {
    nv: usize,
    /// `u64`s per bucket.
    words: usize,
    bits: Vec<u64>,
    len: Vec<u16>,
}

impl Buckets {
    fn new(nv: usize, m: usize) -> Buckets {
        let (words, buckets) = (m.div_ceil(64), nv * nv * NEAR_LEVELS);
        Buckets { nv, words, bits: vec![0; buckets * words], len: vec![0; buckets] }
    }

    fn clear(&mut self) {
        self.bits.fill(0);
        self.len.fill(0);
    }

    fn index(&self, a: usize, b: usize, near: u8) -> usize {
        (a * self.nv + b) * NEAR_LEVELS + usize::from(near)
    }

    fn insert(&mut self, a: usize, b: usize, near: u8, j: usize) {
        let i = self.index(a, b, near);
        set_bit(&mut self.bits[i * self.words..][..self.words], j);
        self.len[i] += 1;
    }

    fn remove(&mut self, a: usize, b: usize, near: u8, j: usize) {
        let i = self.index(a, b, near);
        clear_bit(&mut self.bits[i * self.words..][..self.words], j);
        self.len[i] -= 1;
    }

    fn len(&self, a: usize, b: usize, near: u8) -> usize {
        usize::from(self.len[self.index(a, b, near)])
    }

    fn bits(&self, a: usize, b: usize, near: u8) -> &[u64] {
        &self.bits[self.index(a, b, near) * self.words..][..self.words]
    }
}

/// Deal `tokens` out at random, one to each of `cells` (indices into `adj`), so that no two touching
/// hexes clash (see `tokens_clash`) - counting the `fixed` tokens written into the map as well. (Fixed
/// tokens that clash with each other are the map's own fault; `validate::check_content` reports those.)
/// Returns a token per hex: the fixed ones, the dealt ones, and `None` for everything else.
/// With `spread` off the deal is simply shuffled. `adj` is the map's `hex_adjacency`.
///
/// Starts from a random deal and swaps tokens around the clashing hexes until none are left
/// (random reshuffling alone would almost never succeed on a board as big as Earth), starting
/// again from a fresh deal if a run gets stuck. It gives up after `DEAL_RESTARTS` deals: a map whose
/// pool can't be spread out is an error, not an endless loop.
///
/// The clashes are counted once per deal and then kept up to date as tokens move, not counted again for
/// every question. For each waiting hex and each number `x` that is in play, `near` holds how many of the
/// hex's neighbours (the dealt ones and the fixed ones) hold a number that clashes with an `x`. Whether a
/// hex clashes is then one lookup, and a swap that is made touches only the counts of the neighbours of the
/// two hexes. The set of clashing hexes and the `Buckets` of swap partners are kept up to date the same way,
/// so choosing a swap doesn't look at every hex either. The deals are exactly the ones that counting from
/// scratch would make.
fn deal_tokens<R: Rng>(
    rng: &mut R,
    adj: &[HexNeighbors],
    fixed: &[Option<u8>],
    cells: &[usize],
    tokens: &[u8],
    spread: bool,
) -> Result<Vec<Option<u8>>, MapError> {
    debug_assert_eq!(cells.len(), tokens.len());
    let m = cells.len();
    let mut numbers: Vec<Option<u8>> = fixed.to_vec();
    let mut place = |dealt: &[u8]| {
        for (&cell, &token) in cells.iter().zip(dealt) {
            numbers[cell] = Some(token);
        }
    };
    let mut dealt = tokens.to_vec();

    if !spread || m == 0 {
        dealt.shuffle(rng);
        place(&dealt);
        return Ok(numbers);
    }

    // The numbers in play (dealt or fixed), each given a small index `slot[number]`, and which pairs clash.
    let mut values: Vec<u8> = tokens.iter().copied().chain(fixed.iter().flatten().copied()).collect();
    values.sort_unstable();
    values.dedup();
    let nv = values.len();
    let mut slot = [0usize; 256];
    for (i, &v) in values.iter().enumerate() {
        slot[v as usize] = i;
    }
    let clash: Vec<u8> = (0..nv * nv).map(|i| tokens_clash(values[i / nv], values[i % nv]) as u8).collect();

    // touching[k]: which of `cells` (by position) touch cells[k]. pinned[k * nv + x]: how many of the fixed
    // tokens round cells[k] clash with an `x` (they never move).
    const NOT_WAITING: usize = usize::MAX;
    let mut position = vec![NOT_WAITING; fixed.len()];
    for (k, &cell) in cells.iter().enumerate() {
        position[cell] = k;
    }
    let mut touching: Vec<Vec<usize>> = Vec::with_capacity(m);
    let mut pinned = vec![0u8; m * nv];
    for (k, &cell) in cells.iter().enumerate() {
        let mut beside = Vec::with_capacity(6);
        for g in adj[cell].iter() {
            if let Some(f) = fixed[g] {
                for x in 0..nv {
                    pinned[k * nv + x] += clash[x * nv + slot[f as usize]];
                }
            }
            if position[g] != NOT_WAITING {
                beside.push(position[g]);
            }
        }
        touching.push(beside);
    }

    let mut near = vec![0u8; m * nv];
    let words = m.div_ceil(64);
    let mut bad = vec![0u64; words]; // the positions whose token clashes with a neighbour's
    let mut best = vec![0u64; words]; // scratch: the best partners for the hex being moved
    let mut buckets = Buckets::new(nv, m);

    for _ in 0..DEAL_RESTARTS {
        dealt.shuffle(rng);
        near.copy_from_slice(&pinned);
        for (k, beside) in touching.iter().enumerate() {
            for &j in beside {
                for x in 0..nv {
                    near[k * nv + x] += clash[x * nv + slot[dealt[j] as usize]];
                }
            }
        }
        bad.fill(0);
        buckets.clear();
        let mut bad_count = 0;
        for k in 0..m {
            let b = slot[dealt[k] as usize];
            if near[k * nv + b] > 0 {
                set_bit(&mut bad, k);
                bad_count += 1;
            }
            for a in 0..nv {
                buckets.insert(a, b, near[k * nv + a], k);
            }
        }
        for _ in 0..DEAL_SWAPS_PER_TOKEN * m {
            if bad_count == 0 {
                place(&dealt);
                return Ok(numbers);
            }
            let k = nth_bit(&bad, rng.gen_range(0..bad_count));
            let a = slot[dealt[k] as usize];
            // Swap with the hex that leaves the fewest clashes, or now and then a random one to
            // shake loose from a dead end. The score of a partner `j` holding `b` is the clashes at k and at j
            // after the swap: k would hold j's number and j k's.
            //
            // The hexes that touch k score differently (below), so they are taken out of the buckets while
            // the rest are read from them.
            for &q in &touching[k] {
                buckets.remove(a, slot[dealt[q] as usize], near[q * nv + a], q);
            }
            // The score of a partner that touches k. Each of the two counts took the other's old number for a
            // neighbour (and an equal number always clashes: 1 each); after the swap it is the other number.
            let beside_score = |j: usize, b: usize| near[k * nv + b] as usize + near[j * nv + a] as usize + 2 * clash[a * nv + b] as usize - 2;
            let mut best_score = usize::MAX;
            // Holders of `a` are left out: swapping equal tokens changes nothing (and k is one of them).
            for b in (0..nv).filter(|&b| b != a) {
                if let Some(level) = (0..NEAR_LEVELS as u8).find(|&level| buckets.len(a, b, level) > 0) {
                    best_score = best_score.min(near[k * nv + b] as usize + usize::from(level));
                }
            }
            for &q in &touching[k] {
                let b = slot[dealt[q] as usize];
                if b != a {
                    best_score = best_score.min(beside_score(q, b));
                }
            }
            // The level a bucket of `b` must be at to give `best_score`, if there is one.
            let level_for = |b: usize| {
                best_score.checked_sub(near[k * nv + b] as usize).filter(|&level| b != a && level < NEAR_LEVELS).map(|level| level as u8)
            };
            let mut best_count: usize = (0..nv).filter_map(|b| level_for(b).map(|level| buckets.len(a, b, level))).sum();
            best_count += touching[k]
                .iter()
                .filter(|&&q| {
                    let b = slot[dealt[q] as usize];
                    b != a && beside_score(q, b) == best_score
                })
                .count();
            // `None`: take one of the best. They are only gathered if so.
            let random = if best_count == 0 || rng.gen_range(0..10) != 0 { None } else { Some(rng.gen_range(0..m)) };
            let j = match random {
                Some(j) => Some(j),
                None if best_count == 0 => None,
                None => {
                    best.fill(0);
                    for b in 0..nv {
                        if let Some(level) = level_for(b) {
                            for (word, &more) in best.iter_mut().zip(buckets.bits(a, b, level)) {
                                *word |= more;
                            }
                        }
                    }
                    for &q in &touching[k] {
                        let b = slot[dealt[q] as usize];
                        if b != a && beside_score(q, b) == best_score {
                            set_bit(&mut best, q);
                        }
                    }
                    Some(nth_bit(&best, rng.gen_range(0..best_count)))
                }
            };
            for &q in &touching[k] {
                buckets.insert(a, slot[dealt[q] as usize], near[q * nv + a], q);
            }
            let Some(j) = j else {
                break; // every token is the same number: nothing to swap
            };
            let b = slot[dealt[j] as usize];
            if j == k || a == b {
                continue;
            }
            // k now holds b where it held a, so each of its neighbours has one more clash with every
            // number that clashes with b and one fewer with every number that clashes with a; j the other way round.
            for (moved, old, new) in [(k, a, b), (j, b, a)] {
                for &q in &touching[moved] {
                    let held = slot[dealt[q] as usize];
                    for x in 0..nv {
                        let before = near[q * nv + x];
                        let after = before + clash[x * nv + new] - clash[x * nv + old];
                        if after == before {
                            continue;
                        }
                        near[q * nv + x] = after;
                        buckets.remove(x, held, before, q);
                        buckets.insert(x, held, after, q);
                    }
                }
            }
            dealt.swap(k, j);
            // k and j hold other tokens now, so they move bucket for every number.
            for (moved, old, new) in [(k, a, b), (j, b, a)] {
                for x in 0..nv {
                    buckets.remove(x, old, near[moved * nv + x], moved);
                    buckets.insert(x, new, near[moved * nv + x], moved);
                }
            }
            // Only k, j and their neighbours can have started or stopped clashing.
            for &q in touching[k].iter().chain(&touching[j]).chain([&k, &j]) {
                let clashing = near[q * nv + slot[dealt[q] as usize]] > 0;
                let was = bad[q / 64] & (1 << (q % 64)) != 0;
                if clashing && !was {
                    set_bit(&mut bad, q);
                    bad_count += 1;
                } else if !clashing && was {
                    clear_bit(&mut bad, q);
                    bad_count -= 1;
                }
            }
        }
    }
    Err(MapError::TokenPlacementFailed { attempts: DEAL_RESTARTS })
}

/// Where a hex of `terrain` from the terrain pool may go: a hex whose terrain is random and, for a terrain that has no
/// number, that has no number written on it (and, if the terrain's `spot_rule` is `AvoidFixedSame` and the map asks, that
/// doesn't touch a hex of that terrain written into the map). `adj` is the map's `hex_adjacency`.
pub(crate) fn pool_spots(def: &MapDef, adj: &[HexNeighbors], terrain: Terrain) -> Vec<usize> {
    let spec = terrain.spec();
    let avoid = spec.spot_rule == SpotRule::AvoidFixedSame && def.constraints.deserts_avoid_fixed_deserts;
    (0..def.hexes.len())
        .filter(|&i| def.hexes[i].terrain.is_random() && (spec.has_number || !matches!(def.hexes[i].number, Slot::Fixed(_))))
        // (A hex with a random terrain is never itself one of the written ones, so only its neighbours matter.)
        .filter(|&i| !avoid || adj[i].iter().all(|g| def.hexes[g].terrain != Slot::Fixed(terrain)))
        .collect()
}

/// The terrains that carry no number, in the order they are dealt (the order of `Terrain`).
pub(crate) fn unnumbered_terrains() -> impl Iterator<Item = Terrain> {
    Terrain::ALL.into_iter().filter(|t| !t.has_number())
}

/// How many hexes of `terrain` the map's terrain pool deals.
pub(crate) fn pooled(def: &MapDef, terrain: Terrain) -> usize {
    def.terrain_pool.get(&terrain).copied().unwrap_or(0) as usize
}

/// How many of the 36 throws of two dice make `total`: 6 for a 7 down to 1 for a 2 or a 12, and 0 for anything that
/// can't be thrown. (A number token's pips are this, bar the 7, which carries no token.)
/// `diceWays` in `web/src/types.ts` has the same sum for the page.
pub(crate) fn dice_ways(total: u8) -> i32 {
    match total {
        2..=12 => 6 - (7 - i32::from(total)).abs(),
        _ => 0,
    }
}

/// Number tokens grouped by probability tier in best-first order: 6 and 8 (5 pips), 5 and 9 (4 pips),
/// 4 and 10 (3 pips), 3 and 11 (2 pips), and 2 and 12 (1 pip). Gold and volcano hexes draw from these
/// tiers in order, starting and alternating within each tier (6, 8, 6, 8, ..., then 5, 9, 5, 9, ...).
const TOKEN_TIERS: [[u8; 2]; 5] = [[6, 8], [5, 9], [4, 10], [3, 11], [2, 12]];

/// Shuffles tried when placing priority hexes (volcanoes and gold) from the terrain pool.
const PRIORITY_TRIES: usize = 50;

/// Whether a hex touching `h` holds a number in `numbers` that clashes with `token`. `adj` is the map's
/// `hex_adjacency`, so this looks at the (at most six) neighbours and not at every hex on the board.
fn touches_clashing(adj: &[HexNeighbors], numbers: &[Option<u8>], h: usize, token: u8) -> bool {
    adj[h].iter().any(|g| numbers[g].map_or(false, |nb| tokens_clash(token, nb)))
}

/// Whether a hex touching `h` holds a 6 or 8 in `numbers` (`adj` as for `touches_clashing`).
fn touches_hot(adj: &[HexNeighbors], numbers: &[Option<u8>], h: usize) -> bool {
    adj[h].iter().any(|g| is_hot(numbers[g]))
}

/// Take the best available token out of `left` for a priority hex (`hex`: gold or volcano).
/// Walks `TOKEN_TIERS` from best to worst, starting and alternating within each tier via `next_in_tier`,
/// and skips any token that clashes with a neighbour already placed in `fixed` when `spread` is on.
/// Returns `None` only if every remaining token in `left` clashes with a neighbour.
fn take_best_token(
    left: &mut std::collections::BTreeMap<u8, u32>,
    next_in_tier: &mut [usize; 5],
    adj: &[HexNeighbors],
    fixed: &[Option<u8>],
    hex: usize,
    spread: bool,
) -> Option<u8> {
    for (tier_idx, &pair) in TOKEN_TIERS.iter().enumerate() {
        let start = next_in_tier[tier_idx];
        for step in 0..2 {
            let pos = (start + step) % 2;
            let token = pair[pos];
            if left.get(&token).copied().unwrap_or(0) == 0 {
                continue;
            }
            if spread && touches_clashing(adj, fixed, hex, token) {
                continue;
            }
            if let Some(c) = left.get_mut(&token) {
                *c -= 1;
                if *c == 0 {
                    left.remove(&token);
                }
            }
            next_in_tier[tier_idx] = 1 - pos;
            return Some(token);
        }
    }
    None
}

/// Choose `wanted` hexes of unassigned terrain for priority hexes (volcanoes and gold) from `terrain_pool`.
/// Prefers spots that can take a 6 or 8 without clashing (unnumbered spots not touching a 6/8 when `spread`
/// is on, or spots that already have a fixed 6/8), and fills any remaining slots from the other unassigned
/// hexes so adjacent priority hexes are still allowed (they will fall back to 5/9, etc.).
fn pick_priority_spots<R: Rng>(
    rng: &mut R,
    adj: &[HexNeighbors],
    fixed: &[Option<u8>],
    terrains: &[Option<Terrain>],
    wanted: usize,
    spread: bool,
) -> Vec<usize> {
    if wanted == 0 {
        return vec![];
    }
    let candidates: Vec<usize> = (0..adj.len()).filter(|&i| terrains[i].is_none()).collect();
    let mut best_chosen: Vec<usize> = vec![];
    let mut best_hot_count = 0usize;

    // Try a few random greedy passes to maximize how many priority hexes can hold non-touching 6/8s.
    let tries = if spread { PRIORITY_TRIES } else { 1 };
    // Reused from one pass to the next.
    let mut order = Vec::with_capacity(candidates.len());
    let mut numbers = Vec::with_capacity(fixed.len());
    let mut chosen = Vec::with_capacity(wanted);
    for _ in 0..tries {
        order.clone_from(&candidates);
        order.shuffle(rng);
        numbers.clear();
        numbers.extend_from_slice(fixed);
        chosen.clear();
        for &i in &order {
            if chosen.len() == wanted {
                break;
            }
            let can_hold_hot = match fixed[i] {
                Some(v) => is_hot(Some(v)),
                None => !spread || !touches_hot(adj, &numbers, i),
            };
            if can_hold_hot {
                if fixed[i].is_none() {
                    numbers[i] = Some(TOKEN_TIERS[0][0]); // reserves a 6/8 slot
                }
                chosen.push(i);
            }
        }
        let hot_count = chosen.len();
        if hot_count == wanted {
            return chosen;
        }
        if hot_count >= best_hot_count {
            best_hot_count = hot_count;
            std::mem::swap(&mut best_chosen, &mut chosen);
        }
    }

    // Fill any remaining priority spots from the other unassigned hexes (they will fall back to 5/9, etc.).
    let mut taken = vec![false; adj.len()];
    for &i in &best_chosen {
        taken[i] = true;
    }
    let mut rest: Vec<usize> = candidates.into_iter().filter(|&i| !taken[i]).collect();
    rest.shuffle(rng);
    for i in rest {
        if best_chosen.len() == wanted {
            break;
        }
        best_chosen.push(i);
    }
    best_chosen
}

/// Deal terrain and number tokens to every hex of a map that has passed `validate::check_content`.
///
/// Terrains with `TokenPriority::BestAvailable` (volcanoes and gold fields) are "priority hexes": any of them
/// that has no number written in the map receives the
/// best available number token before the rest of the board is dealt, starting and alternating with
/// 6 and 8, then 5 and 9, 4 and 10, 3 and 11, and 2 and 12. With `spread_tokens` on, if taking a
/// token would clash with a neighbour, the next best non-clashing token is chosen instead. Priority
/// hexes that already have a number written in the map keep their written number.
///
/// What can still go wrong is the luck of the deal (`TokenPlacementFailed`). The pool-size checks are
/// repeated here as a guard anyway, because a pool is expanded into a list and a huge count in a hostile
/// file would be a huge list.
fn deal_layout<R: Rng>(def: &MapDef, adj: &[HexNeighbors], rng: &mut R) -> Result<Layout, MapError> {
    let n = def.hexes.len();

    // --- terrain -----------------------------------------------------------
    let mut terrains: Vec<Option<Terrain>> = def
        .hexes
        .iter()
        .map(|h| match h.terrain {
            Slot::Fixed(t) => Some(t),
            Slot::Random => None,
        })
        .collect();
    let random_hexes: Vec<usize> = (0..n).filter(|&i| terrains[i].is_none()).collect();
    let pool = pool_total(&def.terrain_pool);
    if pool != random_hexes.len() as u64 {
        return Err(MapError::TerrainPoolMismatch { random_hexes: random_hexes.len(), pool });
    }
    // From here on the pool holds exactly `random_hexes.len()` (at most MAX_HEXES) terrains.

    // The terrains that carry no number (the desert) from the pool go first, only where a number isn't written in
    // and (if asked) where their `spot_rule` allows.
    for terrain in unnumbered_terrains() {
        let wanted = pooled(def, terrain);
        let mut spots: Vec<usize> = pool_spots(def, adj, terrain).into_iter().filter(|&i| terrains[i].is_none()).collect();
        if spots.len() < wanted {
            return Err(MapError::NotEnoughSpots { terrain, wanted, available: spots.len() });
        }
        spots.shuffle(rng);
        for &i in spots.iter().take(wanted) {
            terrains[i] = Some(terrain);
        }
    }

    // --- number tokens -------------------------------------------------------
    let mut fixed: Vec<Option<u8>> = vec![None; n];
    for (i, h) in def.hexes.iter().enumerate() {
        if let Slot::Fixed(v) = h.number {
            fixed[i] = Some(v);
        }
    }
    // Hexes still waiting for a token. A hex whose terrain is still open is not one that carries no number (those
    // are all placed by now), so it needs one.
    let waiting = |fixed: &[Option<u8>], terrains: &[Option<Terrain>]| -> Vec<usize> {
        (0..n).filter(|&i| terrains[i].map_or(true, Terrain::has_number) && fixed[i].is_none()).collect()
    };
    let pool = pool_total(&def.token_pool);
    let needed = waiting(&fixed, &terrains).len();
    if pool != needed as u64 {
        return Err(MapError::TokenPoolMismatch { needed, pool });
    }
    let spread = def.constraints.spread_tokens;

    // --- priority terrains (volcanoes and gold) from the terrain pool --------
    let mut priority_bag: Vec<Terrain> = Terrain::ALL
        .into_iter()
        .filter(|t| t.spec().token_priority == TokenPriority::BestAvailable)
        .flat_map(|t| std::iter::repeat(t).take(pooled(def, t)))
        .collect();
    priority_bag.shuffle(rng);
    let priority_spots = pick_priority_spots(rng, adj, &fixed, &terrains, priority_bag.len(), spread);
    for (spot, terrain) in priority_spots.into_iter().zip(priority_bag) {
        terrains[spot] = Some(terrain);
    }

    // --- the rest of the terrain ---------------------------------------------
    let mut bag: Vec<Terrain> = def
        .terrain_pool
        .iter()
        .filter(|(&t, _)| t.has_number() && t.spec().token_priority != TokenPriority::BestAvailable)
        .flat_map(|(&t, &count)| std::iter::repeat(t).take(count as usize))
        .collect();
    bag.shuffle(rng);
    let mut bag = bag.into_iter();
    for &i in &random_hexes {
        if terrains[i].is_none() {
            terrains[i] = Some(bag.next().ok_or(MapError::Internal("terrain bag ran out"))?);
        }
    }
    let terrains: Vec<Terrain> = terrains
        .into_iter()
        .map(|t| t.ok_or(MapError::Internal("a hex was left without terrain")))
        .collect::<Result<_, _>>()?;

    // --- priority tokens (volcanoes and gold) then the rest ------------------
    let mut priority_cells: Vec<usize> =
        (0..n).filter(|&i| terrains[i].spec().token_priority == TokenPriority::BestAvailable && fixed[i].is_none()).collect();
    let attempts = if priority_cells.is_empty() { 1 } else { DEAL_RESTARTS };
    let mut last_err = MapError::TokenPlacementFailed { attempts: DEAL_RESTARTS };

    for _ in 0..attempts {
        let mut attempt_fixed = fixed.clone();
        let mut left = def.token_pool.clone();
        let mut next_in_tier = [0usize; 5];
        priority_cells.shuffle(rng);
        for &i in &priority_cells {
            if let Some(tok) = take_best_token(&mut left, &mut next_in_tier, adj, &attempt_fixed, i, spread) {
                attempt_fixed[i] = Some(tok);
            }
        }
        let cells: Vec<usize> = (0..n).filter(|&i| terrains[i].has_number() && attempt_fixed[i].is_none()).collect();
        let tokens: Vec<u8> = left.iter().flat_map(|(&v, &count)| std::iter::repeat(v).take(count as usize)).collect();
        if tokens.len() != cells.len() {
            return Err(MapError::Internal("the token pool and the hexes waiting for one disagree"));
        }
        match deal_tokens(rng, adj, &attempt_fixed, &cells, &tokens, spread) {
            Ok(numbers) => return Ok(Layout { terrains, numbers }),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// Deal a map's terrain and tokens once and throw the result away. This is the part of building a board
/// that depends on luck, so `validate` runs it a few times to see whether the map can be dealt reliably.
/// Only for a map that has passed `validate::check_content`.
pub(crate) fn dry_deal<R: Rng>(def: &MapDef, rng: &mut R) -> Result<(), MapError> {
    let coords: Vec<(i32, i32)> = def.hexes.iter().map(|h| (h.q, h.r)).collect();
    deal_layout(def, &hex_adjacency(&coords, &positions(&coords)), rng).map(|_| ())
}

// ----------------------------------------------------------------------
// Geometry
// ----------------------------------------------------------------------

/// The six hexes that touch a hex, as axial steps, in the same order as the hex's sides: step `i` leads
/// across side `i` (0 east, 1 south-east, 2 south-west, 3 west, 4 north-west, 5 north-east).
pub(crate) const NEIGHBOR_STEPS: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// The hexes that touch one hex (at most six), as indices into the map's `coords`, in ascending order.
pub(crate) type HexNeighbors = InlineIndices<6>;

/// Where each hex is -> its index in `coords`.
fn positions(coords: &[(i32, i32)]) -> FxHashMap<(i32, i32), usize> {
    let mut at = FxHashMap::with_capacity_and_hasher(coords.len(), FxBuildHasher);
    at.extend(coords.iter().enumerate().map(|(i, &c)| (c, i)));
    at
}

/// For each hex, the hexes that touch it, worked out once from `at` (where each hex is -> its index): six
/// lookups per hex, so the whole board costs O(n). Asking `hex_distance` of a hex against every other one
/// (what the dealing and the content checks used to do, for every hex they looked at) costs O(n) for each
/// hex and O(n^2) for the board. Ascending order keeps what is reported, and the order it is reported in,
/// the same as a scan over all the hexes would give.
pub(crate) fn hex_adjacency(coords: &[(i32, i32)], at: &FxHashMap<(i32, i32), usize>) -> Vec<HexNeighbors> {
    coords
        .iter()
        .map(|&(q, r)| {
            let mut found = [0usize; 6];
            let mut len = 0;
            for (dq, dr) in NEIGHBOR_STEPS {
                if let Some(&o) = at.get(&(q + dq, r + dr)) {
                    found[len] = o;
                    len += 1;
                }
            }
            found[..len].sort_unstable();
            let mut touching = HexNeighbors::new();
            for &o in &found[..len] {
                touching.push(o);
            }
            touching
        })
        .collect()
}

/// The corners (vertices) and sides (edges) of a set of hexes, numbered in order of first appearance.
/// It depends only on where the hexes are, not on their terrain or tokens, so `validate` can build it
/// without dealing anything.
pub(crate) struct Geometry {
    pub coords: Vec<(i32, i32)>,
    /// Index into `coords` of the hex at each position.
    pub at: FxHashMap<(i32, i32), usize>,
    /// The hexes that touch each hex, worked out once from `at` (see `hex_adjacency`).
    pub hex_neighbors: Vec<HexNeighbors>,
    /// Where each hex's centre is (only kept for tests).
    #[cfg(test)]
    pub centres: Vec<(f64, f64)>,
    /// Each hex's six corners, clockwise from the upper right.
    pub hex_vertices: Vec<[usize; 6]>,
    pub vertices: Vec<Vertex>,
    /// Corner drawing coordinates, used only by `add_bridge_sites` and dropped after board generation.
    pub vertex_coords: Vec<(f64, f64)>,
    pub edges: Vec<Edge>,
    pub edge_ids: FxHashMap<(usize, usize), usize>,
    /// How many hexes border each edge: 1 = coast, 2 = inland.
    pub edge_hex_count: Vec<u8>,
}

impl Geometry {
    /// `coords` must be distinct and within `MAX_COORD` (see `validate::check_hexes`).
    pub fn build(coords: Vec<(i32, i32)>) -> Geometry {
        let at = positions(&coords);
        let hex_neighbors = hex_adjacency(&coords, &at);
        let sqrt3 = 3f64.sqrt();
        // Six corners and six sides a hex at the very most (hexes that share none), so the maps never grow.
        let most = 6 * coords.len();
        let mut vertex_ids: FxHashMap<(i64, i64), usize> = FxHashMap::with_capacity_and_hasher(most, FxBuildHasher);
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut vertex_coords: Vec<(f64, f64)> = Vec::new();
        let mut edge_ids: FxHashMap<(usize, usize), usize> = FxHashMap::with_capacity_and_hasher(most, FxBuildHasher);
        let mut edges: Vec<Edge> = Vec::new();
        let mut edge_hex_count: Vec<u8> = Vec::new();
        #[cfg(test)]
        let mut centres: Vec<(f64, f64)> = Vec::new();
        let mut hex_vertices: Vec<[usize; 6]> = Vec::new();

        // Where the six corners are from a hex's centre: the same for every hex.
        let corner_offsets: [(f64, f64); 6] = std::array::from_fn(|i| {
            let ang = (60.0 * i as f64 - 30.0).to_radians();
            (ang.cos(), ang.sin())
        });

        for (hi, &(q, r)) in coords.iter().enumerate() {
            let cx = sqrt3 * (q as f64 + r as f64 / 2.0);
            let cy = 1.5 * r as f64;
            let mut corner_ids = [0usize; 6];
            for (i, slot) in corner_ids.iter_mut().enumerate() {
                let (x, y) = (cx + corner_offsets[i].0, cy + corner_offsets[i].1);
                let id = *vertex_ids.entry(key(x, y)).or_insert_with(|| {
                    vertex_coords.push((x, y));
                    vertices.push(Vertex {
                        #[cfg(test)]
                        x,
                        #[cfg(test)]
                        y,
                        hexes: InlineIndices::new(),
                        neighbors: InlineIndices::new(),
                        edges: InlineIndices::new(),
                    });
                    vertices.len() - 1
                });
                vertices[id].hexes.push(hi);
                *slot = id;
            }
            for i in 0..6 {
                let (a, b) = (corner_ids[i], corner_ids[(i + 1) % 6]);
                let k = (a.min(b), a.max(b));
                let eid = *edge_ids.entry(k).or_insert_with(|| {
                    edges.push(Edge { a: k.0, b: k.1, bridge: false });
                    edge_hex_count.push(0);
                    edges.len() - 1
                });
                edge_hex_count[eid] += 1;
            }
            #[cfg(test)]
            centres.push((cx, cy));
            hex_vertices.push(corner_ids);
        }
        for (ei, e) in edges.iter().enumerate() {
            vertices[e.a].edges.push(ei);
            vertices[e.b].edges.push(ei);
            vertices[e.a].neighbors.push(e.b);
            vertices[e.b].neighbors.push(e.a);
        }
        Geometry {
            coords,
            at,
            hex_neighbors,
            #[cfg(test)]
            centres,
            hex_vertices,
            vertices,
            vertex_coords,
            edges,
            edge_ids,
            edge_hex_count,
        }
    }
}

// ----------------------------------------------------------------------
// Harbours
// ----------------------------------------------------------------------

/// The closed loops of coast edges (edges with land on one side only), each as edge ids in order round
/// the loop. One loop per island, plus one per lake. Every coast vertex has exactly two coast edges,
/// so walking from an edge always comes back to where it started.
pub(crate) fn coast_rings(geo: &Geometry) -> Vec<Vec<usize>> {
    let mut seen = vec![false; geo.edges.len()];
    let mut rings = vec![];
    for start in 0..geo.edges.len() {
        if geo.edge_hex_count[start] != 1 || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut ring = vec![start];
        let mut at = geo.edges[start].b;
        while let Some(next) = geo.vertices[at].edges.iter().find(|&e| geo.edge_hex_count[e] == 1 && !seen[e]) {
            seen[next] = true;
            ring.push(next);
            at = geo.edges[next].other(at);
        }
        rings.push(ring);
    }
    rings
}

/// The coast edge a harbour spot names, or why it doesn't name one.
pub(crate) fn port_edge(geo: &Geometry, spot: &PortSpot) -> Result<usize, MapError> {
    let PortSpot { q, r, side, .. } = *spot;
    if side >= 6 {
        return Err(MapError::PortSideInvalid { q, r, side });
    }
    let &hi = geo.at.get(&(q, r)).ok_or(MapError::PortHexMissing { q, r })?;
    let corners = &geo.hex_vertices[hi];
    let (a, b) = (corners[side], corners[(side + 1) % 6]);
    let eid = *geo.edge_ids.get(&(a.min(b), a.max(b))).ok_or(MapError::Internal("a hex edge is missing"))?;
    if geo.edge_hex_count[eid] != 1 {
        return Err(MapError::PortNotOnCoast { q, r, side });
    }
    Ok(eid)
}

/// Give each requested harbour its kind: fixed ones as written, `"?"` ones from the pool.
/// Returns `Port::resource` values (`None` = 3:1 any).
fn assign_port_kinds<R: Rng>(
    requested: &[Slot<PortKind>],
    pool: &std::collections::BTreeMap<PortKind, u32>,
    rng: &mut R,
) -> Result<Vec<Option<Resource>>, MapError> {
    let random_spots = requested.iter().filter(|s| s.is_random()).count();
    let total = pool_total(pool);
    if total != random_spots as u64 {
        return Err(MapError::PortPoolMismatch { random_spots, pool: total });
    }
    let mut bag: Vec<PortKind> = pool.iter().flat_map(|(&k, &c)| std::iter::repeat(k).take(c as usize)).collect();
    bag.shuffle(rng);
    requested
        .iter()
        .map(|slot| match slot {
            Slot::Fixed(kind) => Ok(kind.resource()),
            Slot::Random => bag.pop().map(PortKind::resource).ok_or(MapError::Internal("harbour pool ran out")),
        })
        .collect()
}

/// Put the harbours on the coast. The map has already passed `validate::check_content`, so the guards
/// here (`ok_or` and so on) are safety nets rather than the checks themselves.
fn place_ports<R: Rng>(def: &MapDef, geo: &Geometry, rng: &mut R) -> Result<Vec<Port>, MapError> {
    let (sites, kinds) = match &def.ports {
        PortsDef::Fixed { spots, pool } => {
            let sites = spots.iter().map(|s| port_edge(geo, s)).collect::<Result<Vec<usize>, MapError>>()?;
            let requested: Vec<Slot<PortKind>> = spots.iter().map(|s| s.kind).collect();
            (sites, assign_port_kinds(&requested, pool, rng)?)
        }
        PortsDef::Ring { spacing, pool } => {
            let mut ring = coast_rings(geo).into_iter().next().ok_or(MapError::Internal("the map has no coast"))?;
            let offset = rng.gen_range(0..ring.len());
            ring.rotate_left(offset);
            let mut sites = Vec::with_capacity(spacing.len());
            let mut pos = 0usize;
            for &gap in spacing {
                sites.push(*ring.get(pos).ok_or(MapError::Internal("harbour spacing runs past the coast"))?);
                pos = pos.saturating_add(gap);
            }
            let requested = vec![Slot::Random; sites.len()];
            let kinds = assign_port_kinds(&requested, pool, rng)?;
            (sites, kinds)
        }
    };
    Ok(sites.iter().zip(kinds).map(|(&e, resource)| Port { a: geo.edges[e].a, b: geo.edges[e].b, resource }).collect())
}

// ----------------------------------------------------------------------
// Bridge sites
// ----------------------------------------------------------------------

/// Appends the bridge sites to `edges`: every pair of land corners one hex side apart that no land or coast
/// edge joins, so the stretch between them is open water (a narrow channel or an inlet). Each is an `Edge`
/// with `bridge` set, appended after the land edges, so the ids of those never change; it is also added to
/// both corners' `edges` (so a road network runs over it) but not to their `neighbors`: the distance rule
/// looks at land only.
///
/// This runs after the harbours are placed, which use the geometry without these edges.
///
/// Every corner of every hex sits on one lattice (the one the client's `hexGrid.ts` numbers the corners
/// by): a corner is at `(lx * sqrt(3) / 2, ly / 2)` for whole numbers `lx` and `ly`, and a step of one hex side
/// is one of six lattice offsets. So the corners one side away from a corner are found by looking up six
/// lattice points, and the search takes O(corners) where comparing every pair of corners took O(corners^2).
/// The sites come out in the order that comparing the pairs gave: by lower corner, then by higher.
fn add_bridge_sites(vertices: &mut [Vertex], vertex_coords: &[(f64, f64)], edges: &mut Vec<Edge>) {
    /// The lattice offsets of the six corner-to-corner steps of one hex side (the angles 30 + 60 i degrees).
    const SIDE_STEPS: [(i32, i32); 6] = [(1, -1), (1, 1), (0, 2), (-1, 1), (-1, -1), (0, -2)];
    let sqrt3 = 3f64.sqrt();
    let lattice = |(x, y): (f64, f64)| ((x * 2.0 / sqrt3).round() as i32, (y * 2.0).round() as i32);
    let mut corner_at: FxHashMap<(i32, i32), usize> = FxHashMap::with_capacity_and_hasher(vertex_coords.len(), FxBuildHasher);
    corner_at.extend(vertex_coords.iter().enumerate().map(|(i, &c)| (lattice(c), i)));
    let mut sites = vec![];
    for a in 0..vertices.len() {
        let (ax, ay) = lattice(vertex_coords[a]);
        let first = sites.len();
        for (dx, dy) in SIDE_STEPS {
            // Each pair is found from both of its corners; keep it from the lower one. A land edge between
            // them is what makes them neighbours.
            if let Some(&b) = corner_at.get(&(ax + dx, ay + dy)) {
                if b > a && !vertices[a].neighbors.contains(b) {
                    sites.push((a, b));
                }
            }
        }
        sites[first..].sort_unstable();
    }
    for (a, b) in sites {
        let id = edges.len();
        edges.push(Edge { a, b, bridge: true });
        vertices[a].edges.push(id);
        vertices[b].edges.push(id);
    }
}

// ----------------------------------------------------------------------
// The board
// ----------------------------------------------------------------------

impl Board {
    /// One of the built-in maps. They are known to be valid (the tests build each many times), so this
    /// can't fail; anything that isn't built in goes through `from_def` and its `Result`.
    #[cfg(test)]
    pub fn generate<R: Rng>(map: &str, rng: &mut R) -> Board {
        let def = crate::builtin::builtin(map).unwrap_or_else(|| panic!("`{map}` is not a built-in map"));
        Board::from_def(def, map, rng).expect("the built-in maps are valid")
    }

    /// Deal `def`'s random parts and build its geometry. Any problem with the map is an `Err`: the first
    /// one `validate` would report (see `validate::check_hexes`, `check_rules` and `check_content`), or
    /// `TokenPlacementFailed` if the tokens can't be spread out.
    ///
    /// `map` is the id the board is labelled with (what the browser is told it is a board of).
    pub fn from_def<R: Rng>(def: &MapDef, map: &str, rng: &mut R) -> Result<Board, MapError> {
        if let Some(e) = validate::check_hexes(def).into_iter().chain(validate::check_rules(def)).next() {
            return Err(e);
        }
        let geo = Geometry::build(def.hexes.iter().map(|h| (h.q, h.r)).collect());
        if let Some(e) = validate::check_content(def, &geo).into_iter().next() {
            return Err(e);
        }

        let Layout { terrains, numbers } = deal_layout(def, &geo.hex_neighbors, rng)?;
        let ports = place_ports(def, &geo, rng)?;
        let desert = match def.robber_start {
            Some(HexRef { q, r }) => *geo.at.get(&(q, r)).ok_or(MapError::RobberStartMissing { q, r })?,
            None => {
                let eligible: Vec<usize> = (0..terrains.len()).filter(|&i| terrains[i].spec().robber_start_eligible).collect();
                // The robber's hex is in plain sight, so one under mist is only picked when every eligible hex is.
                let open: Vec<usize> = eligible.iter().copied().filter(|&i| !def.hexes[i].mist).collect();
                let from = if open.is_empty() { &eligible } else { &open };
                *from.choose(rng).ok_or(MapError::NoRobberStart)?
            }
        };
        let hexes = (0..geo.coords.len())
            .map(|i| Hex {
                q: geo.coords[i].0,
                r: geo.coords[i].1,
                #[cfg(test)]
                x: geo.centres[i].0,
                #[cfg(test)]
                y: geo.centres[i].1,
                terrain: terrains[i],
                number: numbers[i],
                mist: def.hexes[i].mist,
                vertices: geo.hex_vertices[i],
            })
            .collect();
        let (mut vertices, vertex_coords, mut edges) = (geo.vertices, geo.vertex_coords, geo.edges);
        add_bridge_sites(&mut vertices, &vertex_coords, &mut edges);
        Ok(Board { map: map.to_string(), style: def.style, hexes, vertices, edges, ports, desert })
    }

    /// Land masses: groups of hexes joined by shared edges.
    #[cfg(test)]
    pub fn islands(&self) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.hexes.len()];
        let mut out = vec![];
        for s in 0..self.hexes.len() {
            if seen[s] {
                continue;
            }
            seen[s] = true;
            let mut stack = vec![s];
            let mut island = vec![];
            while let Some(h) = stack.pop() {
                island.push(h);
                for o in 0..self.hexes.len() {
                    if !seen[o] && hex_distance((self.hexes[h].q, self.hexes[h].r), (self.hexes[o].q, self.hexes[o].r)) == 1 {
                        seen[o] = true;
                        stack.push(o);
                    }
                }
            }
            out.push(island);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin::flower;

    // What Earth is supposed to be, written down here and not read from `maps/builtin/earth.json`, so that
    // the tests check the file against the facts and not against itself.
    /// The Sahara: always desert.
    const EARTH_SAHARA: [(i32, i32); 3] = [(6, 5), (7, 5), (8, 5)];
    /// Earth has 76 producing hexes: how many of each terrain.
    const EARTH_TERRAINS: [(Terrain, usize); 5] =
        [(Terrain::Hills, 16), (Terrain::Forest, 16), (Terrain::Pasture, 16), (Terrain::Fields, 14), (Terrain::Mountains, 14)];
    /// How many tokens of each number Earth has (the standard mix scaled up to 76 tokens).
    const EARTH_TOKENS: [(u8, usize); 10] = [(2, 4), (3, 8), (4, 8), (5, 9), (6, 9), (8, 9), (9, 9), (10, 8), (11, 8), (12, 4)];
    use std::collections::BTreeMap;

    /// No two touching hexes share a number, and no 6 or 8 touches another 6 or 8.
    fn assert_tokens_spread(b: &Board) {
        for (i, a) in b.hexes.iter().enumerate() {
            for c in b.hexes.iter().skip(i + 1) {
                if hex_distance((a.q, a.r), (c.q, c.r)) != 1 {
                    continue;
                }
                if let (Some(x), Some(y)) = (a.number, c.number) {
                    assert_ne!(x, y, "hexes ({},{}) and ({},{}) touch and both have a {x}", a.q, a.r, c.q, c.r);
                    assert!(!(is_hot(a.number) && is_hot(c.number)), "a 6/8 touches a 6/8");
                }
            }
        }
    }

    #[test]
    fn board_has_standard_shape() {
        for _ in 0..50 {
            let b = Board::generate("standard", &mut rand::thread_rng());
            assert_eq!(b.map, "standard");
            assert!(!b.style.sea_grid, "Standard has no sea grid");
            assert_eq!(b.hexes.len(), 19);
            assert_eq!(b.vertices.len(), 54);
            assert_eq!(b.edges.len(), 72);
            assert_eq!(b.ports.len(), 9);
            assert_eq!(b.ports.iter().filter(|p| p.resource.is_none()).count(), 4);
            // every resource has exactly one 2:1 harbour
            for r in Resource::ALL {
                assert_eq!(b.ports.iter().filter(|p| p.resource == Some(r)).count(), 1);
            }
            // port vertices are distinct
            let mut pv: Vec<usize> = b.ports.iter().flat_map(|p| [p.a, p.b]).collect();
            pv.sort();
            pv.dedup();
            assert_eq!(pv.len(), 18);
            // token multiset
            let mut nums: Vec<u8> = b.hexes.iter().filter_map(|h| h.number).collect();
            nums.sort();
            assert_eq!(nums, vec![2, 3, 3, 4, 4, 5, 5, 6, 6, 8, 8, 9, 9, 10, 10, 11, 11, 12]);
            assert_tokens_spread(&b);
            assert_eq!(b.hexes[b.desert].terrain, Terrain::Desert);
        }
    }

    fn at(b: &Board, q: i32, r: i32) -> usize {
        b.hexes.iter().position(|h| (h.q, h.r) == (q, r)).expect("hex exists")
    }

    #[test]
    fn earth_has_the_promised_shape() {
        for _ in 0..100 {
            let b = Board::generate("earth", &mut rand::thread_rng());
            assert_eq!(b.map, "earth");
            assert!(b.style.sea_grid, "Earth asks for the sea grid in its own file");
            assert_eq!(b.hexes.len(), 81);
            assert_eq!(b.ports.len(), 27);

            // 7 islands of 1, 1, 2, 5, 6, 28 and 38 hexes
            let mut sizes: Vec<usize> = b.islands().iter().map(|i| i.len()).collect();
            sizes.sort();
            assert_eq!(sizes, vec![1, 1, 2, 5, 6, 28, 38]);
        }
    }

    #[test]
    fn earth_deserts() {
        for _ in 0..300 {
            let b = Board::generate("earth", &mut rand::thread_rng());
            let sahara: Vec<usize> = EARTH_SAHARA.iter().map(|&(q, r)| at(&b, q, r)).collect();
            for &s in &sahara {
                assert_eq!(b.hexes[s].terrain, Terrain::Desert);
                assert_eq!(b.hexes[s].number, None);
            }
            let others: Vec<usize> = (0..81)
                .filter(|&i| b.hexes[i].terrain == Terrain::Desert && !sahara.contains(&i))
                .collect();
            assert_eq!(others.len(), 2, "two more deserts");
            for &o in &others {
                for &s in &sahara {
                    let (a, c) = (&b.hexes[o], &b.hexes[s]);
                    assert!(hex_distance((a.q, a.r), (c.q, c.r)) > 1, "random desert touches the Sahara");
                }
            }
            // only deserts lack a token, and the robber starts on a desert
            assert!(b.hexes.iter().all(|h| (h.terrain == Terrain::Desert) == h.number.is_none()));
            assert_eq!(b.hexes[b.desert].terrain, Terrain::Desert);
        }
    }

    #[test]
    fn earth_terrain_and_tokens() {
        for _ in 0..100 {
            let b = Board::generate("earth", &mut rand::thread_rng());
            for (t, count) in EARTH_TERRAINS {
                assert_eq!(b.hexes.iter().filter(|h| h.terrain == t).count(), count);
            }
            let mut nums: Vec<u8> = b.hexes.iter().filter_map(|h| h.number).collect();
            assert_eq!(nums.len(), 76);
            nums.sort();
            let mut want: Vec<u8> = EARTH_TOKENS.iter().flat_map(|&(n, c)| std::iter::repeat(n).take(c)).collect();
            want.sort();
            assert_eq!(nums, want);
            assert_tokens_spread(&b);
        }
    }

    #[test]
    fn touching_hexes_never_share_a_number() {
        for _ in 0..2000 {
            assert_tokens_spread(&Board::generate("standard", &mut rand::thread_rng()));
        }
        for _ in 0..300 {
            assert_tokens_spread(&Board::generate("earth", &mut rand::thread_rng()));
        }
    }

    #[test]
    fn earth_harbours() {
        let mut layouts = vec![];
        for _ in 0..100 {
            let b = Board::generate("earth", &mut rand::thread_rng());
            assert_eq!(b.ports.iter().filter(|p| p.resource.is_none()).count(), 12);
            for r in Resource::ALL {
                assert_eq!(b.ports.iter().filter(|p| p.resource == Some(r)).count(), 3);
            }
            // every harbour is on a coast edge, and no edge holds two
            let mut count = vec![0; b.edges.len()];
            for h in &b.hexes {
                for i in 0..6 {
                    let (a, c) = (h.vertices[i], h.vertices[(i + 1) % 6]);
                    let e = b.edges.iter().position(|e| (e.a, e.b) == (a.min(c), a.max(c))).unwrap();
                    count[e] += 1;
                }
            }
            let mut used: Vec<usize> = b
                .ports
                .iter()
                .map(|p| {
                    let e = b.edges.iter().position(|e| (e.a, e.b) == (p.a.min(p.b), p.a.max(p.b))).unwrap();
                    assert_eq!(count[e], 1);
                    e
                })
                .collect();
            used.sort();
            used.dedup();
            assert_eq!(used.len(), 27);
            // the spots never move between games
            layouts.push(b.ports.iter().map(|p| (p.a, p.b)).collect::<Vec<_>>());
        }
        assert!(layouts.windows(2).all(|w| w[0] == w[1]));
    }

    #[test]
    fn usa_desert_is_dealt_anywhere() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let b = Board::generate("usa", &mut rand::thread_rng());
            let d = &b.hexes[b.desert];
            seen.insert((d.q, d.r));
        }
        assert!(seen.len() > 20, "the desert should land in many places, not {}", seen.len());
    }

    #[test]
    fn usa_harbours() {
        let mut layouts = vec![];
        let mut kinds_vary = false;
        let mut first_kinds: Option<Vec<Option<Resource>>> = None;
        for _ in 0..100 {
            let b = Board::generate("usa", &mut rand::thread_rng());
            assert_eq!(b.ports.len(), 25);
            assert_eq!(b.ports.iter().filter(|p| p.resource.is_none()).count(), 10);
            for r in Resource::ALL {
                assert_eq!(b.ports.iter().filter(|p| p.resource == Some(r)).count(), 3);
            }
            // every harbour is on a coast edge, and no edge holds two
            let mut count = vec![0; b.edges.len()];
            for h in &b.hexes {
                for i in 0..6 {
                    let (a, c) = (h.vertices[i], h.vertices[(i + 1) % 6]);
                    let e = b.edges.iter().position(|e| (e.a, e.b) == (a.min(c), a.max(c))).unwrap();
                    count[e] += 1;
                }
            }
            let mut used: Vec<usize> = b
                .ports
                .iter()
                .map(|p| {
                    let e = b.edges.iter().position(|e| (e.a, e.b) == (p.a.min(p.b), p.a.max(p.b))).unwrap();
                    assert_eq!(count[e], 1);
                    e
                })
                .collect();
            used.sort();
            used.dedup();
            assert_eq!(used.len(), 25);
            // the spots never move between games, the kinds are dealt anew
            layouts.push(b.ports.iter().map(|p| (p.a, p.b)).collect::<Vec<_>>());
            let kinds: Vec<Option<Resource>> = b.ports.iter().map(|p| p.resource).collect();
            match &first_kinds {
                None => first_kinds = Some(kinds),
                Some(k) => kinds_vary |= *k != kinds,
            }
        }
        assert!(layouts.windows(2).all(|w| w[0] == w[1]));
        assert!(kinds_vary, "harbour kinds should be dealt differently from game to game");
    }

    // ------------------------------------------------------------------
    // The built-in maps still produce exactly the board they did before maps became data
    // ------------------------------------------------------------------

    /// FNV-1a over every hex (q, r, corner vertex ids) and every edge (a, b): a fingerprint of the whole
    /// geometry, including how vertices and edges are numbered.
    fn fingerprint(b: &Board) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |x: i64| {
            for byte in x.to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        for hx in &b.hexes {
            feed(hx.q as i64);
            feed(hx.r as i64);
            for v in hx.vertices {
                feed(v as i64);
            }
        }
        // the bridge sites come after the land edges and have their own tests
        for e in b.edges.iter().filter(|e| !e.bridge) {
            feed(e.a as i64);
            feed(e.b as i64);
        }
        h
    }

    /// Recorded from the code as it was before `MapDef` existed.
    const GOLDEN_EARTH_PORTS: [(usize, usize); 27] = [
        (4, 5), (10, 19), (24, 25), (32, 37), (29, 52), (35, 66), (8, 44), (55, 83), (95, 101), (78, 115), (119, 138), (99, 100),
        (107, 108), (132, 133), (167, 168), (147, 171), (151, 173), (154, 155), (157, 158), (204, 226), (191, 196), (201, 211),
        (216, 238), (206, 207), (230, 231), (243, 256), (251, 252),
    ];

    #[test]
    fn earth_geometry_is_identical_to_before_maps_became_data() {
        for _ in 0..20 {
            let b = Board::generate("earth", &mut rand::thread_rng());
            assert_eq!((b.hexes.len(), b.vertices.len(), b.edges.iter().filter(|e| !e.bridge).count()), (81, 259, 333));
            assert_eq!(fingerprint(&b), 0x2f022a530e15220c);
            let ports: Vec<(usize, usize)> = b.ports.iter().map(|p| (p.a, p.b)).collect();
            assert_eq!(ports, GOLDEN_EARTH_PORTS);
        }
    }

    #[test]
    fn standard_geometry_is_identical_to_before_maps_became_data() {
        for _ in 0..20 {
            let b = Board::generate("standard", &mut rand::thread_rng());
            assert_eq!(fingerprint(&b), 0x990165024caf1fdf);
        }
    }

    #[test]
    fn sides_face_the_directions_the_docs_say() {
        // README and `PortSpot` promise: side 0 faces east, then clockwise (on screen, y pointing down):
        // 1 south-east, 2 south-west, 3 west, 4 north-west, 5 north-east; and `NEIGHBOR_STEPS[i]` is the
        // hex across side `i`. Check both against the real geometry, hex by hex.
        let facing = [(1.0, 0.0), (0.5, 1.0), (-0.5, 1.0), (-1.0, 0.0), (-0.5, -1.0), (0.5, -1.0)];
        for def in [crate::builtin::standard_def(), crate::builtin::earth_def(), flower(), crate::builtin::archipelago()] {
            let geo = Geometry::build(def.hexes.iter().map(|h| (h.q, h.r)).collect());
            for (hi, &(q, r)) in geo.coords.iter().enumerate() {
                let (cx, cy) = geo.centres[hi];
                for side in 0..6 {
                    let (a, b) = (geo.hex_vertices[hi][side], geo.hex_vertices[hi][(side + 1) % 6]);
                    // the middle of the side, relative to the hex's centre
                    let (mx, my) = ((geo.vertices[a].x + geo.vertices[b].x) / 2.0 - cx, (geo.vertices[a].y + geo.vertices[b].y) / 2.0 - cy);
                    // the same direction as the promised one: parallel (cross product 0) and pointing the same way
                    // (a hex is sqrt3 wide and 1.5 apart from the next row, so a step sideways is half of sqrt3)
                    let want = (facing[side].0 * 3f64.sqrt() / 2.0, facing[side].1 * 0.75);
                    let cross = mx * want.1 - my * want.0;
                    let dot = mx * want.0 + my * want.1;
                    assert!(cross.abs() < 1e-9 && dot > 0.0, "side {side} of ({q}, {r}) does not face the way the docs say");
                    // and the hex across it is the one `NEIGHBOR_STEPS` names: present exactly when the side is not coast
                    let (dq, dr) = NEIGHBOR_STEPS[side];
                    let across = geo.at.contains_key(&(q + dq, r + dr));
                    let eid = geo.edge_ids[&(a.min(b), a.max(b))];
                    assert_eq!(across, geo.edge_hex_count[eid] == 2, "side {side} of ({q}, {r})");
                }
            }
        }
    }

    #[test]
    fn standard_harbours_keep_their_spacing_round_the_coast() {
        for _ in 0..50 {
            let b = Board::generate("standard", &mut rand::thread_rng());
            let rings = coast_rings(&geometry_of(&b));
            assert_eq!(rings.len(), 1);
            assert_eq!(rings[0].len(), 30);
            // where each harbour sits along the coast, then the gaps between neighbours
            let mut at: Vec<usize> = b
                .ports
                .iter()
                .map(|p| rings[0].iter().position(|&e| (b.edges[e].a, b.edges[e].b) == (p.a.min(p.b), p.a.max(p.b))).unwrap())
                .collect();
            at.sort();
            let mut gaps: Vec<usize> = at.windows(2).map(|w| w[1] - w[0]).collect();
            gaps.push(30 - at[8] + at[0]);
            // the pattern 3,4,3,3,4,3,3,4,3 started from somewhere else round the loop
            let start = gaps.iter().position(|&g| g == 4).unwrap();
            gaps.rotate_left(start);
            assert_eq!(gaps, vec![4, 3, 3, 4, 3, 3, 4, 3, 3]);
        }
    }

    #[test]
    fn built_in_maps_survive_a_trip_through_json() {
        for id in ["standard", "earth"] {
            let def = crate::builtin::builtin(id).unwrap().clone();
            let json = serde_json::to_string(&def).unwrap();
            let back: MapDef = serde_json::from_str(&json).unwrap();
            assert_eq!(back, def);
            let b = Board::from_def(&back, id, &mut rand::thread_rng()).unwrap();
            assert_eq!(fingerprint(&b), fingerprint(&Board::generate(id, &mut rand::thread_rng())));
        }
    }

    // ------------------------------------------------------------------
    // Bad maps are errors, not panics or hangs
    // ------------------------------------------------------------------

    /// The geometry of a built board, rebuilt from where its hexes are (it numbers everything the same way).
    fn geometry_of(b: &Board) -> Geometry {
        Geometry::build(b.hexes.iter().map(|h| (h.q, h.r)).collect())
    }

    fn build(def: &MapDef) -> Result<Board, MapError> {
        Board::from_def(def, "standard", &mut rand::thread_rng())
    }

    fn err(def: &MapDef) -> MapError {
        build(def).err().expect("the map should be refused")
    }

    #[test]
    fn the_flower_is_a_valid_map() {
        let b = build(&flower()).unwrap();
        assert_eq!(b.hexes.len(), 7);
        assert_eq!(b.ports.len(), 0);
        assert_eq!(b.hexes[b.desert].terrain, Terrain::Desert);
    }

    #[test]
    fn size_and_shape_problems_are_reported() {
        let mut d = flower();
        d.version = 2;
        assert_eq!(err(&d), MapError::UnsupportedVersion { found: 2, supported: 1 });

        let mut d = flower();
        d.hexes.clear();
        assert_eq!(err(&d), MapError::NoHexes);

        let mut d = flower();
        d.hexes = (0..=MAX_HEXES as i32).map(|q| HexDef::at(q % 90, q / 90)).collect();
        assert_eq!(err(&d), MapError::TooManyHexes { count: MAX_HEXES + 1, max: MAX_HEXES });

        let mut d = flower();
        d.hexes[3].q = MAX_COORD + 1;
        assert_eq!(err(&d), MapError::CoordOutOfRange { q: MAX_COORD + 1, r: d.hexes[3].r });
        let mut d = flower();
        d.hexes[3].r = i32::MIN;
        assert!(matches!(err(&d), MapError::CoordOutOfRange { .. }), "extreme coordinates must not overflow");

        let mut d = flower();
        d.hexes[2] = d.hexes[1].clone();
        assert_eq!(err(&d), MapError::DuplicateHex { q: 1, r: 0 });

        for (min, max) in [(1, 4), (2, 16), (4, 2), (0, 0)] {
            let mut d = flower();
            d.players = PlayerRange { min, max };
            assert_eq!(err(&d), MapError::BadPlayerRange { min, max });
        }

        let mut d = flower();
        let mut s = crate::game::Settings::default();
        s.points_to_win = 1;
        d.recommended_settings = Some(s);
        assert!(matches!(err(&d), MapError::BadRecommendedSettings(_)));
    }

    #[test]
    fn terrain_pool_must_match_the_random_hexes() {
        let mut d = flower();
        d.terrain_pool.insert(Terrain::Forest, 3);
        assert_eq!(err(&d), MapError::TerrainPoolMismatch { random_hexes: 6, pool: 7 });
        let mut d = flower();
        d.terrain_pool.clear();
        assert_eq!(err(&d), MapError::TerrainPoolMismatch { random_hexes: 6, pool: 0 });
        // fixing a hex's terrain takes it out of the count
        let mut d = flower();
        d.hexes[1].terrain = Slot::Fixed(Terrain::Hills);
        d.terrain_pool.insert(Terrain::Hills, 1);
        assert!(build(&d).is_ok());
    }

    #[test]
    fn token_pool_must_match_and_hold_real_tokens() {
        let mut d = flower();
        d.token_pool.insert(3, 2);
        assert_eq!(err(&d), MapError::TokenPoolMismatch { needed: 6, pool: 7 });
        for bad in [0u8, 1, 7, 13, 255] {
            let mut d = flower();
            d.token_pool.remove(&3);
            d.token_pool.insert(bad, 1);
            assert_eq!(err(&d), MapError::InvalidToken { value: bad, at: None });
        }
        let mut d = flower();
        d.hexes[1].number = Slot::Fixed(7);
        assert_eq!(err(&d), MapError::InvalidToken { value: 7, at: Some((1, 0)) });
    }

    #[test]
    fn huge_pool_counts_are_refused_before_anything_is_allocated() {
        // u32::MAX of a terrain would be a 4 GB list if it were expanded; the total is checked first.
        let mut d = flower();
        d.terrain_pool.insert(Terrain::Forest, u32::MAX);
        d.terrain_pool.insert(Terrain::Hills, u32::MAX);
        assert!(matches!(err(&d), MapError::TerrainPoolMismatch { .. }));
        let mut d = flower();
        d.token_pool.insert(5, u32::MAX);
        assert!(matches!(err(&d), MapError::TokenPoolMismatch { .. }));
        let mut d = flower();
        d.ports = PortsDef::Fixed { spots: vec![PortSpot::at(1, 0, 0)], pool: BTreeMap::from([(PortKind::Any, u32::MAX), (PortKind::Ore, u32::MAX)]) };
        assert!(matches!(err(&d), MapError::PortPoolMismatch { .. }));
    }

    #[test]
    fn deserts_and_the_robber() {
        // a number on a written-in desert
        let mut d = flower();
        d.hexes[0].number = Slot::Fixed(6);
        assert_eq!(err(&d), MapError::NumberOnUnnumbered { q: 0, r: 0, terrain: Terrain::Desert });

        // no desert anywhere: the robber needs somewhere to start
        let mut d = flower();
        d.hexes[0].terrain = Slot::Fixed(Terrain::Mountains);
        d.token_pool.insert(6, 1); // the old centre now produces, so it needs a token too
        assert_eq!(err(&d), MapError::NoRobberStart);
        d.robber_start = Some(HexRef { q: 5, r: 5 });
        assert_eq!(err(&d), MapError::RobberStartMissing { q: 5, r: 5 });
        d.robber_start = Some(HexRef { q: 1, r: 0 });
        let b = build(&d).unwrap();
        assert_eq!((b.hexes[b.desert].q, b.hexes[b.desert].r), (1, 0));
        assert!(b.hexes.iter().all(|h| h.terrain != Terrain::Desert));
    }

    #[test]
    fn deserts_from_the_pool_need_room() {
        // 2 deserts to deal, but a number is written on all but one of the random hexes
        let mut d = flower();
        d.terrain_pool = BTreeMap::from([(Terrain::Desert, 2), (Terrain::Forest, 4)]);
        for i in 2..7 {
            d.hexes[i].number = Slot::Fixed(3 + 6 * (i as u8 % 2)); // 9 and 3, alternating round the ring
        }
        d.token_pool = BTreeMap::from([(4, 1)]);
        assert!(matches!(err(&d), MapError::NotEnoughSpots { terrain: Terrain::Desert, wanted: 2, available: 1 }));
    }

    #[test]
    fn fixed_numbers_are_kept_and_the_dealt_ones_keep_clear_of_them() {
        for _ in 0..200 {
            let mut d = flower();
            // a 6 at the east hex; the tokens left to deal include an 8 that must not end up beside it
            d.hexes[1].number = Slot::Fixed(6);
            d.token_pool = BTreeMap::from([(8, 1), (3, 1), (4, 1), (5, 1), (9, 1)]);
            let b = build(&d).unwrap();
            assert_eq!(b.hexes[1].number, Some(6));
            assert_tokens_spread(&b);
            // the 8 may only be on a hex that doesn't touch the 6: the three hexes away from it
            let eight = b.hexes.iter().position(|h| h.number == Some(8)).unwrap();
            assert!(hex_distance((b.hexes[eight].q, b.hexes[eight].r), (1, 0)) > 1);
        }
    }

    #[test]
    fn fixed_numbers_that_cannot_touch_are_refused() {
        let mut d = flower();
        d.hexes[1].number = Slot::Fixed(6); // (1, 0)
        d.hexes[2].number = Slot::Fixed(8); // (1, -1) touches it
        d.token_pool = BTreeMap::from([(3, 1), (4, 1), (5, 1), (9, 1)]);
        assert!(matches!(err(&d), MapError::FixedTokensClash { .. }));
        // ...unless spreading is switched off
        d.constraints.spread_tokens = false;
        assert!(build(&d).is_ok());
    }

    #[test]
    fn spreading_can_be_switched_off() {
        let mut d = flower();
        d.token_pool = BTreeMap::from([(6, 6)]);
        assert!(matches!(err(&d), MapError::TokenPlacementFailed { .. }));
        d.constraints.spread_tokens = false;
        let b = build(&d).unwrap();
        assert!(b.hexes.iter().filter(|h| h.number == Some(6)).count() == 6);
    }

    #[test]
    fn an_impossible_token_pool_fails_quickly_instead_of_hanging() {
        // 18 tokens that are all 6s and 8s on the 19-hex board: some 6/8 must touch.
        let mut d = crate::builtin::standard_def();
        d.token_pool = BTreeMap::from([(6, 9), (8, 9)]);
        d.terrain_pool = BTreeMap::from([(Terrain::Forest, 18), (Terrain::Desert, 1)]);
        let t = std::time::Instant::now();
        assert!(matches!(err(&d), MapError::TokenPlacementFailed { .. }));
        assert!(t.elapsed().as_secs() < 10, "gave up too slowly: {:?}", t.elapsed());

        // every token the same number
        let mut d = crate::builtin::earth_def();
        d.token_pool = BTreeMap::from([(5, 76)]);
        let t = std::time::Instant::now();
        assert!(matches!(err(&d), MapError::TokenPlacementFailed { .. }));
        assert!(t.elapsed().as_secs() < 10, "gave up too slowly: {:?}", t.elapsed());

        // the biggest map allowed, with a pool that can't be spread: 2 numbers across ~500 touching hexes
        let mut d = flower();
        d.hexes.clear();
        for r in 0..23 {
            for q in 0..23 {
                d.hexes.push(HexDef::at(q - r / 2, r));
            }
        }
        assert_eq!(d.hexes.len(), 529);
        d.hexes.truncate(MAX_HEXES);
        d.terrain_pool = BTreeMap::from([(Terrain::Forest, MAX_HEXES as u32 - 1), (Terrain::Desert, 1)]);
        d.token_pool = BTreeMap::from([(5, MAX_HEXES as u32 / 2), (9, MAX_HEXES as u32 / 2 - 1)]);
        let t = std::time::Instant::now();
        assert!(matches!(err(&d), MapError::TokenPlacementFailed { .. }));
        assert!(t.elapsed().as_secs() < 30, "gave up too slowly on a big map: {:?}", t.elapsed());
    }

    #[test]
    fn harbours_must_be_where_they_can_be() {
        let flower_with = |spots: Vec<PortSpot>, pool: &[(PortKind, u32)]| {
            let mut d = flower();
            d.ports = PortsDef::Fixed { spots, pool: pool.iter().copied().collect() };
            d
        };
        let any1 = [(PortKind::Any, 1)];

        // a good one: the east side of the east hex is coast
        assert_eq!(build(&flower_with(vec![PortSpot::at(1, 0, 0)], &any1)).unwrap().ports.len(), 1);
        // not part of the map
        assert_eq!(err(&flower_with(vec![PortSpot::at(9, 9, 0)], &any1)), MapError::PortHexMissing { q: 9, r: 9 });
        // sides run 0 to 5
        assert_eq!(err(&flower_with(vec![PortSpot::at(1, 0, 6)], &any1)), MapError::PortSideInvalid { q: 1, r: 0, side: 6 });
        assert_eq!(err(&flower_with(vec![PortSpot::at(1, 0, usize::MAX)], &any1)), MapError::PortSideInvalid { q: 1, r: 0, side: usize::MAX });
        // every side of the middle hex is shared with another hex, so none is coast
        assert_eq!(err(&flower_with(vec![PortSpot::at(0, 0, 2)], &any1)), MapError::PortNotOnCoast { q: 0, r: 0, side: 2 });
        // the same edge twice
        let twice = vec![PortSpot::at(1, 0, 0), PortSpot::at(1, 0, 0)];
        assert_eq!(err(&flower_with(twice, &[(PortKind::Any, 2)])), MapError::PortEdgeTaken { q: 1, r: 0, side: 0 });
        // pool too small / too large
        let two = vec![PortSpot::at(1, 0, 0), PortSpot::at(1, 0, 1)];
        assert_eq!(err(&flower_with(two.clone(), &any1)), MapError::PortPoolMismatch { random_spots: 2, pool: 1 });
        assert_eq!(err(&flower_with(two, &[(PortKind::Any, 3)])), MapError::PortPoolMismatch { random_spots: 2, pool: 3 });
    }

    #[test]
    fn a_harbour_with_a_written_in_kind_does_not_use_the_pool() {
        let mut d = flower();
        d.ports = PortsDef::Fixed {
            spots: vec![
                PortSpot { q: 1, r: 0, side: 0, kind: Slot::Fixed(PortKind::Ore) },
                PortSpot::at(1, 0, 1),
            ],
            pool: BTreeMap::from([(PortKind::Any, 1)]),
        };
        let b = build(&d).unwrap();
        assert_eq!(b.ports[0].resource, Some(Resource::Ore));
        assert_eq!(b.ports[1].resource, None);
    }

    #[test]
    fn ring_harbours_need_one_coast_with_matching_spacing() {
        let ring = |spacing: Vec<usize>, any: u32| {
            let mut d = flower();
            d.ports = PortsDef::Ring { spacing, pool: BTreeMap::from([(PortKind::Any, any)]) };
            d
        };
        // the flower's coast is 18 edges long
        let b = build(&ring(vec![6, 6, 6], 3)).unwrap();
        assert_eq!(b.ports.len(), 3);
        assert_eq!(err(&ring(vec![6, 6], 2)), MapError::BadPortSpacing { sum: 12, coast: 18 });
        assert_eq!(err(&ring(vec![0, 18], 2)), MapError::BadPortSpacing { sum: 18, coast: 18 });
        assert_eq!(err(&ring(vec![usize::MAX, usize::MAX], 2)), MapError::BadPortSpacing { sum: u64::MAX, coast: 18 });
        assert_eq!(err(&ring(vec![6, 6, 6], 2)), MapError::PortPoolMismatch { random_spots: 3, pool: 2 });

        // two islands have two coasts
        let mut d = flower();
        d.hexes = vec![
            HexDef { q: 0, r: 0, terrain: Slot::Fixed(Terrain::Forest), number: Slot::Fixed(5), mist: false },
            HexDef { q: 5, r: 0, terrain: Slot::Fixed(Terrain::Desert), number: Slot::Random, mist: false },
        ];
        d.terrain_pool.clear();
        d.token_pool.clear();
        d.ports = PortsDef::Ring { spacing: vec![6, 6], pool: BTreeMap::from([(PortKind::Any, 2)]) };
        assert_eq!(err(&d), MapError::CoastNotOneRing { rings: 2 });
        // fixed harbours are fine on islands
        d.ports = PortsDef::Fixed { spots: vec![PortSpot::at(0, 0, 0), PortSpot::at(5, 0, 0)], pool: BTreeMap::from([(PortKind::Any, 2)]) };
        assert_eq!(build(&d).unwrap().ports.len(), 2);
    }

    #[test]
    fn coast_rings_finds_one_loop_per_island_and_per_lake() {
        let count_for = |d: &MapDef| {
            let b = build(d).unwrap();
            coast_rings(&geometry_of(&b)).iter().map(|r| r.len()).collect::<Vec<_>>()
        };
        assert_eq!(count_for(&flower()), vec![18]);
        // a ring of six with a lake in the middle: an outer coast of 18 and an inner one of 6
        let mut d = flower();
        d.hexes.remove(0);
        d.terrain_pool = BTreeMap::from([(Terrain::Forest, 6)]);
        d.token_pool = BTreeMap::from([(3, 1), (4, 1), (5, 1), (9, 1), (10, 1), (11, 1)]);
        d.robber_start = Some(HexRef { q: 1, r: 0 });
        let mut sizes = count_for(&d);
        sizes.sort();
        assert_eq!(sizes, vec![6, 18]);
    }

    // ------------------------------------------------------------------
    // Bridge sites
    // ------------------------------------------------------------------

    #[test]
    fn bridge_sites_are_sea_edges_between_land_corners() {
        let b = Board::generate("standard", &mut rand::thread_rng());
        assert!(b.edges.iter().all(|e| !e.bridge), "the standard island has no channel to bridge");

        let b = Board::generate("earth", &mut rand::thread_rng());
        let land = b.edges.iter().filter(|e| !e.bridge).count();
        assert_eq!(land, 333);
        assert!(b.edges.len() > land, "Earth has channels");
        // land edges first, so their ids never move; bridge sites after
        assert!(b.edges[..land].iter().all(|e| !e.bridge) && b.edges[land..].iter().all(|e| e.bridge));
        let mut seen = std::collections::HashSet::new();
        for (i, e) in b.edges.iter().enumerate().skip(land) {
            assert!(e.a < e.b && seen.insert((e.a, e.b)), "each site is listed once");
            assert!(!b.edges[..land].iter().any(|l| (l.a, l.b) == (e.a, e.b)), "a site is not a land edge");
            let (va, vb) = (&b.vertices[e.a], &b.vertices[e.b]);
            assert!((((va.x - vb.x).powi(2) + (va.y - vb.y).powi(2)).sqrt() - 1.0).abs() < 0.01, "one hex side long");
            assert!(va.edges.contains(i) && vb.edges.contains(i), "the corners know the site");
            // a bridge is not a land connection: the distance rule ignores it
            assert!(!va.neighbors.contains(e.b) && !vb.neighbors.contains(e.a));
        }
    }

    // ------------------------------------------------------------------
    // The quick searches give what the slow, obvious ones gave
    // ------------------------------------------------------------------

    /// Every built-in map's hex positions, and the hexes of one more map that has channels and a lake.
    fn all_coords() -> Vec<Vec<(i32, i32)>> {
        crate::builtin::BUILTIN_MAPS
            .iter()
            .map(|&(id, _)| crate::builtin::builtin(id).unwrap().hexes.iter().map(|h| (h.q, h.r)).collect())
            .collect()
    }

    #[test]
    fn hex_adjacency_is_the_hexes_one_step_away_in_ascending_order() {
        for coords in all_coords() {
            let geo = Geometry::build(coords.clone());
            assert_eq!(geo.hex_neighbors.len(), coords.len());
            for (h, touching) in geo.hex_neighbors.iter().enumerate() {
                let slow: Vec<usize> = (0..coords.len()).filter(|&g| g != h && hex_distance(coords[h], coords[g]) == 1).collect();
                assert_eq!(touching.to_vec(), slow, "hex {h} at {:?}", coords[h]);
            }
        }
    }

    /// The search for bridge sites that compares every pair of corners (what `add_bridge_sites` used to be).
    fn bridge_sites_by_comparing_every_pair(vertices: &[Vertex], vertex_coords: &[(f64, f64)], edges: &[Edge]) -> Vec<(usize, usize)> {
        let known: std::collections::HashSet<(usize, usize)> = edges.iter().map(|e| (e.a, e.b)).collect();
        let mut sites = vec![];
        for a in 0..vertices.len() {
            for b in a + 1..vertices.len() {
                let (dx, dy) = (vertex_coords[a].0 - vertex_coords[b].0, vertex_coords[a].1 - vertex_coords[b].1);
                if (dx.abs() < 1.2 && dy.abs() < 1.2) && ((dx * dx + dy * dy).sqrt() - 1.0).abs() < 0.01 && !known.contains(&(a, b)) {
                    sites.push((a, b));
                }
            }
        }
        sites
    }

    #[test]
    fn bridge_sites_are_the_pairs_one_side_apart_that_no_land_edge_joins() {
        let mut total = 0;
        for coords in all_coords() {
            let geo = Geometry::build(coords);
            let slow = bridge_sites_by_comparing_every_pair(&geo.vertices, &geo.vertex_coords, &geo.edges);
            let (mut vertices, mut edges) = (geo.vertices.clone(), geo.edges.clone());
            let land = edges.len();
            add_bridge_sites(&mut vertices, &geo.vertex_coords, &mut edges);
            let quick: Vec<(usize, usize)> = edges[land..].iter().map(|e| (e.a, e.b)).collect();
            assert_eq!(quick, slow, "the same sites in the same order");
            total += slow.len();
        }
        assert!(total > 0, "some built-in map has a channel, or this checks nothing");
        // A lone hex has none; two hexes with one empty hex between them are two corners apart, not one side.
        let geo = Geometry::build(vec![(0, 0), (2, 0)]);
        let (mut vertices, mut edges) = (geo.vertices.clone(), geo.edges.clone());
        let land = edges.len();
        add_bridge_sites(&mut vertices, &geo.vertex_coords, &mut edges);
        assert_eq!(edges[land..].iter().map(|e| (e.a, e.b)).collect::<Vec<_>>(), bridge_sites_by_comparing_every_pair(&geo.vertices, &geo.vertex_coords, &geo.edges));
    }

    /// `deal_tokens` as it was: every question about clashes counted again from the tokens as they lie.
    /// The deals of the version that keeps the counts must be the same ones, for the same random numbers.
    fn deal_tokens_counting_afresh<R: Rng>(
        rng: &mut R,
        coords: &[(i32, i32)],
        fixed: &[Option<u8>],
        cells: &[usize],
        tokens: &[u8],
    ) -> Result<Vec<Option<u8>>, MapError> {
        let m = cells.len();
        let mut numbers: Vec<Option<u8>> = fixed.to_vec();
        let mut dealt = tokens.to_vec();
        let touching: Vec<Vec<usize>> = (0..m)
            .map(|k| (0..m).filter(|&j| j != k && hex_distance(coords[cells[k]], coords[cells[j]]) == 1).collect())
            .collect();
        let pinned: Vec<Vec<u8>> = (0..m)
            .map(|k| (0..coords.len()).filter(|&h| hex_distance(coords[cells[k]], coords[h]) == 1).filter_map(|h| fixed[h]).collect())
            .collect();
        let clashes = |dealt: &[u8], k: usize| {
            touching[k].iter().filter(|&&j| tokens_clash(dealt[k], dealt[j])).count()
                + pinned[k].iter().filter(|&&f| tokens_clash(dealt[k], f)).count()
        };
        for _ in 0..DEAL_RESTARTS {
            dealt.shuffle(rng);
            for _ in 0..DEAL_SWAPS_PER_TOKEN * m {
                let bad: Vec<usize> = (0..m).filter(|&k| clashes(&dealt, k) > 0).collect();
                if bad.is_empty() {
                    for (&cell, &token) in cells.iter().zip(&dealt) {
                        numbers[cell] = Some(token);
                    }
                    return Ok(numbers);
                }
                let k = bad[rng.gen_range(0..bad.len())];
                let mut best: Vec<usize> = vec![];
                let mut best_score = usize::MAX;
                for j in 0..m {
                    if j == k || dealt[j] == dealt[k] {
                        continue;
                    }
                    dealt.swap(k, j);
                    let score = clashes(&dealt, k) + clashes(&dealt, j);
                    dealt.swap(k, j);
                    if score < best_score {
                        best_score = score;
                        best.clear();
                    }
                    if score == best_score {
                        best.push(j);
                    }
                }
                if best.is_empty() {
                    break;
                }
                let j = if rng.gen_range(0..10) == 0 { rng.gen_range(0..m) } else { best[rng.gen_range(0..best.len())] };
                dealt.swap(k, j);
            }
        }
        Err(MapError::TokenPlacementFailed { attempts: DEAL_RESTARTS })
    }

    #[test]
    fn dealing_with_counts_kept_up_to_date_deals_what_counting_afresh_dealt() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        // (map, hexes with a written-in token: they pin the hexes round them, hexes that have none: left out of the deal)
        let mut cases: Vec<(MapDef, Vec<(usize, u8)>)> = vec![];
        for &(id, _) in crate::builtin::BUILTIN_MAPS.iter() {
            cases.push((crate::builtin::builtin(id).unwrap().clone(), vec![]));
        }
        cases.push((crate::builtin::standard_def(), vec![(3, 6), (9, 8), (14, 5)]));
        cases.push((crate::builtin::earth_def(), vec![(10, 6), (11, 6), (30, 8), (31, 3), (50, 3)]));
        // Few different numbers on many hexes: a hard deal with plenty of swaps (and restarts, or failures).
        let mut hard = crate::builtin::standard_def();
        hard.token_pool = BTreeMap::from([(2, 3), (3, 3), (4, 3), (5, 3), (9, 3), (10, 3)]);
        hard.terrain_pool = BTreeMap::from([(Terrain::Forest, 18), (Terrain::Desert, 1)]);
        cases.push((hard, vec![]));

        let (mut dealt_ok, mut failed) = (0, 0);
        for (def, written) in cases {
            let coords: Vec<(i32, i32)> = def.hexes.iter().map(|h| (h.q, h.r)).collect();
            let geo = Geometry::build(coords.clone());
            // Written-in tokens go on the first hexes that would otherwise wait for one (never a clashing pair).
            let mut fixed: Vec<Option<u8>> = def.hexes.iter().map(|h| if let Slot::Fixed(v) = h.number { Some(v) } else { None }).collect();
            let mut waiting: Vec<usize> = (0..coords.len()).filter(|&i| fixed[i].is_none() && def.hexes[i].terrain != Slot::Fixed(Terrain::Desert)).collect();
            for &(skip, token) in &written {
                if let Some(&h) = waiting.get(skip.min(waiting.len().saturating_sub(1))) {
                    if !geo.hex_neighbors[h].iter().any(|g| fixed[g].map_or(false, |f| tokens_clash(token, f))) {
                        fixed[h] = Some(token);
                    }
                }
            }
            waiting.retain(|&i| fixed[i].is_none());
            // A pool for the waiting hexes: the numbers a standard game uses, cycled.
            const MIX: [u8; 10] = [2, 3, 3, 4, 4, 5, 5, 6, 6, 8];
            let tokens: Vec<u8> = (0..waiting.len()).map(|i| MIX[i % MIX.len()]).collect();
            for seed in 0..12u64 {
                let quick = deal_tokens(&mut StdRng::seed_from_u64(seed), &geo.hex_neighbors, &fixed, &waiting, &tokens, true);
                let slow = deal_tokens_counting_afresh(&mut StdRng::seed_from_u64(seed), &coords, &fixed, &waiting, &tokens);
                assert_eq!(quick, slow, "seed {seed} on a map of {} hexes", coords.len());
                if quick.is_ok() {
                    dealt_ok += 1;
                } else {
                    failed += 1;
                }
            }
        }
        assert!(dealt_ok > 20, "most deals work: {dealt_ok} did");
        assert_eq!(failed, 0, "every deal above can be spread out");

        // A deal that can't work (18 tokens that are all 6s and 8s on 19 hexes): both give up, after the same swaps.
        let coords: Vec<(i32, i32)> = crate::builtin::standard_def().hexes.iter().map(|h| (h.q, h.r)).collect();
        let geo = Geometry::build(coords.clone());
        let waiting: Vec<usize> = (1..coords.len()).collect();
        let tokens: Vec<u8> = (0..waiting.len()).map(|i| if i % 2 == 0 { 6 } else { 8 }).collect();
        let fixed = vec![None; coords.len()];
        for seed in 0..4u64 {
            let quick = deal_tokens(&mut StdRng::seed_from_u64(seed), &geo.hex_neighbors, &fixed, &waiting, &tokens, true);
            let slow = deal_tokens_counting_afresh(&mut StdRng::seed_from_u64(seed), &coords, &fixed, &waiting, &tokens);
            assert!(matches!(quick, Err(MapError::TokenPlacementFailed { .. })));
            assert_eq!(quick, slow);
        }
    }

    // ---- volcanoes and gold get the best available numbers ----

    /// The flower with the ring hex at (1, 0) written in as `terrain` (hex 1), five random hexes left,
    /// and `tokens` as the pool for the six numbered hexes.
    fn priority_flower(terrain: Terrain, tokens: [(u8, u32); 6]) -> MapDef {
        let mut d = flower();
        d.hexes[1].terrain = Slot::Fixed(terrain);
        d.terrain_pool = BTreeMap::from([(Terrain::Forest, 2), (Terrain::Hills, 2), (Terrain::Fields, 1)]);
        d.token_pool = BTreeMap::from(tokens);
        d
    }

    fn sorted_numbers(b: &Board) -> Vec<u8> {
        let mut nums: Vec<u8> = b.hexes.iter().filter_map(|h| h.number).collect();
        nums.sort();
        nums
    }

    #[test]
    fn volcano_and_gold_take_the_best_available_token_from_the_pool() {
        for terrain in [Terrain::Volcano, Terrain::Gold] {
            let d = priority_flower(terrain, [(3, 1), (4, 1), (8, 1), (9, 1), (10, 1), (11, 1)]);
            for _ in 0..100 {
                let b = build(&d).unwrap();
                assert_eq!(b.hexes[1].terrain, terrain);
                assert_eq!(b.hexes[1].number, Some(8));
                assert_eq!(sorted_numbers(&b), vec![3, 4, 8, 9, 10, 11], "the pool is used up exactly");
                assert_tokens_spread(&b);
            }

            // Without 6 or 8 in the pool, the best available is 5.
            let d = priority_flower(terrain, [(3, 1), (4, 1), (5, 1), (9, 1), (10, 1), (11, 1)]);
            for _ in 0..100 {
                let b = build(&d).unwrap();
                assert_eq!(b.hexes[1].number, Some(5), "{terrain:?} should get 5 when 6/8 are absent");
                assert_eq!(sorted_numbers(&b), vec![3, 4, 5, 9, 10, 11]);
                assert_tokens_spread(&b);
            }
        }
    }

    #[test]
    fn priority_hexes_start_with_6_and_alternate_6_8_then_5_9_and_so_on() {
        // 10 non-touching priority hexes with one of every token 2..=12 (except 7) and spreading off:
        // must deal strictly in order: 6, 8, 5, 9, 4, 10, 3, 11, 2, 12.
        let mut d = flower();
        d.hexes = (0..11).map(|i| HexDef::at(i * 2, 0)).collect();
        d.hexes[0].terrain = Slot::Fixed(Terrain::Desert);
        for i in 1..11 {
            d.hexes[i].terrain = Slot::Fixed(if i % 2 == 1 { Terrain::Gold } else { Terrain::Volcano });
        }
        d.terrain_pool.clear();
        d.token_pool = BTreeMap::from([
            (2, 1), (3, 1), (4, 1), (5, 1), (6, 1), (8, 1), (9, 1), (10, 1), (11, 1), (12, 1),
        ]);
        for _ in 0..30 {
            let b = build(&d).unwrap();
            let mut nums: Vec<u8> = b.hexes[1..].iter().filter_map(|h| h.number).collect();
            nums.sort();
            assert_eq!(nums, vec![2, 3, 4, 5, 6, 8, 9, 10, 11, 12]);
        }

        // Multiple 6s and 8s: alternating 6, 8, 6, 8, then 5, 9 on 6 non-touching priority hexes.
        let mut d = flower();
        d.hexes = (0..9).map(|i| HexDef::at(i * 2, 0)).collect();
        d.hexes[0].terrain = Slot::Fixed(Terrain::Desert);
        for i in 1..7 {
            d.hexes[i].terrain = Slot::Fixed(if i % 2 == 1 { Terrain::Gold } else { Terrain::Volcano });
        }
        d.hexes[7].terrain = Slot::Fixed(Terrain::Forest);
        d.hexes[8].terrain = Slot::Fixed(Terrain::Hills);
        d.terrain_pool.clear();
        d.token_pool = BTreeMap::from([(6, 2), (8, 2), (5, 2), (9, 2)]);
        for _ in 0..50 {
            let b = build(&d).unwrap();
            let mut p_nums: Vec<u8> = b.hexes[1..7].iter().filter_map(|h| h.number).collect();
            p_nums.sort();
            assert_eq!(p_nums, vec![5, 6, 6, 8, 8, 9], "alternated 6,8,6,8,5,9: {p_nums:?}");
            let mut rest_nums: Vec<u8> = b.hexes[7..9].iter().filter_map(|h| h.number).collect();
            rest_nums.sort();
            assert_eq!(rest_nums, vec![5, 9]);
        }

        // Alternates within a tier even when multiple copies of the first number exist:
        // with two 5s and two 9s for two priority hexes (plus two forests), priority hexes get 5 and 9, not 5 and 5.
        d.hexes = (0..5).map(|i| HexDef::at(i * 2, 0)).collect();
        d.hexes[0].terrain = Slot::Fixed(Terrain::Desert);
        d.hexes[1].terrain = Slot::Fixed(Terrain::Gold);
        d.hexes[2].terrain = Slot::Fixed(Terrain::Volcano);
        d.hexes[3].terrain = Slot::Fixed(Terrain::Forest);
        d.hexes[4].terrain = Slot::Fixed(Terrain::Hills);
        d.token_pool = BTreeMap::from([(5, 2), (9, 2)]);
        for _ in 0..50 {
            let b = build(&d).unwrap();
            let mut p_nums: Vec<u8> = b.hexes[1..3].iter().filter_map(|h| h.number).collect();
            p_nums.sort();
            assert_eq!(p_nums, vec![5, 9], "must alternate 5 and 9 rather than taking two 5s: {p_nums:?}");
        }
    }

    #[test]
    fn a_single_priority_hex_starts_with_6_when_both_6_and_8_are_available() {
        for terrain in [Terrain::Volcano, Terrain::Gold] {
            let d = priority_flower(terrain, [(3, 1), (4, 1), (6, 1), (8, 1), (10, 1), (11, 1)]);
            for _ in 0..50 {
                let b = build(&d).unwrap();
                assert_eq!(b.hexes[1].number, Some(6), "starts with 6 before 8");
                assert_tokens_spread(&b);
            }
        }
    }

    #[test]
    fn a_number_written_on_a_volcano_or_gold_is_kept() {
        for terrain in [Terrain::Volcano, Terrain::Gold] {
            let mut d = priority_flower(terrain, [(3, 1), (4, 1), (9, 1), (10, 1), (11, 1), (2, 0)]);
            d.token_pool.remove(&2);
            d.hexes[1].number = Slot::Fixed(8);
            for _ in 0..50 {
                let b = build(&d).unwrap();
                assert_eq!(b.hexes[1].number, Some(8));
                assert_eq!(sorted_numbers(&b), vec![3, 4, 8, 9, 10, 11]);
            }
            // A 5 written on a volcano or gold is kept as-is.
            d.hexes[1].number = Slot::Fixed(5);
            for _ in 0..50 {
                let b = build(&d).unwrap();
                assert_eq!(b.hexes[1].number, Some(5), "a written number is kept on {terrain:?}");
                let mut others: Vec<u8> = b.hexes.iter().enumerate().filter(|&(i, _)| i != 1).filter_map(|(_, h)| h.number).collect();
                others.sort();
                assert_eq!(others, vec![3, 4, 9, 10, 11]);
            }
        }
    }

    #[test]
    fn priority_hexes_from_the_terrain_pool_get_the_best_tokens() {
        for terrain in [Terrain::Volcano, Terrain::Gold] {
            // With 6 and 8 in the pool: both get 6 and 8.
            let mut d = flower();
            d.terrain_pool = BTreeMap::from([(terrain, 2), (Terrain::Forest, 2), (Terrain::Hills, 2)]);
            d.token_pool = BTreeMap::from([(3, 1), (6, 1), (8, 1), (9, 1), (10, 1), (11, 1)]);
            for _ in 0..100 {
                let b = build(&d).unwrap();
                let mut nums: Vec<u8> = b.hexes.iter().filter(|h| h.terrain == terrain).filter_map(|h| h.number).collect();
                nums.sort();
                assert_eq!(nums, vec![6, 8], "{terrain:?} got {nums:?}");
                assert_tokens_spread(&b);
            }
            // Without 6 or 8: the best available are 5 and 9.
            let mut d = flower();
            d.terrain_pool = BTreeMap::from([(terrain, 2), (Terrain::Forest, 2), (Terrain::Hills, 2)]);
            d.token_pool = BTreeMap::from([(3, 1), (4, 1), (5, 1), (9, 1), (10, 1), (11, 1)]);
            for _ in 0..100 {
                let b = build(&d).unwrap();
                let mut nums: Vec<u8> = b.hexes.iter().filter(|h| h.terrain == terrain).filter_map(|h| h.number).collect();
                nums.sort();
                assert_eq!(nums, vec![5, 9], "{terrain:?} get the best available: {nums:?}");
                assert_tokens_spread(&b);
            }
        }
    }

    #[test]
    fn a_volcano_or_gold_from_the_terrain_pool_may_take_a_6_written_onto_a_hex() {
        let mut d = flower();
        d.hexes[1].number = Slot::Fixed(6);
        d.terrain_pool = BTreeMap::from([(Terrain::Volcano, 1), (Terrain::Forest, 3), (Terrain::Hills, 2)]);
        d.token_pool = BTreeMap::from([(3, 1), (4, 1), (5, 1), (9, 1), (10, 1)]);
        for _ in 0..200 {
            let b = build(&d).unwrap();
            assert_eq!(b.hexes[1].number, Some(6));
            let v: Vec<usize> = (0..b.hexes.len()).filter(|&i| b.hexes[i].terrain == Terrain::Volcano).collect();
            assert_eq!(v.len(), 1);
            // Either it landed on hex 1 (keeping 6) or on another hex (getting 5, the best in the pool).
            assert!(matches!(b.hexes[v[0]].number, Some(6) | Some(5)));
            assert_tokens_spread(&b);
        }
    }

    #[test]
    fn adjacent_priority_hexes_fall_back_to_next_best_non_clashing_number() {
        // Two adjacent written-in priority hexes (hexes 1 and 2 touch): one gets 6, the other falls back to 5.
        for (t1, t2) in [(Terrain::Volcano, Terrain::Volcano), (Terrain::Gold, Terrain::Gold), (Terrain::Volcano, Terrain::Gold)] {
            let mut d = priority_flower(t1, [(4, 1), (5, 1), (6, 1), (8, 1), (9, 1), (10, 1)]);
            d.hexes[2].terrain = Slot::Fixed(t2);
            d.terrain_pool = BTreeMap::from([(Terrain::Forest, 2), (Terrain::Hills, 2)]);
            for _ in 0..100 {
                let b = build(&d).unwrap();
                let mut pair = [b.hexes[1].number.unwrap(), b.hexes[2].number.unwrap()];
                pair.sort();
                assert_eq!(pair, [5, 6], "adjacent ({t1:?}, {t2:?}) got {pair:?}");
                assert_tokens_spread(&b);
            }
        }

        // A priority hex beside a written-in 6 falls back to 5.
        let mut d = priority_flower(Terrain::Gold, [(3, 1), (4, 1), (5, 1), (8, 1), (9, 1), (10, 1)]);
        d.hexes[2].number = Slot::Fixed(6);
        d.token_pool = BTreeMap::from([(3, 1), (4, 1), (5, 1), (8, 1), (9, 1)]);
        for _ in 0..50 {
            let b = build(&d).unwrap();
            assert_eq!(b.hexes[1].number, Some(5));
            assert_eq!(b.hexes[2].number, Some(6));
            assert_tokens_spread(&b);
        }

        // Four gold/volcano hexes on the 6-hex ring (more than can hold 6/8 without touching) still succeed!
        let mut d = flower();
        d.terrain_pool = BTreeMap::from([(Terrain::Volcano, 2), (Terrain::Gold, 2), (Terrain::Forest, 2)]);
        d.token_pool = BTreeMap::from([(6, 1), (8, 1), (5, 1), (9, 1), (4, 1), (10, 1)]);
        for _ in 0..100 {
            let b = build(&d).unwrap();
            assert_tokens_spread(&b);
            let mut nums: Vec<u8> = b.hexes.iter().filter(|h| h.terrain.gives_free_pick()).filter_map(|h| h.number).collect();
            nums.sort();
            assert_eq!(nums, vec![5, 6, 8, 9], "4 priority hexes got the top 4 numbers: {nums:?}");
        }
    }
}
