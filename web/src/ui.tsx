import { createContext, CSSProperties, Fragment, ReactNode, useContext, useEffect, useRef, useState } from 'react';
import {
  AnchorIcon,
  Avatar,
  BankIcon,
  Chevron,
  CheckIcon,
  CountCard,
  DiscardArrow,
  DieFace,
  KnightsIcon,
  GemIcon,
  MiniCard,
  PersonIcon,
  PieceIcon,
  Ribbon,
  RoadLenIcon,
  RES_ORDER,
} from './art';
import { isOpenTable } from './legal';
import { seenBoard } from './mist';
import { useCountdown } from './useCountdown';
import {
  bump,
  COST_BRIDGE,
  COST_CITY,
  COST_DEV,
  COST_ROAD,
  COST_SETTLEMENT,
  COST_WALL,
  WALL_POINTS,
  bankRateDeal,
  covers,
  devHelp,
  DEV_NAMES,
  DEV_ALCHEMIST,
  DEV_VICTORY_POINT,
  friendlyRobberMaxVp,
  HARBOURMASTER_MIN,
  HARBOURMASTER_POINTS,
  ClockKind,
  GameView,
  lightTextColor,
  LogEvent,
  MAX_OPEN_TRADES,
  textColor,
  Res,
  RES_IDX,
  RES_NAMES,
  SettingSpec,
  Settings,
  SPEED_ROLL_SECS,
  Terrain,
  TIMER_MODES,
  total,
  Trade,
} from './types';
import { THEME_PREFS, useThemePref } from './theme';
import { changedCount, settingsRows } from './GameSettings';
import { formatPostgame, postgamePercent } from './postgame';
import { seenTerrain } from './mist';
import { terrainSpec, terrainSpecs } from './terrainSpecs';

/** Small color swatch; with no color it is an empty outline (an open seat). */
export function Chip({ color, name }: { color?: string; name?: string }) {
  return <span className={'chip' + (color ? '' : ' empty')} style={color ? { background: color } : undefined} title={name} aria-hidden="true" />;
}

/** A compact bundle of cards, e.g. [brick] [lumber] x2 */
export function Bundle({ r }: { r: Res }) {
  const parts = RES_ORDER.filter((i) => r[i] > 0);
  if (parts.length === 0) return <span className="muted">nothing</span>;
  return (
    <span className="bundle">
      {parts.map((i) => (
        <span key={i} className="bundle-item" title={RES_NAMES[i]}>
          <MiniCard res={i} />
          {r[i] > 1 && <b>×{r[i]}</b>}
        </span>
      ))}
    </span>
  );
}

/** `above` is shown over the title (the game-over dialog's Results / Stats tabs). */
export function Modal({ title, above, children, onClose }: { title: string; above?: ReactNode; children: ReactNode; onClose?: () => void }) {
  useEffect(() => {
    if (!onClose) return;
    const h = (e: KeyboardEvent) => e.key === 'Escape' && onClose();
    window.addEventListener('keydown', h);
    return () => window.removeEventListener('keydown', h);
  }, [onClose]);
  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose?.()}>
      <div className="modal" role="dialog" aria-modal="true" aria-label={title}>
        {above}
        <h2>{title}</h2>
        {children}
      </div>
    </div>
  );
}

/** +/- counters for choosing a bundle of cards. */
export function CardPicker({ value, onChange, max }: { value: Res; onChange: (r: Res) => void; max?: Res }) {
  return (
    <div className="picker">
      {RES_ORDER.map((i) => {
        const cap = max ? max[i] : 9;
        return (
          <div key={i} className="picker-col">
            <MiniCard res={i} />
            <div className="picker-name">{RES_NAMES[i]}</div>
            <button className="step" aria-label={`more ${RES_NAMES[i]}`} disabled={value[i] >= cap} onClick={() => onChange(bump(value, i, 1))}>
              +
            </button>
            <div className="picker-n">{value[i]}</div>
            <button className="step" aria-label={`fewer ${RES_NAMES[i]}`} disabled={value[i] <= 0} onClick={() => onChange(bump(value, i, -1))}>
              −
            </button>
          </div>
        );
      })}
    </div>
  );
}

export function ResourceButtons({
  selected,
  onPick,
  disabled,
  label,
}: {
  selected: number | null;
  onPick: (i: number) => void;
  disabled?: (i: number) => boolean;
  label?: (i: number) => string;
}) {
  return (
    <div className="res-buttons">
      {RES_ORDER.map((i) => (
        <button key={i} className={'res-btn' + (selected === i ? ' on' : '')} disabled={disabled?.(i)} onClick={() => onPick(i)}>
          <MiniCard res={i} />
          <span>{RES_NAMES[i]}</span>
          {label && <small>{label(i)}</small>}
        </button>
      ))}
    </div>
  );
}

/** Where the pick under way is being made, as the status lines name it. */
export function pickPlace(v: GameView): 'volcano' | 'gold field' | 'ranch' {
  const terrain = v.volcano && seenTerrain(v.board, v.revealed, v.volcano.hex);
  return terrain === 'ranch' ? 'ranch' : terrain === 'gold' ? 'gold field' : 'volcano';
}

/* ------------------------------------------------------------------ */
/* Volcano, gold and ranch: resource pick                               */
/* ------------------------------------------------------------------ */

/**
 * Shown over the board while a volcano's (a gold field's, or a ranch's) players pick their cards, one player at a time.
 * The player whose pick it is gets the five resource buttons (a resource the bank has run out of is disabled);
 * everybody else sees who is choosing.
 */
