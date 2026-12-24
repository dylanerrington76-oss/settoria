//! Volcanoes, gold fields and ranches: the picks when their number is rolled, and the lava that follows a volcano.
//!
//! What a hex does here is read from its row in `TERRAIN_SPECS` (terrain.rs): `YieldKind::FreePick` says how many
//! cards a building gets, `triggers_on` when, `post_roll_effect` what follows the picks of a roll and
//! `robber_blocks_yield` and `robber_blocks_post_effect` what the robber stops. Gold uses the same queue and the same
//! `Phase::VolcanoPick` as a volcano; it differs only in its row: no lava flows afterwards (see `Game::finish_pick_hex`).
//! Its log events are `GoldPicked` and `GoldBlocked`: the two sets of events are named for the terrains there are, and a
//! hex with free picks but no effect logs the gold way.
//!
//! A ranch (`YieldKind::Exchange`) uses the same queue and phase too, but its picks are paid for: when it comes up, each
//! player's sheep go back to the bank first (`Game::take_exchange`) and they are owed one pick for each.
//!
//! The same picks are used by a last starting settlement and by a road that turns mist over. While somebody is
//! choosing, `Game::pending_pick` says where, who and why (`PickReason`).

use crate::log_event::{LavaEffect, LogEvent};
use crate::terrain::{PostRollEffect, Trigger};
use crate::types::{PlayerId, Res, Resource};
use rand::Rng;
use serde::Serialize;
use std::collections::VecDeque;
use super::{Building, Game, Phase};

/// One lava flow: the volcano, the die that said where it ran, and the corner it ran down to.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Lava {
    pub hex: usize,
    /// 1 to 6: the volcano's corners are numbered clockwise from the upper right (corner `i` of
    /// `Hex::vertices` is `i + 1`).
    pub die: u8,
    pub vertex: usize,
}

/// Why somebody is picking free cards. It decides the log line a pick writes, whether the card counts as dice income,
/// whether lava follows, and where the game goes when the picking is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickReason {
    /// The number of a volcano or gold field was rolled.
    Roll,
    /// The number of a ranch was rolled: the picks have been paid for with sheep.
    RanchSwap,
    /// A player's last starting settlement (or city) touches a volcano or gold field.
    LastSetupSettlement,
    /// A road or bridge turned over a gold field or volcano that was under mist.
    Mist {
        /// Who picks: the player whose road it was.
        player: PlayerId,
        /// The phase the road was built in, which the game goes back to.
        resume: Phase,
    },
}

impl PickReason {
    /// The phase the game goes to when every pick has been made.
    fn resume(self) -> Phase {
        match self {
            // A number is only rolled on the way to the main phase.
            PickReason::Roll | PickReason::RanchSwap => Phase::Main,
            // The player still has the road for their settlement to place.
            PickReason::LastSetupSettlement => Phase::Setup,
            PickReason::Mist { resume, .. } => resume,
        }
    }
}

/// Free picks that are being made. A game has one while `Game::phase` is `Phase::VolcanoPick` (and keeps it if it is
/// won in the middle of one).
#[derive(Clone, Debug)]
pub struct PendingPick {
    pub reason: PickReason,
    /// The hex being picked at.
    pub hex: usize,
    /// Who still takes how many cards here: `(player, cards)`, never empty. Only the first player picks; the bank
    /// can never be asked for a card it doesn't have, because picks are made one at a time.
    pub owed: Vec<(PlayerId, u8)>,
    /// The hexes still to come after this one, in order.
    pub later: VecDeque<usize>,
}

impl Game {
    /// Whose free pick it is, if anybody is picking.
    pub fn next_picker(&self) -> Option<PlayerId> {
        self.pending_pick.as_ref().and_then(|pick| pick.owed.first()).map(|&(p, _)| p)
    }

    /// Why the pick under way is being made, if there is one.
    pub(super) fn pick_reason(&self) -> Option<PickReason> {
        self.pending_pick.as_ref().map(|pick| pick.reason)
    }

    /// Who is still owed cards at the hex being picked at; empty when nobody is picking.
    #[cfg(test)]
    pub(super) fn picks_owed(&self) -> &[(PlayerId, u8)] {
        self.pending_pick.as_ref().map_or(&[], |pick| &pick.owed)
    }

    /// The hex being picked at.
    #[cfg(test)]
    pub(super) fn picking_at(&self) -> Option<usize> {
        self.pending_pick.as_ref().map(|pick| pick.hex)
    }

