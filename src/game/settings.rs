//! The rules of one game that the host can change (`Settings`), and what they must satisfy.

use super::clock::SPEED_ROLL_SECS;
use crate::types::{ByDev, DevCard};
use serde::{Deserialize, Serialize};

/// Most starting settlements and cities (summed over all players) the board can reasonably hold.
/// (Fifteen players with 5 starting buildings each is 75.)
pub const MAX_SETUP_SETTLEMENTS_TOTAL: usize = 75;
/// From this many players on, the points to win default is `POINTS_TO_WIN_LARGE_TABLE` (see `Settings::scaled_for`).
pub const LARGE_TABLE: usize = 4;
/// The points to win at a table of `LARGE_TABLE` or more players, where the host left the setting at its default.
pub const POINTS_TO_WIN_LARGE_TABLE: u8 = 10;
/// The fewest players for which the Special Build Phase is played (see `Settings::special_build_for`).
pub const SPECIAL_BUILD_MIN_PLAYERS: usize = 5;
/// Standard development deck: knights, road building, year of plenty, monopoly, victory points, alchemists.
/// (In a 25-card deck: 14 knights, 2 + 2 + 2, 5 victory points and no alchemist.)
const STANDARD_DECK: ByDev<usize> = ByDev([14, 2, 2, 2, 5, 0]);
/// The mix when `Settings::alchemist` is on: two Alchemists take their place from the knights, which go from
/// 14 to 12 (in a 25-card deck: 12 knights, 2 + 2 + 2, 5 victory points and 2 alchemists).
const ALCHEMIST_DECK: ByDev<usize> = ByDev([12, 2, 2, 2, 5, 2]);

/// One numeric setting, described once: the row in `NUM_SETTINGS` that everything else is built from. The struct field of
/// the same name, `Default`, `Settings::validate`, `Settings::changes`, the form the lobby draws (the table is sent to the
/// client, see `ServerMsg::SettingSpecs` and `LobbyView`) and the table in `docs/Rules.md` (`rules_table`) all read it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct NumSetting {
    /// The field of `Settings`, and its name on the wire.
    pub key: &'static str,
    /// Title-case name, shown in the lobby and the docs and named in the error when the value is out of range
    /// (`Settings::changes` lowercases it for the game log).
    pub label: &'static str,
    /// The standard value: `Settings::default()`, and the lobby's "Standard" choice.
    pub default: u8,
    /// Smallest allowed value.
    pub min: u8,
    /// Largest allowed value.
    pub max: u8,
    /// The heading the lobby lists the setting under. Rows of a group are next to each other, in the order shown.
    pub group: &'static str,
    /// What it does, in a sentence, for `docs/Rules.md`. Not sent to the client.
    #[serde(skip)]
    #[allow(dead_code)] // (read by the test that writes docs/Rules.md)
    pub about: &'static str,
    /// Reads the field called `key`.
    #[serde(skip)]
    pub get: fn(&Settings) -> u8,
}

