// Reads many documents a few at a time. No React and no backend here, so its races can be tested.
import type { ApiError, ExtractedValue, ExtractField } from "../../lib/api";
import { fieldKey, mergeCells, toExtractField, unread, type Cell, type Cells, type TaughtField } from "../../lib/learn";
import { createStore } from "../../lib/store";

interface Task<T> { start: () => void; work: () => Promise<T>; done: (value: T) => void; failed: (error: unknown) => void }

/** Runs at most `limit` tasks at once. Only the newest task of each key may answer. */
export function createLanes(limit: number) {
  const latest = new Map<string, object>();
  let waiting: { key: string; turn: () => Promise<void> }[] = [];
  let active = 0;
  function pump() {
    while (active < limit && waiting.length > 0) {
      active++;
      void waiting.shift()!.turn().finally(() => {
        active--;
        pump();
      });
    }
  }
  return {
    add<T>(key: string, { start, work, done, failed }: Task<T>) {
      const token = {};
      latest.set(key, token);
      waiting = waiting.filter((other) => other.key !== key);
      waiting.push({
        key,
        async turn() {
          const isLatest = () => latest.get(key) === token;
          start();
          try {
            const value = await work();
            if (isLatest()) done(value);
          } catch (error) {
            if (isLatest()) failed(error);
          }
          if (isLatest()) latest.delete(key);
        },
      });
      pump();
    },
    /** What is running cannot be stopped, but its answer is ignored. */
    drop(key: string) {
      latest.delete(key);
      waiting = waiting.filter((other) => other.key !== key);
    },
  };
}

export interface Row { state: "waiting" | "reading" | "done" | "failed" | "stopped"; error: ApiError | null; cells: Cells }
export type Rows = Readonly<Record<string, Row>>;
const isBusy = (row: Row) => row.state === "waiting" || row.state === "reading";

export function createReading(extract: (path: string, fields: ExtractField[]) => Promise<ExtractedValue[]>, toError: (error: unknown) => ApiError) {
  const store = createStore<Rows>({});
  const lanes = createLanes(3);
  /** Fields being read for each path. */
  const asked = new Map<string, string>();
  const patch = (path: string, change: Partial<Row>) => store.set((rows) => ({ ...rows, [path]: { ...(rows[path] ?? { state: "waiting", error: null, cells: {} }), ...change } }));
  return {
    store,
    /** Asks only for what is not known yet. */
    read(paths: readonly string[], fields: readonly TaughtField[]) {
      for (const path of paths) {
        const row = store.get()[path];
        const wanted = unread(row?.cells ?? {}, fields);
        const key = wanted.map((field) => `${field.id}${fieldKey(field)}`).join();
        if (row && isBusy(row) && asked.get(path) === key) continue;
        if (wanted.length === 0) {
          lanes.drop(path);
          patch(path, { state: "done", error: null });
          continue;
        }
        asked.set(path, key);
        patch(path, { state: "waiting", error: null });
        lanes.add(path, {
          start: () => patch(path, { state: "reading" }),
          work: () => extract(path, wanted.map(toExtractField)),
          done: (values) => patch(path, { state: "done", cells: mergeCells(store.get()[path]?.cells ?? {}, wanted, values) }),
          failed: (error) => patch(path, { state: "failed", error: toError(error) }),
        });
      }
    },
    stop() {
      for (const [path, row] of Object.entries(store.get())) {
        if (!isBusy(row)) continue;
        lanes.drop(path);
        patch(path, { state: "stopped" });
      }
    },
    /** The person accepted or corrected a value. */
    review(path: string, field: string, change?: Pick<Cell, "value" | "text">) {
      const row = store.get()[path];
      const cell = row?.cells[field];
      if (!cell) return;
      patch(path, { cells: { ...row.cells, [field]: { ...cell, ...change, edited: cell.edited || change !== undefined, reviewed: true } } });
    },
    forget(paths: readonly string[]) {
      for (const path of paths) lanes.drop(path);
      store.set((rows) => Object.fromEntries(Object.entries(rows).filter(([path]) => !paths.includes(path))));
    },
  };
}
export type Reading = ReturnType<typeof createReading>;
