// Tests for src/mapEdit.ts: the map editor's brush, group moves, flips and turns, and copy/paste.
//
//   node scripts/map-edit-test.mjs        (from web/)
//
// mapEdit.ts imports mapModel.ts, which imports its neighbours without a file extension, so (like ui-test.mjs) the
// two are bundled with Vite's server-side build first; nothing here is a dependency the app doesn't already have.
import { build } from 'vite';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import test from 'node:test';
import assert from 'node:assert/strict';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const result = await build({
  root,
  configFile: false,
  logLevel: 'silent',
  build: {
    ssr: true,
    write: false,
    rollupOptions: { input: { mapEdit: resolve(root, 'src/mapEdit.ts'), mapModel: resolve(root, 'src/mapModel.ts'), terrainSpecs: resolve(root, 'src/terrainSpecs.ts') }, output: { format: 'es', entryFileNames: '[name].mjs', chunkFileNames: '[name]-[hash].mjs' } },
  },
});
const outputs = (Array.isArray(result) ? result[0] : result).output;
const dir = resolve(root, 'node_modules/.cache/map-edit-test');
mkdirSync(dir, { recursive: true });
for (const o of outputs) if (o.type === 'chunk') writeFileSync(resolve(dir, o.fileName), o.code);

const E = await import(pathToFileURL(resolve(dir, 'mapEdit.mjs')).href);
const M = await import(pathToFileURL(resolve(dir, 'mapModel.mjs')).href);
const T = await import(pathToFileURL(resolve(dir, 'terrainSpecs.mjs')).href);
const { STEPS, hexDistance, cellKey } = M;

const hex = (id, q, r, extra = {}) => ({ id, q, r, terrain: null, number: null, ...extra });
const layoutOf = (cells, ports = []) => ({ hexes: cells.map(([q, r], i) => hex(i + 1, q, r)), ports });
const port = (id, q, r, side, kind = null) => ({ id, q, r, side, kind });
const ids = (...n) => new Set(n);
const counter = (from = 100) => {
  let n = from;
  return () => n++;
};
const keys = (l) => l.hexes.map((h) => cellKey(h.q, h.r)).sort();
const OPS = ['mirrorH', 'mirrorV', 'rotCW', 'rotCCW'];

// --------------------------------------------------------------------------------------------------- brush

test('a brush of size n covers 3n(n-1)+1 cells, all within n-1 of the middle, none twice', () => {
  for (let n = 1; n <= E.MAX_BRUSH; n++) {
    const cells = E.brushCells({ q: 3, r: -2 }, n);
    assert.equal(cells.length, 3 * n * (n - 1) + 1);
    assert.equal(new Set(cells.map((c) => cellKey(c.q, c.r))).size, cells.length);
    for (const c of cells) assert.ok(hexDistance(c, { q: 3, r: -2 }) <= n - 1);
  }
});

test('the brush size is kept within its limits', () => {
  assert.equal(E.brushCells({ q: 0, r: 0 }, 0).length, 1);
  assert.equal(E.brushCells({ q: 0, r: 0 }, 99).length, 3 * E.MAX_BRUSH * (E.MAX_BRUSH - 1) + 1);
});

test('a stroke across the sea touches every cell on the way, in order, with no repeats', () => {
  const a = M.hexCenter(0, 0);
  const b = M.hexCenter(5, 0);
  const cells = E.cellsAlong(a.x, a.y, b.x, b.y);
  assert.deepEqual(cells.map((c) => c.q), [0, 1, 2, 3, 4, 5]);
  assert.ok(cells.every((c) => c.r === 0));
  assert.equal(E.cellsAlong(a.x, a.y, a.x, a.y).length, 1);
});

