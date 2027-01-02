//! The kinds of hex (`Terrain`), and `TERRAIN_SPECS`: the one table that says what each of them is and does.
//!
//! This is to terrain what `NUM_SETTINGS` (game/settings.rs) is to the numeric settings: a row per terrain that
//! everything else is built from, so a new kind of hex is one new variant and one new row, and no `== Terrain::Desert`
//! has to be found and extended anywhere. Each row separates capabilities that used to ride on a single check:
//!
//! - **Map and dealing** (`board.rs`, `validate/`): `has_number` (does the hex carry a token at all), `token_priority`
//!   (does it get the best token before the rest are dealt), `spot_rule` (where a pooled hex of this kind may go) and
//!   `robber_start_eligible` (may the robber start on it).
//! - **Gameplay** (`game/`, `bot.rs`): `yield_kind` (what a building next to it gets), `triggers_on` (when: a roll, a
//!   last starting settlement, a hex turned over from mist), `post_roll_effect` (what happens after the picks of a
//!   roll), whether the robber stops each of those, and what the bots think the yield is worth.
//! - **Wire and UI**: the name, the name with its article, the colors the hex is drawn in, and the reminder shown in
//!   the game's info dialog. These, with `has_number` and the resource, are sent to the client
//!   (`ServerMsg::TerrainSpecs`), and `web/src/terrainSpecs.json` is a copy of what is sent for the page's mock and tests.
//!
//! What stays in code is what a table cannot say: the pictures (`VolcanoArt`, `DesertArt`, `DiamondMineArt` in the browser) and the
//! mechanics a `PostRollEffect` names (`Game::erupt`). A new effect is a new variant of that enum and a match arm.

use crate::types::Resource;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Terrain {
    Hills,
    Forest,
    Mountains,
    Fields,
    Pasture,
    /// No number token, produces nothing, and where the robber starts (see `TerrainSpec::robber_start_eligible`).
    Desert,
    /// Produces no resource of its own. When its number is rolled, each player with a building on it
    /// picks free resources and then the lava flows (see `Game::erupt`). It is a numbered hex that receives
    /// the best available token (6/8 first, then 5/9, etc.): `TokenPriority::BestAvailable`, see `deal_layout`.
    Volcano,
    /// Produces no resource of its own. When its number is rolled, each player with a building on it
    /// picks free resources, just like at a volcano, but no lava flows: a building on gold is never at risk.
    /// It is a numbered hex that receives the best available token, just like a volcano.
    Gold,
    /// Produces no resource card. A settlement beside it is paid 1 diamond when its number is rolled, a city 2, and a diamond
    /// is exchanged for a development card (`Action::BuyDevWithDiamond`). It is dealt its token like any resource hex.
    /// In map files it is `"diamond_mine"`.
    DiamondMine,
    /// Produces no resource of its own. When its number is rolled, each building on it swaps sheep for a card of the
    /// owner's choice: the sheep go back to the bank first (see `YieldKind::Exchange`). It is dealt its token like any
    /// resource hex, and only a roll of its number does anything.
    Ranch,
    /// Six lands in one: each of its corners makes its own resource (the desert corner makes none), so what a building is
    /// paid depends on which corner it stands on (`YieldKind::Corners`). In map files it is `"amalgam_of_abundance"`.
    AmalgamOfAbundance,
}

/// The corners of an Amalgam of Abundance, in the corners' own order (clockwise from the upper right, see `Hex::vertices`):
/// clockwise from the top they are desert, brick, lumber, wool, ore and grain.
pub const AMALGAM_CORNERS: [Option<Resource>; 6] =
    [Some(Resource::Brick), Some(Resource::Lumber), Some(Resource::Wool), Some(Resource::Ore), Some(Resource::Grain), None];

impl Terrain {
    /// Every terrain, in the order of `TERRAIN_SPECS` (which a compile-time check keeps equal to the enum's).
    pub const ALL: [Terrain; 11] = [
        Terrain::Hills,
        Terrain::Forest,
        Terrain::Mountains,
        Terrain::Fields,
        Terrain::Pasture,
        Terrain::Desert,
        Terrain::Volcano,
        Terrain::Gold,
        Terrain::DiamondMine,
        Terrain::Ranch,
        Terrain::AmalgamOfAbundance,
    ];

