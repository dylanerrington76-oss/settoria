// The ranch hex: a homestead on the prairie, with a windpump, a farmhouse under the sun and a sheep by the door. The
// sky is the hex's own gradient (the ranch row of the table of terrains); this draws what stands on it. The numbers are
// in hex-radius units for `S`, like the other hex pictures, and the ground is cut to the face of the hex so that nothing
// needs a clip path.
import { Glyph } from './art';
import { S } from './hexGrid';

/** The far and near slopes of the prairie, each ending on the sides of the face of the hex. */
const FAR_SLOPE = 'M-49,-10 Q-24,-22 2,-12 Q26,-5 49,-15 L49,28.3 L0,56.6 L-49,28.3 Z';
const NEAR_SLOPE = 'M-49,7 Q-20,-4 10,6 Q31,11.5 49,3.5 L49,28.3 L0,56.6 L-49,28.3 Z';

/** The windpump's wheel: eight blades round (0, 0). */
const BLADES = [0, 45, 90, 135, 180, 225, 270, 315];

/** The ranch, centred on the hex at (cx, cy). The number token goes over its lower half. */
export function RanchArt({ cx, cy, scale = S }: { cx: number; cy: number; scale?: number }) {
  return (
    <g transform={`translate(${cx.toFixed(1)} ${cy.toFixed(1)}) scale(${(scale / S).toFixed(4)})`} pointerEvents="none">
      <circle cx="25" cy="-30" r="8" fill="#ffe27a" />
      <path d={FAR_SLOPE} fill="#d9a94e" />
      <path d={NEAR_SLOPE} fill="#c38f38" />
      {/* windpump: the tower and its braces, then the wheel */}
      <path
        d="M-27,-4 L-19,-34 L-11,-4 M-24.5,-13 H-13.5 M-22,-23 H-16 M-24.5,-13 L-16,-23 M-13.5,-13 L-22,-23"
        fill="none"
        stroke="#4a3a30"
        strokeWidth="2"
        strokeLinejoin="round"
      />
      <g transform="translate(-19 -36)">
        {BLADES.map((a) => (
          <path key={a} d="M-1,-3 L-3.6,-14 L3.6,-14 L1,-3Z" transform={`rotate(${a})`} fill="#f4f6f6" stroke="#566a73" strokeWidth="1" />
        ))}
        <circle r="3.4" fill="#c8382c" stroke="#566a73" />
      </g>
      {/* farmhouse */}
      <rect x="2" y="-20" width="24" height="17" fill="#f3e6cf" stroke="#6b4a2b" strokeWidth="1.4" />
      <path d="M-1,-19 L14,-31 L29,-19Z" fill="#a8432f" stroke="#5c2117" strokeWidth="1.4" strokeLinejoin="round" />
      <rect x="11" y="-13" width="6" height="10" fill="#6b4a2b" />
      {/* a sheep, facing the house */}
      <g transform="translate(36 -4) scale(-0.52 0.52) translate(-21 -23)">
        <ellipse cx="21" cy="35.5" rx="17" ry="2.6" fill="#000" opacity=".22" />
        <Glyph res={4} fill="#fff" fill2="#fff" stroke="#8d8b7a" />
      </g>
    </g>
  );
}
