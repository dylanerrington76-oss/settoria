/**
 * The hex grid: the one place the client does hex math. The game board, the map editor and the list of legal moves
 * all get their positions, corner numbers and "what touches what" from here.
 *
 * Hexes are pointy-top, in axial coordinates (q, r). Sides are numbered 0 (east) to 5, clockwise, and corners 0 (upper
 * right) to 5, clockwise, so side i runs from corner i to corner i + 1.
 *
 * Corners sit on an integer lattice, so a corner shared between hexes is found exactly, with no rounding: corner i of
 * hex (q, r) is at lattice point (2q + r + DX[i], 3r + DY[i]), which is drawn at (lx * sqrt(3) / 2, ly / 2) hex radii.
 *
 * This file imports nothing, so Node can run it directly.
 */

/** Board units per hex radius. */
export const S = 64;

const SQRT3 = Math.sqrt(3);

/** Where corner i is from its hex's centre, in lattice steps. The centre itself is at (2q + r, 3r). */
const DX = [1, 1, 0, -1, -1, 0];
const DY = [-1, 1, 2, 1, -1, -2];

export interface HexPos {
  q: number;
  r: number;
}

/** The hex across side i. */
export const STEPS: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [0, 1],
  [-1, 1],
  [-1, 0],
  [0, -1],
  [1, -1],
];

// ---------------------------------------------------------------------------------------------------------------------
// Positions
// ---------------------------------------------------------------------------------------------------------------------

/** The centre of hex (q, r), for hexes of the given radius (1 gives the units `BoardData` is in). */
export function hexCenter(q: number, r: number, radius = S) {
  return { x: radius * SQRT3 * (q + r / 2), y: radius * 1.5 * r };
}

/** The hex whose centre is nearest to a point (in board units; cube rounding). */
export function pixelToHex(x: number, y: number): HexPos {
  const fq = ((SQRT3 / 3) * x - y / 3) / S;
  const fr = ((2 / 3) * y) / S;
  const fs = -fq - fr;
  let q = Math.round(fq);
  let r = Math.round(fr);
  const s = Math.round(fs);
  const dq = Math.abs(q - fq);
  const dr = Math.abs(r - fr);
  const ds = Math.abs(s - fs);
  if (dq > dr && dq > ds) q = -r - s;
  else if (dr > ds) r = -q - s;
  return { q: q + 0, r: r + 0 }; // "+ 0" turns -0 into 0
}

export function hexDistance(a: HexPos, b: HexPos) {
  const dq = a.q - b.q;
  const dr = a.r - b.r;
  return (Math.abs(dq) + Math.abs(dr) + Math.abs(dq + dr)) / 2;
}

/** Corner i of a hex centred at (cx, cy). */
export function hexCorner(cx: number, cy: number, i: number, radius = S) {
  return { x: cx + radius * ((DX[i] * SQRT3) / 2), y: cy + radius * (DY[i] / 2) };
}

/** How far a side is from the centre of its hex. */
const APOTHEM = (SQRT3 / 2) * S;
/** How far past the coast a harbour's ship sits: 0.85 hex radii off the side. */
const SHIP_OFFSET = 0.85 * S;

/** Where a harbour on side `side` of hex (q, r) is drawn: the ship, and the two corners its piers reach. In board units. */
export function portLayout(q: number, r: number, side: number) {
  const c = hexCenter(q, r);
  const a = (60 * side * Math.PI) / 180;
  return {
    sx: c.x + Math.cos(a) * (APOTHEM + SHIP_OFFSET),
    sy: c.y + Math.sin(a) * (APOTHEM + SHIP_OFFSET),
    v1: hexCorner(c.x, c.y, side),
    v2: hexCorner(c.x, c.y, (side + 1) % 6),
  };
}

// ---------------------------------------------------------------------------------------------------------------------
// Corners, sides and what touches what
// ---------------------------------------------------------------------------------------------------------------------

/** A side as the two corners it joins. A bridge site is a side too, but not a side of any hex. */
export interface Side {
  a: number;
  b: number;
  bridge?: boolean;
}

export interface Lattice {
  /** Where each corner is, by corner number, in hex radii. */
  vertices: { x: number; y: number }[];
  /** The sides of the hexes, by side number, each with its smaller corner first. */
  sides: Side[];
  /** For each hex, its six corners. */
  corners: number[][];
}

/**
 * Numbers the corners and sides of a set of hexes, as `Geometry::build` in src/board.rs does: hexes in the order given,
 * each one's corners clockwise from the upper right, then its sides (corner i to corner i + 1); whatever has not been
 * seen before takes the next number. The server places buildings and roads by these numbers, so the order matters.
 */
export function buildLattice(hexes: readonly HexPos[]): Lattice {
  const cornerIds = new Map<string, number>();
  const seenSides = new Set<number>();
  const vertices: Lattice['vertices'] = [];
  const sides: Side[] = [];
  const corners = hexes.map(({ q, r }) => {
    const ring = DX.map((dx, i) => {
      const lx = 2 * q + r + dx;
      const ly = 3 * r + DY[i];
      const key = `${lx},${ly}`;
      let id = cornerIds.get(key);
      if (id === undefined) {
        id = vertices.length;
        cornerIds.set(key, id);
        vertices.push({ x: (lx * SQRT3) / 2, y: ly / 2 });
      }
      return id;
    });
    for (let i = 0; i < 6; i++) {
      const a = Math.min(ring[i], ring[(i + 1) % 6]);
      const b = Math.max(ring[i], ring[(i + 1) % 6]);
      // the pair as one number: corner numbers stay far below 2^20 (a map has at most 500 hexes)
      const key = a * 1048576 + b;
      if (!seenSides.has(key)) {
        seenSides.add(key);
        sides.push({ a, b });
      }
    }
    return ring;
  });
  return { vertices, sides, corners };
}

/** Which corners, sides and hexes meet. */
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

/** The lookup tables for `count` corners, the sides between them and each hex's ring of corners. */
export function buildTopology(count: number, sides: readonly Side[], corners: number[][]): Topology {
  const edges: number[][] = Array.from({ length: count }, () => []);
  const neighbors: number[][] = Array.from({ length: count }, () => []);
  const hexes: number[][] = Array.from({ length: count }, () => []);
  sides.forEach((e, i) => {
    edges[e.a].push(i);
    edges[e.b].push(i);
    if (!e.bridge) {
      neighbors[e.a].push(e.b);
      neighbors[e.b].push(e.a);
    }
  });
  corners.forEach((ring, hex) => ring.forEach((c) => hexes[c].push(hex)));
  return { edges, neighbors, hexes, corners };
}

/**
 * The hexes that have corners `a` and `b` as the ends of one of their sides, and which side of each it is. A coast side
 * has one, a side between two hexes has two, and two corners that no hex side joins have none.
 */
export function hexSides(t: Topology, a: number, b: number): { hex: number; side: number }[] {
  const out: { hex: number; side: number }[] = [];
  for (const hex of t.hexes[a]) {
    const ring = t.corners[hex];
    const i = ring.indexOf(a);
    if (ring[(i + 1) % 6] === b) out.push({ hex, side: i });
    else if (ring[(i + 5) % 6] === b) out.push({ hex, side: (i + 5) % 6 });
  }
  return out;
}
