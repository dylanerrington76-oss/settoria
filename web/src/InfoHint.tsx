import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

/** Space between the button and its box, and the least space between the box and the edge of the window. */
const GAP = 6;
const EDGE = 8;
/** How long the box waits after the mouse leaves, so the mouse can cross the gap from the button onto it. */
const LEAVE_MS = 120;

/** Closes the box that is open now, so there is only ever one on screen. */
let closeOther: (() => void) | null = null;

/**
 * An "i" button that shows a hint box. Hovering with the mouse shows the box while the pointer is on the button or the box;
 * clicking (or tapping, or Enter and Space) keeps it open until another click, a click elsewhere, Escape or a scroll.
 *
 * The button is a span, not a <button>: the game rules are in a fieldset that is disabled for everyone but the host,
 * which would switch a real button off, and guests need to read the hints too.
 * The box is drawn in <body>, so the scrolling rules list can't cut it off.
 */
export function InfoHint({ label, text }: { label: string; text: string }) {
  const [hover, setHover] = useState(false);
  const [pinned, setPinned] = useState(false);
  const open = hover || pinned;
  const id = useId();
  const button = useRef<HTMLSpanElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const leaving = useRef<number>();

  const stay = () => window.clearTimeout(leaving.current);
  const close = () => {
    stay();
    setHover(false);
    setPinned(false);
  };
  const toggle = () => (pinned ? close() : setPinned(true));

  useEffect(() => stay, []);

  // Under the button, or above it when there is no room below; never past the sides of the window.
  useLayoutEffect(() => {
    const b = button.current;
    const el = box.current;
    if (!open || !b || !el) return;
    const at = b.getBoundingClientRect();
    const width = document.documentElement.clientWidth;
    const left = Math.max(EDGE, Math.min(at.left + at.width / 2 - el.offsetWidth / 2, width - el.offsetWidth - EDGE));
    const below = at.bottom + GAP;
    const fits = below + el.offsetHeight <= window.innerHeight - EDGE;
    el.style.left = `${left}px`;
    el.style.top = `${fits ? below : Math.max(EDGE, at.top - GAP - el.offsetHeight)}px`;
  }, [open, text]);

  useEffect(() => {
    if (!open) return;
    closeOther?.();
    closeOther = close;
    const outside = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!button.current?.contains(t) && !box.current?.contains(t)) close();
    };
    const key = (e: KeyboardEvent) => (e.key === 'Escape' || e.key === 'Tab') && close();
    document.addEventListener('pointerdown', outside);
    document.addEventListener('keydown', key);
    // The box doesn't follow its button, so it closes when anything scrolls or the window changes size.
    window.addEventListener('scroll', close, true);
    window.addEventListener('resize', close);
    return () => {
      closeOther = null;
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('keydown', key);
      window.removeEventListener('scroll', close, true);
      window.removeEventListener('resize', close);
    };
  }, [open]);

  // React counts the box as inside this span (although it is drawn in <body>), so moving onto it is not leaving.
  return (
    <span
      onPointerEnter={(e) => {
        // A finger "enters" as it taps; only a mouse hovers.
        if (e.pointerType !== 'mouse') return;
        stay();
        setHover(true);
      }}
      onPointerLeave={(e) => {
        if (e.pointerType !== 'mouse') return;
        stay();
        leaving.current = window.setTimeout(() => setHover(false), LEAVE_MS);
      }}
    >
      <span
        ref={button}
        className={'info-btn' + (open ? ' open' : '')}
        role="button"
        tabIndex={0}
        aria-label={`About ${label}`}
        aria-expanded={open}
        aria-describedby={open ? id : undefined}
        onClick={toggle}
        onKeyDown={(e) => {
          if (e.key !== 'Enter' && e.key !== ' ') return;
          e.preventDefault();
          toggle();
        }}
      >
        i
      </span>
      {open &&
        createPortal(
          <div ref={box} id={id} className="info-box" role="tooltip">
            {text}
          </div>,
          document.body,
        )}
    </span>
  );
}
