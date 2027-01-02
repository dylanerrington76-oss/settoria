// The Amalgam of Abundance: six fields, one to a corner, each in the colors of the land it stands for and carrying that
// resource's symbol (a cactus for the desert). Which corner is which comes from the table of terrains (`corners`), so the
// picture can't disagree with the rules. A building covers the tip of its field, so the symbols sit well inside it.
import { Glyph } from './art';
import { S, hexCorner } from './hexGrid';
import { terrainSpec, terrainSpecs } from './terrainSpecs';
import type { TerrainSpec } from './types';

/** The symbols' colors on their own fields, by resource (brick, lumber, ore, grain, wool): fill, second fill, outline. */
const INK: [string, string, string][] = [
  ['#f9d3c4', '#f0b3a0', '#e48b72'],
  ['#7fd47f', '#a6e59c', '#0b4f1d'],
  ['#f6f8f7', '#dfe4e2', '#6f7673'],
  ['#b57a14', '#d99a24', '#7d5208'],
  ['#ffffff', '#ffffff', '#6c9610'],
];

/** The cream of the seams between the fields (the hex's own color). */
const SEAM = '#fbf3d6';

/** The land a corner stands for: the one that makes its resource, or the desert. */
const land = (res: number | null): TerrainSpec => (res === null ? terrainSpec('desert') : (terrainSpecs().find((t) => t.resource === res) ?? terrainSpec('desert')));

const corners = (): (number | null)[] => terrainSpec('amalgam_of_abundance').corners ?? [];

const point = (p: { x: number; y: number }) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`;

/** The field of corner `i`: the centre, the middle of the side before it, the corner, the middle of the side after it. */
function field(i: number, r: number): string {
  const [before, at, after] = [(i + 5) % 6, i, (i + 1) % 6].map((k) => hexCorner(0, 0, k, r));
  const mid = (a: { x: number; y: number }, b: { x: number; y: number }) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
  return [{ x: 0, y: 0 }, mid(before, at), at, mid(at, after)].map(point).join(' ');
}

/** The gradients of the fields, all centred on the middle of the hex. Each <svg> that draws the hex needs its own `uid`. */
export function AmalgamDefs({ uid }: { uid: string }) {
  return (
    <>
      {corners().map((res, i) => (
        <radialGradient key={i} id={`${uid}-amalgam-${i}`} gradientUnits="userSpaceOnUse" cx="0" cy="0" r="58">
          <stop offset="0" stopColor={land(res).palette.center} />
          <stop offset="1" stopColor={land(res).palette.edge} />
        </radialGradient>
      ))}
    </>
  );
}

/** The hex's face, centred on (cx, cy). The number token goes in the very middle, between the fields. */
export function AmalgamArt({ cx, cy, uid, scale = S }: { cx: number; cy: number; uid: string; scale?: number }) {
  return (
    <g transform={`translate(${cx.toFixed(1)} ${cy.toFixed(1)}) scale(${(scale / S).toFixed(4)})`} pointerEvents="none">
      {corners().map((res, i) => {
        const at = hexCorner(0, 0, i, 38);
        return (
          <g key={i}>
            <polygon points={field(i, 57)} fill={`url(#${uid}-amalgam-${i})`} stroke={SEAM} strokeWidth="1.8" strokeLinejoin="round" />
            <g transform={`translate(${at.x.toFixed(2)} ${at.y.toFixed(2)}) scale(.5) translate(-20 -20)`}>
              {res === null ? (
                <g fill="#5f8f3a" stroke="#365a1f" strokeWidth="1.6">
                  <path d="M17 34V9q3-5 6 0v25z" />
                  <path d="M17 24h-5q-3 0-3-3v-7q2-3 4 0v6h4zM23 21h4v-6q2-3 4 0v7q0 3-3 3h-5z" />
                  <path d="M6 36q14-6 28 0" fill="none" stroke="#a98a55" strokeWidth="2.4" />
                </g>
              ) : (
                <Glyph res={res} fill={INK[res][0]} fill2={INK[res][1]} stroke={INK[res][2]} />
              )}
            </g>
          </g>
        );
      })}
    </g>
  );
}