export function VolcanoBar({ v, onPick }: { v: GameView; onPick: (res: number) => void }) {
  const vol = v.volcano;
  if (!vol) return null;
  const mine = vol.player === v.you;
  const who = v.players[vol.player];
  const terrain = seenTerrain(v.board, v.revealed, vol.hex);
  if (terrain === 'ranch') {
    return (
      <section className="volcano-bar ranch" aria-label="Ranch" aria-live="polite">
        <h2>
          <span aria-hidden="true">🐑</span>{' '}
          {mine ? 'Ranch! Your sheep went back to the bank. Pick a resource' : `${who.name} is picking a resource at the ranch`}
          {vol.left > 1 && <small> ({vol.left} cards left to pick)</small>}
        </h2>
        {mine && <ResourceButtons selected={null} onPick={onPick} disabled={(i) => v.bank[i] === 0} label={(i) => `${v.bank[i]} in bank`} />}
      </section>
    );
  }
  const gold = terrain === 'gold';
  const place = gold ? 'a gold field' : 'a volcano';
  const lastPlaced = [...v.log].reverse().find((e) => (e.type === 'placed_city' || e.type === 'placed_settlement') && e.player === vol.player);
  const setupPiece = lastPlaced?.type === 'placed_city' ? 'city' : 'settlement';
  return (
    <section className={gold ? 'volcano-bar gold' : 'volcano-bar'} aria-label={gold ? 'Gold' : 'Volcano'} aria-live="polite">
      <h2>
        <span aria-hidden="true">{gold ? '🪙' : '🌋'}</span>{' '}
        {vol.mist
          ? mine
            ? `The mist lifts from ${place}! Pick a free resource`
            : `${who.name} turned over ${place} and is picking a free resource`
          : vol.setup
          ? mine
            ? `Your ${setupPiece} is next to ${place}! Pick a free resource`
            : `${who.name} is picking a free resource for their ${setupPiece} next to ${place}`
          : mine
            ? gold
              ? 'Gold! Pick a free resource'
              : 'The volcano erupts! Pick a free resource'
            : `${who.name} is picking a free resource from the ${gold ? 'gold field' : 'volcano'}`}
        {vol.left > 1 && <small> ({vol.left} cards left to pick)</small>}
      </h2>
      {mine && <ResourceButtons selected={null} onPick={onPick} disabled={(i) => v.bank[i] === 0} label={(i) => `${v.bank[i]} in bank`} />}
    </section>
  );
}

/* ------------------------------------------------------------------ */
/* Discard panel (docked above the hand)                               */
/* ------------------------------------------------------------------ */

export function DiscardPanel(props: {
  need: number;
  limit: number;
  pick: Res;
  onUnpick: (i: number) => void;
  onConfirm: () => void;
  rolled: number | null;
}) {
  const {
    need,
    pick,
    onUnpick,
    onConfirm,
    rolled,
  } = props;
  const n = total(pick);
  return (
    <section className="discard" aria-label="Discard cards">
      <header>
        <span className="discard-ico">
          <DiscardArrow />
          <CountCardPlain />
        </span>
        <div>
          <h2>
            Discard Cards ({n}/{need})
          </h2>
          <p>
            {rolled === 7 ? '7 was rolled! ' : ''} Discard {need} cards.
          </p>
        </div>
      </header>
      <div className="discard-zone">
        {RES_ORDER.map((i) =>
          Array.from({ length: pick[i] }).map((_, k) => (
            <button key={`${i}-${k}`} className="zone-card" onClick={() => onUnpick(i)} aria-label={`Put back ${RES_NAMES[i]}`}>
              <CountCard res={i} n={1} className="plain" />
            </button>
          )),
        )}
      </div>
      <footer>
        <button className={'check' + (n === need ? ' ready' : '')} disabled={n !== need} onClick={onConfirm} aria-label="Confirm discard">
          <CheckIcon />
        </button>
      </footer>
    </section>
  );
}

function CountCardPlain() {
  return <CountCard res="unknown" n={0} className="plain nobadge" />;
}

/* ------------------------------------------------------------------ */
/* Trading                                                              */
/* ------------------------------------------------------------------ */

export function TradeModal({
  v,
  onClose,
  onOffer,
  onBank,
}: {
  v: GameView;
  onClose: () => void;
  onOffer: (give: Res, want: Res) => void;
  onBank: (give: number, get: number) => void;
}) {
  const [tab, setTab] = useState<'players' | 'bank'>('players');
  const [give, setGive] = useState<Res>([0, 0, 0, 0, 0]);
  const [want, setWant] = useState<Res>([0, 0, 0, 0, 0]);
  const [bGive, setBGive] = useState<number | null>(null);
  const [bGet, setBGet] = useState<number | null>(null);
  const [sent, setSent] = useState(false);
  const clash = RES_IDX.some((i) => give[i] > 0 && want[i] > 0);
  const open = v.trades.filter((t) => t.from === v.you);
  const duplicate = open.some((t) => t.give.every((n, i) => n === give[i]) && t.want.every((n, i) => n === want[i]));
  const full = open.length >= MAX_OPEN_TRADES;
  // A harbour owner can't offer players what the harbour gives at the bank.
  const harbourDeal = bankRateDeal(give, total(want), v.harbours);
  const ok = total(give) > 0 && total(want) > 0 && !clash && !duplicate && !full && !harbourDeal;
  const ratio = bGive === null ? 0 : v.ratios[bGive];
  const bankOk = bGive !== null && bGet !== null && bGive !== bGet && v.hand[bGive] >= ratio && v.bank[bGet] > 0;
  // After a trade the given resource stays selected so repeat trades are one tap; drop it once the hand can't cover another.
  useEffect(() => {
    if (bGive !== null && v.hand[bGive] < v.ratios[bGive]) setBGive(null);
  }, [bGive, v.hand, v.ratios]);

  return (
    <Modal title="Trade" onClose={onClose}>
      <div className="tabs" role="tablist">
        <button role="tab" aria-selected={tab === 'players'} className={tab === 'players' ? 'on' : ''} onClick={() => setTab('players')}>
          With players
        </button>
        <button role="tab" aria-selected={tab === 'bank'} className={tab === 'bank' ? 'on' : ''} onClick={() => setTab('bank')}>
          With the bank
        </button>
      </div>
      {tab === 'players' ? (
        <>
          <h3>You give</h3>
          <CardPicker value={give} onChange={(r) => { setSent(false); setGive(r); }} max={v.hand} />
          <h3>You want</h3>
          <CardPicker value={want} onChange={(r) => { setSent(false); setWant(r); }} />
          {clash && <p className="warn">You can't offer and ask for the same resource.</p>}
          {duplicate && !clash && <p className="warn">You already have that offer open.</p>}
          {full && <p className="warn">You can have at most {MAX_OPEN_TRADES} offers open at once.</p>}
          {harbourDeal && !clash && (
            <p className="warn">
              Your harbour gives you that rate at the bank, so you can't offer it to players (3 for 1 with a 3:1 harbour, 2 for 1 with
              a matching 2:1 one). Use the bank tab.
            </p>
          )}
          <p className="muted">
            {open.length > 0 && ` Open offers: ${open.length}/${MAX_OPEN_TRADES}.`}
            {sent && ' Offer sent'}
          </p>
          <div className="modal-actions">
            <button onClick={onClose}>{open.length > 0 || sent ? 'Done' : 'Cancel'}</button>
            <button
              className="primary"
              disabled={!ok}
              onClick={() => {
                onOffer(give, want);
                setGive([0, 0, 0, 0, 0]);
                setWant([0, 0, 0, 0, 0]);
                setSent(true);
              }}
            >
              Send offer
            </button>
          </div>
        </>
      ) : (
        <>
          <h3>Give</h3>
          <ResourceButtons selected={bGive} onPick={setBGive} disabled={(i) => v.hand[i] < v.ratios[i]} label={(i) => `${v.ratios[i]}:1`} />
          <h3>Get 1</h3>
          <ResourceButtons selected={bGet} onPick={setBGet} disabled={(i) => i === bGive || v.bank[i] === 0} label={(i) => `bank ${v.bank[i]}`} />
          <div className="modal-actions">
            <button onClick={onClose}>Close</button>
            <button
              className="primary"
              disabled={!bankOk}
              onClick={() => {
                onBank(bGive!, bGet!);
                setBGet(null);
              }}
            >
              {bankOk ? `Trade ${ratio} ${RES_NAMES[bGive!]} for 1 ${RES_NAMES[bGet!]}` : 'Trade'}
            </button>
          </div>
        </>
      )}
    </Modal>
  );
}

