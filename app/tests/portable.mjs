// Descomprime la versión portable en una carpeta nueva, la abre (sin tocar la
// red) y comprueba que los datos quedan a su lado y que se cierra del todo.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const zip = join("entrega", `NexoDrop_${JSON.parse(readFileSync("tauri.conf.json", "utf8")).version}_portable.zip`);
const root = mkdtempSync(join(tmpdir(), "nexodrop portátil "));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let ok = true;
const check = (c, what) => { console.log(c ? "✓" : "✗", what); ok &&= !!c; };
execFileSync("C:/Windows/System32/tar.exe", ["-xf", zip, "-C", root]);
const home = join(root, "NexoDrop");
console.log(readdirSync(home).join(", "));
const app = spawn(join(home, "NexoDrop.exe"), ["--loopback"], {
  env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9331" },
});
const exited = new Promise((r) => app.on("exit", (c) => r(c)));
try {
  let page;
  for (let i = 0; i < 100 && !page; i++) {
    await wait(100);
    page = await fetch("http://127.0.0.1:9331/json").then((r) => r.json()).then((l) => l.find((t) => t.type === "page")).catch(() => null);
  }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const cdp = (method, params) => new Promise((r) => {
    const id = ++n;
    ws.addEventListener("message", (m) => { const d = JSON.parse(m.data); if (d.id === id) r(d.result); });
    ws.send(JSON.stringify({ id, method, params }));
  });
  const js = async (expression) => (await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result.value;
  await wait(800);
  check((await js("document.title")) === "NexoDrop", "Se abre como NexoDrop");
  check(await js("document.querySelector('.me img').naturalWidth > 0"), "Muestra el logo");
  await js(`(() => { const t = document.querySelector('#s-theme'); t.value = 'light'; t.dispatchEvent(new Event('change')); })()`);
  await wait(600);
  writeFileSync("shots/portable.png", Buffer.from((await cdp("Page.captureScreenshot", { format: "png" })).data, "base64"));
  const data = join(home, "Datos", readdirSync(join(home, "Datos"))[0]);
  check(existsSync(join(data, "identity.crt")) && readFileSync(join(data, "settings.json"), "utf8").includes('"light"'), "Los datos se guardan junto al programa");
  void js("__TAURI__.core.invoke('close_now')");
  check((await Promise.race([exited, wait(9000)])) === 0, "Se cierra del todo");
} catch (e) {
  check(false, e.message);
} finally {
  if (app.exitCode === null) app.kill();
  await wait(1200);
  try { rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 }); } catch {}
  process.exit(ok ? 0 : 1);
}
