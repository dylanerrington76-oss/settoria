import { useEffect, useState } from 'react';
import { useIsPhone } from './Mobile';
import { DEFAULT_SETTINGS, FRIENDLY_ROBBER_MAX_VP, SPEED_ROLL_SECS, type Settings } from './types';

type NumKey = { [K in keyof Settings]: Settings[K] extends number ? K : never }[keyof Settings];

interface NumSpec {
  kind: 'num';
  key: NumKey;
  label: string;
  hint?: string;
  /** Printed after the custom value ("points", ":1"...). */
  unit?: string;
  /** Limits; must match `Settings::validate` in src/game.rs. */
  min: number;
  max: number;
  /** Text of the "standard" button and of the value elsewhere. Defaults to the number. */
  show?: (n: number) => string;
  /** Text of the standard button when it isn't just the number. */
  standardLabel?: string;
  /** The row only matters (and is only shown) while this holds, e.g. the cap of a limit that is switched off. */
  when?: (s: Settings) => boolean;
}

interface ToggleSpec {
  kind: 'toggle';
  key: 'friendly_robber' | 'bridges' | 'variable_discard' | 'alchemist' | 'variable_speed';
  label: string;
  hint?: string;
  when?: (s: Settings) => boolean;
}

type Spec = NumSpec | ToggleSpec;

const plural = (n: number, one: string, many = one + 's') => `${n} ${n === 1 ? one : many}`;

