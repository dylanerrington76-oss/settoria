# Rules

This is how Settoria plays, as the server implements it (`src/game/`; the rules engine validates every action, so
what is written here is what is enforced). The base rules are the familiar ones, plus a handful of Settoria's own: special hexes
(volcano, gold, diamond mine, ranch and Amalgam of Abundance), bridges, two trading rules aimed at fairness, and a chosen set of **game settings** the host can
change in the lobby.

- [The game at a glance](#the-game-at-a-glance)
- [Setup](#setup)
- [A turn](#a-turn)
- [Building](#building)
- [Special hexes: volcano and gold](#special-hexes-volcano-and-gold)
- [Diamond mines](#diamond-mines)
- [Ranches](#ranches)
- [Amalgam of Abundance](#amalgam-of-abundance)
- [Mist](#mist)
- [Bridges](#bridges)
- [Trading](#trading)
- [Development cards](#development-cards)
- [Awards and winning](#awards-and-winning)
- [Five to fifteen players](#five-to-fifteen-players)
- [Game settings](#game-settings)
- [Timers](#timers)
- [Speed mode](#speed-mode)
- [Statistics shown to players](#statistics-shown-to-players)

## The game at a glance

Two to fifteen players take turns on a board of hexes (see [Maps](Maps.md)). Each hex produces a resource when its number
token is rolled. Players spend resources to build roads, settlements and cities, which score points, and race to be the
first to reach the **points target** (15 by default) on their own turn.

Resources are brick, lumber, ore, grain and wool, produced by hills, forest, mountains, fields and pasture. A desert
produces nothing and is where the robber starts (unless the map says otherwise). Volcano and gold hexes produce nothing
by themselves; see [Special hexes](#special-hexes-volcano-and-gold).

| Piece | Cost | Points | Limit (default) |
|---|---|---|---|
| Road | 1 brick, 1 lumber | 0 | 15 roads (bridges count against this) |
| Settlement | 1 brick, 1 lumber, 1 grain, 1 wool | 1 | 5 |
| City (replaces a settlement) | 3 ore, 2 grain | 2 | 4 |
| Bridge | 1 brick, 1 lumber, 1 ore | 0 | uses one of the 15 road pieces |
| Development card | 1 ore, 1 grain, 1 wool | see below | the deck |

Points and limits can be changed per game in the [settings](#game-settings).

## Setup

- The turn order is drawn at random when the game starts. The same order is used for the setup draft (forward, then
  backward, then forward again with three or more starting settlements/cities, and so on) and for every turn afterwards. The
  first player to place also takes the first turn.
- All starting settlements are placed before any starting cities. Each placement is a settlement (or city) and then a road
  touching it. Settlements and cities placed in setup obey the distance rule (no building on a neighbouring corner) and may
  not be on a corner of a hex that is [under mist](#mist).
- Each player's **last** starting placement overall pays out: one card for each producing hex around a settlement, or two
  cards for each producing hex around a city (if `starting_cities` is 1 or more). A volcano or a gold field next to it
  gives **free picks** instead (one card of the player's choice per such hex for a settlement, two for a city, and no
  eruption).
- With many starting settlements or cities the board can fill up before everyone has placed theirs. Setup then ends early
  and the game log says so.
- The number tokens are dealt when the game starts. Unless the map says otherwise, no two touching hexes share a number
  and no 6 or 8 touches another 6 or 8.

## A turn

1. **Roll.** The player has 10 seconds to roll (the dice are rolled for them if they don't). A development card may
   be played before rolling; nothing else can be done until the roll.
2. **Production.** Every hex with the rolled number pays one card per settlement and two per city around it, except
   the hex the robber is on. If the bank can't cover a resource and more than one player is owed it, nobody gets it;
   if only one player is owed it, they get what is left.
3. **A 7** produces nothing. Instead:
   1. Every player holding **more than 7** cards discards half of them, rounded down (the limit is a
      [setting](#game-settings), and can rise during the game: see **Variable discard limit**). Everyone discards at
      once.
   2. The player who rolled moves the robber to a different hex. With **Friendly Robber** on, the robber can't go
      onto a hex that touches a protected player (see below), unless every hex does.
   3. They steal one random card from a player with a building on that hex (they choose who if there are several).
4. **Main phase**, in any order and as often as the player can pay: build, trade with the bank, trade with players,
   play one development card, then end the turn.

A volcano or gold hex whose number is rolled adds a pick step after production, see below. A Knight played
mid-turn runs the same robber steps as a 7 does, without the discard.

**Variable discard limit** (off by default): the discard limit starts at the *Card discard limit* and goes up by 1 after
every *x* rolls of the dice (every roll of the game counts, whoever rolls it, and so does a roll made with an Alchemist),
until it reaches the *cap*. A 7 is held to the limit set by the rolls before it: with a start of 7, *x* of 10 and a cap of
9, rolls 1 to 10 use 7, rolls 11 to 20 use 8, and every roll after that 9. Both *x* and the cap are settings, and the cap
can't be lower than the start. The game screen shows the limit in force.

**Friendly Robber** (on by default) protects every other player who has no more visible points than the number every
player has once setup is over (starting settlements times points per settlement, plus starting cities times points per
city, so 2 with the defaults). Hidden Victory Point cards don't count towards visible points.

## Building

- **Road**: connects to one of your own roads or buildings. An opponent's settlement or city stops a road from
  continuing through that corner (this matters for [Longest Road](#awards-and-winning)).
- **Settlement**: on a free corner with no building on any neighbouring corner, connected to one of your roads.
- **City**: replaces one of your settlements, and the settlement's piece goes back to your stock to be built again.
  Cities pay double.
- Every piece has a limit (see the table above). Bridge sites are not road sites: roads are never built over water.

## Special hexes: volcano and gold

Neither produces a resource by itself. Instead, when its number is rolled (not on a 7), each player with a building
on it **picks free resources from the bank**. Both are only used on maps that contain them. None of the
built-in maps does, so they appear on custom maps (the [map editor](Maps.md#the-map-editor) has a piece for each).

**Free picks**

- A settlement on the hex is worth one pick, a city two, added up over the player's buildings on that hex.
- Picks are made one at a time, from the player whose turn it is, then in turn order. Each pick is any resource the
  bank still has. If the bank runs out, the picks still owed are dropped and the log says so.
- Each pick has **15 seconds** and does not count against the turn clock. If the time runs out, everything that
  player still owes at that hex is picked at random.
- The **robber** on the hex blocks the picks, as it blocks production anywhere else.
- If several such hexes carry the number rolled, they come up one after another in the order of the map file.
- Picked cards count as dice income for the statistics.

**Volcano**

- Any volcano (or gold field) without a written number receives the **best available number** from the map's token pool in setup—starting and alternating with 6 and 8, then 5 and 9, 4 and 10, 3 and 11, and 2 and 12 (respecting the spreading rule when on, so a volcano or gold hex touching a 6 or 8 falls back to the next best non-clashing number).
- After the picks, the volcano **erupts**: a die is rolled, and the lava runs down the volcano's corner with that number
  (the corners are numbered 1 to 6, clockwise from the upper right). What is on that corner is hit:
  - nothing: nothing happens;
  - a **settlement** is destroyed and its piece goes back to its owner's stock;
  - a **city** is reduced to a settlement. The city piece goes back to the owner's stock, and a settlement piece takes
    its place.
- A volcano with **no building** on it doesn't erupt at all. This is checked as each volcano comes up, so lava from one
  volcano can stop the next from erupting if it destroyed the last building there.
- The robber on a volcano stops the picks but **not the lava**: it still erupts.
- Lava that destroys a settlement may break a road that was blocked by it, so Longest Road is worked out again.
- The last lava flow is shown on the board until the next roll.
- Volcanoes next to a last starting settlement give their free pick during setup and **never erupt then**.

**Loans (repairing a city).** If lava demotes a city and its owner has no settlement piece left to put in its place,
the settlement is built anyway, but it is **on loan**. While you have a settlement on loan, the only city you may build
is the upgrade of that settlement (at the normal price): repair it before building a city anywhere else. If lava later
destroys the settlement that is on loan, there is no piece to return and the loan is simply gone; if it destroys another
of your settlements while you have a loan, the piece that comes home clears the loan instead of going to your stock.

**Gold** works like a volcano without the lava: the same picks, the same 15 seconds, the same robber rule. Like a volcano, an unnumbered gold field receives the best available number from the pool in setup (6/8, then 5/9, and so on), and a building on gold is never at risk.

## Diamond mines

A **diamond mine** is a numbered hex that pays **diamonds** instead of resource cards. Like volcano and gold, none of the
built-in maps has one: they come with custom maps (the [map editor](Maps.md#the-map-editor) has a piece for it).

- When its number is rolled (not on a 7), each player with buildings on the mine is paid **1 diamond for each settlement
  and 2 for each city**, added up over their buildings on that hex. There is no pick and no lava, and nothing is taken from
  the bank: the supply of diamonds is **unlimited**.
- The **robber** on the mine blocks its diamonds, as it blocks production anywhere else.
- A player who chooses a diamond mine for their **last starting settlement** (or city, with `starting_cities`) is paid
  diamonds for it the same way, in setup: 1 per settlement and 2 per city next to a mine. Settlements placed earlier in
  setup do not pay.
- A mine under [mist](#mist) that a road turns over pays its builder **1 diamond**.
- **Exchange:** one diamond buys one development card, in place of the card's price. It works like buying a development
  card: in your main phase (at any time in Speed mode), taken from the same deck, not playable until your next turn (after
  the next roll in Speed mode), and refused when the deck is empty. It also counts as a card bought for the statistics and
  gives the same turn-clock bonus as buying one.
- Diamonds are **not cards**. They don't count toward the hand limit, so they are never discarded, and the robber and a
  Knight can't steal them, so a player holding only diamonds is not someone the robber can rob. A Monopoly does not take
  them. They can't be traded or exchanged with the bank.
- Diamond counts are **public**: everyone sees each player's diamonds. A mine's diamonds are not counted as dice income
  or in Luck and Blocked.
- A mine takes its number token like any resource hex (no special priority).

## Ranches

A **ranch** is a numbered hex where **sheep** (wool) are swapped for cards of your choice. None of the built-in maps has
one: they come with custom maps (the [map editor](Maps.md#the-map-editor) has a piece for it).

- When its number is rolled (not on a 7), each player with buildings on the ranch **must** return sheep to the bank: **1
  for each settlement and 2 for each city**, added up over their buildings on that hex. For each sheep returned they
  take **1 card of their choice** from the bank, which may be a sheep.
- You swap only as many sheep as you hold (a city with one sheep swaps once). With no sheep, nothing happens.
- The roll's production is paid out first, so a sheep collected on the same roll can be swapped.
- Everybody's sheep go back **first**, and the picks follow one player at a time, in turn order starting with whoever's
  turn it is. A sheep taken in a pick is not asked for again by the same ranch.
- Each pick has **15 seconds** (the clock reads *Ranch*) and does not count against the turn clock. If the time runs out,
  everything that player is still owed there is picked at random.
- The **robber** on the ranch stops the swap: nothing is returned and nothing is taken. As elsewhere, a walled city is
  safe from the robber and still swaps.
- If several pick hexes carry the number rolled (volcano, gold or ranch), they come up one after another in the order of
  the map file.
- Only dice rolls set a ranch off. A last starting settlement or city beside it gets nothing, and so does a road that
  turns it over from [mist](#mist).
- A swap is not dice income, and doesn't count in Luck or Blocked.
- A ranch takes its number token like any resource hex (no special priority).

## Amalgam of Abundance

A numbered hex made of six sections, one at each corner. Clockwise from the top: **desert, brick, lumber, wool, ore,
grain**. The order is always the same. None of the built-in maps has one.

- When its number is rolled, each settlement next to it takes 1 card of the resource at **its own corner**, and each city 2.
  A building on the desert corner gets nothing.
- The **robber** on it blocks all of its corners. As elsewhere, a walled city is safe.
- A **last starting settlement** (or city, with `starting_cities`) on it is paid for its corner.
- With **mist**, a road or bridge that turns it over pays the builder 1 card for each of its corners the road ends on: 2
  cards for a road along one of its sides. A desert corner pays nothing.
- It takes its number token like any resource hex. If the bank has run out of a resource, the usual shortage rule applies
  to rolls, and a mist or setup card of it is not given.

## Mist

A map can put **mist** on any of its hexes (the [map editor](Maps.md#the-map-editor) has a button for it). A hex under mist
starts the game **face down**: nobody is told what it is or what number token it carries, and it is drawn as fog.

- **No starting settlement** may be on a corner of a hex under mist. (So every building starts beside hexes that have been
  turned over, and a hex under mist can never produce anything before it is turned over.)
- **A road or bridge turns hexes over.** When a road or bridge is built, every hex under mist that has a corner at either
  end of it is turned over, for everyone to see, and its builder is paid for each:
  - a resource hex pays **1 card of its resource** (nothing if the bank has none of it);
  - a **desert** pays nothing;
  - a **gold field** or a **volcano** pays **1 free card of the builder's choice** instead (a volcano does not erupt).
    The pick uses the same 15 seconds as a volcano's, and when the time runs out it is made at random. Several such
    hexes turned over by one road are picked for one after the other. Then the game goes back to what it was doing
    (for example, to the next free road of a Road Building card).
- This works the same in **setup**: the starting roads turn hexes over like any other road. During setup a pick for a
  gold field or volcano is made before the next player places.
- The cards for turning a hex over are **not dice income** in the statistics.
- The **robber** may not be moved to a hex that is still under mist. The hex the robber starts on is never under mist
  (it is turned over at the start, even if the map marked it).
- Bots do not know what is under the mist either: they value a hex that is face down as an average hex.
- In **Speed mode** the table's clocks wait while somebody picks for a gold field or volcano they turned over, as for any
  volcano pick.

## Bridges

Bridges are **off by default**; the host turns them on in the lobby's game rules.

- A **bridge site** is a stretch of open water exactly one hex side long, between two land corners (a narrow channel,
  or an inlet). Sites are worked out from the map automatically, so no map file mentions them. The standard
  island has none.
- A bridge costs 1 brick, 1 lumber and 1 ore, can be built in your main phase, must connect to your roads or
  buildings like a road does, uses one of your road pieces and counts as **one road** for Longest Road.
- Bridges can't be built in setup, and Road Building places roads only. The distance rule for settlements ignores
  bridges (it only looks at land).

## Trading

**With the bank.** You give 4 of one resource for 1 of another by default. A 3:1 harbour (any resource) improves that
to 3:1, and a 2:1 harbour improves it to 2:1 for its own resource. The base ratio is a [setting](#game-settings) (1 to
8). A harbour belongs to anyone with a settlement or city on one of its two corners.

**With players.** On your own turn, after rolling, you can have up to **4 offers open at once**. Each offer is shown
to everybody else, with its own give and want.

- An offer needs cards on both sides, may not give and ask for the same resource, and may not repeat an offer that is
  already open.
- Every other player accepts or declines each offer separately. A declined offer disappears from that player's screen
  (the proposer still sees it marked declined).
- The proposer **confirms** an offer with one of the players who accepted it. Completing one offer leaves the others
  open, except that any the proposer can no longer pay for are withdrawn, and a player who accepted but can no
  longer pay is asked again.
- Open offers end with your turn. Playing a development card also withdraws all of them.

**Two fairness rules** (added on 2026-11-18):

1. **A harbour owner can't make bank-rate deals with players.** If an offer is nothing but a trade the harbour would
   give you with the bank (3 for 1 with a 3:1 harbour, 2 for 1 with a matching 2:1 harbour, or several of those at
   once), the harbour's owner can't propose it or accept it: "trade with the bank instead". Whether an offer is a
   bank-rate deal is decided on the harbours of the player *giving* the cards, as follows:
   - 6 lumber for 2 brick, or 3 lumber for 1 brick, are bank deals for someone with a 3:1 harbour;
   - 3 lumber and 1 ore for 1 brick, 3 lumber for 2 brick, or a 4:1 deal are **not**, because they don't match a ratio
     the harbour gives, so they are allowed.
   Such a player is shown the offer marked *blocked*; they can still decline it. An offer that becomes a bank deal
   because its proposer builds on a harbour is withdrawn.
2. **The Monopoly lock.** If you gave away **2 or more** of a resource to other players in completed trades this turn,
   you can't play Monopoly on that resource until your next turn. Bank trades don't count.

## Development cards

The deck has 25 cards by default, in the standard proportions: 14 Knights, 5 Victory Points, and 2 each of Road
Building, Year of Plenty and Monopoly. A different deck size (a [setting](#game-settings)) keeps the same proportions.

- You may play **one development card per turn**, never one you bought this turn, and Victory Point cards are not played
  (they count automatically).
- Any card may be played before the roll or in the main phase (except the Alchemist, which is only played before the roll),
  but playing one withdraws all your open trade offers.
- **Knight**: move the robber and steal, like a 7. Knights count towards Largest Army.
- **Road Building**: place two roads for free (fewer if you have fewer pieces left). You can't play it with nowhere to
  build. Roads you don't place when the turn clock runs out are placed at random.
- **Year of Plenty**: take any two resources from the bank (the bank must have them).
- **Monopoly**: name a resource and take every card of it from every other player (unless
  [locked](#trading)).
- **Victory Point**: worth 1 point (a [setting](#game-settings)), hidden from everyone else until the game is over.
- **Alchemist** (only with the *Alchemist card* [setting](#game-settings), off by default): play it at the start of your
  turn, before you roll, **instead of rolling**. You choose what each of the two dice shows (1 to 6 each) and the roll
  carries out exactly as if the dice had fallen that way: production, or the 7 sequence if you name a 7. It counts as a
  roll (for the variable discard limit and the dice statistics) and as your one development card for the turn. It can't
  be played in Speed mode, which has no turns, so the deck has none there.

With the Alchemist on, the deck swaps two Knights for two Alchemists: in a 25-card deck 12 Knights, 5 Victory Points, 2 each
of Road Building, Year of Plenty, Monopoly and Alchemist. Other deck sizes keep these proportions.

## Awards and winning

- **Longest Road** (2 points): a continuous road (or road with bridges) of at least **5** pieces, the longest on the
  board. The holder keeps the award on a tie. If the holder loses the lead and several players are tied for longest,
  the award is held by nobody until someone has the sole longest road. An opponent's settlement or city on a corner
  breaks a road at that corner.
- **Largest Army** (2 points): at least **3** played Knights, and more than the current holder.
- **Harbourmaster** (2 points, only with the [setting](#game-settings) on): every settlement on a harbour earns its owner
  **1 harbour point** and every city on a harbour **2**. Either corner of any harbour, of any kind, counts, and a building
  counts once even if two harbours share its corner. The first player to reach **3** harbour points takes the
  Harbourmaster card, and anyone with **more** harbour points than the holder takes the card, and its 2 points, from them
  (a tie leaves it where it is). It works like Longest Road otherwise: if the holder loses harbour points (lava
  destroying a settlement or demoting a city on a harbour) and falls below 3, or two players pass them at once, the card
  is held by nobody until one player is clearly ahead. Starting settlements and cities count too. The card and the harbour
  points are public, and the harbour points are shown beside Longest Road and Largest Army.
- **Winning**: the first player to have at least the points target (15 by default), counting hidden Victory Point
  cards, **on their own turn**, wins. Two players use the same rules unchanged.

Point values (except the Harbourmaster card's fixed 2 points and 3 harbour points), the minimum lengths and the points target are all [settings](#game-settings).

## Five to fifteen players

The same rules apply on a map that allows them (Earth, USA and Europe, and any custom map that says so). So that the shared
bank and the development deck don't run dry, the host's choices are scaled to the table, **but only where they were
left at the standard size**:

| Players | Bank (each resource) | Development deck |
|---|---|---|
| 2 to 4 | 19 | 25 |
| 5 or 6 | 24 | 34 |
| 7 or 8 | 30 | 44 |
| 9 or 10 | 36 | 54 |
| 11 or 12 | 42 | 60 |
| 13 or 14 | 48 | 66 |
| 15 | 54 | 72 |

A bank or deck the host changed is left as chosen.

The points to win follow the table size in the same way: at **4 or more players** a game is played to **10 points**, at 1 to 3
players to **15**, again **only if the host left Points to win at its standard value of 15**. A number the host chose
(8, 12, or 15 written in on purpose) is never changed, but because 15 is also the standard, choosing 15 at a table of 4 or
more cannot be told apart from leaving it alone and is played to 10. The game log and the rules panel show the number the game
is actually played to.

### Special Build Phase

At **5 or more players** (and not in [Speed mode](#speed-mode)) the **Special Build Phase** is played, unless the host
switches it off in the lobby (it is on by default; the switch is hidden in Speed mode, which has no turns). When a
player ends their turn, every *other* player gets a short timed mini-turn, in turn order, starting with the player on the
ended turn's left, and then the next regular turn begins.

- In a mini-turn a player may **build** (road, bridge, settlement, city, city wall) or **buy a development card** (with
  cards, or with a diamond), paying from the cards they hold. Nothing is rolled or produced.
- **No trading** (with players or the bank) and **no development card is played**, a card bought in a mini-turn can be played
  from the buyer's next regular turn.
- The mini-turn ends with **Done building** (the End turn button) or when its clock runs out, whichever comes first. The
  clock is 15 s on Very Fast, 20 s on Fast, 30 s on Normal and 45 s on Slow. It is separate from the turn clock, and
  building earns no extra time. A free pick that a road earns by turning a gold field or volcano over pauses it.
- A player who reaches the points to win in a mini-turn **does not win yet**: points are only counted on a player's own
  regular turn, so they win as that turn begins, if they still have enough.

The number of starting settlements the table can have is limited
by what fits: players times starting settlements may not be more than 75 (fifteen players with the most starting settlements, 5, each).

## Game settings

The host can change every rule in these tables in the lobby. The server checks each value (`Settings::validate` in
`src/game/settings.rs`) and refuses anything outside its range. A map may also suggest a set of settings
(`recommended_settings`); the lobby shows what it would change and the host decides whether to apply it. The log
opens a game with a line for everything that is not the standard value.

**Numbers.** This table is generated from `NUM_SETTINGS` in `src/game/settings.rs`, the one place each number's default,
range, label and group are written down. The server checks the range from it, the lobby is drawn from it (the server
sends it as `setting_specs`) and a test keeps this section in step with it.

<!-- settings-table:start (generated from NUM_SETTINGS: UPDATE_GOLDEN=1 cargo test settings) -->

| Setting (`Settings` field) | Default | Allowed | What it does |
|---|---|---|---|
| Points to win (`points_to_win`) | 15 | 3 to 99 | Points needed to win, checked on your own turn. |
| Settlement points (`settlement_points`) | 1 | 0 to 10 | Points for each settlement. |
| City points (`city_points`) | 2 | 0 to 10 | Points for each city. |
| Longest Road points (`longest_road_points`) | 2 | 0 to 10 | Points for the award. |
| Largest Army points (`largest_army_points`) | 2 | 0 to 10 | Points for the award. |
| Victory Point card points (`vp_card_points`) | 1 | 0 to 10 | Points for each Victory Point card. |
| Longest Road minimum (`longest_road_min`) | 5 | 2 to 20 | Shortest road that can hold the award. |
| Largest Army minimum (`largest_army_min`) | 3 | 1 to 20 | Fewest Knights that can hold the award. |
| Max roads (`max_roads`) | 15 | 10 to 99 | Road pieces per player inculding bridges. |
| Max settlements (`max_settlements`) | 5 | 1 to 25 | Settlement pieces per player. |
| Max cities (`max_cities`) | 4 | 0 to 25 | City pieces per player. |
| Development cards (`dev_cards`) | 25 | 0 to 99 | Size of the deck, in the standard proportions. |
| Max of each resource (`resource_max`) | 19 | 1 to 99 | Cards of each resource in the bank. |
| Starting settlements (`starting_settlements`) | 2 | 1 to 5 | Settlements (each with a road) every player places in setup. |
| Starting cities (`starting_cities`) | 0 | 0 to 5 | Cities (each with a road) every player places in setup after starting settlements. |
| Rolls per roll timer increase (`speed_step_rolls`) | 10 | 1 to 99 | With the variable roll timer: rolls of the dice between two rises of 1 second. |
| Roll timer cap (`speed_roll_cap_secs`) | 20 | 10 to 99 | With the variable roll timer: the longest the time between rolls can reach, in seconds. |
| Card discard limit (`discard_limit`) | 7 | 1 to 50 | After a 7, players holding more than this discard half. |
| Rolls per discard limit increase (`discard_step_rolls`) | 10 | 1 to 99 | With the variable limit: rolls of the dice between two rises of 1. |
| Discard limit cap (`discard_limit_cap`) | 10 | 1 to 50 | With the variable limit: the highest it can reach. Not below the discard limit. |
| Bank trade ratio (`bank_ratio`) | 4 | 1 to 8 | Cards given to the bank for one card; harbours can only improve on it. |

<!-- settings-table:end -->

**Switches.** These are written by hand; every switch is off by default except Friendly Robber and the Special Build Phase, which are on.

| Setting (`Settings` field) | Default | Allowed | What it does |
|---|---|---|---|
| Variable discard limit (`variable_discard`) | off | on/off | The discard limit rises as the game goes on (see [A turn](#a-turn)). |
| Speed (`speed`) | off | on/off | Plays in [Speed mode](#speed-mode): no turns, and the server rolls the dice. |
| Variable roll timer (`variable_speed`) | off | on/off | Speed mode only: the time between rolls grows as the game goes on (see [Speed mode](#speed-mode)). |
| Alchemist card (`alchemist`) | off | on/off | Adds the [Alchemist](#development-cards) to the deck (not in Speed mode). |
| Friendly Robber (`friendly_robber`) | on | on/off | The robber can't go onto hexes next to players with few points (see [A turn](#a-turn)). |
| Special Build Phase (`special_build`) | on | on/off | After each turn the other players get a timed mini-turn to build (see [Special Build Phase](#special-build-phase)). Played only with 5 or more players and never in Speed mode, whatever this says; the lobby hides it in Speed mode. |
| Bridges (`bridges`) | off | on/off | Players may build [bridges](#bridges). |
| Harbourmaster (`harbourmaster`) | off | on/off | Adds the Harbourmaster award (see [Awards and winning](#awards-and-winning)): 3 harbour points take a card worth 2 points. |

Combinations that can't be played are refused too: starting settlements may not exceed max settlements,
starting cities may not exceed max cities, starting settlements plus starting cities may not exceed max roads,
the discard limit cap may not be lower than the discard limit (with the variable discard limit on),
and players times (starting settlements plus starting cities) may not be more than 75. These rules are checked by the server only; the lobby
shows its message.

**Settings files.** The host can also set the rules from a JSON file, with **Upload settings…** above the rules or by
dropping the file on them. It is one object using the field names in the tables above, the same shape as a map's
`recommended_settings` (there is one in `examples/settings/quick-game.json`):

    { "points_to_win": 10, "starting_cities": 1, "bridges": true }

A rule the file leaves out is set to its standard value (so a file without `speed` switches Speed off). A file
with an unknown name, a wrong type or a number out of range is refused whole, and so is a combination that can't be
played.

**Randomize** draws every rule over its whole allowed range, Speed included, and leaves the turn timer and map alone. The
result is always a combination the seated players can start, needs more points than they have after setup, and no more
than one player could get on paper (the board may still be too small for that).

**Playing the same game again.** The game-over screen has **Download map** and **Download settings**. The map file is the
board exactly as it was played (upload it with **Upload map…**), and the settings file holds the rules it was played with
(load it with **Upload settings…**). The turn timer is in neither.

## Timers

The server owns every clock, so a closed tab or a dropped connection is auto-played like any other timeout. The clock
beside the status pill counts down whichever timer is running, and turns red under 10 seconds.

| What | Time | If it runs out |
|---|---|---|
| Setup: place a settlement (all modes) | 120 s | placed on a random legal corner |
| Setup: place the road (all modes) | 30 s | placed on a random legal side next to it |
| Roll the dice | 10 s | the dice are rolled for you |
| Speed mode: time between rolls | 10 s (longer with the variable roll timer) | the server rolls the dice (this is not a timeout, it is how the mode works) |
| Discard after a 7 (everyone at once) | 20 s | each player who hasn't discarded loses random cards |
| Move the robber | 20 s | placed on a random 6 or 8 hex (never the one it is on), or any allowed hex if Friendly Robber rules those out |
| Choose who to rob | 15 s | a random candidate |
| Pick resources at a volcano, gold field or ranch | 15 s | everything that player still owes is picked at random from what the bank has |
| Special Build Phase: each player's mini-turn | 15 / 20 / 30 / 45 s by mode | the mini-turn ends (nothing is logged) |
| Your turn (the **turn clock**) | 30 / 60 / 120 / 240 s by mode | the turn ends (unplaced Road Building roads are placed at random) |

The host chooses the mode: **Very Fast** 30 s, **Fast** 60 s, **Normal** 120 s (the default) or **Slow** 240 s.

The roll window, the whole 7 sequence (discard, robber, steal) and the volcano and gold picks are **not** charged to
the turn clock; it starts when they finish. A Knight played mid-turn pauses the turn clock for its robber move, and a
Knight played before rolling keeps the unused part of the 10 s roll window.

**Time bonuses** are added to the turn clock and can never push it above the mode's starting time (for example +10 s
with 22 s left on Very Fast gives 30 s, not 32 s): **+10 s** for each road, bridge, settlement and city built, each
development card bought, each bank trade, and each player trade that is completed (the proposer confirming with
someone who accepted). Roads from a Road Building card count as roads. Sending, accepting or declining an offer earns
nothing by itself.

## Speed mode

**Settoria Speed** is a rule the host switches on in the lobby (**Speed** under *Speed mode* in the game rules, the
`speed` field of the [settings](#game-settings)). The rules above all apply, except for these:

- **No turns.** Setup is still turn based (same order, same clocks). When it ends, the table is open: every player can
  build, trade with the bank, trade with each other and play development cards at any moment. The turn timer, the
  roll window and the time bonuses do not exist, and `roll` and `end_turn` are refused.
- **The server rolls.** The dice are rolled automatically every **10 seconds**. A countdown shows the time to the next
  roll all the time and starts again after every roll.
- **Variable roll timer** (optional). With `variable_speed` on, the time between rolls starts at 10 seconds and grows by
  1 second after every `speed_step_rolls` rolls of the dice (every roll counts), until it reaches `speed_roll_cap_secs`.
  With the defaults (10 rolls, 20 seconds) it is 10 s for the first 10 rolls, 11 s for the next 10, and so on up to 20 s
  from roll 100. A cap of 10 means it never grows. Each countdown lasts the time that applies when it starts.
- **Simultaneous requests.** The server handles one request at a time. If two players who can both afford a
  settlement build on the same spot "at once", the first request it processes succeeds and the second is refused like
  any other illegal move (and costs nothing).
- **The robber moves down the line.** Each 7 is placed by the next player in turn order: the first 7 by the first
  player, the second by the second, and so on, wrapping round. A Knight is placed by whoever plays it and does not
  move the rotation. Everyone else can see who is next.
- **A 7 stops the table.** While anyone is discarding, and while the robber is placed and a victim chosen, nobody
  else can build or trade, open offers are withdrawn and the roll countdown is frozen. It is not running during any
  of this: it starts again at a full countdown (10 seconds, or the current time with a variable roll timer) when the last step is done. (A Knight freezes it too, and the
  countdown carries on with the time that was left.) The 7's own clocks are as in [Timers](#timers).
- **Volcano and gold picks** after a roll stop the table in the same way (15 seconds each, starting with the player
  next in the robber rotation), and the countdown restarts afterwards.
- **A round is the time between two rolls.** A player may play one development card per round, a card bought is
  playable from the next roll, and giving away 2 or more of a resource in trades locks Monopoly on it only until the
  next roll.
- **Road Building** does not stop the table: it gives the player two free roads (fewer with fewer pieces left) to
  place whenever they like.
- **Offers.** Every player may have up to 4 offers open at once. A player can only withdraw their own, and playing a
  development card withdraws only the player's own offers. Offers stay open across rolls (but not across a 7).
- **Winning.** Anyone with the points target wins the moment they have it, not only on their own turn (the player
  whose action it was first, if several have it).

## Statistics shown to players

- **Dice income** is every card a player received from a dice roll: production, plus free picks at volcanoes and gold.
  It is public all game, because it feeds the live win-chance bar on the player panels.
- **Postgame%** (the end-game screen) is how likely each player was to win, judged only by dice income. Each player's
  income is taken relative to the leader's (`x`, zero for the leader and negative for everyone else), turned into a
  probability with the logistic model `1 / (1 + e^-(0.0889 + 0.1795 x))`, and normalised so the column adds up to
  100%. The code is in `web/src/postgame.ts`; the live bar uses the same formula with the income so far.
- The end-game **Stats** tab also shows development cards bought, completed player trades, and where every player's points
  came from (hidden Victory Point cards are revealed there).
- **Robber+** is the cards a player took from others with the robber (a 7 or a Knight); **Robber-** is the cards taken
  from them. **Dice-** is the cards a player discarded after a 7 for holding more than the discard limit.
- **Blocked** is the cards the robber kept a player's hexes from paying on a roll: a settlement on the hex would have
  paid 1, a city 2, and a volcano or gold field under the robber counts the picks it would have given. (A bank that
  ran short is not counted.)
- **Luck** is dice income minus the income the roll probabilities expected, in cards. On every roll a producing hex
  with number `n` is expected to pay `ways(n) / 36` of a card per settlement (twice that per city), where `ways(n)` is
  how many of the 36 throws of two dice add up to `n`. Every roll counts, so a 7 costs everyone with buildings some luck.
  Hexes under the robber are left out of what was expected (their loss is shown as Blocked, not twice), and a roll named
  with the Alchemist counts for nothing, since its player chose it. Over a whole game luck averages out to about zero.
