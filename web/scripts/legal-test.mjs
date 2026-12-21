// Tests for src/legal.ts: the browser works out where its player may build or put the robber (the server used to send
// this in every view), and has to agree with `Game::legal` in src/game/legal.rs.
// Usage: node scripts/legal-test.mjs        (from web/; needs a Node that runs .ts files, 22.18 or later)
//
// There is no server in this test. Boards are built from board-golden.json (what the server builds for every map).
// Two kinds of check: hand-made positions with the answer worked out by hand (most are the situations the Rust tests
// of legal.rs and the rules put in front of `Game::legal`), and thousands of random positions on real maps compared
// with a second, deliberately plain version of the same rules written below, which finds a corner's sides and hexes
// by searching the whole board instead of using the lookup tables legal.ts builds.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { expandBoard } from '../src/boardGeometry.ts';
import { computeLegal, emptyLegal, stableLegal } from '../src/legal.ts';

const golden = JSON.parse(readFileSync(new URL('./board-golden.json', import.meta.url), 'utf8'));

let passed = 0;
const test = (name, fn) => {
  fn();
  passed++;
  console.log('ok  ', name);
};

/** A board as the server sends it, for a map's hexes: every hex a forest, no harbours. */
const wireOf = (map) => ({
  map: 'test',
  style: { sea_grid: false },
  hexes: map.hexes.map(([q, r]) => [q, r, 'forest', null]),
  ports: [],
  ...(map.bridges.length ? { bridges: map.bridges } : {}),
  desert: 0,
});
const boards = {};
const boardOf = (id) => (boards[id] ??= expandBoard(wireOf(golden[id])));

// ---------------------------------------------------------------------------------------------------------------------
// The plain version: what touches what, found by searching
// ---------------------------------------------------------------------------------------------------------------------

const plain = new WeakMap();
function lookup(board) {
  let t = plain.get(board);
  if (t) return t;
  const sides = board.vertices.map(() => []);
  const near = board.vertices.map(() => []);
  const hexes = board.vertices.map(() => []);
  board.edges.forEach((e, i) => {
    for (const c of [e.a, e.b]) sides[c].push(i);
    if (!e.bridge) {
      near[e.a].push(e.b);
      near[e.b].push(e.a);
    }
  });
  // a hex's corners are the ones one unit from its centre
  const ring = board.hexes.map((h, hex) => {
    const out = [];
    board.vertices.forEach((p, c) => {
      if (Math.abs(Math.hypot(p.x - h.x, p.y - h.y) - 1) < 1e-3) {
        out.push(c);
        hexes[c].push(hex);
      }
    });
    return out;
  });
  t = { sides, near, hexes, ring };
  plain.set(board, t);
  return t;
}

// ---------------------------------------------------------------------------------------------------------------------
// Making a view
// ---------------------------------------------------------------------------------------------------------------------

const SETTINGS = {
  speed: false,
  bridges: false,
  friendly_robber: false,
  starting_settlements: 2,
  starting_cities: 0,
  settlement_points: 1,
  city_points: 2,
};

/** A view of `board`, from seat `you`. Only what `computeLegal` reads is real. */
function view(board, over = {}) {
  const n = over.n ?? 4;
  const { n: _n, settings, players, ...rest } = over;
  return {
    you: 0,
    phase: 'main',
    current: 0,
    setup_needs: null,
    robber: 0,
    board,
    buildings: board.vertices.map(() => null),
    roads: board.edges.map(() => null),
    players: Array.from({ length: n }, (_, i) => ({ vp: 0, roads_left: 15, settlements_left: 5, cities_left: 4, walls_left: 4, ...players?.[i] })),
    damaged: [],
    walls: [],
    revealed: [],
    settings: { ...SETTINGS, ...settings },
    ...rest,
  };
}

const sorted = (xs) => [...xs].sort((a, b) => a - b);
const equalSets = (a, b, why) => assert.deepEqual(sorted(a), sorted(b), why);

