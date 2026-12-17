// Game rules that don't come from the form: read from a JSON file the host picks, or drawn at random.
//
// A settings file is one object with the field names of `Settings` (the same shape as a map's
// `recommended_settings`, see docs/Rules.md). Both ways end in an ordinary `set_settings`, so the server checks the
// result like any other change. No React in here, so the tests can run it in Node.
import { HARBOURMASTER_POINTS, MAX_SETUP_SETTLEMENTS_TOTAL, MIN_PLAYERS, WALL_POINTS, standardSettings, type NumKey, type SettingSpec, type Settings } from './types';

/** The biggest settings file that is read. A file with every setting in it is under 2 KB. */
export const MAX_SETTINGS_BYTES = 16 * 1024;

export type SettingsFileResult =
  /** `patch` is what to change: every rule, except the game mode when the file doesn't name it. */
  { ok: true; patch: Partial<Settings> } | { ok: false; issues: string[] };

/**
 * Reads the text of a settings file. A rule the file leaves out is set to its standard value, so one file always gives
 * the same rules; the game mode (`speed`) is the exception and stays as it is. Every problem found is listed. The rules
 * that relate one setting to another are not checked here: the server does that (`Settings::validate`).
 */
export function parseSettingsFile(text: string, specs: readonly SettingSpec[]): SettingsFileResult {
  const fail = (...issues: string[]): SettingsFileResult => ({ ok: false, issues });
  let json: unknown;
  try {
    json = JSON.parse(text.replace(/^\uFEFF/, '')); // some editors start a file with a byte order mark
  } catch {
    return fail('The file is not valid JSON.');
  }
  if (!json || typeof json !== 'object' || Array.isArray(json)) return fail('The file must hold one object, such as {"points_to_win": 10}.');
  if ('hexes' in json) return fail('This looks like a map file. Use “Upload map…” for it.');

  const standard = standardSettings(specs);
  const patch: Record<string, number | boolean> = { ...standard };
  const issues: string[] = [];
  let namesSpeed = false;
  for (const [key, value] of Object.entries(json)) {
    if (!Object.prototype.hasOwnProperty.call(standard, key)) {
      issues.push(`“${key}” is not a setting.`);
      continue;
    }
    const spec = specs.find((sp) => sp.key === key);
    if (spec) {
      if (typeof value === 'number' && Number.isInteger(value) && value >= spec.min && value <= spec.max) patch[key] = value;
      else issues.push(`${spec.label} (“${key}”) must be a whole number from ${spec.min} to ${spec.max}.`);
    } else if (typeof value === 'boolean') {
      patch[key] = value;
      if (key === 'speed') namesSpeed = true;
    } else {
      issues.push(`“${key}” must be true or false.`);
    }
  }
  if (issues.length > 0) return fail(...issues);
  if (!namesSpeed) delete patch.speed;
  return { ok: true, patch: patch as Partial<Settings> };
}

/**
 * The most points one player could ever hold under `s`, ignoring the room on the board: every piece built and every
 * award and Victory Point card held. Used so that a random game can always be won, on paper at least.
 */
export function mostPoints(s: Settings): number {
  // The standard deck of 25 has 5 Victory Point cards and 14 Knights (12 with the Alchemist, which Speed mode leaves out).
  const vpCards = Math.floor((s.dev_cards * 5) / 25);
  const knights = Math.floor((s.dev_cards * (s.alchemist && !s.speed ? 12 : 14)) / 25);
  return (
    s.max_settlements * s.settlement_points +
    s.max_cities * s.city_points +
    vpCards * s.vp_card_points +
    (s.max_roads >= s.longest_road_min ? s.longest_road_points : 0) +
    (knights >= s.largest_army_min ? s.largest_army_points : 0) +
    (s.harbourmaster ? HARBOURMASTER_POINTS : 0) +
    (s.city_walls ? Math.min(s.max_cities, s.max_city_walls) * WALL_POINTS : 0)
  );
}

/**
 * Random game rules over the whole allowed range of every setting. The game mode is left out, as it is for "standard".
 * What comes back is always accepted by the server, lets `players` people start, needs more points than they have after
 * setup, and no more than they could ever get.
 */
export function randomSettings(specs: readonly SettingSpec[], players: number, speed: boolean, random: () => number = Math.random): Partial<Settings> {
  const int = (lo: number, hi: number) => lo + Math.floor(random() * (hi - lo + 1));
  const spec = (key: NumKey): SettingSpec => specs.find((sp) => sp.key === key)!;
  const seated = Math.max(players, MIN_PLAYERS);
  const perPlayer = Math.floor(MAX_SETUP_SETTLEMENTS_TOTAL / seated);

  // Almost every draw works out; the few that can't be won (no way to score, say) are drawn again.
  for (let tries = 0; tries < 1000; tries++) {
    const s: Record<string, number | boolean> = { ...standardSettings(specs) };
    for (const sp of specs) s[sp.key] = int(sp.min, sp.max);
    for (const key of Object.keys(s)) if (typeof s[key] === 'boolean') s[key] = random() < 0.5;
    const r = s as unknown as Settings;
    r.speed = speed;

    // The rules that tie two settings together (`Settings::validate` and `check_players` in src/game/settings.rs).
    const settlements = spec('starting_settlements');
    r.starting_settlements = int(settlements.min, Math.min(settlements.max, r.max_settlements, perPlayer));
    const cities = spec('starting_cities');
    r.starting_cities = int(cities.min, Math.min(cities.max, r.max_cities, perPlayer - r.starting_settlements));
    r.discard_limit_cap = int(Math.max(spec('discard_limit_cap').min, r.discard_limit), spec('discard_limit_cap').max);

    const goal = spec('points_to_win');
    const start = r.starting_settlements * r.settlement_points + r.starting_cities * r.city_points;
    const lowest = Math.max(goal.min, start + 1);
    const highest = Math.min(goal.max, mostPoints(r));
    if (lowest > highest) continue;
    r.points_to_win = int(lowest, highest);

    const patch: Partial<Settings> = r;
    delete patch.speed;
    return patch;
  }
  // Only reachable with a `random` that isn't one.
  const { speed: _, ...standard } = standardSettings(specs);
  return standard;
}
