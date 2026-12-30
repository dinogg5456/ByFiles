import { describe, expect, it } from "vitest";
import type { FoundLink, LinkItem } from "../lib/api";
import { firstChoice, readCut, requestsFor, splitLinks, type Look } from "../lib/links";

const item = (change: Partial<LinkItem> = {}): LinkItem => ({ url: "https://youtu.be/a", index: null, title: "A", author: null, duration: 100, height: 1080, thumbnail: null, live: false, ...change });
const found = (items: LinkItem[], list = false): FoundLink => ({ title: "x", list, more: false, items });
const look = (change: Partial<Look>): Look => ({ id: 1, url: "u", state: "ready", error: null, found: found([item()]), chosen: new Set([0]), cuts: {}, ...change });

describe("links", () => {
  it("finds the links in whatever was pasted", () => {
    expect(splitLinks("mira https://youtu.be/a\nhttps://youtu.be/a, www.tiktok.com/@nasa/video/1 hola")).toEqual(["https://youtu.be/a", "www.tiktok.com/@nasa/video/1"]);
    expect(splitLinks("  ")).toEqual([]);
    expect(splitLinks("https://example.com/v")).toEqual(["https://example.com/v"]);
  });
  it("takes a video or a post whole, and lets a list be picked", () => {
    expect([...firstChoice(found([item()]))]).toEqual([0]);
    expect([...firstChoice(found([item({ index: 1 }), item({ index: 2 })], true))]).toEqual([0, 1]);
    expect(firstChoice(found([item(), item()], true)).size).toBe(0);
    expect(firstChoice(found([item({ live: true })])).size).toBe(0);
  });
  it("reads a cut", () => {
    expect(readCut(undefined, 100)).toEqual({ start: null, end: null, problem: null });
    expect(readCut({ from: "0:10", to: "1:00" }, 100)).toEqual({ start: 10, end: 60, problem: null });
    expect(readCut({ from: "0", to: "5:00" }, 100)).toEqual({ start: null, end: null, problem: null });
    expect(readCut({ from: "abc", to: "" }, 100).problem).toBe("format");
    expect(readCut({ from: "20", to: "10" }, null).problem).toBe("order");
    expect(readCut({ from: "2:00", to: "" }, 100).problem).toBe("beyond");
  });
  it("asks only for what was chosen, and for nothing with a wrong cut", () => {
    const target = { kind: "mp3", kbps: 192 } as const;
    const two = look({ found: found([item(), item({ index: 2, title: "B" })], true), chosen: new Set([1]), cuts: { 0: { from: "x", to: "" }, 1: { from: "5", to: "" } } });
    expect(requestsFor([two], target)).toEqual([{ url: "https://youtu.be/a", index: 2, title: "B", target, start: 5, end: null }]);
    expect(requestsFor([two, look({ cuts: { 0: { from: "x", to: "" } } })], target)).toBeNull();
  });
});
