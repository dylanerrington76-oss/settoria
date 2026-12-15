// Bulk editing for the map editor: the brush, moving, flipping and turning a group of hexes, and the copy/paste
// clipboard. Everything here is a plain function from one `Layout` to the next, with nothing from React or the
// page in it, so scripts/map-edit-test.mjs can check it on its own. MapEditor.tsx wires it to the pointer and keys.
//
// Cells are axial (q, r), pointy-top, as everywhere else (see mapModel.ts). Directions, clockwise from the east:
// 0 east, 1 south-east, 2 south-west, 3 west, 4 north-west, 5 north-east; a harbour's `side` uses the same numbers.
import { EdHex, Layout, MAX_HEXES, S, cellKey, hexCenter, inRange, normalizePorts, pixelToHex } from './mapModel';
import { hasNumber } from './terrainSpecs';

export interface Cell {
  q: number;
  r: number;
}

// ------------------------------------------------------------------------------------------------ the brush

export const MIN_BRUSH = 1;
export const MAX_BRUSH = 6;

/** The cells a brush of `size` covers round `center`: size 1 is one cell, 2 is seven, 3 is nineteen, and so on. */
export function brushCells(center: Cell, size: number): Cell[] {
  const n = Math.max(MIN_BRUSH, Math.min(MAX_BRUSH, Math.floor(size))) - 1;
  const out: Cell[] = [];
  for (let dq = -n; dq <= n; dq++) {
    for (let dr = Math.max(-n, -dq - n); dr <= Math.min(n, -dq + n); dr++) out.push({ q: center.q + dq, r: center.r + dr });
  }
  return out;
}

/** The cells a pointer passes over going from one point of the sea to another (board units), so a fast stroke leaves no gaps. */
export function cellsAlong(ax: number, ay: number, bx: number, by: number): Cell[] {
  const steps = Math.max(1, Math.ceil(Math.hypot(bx - ax, by - ay) / (S * 0.5)));
  const out: Cell[] = [];
  let last = '';
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const c = pixelToHex(ax + (bx - ax) * t, ay + (by - ay) * t);
    const k = cellKey(c.q, c.r);
    if (k !== last) out.push(c);
    last = k;
  }
  return out;
}

/** A hex with a new terrain. A terrain without a number (the desert) never carries one. */
const retype = (h: EdHex, terrain: EdHex['terrain']): EdHex => (hasNumber(terrain) ? { ...h, terrain } : { ...h, terrain, number: null });

export interface Painted {
  layout: Layout;
  added: number;
  recolored: number;
  /** The map is full (`MAX_HEXES`), so some cells were left empty. */
  capped: boolean;
}

/**
 * Put a hex of `terrain` (null = striped, dealt at random) on every empty cell of `cells`. With `recolor`, hexes already
 * there are given that terrain too; without it they are left exactly as they are. `newId` is called once per hex added.
 */
export function paintCells(layout: Layout, cells: readonly Cell[], terrain: EdHex['terrain'], recolor: boolean, newId: () => number): Painted {
  const index = new Map<string, EdHex>(layout.hexes.map((h) => [cellKey(h.q, h.r), h]));
  const added: EdHex[] = [];
  const retyped = new Set<number>();
  let capped = false;
  for (const c of cells) {
    if (!inRange(c.q, c.r)) continue;
    const k = cellKey(c.q, c.r);
    const have = index.get(k);
    if (have) {
      if (recolor && have.terrain !== terrain) retyped.add(have.id);
    } else if (layout.hexes.length + added.length >= MAX_HEXES) {
      capped = true;
    } else {
      const h: EdHex = { id: newId(), q: c.q, r: c.r, terrain, number: null };
      added.push(h);
      index.set(k, h);
    }
  }
  if (!added.length && !retyped.size) return { layout, added: 0, recolored: 0, capped };
  const hexes = layout.hexes.map((h) => (retyped.has(h.id) ? retype(h, terrain) : h)).concat(added);
  return { layout: { ...layout, hexes }, added: added.length, recolored: retyped.size, capped };
}

/** Take away the hexes on `ids`, and the harbours that stood on them. */
export function removeHexes(layout: Layout, ids: ReadonlySet<number>): Layout {
  if (!ids.size) return layout;
  const gone = new Set<string>();
  for (const h of layout.hexes) if (ids.has(h.id)) gone.add(cellKey(h.q, h.r));
  if (!gone.size) return layout;
  return { hexes: layout.hexes.filter((h) => !ids.has(h.id)), ports: layout.ports.filter((p) => !gone.has(cellKey(p.q, p.r))) };
}

/** Take away every hex on `cells`, and the harbours that stood on them. */
export function eraseCells(layout: Layout, cells: readonly Cell[]): { layout: Layout; removed: number } {
  const keys = new Set(cells.map((c) => cellKey(c.q, c.r)));
  const ids = new Set<number>();
  for (const h of layout.hexes) if (keys.has(cellKey(h.q, h.r))) ids.add(h.id);
  return { layout: removeHexes(layout, ids), removed: ids.size };
}

