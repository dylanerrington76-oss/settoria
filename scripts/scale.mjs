// User scaling and load test for Settoria:
//   1. High-concurrency HTTP load against /, /assets/*, /favicon.png, /api/rooms, and /api/lobby
//   2. Multi-room WebSocket scaling (active rooms x seats playing concurrently + excess /ws load)
//   3. Action-to-broadcast latency (p50/p95/p99) and throughput under load
//
// Usage:
//   node scripts/scale.mjs [options]
//
// Examples:
//   node scripts/scale.mjs                              # auto-spawn server, ramp 50 -> 200 -> 500 users
//   node scripts/scale.mjs --users 1000                 # auto-spawn server, test 1000 virtual users
//   node scripts/scale.mjs --url http://localhost:3000  # test an already-running server
//   node scripts/scale.mjs --stages 50,200,500 --turns 10 --max-p95-ms 200

import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { parseArgs } from 'node:util';
import { fileURLToPath } from 'node:url';
import { applyOps, applyPatch, PatchError } from '../web/src/patch.ts';
import { legalOf } from './legal.mjs';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT_DIR = path.resolve(SCRIPT_DIR, '..');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const pick = (arr) => arr[Math.floor(Math.random() * arr.length)];

function printUsage() {
  console.log(`Settoria user scaling & load test

Usage:
  node scripts/scale.mjs [options]

Options:
  --url <url>             Target running server (e.g. http://127.0.0.1:3000)
  --port <port>           Target running server port on 127.0.0.1
  --spawn                 Force auto-spawning a local server (default if no --url/--port)
  --bin <path>            Server binary path (defaults to target/release/settoria-lan)
  --stages <n1,n2,...>    Comma-separated virtual user stages (default: 50,200,500)
  --users <n>             Single virtual user count (overrides --stages)
  --seats <n>             Active game seats per room, 2..12 (default: 12, or 4 for standard)
  --rooms <n>             Fixed active room count (default: scales with users up to --max-rooms)
  --max-rooms <n>         Max active rooms opened per stage, 1..200 (default: 40)
  --turns <n>             Game turns to play per room in each stage (default: 8)
  --map <id>              Map id for active games (default: earth)
  --http-waves <n>        Concurrent HTTP waves per stage (default: 2)
  --ws-hold-ms <ms>       Hold time for excess WS connections (default: 100)
  --ws-batch <n>          Max concurrent WS handshakes in flight (default: 100)
  --no-delta              Disable delta patches on active seats (default: delta enabled)
  --max-error-rate <pct>  Fail if HTTP or WS error % exceeds this (default: 0)
  --max-p95-ms <ms>       Fail if HTTP or action-to-broadcast p95 exceeds this
  --json                  Also print a JSON summary block at the end
  -h, --help              Show this help
`);
}

function parseConfig() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      url: { type: 'string' },
      port: { type: 'string' },
      spawn: { type: 'boolean', default: false },
      bin: { type: 'string' },
      stages: { type: 'string', default: '50,200,500' },
      users: { type: 'string' },
      seats: { type: 'string' },
      rooms: { type: 'string' },
      'max-rooms': { type: 'string', default: '40' },
      turns: { type: 'string', default: '8' },
      map: { type: 'string', default: 'earth' },
      'http-waves': { type: 'string', default: '2' },
      'ws-hold-ms': { type: 'string', default: '100' },
      'ws-batch': { type: 'string', default: '100' },
      'no-delta': { type: 'boolean', default: false },
      'max-error-rate': { type: 'string', default: '0' },
      'max-p95-ms': { type: 'string' },
      json: { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
  });

  if (values.help) {
    printUsage();
    process.exit(0);
  }

  let baseUrl = values.url;
  if (!baseUrl && (values.port || positionals[0])) {
    const p = values.port ?? positionals[0];
    baseUrl = `http://127.0.0.1:${p}`;
  }
  const shouldSpawn = values.spawn || !baseUrl;

  const stagesRaw = values.users ? [values.users] : values.stages.split(',');
  const stages = stagesRaw.map((s) => Number(s.trim())).filter((n) => Number.isFinite(n) && n >= 1);
  if (stages.length === 0) throw new Error('At least one positive virtual user stage is required');

  const map = values.map;
  const defaultSeats = map === 'standard' ? 4 : 12;
  const seats = values.seats ? Number(values.seats) : defaultSeats;
  if (!Number.isInteger(seats) || seats < 2 || seats > 12) {
    throw new Error(`--seats must be an integer between 2 and 12 (got ${seats})`);
  }

  const fixedRooms = values.rooms !== undefined ? Number(values.rooms) : null;
  const maxRooms = Number(values['max-rooms']);
  const turnsPerStage = Number(values.turns);
  const httpWaves = Number(values['http-waves']);
  const wsHoldMs = Number(values['ws-hold-ms']);
  const wsBatch = Number(values['ws-batch']);
  const maxErrorRate = Number(values['max-error-rate']);
  const maxP95Ms = values['max-p95-ms'] !== undefined ? Number(values['max-p95-ms']) : null;

  if (fixedRooms !== null && (!Number.isInteger(fixedRooms) || fixedRooms < 1 || fixedRooms > 200)) {
    throw new Error('--rooms must be an integer between 1 and 200');
  }
  if (!Number.isInteger(maxRooms) || maxRooms < 1 || maxRooms > 200) {
    throw new Error('--max-rooms must be an integer between 1 and 200');
  }
  if (!Number.isInteger(turnsPerStage) || turnsPerStage < 1) throw new Error('--turns must be >= 1');
  if (!Number.isInteger(httpWaves) || httpWaves < 1) throw new Error('--http-waves must be >= 1');
  if (!Number.isFinite(wsHoldMs) || wsHoldMs < 0) throw new Error('--ws-hold-ms must be >= 0');
  if (!Number.isInteger(wsBatch) || wsBatch < 1) throw new Error('--ws-batch must be >= 1');
  if (!Number.isFinite(maxErrorRate) || maxErrorRate < 0) throw new Error('--max-error-rate must be >= 0');
  if (maxP95Ms !== null && (!Number.isFinite(maxP95Ms) || maxP95Ms <= 0)) throw new Error('--max-p95-ms must be > 0');

  return {
    baseUrl,
    shouldSpawn,
    bin: values.bin ?? null,
    stages,
    seats,
    fixedRooms,
    maxRooms,
    turnsPerStage,
    map,
    httpWaves,
    wsHoldMs,
    wsBatch,
    delta: !values['no-delta'],
    maxErrorRate,
    maxP95Ms,
    json: values.json,
  };
}

