// The "pages" the app has: the game itself (`/`, or `/r/ABCD` inside a room), /changelog and /map-editor. The server
// answers every unknown path with index.html, so each address works when typed in, shared or reloaded. Moving between
// them with the links below does not reload the page, so the websocket stays connected and "Back to lobby" returns to the
// live lobby at once.
import { MouseEvent, useCallback, useEffect, useState } from 'react';
import { roomFromPath, roomPath } from './roomStore';

export type Page = 'app' | 'changelog' | 'editor';
const PATHS = { changelog: '/changelog', editor: '/map-editor' };
const currentPage = (): Page => {
  const path = location.pathname.replace(/\/+$/, '');
  return path === PATHS.changelog ? 'changelog' : path === PATHS.editor ? 'editor' : 'app';
};

export function useRoute() {
  const [page, setPage] = useState<Page>(currentPage);
  // The room the address names. The other two pages have no room in theirs, but the connection to the room stays open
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
      history.pushState(null, '', to === 'app' ? roomPath(room) : PATHS[to]);
      setPage(to);
    },
    [room],
  );
  /** Move to a room's address (or to the start page, with `null`). `replace` doesn't add a step to the browser's history. */
  const goRoom = useCallback((code: string | null, how: 'push' | 'replace' = 'push') => {
    if (how === 'replace') history.replaceState(null, '', roomPath(code));
    else history.pushState(null, '', roomPath(code));
    setRoom(code);
    setPage('app');
  }, []);
  return { page, changelog: page === 'changelog', editor: page === 'editor', room, go, goRoom };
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
