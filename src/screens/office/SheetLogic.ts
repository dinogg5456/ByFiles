// Decisions of the Excel tools that need no screen.
import type { Change, CompareReport, ReplaceRule, SheetInfo } from "../../lib/api";

export const EXCEL_ROWS = 1_048_576;

/** The engine makes no more files than this from one. */
export const MAX_PARTS = 1000;

/** The engine takes two names as the same when only capitals, accents or spaces differ. */
export const nameKey = (name: string) => name.normalize("NFD").replace(/\p{M}/gu, "").trim().replace(/\s+/g, " ").toLowerCase();
const words = (name: string) =>
  name
    .replace(/(\p{Ll})(\p{Lu})/gu, "$1 $2")
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .split(/[^\p{L}\p{N}º°#]+/u)
    .filter(Boolean);

export interface Source { file: string; /** null when it is the only sheet of its file. */ sheet: string | null; info: SheetInfo }
/** Every sheet that has something, in the order of the files. */
export function sourcesOf(files: readonly { name: string; sheets: readonly SheetInfo[] }[]): Source[] {
  return files.flatMap(({ name, sheets }) => {
    const used = sheets.filter((sheet) => sheet.columns.length > 0);
    return used.map((info) => ({ file: name, sheet: used.length > 1 ? info.name : null, info }));
  });
}

export interface ResultColumn { key: string; name: string; /** Positions of the sources without it. */ missing: number[] }
export function resultColumns(sources: readonly { info: Pick<SheetInfo, "columns"> }[]): ResultColumn[] {
  const found = new Map<string, { name: string; where: Set<number> }>();
  sources.forEach(({ info }, i) => {
    for (const name of info.columns) {
      const key = nameKey(name);
      if (!found.has(key)) found.set(key, { name: name.trim(), where: new Set() });
      found.get(key)!.where.add(i);
    }
  });
  return [...found].map(([key, { name, where }]) => ({ key, name, missing: sources.flatMap((_, i) => (where.has(i) ? [] : [i])) }));
}

const FILLER = new Set(["de", "del", "la", "el", "los", "las", "y", "of", "the"]);
/** Pairs that never appear together and share a word: probably one column with two names. */
export function lookalikes(columns: readonly ResultColumn[], sources: number): [string, string][] {
  const partial = columns.filter((column) => column.missing.length > 0);
  const tokens = new Map(partial.map((column) => [column.key, words(column.name).filter((word) => !FILLER.has(word))]));
  const pairs: [string, string][] = [];
  partial.forEach((a, i) => {
    for (const b of partial.slice(i + 1)) {
      const apart = a.missing.length + b.missing.length >= sources && Array.from({ length: sources }, (_, n) => n).every((n) => a.missing.includes(n) || b.missing.includes(n));
      const [first, second] = [tokens.get(a.key)!, tokens.get(b.key)!];
      const same = first.join("") === second.join("") || first.some((word) => word.length > 2 && second.some((other) => other.startsWith(word) || (other.length > 2 && word.startsWith(other))));
      if (apart && same) pairs.push([a.name, b.name]);
    }
  });
  return pairs;
}

export const totalRows = (sheets: readonly Pick<SheetInfo, "rows">[]) => sheets.reduce((sum, sheet) => sum + sheet.rows, 0);

export function rowParts(rows: number, size: number): number {
  return size > 0 ? Math.ceil(rows / size) : 0;
}
/** A round number that gives at least two files. */
export function niceSize(rows: number): number {
  return [10_000, 5000, 1000, 500, 100, 50, 10, 5].find((size) => size * 2 <= rows) ?? 1;
}
/** First and last row of a part, counting from 1 without the header. */
export function partRange(part: number, rows: number, size: number): [number, number] {
  return [(part - 1) * size + 1, Math.min(rows, part * size)];
}
export function sampleValues(sheet: SheetInfo, column: string): string[] {
  const at = sheet.columns.indexOf(column);
  const values = at < 0 ? [] : sheet.sample.map((row) => (row[at] ?? "").trim()).filter(Boolean);
  return [...new Map(values.toReversed().map((value) => [value.toLowerCase(), value])).values()].toReversed();
}

const STRONG = new Set(["id", "codigo", "cod", "code", "sku", "nit", "rut", "rfc", "cedula", "dni", "matricula", "folio", "clave", "key", "uuid"]);
const GOOD = new Set(["numero", "num", "no", "nº", "n°", "nro", "number", "#", "factura", "invoice", "referencia", "ref", "reference", "pedido", "order", "expediente", "documento"]);
const NEVER = new Set(["postal", "zip", "telefono", "celular", "phone", "fecha", "date", "valor", "total", "importe", "amount", "cantidad", "quantity", "empleados", "estado", "status", "tipo", "type"]);

/** The column that most likely identifies a row, or null. Names decide; the sample can only discard. */
export function guessKey(columns: readonly string[], sheets: readonly SheetInfo[] = []): string | null {
  let best: { name: string; score: number } | null = null;
  for (const name of columns) {
    const list = words(name.replace(/n\.\s*[º°]/gi, "nº"));
    if (list.some((word) => NEVER.has(word))) continue;
    const score = list.reduce((sum, word) => sum + (STRONG.has(word) ? 3 : GOOD.has(word) ? 2 : 0), 0) - list.length * 0.1;
    if (score <= 1 || (best && best.score >= score)) continue;
    const repeats = sheets.some((sheet) => {
      const at = sheet.columns.findIndex((column) => nameKey(column) === nameKey(name));
      const values = at < 0 ? [] : sheet.sample.map((row) => row[at] ?? "");
      return new Set(values).size < values.length;
    });
    if (!repeats) best = { name, score };
  }
  return best?.name ?? null;
}

/** Columns that both versions of some sheet have: with any other, the engine could not match rows. */
export function sharedColumns(before: readonly SheetInfo[], after: readonly SheetInfo[]): string[] {
  const isSingle = before.length === 1 && after.length === 1;
  const shared = new Map<string, string>();
  for (const old of before) {
    const other = isSingle ? after[0] : after.find((sheet) => nameKey(sheet.name) === nameKey(old.name));
    const known = new Set(other?.columns.map(nameKey));
    for (const name of old.columns) if (name.trim() && known.has(nameKey(name)) && !shared.has(nameKey(name))) shared.set(nameKey(name), name);
  }
  return [...shared.values()];
}

export type ChangeFilter = "all" | Change["kind"];
export interface ChangeGroup { sheet: string; changes: { change: Change; /** Not a second cell of the row above. */ first: boolean }[] }
export function groupChanges(changes: readonly Change[], filter: ChangeFilter): ChangeGroup[] {
  const groups = new Map<string, ChangeGroup>();
  for (const change of changes) {
    if (filter !== "all" && change.kind !== filter) continue;
    if (!groups.has(change.sheet)) groups.set(change.sheet, { sheet: change.sheet, changes: [] });
    const list = groups.get(change.sheet)!.changes;
    const last = list.at(-1)?.change;
    list.push({ change, first: !last || change.kind !== "changed" || last.kind !== "changed" || last.row !== change.row });
  }
  return [...groups.values()];
}
export function changeCount(report: CompareReport, filter: ChangeFilter): number {
  if (filter === "added") return report.addedRows;
  if (filter === "removed") return report.removedRows;
  return filter === "changed" ? report.changedCells : report.addedRows + report.removedRows + report.changedCells;
}
export const isUnchanged = (report: CompareReport) => changeCount(report, "all") === 0 && report.onlyBefore.length === 0 && report.onlyAfter.length === 0;

/** When only spaces differ, both values would look equal on screen: draw them. */
export function visibleSpaces(before: string, after: string): [string, string] {
  if (before === after || before.replace(/\s/g, "") !== after.replace(/\s/g, "")) return [before, after];
  return [before.replace(/\s/g, "·"), after.replace(/\s/g, "·")];
}

/** What differs inside two long values, on word boundaries: [same start, different, same end]. Null for short or unrelated ones. */
export function differentPart(before: string, after: string): { before: [string, string, string]; after: [string, string, string] } | null {
  if (Math.min(before.length, after.length) < 24) return null;
  const [a, b] = [before.split(/(\s+)/), after.split(/(\s+)/)];
  let start = 0;
  while (start < Math.min(a.length, b.length) && a[start] === b[start]) start++;
  let end = 0;
  while (end < Math.min(a.length, b.length) - start && a.at(-1 - end) === b.at(-1 - end)) end++;
  if (start + end === 0) return null;
  const cut = (list: string[]): [string, string, string] => [list.slice(0, start).join(""), list.slice(start, list.length - end).join(""), list.slice(list.length - end).join("")];
  return { before: cut(a), after: cut(b) };
}

export type RuleProblem = "same" | "repeated";
export function ruleProblem(rules: readonly ReplaceRule[], index: number): RuleProblem | null {
  const rule = rules[index];
  if (rule.find === "") return null;
  if (rule.find === rule.replace) return "same";
  // Each piece of text is changed once, by the first rule that finds it.
  const text = (value: string) => value.toLowerCase();
  return rules.slice(0, index).some((other) => text(other.find) === text(rule.find) && !other.matchCase && (!other.wholeWord || rule.wholeWord)) ? "repeated" : null;
}
export const usableRules = (rules: readonly ReplaceRule[]) => rules.filter((rule, i) => rule.find !== "" && ruleProblem(rules, i) === null);
