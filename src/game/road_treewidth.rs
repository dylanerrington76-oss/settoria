//! The longest road of a big road network, by dynamic programming over a tree decomposition.
//!
//! `Game::longest_road_dfs` tries every trail in the network, which is fine for the 15 roads of a standard game and
//! hopeless for 40 or more roads packed together. `Game::longest_road` therefore hands networks of games with
//! `Settings::max_roads >= TREEWIDTH_MIN_ROADS` to `longest_trail` here, whose running time grows with the number of roads
//! but only exponentially in the *width* of the network (how tangled it is), and a road network on a hex board is thin.
//!
//! ## What is being solved
//!
//! A road is a **trail**: a walk along the player's roads that uses no road twice (it may cross itself). A set of
//! roads can be walked as one trail exactly when it is connected and has 0 or 2 corners where an odd number of its
//! roads meet (Euler). So the longest trail is the largest such set of roads.
//!
//! An opponent's settlement or city stops a trail that *arrives* at its corner, but not one that starts there. That
//! is the same as cutting the corner into one separate end-point for each road that touches it: a trail may start or
//! end at such a point and can never continue through it. `longest_trail` does exactly that before anything else, so
//! the search never has to know about buildings.
//!
//! ## How
//!
//! 1. Cut the blocked corners apart and split the network into its connected pieces; only the best piece counts.
//! 2. For each piece, eliminate corners one at a time (always the one that adds the fewest new links between its
//!    neighbours). The corner and the neighbours it still had form its **bag**; the bags, joined at the first neighbour
//!    to be eliminated, are the tree decomposition. Its width is the biggest bag minus one.
//! 3. Walk the tree from the leaves up. Each bag keeps a table: for every way the chosen roads below it can touch the
//!    bag's corners, the most roads that can be chosen. A way is, per corner, "no chosen road", "odd number" or "even
//!    number" of chosen roads, which corners are already linked to each other through chosen roads, and how many odd
//!    corners were left behind in earlier bags (at most 2 are allowed in all).
//!    - a bag starts with the empty choice,
//!    - **join** merges the tables of the bags below it (their roads are different roads, so counts add and parities
//!      add up; links are merged). Each table is split by how many odd corners it has left behind, so a pair of states
//!      that would leave more than 2 behind is never even looked at,
//!    - **introduce** decides, for each road that belongs to the bag, whether it is chosen,
//!    - **forget** drops the bag's own corner, which is final from then on. If it was the last corner of its
//!      linked group, that group can't grow any more: the choice is complete, and is a trail if everything chosen is in
//!      that group and no more than 2 corners are odd. That is a candidate for the answer; anything else is dropped.

use rustc_hash::FxHashMap;

/// The widest bag the search accepts (corners). A road network that needs a bigger one is not worth the table sizes: the
/// caller falls back to the plain search. (A network of 50 roads on a hex board never gets near this.)
pub(super) const MAX_BAG: usize = 16;

/// How many odd corners a trail may have in all (its two ends), and so how many a state may have left behind.
const MAX_ODD_GONE: usize = 2;

/// The longest trail in the network made of `edges` (each a pair of corner numbers; the numbers can be anything), where a
/// trail can't continue through a corner for which `blocked` is true. `None` if the network is too tangled for
/// `MAX_BAG`, in which case the caller must search some other way.
pub(super) fn longest_trail(edges: &[(usize, usize)], blocked: &dyn Fn(usize) -> bool) -> Option<usize> {
    // Number the corners 0, 1, 2...; a blocked corner becomes one fresh end-point for each road that reaches it.
    let mut local: FxHashMap<usize, usize> = FxHashMap::default();
    let mut corners = 0;
    let mut fresh = || {
        corners += 1;
        corners - 1
    };
    let mut roads: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    for &(a, b) in edges {
        let mut end = |v: usize| -> usize {
            if blocked(v) {
                fresh()
            } else {
                *local.entry(v).or_insert_with(&mut fresh)
            }
        };
        let (x, y) = (end(a), end(b));
        roads.push((x, y));
    }

    // The connected pieces, biggest first: a piece with no more roads than the best trail so far can't improve it.
    let mut pieces = connected_pieces(corners, &roads);
    pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let mut best = 0;
    for piece in pieces {
        if piece.len() <= best {
            break;
        }
        best = best.max(piece_longest_trail(&piece)?);
    }
    Some(best)
}

