import type { BoardData, GameView, Legal } from './types';

/**
 * Where the player may build or put the robber, worked out here from what the page already holds.
 *
 * The server used to send this (`legal` in every view), which was the biggest thing in a patch: a patch replaces a whole
 * array whenever its length changes, so every setup placement sent every free corner on the map again, and in Speed
 * mode, where every seat has a list, every build did it for each of up to 15 seats. The page has the board, the
 * buildings and roads, the players, the damaged corners, the revealed hexes and the rules, which is all it takes, so
 * the lists are not sent any more.
 *
 * This is a port of `src/game/legal.rs` (`Game::legal` and the functions it uses), and the two must be changed together.
 * It only decides what the page highlights and whether a build button can be pressed: the server still checks every
 * action by the rules, so a list that is wrong here costs a refused click, never a wrong move. Costs and hands are not
 * part of it (`legal.rs` leaves them out too): the build buttons look at the hand themselves.
 *
 * This file imports only types, so Node can run it directly, as `web/scripts/legal-test.mjs` and the end-to-end
 * scripts do.
 */

/** The parts of a view that `computeLegal` reads. A whole `GameView` is one. */
export type LegalInput = Pick<
  GameView,
  'you' | 'phase' | 'current' | 'setup_needs' | 'robber' | 'board' | 'buildings' | 'roads' | 'players' | 'damaged' | 'walls' | 'revealed' | 'settings'
>;

export const emptyLegal = (): Legal => ({ settlements: [], cities: [], walls: [], roads: [], bridges: [], hexes: [] });

// ---------------------------------------------------------------------------------------------------------------------
// What touches what
// ---------------------------------------------------------------------------------------------------------------------

/** Which corners and sides meet, which the server's `Board` keeps for every corner and hex and the page's `BoardData` does not. */
export interface Topology {
  /** For each corner, the sides that end at it. Bridge sites are included: a road network runs over a bridge. */
  edges: number[][];
  /** For each corner, the corners one land side away. Bridge sites are not: the distance rule ignores them. */
  neighbors: number[][];
  /** For each corner, the hexes round it. */
  hexes: number[][];
  /** For each hex, its six corners. */
  corners: number[][];
}

// The same lattice as `expandBoard` (boardGeometry.ts): a corner of hex (q, r) is at lattice point (2q + r + DX[i], 3r +
// DY[i]) and is drawn at (lx * sqrt(3) / 2, ly / 2), so a corner's position says which lattice point it is.
const SQRT3 = Math.sqrt(3);
const DX = [1, 1, 0, -1, -1, 0];
const DY = [-1, 1, 2, 1, -1, -2];

const cache = new WeakMap<BoardData, Topology>();

/** What touches what on `board`, worked out once per board (a game's board is the same object all game). */
export function topology(board: BoardData): Topology {
  const hit = cache.get(board);
  if (hit) return hit;
  const count = board.vertices.length;
  const edges: number[][] = Array.from({ length: count }, () => []);
  const neighbors: number[][] = Array.from({ length: count }, () => []);
  const hexes: number[][] = Array.from({ length: count }, () => []);
  board.edges.forEach((e, i) => {
    edges[e.a].push(i);
    edges[e.b].push(i);
    if (!e.bridge) {
      neighbors[e.a].push(e.b);
      neighbors[e.b].push(e.a);
    }
  });
  const at = new Map<string, number>();
  board.vertices.forEach((p, i) => at.set(`${Math.round((p.x * 2) / SQRT3)},${Math.round(p.y * 2)}`, i));
  const corners = board.hexes.map((h, hex) => {
    const ring: number[] = [];
    for (let i = 0; i < 6; i++) {
      const id = at.get(`${2 * h.q + h.r + DX[i]},${3 * h.r + DY[i]}`);
      if (id === undefined) throw new Error(`hex ${hex} has no corner ${i} on the board`);
      ring.push(id);
      hexes[id].push(hex);
    }
    return ring;
  });
  const made = { edges, neighbors, hexes, corners };
  cache.set(board, made);
  return made;
}

// ---------------------------------------------------------------------------------------------------------------------
// Where things may go
// ---------------------------------------------------------------------------------------------------------------------

