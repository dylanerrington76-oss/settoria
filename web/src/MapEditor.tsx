// The map editor page (/map-editor). Drag striped hexes, resource hexes (forest, pasture, fields, mountains, hills),
// deserts, volcanoes, gold, diamond mines, ranches and ports from the bar at the bottom onto the sea, move them around, and download the result as a map file the lobby accepts. An existing map file can be
// opened first. What the pieces mean and how the file is written is in mapModel.ts.
//
// For big maps there are also tools (left of the sea): a brush that paints or erases whole stretches of hexes in one
// stroke, box select, and a selection that can be moved, recoloured, put under mist, deleted, copied, flipped, turned
// and stamped down again. The logic of all of that is in mapEdit.ts (plain functions, tested in scripts/map-edit-test.mjs);
// this file wires it to the pointer and the keys.
import { ChangeEvent, DragEvent, PointerEvent as ReactPointerEvent, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { hexPoints } from './Board';
import {
  EdHex,
  EdPort,
  Layout,
  MAX_HEXES,
  MAX_MAP_BYTES,
  MAX_NAME_CHARS,
  Meta,
  PortSpot,
  S,
  STEPS,
  cellKey,
  checkMap,
  defaultMeta,
  fileNameFor,
  hexCenter,
  inRange,
  mapFileText,
  maxRandomDeserts,
  nearestCoastEdge,
  nearestSpot,
  normalizePorts,
  parseMapJson,
  pixelToHex,
  planPools,
  portLayout,
  portSpots,
  resolvePlayers,
} from './mapModel';
import {
  Cell,
  Clip,
  MAX_BRUSH,
  MIN_BRUSH,
  Op,
  aroundPivot,
  brushCells,
  cellsAlong,
  clipProblem,
  eraseCells,
  fits,
  idsInRect,
  idsWhere,
  makeClip,
  mapSide,
  paintCells,
  pivotOf,
  placeClip,
  relocate,
  removeHexes,
  setTerrainOf,
  toggleMistOf,
  transformClip,
  translateBy,
} from './mapEdit';
import { HexShape, PieceDefs, Piers, Ship } from './MapPieces';
import { linkClick } from './route';
import { MAX_PLAYERS, MIN_PLAYERS, Terrain } from './types';

const PLAYER_COUNTS = Array.from({ length: MAX_PLAYERS - MIN_PLAYERS + 1 }, (_, i) => MIN_PLAYERS + i);

const MIN_K = 0.12;
const MAX_K = 2.2;
const START_K = 0.8;
const HISTORY = 100;
const DEFAULT_BRUSH = 2;

interface View {
  x: number;
  y: number;
  k: number;
}
/** A bar piece: the striped hex, a port, or a hex of one fixed terrain (a resource, desert, volcano, gold, diamond mine or ranch). */
type Piece = 'wild' | 'port' | Terrain;

/** The terrain a hex piece is written with: a striped hex is dealt at random (null). */
const pieceTerrain = (piece: Piece): EdHex['terrain'] => (piece === 'wild' || piece === 'port' ? null : piece);
/** The bar piece a hex of this terrain came from. */
const terrainPiece = (terrain: EdHex['terrain']): Piece => terrain ?? 'wild';
type Target = { t: 'cell'; q: number; r: number; ok: boolean } | { t: 'edge'; q: number; r: number; side: number } | { t: 'bar' } | { t: 'none' };

/**
 * What the left mouse button (or one finger) does on the sea. `move`: pieces are picked up and the water pans.
 * `box`: drag a rectangle to select. `paint` and `erase`: drag the brush over the sea. `paste`: click stamps the copy.
 */
type Tool = 'move' | 'box' | 'paint' | 'erase' | 'paste';
const EMPTY: ReadonlySet<number> = new Set<number>();

/** The white dots marking every free coast edge during a port drag. Only redraws when the highlighted edge changes. */
const PortDots = memo(function PortDots({ spots, active }: { spots: readonly PortSpot[]; active: string | null }) {
  return (
    <>
      {spots.map((e) => {
        const key = `${e.q},${e.r},${e.side}`;
        return <circle key={key} cx={e.sx} cy={e.sy} r={key === active ? 0 : 7} fill="#fff" opacity={0.8} pointerEvents="none" />;
      })}
    </>
  );
});

/** A piece being dragged: new from the bar (`id` null) or one already on the map. Positions are screen pixels. */
interface Drag {
  kind: 'hex' | 'port';
  id: number | null;
  hex: EdHex;
  port: EdPort;
  startX: number;
  startY: number;
  x: number;
  y: number;
  moved: boolean;
  target: Target;
  /** Several hexes picked up together: the selection, when the hex that was grabbed is part of it. Moves them all. */
  group: ReadonlySet<number> | null;
  /** Shift was held on a hex: a click toggles it in the selection, and it is not picked up. */
  shift: boolean;
}
interface Notice {
  tone: 'error' | 'info';
  title: string;
  lines: string[];
}

const clampK = (k: number) => Math.min(MAX_K, Math.max(MIN_K, k));
const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`;

// ------------------------------------------------------------------------------------------ world pieces

const HexTile = memo(function HexTile({ hex, selected, onDown }: { hex: EdHex; selected: boolean; onDown: (e: ReactPointerEvent, hex: EdHex) => void }) {
  const c = hexCenter(hex.q, hex.r);
  return (
    <g transform={`translate(${c.x} ${c.y})`} className="me-piece" onPointerDown={(e) => onDown(e, hex)}>
      <HexShape hex={hex} uid="w" />
      {selected && <polygon points={hexPoints(0, 0, S * 0.975)} fill="none" stroke="#fff" strokeWidth={5} strokeDasharray="12 7" strokeLinejoin="round" pointerEvents="none" />}
    </g>
  );
});

const PortTile = memo(function PortTile({ port, selected, onDown }: { port: EdPort; selected: boolean; onDown: (e: ReactPointerEvent, port: EdPort) => void }) {
  const p = portLayout(port.q, port.r, port.side);
  return (
    <g className="me-piece" onPointerDown={(e) => onDown(e, port)}>
      <g pointerEvents="none">
        <Piers sx={p.sx} sy={p.sy} v1={p.v1} v2={p.v2} />
      </g>
      <g transform={`translate(${p.sx} ${p.sy})`}>
        <circle r={38} fill="transparent" />
        <Ship kind={port.kind} uid="w" />
        {selected && <circle r={40} cy={-6} fill="none" stroke="#fff" strokeWidth={4} strokeDasharray="10 6" pointerEvents="none" />}
      </g>
    </g>
  );
});

/** The pale shallows round every hex, drawn in two passes so neighbours merge instead of piling up. */
const Shore = memo(function Shore({ hexes }: { hexes: EdHex[] }) {
  return (
    <g pointerEvents="none">
      {hexes.map((h) => {
        const c = hexCenter(h.q, h.r);
        return <polygon key={h.id} points={hexPoints(c.x, c.y, S * 1.34)} fill="#2a85bf" />;
      })}
      {hexes.map((h) => {
        const c = hexCenter(h.q, h.r);
        return <polygon key={h.id} points={hexPoints(c.x, c.y, S * 1.14)} fill="#63bde6" />;
      })}
    </g>
  );
});

// ------------------------------------------------------------------------------------------- tiles

/** What the bar offers. */
const TILES: { piece: Piece; label: string}[] = [
  { piece: 'wild', label: 'Hex'},
  { piece: 'port', label: 'Port'},
  { piece: 'forest', label: 'Forest'},
  { piece: 'pasture', label: 'Pasture'},
  { piece: 'fields', label: 'Fields'},
  { piece: 'mountains', label: 'Mountains'},
  { piece: 'hills', label: 'Hills'},
  { piece: 'desert', label: 'Desert'},
  { piece: 'volcano', label: 'Volcano'},
  { piece: 'gold', label: 'Gold'},
  { piece: 'diamond_mine', label: 'Diamond' },
  { piece: 'ranch', label: 'Ranch' },
  { piece: 'amalgam_of_abundance', label: 'Amalgam' },
];

const pieceName = (p: Piece) => (p === 'wild' ? 'Striped' : (TILES.find((t) => t.piece === p)?.label ?? p));
/** The pieces that are a hex of some terrain (everything on the bar but the port). */
const HEX_PIECES = TILES.filter((t) => t.piece !== 'port');

const TOOLS: { id: Exclude<Tool, 'paste'>; label: string; key: string; title: string }[] = [
  { id: 'move', label: 'Move', key: 'V', title: 'Pick pieces up and move them; drag the water to pan. Shift-click adds to the selection, Shift-drag on the water draws a box' },
  { id: 'box', label: 'Box select', key: 'Q', title: 'Drag a box to select the hexes inside it (hold Shift to add to the selection)' },
  { id: 'paint', label: 'Paint', key: 'B', title: 'Drag over the sea to fill it with hexes of the piece chosen on the bar' },
  { id: 'erase', label: 'Erase', key: 'E', title: 'Drag over hexes to take them away' },
];
const OPS: { op: Op; glyph: string; label: string; key: string }[] = [
  { op: 'mirrorH', glyph: '↔', label: 'Flip left and right', key: 'H' },
  { op: 'mirrorV', glyph: '↕', label: 'Flip top and bottom', key: 'J' },
  { op: 'rotCW', glyph: '↻', label: 'Turn clockwise', key: 'R' },
  { op: 'rotCCW', glyph: '↺', label: 'Turn anticlockwise', key: 'Shift+R' },
];

function TileArt({ piece }: { piece: Piece }) {
  const uid = `t-${piece}`;
  return (
    <svg viewBox="-70 -76 140 152" width="64" height="70" aria-hidden="true">
      <PieceDefs uid={uid} />
      {piece === 'port' ? (
        <g transform="translate(0 36) scale(1.7)">
          <Ship kind={null} uid={uid} />
        </g>
      ) : (
        <HexShape hex={{ terrain: pieceTerrain(piece), number: null }} uid={uid} />
      )}
    </svg>
  );
}

const newHex = (terrain: EdHex['terrain']): EdHex => ({ id: 0, q: 0, r: 0, terrain, number: null });
const newPort = (): EdPort => ({ id: 0, q: 0, r: 0, side: 0, kind: null });

// ------------------------------------------------------------------------------------------- the page

export default function MapEditor({ onBack }: { onBack: () => void }) {
  const [layout, setLayout] = useState<Layout>({ hexes: [], ports: [] });
  const [past, setPast] = useState<Layout[]>([]);
  const [future, setFuture] = useState<Layout[]>([]);
  const [meta, setMeta] = useState<Meta>(defaultMeta);
  const [dirty, setDirty] = useState(false);
  const [view, setView] = useState<View>({ x: 0, y: 0, k: START_K });
  const [size, setSize] = useState({ w: 0, h: 0 });
  const [drag, setDrag] = useState<Drag | null>(null);
  // What is selected: any number of hexes, or one port (never both).
  const [selHexes, setSelHexes] = useState<ReadonlySet<number>>(EMPTY);
  const [selPort, setSelPort] = useState<number | null>(null);
  const [tool, setToolState] = useState<Tool>('move');
  const [brushSize, setBrushSize] = useState(DEFAULT_BRUSH);
  const [brushPiece, setBrushPiece] = useState<Piece>('wild');
  const [recolor, setRecolor] = useState(false);
  const [clip, setClip] = useState<Clip | null>(null);
  /** The cell under the pointer while a brush or a copy is being aimed. */
  const [hover, setHover] = useState<Cell | null>(null);
  /** The box being drawn, in pixels from the top left of the sea. */
  const [marquee, setMarquee] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  const [panel, setPanel] = useState<null | 'settings' | 'issues'>(null);
  const [toast, setToast] = useState('');
  const [notice, setNotice] = useState<Notice | null>(null);

  // The latest values for handlers that live on `window` (they must not close over old ones).
  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const viewRef = useRef(view);
  viewRef.current = view;
  const sizeRef = useRef(size);
  sizeRef.current = size;
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const selHexesRef = useRef(selHexes);
  selHexesRef.current = selHexes;
  const selPortRef = useRef(selPort);
  selPortRef.current = selPort;
  const toolRef = useRef<Tool>(tool);
  toolRef.current = tool;
  const clipRef = useRef(clip);
  clipRef.current = clip;
  const brushRef = useRef({ size: brushSize, piece: brushPiece, recolor });
  brushRef.current = { size: brushSize, piece: brushPiece, recolor };
  const hoverRef = useRef<Cell | null>(null);
  const dragRef = useRef<Drag | null>(null);
  // The free coast edges for the port drag in progress. Rebuilt only when the drag starts or the layout changes
  // under it (undo, redo, delete), not on every pointer move.
  const spotsRef = useRef<{ layout: Layout; id: number | null; spots: PortSpot[] } | null>(null);
  const spotsFor = useCallback((l: Layout, id: number | null): PortSpot[] => {
    const c = spotsRef.current;
    if (c && c.layout === l && c.id === id) return c.spots;
    const spots = portSpots(l, id);
    spotsRef.current = { layout: l, id, spots };
    return spots;
  }, []);
  const nextId = useRef(1);
  const canvasRef = useRef<HTMLDivElement>(null);
  const barRef = useRef<HTMLElement>(null);
  const topRef = useRef<HTMLElement>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const toastTimer = useRef(0);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(''), 3800);
  }, []);
  useEffect(() => () => window.clearTimeout(toastTimer.current), []);

  const setViewBoth = useCallback((v: View) => {
    viewRef.current = v;
    setView(v);
  }, []);

  // ---- the size of the sea, and where the view starts
  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    let first = true;
    const read = () => {
      const r = el.getBoundingClientRect();
      const s = { w: Math.round(r.width), h: Math.round(r.height) };
      sizeRef.current = s;
      setSize(s);
      if (first && s.w > 0) {
        first = false;
        setViewBoth({ x: s.w / 2, y: s.h / 2, k: START_K });
      }
    };
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [setViewBoth]);

  const toWorld = (cx: number, cy: number, v: View = viewRef.current) => {
    const r = canvasRef.current!.getBoundingClientRect();
    return { x: (cx - r.left - v.x) / v.k, y: (cy - r.top - v.y) / v.k };
  };

  const zoomAt = useCallback(
    (cx: number, cy: number, k: number) => {
      const el = canvasRef.current;
      if (!el) return;
      const v = viewRef.current;
      const nk = clampK(k);
      const r = el.getBoundingClientRect();
      const wx = (cx - r.left - v.x) / v.k;
      const wy = (cy - r.top - v.y) / v.k;
      setViewBoth({ k: nk, x: cx - r.left - wx * nk, y: cy - r.top - wy * nk });
    },
    [setViewBoth],
  );
  const zoomBy = (f: number) => {
    const r = canvasRef.current?.getBoundingClientRect();
    if (r) zoomAt(r.left + r.width / 2, r.top + r.height / 2, viewRef.current.k * f);
  };

  // The wheel has to be a non-passive listener to stop the page from scrolling.
  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      zoomAt(e.clientX, e.clientY, viewRef.current.k * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.0015)));
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [zoomAt]);

  /** Frame everything on the map (or go back to the start for an empty one). */
  const fit = useCallback(
    (l: Layout) => {
      const { w, h } = sizeRef.current;
      if (!w) return;
      if (!l.hexes.length) return setViewBoth({ x: w / 2, y: h / 2, k: START_K });
      let x0 = Infinity;
      let y0 = Infinity;
      let x1 = -Infinity;
      let y1 = -Infinity;
      const grow = (x: number, y: number, m: number) => {
        x0 = Math.min(x0, x - m);
        y0 = Math.min(y0, y - m);
        x1 = Math.max(x1, x + m);
        y1 = Math.max(y1, y + m);
      };
      for (const hx of l.hexes) {
        const c = hexCenter(hx.q, hx.r);
        grow(c.x, c.y, S);
      }
      for (const p of l.ports) {
        const pl = portLayout(p.q, p.r, p.side);
        grow(pl.sx, pl.sy, 46);
      }
      // keep clear of the buttons along the top and the zoom buttons at the bottom
      const sea = canvasRef.current?.getBoundingClientRect();
      const top = topRef.current && sea ? Math.max(0, topRef.current.getBoundingClientRect().bottom - sea.top) + 12 : 64;
      const bottom = 56;
      const k = clampK(Math.min((w - 40) / (x1 - x0), (h - top - bottom) / (y1 - y0), 1.1));
      setViewBoth({ k, x: w / 2 - ((x0 + x1) / 2) * k, y: top + (h - top - bottom) / 2 - ((y0 + y1) / 2) * k });
    },
    [setViewBoth],
  );

  // ---- the selection
  const selectHexes = useCallback((ids: ReadonlySet<number>) => {
    setSelHexes(ids.size ? ids : EMPTY);
    setSelPort(null);
  }, []);
  const selectPort = useCallback((id: number) => {
    setSelHexes(EMPTY);
    setSelPort(id);
  }, []);
  const clearSel = useCallback(() => {
    setSelHexes(EMPTY);
    setSelPort(null);
  }, []);
  // Whatever leaves the map (erased, deleted, undone) leaves the selection too.
  useEffect(() => {
    if (selHexes.size) {
      const alive = new Set(layout.hexes.map((h) => h.id));
      const kept = [...selHexes].filter((id) => alive.has(id));
      if (kept.length !== selHexes.size) setSelHexes(kept.length ? new Set(kept) : EMPTY);
    }
    if (selPort !== null && !layout.ports.some((p) => p.id === selPort)) setSelPort(null);
  }, [layout, selHexes, selPort]);

  const setTool = useCallback((t: Tool) => {
    toolRef.current = t;
    setToolState(t);
    hoverRef.current = null;
    setHover(null);
  }, []);

  // ---- changing the map (everything that goes through here can be undone)
  const commit = useCallback((next: Layout) => {
    const cur = layoutRef.current;
    if (next === cur) return;
    setPast((p) => [...p.slice(-(HISTORY - 1)), cur]);
    setFuture([]);
    layoutRef.current = next;
    setLayout(next);
    setDirty(true);
  }, []);

  const toastPortsLost = useCallback(
    (n: number) => {
      if (n) showToast(`${n === 1 ? '1 port' : `${n} ports`} covered by the change ${n === 1 ? 'was' : 'were'} removed. Undo brings ${n === 1 ? 'it' : 'them'} back.`);
    },
    [showToast],
  );

  const undo = useCallback(() => {
    if (!past.length) return;
    const prev = past[past.length - 1];
    setPast(past.slice(0, -1));
    setFuture([layout, ...future]);
    layoutRef.current = prev;
    setLayout(prev);
    clearSel();
    setDirty(true);
  }, [past, future, layout, clearSel]);
  const redo = useCallback(() => {
    if (!future.length) return;
    const next = future[0];
    setFuture(future.slice(1));
    setPast([...past, layout]);
    layoutRef.current = next;
    setLayout(next);
    clearSel();
    setDirty(true);
  }, [past, future, layout, clearSel]);

  const removeSelected = useCallback(() => {
    const l = layoutRef.current;
    const port = selPortRef.current;
    if (port !== null) commit({ ...l, ports: l.ports.filter((p) => p.id !== port) });
    else if (selHexesRef.current.size) commit(removeHexes(l, selHexesRef.current));
    clearSel();
  }, [commit, clearSel]);

  /** Turn mist on for every selected hex, or off for all of them when they all have it already. */
  const toggleMist = useCallback(() => {
    if (!selHexesRef.current.size) return;
    commit(toggleMistOf(layoutRef.current, selHexesRef.current));
  }, [commit]);

  /** Give every selected hex this terrain (`wild` = striped, dealt at random). */
  const applyTerrain = useCallback(
    (value: string) => {
      if (!selHexesRef.current.size || !value) return;
      commit(setTerrainOf(layoutRef.current, selHexesRef.current, value === 'wild' ? null : (value as Terrain)));
    },
    [commit],
  );

  /** Select hexes by a rule: all of them, one terrain, the striped ones, or the ones under mist. */
  const selectWhere = useCallback(
    (value: string) => {
      const test = value === 'all' ? () => true : value === 'wild' ? (h: EdHex) => h.terrain === null : value === 'mist' ? (h: EdHex) => !!h.mist : (h: EdHex) => h.terrain === value;
      const found = idsWhere(layoutRef.current, test);
      selectHexes(found);
      showToast(found.size ? `Selected ${plural(found.size, 'hex', 'hexes')}.` : 'There are no hexes like that on the map.');
    },
    [selectHexes, showToast],
  );

  const selectAll = useCallback(() => {
    if (layoutRef.current.hexes.length) selectHexes(idsWhere(layoutRef.current, () => true));
  }, [selectHexes]);

  /** Flip or turn the selection about its middle; while a copy is being stamped, flip or turn the copy instead. */
  const transform = useCallback(
    (op: Op) => {
      if (toolRef.current === 'paste' && clipRef.current) {
        const c = transformClip(clipRef.current, op);
        clipRef.current = c;
        setClip(c);
        return;
      }
      const ids = selHexesRef.current;
      if (!ids.size) return;
      const l = layoutRef.current;
      const pivot = pivotOf(l.hexes.filter((h) => ids.has(h.id)));
      const res = relocate(l, ids, aroundPivot(op, pivot), (s) => mapSide(op, s));
      if (!res.ok) return showToast(res.reason);
      commit(res.layout);
      toastPortsLost(res.removedPorts);
    },
    [commit, showToast, toastPortsLost],
  );

  const copySelection = useCallback(
    (cut: boolean) => {
      const c = makeClip(layoutRef.current, selHexesRef.current);
      if (!c) return;
      clipRef.current = c;
      setClip(c);
      if (cut) {
        removeSelected();
        showToast(`Cut ${plural(c.hexes.length, 'hex', 'hexes')}. Paste with Ctrl+V.`);
      } else showToast(`Copied ${plural(c.hexes.length, 'hex', 'hexes')}. Paste with Ctrl+V.`);
    },
    [removeSelected, showToast],
  );

  const startPaste = useCallback(() => {
    if (!clipRef.current) return showToast('Select some hexes and copy them first (Ctrl+C).');
    setTool('paste');
    // aim at the middle of the screen until the pointer moves
    const { w, h } = sizeRef.current;
    const v = viewRef.current;
    const cell = pixelToHex((w / 2 - v.x) / v.k, (h / 2 - v.y) / v.k);
    hoverRef.current = cell;
    setHover(cell);
    showToast('Click to stamp the copy. H and J flip it, R turns it, Esc stops.');
  }, [setTool, showToast]);

  const stampAt = useCallback(
    (cell: Cell) => {
      const c = clipRef.current;
      if (!c) return;
      const res = placeClip(layoutRef.current, c, cell, () => nextId.current++);
      if (!res.ok) return showToast(res.reason);
      commit(res.layout);
      selectHexes(new Set(res.ids));
      toastPortsLost(res.removedPorts);
    },
    [commit, selectHexes, showToast, toastPortsLost],
  );

  const clearAll = () => {
    if (!layout.hexes.length) return;
    commit({ hexes: [], ports: [] });
    clearSel();
    fit({ hexes: [], ports: [] });
  };

  // ---- adding with a click or the keyboard instead of a drag: the free spot nearest to the middle of the screen
  const addNear = useCallback(
    (piece: Piece) => {
      const l = layoutRef.current;
      const { w, h } = sizeRef.current;
      const v = viewRef.current;
      const cx = (w / 2 - v.x) / v.k;
      const cy = (h / 2 - v.y) / v.k;
      if (piece === 'port') {
        const e = nearestCoastEdge(l, cx, cy, null, Infinity);
        if (!e) return showToast(l.hexes.length ? 'There is no free coast left for a port.' : 'Add a hex first: a port goes on the coast of a hex.');
        const id = nextId.current++;
        commit({ ...l, ports: [...l.ports, { id, ...e, kind: null }] });
        return selectPort(id);
      }
      if (l.hexes.length >= MAX_HEXES) return showToast(`A map can have at most ${MAX_HEXES} hexes.`);
      let cell = pixelToHex(cx, cy);
      if (l.hexes.length) {
        const taken = new Set(l.hexes.map((x) => cellKey(x.q, x.r)));
        let best = Infinity;
        for (const x of l.hexes) {
          for (const [dq, dr] of STEPS) {
            const q = x.q + dq;
            const r = x.r + dr;
            if (taken.has(cellKey(q, r)) || !inRange(q, r)) continue;
            const c = hexCenter(q, r);
            const d = Math.hypot(c.x - cx, c.y - cy);
            if (d < best) {
              best = d;
              cell = { q, r };
            }
          }
        }
      }
      if (!inRange(cell.q, cell.r)) return showToast('That is as far as a map can reach.');
      const id = nextId.current++;
      commit({ ...l, hexes: [...l.hexes, { id, ...cell, terrain: pieceTerrain(piece), number: null }] });
      selectHexes(new Set([id]));
    },
    [commit, showToast, selectHexes, selectPort],
  );

  /** A tile on the bar was clicked (or Enter pressed on it): with the brush out it chooses what to paint, otherwise it adds a piece. */
  const useTile = useCallback(
    (piece: Piece) => {
      const t = toolRef.current;
      if (piece !== 'port' && (t === 'paint' || t === 'erase')) {
        brushRef.current = { ...brushRef.current, piece };
        setBrushPiece(piece);
        setTool('paint');
      } else addNear(piece);
    },
    [addNear, setTool],
  );

  // ---- dragging pieces
  const targetFor = useCallback((d: Drag): Target => {
    const bar = barRef.current?.getBoundingClientRect();
    if (bar && d.y >= bar.top) return { t: 'bar' };
    const c = canvasRef.current?.getBoundingClientRect();
    if (!c || d.x < c.left || d.x > c.right || d.y < c.top) return { t: 'none' };
    const w = toWorld(d.x, d.y);
    const l = layoutRef.current;
    if (d.kind === 'hex') {
      const { q, r } = pixelToHex(w.x, w.y);
      if (d.group) return { t: 'cell', q, r, ok: fits(l, d.group, translateBy(q - d.hex.q, r - d.hex.r)) };
      const free = !l.hexes.some((h) => h.id !== d.id && h.q === q && h.r === r);
      return { t: 'cell', q, r, ok: free && inRange(q, r) && (d.id !== null || l.hexes.length < MAX_HEXES) };
    }
    const e = nearestSpot(spotsFor(l, d.id), w.x, w.y);
    return e ? { t: 'edge', ...e } : { t: 'none' };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const finishDrag = useCallback(
    (d: Drag) => {
      const l = layoutRef.current;
      const t = d.target;
      if (d.id === null) {
        // a new piece from the bar
        if (!d.moved && t.t === 'bar') return useTile(d.kind === 'port' ? 'port' : terrainPiece(d.hex.terrain));
        if (d.kind === 'hex') {
          if (t.t === 'cell' && t.ok) {
            const id = nextId.current++;
            commit({ ...l, hexes: [...l.hexes, { id, q: t.q, r: t.r, terrain: d.hex.terrain, number: null }] });
            selectHexes(new Set([id]));
          } else if (t.t === 'cell' && l.hexes.length >= MAX_HEXES) showToast(`A map can have at most ${MAX_HEXES} hexes.`);
        } else if (t.t === 'edge') {
          const id = nextId.current++;
          commit({ ...l, ports: [...l.ports, { id, q: t.q, r: t.r, side: t.side, kind: null }] });
          selectPort(id);
        } else if (t.t === 'none' && !l.hexes.length) showToast('Add a hex first: a port goes on the coast of a hex.');
        return;
      }
      // a piece that is already on the map
      if (!d.moved) {
        if (d.kind === 'port') return selectPort(d.id);
        if (d.shift) {
          // shift-click: in or out of the selection
          const next = new Set(selHexesRef.current);
          if (!next.delete(d.id)) next.add(d.id);
          return selectHexes(next);
        }
        return selectHexes(new Set([d.id]));
      }
      if (d.shift) return; // a shift-drag that began on a hex does nothing
      if (t.t === 'bar') {
        commit(d.kind === 'hex' ? removeHexes(l, d.group ?? new Set([d.id])) : { ...l, ports: l.ports.filter((p) => p.id !== d.id) });
        return clearSel();
      }
      if (d.kind === 'hex' && t.t === 'cell' && t.ok) {
        const old = l.hexes.find((h) => h.id === d.id);
        const set = d.group ?? new Set([d.id]);
        if (!old) return;
        const dq = t.q - old.q;
        const dr = t.r - old.r;
        if (dq === 0 && dr === 0) return d.group ? undefined : selectHexes(set);
        const res = relocate(l, set, translateBy(dq, dr));
        if (!res.ok) return showToast(res.reason);
        commit(res.layout); // the harbours of a hex go with it
        toastPortsLost(res.removedPorts);
        return selectHexes(set);
      }
      if (d.kind === 'port' && t.t === 'edge') {
        commit({ ...l, ports: l.ports.map((p) => (p.id === d.id ? { ...p, q: t.q, r: t.r, side: t.side } : p)) });
        return selectPort(d.id);
      }
    },
    [useTile, commit, clearSel, selectHexes, selectPort, showToast, toastPortsLost],
  );

  const beginDrag = useCallback(
    (e: ReactPointerEvent, kind: 'hex' | 'port', id: number | null, hex: EdHex, port: EdPort) => {
      if (e.pointerType === 'mouse' && e.button !== 0) return;
      e.stopPropagation();
      e.preventDefault();
      const onMap = id !== null;
      const sel = selHexesRef.current;
      // grabbing one of several selected hexes carries them all
      const group = kind === 'hex' && onMap && !e.shiftKey && sel.size > 1 && sel.has(id) ? sel : null;
      const d: Drag = { kind, id, hex, port, startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY, moved: false, target: { t: 'none' }, group, shift: kind === 'hex' && onMap && e.shiftKey };
      d.target = targetFor(d);
      dragRef.current = d;
      setDrag(d);
      setPanel(null);
    },
    [targetFor],
  );

  // With the brush, the box or a copy in hand, a press on a piece is a press on the sea: it is left to bubble up to the canvas.
  const onHexDown = useCallback((e: ReactPointerEvent, hex: EdHex) => toolRef.current === 'move' && beginDrag(e, 'hex', hex.id, hex, newPort()), [beginDrag]);
  const onPortDown = useCallback((e: ReactPointerEvent, port: EdPort) => toolRef.current === 'move' && beginDrag(e, 'port', port.id, newHex(null), port), [beginDrag]);
  const onTileDown = (e: ReactPointerEvent, piece: Piece) =>
    beginDrag(e, piece === 'port' ? 'port' : 'hex', null, newHex(pieceTerrain(piece)), newPort());

  const dragging = drag !== null;
  useLayoutEffect(() => {
    if (!dragging) {
      spotsRef.current = null;
      return;
    }
    const move = (ev: PointerEvent) => {
      const d = dragRef.current;
      if (!d) return;
      const next: Drag = { ...d, x: ev.clientX, y: ev.clientY, moved: d.moved || Math.hypot(ev.clientX - d.startX, ev.clientY - d.startY) > 5 };
      next.target = targetFor(next);
      dragRef.current = next;
      setDrag(next);
    };
    const end = (finish: boolean) => (ev: PointerEvent) => {
      const d = dragRef.current;
      dragRef.current = null;
      setDrag(null);
      if (d && finish) {
        const last: Drag = { ...d, x: ev.clientX, y: ev.clientY, moved: d.moved || Math.hypot(ev.clientX - d.startX, ev.clientY - d.startY) > 5 };
        last.target = targetFor(last);
        finishDrag(last);
      }
    };
    const up = end(true);
    const cancel = end(false);
    const key = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        dragRef.current = null;
        setDrag(null);
      }
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', cancel);
    window.addEventListener('keydown', key);
    return () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', cancel);
      window.removeEventListener('keydown', key);
    };
  }, [dragging, targetFor, finishDrag]);

  // ---- the brush: one stroke is one undo step
  const strokeRef = useRef<{ mode: 'paint' | 'erase'; base: Layout; last: { x: number; y: number }; lostPorts: number; capped: boolean } | null>(null);

  /** Brush along a line of the sea (board units). The map is changed live, but history only hears about it when the stroke ends. */
  const strokeAlong = (ax: number, ay: number, bx: number, by: number) => {
    const s = strokeRef.current;
    if (!s) return;
    const { size: n, piece, recolor: over } = brushRef.current;
    let l = layoutRef.current;
    for (const c of cellsAlong(ax, ay, bx, by)) {
      const cells = brushCells(c, n);
      if (s.mode === 'erase') l = eraseCells(l, cells).layout;
      else {
        const r = paintCells(l, cells, pieceTerrain(piece), over, () => nextId.current++);
        l = r.layout;
        if (r.capped) s.capped = true;
      }
    }
    if (l === layoutRef.current) return;
    const tidy = normalizePorts(l); // new hexes may cover a harbour's coast
    s.lostPorts += tidy.removed;
    layoutRef.current = tidy.layout;
    setLayout(tidy.layout);
    setDirty(true);
  };
  const beginStroke = (e: ReactPointerEvent, mode: 'paint' | 'erase') => {
    const w = toWorld(e.clientX, e.clientY);
    strokeRef.current = { mode, base: layoutRef.current, last: w, lostPorts: 0, capped: false };
    gesture.current = 'stroke';
    strokeAlong(w.x, w.y, w.x, w.y);
    aim(e.clientX, e.clientY);
  };
  const endStroke = () => {
    const s = strokeRef.current;
    strokeRef.current = null;
    if (!s) return;
    if (layoutRef.current !== s.base) {
      setPast((p) => [...p.slice(-(HISTORY - 1)), s.base]);
      setFuture([]);
    }
    if (s.capped) showToast(`A map can have at most ${MAX_HEXES} hexes.`);
    else toastPortsLost(s.lostPorts);
  };

  /** Remember which cell the pointer is over, for the brush outline and the copy being aimed. */
  const aim = (cx: number, cy: number) => {
    const w = toWorld(cx, cy);
    const c = pixelToHex(w.x, w.y);
    const h = hoverRef.current;
    if (h && h.q === c.q && h.r === c.r) return;
    hoverRef.current = c;
    setHover(c);
  };

  // ---- the box
  const marqueeRef = useRef<{ x0: number; y0: number; x1: number; y1: number; shift: boolean } | null>(null);
  const beginMarquee = (e: ReactPointerEvent) => {
    const r = canvasRef.current!.getBoundingClientRect();
    const x = e.clientX - r.left;
    const y = e.clientY - r.top;
    marqueeRef.current = { x0: x, y0: y, x1: x, y1: y, shift: e.shiftKey };
    setMarquee({ x0: x, y0: y, x1: x, y1: y });
    gesture.current = 'marquee';
  };
  const endMarquee = (e: ReactPointerEvent) => {
    const m = marqueeRef.current;
    marqueeRef.current = null;
    setMarquee(null);
    if (!m) return;
    const l = layoutRef.current;
    if (Math.hypot(m.x1 - m.x0, m.y1 - m.y0) <= 4) {
      // a click, not a box: the hex under the pointer, or nothing
      const w = toWorld(e.clientX, e.clientY);
      const c = pixelToHex(w.x, w.y);
      const hit = l.hexes.find((h) => h.q === c.q && h.r === c.r);
      if (!hit) return m.shift ? undefined : clearSel();
      const next = new Set(m.shift ? selHexesRef.current : []);
      if (!next.delete(hit.id)) next.add(hit.id);
      return selectHexes(next);
    }
    const v = viewRef.current;
    const inside = idsInRect(l, (m.x0 - v.x) / v.k, (m.y0 - v.y) / v.k, (m.x1 - v.x) / v.k, (m.y1 - v.y) / v.k);
    if (m.shift) for (const id of selHexesRef.current) inside.add(id);
    selectHexes(inside);
  };

  // ---- moving round the sea: drag the water to pan, pinch or wheel to zoom. What a press does depends on the tool.
  const gesture = useRef<null | 'pan' | 'stroke' | 'marquee' | 'stamp' | 'pinch'>(null);
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ k0: number; d0: number; wx: number; wy: number } | null>(null);
  const startPinch = () => {
    const [a, b] = [...pointers.current.values()];
    const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
    const w = toWorld(mid.x, mid.y);
    pinch.current = { k0: viewRef.current.k, d0: Math.hypot(a.x - b.x, a.y - b.y) || 1, wx: w.x, wy: w.y };
  };
  const panDown = (e: ReactPointerEvent<SVGSVGElement>) => {
    const mouse = e.pointerType === 'mouse';
    if (mouse && e.button !== 0 && e.button !== 1) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    setPanel(null);
    if (pointers.current.size >= 2) {
      // a second finger: whatever the first was doing, this is now a pinch
      if (gesture.current === 'stroke') endStroke();
      if (gesture.current === 'marquee') {
        marqueeRef.current = null;
        setMarquee(null);
      }
      gesture.current = 'pinch';
      if (pointers.current.size === 2) startPinch();
      return;
    }
    const t = toolRef.current;
    const left = !mouse || e.button === 0; // the middle button always pans
    if (left && (t === 'paint' || t === 'erase')) return beginStroke(e, t);
    if (left && t === 'paste') {
      gesture.current = 'stamp';
      return aim(e.clientX, e.clientY);
    }
    if (left && (t === 'box' || e.shiftKey)) return beginMarquee(e);
    gesture.current = 'pan';
    if (left) clearSel();
  };
  const panMove = (e: ReactPointerEvent<SVGSVGElement>) => {
    const p = pointers.current.get(e.pointerId);
    if (!p) {
      // no button down: aim the brush or the copy
      const t = toolRef.current;
      if (e.pointerType === 'mouse' && (t === 'paint' || t === 'erase' || t === 'paste')) aim(e.clientX, e.clientY);
      return;
    }
    const v = viewRef.current;
    const g = gesture.current;
    if (pointers.current.size === 1) {
      if (g === 'pan') {
        setViewBoth({ ...v, x: v.x + e.clientX - p.x, y: v.y + e.clientY - p.y });
      } else if (g === 'stroke') {
        const s = strokeRef.current;
        if (s) {
          const w = toWorld(e.clientX, e.clientY);
          strokeAlong(s.last.x, s.last.y, w.x, w.y);
          s.last = w;
          aim(e.clientX, e.clientY);
        }
      } else if (g === 'marquee') {
        const m = marqueeRef.current;
        if (m) {
          const r = canvasRef.current!.getBoundingClientRect();
          m.x1 = e.clientX - r.left;
          m.y1 = e.clientY - r.top;
          setMarquee({ x0: m.x0, y0: m.y0, x1: m.x1, y1: m.y1 });
        }
      } else if (g === 'stamp') aim(e.clientX, e.clientY);
      p.x = e.clientX;
      p.y = e.clientY;
    } else if (pointers.current.size === 2 && pinch.current) {
      p.x = e.clientX;
      p.y = e.clientY;
      const [a, b] = [...pointers.current.values()];
      const gp = pinch.current;
      const k = clampK((gp.k0 * (Math.hypot(a.x - b.x, a.y - b.y) || 1)) / gp.d0);
      const r = canvasRef.current!.getBoundingClientRect();
      setViewBoth({ k, x: (a.x + b.x) / 2 - r.left - gp.wx * k, y: (a.y + b.y) / 2 - r.top - gp.wy * k });
    }
  };
  const panUp = (e: ReactPointerEvent<SVGSVGElement>) => {
    const g = gesture.current;
    const last = pointers.current.size === 1 && pointers.current.has(e.pointerId);
    pointers.current.delete(e.pointerId);
    pinch.current = null;
    if (last) {
      const done = e.type === 'pointerup';
      if (g === 'stroke') endStroke();
      else if (g === 'marquee') {
        if (done) endMarquee(e);
        else {
          marqueeRef.current = null;
          setMarquee(null);
        }
      } else if (g === 'stamp' && done) {
        const w = toWorld(e.clientX, e.clientY);
        stampAt(pixelToHex(w.x, w.y));
      }
      gesture.current = null;
    } else if (pointers.current.size === 2) startPinch();
    else if (pointers.current.size === 1) gesture.current = 'pan'; // one finger left after a pinch: it pans
  };
  const panLeave = () => {
    if (pointers.current.size) return;
    hoverRef.current = null;
    setHover(null);
  };

  // ---- keys
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const el = e.target as HTMLElement | null;
      if (el && (el.tagName === 'INPUT' || el.tagName === 'SELECT' || el.tagName === 'TEXTAREA')) return;
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (mod) {
        if (k === 'z') {
          e.preventDefault();
          return e.shiftKey ? redo() : undo();
        }
        if (k === 'y') {
          e.preventDefault();
          return redo();
        }
        if (k === 'a') {
          e.preventDefault();
          return selectAll();
        }
        if ((k === 'c' || k === 'x') && selHexesRef.current.size) {
          e.preventDefault();
          return copySelection(k === 'x');
        }
        if (k === 'v' && clipRef.current) {
          e.preventDefault();
          return startPaste();
        }
        return;
      }
      if ((e.key === 'Delete' || e.key === 'Backspace') && (selHexesRef.current.size || selPortRef.current !== null)) {
        e.preventDefault();
        removeSelected();
      } else if (e.key === 'Escape') {
        if (toolRef.current === 'paste') setTool('move');
        else {
          setPanel(null);
          clearSel();
        }
      } else if (k === 'm') toggleMist();
      else if (k === 'v') setTool('move');
      else if (k === 'q') setTool('box');
      else if (k === 'b') setTool('paint');
      else if (k === 'e') setTool('erase');
      else if (k === 'h') transform('mirrorH');
      else if (k === 'j') transform('mirrorV');
      else if (k === 'r') transform(e.shiftKey ? 'rotCCW' : 'rotCW');
      else if (e.key === '[') setBrushSize((n) => Math.max(MIN_BRUSH, n - 1));
      else if (e.key === ']') setBrushSize((n) => Math.min(MAX_BRUSH, n + 1));
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [undo, redo, removeSelected, toggleMist, selectAll, copySelection, startPaste, transform, setTool, clearSel]);

  useEffect(() => {
    if (!dirty || !layout.hexes.length) return;
    const warn = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = '';
    };
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty, layout.hexes.length]);

  const leave = () => {
    if (dirty && layout.hexes.length && !window.confirm('Leave the map editor? The map you are editing has not been downloaded.')) return;
    onBack();
  };

  // ---- opening and saving
  const openText = useCallback(
    (text: string, fileName: string) => {
      const fallback = fileName.replace(/\.json$/i, '').trim().slice(0, MAX_NAME_CHARS) || 'My map';
      const r = parseMapJson(text, fallback);
      if (!r.ok) return setNotice({ tone: 'error', title: `Couldn't open ${fileName}`, lines: r.errors });
      if (layoutRef.current.hexes.length && dirtyRef.current && !window.confirm(`Replace the map you are editing with “${r.meta.name}”? Your changes have not been downloaded.`)) return;
      nextId.current = Math.max(r.layout.hexes.length, r.layout.ports.length) + 1;
      layoutRef.current = r.layout;
      setLayout(r.layout);
      setPast([]);
      setFuture([]);
      setMeta(r.meta);
      setDirty(false);
      clearSel(); // a copy is kept, so a piece of one map can be stamped into another
      setPanel(null);
      fit(r.layout);
      if (r.notes.length) setNotice({ tone: 'info', title: `Opened “${r.meta.name}”`, lines: r.notes });
      else {
        setNotice(null);
        showToast(`Opened “${r.meta.name}”`);
      }
    },
    [fit, showToast, clearSel],
  );
  const openFile = async (file: File) => {
    if (file.size > MAX_MAP_BYTES) return setNotice({ tone: 'error', title: `Couldn't open ${file.name}`, lines: [`The file is bigger than ${MAX_MAP_BYTES / 1024} KB, which is the most a map may be.`] });
    try {
      openText(await file.text(), file.name);
    } catch {
      setNotice({ tone: 'error', title: `Couldn't open ${file.name}`, lines: ['The file could not be read.'] });
    }
  };
  const onPick = (e: ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0];
    e.target.value = ''; // so the same file can be chosen again
    if (f) void openFile(f);
  };
  const onDrop = (e: DragEvent) => {
    const f = e.dataTransfer.files?.[0];
    if (!f) return;
    e.preventDefault();
    void openFile(f);
  };

  const issues = useMemo(() => checkMap(layout, meta), [layout, meta]);
  const pools = useMemo(() => planPools(layout, meta), [layout, meta]);
  const players = useMemo(() => resolvePlayers(layout, meta), [layout, meta]);
  const errors = issues.filter((i) => i.level === 'error');
  const warnings = issues.filter((i) => i.level === 'warning');
  const empty = layout.hexes.length === 0;

  const download = () => {
    if (empty) return showToast('Add a hex before downloading.');
    if (errors.length) {
      setPanel('issues');
      return showToast(`Fix ${plural(errors.length, 'problem')} before downloading.`);
    }
    const name = fileNameFor(meta.name);
    const url = URL.createObjectURL(new Blob([mapFileText(layout, meta)], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 2000);
    setDirty(false);
    showToast(`Downloaded ${name}`);
  };

  const setM = (patch: Partial<Meta>) => {
    setMeta((m) => ({ ...m, ...patch }));
    setDirty(true);
  };

  // ---- what is drawn
  // A piece (or a whole selection) that has been picked up and moved is drawn under the pointer, not where it was.
  const lifted = drag && drag.moved && drag.id !== null && !drag.shift ? drag : null;
  const liftedKind = lifted?.kind ?? null;
  const liftedId = lifted?.id ?? null;
  const liftedGroup = lifted?.group ?? null;
  const liftedIds = useMemo<ReadonlySet<number> | null>(() => (liftedKind === 'hex' && liftedId !== null ? (liftedGroup ?? new Set([liftedId])) : null), [liftedKind, liftedId, liftedGroup]);
  const liftedPortId = liftedKind === 'port' ? liftedId : null;
  const liftedHexes = useMemo(() => (liftedIds ? layout.hexes.filter((h) => liftedIds.has(h.id)) : []), [layout, liftedIds]);
  const primary = useMemo(() => liftedHexes.find((h) => h.id === liftedId), [liftedHexes, liftedId]);

  // The sea's contents are rebuilt only when the map, the selection or the lifted piece changes, not on every frame of a pan,
  // a zoom or a drag; on a map of hundreds of hexes that is most of the cost of moving round it.
  const world = useMemo(() => {
    const gone = liftedHexes.length ? new Set(liftedHexes.map((h) => cellKey(h.q, h.r))) : null;
    const hexTiles = liftedIds ? layout.hexes.filter((h) => !liftedIds.has(h.id)) : layout.hexes;
    const portTiles = layout.ports.filter((p) => p.id !== liftedPortId && !(gone && gone.has(cellKey(p.q, p.r))));
    return (
      <>
        <Shore hexes={hexTiles} />
        {hexTiles.map((h) => (
          <HexTile key={h.id} hex={h} selected={selHexes.has(h.id)} onDown={onHexDown} />
        ))}
        {portTiles.map((p) => (
          <PortTile key={p.id} port={p} selected={selPort === p.id} onDown={onPortDown} />
        ))}
      </>
    );
  }, [layout, liftedIds, liftedHexes, liftedPortId, selHexes, selPort, onHexDown, onPortDown]);

  const showGrid = meta.seaGrid || (drag !== null && drag.kind === 'hex');
  const view0 = { x: -view.x / view.k, y: -view.y / view.k, w: size.w / view.k, h: size.h / view.k };
  const ghostLive = drag !== null && (drag.id === null || lifted !== null);
  const ghostBad = drag !== null && (drag.target.t === 'none' || (drag.target.t === 'cell' && !drag.target.ok) || (drag.target.t === 'bar' && drag.id === null));
  const trash = ghostLive && drag!.id !== null && drag!.target.t === 'bar';
  const gridW = hexCenter(1, 0).x; // the width of a hex

  // Where the lifted hexes were, as dashes.
  const liftedOutline = useMemo(
    () =>
      liftedHexes.map((h) => {
        const c = hexCenter(h.q, h.r);
        return <polygon key={h.id} points={hexPoints(c.x, c.y, S * 0.93)} fill="rgba(255,255,255,0.1)" stroke="#fff" strokeOpacity={0.5} strokeWidth={3} strokeDasharray="8 8" pointerEvents="none" />;
      }),
    [liftedHexes],
  );
  // Where the dragged hex, or each of a dragged group, would land.
  const tgt = drag && drag.kind === 'hex' && drag.target.t === 'cell' ? drag.target : null;
  const tgtQ = tgt?.q;
  const tgtR = tgt?.r;
  const tgtOk = tgt?.ok;
  const landing = useMemo(() => {
    if (tgtQ === undefined || tgtR === undefined) return null;
    const cells = primary ? liftedHexes.map((h) => ({ q: h.q + tgtQ - primary.q, r: h.r + tgtR - primary.r })) : [{ q: tgtQ, r: tgtR }];
    return cells.map((c) => {
      const p = hexCenter(c.q, c.r);
      return (
        <polygon
          key={`${c.q},${c.r}`}
          points={hexPoints(p.x, p.y, S * 0.95)}
          fill={tgtOk ? 'rgba(255,255,255,0.3)' : 'rgba(216,50,43,0.35)'}
          stroke={tgtOk ? '#fff' : '#ff8a80'}
          strokeWidth={4}
          strokeDasharray="10 6"
          pointerEvents="none"
        />
      );
    });
  }, [tgtQ, tgtR, tgtOk, primary, liftedHexes]);
  // The lifted hexes (and the harbours on them) as they follow the pointer, laid out round the one that was grabbed.
  const ghostBody = useMemo(() => {
    if (!primary) return null;
    const pc = hexCenter(primary.q, primary.r);
    const cells = new Set(liftedHexes.map((h) => cellKey(h.q, h.r)));
    return (
      <>
        {liftedHexes.map((h) => {
          const c = hexCenter(h.q, h.r);
          return (
            <g key={h.id} transform={`translate(${c.x - pc.x} ${c.y - pc.y})`}>
              <HexShape hex={h} uid="g" />
            </g>
          );
        })}
        {layout.ports
          .filter((p) => cells.has(cellKey(p.q, p.r)))
          .map((p) => {
            const c = hexCenter(p.q, p.r);
            const pl = portLayout(0, 0, p.side);
            return (
              <g key={p.id} transform={`translate(${c.x - pc.x} ${c.y - pc.y})`}>
                <Piers sx={pl.sx} sy={pl.sy} v1={pl.v1} v2={pl.v2} />
                <g transform={`translate(${pl.sx} ${pl.sy})`}>
                  <Ship kind={p.kind} uid="g" />
                </g>
              </g>
            );
          })}
      </>
    );
  }, [primary, liftedHexes, layout.ports]);

  // The brush outline, and the copy being aimed (red where it would not fit).
  const brushing = (tool === 'paint' || tool === 'erase') && hover !== null;
  const brushOutline = useMemo(() => {
    if (!brushing || !hover) return null;
    const paint = tool === 'paint';
    return brushCells(hover, brushSize)
      .filter((c) => inRange(c.q, c.r))
      .map((c) => {
        const p = hexCenter(c.q, c.r);
        return <polygon key={`${c.q},${c.r}`} points={hexPoints(p.x, p.y, S * 0.95)} fill={paint ? 'rgba(255,255,255,0.22)' : 'rgba(216,50,43,0.3)'} stroke={paint ? '#fff' : '#ff8a80'} strokeWidth={3} pointerEvents="none" />;
      });
  }, [brushing, hover, tool, brushSize]);
  const stamp = useMemo(() => {
    if (tool !== 'paste' || !clip || !hover) return null;
    const ok = clipProblem(layout, clip, hover) === null;
    return (
      <g opacity={ok ? 0.75 : 0.45} pointerEvents="none">
        {clip.hexes.map((h) => {
          const c = hexCenter(hover.q + h.dq, hover.r + h.dr);
          return (
            <g key={`${h.dq},${h.dr}`} transform={`translate(${c.x} ${c.y})`}>
              <HexShape hex={h} uid="w" />
              {!ok && <polygon points={hexPoints(0, 0, S * 0.95)} fill="rgba(216,50,43,0.35)" stroke="#ff8a80" strokeWidth={4} strokeDasharray="10 6" />}
            </g>
          );
        })}
        {ok &&
          clip.ports.map((p) => {
            const pl = portLayout(hover.q + p.dq, hover.r + p.dr, p.side);
            return (
              <g key={`${p.dq},${p.dr},${p.side}`}>
                <Piers sx={pl.sx} sy={pl.sy} v1={pl.v1} v2={pl.v2} />
                <g transform={`translate(${pl.sx} ${pl.sy})`}>
                  <Ship kind={p.kind} uid="w" />
                </g>
              </g>
            );
          })}
      </g>
    );
  }, [tool, clip, hover, layout]);

  const nSel = selHexes.size;
  const mistOn = nSel > 0 && layout.hexes.every((h) => !selHexes.has(h.id) || h.mist);

  return (
    <div
      className={`map-editor${drag?.moved || (drag && drag.id === null) ? ' me-dragging' : ''}`}
      data-tool={tool}
      onDragOver={(e) => e.dataTransfer.types.includes('Files') && e.preventDefault()}
      onDrop={onDrop}
    >
      <div className="me-sea" ref={canvasRef}>
        <svg className="me-canvas" role="application" aria-label="Map canvas" onPointerDown={panDown} onPointerMove={panMove} onPointerUp={panUp} onPointerCancel={panUp} onPointerLeave={panLeave}>
          <PieceDefs uid="w" />
          <pattern id="me-grid" patternUnits="userSpaceOnUse" width={gridW} height={3 * S}>
            {[
              [0, 0],
              [gridW, 0],
              [gridW / 2, 1.5 * S],
              [0, 3 * S],
              [gridW, 3 * S],
            ].map(([x, y], i) => (
              <polygon key={i} points={hexPoints(x, y, S)} fill="none" stroke="#7fc0ee" strokeWidth={1.4} />
            ))}
          </pattern>
          <g transform={`translate(${view.x} ${view.y}) scale(${view.k})`}>
            {showGrid && <rect x={view0.x} y={view0.y} width={view0.w} height={view0.h} fill="url(#me-grid)" opacity={meta.seaGrid ? 0.55 : 0.28} pointerEvents="none" />}
            {world}

            {/* where a dragged piece would land */}
            {ghostLive && drag!.kind === 'hex' && liftedOutline}
            {landing}
            {ghostLive && drag!.kind === 'port' && (
              <PortDots
                spots={spotsFor(layout, drag!.id)}
                active={drag!.target.t === 'edge' ? `${drag!.target.q},${drag!.target.r},${drag!.target.side}` : null}
              />
            )}
            {drag && drag.kind === 'port' && drag.target.t === 'edge' && (() => {
              const p = portLayout(drag.target.q, drag.target.r, drag.target.side);
              return (
                <g opacity={0.7} pointerEvents="none">
                  <Piers sx={p.sx} sy={p.sy} v1={p.v1} v2={p.v2} />
                  <g transform={`translate(${p.sx} ${p.sy})`}>
                    <Ship kind={drag.port.kind} uid="w" />
                  </g>
                </g>
              );
            })()}
            {brushOutline}
            {stamp}
          </g>
        </svg>

        {empty && !drag && tool === 'move' && (
          <div className="me-empty" aria-hidden="true">
            <p>Drag a piece from the bar onto the sea to start,</p>
            <p>or pick Paint on the left to draw a whole island,</p>
            <p>or import a map file to edit.</p>
          </div>
        )}

        {marquee && <div className="me-marquee" style={{ left: Math.min(marquee.x0, marquee.x1), top: Math.min(marquee.y0, marquee.y1), width: Math.abs(marquee.x1 - marquee.x0), height: Math.abs(marquee.y1 - marquee.y0) }} />}

        <div className="me-dock">
          {/* the tools: what the left mouse button does on the sea */}
          <div className="me-tools" role="toolbar" aria-label="Tools">
            {TOOLS.map((t) => (
              <button key={t.id} className={`me-pill me-tool${tool === t.id ? ' me-pill--on' : ''}`} onClick={() => setTool(t.id)} aria-pressed={tool === t.id} title={`${t.title} (${t.key})`}>
                {t.label}
              </button>
            ))}
            <button className={`me-pill me-tool${tool === 'paste' ? ' me-pill--on' : ''}`} onClick={() => (tool === 'paste' ? setTool('move') : startPaste())} disabled={!clip} aria-pressed={tool === 'paste'} title="Stamp the copied hexes down as many times as you like (Ctrl+V)">
              Paste
            </button>
            {(tool === 'paint' || tool === 'erase') && (
              <div className="me-tool-opts">
                <div className="me-row">
                  <span>Brush size</span>
                  <button className="me-step" onClick={() => setBrushSize((n) => Math.max(MIN_BRUSH, n - 1))} disabled={brushSize <= MIN_BRUSH} aria-label="Smaller brush" title="Smaller brush ([)">
                    −
                  </button>
                  <strong aria-live="polite">{brushSize}</strong>
                  <button className="me-step" onClick={() => setBrushSize((n) => Math.min(MAX_BRUSH, n + 1))} disabled={brushSize >= MAX_BRUSH} aria-label="Bigger brush" title="Bigger brush (])">
                    +
                  </button>
                </div>
                {tool === 'paint' ? (
                  <>
                    <p className="me-small">
                      Painting with <strong>{pieceName(brushPiece)}</strong>. Click another piece on the bar to change it.
                    </p>
                    <label className="me-check">
                      <input type="checkbox" checked={recolor} onChange={(e) => setRecolor(e.target.checked)} />
                      Also repaint hexes already there
                    </label>
                  </>
                ) : (
                  <p className="me-small">Drag over hexes to take them away. One stroke is one undo.</p>
                )}
              </div>
            )}
            <select
              className="me-select"
              aria-label="Select all hexes of a kind"
              value=""
              disabled={empty}
              onChange={(e) => {
                selectWhere(e.target.value);
                e.currentTarget.blur();
              }}
            >
              <option value="" disabled>
                Select all…
              </option>
              <option value="all">Every hex</option>
              {HEX_PIECES.map((t) => (
                <option key={t.piece} value={t.piece === 'wild' ? 'wild' : t.piece}>
                  {pieceName(t.piece)} hexes
                </option>
              ))}
              <option value="mist">Hexes under mist</option>
            </select>
          </div>

          {/* what can be done with the selection (or, while stamping, with the copy) */}
          {(nSel > 0 || selPort !== null || tool === 'paste') && (
            <div className="me-selbar" role="toolbar" aria-label={tool === 'paste' ? 'Copy' : 'Selection'}>
              {tool === 'paste' && clip ? (
                <>
                  <span className="me-selinfo">Stamping {plural(clip.hexes.length, 'hex', 'hexes')}: click to place</span>
                  {OPS.map((o) => (
                    <button key={o.op} className="me-pill me-icon" onClick={() => transform(o.op)} aria-label={o.label} title={`${o.label} (${o.key})`}>
                      {o.glyph}
                    </button>
                  ))}
                  <button className="me-pill" onClick={() => setTool('move')}>
                    Done
                  </button>
                </>
              ) : selPort !== null ? (
                <>
                  <span className="me-selinfo">Port selected</span>
                  <button className="me-pill" onClick={removeSelected} title="Delete (Del)">
                    Delete
                  </button>
                </>
              ) : (
                <>
                  <span className="me-selinfo">{plural(nSel, 'hex', 'hexes')} selected</span>
                  <select
                    className="me-select"
                    aria-label="Set the terrain of the selection"
                    value=""
                    onChange={(e) => {
                      applyTerrain(e.target.value);
                      e.currentTarget.blur();
                    }}
                  >
                    <option value="" disabled>
                      Set terrain…
                    </option>
                    {HEX_PIECES.map((t) => (
                      <option key={t.piece} value={t.piece}>
                        {pieceName(t.piece)}
                      </option>
                    ))}
                  </select>
                  <button className={`me-pill${mistOn ? ' me-pill--on' : ''}`} onClick={toggleMist} aria-pressed={mistOn} title="Mist: the hexes start face down in the game, and a road that reaches one turns it over (M)">
                    Mist
                  </button>
                  <button className="me-pill" onClick={() => copySelection(false)} title="Copy (Ctrl+C)">
                    Copy
                  </button>
                  <button className="me-pill" onClick={() => copySelection(true)} title="Cut (Ctrl+X)">
                    Cut
                  </button>
                  {clip && (
                    <button className="me-pill" onClick={startPaste} title="Paste (Ctrl+V)">
                      Paste
                    </button>
                  )}
                  {OPS.map((o) => (
                    <button key={o.op} className="me-pill me-icon" onClick={() => transform(o.op)} aria-label={o.label} title={`${o.label} (${o.key})`}>
                      {o.glyph}
                    </button>
                  ))}
                  <button className="me-pill" onClick={removeSelected} title="Delete (Del)">
                    Delete
                  </button>
                  <button className="me-pill me-icon" onClick={clearSel} aria-label="Clear the selection" title="Clear the selection (Esc)">
                    ×
                  </button>
                </>
              )}
            </div>
          )}

        </div>

        <div className="me-zoom">
          <button className="me-pill" onClick={() => zoomBy(1.25)} aria-label="Zoom in" title="Zoom in">
            +
          </button>
          <button className="me-pill" onClick={() => zoomBy(0.8)} aria-label="Zoom out" title="Zoom out">
            −
          </button>
          <button className="me-pill" onClick={() => fit(layout)} aria-label="Fit the map to the screen" title="Fit the map to the screen">
            Fit
          </button>
        </div>
        {toast && (
          <div className="me-toast" role="status">
            {toast}
          </div>
        )}
      </div>

      {/* top: back, name and actions */}
      <header className="me-top" ref={topRef}>
        <a className="changelog-back" href="/" onClick={linkClick(leave)}>
          <span aria-hidden="true">←</span> Home
        </a>
        <input
          className="me-name"
          type="text"
          value={meta.name}
          maxLength={MAX_NAME_CHARS}
          onChange={(e) => setM({ name: e.target.value })}
          aria-label="Map name"
          placeholder="Map name"
          spellCheck={false}
        />
        <div className="me-actions">
          <button className="me-pill" onClick={undo} disabled={!past.length} aria-label="Undo" title="Undo (Ctrl+Z)">
            ↶
          </button>
          <button className="me-pill" onClick={redo} disabled={!future.length} aria-label="Redo" title="Redo (Ctrl+Shift+Z)">
            ↷
          </button>
          <button className="me-pill" onClick={() => fileRef.current?.click()} title="Open a map file to edit">
            Import
          </button>
          <button className={`me-pill${panel === 'settings' ? ' me-pill--on' : ''}`} onClick={() => setPanel(panel === 'settings' ? null : 'settings')} aria-expanded={panel === 'settings'}>
            Settings
          </button>
          {!empty && (
            <button
              className={`me-pill me-status ${errors.length ? 'me-status--bad' : warnings.length ? 'me-status--warn' : 'me-status--ok'}${panel === 'issues' ? ' me-pill--on' : ''}`}
              onClick={() => setPanel(panel === 'issues' ? null : 'issues')}
              aria-expanded={panel === 'issues'}
            >
              {errors.length ? plural(errors.length, 'problem') : warnings.length ? plural(warnings.length, 'note') : '✓ Ready'}
            </button>
          )}
          <button className="me-pill me-download" onClick={download} disabled={empty} title={empty ? 'Add a hex first' : 'Download the map as a JSON file'}>
            Download
          </button>
        </div>
        <input ref={fileRef} type="file" accept=".json,application/json" hidden onChange={onPick} />
      </header>

      {panel === 'settings' && (
        <section className="me-panel" aria-label="Map settings">
          <h2>Map settings</h2>
          <label htmlFor="me-author">Author</label>
          <input id="me-author" type="text" value={meta.author} maxLength={MAX_NAME_CHARS} onChange={(e) => setM({ author: e.target.value })} placeholder="Optional" />

          <label>Players</label>
          <label className="me-check">
            <input type="checkbox" checked={meta.playersAuto} onChange={(e) => setM(e.target.checked ? { playersAuto: true } : { playersAuto: false, playersMin: players.min, playersMax: players.max })} />
            Fit to the size of the map
          </label>
          {meta.playersAuto ? (
            <p className="muted me-small">
              {players.min} to {players.max} players.
            </p>
          )
          : (
            <div className="me-row">
              <select aria-label="Fewest players" value={meta.playersMin} onChange={(e) => setM({ playersMin: +e.target.value })}>
                {PLAYER_COUNTS.map((n) => (
                  <option key={n}>{n}</option>
                ))}
              </select>
              <span>to</span>
              <select aria-label="Most players" value={meta.playersMax} onChange={(e) => setM({ playersMax: +e.target.value })}>
                {PLAYER_COUNTS.map((n) => (
                  <option key={n}>{n}</option>
                ))}
              </select>
              <span>players</span>
            </div>
          )}

          <label>Deserts among the striped hexes</label>
          <div className="me-row">
            <button className="small" onClick={() => setM({ randomDeserts: Math.max(0, pools.deserts - 1) })} disabled={pools.wildHexes === 0 || pools.deserts <= 0} aria-label="One fewer desert">
              −
            </button>
            <strong aria-live="polite">{pools.deserts}</strong>
            <button className="small" onClick={() => setM({ randomDeserts: Math.min(maxRandomDeserts(layout), pools.deserts + 1) })} disabled={pools.wildHexes === 0 || pools.deserts >= maxRandomDeserts(layout)} aria-label="One more desert">
              +
            </button>
            <button className={`small${meta.randomDeserts === null ? ' on' : ''}`} onClick={() => setM({ randomDeserts: null })} disabled={meta.randomDeserts === null}>
              Auto
            </button>
          </div>
          <p className="muted me-small">
            {pools.wildHexes === 0
              ? 'No striped hexes on the map yet.'
              : `Of ${plural(pools.wildHexes, 'striped hex', 'striped hexes')}, ${pools.deserts} ${pools.deserts === 1 ? 'is' : 'are'} dealt as ${pools.deserts === 1 ? 'a desert' : 'deserts'}; the rest are shared out evenly between the five resources. Placed deserts are always deserts.`}
          </p>

          <label className="me-check">
            <input type="checkbox" checked={meta.seaGrid} onChange={(e) => setM({ seaGrid: e.target.checked })} />
            Draw a faint hex grid across the sea in games
          </label>
          <div className="me-panel-actions">
            <button className="small" onClick={clearAll} disabled={empty}>
              Clear the map
            </button>
            <button className="small primary" onClick={() => setPanel(null)}>
              Done
            </button>
          </div>
        </section>
      )}

      {panel === 'issues' && (
        <section className="me-panel" aria-label="Problems with the map">
          <h2>{errors.length ? 'Fix these to download' : 'The map'}</h2>
          {issues.length === 0 && <p className="muted">No problems. The map is ready to download.</p>}
          <ul className="me-issues">
            {[...errors, ...warnings].map((i, n) => (
              <li key={n} className={`me-issue me-issue--${i.level}`}>
                {i.text}
              </li>
            ))}
          </ul>
          {warnings.length > 0 && !errors.length && <p className="muted me-small">Notes don't stop a download; they are things the game would also mention.</p>}
        </section>
      )}

      {notice && (
        <div className={`me-notice me-notice--${notice.tone}`} role={notice.tone === 'error' ? 'alert' : 'status'}>
          <button className="me-notice-x" onClick={() => setNotice(null)} aria-label="Dismiss">
            ×
          </button>
          <strong>{notice.title}</strong>
          <ul>
            {notice.lines.map((l, i) => (
              <li key={i}>{l}</li>
            ))}
          </ul>
        </div>
      )}

      {/* bottom: the pieces */}
      <footer className={`me-bar${trash ? ' me-bar--trash' : ''}`} ref={barRef}>
        <div className="me-tiles">
          {TILES.map((t) => (
            <div
              key={t.piece}
              className={`me-tile${tool === 'paint' && brushPiece === t.piece ? ' me-tile--brush' : ''}`}
              role="button"
              tabIndex={0}
              aria-label={`${t.label}`}
              aria-pressed={tool === 'paint' && t.piece !== 'port' ? brushPiece === t.piece : undefined}
              onPointerDown={(e) => onTileDown(e, t.piece)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  useTile(t.piece);
                }
              }}
            >
              <TileArt piece={t.piece} />
              <span className="me-tile-label">{t.label}</span>
            </div>
          ))}
        </div>
        <p className="me-count" aria-live="polite">
          {trash ? 'Drop here to remove' : `${plural(layout.hexes.length, 'hex', 'hexes')} · ${plural(layout.ports.length, 'port')}`}
          {!trash && !empty && <span className="me-count-hint"> · drag a piece back here to remove it</span>}
        </p>
      </footer>

      {/* the piece under the pointer */}
      {ghostLive && drag && (
        <svg className={`me-ghost${ghostBad ? ' me-ghost--bad' : ''}${trash ? ' me-ghost--trash' : ''}${liftedHexes.length > 40 ? ' me-ghost--big' : ''}`} aria-hidden="true">
          <PieceDefs uid="g" />
          <g transform={`translate(${drag.x} ${drag.y}) scale(${view.k})`}>{drag.kind === 'hex' ? (ghostBody ?? <HexShape hex={drag.hex} uid="g" />) : <Ship kind={drag.port.kind} uid="g" />}</g>
        </svg>
      )}
    </div>
  );
}