    /// Put the game in the middle of a rolled pick, for tests outside `game/`.
    #[cfg(test)]
    pub(crate) fn await_pick_for_test(&mut self, hex: usize, owed: Vec<(PlayerId, u8)>) {
        self.pending_pick = Some(PendingPick { reason: PickReason::Roll, hex, owed, later: VecDeque::new() });
        self.phase = Phase::VolcanoPick;
    }

    /// A non-7 was rolled: every hex carrying that number that has free picks or an effect to resolve
    /// (`TerrainSpec::resolves_after_roll`: every volcano and gold field) comes up, one after the
    /// other. For each, the players with a building on it pick their free resources, and then (for a volcano
    /// only) the lava flows. A volcano with no building on it doesn't erupt at all (no lava, nothing in the
    /// log), and a gold field with no building on it is skipped. If no such hex has the number, or none of
    /// them is built on, nothing happens and the phase stays `Main`.
    ///
    /// Gold uses the same queue and the same `Phase::VolcanoPick` as a volcano. The only differences are in its row of
    /// the table: no lava flows afterwards (see `finish_pick_hex`) and its log events are `GoldPicked` and `GoldBlocked`.
    pub(super) fn start_volcanoes(&mut self, roll: u8) {
        let hexes = (0..self.board.hexes.len())
            .filter(|&h| self.board.hexes[h].terrain.spec().resolves_after_roll() && self.board.hexes[h].number == Some(roll))
            .collect();
        self.start_picks(PickReason::Roll, hexes);
    }

    /// Whether any player has a settlement or city on a corner of the volcano `hex`.
    fn volcano_occupied(&self, hex: usize) -> bool {
        self.board.hexes[hex].vertices.iter().any(|&v| self.buildings[v].is_some())
    }

    /// Whether the robber is on `hex` and its terrain says that stops the hex's yield.
    fn yield_blocked(&self, hex: usize) -> bool {
        hex == self.robber && self.board.hexes[hex].terrain.spec().robber_blocks_yield
    }

    /// A ranch's number came up. Each player with buildings on `hex` must hand the bank one card of `give` for every swap
    /// their buildings are worth (`each` for a settlement, twice that for a city), as far as their hand goes, and is
    /// returned here as owed one pick for each. Everybody's cards go back before anybody picks, and the number is fixed
    /// now, so a sheep taken in a pick can't be handed in again at the same ranch.
    fn take_exchange(&mut self, hex: usize, give: Resource, each: u8) -> Vec<(PlayerId, u8)> {
        // (the robber is mentioned whoever holds what: saying it only to sheep owners would tell the table about their hands)
        if self.yield_blocked(hex) && !self.volcano_cards(hex, each, |v| self.robber_stops(hex, v)).is_empty() {
            self.log(LogEvent::RanchBlocked { hex });
        }
        let mut owed = vec![];
        for (p, worth) in self.volcano_owed(hex, each) {
            let count = worth.min(self.players[p].hand[give]);
            if count == 0 {
                continue;
            }
            self.players[p].hand[give] -= count;
            self.bank[give] += count;
            self.log(LogEvent::RanchReturned { player: p, count });
            owed.push((p, count));
        }
        owed
    }

    /// Whether `hex` is one of the free-pick hexes that has no effect after the picks (gold), which the log words as gold.
    fn logs_as_gold(&self, hex: usize) -> bool {
        self.board.hexes[hex].terrain.spec().post_roll_effect == PostRollEffect::None
    }

    /// Free picks a hex owes after a roll: `each` cards for a settlement on it, twice that for a city, in turn order from
    /// the player whose turn it is. While the robber sits on a hex whose row says he stops its yield, only walled cities
    /// are owed anything (he stops production, not eruptions).
    fn volcano_owed(&self, hex: usize, each: u8) -> Vec<(PlayerId, u8)> {
        self.volcano_cards(hex, each, |v| !self.robber_stops(hex, v))
    }

    /// The cards the buildings on the corners of `hex` that `counts` accepts are worth when its number comes up (`each`
    /// for a settlement, twice that for a city).
    fn volcano_cards(&self, hex: usize, each: u8, counts: impl Fn(usize) -> bool) -> Vec<(PlayerId, u8)> {
        let start = self.order.iter().position(|&x| x == self.current).unwrap_or(0);
        (0..self.n)
            .map(|i| self.order[(start + i) % self.n])
            .filter_map(|p| {
                let cards: u8 = self.board.hexes[hex]
                    .vertices
                    .iter()
                    .filter(|&&v| counts(v))
                    .filter_map(|&v| self.buildings[v])
                    .filter(|b| b.owner == p)
                    .map(|b| each * if b.city { 2 } else { 1 })
                    .sum();
                (cards > 0).then_some((p, cards))
            })
            .collect()
    }

