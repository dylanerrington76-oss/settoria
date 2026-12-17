import { useMemo, useRef } from 'react';
import { computeLegal, stableLegal } from './legal';
import { friendlyRobberMaxVp } from './types';
import type { GameView, Legal } from './types';

/**
 * The seats that the Friendly Robber keeps the robber off (as a bitmask, seat `q` being bit `q`; at most `MAX_PLAYERS` = 15
 * seats), or 0 whenever it can't matter. It is the one thing `computeLegal` reads about the other players: it is only asked
 * while the robber is being moved with the rule on, and it keeps the points of everyone else down to who is at or under the limit.
 */
function protectedSeats(v: GameView): number {
  if (!v.settings.friendly_robber || v.phase !== 'move_robber') return 0;
  const maxVp = friendlyRobberMaxVp(v.settings);
  let mask = 0;
  v.players.forEach((p, q) => {
    if (q !== v.you && p.vp <= maxVp) mask |= 1 << q;
  });
  return mask;
}

/**
 * Where you may build or put the robber, worked out from the view (see legal.ts). It is worked out again only when
 * something it reads has changed, and a list that comes out the same is the same array as before, so the board,
 * which is drawn from these lists, is not redrawn by a patch that leaves them alone.
 */
export function useLegal(v: GameView): Legal {
  const last = useRef<Legal>();
  // What `computeLegal` reads of the players, as plain numbers: how many of each piece you have left, and who the
  // Friendly Robber protects. `v.players` itself is replaced whenever anything about any
  // player changes (a hand, who is connected), so depending on it would work everything out again each time.
  const mine = v.players[v.you];
  const roadsLeft = mine?.roads_left;
  const settlementsLeft = mine?.settlements_left;
  const citiesLeft = mine?.cities_left;
  const wallsLeft = mine?.walls_left;
  const protectedMask = protectedSeats(v);
  return useMemo(() => {
    const next = stableLegal(last.current, computeLegal(v));
    last.current = next;
    return next;
    // `computeLegal` reads exactly these parts of the view; the rest of it (hands, log, clock) changes all the time.
  }, [v.you, v.phase, v.current, v.setup_needs, v.robber, v.board, v.buildings, v.roads, roadsLeft, settlementsLeft, citiesLeft, wallsLeft, protectedMask, v.damaged, v.walls, v.revealed, v.settings]);
}
