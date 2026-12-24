//! What clients are sent: the view of the game for one seat (`Game::view`) and the types that make it up.

use crate::board::{Board, Terrain};
use crate::log_event::LogEvent;
use crate::types::{ByResource, DevHand, PerPlayer, PlayerId, Res};
use serde::Serialize;
use std::ops::Deref;
use std::time::Instant;
use super::volcano::PickReason;
use super::{Building, ClockKind, Game, Lava, Phase, PlayerStats, Settings, TimerMode, Trade};

/// How many of the newest log events a view carries. A client that is sent patches keeps the same window
/// (`LOG_WINDOW` in web/src/patch.ts), so the two must agree.
pub const LOG_WINDOW: usize = 25;

/// The countdown as clients see it. `remaining_ms` is relative to the moment the
/// view was built, so clients need no synchronised clock.
#[derive(Serialize)]
pub struct TimerView {
    pub kind: ClockKind,
    pub player: PlayerId,
    pub remaining_ms: u64,
    pub total_ms: u64,
}

/// What a volcano pick is waiting for.
#[derive(Serialize)]
pub struct VolcanoView {
    pub hex: usize,
    /// Whose pick it is.
    pub player: PlayerId,
    /// How many cards that player still picks (more than one for a city, or several buildings).
    pub left: u8,
    /// The pick is the free card for a last starting settlement beside a volcano, not an eruption.
    pub setup: bool,
    /// The pick is the free card for a gold field or volcano that a road has just turned over (`hex` is that hex).
    pub mist: bool,
}

/// Where one seat may put things right now (`Game::legal`). The server uses it to play bots and to place a piece for
/// a player whose time ran out. It is **not** part of a view: a client is not sent it, because it can work it out
/// from what it holds (the board, `buildings`, `roads`, `players`, `damaged`, `revealed`, `settings`; see
/// web/src/legal.ts, which must follow legal.rs). The server still checks every action by the rules, not by this list.
#[derive(Default)]
pub struct Legal {
    pub settlements: Vec<usize>,
    pub cities: Vec<usize>,
    /// Cities that could be walled (empty unless the game has city walls on).
    pub walls: Vec<usize>,
    pub roads: Vec<usize>,
    /// Where a bridge could go (empty unless the game has bridges on).
    pub bridges: Vec<usize>,
    pub hexes: Vec<usize>,
}

/// Where a player's points came from, already multiplied by the game's point values
/// (so the parts add up to `Game::vp_total`).
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct VpBreakdown {
    pub settlements: usize,
    pub cities: usize,
    /// City walls (0 unless `Settings::city_walls` is on).
    pub city_walls: usize,
    /// Victory Point cards, hidden until the game is over.
    pub dev_cards: usize,
    pub largest_army: usize,
    pub longest_road: usize,
    /// The Harbourmaster card (0 unless `Settings::harbourmaster` is on and this player holds it).
    pub harbourmaster: usize,
}

impl VpBreakdown {
    /// The points every player can see: everything except the hidden Victory Point cards.
    pub fn public(&self) -> usize {
        self.settlements + self.cities + self.city_walls + self.largest_army + self.longest_road + self.harbourmaster
    }

    pub fn total(&self) -> usize {
        self.public() + self.dev_cards
    }
}

#[derive(Serialize)]
pub struct PlayerView<'a> {
    pub id: PlayerId,
    pub name: &'a str,
    pub color: &'a str,
    pub connected: bool,
    pub cards: u32,
    /// Diamonds held (from diamond mines). Public all game, and not part of `cards`: they are never discarded or stolen.
    pub diamonds: u32,
    pub dev_cards: u32,
    pub knights: u8,
    pub roads_left: u8,
    pub settlements_left: u8,
    pub cities_left: u8,
    pub walls_left: u8,
    /// Visible points (buildings + awards); hidden victory cards excluded.
    pub vp: usize,
    pub longest_road: usize,
    /// Harbour points: 1 for each settlement and 2 for each city on a harbour. Public all game; 0 unless the game
    /// has `Settings::harbourmaster`.
    pub harbour_points: usize,
    /// Revealed to everyone once the game is over.
    pub vp_total: Option<usize>,
    /// Where `vp_total` came from; revealed together with it.
    pub vp_breakdown: Option<VpBreakdown>,
    /// Dice income so far (`PlayerStats::dice_income`). Public all game, because it feeds the live win% bar:
    /// it is only the sum of the `Collected` lines everyone already sees in the log (plus volcano picks).
    pub dice_income: u32,
    /// Whole-game totals (dice income, dev cards bought, trades); revealed with `vp_total` once the game is over.
    pub stats: Option<PlayerStats>,
}

