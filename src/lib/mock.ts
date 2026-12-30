// Simulated backend for working on the UI in a plain browser. Never loaded inside Tauri.
import type {
  ApiError, ErrorCode, Family, FileInfo, FormatInfo, HistoryItem, Job, Preview, Profile, Route, Settings, WatchRule,
} from "./api";
import type { Backend } from "./backend";
import { mockLinks } from "./mockLinks";
import { mockLearn } from "./mockLearn";
import { mockSheets } from "./mockSheets";
import { fileName, parentFolder } from "./paths";
import type { DragEvent, Platform } from "./platform";

const FORMATS: FormatInfo[] = (
  [
    ["document", "pdf:PDF docx:Word doc:Word_97-2003 odt:OpenDocument rtf:RTF txt:TXT html:HTML:html,htm md:Markdown epub:EPUB"],
    ["sheet", "xlsx:Excel xls:Excel_97-2003 ods:OpenDocument_Calc csv:CSV:csv,tsv json:JSON xml:XML yaml:YAML:yaml,yml"],
    ["slides", "pptx:PowerPoint ppt:PowerPoint_97-2003 odp:OpenDocument_Impress"],
    ["image", "jpg:JPG:jpg,jpeg png:PNG webp:WebP avif:AVIF heic:HEIC tiff:TIFF:tiff,tif bmp:BMP gif:GIF ico:ICO svg:SVG"],
    ["audio", "mp3:MP3 wav:WAV flac:FLAC aac:AAC_(M4A):m4a,aac ogg:OGG:ogg,opus"],
    ["video", "mp4:MP4 mkv:MKV mov:MOV webm:WebM avi:AVI"],
    ["archive", "zip:ZIP 7z:7Z tar:TAR targz:TAR.GZ:tar.gz,tgz rar:RAR folder:Folder:"],
  ] satisfies [Family, string][]
).flatMap(([family, list]) =>
  list.split(" ").map((item) => {
    const [id, label, extensions = id] = item.split(":");
    return { id, label: label.replaceAll("_", " "), family, extensions: extensions ? extensions.split(",") : [] };
  }),
);

const ids = (family: Family) => FORMATS.filter((format) => format.family === family).map((format) => format.id);
function cross(from: string[], to: string[], fidelity: Route["fidelity"]): Route[] {
  return from.flatMap((a) => to.filter((b) => a !== b).map((b) => ({ from: a, to: b, fidelity })));
}
const ROUTES: Route[] = [
  ...cross(["docx", "doc", "odt", "rtf", "html", "xlsx", "xls", "ods", "pptx", "ppt", "odp"], ["pdf"], "high"),
  ...cross(["txt", "md", "epub", "csv"], ["pdf"], "good"),
  ...cross(["pdf"], ["docx"], "good"),
  ...cross(["pdf"], ["jpg", "png", "webp", "tiff"], "high"),
  ...cross(["pdf"], ["txt", "html", "md", "rtf", "odt", "epub", "xlsx", "csv", "pptx"], "basic"),
  ...cross(["docx", "doc", "odt", "rtf"], ["docx", "odt", "rtf"], "high"),
  ...cross(["docx", "doc", "odt", "rtf", "txt", "html", "md", "epub"], ["docx", "html", "md", "txt", "epub"], "good"),
  ...cross(["xlsx", "xls", "ods", "csv", "json", "xml", "yaml"], ["xlsx", "ods", "csv", "json", "xml", "yaml"], "good"),
  ...cross(["pptx", "ppt", "odp"], ["pptx", "odp"], "high"),
  ...cross(["pptx", "ppt", "odp"], ["jpg", "png"], "high"),
  ...cross(ids("image"), ["jpg", "png", "webp", "avif", "tiff", "bmp", "gif", "ico", "pdf"], "high"),
  ...cross(["jpg", "png", "tiff", "heic", "webp", "bmp"], ["docx", "txt"], "basic"),
  ...cross(ids("audio"), ids("audio"), "high"),
  ...cross(ids("video"), ids("video"), "high"),
  ...cross(ids("video"), [...ids("audio"), "gif"], "good"),
  ...cross(["zip", "7z", "tar", "targz", "rar"], ["folder", "zip", "7z", "tar", "targz"], "high"),
];

