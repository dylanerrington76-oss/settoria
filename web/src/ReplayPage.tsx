// The replay page (`/replay`): open a replay file saved from a results screen and watch the game again, a move at a time.
// Everything happens in the browser: the file is not sent anywhere. replay.ts rebuilds each moment of the game from it,
// and this draws it with the same board, bank and log as a live game. Every player's cards are shown.
import { Component, DragEvent, ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Avatar, CountCard, DieFace } from './art';
import Board, { EMPTY_IDS } from './Board';
import type { MapZoomApi, ZoomEdge } from './mapZoom';
import { MAX_FILE_BYTES, Replay as ReplayGame, ReplayError, ReplayState, SeatState, readReplay } from './replay';
import { DEV_NAMES, GameView, RES_NAMES } from './types';
import { BankRow, Bundle, Chip, Log, diamondsInPlay } from './ui';
import './replay.css';

const SPEEDS = [0.5, 1, 2, 4, 10];
/** While playing, each move is held for as long as it took, within these limits (then divided by the speed). */
const MIN_WAIT_MS = 150;
const MAX_WAIT_MS = 2000;
/** How many of the latest log lines are drawn: a long game has thousands, and they are redrawn at every move. */
const LOG_LINES = 100;
/** What the board's click handlers do here: nothing is offered to be clicked. */
const nothing = () => {};

/** "4:07", or "1:02:09" from an hour on. */
function clock(ms: number): string {
  const s = Math.floor(ms / 1000);
  const two = (n: number) => String(n).padStart(2, '0');
  const h = Math.floor(s / 3600);
  return h > 0 ? `${h}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

/** What the table is waiting for, in a sentence. */
function status(v: GameView): string {
  const name = (id: number | null | undefined) => (id !== null && id !== undefined && v.players[id] ? v.players[id].name : 'Somebody');
  const speed = v.settings.speed;
  switch (v.phase) {
    case 'setup':
      return `${name(v.current)} is placing a starting ${v.setup_needs ?? 'piece'}`;
    case 'roll':
      return speed ? 'Waiting for the next roll' : `${name(v.current)} is about to roll`;
    case 'discard':
      return `Discarding: ${v.discards.map(([id, n]) => `${name(id)} ${n}`).join(', ')}`;
    case 'move_robber':
      return `${name(v.current)} is moving the robber`;
    case 'steal':
      return `${name(v.current)} is choosing whom to rob`;
    case 'volcano_pick':
      return `${name(v.volcano?.player)} is picking free resources`;
    case 'road_building':
      return `${name(v.current)} is placing free roads`;
    case 'special_build':
      return `${name(v.current)}: Special Build turn`;
    case 'game_over':
      return v.winner !== null ? `${name(v.winner)} wins!` : 'Game over';
    default:
      return speed ? 'Open table: everyone builds and trades' : `${name(v.current)}'s turn`;
  }
}

/** Everything one player has at this moment: points, cards, awards and the pieces still to place. */
function PlayerCard({ v, seat, id }: { v: GameView; seat: SeatState; id: number }) {
  const p = v.players[id];
  const turn = v.current === id && v.phase !== 'game_over' && !(v.settings.speed && (v.phase === 'main' || v.phase === 'roll'));
  const devs = DEV_NAMES.flatMap((name, i) => {
    const n = seat.dev[i] + seat.dev_new[i];
    return n === 0 ? [] : [`${name}${n > 1 ? ` ×${n}` : ''}`];
  });
  const awards = [
    v.longest_road_holder === id && 'Longest Road',
    v.largest_army_holder === id && 'Largest Army',
    v.harbourmaster_holder === id && 'Harbourmaster',
  ].filter((x): x is string => !!x);
  return (
    <li className={'rp-player' + (turn ? ' turn' : '') + (v.winner === id ? ' won' : '')}>
      <div className="rp-player-head">
        <Avatar color={p.color} size={32} />
        <span className="rp-name" title={p.name}>
          {p.name}
        </span>
        <span className="rp-points">
          <b>{seat.vp_you}</b> {seat.vp_you === 1 ? 'point' : 'points'}
        </span>
      </div>
      <div className="rp-hand" role="group" aria-label={`Hand: ${seat.hand.map((n, i) => `${n} ${RES_NAMES[i]}`).join(', ')}`}>
        {seat.hand.map((n, i) => (
          <CountCard key={i} res={i} n={n} className={'rp-card' + (n === 0 ? ' none' : '')} />
        ))}
        {diamondsInPlay(v) && <CountCard res="diamond" n={p.diamonds} className={'rp-card' + (p.diamonds === 0 ? ' none' : '')} />}
      </div>
      <dl className="rp-facts">
        <div>
          <dt>Longest road</dt>
          <dd>{p.longest_road}</dd>
        </div>
        <div>
          <dt>Knights</dt>
          <dd>{p.knights}</dd>
        </div>
        {v.settings.harbourmaster && (
          <div>
            <dt>Harbour points</dt>
            <dd>{p.harbour_points}</dd>
          </div>
        )}
      </dl>
      <p className="rp-line">
        <span>Development cards:</span> {devs.length > 0 ? devs.join(', ') : 'none'}
      </p>
      <p className="rp-line">
        <span>Left to build:</span> {p.roads_left} roads, {p.settlements_left} settlements, {p.cities_left} cities
        {v.settings.city_walls && `, ${p.walls_left} walls`}
      </p>
      {awards.length > 0 && (
        <p className="rp-awards">
          {awards.map((a) => (
            <span key={a}>{a}</span>
          ))}
        </p>
      )}
    </li>
  );
}

