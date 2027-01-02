import golden from './terrainSpecs.json';
import type { HexTerrain, Terrain, TerrainSpec } from './types';

/**
 * The table of terrains: what each is called, the colors it is drawn in, whether it carries a number and what resource it
 * makes (`TERRAIN_SPECS` in src/terrain.rs, sent as `terrain_specs`). It plays the part for terrain that `SettingSpec`s play
 * for the numeric settings, with one difference: the map editor and the Node tests have no server to be sent it, and
 * `mapModel.ts` has to know which hexes carry a number without one. So the table starts as `terrainSpecs.json`, a copy of
 * the server's that a Rust test keeps true (`the_clients_copy_of_the_table_is_the_servers`), and `useGame` replaces it with
 * what the server sends the moment it is sent (right after `welcome`, before any lobby or game is drawn).
 *
 * This file imports only types and the JSON, so Node can run it directly.
 */
let specs: readonly TerrainSpec[] = golden as TerrainSpec[];
let byKey = index(specs);

function index(rows: readonly TerrainSpec[]): Map<string, TerrainSpec> {
  return new Map(rows.map((s) => [s.key, s]));
}

/** Replace the table with what the server sent. */
export function setTerrainSpecs(rows: readonly TerrainSpec[]): void {
  specs = rows;
  byKey = index(rows);
}

/** Every terrain, in the order the server lists them (the order of the map editor's palette and of `terrain_pool` in a map file). */
export function terrainSpecs(): readonly TerrainSpec[] {
  return specs;
}

/** The row of `t`. A terrain this page has no row for (a server newer than the page) reads as a plain hex of that name. */
export function terrainSpec(t: Terrain): TerrainSpec {
  return byKey.get(t) ?? unknown(t);
}

/** Whether a hex of terrain `t` carries a number token. Face-down hexes (`'mist'`) and not-yet-chosen ones (`null`) are not asked about: they count as numbered. */
export function hasNumber(t: HexTerrain | null | undefined): boolean {
  return t == null || t === 'mist' ? true : terrainSpec(t).has_number;
}

const FALLBACK = { center: '#cccccc', edge: '#aaaaaa', border: '#888888', hi: '#eeeeee' };
function unknown(t: string): TerrainSpec {
  return { key: t as Terrain, name: t, article_name: t, has_number: true, robber_start_eligible: false, resource: null, corners: null, free_pick: false, diamonds: false, exchange: false, palette: FALLBACK, glyph: null, reminder: null };
}
