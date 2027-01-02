import { useEffect, useMemo, useRef, useState, type DragEvent } from 'react';
import { InfoHint } from './InfoHint';
import { useIsPhone } from './Mobile';
import { MAX_SETTINGS_BYTES, parseSettingsFile, randomSettings } from './settingsFile';
import { FRIENDLY_ROBBER_MAX_VP, HARBOURMASTER_MIN, HARBOURMASTER_POINTS, SPECIAL_BUILD_MIN_PLAYERS, SPEED_ROLL_SECS, SWITCH_DEFAULTS, WALL_POINTS, type NumKey, type SettingSpec, type Settings, type SwitchKey } from './types';

/*
 * What the server tells us about each number (`SettingSpec`: key, label, default, range and group) is the only place those
 * are written down. This file adds only how a rule is shown: units, hints, when it matters, and where the on/off rules sit.
 * The rules that relate one number to another are not checked here either: a value the server refuses comes back as its
 * message (the toast) and the form returns to the values that stand.
 */

/** How a number is shown. */
interface NumLook {
  /** Printed after the custom value ("points", ":1"...). */
  unit?: string;
  hint?: string | ((sp: SettingSpec) => string);
  /** Text of the "standard" button and of the value elsewhere. Defaults to the number. */
  show?: (n: number) => string;
  /** Text of the standard button when it isn't just the number. */
  standardLabel?: string;
  /** The row only matters (and is only shown) while this holds, e.g. the cap of a limit that is switched off. */
  when?: (s: Settings) => boolean;
}

const NUM_LOOK: Partial<Record<NumKey, NumLook>> = {
  points_to_win: { unit: 'points' },
  settlement_points: { unit: 'points' },
  city_points: { unit: 'points' },
  longest_road_points: { unit: 'points' },
  largest_army_points: { unit: 'points' },
  vp_card_points: {
    unit: 'points each',
    standardLabel: 'Standard',
    hint: (sp) => `Standard: ${sp.default} point${sp.default === 1 ? '' : 's'} per card. Custom: points each card is worth.`,
  },
  longest_road_min: { unit: 'roads' },
  largest_army_min: { unit: 'knights' },
  max_roads: { unit: 'roads', hint: 'Per player. Bridges count too.' },
  max_settlements: { unit: 'settlements', hint: 'Per player.' },
  max_cities: { unit: 'cities', hint: 'Per player.' },
  max_city_walls: { unit: 'walls', hint: 'Per player.', when: (s) => s.city_walls },
  dev_cards: { unit: 'cards', hint: 'Same mix of cards as standard, scaled to this size.' },
  resource_max: { unit: 'cards', hint: 'How many of each resource the bank holds.' },
  starting_settlements: { unit: 'settlements' },
  starting_cities: { unit: 'cities', hint: 'Placed after starting settlements.' },
  speed_step_rolls: { unit: 'rolls', when: (s) => s.speed && s.variable_speed },
  speed_roll_cap_secs: {
    unit: 'seconds',
    show: (n) => `${n}s`,
    hint: (sp) => `The longest the time between rolls can get (at least ${sp.min}).`,
    when: (s) => s.speed && s.variable_speed,
  },
  discard_limit: { unit: 'cards' },
  discard_step_rolls: { unit: 'rolls', when: (s) => s.variable_discard },
  discard_limit_cap: { unit: 'cards', when: (s) => s.variable_discard },
  bank_ratio: { unit: ': 1', show: (n) => `${n}:1` },
};

type NumRow = NumLook & Omit<SettingSpec, 'key'> & { kind: 'num'; key: NumKey; hint?: string };

/** An on/off rule. Switches are not in the server's table: each has a default in `SWITCH_DEFAULTS`, and needs no range. */
interface ToggleRow {
  kind: 'toggle';
  key: SwitchKey;
  label: string;
  hint?: string;
  /** The heading it is listed under. */
  group: string;
  /** It is listed right after this number; without one, first in its group. */
  after?: NumKey;
  when?: (s: Settings) => boolean;
}

type Row = NumRow | ToggleRow;

