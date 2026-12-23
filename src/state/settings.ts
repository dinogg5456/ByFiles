import type { Settings } from "../lib/api";
import { backend } from "../lib/backend";
import { createStore } from "../lib/store";
import { notifyError } from "./ui";

export const settingsStore = createStore<Settings>({ theme: "system", language: "es", outputDir: null, parallelJobs: 2, openWhenDone: false });

function apply({ theme, language }: Settings) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.lang = language;
}
settingsStore.subscribe(() => apply(settingsStore.get()));

export async function updateSettings(change: Partial<Settings>) {
  const before = settingsStore.get();
  const next = { ...before, ...change };
  settingsStore.set(next);
  try {
    await backend.saveSettings(next);
  } catch (error) {
    if (settingsStore.get() === next) settingsStore.set(before);
    notifyError(error);
  }
}