/** The settings, grouped by what they affect. */
const GROUPS: { title: string; items: Spec[] }[] = [
  {
    title: 'Winning',
    items: [
      { kind: 'num', key: 'points_to_win', label: 'Points to win', unit: 'points', min: 3, max: 99},
    ],
  },
  {
    title: 'Points',
    items: [
      { kind: 'num', key: 'settlement_points', label: 'Settlement points', unit: 'points', min: 0, max: 10 },
      { kind: 'num', key: 'city_points', label: 'City points', unit: 'points', min: 0, max: 10},
      { kind: 'num', key: 'longest_road_points', label: 'Longest Road points', unit: 'points', min: 0, max: 15 },
      { kind: 'num', key: 'largest_army_points', label: 'Largest Army points', unit: 'points', min: 0, max: 15 },
      {
        kind: 'num',
        key: 'vp_card_points',
        label: 'Victory Point cards',
        unit: 'points each',
        min: 0,
        max: 10,
        standardLabel: 'Standard',
        hint: 'Standard: 1 point per card. Custom: points each card is worth.',
      },
    ],
  },
  {
    title: 'Awards',
    items: [
      { kind: 'num', key: 'longest_road_min', label: 'Longest Road minimum', unit: 'roads', min: 2, max: 20, hint: 'Fewest roads in a row that can hold it.' },
      { kind: 'num', key: 'largest_army_min', label: 'Largest Army minimum', unit: 'knights', min: 1, max: 20, hint: 'Fewest knights played that can hold it.' },
    ],
  },
  {
    title: 'Pieces and supply',
    items: [
      { kind: 'num', key: 'max_roads', label: 'Max roads', unit: 'roads', min: 1, max: 50, hint: 'Per player. Bridges count too.' },
      { kind: 'num', key: 'max_settlements', label: 'Max settlements', unit: 'settlements', min: 1, max: 20, hint: 'Per player.' },
      { kind: 'num', key: 'max_cities', label: 'Max cities', unit: 'cities', min: 0, max: 20, hint: 'Per player.' },
      { kind: 'num', key: 'dev_cards', label: 'Total development cards', unit: 'cards', min: 0, max: 60, hint: 'Same mix of cards as standard, scaled to this size.' },
      { kind: 'num', key: 'resource_max', label: 'Max of each resource', unit: 'cards', min: 1, max: 99, hint: 'How many of each resource the bank holds.' },
    ],
  },
  {
    title: 'Bridges',
    items: [
      {
        kind: 'toggle',
        key: 'bridges',
        label: 'Bridges',
        hint: 'Build a road over a narrow stretch of water between two land corners, for 1 brick, 1 lumber and 1 ore. It uses a road piece and counts as one road for Longest Road',
      },
    ],
  },
  {
    title: 'Development cards',
    items: [
      {
        kind: 'toggle',
        key: 'alchemist',
        label: 'Alchemist card',
        hint: 'Adds 2 Alchemists to a 25-card deck (12 knights instead of 14). Play one at the start of your turn, before rolling, to choose what each die shows. Not used in Speed mode.',
      },
    ],
  },
  {
    title: 'Setup',
    items: [
      {
        kind: 'num',
        key: 'starting_settlements',
        label: 'Starting settlements',
        unit: 'settlements',
        min: 1,
        max: 8,
      },
    ],
  },
  {
    title: 'Speed mode',
    items: [
      {
        kind: 'toggle',
        key: 'variable_speed',
        label: 'Variable roll timer',
        hint: `The time between rolls starts at ${SPEED_ROLL_SECS} seconds and grows by 1 second every few rolls of the dice, up to a cap.`,
        when: (s) => s.speed,
      },
      {
        kind: 'num',
        key: 'speed_step_rolls',
        label: 'Rolls per increase',
        unit: 'rolls',
        min: 1,
        max: 99,
        when: (s) => s.speed && s.variable_speed,
      },
      {
        kind: 'num',
        key: 'speed_roll_cap_secs',
        label: 'Roll timer cap',
        unit: 'seconds',
        min: SPEED_ROLL_SECS,
        max: 99,
        show: (n) => `${n}s`,
        hint: `The longest the time between rolls can get (at least ${SPEED_ROLL_SECS}).`,
        when: (s) => s.speed && s.variable_speed,
      },
    ],
  },
  {
    title: 'Robber and trading',
    items: [
      { kind: 'num', key: 'discard_limit', label: 'Card discard limit', unit: 'cards', min: 1, max: 50},
      {
        kind: 'toggle',
        key: 'variable_discard',
        label: 'Variable discard limit',
        hint: 'The discard limit starts at the setting above and rises by 1 every few rolls of the dice, up to a cap.',
      },
      {
        kind: 'num',
        key: 'discard_step_rolls',
        label: 'Rolls per increase',
        unit: 'rolls',
        min: 1,
        max: 99,
        when: (s) => s.variable_discard,
      },
      {
        kind: 'num',
        key: 'discard_limit_cap',
        label: 'Discard limit cap',
        unit: 'cards',
        min: 1,
        max: 50,
        when: (s) => s.variable_discard,
      },
      {
        kind: 'toggle',
        key: 'friendly_robber',
        label: 'Friendly Robber',
        hint: `The robber can't go on a hex next to a player with ${FRIENDLY_ROBBER_MAX_VP} points or fewer.`,
      },
      {
        kind: 'num',
        key: 'bank_ratio',
        label: 'Bank trade ratio',
        unit: ': 1',
        min: 1,
        max: 8,
        show: (n) => `${n}:1`,
        hint: 'Standard resource-to-bank trade ratio. Harbours still give 3:1 and 2:1.',
      },
    ],
  },
];

const ALL: Spec[] = GROUPS.flatMap((g) => g.items);

/** Whether a rule is relevant under these settings (the cap of a limit that isn't variable is not). */
const visible = (sp: Spec, s: Settings): boolean => !sp.when || sp.when(s);

/** Allowed range for a number setting, given the others (e.g. every starting settlement needs a road). */
function limits(spec: NumSpec, s: Settings): [number, number] {
  switch (spec.key) {
    case 'starting_settlements':
      return [spec.min, Math.min(spec.max, s.max_roads, s.max_settlements)];
    case 'max_roads':
    case 'max_settlements':
      return [Math.max(spec.min, s.starting_settlements), spec.max];
    // A rising limit can't start above the cap it rises to (`Settings::validate`).
    case 'discard_limit':
      return [spec.min, s.variable_discard ? Math.min(spec.max, s.discard_limit_cap) : spec.max];
    case 'discard_limit_cap':
      return [Math.max(spec.min, s.discard_limit), spec.max];
    default:
      return [spec.min, spec.max];
  }
}

const shown = (spec: NumSpec, n: number): string => (spec.show ? spec.show(n) : String(n));

