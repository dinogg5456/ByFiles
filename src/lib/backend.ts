// The UI talks to ByFiles only through this module. Outside Tauri (a plain browser) a simulated
// backend is loaded on demand, so the desktop app never downloads or runs it.
import { api, type ApiError } from "./api";
import { platform as native, type Platform } from "./platform";

export type Backend = typeof api;

const simulated = "__TAURI_INTERNALS__" in window ? null : await import("./mock");
export const backend: Backend = simulated?.mockApi ?? api;
export const platform: Platform = simulated?.mockPlatform ?? native;

const CODES: readonly string[] = ["cancelled", "engineUnavailable", "unsupported", "password", "invalidInput", "noText", "invalidOption", "io", "failed",
  "offline", "linkSite", "linkTools", "linkProtected", "linkBlocked", "linkNoVideo", "linkNoAudio", "linkLogin", "linkGone", "linkChanged"];

/** Commands reject with ApiError, but plugins and the IPC layer may throw anything. */
export function toApiError(error: unknown): ApiError {
  if (typeof error === "object" && error !== null && "code" in error && CODES.includes(String(error.code))) return error as ApiError;
  return { code: "failed", detail: error instanceof Error ? error.message : String(error) };
}
