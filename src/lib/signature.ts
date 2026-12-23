// Drawn and scanned signatures. Pure: the canvas work lives in the component.
export type Point = readonly [x: number, y: number];
export type Stroke = readonly Point[];
export interface Bounds { x: number; y: number; width: number; height: number }

/** Points closer than this only add tremor. */
const MIN_STEP = 2.5;

export function addPoint(stroke: Stroke, point: Point): Stroke {
  const last = stroke.at(-1);
  return last && Math.hypot(point[0] - last[0], point[1] - last[1]) < MIN_STEP ? stroke : [...stroke, point];
}

const round = (value: number) => Math.round(value * 100) / 100;

/** SVG path that curves through the middle of each pair of points, so corners of the hand's path disappear. */
export function strokePath(stroke: Stroke): string {
  if (stroke.length === 0) return "";
  const [[x, y]] = stroke;
  // A dot: with round caps, a line of no length still paints.
  if (stroke.length === 1) return `M${round(x)} ${round(y)}h0.01`;
  let path = `M${round(x)} ${round(y)}`;
  for (let i = 1; i < stroke.length - 1; i++) {
    const [cx, cy] = stroke[i];
    const [nx, ny] = stroke[i + 1];
    path += `Q${round(cx)} ${round(cy)} ${round((cx + nx) / 2)} ${round((cy + ny) / 2)}`;
  }
  const [ex, ey] = stroke.at(-1)!;
  return `${path}L${round(ex)} ${round(ey)}`;
}

/** Smallest rectangle around the strokes plus `margin`, or null when nothing is drawn. */
export function strokesBounds(strokes: readonly Stroke[], margin: number): Bounds | null {
  let left = Infinity;
  let top = Infinity;
  let right = -Infinity;
  let bottom = -Infinity;
  for (const [x, y] of strokes.flat()) {
    left = Math.min(left, x);
    top = Math.min(top, y);
    right = Math.max(right, x);
    bottom = Math.max(bottom, y);
  }
  return left > right ? null : { x: left - margin, y: top - margin, width: right - left + 2 * margin, height: bottom - top + 2 * margin };
}

/** Turns paper transparent, in place. Between the two levels it fades, so the ink keeps a soft edge. */
export function removePaper(rgba: Uint8ClampedArray, ink = 150, paper = 215): void {
  for (let i = 0; i < rgba.length; i += 4) {
    // The darkest channel: blue and red ink are far from white in at least one.
    const darkest = Math.min(rgba[i], rgba[i + 1], rgba[i + 2]);
    if (darkest >= paper) rgba[i + 3] = 0;
    else if (darkest > ink) rgba[i + 3] = (rgba[i + 3] * (paper - darkest)) / (paper - ink);
  }
}

/** Smallest rectangle with visible pixels, or null when everything is transparent. */
export function inkBounds(rgba: Uint8ClampedArray, width: number, height: number): Bounds | null {
  let left = width;
  let top = height;
  let right = -1;
  let bottom = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (rgba[(y * width + x) * 4 + 3] <= 16) continue;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = y;
    }
  }
  return right < 0 ? null : { x: left, y: top, width: right - left + 1, height: bottom - top + 1 };
}