    /// This terrain's row in `TERRAIN_SPECS`.
    pub fn spec(self) -> &'static TerrainSpec {
        &TERRAIN_SPECS[self as usize]
    }

    /// The name used in map files and messages.
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    /// Whether a hex of this kind carries a number token (see `TerrainSpec::has_number`).
    pub fn has_number(self) -> bool {
        self.spec().has_number
    }

    /// The one resource a building here is paid on a roll, for a hex whose yield is fixed (`YieldKind::Fixed`).
    /// This is the resource the hex is *made of*, whatever triggers it; see `TerrainSpec::fixed_on` for a trigger.
    pub fn resource(self) -> Option<Resource> {
        match self.spec().yield_kind {
            YieldKind::Fixed(r) => Some(r),
            YieldKind::None | YieldKind::Corners(_) | YieldKind::FreePick { .. } | YieldKind::Diamonds { .. } | YieldKind::Exchange { .. } => None,
        }
    }

    /// What each corner makes, for a hex that pays by the corner (`YieldKind::Corners`).
    pub fn corners(self) -> Option<[Option<Resource>; 6]> {
        match self.spec().yield_kind {
            YieldKind::Corners(c) => Some(c),
            _ => None,
        }
    }

    /// The resource a building on corner `corner` (0 to 5) is made to collect: the hex's own, or that corner's.
    pub fn resource_at(self, corner: usize) -> Option<Resource> {
        match self.corners() {
            Some(c) => c[corner],
            None => self.resource(),
        }
    }

    /// A hex that makes no resource of its own but gives its buildings a free card of their choice (`YieldKind::FreePick`).
    pub fn gives_free_pick(self) -> bool {
        matches!(self.spec().yield_kind, YieldKind::FreePick { .. })
    }

    /// A hex that pays diamonds instead of resource cards (`YieldKind::Diamonds`).
    pub fn gives_diamonds(self) -> bool {
        matches!(self.spec().yield_kind, YieldKind::Diamonds { .. })
    }

    /// A hex where buildings swap one resource for a card of the owner's choice (`YieldKind::Exchange`).
    pub fn gives_exchange(self) -> bool {
        matches!(self.spec().yield_kind, YieldKind::Exchange { .. })
    }
}

/// How the dealer treats the number token of a numbered hex.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TokenPriority {
    /// Takes its token with the rest of the board, from what is left after the priority hexes.
    Standard,
    /// Takes the best token left (6 and 8, then 5 and 9, ...) before the rest are dealt (`board::take_best_token`).
    /// Only a hex that has a number can have this.
    BestAvailable,
}

/// Where a hex of this kind, dealt from the map's `terrain_pool`, may go. (Unnumbered kinds are placed before the rest;
/// they never go on a hex with a number written in the map, whatever the rule.)
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpotRule {
    /// Any hex whose terrain is left random.
    Any,
    /// Not next to a hex of the same kind that the map writes in, if the map asks for that
    /// (`Constraints::deserts_avoid_fixed_deserts`, a name kept for the map files).
    AvoidFixedSame,
}

/// What a building next to a hex of this kind is given when the hex's trigger comes up (see `Triggers`).
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum YieldKind {
    /// Nothing.
    None,
    /// One card of this resource for a settlement, two for a city.
    Fixed(Resource),
    /// As `Fixed`, but the resource depends on the corner the building stands on; a corner with `None` pays nothing.
    Corners([Option<Resource>; 6]),
    /// A free card of the player's choice: `count` for a settlement, twice that for a city (picked one at a time, in
    /// turn order, see `Game::start_picks`).
    FreePick { count: u8 },
    /// Diamonds, not cards: `count` for a settlement, twice that for a city. A diamond is kept apart from the hand (it
    /// never counts towards the discard limit and the robber can't take it) and is exchanged for a development card.
    Diamonds { count: u8 },
    /// A swap: `count` times for a settlement, twice that for a city, the owner must hand the bank one card of `give`
    /// and then takes any one card from it. They give as many as they hold, up to that number; with none, nothing happens.
    Exchange { give: Resource, count: u8 },
}

/// Something that can happen to a hex that pays out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// Its number is rolled.
    Roll,
    /// A player has just placed their last starting settlement or city next to it.
    LastSetupSettlement,
    /// A road or bridge has just turned it over (a hex that began under mist).
    MistReveal,
}

/// Which of the `Trigger`s pay out the hex's `yield_kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triggers {
    pub roll: bool,
    pub last_setup_settlement: bool,
    pub mist_reveal: bool,
}

impl Triggers {
    pub const NONE: Triggers = Triggers { roll: false, last_setup_settlement: false, mist_reveal: false };
    pub const ALL: Triggers = Triggers { roll: true, last_setup_settlement: true, mist_reveal: true };
    pub const ROLL: Triggers = Triggers { roll: true, last_setup_settlement: false, mist_reveal: false };