// ---- Stats helpers -------------------------------------------------------------------------------

function summarizeLatencies(samples) {
  if (samples.length === 0) {
    return { count: 0, min: 0, mean: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  }
  const sorted = [...samples].sort((a, b) => a - b);
  const pct = (p) => {
    const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
    return sorted[idx];
  };
  const sum = sorted.reduce((acc, v) => acc + v, 0);
  return {
    count: sorted.length,
    min: sorted[0],
    mean: sum / sorted.length,
    p50: pct(50),
    p95: pct(95),
    p99: pct(99),
    max: sorted[sorted.length - 1],
  };
}

const fmtMs = (ms) => `${ms.toFixed(1)}ms`;
const fmtStats = (s) => `n=${s.count} p50=${fmtMs(s.p50)} p95=${fmtMs(s.p95)} p99=${fmtMs(s.p99)} max=${fmtMs(s.max)}`;

async function runPool(items, concurrency, fn) {
  const results = new Array(items.length);
  let next = 0;
  const workers = Array.from({ length: Math.min(concurrency, items.length) }, async () => {
    while (next < items.length) {
      const idx = next++;
      results[idx] = await fn(items[idx], idx);
    }
  });
  await Promise.all(workers);
  return results;
}

// ---- Auto-spawn server management ----------------------------------------------------------------

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on('error', reject);
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      srv.close(() => resolve(addr.port));
    });
  });
}

function findWindowsVcvars() {
  const candidates = [
    'C:\\Program Files\\Microsoft Visual Studio\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat',
    'C:\\Program Files\\Microsoft Visual Studio\\2022\\Community\\VC\\Auxiliary\\Build\\vcvars64.bat',
    'C:\\Program Files\\Microsoft Visual Studio\\2022\\Professional\\VC\\Auxiliary\\Build\\vcvars64.bat',
    'C:\\Program Files\\Microsoft Visual Studio\\2022\\Enterprise\\VC\\Auxiliary\\Build\\vcvars64.bat',
    'C:\\Program Files (x86)\\Microsoft Visual Studio\\2019\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat',
    'C:\\Program Files (x86)\\Microsoft Visual Studio\\2019\\Community\\VC\\Auxiliary\\Build\\vcvars64.bat',
  ];
  return candidates.find((p) => fs.existsSync(p)) ?? null;
}

function resolveServerBinary(explicitBin) {
  const exe = process.platform === 'win32' ? 'settoria-lan.exe' : 'settoria-lan';
  if (explicitBin) {
    const resolved = path.resolve(explicitBin);
    if (!fs.existsSync(resolved)) throw new Error(`Server binary not found at ${resolved}`);
    return { binPath: resolved, profile: 'custom' };
  }

  const releaseBin = path.join(ROOT_DIR, 'target', 'release', exe);
  if (fs.existsSync(releaseBin)) return { binPath: releaseBin, profile: 'release' };

  const debugBin = path.join(ROOT_DIR, 'target', 'debug', exe);
  if (fs.existsSync(debugBin)) return { binPath: debugBin, profile: 'debug' };

  console.log('Building release server binary (cargo build --release --bin settoria-lan)...');
  let res = spawnSync('cargo', ['build', '--release', '--bin', 'settoria-lan'], {
    cwd: ROOT_DIR,
    stdio: 'inherit',
  });
  if (res.status !== 0 && process.platform === 'win32') {
    const vcvars = findWindowsVcvars();
    if (vcvars) {
      res = spawnSync('cmd', ['/c', `call "${vcvars}" && cargo build --release --bin settoria-lan`], {
        cwd: ROOT_DIR,
        stdio: 'inherit',
      });
    }
  }
  if (res.status !== 0 || !fs.existsSync(releaseBin)) {
    throw new Error('Failed to build settoria-lan binary; pass --url/--port or build with cargo first.');
  }
  return { binPath: releaseBin, profile: 'release' };
}

