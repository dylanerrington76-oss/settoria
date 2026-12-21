//! Diamonds: what a diamond mine pays, and the exchange of a diamond for a development card.
//!
//! A diamond mine (`Terrain::DiamondMine`) pays diamonds instead of cards: `YieldKind::Diamonds` in its row of
//! `TERRAIN_SPECS` says how many a settlement gets (a city gets twice that) and `triggers_on` when: a roll of its number
//! (`Game::distribute`), a last starting placement beside it (`Game::place_starting_building`) and a road turning it over
//! from mist (`Game::lift_mist`). The robber on the mine stops its diamonds on a roll, like any other hex.
//!
//! Diamonds are `Player::diamonds`, not part of `Player::hand`, and that is the whole of the rules that keep them safe:
//! the discard limit, discarding and stealing all read the hand, so a diamond never counts towards the limit and the robber
//! can't take one. The supply is unlimited (the development deck is what runs out). Every seat sees every player's count.
//!
//! One diamond buys one development card in the player's own main phase or Special Build mini-turn (any time in Speed mode), exactly as if they had
//! paid `COST_DEV`: the card is not playable until the next turn (the next roll in Speed mode), it counts as bought for the
//! stats and earns the turn clock's time bonus.

use super::Game;
use crate::log_event::LogEvent;
use crate::types::PlayerId;

impl Game {
    /// Pay `p` `count` diamonds: they go to the player, to their lifetime stat, and the log says so. (No bank is involved.)
    pub(super) fn award_diamonds(&mut self, p: PlayerId, count: u32) {
        if count == 0 {
            return;
        }
        self.players[p].diamonds += count;
        self.players[p].stats.diamonds_earned += count;
        self.log(LogEvent::DiamondsCollected { player: p, count });
    }

    /// Exchange one of `p`'s diamonds for the top card of the development deck.
    pub(super) fn do_buy_dev_with_diamond(&mut self, p: PlayerId) -> Result<(), String> {
        if !self.phase.spends_cards() {
            return Err("You can't exchange a diamond right now".into());
        }
        if self.players[p].diamonds == 0 {
            return Err("You have no diamonds to exchange".into());
        }
        if self.deck.is_empty() {
            return Err("The development deck is empty".into());
        }
        self.players[p].diamonds -= 1;
        self.draw_dev_card(p);
        self.log(LogEvent::BoughtDevCardWithDiamond { player: p });
        self.add_bonus();
        Ok(())
    }
}