    pub fn fires(self, t: Trigger) -> bool {
        match t {
            Trigger::Roll => self.roll,
            Trigger::LastSetupSettlement => self.last_setup_settlement,
            Trigger::MistReveal => self.mist_reveal,
        }
    }
}

/// What happens at a hex after the picks of a roll that was its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostRollEffect {
    None,
    /// A die says which of the hex's six corners the lava runs down (`Game::erupt`). Only if a building stands on the hex.
    LavaFlow,
}

/// The colors a hex is drawn in: the middle and the edge of its gradient, its border and its highlight ring.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct Palette {
    pub center: &'static str,
    pub edge: &'static str,
    pub border: &'static str,
    pub hi: &'static str,
}

/// The colors of the resource symbol drawn on a hex that makes a resource.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct GlyphColors {
    pub fill: &'static str,
    pub fill2: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stroke: Option<&'static str>,
}

/// One terrain, described once: the row in `TERRAIN_SPECS` that everything else is built from. See the module
/// documentation for the three groups of fields.
#[derive(Clone, Copy, Debug)]
pub struct TerrainSpec {
    /// Which terrain this row is for. `TERRAIN_SPECS` is in the order of `Terrain`, so `Terrain::spec` indexes it.
    pub terrain: Terrain,
    /// The name used in map files, equal to the terrain's name on the wire.
    pub name: &'static str,
    /// The name with its article, for a sentence: "a forest", "hills".
    pub article_name: &'static str,

    // --- map and dealing ---------------------------------------------------------------------------------------
    /// Whether a hex of this kind carries a number token. One that doesn't can never be rolled, is never given a
    /// token, can't have one written on it, and takes no part in how many tokens a map needs.
    pub has_number: bool,
    /// How its token is dealt (only for a hex that has a number).
    pub token_priority: TokenPriority,
    /// Where it may go when it is dealt from the terrain pool.
    pub spot_rule: SpotRule,
    /// Whether the robber may start on it (when the map doesn't say where the robber starts).
    pub robber_start_eligible: bool,

    // --- gameplay ----------------------------------------------------------------------------------------------
    /// What a building next to it is given.
    pub yield_kind: YieldKind,
    /// When that is given.
    pub triggers_on: Triggers,
    /// What happens at the hex after the picks of a roll of its number.
    pub post_roll_effect: PostRollEffect,
    /// The robber on the hex stops its yield (what it would have paid is counted as blocked).
    pub robber_blocks_yield: bool,
    /// The robber on the hex stops its post-roll effect.
    pub robber_blocks_post_effect: bool,
    /// What the bots think a roll of its number is worth to a settlement beside it, in half cards (2 is a whole
    /// card, 1 half of one: a volcano's lava is a risk). A city counts twice. See `bot::hex_value_with` and `roll_yield`.
    pub bot_yield_half_cards: i32,

    // --- wire and UI -------------------------------------------------------------------------------------------
    /// How the hex is drawn.
    pub palette: Palette,
    /// The resource symbol's colors, for a hex that makes a resource.
    pub glyph: Option<GlyphColors>,
    /// A paragraph for the game's info dialog, shown while a board has a hex of this kind. `None`: nothing to remember.
    pub reminder: Option<&'static str>,
}

impl TerrainSpec {
    /// The resource it pays when `t` comes up: its fixed yield, if that trigger pays it.
    pub fn fixed_on(&self, t: Trigger) -> Option<Resource> {
        match self.yield_kind {
            YieldKind::Fixed(r) if self.triggers_on.fires(t) => Some(r),
            _ => None,
        }
    }

    /// The resource a building on corner `corner` is paid when `t` comes up: the hex's fixed yield or that corner's.
    pub fn card_at(&self, t: Trigger, corner: usize) -> Option<Resource> {
        match self.yield_kind {
            YieldKind::Corners(c) if self.triggers_on.fires(t) => c[corner],
            _ => self.fixed_on(t),
        }
    }

    /// The free cards a settlement beside it is given when `t` comes up (a city gets twice that).
    pub fn pick_on(&self, t: Trigger) -> Option<u8> {
        match self.yield_kind {
            YieldKind::FreePick { count } if self.triggers_on.fires(t) => Some(count),
            _ => None,
        }
    }

    /// The diamonds a settlement beside it is paid when `t` comes up (a city gets twice that).
    pub fn diamonds_on(&self, t: Trigger) -> Option<u8> {
        match self.yield_kind {
            YieldKind::Diamonds { count } if self.triggers_on.fires(t) => Some(count),
            _ => None,
        }
    }