/** The side between two corners. */
const sideBetween = (board, a, b) => {
  const i = board.edges.findIndex((e) => (e.a === a && e.b === b) || (e.a === b && e.b === a));
  assert.ok(i >= 0, `no side between ${a} and ${b}`);
  return i;
};

// ---------------------------------------------------------------------------------------------------------------------
// The lookup tables
// ---------------------------------------------------------------------------------------------------------------------

for (const id of Object.keys(golden)) {
  test(`${id}: what touches what, as found by searching the board`, () => {
    const board = boardOf(id);
    const t = board.topology;
    const p = lookup(board);
    assert.equal(t.corners.length, board.hexes.length);
    t.corners.forEach((ring, hex) => {
      assert.equal(new Set(ring).size, 6, `hex ${hex} has six different corners`);
      equalSets(ring, p.ring[hex], `hex ${hex}'s corners`);
      // going round the hex, each corner is one land side from the next
      ring.forEach((c, i) => assert.ok(t.neighbors[c].includes(ring[(i + 1) % 6]), `hex ${hex}: corners ${i} and ${(i + 1) % 6} are joined`));
    });
    board.vertices.forEach((_, c) => {
      equalSets(t.edges[c], p.sides[c], `the sides at corner ${c}`);
      equalSets(t.neighbors[c], p.near[c], `the corners beside corner ${c}`);
      equalSets(t.hexes[c], p.hexes[c], `the hexes round corner ${c}`);
      for (const n of t.neighbors[c]) assert.ok(t.neighbors[n].includes(c), 'beside is mutual');
    });
  });
}

test('a bridge site joins two corners for roads but not for the distance rule', () => {
  const board = boardOf('earth');
  const t = board.topology;
  const sites = board.edges.map((e, i) => [e, i]).filter(([e]) => e.bridge);
  assert.ok(sites.length > 0, 'Earth has bridge sites');
  for (const [e, i] of sites) {
    assert.ok(t.edges[e.a].includes(i) && t.edges[e.b].includes(i));
    assert.ok(!t.neighbors[e.a].includes(e.b) && !t.neighbors[e.b].includes(e.a));
  }
});

// ---------------------------------------------------------------------------------------------------------------------
// Positions worked out by hand (the standard board: 54 corners, 72 sides, 19 hexes)
// ---------------------------------------------------------------------------------------------------------------------

const std = boardOf('standard');
/** The corners of hex 9, the middle one, going round it, and the sides between the first three. */
const around = [...std.topology.corners[9]];
const [A, B, C, D, E] = around;
const AB = sideBetween(std, A, B);
const BC = sideBetween(std, B, C);

test('setup: the player placing may put a settlement on any free corner, and nobody else anything', () => {
  const v = view(std, { phase: 'setup', setup_needs: 'settlement' });
  equalSets(computeLegal(v).settlements, std.vertices.map((_, i) => i));
  assert.deepEqual(computeLegal(v).roads, []);
  assert.deepEqual(computeLegal({ ...v, you: 1 }), emptyLegal(), 'not your turn');
});

test('setup: a settlement rules out its own corner and the corners beside it', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 1, city: false };
  const l = computeLegal(view(std, { phase: 'setup', setup_needs: 'settlement', buildings }));
  const t = std.topology;
  const out = new Set([A, ...t.neighbors[A]]);
  equalSets(l.settlements, std.vertices.map((_, i) => i).filter((c) => !out.has(c)));
});

test('setup: when placing a starting city, legal.cities has the free corners and settlements is empty', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 1, city: false };
  const l = computeLegal(view(std, { phase: 'setup', setup_needs: 'city', buildings }));
  const t = std.topology;
  const out = new Set([A, ...t.neighbors[A]]);
  equalSets(l.cities, std.vertices.map((_, i) => i).filter((c) => !out.has(c)));
  assert.deepEqual([l.settlements, l.roads, l.bridges, l.hexes], [[], [], [], []]);
});