async function startServer(explicitBin) {
  const { binPath, profile } = resolveServerBinary(explicitBin);
  const port = await getFreePort();
  const baseUrl = `http://127.0.0.1:${port}`;
  const logs = [];

  const child = spawn(binPath, [], {
    cwd: ROOT_DIR,
    env: { ...process.env, PORT: String(port) },
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  child.stdout?.on('data', (chunk) => logs.push(chunk.toString()));
  child.stderr?.on('data', (chunk) => logs.push(chunk.toString()));

  const deadline = Date.now() + 15000;
  let ready = false;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`Server exited early with code ${child.exitCode}:\n${logs.join('')}`);
    }
    try {
      const r = await fetch(`${baseUrl}/api/lobby`);
      if (r.ok) {
        ready = true;
        break;
      }
    } catch {
      // Server still binding
    }
    await sleep(50);
  }
  if (!ready) {
    child.kill();
    throw new Error(`Timed out waiting for server at ${baseUrl}:\n${logs.join('')}`);
  }

  return {
    baseUrl,
    profile,
    stop: async () => {
      if (child.exitCode !== null) return;
      child.kill();
      await Promise.race([
        new Promise((resolve) => child.once('exit', resolve)),
        sleep(2000).then(() => {
          if (child.exitCode === null) child.kill('SIGKILL');
        }),
      ]);
    },
  };
}

// ---- HTTP load driver ----------------------------------------------------------------------------

async function discoverSiteAssets(baseUrl) {
  const res = await fetch(`${baseUrl}/`);
  if (!res.ok) throw new Error(`GET / returned ${res.status}`);
  const html = await res.text();
  const assets = new Set(['/favicon.png']);
  for (const match of html.matchAll(/(?:src|href)=["'](\/assets\/[^"']+)["']/g)) {
    assets.add(match[1]);
  }
  return [...assets];
}

async function fetchMeasured(url, acceptEncoding) {
  const t0 = performance.now();
  try {
    const res = await fetch(url, {
      headers: acceptEncoding ? { 'Accept-Encoding': acceptEncoding } : undefined,
    });
    const buf = new Uint8Array(await res.arrayBuffer());
    const dt = performance.now() - t0;
    return { ok: res.ok, status: res.status, bytes: buf.byteLength, ms: dt, buf };
  } catch (err) {
    return { ok: false, status: 0, bytes: 0, ms: performance.now() - t0, error: String(err) };
  }
}

async function runHttpColdLoadStage(baseUrl, assetPaths, users, waves) {
  const pageMs = [];
  const assetMs = [];
  const apiMs = [];
  let totalRequests = 0;
  let errors = 0;
  let totalBytes = 0;
  const errorSamples = [];

  const tStart = performance.now();
  for (let w = 0; w < waves; w++) {
    await Promise.all(
      Array.from({ length: users }, async () => {
        totalRequests++;
        const page = await fetchMeasured(`${baseUrl}/`, 'br, gzip');
        pageMs.push(page.ms);
        totalBytes += page.bytes;
        if (!page.ok) {
          errors++;
          if (errorSamples.length < 5) errorSamples.push(`GET / -> ${page.status || page.error}`);
        }

        const assetResults = await Promise.all(
          assetPaths.map((p) => fetchMeasured(`${baseUrl}${p}`, 'br, gzip')),
        );
        for (let i = 0; i < assetResults.length; i++) {
          totalRequests++;
          const r = assetResults[i];
          assetMs.push(r.ms);
          totalBytes += r.bytes;
          if (!r.ok) {
            errors++;
            if (errorSamples.length < 5) errorSamples.push(`GET ${assetPaths[i]} -> ${r.status || r.error}`);
          }
        }

        totalRequests += 2;
        const [lobbyRes, roomsRes] = await Promise.all([
          fetchMeasured(`${baseUrl}/api/lobby`),
          fetchMeasured(`${baseUrl}/api/rooms`),
        ]);
        apiMs.push(lobbyRes.ms, roomsRes.ms);
        totalBytes += lobbyRes.bytes + roomsRes.bytes;

        for (const [label, r, field] of [
          ['/api/lobby', lobbyRes, 'taken'],
          ['/api/rooms', roomsRes, 'rooms'],
        ]) {
          let valid = r.ok;
          if (r.ok) {
            try {
              const parsed = JSON.parse(new TextDecoder().decode(r.buf));
              valid = Array.isArray(parsed[field]);
            } catch {
              valid = false;
            }
          }
          if (!valid) {
            errors++;
            if (errorSamples.length < 5) errorSamples.push(`GET ${label} -> ${r.status || r.error || 'bad json'}`);
          }
        }
      }),
    );
  }
  const durationSec = (performance.now() - tStart) / 1000;
  const allMs = [...pageMs, ...assetMs, ...apiMs];

  return {
    users,
    waves,
    totalRequests,
    errors,
    errorRatePct: totalRequests > 0 ? (errors / totalRequests) * 100 : 0,
    errorSamples,
    totalBytes,
    durationSec,
    rps: totalRequests / durationSec,
    mbPerSec: totalBytes / (1024 * 1024) / durationSec,
    overall: summarizeLatencies(allMs),
    page: summarizeLatencies(pageMs),
    assets: summarizeLatencies(assetMs),
    api: summarizeLatencies(apiMs),
  };
}

