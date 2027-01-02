import { memo, useEffect, useMemo, useRef, useState } from 'react';
import type { MutableRefObject } from 'react';
import { Gem, Glyph, PieceShadow, CityWall, PieceShape, PortLabel, SHADOW_DY, SHADOW_OPACITY, isVeryDark, pieceEdge, shade } from './art';
import { DesertArt, DesertDefs, DesertRobberShade } from './DesertArt';
import { S, hexCenter, hexCorner, hexSides, portLayout } from './hexGrid';
import { useMapZoom } from './mapZoom';
import type { MapZoomApi, ZoomEdge } from './mapZoom';
import { seenBoard } from './mist';
import { terrainSpec, terrainSpecs } from './terrainSpecs';
import { RanchArt } from './RanchArt';
import { AmalgamArt, AmalgamDefs } from './AmalgamArt';
import { GameView, HexTerrain, TerrainSpec, Vertex, diceWays } from './types';

// What a terrain looks like (its colors, and the resource symbol on it) is read from the table of terrains
// (`terrainSpecs.ts`, which the server sends): this file draws it, and keeps only the pictures.

/** A hex that is face down: cool grey, with the fog drawn over it (`MistArt`). It is not a terrain, so it has no row in the table of terrains. */
const MIST_STYLE = { center: '#d3dce2', edge: '#a8b6c0', border: '#7f909c', hi: '#eef3f6' };

/** The fog on a hex under mist: soft white clouds and a question mark. Centred on the hex at (cx, cy), at the board's scale. */
export function MistArt({ cx, cy, scale = S }: { cx: number; cy: number; scale?: number }) {
  const u = scale;
  // [x, y, radius, opacity] in hex radii from the centre
  const puffs: [number, number, number, number][] = [
    [-0.42, 0.14, 0.34, 0.5],
    [0.08, -0.2, 0.4, 0.55],
    [0.44, 0.1, 0.32, 0.5],
    [-0.08, 0.34, 0.36, 0.5],
    [-0.4, -0.3, 0.26, 0.4],
    [0.42, -0.36, 0.24, 0.4],
    [0.0, 0.0, 0.3, 0.35],
  ];
  return (
    <g pointerEvents="none">
      {puffs.map(([dx, dy, r, o], k) => (
        <circle key={k} cx={cx + dx * u} cy={cy + dy * u} r={r * u} fill="#fff" opacity={o} />
      ))}
      <text x={cx} y={cy} dy="0.36em" textAnchor="middle" fontSize={0.6 * u} fontWeight="800" fill="#62758a" opacity=".85">
        ?
      </text>
    </g>
  );
}

/**
 * The volcano drawn on a hex: a cone with a glowing crater and lava runs, then the numbers 1 to 6 on the
 * corners the lava can flow down to (the server numbers a volcano's corner `i` as `i + 1`). Centred on the hex at (cx, cy),
 * at the board's scale (`S` per hex radius). `lift` adds a flat, translucent
 * shadow copy of the cone underneath it.
 */
export function VolcanoArt({ cx, cy, cone = true, numbers = true, lift = true, scale = S }: { cx: number; cy: number; cone?: boolean; numbers?: boolean; lift?: boolean; scale?: number }) {
  const u = scale;
  const top = cy - 0.43 * u;
  const base = cy + 0.02 * u;
  const r = (v: number) => v.toFixed(1);
  const coneD = `M${r(cx - 0.56 * u)},${r(base)} L${r(cx - 0.17 * u)},${r(top)} L${r(cx + 0.17 * u)},${r(top)} L${r(cx + 0.56 * u)},${r(base)} Z`;
  return (
    <g>
      {cone && (
        <>
      {lift && <path d={coneD} transform={`translate(0 ${SHADOW_DY})`} fill="#000" fillOpacity={SHADOW_OPACITY} />}
      <path d={coneD} fill="#7a665f" stroke="#2f2421" strokeWidth="1.6" strokeLinejoin="round" />
      <path d={`M${r(cx + 0.17 * u)},${r(top)} L${r(cx + 0.56 * u)},${r(base)} L${r(cx + 0.1 * u)},${r(base)} Z`} fill="#5a4943" opacity=".7" />
      <ellipse cx={cx} cy={top} rx={0.17 * u} ry={0.06 * u} fill="#ffb02e" stroke="#2f2421" strokeWidth="1.4" />
      <ellipse cx={cx} cy={top - 0.004 * u} rx={0.1 * u} ry={0.03 * u} fill="#fff2a8" />
      <path d={`M${r(cx - 0.05 * u)},${r(top + 0.04 * u)} Q${r(cx - 0.1 * u)},${r(cy - 0.3 * u)} ${r(cx - 0.03 * u)},${r(cy - 0.22 * u)} Q${r(cx - 0.1 * u)},${r(cy - 0.1 * u)} ${r(cx - 0.17 * u)},${r(base)}`} fill="none" stroke="#ff6a1a" strokeWidth="3.2" strokeLinecap="round" />
      <path d={`M${r(cx + 0.06 * u)},${r(top + 0.04 * u)} Q${r(cx + 0.12 * u)},${r(cy - 0.27 * u)} ${r(cx + 0.08 * u)},${r(cy - 0.18 * u)} Q${r(cx + 0.14 * u)},${r(cy - 0.08 * u)} ${r(cx + 0.26 * u)},${r(base)}`} fill="none" stroke="#ff9d2e" strokeWidth="2.4" strokeLinecap="round" />
        </>
      )}
      {numbers &&
        [0, 1, 2, 3, 4, 5].map((i) => {
          const { x: px, y: py } = hexCorner(cx, cy, i, u * 0.64);
          return (
            <g key={i} className="volcano-corner">
              <circle cx={px} cy={py} r={0.125 * u} fill="#2f2421" stroke="#ff9d2e" strokeWidth="1.5" />
              <text x={px} y={py} dy="0.36em" textAnchor="middle" fontSize={0.18 * u} fontWeight="800" fill="#ffe9c2">
                {i + 1}
              </text>
            </g>
          );
        })}
    </g>
  );
}