test('painting fills only the empty cells and leaves the hexes already there alone', () => {
  const l = { hexes: [hex(1, 0, 0, { terrain: 'forest' })], ports: [] };
  const r = E.paintCells(l, E.brushCells({ q: 0, r: 0 }, 2), 'hills', false, counter());
  assert.equal(r.added, 6);
  assert.equal(r.recolored, 0);
  assert.equal(r.layout.hexes.length, 7);
  assert.equal(r.layout.hexes[0], l.hexes[0]); // the very same object: untouched
  assert.equal(r.layout.hexes.filter((h) => h.terrain === 'hills').length, 6);
  assert.deepEqual(r.layout.hexes.slice(1).map((h) => h.id), [100, 101, 102, 103, 104, 105]);
});

test('painting over what is already painted changes nothing, and gives back the same layout', () => {
  const l = layoutOf([[0, 0]]);
  const once = E.paintCells(l, E.brushCells({ q: 0, r: 0 }, 2), null, false, counter()).layout;
  const twice = E.paintCells(once, E.brushCells({ q: 0, r: 0 }, 2), null, false, counter());
  assert.equal(twice.layout, once);
  assert.equal(twice.added, 0);
});

test('with recolor, hexes under the brush take the new terrain, and a desert loses its number', () => {
  const l = { hexes: [hex(1, 0, 0, { terrain: 'forest', number: 8 }), hex(2, 1, 0, { terrain: 'desert' }), hex(3, 5, 5, { terrain: 'forest' })], ports: [] };
  const r = E.paintCells(l, E.brushCells({ q: 0, r: 0 }, 2), 'desert', true, counter());
  assert.equal(r.recolored, 1);
  assert.equal(r.layout.hexes[0].terrain, 'desert');
  assert.equal(r.layout.hexes[0].number, null);
  assert.equal(r.layout.hexes[2], l.hexes[2]); // outside the brush
});

test('painting stops at the most hexes a map may have', () => {
  const full = { hexes: Array.from({ length: M.MAX_HEXES - 2 }, (_, i) => hex(i + 1, i % 50, Math.floor(i / 50) + 20)), ports: [] };
  const r = E.paintCells(full, E.brushCells({ q: 0, r: 0 }, 3), null, false, counter(1000));
  assert.equal(r.added, 2);
  assert.equal(r.layout.hexes.length, M.MAX_HEXES);
  assert.ok(r.capped);
});

test('painting never goes outside the coordinate range', () => {
  const r = E.paintCells({ hexes: [], ports: [] }, E.brushCells({ q: M.MAX_COORD, r: 0 }, 2), null, false, counter());
  assert.ok(r.layout.hexes.every((h) => M.inRange(h.q, h.r)));
  assert.ok(r.added < 7);
});

test('erasing removes the hexes under the brush and the harbours standing on them, and no others', () => {
  const l = layoutOf([[0, 0], [1, 0], [2, 0], [3, 0]], [port(1, 1, 0, 5), port(2, 3, 0, 0)]);
  const r = E.eraseCells(l, [{ q: 0, r: 0 }, { q: 1, r: 0 }, { q: 9, r: 9 }]);
  assert.equal(r.removed, 2);
  assert.deepEqual(keys(r.layout), ['2,0', '3,0']);
  assert.deepEqual(r.layout.ports.map((p) => p.id), [2]);
  assert.equal(E.eraseCells(l, [{ q: 9, r: 9 }]).layout, l);
});

// ------------------------------------------------------------------------------------------ bulk edits, selecting

test('setting a terrain changes only the chosen hexes; a desert drops its number; no change gives the same layout', () => {
  const l = { hexes: [hex(1, 0, 0, { terrain: 'forest', number: 6 }), hex(2, 1, 0), hex(3, 2, 0, { terrain: 'gold' })], ports: [] };
  const r = E.setTerrainOf(l, ids(1, 2), 'desert');
  assert.deepEqual(r.hexes.map((h) => h.terrain), ['desert', 'desert', 'gold']);
  assert.equal(r.hexes[0].number, null);
  assert.equal(r.hexes[2], l.hexes[2]);
  assert.equal(E.setTerrainOf(r, ids(1, 2), 'desert'), r);
  assert.deepEqual(E.setTerrainOf(l, ids(2), null).hexes[1].terrain, null);
});

