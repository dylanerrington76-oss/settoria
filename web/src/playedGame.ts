// Fetching the map and rules of a finished game (`GET /api/played?room=CODE`) as the two files the results screen
// saves: a map file the lobby's “Upload map…” accepts, and a settings file “Upload settings…” accepts. Also the
// replay of that game (`GET /api/replay?room=CODE`), which the replay page opens.
// No React in here, so the tests can run it in Node.

export type PlayedPart = 'map' | 'settings';

export type PlayedResult =
  | { ok: true; fileName: string; text: string }
  | { ok: false; issues: string[] };

/** The part of `fetch` this uses, so a test can stand in for the network. */
export type Get = (url: string, init: { headers: Record<string, string> }) => Promise<{
  status: number;
  text(): Promise<string>;
}>;

/** The same for the replay, which is bytes. */
export type GetBytes = (url: string, init: { headers: Record<string, string> }) => Promise<{
  status: number;
  text(): Promise<string>;
  arrayBuffer(): Promise<ArrayBuffer>;
}>;

export type ReplayResult =
  | { ok: true; fileName: string; bytes: Uint8Array<ArrayBuffer> }
  | { ok: false; issues: string[] };

const object = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;

/** A map's name as the start of a file name: "Maritime Southeast Asia" becomes "maritime-southeast-asia". */
export function fileStem(name: unknown): string {
  const stem = typeof name === 'string' ? name.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '-').replace(/^-+|-+$/g, '') : '';
  return stem || 'settoria';
}

/** One of the two files of the finished game in `room`. Never throws: every failure is an `ok: false` with sentences to show. */
export async function fetchPlayedFile(
  part: PlayedPart,
  token: string | null,
  room: string | null,
  get: Get = (url, init) => fetch(url, init),
): Promise<PlayedResult> {
  const fail = (...issues: string[]): PlayedResult => ({ ok: false, issues });
  if (!token || !room) return fail('You need a seat at the table to download this game.');

  let res;
  let json: unknown = null;
  try {
    res = await get(`/api/played?room=${encodeURIComponent(room)}`, { headers: { Authorization: `Bearer ${token}` } });
    json = JSON.parse(await res.text());
  } catch {
    if (!res) return fail('Could not reach the server.');
    // not JSON (a proxy's error page, say): the status below is all there is to go on
  }
  const obj = object(json);
  const map = object(obj?.map);
  const body = object(obj?.[part]);
  if (res.status === 200 && map && body) {
    return { ok: true, fileName: `${fileStem(map.name)}-${part}.json`, text: JSON.stringify(body, null, 2) + '\n' };
  }
  const issues = Array.isArray(obj?.issues) ? obj.issues.filter((x): x is string => typeof x === 'string') : [];
  return fail(...(issues.length > 0 ? issues : [`The server answered ${res.status} and nothing was downloaded.`]));
}

/** The replay of the finished game in `room`, named after its map. Never throws, like `fetchPlayedFile`. */
export async function fetchReplayFile(
  token: string | null,
  room: string | null,
  mapName: string,
  get: GetBytes = (url, init) => fetch(url, init),
): Promise<ReplayResult> {
  const fail = (...issues: string[]): ReplayResult => ({ ok: false, issues });
  if (!token || !room) return fail('You need a seat at the table to download this game.');

  let res;
  try {
    res = await get(`/api/replay?room=${encodeURIComponent(room)}`, { headers: { Authorization: `Bearer ${token}` } });
    if (res.status === 200) {
      return { ok: true, fileName: `${fileStem(mapName)}-replay.strp`, bytes: new Uint8Array(await res.arrayBuffer()) };
    }
  } catch {
    return fail('Could not reach the server.');
  }
  let issues: string[] = [];
  try {
    const found = object(JSON.parse(await res.text()))?.issues;
    if (Array.isArray(found)) issues = found.filter((x): x is string => typeof x === 'string');
  } catch {
    // not JSON (a proxy's error page, say): the status is all there is to go on
  }
  return fail(...(issues.length > 0 ? issues : [`The server answered ${res.status} and nothing was downloaded.`]));
}

/** Have the browser save `data` as a file called `fileName`: text is a JSON file, bytes are just bytes. */
export function saveFile(fileName: string, data: string | Uint8Array<ArrayBuffer>): void {
  const type = typeof data === 'string' ? 'application/json' : 'application/octet-stream';
  const url = URL.createObjectURL(new Blob([data], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = fileName;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 2000);
}
