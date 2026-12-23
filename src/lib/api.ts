// Contract with the Rust side. Rust types are serialized in camelCase.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Family = "document" | "sheet" | "slides" | "image" | "audio" | "video" | "archive";
export type Fidelity = "high" | "good" | "basic";
export interface FormatInfo { id: string; label: string; family: Family; extensions: string[] }
export interface Route { from: string; to: string; fidelity: Fidelity }
export interface Catalog { formats: FormatInfo[]; routes: Route[] }
export interface EngineStatus { id: string; label: string; available: boolean; detail: string }
/** format is null when ByPDF does not know the file type. */
export interface FileInfo { path: string; name: string; size: number; format: string | null }

export interface ConvertOptions {
  quality?: number | null; dpi?: number | null;
  maxWidth?: number | null; maxHeight?: number | null; stripMetadata?: boolean;
  /** "1-3,7" */ pages?: string | null;
  password?: string | null;
  ocr?: "auto" | "never" | "always"; ocrLanguage?: string | null;
  audioBitrateKbps?: number | null; videoHeight?: number | null; fps?: number | null;
  /** seconds */ trimStart?: number | null; trimEnd?: number | null;
  csvDelimiter?: string | null;
}

export type PdfTool =
  | { kind: "merge" }
  | { kind: "split"; ranges: string[] }
  | { kind: "reorder"; order: number[] }
  | { kind: "rotate"; degrees: number; pages: string | null }
  | { kind: "compress"; quality: number }
  | { kind: "protect"; password: string }
  | { kind: "unlock"; password: string }
  | { kind: "watermark"; text: string; opacity: number; position: "diagonal" | "center" | "top" | "bottom" }
  | { kind: "number"; start: number; format: string }
  | { kind: "extractImages" }
  | { kind: "ocr"; language: string | null }
  /** Inputs are pictures; margin in mm. */
  | { kind: "fromImages"; pageSize: "fit" | "a4" | "letter"; margin: number }
  /** A picture of a signature, not a certified digital signature. image = PNG data URL. */
  | { kind: "sign"; image: string; areas: Area[] }
  /** Affected pages become pictures, so the content cannot be recovered. */
  | { kind: "redact"; areas: Area[] }
  /** Fractions 0-0.45 of each visible side. */
  | { kind: "crop"; left: number; top: number; right: number; bottom: number; pages: string | null }
  /** null keeps the value, "" removes it; clear drops all metadata first. */
  | { kind: "metadata"; title: string | null; author: string | null; subject: string | null; keywords: string | null; clear: boolean };
/** Fractions 0-1 of the page as seen, from the top left; page is 1-based. */
export interface Area { page: number; x: number; y: number; width: number; height: number }
export interface PdfInfo { pages: number; title: string | null; author: string | null; subject: string | null; keywords: string | null; creator: string | null; encrypted: boolean }
export interface AppInfo { version: string; tauri: string; os: string }
export interface PdfToolRequest { inputs: string[]; tool: PdfTool; password?: string | null;
  /** One per input, for merge; null falls back to password. */ passwords?: (string | null)[] }

export type JobState = "queued" | "running" | "done" | "failed" | "cancelled";
export type ErrorCode = "cancelled" | "engineUnavailable" | "unsupported" | "password" | "invalidInput" | "noText" | "invalidOption" | "io" | "failed";
export interface Job {
  id: number; name: string; inputs: string[];
  from: string; to: string;
  /** PdfTool kind when this job is a PDF tool, otherwise null. */ tool: string | null;
  state: JobState; /** 0-1 */ progress: number;
  stage: "reading" | "converting" | "ocr" | "writing" | "alreadyOptimal" | "";
  outputs: string[]; errorCode: ErrorCode | null; errorDetail: string | null;
  /** Set when a watched folder created the job. */ watchId: string | null;
}

