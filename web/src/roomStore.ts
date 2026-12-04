// Rooms, from the browser's side: what a room code looks like, the address a room lives at (`/r/ABCD`), and what this
// tab remembers about its seat in each room it has sat in.
//
// A seat is remembered per room, in sessionStorage (so per tab): one tab that has been in two games can't hand the
// token of one to the other, and a reload rejoins the room the address names with the seat it had there. No React in
// here, so the tests can run it in Node (web/scripts/room-test.mjs).

/** The letters in a room code: A to Z without I and O. Keep in step with `LETTERS` in src/rooms.rs. */
const CODE = /^[ABCDEFGHJKLMNPQRSTUVWXYZ]{4}$/;

/** The code in what a person typed (spaces and case don't matter), or `null` if it can't be a room's. */
export function normalizeRoomCode(text: string): string | null {
  const code = text.trim().toUpperCase();
  return CODE.test(code) ? code : null;
}

/** Where a room is: `/r/ABCD`; no room is the start page. */
export const roomPath = (code: string | null): string => (code ? `/r/${code}` : '/');

/** The room an address names, if it is `/r/ABCD` (a trailing slash is fine). */
export function roomFromPath(pathname: string): string | null {
  const m = /^\/r\/([^/]+)\/?$/.exec(pathname);
  if (!m) return null;
  try {
    return normalizeRoomCode(decodeURIComponent(m[1]));
  } catch {
    return null; // a malformed %-escape
  }
}

/** What a tab keeps of its seat in one room. `token` is what the server gave in `welcome`, none until it has. */
export interface SeatRecord {
  name: string;
  color: string;
  token: string | null;
}

/** The part of `Storage` this uses, so a test can stand in for it. */
export type Store = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

const key = (room: string) => `settoria-seat:${room}`;

/** This tab's seat in the room, or `null` if it has none (or what was kept can't be read). */
export function loadSeat(room: string, store: Store = sessionStorage): SeatRecord | null {
  try {
    const v = JSON.parse(store.getItem(key(room)) ?? 'null') as Partial<SeatRecord> | null;
    if (!v || typeof v.name !== 'string' || typeof v.color !== 'string') return null;
    return { name: v.name, color: v.color, token: typeof v.token === 'string' ? v.token : null };
  } catch {
    return null;
  }
}

export function saveSeat(room: string, seat: SeatRecord, store: Store = sessionStorage): void {
  store.setItem(key(room), JSON.stringify(seat));
}

export function forgetSeat(room: string, store: Store = sessionStorage): void {
  store.removeItem(key(room));
}

/** The seat token for this room, which is what proves to the server that this tab is its host (`POST /api/maps`). */
export const loadToken = (room: string, store: Store = sessionStorage): string | null => loadSeat(room, store)?.token ?? null;
