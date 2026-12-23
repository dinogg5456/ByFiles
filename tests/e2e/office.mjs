// The Word and Excel tools in the real app. node tests/e2e/office.mjs <empty work dir>
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { connect } from "./cdp.mjs";

const root = resolve(process.argv[2]);
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, "office-"));
const app = await connect();
const wait = async ({ id }) => {
  for (;;) {
    const job = (await app.invoke("list_jobs")).find((j) => j.id === id);
    if (!["queued", "running"].includes(job.state)) return job;
    await new Promise((r) => setTimeout(r, 150));
  }
};
const ok = (j) => { assert.equal(j.state, "done", `${j.tool ?? j.from + "->" + j.to}: ${j.errorCode} ${j.errorDetail}`); return j.outputs; };
const convert = async (path, from, to) => ok(await wait((await app.invoke("enqueue", { files: [{ path, from, to }], options: {}, outputDir: dir }))[0]))[0];
const tool = async (inputs, tool, outputDir = dir) => wait(await app.invoke("enqueue_office_tool", { request: { inputs, tool }, outputDir }));
const put = (name, text) => { const p = join(dir, name); writeFileSync(p, text); return p; };
const read = async (path, from, to = "txt") => readFileSync(await convert(path, from, to), "utf8").normalize("NFC");
const info = (path) => app.invoke("sheet_info", { path });
const check = async (name, f) => { try { await f(); console.log("ok   ", name); } catch (e) { process.exitCode = 1; console.log("FAIL ", name, "-", String(e.message ?? e).split("\n").slice(0, 8).join(" ")); } };

const enero = await convert(put("enero.csv", "Código,Cliente,Total\n001,Ana Niño,10.5\n002,Luis,20\n003,Eva,30\n"), "csv", "xlsx");
const febrero = await convert(put("febrero.csv", "Cliente,código,Total,Ciudad\nAna Niño,001,10.5,Cali\nLuis,002,25,Bogotá\nSara,004,40,Cali\n"), "csv", "xlsx");

await check("join in one table", async () => {
  const [sheet] = await info(ok(await tool([enero, febrero], { kind: "mergeSheets", mode: "stack", sourceColumn: true }))[0]);
  assert.equal(sheet.rows, 6); assert.equal(sheet.columns.length, 5); assert.ok(sheet.sample[0].includes("001"), JSON.stringify(sheet.sample[0]));
});
await check("join in tabs", async () => assert.deepEqual((await info(ok(await tool([enero, febrero], { kind: "mergeSheets", mode: "tabs", sourceColumn: false }))[0])).map((s) => s.name), ["enero", "febrero"]));
await check("split by column", async () => { const o = ok(await tool([febrero], { kind: "splitSheet", split: { by: "column", column: "Ciudad", sheet: null } })); assert.equal(o.length, 2); assert.equal((await info(o.find((p) => p.includes("Cali"))))[0].rows, 2); });
await check("split by rows", async () => assert.equal(ok(await tool([enero], { kind: "splitSheet", split: { by: "rows", count: 2, sheet: null } })).length, 2));
await check("unknown column says so", async () => assert.equal((await tool([enero], { kind: "splitSheet", split: { by: "column", column: "Nada", sheet: null } })).errorCode, "invalidOption"));
await check("compare with a key", async () => {
  const options = { key: "Código", ignoreCase: false, ignoreSpaces: true };
  const r = await app.invoke("compare_sheets", { before: enero, after: febrero, options });
  assert.deepEqual([r.addedRows, r.removedRows, r.changedCells], [1, 1, 1], JSON.stringify(r));
  const change = r.changes.find((c) => c.kind === "changed"); assert.deepEqual([change.column, change.before, change.after], ["Total", "20", "25"]);
  ok(await tool([enero, febrero], { kind: "compareSheets", options }));
});

const template = await convert(put("Contrato.md", "# Contrato\n\nEntre la empresa y **Juan Pérez**, con saldo de {{Total}} pesos.\n\nFirma: Juan Pérez\n"), "md", "docx");
await check("find and replace keeps the original", async () => {
  const rules = [{ find: "juan pérez", replace: "María <&> Gómez", matchCase: false, wholeWord: true }];
  assert.equal((await app.invoke("count_matches", { path: template, rules })).count, 2);
  const text = await read(ok(await tool([template], { kind: "replaceText", rules }))[0], "docx");
  assert.equal(text.split("María <&> Gómez").length, 3, text); assert.ok((await read(template, "docx")).includes("Juan Pérez"));
  assert.equal((await tool([template], { kind: "replaceText", rules: [{ find: "zzz", replace: "", matchCase: false, wholeWord: false }] })).errorCode, "invalidOption");
});
const fill = (output, namePattern) => ({ kind: "fillTemplate", list: enero, sheet: null, fields: [{ find: "Juan Pérez", column: "Cliente" }, { find: "{{Total}}", column: "Total" }], namePattern, output, style: { date: "dmy", decimalComma: true } });
await check("a Word file per row", async () => {
  assert.ok((await app.invoke("template_text", { path: template })).some((p) => p.includes("Juan Pérez")));
  const [folder] = ok(await tool([template], fill("docx", "Contrato {Cliente}")));
  assert.deepEqual(readdirSync(folder).sort(), ["Contrato Ana Niño.docx", "Contrato Eva.docx", "Contrato Luis.docx"]);
  const text = await read(join(folder, "Contrato Ana Niño.docx"), "docx"); assert.equal(text.split("Ana Niño").length, 3, text); assert.match(text, /10,5 pesos/);
});
await check("a PDF per row", async () => { const [folder] = ok(await tool([template], fill("pdf", ""))); assert.equal(readdirSync(folder).length, 3); assert.match(await read(join(folder, readdirSync(folder)[0]), "pdf"), /Ana Niño/); });