// ---- WebSocket game client & excess WS load ------------------------------------------------------

class RoomSeatClient {
  constructor(wsBaseUrl, name, delta) {
    this.wsBaseUrl = wsBaseUrl;
    this.name = name;
    this.delta = delta;
    this.roomCode = null;
    this.token = null;
    this.lobby = null;
    this.view = null;
    this.seq = null;
    this.maps = [];
    this.specs = null;
    this.errors = [];
    this.resyncs = 0;
    this.msgCount = 0;
    this.bytesReceived = 0;
    this.updateWaiters = new Set();
    this.ws = null;
  }

  connect(roomCode = null) {
    return new Promise((resolve, reject) => {
      const targetUrl = roomCode ? `${this.wsBaseUrl}?room=${roomCode}` : this.wsBaseUrl;
      const ws = new WebSocket(targetUrl);
      this.ws = ws;
      let settled = false;

      const fail = (err) => {
        if (!settled) {
          settled = true;
          reject(err);
        }
      };

      ws.addEventListener('open', () => {
        const msg = roomCode
          ? { type: 'join', name: this.name, token: this.token, delta: this.delta }
          : { type: 'create_room', name: this.name, delta: this.delta };
        ws.send(JSON.stringify(msg));
      });

      ws.addEventListener('error', () => {
        fail(new Error(`WebSocket error for ${this.name}`));
      });

      ws.addEventListener('close', () => {
        fail(new Error(`WebSocket closed before welcome/state for ${this.name}`));
      });

      ws.addEventListener('message', (e) => {
        const raw = typeof e.data === 'string' ? e.data : '';
        this.bytesReceived += raw.length;
        const m = JSON.parse(raw);

        if (m.type === 'room_created') {
          this.roomCode = m.code;
          return;
        }
        if (m.type === 'welcome') {
          this.token = m.token;
          return;
        }
        if (m.type === 'maps') {
          this.maps = m.maps;
          return;
        }
        if (m.type === 'map_added') {
          this.maps.push(m.map);
          return;
        }
        if (m.type === 'setting_specs') {
          this.specs = m.specs;
          return;
        }
        if (m.type === 'error') {
          this.errors.push(m);
          if (!settled && !this.token) {
            fail(new Error(`Join/create refused for ${this.name}: ${m.message}`));
          }
          this.notify();
          return;
        }

        if (m.type === 'lobby') {
          this.lobby = m;
          this.view = null;
          this.seq = null;
        } else if (m.type === 'lobby_patch') {
          if (this.lobby) this.lobby = applyOps(this.lobby, m.ops);
        } else if (m.type === 'game') {
          this.view = m.view;
          this.seq = m.seq ?? null;
        } else if (m.type === 'patch') {
          if (!this.view || this.seq === null || m.seq !== this.seq + 1) {
            this.resyncs++;
            this.send({ type: 'resync' });
            return;
          }
          try {
            this.view = applyPatch(this.view, m);
            this.seq = m.seq;
          } catch (err) {
            if (err instanceof PatchError) {
              this.resyncs++;
              this.send({ type: 'resync' });
              return;
            }
            throw err;
          }
        }

        this.msgCount++;
        if (!settled && (this.lobby || this.view)) {
          settled = true;
          resolve();
        }
        this.notify();
      });
    });
  }

  notify() {
    for (const fn of [...this.updateWaiters]) fn();
  }

  waitFor(predicate, timeoutMs = 8000) {
    if (predicate()) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.updateWaiters.delete(check);
        const info = `lobbyPlayers=${this.lobby?.players?.length ?? 'none'} map=${this.lobby?.map ?? '-'} phase=${this.view?.phase ?? '-'} errs=${JSON.stringify(this.errors.slice(-2))}`;
        reject(new Error(`Timed out waiting for client state (${this.name} in ${this.roomCode ?? 'room'}; ${info})`));
      }, timeoutMs);
      const check = () => {
        if (predicate()) {
          clearTimeout(timer);
          this.updateWaiters.delete(check);
          resolve();
        }
      };
      this.updateWaiters.add(check);
    });
  }

  send(msg) {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(msg));
    }
  }

  close() {
    if (this.ws && (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)) {
      this.ws.close();
    }
  }
}

async function runOneExcessWsUser(wsBaseUrl, roomCode, name, holdMs) {
  const t0 = performance.now();
  return new Promise((resolve) => {
    let done = false;
    const finish = (ok, ms, errMsg = null) => {
      if (done) return;
      done = true;
      resolve({ ok, ms, errMsg });
    };

    let ws;
    try {
      ws = new WebSocket(`${wsBaseUrl}?room=${roomCode}`);
    } catch (err) {
      return finish(false, performance.now() - t0, String(err));
    }

    const timeout = setTimeout(() => {
      try { ws.close(); } catch {}
      finish(false, performance.now() - t0, 'timeout');
    }, Math.max(5000, holdMs + 3000));

    ws.addEventListener('open', () => {
      ws.send(JSON.stringify({ type: 'join', name }));
    });

    ws.addEventListener('message', (e) => {
      const m = JSON.parse(e.data);
      const dt = performance.now() - t0;
      if (m.type === 'error' && (/full/i.test(m.message) || /progress/i.test(m.message))) {
        setTimeout(() => {
          clearTimeout(timeout);
          try { ws.close(); } catch {}
          finish(true, dt);
        }, holdMs);
      } else if (m.type === 'welcome') {
        clearTimeout(timeout);
        try { ws.close(); } catch {}
        finish(false, dt, 'excess user unexpectedly seated');
      }
    });

    ws.addEventListener('error', () => {
      clearTimeout(timeout);
      finish(false, performance.now() - t0, 'ws error');
    });

    ws.addEventListener('close', () => {
      if (!done) {
        clearTimeout(timeout);
        finish(false, performance.now() - t0, 'closed before refusal');
      }
    });
  });
}

