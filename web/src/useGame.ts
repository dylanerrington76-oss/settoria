import { useCallback, useEffect, useRef, useState } from 'react';
import { expandBoard } from './boardGeometry';
import { applyOps, applyPatch } from './patch';
import { forgetSeat, loadSeat, saveSeat } from './roomStore';
import { setTerrainSpecs } from './terrainSpecs';
import type { GameView, LobbyState, MapInfo, ServerMsg, SettingSpec } from './types';

export type Screen =
  | { kind: 'idle' }
  | ({ kind: 'lobby'; maps: MapInfo[] } & LobbyState)
  /** `specs` is the table of numeric settings, which the rules list in a game is labelled from. */
  | { kind: 'game'; view: GameView; specs: SettingSpec[] };

const IDLE: Screen = { kind: 'idle' };

/** What the page is trying to do about the connection. */
type Want =
  | { kind: 'none' }
  /** Take a seat in a room that exists (or take the seat back that this tab had in it). */
  | { kind: 'join'; room: string; name: string; color: string }
  /** Open a new room and sit in it as host. */
  | { kind: 'create'; name: string; color: string };
const NONE: Want = { kind: 'none' };

/** In a room this tab already has a seat in (a reload, say) the page rejoins it; anywhere else it asks for a name first. */
function wantFor(room: string | null): Want {
  const seat = room ? loadSeat(room) : null;
  return room && seat ? { kind: 'join', room, name: seat.name, color: seat.color } : NONE;
}

/**
 * Websocket connection to the Rust server, for the room the address names (`/r/ABCD`, which the page passes as `room`;
 * `goRoom` changes the address). The reconnect token is kept per room, in sessionStorage (per browser tab), so a page
 * reload rejoins the same seat and a tab that has been in two games can't mix their tokens up.
 *
 * With no room, `create` opens a new one: the connection is made without a room, says `create_room`, and is told the
 * code, which the address then takes. That same connection stays the player's; it is not closed and opened again.
 *
 * The server sends the whole game view (board included, in its short form) once, and after that only what changed
 * (`patch`), so the view the page sees is kept up to date here. If a patch doesn't fit, or one is missed, the whole view is asked for again.
 * The lobby is kept the same way (`lobby`, then `lobby_patch`es), and the maps to choose from are sent once (`maps`),
 * then one at a time as they are uploaded (`map_added`), apart from it. So is the table of numeric settings
 * (`setting_specs`, which the lobby carries too): it outlasts the lobby, because a game labels its rules from it and a seat
 * that rejoins a game is sent no lobby. The table of terrains (`terrain_specs`) comes right after it, and is kept apart from
 * the screen, in `terrainSpecs.ts`: the board, the log and the map editor all read it, and the editor has no connection.
 */
