// Light / dark mode. The player picks Auto (follow the device), Light or Dark; the choice is kept in this browser.
//
// The page is themed by one attribute, `data-theme="light" | "dark"` on <html>, which the stylesheets key off
// (`:root[data-theme='dark'] { ... }` in style.css and mobile.css). The small script in index.html sets it before the first
// paint so there is no flash; `initTheme` below keeps it up to date from then on.
import { useSyncExternalStore } from 'react';

export type ThemePref = 'auto' | 'light' | 'dark';
export const THEME_PREFS: { id: ThemePref; label: string }[] = [
  { id: 'auto', label: 'Auto' },
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
];

/** The key index.html's script reads too. */
const KEY = 'settoria-theme';
const SEA = { light: '#0967a6', dark: '#0b2b46' } as const;

const systemDark = (): boolean => typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches;

/** What this browser has stored (storage can be blocked or throw, so every access is guarded). */
export function getThemePref(): ThemePref {
  try {
    const v = localStorage.getItem(KEY);
    if (v === 'light' || v === 'dark') return v;
  } catch {
    /* no storage: Auto */
  }
  return 'auto';
}

// Kept in memory as well, so a browser without storage still switches for the rest of the visit.
let pref: ThemePref = getThemePref();
const listeners = new Set<() => void>();

function apply(): void {
  const dark = pref === 'dark' || (pref === 'auto' && systemDark());
  const root = document.documentElement;
  root.dataset.theme = dark ? 'dark' : 'light';
  document.querySelector('meta[name="theme-color"]')?.setAttribute('content', dark ? SEA.dark : SEA.light);
}

export function setThemePref(next: ThemePref): void {
  pref = next;
  try {
    if (next === 'auto') localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, next);
  } catch {
    /* not saved, but it still applies now */
  }
  apply();
  listeners.forEach((l) => l());
}

/** Call once at start-up: applies the theme and follows the device's setting (while on Auto) and other tabs' changes. */
export function initTheme(): void {
  pref = getThemePref();
  apply();
  if (typeof matchMedia === 'function') {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    // older Safari only has addListener
    if (mq.addEventListener) mq.addEventListener('change', apply);
    else mq.addListener(apply);
  }
  window.addEventListener('storage', (e) => {
    if (e.key !== KEY && e.key !== null) return;
    pref = getThemePref();
    apply();
    listeners.forEach((l) => l());
  });
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
};

export function useThemePref(): [ThemePref, (p: ThemePref) => void] {
  return [useSyncExternalStore(subscribe, () => pref), setThemePref];
}
