//! Points, the Longest Road, Largest Army and Harbourmaster awards, and winning.

use crate::log_event::LogEvent;
use crate::types::{DevCard, PerPlayer, PlayerId};
use super::{road_treewidth, Game, Phase, VpBreakdown};

/// Harbour points a player needs before they can hold the Harbourmaster card (`Settings::harbourmaster`).
pub const HARBOURMASTER_MIN: usize = 3;
/// What the Harbourmaster card is worth to its holder.
pub const HARBOURMASTER_POINTS: usize = 2;
/// What each city wall is worth.
pub const WALL_POINTS: usize = 1;

/// A game with at least this many road pieces per player (`Settings::max_roads`) finds the longest road with the
/// treewidth search (`road_treewidth.rs`). With fewer, a player's roads are too few for a plain search of every trail
/// to be slow, and it is used (`Game::longest_road_dfs`).
pub const TREEWIDTH_MIN_ROADS: u8 = 40;

impl Game {
    /// Whether this game's `max_roads` is big enough for `longest_road` to use the treewidth search.
    pub fn uses_treewidth_search(&self) -> bool {
        self.settings.max_roads >= TREEWIDTH_MIN_ROADS
    }

    /// The length of `p`'s longest road. Both searches give the same answer; which one runs depends on the
    /// game's `max_roads` (see `TREEWIDTH_MIN_ROADS`).
    pub fn longest_road(&self, p: PlayerId) -> usize {
        if self.uses_treewidth_search() {
            // `None` means the roads are too tangled for the treewidth search to take on: the plain one still can.
            if let Some(len) = self.longest_road_treewidth(p) {
                return len;
            }
        }
        self.longest_road_dfs(p)
    }

    /// `longest_road` by trying every trail from every corner of `p`'s roads. Quick for a few roads, exponential
    /// for many.
    pub(super) fn longest_road_dfs(&self, p: PlayerId) -> usize {
        let mut used = vec![false; self.roads.len()];
        let mut best = 0;
        for v in 0..self.board.vertices.len() {
            if self.board.vertices[v]
                .edges
                .iter()
                .any(|e| self.roads[e] == Some(p))
            {
                best = best.max(self.road_dfs(p, v, &mut used, 0, false));
            }
        }
        best
    }

    /// `longest_road` by dynamic programming over a tree decomposition of `p`'s roads, which stays fast however many
    /// roads there are as long as they aren't badly tangled. An opponent's settlement or city on a corner stops a
    /// road that arrives there, as in the plain search. `None` if the roads are too tangled for it.
    pub(super) fn longest_road_treewidth(&self, p: PlayerId) -> Option<usize> {
        let roads: Vec<(usize, usize)> = (0..self.roads.len())
            .filter(|&e| self.roads[e] == Some(p))
            .map(|e| (self.board.edges[e].a, self.board.edges[e].b))
            .collect();
        road_treewidth::longest_trail(&roads, &|v| matches!(self.buildings[v], Some(b) if b.owner != p))
    }

    /// `longest_road` for every player. The search is the costly part of a view (the plain one enumerates every trail
    /// in a road network). The result is kept until the roads or buildings change, so the
    /// award check and the broadcast that follows it share one search.
    pub fn longest_roads(&self) -> PerPlayer<usize> {
        if let Some(lens) = &*self.road_lens.borrow() {
            return lens.clone();
        }
        let lens = PerPlayer::from_fn(self.n, |p| self.longest_road(p));
        *self.road_lens.borrow_mut() = Some(lens.clone());
        lens
    }

    /// Forget the kept lengths. Whatever puts a road or a building on the board, or takes one off, must call
    /// this (`update_longest_road` does, and so do `place_road` and the setup settlement, which don't call it).
    /// A city replacing its own settlement needn't: only a building's owner matters to a road, not its size.
    pub(super) fn invalidate_road_lens(&mut self) {
        *self.road_lens.get_mut() = None;
    }

