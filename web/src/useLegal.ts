import { useMemo, useRef } from 'react';
import { computeLegal, stableLegal } from './legal';
import type { GameView, Legal } from './types';

/**
 * Where you may build or put the robber, worked out from the view (see legal.ts). It is worked out again only when
 * something it reads has changed, and a list that comes out the same is the same array as before, so the board,
 * which is drawn from these lists, is not redrawn by a patch that leaves them alone.
 */
export function useLegal(v: GameView): Legal {
  const last = useRef<Legal>();
  return useMemo(() => {
    const next = stableLegal(last.current, computeLegal(v));
    last.current = next;
    return next;
    // `computeLegal` reads exactly these parts of the view; the rest of it (hands, log, clock) changes all the time.
  }, [v.you, v.phase, v.current, v.setup_needs, v.robber, v.board, v.buildings, v.roads, v.players, v.damaged, v.revealed, v.settings]);
}