export function PickResourceDialog({
  title,
  help,
  count,
  bank,
  blocked,
  onClose,
  onPick,
}: {
  title: string;
  help: string;
  count: 1 | 2;
  bank?: Res;
  /** Resources that can't be picked (the Monopoly lockout). */
  blocked?: (i: number) => boolean;
  onClose: () => void;
  onPick: (picks: number[]) => void;
}) {
  const [picks, setPicks] = useState<number[]>([]);
  const add = (i: number) => setPicks((p) => (count === 1 ? [i] : p.length >= 2 ? [p[1], i] : [...p, i]));
  const short = (i: number) => {
    if (!bank) return false;
    const need = picks.filter((p) => p === i).length + 1;
    return bank[i] < need;
  };
  return (
    <Modal title={title} onClose={onClose}>
      <p className="muted">{help}</p>
      <ResourceButtons selected={null} onPick={add} disabled={bank || blocked ? (i) => short(i) || !!blocked?.(i) : undefined} />
      <p className="picked">
        {picks.length === 0
          ? 'Nothing chosen yet'
          : picks.map((p, k) => (
              <Fragment key={k}>
                {k > 0 && ' + '}
                <MiniCard res={p} /> {RES_NAMES[p]}
              </Fragment>
            ))}
      </p>
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button className="primary" disabled={picks.length !== count} onClick={() => onPick(picks)}>
          Confirm
        </button>
      </div>
    </Modal>
  );
}

/**
 * The Alchemist: pick what each of the two dice shows, then confirm. Playing the card is the roll, so the server
 * rolls with the numbers chosen here (`play_alchemist` in src/game/action.rs).
 */
export function AlchemistDialog({ onClose, onPick }: { onClose: () => void; onPick: (dice: [number, number]) => void }) {
  const [dice, setDice] = useState<[number, number]>([3, 4]);
  const set = (die: 0 | 1, n: number) => setDice((d) => (die === 0 ? [n, d[1]] : [d[0], n]));
  return (
    <Modal title="Alchemist" onClose={onClose}>
      <p className="muted">Choose what each die shows. Playing the Alchemist is your roll for this turn.</p>
      {([0, 1] as const).map((die) => (
        <div key={die} className="alchemist-die" role="radiogroup" aria-label={`Die ${die + 1}`}>
          <span className="alchemist-label">Die {die + 1}</span>
          {[1, 2, 3, 4, 5, 6].map((n) => (
            <button
              key={n}
              role="radio"
              aria-checked={dice[die] === n}
              aria-label={`${n}`}
              className={'alchemist-pick' + (dice[die] === n ? ' selected' : '')}
              onClick={() => set(die, n)}
            >
              <DieFace n={n} r={11} />
            </button>
          ))}
        </div>
      ))}
      <p className="picked">
        Roll: {dice[0]} + {dice[1]} = {dice[0] + dice[1]}
        {dice[0] + dice[1] === 7 && ' (the robber)'}
      </p>
      <div className="modal-actions">
        <button onClick={onClose}>Cancel</button>
        <button className="primary" onClick={() => onPick(dice)}>
          Play Alchemist
        </button>
      </div>
    </Modal>
  );
}

/**
 * Whether diamonds are part of this game as the players know it: the board has a diamond mine in view (a hex still under
 * the mist does not count) or somebody already holds a diamond. The diamond counters and the exchange button show only then.
 */
export function diamondsInPlay(v: GameView): boolean {
  const seen = seenBoard(v.board, v.revealed);
  return seen.hexes.some((h) => h.terrain !== 'mist' && terrainSpec(h.terrain).diamonds) || v.players.some((p) => p.diamonds > 0);
}

/** "1 point", "2 points". */
const pts = (n: number): string => `${n} point${n === 1 ? '' : 's'}`;

