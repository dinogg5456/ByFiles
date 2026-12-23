import { describe, expect, it } from "vitest";
import type { ExtractedValue, NameFacts } from "../lib/api";
import {
  cleanName, columnLetter, countUses, documentNames, fieldKey, fieldsProblem, findMarks, mergeCells, nextPending, parseDate, parseNumber, parseValue, planNames, proposeName, relink, safeName, showValue,
  snapSelection, splitParagraph, styleValue, suggestLinks, toFillFields, uniqueName, unknownColumns, unread, type Cell, type Link, type NameRow, type TaughtField,
} from "../lib/learn";
import { createLanes, createReading } from "../screens/office/LearnReading";

const area = (x = 0.1) => ({ page: 1, x, y: 0.2, width: 0.2, height: 0.05 });
const field = (id: string, change: Partial<TaughtField> = {}): TaughtField => ({ id, name: id, named: true, kindChosen: true, kind: "text", area: area(), anchor: null, source: null, text: "", state: "read", ...change });
const value = (text: string, certainty: ExtractedValue["certainty"] = "sure"): ExtractedValue => ({ value: text, text, certainty, area: area() });
const cell = (certainty: ExtractedValue["certainty"], reviewed = false): Cell => ({ ...value("x", certainty), key: "", reviewed, edited: false });
const link = (find: string, column: string | null, mark = false): Link => ({ find, column, mark });
const tick = () => new Promise((resolve) => setTimeout(resolve));

/** Work that ends when the test says so. */
function controlled<T>() {
  const calls: { key: string; resolve: (value: T) => void; reject: (error: unknown) => void }[] = [];
  return { calls, work: (key: string) => new Promise<T>((resolve, reject) => calls.push({ key, resolve, reject })) };
}

describe("values", () => {
  it("reads dates as people write them in each language", () => {
    expect(parseDate("3/4/2026", "es")).toBe("2026-04-03");
    expect(parseDate("3/4/2026", "en")).toBe("2026-03-04");
    expect(parseDate("25/12/26", "en")).toBe("2026-12-25");
    expect(parseDate("12 de Marzo de 2026", "es")).toBe("2026-03-12");
    expect(parseDate("March 12, 2026", "en")).toBe("2026-03-12");
    expect(parseDate("31/02/2026", "es")).toBeNull();
    expect(parseDate("mañana", "es")).toBeNull();
  });
  it("reads amounts with either decimal mark", () => {
    expect(parseNumber("$ 1.234.567,50", "es")).toBe("1234567.50");
    expect(parseNumber("1,234.5", "es")).toBe("1234.5");
    expect(parseNumber("1.234", "es")).toBe("1234");
    expect(parseNumber("1.234", "en")).toBe("1.234");
    expect(parseNumber("(1.200)", "es")).toBe("-1200");
    expect(parseNumber("12a", "es")).toBeNull();
  });
  it("gives back the same value after showing it", () => {
    for (const locale of ["es", "en"]) {
      for (const number of ["0.5", "-1234567.25", "1234", "999"]) expect(parseValue("number", showValue("number", number, locale), locale)).toBe(number);
      expect(parseValue("date", showValue("date", "2026-07-04", locale), locale)).toBe("2026-07-04");
    }
  });
});

describe("teaching", () => {
  it("names columns without repeating them", () => {
    expect(uniqueName("Total", ["total", "Total 2"])).toBe("Total 3");
    expect([0, 25, 26, 701].map(columnLetter)).toEqual(["A", "Z", "AA", "ZZ"]);
  });
  it("says what is missing before reading", () => {
    expect(fieldsProblem([])).toBe("none");
    expect(fieldsProblem([field("a"), field("b", { name: " " })])).toBe("noName");
    expect(fieldsProblem([field("a"), field("b", { name: "A" })])).toBe("repeated");
    expect(fieldsProblem([field("a")])).toBeNull();
  });
  it("keeps corrections unless the box moved", () => {
    const before = field("a");
    const cells = { a: { ...value("mine"), key: fieldKey(before), reviewed: true, edited: true } };
    expect(mergeCells(cells, [field("a", { kind: "number" })], [value("new")]).a.value).toBe("mine");
    expect(mergeCells(cells, [field("a", { area: area(0.5) })], [value("new")]).a.value).toBe("new");
  });
  it("does not read again for a new name", () => {
    const cells = mergeCells({}, [field("a")], [value("x")]);
    expect(unread(cells, [field("a", { name: "Otro" })])).toHaveLength(0);
    expect(unread(cells, [field("a", { area: area(0.3) })])).toHaveLength(1);
  });
  it("walks the doubtful cells row by row and starts over", () => {
    const cells: Record<string, Cell> = { "1a": cell("sure"), "1b": cell("doubt"), "2a": cell("missing"), "2b": cell("doubt", true) };
    const next = (from: { path: string; field: string } | null, step?: 1 | -1) => nextPending(["1", "2"], ["a", "b"], ({ path, field: id }) => cells[path + id], from, step);
    expect(next(null)).toEqual({ path: "1", field: "b" });
    expect(next({ path: "1", field: "b" })).toEqual({ path: "2", field: "a" });
    expect(next({ path: "2", field: "a" })).toEqual({ path: "1", field: "b" });
    expect(next(null, -1)).toEqual({ path: "2", field: "a" });
  });
});

