// Pure rules of "Documentos a Excel", "Excel a documentos" and "Renombrar".
import type { Anchor, Area, ExtractedValue, ExtractField, ExtractTemplate, FieldKind, FillField, NameFacts, TextStyle } from "./api";

/** Same text apart from accents, capitals, spaces and underscores. */
export function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().replace(/[\s_]+/g, " ").trim();
}

/** "Total", "Total 2"... Capitals do not make a name different, as in Excel. */
export function uniqueName(name: string, taken: Iterable<string>): string {
  const used = new Set([...taken].map((other) => other.trim().toLowerCase()));
  let result = name;
  for (let n = 2; used.has(result.toLowerCase()); n++) result = `${name} ${n}`;
  return result;
}

/** 0 -> A, 26 -> AA, as Excel names its columns. */
export function columnLetter(index: number): string {
  return index < 26 ? String.fromCharCode(65 + index) : columnLetter(Math.floor(index / 26) - 1) + columnLetter(index % 26);
}

// ---------------------------------------------------------------- values

const MONTHS = ["ene jan enero january", "feb febrero february", "mar marzo march", "abr apr abril april", "may mayo", "jun junio june", "jul julio july", "ago aug agosto august", "sep sept set septiembre setiembre september", "oct octubre october", "nov noviembre november", "dic dec diciembre december"].map((names) => names.split(" "));
const pad = (value: number, length = 2) => String(value).padStart(length, "0");
const ISO = /^(\d{4})-(\d{2})-(\d{2})(?:[ T]00:00(?::00)?)?$/;

function isoDate(year: number, month: number, day: number): string | null {
  const full = year < 100 ? year + (year < 70 ? 2000 : 1900) : year;
  const date = new Date(Date.UTC(full, month - 1, day));
  return full >= 1000 && date.getUTCMonth() === month - 1 && date.getUTCDate() === day ? `${full}-${pad(month)}-${pad(day)}` : null;
}

export function parseDate(typed: string, locale: string): string | null {
  const text = fold(typed);
  const iso = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})$/.exec(text);
  if (iso) return isoDate(+iso[1], +iso[2], +iso[3]);
  const short = /^(\d{1,2})[-/. ](\d{1,2})[-/. ](\d{4}|\d{2})$/.exec(text);
  if (short) {
    const [a, b, year] = short.slice(1).map(Number);
    const [day, month] = locale === "en" ? [b, a] : [a, b];
    // With a number over 12 there is only one way to read it.
    return isoDate(year, month, day) ?? isoDate(year, day, month);
  }
  const month = (word: string) => MONTHS.findIndex((names) => names.includes(word)) + 1;
  const long = /^(\d{1,2})(?: de |[- /]|)([a-z]{3,10})\.?(?: del? |[- /,]+)(\d{4}|\d{2})$/.exec(text);
  if (long) return isoDate(+long[3], month(long[2]), +long[1]);
  const american = /^([a-z]{3,10})\.? (\d{1,2}),? (\d{4})$/.exec(text);
  return american ? isoDate(+american[3], month(american[1]), +american[2]) : null;
}

