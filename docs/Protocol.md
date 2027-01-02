# Protocol

Everything the browser and the server say to each other: one WebSocket at `/ws` for the lobby and the game, and two
small HTTP routes. The server hosts any number of games at once, each in a **room** with a four-letter code; see
[Rooms](#rooms). A finished game can be saved as a [replay file](#replay-files). The code is `src/main.rs` (messages and the room), `src/rooms.rs` (the list of rooms), `src/game/`
(actions and the view), `src/patch.rs` and `src/board_wire.rs`; the browser's half is in `web/src/useGame.ts`,
`roomStore.ts`, `types.ts`, `patch.ts`, `boardGeometry.ts` and `hexGrid.ts`.

- [Conventions](#conventions)
- [Rooms](#rooms)
- [Client to server](#client-to-server)
- [Server to client](#server-to-client)
- [The lobby](#the-lobby)
- [The game view](#the-game-view)
- [Open trade offers](#open-trade-offers)
- [The timer](#the-timer)
- [The game log](#the-game-log)
- [HTTP](#http)
- [Patches](#patches)
- [Replay files](#replay-files)
- [The board on the wire](#the-board-on-the-wire)

## Conventions

- Every message is a JSON object in a WebSocket text frame, tagged by `"type"` in `snake_case`.
- **Resources** are numbers: 0 brick, 1 lumber, 2 ore, 3 grain, 4 wool. A **bundle** of resources (a hand, a cost, an
  offer) is a 5-element array in that order, e.g. `[1, 0, 2, 0, 0]`.
- **Development cards** are indexed 0 Knight, 1 Road Building, 2 Year of Plenty, 3 Monopoly, 4 Victory Point, 5 Alchemist; a hand of
  them is a 6-element array.
- **Seats and players** are numbers: a seat's index in the lobby's `players`. The host is always seat 0.
- **Corners** ("vertices"), **sides** ("edges") and **hexes** are numbers too, numbered as described in
  [The board on the wire](#the-board-on-the-wire).
- The server decides everything. A client message that isn't allowed is answered with an `error` and changes nothing; an
  action that is allowed is answered by the new state, sent to every seat.
- `color` is one of the palette strings in `PALETTE` (`src/game/player.rs`, mirrored in `web/src/types.ts`).

## Rooms

A room is one table: its own seats, lobby, game, clock and list of maps. Every room has a code of four capital letters,
A to Z without I and O (`ABCD`; typed in any case, with spaces around it, it is the same code). A connection belongs to
one room for its whole life, and the room is known before it says anything:

- **`/ws?room=ABCD`** is attached to that room, and its first message is `join` as ever. If the room isn't open (it never
  was, or it has closed) the server sends `error{code:"no_such_room"}` and closes the connection.
- **`/ws`** with no room belongs to none yet. Its first message must be `create_room` (anything else is refused with
  `error{code:"no_room"}`).

| Message | Who, when | What it does |
|---|---|---|
| `{"type":"create_room","name","color"?,"delta"?}` | a connection with no room, first message | Opens a new room and seats the sender in it as seat 0, the host. The fields are those of `join` (there is no token to take back). Answered with `room_created{code}`, then what a `join` is answered with (`welcome`, `maps`, `setting_specs`, `terrain_specs`, `lobby`). Refused, and nothing opened, for a color that isn't on the palette; refused with an `error` when the server already has 200 rooms open. Sent in a room, it is refused: "You are already in a room". |

The code is how others get in: `/ws?room=CODE` for a client, `/r/CODE` for a person (the page at that address joins that
room). Seat tokens are per room: a token from `welcome` is good in the room it came from and nowhere else, and a browser
keeps one for each room.

**A room is removed when its last person disconnects**, in the lobby or in the middle of a game (computer players don't
keep it open), and a game that was in progress is gone with it. A person who connects after that, even with a token,
is told `no_such_room`. A connection that was already attached when the room closed gets the same answer to whatever it says.

## Client to server

There are two kinds of message: **room messages** (joining and the lobby) and **game actions**.

### Room messages

| Message | Who, when | What it does |
|---|---|---|
| `{"type":"join","name","color"?,"token"?,"delta"?}` | anyone, first message | Takes a seat (the first person to join is the host), or, with the `token` from an earlier `welcome`, takes the same seat back. `name` is cut to 16 characters (an empty one becomes "Player N"). A `color` that is missing is the first free one; one that is taken is refused with `code: "color_taken"`. `delta: true` asks for [patches](#patches). A new player is refused once a game is under way or 15 seats are taken. |
| `{"type":"resync"}` | a seat that is sent patches | Asks for the whole view again, or in the lobby the maps and the whole lobby (see [Patches](#patches)). |
| `{"type":"set_timer","mode"}` | host, lobby | `mode` is `very_fast`, `fast`, `normal` or `slow`. |
| `{"type":"set_map","map"}` | host, lobby | `map` is the `id` of a map in the list the server sent in `maps`. An id the server doesn't have is refused and nothing changes. |
| `{"type":"set_settings","settings"}` | host, lobby | `settings` is the whole object listed in [Rules](Rules.md#game-settings), using the field names of `Settings` in `src/game/settings.rs`: `points_to_win`, `discard_limit`, `variable_discard`, `discard_step_rolls`, `discard_limit_cap`, `alchemist`, `friendly_robber`, `special_build`, `bridges`, `harbourmaster`, `max_roads`, `max_cities`, `max_settlements`, `dev_cards`, `resource_max`, `settlement_points`, `city_points`, `longest_road_points`, `largest_army_points`, `vp_card_points`, `longest_road_min`, `largest_army_min`, `starting_settlements`, `starting_cities`, `bank_ratio`, `speed`, `variable_speed`, `speed_step_rolls`, `speed_roll_cap_secs`. An invalid object is refused with an `error`, and the lobby is sent again with the previous values. |
| `{"type":"add_bot"}` | host, lobby | Seats a computer player, named at random from Bender, C-3PO, Multivac, Skynet, AM, Hal 9000, Data, GLaDOS, Marvin, WOPR, Josef K, Walter One and TARS, never one a person or another bot at the table already has. Refused when 15 seats are taken, bots included. |
| `{"type":"remove_bot","seat"}` | host, lobby | `seat` is the bot's index in the lobby's `players`; refused if that seat is not a bot. |
| `{"type":"start"}` | host, lobby | Starts the game. Refused with fewer than 2 seats, when the map doesn't take that many players, when the starting settlements and cities won't fit, or when the map can't be dealt. |
| `{"type":"reset"}` | anyone, game over | The sender leaves the game-over screen for the lobby, and only the sender: everyone else stays at the results until they send this themselves (or leave). The lobby lists the people who have come back, in the order they did, then the bots, and the first to come back is its host; the others hear nothing of it. The finished game is kept, and seats don't change, until the last person still connected has come back (or left); then the table is a lobby for everyone, in that order. People who left during the game lose their seats then; the bots stay. Sending it again does nothing. |

Every host-only message is refused with an `error` for anyone else, and the lobby messages are refused once the game has
started. After a game, someone who hasn't yet come back to the lobby (see `reset`) is refused them too, and `start`,
`add_bot` and `remove_bot` are refused for the host until everyone has: `start` with the names of those still at the
results.

### Game actions

All of these are sent after joining, in a game, and are checked against the rules (see [Rules](Rules.md)).

| Action | Meaning |
|---|---|
| `roll` | Roll the dice. Refused in Speed mode (the server rolls). |
| `build_road{edge}`, `build_bridge{edge}`, `build_settlement{vertex}`, `build_city{vertex}` | Build. In setup, a settlement (or city, after all starting settlements) and then a road. `build_bridge` needs a game with bridges and an `edge` that is a bridge site. |
| `buy_dev` | Buy a development card. |
| `buy_dev_with_diamond` | Exchange one diamond for a development card, in place of its price. Refused with no diamond, outside your main phase, or with the deck empty. |
| `play_knight`, `play_road_building`, `play_year_of_plenty{a,b}`, `play_monopoly{resource}` | Play a card (`a` and `b` are resources). |
| `play_alchemist{dice}` | Play an Alchemist before the roll, in place of it: `dice` is `[first, second]`, each 1 to 6, and the roll is carried out with them. Refused after the roll, in Speed mode, or with a die outside 1 to 6. |
| `move_robber{hex}`, `steal{victim}` | The robber steps after a 7 or a Knight. |
| `discard{cards}` | Discard a bundle of exactly the required number of cards. |
| `volcano_pick{resource}` | One resource, by the player whose pick it is at a volcano, gold field or ranch. |
| `bank_trade{give,get}` | Trade at the best ratio you have; `give` and `get` are single resources. |
| `offer_trade{give,want}` | Open another player offer (bundles). Refused for an exact duplicate or beyond 4 open offers. |
| `respond_trade{id,accept}` | Accept or decline one offer. |
| `confirm_trade{id,with}` | The proposer completes an offer with a player who accepted it. |
| `cancel_trade{id}` | Withdraw one of your own offers. |
| `end_turn` | End the turn. Refused in Speed mode (there are no turns). |

Offers are named by the `id` in the view's `trades`.

## Server to client

| Message | Meaning |
|---|---|
| `room_created{code}` | Answer to `create_room`, before anything else: the new room's code. |
| `welcome{token}` | Sent after a `join`: the seat's token, which the browser keeps (for this room) so that a reloaded tab or a dropped connection rejoins the same seat. Anyone with the token has the seat. |
| `maps{maps}` | Every map the host can choose from (see [The lobby](#the-lobby)). Sent once to everyone who joins or rejoins, and again after a `resync` in the lobby. |
| `setting_specs{specs}` | The table of numeric settings, `NUM_SETTINGS` in `src/game/settings.rs` (see [The lobby](#the-lobby)). Sent once to everyone who joins or rejoins, right after `maps`, so that a seat that comes back to a game in progress (and is sent no lobby) can still label the rules. |
| `terrain_specs{specs}` | The table of terrains, `TERRAIN_SPECS` in `src/terrain.rs`. Sent once to everyone who joins or rejoins, right after `setting_specs`, and never part of a `lobby`. `specs` has a row for each terrain, in the order of `terrain_pool` in a map file: `{key, name, article_name, has_number, robber_start_eligible, resource, corners, free_pick, diamonds, palette, glyph, reminder}`. `key` is the terrain's name in map files and on a board, `name` the same and `article_name` the name for a sentence ("a forest"). `has_number` says whether a hex of it carries a token (the desert's doesn't), `robber_start_eligible` whether the robber may start on it, `resource` the resource it makes (0 to 4) or `null`, `corners` (for a hex that pays by the corner, the Amalgam of Abundance) the resource of each of its six corners, clockwise from the upper right, `null` for a corner that gets nothing, and `null` altogether for every other hex, and `free_pick` whether it gives its buildings a free card of their choice instead (volcano, gold), and `diamonds` whether it pays diamonds instead (the diamond mine). `palette` is `{center, edge, border, hi}`, the colors it is drawn in, and `glyph` `{fill, fill2, stroke?}`, the colors of the resource symbol on it (`null` for a hex that makes none). `reminder` is a paragraph for the game info dialog while the board has such a hex, or `null`. The rules (what a hex pays, when, and what the robber stops) are not sent. |
| `map_added{map}` | One map that has just been uploaded (`POST /api/maps`), to everyone at the table, in the lobby or in a game. |
| `lobby{you,players,timer,settings,setting_specs,map}` | The lobby (see below). Sent to everyone on every change, and again after a game. A seat that is sent patches is sent this once, then `lobby_patch`es. |
| `lobby_patch{ops}` | What changed in the lobby since the last `lobby` or `lobby_patch` to this seat. See [Patches](#patches). |
| `game{seq?,view}` | The whole [game view](#the-game-view) for one seat. |
| `patch{seq,ops,log_from?,log?}` | The difference from the last message to this seat. See [Patches](#patches). |
| `error{message,code?}` | A refusal, in words fit to show to the player. A `code` says which kind, for the ones a client acts on: `color_taken` (a `join` whose color was just taken), `no_such_room` (the room isn't open, or has closed) and `no_room` (a message other than `create_room` on a connection that has no room). |

An unparseable message is answered with `error` "Unrecognised message".

## The lobby

`lobby{you, players, timer, settings, setting_specs, map}`:

- `you` is the receiving seat.
- `players` lists every seat: `{name, color, connected, bot}`. A bot is always `connected`. The host is always a person:
  if the host leaves and a bot would be first, the first person becomes host.
- `timer` is the [timer mode](Rules.md#timers) and `settings` the game rules, as the host last set them.
- `setting_specs` is the table of numeric settings, the same as in `setting_specs{specs}` below. It never changes, so a
  `lobby_patch` never touches it.
- `map` is the id of the chosen map.

The numeric settings are described once, on the server, and the client draws its form from that description:

- `setting_specs{specs}` is sent once to everyone who joins or rejoins (after `maps`), and every `lobby` carries the same
  table. `specs` lists every number in `Settings` in the order to show them: `{key, label, default, min, max, group}`.
  `key` is the field of `settings`, `label` its name (title case), `default` the standard value, `min` and `max` the range
  the server enforces, and `group` the heading the form lists it under (the rows of a group are next to each other).
  The on/off settings are not in it: they all start off except `friendly_robber` and `special_build`, which start on. [Rules](Rules.md#game-settings) lists the same table.
- A `set_settings` the server refuses (a number out of range, or numbers that don't go together, such as more starting
  settlements than settlement pieces) is answered with an `error` and the whole `lobby` again, to the sender alone even
  if it is sent patches. The client does not check those rules itself.

The maps to choose from are not part of the lobby, which changes with every join, timer and rule and would carry the
whole catalogue each time. They come apart, and a client keeps them for as long as it is connected (the table comes back
to a lobby that lists them, after a game, without being sent them again):

- `maps{maps}` is sent once to everyone who joins or rejoins (right after `welcome`, before the first `lobby`), and again
  when a seat in the lobby sends `resync`. `maps` lists every map the host can choose from, in the order to show them:
  `{id, name, author, hexes, players_min, players_max, builtin, recommended_settings?}`.
  `players_min` and `players_max` are who the map is meant for (`start` is refused with an `error` outside that range,
  and the lobby stays as it is). `recommended_settings` is the rule set the map suggests, present only if it suggests
  one. It is only ever *offered*: the lobby shows what it would change, and the host applies it by sending it as
  `set_settings`. The server never applies it itself.
- `map_added{map}` is sent to everyone at the table when a map is uploaded (see [Adding a map](#adding-a-map-http)): `map`
  is one entry as above, and goes at the end of the list the client holds. A client that joined at the very moment of the
  upload may be sent the map in both, so it lists a map once by its `id`.

If everyone leaves, the server forgets the game, the timer mode, the settings and the map choice.

## The game view

`game{view}` is **personalised**: you see your own hand and development cards, others only as counts. The view holds:

| Field | Meaning |
|---|---|
| `you`, `players`, `order` | Your seat; one entry per player (name, color, `connected`, card counts, knights, pieces left, visible points `vp`, `longest_road`, `harbour_points` (always 0 unless `settings.harbourmaster`), `diamonds` (public; always 0 without a diamond mine), `dice_income`); the seats in turn order. `vp_total`, `vp_breakdown` (`settlements`, `cities`, `dev_cards`, `largest_army`, `longest_road`, `harbourmaster`) and `stats` are filled in only when the game is over; `stats` holds `dice_income`, `dice_by_resource` (the dice income split by resource: an array of five whole numbers in the order brick, lumber, ore, grain, wool, which add up to `dice_income`), `dev_cards_bought` (with resources or a diamond), `diamonds_earned`, `trades`, `robber_gained`, `robber_lost`, `dice_discarded`, `blocked` (whole cards) and `luck` (cards, a number with up to two decimals, negative when unlucky). |
| `settings`, `timer_mode` | The rules of this game (with the bank and deck scaled for 5 to 15 players and the points to win for 4 or more, see [Rules](Rules.md#five-to-fifteen-players)) and the timer mode. |
| `board` | The board, in the short form below. **Only in a whole view**: a client that is sent patches gets it once. |
| `phase` | `setup`, `roll`, `discard`, `move_robber`, `steal`, `volcano_pick`, `main`, `road_building`, `special_build` or `game_over`. In `special_build` (a mini-turn of the Special Build Phase, see [Rules](Rules.md#special-build-phase)) `current` is the player whose mini-turn it is, who may build, buy a development card or `end_turn`. |
| `current`, `rolled`, `dice`, `roll_counts` | Whose turn it is; whether they rolled; the dice (`[a, b]` or `null`); how many times each total 2 to 12 was rolled this game. In Speed mode nobody has a turn: in setup `current` is who places, and after it `current` is whoever places the robber on the next 7 (and, during a robber move, whoever is placing it). `rolled` is true and `dice` is the last roll. |
| `robber`, `buildings`, `roads` | The robber's hex; for each corner `null` or `{owner, city}`; for each side `null` or the owner. Bridges are roads on the sides numbered after the land sides. |
| `hand`, `dev`, `dev_new`, `vp_you` | Your cards: resources, development cards you can play, development cards bought this turn (not yet playable), and your points including hidden ones. |
| `bank`, `deck_left`, `dev_played` | What the bank holds; cards left in the deck; whether you played a development card this turn. |
| `ratios`, `harbours` | Your bank ratio for each resource; the harbours you own (`any`, and `resource` for each), which the trade dialog needs, because you can't be offered bank-rate deals those give. |
| `speed_roll_secs_now` | Speed mode: the seconds the countdown to the next roll lasts. 10 unless `settings.variable_speed` has made it grow. |
| `discard_limit_now` | The discard limit a 7 is held to right now (the 7 being dealt with in the discard phase, otherwise the next one). `settings.discard_limit` is where it starts; it is higher with `settings.variable_discard`. |
| `monopoly_locked` | For each resource, whether the Monopoly lock applies to you now (all false when it isn't your turn). |
| `setup_needs` | In setup, `"settlement"`, `"city"`, or `"road"`: what the current player must place. |
| `discards`, `steal_candidates` | Who must discard, and how many; who the robber's owner may steal from. |
| `volcano` | While free picks are owed: `{hex, player, left, setup, mist}`, the hex, the player whose pick it is, how many cards they still pick, whether this is the free card for a last starting settlement rather than an eruption, and whether it is the free card for a gold field or volcano that a road has just turned over (`hex` is that hex; the game goes back to what it was doing afterwards, and `volcano.player` is the road's builder, which in setup need not be the player whose turn it is). |
| `revealed` | Left out until there is one: the hexes that began under [mist](Rules.md#mist) and have been turned over, as `[hex, terrain, number]`. In the `board` such a hex is **always** `[q, r, "mist", null]`, because the board is sent once and never patched, so this list is how a client learns what the hexes turned out to be (`terrain` is one of the usual names, and `number` is `null` for a desert). The robber's start hex is listed from the first message if the map marked it with mist. |
| `lava`, `damaged` | Where the last lava flow went, `{hex, die, vertex}` (cleared by the next roll); the corners holding a settlement that is on loan after lava hit a city. |
| `road_building_left` | Free roads still to place. |
| `trades` | The [open offers](#open-trade-offers). |
| `longest_road_holder`, `largest_army_holder`, `harbourmaster_holder`, `winner` | Seats, or `null` (`harbourmaster_holder` is always `null` unless `settings.harbourmaster`). |
| `log`, `log_start` | The newest 25 [log events](#the-game-log) and the number of the first of them. |
| `timer` | The running [countdown](#the-timer), or `null`. |

The game's phase also says which action is next: for example in `volcano_pick`, only the player in `volcano.player` can
`volcano_pick`.

**Where you may build is not in the view.** An earlier version sent `legal`, `{settlements, cities, roads, bridges, hexes}`,
and it was the largest part of most patches: a patch replaces a whole array whose length changed, so every setup placement
sent every free corner on the map again, and in Speed mode every build did it for each of up to 15 seats. The client
works the lists out itself from what it holds (`board`, `buildings`, `roads`, `players`, `damaged`, `revealed`,
`settings`, `robber`, `phase`, `current`, `setup_needs`): `web/src/legal.ts`, a port of `Game::legal` in `src/game/legal.rs`.
The two must be changed together, and `web/scripts/legal-test.mjs` holds the port to the rules. It only decides what the
page highlights and enables. The server checks every action by the rules and never by those lists, so a wrong list costs a
refused click and nothing else. (The one thing the client has to infer is the corner of the settlement waiting for its road
in `setup`: it is the current player's building that has no road at it yet.)

## Open trade offers

`trades` is a list of `{id, from, give, want, replies}`. `replies` is indexed by seat, each `proposer`, `pending`,
`accepted`, `declined` or `blocked`. `blocked` marks a player who owns the harbour that makes the offer a bank-rate deal
for them, so they can't accept it (they can still decline it); see [Rules](Rules.md#trading). The browser hides offers you
have declined. Up to 4 offers can be open at once, each with its own `id`, unique for the whole game.

## The timer

`timer` is `null` or `{kind, player, remaining_ms, total_ms}`:

- `kind` is `setup_settlement`, `setup_city`, `setup_road`, `roll`, `discard`, `robber`, `steal`, `volcano`, `ranch`, `turn`, `special_build` (a mini-turn: 15, 20, 30 or 45 s by the timer mode) or, in Speed mode,
  `auto_roll`: the countdown to the next automatic roll (10 s, longer with a variable roll timer, in which case `total_ms` is the length of the countdown that is running; see [Rules](Rules.md#speed-mode)).
- `player` is whose action the clock waits for (during a volcano pick, the player whose pick it is).
- `remaining_ms` is measured when the view was built, so clients count down from the moment the message arrives, and need
  no synchronised clock. Every action (and every timeout) sends a fresh view, which also reflects bonuses.
  (A client that is sent patches is told the time again only when it isn't where that countdown has got to: see
  [Patches](#patches).)

## The game log

The log holds structured events, `{"type": ..., ...}`, which the browser turns into sentences. Events are numbered from 0
for the whole game, and a view carries the newest 25. They are defined in `src/log_event.rs`:

| Group | Events |
|---|---|
| Game and setup | `game_started`, `map_chosen{map,name}` (not for Standard), `custom_rules{changes}`, `turn_order{order}`, `setup_ended_early`, `setup_complete` |
| Dice and the robber | `rolled{player,dice}`, `dice_rolled{dice}` (Speed mode: the server's roll), `collected{player,cards}`, `bank_short{resource}`, `must_discard{limit}`, `discarded{player,count}`, `robber_must_move`, `robber_moved{player}`, `stole{player,victim}` |
| Volcano and gold | `volcano_picked{player,resource}`, `volcano_blocked{hex}`, `volcano_bank_empty`, `lava_flow{hex,die,effect,owner}` with `effect` of `nothing`, `destroyed` or `demoted`, `gold_picked{player,resource}`, `gold_blocked{hex}` |
| Building and cards | `placed_settlement`, `placed_city`, `built_settlement`, `built_road`, `built_bridge`, `built_city`, `bought_dev_card`, `played_knight`, `played_road_building`, `played_year_of_plenty{player,first,second}`, `played_monopoly{player,resource,taken}`, `played_alchemist{player}` (followed by the `rolled` event with the chosen dice) |
| Ranch | `ranch_returned{player,count}` (`count` sheep went back to the bank and that many picks follow), `ranch_picked{player,resource}`, `ranch_blocked{hex}` |
| Diamonds | `diamonds_collected{player,count}` (a roll, the last starting placement or a mist reveal paid `count` diamonds), `bought_dev_card_with_diamond{player}` |
| Mist | `mist_lifted{player,hex,terrain,card,second?}` (`second` is the other card when a road runs along a side of an amalgam of abundance; a road or bridge turned `hex` over; `card` is the resource it paid, or `null` for a desert, a ranch, a diamond mine, an empty bank, or a gold field or volcano whose free pick follows), `mist_picked{player,resource}` (that free pick) |
| Trading | `bank_trade{player,give,get,ratio}`, `trade_proposed{player}`, `trade_completed{player,with}` |
| Awards and the end | `longest_road_taken{player,roads}`, `longest_road_lost`, `largest_army_taken{player,knights}`, `harbourmaster_taken{player,points}` (`points` are the harbour points that took it), `harbourmaster_lost` (nobody holds it any more), `won{player,points}` |
| Timers | `timed_out{player,kind}` (`kind` as in the [timer](#the-timer)) |

A game opens with `map_chosen`, unless it is the Standard map.

## HTTP

**`GET /api/lobby?room=ABCD`** returns `{"taken":[...]}`, the colors already taken in that room, so the join screen can
grey them out before the socket is open. A room that isn't open is answered `404` with `{"issues":[...]}`. With no `room`
it answers `{"taken":[]}` (nothing is taken before a room is picked), which is also what the container's health check asks.

**`GET /api/rooms`** returns `{"rooms":[...]}`, the lobbies that are open to join, newest first, for the start page (`/play`)
to list. A room is listed while its game hasn't started and it has a free seat; once its game starts, or it fills or
closes, it drops off the list. Each entry is `{"code","host","players","max_players","map","colors"}`: the room's code, the
name of the person in seat 0, how many seats are filled (computer players included) and how many there can be, the name of
the map the host has chosen so far, and the color of each seat in seat order. With no open room the answer is `{"rooms":[]}`.
There is no way to hide a room from this list.

### Adding a map (HTTP)

`POST /api/maps?room=ABCD` with the map's JSON as the body (at most 256 KB) and the host's seat token for that room, the
one from `welcome`, as `Authorization: Bearer <token>`:

    curl -X POST "http://localhost:3000/api/maps?room=ABCD" -H "Authorization: Bearer $TOKEN" --data-binary @examples/maps/archipelago.json

The map is added to that room's list and no other's: every room starts with the built-in maps and the maps folder, and what
is uploaded to it goes when the room does.

A good map is answered with `201` and `{"id","name","warnings"}` (`id` and `name` are what the map was added as, which
differ from the file's if they were taken; `warnings` are the things `validate` calls warnings), and everyone at the table
is sent a `map_added` message with the map. (The lobby is not sent again.) Every failure is answered with `{"issues":[...]}` (a list of sentences) and a
status:

| Status | Meaning |
|---|---|
| `400` | no `room` in the address |
| `404` | the room isn't open |
| `401` | no known token (in that room) |
| `403` | the token isn't the host's |
| `413` | over 256 KB |
| `422` | not a good map (every issue is listed, as `validate` lists them), or not UTF-8 |
| `409` | the 10-upload limit is used up |
| `500` | something went wrong inside the server while checking the map |

Uploaded maps are kept in memory only. See [Maps](Maps.md#putting-your-maps-in-the-lobby).

### Downloading a finished game (HTTP)

`GET /api/played?room=ABCD` with a seat token for that room (any seat, not only the host's) as
`Authorization: Bearer <token>` answers `{"map":{...},"settings":{...}}` once the game is over:

- `map` is a [map file](Maps.md#the-map-file) of the board as it was played. Every terrain, number token, harbour and mist
  hex is written in, `robber_start` is where the robber began, and the pools are empty, so it deals the same board every
  time. The rest, `recommended_settings` included, is as the map had it.
- `settings` is every game rule the game was played with (with the bank and deck as sized for the table), in the shape of a
  [settings file](Rules.md#game-settings). The turn timer is not a game rule and is not in it.

The results screen saves each as a file of its own. Failures are answered with `{"issues":[...]}`: `400` no `room` in the
address, `404` the room isn't open, `401` no known token (in that room), `409` there is no finished game (the map would
give away what is under the mist).

`GET /api/replay?room=ABCD`, with the same seat token, answers the [replay file](#replay-files) of the finished game as
`application/octet-stream`, with `Cache-Control: no-store`. The failures are the same: `400`, `404`, `401`, and `409` while
there is no finished game (a replay shows every hand). Like the two files above it can be had until the last person has
left the results screen; after that the game is gone.

Anything else is served from `STATIC_DIR` (default `web/dist`), and unknown paths get `index.html`, so the browser's
routes (`/play`, `/map-editor`, `/replay`, the changelog, and `/r/ABCD` for a room) work when a page is reloaded.

## Patches

By default every action sends every seat the whole `game{view}`. The board is a fifth to a third of it (before the board
was sent in its short form: half to three quarters), though it never changes during a game. A client can ask for less
with `"delta": true` in its `join`, which the browser client does. Such a seat is then sent:

- `game{seq: 0, view}` first: the whole view, board and log included. It is sent again, and `seq` starts from 0 again,
  when the seat reconnects, when it sends `resync`, and when a new game starts after a lobby.
- `patch{seq, ops, log_from?, log?}` after every change, and nothing at all when nothing the seat can see has changed.
  `seq` is one more than the last message's (a client that sees a gap, or a patch that doesn't fit, sends `resync` and
  ignores patches until the next `game`).

`ops` change the view as the client holds it, in order, and say nothing of the board (which never changes) or of the
`log` and `log_start` (see below). An op is `[path, value]`, which sets what is at `path` to `value`, or `[path]`, which
removes the key there. A `path` is an array of steps from the top of the view: a string is a key of an object, a number is
an index into an array. For example `[["buildings", 17], {"owner": 1, "city": false}]` and
`[["players", 2, "cards"], 5]`. Arrays are patched entry by entry only when that is shorter than sending them (a long array
that is mostly `null`, like `buildings` and `roads`, or one of objects, like `players`); a short list of numbers, such as
`hand`, comes whole, and so does an array whose length has changed (`trades`). `remaining_ms` of the `timer` is left out
while the same countdown runs where the client has counted it to (within half a second), so it is sent when the clock
starts, changes hands, or is given a bonus. Every such fresh send also raises `timer.sent`, a count that is only in
patched views (a whole view has none). That is how a client learns that a countdown started again at the very same
`remaining_ms`, as the Speed mode roll countdown does after every roll: a client restarts its own countdown whenever it
is told anything about the `timer`.

The log is numbered, not patched: `log` holds the events the client doesn't have, the first of which is number
`log_from`. The client appends them and keeps the newest 25 (`LOG_WINDOW`, the same number in `src/game/view.rs` and
`web/src/patch.ts`, which must agree), and `log_start` is the number of the first it keeps. A client that finds
`log_from` isn't where its own log ends asks for a `resync`.

The lobby is patched the same way, for a seat that sends `delta`: `lobby{...}` first (and again after a `resync`, on
reconnecting, and for the lobby that follows a game), then `lobby_patch{ops}` after each change, and nothing when the change
is not one the seat can see. The ops are applied, in order, to the lobby as the client holds it (the fields of `lobby`
without `type`), with paths such as `[["timer"], "fast"]`, `[["settings","points_to_win"], 10]` or
`[["players"], [...]]` (the list of seats comes whole when a player joins or leaves). There is no `seq`: a lobby patch that
doesn't fit, or comes when the client holds no lobby, is answered with `resync`.

A client that doesn't send `delta` is sent a whole `game{view}` after every action, and a whole `lobby` after every change,
exactly as before, with no `seq`. `src/patch.rs` makes patches and `web/src/patch.ts` applies them.

## Replay files

A replay is a finished game saved as a file (`.strp`), which the replay page (`/replay`) opens in the browser without the
server. It records what happened, not what was done: after every change to the game, how the game differs from a moment
before. The reader therefore needs no game rules, and dice, steals, lava and timeouts need nothing special. The writer is
`src/game/replay.rs` and the reader `web/src/replay.ts`; they must be changed together.

    "STRP"  version  gzip( header  snapshot  opening_frame  frame* )

The first four bytes are the letters, the fifth the format version (`1`), and the rest is gzip. The version changes when
the encoding below does. A new field in the game view does not change it: it is recorded like the others.

Numbers called *uint* are unsigned LEB128. Inside the gzip:

- **header**: a uint length, then that many bytes of JSON: `{"board", "map_name", "frames", "truncated"}`. `board` is
  [the board on the wire](#the-board-on-the-wire) as dealt (with `"mist"` for what began face down), `frames` the number of
  frames after the opening one, and `truncated` is true if the record reached its limit and stops short of the end.
- **snapshot**: one *value*, the game when it started. It is [the game view](#the-game-view) without `board`, `log`,
  `log_start`, `timer` and the fields that belong to one seat, plus `seats`: an array, by seat, of those fields (`you`,
  `hand`, `dev`, `dev_new`, `vp_you`, `dev_played`, `ratios`, `harbours`, `monopoly_locked`, `road_building_left`). Every
  player is `connected`. Points (`vp`, `vp_you`, `vp_total`), longest road lengths and award holders are all in it, so a
  reader never works them out.
- **frame**: the time since the frame before in milliseconds (uint); the number of changes (uint) and the changes, each a
  *path* and a *value*, as in [patches](#patches); the number of new [log events](#the-game-log) (uint) and each as a
  *value*. The opening frame holds the events of the game being set up and belongs to the first moment, so a file has
  `frames + 1` of them and `frames + 1` moments to show.

A **value** is a tag byte and what follows it:

| Tag | Value | Followed by |
|---|---|---|
| 0 | null | |
| 1 | false | |
| 2 | true | |
| 3 | integer | a uint, zigzag encoded (0, -1, 1, -2 are 0, 1, 2, 3) |
| 4 | other number | 8 bytes, a little-endian float |
| 5 | string | a *string* |
| 6 | array | a uint count, then that many values |
| 7 | object | a uint count, then that many pairs of a *string* (the key) and a value |
| 8 | removed | nothing. Only as the value of a change: the key at the path is removed |

Strings and paths are numbered in the order the file first uses them, from 0, each kind on its own. A **string** is a uint
number; if it is the next unused number, it is followed by a uint length and that many bytes of UTF-8. A **path** is a uint
number; if it is new, it is followed by a uint count of steps and the steps, each `0` and a *string* (a field) or `1` and a
uint (a position in an array).

**Limits.** The server records at most 4 MiB before compression (`MAX_REPLAY_BYTES`), so a table cannot fill its memory by
offering and withdrawing trades for ever. The reader refuses files over 8 MiB, or 16 MiB unpacked, and values nested more
than 32 deep. In the tests' random games a move takes about 15 bytes of the file: a 15-player game of some 11,500 moves is
about 160 KB.

## The board on the wire

Where a hex is drawn, and what its corners ("vertices") and sides ("edges") are numbered, all follow from the hexes' `q`
and `r`, so the server does not send them. `board` is:

    { "map": "earth", "style": { "sea_grid": true },
      "hexes": [[5, 0, "forest", 8], [6, 0, "desert", null], ...],
      "ports": [{ "a": 12, "b": 13, "resource": null }, ...],
      "bridges": [[40, 41], ...],
      "desert": 17 }

- `map` is the id of the map the game is on, and `style` is the map's `style` (`{sea_grid}`; the browser draws from this,
  never from the map's name).
- `hexes` are `[q, r, terrain, number]` in the order of the map file. That order numbers the corners and sides, so it is
  part of the protocol. `terrain` includes `volcano`, `gold`, `diamond_mine`, `ranch` and `amalgam_of_abundance`.
- `ports` name their two corners by number, and `desert` is the hex the robber starts on.
- `bridges` are the bridge sites as pairs of corner numbers, in side order; it is left out when there are none.

A client numbers the corners and sides as `Geometry::build` (`src/board.rs`) does: go through the hexes in order and
through each hex's six corners clockwise from the upper right, a corner not seen before takes the next number; then go
round each hex's six sides (corner `i` to corner `i + 1`), a side not seen before takes the next number, stored smaller
corner first; the bridge sites follow, numbered on from the last land side. The browser does this in
`web/src/boardGeometry.ts` (with `web/src/hexGrid.ts`), once, when a whole view arrives. `cargo test` keeps `web/scripts/board-golden.json` true to the
server, and `web/scripts/board-geometry-test.mjs` holds the browser to it (see [Development](Development.md#tests)). A board
is about 0.7 KB (Standard), 2.6 KB (Earth) or 3.5 KB (USA); it was 4.9, 21.8 and 31.4 KB when it carried every position and
side.
