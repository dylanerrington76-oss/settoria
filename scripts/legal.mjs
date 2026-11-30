// Where a seat may build or put the robber, for the end-to-end scripts (smoke.mjs, timer.mjs). The server no longer sends
// it in the game view: the browser works it out (web/src/legal.ts), and so do these, with the same code.
// Needs a Node that runs .ts files (22.18 or later), like web/scripts/patch-test.mjs.
import { expandBoard } from '../web/src/boardGeometry.ts';
import { computeLegal } from '../web/src/legal.ts';

const boards = new WeakMap();

/** `view` is a whole game view as the server sends it (board in its short form), as these scripts get it. */
export function legalOf(view) {
  let board = boards.get(view.board);
  if (!board) {
    board = expandBoard(view.board);
    boards.set(view.board, board);
  }
  return computeLegal({ ...view, board });
}