/** "$ 1.234,50" -> "1234.50". Null when it is not a number. */
export function parseNumber(typed: string, locale: string): string | null {
  const text = typed.replace(/[$€£¥%\s\u00a0\u202f']/g, "").replace(/^(COP|USD|EUR|MXN|ARS|CLP|PEN|GBP|BRL|S\/)|(COP|USD|EUR|MXN|ARS|CLP|PEN|GBP|BRL)$/gi, "").replace("−", "-");
  const match = /^(-|\()?([\d.,]*\d[\d.,]*)(\))?$/.exec(text);
  if (!match || (match[1] === "(") !== (match[3] === ")")) return null;
  const digits = match[2].replace(/[.,]$/, "");
  const last = Math.max(digits.lastIndexOf("."), digits.lastIndexOf(","));
  let whole = digits;
  let decimals = "";
  if (last >= 0) {
    const mark = digits[last];
    const both = digits.includes(".") && digits.includes(",");
    const repeated = digits.indexOf(mark) !== last;
    const after = digits.length - last - 1;
    const grouping = !both && (repeated || (after === 3 && last <= 3 && !/^0/.test(digits) && last > 0 && mark === (locale === "en" ? "," : ".")));
    if (both && repeated) return null;
    if (!grouping) [whole, decimals] = [digits.slice(0, last), digits.slice(last + 1)];
  }
  whole = whole.replace(/[.,]/g, "").replace(/^0+(?=\d)/, "") || "0";
  return `${match[1] ? "-" : ""}${whole}${decimals ? `.${decimals}` : ""}`;
}

/** What the person typed, as Rust wants it. Null when it does not fit the kind. */
export function parseValue(kind: FieldKind, typed: string, locale: string): string | null {
  const text = typed.trim();
  if (text === "" || kind === "text") return text;
  return kind === "date" ? parseDate(text, locale) : parseNumber(text, locale);
}

/** A normalised value as people write it. Anything else comes back as it is. */
export function showValue(kind: FieldKind, value: string, locale: string): string {
  if (kind === "date") {
    const date = ISO.exec(value);
    return date ? (locale === "en" ? `${date[2]}/${date[3]}/${date[1]}` : `${date[3]}/${date[2]}/${date[1]}`) : value;
  }
  if (kind === "number" && /^-?\d{1,15}(\.\d+)?$/.test(value)) {
    const [whole, decimals = ""] = value.replace("-", "").split(".");
    const [group, mark] = locale === "en" ? [",", "."] : [".", ","];
    return `${value.startsWith("-") ? "-" : ""}${whole.replace(/\B(?=(\d{3})+$)/g, group)}${decimals ? mark + decimals : ""}`;
  }
  return value;
}

// ---------------------------------------------------------------- teaching

export interface TaughtField {
  id: string;
  name: string;
  /** The person wrote the name, or chose the kind: a late suggestion must not replace it. */
  named: boolean;
  kindChosen: boolean;
  kind: FieldKind;
  area: Area;
  anchor: Anchor | null;
  /** Document where it was marked. Null when it comes from a saved template. */
  source: string | null;
  /** What was read there. */
  text: string;
  state: "reading" | "read" | "failed";
}

/** Two fields with the same key give the same values: names and order do not matter for reading. */
export function fieldKey({ area, kind, anchor }: Pick<TaughtField, "area" | "kind" | "anchor">): string {
  return JSON.stringify([placeKey({ area }), kind, anchor && [anchor.text, anchor.dx, anchor.dy]]);
}
const placeKey = ({ area }: Pick<TaughtField, "area">) => [area.page, area.x, area.y, area.width, area.height].join(" ");

export const toExtractField = ({ name, kind, area, anchor }: TaughtField): ExtractField => ({ name: name.trim(), kind, area, anchor });

export function fromTemplate(template: ExtractTemplate, newId: () => string): TaughtField[] {
  return template.fields.map((field) => ({ ...field, id: newId(), named: true, kindChosen: true, source: null, text: "", state: "read" }));
}

export function sameFields(template: ExtractTemplate | undefined, fields: readonly TaughtField[]): boolean {
  if (!template) return false;
  const text = (list: readonly ExtractField[]) => JSON.stringify(list.map((field) => [field.name, fieldKey(field)]));
  return text(template.fields) === text(fields.map(toExtractField));
}

export type FieldsProblem = "none" | "reading" | "noName" | "repeated";
export function fieldsProblem(fields: readonly TaughtField[]): FieldsProblem | null {
  if (fields.length === 0) return "none";
  const names = fields.map((field) => field.name.trim().toLowerCase());
  if (names.includes("")) return "noName";
  if (new Set(names).size < names.length) return "repeated";
  return fields.some((field) => field.state === "reading") ? "reading" : null;
}

// ---------------------------------------------------------------- reviewing

export interface Cell extends ExtractedValue {
  /** fieldKey of what was asked for. */
  key: string;
  /** Accepted or corrected by the person. */
  reviewed: boolean;
  edited: boolean;
}
export type Cells = Readonly<Record<string, Cell>>;

/** Puts new answers in a row. What the person corrected stays, unless the field looks somewhere else now. */
export function mergeCells(cells: Cells, fields: readonly TaughtField[], values: readonly ExtractedValue[]): Cells {
  const next: Record<string, Cell> = { ...cells };
  fields.forEach((field, i) => {
    const key = fieldKey(field);
    const old = cells[field.id];
    const samePlace = old !== undefined && JSON.parse(old.key)[0] === placeKey(field);
    next[field.id] = old?.edited && samePlace ? { ...old, key } : { ...values[i], key, reviewed: false, edited: false };
  });
  return next;
}

export const unread = (cells: Cells, fields: readonly TaughtField[]) => fields.filter((field) => cells[field.id]?.key !== fieldKey(field));
export const isPending = (cell: Cell | undefined) => cell !== undefined && !cell.reviewed && cell.certainty !== "sure";

export interface CellId { path: string; field: string }
/** Next cell to check after `from`, row by row and starting over at the end. */
export function nextPending(paths: readonly string[], fields: readonly string[], cellOf: (id: CellId) => Cell | undefined, from: CellId | null, step: 1 | -1 = 1): CellId | null {
  const total = paths.length * fields.length;
  const start = from ? paths.indexOf(from.path) * fields.length + fields.indexOf(from.field) : step > 0 ? -1 : total;
  for (let i = 1; i <= total; i++) {
    const at = (((start + step * i) % total) + total) % total;
    const id = { path: paths[Math.floor(at / fields.length)], field: fields[at % fields.length] };
    if (isPending(cellOf(id))) return id;
  }
  return null;
}

/** Most of what was taught is not there: probably another kind of document. */
export function looksDifferent(cells: Cells, fields: readonly TaughtField[]): boolean {
  const missing = fields.filter((field) => cells[field.id]?.certainty === "missing" && !cells[field.id].edited).length;
  return fields.length > 1 && missing > fields.length / 2;
}

// ---------------------------------------------------------------- filling

export interface Link {
  find: string;
  /** null: not decided. "": the person wants to leave the text as it is. */
  column: string | null;
  /** Written in the document as {{Name}} or «Name». */
  mark: boolean;
}

const MARK = /\{\{\s*([^{}]+?)\s*\}\}|«\s*([^«»]+?)\s*»/g;

/** Marks of the document. «Text» may be a plain quotation, so it only counts when a column is called that. */
export function findMarks(paragraphs: readonly string[], columns: readonly string[]): Link[] {
  const marks = new Map<string, Link>();
  for (const [find, braces, quoted] of paragraphs.flatMap((text) => [...text.matchAll(MARK)])) {
    const column = matchColumn(braces ?? quoted, columns);
    if (braces || column) marks.set(find, { find, column, mark: true });
  }
  return [...marks.values()];
}

export function matchColumn(name: string, columns: readonly string[]): string | null {
  return columns.find((column) => column === name) ?? columns.find((column) => fold(column) === fold(name)) ?? null;
}

/** Another list or another template arrived: keeps what the person decided and still makes sense. */
export function relink(links: readonly Link[], paragraphs: readonly string[], columns: readonly string[]): Link[] {
  const marks = findMarks(paragraphs, columns);
  const chosen = new Map(links.filter((link) => link.column === "" || (link.column !== null && columns.includes(link.column))).map((link) => [link.find, link]));
  const texts = links.filter((link) => !link.mark && paragraphs.some((text) => text.includes(link.find)));
  return [
    ...marks.map((mark) => chosen.get(mark.find) ?? mark),
    ...texts.map((link) => chosen.get(link.find) ?? { ...link, column: link.column && matchColumn(link.column, columns) }),
  ];
}

export const toFillFields = (links: readonly Link[]): FillField[] => links.flatMap(({ find, column }) => (find && column ? [{ find, column }] : []));

export interface Segment { text: string; /** Index of the link that covers it. */ link: number | null; start: number }
const escaped = (text: string) => text.replace(/[\\^$.*+?()[\]{}|/-]/g, "\\$&");

/** Cuts a paragraph where links apply: the first in the text wins, and the longest among those. */
export function splitParagraph(text: string, finds: readonly string[]): Segment[] {
  const wanted = finds.map((find, link) => ({ find, link })).filter(({ find }) => find !== "").sort((a, b) => b.find.length - a.find.length);
  if (wanted.length === 0) return text ? [{ text, link: null, start: 0 }] : [];
  const parts: Segment[] = [];
  let at = 0;
  for (const match of text.matchAll(new RegExp(wanted.map(({ find }) => escaped(find)).join("|"), "g"))) {
    if (match.index > at) parts.push({ text: text.slice(at, match.index), link: null, start: at });
    parts.push({ text: match[0], link: wanted.find(({ find }) => find === match[0])!.link, start: match.index });
    at = match.index + match[0].length;
  }
  if (at < text.length) parts.push({ text: text.slice(at), link: null, start: at });
  return parts;
}

const WORD = /[\p{L}\p{N}]/u;
/** How often a text is there, and a word that only contains it ("Ana" in "Anapoima"). */
export function countUses(find: string, paragraphs: readonly string[]): { count: number; inside: string | null } {
  let count = 0;
  let inside: string | null = null;
  if (find === "") return { count, inside };
  for (const text of paragraphs) {
    for (let at = text.indexOf(find); at >= 0; at = text.indexOf(find, at + find.length)) {
      count++;
      const whole = wordAround(text, at, at + find.length);
      if (whole.start < at || whole.end > at + find.length) inside ??= text.slice(whole.start, whole.end);
    }
  }
  return { count, inside };
}

function wordAround(text: string, start: number, end: number) {
  if (WORD.test(text[start] ?? "")) while (start > 0 && WORD.test(text[start - 1])) start--;
  if (WORD.test(text[end - 1] ?? "")) while (end < text.length && WORD.test(text[end])) end++;
  return { start, end };
}

/** Leaves out the spaces of a careless selection and completes its words. Null when there is nothing. */
export function snapSelection(text: string, start: number, end: number): { start: number; end: number } | null {
  while (start < end && /\s/.test(text[start])) start++;
  while (end > start && /\s/.test(text[end - 1])) end--;
  return start < end ? wordAround(text, start, end) : null;
}

const DATE_STYLES: TextStyle["date"][] = ["dmy", "mdy", "iso", "long"];
/** Dates and decimals of a cell as they will be written in the document. */
export function styleValue(value: string, { date, decimalComma }: TextStyle): string {
  const iso = ISO.exec(value);
  if (iso) {
    const [, year, month, day] = iso;
    if (date === "iso") return `${year}-${month}-${day}`;
    if (date === "dmy") return `${day}/${month}/${year}`;
    if (date === "mdy") return `${month}/${day}/${year}`;
    const name = (locale: string) => new Intl.DateTimeFormat(locale, { month: "long", timeZone: "UTC" }).format(Date.UTC(+year, +month - 1, 1));
    return decimalComma ? `${+day} de ${name("es")} de ${year}` : `${name("en")} ${+day}, ${year}`;
  }
  return decimalComma && /^-?\d+\.\d+$/.test(value) ? value.replace(".", ",") : value;
}

/** The document may be a finished one: finds the values of a row of the list in it. */
export function suggestLinks(paragraphs: readonly string[], columns: readonly string[], sample: readonly (readonly string[])[], links: readonly Link[]): Link[] {
  const usedColumns = new Set(links.map((link) => link.column));
  const usedTexts = links.map((link) => link.find).filter(Boolean);
  let best: Link[] = [];
  for (const row of sample) {
    const found: Link[] = [];
    columns.forEach((column, i) => {
      const value = row[i]?.trim() ?? "";
      if (value === "" || usedColumns.has(column)) return;
      const ways = [value, ...DATE_STYLES.map((date) => styleValue(value, { date, decimalComma: true })), ...DATE_STYLES.map((date) => styleValue(value, { date, decimalComma: false })), showValue("number", value, "es"), showValue("number", value, "en")];
      const find = ways.find((way) => way.length >= 4 && isWhole(way, paragraphs));
      if (find && !found.some((link) => link.find === find) && !usedTexts.some((text) => text.includes(find) || find.includes(text))) found.push({ find, column, mark: false });
    });
    if (found.length > best.length) best = found;
  }
  return best;
}
function isWhole(find: string, paragraphs: readonly string[]) {
  const { count, inside } = countUses(find, paragraphs);
  return count > 0 && inside === null;
}

/** Column names between braces, the longest first as Rust does. */
export function fillPattern(pattern: string, columns: readonly string[], row: readonly string[]): string {
  let out = "";
  for (let at = 0; at < pattern.length; ) {
    const found = pattern[at] === "{" ? columns.map((column, i) => ({ column, i })).filter(({ column }) => pattern.startsWith(`${column}}`, at + 1)).sort((a, b) => b.column.length - a.column.length)[0] : undefined;
    out += found ? (row[found.i] ?? "") : pattern[at];
    at += found ? found.column.length + 2 : 1;
  }
  return out;
}

export function unknownColumns(pattern: string, columns: readonly string[]): string[] {
  const left = fillPattern(pattern, columns, []);
  return [...left.matchAll(/\{([^{}]*)\}/g)].map((match) => match[1]);
}

const RESERVED = /^(con|prn|aux|nul|com\d|lpt\d)\s*(\.|$)/i;
/** The same rules as safe_name in Rust. */
export function safeName(name: string): string {
  const clean = [...name.replace(/[<>:"/\\|?*\u0000-\u001f\u007f-\u009f]/g, "_")].slice(0, 180).join("").replace(/[. ]+$/, "");
  return clean === "" ? "output" : RESERVED.test(clean) ? `_${clean}` : clean;
}

/** Names of the first documents, without extension. */
export function documentNames(pattern: string, stem: string, columns: readonly string[], sample: readonly (readonly string[])[], total: number): string[] {
  const taken = new Set<string>();
  return sample.map((row, i) => {
    const filled = fillPattern(pattern, columns, row).split(/\s+/).filter(Boolean).join(" ");
    const base = safeName([...(WORD.test(filled) ? filled : `${stem} ${pad(i + 1, String(total).length)}`)].slice(0, 120).join(""));
    let name = base;
    for (let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} (${n})`;
    taken.add(name.toLowerCase());
    return name;
  });
}

// ---------------------------------------------------------------- renaming

export const NAME_PARTS = ["date", "kind", "issuer", "number", "total", "title", "original"] as const;
export type NamePart = (typeof NAME_PARTS)[number];

/** "Factura.pdf" -> ["Factura", ".pdf"] */
export function splitExtension(name: string): [stem: string, extension: string] {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
}

/** A name Windows accepts, with as little change as possible. */
export function cleanName(name: string): string {
  const clean = [
    ...name
      .replace(/[\\/|:]/g, "-")
      .replace(/[<>"?*\u0000-\u001f\u007f-\u009f]/g, "")
      .replace(/\s+/g, " ")
      .trim(),
  ].slice(0, 120).join("").replace(/[. ]+$/, "");
  return RESERVED.test(clean) ? `_${clean}` : clean;
}

const shorten = (text: string, max = 60) => (text.length <= max ? text : text.slice(0, max).replace(/\s+\S*$/, ""));

export function partText(part: NamePart, facts: NameFacts, original: string, kindName: (kind: NonNullable<NameFacts["kind"]>) => string, locale: string): string {
  if (part === "original") return original;
  if (part === "kind") return facts.kind ? kindName(facts.kind) : "";
  const value = facts[part] ?? "";
  return cleanName(part === "total" ? showValue("number", value, locale) : shorten(value));
}

export interface Proposal { name: string; /** Parts of the pattern that the document has. */ found: number; enough: boolean }
/** What a document does not have is skipped together with its separator. */
export function proposeName(parts: readonly NamePart[], separator: string, facts: NameFacts, original: string, kindName: (kind: NonNullable<NameFacts["kind"]>) => string, locale: string): Proposal {
  const texts = parts.map((part) => partText(part, facts, original, kindName, locale));
  const wanted = parts.filter((part) => part !== "original").length;
  const found = parts.filter((part, i) => part !== "original" && texts[i] !== "").length;
  return { name: cleanName(texts.filter(Boolean).join(separator)) || original, found, enough: found >= Math.min(2, Math.max(1, wanted)) };
}

export interface NameRow { path: string; folder: string; stem: string; extension: string; wanted: string; included: boolean }
export interface PlannedName { /** The name it will really get. */ name: string; empty: boolean; /** It had characters Windows does not allow. */ cleaned: boolean; repeated: boolean; same: boolean }

/** Follows the renames one by one, as they will happen, so every " (2)" is seen before and not after. */
export function planNames(rows: readonly NameRow[]): Map<string, PlannedName> {
  const id = (row: NameRow, stem: string) => `${row.folder}\\${stem}${row.extension}`.toLowerCase();
  const taken = new Set(rows.map((row) => id(row, row.stem)));
  const plans = new Map<string, PlannedName>();
  for (const row of rows) {
    const clean = cleanName(row.wanted);
    const empty = !WORD.test(clean);
    let name = clean;
    if (row.included && !empty) {
      taken.delete(id(row, row.stem));
      for (let n = 2; taken.has(id(row, name)); n++) name = `${clean} (${n})`;
      taken.add(id(row, name));
    }
    plans.set(row.path, { name, empty, cleaned: clean !== row.wanted.trim().replace(/\s+/g, " "), repeated: name !== clean, same: name === row.stem });
  }
  return plans;
}
