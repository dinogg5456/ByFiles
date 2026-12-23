// Pure rules of the Convertir queue: what goes in, how it is grouped and what is left to do.
import type { ApiError, ConvertOptions, FileInfo, Job } from "../lib/api";
import type { CatalogIndex } from "../lib/formats";

export interface Entry {
  /** The path: a file can be in the queue once. */
  id: string;
  file: FileInfo;
  format: string;
  jobId: number | null;
  submitting: boolean;
  error: ApiError | null;
}
export interface GroupPlan { to: string; options: ConvertOptions }
export interface QueueState {
  entries: Entry[];
  plans: Record<string, GroupPlan>;
  /** Format whose sheets are on screen. */
  selected: string | null;
  /** Files ByFiles cannot convert, shown until dismissed. */
  rejected: FileInfo[];
}
export const EMPTY_QUEUE: QueueState = { entries: [], plans: {}, selected: null, rejected: [] };

export function addFiles(state: QueueState, files: readonly FileInfo[], catalog: CatalogIndex, wanted?: { from: string; to: string }): QueueState {
  const known = new Set(state.entries.map((entry) => entry.id));
  const added: Entry[] = [];
  const rejected: FileInfo[] = [];
  const plans = { ...state.plans };
  for (const file of files) {
    if (known.has(file.path)) continue;
    known.add(file.path);
    const best = file.format === null ? undefined : catalog.routesFrom(file.format)[0];
    if (file.format === null || !best) {
      rejected.push(file);
      continue;
    }
    added.push({ id: file.path, file, format: file.format, jobId: null, submitting: false, error: null });
    plans[file.format] ??= { to: best.to, options: {} };
  }
  if (wanted && catalog.route(wanted.from, wanted.to) && plans[wanted.from]) {
    plans[wanted.from] = { ...plans[wanted.from], to: wanted.to };
  }
  const entries = added.length ? [...state.entries, ...added] : state.entries;
  return { entries, plans, selected: state.selected ?? added[0]?.format ?? null, rejected };
}

export interface Group { format: string; entries: Entry[]; bytes: number }
/** Groups in the order their first file arrived. */
export function groupEntries(entries: readonly Entry[]): Group[] {
  const groups = new Map<string, Group>();
  for (const entry of entries) {
    let group = groups.get(entry.format);
    if (!group) groups.set(entry.format, (group = { format: entry.format, entries: [], bytes: 0 }));
    group.entries.push(entry);
    group.bytes += entry.file.size;
  }
  return [...groups.values()];
}

export function removeEntries(state: QueueState, remove: (entry: Entry) => boolean): QueueState {
  const entries = state.entries.filter((entry) => !remove(entry));
  if (entries.length === state.entries.length) return state;
  if (entries.length === 0) return { ...state, entries, plans: {}, selected: null };
  const stillThere = entries.some((entry) => entry.format === state.selected);
  return { ...state, entries, selected: stillThere ? state.selected : entries[0].format };
}

export interface Progress { total: number; pending: number; active: number; done: number; failed: number; /** 0-1 */ fraction: number }
export function measure(entries: readonly Entry[], jobOf: (id: number) => Job | undefined): Progress {
  const result: Progress = { total: entries.length, pending: 0, active: 0, done: 0, failed: 0, fraction: 0 };
  let sum = 0;
  for (const entry of entries) {
    const job = entry.jobId === null ? undefined : jobOf(entry.jobId);
    if (!job) {
      if (entry.submitting) result.active++;
      else if (entry.error) result.failed++;
      else result.pending++;
      continue;
    }
    if (job.state === "queued" || job.state === "running") {
      result.active++;
      sum += job.progress;
    } else {
      if (job.state === "done") result.done++;
      else if (job.state === "failed") result.failed++;
      else result.pending++;
      if (job.state !== "cancelled") sum += 1;
    }
  }
  const started = result.total - result.pending;
  result.fraction = started > 0 ? sum / started : 0;
  return result;
}

/** Waiting to be sent: never sent, refused by the backend, or cancelled. */
export function isPending(entry: Entry, jobOf: (id: number) => Job | undefined): boolean {
  if (entry.submitting) return false;
  const job = entry.jobId === null ? undefined : jobOf(entry.jobId);
  return !job || job.state === "cancelled";
}
