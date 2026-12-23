// Minimal client for the real window. Start the app with:
//   WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333
import { writeFileSync } from "node:fs";

export async function connect(port = 9333) {
  let page;
  for (let i = 0; i < 60 && !page; i++) {
    page = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json())
      .then((l) => l.find((t) => t.type === "page"), () => undefined);
    if (!page) await new Promise((r) => setTimeout(r, 250));
  }
  if (!page) throw new Error("the app window did not answer");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = bad; });
  const waiting = new Map();
  const log = [];
  let next = 1;
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); }
    else if (m.method === "Runtime.exceptionThrown") log.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    else if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") log.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
    else if (m.method === "Log.entryAdded" && m.params.entry.level === "error") log.push(m.params.entry.text);
  };
  const send = (method, params = {}) => new Promise((ok) => { const id = next++; waiting.set(id, ok); ws.send(JSON.stringify({ id, method, params })); });
  await send("Runtime.enable"); await send("Log.enable"); await send("Page.enable");
  const evaluate = async (expression) => {
    const { result } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? JSON.stringify(result.exceptionDetails.exception?.value));
    return result.result.value;
  };
  return {
    log, send, evaluate,
    invoke: (cmd, args = {}) => evaluate(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(cmd)}, ${JSON.stringify(args)})`),
    shot: async (file) => writeFileSync(file, Buffer.from((await send("Page.captureScreenshot", { format: "png" })).result.data, "base64")),
    close: () => ws.close(),
  };
}
