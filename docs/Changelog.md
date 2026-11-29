### Changelog

All notable changes to this project will be documented in this file.

### [v2026.11.29]
added mist
- a map can put mist on any hex: it starts face down, with its terrain and number hidden
- no starting settlement may touch a hex under mist, and the robber can't go there
- a road or bridge that touches a hex under mist turns it over and pays its builder 1 card of its resource (a free card of their choice for gold and volcanoes)
- the map editor has a Mist button, and maps are checked for room with the mist taken into account

### [v2026.11.27]
UI updates
- added the Alchemist development card
- added a variable discard limit setting
- added postgame stats Robber+, Robber-, Dice-, Blocked and Luck

### [v2026.11.26]
refactored game.rs

### [v2026.11.25]
HTTP optimizations

### [v2026.11.24]
added new map Maritime Southeast Asia.

### [v2026.11.23]
Added support for up to 12 players.

### [v2026.11.22]
- boards are sent in a compact form

### [v2026.11.21]
increased max map hex size
- refactored validate.rs god class

### [v2026.11.20]
added new hex 'gold'
- added new maps Texas and Europe.

### [v2026.11.19]
added bots 

### [v2026.11.18] 
new fairness rules
- add new stat postgame% to the end game screen
- Updated Port desgin
- Harbour owners can no longer make bank-rate deals with players
- Banned trade and mono

### [v2026.11.17]
websocket optimizations 

### [v2026.11.16]
After a trade, the Give resource now stays selected, so repeat trades only need a new Get pick.

### [v2026.11.15]
mobile ui redesign

### [v2026.11.13]
added new hex ‘volcano’

### [v2026.11.12]
added bridges

### [v2026.11.11]
Broadcast now computes longest-road lengths once per broadcast. Resource and DevCard are now enums.

### [v2026.11.10]
Added support for up to 8 players.

### [v2026.11.09]
Added a map editor for building custom maps 

### [v2026.11.08]
Updated end of game screen and added changelog page. 

### [v2026.11.06]
Updated road and settlement design. 

### [v2026.11.05] 
Maps are now loadable JSON files. Also added new map “America”