    fn road_dfs(&self, p: PlayerId, v: usize, used: &mut Vec<bool>, len: usize, arrived: bool) -> usize {
        // An opponent's settlement/city interrupts a road that arrives at it.
        if arrived {
            if let Some(b) = self.buildings[v] {
                if b.owner != p {
                    return len;
                }
            }
        }
        let mut best = len;
        for e in &self.board.vertices[v].edges {
            if self.roads[e] == Some(p) && !used[e] {
                used[e] = true;
                let next = self.board.edges[e].other(v);
                best = best.max(self.road_dfs(p, next, used, len + 1, true));
                used[e] = false;
            }
        }
        best
    }

    /// Every player's harbour points: 1 for each settlement and 2 for each city on a harbour (a corner of any harbour,
    /// whatever its kind). A building counts once, even on a corner that two harbours share. All zero unless the game
    /// has `Settings::harbourmaster`, so a game without it never shows any.
    pub fn harbour_points_all(&self) -> PerPlayer<usize> {
        let mut pts = PerPlayer::from_fn(self.n, |_| 0usize);
        if !self.settings.harbourmaster {
            return pts;
        }
        let mut seen: Vec<usize> = vec![];
        for port in &self.board.ports {
            for v in [port.a, port.b] {
                if seen.contains(&v) {
                    continue;
                }
                seen.push(v);
                if let Some(b) = self.buildings[v] {
                    pts[b.owner] += if b.city { 2 } else { 1 };
                }
            }
        }
        pts
    }

    /// `p`'s harbour points (see `harbour_points_all`).
    #[cfg(test)]
    pub fn harbour_points(&self, p: PlayerId) -> usize {
        self.harbour_points_all()[p]
    }

    /// Points visible to everyone: buildings and the three awards, but not Victory Point cards.
    pub fn vp_public(&self, p: PlayerId) -> usize {
        self.vp_breakdown(p).public()
    }

    /// Every point `p` holds, hidden Victory Point cards included.
    pub fn vp_total(&self, p: PlayerId) -> usize {
        self.vp_breakdown(p).total()
    }

    /// The parts of `vp_total(p)`: points from settlements, cities, city walls, Victory Point cards and the three awards.
    /// The one place points are counted; `vp_public` and `vp_total` are sums of these parts.
    pub fn vp_breakdown(&self, p: PlayerId) -> VpBreakdown {
        let s = &self.settings;
        let (mut settlements, mut cities) = (0, 0);
        for b in self.buildings.iter().flatten().filter(|b| b.owner == p) {
            if b.city {
                cities += s.city_points as usize;
            } else {
                settlements += s.settlement_points as usize;
            }
        }
        let pl = &self.players[p];
        let vp_cards = pl.dev[DevCard::VictoryPoint] as usize + pl.dev_new[DevCard::VictoryPoint] as usize;
        let award = |holder: Option<PlayerId>, points: u8| if holder == Some(p) { points as usize } else { 0 };
        VpBreakdown {
            settlements,
            cities,
            city_walls: WALL_POINTS
                * self.walls.iter().filter(|&&v| matches!(self.buildings[v], Some(b) if b.owner == p)).count(),
            dev_cards: vp_cards * s.vp_card_points as usize,
            largest_army: award(self.largest_army_holder, s.largest_army_points),
            longest_road: award(self.longest_road_holder, s.longest_road_points),
            harbourmaster: award(self.harbourmaster_holder, HARBOURMASTER_POINTS as u8),
        }
    }

    /// Called after every change to the roads or buildings, so it starts from a fresh search.
    pub(super) fn update_longest_road(&mut self) {
        self.invalidate_road_lens();
        let lens = self.longest_roads();
        let max = *lens.iter().max().unwrap();
        let top: Vec<PlayerId> = PlayerId::range(self.n).filter(|&p| lens[p] == max).collect();
        let old = self.longest_road_holder;
        let new = if max < self.settings.longest_road_min as usize {
            None
        } else if old.map_or(false, |h| top.contains(&h)) {
            old
        } else if top.len() == 1 {
            Some(top[0])
        } else {
            None
        };
        if new != old {
            self.longest_road_holder = new;
            match new {
                Some(p) => self.log(LogEvent::LongestRoadTaken { player: p, roads: lens[p] }),
                None => self.log(LogEvent::LongestRoadLost),
            }
        }
    }

