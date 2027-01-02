import{j as e,l,r as h}from"./index-tPetluXc.js";const c=`### Changelog

All notable changes to this project will be documented in this file.

### [Unreleased]
- new hex **Amalgam of Abundance**: six sections (desert, brick, lumber, wool, ore, grain), one to a corner. When its number is rolled, each settlement or city next to it collects the resource at its own corner (a city twice). The robber blocks the whole hex, and a road that turns it over from mist pays for each of its corners the road touches. It comes with custom maps made in the map editor
- in the lobby, **Speed** is now an on/off switch in the game rules, under Speed mode, in place of the Classic / Speed game mode picker. Like any other rule, **Reset to standard** switches it off, **Randomize** can switch it on or off, and a settings file or a map's suggested rules can change it
- smoother play on slower computers and phones: cards, player rows, buttons and the low-time countdown now take much less work to draw
- **replays**: when a game ends, anyone who played in it can **Download replay** from the results screen, and watch it on the new **Replay** page (linked from the home page): play, pause, step through move by move or drag to any moment, with every player's cards, points and longest road. The file is small and opens in your browser; nothing is uploaded
- new hex **Ranch**: when its number is rolled, each settlement next to it must return 1 sheep to the bank and takes 1 card of the owner's choice, a city twice. With no sheep nothing happens, and the robber stops it. Ranches come with custom maps made in the map editor
- new game rule **Special Build Phase** (on by default, in the lobby under Special Build Phase; played with 5 or more players and not offered in Speed mode): after each turn every other player, in turn order, gets a timed mini-turn (15 s Very Fast, 20 s Fast, 30 s Normal, 45 s Slow) to build or buy a development card with the cards in hand. No trading and no development cards played in a mini-turn. A player who reaches the points to win in a mini-turn wins when their next regular turn begins. Bots play it too

### [v2026.12.18]
- new default rules: **Friendly Robber** is now on unless the host switches it off, and the **points to win** are 15 for games of 1 to 3 players and 10 for 4 or more (when the host leaves the setting at its default). A value the host picks is never changed. The game log now announces "Friendly Robber off" instead of "Friendly Robber on"

### [v2026.12.16]
- the game-over screen has **Download map** and **Download settings** buttons: the board exactly as it was played and the rules it was played with, ready for **Upload map…** and **Upload settings…** in a later lobby
- in the lobby the host can set the game rules from a JSON file (**Upload settings…**, or drop the file on the rules) or draw them at random (**Randomize**)

### [v2026.12.14]
- new hex **Diamond Mine**: it pays diamonds instead of cards when its number is rolled, 1 for each settlement next to it and 2 for each city. One diamond can be exchanged for a development card (the **Exchange a diamond** button). Diamonds are not cards: they don't count toward the hand limit and the robber can't steal them. A last starting settlement or city on a diamond mine pays diamonds too. Diamond mines come with custom maps made in the map editor

### [v2026.12.12]
- new game rule **Harbourmaster** (off by default, in the lobby under Awards): each settlement on a harbour is 1 harbour point and each city on a harbour 2. The first player to reach 3 takes the Harbourmaster card, worth 2 points, and anyone with more harbour points than its holder steals it. Harbour points are shown beside each player's Longest Road and Largest Army, and bots play for the card

### [v2026.12.11]
- map editor: tools for building big maps. A **Paint** brush fills the sea with hexes as you drag (sizes 1 to 6, one undo per stroke, and it can repaint hexes already there), and **Erase** takes them away the same way
- map editor: select many hexes with a click, Shift-click, a box (**Box select**, or Shift-drag on the water), Ctrl+A or **Select all…** by terrain or mist; then move them all by dragging one, set their terrain, put them under mist, delete, copy, cut, flip, turn and stamp the copy down again as often as you like
- map editor: panning and zooming a map of hundreds of hexes is about three times lighter, and the tools, selection bar and keys are laid out for phones too

### [v2026.12.10]
- new Resources tab on the game-over screen: a bar chart of how many cards of each resource the dice produced for the whole table, and a pie chart of each player's own mix of resources

### [v2026.12.08]
- up to 15 players per game (it was 12): three more colors (teal, pink and brown), the bank and development deck grow for 13 to 15 players, and Earth, USA, Europe and Maritime Southeast Asia now seat up to 15
- new bot named TARS
- the Building costs button is gone from the game page: the costs, and the reminders under them, are now in the Game info dialog

### [v2026.12.05]
- Longest Road is now worked out much faster in games with 40 or more road pieces per player (the Max roads setting), however tangled the roads are. Games with fewer road pieces work as before
- new lobbies page at \`/play\`: enter a room code at the top, see the open lobbies that haven't started (with host, map and how full they are) and join one with a click, and create a room of your own under the list

### [v2026.12.04]
- new home page with buttons for Play, the map editor, the changelog, more maps and the source. The game's create-or-join page is now at \`/play\`

### [v2026.12.02]
- several games at once: create a room to get a four-letter code and a link to share, and friends join with it. Each room is its own table with its own host, and closes when the last person leaves

### [v2026.12.01]
- map editor: added forest, pasture, fields, mountains and hills hexes, so a resource can be placed exactly where you want it
- the log shows a big haul as a count (like 7x ore) instead of a long row of cards

### [v2026.11.30]
added dark mode

### [v2026.11.29]
added mist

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
`;function m(r){const o=[];let n=null;for(const t of r.split(/\r?\n/)){const a=t.trim(),s=/^#{1,6}\s*\[v?([^\]]+)\]/.exec(a);if(s)n={date:s[1].trim(),text:"",bullets:[]},o.push(n);else if(/^#{1,6}\s/.test(a))n=null;else if(n&&a){const d=/^[-*]\s+(.*)$/.exec(a);d?n.bullets.push(d[1]):n.text=n.text?`${n.text} ${a}`:a}}return o.sort((t,a)=>a.date.localeCompare(t.date,void 0,{numeric:!0}))}const i=m(c);function p(){return e.jsx("div",{className:"cl-divider","aria-hidden":"true",children:e.jsx("svg",{viewBox:"0 0 1000 24",preserveAspectRatio:"none",children:e.jsx("path",{d:"M0 15 C120 9 230 17 350 12 S570 10 700 8 S900 3 1000 6 L1000 15 C900 19 770 17 650 19 S380 21 240 22 S60 22 0 19 Z"})})})}function g({onBack:r,backLabel:o="Back to lobby"}){return e.jsxs("div",{className:"changelog",children:[e.jsx("div",{className:"changelog-bg","aria-hidden":"true"}),e.jsxs("a",{className:"changelog-back",href:"/",onClick:l(r),children:[e.jsx("span",{"aria-hidden":"true",children:"←"})," ",o]}),e.jsx("main",{className:"changelog-scroll",tabIndex:0,"aria-label":"Changelog",children:e.jsxs("div",{className:"changelog-inner",children:[e.jsx("h1",{children:"Changelog"}),i.length===0&&e.jsx("p",{className:"changelog-entry",children:"No changes recorded yet."}),i.map((n,t)=>e.jsxs(h.Fragment,{children:[t>0&&e.jsx(p,{}),e.jsxs("article",{className:"changelog-entry",children:[e.jsxs("p",{children:[n.date,n.text?`: ${n.text}`:":"]}),n.bullets.length>0&&e.jsx("ul",{children:n.bullets.map((a,s)=>e.jsx("li",{children:a},s))})]})]},n.date))]})})]})}export{g as default,m as parseChangelog};
