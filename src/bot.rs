//! Computer players ("bots") for a table that is short of people.
//!
//! A bot sees the game as a player at its seat would: its own hand and development cards, and for everyone else
//! only what is public (card counts, points, buildings). Every time it has something to do, it lists the moves
//! that are legal right now, gives each one a single number and takes the highest. Ties are broken at random.
//! Points and production dominate:
//!
//! ```text
//! score = points_gained * 100 + production_gained * 10 + small bonuses
//! ```
//!
//! `production_gained` is counted in pips (a 6 or 8 is five pips, a 2 or 12 one), and a pip is worth `PIP`, so a
//! spot's production is already in the same units as a point. Everything below is in those units; the constants
//! at the top are the knobs.
//!
//! | Move | Score |
//! |---|---|
//! | Settlement | `settlement_points * 100` + the spot (its pips, a bonus for each resource the bot doesn't produce yet, a bonus for a harbour that matches something it produces), and the Harbourmaster card's points if a settlement on this harbour would take it |
//! | City | `(city_points - settlement_points) * 100` + the spot's pips (a city doubles production), and the Harbourmaster card's points if the upgrade would take it |
//! | City wall | `100` + a quarter of the spot's pips (the robber can't touch a walled city) |
//! | Road, bridge | the best vertex it newly unlocks, discounted by how many more roads that vertex is away; kept low while a settlement can already be built |
//! | Development card | a mid-range baseline, raised when the bot holds spare ore, grain and wool and nothing else is affordable |
//! | Development card for a diamond | the development card's best score: a diamond is spent on nothing else, so it is exchanged whenever the deck has a card |
//! | Bank trade | only if it leads to a build the bot can afford this turn; a share of what that build is worth |
//! | Robber | the opponent pips on a hex, doubled for cities and weighted toward the public-points leader; a heavy penalty for the bot's own buildings |
//! | Steal | the victim with the most cards, then the most public points |
//! | Discard, volcano, gold or ranch pick | keep, or take, what completes the bot's current target (its best build, affordable or not) |
//! | End turn | 0, so the bot ends its turn when nothing scores above it |
//!
//! The spec above is silent about playing development cards and about player-to-player trades, so:
//! knights, Road Building, Year of Plenty and Monopoly are scored in the same units (see `Mind::play_dev_cards`),
//! and a bot never proposes a trade and declines every offer it is sent.
//!
//! In the Special Build Phase (`Settings::special_build`) a bot has a short mini-turn in which it may only build or buy
//! a development card with the cards it holds: it scores the builds it can pay for as above, never trades (not even with
//! the bank) or plays a card, and ends its mini-turn when nothing scores above 0.
//!
//! A bot is also held to `MAX_ACTIONS_PER_TURN` actions in a turn; after that it ends its turn, so a move that
//! scores badly can never keep it busy for ever.
//!
//! In Speed mode (`Settings::speed`) there are no turns: while the table is open every bot builds, trades with the bank
//! and plays cards whenever something scores above nothing, and just waits otherwise. The limit counts the actions
//! between two rolls, and the driver gives the bots their moves in turn, so none of them is starved by another.
//!
//! `choose` is the whole brain: it looks at a `Game` and says what one seat would do. `Driver` is what the
//! server runs: it gives the bots turns at a human pace, applies their moves, and counts their actions.

use crate::terrain::Trigger;
use crate::board::dice_ways;
use crate::game::{Action, Game, Phase, Reply, COST_BRIDGE, COST_CITY, COST_DEV, COST_ROAD, COST_SETTLEMENT, COST_WALL, HARBOURMASTER_MIN, HARBOURMASTER_POINTS, WALL_POINTS};
use crate::types::{ByResource, DevCard, PlayerId, Res, Resource};
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Most actions a bot takes in one turn (the roll counts) before its turn is ended for it.
pub const MAX_ACTIONS_PER_TURN: u32 = 15;

/// A point, and a pip of production, in score units.
const POINT: i32 = 100;
const PIP: i32 = 21;

/// Small bonuses for a settlement spot.
const NEW_RESOURCE_BONUS: i32 = 49;
const HARBOUR_MATCH_BONUS: i32 = 19;
const HARBOUR_ANY_BONUS: i32 = 30;

/// A road shows its value as the best vertex it unlocks: half that spot's score if it can be settled as soon as the
/// road is built, a quarter if one more road is needed first, an eighth if two more are.
const ROAD_LOOKAHEAD: usize = 2;
/// While a settlement can already be built, a road is only worth a quarter of that.
const ROAD_WHEN_SETTLING_DIVISOR: i32 = 8;

/// A development card is worth the baseline; with ore, grain and wool to spare it is worth more, and more again if
/// nothing else the bot wants is affordable.
const DEV_BASE: i32 = 108;
const DEV_SPARE_BONUS: i32 = 67;
const DEV_IDLE_BONUS: i32 = 7;

/// Rolling the dice. A knight played first has to be worth more than this to go before it.
const ROLL_SCORE: i32 = 98;
/// A knight is worth a little even with nothing to rob, because it counts toward Largest Army.
const KNIGHT_BASE: i32 = 43;
/// An Alchemist (which names the dice instead of rolling them) is only played when its best number beats the
/// average roll by at least this much, in half cards, and then is worth `ALCHEMIST_GAIN_SCORE` for each half card of
/// the difference on top of `ROLL_SCORE`, so it goes before the roll.
const ALCHEMIST_MIN_GAIN: i32 = 2;
const ALCHEMIST_GAIN_SCORE: i32 = 5;

/// A bank trade is worth this many tenths of the build it makes affordable, and only for a build worth at least
/// `TRADE_MIN_TARGET`, so cards are never swapped away for a road that goes nowhere.
const TRADE_SHARE_TENTHS: i32 = 2;
const TRADE_MIN_TARGET: i32 = 16;

/// What a Year of Plenty that completes a build is worth, in tenths of that build.
const PLENTY_SHARE_TENTHS: i32 = 5;
/// Cheapest Monopoly (in expected cards, times ten) the bot bothers to play, and Road Building (in road value).
const MONOPOLY_MIN: i32 = 56;
const ROAD_BUILDING_MIN: i32 = 17;

/// A city wall is worth its point, plus this fraction (one over it) of the city's production for keeping the robber off.
const WALL_PRODUCTION_DIVISOR: i32 = 4;

/// Moving the robber onto a hex that holds one of the bot's own buildings costs this much, per building.
const OWN_HEX_PENALTY: i32 = 1000;

/// How long a bot takes over a move, so people can follow what it does.
const THINK_MS_MIN: u64 = 450;
const THINK_MS_MAX: u64 = 900;
/// How long the bots keep still after a move the rules refused (which should never happen).
const REFUSED_PAUSE: Duration = Duration::from_secs(2);

/// Tunable heuristic weights for a bot. `POINT` (100) stays fixed as the scale anchor, and
/// `OWN_HEX_PENALTY` (1000) stays fixed as a guard against robbing the bot's own buildings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotWeights {
    pub pip: i32,
    pub new_resource_bonus: i32,
    pub harbour_match_bonus: i32,
    pub harbour_any_bonus: i32,
    pub road_lookahead: usize,
    pub road_when_settling_divisor: i32,
    pub dev_base: i32,
    pub dev_spare_bonus: i32,
    pub dev_idle_bonus: i32,
    pub roll_score: i32,
    pub knight_base: i32,
    pub alchemist_min_gain: i32,
    pub alchemist_gain_score: i32,
    pub trade_share_tenths: i32,
    pub trade_min_target: i32,
    pub plenty_share_tenths: i32,
    pub monopoly_min: i32,
    pub road_building_min: i32,
}

impl BotWeights {
    pub const DEFAULT: BotWeights = BotWeights {
        pip: PIP,
        new_resource_bonus: NEW_RESOURCE_BONUS,
        harbour_match_bonus: HARBOUR_MATCH_BONUS,
        harbour_any_bonus: HARBOUR_ANY_BONUS,
        road_lookahead: ROAD_LOOKAHEAD,
        road_when_settling_divisor: ROAD_WHEN_SETTLING_DIVISOR,
        dev_base: DEV_BASE,
        dev_spare_bonus: DEV_SPARE_BONUS,
        dev_idle_bonus: DEV_IDLE_BONUS,
        roll_score: ROLL_SCORE,
        knight_base: KNIGHT_BASE,
        alchemist_min_gain: ALCHEMIST_MIN_GAIN,
        alchemist_gain_score: ALCHEMIST_GAIN_SCORE,
        trade_share_tenths: TRADE_SHARE_TENTHS,
        trade_min_target: TRADE_MIN_TARGET,
        plenty_share_tenths: PLENTY_SHARE_TENTHS,
        monopoly_min: MONOPOLY_MIN,
        road_building_min: ROAD_BUILDING_MIN,
    };
}