const HOME = "C:\\Users\\Ana\\Documentos";
const SAMPLES: [string, number][] = [
  [`${HOME}\\Informe anual 2026.pdf`, 4_812_330],
  [`${HOME}\\Contrato de arriendo (protegido).pdf`, 912_004],
  [`${HOME}\\Tesis de grado, capítulo 3: resultados y discusión final con correcciones del comité.pdf`, 18_220_511],
  [`${HOME}\\Escaneo dañado.pdf`, 44_120],
  [`${HOME}\\Propuesta comercial.docx`, 288_100],
  [`${HOME}\\Presupuesto obra.xlsx`, 96_400],
  ["D:\\Fotos\\Cartagena\\IMG_2041.HEIC", 3_100_222],
  ["D:\\Fotos\\Cartagena\\IMG_2042.HEIC", 2_870_110],
  ["D:\\Fotos\\Cartagena\\IMG_2057.HEIC", 3_410_900],
  ["D:\\Grabaciones\\Entrevista.wav", 88_300_000],
  ["D:\\Videos\\Clase de física.mp4", 742_000_000],
  [`${HOME}\\firma escaneada.jpg`, 84_000],
  [`${HOME}\\Respaldo.rar`, 12_000_300],
  [`${HOME}\\plano.dwg`, 6_000_000],
];

const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const reject = (code: ErrorCode, detail: string) => Promise.reject<never>({ code, detail } satisfies ApiError);

function detect(name: string): string | null {
  const lower = name.toLowerCase();
  let best: [string, number] | null = null;
  for (const format of FORMATS)
    for (const ext of format.extensions) if (lower.endsWith(`.${ext}`) && (!best || ext.length > best[1])) best = [format.id, ext.length];
  return best?.[0] ?? null;
}

const PASSWORD = "1234";
const isLocked = (path: string) => path.includes("(protegido)");
const pageCount = (path: string) => (detect(path) === "pdf" ? 6 + (fileName(path).length % 30) : 1);

const listeners = new Set<(job: Job) => void>();
const jobs = new Map<number, Job>();
const passwords = new Map<number, string>();
const perFile = new Map<number, (string | null)[]>();
let nextId = 1;

let settings: Settings = { theme: "system", language: "es", outputDir: null, parallelJobs: 2, openWhenDone: false };
let shell = false;
let profiles: Profile[] = [
  { id: "p1", name: "Fotos para la web", to: "webp", options: { quality: 78, maxWidth: 1920, stripMetadata: true } },
  { id: "p2", name: "Escaneados a Word", to: "docx", options: { ocr: "always", ocrLanguage: "es" } },
];
let watches: WatchRule[] = [
  { id: "w1", name: "Facturas del escáner", folder: "D:\\Escáner\\Entrada", from: ["jpg", "tiff"], to: "pdf", options: {}, outputDir: `${HOME}\\Facturas`, enabled: true },
  { id: "w2", name: "Audios de clase", folder: "D:\\Grabaciones", from: [], to: "mp3", options: { audioBitrateKbps: 128 }, outputDir: "D:\\Grabaciones\\MP3", enabled: false },
];
const DAY = 86_400_000;
let history: HistoryItem[] = Array.from({ length: 46 }, (_, i): HistoryItem => {
  const [path] = SAMPLES[(i * 5) % 11];
  const from = detect(path)!;
  const routes = ROUTES.filter((route) => route.from === from);
  const tool = from === "pdf" && i % 3 === 0 ? ["merge", "compress", "ocr"][i % 9 === 0 ? 0 : i % 2 ? 1 : 2] : null;
  const ok = i % 8 !== 5;
  const to = tool ? "pdf" : routes[i % Math.min(4, routes.length)].to;
  return {
    id: 1000 - i, finishedAt: Date.now() - i * i * 0.012 * DAY - 240_000, name: fileName(path), input: path, from, to, tool,
    outputs: ok ? [path.replace(/\.[^.]+$/, `.${to}`)] : [], ok, errorCode: ok ? null : "invalidInput", durationMs: 900 + ((i * 7919) % 60_000),
  };
});

function update(id: number, change: Partial<Job>) {
  const job = { ...jobs.get(id)!, ...change };
  jobs.set(id, job);
  for (const listener of listeners) listener(job);
}