/// Defines `Settings` and `NUM_SETTINGS` together, so a number has one row and its field, default, range, label and
/// group cannot disagree. Every field is a `u8` (the numbers) or a `bool` (the switches, each with its own default).
macro_rules! settings {
    (
        numbers {
            $(
                $(#[$nmeta:meta])*
                $nkey:ident {
                    label: $label:literal,
                    default: $default:expr,
                    min: $min:expr,
                    max: $max:expr,
                    group: $group:literal,
                    about: $about:literal $(,)?
                }
            )+
        }
        switches {
            $( $(#[$smeta:meta])* $skey:ident = $sdefault:expr, )+
        }
    ) => {
        /// The rules of one game. `Settings::default()` is the host's starting point.
        /// Every number has a range (the row of `NUM_SETTINGS` it is defined by, checked by `validate`), and the server
        /// refuses anything outside it.
        #[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
        #[serde(default)]
        pub struct Settings {
            $( $(#[$nmeta])* pub $nkey: u8, )+
            $( $(#[$smeta])* pub $skey: bool, )+
        }

        impl Default for Settings {
            fn default() -> Self {
                Settings { $( $nkey: $default, )+ $( $skey: $sdefault, )+ }
            }
        }

        /// Every numeric setting, in the order the lobby and the docs list them.
        pub const NUM_SETTINGS: &[NumSetting] = &[
            $(
                NumSetting {
                    key: stringify!($nkey),
                    label: $label,
                    default: $default,
                    min: $min,
                    max: $max,
                    group: $group,
                    about: $about,
                    get: |s| s.$nkey,
                },
            )+
        ];
    };
}

settings! {
    numbers {
        /// Points needed to win, checked on the player's own turn.
        points_to_win {
            label: "Points to win", default: 15, min: 3, max: 99, group: "Winning",
            about: "Points needed to win, checked on your own turn. Left at the default, it is 10 at a table of 4 or more players."
        }
        settlement_points {
            label: "Settlement points", default: 1, min: 0, max: 10, group: "Points",
            about: "Points for each settlement."
        }
        city_points {
            label: "City points", default: 2, min: 0, max: 10, group: "Points",
            about: "Points for each city."
        }
        longest_road_points {
            label: "Longest Road points", default: 2, min: 0, max: 10, group: "Points",
            about: "Points for the award."
        }
        largest_army_points {
            label: "Largest Army points", default: 2, min: 0, max: 10, group: "Points",
            about: "Points for the award."
        }
        /// Points each Victory Point card is worth.
        vp_card_points {
            label: "Victory Point card points", default: 1, min: 0, max: 10, group: "Points",
            about: "Points for each Victory Point card."
        }
        /// Shortest road that can hold Longest Road.
        longest_road_min {
            label: "Longest Road minimum", default: 5, min: 2, max: 20, group: "Awards",
            about: "Shortest road that can hold the award."
        }
        /// Fewest knights that can hold Largest Army.
        largest_army_min {
            label: "Largest Army minimum", default: 3, min: 1, max: 20, group: "Awards",
            about: "Fewest Knights that can hold the award."
        }
        max_roads {
            label: "Max roads", default: 15, min: 10, max: 99, group: "Pieces and supply",
            about: "Road pieces per player inculding bridges."
        }
        max_settlements {
            label: "Max settlements", default: 5, min: 1, max: 25, group: "Pieces and supply",
            about: "Settlement pieces per player."
        }
        max_cities {
            label: "Max cities", default: 4, min: 0, max: 25, group: "Pieces and supply",
            about: "City pieces per player."
        }
        /// City walls each player has (only with `city_walls`).
        max_city_walls {
            label: "Max city walls", default: 4, min: 1, max: 25, group: "Pieces and supply",
            about: "City wall pieces per player (only with City walls on)."
        }
        /// Size of the development card deck (split in the standard proportions).
        dev_cards {
            label: "Development cards", default: 25, min: 0, max: 99, group: "Pieces and supply",
            about: "Size of the deck, in the standard proportions."
        }
        /// Cards of each resource in the bank at the start.
        resource_max {
            label: "Max of each resource", default: 19, min: 1, max: 99, group: "Pieces and supply",
            about: "Cards of each resource in the bank."
        }
        /// Settlements (each with one road) every player places during setup.
        starting_settlements {
            label: "Starting settlements", default: 2, min: 1, max: 5, group: "Setup",
            about: "Settlements (each with a road) every player places in setup."
        }
        /// Cities (each with one road) every player places during setup, after all starting settlements.
        starting_cities {
            label: "Starting cities", default: 0, min: 0, max: 5, group: "Setup",
            about: "Cities (each with a road) every player places in setup after starting settlements."
        }
        /// How many rolls of the dice make the time between rolls grow by one second (only with `variable_speed`).
        speed_step_rolls {
            label: "Rolls per roll timer increase", default: 10, min: 1, max: 99, group: "Speed mode",
            about: "With the variable roll timer: rolls of the dice between two rises of 1 second."
        }
        /// The longest the time between two rolls can grow to, in seconds (only with `variable_speed`; never below
        /// `SPEED_ROLL_SECS`, where it starts).
        speed_roll_cap_secs {
            label: "Roll timer cap", default: 20, min: SPEED_ROLL_SECS as u8, max: 99, group: "Speed mode",
            about: "With the variable roll timer: the longest the time between rolls can reach, in seconds."
        }
        /// After a 7, players holding MORE than this many cards discard half. With `variable_discard` this is
        /// the limit the game starts with.
        discard_limit {
            label: "Card discard limit", default: 7, min: 1, max: 50, group: "Robber and trading",
            about: "After a 7, players holding more than this discard half."
        }
        /// How many rolls of the dice make the discard limit rise by one (only with `variable_discard`).
        discard_step_rolls {
            label: "Rolls per discard limit increase", default: 10, min: 1, max: 99, group: "Robber and trading",
            about: "With the variable limit: rolls of the dice between two rises of 1."
        }
        /// The highest the discard limit can climb to (only with `variable_discard`; never below `discard_limit`).
        discard_limit_cap {
            label: "Discard limit cap", default: 10, min: 1, max: 50, group: "Robber and trading",
            about: "With the variable limit: the highest it can reach. Not below the discard limit."
        }
        /// Resources given to the bank per card received (harbours can only improve on this).
        bank_ratio {
            label: "Bank trade ratio", default: 4, min: 1, max: 8, group: "Robber and trading",
            about: "Cards given to the bank for one card; harbours can only improve on it."
        }
    }
    switches {
        /// The discard limit rises as the game goes on: by one after every `discard_step_rolls` rolls of the dice
        /// (every roll of the game counts, whoever rolls it), until it reaches `discard_limit_cap`.
        variable_discard = false,
        /// The Alchemist development card is in the deck. Played at the start of a turn, before the dice are
        /// rolled, it lets its owner choose what the dice show. See `Game::do_alchemist`. Not played in Speed
        /// mode, which has no turns to start, so the deck is the standard one there whatever this says.
        alchemist = false,
        /// Robber can't go on a hex touching a player with `Settings::friendly_robber_max_vp` or fewer points
        /// (what every player starts the game with, so it follows the starting settlements setting). On by default.
        friendly_robber = true,
        /// Players may build bridges: a road over a narrow stretch of water between two land corners
        /// (`Edge::bridge`). A bridge costs `COST_BRIDGE`, uses one of the player's road pieces and counts
        /// as one road for Longest Road.
        bridges = false,
        /// The Harbourmaster award, played like Longest Road and Largest Army. Each settlement on a harbour earns its
        /// owner 1 harbour point and each city on a harbour 2; the first player to reach `HARBOURMASTER_MIN` of them
        /// takes the card, worth `HARBOURMASTER_POINTS` points, and anyone with more harbour points than its holder
        /// takes it from them. See `Game::update_harbourmaster`.
        harbourmaster = false,
        /// Players may wall their cities (`COST_WALL`). A walled city is unaffected by the robber and is worth
        /// `WALL_POINTS`. Lava that reduces the city to a settlement destroys the wall. See `Game::do_build_wall`.
        city_walls = false,
        /// The Special Build Phase (the 5-6 player extension of the board game, here for any table of
        /// `SPECIAL_BUILD_MIN_PLAYERS` or more): when a turn ends, every other player in turn order gets a short timed
        /// mini-turn (`TimerMode::special_build_secs`) to build, or buy a development card, with the cards they hold.
        /// No trading, no development cards played. On by default; it has no effect below 5 players or in Speed mode
        /// (which has no turns), see `Settings::special_build_for`. See `Game::end_special_build`.
        special_build = true,
        /// Settoria Speed: there are no turns. After setup the server rolls the dice every `SPEED_ROLL_SECS`
        /// seconds (more with `variable_speed`), and every player can build and trade at any time. See `Game::do_speed`.
        speed = false,
        /// Speed mode only: the time between two rolls grows as the game goes on, by one second after every
        /// `speed_step_rolls` rolls of the dice, until it reaches `speed_roll_cap_secs`.
        variable_speed = false,
    }
}

fn in_range(label: &str, v: u8, lo: u8, hi: u8) -> Result<(), String> {
    if v < lo || v > hi {
        Err(format!("{label} must be between {lo} and {hi}"))
    } else {
        Ok(())
    }
}

/// The numbers `Settings::changes` doesn't list one by one: the bank ratio has its own wording, and the steps and caps
/// of the two variable timers matter only inside the line about the timer they belong to.
const LOGGED_ELSEWHERE: &[&str] = &["bank_ratio", "discard_step_rolls", "discard_limit_cap", "speed_step_rolls", "speed_roll_cap_secs", "max_city_walls"];

/// The table of numeric settings as Markdown, for the "Game settings" section of `docs/Rules.md` (a test keeps the file
/// in step with it: see `tests::settings`).
#[cfg(test)]
pub(crate) fn rules_table() -> String {
    let mut t = String::from("| Setting (`Settings` field) | Default | Allowed | What it does |\n|---|---|---|---|\n");
    for n in NUM_SETTINGS {
        t.push_str(&format!("| {} (`{}`) | {} | {} to {} | {} |\n", n.label, n.key, n.default, n.min, n.max, n.about));
    }
    t
}

impl Settings {
    /// Whether a table of `players` plays the Special Build Phase: the host left it on, there are
    /// `SPECIAL_BUILD_MIN_PLAYERS` or more of them, and the game has turns (Speed mode has none, so the setting is
    /// ignored there, as `alchemist` is).
    pub fn special_build_for(&self, players: usize) -> bool {
        self.special_build && !self.speed && players >= SPECIAL_BUILD_MIN_PLAYERS
    }

    /// Total starting buildings (settlements plus cities) each player places during setup.
    pub fn starting_buildings(&self) -> usize {
        self.starting_settlements as usize + self.starting_cities as usize
    }

    /// Friendly Robber protects players with this many visible points or fewer: the points every player has
    /// once setup is over (the starting settlements and cities at their point values), so nobody is fair game for
    /// the robber just because the game started with more buildings each.
    pub fn friendly_robber_max_vp(&self) -> usize {
        self.starting_settlements as usize * self.settlement_points as usize
            + self.starting_cities as usize * self.city_points as usize
    }

    /// Reject out-of-range values (every number against its row in `NUM_SETTINGS`) and combinations that cannot be
    /// played. The rules that relate one setting to another live here and only here: the lobby shows this message
    /// instead of checking them again.
    pub fn validate(&self) -> Result<(), String> {
        for n in NUM_SETTINGS {
            in_range(n.label, (n.get)(self), n.min, n.max)?;
        }
        if self.variable_discard && self.discard_limit_cap < self.discard_limit {
            return Err("The discard limit cap can't be lower than the starting discard limit".into());
        }
        if self.starting_settlements > self.max_settlements {
            return Err("Starting settlements can't exceed max settlements".into());
        }
        if self.starting_cities > self.max_cities {
            return Err("Starting cities can't exceed max cities".into());
        }
        if self.starting_settlements + self.starting_cities > self.max_roads {
            return Err(if self.starting_cities == 0 {
                "Each starting settlement needs a road, so max roads can't be lower".into()
            } else {
                "Each starting settlement and city needs a road, so max roads can't be lower".into()
            });
        }
        Ok(())
    }

    /// The discard limit for a 7 that is rolled after `rolls_before` earlier rolls of the dice. Without
    /// `variable_discard` that is always `discard_limit`; with it, the limit starts there, goes up by one after
    /// every `discard_step_rolls` rolls, and stops at `discard_limit_cap`.
    pub fn discard_limit_after(&self, rolls_before: u32) -> u8 {
        if !self.variable_discard {
            return self.discard_limit;
        }
        let rises = rolls_before / u32::from(self.discard_step_rolls.max(1));
        let cap = u32::from(self.discard_limit_cap.max(self.discard_limit));
        (u32::from(self.discard_limit) + rises).min(cap) as u8
    }

    /// Speed mode: the seconds the countdown to a roll lasts when `rolls_before` rolls of the dice have been made.
    /// Without `variable_speed` that is always `SPEED_ROLL_SECS`; with it, the countdown starts there, grows by one
    /// second after every `speed_step_rolls` rolls, and stops at `speed_roll_cap_secs`.
    pub fn speed_roll_secs_after(&self, rolls_before: u32) -> u64 {
        if !self.variable_speed {
            return SPEED_ROLL_SECS;
        }
        let rises = u64::from(rolls_before / u32::from(self.speed_step_rolls.max(1)));
        let cap = u64::from(self.speed_roll_cap_secs).max(SPEED_ROLL_SECS);
        (SPEED_ROLL_SECS + rises).min(cap)
    }

    /// The rules a table of `players` actually plays with. With more than 4 players the shared bank and the
    /// development deck would run dry far too quickly, so each one that the host left at the standard size
    /// grows: 5 or 6 players get 24 cards of each resource and a 34-card deck (the 5-6 player extension of the
    /// board game), 7 or 8 get 30 and 44, 9 or 10 get 36 and 54, 11 or 12 get 42 and 60, 13 or 14 get 48 and 66,
    /// and 15 get 54 and 72. A bigger table also reaches the end sooner: with 4 or more players the points to win
    /// are `POINTS_TO_WIN_LARGE_TABLE` (10) instead of the standard 15, which stays for 1 to 3 players. A value
    /// the host changed is never touched.
    pub fn scaled_for(mut self, players: usize) -> Settings {
        let d = Settings::default();
        if players >= LARGE_TABLE && self.points_to_win == d.points_to_win {
            self.points_to_win = POINTS_TO_WIN_LARGE_TABLE;
        }
        let (bank, deck) = match players {
            0..=4 => return self,
            5..=6 => (24, 34),
            7..=8 => (30, 44),
            9..=10 => (36, 54),
            11..=12 => (42, 60),
            13..=14 => (48, 66),
            _ => (54, 72),
        };
        if self.resource_max == d.resource_max {
            self.resource_max = bank;
        }
        if self.dev_cards == d.dev_cards {
            self.dev_cards = deck;
        }
        self
    }

    /// Whether `players` people can all fit their starting settlements and cities on the board.
    pub fn check_players(&self, players: usize) -> Result<(), String> {
        if players * self.starting_buildings() > MAX_SETUP_SETTLEMENTS_TOTAL {
            return Err(if self.starting_cities == 0 {
                format!(
                    "{} players with {} starting settlements each won't fit on the board (at most {} in total)",
                    players, self.starting_settlements, MAX_SETUP_SETTLEMENTS_TOTAL
                )
            } else {
                format!(
                    "{} players with {} starting settlements and {} starting cities each won't fit on the board (at most {} in total)",
                    players, self.starting_settlements, self.starting_cities, MAX_SETUP_SETTLEMENTS_TOTAL
                )
            });
        }
        Ok(())
    }

    /// "label value" (the row's label in lowercase) for each number that differs from the standard choice, then a phrase
    /// for each switch that is on (for the game log).
    pub fn changes(&self) -> Vec<String> {
        let d = Settings::default();
        let mut v = vec![];
        for n in NUM_SETTINGS {
            let now = (n.get)(self);
            if now != n.default && !LOGGED_ELSEWHERE.contains(&n.key) {
                v.push(format!("{} {now}", n.label.to_lowercase()));
            }
        }
        if self.bank_ratio != d.bank_ratio {
            v.push(format!("bank trade {}:1", self.bank_ratio));
        }
        if self.variable_discard {
            v.push(format!(
                "variable discard limit (up 1 every {} rolls, to at most {})",
                self.discard_step_rolls, self.discard_limit_cap
            ));
        }
        if self.alchemist {
            v.push("Alchemist card".to_string());
        }
        if self.friendly_robber != d.friendly_robber {
            v.push(format!("Friendly Robber {}", if self.friendly_robber { "on" } else { "off" }));
        }
        if self.bridges {
            v.push("Bridges on".to_string());
        }
        if self.special_build != d.special_build && !self.speed {
            v.push(format!("Special Build Phase {}", if self.special_build { "on" } else { "off" }));
        }
        if self.harbourmaster {
            v.push("Harbourmaster on".to_string());
        }
        if self.city_walls {
            v.push(format!("City walls on (at most {} each)", self.max_city_walls));
        }
        if self.speed {
            v.push("Speed mode".to_string());
            if self.variable_speed {
                v.push(format!(
                    "variable roll timer (up 1 s every {} rolls, to at most {} s)",
                    self.speed_step_rolls, self.speed_roll_cap_secs
                ));
            }
        }
        v
    }

    /// Whether the deck holds Alchemists: the setting is on and the game has turns (Speed mode has none, so a
    /// card played "before the roll" would mean nothing there).
    pub fn alchemist_in_deck(&self) -> bool {
        self.alchemist && !self.speed
    }

    /// Cards of each kind in a deck of `dev_cards`: the standard 14/2/2/2/5 mix (12/2/2/2/5 and two Alchemists with
    /// `alchemist` on) scaled to the chosen size (largest-remainder rounding, so the total is exact).
    pub fn deck_counts(&self) -> ByDev<usize> {
        let mix = if self.alchemist_in_deck() { &ALCHEMIST_DECK } else { &STANDARD_DECK };
        let total: usize = mix.0.iter().sum();
        let want = self.dev_cards as usize;
        let mut counts = ByDev::from_fn(|c| mix[c] * want / total);
        let left = want - counts.0.iter().sum::<usize>();
        let mut order = DevCard::ALL;
        order.sort_by_key(|&c| std::cmp::Reverse(mix[c] * want % total));
        for &c in order.iter().cycle().take(left) {
            counts[c] += 1;
        }
        counts
    }
}
