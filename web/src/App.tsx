import { DragEvent, FormEvent, ReactNode, Suspense, lazy, useCallback, useEffect, useRef, useState } from 'react';
import { ActionIcon, Avatar, Chevron, DieFace, ToolIcon } from './art';
import Board, { EMPTY_IDS } from './Board';
import type { MapZoomApi, ZoomEdge } from './mapZoom';
import Footer from './Footer';
import Home from './Home';
import { IdentityFields, useIdentity } from './JoinFields';
import Lobbies from './Lobbies';
import { MobileTable, useIsPhone } from './Mobile';
import { MAX_FILES_AT_ONCE, UploadResult, uploadMapFile } from './mapUpload';
import { PlayedPart, fetchPlayedFile, fetchReplayFile, saveFile } from './playedGame';
import { ResourcesPanel } from './ResourceCharts';
import { formatLuck, formatPostgame, postgamePercent } from './postgame';
import { GameSettingsPanel, settingsDifferences } from './GameSettings';
import {
  BankRow,
  Chip,
  diamondsInPlay,
  Hand,
  InfoDialog,
  Log,
  Modal,
  PickResourceDialog,
  PlayerRow,
  DiscardPanel,
  AlchemistDialog,
  VolcanoBar,
  SettingsDialog,
  TradeBanners,
  TradeModal,
  pickPlace,
} from './ui';
import { loadSeat } from './roomStore';
import { useRoute } from './route';
import { useGame } from './useGame';
import { useCountdown, shownSecs } from './useCountdown';
import { isOpenTable } from './legal';
import { useLegal } from './useLegal';
import {
  colorName,
  COST_BRIDGE,
  COST_CITY,
  COST_DEV,
  COST_ROAD,
  COST_SETTLEMENT,
  COST_WALL,
  covers,
  DEV_ALCHEMIST,
  GameView,
  LobbyPlayer,
  luminance,
  CLOCK_LABELS,
  CLOCK_TITLES,
  MapInfo,
  MAX_PLAYERS,
  MIN_PLAYERS,
  MONOPOLY_LOCK_CARDS,
  Res,
  RES_IDX,
  RES_NAMES,
  SettingSpec,
  Settings,
  SPEED_ROLL_SECS,
  standardSettings,
  TIMER_MODES,
  TimerMode,
  TimerView,
  total,
} from './types';

// The extra pages are only ever opened from a link, so each is its own file that the browser fetches when that page is
// first shown, instead of every player downloading the map editor along with the game.
const Changelog = lazy(() => import('./Changelog'));
const MapEditor = lazy(() => import('./MapEditor'));
const Replay = lazy(() => import('./ReplayPage'));

/** What shows for the moment it takes to fetch one of those pages. */
const PageLoading = () => (
  <div className="centered">
    <p className="muted">Loading…</p>
  </div>
);

type Send = (msg: object) => void;
type BuildMode = 'road' | 'bridge' | 'settlement' | 'city' | 'wall' | null;
type Dialog = null | 'trade' | 'plenty' | 'monopoly' | 'alchemist' | 'info' | 'settings';

export default function App() {
  const { home, changelog, editor, replay, origin, room, go, goRoom } = useRoute();
  const { screen, error, online, name, send, join, create, leave } = useGame(room, goRoom);

  // The game connection above stays open while the home page or one of the extra pages is showing, so going back
  // (to where the page was opened from) finds the lobby as it was.
  if (home) return <Home onPlay={() => go('app')} onMapEditor={() => go('editor')} onReplay={() => go('replay')} onChangelog={() => go('changelog')} />;
  if (changelog) {
    return (
      <Suspense fallback={<PageLoading />}>
        <Changelog onBack={() => go(origin)} backLabel={origin === 'home' ? 'Home' : undefined} />
      </Suspense>
    );
  }
  if (editor) {
    return (
      <Suspense fallback={<PageLoading />}>
        <MapEditor onBack={() => go(origin)} />
      </Suspense>
    );
  }
  if (replay) {
    return (
      <Suspense fallback={<PageLoading />}>
        <Replay onBack={() => go(origin)} />
      </Suspense>
    );
  }

  let body;
  if (screen.kind === 'game') {
    body = <GameScreen v={screen.view} specs={screen.specs} send={send} room={room} />;
  } else if (screen.kind === 'lobby') {
    body = <Lobby you={screen.you} players={screen.players} timer={screen.timer} settings={screen.settings} specs={screen.setting_specs} map={screen.map} maps={screen.maps} room={room ?? undefined} send={send} onLeave={leave} />;
  } else if (!name) {
    body = room ? (
      <JoinScreen room={room} onJoin={join} onHome={() => goRoom(null)} />
    ) : (
      <Lobbies onCreate={create} onPickRoom={(code) => goRoom(code)} />
    );
  } else {
    body = (
      <div className="centered">
        <div className="panel narrow">
          <h1>Settoria</h1>
          <p className="muted">{online ? 'Joining the table…' : 'Connecting to the server…'}</p>
          <button onClick={leave}>Back</button>
        </div>
      </div>
    );
  }

  return (
    <>
      {screen.kind === 'game' ? (
        body
      ) : (
        <div className="entry">
          {body}
          <Footer onHome={() => go('home')} onChangelog={() => go('changelog')} onMapEditor={() => go('editor')} onReplay={() => go('replay')} />
        </div>
      )}
      {error && (
        <div className="toast" role="alert">
          {error}
        </div>
      )}
      {name && !online && screen.kind !== 'idle' && (
        <div className="offline" role="alert">
          Connection lost. Reconnecting…
        </div>
      )}
    </>
  );
}

/**
 * Colors already taken at the table in this room, polled while the join screen is open (the socket isn't open yet), and
 * whether the room is gone: the server answers `404` for one that isn't open. With no room nothing is taken.
 */
function useRoomInfo(room: string | null): { taken: Set<string>; missing: boolean } {
  const [info, setInfo] = useState({ taken: new Set<string>(), missing: false });
  useEffect(() => {
    setInfo({ taken: new Set(), missing: false });
    if (!room) return;
    let alive = true;
    const poll = () =>
      fetch(`/api/lobby?room=${encodeURIComponent(room)}`, { cache: 'no-store' })
        .then((r) => (r.status === 404 ? null : r.json()))
        .then((j: { taken: string[] } | null) => {
          if (alive) setInfo({ taken: new Set((j?.taken ?? []).map((c) => c.toLowerCase())), missing: j === null });
        })
        .catch(() => {});
    poll();
    const t = window.setInterval(poll, 2000);
    return () => {
      alive = false;
      window.clearInterval(t);
    };
  }, [room]);
  return info;
}

/**
 * Taking a seat in a room (`/r/ABCD`): a name and color. (With no room, `Lobbies` is the start page: the open lobbies,
 * a box for a code, and a way to open a room.)
 */