/** One gold bar, centred on (0, 0) and 28 wide: a pale top face over an orange front, with a bright edge between. */
function GoldBar({ x, y, rot = 0, k = 1, shadow = false }: { x: number; y: number; rot?: number; k?: number; shadow?: boolean }) {
  if (shadow) {
    // just the outline of the two faces, in black: the bar's shadow
    return (
      <g transform={`translate(${x} ${y}) rotate(${rot}) scale(${k})`}>
        <path d="M-14,1 L14,1 L15.5,9 L-15.5,9 Z M-9.5,-8 L9.5,-8 L14,1 L-14,1 Z" fill="#000" />
      </g>
    );
  }
  return (
    <g transform={`translate(${x} ${y}) rotate(${rot}) scale(${k})`} strokeLinejoin="round" strokeLinecap="round">
      <path d="M-14,1 L14,1 L15.5,9 L-15.5,9 Z" fill="#f09a1a" stroke="#b5681a" strokeWidth="1.5" />
      <path d="M-9.5,-8 L9.5,-8 L14,1 L-14,1 Z" fill="#ffd731" stroke="#b5681a" strokeWidth="1.5" />
      <path d="M-7,-6 L7,-6 L9,-2 L-9,-2 Z" fill="#fff3a6" stroke="none" opacity=".85" />
      <path d="M-14,1 L14,1" stroke="#ffe27a" strokeWidth="1.4" fill="none" />
      <path d="M-13.5,5 L13.5,5" stroke="#ffb52e" strokeWidth="1.3" fill="none" opacity=".8" />
    </g>
  );
}

/**
 * The gold field drawn on a hex: a small pile of gold bars above the number token, with a few orange pebbles
 * either side. Centred on the hex at (cx, cy), at the board's scale (`S` per hex radius). `lift` adds a flat,
 * translucent shadow copy of the bars underneath them.
 */
export function GoldArt({ cx, cy, lift = true, scale = S }: { cx: number; cy: number; lift?: boolean; scale?: number }) {
  return (
    <g transform={`translate(${cx.toFixed(1)} ${cy.toFixed(1)}) scale(${(scale / S).toFixed(4)})`}>
      <g fill="#eaa55a" opacity=".92">
        <ellipse cx={-36} cy={-21} rx="6.5" ry="3.6" />
        <ellipse cx={-31} cy={-16.5} rx="3.8" ry="2.4" />
        <ellipse cx={-41} cy={-17.5} rx="3" ry="2" />
        <ellipse cx={36} cy={-19} rx="6.5" ry="3.6" />
        <ellipse cx={41} cy={-14.5} rx="3.8" ry="2.4" />
        <ellipse cx={31} cy={-14} rx="3" ry="2" />
      </g>
      {lift && (
        <g transform={`translate(0 ${SHADOW_DY})`} fillOpacity={SHADOW_OPACITY}>
          <GoldBar x={-15} y={-22} rot={-7} k={0.84} shadow />
          <GoldBar x={11} y={-26} rot={-30} k={0.96} shadow />
          <GoldBar x={-3} y={-14} rot={-2} k={0.84} shadow />
        </g>
      )}
      <g>
        <GoldBar x={-15} y={-22} rot={-7} k={0.84} />
        <GoldBar x={11} y={-26} rot={-30} k={0.96} />
        <GoldBar x={-3} y={-14} rot={-2} k={0.84} />
      </g>
    </g>
  );
}

/* The diamond mine's palette: the greys of a rock face, timber, and the gem blues of the diamond card. */
const MINE_ROCK = '#aea89d';
const MINE_ROCK_DARK = '#948a80';
const MINE_ROCK_LINE = '#5c5750';
const MINE_WOOD = '#a2723a';
const MINE_WOOD_LINE = '#4a2f16';
const MINE_DARK = '#1d1b26';
/** The rock face: a faceted hill, in hex-radius units. */
const MINE_FACE = 'M-42,-4 L-40,-22 L-31,-30 L-23,-41 L-9,-47 L9,-47 L21,-41 L30,-30 L40,-22 L42,-4 Z';
/** Its shaded right side. */
const MINE_FACE_SHADE = 'M0,-47 L9,-47 L21,-41 L30,-30 L40,-22 L42,-4 L22,-4 L24,-26 L12,-40 Z';

/** The game's cut diamond (`Gem`), centred on (x, y) and scaled by `k` (1 is 34 wide). */
function MineGem({ x, y, k }: { x: number; y: number; k: number }) {
  return (
    <g transform={`translate(${x} ${y}) scale(${k}) translate(-20 -20.5)`}>
      <Gem />
    </g>
  );
}

/** A four-pointed glint. */
function MineSparkle({ x, y, r }: { x: number; y: number; r: number }) {
  const q = r * 0.18;
  return <path d={`M${x},${y - r} Q${x + q},${y - q} ${x + r},${y} Q${x + q},${y + q} ${x},${y + r} Q${x - q},${y + q} ${x - r},${y} Q${x - q},${y - q} ${x},${y - r}Z`} fill="#fff" stroke="#8edbf5" strokeWidth=".6" />;
}

/** A timber beam along an open path: a dark stroke with a lighter one inside it. */
function MineTimber({ d, w = 4.6 }: { d: string; w?: number }) {
  return (
    <>
      <path d={d} fill="none" stroke={MINE_WOOD_LINE} strokeWidth={w + 2.8} />
      <path d={d} fill="none" stroke={MINE_WOOD} strokeWidth={w} />
      <path d={d} fill="none" stroke="#c99a5c" strokeWidth={1} opacity=".7" transform="translate(-0.8 -0.8)" />
    </>
  );
}

/**
 * The diamond mine drawn on a hex: a faceted rock face above the number token, with a timber doorway (a lantern
 * glowing inside) and a big cut diamond set into the lintel like a keystone, a few more gems on the ground and
 * fir tufts on the dark green. Centred on the hex at (cx, cy), at the board's scale (`S` per hex radius). `lift`
 * adds a flat, translucent shadow copy of the rock face underneath it.
 */
