import type { ApiError } from "../lib/api";
import { toApiError } from "../lib/backend";
import { createStore } from "../lib/store";

export type ScreenId = "convert" | "office" | "pdf" | "ocr" | "download" | "auto" | "history" | "settings";
export const screenStore = createStore<ScreenId>("convert");
/** Whether the list of keyboard shortcuts is open. */
export const shortcutsStore = createStore(false);

export type Notice = { id: number } & ({ kind: "error"; error: ApiError } | { kind: "info"; text: string });
export const noticesStore = createStore<Notice[]>([]);
let nextNotice = 1;

export function dismissNotice(id: number) {
  noticesStore.set((list) => list.filter((notice) => notice.id !== id));
}
export function notifyError(error: unknown) {
  const notice: Notice = { id: nextNotice++, kind: "error", error: toApiError(error) };
  noticesStore.set((list) => [...list.slice(-2), notice]);
}
export function notify(text: string) {
  const notice: Notice = { id: nextNotice++, kind: "info", text };
  noticesStore.set((list) => [...list.slice(-2), notice]);
  window.setTimeout(() => dismissNotice(notice.id), 4000);
}

/** Read aloud by screen readers. */
export const announcementStore = createStore("");
export function announce(text: string) {
  // A repeated text would not be announced again.
  announcementStore.set((previous) => (previous === text ? `${text} ` : text));
}
