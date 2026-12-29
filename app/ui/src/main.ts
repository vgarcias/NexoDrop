import {
  invoke, listen, onDrag,
  type Duplicates, type HistoryEntry, type Init, type NodeEvent, type Peer, type Settings, type Transfer,
} from "./api.js";
import { baseName, bytes, when, withMore } from "./format.js";
import { t, useLanguage } from "./i18n.js";
import { $, all, el, forgetEnded, icon, render, titleOf } from "./transfers.js";

const HELP_AFTER = 10_000;

let settings: Settings;
let peers: Peer[] = [];
let selected: string | null = null;
let staged: string[] = [];
let sharing = false;
let network = true;
let helpTimer = 0;
let toastTimer = 0;

function toast(text: unknown): void {
  const box = $("#toast");
  box.textContent = String(text);
  box.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (box.hidden = true), 6000);
}

const run = (p: Promise<unknown>) => void p.catch(toast);

// ---------- Equipos ----------

function renderPeers(): void {
  if (!peers.some((p) => p.id === selected)) selected = null;
  const box = $("#devices");
  if (!peers.length) {
    const empty = el("div", "empty");
    if (sharing && network) empty.append(el("span", "seek"));
    empty.append(
      el("p", "", t(!sharing ? "find.off" : !network ? "find.offline" : "find.searching")),
    );
    box.replaceChildren(empty);
  } else {
    box.replaceChildren(
      ...peers.map((p) => {
        const b = el("button", "device");
        b.dataset.peer = p.id;
        b.setAttribute("aria-pressed", String(p.id === selected));
        const text = el("span");
        text.append(el("b", "", p.name), el("small", "", [p.user, t("available")].filter(Boolean).join(" · ")));
        b.append(icon("pc"), text, icon("ok", "icon mark"));
        b.onclick = () => {
          if (staged.length) return send(p.id, staged);
          selected = selected === p.id ? null : p.id;
          renderPeers();
        };
        return b;
      }),
    );
  }
  clearTimeout(helpTimer);
  if (peers.length || !sharing) $("#help").hidden = true;
  else helpTimer = window.setTimeout(() => ($("#help").hidden = false), HELP_AFTER);
  renderDrop();
}

const target = (): Peer | undefined => peers.find((p) => p.id === selected) ?? (peers.length === 1 ? peers[0] : undefined);

function renderDrop(): void {
  const to = target();
  $("#drop").classList.toggle("staged", staged.length > 0);
  $("#unstage").hidden = !staged.length;
  if (staged.length) {
    $("#drop-title").textContent = withMore(baseName(staged[0]), staged.length - 1);
    $("#drop-hint").textContent = t(peers.length ? "drop.choose" : "drop.later");
  } else {
    $("#drop-title").textContent = t("drop.title");
    $("#drop-hint").textContent = to ? t("drop.to", { name: to.name }) : peers.length ? t("drop.pick") : "";
  }
}

function send(peer: string, paths: string[]): void {
  staged = [];
  renderPeers();
  run(invoke("send_files", { peer, paths }));
}

/** Con un destino claro se envía ya; si no, espera a que se elija equipo. */
function offer(paths: string[], over?: string): void {
  if (!paths.length) return;
  const to = over ?? target()?.id;
  if (to) return send(to, paths);
  staged = paths;
  renderDrop();
}

// ---------- Arrastrar y soltar ----------

function dropTarget(x: number, y: number): HTMLElement | null {
  const at = document.elementFromPoint(x / devicePixelRatio, y / devicePixelRatio);
  return at?.closest<HTMLElement>(".device") ?? null;
}

function highlight(card: HTMLElement | null, zone: boolean): void {
  document.querySelectorAll(".device.over").forEach((d) => d !== card && d.classList.remove("over"));
  card?.classList.add("over");
  $("#drop").classList.toggle("over", zone && !card);
}

void onDrag((e) => {
  if (document.querySelector("dialog[open]") || e.type === "leave") return highlight(null, false);
  const card = dropTarget(e.position.x, e.position.y);
  if (e.type !== "drop") return highlight(card, true);
  highlight(null, false);
  offer(e.paths ?? [], card?.dataset.peer);
});

// ---------- Solicitudes ----------

let asking: string | null = null;