    /// Go through `hexes` in order until one of them owes somebody a choice, and wait for that. A hex that owes
    /// nobody is finished on the spot, and after the last the game goes on (`PickReason::resume`).
    pub(super) fn start_picks(&mut self, mut reason: PickReason, mut hexes: VecDeque<usize>) {
        self.pending_pick = None;
        while let Some(hex) = hexes.pop_front() {
            let Some((why, owed)) = self.open_pick_hex(reason, hex) else { continue };
            reason = why;
            if self.anyone_can_pick(&owed) {
                self.phase = Phase::VolcanoPick;
                self.pending_pick = Some(PendingPick { reason, hex, owed, later: hexes });
                return;
            }
            self.finish_pick_hex(reason, hex);
        }
        self.phase = reason.resume();
    }

    /// Start on `hex` in a run of picks begun for `reason`: what the picks at this hex are for (a rolled number may
    /// come up on a ranch or on anything else) and who is owed how many. `None` if nothing at all happens there.
    fn open_pick_hex(&mut self, reason: PickReason, hex: usize) -> Option<(PickReason, Vec<(PlayerId, u8)>)> {
        let spec = self.board.hexes[hex].terrain.spec();
        match reason {
            // A hex a road turned over: the free pick of its row for whoever built the road. Nobody need be on
            // the hex, and the robber can't be (it never goes to a hex under mist).
            PickReason::Mist { player, .. } => Some((reason, vec![(player, spec.pick_on(Trigger::MistReveal).unwrap_or(1))])),
            // A volcano nobody is on doesn't erupt. (This is checked as each one comes up, not when the dice
            // were rolled: the lava of an earlier volcano may just have wrecked the last building here.)
            _ if !self.volcano_occupied(hex) => None,
            PickReason::LastSetupSettlement => {
                let each = spec.pick_on(Trigger::LastSetupSettlement).unwrap_or(1);
                let count = each * if self.setup_is_city() { 2 } else { 1 };
                Some((reason, vec![(self.current, count)]))
            }
            PickReason::Roll | PickReason::RanchSwap => Some(match spec.exchange_on(Trigger::Roll) {
                Some((give, each)) => (PickReason::RanchSwap, self.take_exchange(hex, give, each)),
                None => (PickReason::Roll, self.rolled_picks(hex)),
            }),
        }
    }

    /// The free picks a volcano or gold field gives when its number is rolled, noting what the robber cost.
    fn rolled_picks(&mut self, hex: usize) -> Vec<(PlayerId, u8)> {
        let each = self.board.hexes[hex].terrain.spec().pick_on(Trigger::Roll).unwrap_or(0);
        let owed = self.volcano_owed(hex, each);
        if each > 0 && self.yield_blocked(hex) {
            // What the robber cost the players on it: the picks they would have had.
            let lost = self.volcano_cards(hex, each, |v| self.robber_stops(hex, v));
            for &(p, cards) in &lost {
                self.players[p].stats.blocked += u32::from(cards);
            }
            // (with only walled cities on the hex the robber costs nobody anything, so there is nothing to say)
            if !lost.is_empty() {
                if self.logs_as_gold(hex) {
                    self.log(LogEvent::GoldBlocked { hex });
                } else {
                    self.log(LogEvent::VolcanoBlocked { hex });
                }
            }
        }
        owed
    }

    /// Whether there is still a choice to make among the picks in `owed`. With an empty bank there is none, however
    /// many are owed, and that is said in the log.
    fn anyone_can_pick(&mut self, owed: &[(PlayerId, u8)]) -> bool {
        if owed.is_empty() {
            return false;
        }
        if self.bank.total() == 0 {
            self.log(LogEvent::VolcanoBankEmpty);
            return false;
        }
        true
    }

    /// The picks at `hex` are over: a volcano whose number was rolled now erupts.
    fn finish_pick_hex(&mut self, reason: PickReason, hex: usize) {
        // (the volcanoes beside a starting settlement, or turned over by a road, only give their card; they don't
        // erupt. Neither does gold: it gives its card and that is all)
        let rolled = match reason {
            PickReason::Roll | PickReason::RanchSwap => true,
            PickReason::LastSetupSettlement | PickReason::Mist { .. } => false,
        };
        let spec = self.board.hexes[hex].terrain.spec();
        if rolled && spec.post_roll_effect == PostRollEffect::LavaFlow && !(hex == self.robber && spec.robber_blocks_post_effect) {
            self.erupt(hex);
        }
    }

