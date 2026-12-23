import { describe, expect, it } from "vitest";
import type { Change, CompareReport, ReplaceRule, SheetInfo } from "../lib/api";
import { differentPart, groupChanges, guessKey, isUnchanged, lookalikes, niceSize, partRange, resultColumns, rowParts, ruleProblem, sampleValues, sharedColumns, sourcesOf, usableRules, visibleSpaces } from "../screens/office/SheetLogic";
import { createScan, type Outcome } from "../screens/office/SheetScan";

const sheet = (columns: string[], sample: string[][] = [], name = "Hoja1"): SheetInfo => ({ name, columns, rows: sample.length, sample });
const rule = (find: string, change: Partial<ReplaceRule> = {}): ReplaceRule => ({ find, replace: "x", matchCase: false, wholeWord: false, ...change });

describe("joining", () => {
  it("skips empty sheets and names the sheet only when a file has several", () => {
    const sources = sourcesOf([{ name: "a.xlsx", sheets: [sheet(["A"]), sheet([])] }, { name: "b.xlsx", sheets: [sheet(["A"], [], "Uno"), sheet(["A"], [], "Dos")] }]);
    expect(sources.map(({ file, sheet: name }) => [file, name])).toEqual([["a.xlsx", null], ["b.xlsx", "Uno"], ["b.xlsx", "Dos"]]);
  });
  it("matches columns whatever their capitals, accents and spaces, and says where each is missing", () => {
    const columns = resultColumns([{ info: { columns: ["Fecha", "Cliente"] } }, { info: { columns: [" fécha", "Descuento"] } }]);
    expect(columns.map(({ name, missing }) => [name, missing])).toEqual([["Fecha", []], ["Cliente", [1]], ["Descuento", [0]]]);
  });
  it("suspects one column with two names only if they never meet", () => {
    const pairs = (lists: string[][]) => lookalikes(resultColumns(lists.map((columns) => ({ info: { columns } }))), lists.length);
    expect(pairs([["Cliente"], ["Nombre del cliente"], ["Cliente"]])).toEqual([["Cliente", "Nombre del cliente"]]);
    expect(pairs([["Cliente", "Nombre del cliente"], ["Cliente"]])).toEqual([]);
    expect(pairs([["Cliente"], ["Descuento"]])).toEqual([]);
    expect(pairs([["Fecha de pago"], ["Valor de venta"]])).toEqual([]);
    expect(pairs([["Teléfono"], ["TELEFONO"]])).toEqual([]);
  });
});

describe("splitting", () => {
  it("counts files and their rows", () => {
    expect(rowParts(1284, 500)).toBe(3);
    expect(rowParts(1000, 500)).toBe(2);
    expect(rowParts(10, 0)).toBe(0);
    expect(partRange(3, 1284, 500)).toEqual([1001, 1284]);
  });
  it("suggests a size that really splits", () => {
    for (const rows of [2, 9, 14, 320, 1284, 90_000]) expect(rowParts(rows, niceSize(rows))).toBeGreaterThan(1);
  });
  it("lists different sample values", () => {
    expect(sampleValues(sheet(["A", "B"], [["1", "Cali"], ["2", " Cali "], ["3", ""], ["4", "Bogotá"]]), "B")).toEqual(["Cali", "Bogotá"]);
  });
});

describe("the column that identifies a row", () => {
  it.each([
    [["Fecha", "N.º factura", "Cliente"], "N.º factura"],
    [["Nombre", "ID"], "ID"],
    [["Cliente", "clienteId"], "clienteId"],
    [["Producto", "Código"], "Código"],
    [["Código postal", "Ciudad"], null],
    [["Número de empleados", "Fecha factura", "Valor"], null],
    [["Invoice number", "Order date"], "Invoice number"],
    [[], null],
  ])("in %j is %s", (columns, key) => expect(guessKey(columns)).toBe(key));
  it("does not trust one that repeats", () => {
    expect(guessKey(["Factura", "Línea"], [sheet(["Factura", "Línea"], [["F1", "1"], ["F1", "2"]])])).toBeNull();
  });
  it("offers what both files have", () => {
    expect(sharedColumns([sheet(["ID", "Valor", "Nota"])], [sheet(["id ", "Valor"])])).toEqual(["ID", "Valor"]);
  });
  it("only looks between sheets that are compared with each other", () => {
    const [a, b, c] = [sheet(["ID"], [], "Uno"), sheet(["Nota"], [], "uno"), sheet(["ID"], [], "Dos")];
    expect(sharedColumns([a], [b, c])).toEqual([]);
  });
});

