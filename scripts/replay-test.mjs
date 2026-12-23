// Tests for src/replay.ts, which reads replay files.
// Usage: node scripts/replay-test.mjs        (from web/; needs a Node that runs .ts files, 22.18 or later)
//
// There is no server in this test. `replay-golden.strp` is a sample written by the server's recorder, and
// `replay-golden.json` holds the game at each of its moments, taken from the views the server would have sent. The Rust
// test `the_sample_the_browser_reads_is_up_to_date` fails when they are out of date; write them again with
// `UPDATE_GOLDEN=1 cargo test replay`.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { gunzipSync, gzipSync } from 'node:zlib';
import { MAX_UNPACKED_BYTES, ReplayError, parseReplay, readReplay } from '../src/replay.ts';

const file = new Uint8Array(readFileSync(new URL('./replay-golden.strp', import.meta.url)));
const expected = JSON.parse(readFileSync(new URL('./replay-golden.json', import.meta.url), 'utf8'));

let passed = 0;
async function test(name, run) {
  await run();
  passed++;
  console.log(`ok - ${name}`);
}

const replay = await readReplay(file);
const raw = new Uint8Array(gunzipSync(file.subarray(5)));
const pack = (bytes, version = 1) => new Uint8Array([...Buffer.from('STRP'), version, ...gzipSync(bytes)]);
const refused = (promise, words) =>
  assert.rejects(promise, (e) => e instanceof ReplayError && words.test(e.message));

await test('every moment is the game the server had', () => {
  assert.equal(replay.length, expected.states.length);
  expected.states.forEach((want, i) => {
    assert.deepEqual(replay.stateAt(i), want.state, `the state at moment ${i}`);
    assert.equal(replay.timeAt(i), want.ms, `the time at moment ${i}`);
    assert.deepEqual(replay.logAt(i), expected.log.slice(0, want.events), `the log at moment ${i}`);
  });
  assert.equal(replay.truncated, false);
  assert.equal(replay.mapName, 'Sample Île');
});

await test('moments can be visited in any order', () => {
  const n = replay.length;
  for (const i of [n - 1, 0, 7, 3, 4, n - 1, 1, -5, n + 5]) {
    const clamped = Math.max(0, Math.min(n - 1, i));
    assert.deepEqual(replay.stateAt(i), expected.states[clamped].state, `moment ${i}`);
  }
});

await test('a moment can be drawn as any seat saw it', () => {
  const last = replay.length - 1;
  const state = expected.states[last].state;
  for (let seat = 0; seat < state.players.length; seat++) {
    const view = replay.viewAt(last, seat);
    assert.equal(view.you, seat);
    assert.deepEqual(view.hand, state.seats[seat].hand);
    assert.equal(view.board.vertices.length, view.buildings.length);
    assert.equal(view.board.edges.length, view.roads.length);
    assert.deepEqual(view.log, expected.log.slice(view.log_start));
    assert.equal(view.seats, undefined);
    assert.equal(view.timer, null);
  }
  assert.deepEqual(replay.viewAt(last).players.map((p) => p.name), expected.names);
  assert.equal(replay.viewAt(last).phase, 'game_over');
});

await test('other files are refused', async () => {
  await refused(readReplay(new TextEncoder().encode('{"version":1}')), /not a Settoria replay/);
  await refused(readReplay(new Uint8Array()), /not a Settoria replay/);
  await refused(readReplay(pack(raw, 2)), /format 2/);
});

await test('damaged and oversized files are refused', async () => {
  await refused(readReplay(file.subarray(0, file.length - 12)), /damaged/);
  await refused(readReplay(pack(raw.subarray(0, raw.length - 3))), /damaged/);
  await refused(readReplay(pack(new Uint8Array(MAX_UNPACKED_BYTES + 1))), /too big/);
  // every cut and every flipped byte is either read or refused in words, never some other failure
  for (let at = 0; at < raw.length; at += 7) {
    for (const bytes of [raw.subarray(0, at), Uint8Array.from(raw, (b, i) => (i === at ? b ^ 0xff : b))]) {
      try {
        parseReplay(bytes);
      } catch (e) {
        assert.ok(e instanceof ReplayError, `at byte ${at}: ${e.stack}`);
      }
    }
  }
});

console.log(`${passed} tests passed`);