function JoinScreen({ room, onJoin, onHome }: { room: string; onJoin: (n: string, color: string) => void; onHome: () => void }) {
  const { taken, missing } = useRoomInfo(room);
  const who = useIdentity(taken);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (who.chosen) onJoin(who.name.trim() || 'Player', who.chosen);
  };
  if (missing) {
    return (
      <div className="centered">
        <div className="panel narrow">
          <h1>Settoria</h1>
          <p>
            There is no room <b className="room-code-inline">{room}</b>. It may have closed, or the code may be wrong.
          </p>
          <button className="primary" onClick={onHome}>
            Back
          </button>
        </div>
      </div>
    );
  }
  return (
    <div className="centered">
      <div className="room-entry">
        <form className="panel narrow" onSubmit={submit}>
          <h1>Settoria</h1>
          <p className="muted">
            Joining room <b className="room-code-inline">{room}</b>
          </p>
          <IdentityFields who={who} taken={taken} autoFocus />
          <button className="primary" type="submit" disabled={!who.chosen}>
            Take a seat
          </button>
          <button type="button" className="small" onClick={onHome}>
            Not this room
          </button>
        </form>
      </div>
    </div>
  );
}

/** The room's code in the lobby, and a button that copies the link to send to friends. */
function RoomLine({ code }: { code: string }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    const link = `${location.origin}/r/${code}`;
    navigator.clipboard?.writeText(link).then(
      () => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 2000);
      },
      () => window.prompt('Copy this link:', link),
    );
  };
  return (
    <div className="room-line">
      <span className="muted">Room</span>
      <b className="room-code" aria-label={`Room code ${code.split('').join(' ')}`}>
        {code}
      </b>
      <button type="button" className="small" onClick={copy}>
        {copied ? 'Link copied' : 'Copy invite link'}
      </button>
    </div>
  );
}

/** Who a map is meant for, as the Start button words it: "2", or "3 to 4". */
const playersText = (m: MapInfo): string => (m.players_min === m.players_max ? `${m.players_min}` : `${m.players_min} to ${m.players_max}`);

/** How many of a map's problems are written out before "and N more". */
const SHOWN_ISSUES = 6;

/** What came of the files the host just chose: each one is added (with any warnings) or refused (with every problem). */
function UploadReport({ results, onClose }: { results: UploadResult[]; onClose: () => void }) {
  return (
    <div className="upload-report" role="status">
      <ul>
        {results.map((r, i) =>
          r.ok ? (
            <li key={i}>
              <span aria-hidden="true">✓ </span>
              <b>{r.name}</b> added.
              {r.warnings.length > 0 && (
                <ul className="note">
                  {r.warnings.map((w, j) => (
                    <li key={j}>{w}</li>
                  ))}
                </ul>
              )}
            </li>
          ) : (
            <li key={i} className="bad">
              <span aria-hidden="true">✗ </span>
              <b>{r.file}</b> was not added:
              <ul className="note">
                {r.issues.slice(0, SHOWN_ISSUES).map((w, j) => (
                  <li key={j}>{w}</li>
                ))}
                {r.issues.length > SHOWN_ISSUES && <li>…and {r.issues.length - SHOWN_ISSUES} more.</li>}
              </ul>
            </li>
          ),
        )}
      </ul>
      <button type="button" className="small" onClick={onClose}>
        Dismiss
      </button>
    </div>
  );
}