test('setup: after the settlement, the road goes on one of its sides and nothing else is offered', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 0, city: false };
  const l = computeLegal(view(std, { phase: 'setup', setup_needs: 'road', buildings }));
  equalSets(l.roads, std.topology.edges[A]);
  assert.deepEqual([l.settlements, l.cities, l.bridges, l.hexes], [[], [], [], []]);
});

test('setup: the settlement waiting for its road is the new one, not an earlier one that has its road', () => {
  const buildings = std.vertices.map(() => null);
  const roads = std.edges.map(() => null);
  // an earlier settlement (corner A) with its road; the new one is as far from it as the distance rule allows
  const t = std.topology;
  const far = std.vertices.map((_, c) => c).find((c) => c !== A && !t.neighbors[A].includes(c) && t.edges[c].every((e) => !t.edges[A].includes(e)));
  buildings[A] = { owner: 0, city: false };
  roads[t.edges[A][0]] = 0;
  buildings[far] = { owner: 0, city: false };
  const l = computeLegal(view(std, { phase: 'setup', setup_needs: 'road', buildings, roads }));
  equalSets(l.roads, t.edges[far]);
});

test('main: a road goes on from my building or my road, not from nothing and not through an opponent', () => {
  const buildings = std.vertices.map(() => null);
  const roads = std.edges.map(() => null);
  const t = std.topology;
  buildings[A] = { owner: 0, city: false };
  let l = computeLegal(view(std, { buildings }));
  equalSets(l.roads, t.edges[A], 'sides at my settlement');
  roads[AB] = 0;
  l = computeLegal(view(std, { buildings, roads }));
  equalSets(l.roads, [...t.edges[A], ...t.edges[B]].filter((e) => e !== AB), 'and on from the road');
  // an opponent settles on B: the road no longer goes on through it
  buildings[B] = { owner: 1, city: false };
  l = computeLegal(view(std, { buildings, roads }));
  equalSets(l.roads, t.edges[A].filter((e) => e !== AB), 'blocked at B');
  // my own settlement on B (a corner two roads away) does not block
  buildings[B] = { owner: 0, city: false };
  l = computeLegal(view(std, { buildings, roads }));
  assert.ok(t.edges[B].filter((e) => e !== AB).every((e) => l.roads.includes(e)));
});

test('main: a settlement needs my road, a free corner and the distance rule', () => {
  const buildings = std.vertices.map(() => null);
  const roads = std.edges.map(() => null);
  roads[AB] = 0;
  roads[BC] = 0;
  let l = computeLegal(view(std, { buildings, roads }));
  equalSets(l.settlements, [A, B, C], 'the three corners of the two roads');
  buildings[A] = { owner: 1, city: false };
  l = computeLegal(view(std, { buildings, roads }));
  equalSets(l.settlements, [C], 'A is taken and B is beside it');
  buildings[A] = null;
  roads[BC] = 1; // someone else's road does not connect me
  l = computeLegal(view(std, { buildings, roads }));
  equalSets(l.settlements, [A, B]);
});

test('main: a seat with no pieces left has nothing to build with', () => {
  const buildings = std.vertices.map(() => null);
  const roads = std.edges.map(() => null);
  buildings[A] = { owner: 0, city: false };
  roads[AB] = 0;
  const base = { buildings, roads };
  assert.ok(computeLegal(view(std, base)).roads.length > 0);
  assert.deepEqual(computeLegal(view(std, { ...base, players: [{ roads_left: 0 }] })).roads, []);
  assert.deepEqual(computeLegal(view(std, { ...base, players: [{ settlements_left: 0 }] })).settlements, []);
  buildings[D] = { owner: 0, city: false };
  assert.deepEqual(computeLegal(view(std, { ...base, players: [{ cities_left: 0 }] })).cities, []);
  equalSets(computeLegal(view(std, base)).cities, [A, D]);
});

