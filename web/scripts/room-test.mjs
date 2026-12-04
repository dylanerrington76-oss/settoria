// Tests for src/roomStore.ts and src/mapUpload.ts: what a room code looks like, where a room lives, how a tab keeps its
// seat in each room it has sat in, and that a map is sent to the right room.
//
//   node scripts/room-test.mjs        (Node 22.18+, which runs the .ts files as they are)
import test from 'node:test';
import assert from 'node:assert/strict';
import { forgetSeat, loadSeat, loadToken, normalizeRoomCode, roomFromPath, roomPath, saveSeat } from '../src/roomStore.ts';
import { uploadMapFile } from '../src/mapUpload.ts';

/** A sessionStorage that is a Map. */
const fakeStore = () => {
  const m = new Map();
  return { getItem: (k) => (m.has(k) ? m.get(k) : null), setItem: (k, v) => void m.set(k, String(v)), removeItem: (k) => void m.delete(k), raw: m };
};

test('a room code is four letters, A to Z without I and O, whatever the case or the spaces', () => {
  assert.equal(normalizeRoomCode('abcd'), 'ABCD');
  assert.equal(normalizeRoomCode('  wxyz\n'), 'WXYZ');
  for (const bad of ['', 'ABC', 'ABCDE', 'AB CD', 'ABC1', 'ABCI', 'ABCO', 'ÄBCD', '../..']) assert.equal(normalizeRoomCode(bad), null, bad);
});

test('every letter the server makes codes of is accepted, and nothing else', () => {
  // the server's list (LETTERS in src/rooms.rs)
  const letters = 'ABCDEFGHJKLMNPQRSTUVWXYZ';
  for (const l of letters) assert.equal(normalizeRoomCode(l.repeat(4)), l.repeat(4));
  for (const l of 'IO') assert.equal(normalizeRoomCode(l.repeat(4)), null);
});

test('a room lives at /r/CODE and the start page is /', () => {
  assert.equal(roomPath('ABCD'), '/r/ABCD');
  assert.equal(roomPath(null), '/');
  assert.equal(roomFromPath('/r/ABCD'), 'ABCD');
  assert.equal(roomFromPath('/r/ABCD/'), 'ABCD');
  assert.equal(roomFromPath('/r/abcd'), 'ABCD');
  for (const other of ['/', '/changelog', '/map-editor', '/r', '/r/', '/r/ABC', '/r/ABCD/extra', '/x/r/ABCD', '/r/%E0%A4%A', '/r/ABCI']) {
    assert.equal(roomFromPath(other), null, other);
  }
});

test('a tab keeps a seat for each room, and one room never sees the other', () => {
  const store = fakeStore();
  assert.equal(loadSeat('ABCD', store), null);
  saveSeat('ABCD', { name: 'Ada', color: '#FE5100', token: 'aaaa' }, store);
  saveSeat('WXYZ', { name: 'Ada', color: '#613393', token: 'bbbb' }, store);
  assert.deepEqual(loadSeat('ABCD', store), { name: 'Ada', color: '#FE5100', token: 'aaaa' });
  assert.equal(loadToken('ABCD', store), 'aaaa');
  assert.equal(loadToken('WXYZ', store), 'bbbb');
  assert.equal(loadToken('MMMM', store), null, 'a room the tab has not sat in has no token');

  forgetSeat('ABCD', store);
  assert.equal(loadSeat('ABCD', store), null);
  assert.equal(loadToken('WXYZ', store), 'bbbb', 'forgetting one room leaves the other');
});

test('a seat that has no token yet, and one that was damaged, are read safely', () => {
  const store = fakeStore();
  saveSeat('ABCD', { name: 'Ada', color: '#FE5100', token: null }, store);
  assert.equal(loadSeat('ABCD', store).token, null);
  for (const junk of ['not json', '{"name":1}', 'null', '[]', '{"name":"A","color":"#fff","token":7}']) {
    store.setItem('settoria-seat:ABCD', junk);
    const seat = loadSeat('ABCD', store);
    assert.ok(seat === null || seat.token === null, junk);
  }
});

const file = { name: 'm.json', size: 2, text: async () => '{}' };

test('a map is posted to the room it is for, with that room\'s token', async () => {
  const calls = [];
  const post = async (url, init) => (calls.push({ url, init }), { status: 201, text: async () => JSON.stringify({ id: 'm', name: 'M', warnings: [] }) });
  const r = await uploadMapFile(file, 'tok', 'ABCD', post);
  assert.equal(r.ok, true);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, '/api/maps?room=ABCD');
  assert.equal(calls[0].init.headers.Authorization, 'Bearer tok');
});

test('there is no upload without a seat and a room', async () => {
  const post = async () => assert.fail('nothing should be sent');
  for (const [token, room] of [[null, 'ABCD'], ['tok', null], [null, null]]) {
    const r = await uploadMapFile(file, token, room, post);
    assert.equal(r.ok, false);
    assert.match(r.issues[0], /seat/);
  }
});

test('a room that has gone is answered in words', async () => {
  const post = async () => ({ status: 404, text: async () => JSON.stringify({ issues: ['There is no room with that code. It may have closed.'] }) });
  const r = await uploadMapFile(file, 'tok', 'ABCD', post);
  assert.deepEqual(r, { ok: false, file: 'm.json', issues: ['There is no room with that code. It may have closed.'] });
});