test('mist goes on for the whole selection unless it is all misted already, and then it goes off', () => {
  const l = { hexes: [hex(1, 0, 0, { mist: true }), hex(2, 1, 0), hex(3, 2, 0)], ports: [] };
  const on = E.toggleMistOf(l, ids(1, 2));
  assert.deepEqual(on.hexes.map((h) => !!h.mist), [true, true, false]);
  const off = E.toggleMistOf(on, ids(1, 2));
  assert.deepEqual(off.hexes.map((h) => !!h.mist), [false, false, false]);
  assert.ok(!('mist' in off.hexes[0])); // the key is gone, not false
  assert.equal(E.toggleMistOf(l, ids()), l);
});

test('selecting by a rule and by a rectangle', () => {
  const l = { hexes: [hex(1, 0, 0, { terrain: 'forest' }), hex(2, 1, 0), hex(3, 2, 0, { terrain: 'forest' }), hex(4, 0, 4)], ports: [] };
  assert.deepEqual([...E.idsWhere(l, (h) => h.terrain === 'forest')], [1, 3]);
  const a = M.hexCenter(-0.5, -0.5);
  const b = M.hexCenter(1.2, 0.5);
  assert.deepEqual([...E.idsInRect(l, b.x, b.y, a.x, a.y)].sort(), [1, 2]); // corners in either order
});

// ----------------------------------------------------------------------------------- flips, turns and moving groups

test('every operation sends each direction to the direction its side number says', () => {
  for (const op of OPS) {
    STEPS.forEach(([dq, dr], side) => {
      const [a, b] = E.mapCell(op, dq, dr);
      const [eq, er] = STEPS[E.mapSide(op, side)];
      assert.deepEqual([a, b], [eq, er], `${op} side ${side}`);
    });
  }
});

test('operations keep distances, turn six times to the start, and flip twice to the start', () => {
  const pts = [[0, 0], [3, -1], [-2, 4], [5, 2], [-4, -3]];
  for (const op of OPS) {
    for (const [q, r] of pts) {
      const [a, b] = E.mapCell(op, q, r);
      assert.equal(hexDistance({ q: a, r: b }, { q: 0, r: 0 }), hexDistance({ q, r }, { q: 0, r: 0 }), `${op} distance`);
      assert.ok(!Object.is(a, -0) && !Object.is(b, -0), `${op} gave -0`);
    }
  }
  for (const [q, r] of pts) {
    let p = [q, r];
    for (let i = 0; i < 6; i++) p = E.mapCell('rotCW', p[0], p[1]);
    assert.deepEqual(p, [q, r]);
    for (const op of ['mirrorH', 'mirrorV']) assert.deepEqual(E.mapCell(op, ...E.mapCell(op, q, r)), [q, r]);
    assert.deepEqual(E.mapCell('rotCCW', ...E.mapCell('rotCW', q, r)), [q, r]);
    assert.deepEqual(E.mapCell('rotCW', ...E.mapCell('rotCW', ...E.mapCell('rotCW', q, r))), E.mapCell('mirrorH', ...E.mapCell('mirrorV', q, r))); // 180 degrees
  }
});

test('flipping left and right mirrors the picture on screen; turning clockwise takes east to south-east', () => {
  const here = M.hexCenter(2, 1);
  const [hq, hr] = E.mapCell('mirrorH', 2, 1);
  const across = M.hexCenter(hq, hr);
  assert.ok(Math.abs(across.x + here.x) < 1e-9 && Math.abs(across.y - here.y) < 1e-9);
  const [vq, vr] = E.mapCell('mirrorV', 2, 1);
  const above = M.hexCenter(vq, vr);
  assert.ok(Math.abs(above.x - here.x) < 1e-9 && Math.abs(above.y + here.y) < 1e-9);
  assert.deepEqual(E.mapCell('rotCW', 1, 0), STEPS[1]);
  assert.deepEqual(E.mapCell('rotCCW', 1, 0), STEPS[5]);
});

