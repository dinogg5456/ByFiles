// The Download tab against the real sites. node tests/e2e/links.mjs <work dir>
// Installs yt-dlp and Deno if the app does not have them. Only free or public videos.
import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { connect } from "./cdp.mjs";

const FILM = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";
const TIKTOK = "https://www.tiktok.com/@nasa/video/7724530628019948814";
const REEL = "https://www.instagram.com/reel/CDUMkliABpa/";

const dir = mkdtempSync(join(resolve(process.argv[2]), "links-"));
const app = await connect();
const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const jobs = async (ids) => (await app.invoke("list_jobs")).filter((j) => ids.includes(j.id));
async function wait(list) {
  for (;;) {
    const mine = await jobs(list.map((j) => j.id));
    if (mine.every((j) => !["queued", "running"].includes(j.state))) return mine;
    await pause(300);
  }
}
const refused = (cmd, args) => app.evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)}).then(() => null, (e) => e.code)`);
const check = async (name, f) => { const t = Date.now(); try { await f(); console.log("ok   ", name, `${((Date.now() - t) / 1000).toFixed(1)}s`); } catch (e) { process.exitCode = 1; console.log("FAIL ", name, "-", e.message.split("\n").slice(0, 6).join(" ")); } };

await check("engine", async () => {
  if (!(await app.invoke("link_tools"))) await app.invoke("link_tools_install");
  assert.match(await app.invoke("link_tools"), /^\d{4}\.\d+/);
});
await check("other sites are refused", async () => {
  for (const url of ["https://example.com/v", "file:///C:/Windows/win.ini", "http://127.0.0.1/"]) assert.equal(await refused("look_link", { url }), "linkSite");
});
const seen = new Map();
await check("look at the three sites", async () => {
  await Promise.all([FILM, TIKTOK, REEL].map(async (url) => seen.set(url, (await app.invoke("look_link", { url })).items[0])));
  for (const item of seen.values()) assert.ok(item.title && !item.live);
});
await check("thumbnail", async () => assert.match(await app.invoke("link_thumbnail", { url: seen.get(FILM).thumbnail }), /^data:image\/(jpeg|png|webp);base64,/));
const request = (url, target, change = {}) => ({ url: seen.get(url).url, index: seen.get(url).index, title: seen.get(url).title, target, start: null, end: null, ...change });
await check("download from the three", async () => {
  const done = await wait(await app.invoke("enqueue_links", {
    outputDir: dir,
    requests: [request(FILM, { kind: "mp3", kbps: 128 }, { start: 10, end: 20 }), request(TIKTOK, { kind: "mp4", height: 1080 }), request(REEL, { kind: "mp4", height: 480 })],
  }));
  for (const job of done) {
    assert.equal(job.state, "done", `${job.errorCode} ${job.errorDetail}`);
    assert.equal(job.tool, "download");
    for (const path of job.outputs) assert.ok(path.startsWith(dir) && statSync(path).size > 50_000, path);
  }
});
await check("cancel leaves nothing", async () => {
  const before = readdirSync(dir).length;
  const [job] = await app.invoke("enqueue_links", { outputDir: dir, requests: [request(FILM, { kind: "mp4", height: null })] });
  while ((await jobs([job.id]))[0].stage !== "downloading") await pause(200);
  await pause(1500);
  await app.invoke("cancel_job", { id: job.id });
  await pause(1500);
  assert.equal((await jobs([job.id]))[0].state, "cancelled");
  assert.equal(readdirSync(dir).length, before);
});
console.log("console errors:", app.log);
app.close();
