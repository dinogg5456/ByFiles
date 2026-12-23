// Small lists that several screens share. Loaded when first shown and refreshed after each change.
import { useEffect } from "react";
import type { Profile, WatchRule } from "../lib/api";
import { backend } from "../lib/backend";
import { createStore, useStore, type Store } from "../lib/store";
import { notifyError } from "./ui";

function resource<T>(load: () => Promise<T>) {
  const store: Store<T | null> = createStore<T | null>(null);
  const refresh = () => load().then(store.set, notifyError);
  /** null while loading. */
  function use(): T | null {
    useEffect(() => {
      if (store.get() === null) void refresh();
    }, []);
    return useStore(store);
  }
  /** Runs a change and reloads. Resolves to false if it failed, with the user already told. */
  async function change(action: Promise<void>): Promise<boolean> {
    try {
      await action;
      await refresh();
      return true;
    } catch (error) {
      notifyError(error);
      return false;
    }
  }
  return { use, change };
}

export const profiles = resource<Profile[]>(() => backend.profiles());
export const watches = resource<WatchRule[]>(() => backend.watches());
export const ocrLanguages = resource<string[]>(() => backend.ocrLanguages());