test('moving a group takes its harbours along and leaves the rest', () => {
  const l = layoutOf([[0, 0], [1, 0], [5, 5]], [port(1, 0, 0, 3), port(2, 5, 5, 0)]);
  const r = E.relocate(l, ids(1, 2), E.translateBy(0, 3));
  assert.ok(r.ok);
  assert.deepEqual(keys(r.layout), ['0,3', '1,3', '5,5']);
  assert.deepEqual(r.layout.ports.map((p) => [p.id, p.q, p.r, p.side]), [[1, 0, 3, 3], [2, 5, 5, 0]]);
});

test('a group may move onto the cells it just left, but not onto other hexes or off the map', () => {
  const l = layoutOf([[0, 0], [1, 0], [2, 0]]);
  const slide = E.relocate(l, ids(1, 2, 3), E.translateBy(1, 0)); // each lands on a cell another one of the group just left
  assert.ok(slide.ok);
  assert.deepEqual(keys(slide.layout), ['1,0', '2,0', '3,0']);
  const blocked = E.relocate(l, ids(1, 2), E.translateBy(1, 0)); // hex 2 would land on hex 3, which stays
  assert.ok(!blocked.ok);
  assert.ok(/on top of/.test(blocked.reason));
  const edge = E.relocate(layoutOf([[M.MAX_COORD, 0]]), ids(1), E.translateBy(1, 0));
  assert.ok(!edge.ok);
  assert.ok(/edge/.test(edge.reason));
  assert.ok(E.fits(l, ids(1, 2), E.translateBy(0, 1)));
  assert.ok(!E.fits(l, ids(1, 2), E.translateBy(1, 0)));
});

test('a move that changes nothing gives back the very same layout', () => {
  const l = layoutOf([[0, 0], [1, 0]], [port(1, 0, 0, 3)]);
  const r = E.relocate(l, ids(1, 2), E.translateBy(0, 0));
  assert.ok(r.ok);
  assert.equal(r.layout, l);
});

test('a harbour left off the coast by a move is dropped and counted', () => {
  // the harbour on the west side of (1,0) faces (0,0); moving the far hex onto (0,0) covers that edge
  const l = layoutOf([[1, 0], [5, 0]], [port(1, 1, 0, 3)]);
  const r = E.relocate(l, ids(2), E.translateBy(-5, 0));
  assert.ok(r.ok);
  assert.equal(r.removedPorts, 1);
  assert.equal(r.layout.ports.length, 0);
});

test('turning an island about its middle keeps every harbour on the same stretch of its coast', () => {
  // a ring of six round a middle hex, a harbour facing outward from the east one
  const cells = [[0, 0], ...STEPS];
  const l = layoutOf(cells, [port(1, 1, 0, 0)]);
  const pivot = E.pivotOf(l.hexes);
  assert.deepEqual(pivot, { q: 0, r: 0 });
  for (const op of OPS) {
    const r = E.relocate(l, new Set(l.hexes.map((h) => h.id)), E.aroundPivot(op, pivot), (s) => E.mapSide(op, s));
    assert.ok(r.ok);
    assert.equal(r.layout.ports.length, 1, `${op} kept the harbour`);
    const p = r.layout.ports[0];
    const [dq, dr] = E.mapCell(op, 1, 0); // where the east hex went
    assert.deepEqual([p.q, p.r], [dq, dr]);
    assert.equal(p.side, E.mapSide(op, 0)); // still facing out from the middle
    const [sq, sr] = STEPS[p.side];
    assert.equal(hexDistance({ q: p.q + sq, r: p.r + sr }, pivot), 2, `${op}: still facing out to sea`);
    assert.equal(keys(r.layout).join(), keys(l).join(), `${op} maps the ring onto itself`);
  }
});