/// Group `roads` (pairs of corners below `corners`) by the connected piece they are in.
fn connected_pieces(corners: usize, roads: &[(usize, usize)]) -> Vec<Vec<(usize, usize)>> {
    fn find(parent: &mut [usize], mut v: usize) -> usize {
        while parent[v] != v {
            parent[v] = parent[parent[v]];
            v = parent[v];
        }
        v
    }
    let mut parent: Vec<usize> = (0..corners).collect();
    for &(a, b) in roads {
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        parent[ra] = rb;
    }
    let mut by_root: FxHashMap<usize, Vec<(usize, usize)>> = FxHashMap::default();
    for &(a, b) in roads {
        by_root.entry(find(&mut parent, a)).or_default().push((a, b));
    }
    by_root.into_values().collect()
}

/// The longest trail of one connected piece (so there is a single tree, and a single root).
fn piece_longest_trail(piece: &[(usize, usize)]) -> Option<usize> {
    // Dense corner numbers 0..k within the piece.
    let mut dense: FxHashMap<usize, usize> = FxHashMap::default();
    for &(a, b) in piece {
        for v in [a, b] {
            let next = dense.len();
            dense.entry(v).or_insert(next);
        }
    }
    let k = dense.len();
    let roads: Vec<(usize, usize)> = piece.iter().map(|&(a, b)| (dense[&a], dense[&b])).collect();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); k];
    for &(a, b) in &roads {
        insert_sorted(&mut adj[a], b);
        insert_sorted(&mut adj[b], a);
    }

    let tree = decompose(adj)?;

    // Each road goes to the bag of whichever of its corners is eliminated first (the other is in that bag too).
    let mut roads_of: Vec<Vec<(usize, usize)>> = vec![Vec::new(); k];
    for &(a, b) in &roads {
        roads_of[tree.pos[a].min(tree.pos[b])].push((a, b));
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); k];
    for (i, parent) in tree.parent.iter().enumerate() {
        if let Some(p) = parent {
            children[*p].push(i);
        }
    }

    let mut best = 0;
    let mut tables: Vec<Option<Table>> = (0..k).map(|_| None).collect();
    // Children are eliminated before their parents, so going through the order sees every child's table first.
    for i in 0..k {
        let mut scope: Vec<usize> = tree.higher[i].clone();
        scope.push(tree.order[i]);
        scope.sort_unstable();
        let mut table = Table::empty(scope);
        for &c in &children[i] {
            let child = tables[c].take().expect("a child is done before its parent");
            table = table.join(&child.lift(&table.scope));
        }
        for &(a, b) in &roads_of[i] {
            table = table.introduce(a, b);
        }
        table = table.forget(tree.order[i], &mut best);
        tables[i] = Some(table);
    }
    Some(best)
}

/// A tree decomposition from an elimination order.
struct Decomposition {
    /// The corners in the order they are eliminated.
    order: Vec<usize>,
    /// `pos[v]`: where corner `v` is in `order`.
    pos: Vec<usize>,
    /// `higher[i]`: the corners still not eliminated that corner `order[i]` was linked to when its turn came. With
    /// `order[i]` itself, the bag of node `i`.
    higher: Vec<Vec<usize>>,
    /// `parent[i]`: the node of the first of `higher[i]` to be eliminated, `None` at the root.
    parent: Vec<Option<usize>>,
}