impl Default for BotWeights {
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ----------------------------------------------------------------------
// The board, in numbers
// ----------------------------------------------------------------------

/// Pips of a number token: 5 for a 6 or 8, down to 1 for a 2 or 12, 0 for no token.
fn pips(number: Option<u8>) -> i32 {
    match number {
        Some(n) if n != 7 => dice_ways(n),
        _ => 0,
    }
}

/// What a hex yields to a building on it, in score units: its pips times `pip`, scaled by what its row in `TERRAIN_SPECS`
/// says a roll of it is worth (`bot_yield_half_cards`: 2 for a whole card, 0 for a desert). A volcano gives a free pick
/// of any resource when its number is rolled, but its lava can wreck the building, so it counts for half. Gold gives the
/// same free pick with no lava, so it counts in full. A hex under mist is worth what an ordinary hex is (three pips): a
/// bot knows no more of it than a player does.
fn hex_value_with(g: &Game, hex: usize, pip: i32) -> i32 {
    if g.hex_hidden(hex) {
        return 3 * pip;
    }
    let h = &g.board.hexes[hex];
    pips(h.number) * pip * h.terrain.spec().bot_yield_half_cards / 2
}

/// Whether a building on corner `v` gets nothing from `hex` because the hex pays by the corner and that one pays nothing.
/// (A hex under mist says nothing of the kind: a bot doesn't know what it is.)
fn idle_corner(g: &Game, hex: usize, v: usize) -> bool {
    let h = &g.board.hexes[hex];
    !g.hex_hidden(hex) && h.terrain.corners().is_some() && h.resource_at(v).is_none()
}

/// `hex_value_with` for a building on corner `v`.
fn hex_value_at(g: &Game, hex: usize, v: usize, pip: i32) -> i32 {
    if idle_corner(g, hex, v) {
        0
    } else {
        hex_value_with(g, hex, pip)
    }
}

/// Production at a corner, in score units: what a settlement there yields, and what a city there yields extra.
fn spot_production_with(g: &Game, v: usize, pip: i32) -> i32 {
    g.board.vertices[v].hexes.iter().map(|h| hex_value_at(g, h, v, pip)).sum()
}

#[cfg(test)]
fn spot_production(g: &Game, v: usize) -> i32 {
    spot_production_with(g, v, PIP)
}

/// Corners where `me` could put a settlement, whoever's turn it is and whatever is in their hand.
fn settlement_sites(g: &Game, me: PlayerId) -> Vec<usize> {
    if g.players[me].settlements_left == 0 {
        return vec![];
    }
    (0..g.buildings.len()).filter(|&v| g.settlement_connected(me, v)).collect()
}

/// Settlements `me` could turn into cities (only the damaged one first, if lava left them one to repair).
fn city_sites(g: &Game, me: PlayerId) -> Vec<usize> {
    if g.players[me].cities_left == 0 {
        return vec![];
    }
    let repairing = g.has_damaged(me);
    (0..g.buildings.len())
        .filter(|&v| matches!(g.buildings[v], Some(b) if b.owner == me && !b.city) && (!repairing || g.damaged.contains(&v)))
        .collect()
}

// ----------------------------------------------------------------------
// What a bot could build
// ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Settlement(usize),
    City(usize),
    Wall(usize),
    Road(usize),
    Bridge(usize),
    Dev,
}

/// Something the bot could build, wherever it could be, and what completing it is worth. Not necessarily affordable.
#[derive(Clone, Copy, Debug)]
struct Build {
    kind: Kind,
    cost: Res,
    value: i32,
}

impl Build {
    fn action(&self) -> Action {
        match self.kind {
            Kind::Settlement(vertex) => Action::BuildSettlement { vertex },
            Kind::City(vertex) => Action::BuildCity { vertex },
            Kind::Wall(vertex) => Action::BuildWall { vertex },
            Kind::Road(edge) => Action::BuildRoad { edge },
            Kind::Bridge(edge) => Action::BuildBridge { edge },
            Kind::Dev => Action::BuyDev,
        }
    }
}

/// One seat's way of looking at the game.
struct Mind<'a> {
    g: &'a Game,
    me: PlayerId,
    w: &'a BotWeights,
    /// Resources `me` already collects from a hex next to one of their buildings.
    produced: ByResource<bool>,
    /// How much the robber should want to hurt each seat, in percent: more for a player close to winning, and
    /// more again for the one with the most public points.
    pressure: Vec<i32>,
}

impl<'a> Mind<'a> {
    #[cfg(test)]
    fn new(g: &'a Game, me: PlayerId) -> Mind<'a> {
        Self::with_weights(g, me, &BotWeights::DEFAULT)
    }

    fn with_weights(g: &'a Game, me: PlayerId, w: &'a BotWeights) -> Mind<'a> {
        let mut produced = ByResource::splat(false);
        for (v, b) in g.buildings.iter().enumerate() {
            if matches!(b, Some(b) if b.owner == me) {
                for h in &g.board.vertices[v].hexes {
                    if let Some(r) = g.board.hexes[h].resource_at(v) {
                        produced[r] = true;
                    }
                }
            }
        }
        let points: Vec<i32> = PlayerId::range(g.n).map(|p| g.vp_public(p) as i32).collect();
        let top = PlayerId::range(g.n).filter(|&p| p != me).map(|p| points[p.index()]).max().unwrap_or(0);
        let to_win = i32::from(g.settings.points_to_win).max(1);
        let pressure = points.iter().map(|&vp| 100 + vp * 100 / to_win + if vp == top { 50 } else { 0 }).collect();
        Mind { g, me, w, produced, pressure }
    }

    fn hand(&self) -> Res {
        self.g.players[self.me].hand
    }

    /// Whether `v` already belongs to `me`'s network: their building, or a road of theirs ends there.
    fn touches_me(&self, v: usize) -> bool {
        let g = self.g;
        matches!(g.buildings[v], Some(b) if b.owner == self.me) || g.board.vertices[v].edges.iter().any(|e| g.roads[e] == Some(self.me))
    }

    /// What a settlement at `v` is worth beyond its points: production, resources the bot lacks, a harbour it can use.
    fn spot_score(&self, v: usize) -> i32 {
        let g = self.g;
        let mut score = spot_production_with(g, v, self.w.pip);
        let mut here = ByResource::splat(false);
        for h in g.board.vertices[v].hexes.iter().filter(|&h| !g.hex_hidden(h)) {
            if let Some(r) = g.board.hexes[h].resource_at(v) {
                if !self.produced[r] && !here[r] {
                    score += self.w.new_resource_bonus;
                }
                here[r] = true;
            }
        }
        for port in g.board.ports.iter().filter(|p| p.a == v || p.b == v) {
            score += match port.resource {
                None => self.w.harbour_any_bonus,
                Some(r) if self.produced[r] || here[r] => self.w.harbour_match_bonus,
                Some(_) => 0,
            };
        }
        score
    }

    /// The best vertex a road (or bridge) on `edge` newly unlocks, as a score; `None` if it unlocks nothing worth
    /// having. A vertex is unlocked once the network reaches it. Reaching it takes the new road if the vertex is at
    /// the road's far end and further roads if it is beyond, and each extra road halves what it is worth.
    fn unlock_value(&self, edge: usize) -> Option<i32> {
        let g = self.g;
        let e = &g.board.edges[edge];
        let mut best: Option<i32> = None;
        for (far, near) in [(e.a, e.b), (e.b, e.a)] {
            if self.touches_me(far) {
                continue; // this end is already part of the network, so nothing new starts here
            }
            let lookahead = self.w.road_lookahead.min(8);
            let mut seen = vec![near, far];
            let mut frontier = vec![far];
            for depth in 0..=lookahead {
                let mut next = Vec::new();
                for &v in &frontier {
                    if g.settlement_free(v) && !self.touches_me(v) {
                        let s = self.spot_score(v) >> (depth + 1);
                        if s > 0 && best.map_or(true, |b| s > b) {
                            best = Some(s);
                        }
                    }
                    // A road can't run on through a building (an opponent's blocks it), or over a road.
                    if depth < lookahead && g.buildings[v].is_none() {
                        for ed in &g.board.vertices[v].edges {
                            let step = &g.board.edges[ed];
                            if ed == edge || g.roads[ed].is_some() || (step.bridge && !g.settings.bridges) {
                                continue;
                            }
                            let w = step.other(v);
                            if !seen.contains(&w) {
                                seen.push(w);
                                next.push(w);
                            }
                        }
                    }
                }
                frontier = next;
            }
        }
        best
    }

    /// What a road on `edge` is worth: what it unlocks, less while the bot has a settlement it could build already.
    /// A road that unlocks nothing scores below ending the turn.
    fn road_value(&self, edge: usize, settling: bool) -> i32 {
        match self.unlock_value(edge) {
            Some(s) if settling => (s / self.w.road_when_settling_divisor.max(1)).max(1),
            Some(s) => s,
            None => -1,
        }
    }

    /// Everything the bot could build, where and for what price, with what each is worth. This is also the bot's
    /// idea of what to save for: see `target_cost`.
    fn builds(&self) -> Vec<Build> {
        let g = self.g;
        let me = self.me;
        let s = &g.settings;
        let mut out = Vec::new();

        let sites = settlement_sites(g, me);
        let settling = !sites.is_empty();
        for v in sites {
            let value = i32::from(s.settlement_points) * POINT + self.spot_score(v) + self.harbourmaster_gain(v, 1);
            out.push(Build { kind: Kind::Settlement(v), cost: COST_SETTLEMENT, value });
        }
        for v in city_sites(g, me) {
            let points = i32::from(s.city_points) - i32::from(s.settlement_points);
            // (a city on a harbour is worth 2 harbour points, one more than the settlement it replaces)
            let value = points * POINT + spot_production_with(g, v, self.w.pip) + self.harbourmaster_gain(v, 1);
            out.push(Build { kind: Kind::City(v), cost: COST_CITY, value });
        }
        for v in g.legal(me).walls {
            let value = WALL_POINTS as i32 * POINT + spot_production_with(g, v, self.w.pip) / WALL_PRODUCTION_DIVISOR;
            out.push(Build { kind: Kind::Wall(v), cost: COST_WALL, value });
        }
        for e in g.legal_roads(me) {
            out.push(Build { kind: Kind::Road(e), cost: COST_ROAD, value: self.road_value(e, settling) });
        }
        for e in g.legal_bridges(me) {
            out.push(Build { kind: Kind::Bridge(e), cost: COST_BRIDGE, value: self.road_value(e, settling) });
        }
        if !g.deck.is_empty() {
            let value = self.dev_value(&out);
            out.push(Build { kind: Kind::Dev, cost: COST_DEV, value });
        }
        out
    }

