// Dos ventanas reales de NexoDrop en este equipo, manejadas como lo haría una
// persona. Uso: node tests/ventana.mjs [ejecutable] [carpeta de capturas]
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const exe = resolve(process.argv[2] ?? "target/debug/nexodrop.exe");
const shots = resolve(process.argv[3] ?? "shots");
const extra = process.argv.includes("--red-real") ? [] : ["--loopback"];
const root = mkdtempSync(join(tmpdir(), "nexodrop-"));
mkdirSync(shots, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(what, f, ms = 15000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try { if ((last = await f())) return last; } catch (e) { last = e; }
    await wait(60);
  }
  throw new Error(`No ha ocurrido: ${what} (${last})`);
}

class Win {
  constructor(name, port, settings) {
    this.name = name;
    this.dir = join(root, name);
    mkdirSync(this.dir);
    writeFileSync(join(this.dir, "settings.json"), JSON.stringify({ device_name: name, ...settings }));
    this.proc = spawn(exe, ["--profile", this.dir, ...extra], {
      env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
    });
    this.exited = new Promise((r) => this.proc.on("exit", (c) => { this.code = c ?? -1; r(c); }));
    this.port = port;
  }
  async open() {
    const page = await until(`${this.name} abierta`, async () =>
      (await (await fetch(`http://127.0.0.1:${this.port}/json`)).json()).find((t) => t.type === "page"));
    this.ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r, j) => { this.ws.onopen = r; this.ws.onerror = j; });
    this.pending = new Map(); this.n = 0;
    this.errors = [];
    this.ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      if (d.id) this.pending.get(d.id)?.(d);
      if (d.method === "Runtime.exceptionThrown") this.errors.push(d.params.exceptionDetails.exception?.description);
      if (d.method === "Log.entryAdded" && d.params.entry.level === "error") this.errors.push(d.params.entry.text);
    };
    await this.cdp("Runtime.enable");
    await this.cdp("Log.enable");
    await until("interfaz lista", () => this.js(`document.querySelector('#my-name').textContent`));
    return this;
  }
  cdp(method, params = {}) {
    const id = ++this.n;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((r) => this.pending.set(id, r));
  }
  async js(expression) {
    const { result } = await this.cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description);
    return result.result.value;
  }
  text(sel) { return this.js(`document.querySelector(${JSON.stringify(sel)})?.innerText ?? ''`); }
  async click(sel) {
    const at = await until(`botón ${sel}`, () => this.js(`(() => {
      const e = document.querySelector(${JSON.stringify(sel)});
      if (!e) return null;
      e.scrollIntoView({ block: 'nearest' });
      const r = e.getBoundingClientRect(), x = r.x + r.width / 2, y = r.y + r.height / 2;
      return r.width && e.contains(document.elementFromPoint(x, y)) ? { x, y } : null; })()`));
    for (const type of ["mousePressed", "mouseReleased"])
      await this.cdp("Input.dispatchMouseEvent", { type, ...at, button: "left", clickCount: 1 });
  }
  /** Los mismos eventos que Tauri envía cuando se arrastra desde el Explorador. */
  async drag(type, sel, paths) {
    await this.js(`(() => {
      const r = document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect(), d = devicePixelRatio;
      return __TAURI__.event.emitTo({ kind: 'Webview', label: 'main' }, 'tauri://drag-${type}',
        { position: { x: (r.x + r.width / 2) * d, y: (r.y + r.height / 2) * d }, paths: ${JSON.stringify(paths)} }); })()`);
  }
  async shot(file, pause = 350) {
    await wait(pause);
    const { result } = await this.cdp("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(shots, file + ".png"), Buffer.from(result.data, "base64"));
  }
  size(width, height) { return this.cdp("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }); }
}

function check(ok, what) {
  if (!ok) throw new Error(what);
  console.log("✓", what);
}

const wins = [];
let failed = false;
try {
  // En un solo equipo el primero se queda el puerto fijo y el segundo lo busca
  // allí, así que el orden importa. Entre dos PC cada uno tiene el suyo.
  wins.push(new Win("PORTÁTIL", 9321, { theme: "light", language: "es" }));
  const a = await wins[0].open();
  wins.push(new Win("SALA", 9322, { theme: "dark" }));
  const b = await wins[1].open();
  const t0 = Date.now();
  await until("se ven", async () => (await a.text(".device")).includes("SALA") && (await b.text(".device")).includes("PORTÁTIL"));
  check(true, `Se encuentran solos (${Date.now() - t0} ms tras cargar)`);
  // Uno en español y el otro sin idioma elegido: cada uno lo ve todo en el suyo.
  check((await b.text("#devices-title")) === "Nearby computers" && (await a.text("#devices-title")) === "Equipos cercanos", "Inglés por omisión; español si se elige");
  await a.shot("1-listo");

  const out = join(root, "salida");
  mkdirSync(join(out, "Fotos", "2024"), { recursive: true });
  const big = Buffer.alloc(700e6, "NexoDrop ");
  writeFileSync(join(out, "Fotos", "vídeo largo.mp4"), big);
  for (let i = 1; i < 12; i++) writeFileSync(join(out, "Fotos", "2024", `playa ${i}.jpg`), "foto" + i);
  writeFileSync(join(out, "Presupuesto.xlsx"), "nuevo");
  mkdirSync(join(b.dir, "Recibidos"), { recursive: true });
  writeFileSync(join(b.dir, "Recibidos", "Presupuesto.xlsx"), "viejo");

  const paths = [join(out, "Fotos"), join(out, "Presupuesto.xlsx")];
  await a.drag("over", ".device", paths);
  await until("tarjeta resaltada", () => a.js(`!!document.querySelector('.device.over')`));
  await a.shot("2-arrastrando");
  await a.drag("drop", ".device", paths);
  await until("solicitud", () => b.js(`document.querySelector('#ask').open`));
  const code = await b.text("#ask-code");
  await until("mismo código", async () => (await a.text("#transfers")).includes(code));
  check(/^\d{3} \d{3}$/.test(code), "La solicitud aparece con el mismo código en los dos");
  await b.shot("3-solicitud");
  check(readFileSync(join(b.dir, "Recibidos", "Presupuesto.xlsx"), "utf8") === "viejo", "Nada se escribe antes de aceptar");
  await b.click("#ask-yes");
  await a.click('[aria-label="Pausar"]');
  await until("pausa en ambos", async () => (await b.text("#transfers")).includes("Paused on the other computer"));
  check(true, "Pausar se refleja en el otro equipo");
  await a.click('[aria-label="Reanudar"]');
  await until("progreso", () => a.js(`/MB\\/s/.test(document.querySelector('#transfers').innerText)`), 6000).catch(() => {});
  await a.shot("4-enviando", 0);
  for (const w of [a, b]) await until("terminado", async () => /comprobado|verified/.test(await w.text("#transfers")), 40000);
  const got = join(b.dir, "Recibidos");
  check(readFileSync(join(got, "Fotos", "vídeo largo.mp4")).equals(big) && existsSync(join(got, "Fotos", "2024", "playa 11.jpg")), "La carpeta llega idéntica");
  check(readFileSync(join(got, "Presupuesto.xlsx"), "utf8") === "viejo" && readFileSync(join(got, "Presupuesto (2).xlsx"), "utf8") === "nuevo", "El duplicado conserva ambos");
  await b.shot("5-recibido");

  await b.drag("drop", "#drop", [join(out, "Presupuesto.xlsx")]);
  await until("solicitud inversa", () => a.js(`document.querySelector('#ask').open`));
  check(await a.js(`document.querySelector('#ask-code-box').hidden`), "Equipo ya conocido: sin código");
  await a.click("#ask-no");
  await until("rechazo", async () => (await b.text("#transfers")).includes("The other computer declined"));
  check(true, "Rechazar avisa al otro lado");
  await a.click("#open-history");
  await a.shot("6-historial");
  await a.click("#history [data-close]");
  await b.click("#open-settings");
  await b.shot("7-ajustes");
  await b.js(`(() => { const n = document.querySelector('#s-name'); n.value = 'DESPACHO'; n.dispatchEvent(new Event('change')); })()`);
  await b.click("#settings [data-close]");
  await until("nombre nuevo", async () => (await a.text("#devices")).includes("DESPACHO"));
  check(true, "Cambiar el nombre se ve en el otro equipo");

  // Todos los idiomas, en la ventana más estrecha y con transferencias a la vista.
  await a.size(380, 640);
  const codes = await a.js(`[...document.querySelectorAll('#s-language option')].map((o) => o.value)`);
  check(codes.length === 10 && codes[0] === "en", `Idiomas: ${codes.join(", ")}`);
  const choose = async (code) => {
    if (!(await a.js(`document.querySelector('#settings').open`))) await a.click("#open-settings");
    await a.js(`(() => { const s = document.querySelector('#s-language'); s.value = ${JSON.stringify(code)}; s.dispatchEvent(new Event('change')); })()`);
    await until(`ajustes en ${code}`, () => a.js(`document.documentElement.lang === ${JSON.stringify(code)} && document.querySelector('#settings').open`));
  };
  // Nada sin traducir, y nada que se salga de la ventana.
  const problems = () => a.js(`(async () => {
    await Promise.all(document.getAnimations().filter((x) => x.effect.getTiming().iterations !== Infinity).map((x) => x.finished.catch(() => {})));
    const bad = document.body.innerText.match(/\\b(st|ask|set|drop|hist|core|find|help|res|dup|theme|status|b)\\.[a-z_0-9]+|\\{\\w+\\}/g) ?? [];
    for (const e of document.querySelectorAll('header, main, main *, dialog[open], dialog[open] *')) {
      const r = e.getBoundingClientRect();
      if (r.width && (r.right > innerWidth + 1 || r.left < -1)) bad.push(e.tagName + '#' + e.id + ' ' + e.textContent.slice(0, 30));
      if (e.tagName === 'BUTTON' && e.scrollWidth > e.clientWidth + 1) bad.push('botón ' + e.textContent);
    }
    return bad; })()`);
  const titles = new Set();
  for (const code of [...codes.filter((c) => c !== "es"), "es"]) {
    await choose(code);
    const bad = await problems();
    await a.shot(`idioma-${code}-ajustes`, 250);
    await a.click("#settings [data-close]");
    bad.push(...(await problems()));
    await a.shot(`idioma-${code}`, 100);
    titles.add(await a.text("#devices-title"));
    if (bad.length) throw new Error(`${code}: ${bad.join(" | ")}`);
    if ((await a.js("document.documentElement.dir")) !== (code === "ar" ? "rtl" : "ltr")) throw new Error(`${code}: dirección`);
    if (JSON.parse(readFileSync(join(a.dir, "settings.json"), "utf8")).language !== code) throw new Error(`${code}: no se guarda`);
  }
  check(titles.size === codes.length, "Los 10 idiomas: completos, sin desbordes y guardados");
  await a.shot("8-estrecha");

  // Cerrar una mientras envía: pregunta, y al confirmar no queda nada.
  await b.drag("drop", ".device", [join(out, "Fotos")]);
  await until("solicitud", () => a.js(`document.querySelector('#ask').open`));
  await b.js(`__TAURI__.event.emit('confirm-close')`);
  await b.click("#closing-yes");
  const t1 = Date.now();
  await Promise.race([b.exited, wait(9000)]);
  check(b.code === 0, `Al cerrar termina el proceso (${Date.now() - t1} ms)`);
  await until("desaparece", async () => !(await a.text("#devices")).includes("DESPACHO"));
  check(!(await a.js(`document.querySelector('#ask').open`)), "Su tarjeta y su solicitud desaparecen");
  await a.shot("9-sin-equipos");
  await a.drag("drop", "#drop", [join(out, "Presupuesto.xlsx")]);
  await choose("en");
  check((await a.text("#drop-title")) === "Presupuesto.xlsx", "Cambiar de idioma conserva lo que estaba por enviar");
  for (const w of [a, b]) check(!w.errors.length, `${w.name}: sin errores en la interfaz ${w.errors.join("; ")}`);
  a.js(`__TAURI__.core.invoke('close_now')`).catch(() => {});
  await Promise.race([a.exited, wait(9000)]);
  check(a.code === 0, "La segunda ventana también termina");
} catch (e) {
  failed = true;
  console.error("✗", e.message);
  for (const w of wins) if (w.ws?.readyState === 1) { await w.shot("error-" + w.name).catch(() => {}); console.error(w.name, w.errors); }
} finally {
  for (const w of wins) if (w.code === undefined) w.proc.kill();
  await wait(1200);
  try { rmSync(root, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 }); } catch {}
  process.exit(failed ? 1 : 0);
}
