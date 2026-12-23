// Every PDF tool, OCR, scanned PDFs and passwords. node tests/e2e/tools.mjs <work dir used by routes.mjs>
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { connect } from "./cdp.mjs";

const root = resolve(process.argv[2]);
const dir = mkdtempSync(join(root, "tools-"));
const app = await connect();
async function wait(jobs) {
  const ids = new Set(jobs.map((j) => j.id));
  for (;;) {
    const mine = (await app.invoke("list_jobs")).filter((j) => ids.has(j.id));
    if (mine.every((j) => !["queued", "running"].includes(j.state))) return mine;
    await new Promise((r) => setTimeout(r, 200));
  }
}
const convert = async (path, from, to, options = {}) => (await wait(await app.invoke("enqueue", { files: [{ path, from, to }], options, outputDir: dir })))[0];
const tool = async (inputs, tool, password = null) => (await wait([await app.invoke("enqueue_pdf_tool", { request: { inputs, tool, password }, outputDir: dir })]))[0];
const ok = (j) => { assert.equal(j.state, "done", `${j.tool ?? j.from + "->" + j.to}: ${j.errorCode} ${j.errorDetail}`); return j.outputs; };
const text = async (path, options) => readFileSync(ok(await convert(path, "pdf", "txt", options))[0], "utf8").normalize("NFC");
const pages = async (path, password = null) => (await app.invoke("preview", { path, page: 1, width: 300, password })).pages;
const check = async (name, f) => { try { await f(); console.log("ok   ", name); } catch (e) { console.log("FAIL ", name, "-", e.message.split("\n").slice(0, 6).join(" ")); } };

const md = join(dir, "libro.md");
writeFileSync(md, [1, 2, 3, 4].map((n) => `# Capítulo ${n}\n\n` + Array(45).fill(`Párrafo número ${n} con niño y corazón.`).join("\n\n")).join("\n\n"));
const pdf = ok(await convert(md, "md", "pdf"))[0];
const total = await pages(pdf);
console.log("pages:", total);

await check("merge", async () => assert.equal(await pages(ok(await tool([pdf, pdf], { kind: "merge" }))[0]), total * 2));
await check("split ranges", async () => { const o = ok(await tool([pdf], { kind: "split", ranges: ["1-2", "3"] })); assert.equal(o.length, 2); assert.equal(await pages(o[0]), 2); });
await check("split each", async () => assert.equal(ok(await tool([pdf], { kind: "split", ranges: [] })).length, total));
await check("reorder", async () => { const o = ok(await tool([pdf], { kind: "reorder", order: [total, 1] }))[0]; assert.equal(await pages(o), 2); assert.ok((await text(o)).indexOf("número 4") < (await text(o)).indexOf("número 1")); });
await check("rotate", async () => { const o = ok(await tool([pdf], { kind: "rotate", degrees: 90, pages: "1" }))[0]; const p = await app.invoke("preview", { path: o, page: 1, width: 300, password: null }); assert.ok(p.width > p.height); });
await check("watermark", async () => assert.ok((await text(ok(await tool([pdf], { kind: "watermark", text: "BORRADOR AÑO", opacity: 0.3, position: "diagonal" }))[0])).includes("BORRADOR AÑO")));
await check("number", async () => assert.ok((await text(ok(await tool([pdf], { kind: "number", start: 1, format: "Página {n} de {total}" }))[0])).includes(`Página 2 de ${total}`)));
let locked;
await check("protect", async () => { locked = ok(await tool([pdf], { kind: "protect", password: "clave ñ1" }))[0]; assert.equal((await convert(locked, "pdf", "txt")).errorCode, "password"); assert.ok((await text(locked, { password: "clave ñ1" })).includes("corazón")); });
await check("protected to Word needs and accepts password", async () => { assert.equal((await convert(locked, "pdf", "docx")).errorCode, "password"); ok(await convert(locked, "pdf", "docx", { password: "clave ñ1" })); });
await check("unlock wrong password", async () => assert.equal((await tool([locked], { kind: "unlock", password: "otra" })).errorCode, "password"));
await check("unlock", async () => assert.equal(await pages(ok(await tool([locked], { kind: "unlock", password: "clave ñ1" }))[0]), total));

// A scan: the page as a picture with no text layer.
const picture = ok(await convert(pdf, "pdf", "png", { pages: "1", dpi: 200 }))[0];
const scan = ok(await convert(picture, "png", "pdf"))[0];
await check("extract images", async () => assert.ok(ok(await tool([scan], { kind: "extractImages" })).length >= 1));
await check("compress", async () => { const o = ok(await tool([scan], { kind: "compress", quality: 40 }))[0]; console.log(`       ${statSync(scan).size} -> ${statSync(o).size} bytes`); assert.ok(statSync(o).size <= statSync(scan).size); });
await check("ocr layer", async () => assert.match(await text(ok(await tool([scan], { kind: "ocr", language: null }))[0], { ocr: "never" }), /Párrafo número 1/));
await check("scan to Word is editable", async () => { const d = ok(await convert(scan, "pdf", "docx"))[0]; assert.match(readFileSync(ok(await convert(d, "docx", "txt"))[0], "utf8"), /Párrafo número 1/); });
await check("blank picture says noText", async () => { const svg = join(dir, "b.svg"); writeFileSync(svg, '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200"><rect width="300" height="200" fill="#fff"/></svg>'); const p = ok(await convert(svg, "svg", "png"))[0]; assert.equal((await convert(p, "png", "txt")).errorCode, "noText"); });

