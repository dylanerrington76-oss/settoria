//! Structured entries for the game log.

use crate::board::Terrain;
use crate::game::ClockKind;
use crate::types::{PlayerId, Res, Resource};
use serde::Serialize;

/// What a lava flow did to the corner it ran down to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LavaEffect {
    /// Nobody had a building there.
    Nothing,
    /// A settlement was destroyed and went back to its owner's stock.
    Destroyed,
    /// A city was reduced to a settlement.
    Demoted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LogEvent {
    // ---- game and setup ----------------------------------------------------
    GameStarted,
    /// Only logged for maps other than the standard one.
    MapChosen { map: String, name: String },
    /// Human-readable labels for every rule that differs from the standard (see `Settings::changes`).
    CustomRules { changes: Vec<String> },
    /// Seat ids in turn order.
    TurnOrder { order: Vec<PlayerId> },
    /// With many starting settlements the board can fill up before everyone has placed theirs.
    SetupEndedEarly,
    SetupComplete,

    // ---- dice, production, the robber ------------------------------------------
    Rolled { player: PlayerId, dice: (u8, u8) },
    /// Speed mode: the server rolled the dice, so nobody is the roller.
    DiceRolled { dice: (u8, u8) },
    /// What `player` received from the bank for a roll.
    Collected { player: PlayerId, cards: Res },
    /// The bank could not cover `resource` and more than one player was owed it.
    BankShort { resource: Resource },
    /// A 7 was rolled and at least one player holds more than `limit` cards.
    MustDiscard { limit: u8 },
    Discarded { player: PlayerId, count: u32 },
    /// A 7 was rolled (or a Knight played) and the robber has to move.
    RobberMustMove,
    RobberMoved { player: PlayerId },
    Stole { player: PlayerId, victim: PlayerId },

    // ---- diamonds ----------------------------------------------------------------------
    /// `player` was paid `count` diamonds: by a roll, by a last starting placement, or by a road that turned a diamond mine over.
    DiamondsCollected { player: PlayerId, count: u32 },

    // ---- volcanoes ---------------------------------------------------------------------
    /// `player` took a free card from an erupting volcano.
    VolcanoPicked { player: PlayerId, resource: Resource },
    /// A volcano's number came up while the robber sat on it: nobody picks, but the lava still flows.
    VolcanoBlocked { hex: usize },
    /// The bank ran out of cards, so the picks still owed at a volcano (or a gold field) were dropped.
    VolcanoBankEmpty,
    /// The lava from the volcano on `hex` ran down corner `die` (1 to 6). `owner` is whose building was hit.
    LavaFlow { hex: usize, die: u8, effect: LavaEffect, owner: Option<PlayerId> },

    // ---- gold ---------------------------------------------------------------------------
    /// `player` took a free card from a gold field whose number was rolled.
    GoldPicked { player: PlayerId, resource: Resource },
    /// A gold field's number came up while the robber sat on it: nobody picks.
    GoldBlocked { hex: usize },

    // ---- ranch ---------------------------------------------------------------------------
    /// A ranch's number was rolled and `player` had to hand `count` sheep back to the bank; `count` picks follow.
    RanchReturned { player: PlayerId, count: u8 },
    /// `player` took the card they are owed for a sheep at a ranch.
    RanchPicked { player: PlayerId, resource: Resource },
    /// A ranch's number came up while the robber sat on it: nobody swaps.
    RanchBlocked { hex: usize },

    // ---- mist ---------------------------------------------------------------------------
    /// `player`'s road or bridge turned over the hex `hex` (it was under mist) and it is `terrain`. `card` is the
    /// resource they were given for it: `None` for a desert, a gold field or a volcano (those pick, see
    /// `MistPicked`), or when the bank had none of it.
    /// `second` is the other card of a road along a side of a hex that pays by the corner (left out when there is none).
    MistLifted {
        player: PlayerId,
        hex: usize,
        terrain: Terrain,
        card: Option<Resource>,
        #[serde(skip_serializing_if = "Option::is_none")]
        second: Option<Resource>,
    },
    /// `player` took the free card for a gold field or volcano their road turned over.
    MistPicked { player: PlayerId, resource: Resource },

    // ---- building and development cards -------------------------------------------
    /// Free setup placements (as opposed to `BuiltSettlement` / `BuiltCity`, which are paid for).
    PlacedSettlement { player: PlayerId },
    PlacedCity { player: PlayerId },
    BuiltSettlement { player: PlayerId },
    BuiltRoad { player: PlayerId },
    /// A road over water (see `Settings::bridges`).
    BuiltBridge { player: PlayerId },
    BuiltCity { player: PlayerId },
    /// A wall around one of the player's cities (see `Settings::city_walls`).
    BuiltWall { player: PlayerId },
    /// Lava reduced `player`'s walled city to a settlement, which took the wall with it.
    WallDestroyed { player: PlayerId },
    BoughtDevCard { player: PlayerId },
    /// A development card paid for with a diamond (see `Action::BuyDevWithDiamond`).
    BoughtDevCardWithDiamond { player: PlayerId },
    PlayedKnight { player: PlayerId },
    PlayedRoadBuilding { player: PlayerId },
    PlayedYearOfPlenty { player: PlayerId, first: Resource, second: Resource },
    /// `taken` is the number of cards the player collected from the others.
    PlayedMonopoly { player: PlayerId, resource: Resource, taken: u32 },
    /// An Alchemist, played before the roll; the `Rolled` event that follows shows the dice that were chosen.
    PlayedAlchemist { player: PlayerId },

    // ---- trading --------------------------------------------------------------------
    /// `player` handed the bank `ratio` of `give` for one `get`.
    BankTrade { player: PlayerId, give: Resource, get: Resource, ratio: u8 },
    TradeProposed { player: PlayerId },
    TradeCompleted { player: PlayerId, with: PlayerId },

    // ---- awards and the end ---------------------------------------------------------------
    LongestRoadTaken { player: PlayerId, roads: usize },
    LongestRoadLost,
    LargestArmyTaken { player: PlayerId, knights: u8 },
    /// `player` took the Harbourmaster card (from whoever held it, if anyone) with `points` harbour points.
    HarbourmasterTaken { player: PlayerId, points: usize },
    /// Nobody holds the Harbourmaster card any more (lava took the holder below the minimum, or two players passed them at once).
    HarbourmasterLost,
    Won { player: PlayerId, points: usize },

    // ---- timers -----------------------------------------------------------------------------
    /// A countdown ran out and the server acted for the player. `player` owns the clock;
    /// for `ClockKind::Discard` that is whoever's turn it is, not necessarily who had to discard.
    TimedOut { player: PlayerId, kind: ClockKind },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn wire(e: &LogEvent) -> serde_json::Value {
        serde_json::to_value(e).unwrap()
    }

    #[test]
    fn events_are_tagged_objects() {
        assert_eq!(wire(&LogEvent::GameStarted), json!({ "type": "game_started" }));
        assert_eq!(
            wire(&LogEvent::Rolled { player: PlayerId::new(2), dice: (3, 4) }),
            json!({ "type": "rolled", "player": 2, "dice": [3, 4] })
        );
        assert_eq!(wire(&LogEvent::DiceRolled { dice: (6, 1) }), json!({ "type": "dice_rolled", "dice": [6, 1] }));
        assert_eq!(
            wire(&LogEvent::Collected { player: PlayerId::new(0), cards: Res::new(1, 0, 2, 0, 0) }),
            json!({ "type": "collected", "player": 0, "cards": [1, 0, 2, 0, 0] })
        );
        assert_eq!(
            wire(&LogEvent::MapChosen { map: "earth".into(), name: "Earth".into() }),
            json!({ "type": "map_chosen", "map": "earth", "name": "Earth" })
        );
        assert_eq!(
            wire(&LogEvent::PlacedCity { player: PlayerId::new(1) }),
            json!({ "type": "placed_city", "player": 1 })
        );
        assert_eq!(
            wire(&LogEvent::TimedOut { player: PlayerId::new(1), kind: ClockKind::SetupCity }),
            json!({ "type": "timed_out", "player": 1, "kind": "setup_city" })
        );
        assert_eq!(
            wire(&LogEvent::TimedOut { player: PlayerId::new(1), kind: ClockKind::SetupRoad }),
            json!({ "type": "timed_out", "player": 1, "kind": "setup_road" })
        );
        assert_eq!(
            wire(&LogEvent::LavaFlow { hex: 4, die: 6, effect: LavaEffect::Demoted, owner: Some(PlayerId::new(1)) }),
            json!({ "type": "lava_flow", "hex": 4, "die": 6, "effect": "demoted", "owner": 1 })
        );
        assert_eq!(
            wire(&LogEvent::VolcanoPicked { player: PlayerId::new(0), resource: Resource::Grain }),
            json!({ "type": "volcano_picked", "player": 0, "resource": 3 })
        );
        assert_eq!(
            wire(&LogEvent::GoldPicked { player: PlayerId::new(1), resource: Resource::Ore }),
            json!({ "type": "gold_picked", "player": 1, "resource": 2 })
        );
        assert_eq!(wire(&LogEvent::GoldBlocked { hex: 3 }), json!({ "type": "gold_blocked", "hex": 3 }));
        assert_eq!(
            wire(&LogEvent::DiamondsCollected { player: PlayerId::new(1), count: 2 }),
            json!({ "type": "diamonds_collected", "player": 1, "count": 2 })
        );
        assert_eq!(
            wire(&LogEvent::BoughtDevCardWithDiamond { player: PlayerId::new(0) }),
            json!({ "type": "bought_dev_card_with_diamond", "player": 0 })
        );
        assert_eq!(
            wire(&LogEvent::MistLifted { player: PlayerId::new(0), hex: 4, terrain: Terrain::DiamondMine, card: None, second: None }),
            json!({ "type": "mist_lifted", "player": 0, "hex": 4, "terrain": "diamond_mine", "card": null })
        );
        assert_eq!(
            wire(&LogEvent::MistLifted { player: PlayerId::new(1), hex: 5, terrain: Terrain::Forest, card: Some(Resource::Lumber), second: None }),
            json!({ "type": "mist_lifted", "player": 1, "hex": 5, "terrain": "forest", "card": 1 })
        );
        assert_eq!(
            wire(&LogEvent::MistLifted { player: PlayerId::new(0), hex: 2, terrain: Terrain::Gold, card: None, second: None }),
            json!({ "type": "mist_lifted", "player": 0, "hex": 2, "terrain": "gold", "card": null })
        );
        assert_eq!(
            wire(&LogEvent::MistLifted { player: PlayerId::new(0), hex: 2, terrain: Terrain::AmalgamOfAbundance, card: Some(Resource::Brick), second: Some(Resource::Lumber) }),
            json!({ "type": "mist_lifted", "player": 0, "hex": 2, "terrain": "amalgam_of_abundance", "card": 0, "second": 1 })
        );
        assert_eq!(
            wire(&LogEvent::MistPicked { player: PlayerId::new(0), resource: Resource::Wool }),
            json!({ "type": "mist_picked", "player": 0, "resource": 4 })
        );
        assert_eq!(
            wire(&LogEvent::BankTrade { player: PlayerId::new(1), give: Resource::Brick, get: Resource::Ore, ratio: 3 }),
            json!({ "type": "bank_trade", "player": 1, "give": 0, "get": 2, "ratio": 3 })
        );
    }
}