test('main: a city goes on my settlement only', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 0, city: false };
  buildings[C] = { owner: 0, city: true };
  buildings[E] = { owner: 1, city: false };
  equalSets(computeLegal(view(std, { buildings })).cities, [A]);
});

test('main: a damaged settlement has to be repaired before any other city is built', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 0, city: false };
  buildings[C] = { owner: 0, city: false };
  buildings[E] = { owner: 1, city: false };
  equalSets(computeLegal(view(std, { buildings, damaged: [C] })).cities, [C]);
  equalSets(computeLegal(view(std, { buildings, damaged: [E] })).cities, [A, C], "someone else's damage is no concern of mine");
});

test('bridges: only where the rules allow them, and a road never goes on a bridge site', () => {
  const earth = boardOf('earth');
  const t = earth.topology;
  const site = earth.edges.findIndex((e) => e.bridge);
  const { a } = earth.edges[site];
  const buildings = earth.vertices.map(() => null);
  buildings[a] = { owner: 0, city: false };
  const off = computeLegal(view(earth, { buildings }));
  assert.deepEqual(off.bridges, [], 'bridges are off');
  assert.ok(!off.roads.includes(site));
  const on = computeLegal(view(earth, { buildings, settings: { bridges: true } }));
  assert.ok(on.bridges.includes(site));
  assert.ok(on.bridges.every((e) => earth.edges[e].bridge) && on.roads.every((e) => !earth.edges[e].bridge));
  assert.ok(t.edges[a].includes(site));
  assert.deepEqual(computeLegal(view(earth, { buildings, settings: { bridges: true }, players: [{ roads_left: 0 }] })).bridges, []);
});

test('a bridge joins the road network, but its far end is not "beside" for the distance rule', () => {
  const earth = boardOf('earth');
  const site = earth.edges.findIndex((e) => e.bridge);
  const { a, b } = earth.edges[site];
  const buildings = earth.vertices.map(() => null);
  const roads = earth.edges.map(() => null);
  buildings[a] = { owner: 1, city: false };
  roads[site] = 0;
  const l = computeLegal(view(earth, { buildings, roads, settings: { bridges: true } }));
  assert.ok(l.settlements.includes(b), 'the far end of my bridge is a free corner: a settlement there is not "beside" a');
});

test('road building: only the player whose card it is, and only roads', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 0, city: false };
  const v = view(std, { phase: 'road_building', buildings });
  const l = computeLegal(v);
  equalSets(l.roads, std.topology.edges[A]);
  assert.deepEqual([l.settlements, l.cities, l.hexes], [[], [], []]);
  assert.deepEqual(computeLegal({ ...v, you: 2 }), emptyLegal());
});

test('speed mode: while the table is open everyone may build at once, and in no other phase', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 1, city: false };
  buildings[C] = { owner: 0, city: false };
  const speed = { speed: true };
  const open = computeLegal(view(std, { you: 1, current: 0, buildings, settings: speed }));
  equalSets(open.roads, std.topology.edges[A]);
  assert.deepEqual(computeLegal(view(std, { you: 1, current: 0, buildings })), emptyLegal(), 'without speed, only the current player');
  for (const phase of ['setup', 'road_building', 'move_robber', 'roll', 'discard']) {
    assert.deepEqual(computeLegal(view(std, { you: 1, current: 0, phase, buildings, settings: speed, setup_needs: phase === 'setup' ? 'settlement' : null })), emptyLegal(), phase);
  }
});

test('nothing in the phases where no one places anything', () => {
  for (const phase of ['roll', 'discard', 'steal', 'volcano_pick', 'game_over', 'pick_resource']) {
    assert.deepEqual(computeLegal(view(std, { phase })), emptyLegal(), phase);
  }
});

