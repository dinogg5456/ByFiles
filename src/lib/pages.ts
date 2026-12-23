export type PagesResult =
  | { ok: true; pages: number[] }
  | { ok: false; reason: "syntax" | "backwards" | "outOfRange"; token: string };

const TOKEN = /^(\d{1,6})(?:\s*-\s*(\d{1,6}))?$/;

/** Parses "1-3, 7". `total` limits the highest page when it is known. */
export function parsePages(text: string, total?: number): PagesResult {
  const pages: number[] = [];
  const seen = new Set<number>();
  for (const raw of text.split(",")) {
    const token = raw.trim();
    const match = TOKEN.exec(token);
    if (!match) return { ok: false, reason: "syntax", token };
    const from = Number(match[1]);
    const to = match[2] === undefined ? from : Number(match[2]);
    if (to < from) return { ok: false, reason: "backwards", token };
    if (from < 1 || (total !== undefined && to > total)) return { ok: false, reason: "outOfRange", token };
    for (let page = from; page <= to; page++) {
      if (!seen.has(page)) {
        seen.add(page);
        pages.push(page);
      }
    }
  }
  return { ok: true, pages };
}

/** [1,2,3,7] -> "1-3,7". Keeps the given order. */
export function formatPages(pages: readonly number[]): string {
  const parts: string[] = [];
  for (let i = 0; i < pages.length; i++) {
    const start = pages[i];
    while (i + 1 < pages.length && pages[i + 1] === pages[i] + 1) i++;
    parts.push(pages[i] === start ? `${start}` : `${start}-${pages[i]}`);
  }
  return parts.join(",");
}

/** Each comma separated part of a split becomes its own file. */
export function parseRanges(text: string, total?: number): { ok: true; ranges: string[] } | Extract<PagesResult, { ok: false }> {
  const parsed = parsePages(text, total);
  return parsed.ok ? { ok: true, ranges: text.split(",").map((part) => part.replace(/\s+/g, "")) } : parsed;
}

/** `cuts` holds the pages after which the document is cut. */
export function rangesFromCuts(total: number, cuts: ReadonlySet<number>): string[] {
  const ranges: string[] = [];
  let start = 1;
  for (let page = 1; page <= total; page++) {
    if (page === total || cuts.has(page)) {
      ranges.push(start === page ? `${page}` : `${start}-${page}`);
      start = page + 1;
    }
  }
  return ranges;
}

export function cutsEvery(total: number, size: number): Set<number> {
  const cuts = new Set<number>();
  if (size >= 1) for (let page = size; page < total; page += size) cuts.add(page);
  return cuts;
}
