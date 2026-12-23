// Reads a replay file (written by src/game/replay.rs; the format is in docs/Protocol.md) and rebuilds the game at any
// moment of it. Nothing here knows the rules: the file says how the state changed, frame by frame, and this applies the
// changes in order, with the same code that applies the live game's patches.
//
// A replay file is something a person picked off their disk, so it is not trusted: sizes are capped, every read is
// bounds-checked, and anything that doesn't fit is a `ReplayError` with a sentence to show.
//
// No React in here, so scripts/replay-test.mjs can run it in Node (which is why imports name the `.ts` file).
import { expandBoard } from './boardGeometry.ts';
import { applyOps } from './patch.ts';
import type { BoardData, DevCounts, GameView, LogEvent, PatchOp, PatchStep, Res, WireBoard } from './types';

/** The version of the file format this reads (`REPLAY_VERSION` in src/game/replay.rs). */
export const REPLAY_VERSION = 1;
/** The largest file read, and the largest it may unpack to (the server records at most a quarter of this). */
export const MAX_FILE_BYTES = 8 * 1024 * 1024;
export const MAX_UNPACKED_BYTES = 16 * 1024 * 1024;
const MAX_DEPTH = 32;
/** How often the whole state is kept, so that jumping about doesn't start from the beginning each time. */
const KEYFRAME_EVERY = 50;
/** No list in a game is near this long. A position past it would make a list the page takes for ever to walk. */
const MAX_INDEX = 65_535;

/** What one seat alone is told while a game is being played. A replay has it for every seat. */
export type SeatState = Pick<
  GameView,
  'you' | 'dev_played' | 'ratios' | 'harbours' | 'monopoly_locked' | 'road_building_left' | 'vp_you'
> & { hand: Res; dev: DevCounts; dev_new: DevCounts };

/** The game at one moment: the view everyone is sent (without the board, the log and the countdown) and every seat's own. */
export type ReplayState = Omit<GameView, keyof SeatState | 'board' | 'log' | 'log_start' | 'timer'> & { seats: SeatState[] };

export class ReplayError extends Error {}

const damaged = (what: string) => new ReplayError(`This replay file is damaged: ${what}.`);

/** The file's contents, uncompressed. */
export async function unpackReplay(file: Uint8Array): Promise<Uint8Array> {
  if (file.length > MAX_FILE_BYTES) throw new ReplayError('This file is too big to be a replay.');
  if (file.length < 5 || String.fromCharCode(...file.subarray(0, 4)) !== 'STRP') throw new ReplayError('This is not a Settoria replay file.');
  if (file[4] !== REPLAY_VERSION) throw new ReplayError(`This replay is in format ${file[4]}, and this page reads format ${REPLAY_VERSION}.`);
  if (typeof DecompressionStream === 'undefined') throw new ReplayError('This browser is too old to open replays. Update it and try again.');

  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    const reader = new Blob([file.slice(5)]).stream().pipeThrough(new DecompressionStream('gzip')).getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > MAX_UNPACKED_BYTES) {
        void reader.cancel();
        throw new ReplayError('This file is too big to be a replay.');
      }
      chunks.push(value);
    }
  } catch (e) {
    throw e instanceof ReplayError ? e : damaged('it could not be unpacked');
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.length;
  }
  return out;
}

// The tags of an encoded value, as in src/game/replay.rs.
const [NULL, FALSE, TRUE, INT, FLOAT, STRING, ARRAY, OBJECT, REMOVED] = [0, 1, 2, 3, 4, 5, 6, 7, 8];

/** Reads the unpacked bytes from front to back. */
class Cursor {
  private at = 0;
  private strings: string[] = [];
  private paths: PatchStep[][] = [];
  private readonly data: Uint8Array;
  private readonly utf8 = new TextDecoder('utf-8', { fatal: true });

  constructor(data: Uint8Array) {
    this.data = data;
  }

  get done(): boolean {
    return this.at >= this.data.length;
  }

  private byte(): number {
    if (this.at >= this.data.length) throw damaged('it ends too soon');
    return this.data[this.at++];
  }

  private bytes(n: number): Uint8Array {
    if (n > this.data.length - this.at) throw damaged('it ends too soon');
    this.at += n;
    return this.data.subarray(this.at - n, this.at);
  }

