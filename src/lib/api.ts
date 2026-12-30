// Contract with the Rust side. Rust types are serialized in camelCase.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Family = "document" | "sheet" | "slides" | "image" | "audio" | "video" | "archive";
export type Fidelity = "high" | "good" | "basic";
export interface FormatInfo { id: string; label: string; family: Family; extensions: string[] }
export interface Route { from: string; to: string; fidelity: Fidelity }
export interface Catalog { formats: FormatInfo[]; routes: Route[] }
export interface EngineStatus { id: string; label: string; available: boolean; detail: string }
/** format is null when ByFiles does not know the file type. */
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

export type SplitBy =
  | { by: "sheets" }
  /** sheet null = the first */
  | { by: "rows"; count: number; sheet: string | null }
  | { by: "column"; column: string; sheet: string | null };
export interface ReplaceRule { find: string; replace: string; matchCase: boolean; wholeWord: boolean }
/** key null aligns rows by content. */
export interface CompareOptions { key: string | null; ignoreCase: boolean; ignoreSpaces: boolean }
/** dmy 31/12/2026, mdy 12/31/2026, iso 2026-12-31, long "31 de diciembre de 2026" */
export interface TextStyle { date: "dmy" | "mdy" | "iso" | "long"; decimalComma: boolean }
/** Every occurrence of find in the template becomes the value of column. find is any text of the document. */
export interface FillField { find: string; column: string }
export type OfficeTool =
  /** stack = one table, tabs = one workbook with every sheet. sourceColumn only with stack. */
  | { kind: "mergeSheets"; mode: "stack" | "tabs"; sourceColumn: boolean }
  | { kind: "splitSheet"; split: SplitBy }
  /** Two inputs: before and after. */
  | { kind: "compareSheets"; options: CompareOptions }
  | { kind: "replaceText"; rules: ReplaceRule[] }
  /** One input, the .docx template. namePattern such as "Contrato {Nombre}"; empty numbers the files. */
  | { kind: "fillTemplate"; list: string; sheet: string | null; fields: FillField[]; namePattern: string; output: "docx" | "pdf"; style: TextStyle };
export interface OfficeToolRequest { inputs: string[]; tool: OfficeTool }
/** rows excludes the header; sample has at most 5 rows. */
export interface SheetInfo { name: string; columns: string[]; rows: number; sample: string[][] }
/** column null = the whole row. row is 1-based as Excel numbers it: in the second file, or in the first when removed. */
export interface Change { kind: "added" | "removed" | "changed"; sheet: string; row: number; column: string | null; before: string; after: string }
/** onlyBefore/onlyAfter: "Sheet" or "Sheet: Column". changes holds the first 500. */
export interface CompareReport { addedRows: number; removedRows: number; changedCells: number; onlyBefore: string[]; onlyAfter: string[]; changes: Change[] }
export interface ReplaceCount { count: number; samples: { before: string; found: string; replaced: string; after: string }[] }

export type FieldKind = "text" | "number" | "date";
/** Label next to the value; the engine moves the area with it. Keep it as received. */
export interface Anchor { text: string; dx: number; dy: number }
export interface ExtractField { name: string; kind: FieldKind; area: Area; anchor: Anchor | null }
export interface LearnedField { text: string; kind: FieldKind; anchor: Anchor | null; name: string | null }
/** value is normalised: "1234.5", "2026-12-31" or the text. */
export interface ExtractedValue { text: string; value: string; certainty: "sure" | "doubt" | "missing"; area: Area | null }
export interface ExtractTemplate { id: string; name: string; fields: ExtractField[] }
export type DocumentKind = "invoice" | "receipt" | "contract" | "quote" | "payslip" | "statement" | "letter" | "certificate" | "report";
/** null when not found; never guessed. date "2026-12-31", total "1234.50". */
export interface NameFacts { date: string | null; kind: DocumentKind | null; issuer: string | null; number: string | null; total: string | null; title: string | null }
/** to is null when it failed. The name may get " (2)" if it was taken. */
export interface RenameResult { from: string; to: string | null; error: ApiError | null }

/** One video. index: its place in a post with several, from 1. height: shorter side, null when unknown. */
export interface LinkItem {
  url: string; index: number | null; title: string; author: string | null;
  /** seconds */ duration: number | null; height: number | null; thumbnail: string | null;
  /** On air or not started yet: it cannot be downloaded. */ live: boolean;
}
/** more: only the first 200 are here. */
export interface FoundLink { title: string; list: boolean; more: boolean; items: LinkItem[] }
/** height null = the best there is. */
export type LinkTarget = { kind: "mp4"; height: number | null } | { kind: "mp3"; kbps: number };
export interface LinkRequest { url: string; index: number | null; title: string; target: LinkTarget; /** seconds */ start: number | null; end: number | null }