/** What things cost, and the rules worth remembering during a game. They sit in the Game info dialog, under the bank. */
function CostsAndReminders({ settings, terrains, mist }: { settings: Settings; /** The terrains the board has a hex of (what the players can see of it): each one's reminder is listed. */ terrains: readonly Terrain[]; mist?: boolean }) {
  const row = (label: ReactNode, cost: Res) => (
    <div className="cost-row">
      <span>{label}</span>
      <Bundle r={cost} />
    </div>
  );
  return (
    <>
      <h3>Building costs</h3>
      {row('Road', COST_ROAD)}
      {settings.bridges && row('Bridge', COST_BRIDGE)}
      {row('Settlement', COST_SETTLEMENT)}
      {row('City', COST_CITY)}
      {settings.city_walls && row('City wall', COST_WALL)}
      {row('Development card', COST_DEV)}
      {terrains.some((k) => terrainSpec(k).diamonds) && (
        <div className="cost-row">
          <span>Development card, with a diamond</span>
          <b className="diamond-cost">
            1 <GemIcon />
          </b>
        </div>
      )}
      <details className="rules-list reminders">
        <summary>Reminders</summary>
        <ul className="tips">
        <li>
          A settlement is worth {pts(settings.settlement_points)}, a city {pts(settings.city_points)}.
          {settings.longest_road_points === settings.largest_army_points
            ? ` Longest Road and Largest Army are worth ${pts(settings.longest_road_points)} each.`
            : ` Longest Road is worth ${pts(settings.longest_road_points)} and Largest Army ${pts(settings.largest_army_points)}.`}
        </li>
        <li>
          Longest Road needs at least {settings.longest_road_min} roads in a row; Largest Army needs at least{' '}
          {settings.largest_army_min} knight{settings.largest_army_min === 1 ? '' : 's'}.
        </li>
        {settings.city_walls && (
          <li>
            A city wall is worth {pts(WALL_POINTS)}, and the robber has no effect on a walled city: it still produces, and its
            owner can only be robbed for another building on the hex. Lava that reduces the city to a settlement destroys the wall.
          </li>
        )}
        {settings.harbourmaster && (
          <li>
            Harbourmaster is worth {pts(HARBOURMASTER_POINTS)}. A settlement on a harbour earns 1 harbour point and a city 2.
            The first player to reach {HARBOURMASTER_MIN} harbour points takes the card, and anyone with more harbour points
            than its holder takes it from them.
          </li>
        )}
        {settings.bridges && (
          <li>
            Bridges are roads over a narrow stretch of water between two land corners. A bridge uses one of your road pieces and
            counts as one road for Longest Road.
          </li>
        )}
        <li>
          Each Victory Point card is worth {pts(settings.vp_card_points)}.
        </li>
        {settings.alchemist && !settings.speed && (
          <li>
            The Alchemist is played at the start of your turn, before you roll, instead of rolling: you choose what each die shows. It
            counts as your development card for the turn.
          </li>
        )}
        <li>
          Roll a 7 and anyone holding more than {settings.discard_limit} cards discards half, then the robber moves.
          {settings.variable_discard &&
            ` The limit rises by 1 after every ${settings.discard_step_rolls} roll${settings.discard_step_rolls === 1 ? '' : 's'} of the dice (anyone's), up to ${settings.discard_limit_cap}.`}
          {settings.friendly_robber &&
            ` Friendly Robber is on: it can't go next to a player with ${friendlyRobberMaxVp(settings)} points or fewer.`}
        </li>
        {terrainSpecs()
          .filter((t) => t.reminder && terrains.includes(t.key))
          .map((t) => (
            <li key={t.key}>{t.reminder}</li>
          ))}
        {mist && (
          <li>
            Mist: a hex with mist is face down, so you can't tell what it makes or what number it carries. No starting settlement or city may be next to
            one, and the robber can't go there. A road or bridge that reaches a corner of a hex with mist turns it over for everyone and
            pays the builder 1 card of what it makes (a desert or a ranch pays nothing; an amalgam of abundance pays 1 card for each of its corners the
            road touches). Turning over a gold field or a volcano gives 1 free card of your
            choice instead, and no lava flows.
          </li>
        )}
        <li>
          Trade with the bank at {settings.bank_ratio}:1, or better with a harbour.
        </li>
        {settings.speed ? (
          <>
            <li>
              Speed mode: there are no turns. The dice roll by themselves every {SPEED_ROLL_SECS} seconds and everyone can build and
              trade at any time.
              {settings.variable_speed &&
                ` The time between rolls grows by 1 second after every ${settings.speed_step_rolls} roll${settings.speed_step_rolls === 1 ? '' : 's'} of the dice, up to ${settings.speed_roll_cap_secs} seconds.`}{' '}
              If two players build on the same spot at once, the first request the server gets wins.
            </li>
            <li>
              Each 7 is placed by the next player in line (a Knight by whoever plays it). While anyone discards or the robber is being
              placed, nobody can build or trade and the roll countdown waits.
            </li>
            <li>
              You can play one development card between two rolls, and a card you buy can be played after the next roll. Road Building
              gives you two free roads to place whenever you like.
            </li>
            <li>The first player to reach {settings.points_to_win} points wins.</li>
          </>
        ) : (
          <li>The first player to reach {settings.points_to_win} points on their own turn wins.</li>
        )}
        </ul>
      </details>
    </>
  );
}