function OpenTrades({ v }: { v: GameView }) {
  if (v.trades.length === 0) return null;
  return (
    <ul className="rp-trades" aria-label="Open trade offers">
      {v.trades.map((t) => {
        const accepted = v.players.filter((p) => t.replies[p.id] === 'accepted').map((p) => p.name);
        return (
          <li key={t.id}>
            <Chip color={v.players[t.from]?.color} />
            <b>{v.players[t.from]?.name}</b> offers <Bundle r={t.give} /> for <Bundle r={t.want} />
            {accepted.length > 0 && <span className="muted">accepted by {accepted.join(', ')}</span>}
          </li>
        );
      })}
    </ul>
  );
}

/** The game being watched: the board and the controls on the left, everything else on the right. */
function Viewer({ replay, onBack, onOpen }: { replay: ReplayGame; onBack: () => void; onOpen: () => void }) {
  const [move, setMove] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const last = replay.length - 1;

  const state: ReplayState = replay.stateAt(move);
  const view = replay.viewAt(move);
  const lines = replay.logAt(move).slice(-LOG_LINES);
  // (one list for the whole replay, so the board only redraws what changed)
  const playerColors = useMemo(() => replay.stateAt(0).players.map((p) => p.color), [replay]);

  const zoomApi = useRef<MapZoomApi | null>(null);
  const [zoomEdge, setZoomEdge] = useState<ZoomEdge>('min');

  const seek = useCallback((to: number) => setMove(Math.max(0, Math.min(last, to))), [last]);
  const step = useCallback(
    (by: number) => {
      setPlaying(false);
      setMove((m) => Math.max(0, Math.min(last, m + by)));
    },
    [last],
  );
  const toggle = useCallback(() => {
    // (pressing play at the end starts over)
    if (!playing && move >= last) setMove(0);
    setPlaying(!playing && last > 0);
  }, [playing, move, last]);

  useEffect(() => {
    if (!playing) return;
    if (move >= last) {
      setPlaying(false);
      return;
    }
    const gap = replay.timeAt(move + 1) - replay.timeAt(move);
    const wait = Math.max(MIN_WAIT_MS, Math.min(MAX_WAIT_MS, gap)) / speed;
    const timer = window.setTimeout(() => seek(move + 1), wait);
    return () => window.clearTimeout(timer);
  }, [playing, move, speed, last, replay, seek]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const on = e.target as HTMLElement;
      // the slider and the speed list use these keys themselves, and space presses whichever button has the focus
      if (e.metaKey || e.ctrlKey || e.altKey || on.tagName === 'INPUT' || on.tagName === 'SELECT') return;
      if (e.key === 'ArrowLeft') step(-1);
      else if (e.key === 'ArrowRight') step(1);
      else if (e.key === 'Home') step(-last);
      else if (e.key === 'End') step(last);
      else if (e.key === ' ' && on.tagName !== 'BUTTON' && on.tagName !== 'A') toggle();
      else return;
      e.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [step, toggle, last]);

  // the newest line stays in sight
  const logBox = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = logBox.current?.querySelector('.log');
    if (el) el.scrollTop = el.scrollHeight;
  }, [move]);

  return (
    <div className="rp">
      <main className="rp-main">
        <header className="rp-top">
          <button className="small" onClick={onBack}>
            Back
          </button>
          <h1>
            {replay.mapName} <span>replay</span>
          </h1>
          <button className="small" onClick={onOpen}>
            Open another
          </button>
        </header>
        {replay.truncated && (
          <p className="rp-note" role="status">
            This game was longer than the server records, so the replay stops before the end.
          </p>
        )}
        <div className="rp-stage">
          <Board
            board={view.board}
            revealed={view.revealed}
            roads={view.roads}
            buildings={view.buildings}
            walls={view.walls}
            damaged={view.damaged}
            lava={view.lava}
            robber={view.robber}
            playerColors={playerColors}
            vertexTargets={EMPTY_IDS}
            edgeTargets={EMPTY_IDS}
            hexTargets={EMPTY_IDS}
            onVertex={nothing}
            onEdge={nothing}
            onHex={nothing}
            zoomApi={zoomApi}
            onZoomEdge={setZoomEdge}
          />
          <div className="rp-zoom">
            <button onClick={() => zoomApi.current?.zoomIn()} disabled={zoomEdge === 'max'} aria-label="Zoom in">
              +
            </button>
            <button onClick={() => zoomApi.current?.zoomOut()} disabled={zoomEdge === 'min'} aria-label="Zoom out">
              −
            </button>
          </div>
          {view.dice && (
            <div className="rp-dice" role="img" aria-label={`Last roll: ${view.dice[0]} and ${view.dice[1]}`}>
              {view.dice.map((n, i) => (
                <span key={i} className="die">
                  <DieFace n={n} />
                </span>
              ))}
            </div>
          )}
        </div>
        <div className="rp-controls">
          <p className="rp-status" aria-live={playing ? 'off' : 'polite'}>
            {status(view)}
          </p>
          <input
            type="range"
            className="rp-slider"
            min={0}
            max={last}
            value={move}
            onChange={(e) => {
              setPlaying(false);
              seek(Number(e.target.value));
            }}
            aria-label="Move"
            aria-valuetext={`Move ${move} of ${last}`}
          />
          <div className="rp-buttons">
            <button onClick={() => step(-last)} disabled={move === 0} aria-label="Go to the start" title="Start (Home)">
              ⏮
            </button>
            <button onClick={() => step(-1)} disabled={move === 0} aria-label="Back one move" title="Back one move (←)">
              ◀
            </button>
            <button className="primary rp-play" onClick={toggle} disabled={last === 0} title="Play or pause (space)">
              {playing ? 'Pause' : 'Play'}
            </button>
            <button onClick={() => step(1)} disabled={move === last} aria-label="Forward one move" title="Forward one move (→)">
              ▶
            </button>
            <button onClick={() => step(last)} disabled={move === last} aria-label="Go to the end" title="End (End)">
              ⏭
            </button>
            <label className="rp-speed">
              Speed
              <select value={speed} onChange={(e) => setSpeed(Number(e.target.value))}>
                {SPEEDS.map((s) => (
                  <option key={s} value={s}>
                    {s}×
                  </option>
                ))}
              </select>
            </label>
            <span className="rp-where">
              Move {move} of {last} · {clock(replay.timeAt(move))}
            </span>
          </div>
        </div>
      </main>
      <aside className="rp-rail">
        <OpenTrades v={view} />
        <ul className="rp-players">
          {view.order.map((id) => (
            <PlayerCard key={id} v={view} seat={state.seats[id]} id={id} />
          ))}
        </ul>
        <BankRow v={view} />
        <section className="logunit" ref={logBox} aria-label="Game log">
          <div className="logpanel">
            <Log lines={lines} v={view} />
          </div>
        </section>
      </aside>
    </div>
  );
}