export function DiamondMineArt({ cx, cy, lift = true, scale = S }: { cx: number; cy: number; lift?: boolean; scale?: number }) {
  return (
    <g transform={`translate(${cx.toFixed(1)} ${cy.toFixed(1)}) scale(${(scale / S).toFixed(4)})`} strokeLinejoin="round" strokeLinecap="round">
      <g fill="none" stroke="#17703a" strokeWidth="1.4">
        {[
          [-41, 6],
          [41, 4],
          [-39, -26],
        ].map(([x, y]) => (
          <path key={`${x},${y}`} d={`M${x - 3.5},${y + 2.5} L${x},${y - 2.5} L${x + 3.5},${y + 2.5}`} />
        ))}
      </g>
      {lift && <path d={MINE_FACE} transform={`translate(0 ${SHADOW_DY})`} fill="#000" fillOpacity={SHADOW_OPACITY} />}
      <path d={MINE_FACE} fill={MINE_ROCK} />
      <path d={MINE_FACE_SHADE} fill={MINE_ROCK_DARK} />
      <path d="M-40,-22 L-31,-30 L-23,-41 L-9,-47" fill="none" stroke="#d6d1c7" strokeWidth="2" opacity=".75" />
      <path d={MINE_FACE} fill="none" stroke={MINE_ROCK_LINE} strokeWidth="1.5" />
      <g fill="none" stroke={MINE_ROCK_LINE} strokeWidth="1" opacity=".7">
        <path d="M-31,-30 L-27,-20 L-31,-10" />
        <path d="M30,-30 L26,-18 L29,-9" />
      </g>
      {/* the doorway, with a lantern */}
      <rect x="-11.5" y="-22.5" width="23" height="18.5" fill={MINE_DARK} />
      <circle cx="-7.5" cy="-17" r="4.2" fill="#ffd731" opacity=".28" />
      <circle cx="-7.5" cy="-17" r="2" fill="#ffe27a" stroke="#b5681a" strokeWidth="1" />
      <path d="M-7.5,-22 L-7.5,-19.2" stroke="#b5681a" strokeWidth="1" />
      <MineTimber d="M-19,-24.5 L19,-24.5" w={5.4} />
      <path d="M-14,-19 L-9.5,-23 M14,-19 L9.5,-23" stroke={MINE_WOOD_LINE} strokeWidth="2.6" fill="none" />
      <path d="M-14,-19 L-9.5,-23 M14,-19 L9.5,-23" stroke={MINE_WOOD} strokeWidth="1.2" fill="none" />
      {/* the diamond set into the lintel */}
      <circle cx="0" cy="-34" r="9.5" fill="#bff3ff" opacity=".18" />
      <MineGem x={0} y={-37} k={0.5} />
      <MineSparkle x={-24} y={-16} r={4} />
      <MineSparkle x={33} y={-18} r={3} />
    </g>
  );
}