describe("reading many documents", () => {
  const toError = () => ({ code: "io" as const, detail: "" });
  it("runs a few at a time and ignores the answer of a replaced task", async () => {
    const { calls, work } = controlled<string>();
    const lanes = createLanes(2);
    const answers: string[] = [];
    const add = (key: string, name: string) => lanes.add(key, { start: () => {}, work: () => work(name), done: (text) => answers.push(text), failed: () => answers.push("failed") });
    add("1", "old");
    add("2", "two");
    add("3", "three");
    add("1", "new");
    expect(calls.map((call) => call.key)).toEqual(["old", "two"]);
    calls[0].resolve("old");
    await tick();
    calls[1].reject(new Error());
    await tick();
    expect(calls.map((call) => call.key)).toEqual(["old", "two", "three", "new"]);
    calls[3].resolve("new");
    await tick();
    lanes.drop("3");
    calls[2].resolve("three");
    await tick();
    expect(answers).toEqual(["failed", "new"]);
  });
  it("keeps a correction made while another column is being read", async () => {
    const { calls, work } = controlled<ExtractedValue[]>();
    const reading = createReading(work, toError);
    reading.read(["f"], [field("a")]);
    calls[0].resolve([value("1", "doubt")]);
    await tick();
    reading.read(["f"], [field("a"), field("b", { area: area(0.6) })]);
    reading.review("f", "a", { value: "7", text: "7" });
    calls[1].resolve([value("2")]);
    await tick();
    const { cells, state } = reading.store.get().f;
    expect([state, cells.a.value, cells.a.reviewed, cells.b.value]).toEqual(["done", "7", true, "2"]);
  });
  it("stops, goes on and does not bring back a removed file", async () => {
    const { calls, work } = controlled<ExtractedValue[]>();
    const reading = createReading(work, toError);
    reading.read(["f", "g"], [field("a")]);
    reading.stop();
    calls[0].resolve([value("late")]);
    await tick();
    expect(reading.store.get().f).toMatchObject({ state: "stopped", cells: {} });
    reading.read(["f"], [field("a")]);
    reading.forget(["g"]);
    calls[1].resolve([value("late")]);
    calls[2].resolve([value("1")]);
    await tick();
    expect(Object.keys(reading.store.get())).toEqual(["f"]);
    expect(reading.store.get().f.cells.a.value).toBe("1");
  });
});