/** What changes if the rules go from `from` to `to`, as one short phrase per rule, in the order the rules
 *  panel lists them ("Points to win 12", "Friendly robber on"). Empty if they are the same. */
export function settingsDifferences(from: Settings, to: Settings): string[] {
  return ALL.filter((sp) => visible(sp, to) && from[sp.key] !== to[sp.key]).map((sp) =>
    sp.kind === 'toggle' ? `${sp.label} ${to[sp.key] ? 'on' : 'off'}` : `${sp.label} ${shown(sp, to[sp.key])}`,
  );
}

/** How many settings differ from the standard. */
export function changedCount(s: Settings): number {
  return ALL.filter((sp) => visible(sp, s) && s[sp.key] !== DEFAULT_SETTINGS[sp.key]).length;
}

/** Label and value for every setting, for showing the rules of a running game. */
export function settingsRows(s: Settings): { label: string; value: string; changed: boolean }[] {
  return ALL.filter((sp) => visible(sp, s)).map((sp) => ({
    label: sp.label,
    value: sp.kind === 'toggle' ? (s[sp.key] ? 'On' : 'Off') : shown(sp, s[sp.key]),
    changed: s[sp.key] !== DEFAULT_SETTINGS[sp.key],
  }));
}

/* ------------------------------------------------------------------ */

function Stepper({
  label,
  value,
  min,
  max,
  unit,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  onCommit: (n: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  // Follow the server: after a change (or a refusal) show the real value again.
  useEffect(() => setDraft(String(value)), [value]);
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

function NumberRow({ spec, s, onChange }: { spec: NumSpec; s: Settings; onChange: (patch: Partial<Settings>) => void }) {
  const value = s[spec.key];
  const std = DEFAULT_SETTINGS[spec.key];
  const [min, max] = limits(spec, s);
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
      <div className="srow-text">
        <span className="srow-label">{spec.label}</span>
        {spec.hint && <small className="muted">{spec.hint}</small>}
      </div>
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
        {custom && <Stepper label={spec.label} value={value} min={min} max={max} unit={spec.unit} onCommit={(n) => onChange({ [spec.key]: n })} />}
      </div>
    </div>
  );
}

function ToggleRow({ spec, s, onChange }: { spec: ToggleSpec; s: Settings; onChange: (patch: Partial<Settings>) => void }) {
  const on = s[spec.key];
  const name = `setting-${spec.key}`;
  return (
    <div className={'srow' + (on ? ' changed' : '')}>
      <div className="srow-text">
        <span className="srow-label">{spec.label}</span>
        {spec.hint && <small className="muted">{spec.hint}</small>}
      </div>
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

/**
 * Every game rule the host can set. Everyone sees the current values; only the host
 * can change them. Each change is sent to the server, which checks it and sends the
 * result back to the whole lobby.
 */
export function GameSettingsPanel({
  settings,
  host,
  onChange,
  onReset,
}: {
  settings: Settings;
  host: boolean;
  onChange: (patch: Partial<Settings>) => void;
  onReset: () => void;
}) {
  const n = changedCount(settings);
  // On a phone the list of rules is long, so it folds away behind its title (closed to start with); the summary line stays.
  // Everywhere else it is always open and has no button.
  const phone = useIsPhone();
  const [open, setOpen] = useState(false);
  const collapsed = phone && !open;
  return (
    <fieldset className="game-settings" disabled={!host}>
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
          <button type="button" className="small" disabled={n === 0} onClick={onReset}>
            Reset to standard
          </button>
        )}
      </div>
      <div id="gs-body" hidden={collapsed}>
        {GROUPS.filter((g) => g.items.some((sp) => visible(sp, settings))).map((g) => (
          <section key={g.title} className="gs-group" aria-label={g.title}>
            <h3>{g.title}</h3>
            {g.items.filter((sp) => visible(sp, settings)).map((sp) =>
              sp.kind === 'num' ? (
                <NumberRow key={sp.key} spec={sp} s={settings} onChange={onChange} />
              ) : (
                <ToggleRow key={sp.key} spec={sp} s={settings} onChange={onChange} />
              ),
            )}
          </section>
        ))}
      </div>
    </fieldset>
  );
}