test('turning one hex alone turns its harbours and nothing else', () => {
  const l = layoutOf([[0, 0]], [port(1, 0, 0, 0), port(2, 0, 0, 2)]);
  const r = E.relocate(l, ids(1), E.aroundPivot('rotCW', { q: 0, r: 0 }), (s) => E.mapSide('rotCW', s));
  assert.ok(r.ok);
  assert.deepEqual(r.layout.ports.map((p) => p.side), [1, 3]);
  assert.deepEqual(keys(r.layout), ['0,0']);
});

// ------------------------------------------------------------------------------------------------ copy and paste

test('a copy holds the chosen hexes with their terrain, number, mist and harbours', () => {
  const l = {
    hexes: [hex(1, 4, 4, { terrain: 'gold', number: 5, mist: true }), hex(2, 5, 4), hex(3, 0, 0)],
    ports: [port(1, 5, 4, 0, 'ore'), port(2, 0, 0, 0)],
  };
  const clip = E.makeClip(l, ids(1, 2));
  assert.equal(clip.hexes.length, 2);
  assert.equal(clip.ports.length, 1);
  assert.equal(clip.ports[0].kind, 'ore');
  const g = clip.hexes.find((h) => h.terrain === 'gold');
  assert.deepEqual([g.number, g.mist], [5, true]);
  assert.equal(E.makeClip(l, ids()), null);
});

test('stamping puts the copy down with its middle on the chosen cell, with new ids, and selects what it added', () => {
  const l = {
    hexes: [hex(1, 4, 4, { terrain: 'forest' }), hex(2, 5, 4, { terrain: 'hills', mist: true })],
    ports: [port(1, 5, 4, 0, 'wool')],
  };
  const clip = E.makeClip(l, ids(1, 2));
  const at = { q: 10, r: -3 };
  const r = E.placeClip(l, clip, at, counter(50));
  assert.ok(r.ok);
  assert.equal(r.layout.hexes.length, 4);
  assert.deepEqual(r.ids, [50, 51]);
  const [a, b] = r.layout.hexes.slice(2);
  assert.equal(b.q - a.q, 1); // same shape as the original pair
  assert.equal(a.r, b.r);
  assert.deepEqual([a.terrain, b.terrain, !!a.mist, !!b.mist], ['forest', 'hills', false, true]);
  assert.equal(r.layout.ports.length, 2);
  assert.equal(r.layout.ports[1].kind, 'wool');
  assert.equal(r.layout.ports[1].id, 52);
  assert.equal(r.layout.ports[1].side, 0);
  assert.equal(r.layout.ports[1].q, b.q);
  assert.equal(r.layout.hexes.slice(0, 2).every((h, i) => h === l.hexes[i]), true); // the originals are untouched
});

test('a copy that would cover hexes, leave the map area or overflow the limit is refused, and nothing is used up', () => {
  const l = layoutOf([[0, 0], [1, 0]]);
  const clip = E.makeClip(l, ids(1, 2));
  let used = 0;
  const newId = () => used++;
  const over = E.placeClip(l, clip, { q: 0, r: 0 }, newId);
  assert.ok(!over.ok);
  assert.ok(/cover/.test(over.reason));
  const out = E.placeClip(l, clip, { q: M.MAX_COORD, r: 0 }, newId);
  assert.ok(!out.ok);
  const big = { hexes: Array.from({ length: M.MAX_HEXES - 1 }, (_, i) => hex(i + 1, i % 50, 20 + Math.floor(i / 50))), ports: [] };
  const full = E.placeClip(big, clip, { q: 0, r: 0 }, newId);
  assert.ok(!full.ok);
  assert.equal(used, 0);
  assert.equal(E.clipProblem(l, clip, { q: 5, r: 5 }), null);
});

