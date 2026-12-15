import type { BoardData, GameView, Hex, HexTerrain } from './types';

/**
 * Mist: hexes that start face down. The board the server sends never says what such a hex is (it says `"mist"` and no
 * number, always, and sends the board only once); the view's `revealed` lists the ones that have been turned over,
 * with what they turned out to be. `seenBoard` puts the two together.
 *
 * This file imports only types, so Node can run it directly.
 */

/** What a revealed hex shows: `[hex, terrain, number]` (`GameView::revealed` in src/game/view.rs). */
export type Revealed = NonNullable<GameView['revealed']>;

/**
 * The board as the players know it: the hexes that have been turned over show what they are. Where nothing has been
 * turned over it is `board` itself, so whatever depends on the board stays as it was.
 */
export function seenBoard(board: BoardData, revealed: Revealed | undefined): BoardData {
  if (!revealed || revealed.length === 0) return board;
  const hexes: Hex[] = board.hexes.slice();
  for (const [i, terrain, number] of revealed) {
    if (hexes[i]) hexes[i] = { ...hexes[i], terrain, number };
  }
  return { ...board, hexes };
}

/** What hex `hex` is as far as the players know: what it was turned over as, else what the board says (`'mist'` while face down). */
export function seenTerrain(board: BoardData, revealed: Revealed | undefined, hex: number): HexTerrain | undefined {
  const r = revealed?.find((x) => x[0] === hex);
  return r ? r[1] : board.hexes[hex]?.terrain;
}