    /// A development card: the baseline, more with ore, grain and wool to spare after saving for the best other build,
    /// and more again if none of the other builds worth having is affordable.
    fn dev_value(&self, others: &[Build]) -> i32 {
        let hand = self.hand();
        let saving = others.iter().filter(|b| b.value > 0).max_by_key(|b| b.value).map_or(Res::ZERO, |b| b.cost);
        let spare = ByResource::from_fn(|r| hand[r].saturating_sub(saving[r]));
        let mut value = self.w.dev_base;
        if spare.covers(&COST_DEV) {
            value += self.w.dev_spare_bonus;
            if !others.iter().any(|b| b.value > 0 && hand.covers(&b.cost)) {
                value += self.w.dev_idle_bonus;
            }
        }
        value
    }

    /// The price of the best build there is, affordable or not: what the bot is saving for.
    fn target_cost(&self) -> Res {
        self.builds().iter().filter(|b| b.value > 0).max_by_key(|b| b.value).map_or(Res::ZERO, |b| b.cost)
    }

    /// The first bank trade of the cheapest way to cover what `cost` lacks using only cards the bot doesn't need
    /// for it, if there is one. Each trade brings in one card, at the best rate the bot has for what it gives.
    fn trade_towards(&self, cost: &Res) -> Option<(Resource, Resource)> {
        let g = self.g;
        let hand = self.hand();
        let mut spare = ByResource::from_fn(|r| i32::from(hand[r]) - i32::from(cost[r]));
        let mut bank = g.bank;
        let mut first = None;
        for get in Resource::ALL {
            for _ in 0..cost[get].saturating_sub(hand[get]) {
                if bank[get] == 0 {
                    return None;
                }
                let give = Resource::ALL
                    .into_iter()
                    .filter(|&r| r != get && spare[r] >= i32::from(g.ratio(self.me, r)))
                    .min_by_key(|&r| (g.ratio(self.me, r), -spare[r]))?;
                spare[give] -= i32::from(g.ratio(self.me, give));
                bank[get] -= 1;
                first.get_or_insert((give, get));
            }
        }
        first
    }

    // ------------------------------------------------------------------
    // The robber
    // ------------------------------------------------------------------

    /// What putting the robber on `hex` is worth to `me`: the production of every opponent building on it (doubled for
    /// a city, weighted toward whoever is closest to winning), less a lot for each building of the bot's own.
    fn robber_value(&self, hex: usize) -> i32 {
        let g = self.g;
        let mut score = 0;
        for &v in &g.board.hexes[hex].vertices {
            let Some(b) = g.buildings[v] else { continue };
            if g.has_wall(v) {
                continue; // the robber does nothing to a walled city
            }
            let size = if b.city { 2 } else { 1 };
            let value = hex_value_at(g, hex, v, self.w.pip);
            if value == 0 && idle_corner(g, hex, v) {
                continue; // nothing to block on this corner
            }
            if b.owner == self.me {
                score -= OWN_HEX_PENALTY + value * size;
            } else {
                score += value * size * self.pressure[b.owner.index()] / 100;
            }
        }
        score
    }

    /// Production of the bot's own that the robber is sitting on.
    fn blocked(&self) -> i32 {
        let g = self.g;
        g.board.hexes[g.robber]
            .vertices
            .iter()
            .filter(|&&v| !g.has_wall(v))
            .filter_map(|&v| g.buildings[v].map(|b| (v, b)))
            .filter(|(_, b)| b.owner == self.me)
            .map(|(v, b)| hex_value_at(g, g.robber, v, self.w.pip) * if b.city { 2 } else { 1 })
            .sum()
    }

    /// What a building at `v` that adds `added` harbour points to the bot's own would give from the Harbourmaster card:
    /// the card's points if those points would take it (or claim it), nothing if `v` is not on a harbour, the bot
    /// already holds the card, or it would still not be ahead of every rival. Harbour points are public, so this
    /// uses nothing the bot couldn't see.
    fn harbourmaster_gain(&self, v: usize, added: usize) -> i32 {
        let g = self.g;
        if !g.settings.harbourmaster || g.harbourmaster_holder == Some(self.me) || !g.board.ports.iter().any(|p| p.a == v || p.b == v) {
            return 0;
        }
        let pts = g.harbour_points_all();
        let mine = pts[self.me] + added;
        let rival = PlayerId::range(g.n).filter(|&q| q != self.me).map(|q| pts[q]).max().unwrap_or(0);
        if mine >= HARBOURMASTER_MIN && mine > rival {
            HARBOURMASTER_POINTS as i32 * POINT
        } else {
            0
        }
    }

    /// What one more knight would give: the points if it takes Largest Army.
    fn army_gain(&self) -> i32 {
        let g = self.g;
        let knights = i32::from(g.players[self.me].knights) + 1;
        let beats = match g.largest_army_holder {
            Some(h) if h == self.me => false,
            Some(h) => knights > i32::from(g.players[h].knights),
            None => true,
        };
        if knights >= i32::from(g.settings.largest_army_min) && beats {
            i32::from(g.settings.largest_army_points) * POINT
        } else {
            0
        }
    }

    // ------------------------------------------------------------------
    // Moves, phase by phase
    // ------------------------------------------------------------------

