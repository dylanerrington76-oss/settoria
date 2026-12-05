// The name box and color swatches that both ways in share: taking a seat in a room (JoinScreen, in App.tsx) and opening
// a new one (Lobbies.tsx). The name and color last used are remembered for the tab (see `remember` in useGame.ts).
import { useState } from 'react';
import { colorName, luminance, PALETTE } from './types';

/**
 * The name and color being picked. `taken` is the set of colors (lower case) already in the room; if the picked color is
 * (or becomes) taken, `chosen` falls back to the first free one, and is `undefined` when none is left.
 */
export function useIdentity(taken: Set<string>) {
  const [name, setName] = useState(() => sessionStorage.getItem('settoria-prefill') ?? '');
  const [pick, setPick] = useState(() => sessionStorage.getItem('settoria-color') ?? PALETTE[0].hex);
  const chosen = taken.has(pick.toLowerCase()) ? PALETTE.find((c) => !taken.has(c.hex.toLowerCase()))?.hex : pick;
  return { name, setName, setPick, chosen };
}
export type Identity = ReturnType<typeof useIdentity>;

export function IdentityFields({ who, taken, autoFocus = false }: { who: Identity; taken: Set<string>; autoFocus?: boolean }) {
  const { name, setName, setPick, chosen } = who;
  return (
    <>
      <label htmlFor="name">Your name</label>
      <input id="name" autoFocus={autoFocus} maxLength={16} value={name} onChange={(e) => setName(e.target.value)} placeholder="" />
      <fieldset className="colors">
        <div className="swatches">
          {PALETTE.map((c) => {
            const isTaken = taken.has(c.hex.toLowerCase());
            return (
              <label key={c.hex} className={'swatch' + (isTaken ? ' taken' : '')} title={isTaken ? `${c.name} (taken)` : c.name}>
                <input
                  type="radio"
                  name="color"
                  value={c.hex}
                  checked={chosen === c.hex}
                  disabled={isTaken}
                  aria-label={isTaken ? `${c.name}, taken` : c.name}
                  onChange={() => setPick(c.hex)}
                />
                <span className="swatch-dot" style={{ background: c.hex, color: luminance(c.hex) > 0.35 ? '#222' : '#fff' }}>
                  <svg viewBox="0 0 20 20" aria-hidden="true">
                    <path d="M4.5 10.5 8.5 14.5 15.5 6" fill="none" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" />
                  </svg>
                </span>
              </label>
            );
          })}
        </div>
        <div className="color-name" aria-live="polite">
          {chosen ? colorName(chosen) : 'No colors left'}
        </div>
      </fieldset>
    </>
  );
}
