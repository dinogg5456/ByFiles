import type { ReactNode } from "react";
import type { Art } from "../lib/formats";

// Drawn with currentColor on a 240x200 board, cropped by the sheet's right and bottom edges.
const line = (x: number, y: number, width: number, height = 7, opacity = 1) => <rect key={`${x},${y}`} x={x} y={y} width={width} height={height} rx={height / 2} opacity={opacity} />;
const WAVE = [18, 34, 58, 92, 70, 118, 150, 104, 132, 88, 160, 126, 74, 108, 62, 90, 46, 66, 30, 20];
const TEXT_LINES = [150, 160, 142, 156, 96, 0, 152, 160, 146, 158, 120];

const ART: Record<Art, ReactNode> = {
  pdf: (
    <>
      {line(50, 26, 96, 14)}
      {[150, 160, 118].map((width, i) => line(50, 56 + i * 17, width, 7, 0.6))}
      <rect x="50" y="112" width="74" height="66" rx="4" opacity=".9" />
      {[76, 70, 76, 52].map((width, i) => line(136, 116 + i * 17, width, 7, 0.6))}
      {[160, 140].map((width, i) => line(50, 192 + i * 17, width, 7, 0.6))}
    </>
  ),
  text: (
    <>
      {line(50, 24, 120, 15)}
      {TEXT_LINES.map((width, i) => (width ? line(50, 58 + i * 16, width, 7, 0.6) : null))}
    </>
  ),
  code: (
    <>
      {([[50, 70], [68, 104], [86, 62], [86, 96], [86, 40], [68, 30], [68, 88], [86, 74], [68, 24], [50, 16]] as const).map(([x, width], i) => (
        <g key={i}>
          {line(x, 26 + i * 18, width, 8, i % 3 === 1 ? 1 : 0.6)}
          {i % 3 === 1 ? line(x + width + 10, 26 + i * 18, 34, 8, 0.45) : null}
        </g>
      ))}
    </>
  ),
  grid: (
    <>
      <rect x="44" y="24" width="220" height="26" opacity=".85" />
      {[0, 1, 2, 3, 4, 5].map((row) =>
        [0, 1, 2, 3].map((col) => (
          <rect key={`${row}${col}`} x={44 + col * 52} y={54 + row * 28} width="48" height="24" opacity={(row * 3 + col * 5) % 7 === 0 ? 0.85 : 0.35} />
        )),
      )}
    </>
  ),
  slides: (
    <>
      <rect x="40" y="34" width="220" height="136" rx="5" opacity=".3" />
      {line(58, 52, 88, 12)}
      {[34, 58, 46, 74].map((height, i) => (
        <rect key={i} x={58 + i * 24} y={152 - height} width="16" height={height} opacity={i === 3 ? 1 : 0.65} />
      ))}
      <path d="M196 84a34 34 0 1 1-34 34h34Z" opacity=".65" />
      <path d="M188 76v34h-34a34 34 0 0 1 34-34Z" />
    </>
  ),
  photo: (
    <>
      <rect x="40" y="24" width="220" height="190" rx="4" opacity=".22" />
      <circle cx="92" cy="70" r="19" />
      <path d="M40 176 96 116l34 34 52-66 78 92v40H40Z" opacity=".55" />
      <path d="m40 200 62-44 40 26 48-32 70 50v20H40Z" opacity=".9" />
    </>
  ),
  wave: (
    <>
      {WAVE.map((height, i) => (
        <rect key={i} x={18 + i * 12} y={100 - height / 2} width="6.500" height={height} rx="3.250" opacity={i % 4 === 2 ? 1 : 0.62} />
      ))}
    </>
  ),
  film: (
    <>
      <path fillRule="evenodd" opacity=".35" d="M36 18h230v164H36Zm12 10v14h16V28Zm34 0v14h16V28Zm34 0v14h16V28Zm34 0v14h16V28Zm34 0v14h16V28Zm34 0v14h16V28ZM48 158v14h16v-14Zm34 0v14h16v-14Zm34 0v14h16v-14Zm34 0v14h16v-14Zm34 0v14h16v-14Zm34 0v14h16v-14ZM48 52v96h200V52Z" />
      <path d="M118 66v68a5 5 0 0 0 7.600 4.300l56-34a5 5 0 0 0 0-8.600l-56-34a5 5 0 0 0-7.600 4.300Z" />
    </>
  ),
  zip: (
    <>
      {Array.from({ length: 9 }, (_, i) => (
        <rect key={i} x={i % 2 ? 138 : 120} y={i * 12} width="18" height="9" opacity=".75" />
      ))}
      <path fillRule="evenodd" d="M124 112h28l8 56a12 12 0 0 1-12 13h-20a12 12 0 0 1-12-13Zm8 34v18h12v-18Z" />
    </>
  ),
  folder: (
    <>
      <path d="M48 56a10 10 0 0 1 10-10h52l18 20h140v30H48Z" opacity=".5" />
      <path d="M48 84h220v140H48Z" opacity=".85" />
    </>
  ),
};

export function SheetArt({ art }: { art: Art }) {
  return (
    <svg className="sheet-art" viewBox="0 0 240 200" preserveAspectRatio="xMaxYMid slice" fill="currentColor" aria-hidden>
      {ART[art]}
    </svg>
  );
}