/// Which harbours a player owns (see `Game::harbours`).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HarbourView {
    /// A 3:1 harbour for any resource.
    pub any: bool,
    /// A 2:1 harbour, for each resource.
    pub resource: ByResource<bool>,
}

/// What every seat is sent of the game, whoever is looking: the same for all of them, so a broadcast builds it (and
/// serializes it, and diffs it against what the seats hold) once rather than once per seat. It borrows from the `Game`,
/// names and colors included.
///
/// The part that depends on who is looking is `PrivateView`; a `GameView` is the two together, which serialize as
/// one flat object, as a view always has.
#[derive(Serialize)]
pub struct PublicView<'a> {
    pub settings: Settings,
    /// The discard limit a 7 is held to right now (the 7 being dealt with in the discard phase, otherwise the
    /// next one). `settings.discard_limit` is where it starts; with `settings.variable_discard` it rises.
    pub discard_limit_now: u8,
    /// Speed mode: the seconds the countdown to the next roll lasts. `SPEED_ROLL_SECS` unless `settings.variable_speed`
    /// has made it grow as the game went on.
    pub speed_roll_secs_now: u64,
    /// The board never changes during a game, so a client that asked for patches is sent it once, in its first
    /// view, and `public_view()` always fills it in; the server takes it out where it is building what patches are
    /// made of (see `Round::new` in main.rs). Taken out, it is left out of the JSON altogether.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<&'a Board>,
    /// What the hexes that began under mist and have been turned over turned out to be, as `[hex, terrain, number]`
    /// (see `Game::revealed`). The board says `"mist"` for all of them, always: it is sent once, so this is how a
    /// client finds out. Left out while there is nothing in it, so a game without mist is sent exactly what it was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub revealed: Vec<(usize, Terrain, Option<u8>)>,
    pub phase: Phase,
    pub current: PlayerId,
    pub rolled: bool,
    pub dice: Option<(u8, u8)>,
    /// Times each total (2 to 12) has been rolled this game; see `Game::roll_counts`.
    pub roll_counts: [u32; 11],
    pub robber: usize,
    pub buildings: &'a [Option<Building>],
    pub roads: &'a [Option<PlayerId>],
    pub players: Vec<PlayerView<'a>>,
    pub bank: Res,
    pub deck_left: usize,
    pub setup_needs: Option<&'static str>,
    pub discards: &'a [(PlayerId, u8)],
    pub steal_candidates: &'a [PlayerId],
    /// Set while players are picking free resources from an erupting volcano.
    pub volcano: Option<VolcanoView>,
    /// Where the last lava flow went (cleared by the next roll).
    pub lava: Option<Lava>,
    /// Corners holding a settlement that is on loan after lava hit a city (see `Game::damaged`).
    pub damaged: &'a [usize],
    /// Corners whose city has a wall (see `Game::walls`).
    pub walls: &'a [usize],
    pub trades: &'a [Trade],
    pub longest_road_holder: Option<PlayerId>,
    pub largest_army_holder: Option<PlayerId>,
    pub harbourmaster_holder: Option<PlayerId>,
    pub winner: Option<PlayerId>,
    pub log: &'a [LogEvent],
    /// The number of the first event in `log` (events are numbered from 0 for the whole game), so a client can tell
    /// which lines it already has when the window slides.
    pub log_start: usize,
    pub order: &'a [PlayerId],
    pub timer_mode: TimerMode,
    pub timer: Option<TimerView>,
}

/// What one seat is sent of the game that is its own: its hand and cards, what its cards are worth, and the rules
/// that depend on who it is (the bank's rates through its harbours, its Monopoly lock). Small, and the only part of a
/// view that a broadcast builds once per seat (`Game::private_view`).
#[derive(Serialize)]
pub struct PrivateView {
    pub you: PlayerId,
    pub hand: Res,
    pub dev: DevHand,
    pub dev_new: DevHand,
    pub vp_you: usize,
    pub dev_played: bool,
    pub ratios: ByResource<u8>,
    /// The harbours you own, for the trade dialog: players can't be offered bank-rate deals that these give.
    pub harbours: HarbourView,
    /// Resources you can't play Monopoly on until your turn ends, because you gave away
    /// `MONOPOLY_LOCK_CARDS` or more of them to other players this turn. All false when it isn't your turn.
    pub monopoly_locked: ByResource<bool>,
    pub road_building_left: u8,
}

/// The whole view for one seat: what everyone is sent (`public`) and what only this seat is (`private`). It
/// serializes as one flat object. It reads like a `PublicView` (`view.phase`); the seat's own fields are in `private`.
#[derive(Serialize)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct GameView<'a> {
    #[serde(flatten)]
    pub public: PublicView<'a>,
    #[serde(flatten)]
    pub private: PrivateView,
}

impl<'a> Deref for GameView<'a> {
    type Target = PublicView<'a>;

