// Renders real components to HTML in Node (no browser) and checks what the person would read.
//
//   npm test
//
// The components are bundled with Vite's server-side build, so this uses nothing that isn't already a
// dependency of the app. It checks the text and the enabled/disabled state of what is rendered; clicking is
// covered by the server's tests of the messages those clicks send (src/main.rs).
import { build } from 'vite';
import react from '@vitejs/plugin-react';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import test from 'node:test';
import assert from 'node:assert/strict';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');

// Bundle the entry. Dependencies such as react stay external and are read from node_modules.
const result = await build({
  root,
  configFile: false,
  logLevel: 'silent',
  plugins: [react()],
  build: { ssr: 'scripts/test-entry.tsx', write: false, rollupOptions: { output: { format: 'es' } } },
});
const code = (Array.isArray(result) ? result[0] : result).output[0].code;
// It has to live inside the project for `import 'react'` to be found.
const dir = resolve(root, 'node_modules/.cache/ui-test');
mkdirSync(dir, { recursive: true });
const file = resolve(dir, 'bundle.mjs');
writeFileSync(file, code);

const { createElement } = await import('react');
const { renderToStaticMarkup } = await import('react-dom/server');
const ui = await import(pathToFileURL(file).href);
const { Lobby, GameScreen, InfoDialog, Board, Log, settingsDifferences, standardSettings, SETTING_SPECS, STANDARD, fixture, seenBoard, setTerrainSpecs, terrainSpecs } = ui;

globalThis.location = { host: 'localhost:3000', search: '' }; // the lobby tells friends where to join

// ---------------------------------------------------------------- the lobby

const info = (id, name, min, max, extra = {}) => ({ id, name, author: '', hexes: 19, players_min: min, players_max: max, builtin: true, ...extra });
const quickRules = { ...STANDARD, points_to_win: 8, friendly_robber: false };
const MAPS = [
  info('standard', 'Standard', 2, 4),
  info('earth', 'Earth', 2, 4, { hexes: 81 }),
  info('quick', 'Quick Game', 2, 4, { builtin: false, recommended_settings: quickRules }),
  info('trio', 'Trio', 3, 4, { builtin: false }),
  info('duo', 'Duo', 2, 2, { builtin: false }),
];
const people = (n) => ['Ada', 'Bo', 'Cy', 'Di'].slice(0, n).map((name, i) => ({ name, color: ['#FE5100', '#613393', '#FFB81C', '#69BE28'][i], connected: true }));

function lobby(over = {}) {
  const sent = [];
  const html = renderToStaticMarkup(
    createElement(Lobby, {
      you: 0,
      players: people(3),
      timer: 'normal',
      settings: STANDARD,
      specs: SETTING_SPECS,
      map: 'standard',
      maps: MAPS,
      send: (m) => sent.push(m),
      onLeave: () => {},
      ...over,
    }),
  );
  const start = /<button[^>]*class="primary"[^>]*>(.*?)<\/button>/.exec(html);
  return { html, sent, startTag: start?.[0] ?? '', startText: start?.[1] ?? '', startDisabled: /<button[^>]*class="primary"[^>]*disabled/.test(html) };
}

test('a map with no suggestion shows no suggestion', () => {
  for (const map of ['standard', 'earth', 'trio', 'duo']) {
    const { html } = lobby({ map, players: people(3) });
    assert.ok(!html.includes('suggests different rules'), map);
    assert.ok(!html.includes('Apply suggested rules'), map);
  }
});

test('the host is offered a map\'s suggested rules, and told what they would change', () => {
  const { html } = lobby({ map: 'quick' });
  assert.match(html, /<b>Quick Game<\/b> suggests different rules: /);
  const changes = settingsDifferences(STANDARD, quickRules, SETTING_SPECS);
  assert.equal(changes.length, 2);
  for (const c of changes) assert.ok(html.includes(c), `the notice should say "${c}"`);
  assert.match(html, /Points to win 8/i);
  assert.ok(html.includes('Apply suggested rules'));
  assert.ok(!html.includes('The host can apply them'));
});

test('a guest is told the host can apply them, and gets no button', () => {
  const { html } = lobby({ map: 'quick', you: 1 });
  assert.match(html, /suggests different rules/);
  assert.ok(html.includes('The host can apply them.'));
  assert.ok(!html.includes('Apply suggested rules'));
});

test('nothing is offered once the rules already match the map\'s', () => {
  const { html } = lobby({ map: 'quick', settings: quickRules });
  assert.ok(!html.includes('suggests different rules'));
});

test('only the rules that differ are listed', () => {
  const { html } = lobby({ map: 'quick', settings: { ...STANDARD, points_to_win: 8 } });
  const changes = settingsDifferences({ ...STANDARD, points_to_win: 8 }, quickRules, SETTING_SPECS);
  assert.equal(changes.length, 1);
  assert.ok(html.includes(changes[0]));
  assert.ok(!/Points to win 8/i.test(html.replace(/<[^>]*>/g, ' ').split('suggests different rules:')[1].split('.')[0]), 'points to win already matches');
});

test('rendering the lobby sends nothing (suggested rules are never applied on their own)', () => {
  for (const map of ['quick', 'standard']) assert.deepEqual(lobby({ map }).sent, []);
});