async function runExcessWsWave(wsBaseUrl, roomCodes, count, batchSize, holdMs) {
  if (count <= 0) return { attempts: 0, errors: 0, latencies: [], errorSamples: [], durationSec: 0 };
  const tStart = performance.now();
  const latencies = [];
  const errorSamples = [];
  let errors = 0;

  await runPool(
    Array.from({ length: count }, (_, i) => i),
    batchSize,
    async (idx) => {
      const code = roomCodes[idx % roomCodes.length];
      const res = await runOneExcessWsUser(wsBaseUrl, code, `LoadUser-${idx}`, holdMs);
      if (res.ok) latencies.push(res.ms);
      else {
        errors++;
        if (errorSamples.length < 5) errorSamples.push(res.errMsg ?? 'ws failure');
      }
    },
  );

  return {
    attempts: count,
    errors,
    errorSamples,
    latencies,
    durationSec: (performance.now() - tStart) / 1000,
  };
}

// ---- Active game driver & action-to-broadcast measurement ----------------------------------------

function chooseNextAction(clients) {
  const sampleView = clients[0].view;
  if (!sampleView) return null;

  if (sampleView.phase === 'game_over') {
    return { sender: clients[0], msg: { type: 'reset' }, countTurn: false, resetAll: true };
  }

  if (sampleView.phase === 'discard') {
    for (const c of clients) {
      const need = c.view?.discards?.find((x) => x[0] === c.view.you);
      if (need) {
        const cards = [0, 0, 0, 0, 0];
        let left = need[1];
        const hand = [...c.view.hand];
        while (left > 0) {
          const available = [];
          for (let r = 0; r < 5; r++) if (hand[r] > cards[r]) available.push(r);
          if (available.length === 0) break;
          const r = pick(available);
          cards[r]++;
          left--;
        }
        return { sender: c, msg: { type: 'discard', cards }, countTurn: false };
      }
    }
    return null;
  }

  if (sampleView.phase === 'volcano_pick') {
    const pickerSeat = sampleView.volcano?.player;
    const picker = clients.find((c) => c.view?.you === pickerSeat);
    if (!picker) return null;
    const bankIdx = sampleView.bank.findIndex((n) => n > 0);
    return { sender: picker, msg: { type: 'volcano_pick', resource: bankIdx >= 0 ? bankIdx : 0 }, countTurn: false };
  }

  const cur = clients.find((c) => c.view && c.view.current === c.view.you);
  if (!cur) return null;
  const v = cur.view;

  switch (v.phase) {
    case 'setup':
      if (v.setup_needs === 'road') {
        const roads = legalOf(v).roads;
        if (roads.length > 0) return { sender: cur, msg: { type: 'build_road', edge: pick(roads) }, countTurn: false };
      } else {
        const settlements = legalOf(v).settlements;
        if (settlements.length > 0) return { sender: cur, msg: { type: 'build_settlement', vertex: pick(settlements) }, countTurn: false };
      }
      return null;
    case 'roll':
      return { sender: cur, msg: { type: 'roll' }, countTurn: false };
    case 'move_robber': {
      const hexes = legalOf(v).hexes;
      if (hexes.length > 0) return { sender: cur, msg: { type: 'move_robber', hex: pick(hexes) }, countTurn: false };
      return null;
    }
    case 'steal':
      if (v.steal_candidates?.length > 0) {
        return { sender: cur, msg: { type: 'steal', victim: pick(v.steal_candidates) }, countTurn: false };
      }
      return null;
    case 'road_building': {
      const roads = legalOf(v).roads;
      if (roads.length > 0) return { sender: cur, msg: { type: 'build_road', edge: pick(roads) }, countTurn: false };
      return null;
    }
    case 'main': {
      const legal = legalOf(v);
      if (legal.settlements.length > 0 && v.hand[0] >= 1 && v.hand[1] >= 1 && v.hand[3] >= 1 && v.hand[4] >= 1) {
        return { sender: cur, msg: { type: 'build_settlement', vertex: pick(legal.settlements) }, countTurn: false };
      }
      if (legal.cities.length > 0 && v.hand[2] >= 3 && v.hand[3] >= 2) {
        return { sender: cur, msg: { type: 'build_city', vertex: pick(legal.cities) }, countTurn: false };
      }
      if (legal.roads.length > 0 && v.hand[0] >= 1 && v.hand[1] >= 1) {
        return { sender: cur, msg: { type: 'build_road', edge: pick(legal.roads) }, countTurn: false };
      }
      for (let give = 0; give < 5; give++) {
        if (v.hand[give] >= v.ratios[give]) {
          const get = (give + 1) % 5;
          if (v.bank[get] > 0) {
            return { sender: cur, msg: { type: 'bank_trade', give, get }, countTurn: false };
          }
        }
      }
      return { sender: cur, msg: { type: 'end_turn' }, countTurn: true };
    }
    default:
      return null;
  }
}