  /** An unsigned LEB128 number. */
  uint(): number {
    let v = 0;
    let scale = 1;
    for (let i = 0; i < 8; i++) {
      const b = this.byte();
      v += (b & 0x7f) * scale;
      if (b < 0x80) return v;
      scale *= 128;
    }
    throw damaged('a number is too long');
  }

  /** How many things follow. Each takes at least a byte, which bounds it. */
  count(): number {
    const n = this.uint();
    if (n > this.data.length - this.at) throw damaged('it ends too soon');
    return n;
  }

  text(): string {
    try {
      return this.utf8.decode(this.bytes(this.uint()));
    } catch (e) {
      throw e instanceof ReplayError ? e : damaged('some text is not readable');
    }
  }

  private string(): string {
    const id = this.uint();
    if (id === this.strings.length) this.strings.push(this.text());
    if (id >= this.strings.length) throw damaged('it names text it never gave');
    return this.strings[id];
  }

  private key(): string {
    const key = this.string();
    // no field of the game is called this, and it means something else to JavaScript
    if (key === '__proto__') throw damaged('a field has a forbidden name');
    return key;
  }

  private index(): number {
    const i = this.uint();
    if (i > MAX_INDEX) throw damaged('it names a place no list has');
    return i;
  }

  private path(): PatchStep[] {
    const id = this.uint();
    if (id === this.paths.length) {
      const steps: PatchStep[] = [];
      for (let n = this.count(); n > 0; n--) steps.push(this.uint() === 0 ? this.key() : this.index());
      this.paths.push(steps);
    }
    if (id >= this.paths.length) throw damaged('it names a field it never gave');
    return this.paths[id];
  }

  value(depth = 0): unknown {
    return this.tagged(this.byte(), depth);
  }

  private tagged(tag: number, depth: number): unknown {
    if (depth > MAX_DEPTH) throw damaged('it is nested too deeply');
    switch (tag) {
      case NULL:
        return null;
      case FALSE:
        return false;
      case TRUE:
        return true;
      case INT: {
        const z = this.uint();
        return z % 2 === 0 ? z / 2 : -(z + 1) / 2;
      }
      case FLOAT: {
        const b = this.bytes(8);
        return new DataView(b.buffer, b.byteOffset, 8).getFloat64(0, true);
      }
      case STRING:
        return this.string();
      case ARRAY: {
        const out: unknown[] = [];
        for (let n = this.count(); n > 0; n--) out.push(this.value(depth + 1));
        return out;
      }
      case OBJECT: {
        const out: Record<string, unknown> = {};
        for (let n = this.count(); n > 0; n--) {
          const key = this.key();
          out[key] = this.value(depth + 1);
        }
        return out;
      }
      default:
        throw damaged('it holds something unknown');
    }
  }

  /** One frame: the time since the one before, the changes, and the new log events. */
  frame(): { ms: number; ops: PatchOp[]; events: LogEvent[] } {
    const ms = this.uint();
    const ops: PatchOp[] = [];
    for (let n = this.count(); n > 0; n--) {
      const path = this.path();
      const tag = this.byte();
      ops.push((tag === REMOVED ? [path] : [path, this.tagged(tag, 0)]) as PatchOp);
    }
    const events: LogEvent[] = [];
    for (let n = this.count(); n > 0; n--) events.push(this.value() as LogEvent);
    return { ms, ops, events };
  }
}

const isObject = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);