export type JobState = "queued" | "running" | "done" | "failed" | "cancelled";
export type ErrorCode = "cancelled" | "engineUnavailable" | "unsupported" | "password" | "invalidInput" | "noText" | "invalidOption" | "io" | "failed" | LinkErrorCode;
export type LinkErrorCode =
  | "offline" | "linkSite" | "linkTools" | "linkProtected" | "linkBlocked" | "linkNoVideo" | "linkNoAudio" | "linkLogin" | "linkGone" | "linkChanged";
export interface Job {
  id: number; name: string; inputs: string[];
  from: string; to: string;
  /** PdfTool or OfficeTool kind, "download", null for conversions. */ tool: string | null;
  state: JobState; /** 0-1 */ progress: number;
  stage: "reading" | "downloading" | "converting" | "ocr" | "writing" | "alreadyOptimal" | "";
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
  /** Version of yt-dlp, or null while it is not installed. */
  linkTools: () => invoke<string | null>("link_tools"),
  /** Downloads or updates yt-dlp and Deno. Returns the version. */
  installLinkTools: () => invoke<string>("link_tools_install"),
  onLinkTools: (cb: (progress: number) => void): Promise<UnlistenFn> => listen<number>("link-tools", (e) => cb(e.payload)),
  lookLink: (url: string) => invoke<FoundLink>("look_link", { url }),
  /** A data URL. */
  linkThumbnail: (url: string) => invoke<string>("link_thumbnail", { url }),
  /** outputDir null = the folder in settings, or Downloads. */
  enqueueLinks: (requests: LinkRequest[], outputDir: string | null) => invoke<Job[]>("enqueue_links", { requests, outputDir }),
  jobs: () => invoke<Job[]>("list_jobs"),
  cancel: (id: number) => invoke<void>("cancel_job", { id }),
  retry: (id: number, password?: string) => invoke<void>("retry_job", { id, password: password ?? null }),
  clearFinished: () => invoke<void>("clear_finished"),
  /** page is 1-based. PDFs and images only; others reject with "unsupported". */
  preview: (path: string, page: number, width: number, password?: string) =>
    invoke<Preview>("preview", { path, page, width, password: password ?? null }),
  runOfficeTool: (request: OfficeToolRequest, outputDir: string | null) => invoke<Job>("enqueue_office_tool", { request, outputDir }),
  /** xlsx, xls, ods and csv. */
  sheetInfo: (path: string) => invoke<SheetInfo[]>("sheet_info", { path }),
  compareSheets: (before: string, after: string, options: CompareOptions) => invoke<CompareReport>("compare_sheets", { before, after, options }),
  /** docx, xlsx and pptx. */
  countMatches: (path: string, rules: ReplaceRule[]) => invoke<ReplaceCount>("count_matches", { path, rules }),
  /** Paragraphs of a .docx. */
  templateText: (path: string) => invoke<string[]>("template_text", { path }),
  /** A PDF or picture to preview and read any document. PDFs and pictures return their own path; Word and others, a temporary PDF. */
  viewable: (path: string) => invoke<string>("viewable", { path }),
  /** path must come from viewable. */
  learnField: (path: string, area: Area, password?: string) => invoke<LearnedField>("learn_field", { path, area, password: password ?? null }),
  /** Any document; one value per field, in order. */
  extractFields: (path: string, fields: ExtractField[], password?: string) =>
    invoke<ExtractedValue[]>("extract_fields", { path, fields, password: password ?? null }),
  /** Writes an .xlsx and returns the files made. Rows hold normalised values. */
  saveTable: (name: string, columns: { name: string; kind: FieldKind }[], rows: string[][], outputDir: string) =>
    invoke<string[]>("save_table", { name, columns, rows, outputDir }),
  extractTemplates: () => invoke<ExtractTemplate[]>("extract_templates_list"),
  saveExtractTemplate: (template: ExtractTemplate) => invoke<void>("extract_template_save", { template }),
  deleteExtractTemplate: (id: string) => invoke<void>("extract_template_delete", { id }),
  nameFacts: (path: string, password?: string) => invoke<NameFacts>("name_facts", { path, password: password ?? null }),
  /** Renames the originals in their folder. name has no extension: the file keeps its own. */
  renameFiles: (items: { path: string; name: string }[]) => invoke<RenameResult[]>("rename_files", { items }),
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
  /** Files passed on the command line or from "Convertir con ByFiles"; emptied once read. */
  takeStartupFiles: () => invoke<string[]>("take_startup_files"),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  onJob: (cb: (job: Job) => void): Promise<UnlistenFn> => listen<Job>("job-update", (e) => cb(e.payload)),
  onOpenFiles: (cb: (paths: string[]) => void): Promise<UnlistenFn> => listen<string[]>("open-files", (e) => cb(e.payload)),
};