export function Lobby({
  you,
  players,
  timer,
  settings,
  specs,
  map,
  maps,
  room,
  send,
  onLeave,
}: {
  you: number;
  players: LobbyPlayer[];
  timer: TimerMode;
  settings: Settings;
  /** The numeric settings as the server describes them: labels, standard values and ranges. */
  specs: SettingSpec[];
  map: string;
  maps: MapInfo[];
  /** The room's code, shown for others to join by. (Left out, as in the tests, no code is shown.) */
  room?: string;
  send: Send;
  onLeave: () => void;
}) {
  const host = you === 0;
  // Changes are sent as the whole settings object. Keep the latest one in a ref so two quick
  // changes made before the server answers don't overwrite each other.
  const latest = useRef(settings);
  useEffect(() => {
    latest.current = settings;
  }, [settings]);
  const change = (patch: Partial<Settings>) => {
    latest.current = { ...latest.current, ...patch };
    send({ type: 'set_settings', settings: latest.current });
  };
  // The game mode is not one of the rules that "standard" and a map's suggestions are about: they leave it as it is.
  const reset = () => {
    latest.current = { ...standardSettings(specs), speed: latest.current.speed };
    send({ type: 'set_settings', settings: latest.current });
  };
  // What the server says about the chosen map: the players it is meant for, and the rules it suggests.
  const info = maps.find((m) => m.id === map);
  const suggested = info?.recommended_settings;
  const suggestion = suggested ? settingsDifferences(settings, suggested, specs) : [];
  // Suggested rules are only ever offered. Applying them is the host's choice, made the ordinary way.
  const applySuggested = () => {
    if (!suggested) return;
    latest.current = { ...suggested, speed: latest.current.speed };
    send({ type: 'set_settings', settings: latest.current });
  };
  const wrongCount = !!info && (players.length < info.players_min || players.length > info.players_max);
  const range = info ? playersText(info) : '';
  // Maps for another number of players are greyed out, not disabled: the host may want to pick one while the
  // table fills up, and Start already says what is wrong. A lone host counts as two (the least a game takes),
  // so the picker isn't grey from end to end before the first guest arrives.
  const seated = Math.max(players.length, MIN_PLAYERS);
  const fits = (m: MapInfo) => seated >= m.players_min && seated <= m.players_max;

  // Maps from the host's own files. The server checks them and adds the good ones to everyone's list; the host
  // then has the last one added selected, so a map they upload is one click from being played.
  const [uploading, setUploading] = useState(false);
  const [report, setReport] = useState<UploadResult[]>([]);
  const [dragging, setDragging] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const upload = async (picked: File[]) => {
    if (!host || uploading || picked.length === 0) return;
    setUploading(true);
    setReport([]);
    try {
      const token = room ? (loadSeat(room)?.token ?? null) : null;
      const results: UploadResult[] = [];
      for (const file of picked.slice(0, MAX_FILES_AT_ONCE)) results.push(await uploadMapFile(file, token, room ?? null));
      if (picked.length > MAX_FILES_AT_ONCE) {
        results.push({ ok: false, file: `${picked.length - MAX_FILES_AT_ONCE} more files`, issues: [`Choose at most ${MAX_FILES_AT_ONCE} files at a time.`] });
      }
      const added = results.filter((r): r is Extract<UploadResult, { ok: true }> => r.ok);
      if (added.length > 0) send({ type: 'set_map', map: added[added.length - 1].id });
      setReport(results);
    } finally {
      setUploading(false);
    }
  };
  const carriesFiles = (e: DragEvent) => Array.from(e.dataTransfer.types).includes('Files');
  return (
    <div className="centered">
      <div className="panel lobby">
        <div className="lobby-main">
          <h1>Waiting for players</h1>
          {room && <RoomLine code={room} />}
          <ul className="seats">
            {/* Seated players, then only the next open seat. Once the table is full there is no open seat to show. */}
            {Array.from({ length: Math.min(players.length + 1, MAX_PLAYERS) }, (_, i) => i).map((i) => {
              const p = players[i];
              return (
                <li key={i} className={p ? 'seat taken' : 'seat'}>
                  <Chip color={p?.color} name={p ? colorName(p.color) : undefined} />
                  {p ? (
                    <span>
                      {p.name}
                      {i === you && <em> (you)</em>}
                      {i === 0 && <small className="muted"> host</small>}
                      {p.bot && <small className="muted"> bot</small>}
                    </span>
                  ) : (
                    <span className="muted">Open seat</span>
                  )}
                  {host && p?.bot && (
                    <button
                      type="button"
                      className="small"
                      style={{ marginLeft: 'auto' }}
                      title={`Remove ${p.name}`}
                      aria-label={`Remove ${p.name}`}
                      onClick={() => send({ type: 'remove_bot', seat: i })}
                    >
                      ✕
                    </button>
                  )}
                </li>
              );
            })}
          </ul>
          {host && (
            <button
              type="button"
              className="small"
              style={{ alignSelf: 'flex-start' }}
              disabled={players.length >= MAX_PLAYERS}
              title={players.length >= MAX_PLAYERS ? `The table is full (${MAX_PLAYERS} players, bots included)` : 'Seat a computer player'}
              onClick={() => send({ type: 'add_bot' })}
            >
              Add bot
            </button>
          )}
          <fieldset
            className={'timer-modes' + (dragging ? ' dropping' : '')}
            disabled={!host}
            onDragOver={
              host
                ? (e) => {
                    if (!carriesFiles(e)) return;
                    e.preventDefault();
                    setDragging(true);
                  }
                : undefined
            }
            onDragLeave={host ? (e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setDragging(false) : undefined}
            onDrop={
              host
                ? (e) => {
                    if (!carriesFiles(e)) return;
                    e.preventDefault();
                    setDragging(false);
                    void upload(Array.from(e.dataTransfer.files));
                  }
                : undefined
            }
          >
            <legend>Map</legend>
            <div className="segments maps" role="radiogroup" aria-label="Map">
              {maps.map((m) => {
                const unfit = !fits(m);
                const title = [m.author && `by ${m.author}`, unfit && `${m.name} is for ${playersText(m)} players`].filter(Boolean).join(', ');
                return (
                  <label key={m.id} className={'segment' + (map === m.id ? ' on' : '') + (unfit ? ' unfit' : '')} title={title || undefined}>
                    <input type="radio" name="map" value={m.id} checked={map === m.id} onChange={() => send({ type: 'set_map', map: m.id })} />
                    <span className="seg-name">{m.name}</span>
                    <span className="seg-secs">{m.hexes === 1 ? '1 hex' : `${m.hexes} hexes`}</span>
                    {unfit && <span className="seg-secs seg-note">{playersText(m)} players</span>}
                  </label>
                );
              })}
            </div>
            {host && (
              <div className="map-upload">
                <input
                  ref={picker}
                  type="file"
                  accept=".json,application/json"
                  multiple
                  hidden
                  aria-label="Map file"
                  onChange={(e) => {
                    const files = Array.from(e.target.files ?? []);
                    e.target.value = ''; // so choosing the same file again (after fixing it) still counts
                    void upload(files);
                  }}
                />
                <button type="button" className="small" disabled={uploading} onClick={() => picker.current?.click()}>
                  {uploading ? 'Uploading…' : 'Upload map…'}
                </button>
              </div>
            )}
            {report.length > 0 && <UploadReport results={report} onClose={() => setReport([])} />}
            {suggestion.length > 0 && (
              <div className="map-suggest" role="note">
                <p>
                  <b>{info?.name}</b> suggests different rules: {suggestion.join(', ')}.
                </p>
                {host ? (
                  <button type="button" className="small" onClick={applySuggested}>
                    Apply suggested rules
                  </button>
                ) : (
                  <p className="muted note">The host can apply them.</p>
                )}
              </div>
            )}
            {!host && <p className="muted note">Only the host can change this.</p>}
          </fieldset>
          <fieldset className="timer-modes" disabled={!host}>
            <legend>Game mode</legend>
            <div className="segments" role="radiogroup" aria-label="Game mode">
              <label className={'segment' + (!settings.speed ? ' on' : '')}>
                <input type="radio" name="game-mode" value="classic" checked={!settings.speed} onChange={() => change({ speed: false })} />
                <span className="seg-name">Classic</span>
                <span className="seg-secs">turns</span>
              </label>
              <label className={'segment' + (settings.speed ? ' on' : '')}>
                <input type="radio" name="game-mode" value="speed" checked={settings.speed} onChange={() => change({ speed: true })} />
                <span className="seg-name">Speed</span>
                <span className="seg-secs">roll every {SPEED_ROLL_SECS}s</span>
              </label>
            </div>
            {settings.speed && (
              <p className="muted note">
                No turns: the server rolls the dice every {SPEED_ROLL_SECS} seconds
                {settings.variable_speed &&
                  settings.speed_roll_cap_secs > SPEED_ROLL_SECS &&
                  ` at first, then 1 second longer after every ${settings.speed_step_rolls} roll${settings.speed_step_rolls === 1 ? '' : 's'}, up to ${settings.speed_roll_cap_secs} seconds`}
                , and everyone can build and trade at any time.
              </p>
            )}
            {!host && <p className="muted note">Only the host can change this.</p>}
          </fieldset>
          {!settings.speed && (
            <fieldset className="timer-modes" disabled={!host}>
              <legend>Turn timer</legend>
              <div className="segments" role="radiogroup" aria-label="Turn timer">
                {TIMER_MODES.map((m) => (
                  <label key={m.id} className={'segment' + (timer === m.id ? ' on' : '')}>
                    <input
                      type="radio"
                      name="timer"
                      value={m.id}
                      checked={timer === m.id}
                      onChange={() => send({ type: 'set_timer', mode: m.id })}
                    />
                    <span className="seg-name">{m.label}</span>
                    <span className="seg-secs">{m.secs}s</span>
                  </label>
                ))}
              </div>
              {!host && <p className="muted note">Only the host can change this.</p>}
            </fieldset>
          )}
        </div>
        <div className="lobby-rules">
          <GameSettingsPanel settings={settings} specs={specs} host={host} players={players.length} onChange={change} onReset={reset} />
        </div>
        <div className="lobby-actions">
          {host ? (
            <button className="primary" disabled={players.length < MIN_PLAYERS || wrongCount} onClick={() => send({ type: 'start' })}>
              {players.length < MIN_PLAYERS
                ? `Need at least ${MIN_PLAYERS} players`
                : wrongCount
                  ? `${info?.name} is for ${range} players`
                  : `Start with ${players.length} players`}
            </button>
          ) : (
            <p>Waiting for {players[0]?.name ?? 'the host'} to start…</p>
          )}
          <button onClick={onLeave}>Leave table</button>
        </div>
      </div>
    </div>
  );
}

/** Short text for the status pill above the action bar. */
function statusFor(v: GameView): string {
  const cur = v.players[v.current]?.name;
  const mine = v.current === v.you;
  switch (v.phase) {
    case 'setup': {
      const what = v.setup_needs === 'road' ? 'Road' : v.setup_needs === 'city' ? 'City' : 'Settlement';
      return mine ? `Place ${what}` : `${cur}: Place ${what}`;
    }
    case 'roll':
      return mine ? 'Roll Dice' : `${cur} is rolling`;
    case 'discard': {
      const need = v.discards.find((d) => d[0] === v.you);
      return need ? 'Select Cards to Discard' : 'Waiting for discards';
    }
    case 'move_robber':
      return mine ? 'Move the Robber' : `${cur} is moving the robber`;
    case 'steal':
      return mine ? 'Select Player to Rob' : `${cur} is choosing who to rob`;
    case 'volcano_pick':
      return v.volcano?.player === v.you
        ? pickPlace(v) === 'ranch' ? 'Pick a Resource' : 'Pick a Free Resource'
        : `${v.players[v.volcano?.player ?? v.current]?.name} is picking from the ${pickPlace(v)}`;
    case 'main':
      if (v.settings.speed) return mine ? 'Next robber: you' : `Next robber: ${cur}`;
      return mine ? 'Your Turn' : `${cur}'s Turn`;
    case 'road_building':
      return mine ? `Place ${v.road_building_left} Free Road${v.road_building_left === 1 ? '' : 's'}` : `${cur} is placing roads`;
    case 'special_build':
      return mine ? 'Special Build: Your Turn' : `Special Build: ${cur}`;
    case 'game_over':
      return 'Game Over';
  }
}

/**
 * The same status as `statusFor`, split for the compact chip on the map: a tiny `label` line (what is going on) over a bold
 * `main` line (who, or what you have to do). When it is someone else's move the main line is their name; when it is yours it
 * is the instruction. An empty label means the chip shows one line.
 */
function statusParts(v: GameView): { label: string; main: string } {
  const cur = v.players[v.current]?.name ?? '';
  const mine = v.current === v.you;
  switch (v.phase) {
    case 'setup': {
      const what = v.setup_needs === 'road' ? 'Road' : v.setup_needs === 'city' ? 'City' : 'Settlement';
      return mine ? { label: 'Setup', main: `Place ${what}` } : { label: `Place ${what}`, main: cur };
    }
    case 'roll':
      return mine ? { label: 'Your turn', main: 'Roll Dice' } : { label: 'Rolling', main: cur };
    case 'discard':
      return { label: 'Discard', main: v.discards.some((d) => d[0] === v.you) ? 'Select Cards' : 'Waiting for discards' };
    case 'move_robber':
      return mine ? { label: 'Your turn', main: 'Move the Robber' } : { label: 'Moving the robber', main: cur };
    case 'steal':
      return mine ? { label: 'Your turn', main: 'Select Player to Rob' } : { label: 'Choosing who to rob', main: cur };
    case 'volcano_pick': {
      const place = pickPlace(v);
      return v.volcano?.player === v.you
        ? { label: place[0].toUpperCase() + place.slice(1), main: place === 'ranch' ? 'Pick a Resource' : 'Pick a Free Resource' }
        : { label: `Picking from the ${place}`, main: v.players[v.volcano?.player ?? v.current]?.name ?? cur };
    }
    case 'main':
      return { label: v.settings.speed ? 'Next robber' : 'Turn', main: mine ? 'You' : cur };
    case 'road_building':
      return mine
        ? { label: 'Free roads', main: `Place ${v.road_building_left}` }
        : { label: 'Placing roads', main: cur };
    case 'special_build':
      return { label: 'Special build', main: mine ? 'You' : cur };
    case 'game_over':
      return { label: '', main: 'Game Over' };
  }
}

const fmt = (s: number): string => `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
/** The same, without the leading zero (0:08), for the compact chip. */
const fmtShort = (s: number): string => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

/**
 * The server owns the clock: each game view says how much time was left when it was built, and this counts down from the
 * moment the view arrived (see `useCountdown`: it repaints once a second, as the shown second changes, and not at all
 * while no timer runs). Returns null when no timer runs and nothing overrides it. It turns urgent under 10 seconds. The
 * countdown to the next roll is short (10 seconds, or a little more with a variable roll timer), so it only turns urgent
 * for the last 5. Only the clock components call this, so the repaint doesn't re-render the board.
 */
function useClock(timer: TimerView | null, override?: number) {
  const counted = useCountdown(timer, override !== undefined);
  if (!timer && override === undefined) return null;
  const secs = override !== undefined ? shownSecs(override * 1000) : counted ?? 0;
  return {
    secs,
    urgent: secs < (timer?.kind === 'auto_roll' ? 5 : 10),
    label: timer ? CLOCK_LABELS[timer.kind] : '',
    title: timer ? CLOCK_TITLES[timer.kind] : 'Time left on this turn',
  };
}

/** The countdown beside the status pill (the phone layout's clock). */
function TurnClock({ timer, override }: { timer: TimerView | null; override?: number }) {
  const clock = useClock(timer, override);
  if (!clock) {
    return (
      <div className="pill timer" title="No timer running">
        --:--
      </div>
    );
  }
  return (
    <div className={'pill timer' + (clock.urgent ? ' urgent' : '') + (clock.label ? ' labelled' : '')} title={clock.title} role="timer">
      {clock.label && <span className="timer-label">{clock.label}</span>}
      <span className="timer-value">{fmt(clock.secs)}</span>
    </div>
  );
}

/**
 * The compact status chip over the map: a strip in the colour of the player to move, a tiny label over a bold line (see
 * `statusParts`) and the countdown. It replaces the separate status pill and clock box. When it is your turn to roll, the
 * whole chip is the roll button. What the countdown is for (the old "Next roll" caption) stays in its tooltip.
 */
function TurnChip({ label, main, color, timer, override, onRoll }: { label: string; main: string; color: string | null; timer: TimerView | null; override?: number; onRoll?: () => void }) {
  const clock = useClock(timer, override);
  const body = (
    <>
      {color && <span className="turn-chip-bar" style={{ background: color }} />}
      <span className="turn-chip-text">
        {label && <span className="turn-chip-label">{label}</span>}
        <span className="turn-chip-main">{main}</span>
      </span>
      {clock ? (
        <span className="turn-chip-time" role="timer" title={clock.title} aria-label={`${clock.label || 'Time left'}: ${fmtShort(clock.secs)}`}>
          {fmtShort(clock.secs)}
        </span>
      ) : (
        <span className="turn-chip-time idle" title="No timer running">
          --:--
        </span>
      )}
    </>
  );
  const cls = 'turn-chip' + (clock?.urgent ? ' urgent' : '');
  return onRoll ? (
    <button className={cls} onClick={onRoll} aria-live="polite">
      {body}
    </button>
  ) : (
    <div className={cls} aria-live="polite">
      {body}
    </div>
  );
}

/**
 * Speed mode's replacement for the chip, drawn as two hexagons side by side: the seconds to the next roll (white, red when
 * it is nearly time) and who places the robber on the next 7, in their colour. Only the number is shown for the countdown;
 * what it is for stays in the tooltip and the screen-reader label. `name` is "You" when it is you.
 */
function SpeedHud({ name, color, timer, override }: { name: string; color: string; timer: TimerView | null; override?: number }) {
  const clock = useClock(timer, override);
  // Dark lettering on light colours (yellow, white, khaki...), white on dark ones.
  const dark = luminance(color) > 0.18; // where black and white lettering read equally well
  return (
    <div className="shud">
      <div
        className={'shud-hex shud-time' + (clock?.urgent ? ' urgent' : '')}
        role="timer"
        title={clock?.title ?? 'The dice are not rolling right now'}
        aria-label={clock ? `${clock.secs} seconds to the next roll` : 'No roll countdown running'}
      >
        <span className="shud-num">{clock ? clock.secs : '–'}</span>
      </div>
      <div className={'shud-hex shud-next' + (dark ? ' dark-ink' : '')} style={{ background: color }} title={`${name} ${name === 'You' ? 'place' : 'places'} the robber on the next 7`}>
        <svg className="shud-person" viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="12" cy="7.2" r="4.6" />
          <path d="M3 22v-1.4C3 16.2 6.8 13.6 12 13.6s9 2.6 9 7V22z" />
        </svg>
        <span className="shud-name">{name}</span>
        <span className="shud-sub">on 7</span>
      </div>
    </div>
  );
}

/** The actions that build or buy something: when one of these can be done right now its button gets a green outline. */
const BUILD_KINDS = new Set(['dev', 'diamond', 'road', 'bridge', 'settlement', 'city', 'wall']);

function ActBtn({
  kind,
  badge,
  label,
  title,
  disabled,
  on,
  onClick,
}: {
  kind: 'trade' | 'dev' | 'diamond' | 'road' | 'bridge' | 'settlement' | 'city' | 'wall' | 'turn';
  badge?: number;
  label: string;
  title: string;
  disabled: boolean;
  on?: boolean;
  onClick: () => void;
}) {
  return (
    <button className={'act' + (on ? ' on' : '') + (!disabled && BUILD_KINDS.has(kind) ? ' buildable' : '')} disabled={disabled} onClick={onClick} aria-label={label} title={title}>
      <ActionIcon kind={kind} />
      {badge !== undefined && <span className="act-badge">{badge}</span>}
    </button>
  );
}

const costText = (name: string, c: Res) => {
  const n = ['brick', 'lumber', 'ore', 'grain', 'wool'];
  return `${name}: ` + c.map((x, i) => (x ? `${x} ${n[i]}` : '')).filter(Boolean).join(', ');
};

/**
 * The players' colours by seat, as one array that stays the same array for as long as no colour changes. `v.players` is
 * replaced by any message that touches any player (a hand, who is connected), so a list made from it each time would
 * redraw the memoized board for nothing.
 */
function usePlayerColors(players: GameView['players']): string[] {
  const held = useRef<string[]>([]);
  if (held.current.length !== players.length || players.some((p, i) => p.color !== held.current[i])) held.current = players.map((p) => p.color);
  return held.current;
}

export function GameScreen({ v, specs, send, clockOverride, room }: { v: GameView; /** The numeric settings as the server describes them, to label the rules of the game. */ specs: SettingSpec[]; send: Send; clockOverride?: number; /** The room's code, for the downloads on the results screen. */ room?: string | null }) {
  const [mode, setMode] = useState<BuildMode>(null);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [pips, setPips] = useState(true);
  const [logOpen, setLogOpen] = useState(true);
  const [pick, setPick] = useState<Res>([0, 0, 0, 0, 0]);
  const [statsOpen, setStatsOpen] = useState(true);
  // The sidebar (log, bank, players) can be folded away to give the board the room.
  const [railOpen, setRailOpen] = useState(true);
  // The + and − buttons act on the board through `zoomApi`; `zoomEdge` tells them when the board can go no further.
  const zoomApi = useRef<MapZoomApi | null>(null);
  const [zoomEdge, setZoomEdge] = useState<ZoomEdge>('min');
  const zoomIn = () => zoomApi.current?.zoomIn();
  const zoomOut = () => zoomApi.current?.zoomOut();
  const phone = useIsPhone();

  const speed = v.settings.speed;
  // In Speed mode nobody has a turn: whatever `current` is (setup, the robber), the table is open to everyone in `main`.
  const mine = v.current === v.you;
  const main = v.phase === 'main' && (speed || mine);
  // The Special Build Phase: your mini-turn to build or buy a development card (no trading, no cards played).
  const special = v.phase === 'special_build' && mine;
  // Where you may spend cards: the main phase, or your Special Build mini-turn.
  const builds = main || special;
  const me = v.players[v.you];
  const act = useCallback(
    (a: object) => {
      send(a);
    },
    [send],
  );
  const playerColors = usePlayerColors(v.players);
  // Where things may go: the server doesn't send it, it is worked out here (see legal.ts).
  const legal = useLegal(v);

  // What the board should highlight right now.
  const placing = v.phase === 'setup' || v.phase === 'road_building';
  const vertexTargets =
    mine && v.phase === 'setup'
      ? v.setup_needs === 'city'
        ? legal.cities
        : legal.settlements
      : builds && mode === 'settlement'
        ? legal.settlements
        : builds && mode === 'city'
          ? legal.cities
          : builds && mode === 'wall'
            ? legal.walls
            : EMPTY_IDS;
  const edgeTargets = (mine && placing) || (builds && mode === 'road') ? legal.roads : builds && mode === 'bridge' ? legal.bridges : EMPTY_IDS;
  const hexTargets = mine && v.phase === 'move_robber' ? legal.hexes : EMPTY_IDS;

  // The board is memoized, so what it is handed has to stay the same function until what it reads has changed.
  const { phase, setup_needs: setupNeeds } = v;
  const onVertex = useCallback(
    (i: number) => {
      const city = (mine && phase === 'setup' && setupNeeds === 'city') || (mode === 'city' && builds);
      act({ type: builds && mode === 'wall' ? 'build_wall' : city ? 'build_city' : 'build_settlement', vertex: i });
      setMode(null);
    },
    [act, mine, builds, phase, setupNeeds, mode],
  );
  const onEdge = useCallback(
    (i: number) => {
      act({ type: builds && mode === 'bridge' ? 'build_bridge' : 'build_road', edge: i });
      if (phase === 'main' || phase === 'special_build') setMode(null);
    },
    [act, builds, phase, mode],
  );
  const onHex = useCallback((i: number) => act({ type: 'move_robber', hex: i }), [act]);

  const canDev = (speed ? main : mine && (v.phase === 'roll' || v.phase === 'main')) && !v.dev_played;
  const discardNeed = v.phase === 'discard' ? v.discards.find((d) => d[0] === v.you) : undefined;
  useEffect(() => {
    if (!discardNeed) setPick([0, 0, 0, 0, 0]);
  }, [discardNeed]);

  const pickMode = (m: Exclude<BuildMode, null>) => setMode((cur) => (cur === m ? null : m));
  const afford = (c: Res) => builds && covers(v.hand, c);
  // A build mode left selected when the turn (or the mini-turn) ended, by the clock for one, doesn't carry over to the next.
  useEffect(() => {
    if (!builds) setMode(null);
  }, [builds]);
  // A Road Building card in Speed mode leaves free roads to place whenever you like.
  const freeRoads = main && v.road_building_left > 0;

  const playDev = (k: number) => {
    if (k === 0) act({ type: 'play_knight' });
    else if (k === 1) act({ type: 'play_road_building' });
    else if (k === 2) setDialog('plenty');
    else if (k === 3) setDialog('monopoly');
    else if (k === DEV_ALCHEMIST) setDialog('alchemist');
  };

  const canRoll = mine && v.phase === 'roll';
  // The pill in the log's header: whose turn it is (nobody has one in Speed mode), or who won.
  const logTurn = (() => {
    const who = v.phase === 'game_over' ? v.winner : speed ? null : v.current;
    const p = who === null ? undefined : v.players[who];
    if (!p) return null;
    if (v.phase === 'game_over') return { color: p.color, text: who === v.you ? 'You won' : `${p.name} won` };
    if (v.phase === 'special_build') return { color: p.color, text: who === v.you ? 'Your special build' : `${p.name}\u2019s special build` };
    return { color: p.color, text: who === v.you ? 'Your turn' : `${p.name}\u2019s turn` };
  })();
  // Speed mode with the table open: the countdown and the next robber as two hexagons (see SpeedHud) instead of the chip.
  const speedHud =
    isOpenTable(v) ? (
      <SpeedHud name={mine ? 'You' : v.players[v.current].name} color={v.players[v.current].color} timer={v.timer} override={clockOverride} />
    ) : null;
  const showDice = v.phase !== 'setup';
  const die = v.dice ?? [1, 1];
  const toggleFull = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    else void document.documentElement.requestFullscreen?.();
  };
  const tool = (kind: 'gear' | 'book' | 'expand' | 'info' | 'plus' | 'minus', label: string, fn: () => void, disabled = false): ReactNode => (
    <button className="tool" aria-label={label} title={label} onClick={fn} disabled={disabled}>
      <ToolIcon kind={kind} />
    </button>
  );

  // The parts of the screen that the desktop and the phone layout share. Each is built once and placed by whichever
  // layout is showing (the phone's is in Mobile.tsx).
  const boardEl = (
    <Board
      board={v.board}
      revealed={v.revealed}
      roads={v.roads}
      buildings={v.buildings}
      walls={v.walls}
      damaged={v.damaged}
      lava={v.lava}
      robber={v.robber}
      playerColors={playerColors}
      showPips={pips}
      vertexTargets={vertexTargets}
      edgeTargets={edgeTargets}
      hexTargets={hexTargets}
      onVertex={onVertex}
      onEdge={onEdge}
      onHex={onHex}
      zoomApi={zoomApi}
      onZoomEdge={setZoomEdge}
    />
  );

  const tradeEl = (
    <TradeBanners
      v={v}
      onRespond={(id, accept) => act({ type: 'respond_trade', id, accept })}
      onConfirm={(id, w) => act({ type: 'confirm_trade', id, with: w })}
      onCancel={(id) => act({ type: 'cancel_trade', id })}
    />
  );

  const stealEl =
    mine && v.phase === 'steal' ? (
      <div className="steal-bar">
        <span>Steal a card from</span>
        {v.steal_candidates.map((id) => (
          <button key={id} onClick={() => act({ type: 'steal', victim: id })}>
            <Avatar color={v.players[id].color} size={22} /> {v.players[id].name}
          </button>
        ))}
      </div>
    ) : null;

  const volcanoEl = v.phase === 'volcano_pick' ? <VolcanoBar v={v} onPick={(res) => act({ type: 'volcano_pick', resource: res })} /> : null;

  const discardEl = discardNeed ? (
    <DiscardPanel
      need={discardNeed[1]}
      limit={v.discard_limit_now}
      pick={pick}
      rolled={v.dice ? v.dice[0] + v.dice[1] : null}
      onUnpick={(i) => setPick((p) => p.map((x, j) => (j === i ? x - 1 : x)) as Res)}
      onConfirm={() => act({ type: 'discard', cards: pick })}
    />
  ) : null;

  const handEl = (
    <Hand
      v={v}
      canPlayDev={canDev}
      onPlayDev={playDev}
      pick={discardNeed ? pick : undefined}
      onPick={
        discardNeed
          ? (i) => setPick((p) => (total(p) < discardNeed[1] && p[i] < v.hand[i] ? (p.map((x, j) => (j === i ? x + 1 : x)) as Res) : p))
          : undefined
      }
    />
  );

  const actionEls = (
    <>
      <ActBtn kind="trade" label="Trade" title="Trade with players or the bank" disabled={!main} onClick={() => setDialog('trade')} />
      <ActBtn
        kind="dev"
        label="Buy development card"
        title={costText('Development card', COST_DEV) + ` (${v.deck_left} left)`}
        disabled={!afford(COST_DEV) || v.deck_left === 0}
        onClick={() => act({ type: 'buy_dev' })}
      />
      {diamondsInPlay(v) && (
        <ActBtn
          kind="diamond"
          label="Exchange a diamond for a development card"
          title={`Exchange a diamond for a development card (${me.diamonds} diamond${me.diamonds === 1 ? '' : 's'}, ${v.deck_left} card${v.deck_left === 1 ? '' : 's'} left)`}
          badge={me.diamonds}
          disabled={!builds || me.diamonds === 0 || v.deck_left === 0}
          onClick={() => act({ type: 'buy_dev_with_diamond' })}
        />
      )}
      <ActBtn
        kind="road"
        label="Build road"
        title={freeRoads ? `Road: free (${v.road_building_left} free road${v.road_building_left === 1 ? '' : 's'} left)` : costText('Road', COST_ROAD)}
        badge={me.roads_left}
        on={mode === 'road'}
        disabled={!(afford(COST_ROAD) || freeRoads) || legal.roads.length === 0}
        onClick={() => pickMode('road')}
      />
      {v.settings.bridges && (
        <ActBtn
          kind="bridge"
          label="Build bridge"
          title={costText('Bridge', COST_BRIDGE) + ' (a road over water; uses a road piece)'}
          badge={me.roads_left}
          on={mode === 'bridge'}
          disabled={!afford(COST_BRIDGE) || legal.bridges.length === 0}
          onClick={() => pickMode('bridge')}
        />
      )}
      <ActBtn
        kind="settlement"
        label="Build settlement"
        title={costText('Settlement', COST_SETTLEMENT)}
        badge={me.settlements_left}
        on={mode === 'settlement'}
        disabled={!afford(COST_SETTLEMENT) || legal.settlements.length === 0}
        onClick={() => pickMode('settlement')}
      />
      <ActBtn
        kind="city"
        label="Build city"
        title={costText('City', COST_CITY)}
        badge={me.cities_left}
        on={mode === 'city'}
        disabled={!afford(COST_CITY) || legal.cities.length === 0}
        onClick={() => pickMode('city')}
      />
      {v.settings.city_walls && (
        <ActBtn
          kind="wall"
          label="Build city wall"
          title={costText('City wall', COST_WALL) + ' (the robber has no effect on a walled city)'}
          badge={me.walls_left}
          on={mode === 'wall'}
          disabled={!afford(COST_WALL) || legal.walls.length === 0}
          onClick={() => pickMode('wall')}
        />
      )}
      {!speed && (
        <ActBtn
          kind="turn"
          label={special ? 'Done building' : 'End turn'}
          title={special ? 'Done building: end your Special Build turn' : 'End your turn'}
          disabled={!builds}
          onClick={() => {
            setMode(null);
            act({ type: 'end_turn' });
          }}
        />
      )}
    </>
  );

  // Dialogs, and the end-of-game screen: on top of either layout.
  const dialogEls = (
    <>
      {dialog === 'trade' && (
        <TradeModal
          v={v}
          onClose={() => setDialog(null)}
          onOffer={(give, want) => act({ type: 'offer_trade', give, want })}
          onBank={(give, get) => act({ type: 'bank_trade', give, get })}
        />
      )}
      {dialog === 'plenty' && (
        <PickResourceDialog
          title="Year of Plenty"
          help="Take any 2 resources from the bank."
          count={2}
          bank={v.bank}
          onClose={() => setDialog(null)}
          onPick={(p) => {
            act({ type: 'play_year_of_plenty', a: p[0], b: p[1] });
            setDialog(null);
          }}
        />
      )}
      {dialog === 'alchemist' && (
        <AlchemistDialog
          onClose={() => setDialog(null)}
          onPick={(dice) => {
            act({ type: 'play_alchemist', dice });
            setDialog(null);
          }}
        />
      )}
      {dialog === 'monopoly' && (
        <PickResourceDialog
          title="Monopoly"
          help={
            'Every other player hands you all of the resource you name.' +
            (v.monopoly_locked.some(Boolean)
              ? ` You gave away ${MONOPOLY_LOCK_CARDS} or more of ${RES_IDX.filter((i) => v.monopoly_locked[i])
                  .map((i) => RES_NAMES[i])
                  .join(' and ')} in trades ${speed ? 'since the last roll' : 'this turn'}, so you can't pick ${v.monopoly_locked.filter(Boolean).length === 1 ? 'it' : 'them'} until your next ${speed ? 'roll' : 'turn'}.`
              : '')
          }
          count={1}
          blocked={(i) => v.monopoly_locked[i]}
          onClose={() => setDialog(null)}
          onPick={(p) => {
            act({ type: 'play_monopoly', resource: p[0] });
            setDialog(null);
          }}
        />
      )}
      {dialog === 'info' && <InfoDialog v={v} specs={specs} onClose={() => setDialog(null)} />}
      {dialog === 'settings' && <SettingsDialog pips={pips} onPips={setPips} onFullscreen={toggleFull} onClose={() => setDialog(null)} />}
      {v.phase === 'game_over' && (
        <>
          {statsOpen && <GameOver v={v} send={send} room={room} />}
          <button className="stats-toggle" onClick={() => setStatsOpen(!statsOpen)}>
            {statsOpen ? 'Map' : 'Results'}
          </button>
        </>
      )}
    </>
  );

  if (phone) {
    return (
      <>
        <MobileTable
          v={v}
          status={statusFor(v)}
          board={boardEl}
          overlays={
            <>
              {tradeEl}
              {stealEl}
              {volcanoEl}
            </>
          }
          clock={<TurnClock timer={v.timer} override={clockOverride} />}
          speedHud={speedHud}
          actions={actionEls}
          hand={handEl}
          discard={discardEl}
          dice={die}
          showDice={showDice}
          canRoll={canRoll}
          onRoll={() => act({ type: 'roll' })}
          onSettings={() => setDialog('settings')}
          onInfo={() => setDialog('info')}
          onZoomIn={zoomIn}
          onZoomOut={zoomOut}
          zoomEdge={zoomEdge}
        />
        {dialogEls}
      </>
    );
  }

  return (
    <div className={'table' + (railOpen ? '' : ' rail-collapsed')}>
      <div className="left">
        <main className="stage">
          <nav className="tools" aria-label="Game menu">
            {tool('gear', 'Settings', () => setDialog('settings'))}
            {tool('expand', 'Full screen', toggleFull)}
            {tool('info', 'Game info', () => setDialog('info'))}
            {tool('plus', 'Zoom in', zoomIn, zoomEdge === 'max')}
            {tool('minus', 'Zoom out', zoomOut, zoomEdge === 'min')}
          </nav>

          <button
            className="rail-toggle"
            aria-label={railOpen ? 'Hide sidebar' : 'Show sidebar'}
            title={railOpen ? 'Hide sidebar' : 'Show sidebar'}
            aria-expanded={railOpen}
            aria-controls="game-rail"
            onClick={() => setRailOpen(!railOpen)}
          >
            <Chevron dir={railOpen ? 'right' : 'left'} />
          </button>

          {boardEl}

          {tradeEl}

          {stealEl}

          {volcanoEl}

          {/* The dice, the status box and the clock float over the bottom right of the map */}
          <div className="hud">
            {showDice && (
              <button className={'dice' + (canRoll ? ' ready' : '')} disabled={!canRoll} onClick={() => act({ type: 'roll' })} aria-label={canRoll ? 'Roll dice' : 'Last roll'}>
                <span className="die">
                  <DieFace n={die[0]} />
                </span>
                <span className="die">
                  <DieFace n={die[1]} />
                </span>
              </button>
            )}
            {speedHud ? (
              <>
                <span className="sr-only" aria-live="polite">
                  {statusFor(v)}
                </span>
                {speedHud}
              </>
            ) : (
              <div className="status">
                <TurnChip
                  {...statusParts(v)}
                  color={v.phase === 'game_over' ? null : v.players[v.current].color}
                  timer={v.timer}
                  override={clockOverride}
                  onRoll={canRoll ? () => act({ type: 'roll' }) : undefined}
                />
              </div>
            )}
          </div>
        </main>

        <div className="bottom">
          <div className="handwrap">
            {discardEl}
            <div className="handbar">{handEl}</div>
          </div>

          <div className="actions">{actionEls}</div>
        </div>
      </div>

      <aside id="game-rail" className={'rail' + (v.players.length > 5 ? ' crowded' : '')}>
        <section className={'logunit' + (logOpen ? '' : ' closed')}>
          <button className="logbar" aria-expanded={logOpen} onClick={() => setLogOpen(!logOpen)}>
            <span>Log</span>
            {logTurn && (
              <span className="logturn">
                <i className="logturn-dot" style={{ background: logTurn.color }} />
                <span className="logturn-text">{logTurn.text}</span>
              </span>
            )}
            <Chevron dir={logOpen ? 'up' : 'down'} />
          </button>
          <div className="logpanel">
            <Log lines={v.log} v={v} />
          </div>
        </section>
        <BankRow v={v} />
        <ul className="plist">
          {v.players
            .filter((p) => p.id !== v.you)
            .map((p) => (
              <PlayerRow key={p.id} v={v} id={p.id} />
            ))}
          <PlayerRow v={v} id={v.you} />
        </ul>
      </aside>

      {dialogEls}
    </div>
  );
}