test('mist: no starting settlement touches a hex that is face down, until it is turned over', () => {
  const hexes = std.hexes.map((h, i) => (i === 9 ? { ...h, terrain: 'mist' } : h));
  const board = { ...std, hexes };
  const ids = board.vertices.map((_, i) => i);
  const setup = (revealed) => computeLegal(view(board, { phase: 'setup', setup_needs: 'settlement', revealed }));
  equalSets(setup([]).settlements, ids.filter((c) => !around.includes(c)));
  equalSets(setup([[9, 'forest', 6]]).settlements, ids, 'turned over');
  // the mist is only a rule for starting settlements: a settlement that follows a road may touch it
  const roads = board.edges.map(() => null);
  roads[AB] = 0;
  equalSets(computeLegal(view(board, { roads })).settlements, [A, B]);
});

test('the robber: any hex but his own and the ones face down, unless there is nowhere else', () => {
  const v = view(std, { phase: 'move_robber', robber: 3 });
  equalSets(computeLegal(v).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 3));
  const hexes = std.hexes.map((h, i) => (i === 5 || i === 6 ? { ...h, terrain: 'mist' } : h));
  const misty = { ...std, hexes };
  equalSets(computeLegal(view(misty, { phase: 'move_robber', robber: 3 })).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 3 && h !== 5 && h !== 6));
  equalSets(computeLegal(view(misty, { phase: 'move_robber', robber: 3, revealed: [[5, 'forest', 4]] })).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 3 && h !== 6));
  // everything but the robber's hex face down: he may go there after all
  const all = { ...std, hexes: std.hexes.map((h) => ({ ...h, terrain: 'mist' })) };
  equalSets(computeLegal(view(all, { phase: 'move_robber', robber: 3 })).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 3));
  assert.deepEqual(computeLegal({ ...v, you: 1 }), emptyLegal());
});

test('the friendly robber keeps off beginners (as many points as the start gives) and nobody else', () => {
  const buildings = std.vertices.map(() => null);
  buildings[A] = { owner: 1, city: false }; // a corner of hex 9 only on the map's inside: hex 9 and its neighbours touch A
  const friendly = { friendly_robber: true };
  const players = [{ vp: 10 }, { vp: 2 }, { vp: 3 }, { vp: 2 }];
  const t = std.topology;
  const touching = t.hexes[A];
  const open = (extra) => computeLegal(view(std, { phase: 'move_robber', robber: 0, buildings, settings: { ...friendly, ...extra.settings }, players: extra.players })).hexes;
  // seat 1 has 2 points, the most a beginner has (2 starting settlements, 1 point each): protected
  const l = open({ players });
  equalSets(l, std.hexes.map((_, i) => i).filter((h) => h !== 0 && !touching.includes(h)));
  // with 3 points seat 1 is out of the beginners' league
  equalSets(open({ players: [{ vp: 10 }, { vp: 3 }] }), std.hexes.map((_, i) => i).filter((h) => h !== 0));
  // starting with three settlements raises the line to 3
  equalSets(open({ players: [{ vp: 10 }, { vp: 3 }], settings: { starting_settlements: 3 } }), std.hexes.map((_, i) => i).filter((h) => h !== 0 && !touching.includes(h)));
  // starting with 1 settlement and 1 city raises the line to 3 (1*1 + 1*2 = 3)
  equalSets(open({ players: [{ vp: 10 }, { vp: 3 }], settings: { starting_settlements: 1, starting_cities: 1 } }), std.hexes.map((_, i) => i).filter((h) => h !== 0 && !touching.includes(h)));
  // my own buildings never protect a hex from me
  const mine = std.vertices.map(() => null);
  mine[A] = { owner: 0, city: false };
  equalSets(computeLegal(view(std, { phase: 'move_robber', robber: 0, buildings: mine, settings: friendly, players })).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 0));
  // and it is off when the rule is off
  equalSets(computeLegal(view(std, { phase: 'move_robber', robber: 0, buildings, players })).hexes, std.hexes.map((_, i) => i).filter((h) => h !== 0));
});