/** Enough of a check that the page can draw this: the lists are the lengths the board and the table call for. */
function checkState(state: unknown, board: BoardData, colors?: string[]): ReplayState {
  const s = state as ReplayState;
  const list = (v: unknown, length?: number) => Array.isArray(v) && (length === undefined || v.length === length);
  if (!isObject(state) || !list(s.players) || s.players.length < 2 || s.players.length > 15) throw damaged('it has no table of players');
  const n = colors?.length ?? s.players.length;
  const ok =
    list(s.players, n) &&
    list(s.seats, n) &&
    list(s.buildings, board.vertices.length) &&
    list(s.roads, board.edges.length) &&
    list(s.walls) &&
    list(s.damaged) &&
    list(s.bank, 5) &&
    list(s.trades) &&
    list(s.discards) &&
    isObject(s.settings) &&
    s.seats.every((seat) => isObject(seat) && list(seat.hand, 5) && list(seat.dev, 6) && list(seat.dev_new, 6)) &&
    // (colours end up in the drawing, so they must be plain colours, and they never change in a game)
    s.players.every((p, i) => isObject(p) && typeof p.name === 'string' && /^#[0-9a-f]{6}$/i.test(p.color) && (!colors || p.color === colors[i]));
  if (!ok) throw damaged('the game in it does not add up');
  return s;
}

export interface Replay {
  board: BoardData;
  mapName: string;
  /** The game outlasted what the server records, so the replay stops short of the end. */
  truncated: boolean;
  /** How many moments there are to look at: the start, and one after each frame. */
  length: number;
  /** Milliseconds from the start to moment `i`. */
  timeAt(i: number): number;
  stateAt(i: number): ReplayState;
  /** Every log event up to moment `i`. */
  logAt(i: number): LogEvent[];
  /** Moment `i` as seat `you` would have been sent it, so that the parts of the game screen can draw it. */
  viewAt(i: number, you?: number): GameView;
}

/** Read the unpacked bytes of a replay. Every frame is applied here, so a damaged one is found now and not half way through. */
export function parseReplay(raw: Uint8Array): Replay {
  const cursor = new Cursor(raw);
  let header: { board: WireBoard; map_name: string; frames: number; truncated: boolean };
  let board: BoardData;
  try {
    header = JSON.parse(cursor.text());
    const wire = header.board;
    if (!(wire.hexes.length <= 500 && wire.ports.length <= 3000 && (wire.bridges?.length ?? 0) <= 3000)) throw new Error('too big');
    board = expandBoard(wire);
  } catch {
    throw damaged('its board cannot be read');
  }

  let state = checkState(cursor.value(), board);
  const colors = state.players.map((p) => p.color);
  const events: LogEvent[] = [];
  const frames: PatchOp[][] = [];
  const times: number[] = [];
  const logged: number[] = [];
  const keyframes: ReplayState[] = [];

  const apply = (on: ReplayState, ops: PatchOp[]): ReplayState => {
    try {
      return applyOps(on, ops);
    } catch {
      throw damaged('a change does not fit the game');
    }
  };

  let time = 0;
  // The opening frame belongs to the first moment (it holds the log of the game being set up).
  do {
    const frame = cursor.frame();
    time += frames.length === 0 ? 0 : frame.ms;
    state = checkState(apply(state, frame.ops), board, colors);
    events.push(...frame.events);
    if (frames.length % KEYFRAME_EVERY === 0) keyframes.push(state);
    frames.push(frame.ops);
    times.push(time);
    logged.push(events.length);
  } while (!cursor.done);
  if (frames.length !== header.frames + 1) throw damaged('part of it is missing');

  // The last moment asked for: stepping forward, the usual thing, then applies one frame only.
  let held = { i: 0, state: keyframes[0] };
  const clamp = (i: number) => Math.max(0, Math.min(frames.length - 1, Math.trunc(i) || 0));
  const stateAt = (at: number): ReplayState => {
    const i = clamp(at);
    const key = i - (i % KEYFRAME_EVERY);
    let from = held.i <= i && held.i >= key ? held : { i: key, state: keyframes[key / KEYFRAME_EVERY] };
    while (from.i < i) from = { i: from.i + 1, state: apply(from.state, frames[from.i + 1]) };
    held = from;
    return from.state;
  };

  return {
    board,
    mapName: String(header.map_name),
    truncated: header.truncated === true,
    length: frames.length,
    timeAt: (i) => times[clamp(i)],
    stateAt,
    logAt: (i) => events.slice(0, logged[clamp(i)]),
    viewAt(i, you = 0) {
      const { seats, ...shared } = stateAt(i);
      const count = logged[clamp(i)];
      // the same window of the log as a live view (LOG_WINDOW)
      const start = Math.max(0, count - 25);
      return { ...shared, ...seats[you], board, log: events.slice(start, count), log_start: start, timer: null };
    },
  };
}

export async function readReplay(file: Uint8Array): Promise<Replay> {
  return parseReplay(await unpackReplay(file));
}