/// Put `v` into the sorted list `set`, unless it is in it already.
fn insert_sorted(set: &mut Vec<usize>, v: usize) {
    if let Err(at) = set.binary_search(&v) {
        set.insert(at, v);
    }
}

/// Take `v` out of the sorted list `set`, if it is in it.
fn remove_sorted(set: &mut Vec<usize>, v: usize) {
    if let Ok(at) = set.binary_search(&v) {
        set.remove(at);
    }
}

/// Eliminate the corners of `adj` one by one, each time the one whose elimination links the fewest of its neighbours that
/// weren't linked before (fewest neighbours on a tie). `None` if a bag would have more than `MAX_BAG` corners.
///
/// `adj[v]` is the sorted list of the corners linked to `v`. A bag has a handful of corners, so a sorted `Vec` (searched
/// in place, never copied to look at it) is quicker than a tree of single entries.
fn decompose(mut adj: Vec<Vec<usize>>) -> Option<Decomposition> {
    let k = adj.len();
    let mut alive = vec![true; k];
    let (mut order, mut higher) = (Vec::with_capacity(k), Vec::with_capacity(k));
    let mut pos = vec![0; k];
    for step in 0..k {
        let v = (0..k)
            .filter(|&v| alive[v])
            .min_by_key(|&v| {
                let nb = &adj[v];
                let missing = nb
                    .iter()
                    .enumerate()
                    .map(|(i, &a)| nb[i + 1..].iter().filter(|&&b| adj[a].binary_search(&b).is_err()).count())
                    .sum::<usize>();
                (missing, nb.len(), v)
            })
            .expect("a corner is left");
        // `v` is leaving, so its list is not needed again: take it rather than copy it.
        let nb = std::mem::take(&mut adj[v]);
        if nb.len() + 1 > MAX_BAG {
            return None;
        }
        for (i, &a) in nb.iter().enumerate() {
            remove_sorted(&mut adj[a], v);
            for &b in &nb[i + 1..] {
                insert_sorted(&mut adj[a], b);
                insert_sorted(&mut adj[b], a);
            }
        }
        alive[v] = false;
        pos[v] = step;
        order.push(v);
        higher.push(nb);
    }
    let parent = higher.iter().map(|nb| nb.iter().map(|&u| pos[u]).min()).collect();
    Some(Decomposition { order, pos, higher, parent })
}

/// One corner of a bag, as a byte: the low 2 bits say how many chosen roads end there (`NONE`, `ODD`, or `EVEN` for an
/// even number above 0), the rest is the number of the group of corners it is linked to (1 and up; 0 with `NONE`).
type Cell = u8;
const NONE: u8 = 0;
const ODD: u8 = 1;
const EVEN: u8 = 2;

fn degree(c: Cell) -> u8 {
    c & 3
}

fn group(c: Cell) -> usize {
    usize::from(c >> 2)
}

/// What the chosen roads below a bag look like from the bag.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct State {
    /// One cell for each corner of the bag, in the order of `Table::scope`; unused cells are 0. The groups are numbered
    /// in the order they first appear, so equal situations are equal states.
    cells: [Cell; MAX_BAG],
    /// How many odd corners were forgotten so far.
    odd_gone: u8,
}

impl State {
    const EMPTY: State = State { cells: [0; MAX_BAG], odd_gone: 0 };

    /// Number the groups in the order they first appear, and clear the cells of corners without chosen roads.
    fn canonical(mut self, len: usize) -> State {
        let mut new = [0u8; 64];
        let mut next = 0;
        for c in &mut self.cells[..len] {
            if degree(*c) == NONE {
                *c = 0;
                continue;
            }
            let old = group(*c);
            if new[old] == 0 {
                next += 1;
                new[old] = next;
            }
            *c = (new[old] << 2) | degree(*c);
        }
        self
    }
}

/// The best count for each state of one bag.
struct Table {
    /// The corners of the bag, in increasing order.
    scope: Vec<usize>,
    best: FxHashMap<State, u32>,
}