test('flipping a copy before stamping gives the mirror image, harbours and all', () => {
  const l = {
    hexes: [hex(1, 0, 0, { terrain: 'forest' }), hex(2, 1, 0, { terrain: 'fields' }), hex(3, 0, 1, { terrain: 'hills' })],
    ports: [port(1, 1, 0, 0, 'brick')],
  };
  const clip = E.transformClip(E.makeClip(l, ids(1, 2, 3)), 'mirrorH');
  const at = { q: 0, r: 20 };
  const r = E.placeClip(l, clip, at, counter());
  assert.ok(r.ok);
  const made = r.layout.hexes.slice(3);
  // every original hex has a partner whose pixel x is mirrored about some vertical line, at the same height and with the same terrain
  const sum = (a, b) => M.hexCenter(a.q, a.r).x + M.hexCenter(b.q, b.r).x;
  const first = l.hexes.find((h) => h.terrain === 'forest');
  const firstTwin = made.find((h) => h.terrain === 'forest');
  const axis2 = sum(first, firstTwin);
  const dy0 = M.hexCenter(firstTwin.q, firstTwin.r).y - M.hexCenter(first.q, first.r).y;
  for (const h of l.hexes) {
    const twin = made.find((m) => m.terrain === h.terrain);
    assert.ok(Math.abs(sum(h, twin) - axis2) < 1e-9, `${h.terrain} is mirrored about the same line`);
    const dy = M.hexCenter(twin.q, twin.r).y - M.hexCenter(h.q, h.r).y;
    assert.ok(Math.abs(dy - dy0) < 1e-9, `${h.terrain} keeps its height relative to the rest`);
  }
  const twinPort = r.layout.ports[1];
  assert.equal(twinPort.side, 3); // east harbour became a west harbour
  assert.equal(twinPort.kind, 'brick');
  assert.equal(M.hexDistance(twinPort, made.find((h) => h.terrain === 'fields')), 0);
});

test('a stamped harbour that ends up covered by a neighbour is dropped and counted', () => {
  const l = layoutOf([[0, 0], [2, 0]], [port(1, 0, 0, 0)]);
  const clip = E.makeClip(l, ids(1));
  // stamp the single hex at (1, 0): the harbour on the east of (0,0) is now covered, and the stamp's own east harbour faces (2,0)
  const r = E.placeClip(l, clip, { q: 1, r: 0 }, counter());
  assert.ok(r.ok);
  assert.equal(r.removedPorts, 2);
  assert.equal(r.layout.ports.length, 0);
});

// ------------------------------------------------------------------------------ the table of terrains

/** A made-up terrain with no number, like the desert but not the desert: what the server's table would say of an oasis. */
const OASIS = {
  key: 'oasis', name: 'oasis', article_name: 'an oasis', has_number: false, robber_start_eligible: true, resource: null, free_pick: false,
  palette: { center: '#00aa99', edge: '#008877', border: '#006655', hi: '#44ddcc' }, glyph: null, reminder: null,
};
/** Run `body` with the table of terrains the server would send if it had an oasis, and put the table back after. */
const withOasis = (body) => {
  const was = T.terrainSpecs();
  T.setTerrainSpecs([...was, OASIS]);
  try {
    return body();
  } finally {
    T.setTerrainSpecs(was);
  }
};

test('which hexes carry a number is the table\'s say: only the desert is without one until the table says otherwise', () => {
  assert.deepEqual(T.terrainSpecs().filter((s) => !s.has_number).map((s) => s.key), ['desert']);
  assert.deepEqual(M.terrainKeys(), ['hills', 'forest', 'mountains', 'fields', 'pasture', 'desert', 'volcano', 'gold', 'diamond_mine', 'ranch', 'amalgam_of_abundance']);
  assert.equal(T.hasNumber(null), true, 'a hex whose terrain is open is not one that is known to have none');
});