    /// What a settlement beside it swaps when `t` comes up: the resource it must give, and how many times (a city
    /// gets twice that).
    pub fn exchange_on(&self, t: Trigger) -> Option<(Resource, u8)> {
        match self.yield_kind {
            YieldKind::Exchange { give, count } if self.triggers_on.fires(t) => Some((give, count)),
            _ => None,
        }
    }

    /// Whether a roll of its number has to be worked through one hex at a time after the production is paid: it has free
    /// picks or swaps to make or an effect to carry out (`Game::start_volcanoes`). A hex that only pays a fixed resource doesn't.
    pub fn resolves_after_roll(&self) -> bool {
        self.pick_on(Trigger::Roll).is_some() || self.exchange_on(Trigger::Roll).is_some() || self.post_roll_effect != PostRollEffect::None
    }
}

/// What the browser is sent of a row (`ServerMsg::TerrainSpecs`): what it draws and words with. The rules stay on the
/// server. `resource` is the resource's number, or `null`; `free_pick` tells the log and the pick bar what kind of hex it is
/// and `diamonds` says that a building beside it is paid diamonds (the log words it differently); `exchange` that it swaps cards;
/// `robber_start_eligible` is for the map editor, which checks a map the way `validate::check_robber` does.
impl Serialize for TerrainSpec {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut o = s.serialize_struct("TerrainSpec", 13)?;
        o.serialize_field("key", &self.terrain)?;
        o.serialize_field("name", self.name)?;
        o.serialize_field("article_name", self.article_name)?;
        o.serialize_field("has_number", &self.has_number)?;
        o.serialize_field("robber_start_eligible", &self.robber_start_eligible)?;
        o.serialize_field("resource", &self.terrain.resource())?;
        o.serialize_field("corners", &self.terrain.corners())?;
        o.serialize_field("free_pick", &self.terrain.gives_free_pick())?;
        o.serialize_field("diamonds", &self.terrain.gives_diamonds())?;
        o.serialize_field("exchange", &self.terrain.gives_exchange())?;
        o.serialize_field("palette", &self.palette)?;
        o.serialize_field("glyph", &self.glyph)?;
        o.serialize_field("reminder", &self.reminder)?;
        o.end()
    }
}

const fn palette(center: &'static str, edge: &'static str, border: &'static str, hi: &'static str) -> Palette {
    Palette { center, edge, border, hi }
}

const fn glyph(fill: &'static str, fill2: &'static str, stroke: &'static str) -> Option<GlyphColors> {
    Some(GlyphColors { fill, fill2, stroke: Some(stroke) })
}

/// What a row starts from, so a row only says what is special about it: an ordinary numbered hex that yields nothing.
/// (The name, article and palette have no sensible default: a test checks that every row sets them.)
const BASE: TerrainSpec = TerrainSpec {
    terrain: Terrain::Desert,
    name: "",
    article_name: "",
    has_number: true,
    token_priority: TokenPriority::Standard,
    spot_rule: SpotRule::Any,
    robber_start_eligible: false,
    yield_kind: YieldKind::None,
    triggers_on: Triggers::NONE,
    post_roll_effect: PostRollEffect::None,
    robber_blocks_yield: true,
    robber_blocks_post_effect: false,
    bot_yield_half_cards: 0,
    palette: palette("", "", "", ""),
    glyph: None,
    reminder: None,
};

/// A hex that makes one resource: a whole card for a settlement beside it whenever its number is rolled, at the last
/// starting settlement and when a road turns it over.
const fn producing(terrain: Terrain, name: &'static str, article_name: &'static str, r: Resource, palette: Palette, glyph: Option<GlyphColors>) -> TerrainSpec {
    TerrainSpec { terrain, name, article_name, yield_kind: YieldKind::Fixed(r), triggers_on: Triggers::ALL, bot_yield_half_cards: 2, palette, glyph, ..BASE }
}

