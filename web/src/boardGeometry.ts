import { buildLattice, buildTopology, hexCenter, hexSides } from './hexGrid.ts';
import type { BoardData, Edge, Hex, WireBoard } from './types';

/**
 * Works out the corners and sides of a board from its hexes, so the server doesn't have to send them.
 *
 * The server sends each hex as `[q, r, terrain, number]`. Where a hex is drawn, its six corners ("vertices") and
 * its six sides ("edges") all follow from `q` and `r`. The numbering has to be the one the server's rules use (a building
 * is placed by vertex number, a road by edge number): `buildLattice` in hexGrid.ts does that, and the bridge sites
 * come last, numbered on from the land sides in the order the server lists them (they are sent rather than worked out,
 * because they are few and finding them here would be a second copy of the server's search).
 *
 * `web/scripts/board-geometry-test.mjs` checks this against what the server builds, for every built-in map
 * (the server's own test, `board_wire::golden`, keeps the file it checks against up to date).
 *
 * Apart from types this file imports only hexGrid.ts, by its full name, so Node can run it directly, as the test does.
 */

/** Turns a board as it comes over the socket into the one the page draws from. Throws if the board is malformed. */
export function expandBoard(wire: WireBoard): BoardData {
  const hexes: Hex[] = wire.hexes.map(([q, r, terrain, number]) => ({ q, r, ...hexCenter(q, r, 1), terrain, number }));
  const { vertices, sides, corners } = buildLattice(hexes);
  const edges: Edge[] = sides;

  for (const pair of wire.bridges ?? []) {
    const [a, b] = pair;
    if (!(a >= 0 && b >= 0 && a < vertices.length && b < vertices.length)) throw new Error(`bridge site ${a}-${b} is off the board`);
    edges.push({ a, b, bridge: true });
  }

  const topology = buildTopology(vertices.length, edges, corners);

  for (const p of wire.ports) {
    if (!(p.a >= 0 && p.b >= 0 && p.a < vertices.length && p.b < vertices.length)) throw new Error(`harbour ${p.a}-${p.b} is off the board`);
    if (hexSides(topology, p.a, p.b).length === 0) throw new Error(`harbour ${p.a}-${p.b} is not on the side of a hex`);
  }
  if (!(wire.desert >= 0 && wire.desert < hexes.length)) throw new Error(`the robber's start, hex ${wire.desert}, is off the board`);

  return { map: wire.map, style: wire.style, hexes, vertices, edges, topology, ports: wire.ports, desert: wire.desert };
}