/// A state table with room for `n` states.
fn states_with_capacity(n: usize) -> FxHashMap<State, u32> {
    FxHashMap::with_capacity_and_hasher(n, Default::default())
}

/// Keep the larger count for a state.
fn keep_max(best: &mut FxHashMap<State, u32>, state: State, roads: u32) {
    let slot = best.entry(state).or_insert(0);
    *slot = (*slot).max(roads);
}

/// The representative of `i`'s group in the union-find `link` that `Table::join` builds (path halving on the way up).
fn root(link: &mut [usize], mut i: usize) -> usize {
    while link[i] != i {
        link[i] = link[link[i]];
        i = link[i];
    }
    i
}

impl Table {
    /// The table of a bag with nothing chosen.
    fn empty(scope: Vec<usize>) -> Table {
        let mut best = states_with_capacity(1);
        best.insert(State::EMPTY, 0);
        Table { scope, best }
    }

    /// The states and their counts, in one list for each number of odd corners left behind (`odd_gone` 0, 1 and 2). A state
    /// with more has been dropped from every table already, so there is none to put anywhere.
    fn by_odd_gone(&self) -> [Vec<(&State, u32)>; MAX_ODD_GONE + 1] {
        let mut buckets: [Vec<(&State, u32)>; MAX_ODD_GONE + 1] = Default::default();
        for (state, &roads) in &self.best {
            buckets[usize::from(state.odd_gone)].push((state, roads));
        }
        buckets
    }

    fn index(&self, corner: usize) -> usize {
        self.scope.binary_search(&corner).expect("the corner is in the bag")
    }

    /// The same table seen from a bag with more corners (`scope`, a superset), whose new corners have no chosen roads.
    fn lift(&self, scope: &[usize]) -> Table {
        let at: Vec<Option<usize>> = scope.iter().map(|c| self.scope.binary_search(c).ok()).collect();
        let mut best = states_with_capacity(self.best.len());
        for (state, &roads) in &self.best {
            let mut lifted = State { cells: [0; MAX_BAG], odd_gone: state.odd_gone };
            for (j, from) in at.iter().enumerate() {
                if let Some(i) = from {
                    lifted.cells[j] = state.cells[*i];
                }
            }
            keep_max(&mut best, lifted.canonical(scope.len()), roads);
        }
        Table { scope: scope.to_vec(), best }
    }

    /// Both tables are of the same bag; their chosen roads are different roads.
    fn join(&self, other: &Table) -> Table {
        let len = self.scope.len();
        let mut best = states_with_capacity(self.best.len().max(other.best.len()));
        // Pair the states by how many odd corners each has left behind: a pair is only worth joining when they add up to
        // `MAX_ODD_GONE` or fewer, so the buckets that can't are skipped whole instead of being tested pair by pair.
        let (left, right) = (self.by_odd_gone(), other.by_odd_gone());
        for (odd_a, bucket_a) in left.iter().enumerate() {
            for (odd_b, bucket_b) in right.iter().enumerate().take(MAX_ODD_GONE + 1 - odd_a) {
                let odd_gone = (odd_a + odd_b) as u8;
                for &(a, roads_a) in bucket_a {
                    for &(b, roads_b) in bucket_b {
                        // Groups of `a` are 0..len and groups of `b` are len..2*len; a corner chosen on both sides ties its
                        // group of `a` to its group of `b`.
                        let mut link: [usize; 2 * MAX_BAG + 2] = std::array::from_fn(|i| i);
                        for j in 0..len {
                            if degree(a.cells[j]) != NONE && degree(b.cells[j]) != NONE {
                                let (x, y) = (root(&mut link, group(a.cells[j])), root(&mut link, MAX_BAG + 1 + group(b.cells[j])));
                                link[x] = y;
                            }
                        }
                        let mut joined = State { cells: [0; MAX_BAG], odd_gone };
                        for j in 0..len {
                            let (ca, cb) = (a.cells[j], b.cells[j]);
                            joined.cells[j] = match (degree(ca), degree(cb)) {
                                (NONE, NONE) => 0,
                                (NONE, _) => ((root(&mut link, MAX_BAG + 1 + group(cb)) as u8) << 2) | degree(cb),
                                (_, NONE) => ((root(&mut link, group(ca)) as u8) << 2) | degree(ca),
                                (da, db) => {
                                    let parity = if (da == ODD) != (db == ODD) { ODD } else { EVEN };
                                    ((root(&mut link, group(ca)) as u8) << 2) | parity
                                }
                            };
                        }
                        keep_max(&mut best, joined.canonical(len), roads_a + roads_b);
                    }
                }
            }
        }
        Table { scope: self.scope.clone(), best }
    }

