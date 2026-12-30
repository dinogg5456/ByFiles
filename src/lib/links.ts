// What the Descargar screen knows about the links being looked at. No React here.
import type { ApiError, FoundLink, LinkItem, LinkRequest, LinkTarget } from "./api";
import { parseTime } from "./time";

export interface Cut { from: string; to: string }
export interface Look {
  id: number;
  url: string;
  state: "looking" | "failed" | "ready";
  error: ApiError | null;
  found: FoundLink | null;
  /** Positions in found.items. */
  chosen: ReadonlySet<number>;
  cuts: Readonly<Record<number, Cut>>;
}

/** Anything pasted: one link per line, or mixed with other text. */
export function splitLinks(text: string): string[] {
  const words = text.split(/[\s,;<>"]+/).filter(Boolean);
  const links = words.filter((word) => /^https?:\/\//i.test(word) || /^([\w-]+\.)*(youtube\.com|youtu\.be|tiktok\.com|instagram\.com)\//i.test(word));
  return [...new Set(links)];
}

export const canDownload = (item: LinkItem) => !item.live;

/** A video on its own, or a post, is wanted whole; from a list the person picks. */
export function firstChoice(found: FoundLink): Set<number> {
  const all = found.items.flatMap((item, i) => (canDownload(item) ? [i] : []));
  return new Set(found.list && found.items.some((item) => item.index === null) ? [] : all);
}

export type CutProblem = "format" | "order" | "beyond";
export function readCut(cut: Cut | undefined, duration: number | null): { start: number | null; end: number | null; problem: CutProblem | null } {
  const start = parseTime(cut?.from ?? "");
  const end = parseTime(cut?.to ?? "");
  const wrong = (problem: CutProblem) => ({ start: null, end: null, problem });
  if (start === undefined || end === undefined) return wrong("format");
  if (end !== null && end <= (start ?? 0)) return wrong("order");
  if (duration !== null && (start ?? 0) >= duration) return wrong("beyond");
  return { start: start || null, end: end !== null && duration !== null && end >= duration ? null : end, problem: null };
}

/** null when a cut is not valid. */
export function requestsFor(looks: readonly Look[], target: LinkTarget): LinkRequest[] | null {
  const requests: LinkRequest[] = [];
  for (const { found, chosen, cuts } of looks) {
    for (const [i, item] of (found?.items ?? []).entries()) {
      if (!chosen.has(i)) continue;
      const { start, end, problem } = readCut(cuts[i], item.duration);
      if (problem) return null;
      requests.push({ url: item.url, index: item.index, title: item.title, target, start, end });
    }
  }
  return requests;
}