describe("filling documents", () => {
  const columns = ["Nombre", "Cédula", "Nombre completo"];
  it("links marks to columns whatever their accents, and leaves quotations alone", () => {
    expect(findMarks(["{{nombre}} con {{ CEDULA }} y {{Firma}}, «EL CLIENTE» y «Nombre»"], columns)).toEqual([link("{{nombre}}", "Nombre", true), link("{{ CEDULA }}", "Cédula", true), link("{{Firma}}", null, true), link("«Nombre»", "Nombre", true)]);
  });
  it("keeps the decisions that still make sense with another list", () => {
    const links = [link("{{Nombre}}", "", true), link("Juan", "Ciudad"), link("gone", "Nombre")];
    expect(relink(links, ["{{Nombre}} Juan"], columns)).toEqual([link("{{Nombre}}", "", true), link("Juan", null)]);
    expect(toFillFields([...links, link("", "Nombre")])).toEqual([{ find: "Juan", column: "Ciudad" }, { find: "gone", column: "Nombre" }]);
  });
  it("prefers the longest text and treats symbols as plain text", () => {
    expect(splitParagraph("Ana Ruiz (a+b)", ["Ana", "Ana Ruiz", "(a+b)"]).map(({ text, link: index, start }) => [text, index, start])).toEqual([["Ana Ruiz", 1, 0], [" ", null, 8], ["(a+b)", 2, 9]]);
    expect(splitParagraph("", ["x"])).toEqual([]);
  });
  it("finds short texts inside other words", () => {
    expect(countUses("Ana", ["Ana vive en Anapoima"])).toEqual({ count: 2, inside: "Anapoima" });
    expect(countUses("", ["x"]).count).toBe(0);
  });
  it("completes the words of a selection", () => {
    const text = "de Juan Pérez, mayor";
    const place = snapSelection(text, 2, 10)!;
    expect(text.slice(place.start, place.end)).toBe("Juan Pérez");
    expect(snapSelection("a  b", 1, 3)).toBeNull();
  });
  it("writes dates and decimals in the chosen style", () => {
    expect(styleValue("2026-12-31", { date: "long", decimalComma: true })).toBe("31 de diciembre de 2026");
    expect(styleValue("2026-12-31", { date: "long", decimalComma: false })).toBe("December 31, 2026");
    expect(styleValue("12.5", { date: "dmy", decimalComma: true })).toBe("12,5");
    expect(styleValue("1.2.3", { date: "dmy", decimalComma: true })).toBe("1.2.3");
  });
  it("recognises the values of a row in a finished document", () => {
    expect(suggestLinks(["Juan Pérez, 31/12/2026"], ["Nombre", "Fecha"], [["Otra Persona", "2025-01-01"], ["Juan Pérez", "2026-12-31"]], [])).toEqual([link("Juan Pérez", "Nombre"), link("31/12/2026", "Fecha")]);
  });
  it("names documents as Rust does", () => {
    const names = documentNames("{Nombre completo} {Nombre}", "Carta", columns, [["A/B", "", "Ana"], ["a/b", "", "ana"], ["", "", ""]], 12);
    expect(names).toEqual(["Ana A_B", "ana a_b (2)", "Carta 03"]);
    expect(unknownColumns("{Nombre} {Ciudad}", columns)).toEqual(["Ciudad"]);
    expect([safeName("con"), safeName("fin. ")]).toEqual(["_con", "fin"]);
  });
});

describe("renaming", () => {
  const facts: NameFacts = { date: "2026-03-14", kind: "invoice", issuer: "Energía S.A.", number: "F/22", total: "1234.5", title: null };
  const none: NameFacts = { date: null, kind: null, issuer: null, number: null, total: null, title: null };
  const propose = (parts: Parameters<typeof proposeName>[0], from = facts) => proposeName(parts, " - ", from, "scan1", () => "Factura", "es");
  const row = (stem: string, wanted: string, change: Partial<NameRow> = {}): NameRow => ({ path: `C:\\a\\${stem}.pdf`, folder: "C:\\a", stem, extension: ".pdf", wanted, included: true, ...change });
  const plan = (rows: NameRow[]) => [...planNames(rows).values()];

  it("skips what the document does not have together with its separator", () => {
    expect(propose(["date", "title", "kind", "number"]).name).toBe("2026-03-14 - Factura - F-22");
    expect(propose(["total"])).toMatchObject({ name: "1.234,5", enough: true });
    expect(propose(["date", "kind"], none)).toMatchObject({ name: "scan1", enough: false });
    expect(propose(["date", "kind"], { ...none, kind: "invoice" }).enough).toBe(false);
  });
  it("cleans what Windows does not allow", () => {
    expect(cleanName(' a/b: "c"?  d. ')).toBe("a-b- c d");
    expect(cleanName("nul")).toBe("_nul");
  });
  it("numbers repeated names, also against files that stay", () => {
    expect(plan([row("1", "X"), row("2", "x"), row("3", "3", { included: false }), row("4", "3")]).map(({ name, repeated }) => [name, repeated])).toEqual([["X", false], ["x (2)", true], ["3", false], ["3 (2)", true]]);
  });
  it("does not confuse a file with itself, another folder or another extension", () => {
    expect(plan([row("a", "A")])[0]).toMatchObject({ name: "A", repeated: false, same: false });
    expect(plan([row("1", "X"), row("2", "X", { folder: "C:\\b" }), row("3", "X", { extension: ".docx" })]).every(({ name }) => name === "X")).toBe(true);
    expect(plan([row("1", " .")])[0].empty).toBe(true);
  });
});