export function InfoDialog({ v, specs, onClose }: { v: GameView; specs: SettingSpec[]; onClose: () => void }) {
  const seen = seenBoard(v.board, v.revealed);
  const holder = (id: number | null) => (id === null ? 'Nobody' : v.players[id].name);
  const timerMode = TIMER_MODES.find((m) => m.id === v.timer_mode);
  return (
    <Modal title="Game info" onClose={onClose}>
      {v.settings.speed ? (
        <>
          <div className="cost-row">
            <span>Roll timer</span>
            <b>
              The dice roll every {v.speed_roll_secs_now}s
              {v.settings.variable_speed &&
                ` (+1s every ${v.settings.speed_step_rolls} roll${v.settings.speed_step_rolls === 1 ? '' : 's'}, up to ${v.settings.speed_roll_cap_secs}s)`}
            </b>
          </div>
          <div className="cost-row">
            <span>Robber order</span>
            <b>{v.order.map((id) => v.players[id].name).join(' → ')}</b>
          </div>
        </>
      ) : (
        <>
          <div className="cost-row">
            <span>Turn order</span>
            <b>{v.order.map((id) => v.players[id].name).join(' → ')}</b>
          </div>
          <div className="cost-row">
            <span>Turn timer</span>
            <b>{timerMode ? `${timerMode.label} (${timerMode.secs}s)` : v.timer_mode}</b>
          </div>
        </>
      )}
      <div className="cost-row">
        <span>Longest Road</span>
        <b>{holder(v.longest_road_holder)}</b>
      </div>
      <div className="cost-row">
        <span>Largest Army</span>
        <b>{holder(v.largest_army_holder)}</b>
      </div>
      {v.settings.harbourmaster && (
        <div className="cost-row">
          <span>Harbourmaster</span>
          <b>{holder(v.harbourmaster_holder)}</b>
        </div>
      )}
      <div className="cost-row">
        <span>Development cards left</span>
        <b>{v.deck_left}</b>
      </div>
      <CostsAndReminders
        settings={v.settings}
        terrains={terrainSpecs()
          .map((t) => t.key)
          .filter((k) => seen.hexes.some((h) => h.terrain === k))}
        mist={v.board.hexes.some((h) => h.terrain === 'mist')}
      />
      <details className="rules-list">
        <summary>
          Game rules{changedCount(v.settings, specs) > 0 ? ` (${changedCount(v.settings, specs)} changed from standard)` : ' (standard)'}
        </summary>
        {settingsRows(v.settings, specs).map((r) => (
          <div key={r.label} className={'cost-row' + (r.changed ? ' changed' : '')}>
            <span>{r.label}</span>
            <b>{r.value}</b>
          </div>
        ))}
      </details>
      <div className="cost-row">
        <span>Your trade ratios</span>
        <span className="ratios">
          {RES_ORDER.map((i) => (
            <span key={i} className="ratio">
              <MiniCard res={i} />
              {v.ratios[i]}:1
            </span>
          ))}
        </span>
      </div>
      <div className="modal-actions">
        <button className="primary" onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}

/** Auto / Light / Dark: Auto follows the device's setting. Kept in this browser (see theme.ts). */
function ThemePicker() {
  const [pref, setPref] = useThemePref();
  return (
    <fieldset className="timer-modes">
      <legend>Appearance</legend>
      <div className="segments" role="radiogroup" aria-label="Appearance">
        {THEME_PREFS.map((t) => (
          <label key={t.id} className={'segment' + (pref === t.id ? ' on' : '')}>
            <input type="radio" name="theme" value={t.id} checked={pref === t.id} onChange={() => setPref(t.id)} />
            <span className="seg-name">{t.label}</span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

export function SettingsDialog({
  pips,
  onPips,
  onFullscreen,
  onClose,
}: {
  pips: boolean;
  onPips: (b: boolean) => void;
  onFullscreen: () => void;
  onClose: () => void;
}) {
  return (
    <Modal title="Settings" onClose={onClose}>
      <label className="check-row">
        <input type="checkbox" checked={pips} onChange={(e) => onPips(e.target.checked)} />
        <span>Show probability dots on number tokens</span>
      </label>
      <ThemePicker />
      <div className="modal-actions" style={{ justifyContent: 'space-between' }}>
        <button onClick={onFullscreen}>Toggle full screen</button>
        <button className="primary" onClick={onClose}>
          Done
        </button>
      </div>
    </Modal>
  );
}

/* ------------------------------------------------------------------ */
/* Hand                                                                 */
/* ------------------------------------------------------------------ */

export function Hand({
  v,
  pick,
  onPick,
  canPlayDev,
  onPlayDev,
}: {
  v: GameView;
  /** While discarding: cards already moved to the discard zone, and the click handler. */
  pick?: Res;
  onPick?: (i: number) => void;
  canPlayDev: boolean;
  onPlayDev: (kind: number) => void;
}) {
  const devKinds = [0, 1, 2, 3, 4, 5].filter((k) => v.dev[k] + v.dev_new[k] > 0);
  const diamonds = v.players[v.you].diamonds;
  return (
    <div className="hand" aria-label="Your cards">
      {RES_ORDER.map((i) => {
        const n = v.hand[i] - (pick ? pick[i] : 0);
        if (n <= 0) return null;
        const stack = Math.min(n - 1, 3);
        const body = <CountCard res={i} n={n} stack={stack} />;
        return onPick ? (
          <button key={i} className="stack pickable" style={{ marginLeft: stack * 7 }} title={`Discard a ${RES_NAMES[i]} card`} onClick={() => onPick(i)}>
            {body}
          </button>
        ) : (
          <div key={i} className="stack" style={{ marginLeft: stack * 7 }} title={RES_NAMES[i]}>
            {body}
          </div>
        );
      })}
      {diamonds > 0 && (
        <div className="stack diamond-stack" title="Diamonds: exchange one for a development card">
          <CountCard res="diamond" n={diamonds} />
        </div>
      )}
      {devKinds.length > 0 && <span className="hand-sep" />}
      {devKinds.map((k) => {
        const n = v.dev[k] + v.dev_new[k];
        const ready = v.dev[k] > 0;
        // The Alchemist stands in for the roll, so it is only playable before it.
        const playable = ready && k !== DEV_VICTORY_POINT && canPlayDev && (k !== DEV_ALCHEMIST || (v.phase === 'roll' && !v.settings.speed));
        return (
          <button
            key={k}
            className={'stack dev' + (playable ? ' playable' : '') + (ready ? '' : ' fresh')}
            title={`${DEV_NAMES[k]}: ${devHelp(k, v.settings.vp_card_points)}${ready ? '' : v.settings.speed ? ' (playable after the next roll)' : ' (playable next turn)'}`}
            disabled={!playable}
            onClick={() => onPlayDev(k)}
          >
            <CountCard res="dev" n={n} />
            <span className="dev-tag">{['Knight', 'Roads', 'Plenty', 'Monop.', 'VP', 'Alch.'][k]}</span>
          </button>
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------------ */
/* Right rail                                                           */
/* ------------------------------------------------------------------ */

export function BankRow({ v }: { v: GameView }) {
  return (
    <div className="bank" title="Cards left in the bank">
      <BankIcon />
      <div className="bank-cards">
        {RES_ORDER.map((i) => (
          <CountCard key={i} res={i} n={v.bank[i]} stack={0} className="bankcard" />
        ))}
        <CountCard res="dev" n={v.deck_left} className="bankcard" />
      </div>
    </div>
  );
}

/** The tooltip of a player's harbour points: what they are, and whether this player holds the Harbourmaster card. */
export function harbourTitle(v: GameView, id: number): string {
  return v.harbourmaster_holder === id
    ? 'Harbourmaster: harbour points (1 for a settlement on a harbour, 2 for a city)'
    : `Harbour points (1 for a settlement on a harbour, 2 for a city): ${HARBOURMASTER_MIN} take the Harbourmaster card`;
}

function Stat({ icon, n, held, title, slot }: { icon: ReactNode; n: number; held?: boolean; title: string; slot: 'a' | 'b' | 'c' }) {
  return (
    <span className={'stat stat-' + slot + (held ? ' held' : '')} title={title}>
      {icon}
      <b>{n}</b>
    </span>
  );
}

/**
 * A player's live win probability: a green bar filled to their share, with the percentage on it. It is the
 * Postgame% formula (postgame.ts) applied to the dice income collected so far, so it changes after every roll.
 * `className` picks the look: `prow-win` on the desktop rail, `m-win` on the phone cards.
 */
export function WinBar({ v, id, className }: { v: GameView; id: number; className: string }) {
  const share = postgamePercent(v.players.map((p) => p.dice_income))[id] ?? 0;
  const label = formatPostgame(share);
  return (
    <div
      className={className}
      role="progressbar"
      aria-label="Win probability"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(share * 100)}
      title={`Win probability, from dice income so far: ${label}`}
    >
      <span className={className + '-fill'} style={{ width: `${share * 100}%` }} />
      <span className={className + '-label'}>{label}</span>
    </div>
  );
}

/**
 * The small marker on the row of the player whose turn it is: a yellow pill with a dot and, for the player on the
 * clock, the live countdown. It keeps its own timer so the once-a-second repaint only touches this pill.
 */
function TurnPill({ v, id, robberNext }: { v: GameView; id: number; robberNext?: boolean }) {
  // In Speed mode the marked player isn't on a turn clock: they are the one who places the robber on the next 7.
  const timer = !robberNext && v.timer && v.timer.player === id ? v.timer : null;
  const secs = useCountdown(timer);
  const text = robberNext ? 'Robber next' : secs === null ? 'Turn' : `${String(Math.floor(secs / 60)).padStart(2, '0')}:${String(secs % 60).padStart(2, '0')}`;
  return (
    <span
      className={'turn-pill' + (secs !== null && secs < 10 ? ' urgent' : '')}
      title={robberNext ? 'Places the robber on the next 7' : secs === null ? 'Their turn' : 'Time left on this turn'}
    >
      <i aria-hidden="true" />
      {text}
    </span>
  );
}

export function PlayerRow({ v, id }: { v: GameView; id: number }) {
  const p = v.players[id];
  const me = id === v.you;
  const turn = v.current === id && v.phase !== 'game_over';
  const [open, setOpen] = useState(false);
  const mine = v.dev.reduce((a, b) => a + b, 0) + v.dev_new.reduce((a, b) => a + b, 0);
  const cards = me ? total(v.hand) : p.cards;
  const devs = me ? mine : p.dev_cards;
  const pts = me ? v.vp_you : p.vp;
  return (
    <li className={'prow' + (me ? ' me' : '') + (turn ? ' turn' : '') + (p.connected ? '' : ' away')}>
      <div className="prow-main">
        <span className="avatar-wrap">
          <Avatar color={p.color} self={me} size={56} />
          <Ribbon n={pts} />
        </span>
        <div className="prow-mid">
          <div className="prow-top">
            <span className="prow-name" title={p.name}>
              {p.name}
            </span>
            {turn && <TurnPill v={v} id={id} robberNext={isOpenTable(v)} />}
          </div>
          <WinBar v={v} id={id} className="prow-win" />
        </div>
        <div className="prow-cards">
          <CountCard res="unknown" n={cards} alert={me && cards > v.discard_limit_now} className="pcard" />
          <CountCard res="dev" n={devs} className="pcard" />
          {diamondsInPlay(v) && <CountCard res="diamond" n={p.diamonds} className="pcard" />}
        </div>
        <div className="prow-stats">
          <Stat slot="a" icon={<KnightsIcon />} n={p.knights} held={v.largest_army_holder === id} title={v.largest_army_holder === id ? 'Largest Army: knights played' : 'Knights played'} />
          <Stat slot="b" icon={<RoadLenIcon />} n={p.longest_road} held={v.longest_road_holder === id} title={v.longest_road_holder === id ? 'Longest Road: roads in a row' : 'Longest connected road'} />
          {v.settings.harbourmaster && (
            <Stat slot="c" icon={<AnchorIcon />} n={p.harbour_points} held={v.harbourmaster_holder === id} title={harbourTitle(v, id)} />
          )}
        </div>
        <button className="chev" aria-expanded={open} aria-label={open ? 'Hide details' : 'Show details'} onClick={() => setOpen(!open)}>
          <Chevron dir={open ? 'down' : 'left'} />
        </button>
      </div>
      {!p.connected && <div className="prow-note warn">offline</div>}
      {open && (
        <dl className="prow-more">
          <div>
            <dt>Roads left</dt>
            <dd>{p.roads_left}</dd>
          </div>
          <div>
            <dt>Settlements left</dt>
            <dd>{p.settlements_left}</dd>
          </div>
          <div>
            <dt>Cities left</dt>
            <dd>{p.cities_left}</dd>
          </div>
          {v.settings.city_walls && (
            <div>
              <dt>City walls left</dt>
              <dd>{p.walls_left}</dd>
            </div>
          )}
          {v.longest_road_holder === id && (
            <div>
              <dt>Award</dt>
              <dd>Longest Road</dd>
            </div>
          )}
          {v.largest_army_holder === id && (
            <div>
              <dt>Award</dt>
              <dd>Largest Army</dd>
            </div>
          )}
          {v.harbourmaster_holder === id && (
            <div>
              <dt>Award</dt>
              <dd>Harbourmaster</dd>
            </div>
          )}
        </dl>
      )}
    </li>
  );
}

/* ------------------------------------------------------------------ */
/* Log                                                                  */
/* ------------------------------------------------------------------ */

/** Whether the log is drawn on a dark panel (the phone layout), which needs lighter name colours. */
const DarkLog = createContext(false);

/**
 * Colours a player's name for the panel it sits on. The panels are light (cream) or, in dark mode, dark, and which one it
 * is only the stylesheet knows (prefers-color-scheme), so both versions go out as custom properties and `.who` picks one.
 */
const whoStyle = (hex: string): CSSProperties => ({ '--who': textColor(hex), '--who-dark': lightTextColor(hex) }) as CSSProperties;

/** A player's name in their colour. */
function Name({ v, id }: { v: GameView; id: number }) {
  const dark = useContext(DarkLog);
  return (
    <span className="who" style={dark ? { color: lightTextColor(v.players[id].color) } : whoStyle(v.players[id].color)}>
      {v.players[id].name}
    </span>
  );
}

/** The player a line starts with: a person icon and their name. */
function Who({ v, id }: { v: GameView; id: number }) {
  return (
    <>
      <PersonIcon size={24} />
      <Name v={v} id={id} />
    </>
  );
}

/** What the server says when it acts for a player whose clock ran out (after the player's name, except `discard`). */
const TIMEOUT_TEXT: Record<ClockKind, string> = {
  setup_settlement: ' ran out of time; a settlement was placed for them',
  setup_city: ' ran out of time; a city was placed for them',
  setup_road: ' ran out of time; a road was placed for them',
  roll: ' ran out of time; the dice were rolled for them',
  // Everyone discards at once, so this line has no single player to name.
  discard: 'Time is up; remaining cards were discarded at random',
  robber: ' ran out of time; the robber was placed on a 6 or 8',
  steal: ' ran out of time; a victim was chosen at random',
  volcano: ' ran out of time; free resources were picked for them at random',
  ranch: ' ran out of time; resources were picked for them at random',
  turn: ' ran out of time; their turn was ended',
  // The automatic roll of Speed mode is not logged as anybody running out of time.
  auto_roll: 'The dice were rolled',
  // A Special Build mini-turn that runs out is how most players pass: the server doesn't log it.
  special_build: ' ran out of time; their Special Build turn was ended',
};

/** The player a log entry is about, if it has one: they get the leading icon and drive the turn separators. */
function actorOf(e: LogEvent): number | null {
  if (!('player' in e)) return null;
  return e.type === 'timed_out' && e.kind === 'discard' ? null : e.player;
}

/** In the log, more than this many cards of one resource in a single payout are shown as a count, not as individual cards. */
const LOG_MAX_CARDS_SHOWN = 5;

/** The resource a ranch takes (wool), as an index into the five resources. */
const SHEEP = 4;

/** The words and icons for one entry, without the leading player (see `actorOf`). */
function describe(e: LogEvent, v: GameView): ReactNode {
  const color = (id: number) => v.players[id].color;
  switch (e.type) {
    case 'game_started':
      return 'Game started. Place your first settlement.';
    case 'map_chosen':
      return `Map: ${e.name}`;
    case 'custom_rules':
      return `Custom rules: ${e.changes.join(', ')}`;
    case 'turn_order':
      return (
        <>
          Turn order:{' '}
          {e.order.map((id, i) => (
            <Fragment key={id}>
              {i > 0 && ', '}
              <Name v={v} id={id} />
            </Fragment>
          ))}
        </>
      );
    case 'setup_ended_early':
      return 'No room left for more settlements; setup ends early';
    case 'setup_complete':
      return 'Setup complete.';
    case 'rolled':
      return (
        <>
          {' rolled '}
          {e.dice.map((n, i) => (
            <span key={i} className="mini-die">
              <DieFace n={n} r={13} />
            </span>
          ))}
        </>
      );
    case 'dice_rolled':
      return (
        <>
          {'The dice rolled '}
          {e.dice.map((n, i) => (
            <span key={i} className="mini-die">
              <DieFace n={n} r={13} />
            </span>
          ))}
        </>
      );
    case 'collected':
      return (
        <>
          {' got '}
          {e.cards.flatMap((n, res) =>
            n > LOG_MAX_CARDS_SHOWN ? (
              // A big haul is one card with a count (7× ore) rather than a long row of cards.
              <Fragment key={res}>
                {' '}
                <b>{n}×</b>
                <MiniCard res={res} />{' '}
              </Fragment>
            ) : (
              Array.from({ length: n }, (_, k) => <MiniCard key={`${res}-${k}`} res={res} />)
            ),
          )}
        </>
      );
    case 'bank_short':
      return (
        <>
          The bank is short of <MiniCard res={e.resource} />; nobody collects it
        </>
      );
    case 'must_discard':
      return `Players with more than ${e.limit} cards must discard half`;
    case 'discarded':
      return ` discarded ${e.count} cards`;
    case 'robber_moved':
      return ' moved the robber';
    case 'stole':
      return (
        <>
          {' stole a card from '}
          <Name v={v} id={e.victim} />
        </>
      );
    case 'volcano_picked':
      return (
        <>
          {' took a '}
          <MiniCard res={e.resource} />
          {' from the volcano'}
        </>
      );
    case 'volcano_blocked':
      return v.settings.city_walls
        ? 'The robber is on the volcano: no free resources without a city wall, but it still erupts'
        : 'The robber is on the volcano: no free resources, but it still erupts';
    case 'gold_picked':
      return (
        <>
          {' took a free '}
          <MiniCard res={e.resource} />
          {' from the gold field'}
        </>
      );
    case 'diamonds_collected':
      return (
        <>
          {' got '}
          {e.count > LOG_MAX_CARDS_SHOWN ? (
            <>
              <b>{e.count}×</b>
              <MiniCard res="diamond" />
            </>
          ) : (
            Array.from({ length: e.count }, (_, k) => <MiniCard key={k} res="diamond" />)
          )}
        </>
      );
    case 'bought_dev_card_with_diamond':
      return (
        <>
          {' exchanged a diamond '}
          <MiniCard res="diamond" />
          {' for a development card '}
          <MiniCard res="dev" />
        </>
      );
    case 'ranch_returned':
      return (
        <>
          {' returned '}
          {e.count > LOG_MAX_CARDS_SHOWN ? (
            <>
              <b>{e.count}×</b>
              <MiniCard res={SHEEP} />
            </>
          ) : (
            Array.from({ length: e.count }, (_, k) => <MiniCard key={k} res={SHEEP} />)
          )}
          {' to the bank at the ranch'}
        </>
      );
    case 'ranch_picked':
      return (
        <>
          {' took a '}
          <MiniCard res={e.resource} />
          {' from the ranch'}
        </>
      );
    case 'ranch_blocked':
      return v.settings.city_walls ? 'The robber is on the ranch: no swaps, except for walled cities' : 'The robber is on the ranch: no swaps';
    case 'gold_blocked':
      return v.settings.city_walls ? 'gold resources blocked by robber, except for walled cities' : 'gold resources blocked by robber';
    case 'mist_lifted':
      return (
        <>
          {` turned over ${terrainSpec(e.terrain).article_name} under the mist`}
          {e.card !== null ? (
            <>
              {' and took a '}
              <MiniCard res={e.card} />
              {e.second !== undefined && (
                <>
                  {' and a '}
                  <MiniCard res={e.second} />
                </>
              )}
            </>
          ) : terrainSpec(e.terrain).corners ? ' and took nothing' : terrainSpec(e.terrain).free_pick ? ' and picks a free resource' : terrainSpec(e.terrain).diamonds || terrainSpec(e.terrain).exchange ? '' : terrainSpec(e.terrain).resource === null ? ': nothing there' : ': the bank had none left'}
        </>
      );
    case 'mist_picked':
      return (
        <>
          {' took a free '}
          <MiniCard res={e.resource} />
          {' for the hex they turned over'}
        </>
      );
    case 'volcano_bank_empty':
      return 'The bank is out of cards: the rest of the picks were dropped';
    case 'lava_flow': {
      const where = `Lava ran down corner ${e.die}`;
      if (e.effect === 'nothing' || e.owner === null) return `${where}, but nothing was there`;
      return (
        <>
          {`${where}: `}
          <Name v={v} id={e.owner} />
          {e.effect === 'destroyed' ? '’s settlement was destroyed ' : '’s city was reduced to a settlement '}
          <PieceIcon color={color(e.owner)} kind="settlement" />
        </>
      );
    }
    case 'placed_settlement':
    case 'built_settlement':
      return (
        <>
          {e.type === 'placed_settlement' ? ' placed a Settlement ' : ' built a Settlement '}
          <PieceIcon color={color(e.player)} kind="settlement" />
        </>
      );
    case 'placed_city':
      return (
        <>
          {' placed a City '}
          <PieceIcon color={color(e.player)} kind="city" />
        </>
      );
    case 'built_road':
      return (
        <>
          {' built a Road '}
          <PieceIcon color={color(e.player)} kind="road" />
        </>
      );
    case 'built_bridge':
      return (
        <>
          {' built a Bridge '}
          <PieceIcon color={color(e.player)} kind="road" />
        </>
      );
    case 'built_city':
      return (
        <>
          {' upgraded a Settlement to a City '}
          <PieceIcon color={color(e.player)} kind="city" />
        </>
      );
    case 'built_wall':
      return (
        <>
          {' built a City Wall '}
          <PieceIcon color={color(e.player)} kind="wall" />
        </>
      );
    case 'wall_destroyed':
      return ' lost a City Wall to the lava';
    case 'bought_dev_card':
      return (
        <>
          {' bought a development card '}
          <MiniCard res="dev" />
        </>
      );
    case 'played_knight':
      return ' played a Knight';
    case 'played_road_building':
      return ' played Road Building';
    case 'played_year_of_plenty':
      return (
        <>
          {' played Year of Plenty and took 1 '}
          <MiniCard res={e.first} />
          {' and 1 '}
          <MiniCard res={e.second} />
        </>
      );
    case 'played_alchemist':
      return <>{' played the Alchemist and chose the dice'}</>;
    case 'played_monopoly':
      return (
        <>
          {' played Monopoly on '}
          <MiniCard res={e.resource} />
          {` and took ${e.taken}`}
        </>
      );
    case 'bank_trade':
      return (
        <>
          {` traded ${e.ratio} `}
          <MiniCard res={e.give} />
          {' for 1 '}
          <MiniCard res={e.get} />
          {' with the bank'}
        </>
      );
    case 'trade_proposed':
      return ' proposed a trade';
    case 'trade_completed':
      return (
        <>
          {' traded with '}
          <Name v={v} id={e.with} />
        </>
      );
    case 'longest_road_taken':
      return ` takes Longest Road`;
    case 'longest_road_lost':
      return 'Nobody holds Longest Road now';
    case 'largest_army_taken':
      return ` takes Largest Army`;
    case 'harbourmaster_taken':
      return ` takes the Harbourmaster card with ${e.points} harbour points`;
    case 'harbourmaster_lost':
      return 'Nobody holds the Harbourmaster card now';
    case 'won':
      return ` wins with ${e.points} victory points!`;
    case 'timed_out':
      return TIMEOUT_TEXT[e.kind];
  }
}

function renderLine(e: LogEvent, v: GameView): ReactNode {
  const actor = actorOf(e);
  return (
    <>
      {actor !== null && <Who v={v} id={actor} />}
      {describe(e, v)}
    </>
  );
}

export function Log({ lines, v, dark = false }: { lines: LogEvent[]; v: GameView; dark?: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lines.length]);
  // A rule is drawn between turns: before every roll, and (before the first roll,
  // i.e. during setup) whenever the acting player changes.
  const firstRoll = lines.findIndex((e) => e.type === 'rolled' || e.type === 'dice_rolled');
  let last: number | null = null;
  return (
    <DarkLog.Provider value={dark}>
      <div className="log" ref={box} aria-live="polite">
        {lines.map((e, i) => {
          const a = actorOf(e);
          const inSetup = firstRoll === -1 || i < firstRoll;
          const split = i > 0 && (e.type === 'rolled' || e.type === 'dice_rolled' || (inSetup && a !== null && last !== null && a !== last));
          if (a !== null) last = a;
          return (
            <Fragment key={i}>
              {split && <hr />}
              <p>{renderLine(e, v)}</p>
            </Fragment>
          );
        })}
      </div>
    </DarkLog.Provider>
  );
}

/* ------------------------------------------------------------------ */
/* Trade banner                                                         */
/* ------------------------------------------------------------------ */

/** Every open offer as its own box, stacked. Offers you have declined are not shown to you. */
export function TradeBanners({
  v,
  onRespond,
  onConfirm,
  onCancel,
}: {
  v: GameView;
  onRespond: (id: number, accept: boolean) => void;
  onConfirm: (id: number, with_: number) => void;
  onCancel: (id: number) => void;
}) {
  const visible = v.trades.filter((t) => t.from === v.you || t.replies[v.you] !== 'declined');
  if (visible.length === 0) return null;
  return (
    <div className="trade-stack">
      {visible.map((t) => (
        <TradeBox key={t.id} v={v} t={t} onRespond={onRespond} onConfirm={onConfirm} onCancel={onCancel} />
      ))}
    </div>
  );
}

function TradeBox({
  v,
  t,
  onRespond,
  onConfirm,
  onCancel,
}: {
  v: GameView;
  t: Trade;
  onRespond: (id: number, accept: boolean) => void;
  onConfirm: (id: number, with_: number) => void;
  onCancel: (id: number) => void;
}) {
  const mine = t.from === v.you;
  const from = v.players[t.from];
  const myReply = t.replies[v.you];
  const canAccept = covers(v.hand, t.want);
  return (
    <div className="trade-banner" role="status">
      <div className="trade-line">
        <Avatar color={from.color} size={26} />
        <b style={whoStyle(from.color)}>{mine ? 'Your offer' : `${from.name} offers`}</b>
        <Bundle r={t.give} />
        <span className="muted">for</span>
        <Bundle r={t.want} />
      </div>
      {mine ? (
        <div className="trade-replies">
          {v.players
            .filter((p) => p.id !== v.you)
            .map((p) => {
              const r = t.replies[p.id];
              return (
                <span key={p.id} className={'reply ' + r}>
                  <span className="who" style={whoStyle(p.color)}>
                    {p.name}
                  </span>
                  :{' '}
                  {r === 'accepted' ? (
                    <button className="primary small" onClick={() => onConfirm(t.id, p.id)}>
                      Trade with {p.name}
                    </button>
                  ) : r === 'declined' ? (
                    'declined'
                  ) : r === 'blocked' ? (
                    "can't (harbour)"
                  ) : (
                    'thinking…'
                  )}
                </span>
              );
            })}
          <button className="small" onClick={() => onCancel(t.id)}>
            Withdraw offer
          </button>
        </div>
      ) : (
        <div className="trade-replies">
          {myReply === 'pending' && (
            <>
              <button className="primary small" disabled={!canAccept} onClick={() => onRespond(t.id, true)}>
                {canAccept ? 'Accept' : "Can't afford"}
              </button>
              <button className="small" onClick={() => onRespond(t.id, false)}>
                Decline
              </button>
            </>
          )}
          {myReply === 'blocked' && (
            <>
              <span className="muted">Your harbour makes this a bank deal: use the bank instead.</span>
              <button className="small" onClick={() => onRespond(t.id, false)}>
                Decline
              </button>
            </>
          )}
          {myReply === 'accepted' && <span className="muted">You accepted. Waiting for {from.name} to confirm.</span>}
        </div>
      )}
    </div>
  );
}
