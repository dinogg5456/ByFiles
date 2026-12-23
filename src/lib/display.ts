import type { Dict } from "../i18n";
import type { FormatInfo } from "./api";
import type { CatalogIndex } from "./formats";

const numbers = new Map<string, Intl.NumberFormat>();
function numberFormat(locale: string, digits: number) {
  const key = `${locale}${digits}`;
  let format = numbers.get(key);
  if (!format) numbers.set(key, (format = new Intl.NumberFormat(locale, { maximumFractionDigits: digits })));
  return format;
}

export function formatBytes(bytes: number, t: Dict): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < 4) {
    value /= 1024;
    unit++;
  }
  return `${numberFormat(t.locale, value < 10 && unit > 0 ? 1 : 0).format(value)} ${["B", "KB", "MB", "GB", "TB"][unit]}`;
}

export function formatDuration(ms: number, t: Dict): string {
  const seconds = ms / 1000;
  if (seconds < 60) return `${numberFormat(t.locale, seconds < 10 ? 1 : 0).format(seconds)} s`;
  return `${Math.floor(seconds / 60)} min ${Math.round(seconds % 60)} s`;
}

export function formatLabel(id: string, catalog: CatalogIndex, t: Dict): string {
  return id === "folder" ? t.formats.folder : (catalog.formats.get(id)?.label ?? id.toUpperCase());
}

/** Short text for the small sheet icons. */
export function badgeText(format: FormatInfo | undefined, id: string): string {
  return id === "folder" ? "" : id === "targz" ? "TGZ" : (format?.extensions[0] ?? id).toUpperCase();
}

export function languageName(tag: string, t: Dict): string {
  try {
    const name = new Intl.DisplayNames(t.locale, { type: "language" }).of(tag) ?? tag;
    return name.charAt(0).toLocaleUpperCase(t.locale) + name.slice(1);
  } catch {
    return tag;
  }
}
