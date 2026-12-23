# Settoria: notes for agents

A Catan-like game for a trusted LAN: a Rust/axum server that holds all the rules (`src/`) and a React/TypeScript
client (`web/`). Crate and binary: `settoria-lan`.

Read first: `docs/Architecture.md` (file map, how a move flows, recipes for adding a hex type, setting, action, log
event or map field). Then `docs/Protocol.md` (the wire) and `docs/Development.md` (every test command).

## Build/test
- Needs Rust >= 1.85 (Cargo.lock v4; `docs/Development.md` states an older minimum). `cargo test --bin settoria-lan`
- Prefer `cargo test --release`: about 40 s once built, against about 4 minutes in a debug build.
- A substring narrows the run: `cargo test --release replay`.
- Tests need web/scripts/board-golden.json. They also read `legal-golden.json` and `replay-golden.*` beside it,
  `web/src/terrainSpecs.json` and `web/src/mock/settingSpecs.json`.
- Client (run in `web/`): `npm install`, `npm run typecheck`, `npm test`, `npm run build`.
- `npm test` is only the screen-rendering test. The others run one by one: `node scripts/<name>-test.mjs`
  (patch, legal, replay, room, map-edit, map-zoom, board-geometry). Node 22.18+ for those that import `.ts`.
- Do **not** run `cargo fmt`: the code is not rustfmt-formatted and it would rewrite most of it. Match the code around.

## Known failures (seen on an untouched copy, December 2026)
Run the tests before changing anything, so you know what was already broken. Don't fix these unasked.
- Debug builds: `a_seat_is_sent_its_own_cards_...` (`src/main.rs`) compares countdowns read at different moments.
  It passed in a release build.
- `npm test`, four cases: "a bot is labelled and the host can remove it...", "every rule can be described...",
  "the building costs are in the game info...", "a hex under mist is drawn as fog...".
- The Dockerfile's `tests` stage copies only the board and replay sample files, so tests that read other files under
  `web/` or `docs/` probably fail there (not tried).

## Conventions
- Wire changes: update docs/Protocol.md and web/src/types.ts
- Deliver only changed files, same paths
- `docs/Changelog.md` is for players (the game shows it). Add under `[Unreleased]`, in player language.
  Developer notes go in the other docs.
- Test names are full sentences; comments explain why, in plain prose.
- Map files and uploads are untrusted input: cap sizes, refuse unknown fields, never panic. Same for any file the
  browser opens.
- A client is only sent what its seat may see (other hands, hidden points, hexes under mist).

## Things kept in step by hand
Change both sides, and run the test that compares them where there is one.

| Server | Client | Check |
|---|---|---|
| `src/game/legal.rs` | `web/src/legal.ts` | `legal_golden`, `legal-test.mjs` |
| `Geometry::build` in `src/board.rs` | `web/src/hexGrid.ts`, `boardGeometry.ts` | `golden`, `board-geometry-test.mjs` |
| `src/patch.rs` | `web/src/patch.ts` (`patch-test.mjs` has its own `diff`) | `patch-test.mjs` |
| `LOG_WINDOW` in `src/game.rs` | `patch.ts`, and `viewAt` in `replay.ts` (a literal 25) | |
| `src/game/replay.rs` | `web/src/replay.ts` | `replay` tests, `replay-test.mjs` |
| `src/validate/` | `web/src/mapModel.ts` | |
| `view.rs`, `settings.rs`, `player.rs`, `log_event.rs` | `web/src/types.ts` (log text in `ui.tsx`) | |

## Generated files
`UPDATE_GOLDEN=1 cargo test <name>` rewrites them. Only do it for an intended change.
- `golden`: `web/scripts/board-golden.json` (this filter also matches `legal_golden`, so it rewrites both)
- `legal_golden`: `web/scripts/legal-golden.json`
- `replay`: `web/scripts/replay-golden.strp` and `.json`
- `terrain`: `web/src/terrainSpecs.json`
- `settings`: `web/src/mock/settingSpecs.json` and the settings table in `docs/Rules.md`

## Game internals that bite
- Outside code changes a game only through `Game::apply` / `apply_at` and `Game::tick`. A new way to change one must
  also call `self.record(now)`, or replays silently miss it.
- Longest-road lengths are cached. Anything that changes roads or buildings must call `invalidate_road_lens()`.
  Many tests set fields directly, so a new game must be handed over with nothing cached.
- `Game::tick` returns early with `false` before changing anything; keep it that way.
- The bot code lives outside `game/`; it picks from the legal moves and goes through `apply_at`.
- Lock order is the room list, then one room. Don't hold a room's lock for slow work (see `start_game`, `replay_of`).

## Replays
- A replay stores what changed in the view after each move, not the moves, so playback needs no rules and no RNG.
- A new view field is recorded automatically. Older replay files won't have it, so `Replay.tsx` must cope without it.
- Bump `REPLAY_VERSION` (both sides) only when the byte encoding changes.
- The record is capped at `MAX_REPLAY_BYTES`; past that the file is marked `truncated`.

## Client
- `web/dist` is committed and is what the server serves: after changing `web/src` or the changelog, `npm run build`.
- The build renames hashed files in `web/dist/assets`: deliver the new ones and say which old ones to delete.
  An unchanged `.css.gz` can come out with different bytes; restore it rather than deliver it.
- Routes are in `route.ts`. Extra pages (changelog, map editor, replay) are loaded with `React.lazy`.
- `mock.html?s=main` (with `npm run dev`) renders game screens without a server.

## Trying it in a browser
- `cargo run --release` from the repo root (`web/dist` is found relative to it), then http://localhost:3000.
  `PORT` changes the port.
- For a quick finished game: lower points to win in the lobby, pick the Very Fast timer and add bots. An idle human
  seat is auto-played on timeout, which still takes several minutes.
- In automated clicks match "Play" exactly, since "Replay" contains it.
- `node scripts/smoke.mjs [port]` and `node scripts/timer.mjs [port]` (repo root) test a running server.