test('the friendly robber goes anywhere when every hex is protected', () => {
  const buildings = std.vertices.map(() => ({ owner: 1, city: false })); // nobody could actually build like this; it is the extreme
  const l = computeLegal(view(std, { phase: 'move_robber', robber: 0, buildings, settings: { friendly_robber: true }, players: [{ vp: 9 }, { vp: 1 }] }));
  equalSets(l.hexes, std.hexes.map((_, i) => i).filter((h) => h !== 0));
});

test('what has not changed is the same array, and what has is not', () => {
  const buildings = std.vertices.map(() => null);
  const before = computeLegal(view(std, { buildings }));
  assert.equal(stableLegal(undefined, before), before);
  const again = computeLegal(view(std, { buildings }));
  assert.equal(stableLegal(before, again), before, 'nothing changed: the same object');
  buildings[A] = { owner: 0, city: false };
  const next = computeLegal(view(std, { buildings }));
  const kept = stableLegal(before, next);
  assert.notEqual(kept, before);
  assert.equal(kept.hexes, before.hexes, 'the hexes did not change');
  assert.equal(kept.cities.length, 1);
  assert.deepEqual(kept.roads, next.roads);
});

// ---------------------------------------------------------------------------------------------------------------------
// Random positions against the plain version of the rules
// ---------------------------------------------------------------------------------------------------------------------

/** What `Game::legal(p)` says (src/game/legal.rs), written for readability, not speed. `pending` is the corner of the setup settlement waiting for its road. */
function reference(v, pending) {
  const { board, buildings, roads, settings, phase, current, you: p } = v;
  const { sides, near, hexes, ring } = lookup(board);
  const out = emptyLegal();
  const openTable = settings.speed && phase === 'main';
  if (p !== current && !openTable) return out;
  const me = v.players[p];
  const turned = (h) => v.revealed.some((r) => r[0] === h);
  const hidden = (h) => board.hexes[h].terrain === 'mist' && !turned(h);
  const free = (c) => buildings[c] === null && near[c].every((n) => buildings[n] === null);
  const connectedRoad = (e) => {
    if (roads[e] !== null) return false;
    const { a, b } = board.edges[e];
    for (const c of [a, b]) {
      if (buildings[c] !== null) {
        if (buildings[c].owner === p) return true;
        continue;
      }
      if (sides[c].some((o) => o !== e && roads[o] === p)) return true;
    }
    return false;
  };
  const roadList = (bridge) => board.edges.map((e, i) => i).filter((e) => !!board.edges[e].bridge === bridge && connectedRoad(e));
  if (phase === 'setup') {
    if (pending !== undefined) out.roads = sides[pending].filter((e) => roads[e] === null && !board.edges[e].bridge);
    else if (v.setup_needs === 'city') out.cities = board.vertices.map((_, c) => c).filter((c) => free(c) && !hexes[c].some(hidden));
    else out.settlements = board.vertices.map((_, c) => c).filter((c) => free(c) && !hexes[c].some(hidden));
  } else if (phase === 'main' || phase === 'special_build' || phase === 'road_building') {
    if (me.roads_left > 0) out.roads = roadList(false);
    if (phase === 'main' || phase === 'special_build') {
      if (settings.bridges && me.roads_left > 0) out.bridges = roadList(true);
      if (settings.city_walls && me.walls_left > 0) out.walls = board.vertices.map((_, c) => c).filter((c) => buildings[c] !== null && buildings[c].owner === p && buildings[c].city && !v.walls.includes(c));
      if (me.settlements_left > 0) out.settlements = board.vertices.map((_, c) => c).filter((c) => free(c) && sides[c].some((e) => roads[e] === p));
      if (me.cities_left > 0) {
        const loan = v.damaged.some((c) => buildings[c] !== null && buildings[c].owner === p);
        out.cities = board.vertices.map((_, c) => c).filter((c) => buildings[c] !== null && buildings[c].owner === p && !buildings[c].city && (!loan || v.damaged.includes(c)));
      }
    }
  } else if (phase === 'move_robber') {
    let all = board.hexes.map((_, h) => h).filter((h) => h !== v.robber && !hidden(h));
    if (all.length === 0) all = board.hexes.map((_, h) => h).filter((h) => h !== v.robber);
    if (settings.friendly_robber) {
      const line = settings.starting_settlements * settings.settlement_points + settings.starting_cities * settings.city_points;
      const shielded = (q) => q !== p && v.players[q].vp <= line;
      const open = all.filter((h) => !ring[h].some((c) => buildings[c] !== null && shielded(buildings[c].owner)));
      if (open.length > 0) all = open;
    }
    out.hexes = all;
  }
  return out;
}

