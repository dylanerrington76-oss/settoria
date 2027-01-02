import type { Topology } from './hexGrid';

/** Resource bundle indexed [brick, lumber, ore, grain, wool]. */
export type Res = [number, number, number, number, number];

/** Development cards by kind, indexed like `DEV_NAMES`. */
export type DevCounts = [number, number, number, number, number, number];

export const RES_NAMES = ['brick', 'lumber', 'ore', 'grain', 'wool'] as const;
export const RES_ICONS = ['🧱', '🪵', '⛰️', '🌾', '🐑'] as const;
export const RES_IDX = [0, 1, 2, 3, 4] as const;

export const DEV_NAMES = ['Knight', 'Road Building', 'Year of Plenty', 'Monopoly', 'Victory Point', 'Alchemist'] as const;
/** Index of the Alchemist, the one card played at the start of a turn instead of rolling. */
export const DEV_ALCHEMIST = 5;
/** Index of the Victory Point card, which is never played. */
export const DEV_VICTORY_POINT = 4;
export const devHelp = (kind: number, vpCardPoints: number): string =>
  [
    'Move the robber and steal a card',
    'Build 2 roads for free',
    'Take any 2 resources from the bank',
    'Take every card of one resource from the other players',
    `Worth ${vpCardPoints} point${vpCardPoints === 1 ? '' : 's'}. Stays hidden until you win`,
    'Play it at the start of your turn, before rolling: you choose what each die shows',
  ][kind];

export const COST_ROAD: Res = [1, 1, 0, 0, 0];
export const COST_SETTLEMENT: Res = [1, 1, 0, 1, 1];
export const COST_CITY: Res = [0, 0, 3, 2, 0];
export const COST_DEV: Res = [0, 0, 1, 1, 1];
export const COST_BRIDGE: Res = [0, 1, 0, 0, 1];
export const COST_WALL: Res = [1, 1, 1, 1, 1];
/** What each city wall is worth (`WALL_POINTS` in src/game/scoring.rs). */
export const WALL_POINTS = 1;

/** How many players one table seats (MIN_PLAYERS and MAX_PLAYERS in src/map_def.rs). */
export const MIN_PLAYERS = 2;
export const MAX_PLAYERS = 15;

/** Colours a player can pick when joining. Hex values must match PALETTE in src/game.rs. */
export const PALETTE = [
  { name: 'Orange', hex: '#FE5100' },
  { name: 'Purple', hex: '#613393' },
  { name: 'Gold', hex: '#FFCD00' },
  { name: 'Green', hex: '#69BE28' },
  { name: 'Blue', hex: '#0033A0' },
  { name: 'Red', hex: '#CC0000' },
  { name: 'Mystic Blue', hex: '#7BAFD4' },
  { name: 'White', hex: '#FFFFFF' },
  { name: 'Silver', hex: '#8A8D8F' },
  { name: 'Black', hex: '#000000' },
  { name: 'Maroon', hex: '#500000' },
  { name: 'Khaki', hex: '#C8C372' },
  { name: 'Teal', hex: '#00857C' },
  { name: 'Pink', hex: '#F277B6' },
  { name: 'Navy', hex: '#002855' },
] as const;

export const colorName = (hex: string): string =>
  PALETTE.find((c) => c.hex.toLowerCase() === hex.toLowerCase())?.name ?? hex;