describe("changes", () => {
  const change = (kind: Change["kind"], row: number, name = "A"): Change => ({ kind, sheet: name, row, column: kind === "changed" ? "C" : null, before: "", after: "" });
  it("groups by sheet and by row", () => {
    const groups = groupChanges([change("changed", 2), change("changed", 2), change("removed", 2), change("changed", 3), change("added", 9, "B")], "all");
    expect(groups.map((group) => [group.sheet, group.changes.map((item) => item.first)])).toEqual([["A", [true, false, true, true]], ["B", [true]]]);
  });
  it("filters by kind", () => {
    expect(groupChanges([change("changed", 2), change("added", 4)], "added").flatMap((group) => group.changes)).toHaveLength(1);
  });
  it("does not call it unchanged when a sheet is missing", () => {
    const report: CompareReport = { addedRows: 0, removedRows: 0, changedCells: 0, onlyBefore: [], onlyAfter: [], changes: [] };
    expect(isUnchanged(report)).toBe(true);
    expect(isUnchanged({ ...report, onlyAfter: ["Hoja2"] })).toBe(false);
  });
  it("draws spaces only when nothing else differs", () => {
    expect(visibleSpaces("Café Origen", "Café Origen ")).toEqual(["Café·Origen", "Café·Origen·"]);
    expect(visibleSpaces("a b", "a c")).toEqual(["a b", "a c"]);
  });
  it("finds what differs inside long values", () => {
    expect(differentPart("Entregar en la portería del edificio", "Entregar en la bodega del edificio")).toEqual({ before: ["Entregar en la ", "portería", " del edificio"], after: ["Entregar en la ", "bodega", " del edificio"] });
    expect(differentPart("1200", "1500")).toBeNull();
  });
});

describe("replacing rules", () => {
  it("leaves out empty, useless and repeated ones", () => {
    const rules = [rule("Ana"), rule(""), rule("x"), rule("ANA"), rule("Luis")];
    expect(rules.map((_, i) => ruleProblem(rules, i))).toEqual([null, null, "same", "repeated", null]);
    expect(usableRules(rules).map(({ find }) => find)).toEqual(["Ana", "Luis"]);
  });
  it("lets a wider rule follow a narrower one", () => {
    expect(ruleProblem([rule("Ana", { matchCase: true }), rule("ana")], 1)).toBeNull();
    expect(ruleProblem([rule("Ana", { wholeWord: true }), rule("ana")], 1)).toBeNull();
  });
});

describe("asking about many files", () => {
  function setup(limit: number) {
    const open = new Map<string, (value: string) => void>();
    const answers: [string, string, Outcome<string>][] = [];
    let most = 0;
    const scan = createScan<string, string>(limit, (path, input) => new Promise((resolve) => {
      open.set(`${path}/${input}`, resolve);
      most = Math.max(most, open.size);
    }), (...answer) => answers.push(answer));
    const finish = async (key: string) => {
      const resolve = open.get(key)!;
      open.delete(key);
      resolve(key);
      await new Promise((done) => setTimeout(done));
    };
    return { scan, open, answers, finish, most: () => most };
  }
  it("never asks more than the limit at a time, and does not ask twice", async () => {
    const { scan, open, answers, finish, most } = setup(3);
    const paths = ["a", "b", "c", "d", "e"];
    scan.sync(paths, "1");
    scan.sync(paths, "1");
    expect([...open.keys()]).toEqual(["a/1", "b/1", "c/1"]);
    while (open.size) await finish([...open.keys()][0]);
    expect(answers).toHaveLength(5);
    expect(most()).toBe(3);
  });
  it("drops stale answers and those of removed files", async () => {
    const { scan, open, answers, finish } = setup(2);
    scan.sync(["a", "b"], "1");
    scan.sync(["a"], "2");
    await finish("b/1");
    await finish("a/1");
    expect(answers).toEqual([]);
    await finish("a/2");
    expect(answers).toEqual([["a", "2", { ok: true, value: "a/2" }]]);
    expect(open.size).toBe(0);
  });
  it("asks again after a refresh, even during a request", async () => {
    const { scan, answers, finish } = setup(1);
    scan.sync(["a"], "1");
    scan.refresh("a");
    await finish("a/1");
    expect(answers).toEqual([]);
    await finish("a/1");
    expect(answers).toHaveLength(1);
  });
});
