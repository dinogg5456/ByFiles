import { describe, expect, it } from "vitest";
import { cutsEvery, formatPages, parsePages, parseRanges, rangesFromCuts } from "../lib/pages";
import { splitName } from "../lib/paths";
import { formatTime, parseTime } from "../lib/time";

describe("page selections", () => {
  it("reads lists and ranges, once per page", () => {
    expect(parsePages("1-3, 7,2")).toEqual({ ok: true, pages: [1, 2, 3, 7] });
  });
  it.each([
    ["", "syntax"], ["1,", "syntax"], ["a", "syntax"], ["1--3", "syntax"], ["-3", "syntax"], ["5-2", "backwards"], ["0", "outOfRange"], ["9-13", "outOfRange"],
  ])("rejects %j as %s", (text, reason) => {
    expect(parsePages(text, 12)).toMatchObject({ ok: false, reason });
  });
  it("writes the short form and keeps the order", () => {
    expect(formatPages([1, 2, 3, 7])).toBe("1-3,7");
    expect(formatPages([5, 4])).toBe("5,4");
  });
  it("keeps each part of a split as its own file", () => {
    expect(parseRanges("1 - 3, 4", 4)).toEqual({ ok: true, ranges: ["1-3", "4"] });
  });
  it("turns cuts into ranges", () => {
    expect(rangesFromCuts(6, new Set([1, 4]))).toEqual(["1", "2-4", "5-6"]);
    expect(rangesFromCuts(5, cutsEvery(5, 2))).toEqual(["1-2", "3-4", "5"]);
    expect(rangesFromCuts(3, cutsEvery(3, 0))).toEqual(["1-3"]);
  });
});

describe("times", () => {
  it("reads seconds, minutes and hours", () => {
    expect(parseTime("90")).toBe(90);
    expect(parseTime("1:30")).toBe(90);
    expect(parseTime("1:00:01,5")).toBe(3601.5);
    expect(parseTime("  ")).toBeNull();
    expect(parseTime("1:75")).toBeUndefined();
    expect(parseTime("1:3a")).toBeUndefined();
  });
  it("round-trips", () => {
    for (const seconds of [0, 9, 90, 3601, 75.5]) expect(parseTime(formatTime(seconds))).toBe(seconds);
  });
});

it("never loses characters when shortening a name", () => {
  for (const name of ["a.pdf", "Informe anual 2026.pdf", "sin extension pero largo", ".gitignore"]) expect(splitName(name).join("")).toBe(name);
});
