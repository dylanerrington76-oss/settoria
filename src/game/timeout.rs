//! `Game::tick`: when a countdown has run out, the server plays the move for the player who timed out.

use crate::board::is_hot;
use crate::log_event::LogEvent;
use crate::types::{Res, Resource};
use rand::seq::SliceRandom;
use std::time::{Duration, Instant};
use super::{Clock, ClockKind, Game, Phase};

impl Game {
    /// Fire the running countdown if it has run out, taking the automatic action for
    /// the player who timed out. Returns true if the game changed (so the caller
    /// should broadcast).
    pub fn tick(&mut self, now: Instant) -> bool {
        let Some(c) = self.clock else { return false };
        if now < c.deadline {
            return false;
        }
        let p = c.player;
        if !matches!(c.kind, ClockKind::AutoRoll | ClockKind::SpecialBuild) {
            // (the automatic roll is not anybody running out of time, and a Special Build mini-turn that is let run out
            // is how most players pass: it would put a line in the log for each of them after every turn)
            self.log(LogEvent::TimedOut { player: p, kind: c.kind });
        }
        let mut rng = rand::thread_rng();
        match c.kind {
            ClockKind::SetupSettlement => {
                if let Some(&v) = self.legal(p).settlements.choose(&mut rng) {
                    let _ = self.do_build_settlement(p, v);
                }
            }
            ClockKind::SetupCity => {
                if let Some(&v) = self.legal(p).cities.choose(&mut rng) {
                    let _ = self.do_build_city(p, v);
                }
            }
            ClockKind::SetupRoad => {
                if let Some(&e) = self.legal(p).roads.choose(&mut rng) {
                    let _ = self.do_build_road(p, e);
                }
            }
            ClockKind::Roll => {
                let _ = self.do_roll();
            }
            ClockKind::AutoRoll => self.speed_roll(),
            ClockKind::SpecialBuild => self.end_special_build(),
            ClockKind::Discard => {
                while self.phase == Phase::Discard {
                    let Some(&(q, need)) = self.discards.first() else { break };
                    let mut pool: Vec<Resource> = Resource::ALL
                        .iter()
                        .flat_map(|&r| std::iter::repeat(r).take(self.players[q].hand[r] as usize))
                        .collect();
                    pool.shuffle(&mut rng);
                    let mut cards = Res::ZERO;
                    for &r in pool.iter().take(need as usize) {
                        cards[r] += 1;
                    }
                    if self.do_discard(q, cards).is_err() {
                        break;
                    }
                }
            }
            ClockKind::Robber => {
                let allowed = self.robber_hexes(p);
                let hot: Vec<usize> = allowed
                    .iter()
                    .copied()
                    .filter(|&h| is_hot(self.board.hexes[h].number))
                    .collect();
                // Normally one of the four 6/8 hexes; any allowed hex if Friendly Robber rules those out.
                let target = hot.choose(&mut rng).copied().or_else(|| allowed.choose(&mut rng).copied());
                if let Some(h) = target {
                    let _ = self.do_move_robber(p, h);
                }
            }
            ClockKind::Volcano | ClockKind::Ranch => {
                // Every pick this player still owes is made at random from what the bank has.
                while self.phase == Phase::VolcanoPick && matches!(self.volcano_picks.first(), Some(&(q, _)) if q == p) {
                    let open: Vec<Resource> = Resource::ALL.iter().copied().filter(|&r| self.bank[r] > 0).collect();
                    let Some(&r) = open.choose(&mut rng) else { break };
                    if self.do_volcano_pick(p, r).is_err() {
                        break;
                    }
                }
            }
            ClockKind::Steal => {
                if let Some(&victim) = self.steal_candidates.clone().choose(&mut rng) {
                    let _ = self.do_steal(victim);
                }
            }
            ClockKind::Turn => {
                // Free roads from Road Building that were never placed are placed at random.
                while self.phase == Phase::RoadBuilding {
                    let Some(&e) = self.legal_roads(p).choose(&mut rng) else { break };
                    if self.do_build_road(p, e).is_err() {
                        break;
                    }
                }
                // (A road may have turned over a gold field or volcano whose free pick is still to be made. The pick
                // comes first, back to the turn after it; the turn's clock has run out, so the next tick ends it:
                // `sync_clock` keeps a spent turn clock running, also when the pick leads back to `Phase::Roll`.)
                if self.phase != Phase::VolcanoPick {
                    // The turn is over, whatever phase it was left in: placing the free roads goes on to
                    // `resume_phase()`, which is `Phase::Roll` when Road Building was played before rolling, and
                    // `do_end_turn` only accepts `Phase::Main`. The roll that never happened is forfeited.
                    self.phase = Phase::Main;
                    self.road_building_left = 0;
                    let _ = self.do_end_turn();
                }
            }
        }
        self.check_win();
        self.prune_trades();
        self.sync_clock(now);
        if c.kind == ClockKind::AutoRoll {
            // A roll starts the countdown afresh, and a 7 (or a volcano) that has taken the clock away must not
            // hand back the zero that was left on it.
            self.roll_left = None;
            // If the same countdown is still the one running (an ordinary roll), it starts again with the time the
            // rolls made so far call for: with a variable roll timer that is longer than the one that just ran out.
            let total = Duration::from_secs(self.speed_roll_secs_now());
            if let Some(n) = self.clock.as_mut() {
                if n.kind == ClockKind::AutoRoll {
                    n.total = total;
                    n.deadline = now + total;
                }
            }
        }
        // Safety net: if the action somehow left the same countdown running, restart
        // it rather than firing again on the next tick.
        if let Some(n) = self.clock {
            if n.player == c.player && n.kind == c.kind && n.deadline <= now {
                self.clock = Some(Clock { deadline: now + n.total, ..n });
            }
        }
        self.record(now);
        true
    }
}