// ----------------------------------------------------------------------------------------- bulk edits and selecting

/** Give every hex on `ids` this terrain (null = striped). Returns the same layout if nothing changes. */
export function setTerrainOf(layout: Layout, ids: ReadonlySet<number>, terrain: EdHex['terrain']): Layout {
  let changed = false;
  const hexes = layout.hexes.map((h) => {
    if (!ids.has(h.id) || h.terrain === terrain) return h;
    changed = true;
    return retype(h, terrain);
  });
  return changed ? { ...layout, hexes } : layout;
}

/** Put every hex on `ids` under mist, or, when they all are already, take the mist off them all. */
export function toggleMistOf(layout: Layout, ids: ReadonlySet<number>): Layout {
  const chosen = layout.hexes.filter((h) => ids.has(h.id));
  if (!chosen.length) return layout;
  const on = !chosen.every((h) => h.mist);
  const hexes = layout.hexes.map((h) => {
    if (!ids.has(h.id)) return h;
    if (on) return h.mist ? h : { ...h, mist: true };
    if (!h.mist) return h;
    const { mist, ...rest } = h;
    void mist;
    return rest;
  });
  return { ...layout, hexes };
}

export const idsWhere = (layout: Layout, test: (h: EdHex) => boolean): Set<number> => new Set(layout.hexes.filter(test).map((h) => h.id));

/** The hexes whose centres lie inside a rectangle (board units, corners in any order). */
export function idsInRect(layout: Layout, ax: number, ay: number, bx: number, by: number): Set<number> {
  const x0 = Math.min(ax, bx);
  const x1 = Math.max(ax, bx);
  const y0 = Math.min(ay, by);
  const y1 = Math.max(ay, by);
  return idsWhere(layout, (h) => {
    const c = hexCenter(h.q, h.r);
    return c.x >= x0 && c.x <= x1 && c.y >= y0 && c.y <= y1;
  });
}

// ----------------------------------------------------------------------------- moving, flipping and turning a group

export type Op = 'mirrorH' | 'mirrorV' | 'rotCW' | 'rotCCW';

/**
 * Where a cell goes, as an offset (dq, dr) from the point the group is turned or flipped about.
 * mirrorH swaps left and right, mirrorV swaps top and bottom, rotCW / rotCCW turn it a sixth of a circle.
 * (`0 - x` rather than `-x`, so a zero stays 0 and never becomes -0.)
 */
export function mapCell(op: Op, dq: number, dr: number): [number, number] {
  switch (op) {
    case 'mirrorH':
      return [0 - dq - dr, dr];
    case 'mirrorV':
      return [dq + dr, 0 - dr];
    case 'rotCW':
      return [0 - dr, dq + dr];
    case 'rotCCW':
      return [dq + dr, 0 - dq];
  }
}

/** Where a harbour's side goes under the same operation. */
export function mapSide(op: Op, side: number): number {
  switch (op) {
    case 'mirrorH':
      return (9 - side) % 6;
    case 'mirrorV':
      return (6 - side) % 6;
    case 'rotCW':
      return (side + 1) % 6;
    case 'rotCCW':
      return (side + 5) % 6;
  }
}

/** The cell nearest to the middle of some hexes: what a group is turned or flipped about. */
export function pivotOf(hexes: readonly { q: number; r: number }[]): Cell {
  if (!hexes.length) return { q: 0, r: 0 };
  let x = 0;
  let y = 0;
  for (const h of hexes) {
    const c = hexCenter(h.q, h.r);
    x += c.x;
    y += c.y;
  }
  return pixelToHex(x / hexes.length, y / hexes.length);
}

export type CellMap = (q: number, r: number) => Cell;
export const translateBy =
  (dq: number, dr: number): CellMap =>
  (q, r) => ({ q: q + dq, r: r + dr });
export const aroundPivot =
  (op: Op, pivot: Cell): CellMap =>
  (q, r) => {
    const [a, b] = mapCell(op, q - pivot.q, r - pivot.r);
    return { q: pivot.q + a, r: pivot.r + b };
  };

/** Would the hexes on `ids` fit if each went where `to` says: inside the map area, and not onto a hex that stays put? */
export function fits(layout: Layout, ids: ReadonlySet<number>, to: CellMap): boolean {
  return whyNot(layout, ids, to) === null;
}

function whyNot(layout: Layout, ids: ReadonlySet<number>, to: CellMap): string | null {
  const staying = new Set<string>();
  for (const h of layout.hexes) if (!ids.has(h.id)) staying.add(cellKey(h.q, h.r));
  for (const h of layout.hexes) {
    if (!ids.has(h.id)) continue;
    const c = to(h.q, h.r);
    if (!inRange(c.q, c.r)) return 'That would take part of the selection past the edge of the map area.';
    if (staying.has(cellKey(c.q, c.r))) return 'That would put hexes on top of other hexes.';
  }
  return null;
}

