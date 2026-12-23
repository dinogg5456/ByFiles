import { describe, expect, it } from "vitest";
import { boxBetween, boxFromSides, countByPage, fitBox, isCropped, MAX_CROP, moveBox, onEveryPage, resizeBox, sidesFromBox } from "../lib/areas";

const box = { page: 2, x: 0.2, y: 0.3, width: 0.4, height: 0.2 };

describe("areas on a page", () => {
  it("moves without leaving the page and keeps the size and page", () => {
    expect(moveBox(box, 0.1, -0.1)).toEqual({ page: 2, x: 0.3, y: 0.2, width: 0.4, height: 0.2 });
    expect(moveBox(box, 5, -5)).toEqual({ page: 2, x: 0.6, y: 0, width: 0.4, height: 0.2 });
  });
  it("resizes from any edge, with the opposite one still", () => {
    expect(resizeBox(box, { x: 1, y: 0 }, 0.1, 0.9, { min: 0.02 })).toMatchObject({ x: 0.2, y: 0.3, width: 0.5, height: 0.2 });
    expect(resizeBox(box, { x: -1, y: -1 }, 0.1, -0.1, { min: 0.02 })).toMatchObject({ x: 0.3, y: 0.2, width: 0.3, height: 0.3 });
  });
  it("stops at the page's edge and at the smallest size, without flipping", () => {
    expect(resizeBox(box, { x: 1, y: 1 }, 3, 3, { min: 0.02 })).toMatchObject({ x: 0.2, y: 0.3, width: 0.8, height: 0.7 });
    expect(resizeBox(box, { x: -1, y: 0 }, 3, 0, { min: 0.05 })).toMatchObject({ x: 0.55, width: 0.05 });
  });
  it("keeps the shape of a signature, even against the edge", () => {
    const grown = resizeBox(box, { x: 1, y: 1 }, 3, 0, { min: 0.02, aspect: 2 });
    expect(grown).toMatchObject({ x: 0.2, y: 0.3, width: 0.8, height: 0.4 });
    const fromTopLeft = resizeBox(box, { x: -1, y: -1 }, -0.1, 0, { min: 0.02, aspect: 2 });
    expect(fromTopLeft).toMatchObject({ x: 0.1, y: 0.25, width: 0.5, height: 0.25 });
    const small = resizeBox(box, { x: 1, y: 1 }, -3, -3, { min: 0.02, aspect: 2 });
    expect(small.width / small.height).toBeCloseTo(2);
    expect(small.height).toBeGreaterThanOrEqual(0.02);
  });
  it("draws a box in any direction, inside the page", () => {
    expect(boxBetween(0.8, 0.9, 0.5, 1.4)).toEqual({ x: 0.5, y: 0.9, width: 0.3, height: 0.1 });
  });
  it("fits a picture in its real shape", () => {
    // Three times wider than tall, on a page half as wide as tall.
    const fitted = fitBox(3, 0.5, 0.3, 0.2, 0.8);
    expect(fitted).toEqual({ x: 0.35, y: 0.775, width: 0.3, height: 0.05 });
  });
  it("maps to pages", () => {
    expect(onEveryPage(box, 3).map((area) => area.page)).toEqual([1, 2, 3]);
    expect(onEveryPage(box, 1)[0]).toEqual({ ...box, page: 1 });
    expect(countByPage([{ ...box, page: 9 }, box, { ...box, page: 9 }])).toEqual([[2, 1], [9, 2]]);
  });
});

describe("crop", () => {
  const rules = { min: 0.1, reach: MAX_CROP };
  it("goes from sides to frame and back", () => {
    const sides = { left: 0.1, top: 0, right: 0.25, bottom: 0.05 };
    expect(boxFromSides(sides)).toEqual({ x: 0.1, y: 0, width: 0.65, height: 0.95 });
    expect(sidesFromBox(boxFromSides(sides))).toEqual(sides);
    expect(isCropped(sides)).toBe(true);
    expect(isCropped(sidesFromBox({ x: 0, y: 0, width: 1, height: 1 }))).toBe(false);
  });
  it("never cuts more than the limit from one side", () => {
    const full = boxFromSides({ left: 0, top: 0, right: 0, bottom: 0 });
    expect(sidesFromBox(resizeBox(full, { x: -1, y: 1 }, 0.9, -0.9, rules))).toEqual({ left: MAX_CROP, top: 0, right: 0, bottom: MAX_CROP });
    const moved = moveBox({ x: 0.4, y: 0, width: 0.3, height: 1 }, 0.9, 0, rules);
    expect(moved).toEqual({ x: MAX_CROP, y: 0, width: 0.3, height: 1 });
  });
});