    /// Decide for the road between corners `a` and `b` of the bag: not chosen, or chosen.
    fn introduce(&self, a: usize, b: usize) -> Table {
        let (ia, ib) = (self.index(a), self.index(b));
        let mut best = states_with_capacity(self.best.len() * 2);
        for (state, &roads) in &self.best {
            keep_max(&mut best, *state, roads);

            let mut chosen = *state;
            let (ca, cb) = (state.cells[ia], state.cells[ib]);
            let flip = |c: Cell| if degree(c) == ODD { EVEN } else { ODD };
            // The road ties the two corners together: they and everything linked to either now form one group.
            let (ga, gb) = (group(ca), group(cb));
            let tie = match (degree(ca), degree(cb)) {
                (NONE, NONE) => MAX_BAG + 1, // a group of their own
                (NONE, _) => gb,
                (_, NONE) => ga,
                _ => ga,
            };
            for c in &mut chosen.cells[..self.scope.len()] {
                if degree(*c) != NONE && (group(*c) == ga && degree(ca) != NONE || group(*c) == gb && degree(cb) != NONE) {
                    *c = ((tie as u8) << 2) | degree(*c);
                }
            }
            chosen.cells[ia] = ((tie as u8) << 2) | flip(ca);
            chosen.cells[ib] = ((tie as u8) << 2) | flip(cb);
            keep_max(&mut best, chosen.canonical(self.scope.len()), roads + 1);
        }
        Table { scope: self.scope.clone(), best }
    }

    /// Take `corner`, whose roads are all decided now, out of the bag. A choice whose group ends with it is complete:
    /// it is recorded in `answer` if it is a trail, and dropped from the table either way, because nothing may be added
    /// to it any more.
    fn forget(&self, corner: usize, answer: &mut usize) -> Table {
        let at = self.index(corner);
        let len = self.scope.len();
        let mut scope = self.scope.clone();
        scope.remove(at);
        let mut best = states_with_capacity(self.best.len());
        for (state, &roads) in &self.best {
            let cell = state.cells[at];
            let mut odd_gone = state.odd_gone;
            if degree(cell) != NONE {
                odd_gone += u8::from(degree(cell) == ODD);
                if usize::from(odd_gone) > MAX_ODD_GONE {
                    continue;
                }
                let linked = (0..len).any(|j| j != at && degree(state.cells[j]) != NONE && group(state.cells[j]) == group(cell));
                if !linked {
                    // The group is complete. It is the whole choice only if nothing else was chosen.
                    if (0..len).all(|j| j == at || degree(state.cells[j]) == NONE) {
                        *answer = (*answer).max(roads as usize);
                    }
                    continue;
                }
            }
            let mut shorter = State { cells: [0; MAX_BAG], odd_gone };
            for (to, from) in (0..len).filter(|&j| j != at).enumerate() {
                shorter.cells[to] = state.cells[from];
            }
            keep_max(&mut best, shorter.canonical(len - 1), roads);
        }
        Table { scope, best }
    }
}