function create(partial: Pick<Job, "inputs" | "from" | "to" | "tool">, watchId: string | null = null): Job {
  const job: Job = {
    id: nextId++, name: fileName(partial.inputs[0]), ...partial, state: "queued", progress: 0, stage: "", outputs: [], errorCode: null, errorDetail: null, watchId,
  };
  jobs.set(job.id, job);
  return job;
}

function pump() {
  const running = [...jobs.values()].filter((job) => job.state === "running").length;
  for (const job of [...jobs.values()].filter((item) => item.state === "queued").slice(0, Math.max(0, settings.parallelJobs - running))) void run(job.id);
}

async function run(id: number) {
  const started = Date.now();
  update(id, { state: "running", stage: "reading", progress: 0 });
  const { inputs, to, from, tool, name } = jobs.get(id)!;
  const outputDir = tool === "download" ? "C:\\Users\\Ana\\Downloads" : parentFolder(inputs[0]);
  const steps = 14 + (id % 5) * 6;
  const finish = (change: Partial<Job>) => {
    update(id, change);
    const job = jobs.get(id)!;
    if (job.state !== "cancelled")
      history = [{ id, finishedAt: Date.now(), name, input: inputs[0], from, to, tool, outputs: job.outputs, ok: job.state === "done", errorCode: job.errorCode, durationMs: Date.now() - started }, ...history];
    pump();
  };
  for (let step = 1; step <= steps; step++) {
    await wait(110 + ((id * step * 37) % 120));
    if (jobs.get(id)?.state !== "running") return pump();
    const progress = step / steps;
    if (progress > 0.2 && inputs.some((path, i) => isLocked(path) && (perFile.get(id)?.[i] ?? passwords.get(id)) !== PASSWORD)) return finish({ state: "failed", errorCode: "password", errorDetail: "password required or incorrect" });
    if (progress > 0.5 && name.includes("dañado")) return finish({ state: "failed", errorCode: "invalidInput", errorDetail: "the file is damaged or unreadable: xref table not found at offset 44031" });
    update(id, { progress, stage: progress < 0.2 ? "reading" : progress > 0.85 ? "writing" : tool === "ocr" ? "ocr" : tool === "download" ? "downloading" : "converting" });
  }
  const stem = name.replace(/\.[^.]+$/, "");
  const many = to === "jpg" && from === "pdf" ? 8 : tool === "split" ? 3 : 1;
  const ext = FORMATS.find((format) => format.id === to)?.extensions[0];
  const outputs = Array.from({ length: many }, (_, i) => `${outputDir}\\${stem}${many > 1 ? ` ${i + 1}` : tool ? " (1)" : ""}${ext ? `.${ext}` : ""}`);
  finish({ state: "done", progress: 1, stage: "", outputs });
}

function hash(text: string): number {
  let h = 7;
  for (const char of text) h = (h * 31 + char.charCodeAt(0)) >>> 0;
  return h;
}

