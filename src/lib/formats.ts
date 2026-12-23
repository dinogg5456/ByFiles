import type { Catalog, Family, FormatInfo, Route } from "./api";

/** What gets drawn on a format's sheet. */
export type Art = "pdf" | "text" | "code" | "grid" | "slides" | "photo" | "wave" | "film" | "zip" | "folder";

const LOOK: Record<string, [color: string, art: Art]> = {
  pdf: ["#d63a2f", "pdf"],
  docx: ["#1f5fbf", "text"],
  doc: ["#3f5f8f", "text"],
  odt: ["#0d7391", "text"],
  rtf: ["#7a5168", "text"],
  txt: ["#5a6468", "text"],
  html: ["#e8890c", "code"],
  md: ["#6a4fa3", "code"],
  epub: ["#4d7316", "text"],
  xlsx: ["#1c7a45", "grid"],
  xls: ["#3f6b4f", "grid"],
  ods: ["#0c7668", "grid"],
  csv: ["#9bbf30", "grid"],
  json: ["#f0c02f", "code"],
  xml: ["#a0500c", "code"],
  yaml: ["#b8325e", "code"],
  pptx: ["#c8481c", "slides"],
  ppt: ["#9c4f33", "slides"],
  odp: ["#a8561a", "slides"],
  jpg: ["#0a7b80", "photo"],
  png: ["#2a6fcb", "photo"],
  webp: ["#0f7a55", "photo"],
  avif: ["#b03a6e", "photo"],
  heic: ["#e39a28", "photo"],
  tiff: ["#5566a8", "photo"],
  bmp: ["#846244", "photo"],
  gif: ["#ee7fa4", "photo"],
  ico: ["#3a6f86", "photo"],
  svg: ["#f5ab3d", "photo"],
  mp3: ["#c2255c", "wave"],
  wav: ["#e6b325", "wave"],
  flac: ["#2b6f6a", "wave"],
  aac: ["#c4532b", "wave"],
  ogg: ["#3f6b9f", "wave"],
  mp4: ["#474bb0", "film"],
  mkv: ["#235a6e", "film"],
  mov: ["#4f6180", "film"],
  webm: ["#0c7551", "film"],
  avi: ["#8a3b2e", "film"],
  zip: ["#e8bb3f", "zip"],
  "7z": ["#6b6150", "zip"],
  tar: ["#8c5a2b", "zip"],
  targz: ["#7a4d28", "zip"],
  rar: ["#8a3659", "zip"],
  folder: ["#f0c04a", "folder"],
};
const FAMILY_ART: Record<Family, Art> = {
  document: "text", sheet: "grid", slides: "slides", image: "photo", audio: "wave", video: "film", archive: "zip",
};
const DARK_INK = "#0a0a0a";

export interface FormatLook { color: string; ink: string; art: Art }

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const looks = new Map<string, FormatLook>();
/** Works for formats this list has never heard of, so a newer engine cannot break the UI. */
export function formatLook(id: string, family: Family = "document"): FormatLook {
  let look = looks.get(id);
  if (!look) {
    const [color, art] = LOOK[id] ?? ["#5a6468", FAMILY_ART[family]];
    look = { color, art, ink: contrast(color, "#ffffff") >= 4.5 ? "#ffffff" : DARK_INK };
    looks.set(id, look);
  }
  return look;
}

/** Most wanted targets first; whatever is missing from the list follows in catalogue order. */
const COMMON: Record<string, string[]> = {
  pdf: ["docx", "jpg", "xlsx", "txt", "png", "pptx", "html"],
  html: ["pdf", "docx", "md", "txt"],
  md: ["pdf", "docx", "html"],
  jpg: ["pdf", "png", "webp", "avif"],
  svg: ["png", "pdf", "jpg"],
  zip: ["folder", "7z"],
  document: ["pdf", "docx", "txt", "html", "odt", "epub"],
  sheet: ["xlsx", "pdf", "csv", "json", "ods"],
  slides: ["pdf", "pptx", "jpg", "png"],
  image: ["jpg", "png", "pdf", "webp", "avif", "ico"],
  audio: ["mp3", "wav", "aac", "flac"],
  video: ["mp4", "mp3", "gif", "webm", "mkv"],
  archive: ["folder", "zip", "7z"],
};
const FIDELITY_RANK = { high: 0, good: 1, basic: 2 };

export interface CatalogIndex {
  formats: ReadonlyMap<string, FormatInfo>;
  /** Formats that can be converted to something. */
  sources: FormatInfo[];
  /** Every format something can be converted to. */
  targets: FormatInfo[];
  /** Best targets first, never empty for a source. */
  routesFrom: (from: string) => Route[];
  route: (from: string, to: string) => Route | undefined;
}

const NO_ROUTES: Route[] = [];
export function indexCatalog({ formats, routes }: Catalog): CatalogIndex {
  const byId = new Map(formats.map((format) => [format.id, format]));
  const position = new Map(formats.map((format, i) => [format.id, i]));
  const byFrom = new Map<string, Map<string, Route>>();
  for (const route of routes) {
    if (route.from === route.to || !byId.has(route.from) || !byId.has(route.to)) continue;
    let targets = byFrom.get(route.from);
    if (!targets) byFrom.set(route.from, (targets = new Map()));
    const known = targets.get(route.to);
    // Several engines may offer the same route.
    if (!known || FIDELITY_RANK[route.fidelity] < FIDELITY_RANK[known.fidelity]) targets.set(route.to, route);
  }
  const sorted = new Map<string, Route[]>();
  const reachable = new Set<string>();
  for (const [from, targets] of byFrom) {
    const common = COMMON[from] ?? COMMON[byId.get(from)!.family];
    const rank = (to: string) => {
      const i = common.indexOf(to);
      return i < 0 ? 100 + position.get(to)! : i;
    };
    sorted.set(from, [...targets.values()].sort((a, b) => rank(a.to) - rank(b.to)));
    for (const to of targets.keys()) reachable.add(to);
  }
  return {
    formats: byId,
    sources: formats.filter((format) => byFrom.has(format.id)),
    targets: formats.filter((format) => reachable.has(format.id)),
    routesFrom: (from) => sorted.get(from) ?? NO_ROUTES,
    route: (from, to) => byFrom.get(from)?.get(to),
  };
}
