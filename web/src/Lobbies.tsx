// The start page of the game (`/play`, where Play on the home page leads): a box for a room code at the top, the lobbies
// that are open to join (listed by `GET /api/rooms`, refreshed every few seconds) and, under them, the way to open a room
// of your own. Choosing a lobby, or typing its code, goes to the room's address (`/r/ABCD`), where a person picks a name
// and color to take a seat (JoinScreen in App.tsx); creating a room asks for them right here.
import { FormEvent, useEffect, useState } from 'react';
import { IdentityFields, useIdentity } from './JoinFields';
import { normalizeRoomCode } from './roomStore';
import { linkClick } from './route';
import type { OpenRoom } from './types';

/** How often the list is asked for again. */
const REFRESH_MS = 3000;

const NO_COLORS = new Set<string>();

/**
 * The lobbies that are open, kept up to date while the page is showing (not while the tab is hidden). `list` is `null`
 * until the first answer; `failed` is set while the server can't be reached, and the last list stays on screen meanwhile.
 */
export function useOpenRooms(): { list: OpenRoom[] | null; failed: boolean } {
  const [state, setState] = useState<{ list: OpenRoom[] | null; failed: boolean }>({ list: null, failed: false });
  useEffect(() => {
    let alive = true;
    const poll = () => {
      if (document.hidden) return;
      fetch('/api/rooms', { cache: 'no-store' })
        .then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
        .then((j: { rooms: OpenRoom[] }) => {
          if (alive) setState({ list: j.rooms, failed: false });
        })
        .catch(() => {
          if (alive) setState((s) => ({ ...s, failed: true }));
        });
    };
    poll();
    const t = window.setInterval(poll, REFRESH_MS);
    document.addEventListener('visibilitychange', poll); // coming back to the tab refreshes at once
    return () => {
      alive = false;
      window.clearInterval(t);
      document.removeEventListener('visibilitychange', poll);
    };
  }, []);
  return state;
}

/** "Join with a room code": the code someone gave you. It only goes to the room's address, where you pick a name and color. */
function JoinByCode({ onPick }: { onPick: (code: string) => void }) {
  const [text, setText] = useState('');
  const code = normalizeRoomCode(text);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (code) onPick(code);
      }}
    >
      <label htmlFor="room-code">Join with a room code</label>
      <div className="code-row">
        <input
          id="room-code"
          className="code-input"
          maxLength={4}
          autoComplete="off"
          autoCapitalize="characters"
          spellCheck={false}
          value={text}
          placeholder="ABCD"
          onChange={(e) => setText(e.target.value.toUpperCase())}
        />
        <button type="submit" className="primary" disabled={!code}>
          Join
        </button>
      </div>
      {text.length === 4 && !code && <p className="muted note">A room code is four letters. It never has an I or an O.</p>}
    </form>
  );
}

/** One open lobby: its code, who is hosting, the map and how full it is. The whole row is the link to it. */
function LobbyRow({ room, onPick }: { room: OpenRoom; onPick: (code: string) => void }) {
  const open = room.max_players - room.players;
  return (
    <li>
      <a
        className="lobby-row"
        href={`/r/${room.code}`}
        onClick={linkClick(() => onPick(room.code))}
        aria-label={`Join room ${room.code.split('').join(' ')}, hosted by ${room.host || 'unknown'}, ${room.players} of ${room.max_players} seats taken`}
      >
        <b className="lobby-code">{room.code}</b>
        <span className="lobby-info">
          <span className="lobby-host">{room.host ? `${room.host}'s table` : 'Open table'}</span>
          <span className="muted lobby-map">{room.map}</span>
        </span>
        <span className="lobby-seats" title={`${open} ${open === 1 ? 'seat' : 'seats'} free`}>
          <span className="lobby-dots" aria-hidden="true">
            {room.colors.map((c, i) => (
              <span key={i} className="chip" style={{ background: c }} />
            ))}
          </span>
          <span className="muted">
            {room.players} of {room.max_players}
          </span>
        </span>
      </a>
    </li>
  );
}

/** "Create a room": a button that opens the name and color to host a table of your own with. */
function CreateRoom({ onCreate }: { onCreate: (name: string, color: string) => void }) {
  const [open, setOpen] = useState(false);
  const who = useIdentity(NO_COLORS);
  if (!open) {
    return (
      <button type="button" className="primary create-room" onClick={() => setOpen(true)}>
        Create a room
      </button>
    );
  }
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (who.chosen) onCreate(who.name.trim() || 'Player', who.chosen);
  };
  return (
    <form className="create-form" onSubmit={submit}>
      <IdentityFields who={who} taken={NO_COLORS} autoFocus />
      <button className="primary" type="submit" disabled={!who.chosen}>
        Create room
      </button>
      <button type="button" className="small" onClick={() => setOpen(false)}>
        Cancel
      </button>
    </form>
  );
}

export default function Lobbies({ onCreate, onPickRoom }: { onCreate: (name: string, color: string) => void; onPickRoom: (code: string) => void }) {
  const { list, failed } = useOpenRooms();
  return (
    <div className="centered">
      <div className="room-entry lobbies">
        <div className="panel narrow">
          <h1>Settoria</h1>
          <JoinByCode onPick={onPickRoom} />
        </div>
        <section className="panel narrow" aria-labelledby="open-lobbies">
          <h2 id="open-lobbies">Open lobbies</h2>
          {list === null ? (
            <p className="muted lobby-empty">{failed ? 'Could not reach the server. Trying again…' : 'Looking for lobbies…'}</p>
          ) : list.length === 0 ? (
            <p className="muted lobby-empty">No lobbies are open right now. Create a room below, and friends can join with its code.</p>
          ) : (
            <ul className="lobby-list" aria-live="polite">
              {list.map((r) => (
                <LobbyRow key={r.code} room={r} onPick={onPickRoom} />
              ))}
            </ul>
          )}
          {list !== null && failed && <p className="warn note">Could not refresh the list. Trying again…</p>}
        </section>
        <div className="panel narrow">
          <CreateRoom onCreate={onCreate} />
        </div>
      </div>
    </div>
  );
}