async function sendActionAndMeasure(clients, action) {
  const baselineCounts = clients.map((c) => c.msgCount);
  const baselineErrors = action.sender.errors.length;
  const t0 = performance.now();
  action.sender.send(action.msg);

  await Promise.all(
    clients.map((c, idx) =>
      c.waitFor(
        () => c.msgCount > baselineCounts[idx] || (c === action.sender && c.errors.length > baselineErrors),
        8000,
      ),
    ),
  );
  const dt = performance.now() - t0;
  const rejected = action.sender.errors.length > baselineErrors;
  return { dt, rejected };
}

async function resetRoomToLobbyAndRestart(clients) {
  for (const c of clients) {
    if (c.view) {
      const before = c.msgCount;
      c.send({ type: 'reset' });
      await c.waitFor(() => c.msgCount > before && c.lobby !== null && c.view === null, 8000);
    }
  }
  const counts = clients.map((c) => c.msgCount);
  clients[0].send({ type: 'start' });
  await Promise.all(clients.map((c, i) => c.waitFor(() => c.msgCount > counts[i] && c.view !== null, 8000)));
}

async function playRoomTurns(clients, targetTurns) {
  const actionLatencies = [];
  let actions = 0;
  let turns = 0;
  let rejected = 0;
  let steps = 0;
  const maxSteps = Math.max(400, targetTurns * clients.length * 10);

  while (turns < targetTurns && steps < maxSteps) {
    steps++;
    const action = chooseNextAction(clients);
    if (!action) {
      await sleep(10);
      continue;
    }
    if (action.resetAll) {
      await resetRoomToLobbyAndRestart(clients);
      continue;
    }

    const res = await sendActionAndMeasure(clients, action);
    actions++;
    if (res.rejected) {
      rejected++;
    } else {
      actionLatencies.push(res.dt);
      if (action.countTurn) turns++;
    }
  }

  return { turns, actions, rejected, actionLatencies };
}

// ---- Multi-room stage setup & execution ----------------------------------------------------------

async function openAndStartRooms(wsBaseUrl, roomCount, seatsPerRoom, mapId, delta, batchSize) {
  // 1. Hosts create rooms concurrently in batches
  const rooms = await runPool(
    Array.from({ length: roomCount }, (_, r) => r),
    batchSize,
    async (r) => {
      const host = new RoomSeatClient(wsBaseUrl, `R${r}-S1`, delta);
      await host.connect(null);
      if (!host.roomCode) throw new Error(`Room ${r} did not receive room_created`);
      return { code: host.roomCode, clients: [host] };
    },
  );

  // 2. Remaining seats join their rooms concurrently in batches
  const joinTasks = [];
  for (let r = 0; r < rooms.length; r++) {
    for (let s = 1; s < seatsPerRoom; s++) {
      joinTasks.push({ roomIdx: r, seatIdx: s });
    }
  }
  await runPool(joinTasks, batchSize, async ({ roomIdx, seatIdx }) => {
    const client = new RoomSeatClient(wsBaseUrl, `R${roomIdx}-S${seatIdx + 1}`, delta);
    await client.connect(rooms[roomIdx].code);
    rooms[roomIdx].clients[seatIdx] = client;
  });

  // 3. Configure and start all rooms, then complete setup
  await Promise.all(
    rooms.map(async ({ clients }) => {
      await clients[0].waitFor(() => clients[0].lobby?.players?.length === seatsPerRoom, 8000);
      const lobbyMapIds = clients[0].maps.map((m) => m.id);
      if (!lobbyMapIds.includes(mapId)) {
        throw new Error(`Map '${mapId}' not available on server (found: ${lobbyMapIds.join(', ')})`);
      }

      clients[0].send({ type: 'set_timer', mode: 'very_fast' });
      clients[0].send({ type: 'set_map', map: mapId });
      await clients[0].waitFor(
        () => clients[0].lobby?.map === mapId && clients[0].lobby?.timer === 'very_fast',
        8000,
      );

      const preStart = clients.map((c) => c.msgCount);
      clients[0].send({ type: 'start' });
      await Promise.all(clients.map((c, i) => c.waitFor(() => c.msgCount > preStart[i] && c.view !== null, 8000)));

      while (clients[0].view?.phase === 'setup') {
        const action = chooseNextAction(clients);
        if (!action) {
          await sleep(10);
          continue;
        }
        await sendActionAndMeasure(clients, action);
      }
    }),
  );

  return rooms;
}