// Version 0.2: pictures to PDF, signature, redaction, crop, properties, one password per merged file.
const preview = (path, page = 1) => app.invoke("preview", { path, page, width: 600, password: null });
// Average colour (0-255) of a zone of a rendered page, in fractions; the window decodes the picture.
const shade = async (path, page, x, y, w, h) => { const p = await preview(path, page); return app.evaluate(`(async () => { const i = new Image(); i.src = ${JSON.stringify(p.dataUrl)}; await i.decode(); const c = document.createElement("canvas"); c.width = i.width; c.height = i.height; const g = c.getContext("2d"); g.drawImage(i, 0, 0); const d = g.getImageData(${x} * i.width, ${y} * i.height, Math.max(1, ${w} * i.width), Math.max(1, ${h} * i.height)).data; let t = 0; for (let n = 0; n < d.length; n += 4) t += (d[n] + d[n + 1] + d[n + 2]) / 3; return t / (d.length / 4); })()`); };
await check("pictures to PDF", async () => { for (const pageSize of ["fit", "a4", "letter"]) assert.equal(await pages(ok(await tool([picture, picture, picture], { kind: "fromImages", pageSize, margin: 10 }))[0]), 3); });
const rotated = ok(await tool([pdf], { kind: "rotate", degrees: 90, pages: "1" }))[0];
const area = { page: 1, x: 0.7, y: 0.85, width: 0.2, height: 0.1 };
const black = await app.evaluate('(() => { const c = document.createElement("canvas"); c.width = 200; c.height = 100; c.getContext("2d").fillRect(0, 0, 200, 100); return c.toDataURL("image/png"); })()');
for (const [name, source] of [["", pdf], [" on a rotated page", rotated]]) {
  await check("sign lands where it was placed" + name, async () => { const o = ok(await tool([source], { kind: "sign", image: black, areas: [area] }))[0]; assert.ok(await shade(o, 1, 0.77, 0.88, 0.06, 0.04) < 40); assert.ok((await text(o)).includes("Párrafo número 1")); });
  await check("redact removes the text" + name, async () => { const o = ok(await tool([source], { kind: "redact", areas: [{ page: 1, x: 0, y: 0, width: 1, height: 1 }] }))[0]; assert.ok(await shade(o, 1, 0.1, 0.1, 0.8, 0.8) < 10); const left = await text(o, { ocr: "never" }); assert.ok(!left.includes("Capítulo 1")); assert.ok(left.includes("Capítulo 4")); assert.ok(!readFileSync(o).includes("Capítulo 1")); });
  await check("crop" + name, async () => { const before = await preview(source); const after = await preview(ok(await tool([source], { kind: "crop", left: 0.25, top: 0, right: 0.25, bottom: 0, pages: null }))[0]); assert.ok(Math.abs((after.width / after.height) / (before.width / before.height) - 0.5) < 0.02); });
}
await check("properties", async () => {
  const o = ok(await tool([pdf], { kind: "metadata", title: "Año nuevo", author: "Íñigo", subject: null, keywords: "uno, dos", clear: false }))[0];
  const info = await app.invoke("pdf_info", { path: o, password: null }); assert.deepEqual([info.title, info.author, info.keywords, info.pages], ["Año nuevo", "Íñigo", "uno, dos", total]);
  const clean = await app.invoke("pdf_info", { path: ok(await tool([o], { kind: "metadata", title: null, author: null, subject: null, keywords: null, clear: true }))[0], password: null }); assert.ok(!clean.title && !clean.author && !clean.keywords);
});
await check("merge with two different passwords", async () => {
  const other = ok(await tool([pdf], { kind: "protect", password: "otra" }))[0];
  const merge = async (passwords) => (await wait([await app.invoke("enqueue_pdf_tool", { request: { inputs: [locked, pdf, other], tool: { kind: "merge" }, password: null, passwords }, outputDir: dir })]))[0];
  assert.equal((await merge(["clave ñ1", null, "mala"])).errorCode, "password"); ok(await merge(["clave ñ1", null, "otra"]));
});
await check("diagnostics carry no file names", async () => { const d = await app.invoke("diagnostics"); assert.match(d, /ByFiles 0\.\d+/); assert.match(d, /convert|merge/); assert.ok(!/libro|tools-|Users/i.test(d)); });
console.log(app.log.length ? `window errors: ${app.log}` : "no window errors");
app.close();
