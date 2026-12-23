import { useStore } from "../lib/store";
import { settingsStore } from "../state/settings";
import { en } from "./en";
import { es, type Dict } from "./es";

const DICTS = { es, en };

export function getDict(): Dict {
  return DICTS[settingsStore.get().language];
}
export function useT(): Dict {
  return DICTS[useStore(settingsStore, (settings) => settings.language)];
}
export type { Dict };
