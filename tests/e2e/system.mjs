// Watched folders, history, profiles, settings, previews, passwords and guards. node tests/e2e/system.mjs <work dir>
import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { connect } from "./cdp.mjs";

const root = resolve(process.argv[2]);
mkdirSync(root, { recursive: true });
const dir = mkdtempSync(join(root, "sys-"));
const app = await connect();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const rejects = async (cmd, args, code) => {
  const got = await app.evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(()=>"ok",e=>e.code)`);
  assert.equal(got, code, `${cmd} ${JSON.stringify(args)}`);
};
const original = await app.invoke("settings_get");
const id = `e2e-${Date.now()}`;
try {
  const watched = join(dir, "vigilada"); mkdirSync(watched);
  writeFileSync(join(watched, "antes.csv"), "a,b\n1,2\n");
  await app.invoke("watch_save", { rule: { id, name: "Prueba", folder: watched, from: ["csv"], to: "json", options: { password: "secreta" }, outputDir: watched, enabled: true } });
  await sleep(1500);
  writeFileSync(join(watched, "ñandú.csv"), "a,b\n1,2\n");
  for (let i = 0; i < 40 && !readdirSync(watched).includes("ñandú.json"); i++) await sleep(250);
  await sleep(3000);
  assert.deepEqual(readdirSync(watched).sort(), ["antes.csv", "ñandú.csv", "ñandú.json"].sort());
  const rule = (await app.invoke("watches_list")).find((w) => w.id === id);
  assert.ok(!rule.options.password); console.log("watched folder ok");

  const history = await app.invoke("history_list", { query: "nandu", limit: 5 });
  assert.equal(history[0].name, "ñandú.csv"); assert.ok(history[0].ok); console.log("history ok");

  await app.invoke("profile_save", { profile: { id, name: "Web", to: "webp", options: { quality: 70 } } });
  assert.equal((await app.invoke("profiles_list")).find((p) => p.id === id).options.quality, 70);
  await app.invoke("settings_set", { settings: { ...original, theme: "dark", parallelJobs: 3 } });
  assert.equal((await app.invoke("settings_get")).theme, "dark"); console.log("profiles and settings ok");

  const png = join(dir, "x.png");
  const fromSeeds = join(root, "seeds", "dibujo.png");
  copyFileSync(fromSeeds, png);
  const p = await app.invoke("preview", { path: png, page: 1, width: 200, password: null });
  assert.ok(p.dataUrl.startsWith("data:image/png") && p.width > 0 && p.width <= 200); console.log("preview ok");

  writeFileSync(join(dir, "malo.exe"), "x");
  await rejects("open_path", { path: join(dir, "malo.exe") }, "unsupported");
  await rejects("open_path", { path: join(dir, "no-existe.pdf") }, "io");
  await rejects("enqueue", { files: [{ path: png, from: "png", to: "nada" }], options: {}, outputDir: null }, "unsupported");
  const found = await app.invoke("inspect_paths", { paths: [dir] });
  assert.ok(!found.some((f) => f.name.endsWith(".exe")) && found.length === 4); console.log("guards ok");
  // Whether it is on is up to the person using this computer.
  assert.equal(typeof (await app.invoke("shell_integration_get")), "boolean");
} finally {
  await app.invoke("watch_delete", { id });
  await app.invoke("profile_delete", { id });
  await app.invoke("settings_set", { settings: original });
}
console.log(app.log.length ? `window errors: ${app.log}` : "no window errors");
app.close();