const TOGGLES: ToggleRow[] = [
  {
    kind: 'toggle',
    key: 'bridges',
    group: 'Bridges',
    label: 'Bridges',
    hint: 'Build a road over a narrow stretch of water between two land corners, for 1 brick, 1 lumber and 1 ore. It uses a road piece and counts as one road for Longest Road',
  },
  {
    kind: 'toggle',
    key: 'city_walls',
    group: 'Pieces and supply',
    after: 'max_cities',
    label: 'City walls',
    hint: `Wall a city for 1 brick, 1 lumber, 1 ore, 1 grain and 1 wool. A walled city is unaffected by the robber and worth ${WALL_POINTS} point.`,
  },
  {
    kind: 'toggle',
    key: 'harbourmaster',
    group: 'Awards',
    after: 'largest_army_min',
    label: 'Harbourmaster',
    hint: `A settlement on a harbour is 1 harbour point and a city 2. The first player to reach ${HARBOURMASTER_MIN} takes the Harbourmaster card, worth ${HARBOURMASTER_POINTS} points, and anyone with more harbour points than its holder takes it from them.`,
  },
  {
    kind: 'toggle',
    key: 'alchemist',
    group: 'Development cards',
    label: 'Alchemist card',
    hint: 'Adds 2 Alchemists cards. Play one at the start of your turn, before rolling, to choose what each die shows.',
  },
  {
    kind: 'toggle',
    key: 'special_build',
    group: 'Special Build Phase',
    label: `Special Build Phase (${SPECIAL_BUILD_MIN_PLAYERS}+ players)`,
    hint: `Only with ${SPECIAL_BUILD_MIN_PLAYERS} or more players. After each turn, every other player in turn order gets a timed mini-turn to build or buy a development card with the cards in their hand: 15 seconds on Very Fast, 20 on Fast, 30 on Normal, 45 on Slow. No trading and no development cards played. Reaching the points to win counts only on your own regular turn.`,
    when: (s) => !s.speed,
  },
  {
    kind: 'toggle',
    key: 'speed',
    group: 'Speed mode',
    label: 'Speed',
    hint: `No turns and no turn timer: the server rolls the dice every ${SPEED_ROLL_SECS} seconds, and everyone can build and trade at any time.`,
  },
  {
    kind: 'toggle',
    key: 'variable_speed',
    group: 'Speed mode',
    label: 'Variable roll timer',
    hint: `The time between rolls starts at ${SPEED_ROLL_SECS} seconds and grows by 1 second every few rolls of the dice, up to a cap.`,
    when: (s) => s.speed,
  },
  {
    kind: 'toggle',
    key: 'variable_discard',
    group: 'Robber and trading',
    after: 'discard_limit',
    label: 'Variable discard limit',
    hint: 'The discard limit starts at the setting above and rises by 1 every few rolls of the dice, up to a cap.',
  },
  {
    kind: 'toggle',
    key: 'friendly_robber',
    group: 'Robber and trading',
    after: 'discard_limit_cap',
    label: 'Friendly Robber',
    hint: `The robber can't go on a hex next to a player with ${FRIENDLY_ROBBER_MAX_VP} points or fewer.`,
  },
];

/** The order of the headings. A heading the server adds that isn't listed here comes after these, in the server's order. */
const GROUP_ORDER = ['Winning', 'Points', 'Awards', 'Pieces and supply', 'Bridges', 'Development cards', 'Setup', 'Special Build Phase', 'Speed mode', 'Robber and trading'];

function numRow(sp: SettingSpec): NumRow {
  const look = NUM_LOOK[sp.key] ?? {};
  return { ...look, ...sp, kind: 'num', hint: typeof look.hint === 'function' ? look.hint(sp) : look.hint };
}

interface Group {
  title: string;
  items: Row[];
}

/** The settings, grouped by what they affect: the server's numbers, with the on/off rules among them. */
export function layout(specs: readonly SettingSpec[]): Group[] {
  const titles = [...GROUP_ORDER];
  for (const sp of specs) if (!titles.includes(sp.group)) titles.push(sp.group);
  return titles
    .map((title) => {
      const nums = specs.filter((sp) => sp.group === title);
      const toggles = TOGGLES.filter((t) => t.group === title);
      const items: Row[] = toggles.filter((t) => !t.after);
      for (const sp of nums) {
        items.push(numRow(sp));
        items.push(...toggles.filter((t) => t.after === sp.key));
      }
      // (A switch placed after a number that the server doesn't list is still shown.)
      items.push(...toggles.filter((t) => t.after && !nums.some((sp) => sp.key === t.after)));
      return { title, items };
    })
    .filter((g) => g.items.length > 0);
}

