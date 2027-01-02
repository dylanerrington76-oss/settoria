# Architecture

How Settoria is put together, for someone who is about to change it. For what the game does, see [Rules](Rules.md); for
the messages, [Protocol](Protocol.md); for how to build and test it, [Development](Development.md).

- [The big picture](#the-big-picture)
- [The server](#the-server)
- [A move, start to finish](#a-move-start-to-finish)
- [The game's states and clocks](#the-games-states-and-clocks)
- [Map validation](#map-validation)
- [The client](#the-client)
- [Design decisions worth knowing](#design-decisions-worth-knowing)
- [Recipes: adding things](#recipes-adding-things)
- [Limits](#limits)

## The big picture

One Rust program serves everything: the React client (static files), a WebSocket for the lobby and the game, and two
small HTTP routes. The server hosts any number of games at once, one per **room** (a four-letter code), all held in memory.

    browser (React, SVG board)  <-- WebSocket /ws -->  axum server (src/main.rs)
        web/src                    JSON messages            |
                                                            +-- Rooms: code -> Room, each own lock    (rooms.rs)
                                                            |     +-- Room: seats, lobby, bots        (main.rs, bot.rs)
        also fetches:                                       +-- Game: the rules and the clocks        (game/)
          /api/lobby, POST /api/maps                        |     +-- Board: hexes, corners, sides    (board.rs)
          static files from web/dist                        +-- Map registry: built-ins, folder, uploads
                                                            |        (maps.rs, map_loader.rs, map_files.rs)
                                                            +-- Validator: is a map any good?        (validate/)

The server is **authoritative**: a client sends what it wants to do, the server checks it against the rules and sends
back the new state. Nothing the client computes is trusted, and nothing a player shouldn't see is sent to them (the view
is built per seat).

## The server

| File | What it holds |
|---|---|
| `src/rooms.rs` | The list of open rooms: `Arc<Mutex<HashMap<RoomCode, Arc<Mutex<Room>>>>>` (generic over what a room is, so it can be tested alone). `RoomCode` (four letters), opening a room under a free random code (at most 200 at once), finding one, and `close_if_abandoned`. The list's lock is held only to find, open or remove a room; a game runs under the lock of its own room. **Lock order: the list, then a room**, and nothing calls the list while holding a room. |
| `src/main.rs` | The `Room` (seats, host choices, the game, the bots), one per room code and each behind its own `Mutex`; `AppState` (the rooms and the maps a new room is copied from); the WebSocket handler (which room a connection is for, `create_room`, and closing the room when the last person leaves); the lobby and game messages; the lobby and game messages; `update_seat` (whole views or patches, written by each connection's writer task, after the room's lock is let go); `GET /api/lobby?room=`, `GET /api/rooms` (the open lobbies), `POST /api/maps?room=`, `GET /api/played?room=`, `GET /api/replay?room=` (compressed after the room's lock is let go); static file serving (the `.br` and `.gz` copies the build writes, and cache headers: `immutable` for `/assets`, `no-cache` for `index.html`); each room's 200 ms clock (a task that stops when its room closes); startup and the `validate` subcommand. |
| `src/game.rs` | **The rules and clocks, start here.** The `Game` struct (the state of one game), `Phase`, and the module list for `src/game/`, which holds everything else: see below. Re-exports what the rest of the program uses, so it says `game::Action`, not `game::action::Action`. |
| `src/game/` | One file per part of the rules, each an `impl Game` block: `settings.rs` (`Settings`), `setup.rs` (constructors, the setup phase), `action.rs` (`Action`, `Game::apply`: validates and carries out every action), `turn.rs` (dice, production, ending the turn), `legal.rs` (where things may go: for the bots and the timeouts, the client has its own copy, `legal.ts`), `build.rs`, `dev_cards.rs`, `export.rs` (the map and settings downloaded after a game), `replay.rs` (the record kept of a game as it is played, and the replay file made of it), `robber.rs`, `volcano.rs` (volcanoes, gold and ranches), `diamonds.rs` (a diamond mine's diamonds and exchanging one for a development card; they are `Player.diamonds`, never in the hand, so the hand limit and stealing never see them), `mist.rs` (hexes that start face down, and what a road earns by turning one over), `trade.rs` (harbours, bank trades, offers), `scoring.rs` (points, awards including Harbourmaster, winning; `longest_road` picks its search by `max_roads`), `road_treewidth.rs` (the Longest Road search for games with `TREEWIDTH_MIN_ROADS` (40) or more road pieces: dynamic programming over a tree decomposition of the player's roads; below that, `scoring.rs` tries every trail), `clock.rs` and `timeout.rs` (the countdowns, and `Game::tick` firing one), `player.rs`, `view.rs` (`Game::public_view`: what every seat sees, and `Game::private_view`: what only one does; `Game::view` is the two together). The unit and random-play tests are in `src/game/tests/`, in groups by topic. |
| `src/terrain.rs` | `Terrain` and `TERRAIN_SPECS`, the one table of what each terrain is and does (see *A new hex type* below): whether it carries a number, how its token is dealt, where it may go, whether the robber may start on it, what it yields and when, what follows a roll, what the robber stops, what a bot thinks it is worth, and the name, colors and reminder the client is sent (`terrain_specs`). |
| `src/board.rs` | `Board::from_def` deals a map's random parts (terrain, tokens, harbours, volcano spots) and builds the hex, corner and side geometry (`Geometry::build`) and the harbours and bridge sites. A bad map is a `MapError`, never a panic or a hang. |
| `src/board_wire.rs` | The short form a board goes over the wire in, and the test that keeps the browser's corner and side numbering true to the server's. |
| `src/types.rs` | The small types the rules are written in: `Resource`, `Res` (a bundle of cards), `DevCard`, `PlayerId`, `PerPlayer<T>`. They exist so a resource can't be mistaken for a hex or a seat number. |
| `src/log_event.rs` | The structured game log (`LogEvent`) the browser turns into sentences. |
| `src/patch.rs` | The difference between two JSON values, which is what a client that asks for patches is sent. |
| `src/bot.rs` | Computer players: `choose` scores every legal move and picks the best; `Driver` runs the bots' turns at a human pace. See [Bots](Bots.md). |
| `src/map_def.rs` | What a map is: `MapDef` (hexes, terrain and token pools, harbours, constraints, style), read from JSON, and `MapError`. Written for untrusted input: unknown fields are refused and sizes are capped before anything is allocated. |
| `src/builtin.rs` | The built-in maps: `BUILTIN_MAPS`, files in `maps/builtin/` compiled in with `include_str!`. |
| `src/maps.rs` | The map registry: every map a room can play, by id (built-ins, the maps folder, uploads). It has a lock of its own, so looking up a map never waits for the room. The server holds one from startup (built-ins and the maps folder), and each new room gets a copy of it (`fork`), so uploads belong to a room. |
| `src/map_loader.rs`, `src/map_files.rs` | Loading maps: parse, validate, register; the maps folder at startup; what an upload uses; reading files within a size cap; making ids and names safe and unique. |
| `src/validate.rs`, `src/validate/` | `validate`: every problem with a map in one pass, and the `validate` command. See [below](#map-validation). |
| `maps/builtin`, `examples/maps` | The map files, and an example map. |

Everything outside `game/` is small by comparison: the rules live in one place so that every action goes through one
check (`Game::apply`), and the lobby code only decides who may ask for what.

## A move, start to finish

1. The browser sends an action, for example `{"type":"build_road","edge":17}` (`useGame.ts`).
2. `handle_socket` parses it, takes the lock of the room the connection is attached to (and no other) and calls `Room::handle`. A room message (lobby, bots) is dealt with
   there; anything else is a game `Action` for the seat whose token the connection joined with. `start` is the exception (`start_game`): the seats, choices and map are copied out under the
   lock, the game is built (the board is dealt) with `spawn_blocking` and no lock held, and the room is locked again to
   put it on the table. Until then the table counts as playing: nobody new sits down and the lobby can't be changed.
3. `Game::apply` runs the rules. Only the current player may act, except to discard, respond to a trade or pick a free
   resource. If it is allowed, the state changes; if not it returns the reason in words, and `Room` sends it as an `error`.
4. After a successful action the game checks for a win, withdraws trade offers that no longer make sense, moves the
   clock to the next countdown and adds any time bonus.
5. `Room::broadcast` builds the part of the view every seat shares once (`Game::public_view`, with the longest road, turned
   into JSON and diffed once: see `Round`) and the part that is a seat's own for each seat that has a connection
   (`Game::private_view`); `update_seat` sends each seat either the whole view or a patch (see [Protocol](Protocol.md#patches)). In the lobby it is
   `update_lobby`, and the maps are not part of what it sends: `send_maps` sends them once when a seat joins, and
   `announce_map` sends one more when it is uploaded.
6. The browser applies it (`patch.ts`), works out where its player may build (`legal.ts`: the view does not carry it) and renders.

**Time** works the same way, driven by the server: each room has a task that wakes every 200 ms and calls `Room::tick`, which asks the game
whether a countdown has run out (`Game::tick`: the server plays the move for the player who timed out) and lets a bot
move if one has something to do (`Driver::step`). If anything changed, it broadcasts. The browser only counts down for
show, from the `remaining_ms` in the last message.

## The game's states and clocks

`Game.phase` says what the game is waiting for:

| Phase | Waiting for | Clock |
|---|---|---|
| `setup` | the current player's settlement, then road | `setup_settlement`, `setup_road` |
| `roll` | the current player to roll (a development card may be played first) | `roll` |
| `discard` | every player over the limit to discard | `discard` |
| `move_robber`, `steal` | the robber's owner to move it and choose a victim | `robber`, `steal` |
| `volcano_pick` | the player whose free pick it is | `volcano` |
| `main` | the current player to build, trade, play cards or end the turn | `turn` |
| `road_building` | the two free roads of a Road Building card | `turn` |
| `special_build` | a mini-turn of the Special Build Phase: `current` builds or buys a development card, or ends it with `end_turn` | `special_build` |
| `game_over` | `reset`, from each person in turn (each goes to the lobby alone; the game is dropped after the last) | none |

The usual path is `setup` → (`roll` → `main`)\*, where `roll` may detour through `discard` → `move_robber` → `steal` after a
7, and `main` through `volcano_pick` right after production when a volcano or gold number came up (or a ranch with sheep to swap). A Knight sends either
`roll` or `main` through `move_robber` and back to wherever it came from (`resume_phase`).

`volcano_pick` serves every free pick, not only volcanoes. While it is on, `Game::pending_pick` holds the hex, who is
still owed cards, the hexes to come and a `PickReason`: `Roll`, `RanchSwap`, `LastSetupSettlement` or `Mist` (which
also holds who picks and the phase to return to). Income, lava, the log line, the clock and the next phase follow from
the reason. A new kind of pick is a new variant, and the compiler points at the places that must decide about it.

With the Special Build Phase on (`Settings::special_build_for`: 5 or more players, no Speed mode), ending a turn goes to
`special_build` instead of `roll`: `special_queue` holds the other players in turn order, `current` is the one up, and
`end_special_build` (an `end_turn` or the mini-turn's clock) moves on to the next, and after the last to `roll` for
`special_next`. A free pick from a road that turns mist over detours through `volcano_pick` and back, and the clock
keeps the time that was left (`special_left`). `check_win_for` never declares a winner in this phase: the points of
a player who reached the target there are counted when their own turn begins.

Exactly one countdown runs at a time (`Game::clock`, kept in step with the phase by `sync_clock`). The turn clock's
remaining time is saved when another clock takes over and restored after, which is how the 7 sequence and the volcano
picks are "not charged to the turn clock". Time bonuses are banked per action and added in `apply_bonus`, capped at the
mode's starting time.

## Map validation

A map file is checked in layers, and a layer runs only if the ones before it found nothing wrong:

1. **The hex list** (`validate/hexes.rs`): format version, size, coordinates, duplicates.
2. **The rules** (`validate/rules.rs`): name and author, the player range, the recommended settings.
3. **The content** (`validate/content.rs`): pools against hex counts, tokens (including a volcano beside a 6 or 8),
   harbours and the robber start.
4. **Playability**, only once nothing above found a problem (`validate/playability.rs`): does anything produce, is there
   room for the starting settlements (exactly, by a bipartite matching in `validate/bipartite.rs`), and can the tokens be
   dealt? `validate/quality.rs` adds the advice (the warnings), and `validate/stats.rs` the facts for the summary line.

**Layers 1 to 3 are the only place these rules live.** `Board::from_def` calls the same functions and refuses a map with
the first problem they find, so the generator and the validator can't drift apart. Layer 4 is advice about whether a map
is worth playing, so it isn't needed to build a board. The same checks are repeated in TypeScript for the map editor
(`web/src/mapModel.ts`), which has to be kept in step by hand.

## The client

A React single-page app built with Vite (`web/`), drawn with inline SVG, with no runtime dependencies besides React and
the Open Sans font.

| File | What it holds |
|---|---|
| `main.tsx`, `App.tsx`, `route.ts` | The screens (start page with create or join, lobby, game) and the pages: the home page at `/` (`Home.tsx`), the game at `/play` (the start page) or `/r/CODE` for a room, `/changelog`, `/map-editor`, `/replay`. The changelog, map editor and replay page go back to the page they were opened from. Moving between them doesn't reload the page, so the socket stays connected. The three extra pages are loaded on demand (`React.lazy`), so the map editor and the replay page are not part of the download every player makes. |
| `Lobbies.tsx`, `JoinFields.tsx` | The start page at `/play`: a box for a room code, the open lobbies (polled from `GET /api/rooms` every few seconds, newest first) and, under them, the button that opens the name and color form for a new room. `JoinFields.tsx` is the name box and color swatches that this page and the join screen in `App.tsx` share. |
| `roomStore.ts` | Room codes, the `/r/CODE` address, and what a tab keeps of its seat in each room (name, color, token, in sessionStorage under a key per room). |
| `useGame.ts` | The connection to the room the address names (or the one it is opening): joins or creates, keeps the seat's token per room, applies whole views and patches (the lobby's too), keeps the list of maps that arrives apart from the lobby, asks for a resync when a patch doesn't fit. |
| `legal.ts`, `useLegal.ts` | Where the player may build or put the robber, worked out from the view: a port of `src/game/legal.rs` that must change with it (`web/scripts/legal-test.mjs` checks it, against a plainer version of the rules and against `web/scripts/legal-golden.json`: positions with the answers `legal.rs` gives, written by the Rust test `legal_golden`, which fails when the file is out of date). `legal.ts` has no React; `useLegal` is the hook that keeps the lists the same arrays while they don't change. |
| `types.ts` | The message and view types, mirroring the server (`PALETTE`, `SettingSpec`, `Terrain`, the log events). Keep in step with `src/game/` (`view.rs`, `settings.rs`, `player.rs`). |
| `hexGrid.ts` | All the client's hex math, no React: positions, corner and side numbering, what touches what, where a harbour is drawn. Shared by the board, the legal moves and the map editor. The numbering must match `Geometry::build`. |
| `boardGeometry.ts`, `patch.ts` | No React: turning the board the server sends into the one the page draws (`expandBoard`, using `hexGrid.ts`), and the patch applier (`LOG_WINDOW` must equal the server's). |
| `terrainSpecs.ts`, `terrainSpecs.json` | The table of terrains on the client (names, colors, `has_number`, the resource), read by the board, the log, the reminders and the map editor. It starts as the JSON, a copy of the server's table that a Rust test keeps true (the editor and the Node tests have no server), and `useGame` replaces it with what the server sends. |
| `Board.tsx`, `art.tsx`, `DesertArt.tsx` | The SVG board (hexes, tokens, harbours, pieces, robber, lava) and the shared vector art. |
| `ui.tsx`, `Mobile.tsx` | The panels, dialogs, trade and log views; the phone layout (600 px and under). |
| `GameSettings.tsx` | The host's game-rules panel in the lobby, drawn from the server's table of settings (`setting_specs`). |
| `MapEditor.tsx`, `mapModel.ts`, `MapPieces.tsx`, `mapUpload.ts` | The map editor page; its data model (reads, checks and writes map files, no React); the pieces it draws; uploading a map file to the server. |
| `playedGame.ts` | Downloading the map, settings and replay of a finished game (no React). |
| `Replay.tsx`, `replay.ts` | The replay page: `replay.ts` reads a replay file and rebuilds any moment of the game (no React, no rules), and `Replay.tsx` draws it with the game's board, bank and log, with play, pause, stepping and a slider. |
| `postgame.ts` | The Postgame% and live win-chance formula (no React). |
| `Changelog.tsx` | The changelog page, which reads `docs/Changelog.md` and shows it newest first. The text is written for players. |
| `mock/`, `mock.html` | A dev-only harness that renders the game screen from fixtures, with no server. |
| `scripts/` | The client's tests and the screenshot tool; see [Development](Development.md). |

## Design decisions worth knowing

- **The hex order in a map file is part of the protocol.** It numbers every corner and side, on the server and in the
  browser, so the built-in files keep a fixed order, and a golden file (`web/scripts/board-golden.json`) pins the
  numbering for both sides. Change the geometry on purpose, and regenerate it.
- **The server owns every clock**, so a closed tab or a dropped connection is auto-played like any other timeout, and no
  client needs a synchronised clock.
- **Hidden information stays on the server.** A view holds your own hand and cards, and others as counts. Hidden
  Victory Point cards, each player's point breakdown and their whole-game stats are revealed only once the game is over.
- **Whole views are the default, patches an option.** A client that doesn't ask for `delta` is sent the whole view after
  every action, so simple clients keep working.
- **Map input is untrusted.** Every file or upload is size-capped, parsed with unknown fields refused, validated by
  the same layers the generator uses, and checked off the async threads (it deals trial boards). A bad file is logged and
  skipped; it never stops the server.
- **Every action is validated in one place** (`Game::apply`), and refusals are written for players to read. The bots only
  ever pick moves the rules list as legal, so a bot refused by the rules is a bug and is logged.
- **A replay records outcomes, not actions.** Recording actions and running them again would need the same random numbers,
  timings and rules, and an old replay would break whenever a rule changed. Instead, after each successful `apply_at` and
  each `tick` that changes something, `Game` writes down how the view (with every seat's cards) differs from the last one,
  with `patch::diff`, the same differences clients are sent as patches. A new view field is recorded with no extra work.
  The price is that anything which changes a game must go through one of those two (or call `record`), and that every
  recorded move costs one more view of the table. The record is capped (`MAX_REPLAY_BYTES`).
- **Everything is in memory.** Stopping the server ends the game. Uploaded maps are gone too; built-in maps and the maps
  folder are read again at startup.

## Recipes: adding things

**A new hex type** (as volcano and gold were added). A terrain is one variant of `Terrain` and one row of `TERRAIN_SPECS`
in `src/terrain.rs`, the way a numeric setting is one row of `NUM_SETTINGS`; the row says what the hex is, in separate
capabilities, and the rest of the program reads them rather than asking "is it the desert?":
- *Map and dealing* (`board.rs`, `validate/`, `mapModel.ts`): `has_number` (a hex without one, like an oasis or a chasm, is
  never given a token or counted when tokens are needed, can't have one written on it, and counts as producing nothing),
  `token_priority` (`BestAvailable` takes the best token before the rest are dealt), `spot_rule` (where a pooled hex may go)
  and `robber_start_eligible`.
- *Gameplay* (`game/`, `bot.rs`): `yield_kind` (nothing, a fixed resource, a resource for each corner (`Corners`, the Amalgam of Abundance; ask `card_at` or `resource_at` with the corner), a free pick of `count` cards, `Diamonds { count }`, or `Exchange { give, count }`), `triggers_on` (a
  roll, the last starting settlement, a road turning it over from mist), `post_roll_effect` (`LavaFlow`; a new effect is a
  variant of `PostRollEffect` and a match arm in `advance_volcano`), `robber_blocks_yield`, `robber_blocks_post_effect` and
  `bot_yield_half_cards` (what the bots think a roll of it is worth).
- *Wire and UI*: `name`, `article_name`, `palette`, `glyph`, `reminder`. They go to the client as `terrain_specs`.
- Then run `UPDATE_GOLDEN=1 cargo test terrain` to write `web/src/terrainSpecs.json` again, add the name to `Terrain` in
  `types.ts`, and draw it if it needs more than a color (`Board.tsx`, `MapPieces.tsx`, `art.tsx`: the pictures are the one
  part not in the table), with a button in the editor's `TILES` (`MapEditor.tsx`).
- Still by hand: the log event if it has its own (`src/log_event.rs`; the two pick events are named for volcano and gold, the diamond mine has `diamonds_collected` and `bought_dev_card_with_diamond`, the ranch `ranch_returned`, `ranch_picked` and `ranch_blocked`),
  its clock and phase if it needs one (`clock.rs`; `Phase` is in `game.rs`), and `validate/` if a map needs a new rule about it.
- Mist hides a hex: anything that reads a hex's terrain or token on behalf of a player must not leak what is face down
  (`Game::hex_hidden`): the board sent to clients says `"mist"` (`board_wire.rs`), bots are blinded (`bot.rs`), and the
  robber may not go there (`legal.rs`). The client works out what it shows from the board and `revealed` (`mist.ts`).
- The golden board test if geometry changed, then [Rules](Rules.md), [Maps](Maps.md), [Protocol](Protocol.md) and
  [Bots](Bots.md).

**A new game setting.** A number is one row of `NUM_SETTINGS` in `src/game/settings.rs` (key, label, default, range, group and
a sentence for the docs): that adds the field, the default, the range check in `Settings::validate`, the label in
`Settings::changes`, the lobby's form (the table is sent to the client as `setting_specs`) and the row in
[Rules](Rules.md#game-settings). Then use it in the rules, and add the key to the `set_settings` list in
[Protocol](Protocol.md#room-messages) and to `Settings` in `types.ts`; a unit or hint for the form goes in `NUM_LOOK` in
`GameSettings.tsx`. Run `UPDATE_GOLDEN=1 cargo test settings` to write the Rules table and the client's mock table
(`web/src/mock/settingSpecs.json`) again. A rule that relates two numbers is a check in `Settings::validate` only; the client shows the
server's message. An on/off setting is a name and its default in the `switches` list there (`name = default`; only Friendly Robber and the Special Build Phase are on), and also in `SWITCH_DEFAULTS`
(`types.ts`) and `TOGGLES` (`GameSettings.tsx`).

**A new action.** Add a variant to `Action`, handle it in `apply_at`/`do_current`, add what it needs to `Legal` (and to `legal.ts`, which
the client uses for the same job) and the view if the client must know, teach `bot.rs` about it if bots should use it, then add the type to `types.ts` and the
client, and list it in [Protocol](Protocol.md#game-actions).

**A new log event.** Add it to `LogEvent` (`src/log_event.rs`), to the log events in `web/src/types.ts` and to the log
view in `ui.tsx`, and to the table in [Protocol](Protocol.md#the-game-log).

**A new map field.** Add it to `MapDef` in `src/map_def.rs` (`deny_unknown_fields` is on, so old servers refuse it), check
it in `src/validate/`, mirror it in `mapModel.ts`, and document it in [Maps](Maps.md#the-map-file).

## Limits

- One game at a time *per room*, up to 200 rooms, all held in memory; there is no database or saved game (a replay file is
  for watching, and can't be resumed). A room is removed
  when its last person disconnects, so a game does not outlive a table that everyone has left (a person who reloads the
  page while alone at the table loses it).
- Anyone who can reach the server can open a room, and a room code is not a password: whoever has the code can take a free seat.
- No accounts and no encryption: a seat is held by a random token, and the server is meant for a trusted local network.
- Up to 15 seats (`MAX_PLAYERS`), and no spectators: a new player is refused once a game has started.
- At most 100 maps are read from the maps folder and 10 uploaded between restarts, each at most 256 KB, 500 hexes.
- Bots never propose trades and decline every offer.