/** A file can pass the reader's checks and still hold something that cannot be drawn: say so rather than going blank. */
class Guard extends Component<{ onFail: () => void; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch() {
    this.props.onFail();
  }
  render() {
    return this.state.failed ? null : this.props.children;
  }
}

export default function Replay({ onBack }: { onBack: () => void }) {
  const [open, setOpen] = useState<{ replay: ReplayGame; n: number } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  // Files are numbered as they are picked, so that a slow one can't replace one picked after it.
  const picked = useRef(0);

  // Over an open replay the message about another file covers part of the page, so it goes away by itself.
  useEffect(() => {
    if (!open || !problem) return;
    const timer = window.setTimeout(() => setProblem(null), 6000);
    return () => window.clearTimeout(timer);
  }, [open, problem]);

  const load = async (file: File | undefined) => {
    if (!file) return;
    const n = ++picked.current;
    setProblem(null);
    setReading(true);
    try {
      if (file.size > MAX_FILE_BYTES) throw new ReplayError('This file is too big to be a replay.');
      const replay = await readReplay(new Uint8Array(await file.arrayBuffer()));
      if (n === picked.current) setOpen({ replay, n });
    } catch (e) {
      if (n === picked.current) setProblem(e instanceof ReplayError ? e.message : 'This replay could not be opened.');
    } finally {
      if (n === picked.current) setReading(false);
    }
  };

  const drop = (e: DragEvent) => {
    e.preventDefault();
    setOver(false);
    void load(e.dataTransfer.files[0]);
  };

  return (
    <div
      className="rp-page"
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
      }}
      onDrop={drop}
    >
      <input
        ref={input}
        type="file"
        accept=".strp"
        hidden
        onChange={(e) => {
          void load(e.target.files?.[0]);
          e.target.value = ''; // the same file can be picked again
        }}
      />
      {open ? (
        <Guard
          key={open.n}
          onFail={() => {
            setOpen(null);
            setProblem('This replay file is damaged: the game in it cannot be drawn.');
          }}
        >
          <Viewer replay={open.replay} onBack={onBack} onOpen={() => input.current?.click()} />
          {problem && (
            <p className="rp-toast" role="alert">
              {problem}
            </p>
          )}
        </Guard>
      ) : (
        <div className="centered">
          <div className={'panel narrow rp-open' + (over ? ' over' : '')}>
            <h1>Replay</h1>
            <p className="muted">
              Watch a finished game again. Choose a replay file, or drop it here. You save one with “Download replay” on the results screen at the end of a game.
            </p>
            <button className="primary" onClick={() => input.current?.click()} disabled={reading}>
              {reading ? 'Opening…' : 'Open a replay file…'}
            </button>
            {problem && (
              <p className="rp-problem" role="alert">
                {problem}
              </p>
            )}
            <button onClick={onBack}>Back</button>
          </div>
        </div>
      )}
    </div>
  );
}