    fn setup_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let g = self.g;
        let legal = g.legal(self.me);
        let mut moves = Vec::new();
        for &vertex in &legal.settlements {
            let score = i32::from(g.settings.settlement_points) * POINT + self.spot_score(vertex) + self.harbourmaster_gain(vertex, 1);
            moves.push((score, Action::BuildSettlement { vertex }));
        }
        for &vertex in &legal.cities {
            let score = i32::from(g.settings.city_points) * POINT + self.spot_score(vertex) + self.harbourmaster_gain(vertex, 2);
            moves.push((score, Action::BuildCity { vertex }));
        }
        for &edge in &legal.roads {
            moves.push((self.unlock_value(edge).unwrap_or(-1), Action::BuildRoad { edge }));
        }
        pick(moves, rng)
    }

    /// What a roll of `total` would hand out, in half cards (a settlement beside a hex is 2, a city 4; a volcano,
    /// whose lava is a risk, counts half): `(to the bot, to every other player together)`.
    fn roll_yield(&self, total: u8) -> (i32, i32) {
        let g = self.g;
        let (mut mine, mut others) = (0, 0);
        for (hi, hex) in g.board.hexes.iter().enumerate() {
            let spec = hex.terrain.spec();
            if hex.number != Some(total) {
                continue;
            }
            let weight = spec.bot_yield_half_cards;
            // A ranch swaps only what there is to give: the bot counts its own sheep (nobody else's hand is its to see).
            let mut spare = spec.exchange_on(Trigger::Roll).map(|(give, _)| i32::from(g.players[self.me].hand[give]));
            for &v in &hex.vertices {
                if g.robber_stops(hi, v) || idle_corner(g, hi, v) {
                    continue;
                }
                if let Some(b) = g.buildings[v] {
                    let mut size = if b.city { 2 } else { 1 };
                    if let (true, Some(left)) = (b.owner == self.me, spare.as_mut()) {
                        size = size.min(*left);
                        *left -= size;
                    }
                    let half_cards = weight * size;
                    if b.owner == self.me {
                        mine += half_cards;
                    } else {
                        others += half_cards;
                    }
                }
            }
        }
        (mine, others)
    }

    /// The best numbers for an Alchemist to name, and how much better they are than a roll of the real dice: the
    /// total that most favours the bot over the average opponent (never a 7, which is left to the real dice),
    /// compared with what a roll is worth on average. `None` if no total beats the average by enough.
    fn alchemist_choice(&self) -> Option<(i32, (u8, u8))> {
        let rivals = (self.g.n as i32 - 1).max(1);
        let edge = |t: u8| {
            let (mine, others) = self.roll_yield(t);
            2 * mine - others / rivals
        };
        // 36 ways to throw two dice, and a total of t can be thrown `dice_ways(t)` of them. (A real 7 is worth 0 here.)
        let average_times_36: i32 = (2..=12u8).filter(|&t| t != 7).map(|t| dice_ways(t) * edge(t)).sum();
        let (best, total) = (2..=12u8).filter(|&t| t != 7).map(|t| (edge(t), t)).max()?;
        let gain = (36 * best - average_times_36) / 36;
        if gain < self.w.alchemist_min_gain {
            return None;
        }
        let first = total.saturating_sub(6).max(1);
        Some((self.w.roll_score + gain * self.w.alchemist_gain_score, (first, total - first)))
    }

    fn roll_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let mut moves = vec![(self.w.roll_score, Action::Roll)];
        if self.can_play(DevCard::Alchemist) && !self.g.settings.speed {
            // Instead of rolling: the Alchemist names the dice, and the roll is carried out with them.
            if let Some((score, dice)) = self.alchemist_choice() {
                moves.push((score, Action::PlayAlchemist { dice }));
            }
        }
        if self.can_play(DevCard::Knight) {
            // Before the roll a knight only goes first if it frees the bot's own production or wins Largest Army.
            moves.push((self.blocked() + self.army_gain(), Action::PlayKnight));
        }
        pick(moves, rng)
    }

    fn robber_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let moves = self.g.robber_hexes(self.me).into_iter().map(|hex| (self.robber_value(hex), Action::MoveRobber { hex })).collect();
        pick(moves, rng)
    }

    fn steal_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let g = self.g;
        let moves = g
            .steal_candidates
            .iter()
            .map(|&victim| (g.players[victim].hand.total() as i32 * 100 + g.vp_public(victim) as i32, Action::Steal { victim }))
            .collect();
        pick(moves, rng)
    }

    /// A road from a Road Building card is free, so it is worth what it unlocks, whether or not a settlement is waiting.
    fn free_road_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let moves = self.g.legal_roads(self.me).into_iter().map(|edge| (self.unlock_value(edge).unwrap_or(-1), Action::BuildRoad { edge })).collect();
        pick(moves, rng)
    }

    /// `need` cards to throw away: from the biggest pile beyond what the target needs, one card at a time.
    fn discard<R: Rng>(&self, need: u32, rng: &mut R) -> Res {
        let cost = self.target_cost();
        let mut hand = self.hand();
        let mut out = Res::ZERO;
        for _ in 0..need {
            let surplus = |r: Resource| i32::from(hand[r]) - i32::from(cost[r]);
            let Some(top) = Resource::ALL.into_iter().filter(|&r| hand[r] > 0).map(surplus).max() else { break };
            let tied: Vec<Resource> = Resource::ALL.into_iter().filter(|&r| hand[r] > 0 && surplus(r) == top).collect();
            let Some(&r) = tied.choose(rng) else { break };
            hand[r] -= 1;
            out[r] += 1;
        }
        out
    }

    /// The free resource that is furthest from completing the target (any, if it is already covered).
    fn volcano_pick<R: Rng>(&self, rng: &mut R) -> Option<Resource> {
        let cost = self.target_cost();
        let hand = self.hand();
        let lacking = |r: Resource| i32::from(cost[r]) - i32::from(hand[r]);
        let open: Vec<Resource> = Resource::ALL.into_iter().filter(|&r| self.g.bank[r] > 0).collect();
        let top = open.iter().copied().map(lacking).max()?;
        let tied: Vec<Resource> = open.into_iter().filter(|&r| lacking(r) == top).collect();
        tied.choose(rng).copied()
    }

    fn can_play(&self, card: DevCard) -> bool {
        !self.g.dev_played_by(self.me) && self.g.players[self.me].dev[card] > 0
    }

    fn main_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let hand = self.hand();
        let builds = self.builds();
        let mut moves = vec![(0, Action::EndTurn)];
        // (a Road Building card in Speed mode leaves free roads to place)
        let free_roads = self.g.players[self.me].free_roads > 0;

        for b in &builds {
            if hand.covers(&b.cost) || (free_roads && matches!(b.kind, Kind::Road(_))) {
                moves.push((b.value, b.action()));
            } else if b.value >= self.w.trade_min_target {
                // Not affordable yet: trade surplus for what is missing, if that gets it built this turn.
                if let Some((give, get)) = self.trade_towards(&b.cost) {
                    moves.push((b.value * self.w.trade_share_tenths / 10, Action::BankTrade { give, get }));
                }
            }
        }
        // A diamond can only buy a development card, and costs no card from the hand that a build needs, so the bot
        // exchanges it at once (it scores what the best development card scores: see `dev_value`).
        if self.g.players[self.me].diamonds > 0 && !self.g.deck.is_empty() {
            moves.push((self.w.dev_base + self.w.dev_spare_bonus + self.w.dev_idle_bonus, Action::BuyDevWithDiamond));
        }
        self.play_dev_cards(&builds, &mut moves);
        pick(moves, rng)
    }

    /// The Special Build Phase: what the bot's cards in hand can build or buy right now, or the end of its mini-turn.
    /// No trading and no cards played, so unlike `main_move` it never looks for a way to make something affordable.
    fn special_build_move<R: Rng>(&self, rng: &mut R) -> Option<Action> {
        let hand = self.hand();
        let mut moves = vec![(0, Action::EndTurn)];
        for b in self.builds() {
            if hand.covers(&b.cost) {
                moves.push((b.value, b.action()));
            }
        }
        // As in `main_move`: a diamond costs nothing a build needs, so it is exchanged whenever the deck has a card.
        if self.g.players[self.me].diamonds > 0 && !self.g.deck.is_empty() {
            moves.push((self.w.dev_base + self.w.dev_spare_bonus + self.w.dev_idle_bonus, Action::BuyDevWithDiamond));
        }
        pick(moves, rng)
    }

    /// Playing the development cards the bot holds, in the same units as everything else.
    ///
    /// * Knight: the robber's best move (half), the bot's own production it frees, and Largest Army if it takes it.
    /// * Road Building: twice the best road it can place.
    /// * Year of Plenty: most of what a build it completes is worth.
    /// * Monopoly: what it expects to take (it can't see hands, so a fifth of the cards the others hold) plus a bonus
    ///   if the resource is one it is short of.
    fn play_dev_cards(&self, builds: &[Build], moves: &mut Vec<(i32, Action)>) {
        let g = self.g;
        let me = self.me;
        let hand = self.hand();

        if self.can_play(DevCard::Knight) {
            let best_robbing = g.robber_hexes(me).into_iter().map(|h| self.robber_value(h)).max().unwrap_or(0).max(0);
            moves.push((self.w.knight_base + self.blocked() + self.army_gain() + best_robbing / 2, Action::PlayKnight));
        }

        if self.can_play(DevCard::RoadBuilding) {
            let best = g.legal_roads(me).into_iter().filter_map(|e| self.unlock_value(e)).max().unwrap_or(0);
            if best >= self.w.road_building_min {
                moves.push((best * 2, Action::PlayRoadBuilding));
            }
        }

        if self.can_play(DevCard::YearOfPlenty) {
            for b in builds.iter().filter(|b| b.value >= self.w.trade_min_target && !hand.covers(&b.cost)) {
                for a in Resource::ALL {
                    for c in Resource::ALL.into_iter().filter(|c| c.index() >= a.index()) {
                        let in_stock = if a == c { g.bank[a] >= 2 } else { g.bank[a] >= 1 && g.bank[c] >= 1 };
                        let mut after = hand;
                        after[a] = after[a].saturating_add(1);
                        after[c] = after[c].saturating_add(1);
                        if in_stock && after.covers(&b.cost) {
                            moves.push((b.value * self.w.plenty_share_tenths / 10, Action::PlayYearOfPlenty { a, b: c }));
                        }
                    }
                }
            }
        }

        if self.can_play(DevCard::Monopoly) {
            let others: i32 = PlayerId::range(g.n).filter(|&p| p != me).map(|p| g.players[p].hand.total() as i32).sum();
            let saving = self.target_cost();
            let lacking = |r: Resource| i32::from(saving[r]) - i32::from(hand[r]);
            let best = Resource::ALL.into_iter().filter(|&r| !g.monopoly_locked_for(me, r)).max_by_key(|&r| (lacking(r), !self.produced[r]));
            if let Some(resource) = best {
                // A fifth of the other players' cards, in tenths of a card.
                let value = others * 2 + if lacking(resource) > 0 { 20 } else { 0 };
                if value >= self.w.monopoly_min {
                    moves.push((value, Action::PlayMonopoly { resource }));
                }
            }
        }
    }
}

/// The highest-scoring move, chosen at random among those that tie for it.
fn pick<R: Rng>(mut moves: Vec<(i32, Action)>, rng: &mut R) -> Option<Action> {
    let top = moves.iter().map(|m| m.0).max()?;
    let tied: Vec<usize> = moves.iter().enumerate().filter(|(_, m)| m.0 == top).map(|(i, _)| i).collect();
    let i = *tied.choose(rng)?;
    Some(moves.swap_remove(i).1)
}

/// What the bot at seat `me` would do right now using the default weights, or `None` if there is nothing for it to
/// do (it is not its turn, it is waiting on someone else, or the game is over). `acted` is how many actions it has
/// already taken this turn.
pub fn choose<R: Rng>(g: &Game, me: PlayerId, acted: u32, rng: &mut R) -> Option<Action> {
    choose_with(g, me, acted, &BotWeights::DEFAULT, rng)
}