test('Start is for the number of players the map is meant for', () => {
  const cases = [
    { map: 'standard', n: 3, ok: true, text: 'Start with 3 players' },
    { map: 'trio', n: 2, ok: false, text: 'Trio is for 3 to 4 players' },
    { map: 'trio', n: 3, ok: true, text: 'Start with 3 players' },
    { map: 'trio', n: 4, ok: true, text: 'Start with 4 players' },
    { map: 'duo', n: 3, ok: false, text: 'Duo is for 2 players' },
    { map: 'duo', n: 2, ok: true, text: 'Start with 2 players' },
    { map: 'standard', n: 1, ok: false, text: 'Need at least 2 players' },
    { map: 'trio', n: 1, ok: false, text: 'Need at least 2 players' }, // too few overall comes first
  ];
  for (const { map, n, ok, text } of cases) {
    const r = lobby({ map, players: people(n) });
    assert.equal(r.startText, text, `${map} with ${n}`);
    assert.equal(r.startDisabled, !ok, `${map} with ${n}: ${r.startTag}`);
  }
});

test('a guest sees no Start button at all', () => {
  const { html } = lobby({ you: 1, map: 'trio', players: people(2) });
  assert.ok(!/class="primary"/.test(html));
  assert.ok(html.includes('Waiting for Ada to start'));
});

// ---------------------------------------------------------------- bots in the lobby

const COLORS = [
  '#FE5100', '#613393', '#FFCD00', '#69BE28', '#0033A0', '#CC0000', '#7BAFD4', '#FFFFFF',
  '#8A8D8F', '#000000', '#500000', '#C8C372', '#00857C', '#F277B6', '#002855',
];
const withBots = (humans, bots) => [
  ...people(humans),
  ...Array.from({ length: bots }, (_, i) => ({ name: `Bot ${i + 1}`, color: COLORS[humans + i], connected: true, bot: true })),
];
const addBotButton = (html) => /<button[^>]*>Add bot<\/button>/.exec(html)?.[0] ?? '';
const removeButtons = (html) => html.match(/<button[^>]*aria-label="Remove [^"]*"[^>]*>/g) ?? [];

test('the host gets an Add bot button, which asks the server for a bot', () => {
  const r = lobby({ players: people(2) });
  const button = addBotButton(r.html);
  assert.ok(button, 'an Add bot button');
  assert.ok(!button.includes('disabled'));
  assert.deepEqual(r.sent, [], 'rendering sends nothing');
});

test('a guest gets no Add bot button and no way to remove a bot', () => {
  const html = lobby({ you: 1, players: withBots(2, 1) }).html;
  assert.equal(addBotButton(html), '');
  assert.deepEqual(removeButtons(html), []);
  assert.ok(html.includes('Bot 1'), 'but they see the bot');
});

test('bots count toward the fifteen seats, and Add bot is greyed out when the table is full', () => {
  assert.ok(!addBotButton(lobby({ players: withBots(2, 12) }).html).includes('disabled'), 'fourteen seated');
  const full = addBotButton(lobby({ players: withBots(3, 12) }).html);
  assert.ok(full.includes('disabled'), 'fifteen seated');
  assert.match(full, /title="The table is full \(15 players, bots included\)"/);
});

test('a bot is labelled and the host can remove it, but not a person', () => {
  const html = lobby({ players: withBots(2, 2), map: 'standard' }).html;
  assert.equal((html.match(/<small class="muted"> computer player<\/small>/g) ?? []).length, 2, 'one label for each bot');
  const removes = removeButtons(html);
  assert.equal(removes.length, 2);
  assert.ok(removes[0].includes('aria-label="Remove Bot 1"') && removes[1].includes('aria-label="Remove Bot 2"'));
  assert.ok(!html.includes('Remove Ada') && !html.includes('Remove Bo"'), 'people are never removed from here');
});

test('bots seat like anyone: they count for Start and for the map the table needs', () => {
  const r = lobby({ players: withBots(1, 2), map: 'standard' });
  assert.equal(r.startText, 'Start with 3 players');
  assert.ok(!r.startDisabled);
  const alone = lobby({ players: people(1), map: 'standard' });
  assert.equal(alone.startText, 'Need at least 2 players');
  const withOne = lobby({ players: withBots(1, 1), map: 'standard' });
  assert.equal(withOne.startText, 'Start with 2 players', 'a person and a bot can play');
});

test('a map the server did not list does not break the lobby', () => {
  for (const maps of [[], MAPS.slice(0, 2)]) {
    const r = lobby({ map: 'mystery', maps });
    assert.equal(r.startText, 'Start with 3 players');
    assert.ok(!r.startDisabled);
    assert.ok(!r.html.includes('suggests different rules'));
  }
});

test('the picker lists every map the server sent, with its hex count, and marks the chosen one', () => {
  const { html } = lobby({ map: 'earth' });
  // (React writes `checked` before `value`.)
  assert.match(html, /<input type="radio" name="map" checked="" value="earth"/);
  for (const m of MAPS) {
    assert.match(html, new RegExp(`<input type="radio" name="map"( checked="")? value="${m.id}"/>`), `${m.id} is offered`);
    assert.ok(html.includes(`<span class="seg-name">${m.name}</span>`), `${m.id} is shown by name`);
  }
  assert.match(html, /<span class="seg-name">Earth<\/span><span class="seg-secs">81 hexes<\/span>/);
  assert.match(html, /<span class="seg-name">Standard<\/span><span class="seg-secs">19 hexes<\/span>/);
  assert.equal((html.match(/name="map"/g) ?? []).length, MAPS.length, 'one radio per listed map, no more');
});

