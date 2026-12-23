// Boxes drawn over a page. Everything is a fraction (0-1) of the visible page, from its top left corner.
import type { Area, PdfTool } from "./api";

export interface Box { x: number; y: number; width: number; height: number }
/** Which edges a handle pulls: -1 left/top, 1 right/bottom, 0 none. */
export interface Handle { x: -1 | 0 | 1; y: -1 | 0 | 1 }
export type Sides = Pick<Extract<PdfTool, { kind: "crop" }>, "left" | "top" | "right" | "bottom">;
export interface BoxRules {
  /** Smallest side. */
  min: number;
  /** width / height in fractions, for boxes that keep their shape. */
  aspect?: number;
  /** How far an edge may travel from its side of the page; 1 is the whole page. */
  reach?: number;
}

/** The most that can be cut from one side. */
export const MAX_CROP = 0.45;
export const NO_CROP: Sides = { left: 0, top: 0, right: 0, bottom: 0 };

const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), Math.max(low, high));
/** Hides the noise of adding fractions, so a full page reads 1 and not 0.9999. */
const tidy = (value: number) => Math.round(value * 1e5) / 1e5;
const tidyBox = ({ x, y, width, height }: Box): Box => ({ x: tidy(x), y: tidy(y), width: tidy(width), height: tidy(height) });

function slide(start: number, size: number, by: number, reach: number) {
  return clamp(start + by, Math.max(0, 1 - reach - size), Math.min(1 - size, reach));
}

export function moveBox<T extends Box>(box: T, dx: number, dy: number, { reach = 1 }: Partial<BoxRules> = {}): T {
  return { ...box, x: tidy(slide(box.x, box.width, dx, reach)), y: tidy(slide(box.y, box.height, dy, reach)) };
}

function stretch(start: number, size: number, edge: -1 | 0 | 1, by: number, { min, reach = 1 }: BoxRules): [start: number, size: number] {
  const end = start + size;
  if (edge < 0) {
    const next = clamp(start + by, 0, Math.min(end - min, reach));
    return [next, end - next];
  }
  if (edge > 0) return [start, clamp(end + by, Math.max(start + min, 1 - reach), 1) - start];
  return [start, size];
}

export function resizeBox<T extends Box>(box: T, handle: Handle, dx: number, dy: number, rules: BoxRules): T {
  const { min, aspect } = rules;
  if (aspect === undefined) {
    const [x, width] = stretch(box.x, box.width, handle.x, dx, rules);
    const [y, height] = stretch(box.y, box.height, handle.y, dy, rules);
    return { ...box, ...tidyBox({ x, y, width, height }) };
  }
  // The opposite corner stays put, so what is left up to the page's edge limits the size.
  const roomX = handle.x < 0 ? box.x + box.width : 1 - box.x;
  const roomY = handle.y < 0 ? box.y + box.height : 1 - box.y;
  const wanted = Math.max(handle.x ? box.width + dx * handle.x : 0, handle.y ? (box.height + dy * handle.y) * aspect : 0);
  const width = clamp(wanted, Math.max(min, min * aspect), Math.min(roomX, roomY * aspect));
  const height = width / aspect;
  return { ...box, ...tidyBox({ x: handle.x < 0 ? box.x + box.width - width : box.x, y: handle.y < 0 ? box.y + box.height - height : box.y, width, height }) };
}

export function boxBetween(ax: number, ay: number, bx: number, by: number): Box {
  const [left, right] = [ax, bx].map((value) => clamp(value, 0, 1)).sort((a, b) => a - b);
  const [top, bottom] = [ay, by].map((value) => clamp(value, 0, 1)).sort((a, b) => a - b);
  return tidyBox({ x: left, y: top, width: right - left, height: bottom - top });
}

/** A centred box that keeps the shape of a picture. Ratios are width / height in real units. */
export function fitBox(pictureRatio: number, pageRatio: number, width: number, maxHeight: number, centerY: number): Box {
  const aspect = pictureRatio / pageRatio;
  const w = Math.min(width, maxHeight * aspect);
  const h = w / aspect;
  return tidyBox({ x: (1 - w) / 2, y: clamp(centerY - h / 2, 0, 1 - h), width: w, height: h });
}

/** Puts the same box on every page, replacing whatever was there. */
export function onEveryPage(box: Box, pages: number): Area[] {
  const { x, y, width, height } = box;
  return Array.from({ length: pages }, (_, i) => ({ page: i + 1, x, y, width, height }));
}

/** Pages that have something on them, in order, with how many. */
export function countByPage(areas: readonly Area[]): [page: number, count: number][] {
  const counts = new Map<number, number>();
  for (const { page } of areas) counts.set(page, (counts.get(page) ?? 0) + 1);
  return [...counts].sort(([a], [b]) => a - b);
}

export function boxFromSides({ left, top, right, bottom }: Sides): Box {
  return tidyBox({ x: left, y: top, width: 1 - left - right, height: 1 - top - bottom });
}

export function sidesFromBox({ x, y, width, height }: Box): Sides {
  const side = (value: number) => tidy(clamp(value, 0, MAX_CROP));
  return { left: side(x), top: side(y), right: side(1 - x - width), bottom: side(1 - y - height) };
}

export const isCropped = (sides: Sides) => Object.values(sides).some((side) => side > 0);
