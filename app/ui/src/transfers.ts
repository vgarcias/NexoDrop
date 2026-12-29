// Lista de transferencias. Cada fila se crea una vez y luego solo cambia de
// contenido: así un botón no desaparece bajo el ratón mientras avanza.

import { invoke, type State, type Transfer } from "./api.js";
import { bytes, remaining, speed, withMore } from "./format.js";
import { percent, t as say } from "./i18n.js";

export const $ = <T extends Element = HTMLElement>(sel: string) => document.querySelector(sel) as T;

export function icon(name: string, cls = "icon"): SVGSVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("class", cls);
  const use = document.createElementNS(ns, "use");
  use.setAttribute("href", `#i-${name}`);
  svg.append(use);
  return svg;
}

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

export const ended = (s: State) => ["completed", "rejected", "cancelled", "failed"].includes(s);

interface Row {
  root: HTMLLIElement; use: Element; name: HTMLElement; peer: Text;
  bar: HTMLElement; fill: HTMLElement; line: HTMLElement; detail: HTMLElement; thin: HTMLElement; thinFill: HTMLElement;
  buttons: HTMLElement; shown: string;
}

const rows = new Map<string, Row>();
export const all = new Map<string, Transfer>();

export function titleOf(t: Transfer): string {
  return withMore(t.items[0] ?? "", t.items_total - 1);
}

function create(t: Transfer): Row {
  const root = el("li", "transfer");
  const svg = icon("up");
  const title = el("p", "t-title");
  const name = el("b");
  const peer = document.createTextNode("");
  title.append(name, peer);
  const body = el("div", "t-body");
  const bar = el("div", "bar");
  bar.setAttribute("role", "progressbar");
  const fill = el("i");
  bar.append(fill);
  const line = el("p");
  const detail = el("p");
  const thin = el("div", "bar thin");
  const thinFill = el("i");
  thin.append(thinFill);
  body.append(bar, line, detail, thin);
  const buttons = el("div", "t-buttons");
  root.append(svg, title, buttons, body);
  $("#transfers").prepend(root);
  const row = { root, use: svg.firstElementChild!, name, peer, bar, fill, line, detail, thin, thinFill, buttons, shown: "" };
  rows.set(t.id, row);
  return row;
}

type Button = [label: string, glyph: string | null, run: () => void];

function buttonsFor(t: Transfer): Button[] {
  const act = (what: string) => () => void invoke("act", { id: t.id, what });
  const cancel: Button = [say("b.cancel"), "x", act("cancel")];
  switch (t.state) {
    case "transferring": return [[say("b.pause"), "pause", act("pause")], cancel];
    case "paused": return t.paused_here ? [[say("b.resume"), "play", act("resume")], cancel] : [cancel];
    case "completed":
      return t.sending ? [] : [[say("b.open"), null, () => void invoke("open_folder", { id: t.id })]];
    case "failed": case "rejected": case "cancelled":
      return t.sending ? [[say("b.retry"), null, act("retry")]] : [];
    default: return [cancel];
  }
}

function describe(t: Transfer): string {
  const size = bytes(t.bytes_total);
  const skipped = t.skipped ? ` · ${say("skipped", { n: t.skipped })}` : "";
  const soFar = say("st.of", { done: bytes(t.bytes_done), total: size });
  switch (t.state) {
    case "queued": return `${say("st.queued")} · ${size}`;
    case "connecting": return say("st.connecting", { name: t.peer_name });
    case "asking":
      return t.sending
        ? say("st.waiting", { name: t.peer_name }) + (t.known ? "" : ` · ${say("st.code", { code: t.code })}`)
        : say("st.yours");
    case "completed":
      return `${say(t.sending ? "st.sent" : "st.saved")} · ${say("files", { n: t.files_done })} · ${size}${skipped}`;
    case "transferring": {
      const left = t.bytes_total - t.bytes_done;
      const pace = t.speed > 0 ? ` · ${speed(t.speed)} · ${remaining(left / t.speed)}` : "";
      return `${soFar} · ${say("st.left", { size: bytes(left) })}${pace}`;
    }
    case "paused": return `${t.message || say("st.paused")} ${soFar}`;
    default: return t.message;
  }
}

export function render(t: Transfer): void {
  all.set(t.id, t);
  // Una solicitud sin responder se muestra en su diálogo, no aquí.
  if (!t.sending && t.state === "asking") return;
  $("#transfers-box").hidden = false;
  const r = rows.get(t.id) ?? create(t);
  const bad = t.state === "failed";
  r.root.className = `transfer${bad ? " bad" : ""}${t.state === "paused" ? " paused" : ""}`;
  r.use.setAttribute("href", `#i-${t.state === "completed" ? "ok" : ended(t.state) ? "x" : t.sending ? "up" : "down"}`);
  r.name.textContent = titleOf(t);
  r.peer.data = ` ${say(t.sending ? "to" : "from", { name: t.peer_name })}`;
  const moving = ["transferring", "paused", "reconnecting"].includes(t.state);
  const done = t.bytes_total ? t.bytes_done / t.bytes_total : 0;
  r.bar.hidden = !moving;
  r.fill.style.transform = `scaleX(${done})`;
  r.bar.setAttribute("aria-valuenow", String(Math.round(done * 100)));
  r.line.textContent = describe(t);
  r.line.className = bad ? "t-error" : "";
  const several = moving && t.files_total > 1 && t.file !== "";
  const part = t.file_size ? t.file_done / t.file_size : 1;
  r.thin.hidden = !several;
  r.thinFill.style.transform = `scaleX(${part})`;
  r.detail.textContent = several
    ? [say("st.file", { n: Math.min(t.files_done + 1, t.files_total), total: t.files_total }), t.file, percent(part)].join(" · ")
    : ended(t.state) && t.failed.length
      ? t.failed.slice(0, 5).join("\n") + (t.failed.length > 5 ? `\n${say("more.list", { n: t.failed.length - 5 })}` : "")
      : "";
  r.detail.style.whiteSpace = "pre-line";

  const list = buttonsFor(t);
  const key = list.map((b) => b[0]).join();
  if (key !== r.shown) {
    r.shown = key;
    r.buttons.replaceChildren(
      ...list.map(([label, glyph, run]) => {
        const b = el("button", glyph ? "ghost" : "small", glyph ? "" : label);
        if (glyph) {
          b.append(icon(glyph));
          b.title = label;
          b.setAttribute("aria-label", label);
        }
        b.onclick = run;
        return b;
      }),
    );
  }
  $("#forget").hidden = ![...all.values()].some((x) => ended(x.state));
}

export function forgetEnded(): void {
  for (const [id, t] of all) {
    if (!ended(t.state)) continue;
    rows.get(id)?.root.remove();
    rows.delete(id);
    all.delete(id);
  }
  $("#forget").hidden = true;
  $("#transfers-box").hidden = rows.size === 0;
}