/// Every terrain, in the order of `Terrain` (checked below, at compile time).
pub const TERRAIN_SPECS: &[TerrainSpec] = &[
    producing(
        Terrain::Hills,
        "hills",
        "hills",
        Resource::Brick,
        palette("#f07d38", "#dd5924", "#c43e25", "#f6a064"),
        glyph("#f9d3c4", "#f0b3a0", "#e48b72"),
    ),
    producing(
        Terrain::Forest,
        "forest",
        "a forest",
        Resource::Lumber,
        palette("#17a047", "#08893c", "#066a2d", "#69d252"),
        glyph("#3aa24a", "#58bd5c", "#176d2b"),
    ),
    producing(
        Terrain::Mountains,
        "mountains",
        "mountains",
        Resource::Ore,
        palette("#bcc0bd", "#9a9f9b", "#80868a", "#d6dad7"),
        glyph("#f6f8f7", "#dfe4e2", "#a7aeab"),
    ),
    producing(
        Terrain::Fields,
        "fields",
        "fields",
        Resource::Grain,
        palette("#ffd75f", "#f0b412", "#bb850b", "#ffe58f"),
        glyph("#cf9021", "#e8b13a", "#a26d0c"),
    ),
    producing(
        Terrain::Pasture,
        "pasture",
        "pasture",
        Resource::Wool,
        palette("#a9d02c", "#86b50f", "#6c9610", "#d6e440"),
        glyph("#ffffff", "#ffffff", "#c9d79a"),
    ),
    TerrainSpec {
        terrain: Terrain::Desert,
        name: "desert",
        article_name: "a desert",
        has_number: false,
        spot_rule: SpotRule::AvoidFixedSame,
        robber_start_eligible: true,
        palette: palette("#F5EDDC", "#E9DAC0", "#C2AB84", "#FBF6EA"),
        ..BASE
    },
    TerrainSpec {
        terrain: Terrain::Volcano,
        name: "volcano",
        article_name: "a volcano",
        token_priority: TokenPriority::BestAvailable,
        yield_kind: YieldKind::FreePick { count: 1 },
        triggers_on: Triggers::ALL,
        post_roll_effect: PostRollEffect::LavaFlow,
        robber_blocks_yield: true,
        // The robber stops the free cards, not the eruption.
        robber_blocks_post_effect: false,
        // The lava can wreck the building, so a volcano counts for half.
        bot_yield_half_cards: 1,
        palette: palette("#6b5b55", "#4a3c38", "#2f2421", "#9a7f74"),
        reminder: Some(
            "Volcano: when its number is rolled, each settlement next to it takes 1 free card of your choice and each city 2. Then a die \
             decides which of its six numbered corners the lava runs down: a settlement there is destroyed, a city is reduced to a \
             settlement. If you have no settlement piece left to put in a city's place, the settlement is still built, and you can't build \
             another city until you upgrade it again. The robber on the volcano stops the free cards but not the eruption. A volcano with no settlement or city next to it doesn't erupt. A volcano \
             makes no cards of its own, so your last starting placement gets 1 free card of your choice (2 for a city) for each volcano it touches.",
        ),
        ..BASE
    },
    TerrainSpec {
        terrain: Terrain::Gold,
        name: "gold",
        article_name: "a gold field",
        token_priority: TokenPriority::BestAvailable,
        yield_kind: YieldKind::FreePick { count: 1 },
        triggers_on: Triggers::ALL,
        // Nothing erupts, so gold counts in full.
        bot_yield_half_cards: 2,
        palette: palette("#d9a63c", "#c48a2e", "#b46f22", "#f2c747"),
        reminder: Some(
            "Gold: when its number is rolled, each settlement next to it takes 1 free card of your choice and each city 2. Nothing \
             erupts, so buildings next to gold are never at risk. The robber on the gold stops the free cards. Gold makes no cards of its own, \
             so your last starting placement gets 1 free card of your choice (2 for a city) for each gold field it touches.",
        ),
        ..BASE
    },
    TerrainSpec {
        terrain: Terrain::DiamondMine,
        name: "diamond_mine",
        article_name: "a diamond mine",
        yield_kind: YieldKind::Diamonds { count: 1 },
        triggers_on: Triggers::ALL,
        // A diamond buys a development card, which costs 3 cards: a mine is worth a little less than that to a settlement.
        bot_yield_half_cards: 4,
        palette: palette("#3f8a55", "#2b6a3e", "#1d4a2c", "#7cc593"),
        reminder: Some(
            "Diamond mine: when its number is rolled, each settlement next to it is paid 1 diamond and each city 2, instead of cards. A diamond \
             is exchanged for a development card in your own turn, with no ore, grain or wool to pay. Diamonds are kept apart from your \
             cards: they never count towards the discard limit and the robber can't steal them. The robber on the mine stops its diamonds. \
             Your last starting placement gets 1 diamond (2 for a city) for each diamond mine it touches, and a road that turns a mine over from \
             mist gives 1 diamond.",
        ),
        ..BASE
    },
    TerrainSpec {
        terrain: Terrain::Ranch,
        name: "ranch",
        article_name: "a ranch",
        yield_kind: YieldKind::Exchange { give: Resource::Wool, count: 1 },
        // Only the dice: a starting settlement or a road turning it over from mist does nothing.
        triggers_on: Triggers::ROLL,
        // A swap adds no card, and needs a sheep to start with: half of one, to a bot.
        bot_yield_half_cards: 1,
        palette: palette("#a8dcea", "#6fbcd2", "#47869c", "#d5f1f7"),
        reminder: Some(
            "Ranch: when its number is rolled, each settlement next to it must return 1 sheep (wool) to the bank and then takes 1 card \
             of your choice from the bank; a city does this twice. You swap only as many sheep as you hold, and with none nothing \
             happens. The robber on the ranch stops the swap. Your starting placements get nothing from a ranch, and nor does a road \
             that turns one over from mist.",
        ),
        ..BASE
    },
    TerrainSpec {
        terrain: Terrain::AmalgamOfAbundance,
        name: "amalgam_of_abundance",
        article_name: "an amalgam of abundance",
        yield_kind: YieldKind::Corners(AMALGAM_CORNERS),
        triggers_on: Triggers::ALL,
        // A whole card for a settlement, like a resource hex (the bots skip the desert corner themselves).
        bot_yield_half_cards: 2,
        palette: palette("#fbf3d6", "#fbf3d6", "#fbf3d6", "#fbf3d6"),
        reminder: Some(
            "Amalgam of Abundance: when its number is rolled, each settlement next to it takes 1 card of the resource at its own \
             corner and each city 2. Clockwise from the top the corners are desert (nothing), brick, lumber, wool, ore and grain. \
             The robber on it blocks every corner. Your last starting placement is paid for its corner too, and a road that turns it \
             over from mist pays 1 card for each of its corners the road touches.",
        ),
        ..BASE
    },
];