    /// Called after every change to the buildings (a settlement or city is built, a starting piece is placed, lava
    /// hits one), to hand the Harbourmaster card on. The first player to reach `HARBOURMASTER_MIN` harbour points
    /// takes it, and a player must have *more* harbour points than the holder to take it from them (a tie keeps it
    /// where it is). Like Longest Road, the card is held by whoever has the most: if the holder drops below
    /// `HARBOURMASTER_MIN`, or is passed by two players at once (lava can do both), it goes unclaimed until one
    /// player is clearly ahead.
    pub(super) fn update_harbourmaster(&mut self) {
        if !self.settings.harbourmaster {
            return;
        }
        let pts = self.harbour_points_all();
        let max = *pts.iter().max().unwrap();
        let top: Vec<PlayerId> = PlayerId::range(self.n).filter(|&p| pts[p] == max).collect();
        let old = self.harbourmaster_holder;
        let new = if max < HARBOURMASTER_MIN {
            None
        } else if old.map_or(false, |h| top.contains(&h)) {
            old
        } else if top.len() == 1 {
            Some(top[0])
        } else {
            None
        };
        if new != old {
            self.harbourmaster_holder = new;
            match new {
                Some(p) => self.log(LogEvent::HarbourmasterTaken { player: p, points: pts[p] }),
                None => self.log(LogEvent::HarbourmasterLost),
            }
        }
    }

    pub(super) fn update_largest_army(&mut self, p: PlayerId) {
        let k = self.players[p].knights;
        if k < self.settings.largest_army_min || self.largest_army_holder == Some(p) {
            return;
        }
        let beats = match self.largest_army_holder {
            None => true,
            Some(h) => k > self.players[h].knights,
        };
        if beats {
            self.largest_army_holder = Some(p);
            self.log(LogEvent::LargestArmyTaken { player: p, knights: k });
        }
    }

    pub(super) fn check_win(&mut self) {
        self.check_win_for(None);
    }

    /// Declare the winner if somebody has reached the points target. A classic game only looks at the player whose
    /// turn it is. In Speed mode there are no turns, so anybody who has the points wins the moment they have them:
    /// `actor` (whoever's action this was) first if several have, else whoever has the most.
    ///
    /// Nobody wins in the Special Build Phase, where `current` is whoever's mini-turn it is: a player who gets to the
    /// target there holds it until their own regular turn, and wins as that turn begins (this runs again after the
    /// action or the timeout that ends the phase, by which time `current` is the player whose turn it is).
    pub(super) fn check_win_for(&mut self, actor: Option<PlayerId>) {
        if matches!(self.phase, Phase::Setup | Phase::SpecialBuild | Phase::GameOver) {
            return;
        }
        let target = self.settings.points_to_win as usize;
        let p = if self.settings.speed {
            let reached: Vec<PlayerId> = PlayerId::range(self.n).filter(|&q| self.vp_total(q) >= target).collect();
            match actor {
                _ if reached.is_empty() => return,
                Some(a) if reached.contains(&a) => a,
                _ => reached
                    .iter()
                    .copied()
                    .max_by_key(|&q| (self.vp_total(q), std::cmp::Reverse(q.index())))
                    .unwrap_or(reached[0]),
            }
        } else {
            self.current
        };
        if self.vp_total(p) >= target {
            self.winner = Some(p);
            self.phase = Phase::GameOver;
            self.trades.clear();
            let points = self.vp_total(p);
            self.log(LogEvent::Won { player: p, points });
        }
    }
}
