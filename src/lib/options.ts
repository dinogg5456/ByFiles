import type { ConvertOptions } from "./api";
import type { CatalogIndex } from "./formats";
import { parsePages } from "./pages";

export type OptionKey =
  | "quality" | "dpi" | "maxSize" | "stripMetadata" | "pages" | "ocr" | "audioBitrate" | "videoHeight" | "fps" | "trim" | "csvDelimiter";

const LOSSY = new Set(["jpg", "webp", "avif", "heic"]);
const TEXTUAL = new Set(["docx", "doc", "odt", "rtf", "txt", "html", "md", "epub"]);
const COMPRESSED_AUDIO = new Set(["mp3", "aac", "ogg"]);

/** Only the options that change the result of this route. */
export function optionsFor(from: string, to: string, catalog: CatalogIndex): OptionKey[] {
  const source = catalog.formats.get(from)?.family;
  const target = catalog.formats.get(to)?.family;
  const keys: OptionKey[] = [];
  const paged = source === "document" || source === "slides";
  if (LOSSY.has(to)) keys.push("quality");
  if (target === "image" && paged) keys.push("dpi");
  if (target === "image" && to !== "svg" && source === "image") keys.push("maxSize", "stripMetadata");
  if (from === "pdf" || (target === "image" && paged)) keys.push("pages");
  if ((from === "pdf" && (TEXTUAL.has(to) || target === "sheet")) || (source === "image" && TEXTUAL.has(to))) keys.push("ocr");
  if (COMPRESSED_AUDIO.has(to) || (target === "video" && source === "video")) keys.push("audioBitrate");
  if (source === "video" && (target === "video" || to === "gif")) keys.push("videoHeight", "fps");
  if (source === "audio" || source === "video") keys.push("trim");
  if (from === "csv" || to === "csv") keys.push("csvDelimiter");
  return keys;
}

const FIELDS: Record<OptionKey, (keyof ConvertOptions)[]> = {
  quality: ["quality"],
  dpi: ["dpi"],
  maxSize: ["maxWidth", "maxHeight"],
  stripMetadata: ["stripMetadata"],
  pages: ["pages"],
  ocr: ["ocr", "ocrLanguage"],
  audioBitrate: ["audioBitrateKbps"],
  videoHeight: ["videoHeight"],
  fps: ["fps"],
  trim: ["trimStart", "trimEnd"],
  csvDelimiter: ["csvDelimiter"],
};

/** Drops what the route ignores, so a quality chosen for JPG does not travel to Word. */
export function relevantOptions(options: ConvertOptions, keys: readonly OptionKey[]): ConvertOptions {
  const result: Record<string, unknown> = {};
  for (const field of keys.flatMap((key) => FIELDS[key])) {
    const value = options[field];
    if (value !== undefined && value !== null && value !== "") result[field] = value;
  }
  return result;
}

export type OptionProblem = "pages" | "trim";
export function optionProblem(options: ConvertOptions, keys: readonly OptionKey[]): OptionProblem | null {
  if (keys.includes("pages") && options.pages && !parsePages(options.pages).ok) return "pages";
  if (keys.includes("trim") && options.trimEnd != null && options.trimEnd <= (options.trimStart ?? 0)) return "trim";
  return null;
}