function draw(path: string, page: number, width: number): Preview {
  const image = detect(path) !== "pdf";
  const signature = fileName(path).includes("firma");
  const height = Math.round(width * (signature ? 0.4 : image ? 0.7 : 1.414));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const g = canvas.getContext("2d")!;
  g.scale(width / 100, width / 100);
  const h = height / (width / 100);
  let seed = hash(path) + page * 97;
  const random = () => ((seed = (seed * 1103515245 + 12345) >>> 0) % 1000) / 1000;
  if (signature) {
    g.fillStyle = "#f8f7f4";
    g.fillRect(0, 0, 100, h);
    g.strokeStyle = "#1d3fa8";
    g.lineWidth = 1.2;
    g.stroke(new Path2D("M18 26C24 4 32 8 28 22S22 34 34 22 44 10 42 20 46 28 52 18 58 12 58 22 66 24 84 12M22 33C40 28 60 29 80 27"));
  } else if (image) {
    const sky = g.createLinearGradient(0, 0, 0, h);
    sky.addColorStop(0, "#5fb0c9");
    sky.addColorStop(1, "#f6d9a8");
    g.fillStyle = sky;
    g.fillRect(0, 0, 100, h);
    g.fillStyle = "#fff3cf";
    g.beginPath();
    g.arc(30 + random() * 40, 22, 7, 0, 7);
    g.fill();
    for (const [color, base] of [["#4d8f97", 40], ["#256a6d", 50], ["#0f4447", 60]] as const) {
      g.fillStyle = color;
      g.beginPath();
      g.moveTo(0, h);
      for (let x = 0; x <= 100; x += 10) g.lineTo(x, base - random() * 12);
      g.lineTo(100, h);
      g.fill();
    }
  } else {
    g.fillStyle = "#fff";
    g.fillRect(0, 0, 100, h);
    g.fillStyle = "#1c1c1c";
    g.font = "bold 6px sans-serif";
    g.fillText(page === 1 ? "Informe anual" : `Sección ${page - 1}`, 12, 20);
    let y = 28;
    while (y < h - 16) {
      if (random() > 0.86 && y < h - 48) {
        g.fillStyle = "#ececec";
        g.fillRect(12, y, 76, 26);
        g.fillStyle = ["#d63a2f", "#1f5fbf", "#1c7a45"][page % 3];
        for (let i = 0; i < 8; i++) {
          const bar = 4 + random() * 18;
          g.fillRect(16 + i * 9, y + 24 - bar, 5, bar);
        }
        y += 31;
        continue;
      }
      g.fillStyle = "#c9c9c9";
      const end = random() > 0.8;
      g.fillRect(12, y, end ? 30 + random() * 30 : 74 + random() * 2, 1.300);
      y += end ? 6 : 3.400;
    }
    g.fillStyle = "#808080";
    g.font = "3px sans-serif";
    g.fillText(String(page), 49, h - 6);
  }
  return { dataUrl: canvas.toDataURL("image/png"), width, height, pages: pageCount(path) };
}