async function runConcurrencyStage(baseUrl, wsBaseUrl, cfg, stageUsers) {
  const roomCount = cfg.fixedRooms ?? Math.min(cfg.maxRooms, Math.max(1, Math.floor(stageUsers / cfg.seats)));
  const activeSeats = roomCount * cfg.seats;
  const excessCount = Math.max(0, stageUsers - activeSeats);
  const bgHttpConcurrency = Math.min(stageUsers, 150);

  const tSetup0 = performance.now();
  const rooms = await openAndStartRooms(wsBaseUrl, roomCount, cfg.seats, cfg.map, cfg.delta, cfg.wsBatch);
  const roomCodes = rooms.map((r) => r.code);
  const setupSec = (performance.now() - tSetup0) / 1000;

  const allClients = rooms.flatMap((r) => r.clients);
  const bytesBefore = allClients.reduce((sum, c) => sum + c.bytesReceived, 0);
  const resyncsBefore = allClients.reduce((sum, c) => sum + c.resyncs, 0);

  let stopBg = false;
  let bgHttpRequests = 0;
  let bgHttpErrors = 0;
  const bgHttpMs = [];

  let wsAttempts = 0;
  let wsErrors = 0;
  const wsLatencies = [];
  const wsErrorSamples = [];

  const bgHttpTask = (async () => {
    const worker = async (idx) => {
      let n = 0;
      while (!stopBg) {
        const step = (idx + n++) % 3;
        const target = step === 0
          ? `${baseUrl}/`
          : step === 1
            ? `${baseUrl}/api/rooms`
            : `${baseUrl}/api/lobby?room=${roomCodes[idx % roomCodes.length]}`;
        const r = await fetchMeasured(target, 'br, gzip');
        bgHttpRequests++;
        bgHttpMs.push(r.ms);
        if (!r.ok) bgHttpErrors++;
        await sleep(10);
      }
    };
    await Promise.all(Array.from({ length: bgHttpConcurrency }, (_, i) => worker(i)));
  })();

  const bgWsTask = (async () => {
    if (excessCount === 0) return;
    do {
      const wave = await runExcessWsWave(wsBaseUrl, roomCodes, excessCount, cfg.wsBatch, cfg.wsHoldMs);
      wsAttempts += wave.attempts;
      wsErrors += wave.errors;
      wsLatencies.push(...wave.latencies);
      for (const e of wave.errorSamples) {
        if (wsErrorSamples.length < 5) wsErrorSamples.push(e);
      }
    } while (!stopBg);
  })();

  let playResults;
  let playDurationSec = 0;
  try {
    await sleep(40);
    const tPlay0 = performance.now();
    playResults = await Promise.all(rooms.map((r) => playRoomTurns(r.clients, cfg.turnsPerStage)));
    playDurationSec = (performance.now() - tPlay0) / 1000;
  } finally {
    stopBg = true;
    await Promise.all([bgHttpTask, bgWsTask]);
  }

  // Verify seat reconnect in the first room while all rooms are open
  const r0 = rooms[0].clients;
  const targetClient = r0[1];
  const targetSeat = targetClient.view.you;
  const savedToken = targetClient.token;
  targetClient.close();
  await r0[0].waitFor(() => r0[0].view?.players?.[targetSeat]?.connected === false, 5000);
  const rejoined = new RoomSeatClient(wsBaseUrl, targetClient.name, cfg.delta);
  rejoined.token = savedToken;
  await rejoined.connect(rooms[0].code);
  await rejoined.waitFor(() => rejoined.view?.you === targetSeat, 5000);
  await r0[0].waitFor(() => r0[0].view?.players?.[targetSeat]?.connected === true, 5000);
  rejoined.close();

  const bytesAfter = allClients.reduce((sum, c) => sum + c.bytesReceived, 0);
  const resyncsAfter = allClients.reduce((sum, c) => sum + c.resyncs, 0);

  for (const c of allClients) c.close();
  // Give the server a brief moment to reap abandoned rooms before the next stage
  await sleep(100);

  const totalTurns = playResults.reduce((s, r) => s + r.turns, 0);
  const totalActions = playResults.reduce((s, r) => s + r.actions, 0);
  const totalRejected = playResults.reduce((s, r) => s + r.rejected, 0);
  const allLatencies = playResults.flatMap((r) => r.actionLatencies);

  return {
    users: stageUsers,
    rooms: roomCount,
    seatsPerRoom: cfg.seats,
    activeSeats,
    excessWsUsers: excessCount,
    setupSec,
    playDurationSec,
    totalTurns,
    expectedTurns: roomCount * cfg.turnsPerStage,
    totalActions,
    totalRejected,
    actionsPerSec: totalActions / playDurationSec,
    broadcastsPerSec: (totalActions * cfg.seats) / playDurationSec,
    actionToBroadcast: summarizeLatencies(allLatencies),
    wsAttempts,
    wsErrors,
    wsErrorRatePct: wsAttempts > 0 ? (wsErrors / wsAttempts) * 100 : 0,
    wsErrorSamples,
    wsConnectRefusal: summarizeLatencies(wsLatencies),
    bgHttpRequests,
    bgHttpErrors,
    bgHttpLatency: summarizeLatencies(bgHttpMs),
    seatBytesDelta: bytesAfter - bytesBefore,
    seatResyncs: resyncsAfter - resyncsBefore,
  };
}

// ---- Main runner ---------------------------------------------------------------------------------