const channel = (v: number): number => {
  const c = v / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
};
const rgb = (hex: string): [number, number, number] => {
  const n = parseInt(hex.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
/** WCAG relative luminance, 0 (black) to 1 (white). */
export const luminance = (hex: string): number => {
  const [r, g, b] = rgb(hex);
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
};
const contrast = (a: number, b: number): number => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

const CREAM_LUM = luminance('#efe9dd');
const textCache = new Map<string, string>();
/**
 * A darker version of a player color for colored text on the cream panels:
 * the color itself if it is already readable, otherwise darkened until it has
 * a 4.5:1 contrast ratio (so gold, white, silver and light blue stay legible).
 */
export function textColor(hex: string): string {
  const hit = textCache.get(hex);
  if (hit) return hit;
  let [r, g, b] = rgb(hex);
  const to = (v: number) => v.toString(16).padStart(2, '0');
  let out = hex;
  for (let i = 0; i < 40 && contrast(luminance(out), CREAM_LUM) < 4.5; i++) {
    r *= 0.93;
    g *= 0.93;
    b *= 0.93;
    out = '#' + to(Math.round(r)) + to(Math.round(g)) + to(Math.round(b));
  }
  textCache.set(hex, out);
  return out;
}

const NAVY_LUM = luminance('#143153');
const lightCache = new Map<string, string>();
/**
 * The counterpart of `textColor` for the dark panels of the phone layout (the log): a lighter version of a
 * player color, lightened until it has a 4.5:1 contrast ratio against the panel's navy.
 */
export function lightTextColor(hex: string): string {
  const hit = lightCache.get(hex);
  if (hit) return hit;
  const [r, g, b] = rgb(hex);
  const mix = (v: number, t: number) => Math.round(v + (255 - v) * t).toString(16).padStart(2, '0');
  let out = hex;
  for (let i = 1; i <= 40 && contrast(luminance(out), NAVY_LUM) < 4.5; i++) out = '#' + mix(r, i * 0.05) + mix(g, i * 0.05) + mix(b, i * 0.05);
  lightCache.set(hex, out);
  return out;
}

/** Turn timer modes the host can choose in the lobby (seconds must match `TimerMode::secs` in src/game.rs). */
export type TimerMode = 'very_fast' | 'fast' | 'normal' | 'slow';
export const TIMER_MODES: { id: TimerMode; label: string; secs: number }[] = [
  { id: 'very_fast', label: 'Very Fast', secs: 30 },
  { id: 'fast', label: 'Fast', secs: 60 },
  { id: 'normal', label: 'Normal', secs: 120 },
  { id: 'slow', label: 'Slow', secs: 240 },
];

/** What the server says about one map it can play (see `MapInfo` in src/maps.rs). The lobby's picker is built from these. */
export interface MapInfo {
  id: string;
  name: string;
  /** Empty if the map doesn't say. */
  author: string;
  hexes: number;
  players_min: number;
  players_max: number;
  /** One of the maps compiled into the server, as opposed to one someone added. */
  builtin: boolean;
  /** The rules the map suggests. Offered to the host, never applied automatically. */
  recommended_settings?: Settings;
}

/** One lobby that is open to join, from `GET /api/rooms` (`OpenRoom` in src/main.rs). */
export interface OpenRoom {
  code: string;
  /** The name of whoever sits in seat 0. */
  host: string;
  /** Seats filled, computer players included. */
  players: number;
  max_players: number;
  /** The name of the map the host has chosen so far. */
  map: string;
  /** The color of each seat, in seat order. */
  colors: string[];
}

/**
 * The rules of one game, chosen by the host in the lobby. Field names mirror `Settings` in src/game/settings.rs, which
 * is what actually enforces the rules. The defaults, ranges and labels of the numbers are not repeated here: the server
 * sends them as a table of `SettingSpec`s (`NUM_SETTINGS` there), and `standardSettings` builds the standard rules from it.
 */
export interface Settings {
  points_to_win: number;
  discard_limit: number;
  /** The discard limit rises as the game goes on: by 1 after every `discard_step_rolls` rolls, up to `discard_limit_cap`. */
  variable_discard: boolean;
  /** Rolls of the dice (all players') between two rises of the discard limit. */
  discard_step_rolls: number;
  /** The highest the discard limit can climb to. */
  discard_limit_cap: number;
  /** The Alchemist development card is in the deck (never in Speed mode). */
  alchemist: boolean;
  friendly_robber: boolean;
  /**
   * The Special Build Phase: after each turn every other player gets a short timed mini-turn to build or buy a development
   * card with the cards in hand (no trading, no cards played). Played only with `SPECIAL_BUILD_MIN_PLAYERS` or more players
   * and never in Speed mode, whatever this says.
   */
  special_build: boolean;
  bridges: boolean;
  /** The Harbourmaster award: 3 harbour points (a settlement on a harbour is 1, a city 2) take a card worth 2 points, until someone has more. */
  harbourmaster: boolean;
  /** Cities can be walled: a walled city is unaffected by the robber and worth `WALL_POINTS`. */
  city_walls: boolean;
  max_roads: number;
  max_cities: number;
  /** City wall pieces per player (with `city_walls`). */
  max_city_walls: number;
  max_settlements: number;
  dev_cards: number;
  resource_max: number;
  settlement_points: number;
  city_points: number;
  longest_road_points: number;
  largest_army_points: number;
  vp_card_points: number;
  longest_road_min: number;
  largest_army_min: number;
  starting_settlements: number;
  starting_cities: number;
  bank_ratio: number;
  /** Settoria Speed: no turns, the server rolls every `SPEED_ROLL_SECS` seconds, everyone builds and trades at any time. */
  speed: boolean;
  /** Speed mode only: the time between rolls grows by 1 second after every `speed_step_rolls` rolls, up to `speed_roll_cap_secs`. */
  variable_speed: boolean;
  /** Rolls of the dice between two rises of the roll timer (with `variable_speed`). */
  speed_step_rolls: number;
  /** The longest the roll timer can grow to, in seconds (with `variable_speed`; never below `SPEED_ROLL_SECS`). */
  speed_roll_cap_secs: number;
}

/** Seconds between the automatic rolls in Speed mode, where the variable roll timer starts (SPEED_ROLL_SECS in src/game/clock.rs). */
export const SPEED_ROLL_SECS = 10;

/** Most starting settlements and cities, summed over all players, that a game may start with (`MAX_SETUP_SETTLEMENTS_TOTAL` in src/game/settings.rs). */
export const MAX_SETUP_SETTLEMENTS_TOTAL = 75;

/** The names of the numeric fields of `Settings`. */
export type NumKey = { [K in keyof Settings]: Settings[K] extends number ? K : never }[keyof Settings];
/** The names of the on/off fields of `Settings`. */
export type SwitchKey = { [K in keyof Settings]: Settings[K] extends boolean ? K : never }[keyof Settings];

/**
 * One numeric setting as the server describes it (a row of `NUM_SETTINGS` in src/game/settings.rs), sent in the `lobby`
 * message and as `setting_specs` right after `welcome`. The lobby's form and the list of rules in a game are drawn from
 * these: the range is what the server enforces, and a value outside it is refused with the server's own message.
 */
export interface SettingSpec {
  key: NumKey;
  /** Title-case name. */
  label: string;
  /** The standard value. */
  default: number;
  min: number;
  max: number;
  /** The heading it is listed under; the rows of a group are next to each other. */
  group: string;
}

/** The fewest players for the Special Build Phase (`SPECIAL_BUILD_MIN_PLAYERS` in src/game/settings.rs). */
export const SPECIAL_BUILD_MIN_PLAYERS = 5;

/** The standard value of every on/off setting: all off except Friendly Robber and the Special Build Phase (the server checks that, see `Settings::default`).
 *  The switches need no table of their own from the server. This is typed so that a new one must be listed. */
export const SWITCH_DEFAULTS: Record<SwitchKey, boolean> = {
  variable_discard: false,
  alchemist: false,
  friendly_robber: true,
  special_build: true,
  bridges: false,
  harbourmaster: false,
  city_walls: false,
  speed: false,
  variable_speed: false,
};

/** The standard rules: every number at the default in `specs`, every switch at its default in `SWITCH_DEFAULTS`. */
export function standardSettings(specs: readonly SettingSpec[]): Settings {
  const s: Record<string, number | boolean> = { ...SWITCH_DEFAULTS };
  for (const sp of specs) s[sp.key] = sp.default;
  return s as unknown as Settings;
}

/** Harbour points needed to take the Harbourmaster card, and what the card is worth (`HARBOURMASTER_MIN` and `HARBOURMASTER_POINTS` in src/game/scoring.rs). */
export const HARBOURMASTER_MIN = 3;
export const HARBOURMASTER_POINTS = 2;

/** Friendly Robber protects players with this many visible points or fewer in a standard game (2 starting settlements worth 1 point each). */
export const FRIENDLY_ROBBER_MAX_VP = 2;

/**
 * Friendly Robber protects players with this many visible points or fewer: the points every player has once
 * setup is over, i.e. the starting settlements and cities at their point values (`Settings::friendly_robber_max_vp` in src/game/settings.rs).
 */
export function friendlyRobberMaxVp(s: Pick<Settings, 'starting_settlements' | 'settlement_points' | 'starting_cities' | 'city_points'>): number {
  return s.starting_settlements * s.settlement_points + s.starting_cities * s.city_points;
}

/**
 * How many of the 36 throws of two dice make `total`: 6 for a 7 down to 1 for a 2 or a 12, and 0 for anything that can't
 * be thrown. A number token's pips are this (`dice_ways` in src/board.rs).
 */
export const diceWays = (total: number): number => (total >= 2 && total <= 12 ? 6 - Math.abs(7 - total) : 0);

/** What the running countdown is for. Only `turn` is the standard per-turn clock. */
export type ClockKind = 'setup_settlement' | 'setup_city' | 'setup_road' | 'roll' | 'discard' | 'robber' | 'steal' | 'volcano' | 'ranch' | 'turn' | 'auto_roll' | 'special_build';
export const CLOCK_LABELS: Record<ClockKind, string> = {
  setup_settlement: 'Settlement',
  setup_city: 'City',
  setup_road: 'Road',
  roll: 'Roll',
  discard: 'Discard',
  robber: 'Robber',
  steal: 'Rob',
  volcano: 'Volcano',
  ranch: 'Ranch',
  turn: '',
  auto_roll: 'Next roll',
  special_build: 'Build',
};
export const CLOCK_TITLES: Record<ClockKind, string> = {
  setup_settlement: 'Time left to place a settlement',
  setup_city: 'Time left to place a city',
  setup_road: 'Time left to place a road',
  roll: 'Time left to roll (not counted against turn time)',
  discard: 'Time left to discard (not counted against turn time)',
  robber: 'Time left to move the robber (not counted against turn time)',
  steal: 'Time left to choose who to rob (not counted against turn time)',
  volcano: 'Time left to pick a free resource from the volcano (not counted against turn time)',
  ranch: 'Time left to pick a resource at the ranch (not counted against turn time)',
  turn: 'Time left on this turn',
  auto_roll: 'Time until the server rolls the dice',
  special_build: 'Time left in the Special Build Phase (not counted against turn time)',
};
export interface TimerView {
  kind: ClockKind;
  player: number;
  remaining_ms: number;
  total_ms: number;
  /**
   * Only in patched views: counts how often the server has sent the countdown afresh. It changes whenever the
   * countdown restarts, even at the same `remaining_ms` (Speed mode restarts at the same time after every roll), so the
   * `timer` object is replaced and the clock counts down again from the time it holds.
   */
  sent?: number;
}

export type Terrain = 'hills' | 'forest' | 'mountains' | 'fields' | 'pasture' | 'desert' | 'volcano' | 'gold' | 'diamond_mine' | 'ranch' | 'amalgam_of_abundance';
/** What the board says a hex is: a terrain, or `'mist'` for a hex that is face down (see mist.ts). */
export type HexTerrain = Terrain | 'mist';

/** The colors a hex is drawn in (`Palette` in src/terrain.rs): its gradient runs from `center` to `edge`. */
export interface TerrainPalette {
  center: string;
  edge: string;
  border: string;
  hi: string;
}

/** The colors of the resource symbol on a hex that makes a resource (`GlyphColors` in src/terrain.rs). */
export interface TerrainGlyph {
  fill: string;
  fill2: string;
  stroke?: string;
}

/**
 * One terrain as the server describes it (a row of `TERRAIN_SPECS` in src/terrain.rs), sent as `terrain_specs` right after
 * `setting_specs`. The board is drawn and the log and the reminders worded from it, and the map editor asks it which hexes
 * carry a number. Only what the browser needs is sent: the rules (what a hex pays, when, and what the robber stops) stay
 * on the server. `terrainSpecs.ts` holds the table and a copy of it (terrainSpecs.json) to start from.
 */
export interface TerrainSpec {
  key: Terrain;
  /** The name used in map files (equal to `key`; it may have an underscore where a sentence has a space: `diamond_mine`). */
  name: string;
  /** The name for a sentence: "a forest", "hills". */
  article_name: string;
  /** Whether a hex of this terrain carries a number token. One that doesn't is never rolled. */
  has_number: boolean;
  /** The robber may start on a hex of this terrain, when a map doesn't say where he starts (the desert). */
  robber_start_eligible: boolean;
  /** The resource it makes (an index into the five resources), or null for a hex that makes none. */
  resource: number | null;
  /** For a hex that pays by the corner (the amalgam): each corner's resource, clockwise from the upper right, null where a corner gets nothing. Null for every other hex. */
  corners: (number | null)[] | null;
  /** It gives its buildings a free card of their choice instead (volcano, gold). */
  free_pick: boolean;
  /** It pays its buildings diamonds, not cards (diamond mine): 1 for a settlement, 2 for a city. */
  diamonds: boolean;
  /** Its buildings swap sheep for a card of the owner's choice (ranch): once for a settlement, twice for a city. */
  exchange: boolean;
  palette: TerrainPalette;
  /** The resource symbol's colors, for a hex that makes a resource. */
  glyph: TerrainGlyph | null;
  /** A paragraph for the game's info dialog while a board has a hex of this terrain, or null. */
  reminder: string | null;
}
export type Phase =
  | 'setup'
  | 'roll'
  | 'discard'
  | 'move_robber'
  | 'steal'
  | 'volcano_pick'
  | 'main'
  | 'road_building'
  | 'special_build'
  | 'game_over';

export interface Hex {
  q: number;
  r: number;
  x: number;
  y: number;
  terrain: HexTerrain;
  number: number | null;
}
export interface Vertex {
  x: number;
  y: number;
}
export interface Edge {
  a: number;
  b: number;
  bridge?: boolean;
}
export interface Port {
  a: number;
  b: number;
  resource: number | null;
}
/** How a map asks to be drawn (`MapStyle` in src/map_def.rs). Cosmetic only; the board is never drawn differently by map id. */
export interface MapStyle {
  /** Draw a faint hex grid across the open sea. */
  sea_grid: boolean;
}
/**
 * A hex as the server sends it: `[q, r, terrain, number]`. Everything else about a hex (where it is drawn, its
 * corners and sides) follows from `q` and `r`, so the server leaves it out; see `expandBoard` in boardGeometry.ts.
 */
export type WireHex = [q: number, r: number, terrain: HexTerrain, number: number | null];
/**
 * The board as it comes over the socket (`impl Serialize for Board` in src/board_wire.rs): the hexes, the harbours
 * and the few things that can't be worked out from the hexes. `expandBoard` turns it into a `BoardData`.
 */
export interface WireBoard {
  map: string;
  style: MapStyle;
  hexes: WireHex[];
  ports: Port[];
  /** The bridge sites as pairs of corner ids, in edge order (left out when there are none). */
  bridges?: [a: number, b: number][];
  desert: number;
}
/** What the page works with: the board with its corners and sides worked out (see `expandBoard`). */
export interface BoardData {
  /** Which map this is a board of: its id in the server's map list (`MapInfo.id`). */
  map: string;
  /** The map's drawing hints, from its file. */
  style: MapStyle;
  hexes: Hex[];
  vertices: Vertex[];
  edges: Edge[];
  /** Which corners, sides and hexes meet, worked out with them. */
  topology: Topology;
  ports: Port[];
  /** The hex the robber starts on. */
  desert: number;
}
export interface Building {
  owner: number;
  city: boolean;
}
/** Where a player's points came from, in points (`VpBreakdown` in src/game.rs). The parts add up to `vp_total`. */
export interface VpBreakdown {
  settlements: number;
  cities: number;
  /** City walls (0 unless the game has them on). */
  city_walls: number;
  dev_cards: number;
  largest_army: number;
  longest_road: number;
  /** The Harbourmaster card (0 unless the game has it on and this player holds it). */
  harbourmaster: number;
}
/** Whole-game totals per player, sent once the game is over (`PlayerStats` in src/game.rs). */
export interface PlayerStats {
  /** Resource cards received because of dice rolls, volcano picks included. */
  dice_income: number;
  /** `dice_income` split by resource, in RES_NAMES order (brick, lumber, ore, grain, wool). The five add up to `dice_income`. */
  dice_by_resource: number[];
  /** Development cards bought from the deck, with resources or with a diamond. */
  dev_cards_bought: number;
  /** Diamonds ever paid to this player (dice, a last starting placement, a hex turned over from mist), spent or not. Not part of `dice_income`. */
  diamonds_earned: number;
  /** Completed player-to-player trades (bank trades are not counted). */
  trades: number;
  /** Robber+: cards taken from other players with the robber (a 7 or a Knight). */
  robber_gained: number;
  /** Robber-: cards other players took from this player with the robber. */
  robber_lost: number;
  /** Dice-: cards discarded after a 7 for holding more than the discard limit. */
  dice_discarded: number;
  /** Blocked: cards the robber stopped this player's hexes from paying out (volcano and gold picks included). */
  blocked: number;
  /**
   * Luck, in cards (two decimals): dice income minus the income the player's buildings were expected to bring in
   * from the roll probabilities. Positive is lucky. Hexes under the robber are left out of the expectation
   * (see `blocked`) and so are rolls named with the Alchemist.
   */
  luck: number;
}
export interface PlayerView {
  id: number;
  name: string;
  color: string;
  connected: boolean;
  cards: number;
  /** Diamonds held (from diamond mines). Public, and not part of `cards`: they are never discarded or stolen. */
  diamonds: number;
  dev_cards: number;
  knights: number;
  roads_left: number;
  settlements_left: number;
  cities_left: number;
  walls_left: number;
  vp: number;
  longest_road: number;
  /** Harbour points: 1 for each settlement and 2 for each city on a harbour. Always 0 unless `settings.harbourmaster`. */
  harbour_points: number;
  /** Dice income so far, public all game: the input of the live win% bar (see `postgame.ts`). */
  dice_income: number;
  vp_total: number | null;
  /** Set together with `vp_total`, once the game is over. */
  vp_breakdown: VpBreakdown | null;
  /** Set together with `vp_total`, once the game is over. */
  stats: PlayerStats | null;
}
/** `blocked`: the offer is a bank-rate deal for this player's own harbour, so they can't accept it (only decline). */
export type Reply = 'proposer' | 'pending' | 'accepted' | 'blocked' | 'declined';
/** The most offers one player may have open at once (MAX_OPEN_TRADES in src/game.rs). */
export const MAX_OPEN_TRADES = 4;
/** Seconds a bank trade or a completed player trade adds to the turn clock (BONUS_SECS in src/game.rs). */
export const TRADE_BONUS_SECS = 10;
export interface Trade {
  /** Unique per game; replies, confirmations and withdrawals name an offer by it. */
  id: number;
  from: number;
  give: Res;
  want: Res;
  replies: Reply[];
}
/** One lava flow: the volcano's hex, the die (1 to 6) and the corner it ran down (`Lava` in src/game.rs). */
export interface Lava {
  hex: number;
  /** The volcano's corners are numbered 1 to 6 clockwise from the upper right: corner `i` of the hex is `i + 1`. */
  die: number;
  vertex: number;
}
/** Who is picking a resource at a volcano, gold field or ranch, and how many cards they still take (`VolcanoView` in src/game.rs). */
export interface VolcanoView {
  hex: number;
  player: number;
  left: number;
  /** True while a last starting settlement is picking (no eruption follows). */
  setup: boolean;
  /** True while the pick is the free card for a gold field or volcano that a road has just turned over (`hex` is that hex; no eruption follows). */
  mist: boolean;
}
/** What a lava flow did to the corner it reached (`LavaEffect` in src/log_event.rs). */
export type LavaEffect = 'nothing' | 'destroyed' | 'demoted';
/**
 * Where a player may build or put the robber right now (`Legal` in src/game/view.rs). The server doesn't send it: the
 * page works it out from the view (`computeLegal` in legal.ts), so it is not a field of `GameView`.
 */
export interface Legal {
  settlements: number[];
  cities: number[];
  /** Cities that could be walled (empty unless the game has city walls on). */
  walls: number[];
  roads: number[];
  /** Where a bridge could go (empty unless the game has bridges on). */
  bridges: number[];
  hexes: number[];
}
/**
 * One entry of the game log, as sent by the server (`LogEvent` in src/log_event.rs).
 * The server says what happened; `Log` in ui.tsx decides how to show it. `player` is the
 * seat id of whoever the entry is about; resources are indices in RES_NAMES order.
 */
export type LogEvent =
  | { type: 'game_started' }
  | { type: 'map_chosen'; map: string; name: string }
  | { type: 'custom_rules'; changes: string[] }
  | { type: 'turn_order'; order: number[] }
  | { type: 'setup_ended_early' }
  | { type: 'setup_complete' }
  | { type: 'rolled'; player: number; dice: [number, number] }
  /** Speed mode: the server rolled, so nobody is the roller. */
  | { type: 'dice_rolled'; dice: [number, number] }
  | { type: 'collected'; player: number; cards: Res }
  | { type: 'diamonds_collected'; player: number; count: number }
  | { type: 'bank_short'; resource: number }
  | { type: 'must_discard'; limit: number }
  | { type: 'discarded'; player: number; count: number }
  | { type: 'robber_must_move' }
  | { type: 'robber_moved'; player: number }
  | { type: 'stole'; player: number; victim: number }
  | { type: 'volcano_picked'; player: number; resource: number }
  | { type: 'volcano_blocked'; hex: number }
  | { type: 'gold_picked'; player: number; resource: number }
  | { type: 'gold_blocked'; hex: number }
  /** A ranch's number was rolled and the player handed `count` sheep back to the bank; that many picks follow. */
  | { type: 'ranch_returned'; player: number; count: number }
  | { type: 'ranch_picked'; player: number; resource: number }
  | { type: 'ranch_blocked'; hex: number }
  /** A road or bridge turned a hex over; `card` is the resource it paid the builder (null: a desert, an empty bank, or a free pick to come). */
  | { type: 'mist_lifted'; player: number; hex: number; terrain: Terrain; card: number | null; second?: number }
  | { type: 'mist_picked'; player: number; resource: number }
  | { type: 'volcano_bank_empty' }
  | { type: 'lava_flow'; hex: number; die: number; effect: LavaEffect; owner: number | null }
  | { type: 'placed_settlement'; player: number }
  | { type: 'placed_city'; player: number }
  | { type: 'built_settlement'; player: number }
  | { type: 'built_road'; player: number }
  | { type: 'built_bridge'; player: number }
  | { type: 'built_city'; player: number }
  | { type: 'built_wall'; player: number }
  | { type: 'wall_destroyed'; player: number }
  | { type: 'bought_dev_card'; player: number }
  | { type: 'bought_dev_card_with_diamond'; player: number }
  | { type: 'played_knight'; player: number }
  | { type: 'played_road_building'; player: number }
  | { type: 'played_year_of_plenty'; player: number; first: number; second: number }
  | { type: 'played_monopoly'; player: number; resource: number; taken: number }
  | { type: 'played_alchemist'; player: number }
  | { type: 'bank_trade'; player: number; give: number; get: number; ratio: number }
  | { type: 'trade_proposed'; player: number }
  | { type: 'trade_completed'; player: number; with: number }
  | { type: 'longest_road_taken'; player: number; roads: number }
  | { type: 'longest_road_lost' }
  | { type: 'largest_army_taken'; player: number; knights: number }
  | { type: 'harbourmaster_taken'; player: number; points: number }
  | { type: 'harbourmaster_lost' }
  | { type: 'won'; player: number; points: number }
  /** A countdown ran out and the server acted. For `discard`, `player` is whoever's turn it is. */
  | { type: 'timed_out'; player: number; kind: ClockKind };

export interface GameView {
  you: number;
  board: BoardData;
  phase: Phase;
  /**
   * Whose turn it is. In Speed mode nobody has one: in setup this is who places, and after it, whoever places the
   * robber on the next 7 (or is placing it now: the player of a 7 in the rotation, or of a Knight).
   */
  current: number;
  rolled: boolean;
  dice: [number, number] | null;
  /** How many times each dice total was rolled this game: index 0 is 2, index 10 is 12 (`Game::roll_counts` in src/game.rs). */
  roll_counts: number[];
  robber: number;
  buildings: (Building | null)[];
  roads: (number | null)[];
  players: PlayerView[];
  hand: Res;
  /** Development cards held, indexed like `DEV_NAMES`. */
  dev: DevCounts;
  dev_new: DevCounts;
  vp_you: number;
  bank: Res;
  deck_left: number;
  dev_played: boolean;
  ratios: [number, number, number, number, number];
  /** The harbours you own: players can't be offered the bank-rate deals these give (see `bankRateDeal`). */
  harbours: Harbours;
  /** Resources you can't play Monopoly on until your turn ends (Speed mode: until the next roll); none unless it is your turn (MONOPOLY_LOCK_CARDS in src/game.rs). */
  monopoly_locked: boolean[];
  setup_needs: 'settlement' | 'city' | 'road' | null;
  discards: [number, number][];
  steal_candidates: number[];
  /** Set while players pick free resources from an erupting volcano (one player at a time). */
  volcano: VolcanoView | null;
  /**
   * The hexes that began under mist and have been turned over, as `[hex, terrain, number]`. The board always says
   * `"mist"` for these; this is what they are (see `seenBoard` in mist.ts). Left out until there is one.
   */
  revealed?: [hex: number, terrain: Terrain, number: number | null][];
  /** Where the last lava flow went; cleared by the next roll. */
  lava: Lava | null;
  /** Corners holding a settlement that is on loan after lava hit a city and its owner had no settlement piece left. */
  damaged: number[];
  /** Corners whose city has a wall. */
  walls: number[];
  /** Free roads still to place: from the phase after a Road Building card, or (Speed mode) your own credit of free roads. */
  road_building_left: number;
  /** Offers currently open; in a classic game only the player whose turn it is can have any. */
  trades: Trade[];
  longest_road_holder: number | null;
  largest_army_holder: number | null;
  /** Who holds the Harbourmaster card; always `null` unless `settings.harbourmaster`. */
  harbourmaster_holder: number | null;
  winner: number | null;
  log: LogEvent[];
  /** Number of the first line in `log` (lines are numbered from 0 for the whole game). */
  log_start: number;
  /** Seat ids in turn order (randomised at the start of the game). */
  order: number[];
  timer_mode: TimerMode;
  timer: TimerView | null;
  settings: Settings;
  /** The discard limit a 7 is held to right now (`settings.discard_limit` is where it starts). */
  discard_limit_now: number;
  /** Speed mode: the seconds the countdown to the next roll lasts (`SPEED_ROLL_SECS`, more with `settings.variable_speed`). */
  speed_roll_secs_now: number;
}
/** The view as it comes over the socket: the same, but with the board in its short form. */
export type WireGameView = Omit<GameView, 'board'> & { board: WireBoard };

/** How the table stands before a game starts (`LobbyView` in src/main.rs). The maps to choose from are not part of it: see `ServerMsg`. */
export interface LobbyState {
  you: number;
  players: LobbyPlayer[];
  timer: TimerMode;
  settings: Settings;
  /** The numeric settings and their ranges (the same table as `setting_specs`); it never changes, so a lobby patch never touches it. */
  setting_specs: SettingSpec[];
  /** The id of the chosen map. */
  map: string;
}

export interface LobbyPlayer {
  name: string;
  color: string;
  connected: boolean;
  /** A computer player (see `src/bot.rs`): the host can remove it again before the game starts. */
  bot?: boolean;
}

/** One step of a patch's path: a key of an object, or an index into an array. */
export type PatchStep = string | number;
/** `[path, value]` sets what is at `path` to `value`; `[path]` removes the key there (see `src/patch.rs`). */
export type PatchOp = [path: PatchStep[], value?: unknown];
/**
 * What changed in the view since the last message: `ops` for everything but the board and the log, and the log
 * events the client doesn't have yet, numbered from `log_from`. `seq` is one more than the last message's.
 */
export interface GamePatch {
  type: 'patch';
  seq: number;
  ops: PatchOp[];
  log_from?: number;
  log?: LogEvent[];
}

export type ServerMsg =
  /** Answer to `create_room`: the new room's code. `/r/CODE` is its address, and `/ws?room=CODE` what others connect to. */
  | { type: 'room_created'; code: string }
  | { type: 'welcome'; token: string }
  /** The whole lobby. A server that is sending patches sends one first, then `lobby_patch`es to it. */
  | ({ type: 'lobby' } & LobbyState)
  /** What changed in the lobby since the last `lobby` or `lobby_patch` (`ops` as in a game `patch`, applied to a `LobbyState`). */
  | { type: 'lobby_patch'; ops: PatchOp[] }
  /** Every map the host can choose from. Sent once after `welcome`, and again after a `resync` in the lobby; never as part of `lobby`. */
  | { type: 'maps'; maps: MapInfo[] }
  /** One map that has just been uploaded: goes at the end of the list held. */
  | { type: 'map_added'; map: MapInfo }
  /** The table of numeric settings. Sent after `welcome` (and `maps`) to everyone who joins or rejoins, so a seat that comes back to a game in progress, and is sent no lobby, still has it. */
  | { type: 'setting_specs'; specs: SettingSpec[] }
  /** The table of terrains (see `TerrainSpec`). Sent right after `setting_specs`, to the same connections; never part of a lobby. */
  | { type: 'terrain_specs'; specs: TerrainSpec[] }
  /** The whole view, with the board. `seq` (0) is there when the server is sending patches, which count on from it. */
  | { type: 'game'; seq?: number; view: WireGameView }
  | GamePatch
  /** `code` is `color_taken` (a `join` whose color was just taken), `no_such_room` (the room is not open, or has closed) or `no_room` (a message before `create_room` on a connection that came without `?room=`). */
  | { type: 'error'; message: string; code?: string };

export const covers = (have: Res, need: Res): boolean => need.every((n, i) => have[i] >= n);

/** Giving this many cards of one resource to other players in one turn locks it out of Monopoly until the turn ends (src/game.rs). */
export const MONOPOLY_LOCK_CARDS = 2;
/** Which harbours a player owns: a 3:1 for anything, and a 2:1 for each resource (`HarbourView` in src/game.rs). */
export interface Harbours {
  any: boolean;
  resource: boolean[];
}
/**
 * Whether handing over `give` for `getTotal` cards from another player is nothing but bank trades that these harbours
 * allow: every resource given is a whole number of 3s (3:1 harbour) or 2s (its own 2:1 harbour), and the groups add up to
 * `getTotal`. Harbour owners must use the bank for those (`bank_rate_deal` in src/game.rs, which this mirrors).
 */
export function bankRateDeal(give: Res, getTotal: number, h: Harbours): boolean {
  if (getTotal <= 0 || !(h.any || h.resource.some(Boolean))) return false;
  const size = Math.floor(total(give) / 2) + 1;
  let reach: boolean[] = new Array<boolean>(size + 1).fill(false);
  reach[0] = true;
  for (let r = 0; r < give.length; r++) {
    const n = give[r];
    if (n === 0) continue;
    const options: number[] = [];
    if (h.resource[r] && n % 2 === 0) options.push(n / 2);
    if (h.any && n % 3 === 0) options.push(n / 3);
    if (options.length === 0) return false; // a resource that doesn't fit a harbour ratio is not a bank deal
    const next: boolean[] = new Array<boolean>(size + 1).fill(false);
    reach.forEach((ok, have) => {
      if (!ok) return;
      for (const add of options) if (have + add <= size) next[have + add] = true;
    });
    reach = next;
  }
  return getTotal <= size && reach[getTotal];
}
export const total = (r: readonly number[]): number => r.reduce((a, b) => a + b, 0);
export const bump = (r: Res, i: number, d: number): Res =>
  r.map((x, j) => (j === i ? x + d : x)) as Res;
