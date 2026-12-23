// The "pages" the app has: the home page (`/`), the game itself (`/play`, or `/r/ABCD` inside a room), /changelog,
// /map-editor and /replay. The server
// answers every unknown path with index.html, so each address works when typed in, shared or reloaded. Moving between
// them with the links below does not reload the page, so the websocket stays connected and "Back to lobby" returns to the
// live lobby at once.
import { MouseEvent, useCallback, useEffect, useState } from 'react';
import { roomFromPath, roomPath } from './roomStore';

export type Page = 'home' | 'app' | 'changelog' | 'editor' | 'replay';
/** Where the game's start page (create or join a room) lives when no room is open. */
const PLAY = '/play';
const PATHS = { home: '/', changelog: '/changelog', editor: '/map-editor', replay: '/replay' };
const pathFor = (to: Page, room: string | null): string => (to === 'app' ? (room ? roomPath(room) : PLAY) : PATHS[to]);
const currentPage = (): Page => {
  const path = location.pathname.replace(/\/+$/, '');
  if (path === '') return 'home';
  return path === PATHS.changelog ? 'changelog' : path === PATHS.editor ? 'editor' : path === PATHS.replay ? 'replay' : 'app';
};

export function useRoute() {
  const [page, setPage] = useState<Page>(currentPage);
  // Which of the two main pages the changelog, the map editor or the replay page was opened from, so its back link returns there.
  const [origin, setOrigin] = useState<'home' | 'app'>('home');
  // The room the address names. The other pages have no room in theirs, but the connection to the room stays open
  // under them, so `room` is kept while they show and only an address of the game itself changes it.
  const [room, setRoom] = useState<string | null>(() => roomFromPath(location.pathname));
  useEffect(() => {
    const sync = () => {
      const now = currentPage();
      setPage(now);
      if (now === 'app') setRoom(roomFromPath(location.pathname));
    };
    window.addEventListener('popstate', sync); // the browser's own back and forward buttons
    return () => window.removeEventListener('popstate', sync);
  }, []);
  const go = useCallback(
    (to: Page) => {
      history.pushState(null, '', pathFor(to, room));
      if (to !== 'home' && to !== 'app' && (page === 'home' || page === 'app')) setOrigin(page);
      setPage(to);
    },
    [room, page],
  );
  /** Move to a room's address (or to the start page, `/play`, with `null`). `replace` doesn't add a step to the browser's history. */
  const goRoom = useCallback((code: string | null, how: 'push' | 'replace' = 'push') => {
    const path = pathFor('app', code);
    if (how === 'replace') history.replaceState(null, '', path);
    else history.pushState(null, '', path);
    setRoom(code);
    setPage('app');
  }, []);
  return { home: page === 'home', changelog: page === 'changelog', editor: page === 'editor', replay: page === 'replay', origin, room, go, goRoom };
}

/**
 * Click handler for an <a href> that is also handled in the app. A plain left click goes through `go`; a click
 * with a modifier key (open in a new tab, and so on) is left to the browser, so the href still works.
 */
export const linkClick = (go: () => void) => (e: MouseEvent<HTMLAnchorElement>) => {
  if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
  e.preventDefault();
  go();
};