function nextRequest(): void {
  const dialog = $<HTMLDialogElement>("#ask");
  const waiting = [...all.values()].filter((r) => !r.sending && r.state === "asking");
  const r = waiting.find((x) => x.id === asking) ?? waiting[0];
  if (!r) {
    asking = null;
    if (dialog.open) dialog.close();
    return;
  }
  const fresh = asking !== r.id;
  asking = r.id;
  $("#ask-title").textContent = t("ask.title", { name: r.peer_name, n: r.items_total });
  $("#ask-who").textContent = [r.peer_user, t(r.known ? "ask.known" : "ask.first")].filter(Boolean).join(" · ");
  $("#ask-items").replaceChildren(...r.items.map((i) => el("li", "", i)));
  if (r.items_total > r.items.length) $("#ask-items").append(el("li", "", t("more.list", { n: r.items_total - r.items.length })));
  $("#ask-total").textContent = [t("files", { n: r.files_total }), bytes(r.bytes_total), t("ask.saved", { folder: baseName(r.folder) })].join(" · ");
  $("#ask-code-box").hidden = r.known;
  $("#ask-code").textContent = r.code;
  $("#ask-dup").hidden = !r.conflicts;
  $("#ask-dup-text").textContent = t("ask.dup", { n: r.conflicts });
  if (fresh) $<HTMLInputElement>('input[name="dup"][value="rename"]').checked = true;
  if (!dialog.open) {
    document.querySelectorAll<HTMLDialogElement>("dialog.panel[open]").forEach((d) => d.close());
    dialog.showModal();
    // Que un Intro pulsado por casualidad no acepte nada.
    $("#ask-no").focus();
  }
}

function decide(accept: boolean): void {
  const r = asking && all.get(asking);
  if (!r) return;
  const chosen = $<HTMLInputElement>('input[name="dup"]:checked').value as Duplicates;
  run(invoke("decide", { id: r.id, accept, policy: r.conflicts ? chosen : null }));
}

function onTransfer(t: Transfer): void {
  render(t);
  if (!t.sending) nextRequest();
  const closing = $<HTMLDialogElement>("#closing");
  if (closing.open && !busy()) closing.close();
  document.title = t.state === "transferring" ? `${titleOf(t)} — NexoDrop` : "NexoDrop";
}

const busy = () => [...all.values()].some((t) => !["completed", "rejected", "cancelled", "failed"].includes(t.state));

// ---------- Estado y firewall ----------

function renderStatus(): void {
  $<HTMLInputElement>("#sharing").checked = sharing;
  $("#status-text").textContent = t(!sharing ? "status.hidden" : network ? "status.visible" : "status.offline");
  renderPeers();
}

async function checkFirewall(): Promise<void> {
  const s = sharing ? await invoke<{ blocked: boolean; public: boolean } | null>("firewall_status") : null;
  $("#notice").hidden = !s?.blocked;
  if (s?.blocked) {
    $("#notice-text").textContent = t(s.public ? "fw.public" : "fw.blocked");
  }
}

$("#notice-action").onclick = async () => {
  if (await invoke<boolean>("open_firewall")) toast(t("fw.steps"));
};
// Al volver de la ventana de Windows, el aviso desaparece si ya está permitido.
window.addEventListener("focus", () => {
  if (!$("#notice").hidden) void checkFirewall();
});

$<HTMLInputElement>("#sharing").onchange = async (e) => {
  const box = e.target as HTMLInputElement;
  const on = box.checked;
  if (!on && busy()) {
    box.checked = true;
    return toast(t("busy"));
  }
  box.disabled = true;
  await invoke("set_sharing", { on }).catch(toast);
  box.disabled = false;
  void checkFirewall();
};

// ---------- Ajustes e historial ----------

const field = (id: string) => $<HTMLInputElement>(id);

function fillSettings(): void {
  field("#s-language").value = settings.language;
  field("#s-name").value = settings.device_name;
  $("#s-dir").textContent = settings.download_dir;
  $("#s-dir").title = settings.download_dir;
  field("#s-confirm").value = settings.confirm;
  field("#s-dup").value = settings.duplicates;
  field("#s-max").value = String(settings.max_gb);
  field("#s-theme").value = settings.theme;
  field("#s-start").checked = settings.discover_on_start;
  $("#my-name").textContent = settings.device_name;
}

async function save(change: Partial<Settings>): Promise<void> {
  try {
    settings = await invoke<Settings>("save_settings", { settings: { ...settings, ...change } });
  } catch (e) {
    toast(e);
  }
  fillSettings();
}

