// The command line program. node tests/e2e/cli.mjs <byfiles-cli.exe> <empty work dir>
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const exe = resolve(process.argv[2]);
const dir = mkdtempSync(join(resolve(process.argv[3]), "cli-"));
const run = (args, env = {}) => { const r = spawnSync(exe, args, { cwd: dir, encoding: "utf8", env: { ...process.env, ...env } }); return { ...r, files: r.stdout.trim().split(/\r?\n/).filter(Boolean) }; };
const check = (name, f) => { try { f(); console.log("ok   ", name); } catch (e) { process.exitCode = 1; console.log("FAIL ", name, "-", e.message.split("\n").slice(0, 6).join(" ")); } };

writeFileSync(join(dir, "año.md"), "# Título\n\nHola corazón.\n");
check("doctor", () => { const r = run(["doctor"]); assert.equal(r.status, 0); assert.match(r.stdout, /ByFiles\s+ok/); assert.match(r.stdout, /FFmpeg\s+ok/); });
check("formats", () => { assert.match(run(["formats", "pdf"]).stdout, /pdf\s+-> .*docx/); assert.equal(run(["formats", "nope"]).status, 1); });
check("convert next to the original", () => { const r = run(["convert", "año.md", "--to", "pdf"]); assert.equal(r.status, 0, r.stderr); assert.ok(existsSync(join(dir, "año.pdf"))); });
check("never overwrites", () => { const r = run(["convert", "año.md", "-t", "pdf"]); assert.match(r.files[0], /año \(2\)\.pdf$/); });
check("merge and read back", () => { const m = run(["merge", "año.pdf", "año (2).pdf", "-o", "out"]); assert.equal(m.status, 0, m.stderr); const t = run(["convert", m.files[0], "-t", "txt"]); assert.equal(readFileSync(t.files[0], "utf8").normalize("NFC").match(/corazón/g).length, 2); });
check("compress", () => assert.equal(run(["compress", "año.pdf", "-o", "out"]).status, 0));
check("one failure does not stop the rest", () => { const r = run(["convert", "missing.md", "año.md", "-t", "html"]); assert.equal(r.status, 1); assert.equal(r.files.length, 1); assert.match(r.stderr, /missing\.md/); });
check("wildcards", () => { const r = run(["convert", "*.md", "-t", "txt", "-o", "wild"]); assert.equal(r.status, 0, r.stderr); assert.equal(r.files.length, 1); });
writeFileSync(join(dir, "a.csv"), "Id,Nombre\n1,Ana\n2,Luis\n");
writeFileSync(join(dir, "b.csv"), "Id,Nombre\n1,Ana\n2,Luisa\n");
check("join, split and compare sheets", () => { for (const args of [["join-sheets", "a.csv", "b.csv", "--source"], ["split-sheet", "a.csv", "--column", "Nombre"], ["compare", "a.csv", "b.csv", "--key", "Id"]]) { const r = run([...args, "-o", "sheets"]); assert.equal(r.status, 0, r.stderr); assert.equal(r.files.length, args[0] === "split-sheet" ? 2 : 1); } });
check("replace and fill", () => { const d = run(["convert", "año.md", "-t", "docx"]).files[0]; const r = run(["replace", d, "-f", "corazón", "-r", "mundo", "-o", "new"]); assert.equal(r.status, 0, r.stderr); assert.match(readFileSync(run(["convert", r.files[0], "-t", "txt"]).files[0], "utf8"), /mundo/); const f = run(["fill", d, "-l", "a.csv", "--field", "corazón=Nombre", "--name", "Hola {Nombre}", "-o", "new"]); assert.equal(f.status, 0, f.stderr); assert.ok(existsSync(join(f.files[0], "Hola Ana.docx"))); });
check("wrong arguments", () => assert.equal(run(["convert", "año.md"]).status, 2));
