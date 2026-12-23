import { describe, expect, it } from "vitest";
import type { PdfInfo } from "../lib/api";
import { metadataTool, metaValues, pdfRequest } from "../lib/pdfRequest";
import { addPoint, inkBounds, removePaper, strokePath, strokesBounds, type Stroke } from "../lib/signature";

describe("signature", () => {
  it("ignores tremor", () => {
    const stroke: Stroke = [[10, 10]];
    expect(addPoint(stroke, [11, 10])).toBe(stroke);
    expect(addPoint(stroke, [14, 10])).toHaveLength(2);
  });
  it("starts and ends where the hand did", () => {
    expect(strokePath([[0, 0], [10, 10], [20, 0]])).toBe("M0 0Q10 10 15 5L20 0");
    expect(strokePath([[3, 4]])).toBe("M3 4h0.01");
    expect(strokePath([])).toBe("");
  });
  it("crops to what is drawn", () => {
    expect(strokesBounds([[[10, 20], [30, 25]], [[12, 60]]], 5)).toEqual({ x: 5, y: 15, width: 30, height: 50 });
    expect(strokesBounds([], 5)).toBeNull();
  });
  it("removes white paper, keeps blue ink and finds its edges", () => {
    // 3 x 2 pixels: paper everywhere except blue ink in the middle of the second row.
    const pixels = new Uint8ClampedArray(Array.from({ length: 6 }, (_, i) => (i === 4 ? [30, 50, 220, 255] : [250, 250, 245, 255])).flat());
    removePaper(pixels);
    expect(pixels[3]).toBe(0);
    expect(pixels[4 * 4 + 3]).toBe(255);
    expect(inkBounds(pixels, 3, 2)).toEqual({ x: 1, y: 1, width: 1, height: 1 });
    expect(inkBounds(new Uint8ClampedArray(24), 3, 2)).toBeNull();
  });
});

describe("requests", () => {
  const known: Record<string, string> = { b: "secreta" };
  const passwordFor = (path: string) => known[path];
  it("lines up the passwords of a merge with its files", () => {
    expect(pdfRequest(["a", "b", "c"], { kind: "merge" }, passwordFor)).toEqual({ inputs: ["a", "b", "c"], tool: { kind: "merge" }, passwords: [null, "secreta", null] });
    expect(pdfRequest(["a", "c"], { kind: "merge" }, passwordFor)).toEqual({ inputs: ["a", "c"], tool: { kind: "merge" } });
  });
  it("sends a single password to the other tools", () => {
    expect(pdfRequest(["b"], { kind: "compress", quality: 65 }, passwordFor)).toMatchObject({ password: "secreta" });
    expect(pdfRequest(["a"], { kind: "compress", quality: 65 }, passwordFor)).toMatchObject({ password: null });
  });
  it("changes only the edited properties", () => {
    const info: PdfInfo = { pages: 3, title: "Informe", author: "Ana", subject: null, keywords: null, creator: "Word", encrypted: false };
    const before = metaValues(info);
    expect(metadataTool(before, before, false)).toBeNull();
    expect(metadataTool(before, { ...before, title: "Informe 2026", author: " " }, false)).toEqual({ kind: "metadata", title: "Informe 2026", author: "", subject: null, keywords: null, clear: false });
  });
  it("clears everything and keeps what is typed afterwards", () => {
    const before = { title: "Informe", author: "Ana", subject: "", keywords: "" };
    expect(metadataTool(before, { ...before, title: "", author: "" }, true)).toMatchObject({ title: null, author: null, clear: true });
    expect(metadataTool(before, { ...before, author: "" }, true)).toMatchObject({ title: "Informe", author: null, clear: true });
  });
});
