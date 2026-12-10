import { useEffect, useMemo, useRef, useState } from 'react';
import type { TimerView } from './types';

/** Whole seconds a clock shows for `ms` left: rounded up, so 00:00 only appears when time is really up. */
export const shownSecs = (ms: number): number => Math.ceil(Math.max(0, ms) / 1000);

/**
 * The whole seconds left on `timer`, counted down from the moment the view that carried it arrived (the server owns the
 * clock: a view says how much time was left when it was built). `null` when there is no `timer`, or when `off` says the
 * caller shows something else instead (Speed mode's roll countdown is a number it already holds).
 *
 * The clock only shows whole seconds, so the component is repainted only when the number changes: one timeout at a time,
 * set for the next whole-second boundary (`ms % 1000`, or a full second when `ms` is a whole number of seconds). Nothing
 * is scheduled while no timer runs, and the countdown stops repainting once it has reached 0. Whoever calls this is
 * the only thing that re-renders, so a clock repainting does not re-render the board.
 */
export function useCountdown(timer: TimerView | null, off = false): number | null {
  const [, repaint] = useState(0);
  const anchor = useMemo(() => ({ at: performance.now(), ms: timer?.remaining_ms ?? 0 }), [timer]);
  const running = timer !== null && !off;
  const secs = running ? shownSecs(anchor.ms - (performance.now() - anchor.at)) : null;

  // What the last paint showed, so that a boundary that passed between that paint and the timeout being set (the effect
  // runs a moment after the render) is noticed and repainted at once, not left wrong for a second.
  const shown = useRef(secs);
  useEffect(() => {
    shown.current = secs;
  });

  useEffect(() => {
    if (!running) return;
    let id: number | undefined;
    const step = () => {
      const ms = anchor.ms - (performance.now() - anchor.at);
      if (shownSecs(ms) !== shown.current) repaint((n) => n + 1);
      if (ms <= 0) return; // 0 stays 0: nothing more to show
      id = window.setTimeout(step, ms % 1000 || 1000);
    };
    step();
    return () => window.clearTimeout(id);
  }, [running, anchor]);

  return secs;
}