// The same design with more lines: the total moves down.
const invoice = (n, date, client, lines) => `<html><body><h1>Energía del Valle S.A.S.</h1><p>Factura N.º ${n}</p><p>Fecha: ${date}</p><p>Cliente: ${client}</p>${lines.map((v, i) => `<p>Consumo ${i + 1}: ${v},00</p>`).join("")}<p>Subtotal: ${lines.reduce((a, b) => a + b)},00</p><p>Total: ${lines.reduce((a, b) => a + b) + 19},00</p></body></html>`;
const one = await convert(put("f1.html", invoice("A-101", "12/03/2026", "Ana Niño", [100, 200])), "html", "pdf");
const two = await convert(put("f2.html", invoice("A-102", "25/04/2026", "Distribuciones Hermanos Quintero", [10, 20, 30, 40, 50])), "html", "pdf");
const word = await convert(two, "pdf", "docx");
let fields;
await check("learn from one invoice", async () => {
  // Finds the values by asking for thin bands of the page, as a person would by looking.
  const find = async (start) => {
    for (let y = 0.03; y < 0.9; y += 0.004) {
      const r = await app.invoke("learn_field", { path: one, area: { page: 1, x: 0.02, y, width: 0.96, height: 0.02 }, password: null });
      if (r.text.trim().startsWith(start)) return y;
    }
    throw new Error(`not on the page: ${start}`);
  };
  fields = [];
  for (const [label, expected, kind] of [["Fecha", "12/03/2026", "date"], ["Total", "319,00", "number"]]) {
    const y = await find(label);
    // From the right edge towards the left until the whole value and not the label is inside.
    let best;
    for (let x = 0.4; x > 0.02 && !best; x -= 0.005) {
      const area = { page: 1, x, y, width: 0.97 - x, height: 0.02 };
      const r = await app.invoke("learn_field", { path: one, area, password: null });
      if (r.text.trim() === expected) best = { r, area };
    }
    assert.ok(best, `could not mark ${expected}`); assert.equal(best.r.kind, kind); assert.ok(best.r.anchor, "no label");
    fields.push({ name: best.r.name ?? label, kind, area: best.area, anchor: best.r.anchor });
  }
  assert.match(fields[1].name, /^total/i);
});
const values = async (path) => (await app.invoke("extract_fields", { path, fields, password: null })).map((v) => [v.value, v.certainty]);
await check("read another invoice with more lines", async () => assert.deepEqual(await values(two), [["2026-04-25", "sure"], ["169", "sure"]]));
await check("read it from a Word file", async () => { const v = await values(word); for (const [i, expected] of ["2026-04-25", "169"].entries()) assert.ok(v[i][0] === expected || v[i][1] !== "sure", JSON.stringify(v)); });
await check("save what was read", async () => {
  const [path] = await app.invoke("save_table", { name: "Facturas", columns: fields.map(({ name, kind }) => ({ name, kind })), rows: [["2026-04-25", "169"], ["", ""]], outputDir: dir });
  assert.deepEqual((await info(path))[0].columns, fields.map((f) => f.name));
});
await check("templates are remembered", async () => {
  const id = `e2e-${Date.now()}`;
  await app.invoke("extract_template_save", { template: { id, name: "Prueba", fields } });
  // Positions are stored with less precision than JavaScript uses.
  const saved = (await app.invoke("extract_templates_list")).find((t) => t.id === id);
  assert.deepEqual(saved.fields.map((f) => f.name), fields.map((f) => f.name)); assert.ok(Math.abs(saved.fields[0].area.x - fields[0].area.x) < 1e-5);
  await app.invoke("extract_template_delete", { id }); assert.ok(!(await app.invoke("extract_templates_list")).some((t) => t.id === id));
});
await check("facts for a name", async () => {
  for (const path of [two, word]) { const f = await app.invoke("name_facts", { path, password: null }); assert.deepEqual([f.date, f.kind, f.number], ["2026-04-25", "invoice", "A-102"], JSON.stringify(f)); assert.match(f.issuer ?? "", /Energía del Valle/); assert.equal(Number(f.total), 169); }
});
await check("rename and undo", async () => {
  const [done] = await app.invoke("rename_files", { items: [{ path: two, name: "2026-04-25 Factura: Energía" }] });
  assert.equal(basename(done.to), "2026-04-25 Factura_ Energía.pdf"); assert.ok(!existsSync(two));
  const [back] = await app.invoke("rename_files", { items: [{ path: done.to, name: "f2" }] }); assert.equal(back.to, two);
});
await check("nothing left behind", async () => assert.deepEqual(readdirSync(dir).filter((n) => n.startsWith(".")), []));
console.log(app.log.length ? `window errors: ${app.log}` : "no window errors");
app.close();