export interface HistoryItem {
  id: number; /** unix ms */ finishedAt: number; name: string; input: string;
  from: string; to: string; tool: string | null; outputs: string[];
  ok: boolean; errorCode: ErrorCode | null; durationMs: number;
}
export interface Profile { id: string; name: string; to: string; options: ConvertOptions }
export interface WatchRule {
  id: string; name: string; folder: string; /** Format ids to pick up; empty = any with a route. */ from: string[];
  to: string; options: ConvertOptions; outputDir: string; enabled: boolean;
}
export interface Settings {
  theme: "system" | "light" | "dark"; language: "es" | "en";
  /** null = next to the original. */ outputDir: string | null;
  parallelJobs: number; openWhenDone: boolean;
}
export interface Preview { dataUrl: string; width: number; height: number; pages: number }

/** Every command rejects with this. */
export interface ApiError { code: ErrorCode; detail: string }

export const api = {
  catalog: () => invoke<Catalog>("get_catalog"),
  engines: () => invoke<EngineStatus[]>("get_engines"),
  /** Expands folders recursively. */
  inspect: (paths: string[]) => invoke<FileInfo[]>("inspect_paths", { paths }),
  enqueue: (files: { path: string; from: string; to: string }[], options: ConvertOptions, outputDir: string | null) =>
    invoke<Job[]>("enqueue", { files, options, outputDir }),
  runPdfTool: (request: PdfToolRequest, outputDir: string | null) => invoke<Job>("enqueue_pdf_tool", { request, outputDir }),
  jobs: () => invoke<Job[]>("list_jobs"),
  cancel: (id: number) => invoke<void>("cancel_job", { id }),
  retry: (id: number, password?: string) => invoke<void>("retry_job", { id, password: password ?? null }),
  clearFinished: () => invoke<void>("clear_finished"),
  /** page is 1-based. PDFs and images only; others reject with "unsupported". */
  preview: (path: string, page: number, width: number, password?: string) =>
    invoke<Preview>("preview", { path, page, width, password: password ?? null }),
  pdfInfo: (path: string, password?: string) => invoke<PdfInfo>("pdf_info", { path, password: password ?? null }),
  appInfo: () => invoke<AppInfo>("app_info"),
  /** Plain text for a bug report: versions, engines and recent log lines. Never file names or paths. */
  diagnostics: () => invoke<string>("diagnostics"),
  openLogs: () => invoke<void>("open_logs"),
  openLicenses: () => invoke<void>("open_licenses"),
  ocrLanguages: () => invoke<string[]>("ocr_languages"),
  history: (query: string, limit: number) => invoke<HistoryItem[]>("history_list", { query, limit }),
  clearHistory: () => invoke<void>("history_clear"),
  profiles: () => invoke<Profile[]>("profiles_list"),
  saveProfile: (profile: Profile) => invoke<void>("profile_save", { profile }),
  deleteProfile: (id: string) => invoke<void>("profile_delete", { id }),
  watches: () => invoke<WatchRule[]>("watches_list"),
  saveWatch: (rule: WatchRule) => invoke<void>("watch_save", { rule }),
  deleteWatch: (id: string) => invoke<void>("watch_delete", { id }),
  settings: () => invoke<Settings>("settings_get"),
  saveSettings: (settings: Settings) => invoke<void>("settings_set", { settings }),
  shellIntegration: () => invoke<boolean>("shell_integration_get"),
  setShellIntegration: (enabled: boolean) => invoke<void>("shell_integration_set", { enabled }),
  /** Files passed on the command line or from "Convertir con ByPDF"; emptied once read. */
  takeStartupFiles: () => invoke<string[]>("take_startup_files"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  onJob: (cb: (job: Job) => void): Promise<UnlistenFn> => listen<Job>("job-update", (e) => cb(e.payload)),
  onOpenFiles: (cb: (paths: string[]) => void): Promise<UnlistenFn> => listen<string[]>("open-files", (e) => cb(e.payload)),
};