field("#s-language").onchange = async () => {
  const before = settings.language;
  await save({ language: field("#s-language").value });
  if (settings.language === before) return;
  // Recargar vuelve a pintarlo todo por el camino de siempre; Rust conserva
  // equipos y transferencias, y aquí se guarda lo único que solo sabe la ventana.
  sessionStorage.setItem("reopen", JSON.stringify({ staged, selected }));
  location.reload();
};
field("#s-name").onchange = () => void save({ device_name: field("#s-name").value });
field("#s-confirm").onchange = () => void save({ confirm: field("#s-confirm").value as Settings["confirm"] });
field("#s-dup").onchange = () => void save({ duplicates: field("#s-dup").value as Duplicates });
field("#s-max").onchange = () => void save({ max_gb: Number(field("#s-max").value) });
field("#s-theme").onchange = () => void save({ theme: field("#s-theme").value as Settings["theme"] });
field("#s-start").onchange = () => void save({ discover_on_start: field("#s-start").checked });
$("#s-dir-pick").onclick = async () => {
  const dir = await invoke<string | null>("pick_destination");
  if (dir) await save({ download_dir: dir });
};

async function showHistory(): Promise<void> {
  const list = await invoke<HistoryEntry[]>("history");
  $("#history-list").replaceChildren(
    ...list.map((h) => {
      const li = el("li");
      const size = h.files ? ` · ${t("files", { n: h.files })}, ${bytes(h.bytes)}` : "";
      li.append(
        el("b", "", withMore(h.title, h.more)),
        el("small", "", `${t(h.sent ? "hist.to" : "hist.from", { name: h.peer })} · ${when(h.when)}${size} · ${t(`res.${h.state}`)}`),
      );
      return li;
    }),
  );
  if (!list.length) $("#history-list").append(el("li", "", t("hist.empty")));
  $("#history-clear").hidden = !list.length;
}

$("#open-settings").onclick = () => {
  fillSettings();
  $<HTMLDialogElement>("#settings").showModal();
};
$("#open-history").onclick = async () => {
  await showHistory();
  $<HTMLDialogElement>("#history").showModal();
};
$("#history-folder").onclick = () => void invoke("open_folder", { id: null });
$("#history-clear").onclick = async () => {
  await invoke("clear_history");
  await showHistory();
};
document.querySelectorAll<HTMLDialogElement>("dialog.panel").forEach((d) => {
  d.querySelector<HTMLElement>("[data-close]")!.onclick = () => d.close();
  d.addEventListener("click", (e) => e.target === d && (e.offsetX < 0 || e.offsetX > d.offsetWidth) && d.close());
});

// ---------- Resto de botones ----------

$("#pick-files").onclick = async () => offer(await invoke<string[]>("pick", { folder: false }));
$("#pick-folder").onclick = async () => offer(await invoke<string[]>("pick", { folder: true }));
$("#unstage").onclick = () => {
  staged = [];
  renderDrop();
};
$("#forget").onclick = () => {
  forgetEnded();
  void invoke("forget_ended");
};
$("#ask-yes").onclick = () => decide(true);
$("#ask-no").onclick = () => decide(false);
// Escape no debe esconder una solicitud sin responder.
$("#ask").addEventListener("cancel", (e) => e.preventDefault());
$("#closing-yes").onclick = () => void invoke("close_now");
$("#closing-no").onclick = () => $<HTMLDialogElement>("#closing").close();
document.addEventListener("contextmenu", (e) => e.preventDefault());

// ---------- Arranque ----------

await listen<NodeEvent>("node", (e) => {
  if (e.type === "transfer") return onTransfer(e.data);
  if (e.type === "peers") {
    peers = e.data;
    return renderPeers();
  }
  const changed = sharing !== e.data.sharing || network !== e.data.network;
  ({ sharing, network } = e.data);
  renderStatus();
  if (changed) void checkFirewall();
});
await listen("confirm-close", () => {
  const d = $<HTMLDialogElement>("#closing");
  if (!d.open) d.showModal();
});

const start = await invoke<Init>("init");
({ settings, sharing, network, peers } = start);
useLanguage(settings.language, start.texts);
$("#s-language").replaceChildren(
  ...start.languages.map(([code, name]) => {
    const o = el("option", "", name);
    o.value = o.lang = code;
    return o;
  }),
);
$("#my-user").textContent = start.user;
$("#version").textContent = t("version", { version: start.version });
fillSettings();
renderStatus();
start.transfers.forEach(onTransfer);
const reopen = sessionStorage.getItem("reopen");
if (reopen) {
  sessionStorage.removeItem("reopen");
  ({ staged, selected } = JSON.parse(reopen) as { staged: string[]; selected: string | null });
  renderPeers();
  if (!asking) $<HTMLDialogElement>("#settings").showModal();
}
void checkFirewall();

if (start.screenshot) {
  let frames = 0;
  const tick = () => (++frames < 120 ? requestAnimationFrame(tick) : void invoke("screenshot_ready"));
  requestAnimationFrame(tick);
}