/** Bar chart of how often each dice total (2 to 12) came up this game, under the total number of rolls. */
function RollChart({ counts }: { counts: number[] }) {
  const total = counts.reduce((a, b) => a + b, 0);
  const max = Math.max(1, ...counts);
  const summary = counts.map((n, i) => `${i + 2}: ${n}`).join(', ');
  return (
    <section className="rolls" aria-label="Dice rolls">
      <div className="rolls-total">
        <b>{total}</b> {total === 1 ? 'dice roll' : 'dice rolls'}
      </div>
      {total > 0 ? (
        <>
          <div className="rolls-chart" role="img" aria-label={`Number of times each dice total was rolled. ${summary}.`}>
            {counts.map((n, i) => (
              <div key={i} className="rolls-col">
                <div className="rolls-plot">
                  <span className="rolls-n">{n}</span>
                  {n > 0 && <div className="rolls-bar" style={{ height: `max(3px, calc((100% - 18px) * ${n / max}))` }} />}
                </div>
                <span className="rolls-x">{i + 2}</span>
              </div>
            ))}
          </div>
        </>
      ) : (
        <p className="muted">No dice were rolled.</p>
      )}
    </section>
  );
}

type EndTab = 'results' | 'stats' | 'resources';
const END_TABS: { id: EndTab; label: string }[] = [
  { id: 'results', label: 'Results' },
  { id: 'stats', label: 'Stats' },
  { id: 'resources', label: 'Resources' },
];

