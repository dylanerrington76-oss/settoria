// The Resources tab of the game-over dialog: a bar chart of how many cards of each resource the dice produced for
// the whole table, and a pie chart of each player's own mix. The numbers are `PlayerStats.dice_by_resource`
// (dice income split by resource, volcano and gold picks included), so they match the Dice income column of the
// Stats tab.
import { RES_ORDER, TONES, MiniCard } from './art';
import { formatPostgame } from './postgame';
import { Chip } from './ui';
import { RES_NAMES } from './types';
import type { PlayerView } from './types';

const sum = (xs: number[]) => xs.reduce((a, b) => a + b, 0);

/** A player's dice income by resource (indexed like RES_NAMES), or null if the end-of-game stats have not arrived. */
function mix(p: PlayerView): number[] | null {
  const by = p.stats?.dice_by_resource;
  return by && by.length === RES_NAMES.length ? by : null;
}

const PIE_R = 46;
/** The point at `t` (0 to 1) of the way round the pie, clockwise from twelve o'clock. */
function onCircle(t: number): [number, number] {
  const a = t * 2 * Math.PI;
  return [50 + PIE_R * Math.sin(a), 50 - PIE_R * Math.cos(a)];
}

/** One player's pie: a slice per resource, in the order the hand shows them, with the legend beside it. */
function Pie({ p, by }: { p: PlayerView; by: number[] }) {
  const total = sum(by);
  const slices: { res: number; from: number; to: number }[] = [];
  let at = 0;
  for (const res of RES_ORDER) {
    if (by[res] <= 0) continue;
    const to = at + by[res] / total;
    slices.push({ res, from: at, to });
    at = to;
  }
  const summary = RES_ORDER.map((res) => `${RES_NAMES[res]} ${by[res]}`).join(', ');
  return (
    <figure className="res-pie">
      <figcaption className="res-pie-head">
        <span className="who">
          <Chip color={p.color} />
          <span>{p.name}</span>
        </span>
        <span className="res-pie-total">{total} {total === 1 ? 'card' : 'cards'}</span>
      </figcaption>
      <div className="res-pie-body">
        <svg className="res-pie-svg" viewBox="0 0 100 100" role="img" aria-label={`${p.name}'s production by resource: ${total > 0 ? summary : 'nothing was produced'}.`}>
          {total === 0 ? (
            <circle cx="50" cy="50" r={PIE_R} className="res-pie-empty" />
          ) : slices.length === 1 ? (
            <circle cx="50" cy="50" r={PIE_R} fill={TONES[slices[0].res].bottom} className="res-slice">
              <title>{`${RES_NAMES[slices[0].res]}: ${by[slices[0].res]} (100.0%)`}</title>
            </circle>
          ) : (
            slices.map((s) => {
              const [x0, y0] = onCircle(s.from);
              const [x1, y1] = onCircle(s.to);
              const large = s.to - s.from > 0.5 ? 1 : 0;
              return (
                <path key={s.res} className="res-slice" fill={TONES[s.res].bottom} d={`M50 50 L${x0} ${y0} A${PIE_R} ${PIE_R} 0 ${large} 1 ${x1} ${y1} Z`}>
                  <title>{`${RES_NAMES[s.res]}: ${by[s.res]} (${formatPostgame(by[s.res] / total)})`}</title>
                </path>
              );
            })
          )}
        </svg>
        <ul className="res-legend">
          {RES_ORDER.map((res) => (
            <li key={res} title={`${by[res]} ${RES_NAMES[res]}`}>
              <i style={{ background: TONES[res].bottom }} aria-hidden="true" />
              <span>{RES_NAMES[res]}</span>
              <b>{total > 0 ? formatPostgame(by[res] / total) : '–'}</b>
            </li>
          ))}
        </ul>
      </div>
    </figure>
  );
}

export function ResourcesPanel({ players }: { players: PlayerView[] }) {
  const mixes = players.map(mix);
  if (players.length === 0 || mixes.some((m) => m === null)) {
    return <p className="muted">The resource totals are not available for this game.</p>;
  }
  const each = mixes as number[][];
  const totals = RES_ORDER.map((res) => sum(each.map((m) => m[res])));
  const all = sum(totals);
  const max = Math.max(1, ...totals);
  const summary = RES_ORDER.map((res, i) => `${RES_NAMES[res]}: ${totals[i]}`).join(', ');
  return (
    <>
      <section className="res-totals" aria-label="Resources produced">
        <div className="rolls-total">
          <b>{all}</b> {all === 1 ? 'resource card' : 'resource cards'} produced
        </div>
        {all > 0 ? (
          <div className="res-chart" role="img" aria-label={`Resource cards produced by the dice, all players together. ${summary}.`}>
            {RES_ORDER.map((res, i) => (
              <div key={res} className="res-col">
                <div className="res-plot">
                  <span className="rolls-n">{totals[i]}</span>
                  {totals[i] > 0 && (
                    <div
                      className="res-bar"
                      style={{
                        height: `max(3px, calc((100% - 18px) * ${totals[i] / max}))`,
                        background: `linear-gradient(${TONES[res].top}, ${TONES[res].bottom})`,
                        boxShadow: `inset 0 0 0 1px ${TONES[res].edge}`,
                      }}
                    />
                  )}
                </div>
                <span className="res-x">
                  <MiniCard res={res} />
                  {RES_NAMES[res]}
                </span>
              </div>
            ))}
          </div>
        ) : (
          <p className="muted">No resources were produced.</p>
        )}
      </section>
      <div className="res-pies" role="group" aria-label="Each player's production by resource">
        {players.map((p, i) => (
          <Pie key={p.id} p={p} by={each[i]} />
        ))}
      </div>
      <p className="final-note">
        Resources produced: cards received from dice rolls, volcano and gold picks included, by resource. The totals add up to the Dice income column on the Stats tab.
      </p>
    </>
  );
}