// `Terrain::spec` indexes the table by the enum's number: the rows must be in the enum's order, one for each.
const _: () = {
    assert!(TERRAIN_SPECS.len() == Terrain::ALL.len());
    let mut i = 0;
    while i < TERRAIN_SPECS.len() {
        assert!(TERRAIN_SPECS[i].terrain as usize == i);
        assert!(Terrain::ALL[i] as usize == i);
        i += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the table is written for the client: the copy that `web/src/terrainSpecs.json` holds, which the page uses
    /// until the server's `terrain_specs` arrives (the map editor has no server) and its mock and tests use throughout.
    fn specs_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/src/terrainSpecs.json")
    }

    #[test]
    fn every_terrain_has_one_row_with_its_own_name() {
        for t in Terrain::ALL {
            let s = t.spec();
            assert_eq!(s.terrain, t);
            assert_eq!(serde_json::to_value(t).unwrap(), s.name, "the name in map files is the name on the wire");
            // (the name is the key in map files, so it has an underscore where the sentence has a space: "diamond_mine")
            assert!(!s.article_name.is_empty() && s.article_name.contains(&s.name.replace('_', " ")), "{}: \"{}\"", s.name, s.article_name);
            for c in [s.palette.center, s.palette.edge, s.palette.border, s.palette.hi] {
                assert!(c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|d| d.is_ascii_hexdigit()), "{}: {c} is not a #rrggbb color", s.name);
            }
        }
        let mut names: Vec<&str> = TERRAIN_SPECS.iter().map(|s| s.name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), TERRAIN_SPECS.len(), "a name appears in two rows");
    }

    #[test]
    fn the_capabilities_of_a_row_agree_with_each_other() {
        for s in TERRAIN_SPECS {
            let n = s.name;
            if !s.has_number {
                assert!(!s.triggers_on.roll, "{n}: a hex without a number is never rolled");
                assert_eq!(s.token_priority, TokenPriority::Standard, "{n}: a hex without a number has no token to prioritise");
                assert_eq!(s.post_roll_effect, PostRollEffect::None, "{n}: nothing follows a roll that can't happen");
            }
            if s.yield_kind == YieldKind::None {
                assert_eq!(s.bot_yield_half_cards, 0, "{n}: a hex that yields nothing is worth nothing to a bot");
                assert_eq!(s.triggers_on, Triggers::NONE, "{n}: nothing to trigger");
            } else {
                assert!(s.bot_yield_half_cards > 0, "{n}");
            }
            if let YieldKind::Exchange { count, .. } = s.yield_kind {
                assert!(count > 0, "{n}");
            }
            assert_eq!(s.glyph.is_some(), matches!(s.yield_kind, YieldKind::Fixed(_)), "{n}: a resource symbol only where there is a resource");
            if let YieldKind::FreePick { count } | YieldKind::Diamonds { count } = s.yield_kind {
                assert!(count > 0, "{n}");
            }
            if s.post_roll_effect == PostRollEffect::None {
                assert!(!s.robber_blocks_post_effect, "{n}: the robber stops an effect that isn't there");
            }
        }
    }

    /// What the rules did before there was a table, written down once so that the table is checked against the facts and not against itself.
    #[test]
    fn the_table_says_what_the_rules_always_said() {
        let unnumbered: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| !t.has_number()).collect();
        assert_eq!(unnumbered, [Terrain::Desert]);
        // Only the diamond mine pays diamonds; it is dealt its token like a resource hex, and nothing but its yield is special.
        let diamonds: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.gives_diamonds()).collect();
        assert_eq!(diamonds, [Terrain::DiamondMine]);
        let mine = Terrain::DiamondMine.spec();
        assert_eq!((mine.has_number, mine.token_priority, mine.spot_rule, mine.robber_start_eligible), (true, TokenPriority::Standard, SpotRule::Any, false));
        assert!(mine.robber_blocks_yield && mine.post_roll_effect == PostRollEffect::None && !mine.resolves_after_roll());
        assert_eq!(mine.diamonds_on(Trigger::Roll), Some(1));
        assert_eq!(mine.diamonds_on(Trigger::LastSetupSettlement), Some(1));
        assert_eq!(mine.diamonds_on(Trigger::MistReveal), Some(1));
        assert_eq!((mine.fixed_on(Trigger::Roll), mine.pick_on(Trigger::Roll)), (None, None), "diamonds are neither a card nor a free pick");
        assert_eq!(Terrain::Forest.spec().diamonds_on(Trigger::Roll), None);
        let priority: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.spec().token_priority == TokenPriority::BestAvailable).collect();
        assert_eq!(priority, [Terrain::Volcano, Terrain::Gold]);
        let free: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.gives_free_pick()).collect();
        assert_eq!(free, [Terrain::Volcano, Terrain::Gold]);
        let robber: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.spec().robber_start_eligible).collect();
        assert_eq!(robber, [Terrain::Desert]);
        let resources: Vec<Option<Resource>> = Terrain::ALL.into_iter().map(Terrain::resource).collect();
        assert_eq!(resources, [Some(Resource::Brick), Some(Resource::Lumber), Some(Resource::Ore), Some(Resource::Grain), Some(Resource::Wool), None, None, None, None, None, None]);
        // Only the ranch swaps, only a roll sets it off, and the robber stops it.
        let swaps: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.gives_exchange()).collect();
        assert_eq!(swaps, [Terrain::Ranch]);
        let ranch = Terrain::Ranch.spec();
        assert_eq!((ranch.has_number, ranch.token_priority, ranch.robber_start_eligible), (true, TokenPriority::Standard, false));
        assert!(ranch.robber_blocks_yield && ranch.resolves_after_roll());
        assert_eq!(ranch.exchange_on(Trigger::Roll), Some((Resource::Wool, 1)));
        assert_eq!((ranch.exchange_on(Trigger::LastSetupSettlement), ranch.exchange_on(Trigger::MistReveal)), (None, None));
        assert_eq!((ranch.fixed_on(Trigger::Roll), ranch.pick_on(Trigger::Roll), ranch.diamonds_on(Trigger::Roll)), (None, None, None));
        assert_eq!(Terrain::Desert.spec().spot_rule, SpotRule::AvoidFixedSame);
        // Only the volcano has lava, and the robber stops what it yields but not the eruption.
        let lava: Vec<Terrain> = Terrain::ALL.into_iter().filter(|t| t.spec().post_roll_effect == PostRollEffect::LavaFlow).collect();
        assert_eq!(lava, [Terrain::Volcano]);
        assert!(Terrain::Volcano.spec().robber_blocks_yield && !Terrain::Volcano.spec().robber_blocks_post_effect);
        // A roll makes something happen at every hex that yields, and at no desert.
        assert_eq!(Terrain::ALL.into_iter().filter(|t| (0..6).any(|c| t.spec().card_at(Trigger::Roll, c).is_some()) || t.spec().resolves_after_roll()).count(), 9);
        // Only the amalgam pays by the corner, on every trigger, and its top corner (the last) pays nothing.
        let amalgam = Terrain::AmalgamOfAbundance.spec();
        for t in [Trigger::Roll, Trigger::LastSetupSettlement, Trigger::MistReveal] {
            assert_eq!(std::array::from_fn::<_, 6, _>(|c| amalgam.card_at(t, c)), AMALGAM_CORNERS);
        }
        assert_eq!(Terrain::ALL.into_iter().filter(|t| t.corners().is_some()).collect::<Vec<_>>(), [Terrain::AmalgamOfAbundance]);
        assert_eq!((amalgam.has_number, amalgam.token_priority, amalgam.robber_start_eligible), (true, TokenPriority::Standard, false));
        assert!(amalgam.robber_blocks_yield && !amalgam.resolves_after_roll());
        assert_eq!(Terrain::Volcano.spec().bot_yield_half_cards * 2, Terrain::Gold.spec().bot_yield_half_cards);
        assert_eq!(Terrain::Volcano.spec().pick_on(Trigger::MistReveal), Some(1));
        assert_eq!(Terrain::Forest.spec().fixed_on(Trigger::Roll), Some(Resource::Lumber));
        assert_eq!(Terrain::Desert.spec().fixed_on(Trigger::Roll), None);
    }

    /// What is sent: the shape of a row on the wire, written out for one of each kind.
    #[test]
    fn a_row_goes_over_the_wire_as_what_the_browser_draws_and_words_with() {
        let forest = serde_json::to_value(Terrain::Forest.spec()).unwrap();
        assert_eq!(
            forest,
            serde_json::json!({
                "key": "forest", "name": "forest", "article_name": "a forest", "has_number": true, "robber_start_eligible": false, "resource": 1, "free_pick": false, "diamonds": false, "exchange": false, "corners": null,
                "palette": { "center": "#17a047", "edge": "#08893c", "border": "#066a2d", "hi": "#69d252" },
                "glyph": { "fill": "#3aa24a", "fill2": "#58bd5c", "stroke": "#176d2b" },
                "reminder": null
            })
        );
        let desert = serde_json::to_value(Terrain::Desert.spec()).unwrap();
        assert_eq!(desert["has_number"], false);
        assert!(desert["resource"].is_null() && desert["glyph"].is_null());
        assert_eq!(desert["free_pick"], false);
        let gold = serde_json::to_value(Terrain::Gold.spec()).unwrap();
        assert_eq!(gold["has_number"], true);
        assert!(gold["resource"].is_null());
        assert_eq!(gold["free_pick"], true);
        assert!(gold["reminder"].as_str().unwrap().starts_with("Gold: "));
        assert_eq!(gold["diamonds"], false);
        let mine = serde_json::to_value(Terrain::DiamondMine.spec()).unwrap();
        assert_eq!(mine["key"], "diamond_mine");
        assert_eq!(mine["has_number"], true);
        assert!(mine["resource"].is_null() && mine["glyph"].is_null());
        assert_eq!((&mine["free_pick"], &mine["diamonds"]), (&serde_json::json!(false), &serde_json::json!(true)));
        assert!(mine["reminder"].as_str().unwrap().starts_with("Diamond mine: "));
        let ranch = serde_json::to_value(Terrain::Ranch.spec()).unwrap();
        assert_eq!((&ranch["key"], &ranch["exchange"], &ranch["free_pick"]), (&serde_json::json!("ranch"), &serde_json::json!(true), &serde_json::json!(false)));
        assert!(ranch["resource"].is_null() && ranch["glyph"].is_null());
        for s in TERRAIN_SPECS {
            // (the keys of a JSON object come out in alphabetical order)
            let keys: Vec<String> = serde_json::to_value(s).unwrap().as_object().unwrap().keys().cloned().collect();
            let mut want = ["key", "name", "article_name", "has_number", "robber_start_eligible", "resource", "corners", "free_pick", "diamonds", "exchange", "palette", "glyph", "reminder"].map(String::from);
            want.sort();
            assert_eq!(keys, want, "{}", s.name);
        }
    }

    /// `web/src/terrainSpecs.json` is a copy of what the server sends as `terrain_specs`. After a change to the table, run
    /// the test with `UPDATE_GOLDEN=1` to write the file again.
    #[test]
    fn the_clients_copy_of_the_table_is_the_servers() {
        let now = serde_json::to_value(TERRAIN_SPECS).unwrap();
        let path = specs_path();
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").expect("write the table for the client");
            return;
        }
        let was: serde_json::Value = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        assert!(was == now, "{} is out of date with TERRAIN_SPECS. Run `UPDATE_GOLDEN=1 cargo test terrain` to write it again.", path.display());
    }
}
