// Page images, a few at a time. The newest request goes first because it is what the user is looking at.
import { useEffect, useState } from "react";
import type { ApiError, Preview } from "../lib/api";
import { backend, toApiError } from "../lib/backend";
import { createStore, useStore } from "../lib/store";

/** Characters of image data kept in memory, about 100 MB. */
const MAX_CACHED = 100_000_000;
const MAX_LOADING = 4;
const cache = new Map<string, Preview>();
const waiting: (() => Promise<void>)[] = [];
let loading = 0;
let cachedSize = 0;

function keep(key: string, preview: Preview) {
  if (cache.has(key)) cache.delete(key);
  else cachedSize += preview.dataUrl.length;
  cache.set(key, preview);
  // The oldest go first, but never the one just asked for.
  for (const [oldest, { dataUrl }] of cache) {
    if (cachedSize <= MAX_CACHED || oldest === key) break;
    cache.delete(oldest);
    cachedSize -= dataUrl.length;
  }
}

/** Passwords typed during this session, by path. Only in memory. */
const passwordsStore = createStore<Readonly<Record<string, string>>>({});
export function rememberPassword(path: string, password: string) {
  passwordsStore.set((all) => ({ ...all, [path]: password }));
}
export function passwordFor(path: string): string | undefined {
  return passwordsStore.get()[path];
}

/** The password that last failed for each protected file ("" for none). */
const lockedStore = createStore<Readonly<Record<string, string>>>({});

function pump() {
  while (loading < MAX_LOADING && waiting.length > 0) {
    loading++;
    void waiting.pop()!().finally(() => {
      loading--;
      pump();
    });
  }
}

/** Whether any of these files was found to be protected and still has no password. */
export function useLocked(paths: readonly string[]): boolean {
  const passwords = useStore(passwordsStore);
  const locked = useStore(lockedStore);
  return paths.some((path) => locked[path] !== undefined && locked[path] === (passwords[path] ?? ""));
}

export type PreviewState = { state: "loading" } | { state: "ready"; preview: Preview } | { state: "failed"; error: ApiError };
const LOADING: PreviewState = { state: "loading" };

export function usePreview(path: string | null, page: number, width: number): PreviewState {
  const password = useStore(passwordsStore, (all) => (path === null ? undefined : all[path]));
  const key = path === null ? null : `${path}|${page}|${width}|${password ?? ""}`;
  const [result, setResult] = useState<{ key: string; value: PreviewState } | null>(null);
  const cached = key === null ? undefined : cache.get(key);
  const isCached = cached !== undefined;

  useEffect(() => {
    if (path === null || key === null || isCached) return;
    let live = true;
    const task = async () => {
      let value: PreviewState;
      try {
        const preview = cache.get(key) ?? (await backend.preview(path, page, width, password));
        keep(key, preview);
        value = { state: "ready", preview };
      } catch (error) {
        value = { state: "failed", error: toApiError(error) };
        if (value.error.code === "password") lockedStore.set((all) => ({ ...all, [path]: password ?? "" }));
      }
      if (live) setResult({ key, value });
    };
    waiting.push(task);
    pump();
    return () => {
      live = false;
      const i = waiting.indexOf(task);
      if (i >= 0) waiting.splice(i, 1);
    };
  }, [path, page, width, password, key, isCached]);

  if (cached) return { state: "ready", preview: cached };
  return result?.key === key && result ? result.value : LOADING;
}