    pub(super) fn do_volcano_pick(&mut self, p: PlayerId, r: Resource) -> Result<(), String> {
        if self.phase != Phase::VolcanoPick {
            return Err("There is no volcano to take a resource from right now".into());
        }
        match self.next_picker() {
            Some(q) if q == p => {}
            Some(_) => return Err("It's not your pick".into()),
            None => return Err("There is nothing to pick".into()),
        }
        if self.bank[r] == 0 {
            return Err(format!("The bank has no {} left", r.name()));
        }
        let Some(mut pick) = self.pending_pick.take() else { return Err("There is nothing to pick".into()) };
        self.bank[r] -= 1;
        self.players[p].hand[r] += 1;
        if pick.reason == PickReason::Roll {
            // (a starting card is not dice income, like the cards a last starting settlement collects; nor is
            // the card for turning over a hex, nor a card a sheep paid for at a ranch)
            let mut card = Res::ZERO;
            card[r] = 1;
            self.add_dice_income(p, &card);
        }
        pick.owed[0].1 -= 1;
        if pick.owed[0].1 == 0 {
            pick.owed.remove(0);
        }
        self.log(match pick.reason {
            PickReason::Mist { .. } => LogEvent::MistPicked { player: p, resource: r },
            PickReason::RanchSwap => LogEvent::RanchPicked { player: p, resource: r },
            PickReason::Roll | PickReason::LastSetupSettlement if self.logs_as_gold(pick.hex) => LogEvent::GoldPicked { player: p, resource: r },
            PickReason::Roll | PickReason::LastSetupSettlement => LogEvent::VolcanoPicked { player: p, resource: r },
        });
        if self.anyone_can_pick(&pick.owed) {
            self.pending_pick = Some(pick);
        } else {
            self.finish_pick_hex(pick.reason, pick.hex);
            self.start_picks(pick.reason, pick.later);
        }
        Ok(())
    }

    /// Lava flows from `hex`: a die says which of the volcano's six corners it runs down (they are numbered
    /// 1 to 6, clockwise from the upper right). A settlement there is destroyed and goes back to its owner's
    /// stock; a city is reduced to a settlement. If the owner has no settlement piece to put in the city's
    /// place, the settlement is built anyway but is on loan (see `Game::damaged`).
    fn erupt(&mut self, hex: usize) {
        let die: u8 = rand::thread_rng().gen_range(1..=6);
        self.erupt_with(hex, die);
    }

    pub(super) fn erupt_with(&mut self, hex: usize, die: u8) {
        let vertex = self.board.hexes[hex].vertices[usize::from(die) - 1];
        self.lava = Some(Lava { hex, die, vertex });
        let walled = self.has_wall(vertex);
        let (effect, owner) = match self.buildings[vertex] {
            None => (LavaEffect::Nothing, None),
            Some(Building { owner, city: false }) => {
                self.buildings[vertex] = None;
                if let Some(i) = self.damaged.iter().position(|&d| d == vertex) {
                    // On loan: there was no piece from the stock to give back.
                    self.damaged.remove(i);
                } else if let Some(i) = self.damaged.iter().position(|&d| matches!(self.buildings[d], Some(b) if b.owner == owner)) {
                    // The piece that comes home pays back one of this player's loans instead of the stock.
                    self.damaged.remove(i);
                } else {
                    self.players[owner].settlements_left += 1;
                }
                (LavaEffect::Destroyed, Some(owner))
            }
            Some(Building { owner, city: true }) => {
                self.buildings[vertex] = Some(Building { owner, city: false });
                self.players[owner].cities_left += 1;
                if self.players[owner].settlements_left > 0 {
                    self.players[owner].settlements_left -= 1;
                } else {
                    self.damaged.push(vertex);
                }
                (LavaEffect::Demoted, Some(owner))
            }
        };
        self.log(LogEvent::LavaFlow { hex, die, effect, owner });
        // Only a city has a wall, so this is a city that has just been demoted: the wall goes back to stock.
        if let (true, Some(owner)) = (walled, owner) {
            self.walls.retain(|&v| v != vertex);
            self.players[owner].walls_left += 1;
            self.log(LogEvent::WallDestroyed { player: owner });
        }
        // A destroyed settlement no longer blocks the roads that ran past it.
        self.update_longest_road();
        // A destroyed settlement or a demoted city on a harbour is harbour points lost.
        self.update_harbourmaster();
    }
}