function GameOver({ v, send, room }: { v: GameView; send: Send; room?: string | null }) {
  const [tab, setTab] = useState<EndTab>('results');
  const [downloadIssues, setDownloadIssues] = useState<string[]>([]);
  const download = async (part: PlayedPart) => {
    setDownloadIssues([]);
    const result = await fetchPlayedFile(part, room ? (loadSeat(room)?.token ?? null) : null, room ?? null);
    if (result.ok) saveFile(result.fileName, result.text);
    else setDownloadIssues(result.issues);
  };
  const downloadReplay = async () => {
    setDownloadIssues([]);
    const result = await fetchReplayFile(room ? (loadSeat(room)?.token ?? null) : null, room ?? null, v.board.map);
    if (result.ok) saveFile(result.fileName, result.bytes);
    else setDownloadIssues(result.issues);
  };
  const winner = v.winner !== null ? v.players[v.winner] : null;
  const ranked = [...v.players].sort((a, b) => (b.vp_total ?? 0) - (a.vp_total ?? 0));
  // The Diamonds column shows only in a game where somebody earned one.
  const showDiamonds = v.players.some((p) => (p.stats?.diamonds_earned ?? 0) > 0);
  const tabs = (
    <div className="tabs final-tabs" role="tablist" aria-label="Game summary">
      {END_TABS.map((t) => (
        <button
          key={t.id}
          role="tab"
          id={`final-tab-${t.id}`}
          aria-selected={tab === t.id}
          aria-controls={`final-panel-${t.id}`}
          className={tab === t.id ? 'on' : ''}
          onClick={() => setTab(t.id)}
        >
          {t.label}
        </button>
      ))}
    </div>
  );
  const panel = (id: EndTab) => ({
    role: 'tabpanel',
    id: `final-panel-${id}`,
    'aria-labelledby': `final-tab-${id}`,
    className: tab === id ? 'final-panel' : 'final-panel off',
  });
  const borderColor = winner ? winner.color : undefined;
  // Postgame% by player id; stays empty if the stats have not arrived (they come with the game-over view).
  const postgame: Record<number, number> = {};
  if (v.players.every((p) => p.stats)) {
    const shares = postgamePercent(v.players.map((p) => p.stats!.dice_income));
    v.players.forEach((p, i) => {
      postgame[p.id] = shares[i];
    });
  }
  return (
    <Modal title={winner ? `${winner.name} wins!` : 'Game over'} above={tabs}>
      {/* Both panels share one grid cell, so the dialog keeps the size of the taller one when switching tabs. */}
      <div className="final-panels">
        <div {...panel('results')}>
          <div className="final-scroll">
            <table className="final-table" style={{ borderColor }}>
              <thead>
                <tr>
                  <th scope="col">Player</th>
                  <th scope="col">Total points</th>
                  <th scope="col">Settlements</th>
                  <th scope="col">Cities</th>
                  {v.settings.city_walls && <th scope="col">City walls</th>}
                  <th scope="col">Dev cards</th>
                  <th scope="col">Largest army</th>
                  <th scope="col">Longest road</th>
                  {v.settings.harbourmaster && <th scope="col">Harbourmaster</th>}
                </tr>
              </thead>
              <tbody>
                {ranked.map((p) => {
                  const b = p.vp_breakdown;
                  return (
                    <tr key={p.id}>
                      <th scope="row">
                        <div className="who">
                          <Chip color={p.color} />
                          <span>{p.name}</span>
                        </div>
                      </th>
                      <td className="total">{p.vp_total ?? p.vp}</td>
                      <td>{b?.settlements ?? '–'}</td>
                      <td>{b?.cities ?? '–'}</td>
                      {v.settings.city_walls && <td>{b?.city_walls ?? '–'}</td>}
                      <td>{b?.dev_cards ?? '–'}</td>
                      <td>{b?.largest_army ?? '–'}</td>
                      <td>{b?.longest_road ?? '–'}</td>
                      {v.settings.harbourmaster && <td>{b?.harbourmaster ?? '–'}</td>}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          <RollChart counts={v.roll_counts} />
          {/* On this tab, which has room to spare, so the dialog is no taller and "Back to lobby" stays where it was. */}
          <div className="final-downloads">
            <button onClick={() => download('map')} title="The board exactly as it was played. Load it in a lobby with “Upload map…”">
              Download map
            </button>
            <button onClick={() => download('settings')} title="The game rules it was played with. Load them in a lobby with “Upload settings…”">
              Download settings
            </button>
            <button onClick={downloadReplay} title="The whole game, move by move. Watch it on the Replay page (linked from the home page)">
              Download replay
            </button>
          </div>
          {downloadIssues.length > 0 && (
            <p className="final-note" role="alert">
              {downloadIssues.join(' ')}
            </p>
          )}
        </div>
        <div {...panel('stats')}>
          <div className="final-scroll">
            <table className="final-table" style={{ borderColor }}>
              <thead>
                <tr>
                  <th scope="col">Player</th>
                  <th scope="col">Dice income</th>
                  <th scope="col" title="Bought from the deck, with resources or with a diamond">Dev cards</th>
                  {showDiamonds && <th scope="col" title="Diamonds collected from diamond mines">Diamonds</th>}
                  <th scope="col">Trades</th>
                  <th scope="col" title="Resources gained from robs">Robber+</th>
                  <th scope="col" title="Resources lost from robs">Robber-</th>
                  <th scope="col" title="Resources lost from discards for being over the dice limit">Dice-</th>
                  <th scope="col" title="Resources lost to the robber blocking income">Blocked</th>
                  <th scope="col" title="Actual dice production minus the production expected from the roll probabilities">Luck</th>
                  <th scope="col">Postgame%</th>
                </tr>
              </thead>
              <tbody>
                {ranked.map((p) => (
                  <tr key={p.id}>
                    <th scope="row">
                      <div className="who">
                        <Chip color={p.color} />
                        <span>{p.name}</span>
                      </div>
                    </th>
                    <td>{p.stats?.dice_income ?? '–'}</td>
                    <td>{p.stats?.dev_cards_bought ?? '–'}</td>
                    {showDiamonds && <td>{p.stats?.diamonds_earned ?? '–'}</td>}
                    <td>{p.stats?.trades ?? '–'}</td>
                    <td>{p.stats?.robber_gained ?? '–'}</td>
                    <td>{p.stats?.robber_lost ?? '–'}</td>
                    <td>{p.stats?.dice_discarded ?? '–'}</td>
                    <td>{p.stats?.blocked ?? '–'}</td>
                    <td>{p.stats ? formatLuck(p.stats.luck) : '–'}</td>
                    <td>{postgame[p.id] !== undefined ? formatPostgame(postgame[p.id]) : '–'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="final-note">
            Dice income: resource cards received from dice rolls, volcano picks included. Dev cards: bought from the deck, with resources or a diamond. Diamonds: diamonds collected from diamond mines. Trades: completed trades with other players.
            Robber+: cards gained from robs. Robber-: cards lost to robs. Dice-: cards lost by discarding after a 7. Blocked: cards the robber kept your hexes from paying.
          </p>
        </div>
        <div {...panel('resources')}>
          <ResourcesPanel players={ranked} />
        </div>
      </div>
      <div className="modal-actions">
        <button className="primary" onClick={() => send({ type: 'reset' })}>
          Back to lobby
        </button>
      </div>
    </Modal>
  );
}
