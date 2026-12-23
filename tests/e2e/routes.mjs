// Runs every route the real app offers. node tests/e2e/routes.mjs <empty work dir> [from,from]
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { connect } from "./cdp.mjs";

const dir = resolve(process.argv[2]);
const only = process.argv[3]?.split(",");
const seeds = join(dir, "seeds");
mkdirSync(seeds, { recursive: true });
const app = await connect();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ff = (...a) => execFileSync("ffmpeg", ["-v", "error", "-y", ...a]);

async function run(files, outputDir, options = {}) {
  const jobs = await app.invoke("enqueue", { files, options, outputDir });
  const ids = new Set(jobs.map((j) => j.id));
  for (;;) {
    const mine = (await app.invoke("list_jobs")).filter((j) => ids.has(j.id));
    if (mine.every((j) => !["queued", "running"].includes(j.state))) return mine;
    await sleep(250);
  }
}

const seed = {};
const have = (id, file) => { seed[id] = file; };
const at = (n) => join(seeds, n);
const text = "# Año nuevo\n\nEl niño comió piñata con corazón. Código 00123.\n\n| Producto | Precio |\n|---|---|\n| Café | 12.5 |\n| Té | 8 |\n";
writeFileSync(at("texto con ñ.md"), text); have("md", at("texto con ñ.md"));
writeFileSync(at("nota.txt"), "El niño comió piñata.\r\nSegunda línea.\r\n"); have("txt", at("nota.txt"));
writeFileSync(at("tabla.csv"), "código;nombre;precio\n00123;Café;12.5\n00456;Té;8\n"); have("csv", at("tabla.csv"));
writeFileSync(at("dibujo.svg"), '<svg xmlns="http://www.w3.org/2000/svg" width="600" height="400" viewBox="0 0 120 80"><rect width="120" height="80" fill="#fff"/><rect width="120" height="20" fill="#d63a2f"/><text x="10" y="60" font-family="Arial" font-size="30">Niño</text></svg>'); have("svg", at("dibujo.svg"));
ff("-f", "lavfi", "-i", "sine=d=1", at("tono.wav")); have("wav", at("tono.wav"));
ff("-f", "lavfi", "-i", "testsrc=d=1:s=320x240:r=15", "-f", "lavfi", "-i", "sine=d=1", "-pix_fmt", "yuv420p", "-c:a", "aac", at("video.mp4")); have("mp4", at("video.mp4"));

// The app builds the remaining seeds, which already exercises the common routes.
const plan = [["md", "docx"], ["md", "html"], ["md", "epub"], ["docx", "doc"], ["docx", "odt"], ["docx", "rtf"], ["docx", "pdf"],
  ["csv", "xlsx"], ["csv", "json"], ["csv", "xml"], ["csv", "yaml"], ["xlsx", "xls"], ["xlsx", "ods"], ["pdf", "pptx"], ["pptx", "ppt"], ["pptx", "odp"],
  ...["png", "jpg", "webp", "avif", "tiff", "bmp", "gif", "ico"].map((t) => ["svg", t]),
  ...["mp3", "flac", "aac", "ogg"].map((t) => ["wav", t]), ...["mkv", "mov", "webm", "avi"].map((t) => ["mp4", t])];
const catalog = await app.invoke("get_catalog");
const office = new Set(["docx", "doc", "odt", "rtf", "pdf", "xls", "ods", "pptx", "ppt", "odp"]);
for (const [from, to] of plan) {
  if (only && office.has(to) && !only.includes(to)) continue;
  if (!seed[from]) { console.log(`seed ${to}: no ${from}`); continue; }
  const [j] = await run([{ path: seed[from], from, to }], seeds);
  if (j.state === "done") have(to, j.outputs[0]); else console.log(`SEED FAIL ${from}->${to}: ${j.errorCode} ${j.errorDetail}`);
}
execFileSync("C:/Windows/System32/tar.exe", ["-a", "-cf", at("archivo.zip"), "-C", seeds, "nota.txt", "tabla.csv"]); have("zip", at("archivo.zip"));
for (const to of ["7z", "tar", "targz"]) { const [j] = await run([{ path: seed.zip, from: "zip", to }], seeds); if (j.state === "done") have(to, j.outputs[0]); else console.log("SEED FAIL", to, j.errorDetail); }

const magic = { pdf: "25504446", docx: "504b0304", xlsx: "504b0304", pptx: "504b0304", odt: "504b0304", ods: "504b0304", odp: "504b0304", epub: "504b0304", zip: "504b0304", doc: "d0cf11e0", xls: "d0cf11e0", ppt: "d0cf11e0", rtf: "7b5c7274", png: "89504e47", jpg: "ffd8ff", webp: "52494646", gif: "47494638", bmp: "424d", ico: "00000100", "7z": "377abcaf", targz: "1f8b", ogg: "4f676753", flac: "664c6143", mkv: "1a45dfa3", webm: "1a45dfa3", avi: "52494646", wav: "52494646" };
const spanish = new Set(["txt", "md", "html", "csv", "json", "xml", "yaml"]);
const before = Object.fromEntries(Object.entries(seed).map(([k, p]) => [k, readFileSync(p)]));
const routes = catalog.routes.filter((r) => !only || only.includes(r.from));
const missing = [...new Set(routes.filter((r) => !seed[r.from]).map((r) => r.from))];
const files = routes.filter((r) => seed[r.from]).map((r) => ({ path: seed[r.from], from: r.from, to: r.to }));
const out = join(dir, only ? `out-${only.join("-")}` : "out");
mkdirSync(out, { recursive: true });
const t = Date.now();
const jobs = await run(files, out);
const bad = [];
for (const j of jobs) {
  const fail = (why) => bad.push(`${j.from}->${j.to}: ${why}`);
  if (j.state !== "done") { fail(`${j.errorCode} ${j.errorDetail}`); continue; }
  if (!j.outputs.length) { fail("no outputs"); continue; }
  for (const o of j.outputs) {
    if (!existsSync(o)) { fail(`missing ${o}`); continue; }
    if (statSync(o).isDirectory()) { if (!readdirSync(o).length) fail("empty folder"); continue; }
    const data = readFileSync(o);
    if (!data.length) fail("empty file");
    if (magic[j.to] && !data.subarray(0, 4).toString("hex").startsWith(magic[j.to])) fail(`wrong signature ${data.subarray(0, 4).toString("hex")}`);
    if (spanish.has(j.to) && ["pdf", "docx", "md", "csv", "xlsx", "doc", "odt", "rtf", "epub", "xls", "ods"].includes(j.from)) {
      const s = data.toString("utf8").normalize("NFC");
      if (!/é|ñ|&#233;|&eacute;/.test(s)) fail(`accents lost: ${JSON.stringify(s.slice(0, 80))}`);
    }
  }
}
for (const [k, p] of Object.entries(seed)) if (!readFileSync(p).equals(before[k])) bad.push(`original changed: ${p}`);
const left = readdirSync(out).filter((n) => n.startsWith(".byfiles"));
if (left.length) bad.push(`staging left behind: ${left}`);
console.log(`${jobs.length} routes in ${((Date.now() - t) / 1000).toFixed(1)}s, ${bad.length} problems; no sample for: ${missing.join(", ") || "none"}`);
console.log(bad.join("\n"));
if (app.log.length) console.log("window errors:", app.log);
app.close();