// a small deterministic random source, so a failure can be run again
let seed = 20261130;
const rand = () => {
  seed = (seed * 1664525 + 1013904223) % 4294967296;
  return seed / 4294967296;
};
const pick = (xs) => xs[Math.floor(rand() * xs.length)];
const chance = (p) => rand() < p;

function randomPosition(id) {
  const base = boardOf(id);
  const n = 2 + Math.floor(rand() * 5);
  const mist = chance(0.5) ? new Set(base.hexes.map((_, h) => h).filter(() => chance(0.15))) : new Set();
  const board = { ...base, hexes: base.hexes.map((h, i) => (mist.has(i) ? { ...h, terrain: 'mist' } : h)) };
  const dense = pick([0.05, 0.15, 0.4]);
  const buildings = board.vertices.map(() => (chance(dense) ? { owner: Math.floor(rand() * n), city: chance(0.3) } : null));
  const roads = board.edges.map(() => (chance(dense * 2) ? Math.floor(rand() * n) : null));
  const phase = pick(['setup', 'main', 'main', 'main', 'special_build', 'road_building', 'move_robber', 'move_robber', 'roll']);
  const current = Math.floor(rand() * n);
  const settings = {
    speed: chance(0.3),
    bridges: chance(0.5),
    city_walls: chance(0.5),
    friendly_robber: chance(0.5),
    starting_settlements: pick([1, 2, 3]),
    starting_cities: pick([0, 1, 2]),
    settlement_points: pick([1, 1, 2]),
    city_points: pick([2, 2, 3]),
  };
  const players = Array.from({ length: n }, () => ({
    vp: Math.floor(rand() * 6),
    roads_left: chance(0.2) ? 0 : 5,
    settlements_left: chance(0.2) ? 0 : 3,
    cities_left: chance(0.2) ? 0 : 2,
    walls_left: chance(0.2) ? 0 : 2,
  }));
  const owned = board.vertices.map((_, c) => c).filter((c) => buildings[c]);
  const damaged = owned.filter(() => chance(0.2));
  const walls = owned.filter((c) => buildings[c].city && chance(0.3));
  const revealed = [...mist].filter(() => chance(0.4)).map((h) => [h, 'forest', 8]);
  let setup_needs = null;
  let pending;
  if (phase === 'setup') {
    // a real opening: settlements that keep the distance rule, each with a road beside it, and maybe one more waiting for its
    buildings.fill(null);
    roads.fill(null);
    const { sides, near } = lookup(board);
    const settle = (owner, withRoad) => {
      for (let tries = 0; tries < 200; tries++) {
        const c = Math.floor(rand() * board.vertices.length);
        if (buildings[c] !== null || near[c].some((x) => buildings[x] !== null)) continue;
        buildings[c] = { owner, city: false };
        if (withRoad) roads[pick(sides[c].filter((e) => !board.edges[e].bridge))] = owner;
        return c;
      }
      return undefined;
    };
    const placed = Math.floor(rand() * 2 * n);
    for (let k = 0; k < placed; k++) settle(Math.floor(rand() * n), true);
    setup_needs = pick(['road', 'settlement', 'city']);
    if (setup_needs === 'road') {
      pending = settle(current, false);
      if (pending === undefined) setup_needs = 'settlement';
    }
  }
  return { board, pending, v: view(board, { n, phase, current, setup_needs, robber: Math.floor(rand() * board.hexes.length), buildings, roads, players, settings, damaged, walls, revealed }) };
}