/// Like [`choose`], using custom [`BotWeights`] so different bot configurations can play at the same table.
pub fn choose_with<R: Rng>(g: &Game, me: PlayerId, acted: u32, w: &BotWeights, rng: &mut R) -> Option<Action> {
    if g.phase == Phase::GameOver || me.index() >= g.n {
        return None;
    }
    // Some things are asked of seats that are not the one whose turn it is.
    match g.phase {
        Phase::Discard => {
            let &(_, need) = g.discards.iter().find(|d| d.0 == me)?;
            return Some(Action::Discard { cards: Mind::with_weights(g, me, w).discard(u32::from(need), rng) });
        }
        Phase::VolcanoPick => {
            return match g.next_picker() {
                Some(p) if p == me => Mind::with_weights(g, me, w).volcano_pick(rng).map(|resource| Action::VolcanoPick { resource }),
                _ => None,
            };
        }
        _ => {}
    }
    // In Speed mode nobody has a turn: while the table is open every bot may build, trade and play cards.
    let open_table = g.open_table();
    let waiting_offer = || g.trades.iter().find(|t| t.replies.get(me) == Some(&Reply::Pending)).map(|t| Action::RespondTrade { id: t.id, accept: false });
    if g.current != me && !open_table {
        // Bots don't trade with people: any offer that is waiting for an answer from this seat is declined.
        return waiting_offer();
    }
    let mind = Mind::with_weights(g, me, w);
    match g.phase {
        Phase::Main if open_table => {
            if let Some(decline) = waiting_offer() {
                return Some(decline);
            }
            if acted >= MAX_ACTIONS_PER_TURN {
                return None; // enough for this roll; the next one starts a new count
            }
            // There is no turn to end: when nothing scores above "end turn", the bot simply waits.
            match mind.main_move(rng) {
                Some(Action::EndTurn) | None => None,
                other => other,
            }
        }
        Phase::Setup => mind.setup_move(rng),
        Phase::Roll => mind.roll_move(rng),
        Phase::MoveRobber => mind.robber_move(rng),
        Phase::Steal => mind.steal_move(rng),
        Phase::RoadBuilding => mind.free_road_move(rng),
        // Out of actions: stop, rather than let a bad score keep the bot busy.
        Phase::Main | Phase::SpecialBuild if acted >= MAX_ACTIONS_PER_TURN => Some(Action::EndTurn),
        Phase::Main => mind.main_move(rng),
        Phase::SpecialBuild => mind.special_build_move(rng),
        Phase::Discard | Phase::VolcanoPick | Phase::GameOver => None,
    }
}

/// The names bots are given
pub const NAMES: [&str; 13] = [
    "Bender", "C-3PO", "Multivac", "Skynet", "AM", "Hal 9000", "Data", "GLaDOS", "Marvin", "WOPR", "Josef K", "Walter One", "TARS",
];

/// A name for a new bot: drawn at random from `NAMES`, leaving out every name in `taken` (the names at the table
/// already, so nobody is ever named twice, and a name freed by taking a bot away can be drawn again). A person who
/// is called one of these names (in any capitals) keeps it to themselves. If none is left, which takes a table of
/// people who have all picked such names, the bot is "Bot 1", "Bot 2", ... instead.
pub fn bot_name<'a, R: Rng>(taken: impl Iterator<Item = &'a str> + Clone, rng: &mut R) -> String {
    let free = |name: &str| !taken.clone().any(|t| t.trim().eq_ignore_ascii_case(name));
    let unused: Vec<&str> = NAMES.iter().copied().filter(|&name| free(name)).collect();
    match unused.choose(rng) {
        Some(name) => (*name).to_string(),
        None => (1..).map(|i| format!("Bot {i}")).find(|name| free(name)).expect("there are only a few seats"),
    }
}

/// Runs the bots of one table: whichever has something to do moves, one move at a time, at a pace people can follow.
pub struct Driver {
    /// Actions each seat has taken in its current turn (reset when the turn passes).
    acted: Vec<u32>,
    /// Earliest moment of the next move.
    next: Instant,
    /// Speed mode: the number of rolls so far (a bot's count of actions starts again with each roll), and the seat
    /// the next search for a bot with something to do starts from, so that every bot gets its share of moves.
    rolls: u32,
    first: usize,
}

impl Driver {
    /// A driver whose first move comes a moment after `now`, so the game is on screen before a bot acts.
    pub fn new<R: Rng>(now: Instant, rng: &mut R) -> Driver {
        Driver { acted: Vec::new(), next: now + think_time(rng), rolls: 0, first: 0 }
    }

    /// Let one bot make one move if any has something to do and the pause since the last move is over.
    /// Returns whether the game changed (and so should be sent to everyone).
    pub fn step<R: Rng>(&mut self, g: &mut Game, is_bot: impl Fn(PlayerId) -> bool, now: Instant, rng: &mut R) -> bool {
        if now < self.next {
            return false;
        }
        if self.acted.len() != g.n {
            self.acted = vec![0; g.n];
        }
        let speed = g.settings.speed;
        if speed {
            // No turns: a seat's count is for the time between two rolls.
            let rolls: u32 = g.roll_counts.iter().sum();
            if rolls != self.rolls {
                self.rolls = rolls;
                self.acted = vec![0; g.n];
            }
        } else {
            // A seat's count is for its current turn only.
            for p in PlayerId::range(g.n) {
                if p != g.current {
                    self.acted[p.index()] = 0;
                }
            }
        }
        for off in 0..g.n {
            let p = PlayerId::new(if speed { (self.first + off) % g.n } else { off });
            if !is_bot(p) {
                continue;
            }
            let Some(action) = choose(g, p, self.acted[p.index()], rng) else { continue };
            let on_turn = speed || p == g.current;
            let ends_turn = matches!(action, Action::EndTurn);
            let shown = format!("{action:?}");
            return match g.apply_at(p, action, now) {
                Ok(()) => {
                    self.acted[p.index()] = if ends_turn { 0 } else { self.acted[p.index()] + u32::from(on_turn) };
                    self.first = (p.index() + 1) % g.n;
                    self.next = now + think_time(rng);
                    true
                }
                Err(why) => {
                    // The bot only ever picks moves the rules list as legal, so this is a bug; say so, and let the
                    // game's own clocks play the seat's turn if it keeps happening.
                    eprintln!("bot at seat {} tried {shown}, and the rules refused it: {why}", p.index());
                    self.next = now + REFUSED_PAUSE;
                    false
                }
            };
        }
        false
    }
}

