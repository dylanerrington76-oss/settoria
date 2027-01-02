# Maps

A map is a JSON file describing which hexes exist, which terrain and number tokens are fixed and which are dealt at
random, and where the harbours go. Standard, Earth and USA are map files like any other, so a map you write is never
second-class. This page covers the maps that come with the game, how to get yours into the lobby, the map editor, the
file format and the `validate` command.

- [Maps that come with the game](#maps-that-come-with-the-game)
- [Putting your maps in the lobby](#putting-your-maps-in-the-lobby)
- [The map editor](#the-map-editor)
- [The map file](#the-map-file)
- [Volcanoes and gold](#volcanoes-and-gold)
- [Mist](#mist)
- [Checking a map: `validate`](#checking-a-map-validate)

## Maps that come with the game

The files are in `maps/builtin/`. A map in `BUILTIN_MAPS` (`src/builtin.rs`) is compiled into the program with
`include_str!`, so the binary needs nothing next to it, and it is always in the lobby. Built-in maps are never replaced
by a file of the same name.

| Map (`id`) | Hexes | Players | Harbours | Notes |
|---|---|---|---|---|
| Standard (`standard`) | 19 | 2 to 4 | 9 on the coast ring (4 × 3:1, one 2:1 per resource) | A single island, randomised every game: 4 forest, 4 pasture, 4 fields, 3 hills, 3 mountains, 1 desert, and 18 number tokens. |
| Earth (`earth`) | 81 | 2 to 15 | 27, fixed | Seven islands, with a faint hex grid drawn across the sea (`sea_grid`). |
| USA (`usa`) | 140 | 2 to 15 | 25, fixed | One big island; every terrain, token and harbour kind is dealt at random. |
| Texas | 65 | 2 to 4 | 10, fixed | **File only** (see below). |
| Europe | 106 | 2 to 15 | 26, fixed | **File only** (see below). By Dylan Errington. |

**Texas and Europe are files in `maps/builtin/` but are not built in:** they are not in `BUILTIN_MAPS`, and the maps
folder is not searched below its top level, so a server started as it is does not offer them in the lobby. (Their
board geometry is still checked by the tests.) To play them, copy `texas.json` or `europe.json` into `maps/` (see
below), or upload them. To make one built in, add it to `BUILTIN_MAPS`, whose length is part of its type.

None of these maps contains a [volcano or gold](Rules.md#special-hexes-volcano-and-gold) hex. Make a map with them in the
[editor](#the-map-editor).

The built-in files make good templates. Standard shows a single island with `"ring"` harbours, Earth shows fixed
harbours, a fixed desert and a constraint, and USA shows a large island with fixed harbour spots and everything else
dealt at random. The order of the hexes in a file decides how corners and sides are numbered (it is part of
the [protocol](Protocol.md#the-board-on-the-wire)), so the built-in files keep a fixed order; it doesn't matter for
a map of your own. `examples/maps/archipelago.json` is a small example written the way a person would write one.

## Putting your maps in the lobby

**From a folder.** When the server starts it reads every `*.json` file directly inside `MAPS_DIR` (default `maps/`).
Folders under it are not searched (so `maps/builtin/` is not loaded twice), and files starting with `.` are ignored.
For each file it checks the size (256 KB at most), parses it and validates it exactly as [`validate`](#checking-a-map-validate)
does, then adds it to the lobby. Files are read in name order, up to 10 of them, so the same folder gives the same ids
every time. Restart the server to pick up a new file; with Docker, `./maps` is mounted read-only, so use
`docker compose restart settoria`.

A file that is no good never stops the server. It is logged to stderr with its name and every issue, then skipped,
and the startup banner says what happened:

    maps: skipped foo.json: the map has no hexes
      Maps folder:    maps: Loaded 3 maps, skipped 1 (foo.json: the map has no hexes)

The id of a map is its file name without `.json`, made safe (`My Map.json` is `my-map`). If an id or a name is already
taken (by a built-in map, or by another file) a number is added: `earth.json` holding a map called "Earth" loads as
`earth-2`, "Earth (2)". Names are compared without regard to case.

**By upload.** The host can add a map while the server runs with `POST /api/maps?room=CODE` (see
[Protocol](Protocol.md#adding-a-map-http)). An uploaded map belongs to the room it was uploaded to: only that table sees it,
and it goes when the room closes (or the server stops). At most 10 can be uploaded to one room.

Whichever way a map arrives, its `name` and `author` are at most 32 characters of plain text (no line breaks, control
characters or invisible characters), because the lobby shows them in small buttons.

In the lobby, maps for another number of players than are seated are greyed out, so 5 to 15 players play on Earth,
USA, Europe or a map that says so. A map may also suggest game rules (`recommended_settings`); the lobby offers them to the
host and never applies them by itself.

## The map editor

The **map editor** link at the bottom of the lobby (`/map-editor`) builds a map file without writing JSON. Drag pieces
from the bar onto the blue sea and move them around; drag a piece back onto the bar (or select it and press Delete) to
remove it. Ctrl+Z and Ctrl+Shift+Z undo and redo, the wheel zooms and dragging the water pans (or the middle button, anywhere).
For big maps there are tools and a selection, described [below](#building-big-maps).

| Piece | In the file |
|---|---|
| Striped hex (red and black) | a hex whose terrain is dealt at random: any resource, or a desert |
| Forest, Pasture, Fields, Mountains, Hills | a hex with `"terrain"` fixed to `"forest"` (lumber), `"pasture"` (wool), `"fields"` (grain), `"mountains"` (ore) or `"hills"` (brick). Its number token is still dealt from the pool, like any hex whose number isn't written in |
| Desert | a hex with `"terrain": "desert"` |
| Volcano | a numbered hex with `"terrain": "volcano"`: free resources, then lava (see [Volcanoes and gold](#volcanoes-and-gold)) |
| Gold | a numbered hex with `"terrain": "gold"`: free resources, no lava |
| Diamond | a numbered hex with `"terrain": "diamond_mine"`: pays diamonds, which buy development cards (see [Rules](Rules.md#diamond-mines)) |
| Ranch | a numbered hex with `"terrain": "ranch"`: buildings swap sheep for cards of the owner's choice (see [Rules](Rules.md#ranches)) |
| Amalgam of Abundance | a numbered hex with `"terrain": "amalgam_of_abundance"`: each corner collects its own resource (see [Rules](Rules.md#amalgam-of-abundance)) |
| Mist (the **Mist** button, or the M key, with a hex selected) | `"mist": true` on the hex. The hex keeps its terrain and number in the editor, drawn under a thin fog; in a game nobody sees them until a road reaches it (see [Mist](#mist)) |
| Port | a harbour on the coast of a hex, its kind dealt at random (a port can only sit on a coast edge; a hex placed against it removes it) |

Striped means "dealt at random" everywhere in the editor. Hexes you place with a terrain (a resource, desert, volcano,
gold, diamond mine, ranch or Amalgam of Abundance) are never part of the random deal, so they don't change what the striped hexes become. The `terrain_pool`, `token_pool`
and harbour `pool` are worked out from what is on the map, so they always add up: resources are shared out evenly (Standard's 4/4/4/3/3 split when the
numbers don't divide), number tokens follow the Standard set, and about a fifth of the harbours are 3:1. **Settings** sets
the author, the player range (by default worked out from how many starting settlements fit) and how many of the striped
hexes become deserts (by default one if you placed no desert yourself). The editor runs the same checks as `validate`
(name, room for the starting settlements, touching fixed numbers, and so on) and only offers **Download** when the
map would be accepted; problems and notes are listed from the status button.

### Building big maps

The tools down the left of the sea decide what the left mouse button (or one finger) does. Each has a key.

| Tool | What it does |
|---|---|
| **Move** (V) | The default: pick pieces up and move them, drag the water to pan. Shift-click a hex to add it to the selection or take it out, and Shift-drag on the water to draw a box |
| **Box select** (Q) | Drag a rectangle to select every hex whose middle is inside it (a click on one hex selects it). Hold Shift to add to what is already selected |
| **Paint** (B) | Drag over the sea to fill it with hexes. Click a hex piece on the bar to choose what to paint (the striped hex by default); the harbour piece can't be painted. Only empty cells are filled, unless **Also repaint hexes already there** is ticked |
| **Erase** (E) | Drag over hexes to take them away, with the harbours that stood on them |
| **Paste** (Ctrl+V) | Stamps the copied hexes where you click, as many times as you like. Esc or **Done** stops |

The brush covers 1 cell, or 7, 19, 37, 61 or 91 for sizes 1 to 6 (**Brush size** on the left, or the [ and ] keys). A whole
stroke is one step of undo. The paint and the erase brush never go past the edge of the map area or past the limit of 500 hexes.

**Select all…** (left, under the tools) selects every hex, or every hex of one terrain, every striped hex or every hex under
mist. Ctrl+A selects every hex. The bar along the bottom of the sea then works on the whole selection:

| Button | Key | Does |
|---|---|---|
| Set terrain… | | gives every selected hex that terrain (Striped for "dealt at random"). A desert loses any number it had |
| Mist | M | puts every selected hex under mist, or takes it off them all if they all have it |
| Copy, Cut | Ctrl+C, Ctrl+X | keep a copy of the selected hexes and their harbours (the copy stays when you open another map, so a piece of one map can go into another) |
| ↔ ↕ | H, J | flip the selection left to right, or top to bottom, about its middle |
| ↻ ↺ | R, Shift+R | turn it a sixth of a circle clockwise or anticlockwise about its middle |
| Delete | Del | removes the selected hexes and their harbours |

Drag any one of several selected hexes to move them all together (the others come with it, and the dashed outlines show where
each will land; red means it would overlap a hex that is staying, or leave the map area). A move, a flip or a turn that
would do that is refused with a message instead. Harbours always travel with their hex, and flipping or turning
a selection also flips or turns which side of the hex they face. A harbour that ends up with no coast to stand on (a neighbour
now covers it) is removed, and a message says so; Undo brings it back.

While **Paste** is active the flip and turn buttons (and H, J, R) act on the copy instead, so a half of a symmetric map
can be copied, flipped and stamped as its mirror image. The copy is stamped with its middle on the cell under the pointer
and only where every one of its cells is free; the stamped hexes are then selected.

**Import** (or dropping a file on the page) opens an existing map file to edit, such as the ones in `maps/builtin`.
Fixed terrain, numbers, harbour kinds, `robber_start`, `recommended_settings` and the pools are kept, and a map that is
opened and saved without changes comes out the same. Maps with `"mode": "ring"` harbours are opened with the harbours at
fixed positions.

The editor's checks are a second copy of the server's (`web/src/mapModel.ts` follows `src/validate.rs`), so the server's
verdict is the one that counts.

## The map file

A map is a `MapDef` (`src/map_def.rs`) written as JSON. Unknown fields are refused, so a misspelt field is an error
rather than silently ignored, and a mistake in the JSON itself is reported with line and column. A value that is dealt at
random is written `"?"` (or left out).

| Field | Meaning |
|---|---|
| `version` | Always `1`. |
| `name`, `author` | Shown in the lobby (at most 32 characters each). |
| `players` | `{ "min": 2, "max": 15 }`, within 2 to 15 (2 to 4 if left out). |
| `hexes` | `{ "q": 1, "r": 0 }` per land hex (axial coordinates in `-100` to `100`, at most 500 hexes). Add `"terrain"` and/or `"number"` to fix them. |
| `terrain_pool` | Terrains dealt to the hexes whose terrain isn't fixed: `{ "forest": 4, "desert": 1, ... }`. Must add up to exactly that many hexes. |
| `token_pool` | Number tokens dealt to the numbered hexes whose number isn't fixed: `{ "6": 2, ... }` (2 to 12, never 7). Must add up to exactly the number of numbered hexes still waiting for a token. |
| `ports` | `{ "mode": "fixed", "spots": [{ "q", "r", "side" }], "pool": { "any": 4, "ore": 1, ... } }`, or `{ "mode": "ring", "spacing": [3,4,...], "pool": {...} }` for a single island (gaps between harbours, in coast edges, adding up to the coast's length). A spot may fix its `"kind"`. |
| `robber_start` | `{ "q", "r" }`. Default: a random desert (a map with no desert must say). |
| `constraints` | `spread_tokens` (default `true`: no equal numbers touching and no 6/8 touching) and `deserts_avoid_fixed_deserts` (default `false`: deserts dealt from the pool never touch a desert written into the map). |
| `recommended_settings` | The rules the map suggests (see [Rules](Rules.md#game-settings)); the validator checks room for the starting settlements against them. |
| `style` | How the browser draws the map; cosmetic only. `{ "sea_grid": true }` draws a faint hex grid across the open sea (Earth does). Unknown keys are refused. |

- **Terrains** are `hills`, `forest`, `mountains`, `fields`, `pasture`, `desert`, `volcano`, `gold`, `diamond_mine`, `ranch` and `amalgam_of_abundance`.
- **Harbour kinds** are `any` (3:1) and one for each resource: `brick`, `lumber`, `ore`, `grain` and `wool` (2:1).
- **Harbour sides** run clockwise from the east: 0 east, 1 south-east, 2 south-west, 3 west, 4 north-west, 5 north-east.
  A harbour can only sit on a coast edge.
- **Bridge sites** are not in the file: they are worked out from the geometry when a game with bridges starts (see
  [Rules](Rules.md#bridges)).
- **Number tokens** go to every hex that has one: all the resource hexes, gold, diamond mines, ranches, Amalgams of Abundance and volcanoes. A desert never has one. A diamond mine's or a ranch's token is dealt like a resource hex's.

An example of the hexes of a map that fixes some things:

    "hexes": [
      { "q": 0, "r": 0, "terrain": "desert" },
      { "q": 1, "r": 0, "number": 6 },
      { "q": 2, "r": 0, "terrain": "gold" },
      { "q": 1, "r": 1, "terrain": "volcano", "number": 8 },
      { "q": 0, "r": 1 }
    ]

## Volcanoes and gold

Both are written like any other terrain, either on a hex (`"terrain": "volcano"`) or in the `terrain_pool`
(`"volcano": 2`), and both take a number token from the pool like a resource hex. The rules for how they play are in
[Rules](Rules.md#special-hexes-volcano-and-gold); this is what a map author needs to know.

- **Both volcanoes and gold get the best available numbers.** Any volcano or gold hex without a written number takes
  from the `token_pool` in best-first order, starting and alternating with `6` and `8`, then `5` and `9`, `4` and `10`,
  `3` and `11`, and `2` and `12`. A volcano or gold hex with a number explicitly written into the map keeps its written
  number.
- **Spreading tokens (`spread_tokens`).** While `spread_tokens` is on (the default), a volcano or gold hex whose turn
  to draw would place a number that clashes with a neighbour (another `6`/`8`, or the same number) skips that token and
  takes the next best non-clashing number available in the pool, so adjacent volcanoes or gold hexes are allowed. When
  dealt from the `terrain_pool`, volcanoes and gold prefer hexes that can hold a `6` or `8` without clashing before
  falling back to other spots.
- Neither makes a resource by itself. `validate` counts every hex that is not a desert as "producing", volcanoes and
  gold included, so it won't object to a map with no resource hexes at all; it does warn when one of the five
  resources has no hex (*missing resource*). Give a map with volcanoes ordinary resource hexes as well, because lava
  wrecks what is built beside a volcano.

## Mist

Any hex can say `"mist": true` (`false`, the default, may be left out):

    { "q": 1, "r": 0, "terrain": "gold", "mist": true }

It can go on a fixed or a dealt hex, with or without a number: the terrain and token are dealt as usual, and then hidden from
the players until a road or bridge reaches the hex. The rules are in [Rules](Rules.md#mist); what a map author needs to know:

- **No starting settlement may touch a hex under mist**, so the room for the starting settlements is counted without
  the corners of those hexes (`validate` and the editor both do this, exactly, and the default player range follows it). A map
  with too much mist for its players to place their starting settlements is an error (*not enough settlement room*), like
  any other map without room.
- If every desert on the map is under mist, the robber still starts on one of them, and that hex is turned over.
  Otherwise a desert that is not under mist is chosen. `robber_start` is turned over too if it names a hex under mist.
- `examples/maps/fog-isles.json` is a small example: the Standard layout with mist on its six corner hexes, one of them gold.
- The `"mist"` field is new: a server from before it refuses a map that has one (unknown fields are errors).

## Checking a map: `validate`

    cargo run --release -- validate examples/maps/archipelago.json [more.json ...]

(With Docker: `docker compose run --rm settoria validate /app/maps/my-map.json`.) It lists *every* problem in one
pass and starts no server. **Errors** make a map unusable; **warnings** are worth knowing but leave it playable. Exit
status: 0 = playable, 1 = the map has errors, 2 = a file can't be read or parsed.

It works out, besides the usual mistakes, whether the starting settlements really fit under the distance rule (exactly,
not by estimate: the most players the map allows, times the starting settlements of its `recommended_settings` or of the
default rules), and tries dealing the number tokens up to ten times to see whether the map can be dealt reliably. For
each map it prints a summary: hexes, islands, how many are not deserts (shown as "producing"), harbours, settlement
room and the count of every terrain.

| Warnings | Meaning |
|---|---|
| Tight settlement room | Setup would fit if everyone placed perfectly, but careless placement could run out of corners. |
| Missing resource | No hex of that terrain exists, so the resource is only available through the bank. |
| Lopsided resources | One resource is far scarcer than another. |
| Island without resources | A whole island of nothing but desert. |
| No harbours | Players can only trade 4:1 with the bank. |
| Harbours share a corner | Two harbours meet at a corner (one settlement uses both, and their pictures overlap). |
| Deal often fails | Some trial deals of the tokens failed, so starting a game on the map sometimes fails and has to be retried. |

The checks run in layers (see [Architecture](Architecture.md#map-validation)), and a layer only runs if the ones before
it found nothing wrong, so fixing the first errors can reveal the next ones. A report keeps at most 100 errors and 100
warnings.