    fn deref(&self) -> &PublicView<'a> {
        &self.public
    }
}

impl Game {
    /// The view for seat `you`: `public_view` and `private_view` together. A broadcast builds the first once and the
    /// second for each seat instead (see `Room::broadcast`), so this is for a single seat.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn view<'a>(&'a self, you: PlayerId, connected: &PerPlayer<bool>, road_lens: &PerPlayer<usize>) -> GameView<'a> {
        GameView { public: self.public_view(connected, road_lens), private: self.private_view(you) }
    }

    /// What every seat is sent. `road_lens` is `self.longest_roads()`, passed in because it is the same for every
    /// seat (and costly): a broadcast computes it once instead of once per view.
    pub fn public_view<'a>(&'a self, connected: &PerPlayer<bool>, road_lens: &PerPlayer<usize>) -> PublicView<'a> {
        let over = self.phase == Phase::GameOver;
        let harbour_pts = self.harbour_points_all();
        let players = PlayerId::range(self.n)
            .map(|i| {
                let pl = &self.players[i];
                PlayerView {
                    id: i,
                    name: &self.names[i],
                    color: &self.colors[i],
                    connected: connected.get(i).copied().unwrap_or(true),
                    cards: pl.hand.total(),
                    diamonds: pl.diamonds,
                    dev_cards: pl.dev.total() + pl.dev_new.total(),
                    knights: pl.knights,
                    roads_left: pl.roads_left,
                    settlements_left: pl.settlements_left,
                    cities_left: pl.cities_left,
                    walls_left: pl.walls_left,
                    vp: self.vp_public(i),
                    longest_road: road_lens[i],
                    harbour_points: harbour_pts[i],
                    vp_total: if over { Some(self.vp_total(i)) } else { None },
                    vp_breakdown: if over { Some(self.vp_breakdown(i)) } else { None },
                    dice_income: pl.stats.dice_income,
                    stats: if over { Some(pl.stats) } else { None },
                }
            })
            .collect();
        let start = self.log.len().saturating_sub(LOG_WINDOW);
        let now = Instant::now();
        PublicView {
            settings: self.settings,
            discard_limit_now: self.discard_limit_now(),
            speed_roll_secs_now: self.speed_roll_secs_now(),
            board: Some(&self.board),
            revealed: self.revealed(),
            phase: self.phase,
            current: self.current,
            rolled: self.rolled,
            dice: self.dice,
            roll_counts: self.roll_counts,
            robber: self.robber,
            buildings: &self.buildings,
            roads: &self.roads,
            players,
            bank: self.bank,
            deck_left: self.deck.len(),
            setup_needs: if self.phase == Phase::Setup {
                Some(if self.setup_vertex.is_some() {
                    "road"
                } else if self.setup_is_city() {
                    "city"
                } else {
                    "settlement"
                })
            } else {
                None
            },
            discards: &self.discards,
            steal_candidates: &self.steal_candidates,
            volcano: match (self.phase, &self.pending_pick) {
                (Phase::VolcanoPick, Some(pick)) => pick.owed.first().map(|&(player, left)| VolcanoView {
                    hex: pick.hex,
                    player,
                    left,
                    setup: pick.reason == PickReason::LastSetupSettlement,
                    mist: matches!(pick.reason, PickReason::Mist { .. }),
                }),
                _ => None,
            },
            lava: self.lava,
            damaged: &self.damaged,
            walls: &self.walls,
            trades: &self.trades,
            longest_road_holder: self.longest_road_holder,
            largest_army_holder: self.largest_army_holder,
            harbourmaster_holder: self.harbourmaster_holder,
            winner: self.winner,
            log: &self.log[start..],
            log_start: self.log_dropped + start,
            order: &self.order,
            timer_mode: self.timer_mode,
            timer: self.clock.map(|c| TimerView {
                kind: c.kind,
                player: c.player,
                remaining_ms: c.deadline.saturating_duration_since(now).as_millis() as u64,
                total_ms: c.total.as_millis() as u64,
            }),
        }
    }

    /// What only seat `you` is sent.
    pub fn private_view(&self, you: PlayerId) -> PrivateView {
        PrivateView {
            you,
            hand: self.players[you].hand,
            dev: self.players[you].dev,
            dev_new: self.players[you].dev_new,
            vp_you: self.vp_total(you),
            dev_played: self.dev_played_by(you),
            ratios: ByResource::from_fn(|r| self.ratio(you, r)),
            harbours: self.harbours(you),
            monopoly_locked: ByResource::from_fn(|r| (self.settings.speed || you == self.current) && self.monopoly_locked_for(you, r)),
            road_building_left: if self.settings.speed { self.players[you].free_roads.min(self.players[you].roads_left) } else { self.road_building_left },
        }
    }
}
