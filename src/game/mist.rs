//! Mist: hexes that start face down.
//!
//! A map can mark hexes with `mist` (`HexDef::mist`). Nobody is told what such a hex is, or what token it carries,
//! until a road or bridge is built with one of its ends on a corner of the hex; then the hex is turned over for
//! everybody and its builder gets a card for it: 1 of the hex's resource, or, for a gold field or a volcano (which
//! make no resource of their own), a free card of their choice, or, for a diamond mine, a diamond. A desert gives
//! nothing. If the bank has none of the resource, nothing is given.
//!
//! The pick of a gold field or volcano uses the volcano's own phase and queue (see `Game::advance_volcano`), with
//! `mist_pick` set so that no lava flows, nothing counts as dice income, and the game goes back to what the
//! player was doing afterwards.
//!
//! Two rules keep the hidden hexes hidden: no starting settlement may touch one (`Game::setup_spot_free`), and
//! the robber may not go to one (`Game::robber_hexes`). Every other building is joined to a road, and the road
//! turned over the hexes around its ends, so no building is ever next to a hex under mist.

use crate::board::Terrain;
use crate::log_event::LogEvent;
use crate::terrain::Trigger;
use crate::types::PlayerId;
use super::{Game, Phase};

/// Free picks owed to a player for gold fields or volcanoes that a road has just turned over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MistPick {
    /// Who picks: the player whose road turned the hexes over.
    pub player: PlayerId,
    /// The phase to go back to when every pick has been made.
    pub resume: Phase,
}

impl Game {
    /// Whether `hex` is still face down.
    pub fn hex_hidden(&self, hex: usize) -> bool {
        self.mist.get(hex).copied().unwrap_or(false)
    }

    /// Whether any hex round corner `v` is still face down.
    pub fn touches_mist(&self, v: usize) -> bool {
        self.board.vertices[v].hexes.iter().any(|h| self.hex_hidden(h))
    }

    /// The hexes that began under mist and have been turned over, as `(hex, terrain, number)` in hex order. This is
    /// how a client learns what they are (`GameView::revealed`); the board it is sent never says.
    pub fn revealed(&self) -> Vec<(usize, Terrain, Option<u8>)> {
        self.board
            .hexes
            .iter()
            .enumerate()
            .filter(|(i, h)| h.mist && !self.hex_hidden(*i))
            .map(|(i, h)| (i, h.terrain, h.number))
            .collect()
    }

    /// `p` has just built the road or bridge `edge`: turn over every hex under mist that has a corner at either
    /// end of it, give `p` what each is worth, and, if `p` has free picks coming (gold, volcano), start them.
    ///
    /// Call this last, once everything else the build changes (the phase included) is settled: when picks are owed,
    /// the game returns to the phase it is in now.
    pub(super) fn lift_mist(&mut self, p: PlayerId, edge: usize) {
        let ends = [self.board.edges[edge].a, self.board.edges[edge].b];
        let mut lifted: Vec<usize> = vec![];
        for v in ends {
            for h in &self.board.vertices[v].hexes {
                if self.hex_hidden(h) && !lifted.contains(&h) {
                    lifted.push(h);
                }
            }
        }
        if lifted.is_empty() {
            return;
        }
        lifted.sort_unstable();
        let mut picks = vec![];
        for h in lifted {
            self.mist[h] = false;
            let terrain = self.board.hexes[h].terrain;
            let spec = terrain.spec();
            let mut card = None;
            if let Some(r) = spec.fixed_on(Trigger::MistReveal) {
                if self.bank[r] > 0 {
                    self.bank[r] -= 1;
                    self.players[p].hand[r] += 1;
                    card = Some(r);
                }
            } else if spec.pick_on(Trigger::MistReveal).is_some() {
                picks.push(h);
            }
            self.log(LogEvent::MistLifted { player: p, hex: h, terrain, card });
            if let Some(each) = spec.diamonds_on(Trigger::MistReveal) {
                // A diamond mine turned over pays its diamond to whoever's road did it (there is no bank to run short).
                self.award_diamonds(p, u32::from(each));
            }
        }
        if !picks.is_empty() {
            self.mist_pick = Some(MistPick { player: p, resume: self.phase });
            self.volcano_queue = picks;
            self.volcano_active = None;
            self.volcano_picks.clear();
            self.advance_volcano();
        }
    }
}