async function main() {
  const cfg = parseConfig();
  let server = null;

  const cleanup = async () => {
    if (server) {
      await server.stop();
      server = null;
    }
  };
  process.on('SIGINT', async () => {
    await cleanup();
    process.exit(130);
  });
  process.on('SIGTERM', async () => {
    await cleanup();
    process.exit(143);
  });

  try {
    let baseUrl = cfg.baseUrl;
    let serverProfile = 'external';
    if (cfg.shouldSpawn) {
      server = await startServer(cfg.bin);
      baseUrl = server.baseUrl;
      serverProfile = `spawned (${server.profile})`;
    }
    const wsBaseUrl = baseUrl.replace(/^http/i, 'ws') + '/ws';

    console.log(`Target: ${baseUrl} [${serverProfile}]`);
    console.log(
      `Config: stages=[${cfg.stages.join(', ')}] seats/room=${cfg.seats} ` +
      `rooms=${cfg.fixedRooms ?? `auto(max ${cfg.maxRooms})`} map=${cfg.map} delta=${cfg.delta} turns/room=${cfg.turnsPerStage}`,
    );

    const assetPaths = await discoverSiteAssets(baseUrl);
    console.log(`Discovered ${assetPaths.length} static assets: ${assetPaths.join(', ')}\n`);

    const report = {
      target: baseUrl,
      serverProfile,
      config: {
        stages: cfg.stages,
        seats: cfg.seats,
        fixedRooms: cfg.fixedRooms,
        maxRooms: cfg.maxRooms,
        map: cfg.map,
        delta: cfg.delta,
        turnsPerStage: cfg.turnsPerStage,
      },
      httpStages: [],
      wsStages: [],
    };

    // 1. HTTP scaling stages (cold page + hashed assets + /api/lobby + /api/rooms)
    console.log('=== Phase 1: HTTP Page, Assets & API Scaling ===');
    for (const users of cfg.stages) {
      const res = await runHttpColdLoadStage(baseUrl, assetPaths, users, cfg.httpWaves);
      report.httpStages.push(res);
      console.log(
        `[HTTP users=${users}] reqs=${res.totalRequests} errs=${res.errors} (${res.errorRatePct.toFixed(2)}%) ` +
        `rps=${res.rps.toFixed(1)} throughput=${res.mbPerSec.toFixed(2)}MB/s | ` +
        `overall: ${fmtStats(res.overall)} | api: ${fmtStats(res.api)}`,
      );
      if (res.errorSamples.length > 0) console.log(`  error samples: ${res.errorSamples.join('; ')}`);
    }

    // 2. Multi-room WebSocket + active gameplay + concurrent excess WS & HTTP load
    console.log('\n=== Phase 2: Multi-Room WebSocket & Live Game Scaling ===');
    for (const users of cfg.stages) {
      const res = await runConcurrencyStage(baseUrl, wsBaseUrl, cfg, users);
      report.wsStages.push(res);
      console.log(
        `[WS users=${users} (${res.rooms} rooms x ${res.seatsPerRoom} = ${res.activeSeats} active, ${res.excessWsUsers} excess)] ` +
        `turns=${res.totalTurns}/${res.expectedTurns} actions=${res.totalActions} (${res.actionsPerSec.toFixed(1)} act/s, ${res.broadcastsPerSec.toFixed(1)} bcast/s) | ` +
        `action->broadcast: ${fmtStats(res.actionToBroadcast)} | ` +
        `excessWS=${res.wsAttempts} errs=${res.wsErrors} | bgHTTP=${res.bgHttpRequests} errs=${res.bgHttpErrors} | resyncs=${res.seatResyncs}`,
      );
      if (res.wsErrorSamples.length > 0) console.log(`  ws error samples: ${res.wsErrorSamples.join('; ')}`);
    }

    if (cfg.json) {
      console.log('\n=== JSON SUMMARY ===');
      console.log(JSON.stringify(report, null, 2));
    }

    // Evaluate pass/fail thresholds
    const failures = [];
    for (const s of report.httpStages) {
      if (s.errorRatePct > cfg.maxErrorRate) {
        failures.push(`HTTP stage users=${s.users} error rate ${s.errorRatePct.toFixed(2)}% > ${cfg.maxErrorRate}%`);
      }
      if (cfg.maxP95Ms !== null && s.overall.p95 > cfg.maxP95Ms) {
        failures.push(`HTTP stage users=${s.users} p95 ${fmtMs(s.overall.p95)} > ${fmtMs(cfg.maxP95Ms)}`);
      }
    }
    for (const s of report.wsStages) {
      if (s.wsErrorRatePct > cfg.maxErrorRate) {
        failures.push(`WS stage users=${s.users} excess error rate ${s.wsErrorRatePct.toFixed(2)}% > ${cfg.maxErrorRate}%`);
      }
      if (s.totalTurns < s.expectedTurns) {
        failures.push(`WS stage users=${s.users} played ${s.totalTurns}/${s.expectedTurns} turns`);
      }
      if (cfg.maxP95Ms !== null && s.actionToBroadcast.p95 > cfg.maxP95Ms) {
        failures.push(`WS stage users=${s.users} action->broadcast p95 ${fmtMs(s.actionToBroadcast.p95)} > ${fmtMs(cfg.maxP95Ms)}`);
      }
    }

    if (failures.length > 0) {
      console.error('\nFAIL:\n' + failures.map((f) => `  - ${f}`).join('\n'));
      process.exitCode = 1;
    } else {
      console.log('\nSCALE TEST OK');
    }
  } finally {
    await cleanup();
  }
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