test('a diamond mine is a numbered hex that is written to the map file and read back as it is', () => {
  const l = { hexes: [hex(1, 0, 0, { terrain: 'diamond_mine', number: 9 }), hex(2, 1, 0, { terrain: 'forest', number: 8 })], ports: [] };
  const file = M.buildMapFile(l, M.defaultMeta());
  assert.equal(file.hexes[0].terrain, 'diamond_mine');
  assert.equal(file.hexes[0].number, 9);
  const back = M.parseMapJson(JSON.stringify(file));
  assert.equal(back.layout.hexes[0].terrain, 'diamond_mine');
  assert.equal(back.layout.hexes[0].number, 9);
  assert.equal(T.hasNumber('diamond_mine'), true);
});

test('a terrain the server says has no number is treated as the desert is: no token, none written to the file, no robber problem', () => {
  withOasis(() => {
    const l = { hexes: [hex(1, 0, 0, { terrain: 'forest', number: 8 }), hex(2, 1, 0, { terrain: 'oasis' }), hex(3, 0, 1, { terrain: 'gold', number: 6 })], ports: [] };
    // painting or setting it takes the number off, as it does for a desert
    const r = E.setTerrainOf(l, ids(1), 'oasis');
    assert.equal(r.hexes[0].number, null);
    assert.equal(E.paintCells(l, E.brushCells({ q: 0, r: 0 }, 1), 'oasis', true, counter()).layout.hexes[0].number, null);
    // the map file says no number for it, even if the editor was holding one, and lists it in the pool in the table's order
    const held = { ...l, hexes: [{ ...l.hexes[0], terrain: 'oasis', number: 8 }, ...l.hexes.slice(1)] };
    const file = M.buildMapFile(held, M.defaultMeta());
    assert.equal(file.hexes[0].number, undefined);
    assert.equal(file.hexes[2].number, 6);
    // it is somewhere the robber may start, so the file doesn't have to say where he starts
    assert.equal(file.robber_start, undefined);
    // and a file with a number on it is read with the number dropped, saying which terrain it was
    const text = JSON.stringify({ version: 1, name: 'x', players: { min: 2, max: 4 }, hexes: [{ q: 0, r: 0, terrain: 'oasis', number: 8 }] });
    const parsed = M.parseMapJson(text);
    assert.equal(parsed.layout.hexes[0].number, null);
    assert.ok(parsed.notes.some((n) => /The oasis at \(0, 0\) had a number on it/.test(n)), parsed.notes.join('|'));
  });
  // without the row, the same file's terrain is unknown, as it was
  const unknown = M.parseMapJson(JSON.stringify({ version: 1, name: 'x', players: { min: 2, max: 4 }, hexes: [{ q: 0, r: 0, terrain: 'oasis' }] }));
  assert.ok(unknown.errors.some((e) => /unknown terrain "oasis"/.test(e)));
});

test('a map of hexes without numbers is "every hex a desert", and an island of them a warning, whichever terrain they are', () => {
  withOasis(() => {
    const l = { hexes: [hex(1, 0, 0, { terrain: 'oasis' }), hex(2, 1, 0, { terrain: 'desert' })], ports: [] };
    const issues = M.checkMap(l, M.defaultMeta());
    assert.ok(issues.some((i) => i.level === 'error' && /Every hex is a desert/.test(i.text)));
    const far = { hexes: [hex(1, 0, 0, { terrain: 'forest', number: 8 }), hex(2, 1, 0, { terrain: 'forest', number: 9 }), hex(3, 6, 0, { terrain: 'oasis' }), hex(4, 7, 0, { terrain: 'desert' })], ports: [] };
    assert.ok(M.checkMap(far, M.defaultMeta()).some((i) => /has 2 hexes and all of them are desert/.test(i.text)));
  });
});
