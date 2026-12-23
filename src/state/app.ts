import { backend, platform } from "../lib/backend";
import { indexCatalog, type CatalogIndex } from "../lib/formats";
import { createStore, useStore } from "../lib/store";
import { getDict } from "../i18n";
import { draggingStore, receiveFiles, sendToConvert } from "./intake";
import { addJobs, applyJobEvent, setBatchListener } from "./jobs";
import { settingsStore } from "./settings";
import { announce, notifyError } from "./ui";

export type Boot = { state: "loading" } | { state: "ready"; catalog: CatalogIndex } | { state: "failed"; error: unknown };
export const bootStore = createStore<Boot>({ state: "loading" });

export function getCatalog(): CatalogIndex {
  const boot = bootStore.get();
  if (boot.state !== "ready") throw new Error("The catalogue is not loaded yet");
  return boot.catalog;
}
export function useCatalog(): CatalogIndex {
  const boot = useStore(bootStore);
  if (boot.state !== "ready") throw new Error("The catalogue is not loaded yet");
  return boot.catalog;
}

let listening = false;
/** Files that arrived before the catalogue. */
const early: string[] = [];
function whenReady(deliver: (paths: string[]) => void) {
  return (paths: string[]) => (bootStore.get().state === "ready" ? deliver(paths) : void early.push(...paths));
}
/** Called once from main.tsx, outside React, so its listeners live exactly as long as the window. */
export async function startApp() {
  bootStore.set({ state: "loading" });
  try {
    if (!listening) {
      listening = true;
      setBatchListener((summary) => announce(getDict().jobs.batchFinished(summary.done, summary.failed)));
      const receive = whenReady(receiveFiles);
      await Promise.all([
        backend.onJob(applyJobEvent),
        backend.onOpenFiles(whenReady(sendToConvert)),
        platform.onDrag((event) => {
          draggingStore.set(event.type === "enter" ? Math.max(1, event.count) : 0);
          if (event.type === "drop") receive(event.paths);
        }),
      ]);
    }
    const [catalog, settings, jobs] = await Promise.all([backend.catalog(), backend.settings(), backend.jobs()]);
    settingsStore.set(settings);
    addJobs(jobs);
    bootStore.set({ state: "ready", catalog: indexCatalog(catalog) });
    backend.takeStartupFiles().then((paths) => sendToConvert([...paths, ...early.splice(0)]), notifyError);
  } catch (error) {
    bootStore.set({ state: "failed", error });
  }
}