test('the picker is built from what the server sent, not from a list of its own', () => {
  const only = [info('standard', 'Standard', 2, 4), info('atlantis', 'Atlantis', 2, 4, { hexes: 37, author: 'Ada' })];
  const { html } = lobby({ maps: only, map: 'atlantis' });
  assert.equal((html.match(/name="map"/g) ?? []).length, 2);
  assert.ok(!html.includes('value="earth"'));
  assert.match(html, /<input type="radio" name="map" checked="" value="atlantis"/);
  assert.ok(html.includes('37 hexes') && html.includes('title="by Ada"'));
  assert.deepEqual(lobby({ maps: [], map: 'standard' }).sent, []);
});

test('maps for a different number of players are greyed out, and say who they are for', () => {
  const grey = (html) => [...html.matchAll(/<label class="segment[^"]*?( unfit)"[^>]*>.*?name="map"[^>]*? value="([^"]+)"/g)].map((m) => m[2]);
  assert.deepEqual(grey(lobby({ players: people(3) }).html), ['duo'], 'three seated: only the 2-player map is out');
  assert.deepEqual(grey(lobby({ players: people(2) }).html), ['trio'], 'two seated: only the 3 to 4 player map is out');
  assert.deepEqual(grey(lobby({ players: people(4) }).html), ['duo']);
  assert.deepEqual(grey(lobby({ players: people(1) }).html), ['trio'], 'a lone host counts as two seats');
  const { html } = lobby({ players: people(2) });
  assert.match(html, /<span class="seg-secs seg-note">3 to 4 players<\/span>/);
  assert.ok(html.includes('title="Trio is for 3 to 4 players"'));
  assert.ok(!html.includes('<span class="seg-secs seg-note">2 players'), 'a map that fits says nothing extra');
  // greyed out is not disabled: the host can still pick it, and Start explains what is wrong
  assert.ok(!/<input type="radio" name="map"[^>]*disabled/.test(lobby({ players: people(2) }).html));
  // the chosen map is never dimmed, even if it doesn't fit
  assert.match(lobby({ map: 'trio', players: people(2) }).html, /class="segment on unfit"/, 'marked, so the CSS can keep it readable');
});

// ---------------------------------------------------------------- the board

// What `GameScreen` hands the board: the slices of the game it draws, not the whole view.
const boardProps = (v) => ({
  board: v.board,
  revealed: v.revealed,
  roads: v.roads,
  buildings: v.buildings,
  walls: v.walls,
  damaged: v.damaged,
  lava: v.lava,
  robber: v.robber,
  playerColors: v.players.map((p) => p.color),
  vertexTargets: [],
  edgeTargets: [],
  hexTargets: [],
  onVertex() {},
  onEdge() {},
  onHex() {},
});

test('the board is drawn the same way for every map: the sea grid comes from the map\'s style, not its name', () => {
  const draw = (board) => {
    const v = fixture('main').view;
    return renderToStaticMarkup(createElement(Board, boardProps({ ...v, board })));
  };
  const base = fixture('main').view.board;
  const SEA = 'stroke="#3f86c4"';
  assert.ok(!draw(base).includes(SEA), 'Standard: no sea grid');
  assert.ok(draw({ ...base, style: { sea_grid: true } }).includes(SEA), 'asked for in the style');
  // the map's id means nothing to the renderer
  assert.ok(!draw({ ...base, map: 'earth' }).includes(SEA), 'a board called earth with no style has no grid');
  assert.ok(draw({ ...base, map: 'my-map', style: { sea_grid: true } }).includes(SEA), 'and a board with any name can have one');
});

// ---------------------------------------------------------------- what a change to the rules says

test('every rule can be described, and only that rule is', () => {
  for (const [key, value] of Object.entries(STANDARD)) {
    const changed = { ...STANDARD, [key]: typeof value === 'boolean' ? !value : value + 1 };
    const said = settingsDifferences(STANDARD, changed, SETTING_SPECS);
    assert.equal(said.length, 1, `${key}: ${JSON.stringify(said)}`);
  }
  assert.deepEqual(settingsDifferences(STANDARD, STANDARD, SETTING_SPECS), []);
});

test('rules are described in the order the rules panel lists them', () => {
  const said = settingsDifferences(STANDARD, { ...STANDARD, friendly_robber: false, points_to_win: 9 }, SETTING_SPECS);
  assert.equal(said.length, 2);
  assert.match(said[0], /Points to win/i);
  assert.match(said[1], /Friendly robber/i);
});

test('bridges are a toggle that is off in the standard rules', () => {
  assert.equal(STANDARD.bridges, false);
  assert.match(settingsDifferences(STANDARD, { ...STANDARD, bridges: true }, SETTING_SPECS)[0], /Bridges on$/);
});

test('a toggle says on or off, and a number says its value', () => {
  assert.match(settingsDifferences(STANDARD, { ...STANDARD, friendly_robber: false }, SETTING_SPECS)[0], /off$/);
  assert.match(settingsDifferences({ ...STANDARD, friendly_robber: false }, STANDARD, SETTING_SPECS)[0], /on$/);
  assert.match(settingsDifferences(STANDARD, { ...STANDARD, max_roads: 20 }, SETTING_SPECS)[0], /20/);
});

// ---------------------------------------------------------------- the rules form comes from the server's table

const text = (html) => html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ');
const spec = (key) => SETTING_SPECS.find((sp) => sp.key === key);
const withSpec = (key, over) => SETTING_SPECS.map((sp) => (sp.key === key ? { ...sp, ...over } : sp));

test('the standard rules are the table\'s defaults, with every switch off except Friendly Robber and the Special Build Phase', () => {
  for (const sp of SETTING_SPECS) assert.equal(STANDARD[sp.key], sp.default, sp.key);
  const numbers = new Set(SETTING_SPECS.map((sp) => sp.key));
  const startsOn = (key) => key === 'friendly_robber' || key === 'special_build';
  for (const [key, value] of Object.entries(STANDARD)) if (!numbers.has(key)) assert.equal(value, startsOn(key), `${key} is a switch and starts ${startsOn(key) ? 'on' : 'off'}`);
  assert.equal(standardSettings(withSpec('points_to_win', { default: 12 })).points_to_win, 12);
});

test('a number is labelled and ranged as the server says, not as the page remembers it', () => {
  // (shown as Custom, with its stepper, because its value is not the standard one)
  const specs = withSpec('points_to_win', { label: 'Zorks to win', min: 4, max: 21 });
  const { html } = lobby({ specs, settings: { ...STANDARD, points_to_win: 16 } });
  assert.ok(text(html).includes('Zorks to win'));
  assert.ok(html.includes('Zorks to win, custom value (4 to 21)'));
  assert.ok(!html.includes('Points to win'));
});

test('the standard button shows the server\'s default, and what differs from it is counted from it', () => {
  const specs = withSpec('points_to_win', { default: 12 });
  const { html } = lobby({ specs, settings: { ...STANDARD, points_to_win: 12 } });
  assert.match(text(html), /Standard rules/);
  assert.match(text(lobby({ specs, settings: STANDARD }).html), /1 rule changed from standard/);
});

test('a rule that relates two numbers is left to the server: the form does not narrow a range for it', () => {
  // 3 starting settlements with room for only 2: the server refuses that, but the form still allows 1 to the table's maximum
  const { html } = lobby({ settings: { ...STANDARD, starting_settlements: 3, max_settlements: 2 } });
  const { min, max } = spec('starting_settlements');
  assert.ok(html.includes(`Starting settlements, custom value (${min} to ${max})`));
});

test('a group or a number the page has never heard of is still listed', () => {
  const specs = [...SETTING_SPECS, { key: 'brand_new', label: 'Brand new thing', default: 3, min: 1, max: 9, group: 'Something new' }];
  const { html } = lobby({ specs, settings: { ...STANDARD, brand_new: 3 } });
  assert.ok(html.includes('Something new') && html.includes('Brand new thing'));
});

test('the groups come in the order of the rules panel, with the on/off rules among the numbers', () => {
  const titles = [...lobby().html.matchAll(/<h3>(.*?)<\/h3>/g)].map((m) => m[1]);
  assert.deepEqual(titles, ['Winning', 'Points', 'Awards', 'Pieces and supply', 'Bridges', 'Development cards', 'Setup', 'Special Build Phase', 'Speed mode', 'Robber and trading']);
  const robber = text(lobby().html).split('Robber and trading')[1];
  const at = (label) => robber.indexOf(label);
  assert.ok(at('Card discard limit') < at('Variable discard limit') && at('Variable discard limit') < at('Friendly Robber') && at('Friendly Robber') < at('Bank trade ratio'));
});

test('the Special Build Phase is a rule that starts on, and is not offered in Speed mode', () => {
  const label = 'Special Build Phase (5+ players)';
  const on = lobby();
  assert.ok(text(on.html).includes(label), 'listed with the standard rules');
  const off = lobby({ settings: { ...STANDARD, special_build: false } });
  assert.match(text(off.html), /1 rule changed from standard/, 'switching it off is a change');
  const speed = lobby({ settings: { ...STANDARD, speed: true } });
  assert.ok(!text(speed.html).includes('Special Build'), 'a game with no turns has no Special Build Phase to set');
  assert.ok(!text(lobby({ settings: { ...STANDARD, speed: true, special_build: false } }).html).includes('Special Build'));
});

test('the status of a Special Build mini-turn names whose it is, and only its player can end it', () => {
  const base = fixture('main').view;
  const mini = (current) => ({ ...base, phase: 'special_build', current });
  const mine = drawGame(mini(base.you));
  assert.match(plain(mine), /special build/i);
  assert.ok(mine.includes('Done building'), 'your own mini-turn has the button that ends it');
  const other = (base.you + 1) % base.players.length;
  const theirs = drawGame(mini(other));
  assert.match(plain(theirs), /special build/i);
  assert.ok(plain(theirs).includes(base.players[other].name), 'it says whose it is');
  assert.ok(!theirs.includes('Done building'));
});

test('the rules of a running game are labelled from the table', () => {
  const view = { ...fixture('main').view, settings: { ...STANDARD, max_roads: 20 } };
  const html = text(renderToStaticMarkup(createElement(InfoDialog, { v: view, specs: withSpec('max_roads', { label: 'Road pieces' }), onClose() {} })));
  assert.match(html, /Game rules \(1 changed from standard\)/);
  assert.match(html, /Road pieces 20/);
  assert.ok(!html.includes('Max roads'));
  // with no table (a page that has been sent none) there is nothing to list, and nothing breaks
  assert.match(text(renderToStaticMarkup(createElement(InfoDialog, { v: view, specs: [], onClose() {} }))), /Game rules \(standard\)/);
});

test('the building costs are in the game info, under the bank, with the reminders under them', () => {
  const view = { ...fixture('main').view, settings: { ...STANDARD, bridges: true } };
  const html = text(renderToStaticMarkup(createElement(InfoDialog, { v: view, specs: SETTING_SPECS, onClose() {} })));
  for (const label of ['Building costs', 'Road', 'Bridge', 'Settlement', 'City', 'Development card', 'Reminders']) {
    assert.ok(html.includes(label), label);
  }
  assert.ok(html.indexOf('Bank') < html.indexOf('Building costs'), 'the costs come after the bank');
  assert.ok(html.indexOf('Building costs') < html.indexOf('Reminders'), 'the reminders come under the costs');
  assert.ok(html.indexOf('Reminders') < html.indexOf('Game rules'));
  // without bridges, the cost of one is not listed
  const without = renderToStaticMarkup(createElement(InfoDialog, { v: { ...view, settings: { ...STANDARD, bridges: false } }, specs: SETTING_SPECS, onClose() {} }));
  assert.ok(!/<span>Bridge<\/span>/.test(without));
  assert.ok(/<span>Bridge<\/span>/.test(renderToStaticMarkup(createElement(InfoDialog, { v: view, specs: SETTING_SPECS, onClose() {} }))));
});

test('the game page has no Building costs button of its own any more', () => {
  const html = renderToStaticMarkup(createElement(GameScreen, { v: fixture('main').view, specs: SETTING_SPECS, send() {} }));
  assert.ok(!html.includes('aria-label="Building costs"'));
  assert.ok(html.includes('aria-label="Game info"'), 'the info button is still there');
});

// ---------------------------------------------------------------- the game log

test('the log says which map the game is on, by the name the server sends', () => {
  const { view } = fixture('roll');
  const text = (event) => renderToStaticMarkup(createElement(Log, { lines: [event], v: view })).replace(/<[^>]*>/g, '');
  assert.match(text({ type: 'map_chosen', map: 'earth', name: 'Earth' }), /Map: Earth/);
  assert.match(text({ type: 'map_chosen', map: 'user:arch', name: 'Archipelago' }), /Map: Archipelago/);
});

// ---------------------------------------------------------------- volcanoes

/** The mid-game fixture with its first hex turned into a volcano numbered 8, and a volcano pick under way. */
function volcanoView(over = {}) {
  const v = fixture('main').view;
  const hexes = v.board.hexes.map((h, i) => (i === 0 ? { ...h, terrain: 'volcano', number: 8 } : h));
  return {
    ...v,
    board: { ...v.board, hexes },
    phase: 'volcano_pick',
    volcano: { hex: 0, player: v.you, left: 2 },
    timer: { kind: 'volcano', player: v.you, remaining_ms: 12_000, total_ms: 15_000 },
    ...over,
  };
}
const drawBoard = (view) =>
  renderToStaticMarkup(createElement(Board, boardProps(view)));
const drawGame = (view) => renderToStaticMarkup(createElement(GameScreen, { v: view, specs: SETTING_SPECS, send() {} }));
const plain = (html) => html.replace(/<[^>]*>/g, '');

test('a volcano hex is drawn with its six corners numbered 1 to 6, and only a volcano is', () => {
  const html = drawBoard(volcanoView());
  assert.equal((html.match(/class="volcano-corner"/g) ?? []).length, 6);
  for (const n of [1, 2, 3, 4, 5, 6]) assert.ok(html.includes(`>${n}</text>`), `corner ${n}`);
  assert.equal((drawBoard(fixture('main').view).match(/class="volcano-corner"/g) ?? []).length, 0);
});

test('the player whose pick it is gets the five resources, and the ones the bank has run out of are disabled', () => {
  const v = volcanoView({ bank: [0, 4, 4, 4, 4] });
  const html = drawGame(v);
  assert.match(plain(html), /The volcano erupts! Pick a free resource/);
  assert.match(plain(html), /2 cards left to pick/);
  const bar = html.slice(html.indexOf('class="volcano-bar"'));
  const buttons = bar.match(/<button[^>]*res-btn[^>]*>/g) ?? [];
  assert.equal(buttons.length, 5);
  assert.equal(buttons.filter((b) => b.includes('disabled')).length, 1, 'only brick is gone');
});

test('everyone else just sees who is choosing', () => {
  const v = volcanoView({ volcano: { hex: 0, player: 1, left: 1 } });
  const html = drawGame(v);
  assert.match(plain(html), new RegExp(`${v.players[1].name} is picking a free resource from the volcano`));
  assert.equal(((html.slice(html.indexOf('class="volcano-bar"'))).match(/res-btn/g) ?? []).length, 0, 'no buttons for them');
});

test('the volcano bar is only there while a pick is going on', () => {
  assert.ok(!drawGame(fixture('main').view).includes('class="volcano-bar"'));
});

test('the last lava flow is marked on the board, and a settlement on loan has a crack', () => {
  const v = volcanoView({ phase: 'main', volcano: null, lava: { hex: 0, die: 3, vertex: 4 }, damaged: [5] });
  const html = drawBoard(v);
  assert.ok(html.includes('class="lava"'));
  assert.ok(html.includes('Lava flowed down corner 3'));
  assert.ok(html.includes('class="damaged"'));
  const quiet = drawBoard(volcanoView({ phase: 'main', volcano: null }));
  assert.ok(!quiet.includes('class="lava"') && !quiet.includes('class="damaged"'));
});

// ---------------------------------------------------------------- mist

/** The mid-game fixture with hexes 1 and 2 face down, as the server sends them (`"mist"` and no number). */
function mistView(over = {}) {
  const v = fixture('main').view;
  const hexes = v.board.hexes.map((h, i) => (i === 1 || i === 2 ? { ...h, terrain: 'mist', number: null } : h));
  return { ...v, board: { ...v.board, hexes }, ...over };
}
const fogs = (html) => (html.match(/\?<\/text>/g) ?? []).length;

test('a hex under mist is drawn as fog with no number, until it is turned over', () => {
  const html = drawBoard(mistView());
  assert.equal(fogs(html), 2);
  assert.equal(fogs(drawBoard(fixture('main').view)), 0);
  const flipped = drawBoard(mistView({ revealed: [[1, 'gold', 5]] }));
  assert.equal(fogs(flipped), 1, 'one is still face down');
  assert.ok(flipped.includes('url(#g-gold)'), 'the other shows what it is');
});

test('seenBoard puts what was turned over on the board, and is the board itself when nothing was', () => {
  const v = mistView();
  assert.equal(seenBoard(v.board, undefined), v.board);
  assert.equal(seenBoard(v.board, []), v.board);
  const seen = seenBoard(v.board, [[2, 'forest', 9]]);
  assert.deepEqual([seen.hexes[2].terrain, seen.hexes[2].number], ['forest', 9]);
  assert.equal(seen.hexes[1].terrain, 'mist');
  assert.equal(v.board.hexes[2].terrain, 'mist', 'the board it was given is not changed');
  assert.equal(seen.vertices, v.board.vertices);
});

test('a free pick for a hex a road turned over says so, and names what it was', () => {
  const pick = (player, over = {}) =>
    mistView({
      phase: 'volcano_pick',
      revealed: [[1, 'gold', 5]],
      volcano: { hex: 1, player, left: 1, setup: false, mist: true },
      timer: { kind: 'volcano', player, remaining_ms: 12_000, total_ms: 15_000 },
      ...over,
    });
  const mine = drawGame(pick(fixture('main').view.you));
  assert.match(plain(mine), /The mist lifts from a gold field! Pick a free resource/);
  assert.equal(((mine.slice(mine.indexOf('class="volcano-bar'))).match(/<button[^>]*res-btn/g) ?? []).length, 5);
  const v = pick(1);
  assert.match(plain(drawGame(v)), new RegExp(`${v.players[1].name} turned over a gold field and is picking a free resource`));
  const volcano = pick(v.you, { revealed: [[1, 'volcano', 8]] });
  assert.match(plain(drawGame(volcano)), /The mist lifts from a volcano!/);
});

test('the log tells what a road found under the mist', () => {
  const v = mistView();
  const text = (event) => plain(renderToStaticMarkup(createElement(Log, { lines: [event], v })));
  assert.match(text({ type: 'mist_lifted', player: 0, hex: 1, terrain: 'forest', card: 1 }), /turned over a forest under the mist and took a/);
  assert.match(text({ type: 'mist_lifted', player: 0, hex: 1, terrain: 'desert', card: null }), /turned over a desert under the mist: nothing there/);
  assert.match(text({ type: 'mist_lifted', player: 0, hex: 1, terrain: 'gold', card: null }), /turned over a gold field under the mist and picks a free resource/);
  assert.match(text({ type: 'mist_lifted', player: 0, hex: 1, terrain: 'fields', card: null }), /the bank had none left/);
  assert.match(text({ type: 'mist_picked', player: 0, resource: 2 }), /took a free .* for the hex they turned over/);
});

// ---------------------------------------------------------------- the table of terrains

/** The mid-game fixture with hexes 0, 1, ... turned into the terrains given (each numbered 8). */
function withTerrains(...terrains) {
  const v = fixture('main').view;
  const hexes = v.board.hexes.map((h, i) => (terrains[i] ? { ...h, terrain: terrains[i], number: terrains[i] === 'desert' ? null : 8 } : h));
  return { ...v, board: { ...v.board, hexes } };
}

test('the game info lists the reminder of each terrain the board has, and only those', () => {
  const info = (v) => text(renderToStaticMarkup(createElement(InfoDialog, { v, specs: SETTING_SPECS, onClose() {} })));
  const none = info(fixture('main').view);
  assert.ok(!none.includes('Volcano: when its number') && !none.includes('Gold: when its number'));
  const volcano = info(withTerrains('volcano'));
  assert.ok(volcano.includes('Volcano: when its number is rolled'));
  assert.ok(!volcano.includes('Gold: when its number'));
  const both = info(withTerrains('volcano', 'gold'));
  assert.ok(both.indexOf('Volcano: when') < both.indexOf('Gold: when'), 'in the order of the table');
  assert.ok(both.includes('Gold: when its number is rolled'));
  // they are the table's words, not the page's own
  const was = terrainSpecs();
  try {
    setTerrainSpecs(was.map((s) => (s.key === 'gold' ? { ...s, reminder: 'Gold is sent by the server.' } : s)));
    assert.ok(info(withTerrains('gold')).includes('Gold is sent by the server.'));
  } finally {
    setTerrainSpecs(was);
  }
});

test('the board, the log and the colors come from the table of terrains the server sent', () => {
  const was = terrainSpecs();
  const oasis = {
    key: 'oasis', name: 'oasis', article_name: 'an oasis', has_number: false, robber_start_eligible: false, resource: null, free_pick: false,
    palette: { center: '#00aa99', edge: '#008877', border: '#006655', hi: '#44ddcc' }, glyph: null, reminder: null,
  };
  try {
    const v = withTerrains('forest', 'oasis');
    // a terrain this page has no row for yet is drawn plain, not as a crash
    assert.doesNotThrow(() => drawBoard(v));
    setTerrainSpecs([...was.map((s) => (s.key === 'forest' ? { ...s, palette: { ...s.palette, center: '#123456' } } : s)), oasis]);
    const html = drawBoard(v);
    assert.ok(html.includes('stop-color="#123456"'), "the forest's gradient is the table's");
    assert.ok(html.includes('id="g-oasis"') && html.includes('stop-color="#00aa99"'), "a terrain only the table knows has a gradient too");
    const log = (event) => plain(renderToStaticMarkup(createElement(Log, { lines: [event], v: fixture("roll").view })));
    assert.match(log({ type: 'mist_lifted', player: 0, hex: 1, terrain: 'oasis', card: null }), /turned over an oasis under the mist: nothing there/);
  } finally {
    setTerrainSpecs(was);
  }
  assert.ok(!drawBoard(withTerrains('forest')).includes('stop-color="#123456"'), 'and the table is put back');
});

// ---------------------------------------------------------------- Harbourmaster

test('Harbourmaster is a toggle in the Awards group, off in the standard rules', () => {
  assert.equal(STANDARD.harbourmaster, false);
  assert.match(settingsDifferences(STANDARD, { ...STANDARD, harbourmaster: true }, SETTING_SPECS)[0], /Harbourmaster on$/);
  const html = text(renderToStaticMarkup(createElement(Lobby, { you: 0, players: people(3), timer: 'normal', settings: STANDARD, specs: SETTING_SPECS, host: true, maps: MAPS, map: 'standard', send() {}, ...{} })));
  assert.ok(html.includes('Harbourmaster'), 'the lobby lists the rule');
});

test('with Harbourmaster on, each player shows harbour points and the card holder is named in the game info', () => {
  const base = fixture('main').view;
  const on = {
    ...base,
    settings: { ...STANDARD, harbourmaster: true },
    harbourmaster_holder: 1,
    players: base.players.map((p, i) => ({ ...p, harbour_points: [1, 4, 0, 2][i] })),
  };
  const game = renderToStaticMarkup(createElement(GameScreen, { v: on, specs: SETTING_SPECS, send() {} }));
  assert.ok(game.includes('title="Harbourmaster: harbour points'), 'the holder\'s stat says it is the award');
  assert.equal((game.match(/title="Harbour points \(/g) ?? []).length, 3, 'the others show their harbour points');
  const info = text(renderToStaticMarkup(createElement(InfoDialog, { v: on, specs: SETTING_SPECS, onClose() {} })));
  assert.ok(info.includes(`Harbourmaster ${on.players[1].name}`), 'the game info names the holder');
  assert.match(info, /Harbourmaster is worth 2 points/);
  // switched off, none of it is drawn
  const off = { ...on, settings: STANDARD, harbourmaster_holder: null };
  assert.ok(!renderToStaticMarkup(createElement(GameScreen, { v: off, specs: SETTING_SPECS, send() {} })).includes('Harbour points'));
  const offInfo = renderToStaticMarkup(createElement(InfoDialog, { v: off, specs: SETTING_SPECS, onClose() {} }));
  // (the rules list at the bottom has a Harbourmaster row of its own, saying Off; the holder row is the other one)
  const rows = (html) => (html.match(/<span>Harbourmaster<\/span>/g) ?? []).length;
  assert.equal(rows(offInfo), 1, 'no holder row');
  assert.equal(rows(renderToStaticMarkup(createElement(InfoDialog, { v: on, specs: SETTING_SPECS, onClose() {} }))), 2, 'a holder row');
  assert.ok(!text(offInfo).includes('Harbourmaster is worth'), 'no reminder');
});

test('the log says who takes the Harbourmaster card, and when nobody has it', () => {
  const { view } = fixture('roll');
  const line = (event) => renderToStaticMarkup(createElement(Log, { lines: [event], v: view })).replace(/<[^>]*>/g, '');
  assert.match(line({ type: 'harbourmaster_taken', player: 0, points: 4 }), /takes the Harbourmaster card with 4 harbour points/);
  assert.match(line({ type: 'harbourmaster_lost' }), /Nobody holds the Harbourmaster card now/);
});

// ---------------------------------------------------------------- settings files and random rules

const { mostPoints, parseSettingsFile, randomSettings } = ui;
const read = (value) => parseSettingsFile(typeof value === 'string' ? value : JSON.stringify(value), SETTING_SPECS);

test('the host is offered to upload and randomize the rules, a guest is not', () => {
  for (const label of ['Upload settings…', 'Randomize']) {
    assert.ok(lobby().html.includes(label), label);
    assert.ok(!lobby({ you: 1 }).html.includes(label), `guest: ${label}`);
  }
});

test('a settings file sets what it names and the rest to standard, Speed included', () => {
  const r = read({ points_to_win: 8, friendly_robber: false });
  assert.ok(r.ok);
  assert.deepEqual(r.patch, quickRules);
  assert.equal(r.patch.speed, false);
  assert.equal(read({ speed: true }).patch.speed, true);
  assert.ok(read('\uFEFF{}').ok);
});

test('a bad settings file is refused, with every problem listed', () => {
  const r = read({ points_to_win: 2, bank_ratio: 2.5, bridges: 'yes', pionts: 4 });
  assert.ok(!r.ok);
  assert.equal(r.issues.length, 4);
  for (const text of ['', 'nonsense', '[1]', 'null', '7']) assert.ok(!read(text).ok, text);
  assert.match(read({ version: 1, name: 'x', hexes: [] }).issues[0], /map file/);
  assert.ok(!read('{"constructor": 1}').ok);
});

test('the example settings file is accepted', () => {
  assert.ok(read(readFileSync(resolve(root, '../examples/settings/quick-game.json'), 'utf8')).ok);
});

test('random rules are in range, fit the table, can be won, with Speed both on and off', () => {
  const modes = new Set();
  for (let i = 0; i < 5000; i++) {
    const players = 1 + (i % 15);
    const s = randomSettings(SETTING_SPECS, players);
    modes.add(s.speed);
    for (const sp of SETTING_SPECS) assert.ok(s[sp.key] >= sp.min && s[sp.key] <= sp.max, `${sp.key} ${s[sp.key]}`);
    assert.ok(s.starting_settlements <= s.max_settlements && s.starting_cities <= s.max_cities);
    assert.ok((s.starting_settlements + s.starting_cities) * Math.max(players, 2) <= 75);
    assert.ok(s.discard_limit_cap >= s.discard_limit);
    assert.ok(s.points_to_win <= mostPoints(s));
    assert.ok(s.points_to_win > s.starting_settlements * s.settlement_points + s.starting_cities * s.city_points);
  }
  assert.equal(modes.size, 2);
});

test('random rules reach both ends of every range', () => {
  for (const random of [() => 0, () => 0.999999]) {
    const patch = randomSettings(SETTING_SPECS, 4, random);
    assert.equal(Object.keys(patch).length, Object.keys(STANDARD).length);
  }
  const seen = new Set();
  for (let i = 0; i < 20000; i++) seen.add(randomSettings(SETTING_SPECS, 4).bank_ratio);
  assert.equal(seen.size, 8);
});

test('Speed is a switch among the game rules, not a game mode of its own', () => {
  const off = lobby().html;
  assert.ok(!off.includes('Game mode'));
  assert.ok(off.includes('name="setting-speed"'));
  assert.ok(off.includes('Turn timer'));
  const on = lobby({ settings: { ...STANDARD, speed: true } }).html;
  assert.ok(!on.includes('Turn timer'), 'a game with no turns has no turn timer to set');
  assert.ok(text(on).includes('1 rule changed from standard'));
});

// ---------------------------------------------------------------- ranch

/** The mid-game fixture with its first hex turned into a ranch numbered 8, and a ranch pick under way. */
function ranchView(over = {}) {
  const { board } = fixture('main').view;
  const hexes = board.hexes.map((h, i) => (i === 0 ? { ...h, terrain: 'ranch', number: 8 } : h));
  return volcanoView({ board: { ...board, hexes }, timer: { kind: 'ranch', player: 0, remaining_ms: 12_000, total_ms: 15_000 }, ...over });
}

test('a ranch hex is drawn in its own colors, and a board without one is not', () => {
  assert.ok(drawBoard(ranchView()).includes('url(#g-ranch)'));
  assert.ok(!drawBoard(fixture('main').view).includes('url(#g-ranch)'));
});

test('the ranch pick says the sheep went back and offers the five resources', () => {
  const html = drawGame(ranchView({ bank: [0, 4, 4, 4, 4] }));
  assert.match(plain(html), /Ranch! Your sheep went back to the bank\. Pick a resource/);
  const bar = html.slice(html.indexOf('class="volcano-bar ranch"'));
  assert.equal((bar.match(/<button[^>]*res-btn/g) ?? []).length, 5);
  assert.doesNotMatch(plain(html), /volcano erupts/);
});

test('everybody else is told who is picking at the ranch', () => {
  const v = ranchView();
  v.volcano = { hex: 0, player: 1, left: 1, setup: false, mist: false };
  assert.match(plain(drawGame(v)), new RegExp(`${v.players[1].name} is picking a resource at the ranch`));
});

test('the log words what happened at a ranch', () => {
  const v = ranchView();
  const text = (event) => plain(renderToStaticMarkup(createElement(Log, { lines: [event], v })));
  assert.match(text({ type: 'ranch_returned', player: 1, count: 2 }), /returned .*to the bank at the ranch/);
  assert.match(text({ type: 'ranch_picked', player: 1, resource: 2 }), /took a .*from the ranch/);
  assert.match(text({ type: 'ranch_blocked', hex: 0 }), /The robber is on the ranch: no swaps/);
  assert.match(text({ type: 'mist_lifted', player: 1, hex: 0, terrain: 'ranch', card: null }), /turned over a ranch/);
  assert.doesNotMatch(text({ type: 'mist_lifted', player: 1, hex: 0, terrain: 'ranch', card: null }), /nothing there/);
});