export function useGame(room: string | null, goRoom: (code: string | null, how?: 'push' | 'replace') => void) {
  const [screen, setScreen] = useState<Screen>(IDLE);
  const [error, setError] = useState<string | null>(null);
  const [online, setOnline] = useState(false);
  const [want, setWant] = useState<Want>(() => wantFor(room));
  const ws = useRef<WebSocket | null>(null);
  // The room the open connection is for (none while a new room's code is awaited).
  const attached = useRef<string | null>(null);
  // Always the latest `goRoom`, for the connection to call without being restarted when it changes.
  const goRoomRef = useRef(goRoom);
  goRoomRef.current = goRoom;

  useEffect(() => {
    if (want.kind === 'none') return;
    const { name, color } = want;
    let closed = false;
    let timer: number | undefined;
    // The room this connection is for: known from the start when joining, and once `room_created` arrives when creating.
    // A connection that drops comes back to it, and never opens another room.
    let target: string | null = want.kind === 'join' ? want.room : null;
    attached.current = target;
    const open = () => {
      const proto = location.protocol === 'https:' ? 'wss' : 'ws';
      const sock = new WebSocket(`${proto}://${location.host}/ws${target ? `?room=${target}` : ''}`);
      ws.current = sock;
      // The view as of the last message and that message's number, for the patches that follow it.
      let held: { view: GameView; seq: number } | null = null;
      // The lobby as of the last message, and the maps to choose from: they come apart, and both outlast a game,
      // because the table comes back to a lobby that lists the maps without being sent them again.
      let lobby: LobbyState | null = null;
      let maps: MapInfo[] = [];
      let specs: SettingSpec[] = [];
      const showLobby = () => {
        if (lobby) setScreen({ kind: 'lobby', ...lobby, maps });
      };
      // Set once a whole view or lobby has been asked for, until it arrives: patches in the meantime fit nothing.
      let resyncing = false;
      const resync = (why: unknown) => {
        console.warn('Asking for the whole game view (or lobby) again:', why);
        resyncing = true;
        held = null;
        lobby = null;
        if (sock.readyState === WebSocket.OPEN) sock.send(JSON.stringify({ type: 'resync' }));
      };
      sock.onopen = () => {
        setOnline(true);
        sock.send(
          JSON.stringify(
            target
              ? { type: 'join', name, color, token: loadSeat(target)?.token ?? null, delta: true }
              : { type: 'create_room', name, color, delta: true },
          ),
        );
      };
      sock.onmessage = (e) => {
        const m = JSON.parse(e.data) as ServerMsg;
        switch (m.type) {
          case 'room_created':
            // The room exists and this connection is its host's. The address takes the code without the connection being
            // restarted (`attached` already says it is for this room).
            target = m.code;
            attached.current = m.code;
            goRoomRef.current(m.code, 'push');
            break;
          case 'welcome':
            if (target) saveSeat(target, { name, color, token: m.token });
            break;
          case 'lobby':
            held = null;
            resyncing = false;
            specs = m.setting_specs;
            lobby = { you: m.you, players: m.players, timer: m.timer, settings: m.settings, map: m.map, setting_specs: m.setting_specs };
            showLobby();
            break;
          case 'lobby_patch':
            if (resyncing) break;
            if (!lobby) {
              resync('a lobby patch with no lobby to patch');
              break;
            }
            try {
              lobby = applyOps(lobby, m.ops);
              showLobby();
            } catch (err) {
              resync(err);
            }
            break;
          case 'maps':
            maps = m.maps;
            showLobby();
            break;
          case 'setting_specs':
            specs = m.specs;
            break;
          case 'terrain_specs':
            // Before any lobby or game is drawn (they come after it), so nothing is drawn from the table this replaces.
            setTerrainSpecs(m.specs);
            break;
          case 'map_added':
            // (A map uploaded just as this page joined can be in both `maps` and here: it is listed once.)
            if (!maps.some((x) => x.id === m.map.id)) maps = [...maps, m.map];
            showLobby();
            break;
          case 'game': {
            // The board comes in its short form (see boardGeometry.ts); it is worked out in full here, once, and
            // patches then carry it along untouched. (A server that doesn't send patches sends no `seq` and a
            // whole view every time.)
            let view: GameView;
            try {
              view = { ...m.view, board: expandBoard(m.view.board) };
            } catch (err) {
              console.error('The board could not be read:', err);
              setError('The server sent a board this page cannot read. Reload the page, and if it keeps happening the page and the server are out of step.');
              break;
            }
            held = { view, seq: m.seq ?? -1 };
            lobby = null;
            resyncing = false;
            setScreen({ kind: 'game', view, specs });
            break;
          }
          case 'patch':
            if (resyncing) break;
            if (!held) {
              resync('a patch with no view to patch');
              break;
            }
            try {
              if (m.seq !== held.seq + 1) throw new Error(`patch ${m.seq} came after ${held.seq}`);
              const view = applyPatch(held.view, m);
              held = { view, seq: m.seq };
              setScreen({ kind: 'game', view, specs });
            } catch (err) {
              resync(err);
            }
            break;
          case 'error':
            setError(m.message);
            if (m.code === 'color_taken') {
              // Someone took our color between picking it and joining: back to the join screen of this room.
              if (target) forgetSeat(target);
              closed = true;
              setWant(NONE);
            } else if (m.code === 'no_such_room') {
              // The room has closed (or never was): nothing to reconnect to. Forget the seat and go to the start page.
              if (target) forgetSeat(target);
              closed = true;
              setWant(NONE);
              setScreen(IDLE);
              goRoomRef.current(null, 'replace');
            }
            break;
        }
      };
      sock.onclose = () => {
        setOnline(false);
        if (!closed) timer = window.setTimeout(open, 1000);
      };
    };
    open();
    return () => {
      closed = true;
      window.clearTimeout(timer);
      ws.current?.close();
      attached.current = null;
    };
  }, [want]);

  // The address moved to a room other than the one the connection is for (the browser's back button, say): let go of
  // that connection, and rejoin the new room if this tab has a seat in it. (When the room that was just created takes
  // the address, `attached` is already that room, so nothing happens.)
  useEffect(() => {
    if (room === attached.current) return;
    setWant(wantFor(room));
    setScreen(IDLE);
  }, [room]);

  useEffect(() => {
    if (!error) return;
    const t = window.setTimeout(() => setError(null), 4500);
    return () => window.clearTimeout(t);
  }, [error]);

  const send = useCallback((msg: object) => {
    if (ws.current?.readyState === WebSocket.OPEN) ws.current.send(JSON.stringify(msg));
  }, []);

  /** What the join screen remembers for next time: the name and color last used, in any room. */
  const remember = (n: string, c: string) => {
    sessionStorage.setItem('settoria-prefill', n);
    sessionStorage.setItem('settoria-color', c);
  };

  /** Take a seat in the room the address names. */
  const join = useCallback(
    (n: string, c: string) => {
      if (!room) return;
      remember(n, c);
      setWant({ kind: 'join', room, name: n, color: c });
    },
    [room],
  );

  /** Open a new room and sit in it as host. (The address becomes `/r/CODE` when the server has said what the code is.) */
  const create = useCallback((n: string, c: string) => {
    remember(n, c);
    setWant({ kind: 'create', name: n, color: c });
  }, []);

  /** Give up the seat and go to the start page. */
  const leave = useCallback(() => {
    if (attached.current) forgetSeat(attached.current);
    setWant(NONE);
    setScreen(IDLE);
    goRoomRef.current(null, 'push');
  }, []);

  const name = want.kind === 'none' ? null : want.name;
  return { screen, error, online, name, send, join, create, leave };
}