test('random positions on every map: the same answer as the plain rules, for every seat', () => {
  let checked = 0;
  const seen = { settlements: 0, cities: 0, roads: 0, bridges: 0, hexes: 0 };
  for (const id of Object.keys(golden)) {
    const trials = id === 'usa' || id === 'europe' ? 40 : 120;
    for (let t = 0; t < trials; t++) {
      const { v, pending } = randomPosition(id);
      for (let you = 0; you < v.players.length; you++) {
        const mine = { ...v, you };
        const got = computeLegal(mine);
        // the setup road is only waiting for the player who is placing
        const want = reference(mine, you === v.current ? pending : undefined);
        for (const k of Object.keys(want)) equalSets(got[k], want[k], `${id}, trial ${t}, seat ${you}, phase ${v.phase}: ${k}`);
        checked++;
        for (const k of Object.keys(seen)) if (got[k].length > 0) seen[k]++;
      }
    }
  }
  for (const [k, n] of Object.entries(seen)) assert.ok(n > (k === "bridges" ? 0 : checked / 20), `the positions are not all empty: only ${n} of ${checked} had ${k}`);
});

// ---------------------------------------------------------------------------------------------------------------------
// What the server answers
// ---------------------------------------------------------------------------------------------------------------------

// legal-golden.json is written by the Rust test `legal_golden` (which fails when the file goes out of date): positions as a
// client holds them, with what `Game::legal` answers to every seat. The checks above compare legal.ts with a plain version of
// the rules written here; this one compares it with the rules as the server runs them.
test('every position in legal-golden.json: the answer the server gives, for every seat', () => {
  const file = JSON.parse(readFileSync(new URL('./legal-golden.json', import.meta.url), 'utf8'));
  const goldenBoards = {};
  const boardFor = (key) =>
    (goldenBoards[key] ??= expandBoard({
      map: 'test',
      style: { sea_grid: false },
      hexes: file.boards[key].hexes.map(([q, r, mist]) => [q, r, mist ? 'mist' : 'forest', null]),
      ports: [],
      ...(file.boards[key].bridges.length ? { bridges: file.boards[key].bridges } : {}),
      desert: 0,
    }));
  assert.ok(file.positions.length > 50, 'the golden file has positions in it');
  let answers = 0;
  file.positions.forEach((pos, i) => {
    const board = boardFor(pos.board);
    const buildings = board.vertices.map(() => null);
    for (const [c, owner, city] of pos.buildings) buildings[c] = { owner, city: city === 1 };
    const roads = board.edges.map(() => null);
    for (const [e, owner] of pos.roads) roads[e] = owner;
    const players = pos.players.map(([roads_left, settlements_left, cities_left, walls_left, vp]) => ({ roads_left, settlements_left, cities_left, walls_left, vp }));
    const view = {
      phase: pos.phase,
      current: pos.current,
      setup_needs: pos.setup_needs,
      robber: pos.robber,
      board,
      buildings,
      roads,
      players,
      damaged: pos.damaged,
      walls: pos.walls,
      revealed: pos.revealed.map((h) => [h, 'forest', null]),
      settings: pos.settings,
    };
    pos.legal.forEach((want, you) => {
      const got = computeLegal({ ...view, you });
      for (const k of Object.keys(want)) assert.deepEqual(got[k], want[k], `position ${i} on ${pos.board}, seat ${you}, phase ${pos.phase}: ${k}`);
      answers++;
    });
  });
  assert.ok(answers > 200, `${answers} answers were checked`);
});

console.log(`\n${passed} passed`);