fn think_time<R: Rng>(rng: &mut R) -> Duration {
    Duration::from_millis(rng.gen_range(THINK_MS_MIN..=THINK_MS_MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Port, Terrain};
    use crate::game::{Building, Settings, TimerMode, PALETTE};
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    const P0: PlayerId = PlayerId::new(0);
    const P1: PlayerId = PlayerId::new(1);
    const P2: PlayerId = PlayerId::new(2);

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("P{i}")).collect()
    }

    fn rng() -> StdRng {
        StdRng::seed_from_u64(7)
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// What `me` would do, asked with a fresh random generator each time (so a test that passes is not just lucky).
    fn all_picks(g: &Game, me: PlayerId, acted: u32) -> Vec<Option<Action>> {
        (0..12).map(|seed| choose(g, me, acted, &mut StdRng::seed_from_u64(seed))).collect()
    }

    /// Every producing hex gets a 2 (one pip) and the harbours go, so a test sets the numbers that matter itself.
    fn flat(g: &mut Game) {
        for h in g.board.hexes.iter_mut() {
            if h.terrain.resource().is_some() {
                h.number = Some(2);
            }
        }
        g.board.ports.clear();
    }

    /// A corner with three producing hexes around it.
    fn solid(g: &Game, v: usize) -> bool {
        let hexes = &g.board.vertices[v].hexes;
        hexes.len() == 3 && hexes.iter().all(|h| g.board.hexes[h].terrain.resource().is_some())
    }

    fn set_numbers(g: &mut Game, v: usize, numbers: [u8; 3]) {
        let hexes = g.board.vertices[v].hexes;
        for (h, n) in hexes.into_iter().zip(numbers) {
            g.board.hexes[h].number = Some(n);
        }
    }

    fn edge_between(g: &Game, a: usize, b: usize) -> usize {
        g.board.vertices[a].edges.iter().find(|&e| g.board.edges[e].other(a) == b).expect("neighbours share an edge")
    }

    /// Two producing hexes that share no corner.
    fn apart(g: &Game) -> (usize, usize) {
        let live: Vec<usize> = (0..g.board.hexes.len()).filter(|&h| g.board.hexes[h].terrain.resource().is_some()).collect();
        for &x in &live {
            for &y in &live {
                if g.board.hexes[x].vertices.iter().all(|v| !g.board.hexes[y].vertices.contains(v)) {
                    return (x, y);
                }
            }
        }
        panic!("no two hexes apart");
    }

    /// Player 0 has a settlement on `v` and, if `roads`, two roads leading to `b` (a corner two steps away, where a
    /// settlement could go). The game is in the main phase of player 0's turn.
    struct Homestead {
        v: usize,
        b: usize,
    }

    fn homestead(g: &mut Game, roads: bool) -> Homestead {
        for v in 0..g.board.vertices.len() {
            if !solid(g, v) {
                continue;
            }
            for a in &g.board.vertices[v].neighbors {
                for b in &g.board.vertices[a].neighbors {
                    if b != v && solid(g, b) && !g.board.vertices[v].neighbors.contains(b) {
                        g.buildings[v] = Some(Building { owner: P0, city: false });
                        if roads {
                            let (e1, e2) = (edge_between(g, v, a), edge_between(g, a, b));
                            g.roads[e1] = Some(P0);
                            g.roads[e2] = Some(P0);
                        }
                        g.phase = Phase::Main;
                        g.current = P0;
                        g.rolled = true;
                        return Homestead { v, b };
                    }
                }
            }
        }
        panic!("no place for a homestead");
    }

    // ------------------------------------------------------------------
    // Numbers
    // ------------------------------------------------------------------

    #[test]
    fn pips_follow_the_dice_odds() {
        assert_eq!([2, 3, 4, 5, 6, 8, 9, 10, 11, 12].map(|n| pips(Some(n))), [1, 2, 3, 4, 5, 5, 4, 3, 2, 1]);
        assert_eq!(pips(None), 0);
        assert_eq!(pips(Some(7)), 0);
    }

    #[test]
    fn bots_are_named_from_the_list_and_never_twice() {
        for seed in 0..20 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut taken: Vec<String> = vec!["Ann".to_string()]; // a person at the table too
            for _ in 0..NAMES.len() {
                let name = bot_name(taken.iter().map(String::as_str), &mut rng);
                assert!(NAMES.contains(&name.as_str()), "{name}");
                assert!(!taken.contains(&name), "{name} drawn twice");
                taken.push(name);
            }
            let mut drawn: Vec<&str> = taken[1..].iter().map(String::as_str).collect();
            drawn.sort();
            let mut all = NAMES.to_vec();
            all.sort();
            assert_eq!(drawn, all, "one draw for each name uses every name once");
        }
    }

    #[test]
    fn the_names_are_not_drawn_in_a_fixed_order() {
        let firsts: std::collections::HashSet<String> =
            (0..60).map(|seed| bot_name(std::iter::empty(), &mut StdRng::seed_from_u64(seed))).collect();
        assert!(firsts.len() > 3, "{firsts:?}");
    }

    #[test]
    fn a_name_that_is_taken_is_left_out_whatever_its_capitals_and_a_freed_one_comes_back() {
        for seed in 0..50 {
            let mut rng = StdRng::seed_from_u64(seed);
            let name = bot_name(["data", "  AM ", "Ann"].into_iter(), &mut rng);
            assert!(NAMES.contains(&name.as_str()) && name != "Data" && name != "AM", "{name}");
        }
        // All but one of the names are seated: the one left is the only one that can come up.
        let all_but_data: Vec<&str> = NAMES.iter().copied().filter(|&n| n != "Data").collect();
        assert_eq!(bot_name(all_but_data.iter().copied(), &mut rng()), "Data");
    }

    #[test]
    fn tars_is_one_of_the_names_and_can_be_drawn() {
        assert!(NAMES.contains(&"TARS"));
        let drawn: std::collections::HashSet<String> =
            (0..200).map(|seed| bot_name(std::iter::empty(), &mut StdRng::seed_from_u64(seed))).collect();
        assert!(drawn.contains("TARS"), "{drawn:?}");
        // Only TARS is left: it is the name the next bot gets, however the others are spelt.
        let all_but_tars: Vec<&str> = NAMES.iter().copied().filter(|&n| n != "TARS").collect();
        assert_eq!(bot_name(all_but_tars.iter().copied(), &mut rng()), "TARS");
        let spelt_otherwise: Vec<&str> = all_but_tars.iter().copied().chain(["tars"]).collect();
        assert_eq!(bot_name(spelt_otherwise.iter().copied(), &mut rng()), "Bot 1", "a person called tars keeps the name");
    }

    #[test]
    fn with_no_name_left_a_numbered_one_is_used() {
        let all = NAMES.to_vec();
        assert_eq!(bot_name(all.iter().copied(), &mut rng()), "Bot 1");
        let more: Vec<&str> = NAMES.iter().copied().chain(["Bot 1", "Bot 2"]).collect();
        assert_eq!(bot_name(more.iter().copied(), &mut rng()), "Bot 3");
    }

    #[test]
    fn a_spot_is_worth_its_pips_new_resources_and_a_harbour_it_can_use() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let (s1, s2) = {
            let solids: Vec<usize> = (0..g.board.vertices.len()).filter(|&v| solid(&g, v)).collect();
            let pair = solids.iter().flat_map(|&a| solids.iter().map(move |&b| (a, b))).find(|&(a, b)| {
                g.board.vertices[a].hexes.iter().all(|h| !g.board.vertices[b].hexes.contains(h))
            });
            pair.expect("two corners with no hex in common")
        };
        let set = |g: &mut Game, v: usize, terrain: [Terrain; 3]| {
            for (h, t) in g.board.vertices[v].hexes.into_iter().zip(terrain) {
                g.board.hexes[h].terrain = t;
            }
        };
        set(&mut g, s1, [Terrain::Hills, Terrain::Forest, Terrain::Fields]);
        set(&mut g, s2, [Terrain::Hills, Terrain::Hills, Terrain::Hills]);
        let score = |g: &Game, v: usize| Mind::new(g, P0).spot_score(v);

        // Same pips (three hexes of one pip each); the corner with three kinds of resource is worth two more bonuses.
        assert_eq!(spot_production(&g, s1), 3 * PIP);
        assert_eq!(spot_production(&g, s2), 3 * PIP);
        assert_eq!(score(&g, s1), 3 * PIP + 3 * NEW_RESOURCE_BONUS);
        assert_eq!(score(&g, s2), 3 * PIP + NEW_RESOURCE_BONUS);

        // A harbour only counts for much if it matches what the bot gets there.
        let base = score(&g, s2);
        let next = g.board.vertices[s2].neighbors.at(0);
        for (resource, bonus) in [(Some(Resource::Brick), HARBOUR_MATCH_BONUS), (Some(Resource::Ore), 0), (None, HARBOUR_ANY_BONUS)] {
            g.board.ports = vec![Port { a: s2, b: next, resource }];
            assert_eq!(score(&g, s2), base + bonus, "harbour {resource:?}");
        }
    }

    #[test]
    fn a_harbour_that_would_take_the_harbourmaster_card_is_worth_its_points() {
        let mut g = Game::new(names(3));
        g.settings.harbourmaster = true;
        let corner = |g: &Game, i: usize| g.board.ports[i].a;
        let (a, b, c) = (corner(&g, 0), corner(&g, 3), corner(&g, 6));
        let gain = |g: &Game, v: usize, added: usize| Mind::new(g, P0).harbourmaster_gain(v, added);
        // Two harbour points so far: one more takes the card.
        g.buildings[a] = Some(Building { owner: P0, city: true });
        assert_eq!(gain(&g, b, 1), HARBOURMASTER_POINTS as i32 * POINT);
        // A corner off the harbours earns nothing from it.
        let inland = (0..g.buildings.len()).find(|&v| !g.board.ports.iter().any(|p| p.a == v || p.b == v)).unwrap();
        assert_eq!(gain(&g, inland, 1), 0);
        // With the award off it is ignored.
        g.settings.harbourmaster = false;
        assert_eq!(gain(&g, b, 1), 0);
        g.settings.harbourmaster = true;
        // A rival on 3 holds the card: 3 is a tie, so the bot's third point is not enough.
        g.buildings[c] = Some(Building { owner: P1, city: true });
        g.buildings[g.board.ports[7].a] = Some(Building { owner: P1, city: false });
        g.harbourmaster_holder = Some(P1);
        assert_eq!(gain(&g, b, 1), 0);
        // ...but a starting city (2 points) on a harbour would pass them.
        assert_eq!(gain(&g, b, 2), HARBOURMASTER_POINTS as i32 * POINT);
        // Already holding it: nothing more to gain.
        g.harbourmaster_holder = Some(P0);
        assert_eq!(gain(&g, b, 2), 0);
    }

    // ------------------------------------------------------------------
    // Setup, roll, and who is asked
    // ------------------------------------------------------------------

    #[test]
    fn setup_takes_the_strongest_corner_and_then_a_road_beside_it() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let best = (0..g.board.vertices.len()).find(|&v| solid(&g, v)).unwrap();
        set_numbers(&mut g, best, [6, 8, 5]);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::BuildSettlement { vertex }) if vertex == best), "{pick:?}");
        }
        g.apply(P0, Action::BuildSettlement { vertex: best }).unwrap();
        for pick in all_picks(&g, P0, 1) {
            let Some(Action::BuildRoad { edge }) = pick else { panic!("expected a road, got {pick:?}") };
            assert!(g.board.edges[edge].a == best || g.board.edges[edge].b == best);
        }
    }

    #[test]
    fn a_bot_waits_for_its_turn() {
        let mut g = Game::new(names(2));
        assert!(all_picks(&g, P1, 0).iter().all(Option::is_none), "setup, player 0's move");
        homestead(&mut g, false);
        assert!(all_picks(&g, P1, 0).iter().all(Option::is_none), "main phase, player 0's turn");
        g.phase = Phase::GameOver;
        assert!(all_picks(&g, P0, 0).iter().all(Option::is_none), "game over");
    }

    #[test]
    fn it_rolls_unless_a_knight_frees_its_own_production() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let hex = (0..g.board.hexes.len()).find(|&h| g.board.hexes[h].terrain.resource().is_some()).unwrap();
        g.board.hexes[hex].number = Some(6);
        g.phase = Phase::Roll;
        g.current = P0;
        g.rolled = false;
        g.players[P0].dev[DevCard::Knight] = 1;
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::Roll)), "robber is not in the way: {pick:?}");
        }
        g.robber = hex;
        g.buildings[g.board.hexes[hex].vertices[0]] = Some(Building { owner: P0, city: true });
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::PlayKnight)), "the robber sits on its city: {pick:?}");
        }
    }

    #[test]
    fn it_names_the_dice_with_an_alchemist_only_when_a_number_clearly_pays_it() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let hex = (0..g.board.hexes.len()).find(|&h| g.board.hexes[h].terrain.resource().is_some()).unwrap();
        g.board.hexes[hex].number = Some(8);
        g.phase = Phase::Roll;
        g.current = P0;
        g.rolled = false;
        g.players[P0].dev[DevCard::Alchemist] = 1;
        // Nothing built: no number is better than another, so it just rolls.
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::Roll)), "{pick:?}");
        }
        // A city on the 8, with nothing else paying beside it and nobody else on it: it names an 8, as two dice
        // that the rules accept.
        let corner = g.board.hexes[hex].vertices[0];
        for h in g.board.vertices[corner].hexes {
            if h != hex {
                g.board.hexes[h].number = None;
            }
        }
        g.buildings[corner] = Some(Building { owner: P0, city: true });
        g.players[P0].cities_left -= 1;
        for pick in all_picks(&g, P0, 0) {
            let Some(Action::PlayAlchemist { dice }) = pick else { panic!("expected the Alchemist, got {pick:?}") };
            assert_eq!(dice.0 + dice.1, 8);
        }
        let Some(Action::PlayAlchemist { dice }) = choose(&g, P0, 0, &mut StdRng::seed_from_u64(1)) else { panic!() };
        g.apply(P0, Action::PlayAlchemist { dice }).unwrap();
        assert_eq!(g.dice, Some(dice));
        assert!(g.players[P0].hand.total() >= 2, "the city was paid");
        // Without the card the dice are thrown.
        let mut g = Game::new(names(2));
        flat(&mut g);
        g.board.hexes[hex].number = Some(8);
        for h in g.board.vertices[corner].hexes {
            if h != hex {
                g.board.hexes[h].number = None;
            }
        }
        g.phase = Phase::Roll;
        g.current = P0;
        g.rolled = false;
        g.buildings[corner] = Some(Building { owner: P0, city: true });
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::Roll)), "no card: {pick:?}");
        }
    }

    // ------------------------------------------------------------------
    // Building
    // ------------------------------------------------------------------

    #[test]
    fn points_dominate_what_it_builds() {
        let both = Res::new(1, 1, 3, 3, 1); // a city and a settlement

        // A city on a strong corner beats a settlement on a weak one, though both are affordable.
        let mut g = Game::new(names(2));
        flat(&mut g);
        let h = homestead(&mut g, true);
        set_numbers(&mut g, h.v, [6, 8, 5]);
        g.players[P0].hand = both;
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::BuildCity { vertex }) if vertex == h.v), "{pick:?}");
        }

        // The other way round the settlement wins.
        let mut g = Game::new(names(2));
        flat(&mut g);
        let h = homestead(&mut g, true);
        set_numbers(&mut g, h.b, [6, 8, 5]);
        g.players[P0].hand = both;
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::BuildSettlement { vertex }) if vertex == h.b), "{pick:?}");
        }

        // A road is never preferred to a settlement it could lead to.
        g.players[P0].hand = Res::new(2, 2, 0, 1, 1); // a settlement and a road
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::BuildSettlement { vertex }) if vertex == h.b), "{pick:?}");
        }
        g.apply(P0, Action::BuildSettlement { vertex: h.b }).expect("the rules allow what the bot chose");

        // Even a settlement on a poor corner (a hundred points' worth) beats a development card it could afford too.
        let mut g = Game::new(names(2));
        flat(&mut g);
        let h = homestead(&mut g, true);
        g.players[P0].hand = Res::new(1, 1, 1, 2, 2); // a settlement, then ore, grain and wool left over for a card
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::BuildSettlement { vertex }) if vertex == h.b), "{pick:?}");
        }
    }

    #[test]
    fn a_road_is_built_only_if_it_leads_somewhere() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        homestead(&mut g, false);
        g.players[P0].hand = COST_ROAD;
        for pick in all_picks(&g, P0, 0) {
            let Some(Action::BuildRoad { edge }) = pick else { panic!("a road to a free corner is worth more than nothing: {pick:?}") };
            assert!(g.legal(P0).roads.contains(&edge));
        }

        // With nothing worth settling anywhere, the same road is worth less than ending the turn.
        for h in g.board.hexes.iter_mut() {
            h.terrain = Terrain::Desert;
            h.number = None;
        }
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::EndTurn)), "{pick:?}");
        }
    }

    #[test]
    fn it_ends_its_turn_after_fifteen_actions() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let h = homestead(&mut g, false);
        g.players[P0].hand = COST_CITY;
        for pick in all_picks(&g, P0, MAX_ACTIONS_PER_TURN - 1) {
            assert!(matches!(pick, Some(Action::BuildCity { vertex }) if vertex == h.v), "{pick:?}");
        }
        for pick in all_picks(&g, P0, MAX_ACTIONS_PER_TURN) {
            assert!(matches!(pick, Some(Action::EndTurn)), "{pick:?}");
        }
    }

    #[test]
    fn in_a_special_build_turn_it_builds_what_it_can_pay_for_and_never_trades_or_plays() {
        // Plenty in hand, a bank port-free board and a development card in hand: only building or ending is on the menu.
        let mut g = Game::new(names(2));
        flat(&mut g);
        homestead(&mut g, true);
        g.phase = Phase::SpecialBuild;
        g.players[P0].hand = Res::new(4, 4, 4, 4, 4);
        g.players[P0].dev[DevCard::Knight] = 1;
        g.players[P0].dev[DevCard::Monopoly] = 1;
        for pick in all_picks(&g, P0, 0) {
            let pick = pick.expect("the bot answers on its own mini-turn");
            assert!(
                matches!(
                    pick,
                    Action::BuildRoad { .. }
                        | Action::BuildSettlement { .. }
                        | Action::BuildCity { .. }
                        | Action::BuyDev
                        | Action::BuyDevWithDiamond
                        | Action::EndTurn
                ),
                "{pick:?}"
            );
            let mut after = g.clone();
            after.apply(P0, pick).expect("the rules allow what the bot chose in a special build turn");
        }

        // With nothing to spend the turn is simply handed on.
        g.players[P0].hand = Res::default();
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::EndTurn)), "{pick:?}");
        }

        // The cap on actions applies here too.
        g.players[P0].hand = Res::new(4, 4, 4, 4, 4);
        for pick in all_picks(&g, P0, MAX_ACTIONS_PER_TURN) {
            assert!(matches!(pick, Some(Action::EndTurn)), "{pick:?}");
        }
    }

    // ------------------------------------------------------------------
    // The robber and what comes of it
    // ------------------------------------------------------------------

    #[test]
    fn the_robber_goes_to_a_rivals_best_hex_and_never_onto_the_bots_own() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        let (x, y) = apart(&g);
        g.board.hexes[x].number = Some(6);
        g.board.hexes[y].number = Some(8);
        let vx = g.board.hexes[x].vertices[0];
        let (vy1, vy2) = (g.board.hexes[y].vertices[0], g.board.hexes[y].vertices[2]);
        g.buildings[vx] = Some(Building { owner: P1, city: false });
        g.buildings[vy1] = Some(Building { owner: P1, city: true });
        g.buildings[vy2] = Some(Building { owner: P0, city: false });
        g.phase = Phase::MoveRobber;
        g.current = P0;

        // The city is the better target, but the bot has a settlement on that hex too.
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::MoveRobber { hex }) if hex == x), "{pick:?}");
        }
        // Without it, the rival's city is the target.
        g.buildings[vy2] = None;
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::MoveRobber { hex }) if hex == y), "{pick:?}");
        }
    }

    #[test]
    fn the_robber_leans_on_whoever_leads() {
        let mut g = Game::new(names(3));
        flat(&mut g);
        let (x, y) = apart(&g);
        g.board.hexes[x].number = Some(6);
        g.board.hexes[y].number = Some(6);
        g.buildings[g.board.hexes[x].vertices[0]] = Some(Building { owner: P1, city: false });
        g.buildings[g.board.hexes[y].vertices[0]] = Some(Building { owner: P2, city: false });
        g.phase = Phase::MoveRobber;
        g.current = P0;

        g.longest_road_holder = Some(P1);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::MoveRobber { hex }) if hex == x), "{pick:?}");
        }
        g.longest_road_holder = Some(P2);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::MoveRobber { hex }) if hex == y), "{pick:?}");
        }
    }

    #[test]
    fn it_steals_from_the_biggest_hand_then_the_leader() {
        let mut g = Game::new(names(3));
        g.phase = Phase::Steal;
        g.current = P0;
        g.steal_candidates = vec![P1, P2];
        g.players[P1].hand = Res::new(1, 1, 0, 0, 0);
        g.players[P2].hand = Res::new(1, 1, 1, 1, 1);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::Steal { victim }) if victim == P2), "{pick:?}");
        }
        g.players[P1].hand = Res::new(1, 1, 1, 1, 1);
        g.longest_road_holder = Some(P1);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::Steal { victim }) if victim == P1), "{pick:?}");
        }
    }

    #[test]
    fn it_discards_what_its_target_does_not_need_even_when_it_is_not_its_turn() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        homestead(&mut g, false); // the best build is a city: 3 ore and 2 grain
        g.players[P0].hand = Res::new(4, 4, 3, 2, 0);
        g.phase = Phase::Discard;
        g.current = P1;
        g.discards = vec![(P0, 6)];
        for pick in all_picks(&g, P0, 0) {
            let Some(Action::Discard { cards }) = pick else { panic!("expected a discard, got {pick:?}") };
            assert_eq!(cards.total(), 6);
            assert_eq!((cards[Resource::Ore], cards[Resource::Grain]), (0, 0), "the city's cards stay in hand");
            assert!(g.players[P0].hand.covers(&cards));
        }
        assert!(all_picks(&g, P1, 0).iter().all(Option::is_none), "player 1 has nothing to discard");
    }

    #[test]
    fn a_volcano_pick_takes_what_the_target_lacks_and_waits_its_turn_in_the_queue() {
        let mut g = Game::new(names(2));
        flat(&mut g);
        homestead(&mut g, false);
        g.players[P0].hand = Res::new(0, 0, 3, 1, 0); // a city, one grain short
        g.await_pick_for_test(0, vec![(P0, 1)]);
        for pick in all_picks(&g, P0, 0) {
            assert!(matches!(pick, Some(Action::VolcanoPick { resource: Resource::Grain })), "{pick:?}");
        }
        g.await_pick_for_test(0, vec![(P1, 1), (P0, 1)]);
        assert!(all_picks(&g, P0, 0).iter().all(Option::is_none), "player 1 picks first");
        assert!(all_picks(&g, P1, 0).iter().all(Option::is_some));
    }

    // ------------------------------------------------------------------
    // People
    // ------------------------------------------------------------------

    #[test]
    fn a_bot_declines_offers_from_people_and_never_makes_any() {
        let mut g = Game::new(names(3));
        g.phase = Phase::Main;
        g.current = P0;
        g.rolled = true;
        g.players[P0].hand = Res::new(2, 0, 0, 0, 0);
        g.apply(P0, Action::OfferTrade { give: Res::new(1, 0, 0, 0, 0), want: Res::new(0, 1, 0, 0, 0) }).unwrap();
        let id = g.trades[0].id;
        for seat in [P1, P2] {
            for pick in all_picks(&g, seat, 0) {
                assert!(matches!(pick, Some(Action::RespondTrade { id: i, accept: false }) if i == id), "{pick:?}");
            }
        }
        g.apply(P1, Action::RespondTrade { id, accept: false }).unwrap();
        assert!(all_picks(&g, P1, 0).iter().all(Option::is_none), "answered once is enough");

        // A bot on turn never proposes anything.
        for pick in all_picks(&g, P0, 0) {
            assert!(!matches!(pick, Some(Action::OfferTrade { .. })), "{pick:?}");
        }
    }

    // ------------------------------------------------------------------
    // The driver
    // ------------------------------------------------------------------

    #[test]
    fn the_driver_moves_one_bot_at_a_time_at_a_human_pace_and_leaves_people_alone() {
        let mut g = Game::new(names(2));
        let mut rng = rng();
        let t0 = Instant::now();
        let mut driver = Driver::new(t0, &mut rng);
        let bot = |p: PlayerId| p == P0;

        assert!(!driver.step(&mut g, bot, t0, &mut rng), "the first move waits a moment");
        assert!(g.buildings.iter().all(Option::is_none));
        let t1 = t0 + secs(1);
        assert!(driver.step(&mut g, bot, t1, &mut rng), "a settlement");
        assert_eq!(g.buildings.iter().flatten().count(), 1);
        assert!(!driver.step(&mut g, bot, t1, &mut rng), "then a pause");
        let t2 = t1 + secs(1);
        assert!(driver.step(&mut g, bot, t2, &mut rng), "a road");
        assert_eq!(g.roads.iter().flatten().count(), 1);

        assert_eq!(g.current, P1, "player 1 is up, and is a person");
        assert!(!driver.step(&mut g, bot, t2 + secs(60), &mut rng));
        assert_eq!(g.buildings.iter().flatten().count(), 1);
    }

    // ------------------------------------------------------------------
    // Whole games
    // ------------------------------------------------------------------

    /// Bots play every seat with `choose`, applying each move through the rules. A move the rules refuse, or a moment
    /// when nobody has anything to do, fails the test. Returns the game and the most actions any seat took in a turn.
    fn play_out(mut g: Game, seed: u64, max_actions: usize) -> (Game, u32) {
        let mut rng = StdRng::seed_from_u64(seed);
        let now = Instant::now();
        let mut acted = vec![0u32; g.n];
        let mut most = 0;
        for step in 0..max_actions {
            if g.phase == Phase::GameOver {
                break;
            }
            for p in PlayerId::range(g.n) {
                if p != g.current {
                    acted[p.index()] = 0;
                }
            }
            let mut moved = false;
            for p in PlayerId::range(g.n) {
                let Some(action) = choose(&g, p, acted[p.index()], &mut rng) else { continue };
                let (ends, on_turn, shown) = (matches!(action, Action::EndTurn), p == g.current, format!("{action:?}"));
                g.apply_at(p, action, now).unwrap_or_else(|why| panic!("step {step}: seat {} tried {shown}: {why}", p.index()));
                acted[p.index()] = if ends { 0 } else { acted[p.index()] + u32::from(on_turn) };
                most = most.max(acted[p.index()]);
                moved = true;
                break;
            }
            assert!(moved, "step {step}: nobody can move in phase {:?} (current seat {})", g.phase, g.current.index());
        }
        (g, most)
    }

    fn check_games(label: &str, make: impl Fn() -> Game) {
        for seed in 0..2 {
            let (g, most) = play_out(make(), seed, 2500);
            let rolls: u32 = g.roll_counts.iter().sum();
            assert!(g.phase == Phase::GameOver || rolls > 10, "{label}: the game went nowhere ({rolls} rolls)");
            assert!(most <= MAX_ACTIONS_PER_TURN + 2, "{label}: a seat took {most} actions in one turn");
        }
    }

    fn start(n: usize, map: &str, settings: Settings, edit: impl Fn(&mut crate::map_def::MapDef)) -> Game {
        let mut def = crate::builtin::builtin(map).expect("built-in map").clone();
        edit(&mut def);
        let colors = PALETTE.iter().take(n).map(|c| c.to_string()).collect();
        Game::try_with_def(names(n), colors, TimerMode::Normal, settings, map, &def).expect("the game starts")
    }

    #[test]
    fn bots_play_standard_games_without_a_refused_move() {
        for n in 2..=4 {
            check_games(&format!("standard/{n}"), || start(n, "standard", Settings::default(), |_| {}));
        }
    }

    #[test]
    fn bots_fill_a_table_of_fifteen_without_a_refused_move() {
        for map in ["earth", "usa"] {
            check_games(&format!("{map}/15"), || start(15, map, Settings::default(), |_| {}));
        }
    }

    #[test]
    fn bots_play_on_volcanoes_and_over_bridges() {
        check_games("volcano/3", || {
            start(3, "standard", Settings::default(), |def| {
                def.terrain_pool.insert(Terrain::Fields, 2);
                def.terrain_pool.insert(Terrain::Volcano, 2);
            })
        });
        check_games("ranch/3", || {
            start(3, "standard", Settings::default(), |def| {
                def.terrain_pool.insert(Terrain::Fields, 2);
                def.terrain_pool.insert(Terrain::Ranch, 2);
            })
        });
        check_games("amalgam/3", || {
            start(3, "standard", Settings::default(), |def| {
                def.terrain_pool.insert(Terrain::Fields, 2);
                def.terrain_pool.insert(Terrain::AmalgamOfAbundance, 2);
                def.hexes.iter_mut().step_by(3).for_each(|h| h.mist = true);
            })
        });
        check_games("earth/4 bridges", || start(4, "earth", Settings { bridges: true, ..Settings::default() }, |_| {}));
        // The Alchemist (a bigger deck of them, so the bots hold some) and a discard limit that climbs.
        let alchemy = Settings { alchemist: true, variable_discard: true, discard_step_rolls: 3, discard_limit_cap: 9, dev_cards: 40, ..Settings::default() };
        check_games("standard/3 alchemist and variable discard", || start(3, "standard", alchemy, |_| {}));
    }

    #[test]
    fn bots_play_speed_games_without_a_refused_move() {
        for n in 2..=4usize {
            let mut g = start(n, "standard", Settings { speed: true, ..Settings::default() }, |_| {});
            let mut rng = StdRng::seed_from_u64(100 + n as u64);
            let mut now = Instant::now();
            for step in 0..6000 {
                if g.phase == Phase::GameOver {
                    break;
                }
                now += Duration::from_millis(300);
                g.tick(now);
                for p in PlayerId::range(g.n) {
                    let Some(action) = choose(&g, p, 0, &mut rng) else { continue };
                    let shown = format!("{action:?}");
                    g.apply_at(p, action, now).unwrap_or_else(|why| panic!("step {step}: seat {} tried {shown}: {why}", p.index()));
                    break;
                }
            }
            let rolls: u32 = g.roll_counts.iter().sum();
            assert!(g.phase == Phase::GameOver || rolls > 20, "speed/{n}: the game went nowhere ({rolls} rolls)");
        }
    }

    #[test]
    fn bots_play_with_odd_rules() {
        let odd = Settings { points_to_win: 8, friendly_robber: true, starting_settlements: 3, bank_ratio: 2, max_roads: 10, dev_cards: 0, city_points: 1, ..Settings::default() };
        check_games("standard/3 odd rules", || start(3, "standard", odd, |_| {}));
        let cities = Settings { starting_settlements: 1, starting_cities: 1, ..Settings::default() };
        check_games("standard/3 starting cities", || start(3, "standard", cities, |_| {}));
    }
    #[test]
    fn bot_weights_json_defaults_and_override() {
        let parsed: BotWeights = serde_json::from_str(r#"{"pip": 18}"#).unwrap();
        assert_eq!(parsed.pip, 18);
        assert_eq!(parsed.new_resource_bonus, BotWeights::DEFAULT.new_resource_bonus);
        assert_eq!(serde_json::from_str::<BotWeights>("{}").unwrap(), BotWeights::DEFAULT);

        // Raising dev_base above a settlement's score makes choose_with buy a dev card instead.
        let mut g = Game::new(names(2));
        flat(&mut g);
        homestead(&mut g, true);
        g.players[P0].hand = Res::new(1, 1, 1, 2, 2);
        let heavy_dev = BotWeights { dev_base: 500, ..BotWeights::DEFAULT };
        let action = choose_with(&g, P0, 0, &heavy_dev, &mut StdRng::seed_from_u64(1));
        assert!(matches!(action, Some(Action::BuyDev)), "{action:?}");
    }
}
