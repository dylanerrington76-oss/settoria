// Fetching the map and rules of a finished game (`GET /api/played?room=CODE`) as the two files the results screen
// saves: a map file the lobby's “Upload map…” accepts, and a settings file “Upload settings…” accepts.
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

/** Have the browser save `text` as a file called `fileName`. */
export function saveFile(fileName: string, text: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const a = document.createElement('a');
  a.href = url;
  a.download = fileName;
  document.body.appendChild(a);
  a.click();
  a.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 2000);
}