export type Relocation = { ok: true; layout: Layout; removedPorts: number } | { ok: false; reason: string };

/**
 * Move the hexes on `ids` to where `to` says, taking the harbours that stand on them along (their side goes through
 * `side`). Harbours left off the coast by the change are dropped and counted. Returns the same layout when nothing moved.
 */
export function relocate(layout: Layout, ids: ReadonlySet<number>, to: CellMap, side: (s: number) => number = (s) => s): Relocation {
  const reason = whyNot(layout, ids, to);
  if (reason) return { ok: false, reason };
  let changed = false;
  const dest = new Map<string, Cell>();
  const hexes = layout.hexes.map((h) => {
    if (!ids.has(h.id)) return h;
    const c = to(h.q, h.r);
    dest.set(cellKey(h.q, h.r), c);
    if (c.q === h.q && c.r === h.r) return h;
    changed = true;
    return { ...h, q: c.q, r: c.r };
  });
  const ports = layout.ports.map((p) => {
    const c = dest.get(cellKey(p.q, p.r));
    if (!c) return p;
    const s = side(p.side);
    if (c.q === p.q && c.r === p.r && s === p.side) return p;
    changed = true;
    return { ...p, q: c.q, r: c.r, side: s };
  });
  if (!changed) return { ok: true, layout, removedPorts: 0 };
  const tidy = normalizePorts({ hexes, ports });
  return { ok: true, layout: tidy.layout, removedPorts: tidy.removed };
}

// ------------------------------------------------------------------------------------------------ copy and paste

/** Copied hexes and the harbours on them, as offsets from the cell they were copied about, so they can be stamped anywhere. */
export interface Clip {
  hexes: { dq: number; dr: number; terrain: EdHex['terrain']; number: number | null; mist: boolean }[];
  ports: { dq: number; dr: number; side: number; kind: Layout['ports'][number]['kind'] }[];
}

export function makeClip(layout: Layout, ids: ReadonlySet<number>): Clip | null {
  const chosen = layout.hexes.filter((h) => ids.has(h.id));
  if (!chosen.length) return null;
  const a = pivotOf(chosen);
  const keys = new Set(chosen.map((h) => cellKey(h.q, h.r)));
  return {
    hexes: chosen.map((h) => ({ dq: h.q - a.q, dr: h.r - a.r, terrain: h.terrain, number: h.number, mist: !!h.mist })),
    ports: layout.ports.filter((p) => keys.has(cellKey(p.q, p.r))).map((p) => ({ dq: p.q - a.q, dr: p.r - a.r, side: p.side, kind: p.kind })),
  };
}

/** The copy, flipped or turned about the cell it will be stamped on. */
export function transformClip(clip: Clip, op: Op): Clip {
  return {
    hexes: clip.hexes.map((h) => {
      const [dq, dr] = mapCell(op, h.dq, h.dr);
      return { ...h, dq, dr };
    }),
    ports: clip.ports.map((p) => {
      const [dq, dr] = mapCell(op, p.dq, p.dr);
      return { ...p, dq, dr, side: mapSide(op, p.side) };
    }),
  };
}

/** Why the copy can't be stamped with its middle on `at` (null if it can). */
export function clipProblem(layout: Layout, clip: Clip, at: Cell): string | null {
  if (layout.hexes.length + clip.hexes.length > MAX_HEXES) return `A map can have at most ${MAX_HEXES} hexes.`;
  const taken = new Set(layout.hexes.map((h) => cellKey(h.q, h.r)));
  for (const h of clip.hexes) {
    const q = at.q + h.dq;
    const r = at.r + h.dr;
    if (!inRange(q, r)) return 'That is as far as a map can reach.';
    if (taken.has(cellKey(q, r))) return 'Pasting there would cover hexes that are already on the map.';
  }
  return null;
}

export type Placement = { ok: true; layout: Layout; ids: number[]; removedPorts: number } | { ok: false; reason: string };

/** Stamp the copy with its middle on `at`. Harbours that don't end up on a coast are dropped and counted. `newId` is called once per piece added. */
export function placeClip(layout: Layout, clip: Clip, at: Cell, newId: () => number): Placement {
  const reason = clipProblem(layout, clip, at);
  if (reason) return { ok: false, reason };
  const added: EdHex[] = clip.hexes.map((h) => {
    const o: EdHex = { id: newId(), q: at.q + h.dq, r: at.r + h.dr, terrain: h.terrain, number: h.number };
    if (h.mist) o.mist = true;
    return o;
  });
  const ports = clip.ports.map((p) => ({ id: newId(), q: at.q + p.dq, r: at.r + p.dr, side: p.side, kind: p.kind }));
  const tidy = normalizePorts({ hexes: [...layout.hexes, ...added], ports: [...layout.ports, ...ports] });
  return { ok: true, layout: tidy.layout, ids: added.map((h) => h.id), removedPorts: tidy.removed };
}