export function hexPoints(cx: number, cy: number, r: number): string {
  return [0, 1, 2, 3, 4, 5]
    .map((i) => {
      const { x, y } = hexCorner(cx, cy, i, r);
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(' ');
}

/** Width of a road across, outline included, in board units (`S` is one hex radius). */
const ROAD_W = 11;
/** Thickness of the dark outline that runs round every road piece. */
const ROAD_LINE = 1.4;

interface RoadShape {
  edge: number;
  owner: number;
  /** Corner points of the road, already cut to meet its neighbours. */
  pts: [number, number][];
  /** Start and end of the line across the road that the colour gradient follows. */
  across: [number, number, number, number];
}

/** Where the five stops of a road's colour gradient sit, from one side of the road to the other. */
const ROAD_STOP_OFFSETS = [0, 0.28, 0.55, 0.82, 1];

/** What a player's roads are painted with: the outline, and the colour at each of `ROAD_STOP_OFFSETS`. The same for all of one player's roads. */
interface RoadPaint {
  outline: string;
  stops: string[];
}

function roadPaint(col: string): RoadPaint {
  const dark = isVeryDark(col);
  return {
    outline: dark ? pieceEdge(col) : shade(col, -0.8),
    stops: [shade(col, 0.45), shade(col, 0.12), shade(col, dark ? 0.1 : -0.3), col, shade(col, 0.35)],
  };
}

/** A road as it is drawn: its shape, and its outline as an SVG `points` value. */
interface RoadPiece extends RoadShape {
  points: string;
}

/** A list of numbers that is always the same list: what a click-target list is when there are no targets, so a memoized `Board` sees no change. */
export const EMPTY_IDS: number[] = [];

/**
 * The outline of every road on the board. A road runs the whole way from vertex to vertex, and where
 * several of one player's roads meet their ends are cut along the line between them (a mitre), so
 * a chain reads as one continuous road with just a thin seam at each joint, as in the board game.
 */
function roadShapes(board: BoardData, roads: GameView['roads']): RoadShape[] {
  const h = (ROAD_W - ROAD_LINE) / 2; // the outline is stroked on the edge of the polygon
  const TAU = Math.PI * 2;
  // per (vertex, owner): the direction in which each of that owner's roads leaves the vertex
  const ends = new Map<string, { edge: number; vertex: number; ang: number }[]>();
  const add = (vertex: number, owner: number, edge: number, ang: number) => {
    const k = `${vertex}|${owner}`;
    const list = ends.get(k) ?? [];
    list.push({ edge, vertex, ang: ((ang % TAU) + TAU) % TAU });
    ends.set(k, list);
  };
  board.edges.forEach((e, i) => {
    const owner = roads[i];
    if (owner === null || owner === undefined) return;
    const a = board.vertices[e.a];
    const b = board.vertices[e.b];
    const ang = Math.atan2(b.y - a.y, b.x - a.x);
    add(e.a, owner, i, ang);
    add(e.b, owner, i, ang + Math.PI);
  });

  // the two corners of each road end: on its "turning-up" side (asc) and its other side (desc)
  const corner = new Map<string, { asc: [number, number]; desc: [number, number] }>();
  for (const list of ends.values()) {
    list.sort((p, q) => p.ang - q.ang);
    const n = list.length;
    list.forEach((it, j) => {
      const v = board.vertices[it.vertex];
      const vx = v.x * S;
      const vy = v.y * S;
      // a corner sits on the bisector of the gap to the neighbouring road, h / sin(half the gap) from the vertex
      const at = (gap: number, dir: number): [number, number] => {
        const d = h / Math.max(0.5, Math.abs(Math.sin(gap / 2)));
        return [vx + Math.cos(dir) * d, vy + Math.sin(dir) * d];
      };
      let asc: [number, number];
      let desc: [number, number];
      if (n === 1) {
        asc = [vx - Math.sin(it.ang) * h, vy + Math.cos(it.ang) * h];
        desc = [vx + Math.sin(it.ang) * h, vy - Math.cos(it.ang) * h];
      } else {
        const next = list[(j + 1) % n];
        const prev = list[(j + n - 1) % n];
        const gUp = (next.ang - it.ang + TAU) % TAU;
        const gDown = (it.ang - prev.ang + TAU) % TAU;
        asc = at(gUp, it.ang + gUp / 2);
        desc = at(gDown, it.ang - gDown / 2);
      }
      corner.set(`${it.edge}|${it.vertex}`, { asc, desc });
    });
  }

  const out: RoadShape[] = [];
  board.edges.forEach((e, i) => {
    const owner = roads[i];
    if (owner === null || owner === undefined) return;
    const A = corner.get(`${i}|${e.a}`);
    const B = corner.get(`${i}|${e.b}`);
    if (!A || !B) return;
    // seen from end A the asc side is the same physical side of the road as B's desc side
    const mid = (p: [number, number], q: [number, number]): [number, number] => [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2];
    const lo = mid(A.desc, B.asc);
    const hi = mid(A.asc, B.desc);
    out.push({ edge: i, owner, pts: [A.asc, B.desc, B.asc, A.desc], across: [lo[0], lo[1], hi[0], hi[1]] });
  });
  return out;
}

interface Props {
  /** The board as dealt (hexes still under mist say so; `revealed` says what they turned out to be). */
  board: BoardData;
  revealed: GameView['revealed'];
  /** Who owns the road on each edge, `null` for none. */
  roads: GameView['roads'];
  buildings: GameView['buildings'];
  /** Corners whose city has a wall. */
  walls: GameView['walls'];
  damaged: GameView['damaged'];
  lava: GameView['lava'];
  /** The hex the robber stands on. */
  robber: number;
  /** Each player's colour, by seat. Keep it the same array while no colour changes, or the memoized board is redrawn for nothing. */
  playerColors: string[];
  vertexTargets: number[];
  edgeTargets: number[];
  hexTargets: number[];
  showPips?: boolean;
  onVertex: (v: number) => void;
  onEdge: (e: number) => void;
  onHex: (h: number) => void;
  /** Filled in with `zoomIn`, `zoomOut` and `reset` for the + and − buttons, which live outside the board. */
  zoomApi?: MutableRefObject<MapZoomApi | null>;
  /** Told when the zoom reaches its smallest or largest, or leaves them, so those buttons can grey out. */
  onZoomEdge?: (edge: ZoomEdge) => void;
}

/** One harbour: the two vertices its piers reach and the ship's position. */
function harbour(board: GameView['board'], p: GameView['board']['ports'][number]) {
  // a harbour is on the coast, so its side belongs to exactly one hex (`expandBoard` checks it is a hex's side)
  const [{ hex, side }] = hexSides(board.topology, p.a, p.b);
  const { sx, sy } = portLayout(board.hexes[hex].q, board.hexes[hex].r, side);
  return { a: board.vertices[p.a], b: board.vertices[p.b], sx, sy };
}

type BoardData = GameView['board'];

/**
 * Whether two boards are the same board. The server re-sends the whole board in every message and
 * `JSON.parse` makes a fresh object each time, so identity can't be used. Hexes (position, terrain,
 * token) and harbours are all there is to a board: vertices and edges are derived from the hex
 * positions, so comparing these is enough.
 */
function sameBoard(a: BoardData, b: BoardData): boolean {
  if (a === b) return true;
  if (a.map !== b.map || a.style.sea_grid !== b.style.sea_grid || a.hexes.length !== b.hexes.length || a.ports.length !== b.ports.length) return false;
  for (let i = 0; i < a.hexes.length; i++) {
    const x = a.hexes[i];
    const y = b.hexes[i];
    if (x.q !== y.q || x.r !== y.r || x.terrain !== y.terrain || x.number !== y.number) return false;
  }
  for (let i = 0; i < a.ports.length; i++) {
    const x = a.ports[i];
    const y = b.ports[i];
    if (x.a !== y.a || x.b !== y.b || x.resource !== y.resource) return false;
  }
  return true;
}

/** Keeps handing back the first copy of a board for as long as later messages carry an identical one. */
function useStableBoard(next: BoardData): BoardData {
  const ref = useRef(next);
  if (ref.current !== next && !sameBoard(ref.current, next)) ref.current = next;
  return ref.current;
}

/** How the coast wobbles: the noise's wavelength is 1 / `WAVE_FREQ` board units, a point moves by at most `WAVE_AMP`, and a hex side is cut in `WAVE_STEPS` pieces so the wobble is followed. */
const WAVE_FREQ = 0.035;
const WAVE_AMP = 4.5;
const WAVE_STEPS = 8;

/** A pseudo-random number in [0, 1) for a lattice point; the same point always gives the same number. */
function lattice(ix: number, iy: number, seed: number): number {
  let h = Math.imul(ix, 374761393) + Math.imul(iy, 668265263) + Math.imul(seed, 1442695041);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}

/** Smooth 2D value noise in [0, 1]. */
function valueNoise(x: number, y: number, seed: number): number {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  const fx = x - ix;
  const fy = y - iy;
  const u = fx * fx * (3 - 2 * fx);
  const v = fy * fy * (3 - 2 * fy);
  const a = lattice(ix, iy, seed);
  const b = lattice(ix + 1, iy, seed);
  const c = lattice(ix, iy + 1, seed);
  const d = lattice(ix + 1, iy + 1, seed);
  return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
}

/** Two octaves of noise, as the old `feTurbulence` filter had, in [-1, 1]. */
const fractal = (x: number, y: number, seed: number): number =>
  ((valueNoise(x * WAVE_FREQ, y * WAVE_FREQ, seed) + 0.5 * valueNoise(x * WAVE_FREQ * 2, y * WAVE_FREQ * 2, seed + 101)) / 1.5 - 0.5) * 2;

/**
 * The wavy coast, worked out once: every hex side that has a hex on one side only (a side between two hexes is inland, and
 * is hidden under the beach), cut into short pieces whose points are each moved by smooth noise that depends only on where
 * the point is. So two sides meeting at a corner move that corner together and the line stays whole. The two shallow-water
 * layers are strokes along this one path, with no filter to run when the board is drawn.
 */
function wavyCoast({ hexes, topology }: BoardData): string {
  const at = (x: number, y: number) => `${(x + fractal(x, y, 7) * WAVE_AMP).toFixed(1)},${(y + fractal(x, y, 23) * WAVE_AMP).toFixed(1)}`;
  let d = '';
  hexes.forEach((hx, hex) => {
    const ring = topology.corners[hex];
    for (let i = 0; i < 6; i++) {
      if (hexSides(topology, ring[i], ring[(i + 1) % 6]).length > 1) continue;
      const a = hexCorner(hx.x * S, hx.y * S, i);
      const b = hexCorner(hx.x * S, hx.y * S, (i + 1) % 6);
      for (let j = 0; j <= WAVE_STEPS; j++) {
        const t = j / WAVE_STEPS;
        d += `${j === 0 ? 'M' : 'L'}${at(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)}`;
      }
    }
  });
  return d;
}

/** Everything derived from the board alone, so it is worked out once per game rather than per message. */
function computeGeometry(board: BoardData) {
  const ports = board.ports.map((p) => ({ p, ...harbour(board, p) }));

  // The box is fitted to what is there, for every map. (A map centred on x = 0, like Standard, gets a
  // box that is symmetrical about it; one that isn't, like Earth, gets one that hugs its content.)
  const xs = [...board.vertices.map((v) => v.x * S), ...ports.map((p) => p.sx)];
  const ys = [...board.vertices.map((v) => v.y * S), ...ports.map((p) => p.sy)];
  const x0 = Math.min(...xs) - 34;
  const y0 = Math.min(...ys, ...ports.map((p) => p.sy - 56)) - 41;
  const h = Math.max(...ys, ...ports.map((p) => p.sy + 12)) + 47 - y0;
  const box = { x0, y0, w: Math.max(...xs) + 34 - x0, h };

  const land = board.hexes.map((hx) => hexPoints(hx.x * S, hx.y * S, S * 1.0));
  // Every hex outline as one path (one closed sub-path per hex). The four shoreline layers are each a single solid
  // colour, so one <path> per layer looks exactly like one <polygon> per hex per layer, with far fewer elements.
  const shore = land.map((pts) => `M${pts.split(' ').join('L')}Z`).join('');
  // The wavy coast the two shallow-water layers follow, and the shadow under every tile's border: one path each.
  const wave = wavyCoast(board);
  const tileShadow = board.hexes.map((hx) => `M${hexPoints(hx.x * S, hx.y * S + SHADOW_DY, S * 0.935).split(' ').join('L')}Z`).join('');

  // A faint hex grid across the open sea, if the map's file asks for one (`style.sea_grid`).
  const sea: string[] = [];
  if (board.style.sea_grid) {
    const w = hexCenter(1, 0).x; // the width of a hex
    const r0 = Math.floor(box.y0 / (1.5 * S)) - 1;
    const r1 = Math.ceil((box.y0 + box.h) / (1.5 * S)) + 1;
    for (let r = r0; r <= r1; r++) {
      const q0 = Math.floor(box.x0 / w - r / 2) - 1;
      const q1 = Math.ceil((box.x0 + box.w) / w - r / 2) + 1;
      for (let q = q0; q <= q1; q++) {
        const c = hexCenter(q, r);
        sea.push(hexPoints(c.x, c.y, S));
      }
    }
  }
  return { ports, box, shore, wave, tileShadow, sea };
}
type Geometry = ReturnType<typeof computeGeometry>;

/** Radius of a vertex click target in board units; it is enlarged when the board is drawn so small that this would be under `MIN_TARGET_PX` on screen. */
const TARGET_R = 19;
const MIN_TARGET_PX = 12;
/** Vertices are one hex radius (`S`) apart, so a target may not grow so far that it covers its neighbour's. */
const MAX_TARGET_GROW = 1.5;

/**
 * How big a hex really is on screen: CSS pixels per board unit, i.e. how far the board's box is scaled down to
 * fit the space it is given. Follows the size of the board's host `<div>`, so it also changes with the window.
 * Until the first measurement (and where there is no `ResizeObserver`) it says 1. This is the scale of the whole
 * board; zooming in is on top of it. `size` is the host's size in pixels (null until measured).
 */
function useScreenScale(box: { w: number; h: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => {
      const r = el.getBoundingClientRect();
      const w = Math.round(r.width);
      const h = Math.round(r.height);
      setSize((prev) => (prev && prev.w === w && prev.h === h ? prev : { w, h }));
    };
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  // `preserveAspectRatio="meet"`: the tighter of the two fits decides the scale
  const scale = size && size.w > 0 && size.h > 0 ? Math.min(size.w / box.w, size.h / box.h) : 1;
  return { ref, scale, size };
}

/** By how much to enlarge the click targets so they stay easy to hit when the board is drawn small (1 = not at all). */
const targetGrow = (scale: number): number => Math.min(MAX_TARGET_GROW, Math.max(1, MIN_TARGET_PX / (TARGET_R * scale)));

/*
 * The static map is the part of the board that never changes during a game: sea, shoreline, harbours, tiles and number
 * tokens (about 90% of the board's elements). It is drawn in an `<svg>` of its own (see `Board`) that the browser keeps
 * as a GPU layer, so what it references (gradients, filters) is defined here; the pieces drawn over it have their own
 * `<defs>`. Each part is memoized by itself: turning over a hex under mist redraws that one tile and nothing else.
 */

/** The gradients and symbols the static map refers to by id. */
const StaticDefs = memo(function StaticDefs({ specs }: { specs: readonly TerrainSpec[] }) {
  return (
    <defs>
      {specs.map((t) => (
        <radialGradient key={t.key} id={`g-${t.key}`} cx="50%" cy="46%" r="62%">
          <stop offset="0" stopColor={t.palette.center} />
          <stop offset="1" stopColor={t.palette.edge} />
        </radialGradient>
      ))}
      <radialGradient id="g-mist" cx="50%" cy="46%" r="62%">
        <stop offset="0" stopColor={MIST_STYLE.center} />
        <stop offset="1" stopColor={MIST_STYLE.edge} />
      </radialGradient>
      <DesertDefs uid="bd" scale={S} />
      <AmalgamDefs uid="bd" />
      {/* black copies of the resource symbols: drawn translucent and a little lower, they are the symbols' shadows */}
      {[0, 1, 2, 3, 4].map((r) => (
        <g key={r} id={`gs-${r}`}>
          <Glyph res={r} fill="#000" fill2="#000" silhouette />
        </g>
      ))}
      <linearGradient id="sail" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#ffffff" />
        <stop offset="0.7" stopColor="#f4f4f2" />
        <stop offset="1" stopColor="#d2d7da" />
      </linearGradient>
      <linearGradient id="hull" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#f0b040" />
        <stop offset="1" stopColor="#d88a1c" />
      </linearGradient>
    </defs>
  );
});

/** The sea grid, if the map has one, and the shoreline: what lies under the harbours and tiles. */
const Coast = memo(function Coast({ geo }: { geo: Geometry }) {
  const { shore, wave, sea } = geo;
  return (
    <>
      {sea.length > 0 && (
        <g fill="none" stroke="#3f86c4" strokeOpacity={0.55} strokeWidth={1.4}>
          {sea.map((pts, i) => (
            <polygon key={i} points={pts} />
          ))}
        </g>
      )}

      {/* shoreline: shallow water, foam, pale beach, sand */}
      <path className="wave-deep" d={wave} fill="none" stroke="#3a93c8" strokeWidth={47} strokeLinecap="round" strokeLinejoin="round" />
      <path className="wave-shallow" d={wave} fill="none" stroke="#86d4f8" strokeWidth={38} strokeLinecap="round" strokeLinejoin="round" />
      <path d={shore} fill="#f4ebc6" stroke="#f4ebc6" strokeWidth={27} strokeLinejoin="round" />
      <path d={shore} fill="#e3b86a" stroke="#e3b86a" strokeWidth={15} strokeLinejoin="round" />
    </>
  );
});

const Harbours = memo(function Harbours({ ports }: { ports: Geometry['ports'] }) {
  return (
    <>
      {/* harbours */}
      {ports.map(({ p, a, b, sx, sy }, i) => (
        <g key={i} className="port">
          {[a, b].map((v, k) => {
            const vx = v.x * S;
            const vy = v.y * S;
            const dx = vx - sx;
            const dy = vy - sy;
            const len = Math.hypot(dx, dy) || 1;
            const ux = dx / len;
            const uy = dy / len;
            // planks run from under the hull to just short of the vertex
            const x1 = sx + ux * 24;
            const y1 = sy + uy * 24;
            const x2 = vx - ux * 3;
            const y2 = vy - uy * 3;
            return (
              <g key={k}>
                <line x1={x1} y1={y1} x2={x2} y2={y2} stroke="#b36a14" strokeWidth={15} />
                <line x1={x1} y1={y1} x2={x2} y2={y2} stroke="#eba233" strokeWidth={12.5} />
                <line x1={x1} y1={y1} x2={x2} y2={y2} stroke="#c47a18" strokeWidth={12.5} strokeDasharray="1.2 5" />
              </g>
            );
          })}
          <g transform={`translate(${sx} ${sy - 21}) scale(0.92)`}>
            <ellipse cx="2" cy="30" rx="21" ry="4.5" fill="#7ed0f6" />
            <path d="M-20 14 L22 11 Q23 25 5 29 Q-14 29 -20 14Z" fill="url(#hull)" stroke="#a8620f" strokeWidth="1.4" strokeLinejoin="round" />
            <path d="M-17 15 Q0 22 19 13" fill="none" stroke="#fff3c9" strokeWidth="1.4" opacity=".6" />
            <rect x="-2.5" y="-35" width="5" height="12" rx="1.5" fill="#d98a1c" />
            <path d="M2 -33 L12 -33 L10 -31 L24 -31 L24 -28 L2 -28Z" fill="#fff" stroke="#d3d8db" strokeWidth="0.8" />
            <path d="M-20 -18 C-26 -4 -24 12 -10 18 C4 23 17 20 21 12 L21 -18 Z" fill="url(#sail)" stroke="#c3c9cc" strokeWidth="1.2" />
            <path d="M-21 -23 H22 V-18 q-3.6 4.6 -7.2 0 q-3.6 4.6 -7.2 0 q-3.6 4.6 -7.2 0 q-3.6 4.6 -7.2 0 q-3.6 4.6 -7.2 0Z" fill="#eba233" stroke="#b46c12" strokeWidth="1" />
            <PortLabel res={p.resource} />
          </g>
        </g>
      ))}
    </>
  );
});

/**
 * One land tile with its number token. It is given plain values rather than the hex object, so it is redrawn only when
 * what it shows changes. `x`, `y` is the hex's centre in hex radii; `spec` is null for a hex under mist.
 */
const HexTile = memo(function HexTile({ x, y, terrain, number, spec, showPips }: { x: number; y: number; terrain: HexTerrain; number: number | null; spec: TerrainSpec | null; showPips: boolean }) {
  const cx = x * S;
  const cy = y * S;
  const under = terrain === 'mist';
  const st = spec ? spec.palette : MIST_STYLE;
  const res = spec ? spec.resource : null;
  const art = spec?.glyph ?? null;
  const hot = number === 6 || number === 8;
  const pips = number ? diceWays(number) : 0;
  // The amalgam's token goes in the middle: lower down it would cover the bottom corner's field.
  const ty = terrain === 'amalgam_of_abundance' ? cy : cy + 0.31 * S;
  return (
    <g>
      <polygon points={hexPoints(cx, cy, S * 0.935)} fill={st.border} />
      <polygon points={hexPoints(cx, cy, S * 0.885)} fill={`url(#g-${terrain})`} />
      {terrain === 'desert' && <DesertArt cx={cx} cy={cy} uid="bd" scale={S} />}
      {terrain === 'ranch' && <RanchArt cx={cx} cy={cy} />}
      {terrain === 'amalgam_of_abundance' && <AmalgamArt cx={cx} cy={cy} uid="bd" />}
      {terrain !== 'amalgam_of_abundance' && <polygon points={hexPoints(cx, cy, S * 0.845)} fill="none" stroke={st.hi} strokeWidth={1.6} opacity={0.75} />}

      {/* decorations */}
      {(terrain === 'pasture' || terrain === 'fields' || terrain === 'forest') &&
        [-1, 1].map((d) => (
          <path
            key={d}
            d={`M${cx + d * 0.5 * S - 6},${cy - 0.2 * S} l3,-6 l3,6 M${cx + d * 0.5 * S - 1},${cy - 0.2 * S} l3,-7 l3,7`}
            fill="none"
            stroke={shade(st.edge, 0.2)}
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
            opacity="0.85"
          />
        ))}
      {(terrain === 'hills' || terrain === 'mountains') && (
        <g fill={shade(st.edge, terrain === 'hills' ? -0.18 : -0.12)} opacity=".75">
          <ellipse cx={cx - 0.55 * S} cy={cy - 0.28 * S} rx="7" ry="3.2" />
          <ellipse cx={cx + 0.5 * S} cy={cy - 0.3 * S} rx="6" ry="3" />
          <ellipse cx={cx + 0.58 * S} cy={cy - 0.22 * S} rx="4" ry="2.4" />
        </g>
      )}

      {/* terrain symbol */}
      {res !== null && art && (
        <>
          <use href={`#gs-${res}`} transform={`translate(${cx} ${cy - 0.5 * S + SHADOW_DY}) scale(${[1.0, 1.0, 1.12, 1.08, 1.15][res]}) translate(-20 -18)`} fillOpacity={SHADOW_OPACITY} strokeOpacity={SHADOW_OPACITY} />
          <g transform={`translate(${cx} ${cy - 0.5 * S}) scale(${[1.0, 1.0, 1.12, 1.08, 1.15][res]}) translate(-20 -18)`}>
            <Glyph res={res} fill={art.fill} fill2={art.fill2} stroke={art.stroke} />
          </g>
        </>
      )}
      {terrain === 'volcano' && <VolcanoArt cx={cx} cy={cy} numbers={false} />}
      {terrain === 'gold' && <GoldArt cx={cx} cy={cy} />}
      {terrain === 'diamond_mine' && <DiamondMineArt cx={cx} cy={cy} />}
      {under && <MistArt cx={cx} cy={cy} />}

      {/* number token */}
      {number !== null && (
        <g>
          <rect x={cx - 21} y={ty - 20 + SHADOW_DY} width="42" height="40" rx="6.5" fill="#000" fillOpacity={SHADOW_OPACITY} />
          <rect x={cx - 21} y={ty - 20} width="42" height="40" rx="6.5" fill="#eae9e5" />
          <text
            x={cx}
            y={ty - (showPips ? 4 : 0)}
            dy="0.36em"
            textAnchor="middle"
            fontSize="29"
            fontWeight="800"
            fill={hot ? '#cc0000' : '#114613'}
            style={{ letterSpacing: '-0.02em' }}
          >
            {number}
          </text>
          {showPips &&
            Array.from({ length: pips }).map((_, k) => (
              <circle key={k} cx={cx + (k - (pips - 1) / 2) * 5.4} cy={ty + 13.5} r={1.55} fill={hot ? '#cc0000' : '#114613'} />
            ))}
        </g>
      )}

      {/* the volcano's corner numbers go on top of its number token */}
      {terrain === 'volcano' && <VolcanoArt cx={cx} cy={cy} cone={false} />}
    </g>
  );
});

/** The static map. */
const BoardStatic = memo(function BoardStatic({ board, geo, showPips }: { board: BoardData; geo: Geometry; showPips: boolean }) {
  return (
    <>
      <StaticDefs specs={terrainSpecs()} />
      <Coast geo={geo} />
      <Harbours ports={geo.ports} />

      {/* the shadow under every tile, as one flat translucent path (so it never doubles up where tiles touch) */}
      <path d={geo.tileShadow} fill="#000" fillOpacity={SHADOW_OPACITY} />

      {/* land tiles */}
      {board.hexes.map((h, i) => (
        <HexTile key={i} x={h.x} y={h.y} terrain={h.terrain} number={h.number} spec={h.terrain === 'mist' ? null : terrainSpec(h.terrain)} showPips={showPips} />
      ))}
    </>
  );
});

/** What the pieces drawn over the map reference: the robber's shading, and the desert's shade under the robber. */
const OverlayDefs = memo(function OverlayDefs() {
  return (
    <defs>
      <radialGradient id="rob" cx="38%" cy="32%" r="75%">
        <stop offset="0" stopColor="#ececec" />
        <stop offset="1" stopColor="#a9a9a9" />
      </radialGradient>
      <DesertDefs uid="bo" scale={S} />
    </defs>
  );
});

/** The cross planks that mark a road as a bridge: short lines across it, evenly spaced from end to end. */
function BridgePlanks({ a, b, stroke }: { a: Vertex; b: Vertex; stroke: string }) {
  const [ax, ay, bx, by] = [a.x * S, a.y * S, b.x * S, b.y * S];
  const len = Math.hypot(bx - ax, by - ay) || 1;
  const [nx, ny] = [-(by - ay) / len, (bx - ax) / len];
  const half = ROAD_W / 2 - ROAD_LINE;
  return (
    <g stroke={stroke} strokeWidth={1.3} strokeLinecap="round" opacity={0.75}>
      {[0.2, 0.35, 0.5, 0.65, 0.8].map((t) => {
        const [px, py] = [ax + (bx - ax) * t, ay + (by - ay) * t];
        return <line key={t} x1={px - nx * half} y1={py - ny * half} x2={px + nx * half} y2={py + ny * half} />;
      })}
    </g>
  );
}

/**
 * One road: its colour gradient, its outline and, on a bridge, the planks. It is redrawn only when its own shape or paint
 * changes: a road built elsewhere leaves it alone. `x1`..`y2` is the line across the road that the gradient follows, and
 * `a`, `b` are the corners it joins.
 */
const Road = memo(function Road({ edge, points, x1, y1, x2, y2, paint, bridge, a, b }: { edge: number; points: string; x1: number; y1: number; x2: number; y2: number; paint: RoadPaint; bridge: boolean; a: Vertex; b: Vertex }) {
  const { outline, stops } = paint;
  return (
    <g>
      <linearGradient id={`road-${edge}`} gradientUnits="userSpaceOnUse" x1={x1} y1={y1} x2={x2} y2={y2}>
        {stops.map((c, k) => (
          <stop key={k} offset={ROAD_STOP_OFFSETS[k]} stopColor={c} />
        ))}
      </linearGradient>
      <polygon points={points} fill={`url(#road-${edge})`} stroke={outline} strokeWidth={ROAD_LINE} strokeLinejoin="miter" strokeMiterlimit={4} />
      {bridge && <BridgePlanks a={a} b={b} stroke={outline} />}
    </g>
  );
});

/**
 * The board: a memoized static map plus the pieces that change with the game (roads, buildings,
 * robber, click targets), which are cheap to redraw on every message.
 *
 * They are two `<svg>`s stacked in one host `<div>`, with the same `viewBox`. The map is in its own `<div>` that the
 * browser keeps as a GPU layer (`.board-static`, `will-change: transform`), so panning and zooming only move that picture
 * and never re-draw its thousands of elements. (The same hint on a `<g>` inside one `<svg>` does nothing: the browser
 * draws the whole `<svg>` as one.) The overlay is small, so it is simply moved as a `<g>`. See mapZoom.ts.
 */
function Board({ board: dealt, revealed, roads, buildings, walls, damaged, lava, robber, playerColors, vertexTargets, edgeTargets, hexTargets, showPips = true, onVertex, onEdge, onHex, zoomApi, onZoomEdge }: Props) {
  const board = useStableBoard(dealt);
  const geo = useMemo(() => computeGeometry(board), [board]);
  // What the hexes turned over so far are (the board itself always says "mist"); the same object as `board` until one is.
  const seen = useMemo(() => seenBoard(board, revealed), [board, revealed]);
  const { box } = geo;
  const { ref, scale, size } = useScreenScale(box);
  // Zoom and pan move the two layers inside the host; nothing outside the board is touched (see mapZoom.ts).
  // A board with many hexes is drawn small, so its click targets get more room, by what's actually on screen (zoomed in, hexes are bigger).
  const growAt = (zoom: number) => targetGrow(scale * zoom);
  const { layer, staticLayer, zoomed, grow, handlers } = useMapZoom({ host: ref, box, size, resetKey: board, api: zoomApi, onEdge: onZoomEdge, growAt });
  const viewBox = `${box.x0} ${box.y0} ${box.w} ${box.h}`;
  // The gradient colours of a road depend on the player's colour alone, so they are worked out once per player. Kept apart
  // from the outlines below so that a road's paint stays the same object, and the road is not redrawn, when another is built.
  const paints = useMemo(() => playerColors.map(roadPaint), [playerColors]);
  // The road outlines depend only on the board and the roads (patch.ts keeps an untouched `view.roads` identical).
  const roadPieces = useMemo<RoadPiece[]>(
    () => roadShapes(board, roads).map((r) => ({ ...r, points: r.pts.map((p) => `${p[0].toFixed(1)},${p[1].toFixed(1)}`).join(' ') })),
    [board, roads],
  );
  // Which corners have a walled city, to look up for each building.
  const wallSet = useMemo(() => new Set<number>(walls), [walls]);

  return (
    <div ref={ref} className={'board' + (zoomed ? ' zoomed' : '')} role="img" aria-label="Settoria board" {...handlers}>
      <div ref={staticLayer} className="board-static">
        <svg className="board-svg" viewBox={viewBox} preserveAspectRatio="xMidYMid meet" aria-hidden="true" focusable="false">
          <BoardStatic board={seen} geo={geo} showPips={showPips} />
        </svg>
      </div>
      <svg className="board-svg board-overlay" viewBox={viewBox} preserveAspectRatio="xMidYMid meet" aria-hidden="true" focusable="false">
        <OverlayDefs />
        <g ref={layer} className="board-layer">
          {/* roads */}
          {roadPieces.map((r) => {
            const e = board.edges[r.edge];
            const [x1, y1, x2, y2] = r.across;
            return <Road key={r.edge} edge={r.edge} points={r.points} x1={x1} y1={y1} x2={x2} y2={y2} paint={paints[r.owner]} bridge={!!e.bridge} a={board.vertices[e.a]} b={board.vertices[e.b]} />;
          })}

          {/* buildings */}
          {board.vertices.map((v, i) => {
            const b = buildings[i];
            if (!b) return null;
            return (
              <g key={i} transform={`translate(${v.x * S} ${v.y * S - 6}) scale(${b.city ? 1.12 : 1.22})`}>
                <PieceShadow city={b.city} />
                <PieceShape color={playerColors[b.owner]} city={b.city} />
                {wallSet.has(i) && (
                  <g className="city-wall">
                    <CityWall />
                    <title>City wall: the robber has no effect on this city</title>
                  </g>
                )}
              </g>
            );
          })}

          {/* settlements on loan after lava hit a city: a crack in the base */}
          {damaged.map((i) => {
            const v = board.vertices[i];
            return (
              <g key={`dm${i}`} className="damaged" transform={`translate(${v.x * S} ${v.y * S + 9})`}>
                <path d="M-9 0 L-3 -3 L0 2 L4 -2 L9 1" fill="none" stroke="#ff5a1f" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" />
                <title>Damaged by lava: repair this settlement (upgrade it to a city) before building another city</title>
              </g>
            );
          })}

          {/* where the last lava flow ran */}
          {lava &&
            (() => {
              const hex = board.hexes[lava.hex];
              const v = board.vertices[lava.vertex];
              if (!hex || !v) return null;
              const [hx, hy] = [hex.x * S, hex.y * S];
              return (
                <g className="lava" pointerEvents="none">
                  <line x1={hx} y1={hy - 0.43 * S} x2={v.x * S} y2={v.y * S} stroke="#ff5a1f" strokeWidth="7" strokeLinecap="round" opacity=".75" />
                  <line x1={hx} y1={hy - 0.43 * S} x2={v.x * S} y2={v.y * S} stroke="#ffd25e" strokeWidth="2.6" strokeLinecap="round" />
                  <circle cx={v.x * S} cy={v.y * S} r="17" fill="#ff5a1f" opacity=".55" />
                  <circle cx={v.x * S} cy={v.y * S} r="10" fill="#ffd25e" opacity=".9" />
                  <title>{`Lava flowed down corner ${lava.die}`}</title>
                </g>
              );
            })()}

          {/* robber */}
          {(() => {
            const h = board.hexes[robber];
            const desert = seen.hexes[robber].terrain === 'desert';
            return (
              <>
              {desert && <DesertRobberShade x={h.x * S - 0.5 * S} y={h.y * S + 0.06 * S + 20} uid="bo" />}
              <g transform={`translate(${h.x * S - 0.5 * S} ${h.y * S + 0.06 * S}) scale(1.18)`} className="robber">
                <path
                  d="M-14 14 C-16 4 -9 -2 0 -2 C9 -2 16 4 14 14 C10 19 -10 19 -14 14Z M-11 -11 A11 10.5 0 1 1 11 -11 A11 10.5 0 1 1 -11 -11Z"
                  transform={`translate(0 ${SHADOW_DY})`}
                  fill="#000"
                  fillOpacity={SHADOW_OPACITY}
                />
                <ellipse cx="0" cy="17" rx="15" ry="5" fill="rgba(0,0,0,.25)" />
                <path d="M-14 14 C-16 4 -9 -2 0 -2 C9 -2 16 4 14 14 C10 19 -10 19 -14 14Z" fill="url(#rob)" stroke="#7b7b7b" strokeWidth="1.8" strokeLinejoin="round" />
                <ellipse cx="0" cy="-11" rx="11" ry="10.5" fill="url(#rob)" stroke="#7b7b7b" strokeWidth="1.8" />
                <path d="M-6 -16 Q-3 -19.5 1 -19" fill="none" stroke="#fff" strokeWidth="2.2" strokeLinecap="round" opacity=".7" />
                <path d="M-9 6 Q-10 11 -6 14" fill="none" stroke="#fff" strokeWidth="2" strokeLinecap="round" opacity=".45" />
              </g>
              </>
            );
          })()}

          {/* click targets */}
          {hexTargets.map((i) => {
            const h = board.hexes[i];
            return <polygon key={`h${i}`} points={hexPoints(h.x * S, h.y * S, S * 0.9)} className="target-hex" onClick={() => onHex(i)} />;
          })}
          {edgeTargets.map((i) => {
            const e = board.edges[i];
            const a = board.vertices[e.a];
            const b = board.vertices[e.b];
            return (
              <g key={`e${i}`} className="target-edge" onClick={() => onEdge(i)}>
                <line x1={a.x * S} y1={a.y * S} x2={b.x * S} y2={b.y * S} className="target-edge-hit" />
                <line x1={a.x * S} y1={a.y * S} x2={b.x * S} y2={b.y * S} className="target-edge-show" />
              </g>
            );
          })}
          {vertexTargets.map((i) => {
            const v = board.vertices[i];
            return (
              <g key={`v${i}`} className="target-vertex" onClick={() => onVertex(i)}>
                <circle cx={v.x * S} cy={v.y * S} r={TARGET_R * grow} className="target-vertex-hit" />
                <circle cx={v.x * S} cy={v.y * S} r={14 * grow} className="target-vertex-show" />
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}

/** Memoized: it is drawn again only when one of the slices of the game it is given, or a handler, changes (see `GameScreen`, which passes them). */
export default memo(Board);
