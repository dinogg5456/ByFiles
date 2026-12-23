import type { ConvertOptions } from "../lib/api";
import { backend, toApiError } from "../lib/backend";
import { optionsFor, relevantOptions } from "../lib/options";
import { createStore } from "../lib/store";
import { getCatalog } from "./app";
import { addFiles, EMPTY_QUEUE, isPending, removeEntries, type Entry, type GroupPlan, type QueueState } from "./files";
import { addJobs, dropFinishedJobs, getJob, isActive } from "./jobs";
import { passwordFor } from "./previews";
import { settingsStore } from "./settings";
import { notifyError } from "./ui";

export const queueStore = createStore<QueueState>(EMPTY_QUEUE);
/** undefined follows the settings. */
export const outputDirStore = createStore<string | null | undefined>(undefined);
export const inspectingStore = createStore(false);

export async function addPaths(paths: string[], wanted?: { from: string; to: string }) {
  if (paths.length === 0) return;
  inspectingStore.set(true);
  try {
    const files = await backend.inspect(paths);
    queueStore.set((state) => addFiles(state, files, getCatalog(), wanted));
  } catch (error) {
    notifyError(error);
  } finally {
    inspectingStore.set(false);
  }
}

export function selectGroup(format: string) {
  queueStore.set((state) => ({ ...state, selected: format }));
}

/** A new target or new options make finished files convertible again. */
export function changePlan(format: string, change: Partial<GroupPlan>) {
  queueStore.set((state) => ({
    ...state,
    plans: { ...state.plans, [format]: { ...state.plans[format], ...change } },
    entries: state.entries.map((entry) => {
      if (entry.format !== format || entry.submitting) return entry;
      const job = getJob(entry.jobId);
      return (job && isActive(job)) || (entry.jobId === null && !entry.error) ? entry : { ...entry, jobId: null, error: null };
    }),
  }));
}

function patchEntries(ids: ReadonlyMap<string, Partial<Entry>>) {
  queueStore.set((state) => ({
    ...state,
    entries: state.entries.map((entry) => (ids.has(entry.id) ? { ...entry, ...ids.get(entry.id) } : entry)),
  }));
}

async function startGroup(plan: GroupPlan, entries: Entry[], outputDir: string | null) {
  const { format } = entries[0];
  // A password typed for the preview also opens the file here.
  const password = passwordFor(entries[0].file.path);
  const options: ConvertOptions = relevantOptions(plan.options, optionsFor(format, plan.to, getCatalog()));
  if (password) options.password = password;
  patchEntries(new Map(entries.map((entry) => [entry.id, { submitting: true, error: null, jobId: null }])));
  try {
    const jobs = await backend.enqueue(entries.map((entry) => ({ path: entry.file.path, from: format, to: plan.to })), options, outputDir);
    addJobs(jobs);
    const byPath = new Map(jobs.map((job) => [job.inputs[0], job.id]));
    patchEntries(
      new Map(
        entries.map((entry, i) => {
          const jobId = jobs.length === entries.length ? jobs[i].id : byPath.get(entry.file.path);
          return [entry.id, { submitting: false, jobId: jobId ?? null, error: jobId === undefined ? { code: "failed", detail: "" } : null }];
        }),
      ),
    );
  } catch (error) {
    patchEntries(new Map(entries.map((entry) => [entry.id, { submitting: false, error: toApiError(error) }])));
  }
}

export function currentOutputDir(): string | null {
  const override = outputDirStore.get();
  return override === undefined ? settingsStore.get().outputDir : override;
}

/** Sends every pending file, or only those of one format. */
export async function start(only?: string) {
  const { entries, plans } = queueStore.get();
  const outputDir = currentOutputDir();
  const batches = Map.groupBy(
    entries.filter((entry) => (only === undefined || entry.format === only) && isPending(entry, getJob)),
    (entry) => `${entry.format}|${passwordFor(entry.file.path) ?? ""}`,
  );
  await Promise.all([...batches.values()].map((list) => startGroup(plans[list[0].format], list, outputDir)));
}

export function cancelAll() {
  for (const entry of queueStore.get().entries) {
    const job = getJob(entry.jobId);
    if (job && isActive(job)) backend.cancel(job.id).catch(notifyError);
  }
}

export function removeEntry(id: string) {
  const job = getJob(queueStore.get().entries.find((entry) => entry.id === id)?.jobId ?? null);
  if (job && isActive(job)) backend.cancel(job.id).catch(notifyError);
  queueStore.set((state) => removeEntries(state, (entry) => entry.id === id));
}

export async function clearFinished() {
  queueStore.set((state) => removeEntries(state, (entry) => getJob(entry.jobId)?.state === "done"));
  try {
    await backend.clearFinished();
    // Failed files stay in the queue as plain pending files.
    dropFinishedJobs();
  } catch (error) {
    notifyError(error);
  }
}

export function clearQueue() {
  cancelAll();
  queueStore.set(EMPTY_QUEUE);
}

export function dismissRejected() {
  queueStore.set((state) => ({ ...state, rejected: [] }));
}
