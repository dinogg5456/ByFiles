// Native window, file pickers and drag and drop.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";

export type DragEvent = { type: "enter"; count: number } | { type: "leave" } | { type: "drop"; paths: string[] };
export interface PickOptions { title: string; multiple: boolean; filter?: { name: string; extensions: string[] } }

export const platform = {
  async pickFiles({ title, multiple, filter }: PickOptions): Promise<string[]> {
    const picked = await open({ title, multiple, directory: false, filters: filter ? [filter] : undefined });
    return picked === null ? [] : [picked].flat();
  },
  pickFolder: (title: string): Promise<string | null> => open({ title, directory: true, multiple: false }),
  onDrag: (cb: (event: DragEvent) => void): Promise<() => void> =>
    getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter") cb({ type: "enter", count: payload.paths.length });
      else if (payload.type === "drop") cb({ type: "drop", paths: payload.paths });
      else if (payload.type === "leave") cb({ type: "leave" });
    }),
  minimize: () => getCurrentWindow().minimize(),
  toggleMaximize: () => getCurrentWindow().toggleMaximize(),
  /** Goes through the same check as Alt+F4: with jobs running, Rust keeps the window open and asks. */
  close: () => getCurrentWindow().close(),
  onCloseBlocked: (cb: (activeJobs: number) => void): Promise<() => void> => listen<number>("close-blocked", (e) => cb(e.payload)),
  quit: () => invoke<void>("quit"),
  isMaximized: () => getCurrentWindow().isMaximized(),
  onResized: (cb: () => void): Promise<() => void> => getCurrentWindow().onResized(cb),
};
export type Platform = typeof platform;