const rowsOf = (specs: readonly SettingSpec[]): Row[] => layout(specs).flatMap((g) => g.items);

/** Whether a rule is relevant under these settings. */
const visible = (r: Row, s: Settings): boolean => !r.when || r.when(s);

/** Whether the rule is not at its standard value: a number at its default in the server's table, a switch at its default in `SWITCH_DEFAULTS`. */
const changed = (r: Row, s: Settings): boolean => (r.kind === 'toggle' ? s[r.key] !== SWITCH_DEFAULTS[r.key] : s[r.key] !== r.default);

const shown = (r: NumRow, n: number): string => (r.show ? r.show(n) : String(n));

/** What changes if the rules go from `from` to `to`, as one short phrase per rule, in the order the rules
 *  panel lists them ("Points to win 12", "Friendly robber on"). Empty if they are the same. */
export function settingsDifferences(from: Settings, to: Settings, specs: readonly SettingSpec[]): string[] {
  return rowsOf(specs)
    .filter((r) => visible(r, to) && from[r.key] !== to[r.key])
    .map((r) => (r.kind === 'toggle' ? `${r.label} ${to[r.key] ? 'on' : 'off'}` : `${r.label} ${shown(r, to[r.key])}`));
}

/** How many settings differ from the standard. */
export function changedCount(s: Settings, specs: readonly SettingSpec[]): number {
  return rowsOf(specs).filter((r) => visible(r, s) && changed(r, s)).length;
}

/** Label and value for every setting, for showing the rules of a running game. */
export function settingsRows(s: Settings, specs: readonly SettingSpec[]): { label: string; value: string; changed: boolean }[] {
  return rowsOf(specs)
    .filter((r) => visible(r, s))
    .map((r) => ({
      label: r.label,
      value: r.kind === 'toggle' ? (s[r.key] ? 'On' : 'Off') : shown(r, s[r.key]),
      changed: changed(r, s),
    }));
}