export const mockApi: Backend = {
  catalog: async () => ({ formats: FORMATS, routes: ROUTES }),
  engines: async () => [
    { id: "office", label: "Microsoft Office", available: true, detail: "16.0" },
    { id: "libreoffice", label: "LibreOffice", available: false, detail: "not installed" },
    { id: "pdfium", label: "PDFium", available: true, detail: "7208" },
    { id: "ocr", label: "Windows OCR", available: true, detail: "es, en-US" },
    { id: "ffmpeg", label: "FFmpeg", available: true, detail: "8.0" },
  ],
  async inspect(paths) {
    await wait(120);
    return paths.map((path): FileInfo => ({
      path, name: fileName(path), size: SAMPLES.find(([sample]) => sample === path)?.[1] ?? 20_000 + (hash(path) % 9_000_000), format: detect(path),
    }));
  },
  async enqueue(files) {
    const created = files.map((file) => create({ inputs: [file.path], from: file.from, to: file.to, tool: null }));
    // On purpose: the first events go out before this call resolves.
    pump();
    await wait(60);
    return created;
  },
  async runPdfTool(request) {
    console.info("pdf tool", request);
    const job = create({ inputs: request.inputs, from: detect(request.inputs[0]) ?? "pdf", to: request.tool.kind === "extractImages" ? "png" : "pdf", tool: request.tool.kind });
    const password = request.tool.kind === "unlock" ? request.tool.password : request.password;
    if (password) passwords.set(job.id, password);
    if (request.passwords) perFile.set(job.id, request.passwords);
    pump();
    return job;
  },
  async runOfficeTool({ inputs, tool }) {
    console.info("office tool", inputs, tool);
    const from = detect(inputs[0]) ?? "xlsx";
    const job = create({ inputs, from, to: tool.kind === "fillTemplate" ? tool.output : tool.kind === "replaceText" ? from : "xlsx", tool: tool.kind });
    pump();
    return job;
  },
  ...mockLinks,
  async enqueueLinks(requests) {
    const created = requests.map((request) => {
      const job = create({ inputs: [request.url], from: request.target.kind, to: request.target.kind, tool: "download" });
      update(job.id, { name: request.title });
      return jobs.get(job.id)!;
    });
    pump();
    return created;
  },
  ...mockSheets,
  ...mockLearn,
  jobs: async () => [...jobs.values()],
  async cancel(id) {
    update(id, { state: "cancelled", stage: "", errorCode: "cancelled" });
    pump();
  },
  async retry(id, password) {
    if (password) passwords.set(id, password);
    update(id, { state: "queued", progress: 0, stage: "", errorCode: null, errorDetail: null });
    pump();
  },
  async clearFinished() {
    for (const [id, job] of jobs) if (job.state !== "queued" && job.state !== "running") jobs.delete(id);
  },
  async pdfInfo(path, password) {
    await wait(150);
    if (isLocked(path) && password !== PASSWORD) return reject("password", "password required or incorrect");
    return { pages: pageCount(path), title: fileName(path).replace(/\.[^.]+$/, ""), author: "Ana Torres", subject: null, keywords: "informe, 2026", creator: "Microsoft Word 2024", encrypted: isLocked(path) };
  },
  appInfo: async () => ({ version: "0.1.0", tauri: "2.9.0", os: "Windows 11" }),
  diagnostics: async () => "ByFiles 0.1.0\nTauri 2.9.0\nWindows 11\nffmpeg 8.0",
  openLogs: async () => console.info("logs"),
  openLicenses: async () => console.info("licenses"),
  async preview(path, page, width, password) {
    await wait(90 + Math.random() * 160);
    if (!["pdf", ...ids("image")].includes(detect(path) ?? "")) return reject("unsupported", "no preview for this format");
    if (isLocked(path) && password !== PASSWORD) return reject("password", "password required or incorrect");
    if (path.includes("dañado")) return reject("invalidInput", "xref table not found");
    return draw(path, page, width);
  },
  ocrLanguages: async () => ["es", "en-US", "pt-BR", "fr"],
  async history(query, limit) {
    await wait(80);
    const needle = query.toLowerCase();
    return history.filter((item) => item.name.toLowerCase().includes(needle)).slice(0, limit);
  },
  async clearHistory() {
    history = [];
  },
  profiles: async () => profiles,
  async saveProfile(profile) {
    profiles = [...profiles.filter((item) => item.id !== profile.id), profile];
  },
  async deleteProfile(id) {
    profiles = profiles.filter((item) => item.id !== id);
  },
  watches: async () => watches,
  async saveWatch(rule) {
    watches = watches.some((item) => item.id === rule.id) ? watches.map((item) => (item.id === rule.id ? rule : item)) : [...watches, rule];
  },
  async deleteWatch(id) {
    watches = watches.filter((item) => item.id !== id);
  },
  settings: async () => settings,
  async saveSettings(next) {
    settings = next;
  },
  shellIntegration: async () => shell,
  async setShellIntegration(enabled) {
    shell = enabled;
  },
  takeStartupFiles: async () => [],
  openPath: async (path) => console.info("open", path),
  revealPath: async (path) => console.info("reveal", path),
  async onJob(cb) {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
  onOpenFiles: async () => () => {},
};

export const mockPlatform: Platform = {
  async pickFiles({ multiple, filter }) {
    const all = SAMPLES.map(([path]) => path);
    const matching = filter ? all.filter((path) => filter.extensions.some((ext) => path.toLowerCase().endsWith(`.${ext}`))) : all;
    return multiple ? matching : matching.slice(0, 1);
  },
  pickFolder: async () => "D:\\Salida",
  async onDrag(cb: (event: DragEvent) => void) {
    // Real files dropped on the page only lend their names.
    const over = (event: globalThis.DragEvent) => {
      event.preventDefault();
      if (event.type === "dragenter" && !event.relatedTarget) cb({ type: "enter", count: event.dataTransfer?.items.length ?? 1 });
      if (event.type === "dragleave" && !event.relatedTarget) cb({ type: "leave" });
      if (event.type === "drop") cb({ type: "drop", paths: [...(event.dataTransfer?.files ?? [])].map((file) => `${HOME}\\${file.name}`) });
    };
    const events = ["dragenter", "dragover", "dragleave", "drop"] as const;
    for (const name of events) window.addEventListener(name, over);
    return () => {
      for (const name of events) window.removeEventListener(name, over);
    };
  },
  minimize: async () => {},
  toggleMaximize: async () => {},
  close: async () => {},
  onCloseBlocked: async () => () => {},
  quit: async () => {},
  isMaximized: async () => false,
  onResized: async () => () => {},
};