/** What the player `you` of the view may do right now: `Game::legal(you)` in `src/game/legal.rs`. */
export function computeLegal(v: LegalInput): Legal {
  const l = emptyLegal();
  // In Speed mode everybody builds at once while the table is open (the `main` phase); everything else (setup and
  // the robber) is still one player's job.
  const openTable = v.settings.speed && v.phase === 'main';
  if (v.you !== v.current && !openTable) return l;

  const me = v.you;
  const { board, buildings, roads } = v;
  const t = topology(board);
  const mine = v.players[me];
  const corners = buildings.length;

  // Hexes still face down: the board says "mist" for every hex that began that way, and `revealed` lists the ones turned over.
  const turned = new Set((v.revealed ?? []).map((r) => r[0]));
  const hidden = (hex: number) => board.hexes[hex].terrain === 'mist' && !turned.has(hex);

  /** Empty corner with no building on any corner beside it (the distance rule). */
  const settlementFree = (c: number) => !buildings[c] && t.neighbors[c].every((n) => !buildings[n]);
  /** Where a starting settlement may go: a free corner that no hex under mist touches. */
  const setupSpotFree = (c: number) => settlementFree(c) && !t.hexes[c].some(hidden);
  const settlementConnected = (c: number) => settlementFree(c) && t.edges[c].some((e) => roads[e] === me);
  /** Side is empty and touches one of my buildings or roads (an opponent's building blocks going on through its corner). */
  const roadConnected = (e: number): boolean => {
    if (roads[e] != null) return false;
    const side = board.edges[e];
    for (const c of [side.a, side.b]) {
      const b = buildings[c];
      if (b) {
        if (b.owner === me) return true;
        continue;
      }
      if (t.edges[c].some((o) => o !== e && roads[o] === me)) return true;
    }
    return false;
  };
  const legalRoads = (): number[] => {
    if (mine.roads_left === 0) return [];
    const out: number[] = [];
    for (let e = 0; e < roads.length; e++) if (!board.edges[e].bridge && roadConnected(e)) out.push(e);
    return out;
  };
  const legalBridges = (): number[] => {
    if (!v.settings.bridges || mine.roads_left === 0) return [];
    const out: number[] = [];
    for (let e = 0; e < roads.length; e++) if (board.edges[e].bridge && roadConnected(e)) out.push(e);
    return out;
  };
  const corner = (ok: (c: number) => boolean): number[] => {
    const out: number[] = [];
    for (let c = 0; c < corners; c++) if (ok(c)) out.push(c);
    return out;
  };

  switch (v.phase) {
    case 'setup': {
      // The building just placed and waiting for its road is the current player's one with no road at it yet: every
      // starting settlement/city before it was given its road at once, and no one else's road can reach a corner that
      // the distance rule let a building be put on.
      const pending = v.setup_needs === 'road' ? corner((c) => buildings[c]?.owner === v.current && t.edges[c].every((e) => roads[e] == null))[0] : undefined;
      if (v.setup_needs === 'road') {
        if (pending !== undefined) l.roads = t.edges[pending].filter((e) => roads[e] == null && !board.edges[e].bridge);
      } else if (v.setup_needs === 'city') {
        l.cities = corner(setupSpotFree);
      } else {
        l.settlements = corner(setupSpotFree);
      }
      break;
    }
    case 'main': {
      l.roads = legalRoads();
      l.bridges = legalBridges();
      if (v.settings.city_walls && mine.walls_left > 0) {
        const walled = new Set(v.walls);
        l.walls = corner((c) => {
          const b = buildings[c];
          return !!b && b.owner === me && b.city && !walled.has(c);
        });
      }
      if (mine.settlements_left > 0) l.settlements = corner(settlementConnected);
      if (mine.cities_left > 0) {
        // Lava can leave a settlement on loan in place of a city; the next city must repair it before any other is built.
        const loans = new Set(v.damaged);
        const repairing = v.damaged.some((c) => buildings[c]?.owner === me);
        l.cities = corner((c) => {
          const b = buildings[c];
          return !!b && b.owner === me && !b.city && (!repairing || loans.has(c));
        });
      }
      break;
    }
    case 'road_building':
      l.roads = legalRoads();
      break;
    case 'move_robber': {
      const all = (hex: number) => hex !== v.robber;
      // Not onto a hex under mist (moving the robber there would show what it is), unless nowhere else is left.
      let open = board.hexes.map((_, h) => h).filter((h) => all(h) && !hidden(h));
      if (open.length === 0) open = board.hexes.map((_, h) => h).filter(all);
      if (v.settings.friendly_robber) {
        // Off limits: a hex beside a building of anyone else with this many points or fewer (what every player starts
        // with, so it follows the starting settlements and cities), unless that would leave nowhere to go.
        // (`Settings::friendly_robber_max_vp` in src/game/settings.rs; types.ts has `friendlyRobberMaxVp` for the same sum)
        const maxVp = v.settings.starting_settlements * v.settings.settlement_points + (v.settings.starting_cities ?? 0) * (v.settings.city_points ?? 2);
        const protectedSeat = v.players.map((p, q) => q !== me && p.vp <= maxVp);
        const free = open.filter((h) => !t.corners[h].some((c) => {
          const b = buildings[c];
          return !!b && protectedSeat[b.owner];
        }));
        if (free.length > 0) open = free;
      }
      l.hexes = open;
      break;
    }
    default:
      break;
  }
  return l;
}

// ---------------------------------------------------------------------------------------------------------------------
// Keeping what hasn't changed
// ---------------------------------------------------------------------------------------------------------------------

const sameList = (a: readonly number[], b: readonly number[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/**
 * `next`, except that every list that is what it was in `prev` is that very array, and the whole of `prev` if nothing
 * changed. The board is drawn from these lists, so a patch that doesn't move them leaves the board as it was.
 */
export function stableLegal(prev: Legal | undefined, next: Legal): Legal {
  if (!prev) return next;
  const keys = Object.keys(next) as (keyof Legal)[];
  const out = { ...next };
  let changed = false;
  for (const k of keys) {
    if (sameList(prev[k], next[k])) out[k] = prev[k];
    else changed = true;
  }
  return changed ? out : prev;
}