const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`;

/* ------------------------------------------------------------------ */

function Stepper({
  label,
  value,
  min,
  max,
  unit,
  sync,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  /** The settings as last sent by the server: a new one means the server has answered, so the field shows the real value again, whether the change was made or refused. */
  sync: Settings;
  onCommit: (n: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  // Follow the server: after a change (or a refusal) show the real value again.
  useEffect(() => setDraft(String(value)), [value, sync]);
  const commit = () => {
    if (draft.trim() === '') return setDraft(String(value));
    const n = Math.min(max, Math.max(min, Math.round(Number(draft))));
    setDraft(String(n));
    if (n !== value) onCommit(n);
  };
  return (
    <div className="stepper">
      <button type="button" aria-label={`Decrease ${label}`} disabled={value <= min} onClick={() => onCommit(value - 1)}>
        −
      </button>
      <input
        type="text"
        inputMode="numeric"
        autoComplete="off"
        aria-label={`${label}, custom value (${min} to ${max})`}
        value={draft}
        onChange={(e) => setDraft(e.target.value.replace(/\D/g, '').slice(0, 2))}
        onBlur={commit}
        onKeyDown={(e) => e.key === 'Enter' && (e.currentTarget.blur(), e.preventDefault())}
      />
      <button type="button" aria-label={`Increase ${label}`} disabled={value >= max} onClick={() => onCommit(value + 1)}>
        +
      </button>
      {unit && <span className="unit">{unit}</span>}
    </div>
  );
}

function Choice({ name, label, on, onPick, children }: { name: string; label: string; on: boolean; onPick: () => void; children: string }) {
  return (
    <label className={'segment' + (on ? ' on' : '')}>
      <input type="radio" name={name} value={label} checked={on} onChange={onPick} />
      <span className="seg-name">{children}</span>
    </label>
  );
}

/** A rule's name, with its hint behind an "i" button. */
function RowLabel({ spec }: { spec: Row }) {
  return (
    <div className="srow-text">
      <span className="srow-label">
        {spec.label}
        {spec.hint && <InfoHint label={spec.label} text={spec.hint} />}
      </span>
    </div>
  );
}

function NumberRow({ spec, s, onChange }: { spec: NumRow; s: Settings; onChange: (patch: Partial<Settings>) => void }) {
  const value = s[spec.key];
  const std = spec.default;
  const { min, max } = spec;
  // "Custom" is chosen by clicking it, or implied by a non-standard value. Once on, it stays
  // on while stepping (even back through the standard value) until Standard is clicked.
  const [forced, setForced] = useState(false);
  useEffect(() => {
    if (value !== std) setForced(true);
  }, [value, std]);
  const custom = forced || value !== std;
  const name = `setting-${spec.key}`;
  return (
    <div className={'srow' + (value !== std ? ' changed' : '')}>
      <RowLabel spec={spec} />
      <div className="srow-ctl">
        <div className="segments two" role="radiogroup" aria-label={spec.label}>
          <Choice
            name={name}
            label="standard"
            on={!custom}
            onPick={() => {
              setForced(false);
              if (value !== std) onChange({ [spec.key]: std });
            }}
          >
            {spec.standardLabel ?? shown(spec, std)}
          </Choice>
          <Choice name={name} label="custom" on={custom} onPick={() => setForced(true)}>
            Custom
          </Choice>
        </div>
        {custom && <Stepper label={spec.label} value={value} min={min} max={max} unit={spec.unit} sync={s} onCommit={(n) => onChange({ [spec.key]: n })} />}
      </div>
    </div>
  );
}

function ToggleRowView({ spec, s, onChange }: { spec: ToggleRow; s: Settings; onChange: (patch: Partial<Settings>) => void }) {
  const on = s[spec.key];
  const name = `setting-${spec.key}`;
  return (
    <div className={'srow' + (on ? ' changed' : '')}>
      <RowLabel spec={spec} />
      <div className="srow-ctl">
        <div className="segments two" role="radiogroup" aria-label={spec.label}>
          <Choice name={name} label="off" on={!on} onPick={() => onChange({ [spec.key]: false })}>
            Off
          </Choice>
          <Choice name={name} label="on" on={on} onPick={() => onChange({ [spec.key]: true })}>
            On
          </Choice>
        </div>
      </div>
    </div>
  );
}

/** What came of the settings file the host just chose. */
type FileReport = { file: string } & ({ patch: Partial<Settings> } | { issues: string[] });

/** How many of a file's problems are written out before "and N more". */
const SHOWN_ISSUES = 6;

function SettingsFileReport({ report, settings, onClose }: { report: FileReport; settings: Settings; onClose: () => void }) {
  // A file is only reported as applied while the rules match it. One the server refuses (two settings that don't go
  // together) never does: the server's own message says why.
  if ('patch' in report && !(Object.keys(report.patch) as (keyof Settings)[]).every((k) => report.patch[k] === settings[k])) return null;
  return (
    <div className="upload-report" role="status">
      <ul>
        {'patch' in report ? (
          <li>
            <span aria-hidden="true">✓ </span>Rules from <b>{report.file}</b> applied.
          </li>
        ) : (
          <li className="bad">
            <span aria-hidden="true">✗ </span>
            <b>{report.file}</b> was not applied:
            <ul className="note">
              {report.issues.slice(0, SHOWN_ISSUES).map((w, i) => (
                <li key={i}>{w}</li>
              ))}
              {report.issues.length > SHOWN_ISSUES && <li>…and {report.issues.length - SHOWN_ISSUES} more.</li>}
            </ul>
          </li>
        )}
      </ul>
      <button type="button" className="small" onClick={onClose}>
        Dismiss
      </button>
    </div>
  );
}

/**
 * Every game rule the host can set. Everyone sees the current values; only the host
 * can change them. Each change is sent to the server, which checks it and sends the
 * result back to the whole lobby. The host can also take the rules from a JSON file
 * (picked or dropped on the panel) or draw them at random.
 */
export function GameSettingsPanel({
  settings,
  specs,
  host,
  players,
  onChange,
  onReset,
}: {
  settings: Settings;
  /** The numeric settings as the server describes them (`setting_specs`). */
  specs: readonly SettingSpec[];
  host: boolean;
  /** How many are seated, so that random rules can be started with. */
  players: number;
  onChange: (patch: Partial<Settings>) => void;
  onReset: () => void;
}) {
  const n = changedCount(settings, specs);
  const groups = useMemo(() => layout(specs), [specs]);
  // On a phone the list of rules is long, so it folds away behind its title (closed to start with); the summary line stays.
  // Everywhere else it is always open and has no button.
  const phone = useIsPhone();
  const [open, setOpen] = useState(false);
  const collapsed = phone && !open;
  const [report, setReport] = useState<FileReport | null>(null);
  const [dragging, setDragging] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const load = async (picked: File) => {
    if (!host) return;
    setReport(null);
    const refuse = (issue: string) => setReport({ file: picked.name, issues: [issue] });
    if (picked.size > MAX_SETTINGS_BYTES) return refuse(`The file is too big: the limit is ${MAX_SETTINGS_BYTES / 1024} KB.`);
    let text: string;
    try {
      text = await picked.text();
    } catch {
      return refuse('The file could not be read.');
    }
    const result = parseSettingsFile(text, specs);
    if (!result.ok) return setReport({ file: picked.name, issues: result.issues });
    setReport({ file: picked.name, patch: result.patch });
    onChange(result.patch);
  };
  const carriesFiles = (e: DragEvent) => Array.from(e.dataTransfer.types).includes('Files');
  return (
    <fieldset
      className={'game-settings' + (dragging ? ' dropping' : '')}
      disabled={!host}
      onDragOver={
        host
          ? (e) => {
              if (!carriesFiles(e)) return;
              e.preventDefault();
              setDragging(true);
            }
          : undefined
      }
      onDragLeave={host ? (e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setDragging(false) : undefined}
      onDrop={
        host
          ? (e) => {
              if (!carriesFiles(e)) return;
              e.preventDefault();
              setDragging(false);
              const [first] = Array.from(e.dataTransfer.files);
              if (first) void load(first);
            }
          : undefined
      }
    >
      <legend>
        {phone ? (
          // A button in the first legend of a disabled fieldset stays usable, so players who are not the host can still open it.
          <button type="button" className={'gs-toggle' + (collapsed ? '' : ' open')} aria-expanded={!collapsed} aria-controls="gs-body" onClick={() => setOpen(!open)}>
            <span>Game rules</span>
            <span className="gs-chev" aria-hidden="true" />
          </button>
        ) : (
          'Game rules'
        )}
      </legend>
      <div className="gs-head">
        <span className="muted">
          {n === 0 ? 'Standard rules' : plural(n, 'rule') + ' changed from standard'}
          {!host && ' · only the host can change these'}
        </span>
        {host && (
          <div className="gs-actions">
            <input
              ref={picker}
              type="file"
              accept=".json,application/json"
              hidden
              aria-label="Settings file"
              onChange={(e) => {
                const file = e.target.files?.[0];
                e.target.value = ''; // so choosing the same file again (after fixing it) still counts
                if (file) void load(file);
              }}
            />
            <button type="button" className="small" onClick={() => picker.current?.click()}>
              Upload settings…
            </button>
            <button
              type="button"
              className="small"
              title="Draw every rule at random (the turn timer and map stay as they are)"
              onClick={() => {
                setReport(null);
                onChange(randomSettings(specs, players));
              }}
            >
              Randomize
            </button>
            <button type="button" className="small" disabled={n === 0} onClick={onReset}>
              Reset to standard
            </button>
          </div>
        )}
      </div>
      {report && <SettingsFileReport report={report} settings={settings} onClose={() => setReport(null)} />}
      <div id="gs-body" hidden={collapsed}>
        {groups.filter((g) => g.items.some((sp) => visible(sp, settings))).map((g) => (
          <section key={g.title} className="gs-group" aria-label={g.title}>
            <h3>{g.title}</h3>
            {g.items.filter((sp) => visible(sp, settings)).map((sp) =>
              sp.kind === 'num' ? (
                <NumberRow key={sp.key} spec={sp} s={settings} onChange={onChange} />
              ) : (
                <ToggleRowView key={sp.key} spec={sp} s={settings} onChange={onChange} />
              ),
            )}
          </section>
        ))}
      </div>
    </fieldset>
  );
}
