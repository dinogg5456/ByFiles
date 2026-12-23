// Every job the backend knows about. Rows subscribe to one job each, so a progress event
// renders one row; totals listen to a throttled tick.
import { useCallback, useSyncExternalStore } from "react";
import type { Job } from "../lib/api";
import { createStore, useStore } from "../lib/store";

const jobs = new Map<number, Job>();
const rowListeners = new Map<number, Set<() => void>>();
const tick = createStore(0);
let tickTimer: number | undefined;
const changedIds = new Set<number>();

export function isActive(job: Job): boolean {
  return job.state === "queued" || job.state === "running";
}

/** Rows changed within a frame render together: cancelling 600 jobs is one update, not 600. */
function changed(id: number) {
  if (changedIds.size === 0) window.setTimeout(flushRows, 16);
  changedIds.add(id);
  tickTimer ??= window.setTimeout(() => {
    tickTimer = undefined;
    tick.set((n) => n + 1);
  }, 80);
}

function flushRows() {
  const ids = [...changedIds];
  changedIds.clear();
  for (const id of ids) for (const listener of [...(rowListeners.get(id) ?? [])]) listener();
}

export interface BatchSummary { done: number; failed: number }
let batch: BatchSummary = { done: 0, failed: 0 };
let onBatchFinished: (summary: BatchSummary) => void = () => {};
export function setBatchListener(listener: typeof onBatchFinished) {
  onBatchFinished = listener;
}

/** From a "job-update" event: always the newest word on a job. */
export function applyJobEvent(job: Job) {
  const wasActive = !jobs.has(job.id) || isActive(jobs.get(job.id)!);
  jobs.set(job.id, job);
  changed(job.id);
  if (!wasActive || isActive(job)) return;
  if (job.state === "done") batch.done++;
  else if (job.state === "failed") batch.failed++;
  if (![...jobs.values()].some(isActive)) {
    const summary = batch;
    batch = { done: 0, failed: 0 };
    if (summary.done + summary.failed > 0) onBatchFinished(summary);
  }
}

/** From a command's reply. An event may have arrived first, and then it is newer. */
export function addJobs(list: readonly Job[]) {
  for (const job of list) {
    if (jobs.has(job.id)) continue;
    jobs.set(job.id, job);
    changed(job.id);
  }
}

export function getJob(id: number | null): Job | undefined {
  return id === null ? undefined : jobs.get(id);
}

export function dropFinishedJobs() {
  for (const [id, job] of jobs) {
    if (!isActive(job)) {
      jobs.delete(id);
      changed(id);
    }
  }
}

export function useJob(id: number | null): Job | undefined {
  const subscribe = useCallback(
    (listener: () => void) => {
      if (id === null) return () => {};
      let set = rowListeners.get(id);
      if (!set) rowListeners.set(id, (set = new Set()));
      set.add(listener);
      return () => {
        set.delete(listener);
        if (set.size === 0 && rowListeners.get(id) === set) rowListeners.delete(id);
      };
    },
    [id],
  );
  return useSyncExternalStore(subscribe, () => getJob(id));
}

/** Renders at most ~12 times a second however many events arrive. */
export function useJobsTick(): number {
  return useStore(tick);
}

export function allJobs(): Job[] {
  return [...jobs.values()];
}
