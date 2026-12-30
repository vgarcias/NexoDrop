// Capturas para la ficha de Microsoft Store: 1920×1080, en inglés y español,
// con nombres inventados. Uso: node store/capturas.mjs (tras compilar). Quedan
// en shots/store/.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const exe = resolve("target/release/nexodrop.exe");
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, f, ms = 20000) {
  for (const end = Date.now() + ms; Date.now() < end; await wait(80)) {
    const v = await f().catch(() => null);
    if (v) return v;
  }
  throw new Error(`No ha ocurrido: ${what}`);
}

async function open(root, name, user, port, settings) {
  const dir = join(root, name);
  mkdirSync(dir);
  writeFileSync(join(dir, "settings.json"), JSON.stringify({ device_name: name, download_dir: join(dir, "NexoDrop"), ...settings }));
  const proc = spawn(exe, ["--profile", dir, "--loopback"], {
    env: { ...process.env, USERNAME: user, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
  });
  const exited = new Promise((r) => proc.on("exit", r));
  const page = await until(`${name} abierta`, async () =>
    (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page"));
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  const pending = new Map();
  let n = 0;
  ws.onmessage = (m) => { const d = JSON.parse(m.data); pending.get(d.id)?.(d.result); };
  const cdp = (method, params = {}) => new Promise((r) => { pending.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); });
  const js = async (expression) => (await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true })).result.value;
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1280, height: 720, deviceScaleFactor: 1.5, mobile: false });
  return {
    js,
    click: (sel) => js(`document.querySelector(${JSON.stringify(sel)}).click()`),
    async shot(file) {
      await wait(500);
      writeFileSync(file, Buffer.from((await cdp("Page.captureScreenshot", { format: "png" })).data, "base64"));
    },
    async close() {
      void js("__TAURI__.core.invoke('close_now')");
      await Promise.race([exited, wait(9000)]);
      if (proc.exitCode === null) proc.kill();
    },
  };
}

const texts = {
  en: { me: "Laptop", other: "Living room", users: ["Alex", "Sam"], folder: "Holiday photos", file: "Budget.xlsx" },
  es: { me: "Portátil", other: "Sala", users: ["Álex", "Sara"], folder: "Fotos del viaje", file: "Presupuesto.xlsx" },
};
for (const [language, t] of Object.entries(texts)) {
  const root = mkdtempSync(join(tmpdir(), "nexodrop-"));
  const out = resolve("shots/store", language);
  mkdirSync(out, { recursive: true });
  const wins = [];
  try {
    const a = await open(root, t.me, t.users[0], 9341, { theme: "light", language });
    wins.push(a);
    const b = await open(root, t.other, t.users[1], 9342, { theme: "dark", language });
    wins.push(b);
    await until("se ven", async () => (await a.js("!!document.querySelector('.device')")) && (await b.js("!!document.querySelector('.device')")));
    await a.shot(join(out, "1.png"));
    const src = join(root, "salida");
    mkdirSync(join(src, t.folder), { recursive: true });
    writeFileSync(join(src, t.folder, "video.mp4"), Buffer.alloc(300e6, "NexoDrop "));
    for (let i = 1; i < 24; i++) writeFileSync(join(src, t.folder, `${i}.jpg`), "foto" + i);
    writeFileSync(join(src, t.file), "x");
    const paths = JSON.stringify([join(src, t.folder), join(src, t.file)]);
    await a.js(`(() => { const r = document.querySelector('.device').getBoundingClientRect(), d = devicePixelRatio;
      return __TAURI__.event.emitTo({ kind: 'Webview', label: 'main' }, 'tauri://drag-drop',
        { position: { x: (r.x + r.width / 2) * d, y: (r.y + r.height / 2) * d }, paths: ${paths} }); })()`);
    await until("solicitud", () => b.js("document.querySelector('#ask').open"));
    await b.shot(join(out, "2.png"));
    await b.click("#ask-yes");
    await until("terminado", () => a.js("/comprobado|verified/.test(document.querySelector('#transfers').innerText)"), 40000);
    await a.shot(join(out, "3.png"));
    await b.click("#open-settings");
    // La ruta real lleva el usuario de Windows de quien hace las capturas.
    await b.js(`document.querySelector('#s-dir').value = ${JSON.stringify(`C:\\Users\\${t.users[1]}\\Downloads\\NexoDrop`)}`);
    await b.shot(join(out, "4.png"));
    console.log(`✓ ${language}: ${out}`);
  } finally {
    await Promise.all(wins.map((w) => w.close()));
    await wait(1200);
    rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 });
  }
}
