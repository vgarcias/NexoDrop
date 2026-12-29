// Tipos y llamadas al núcleo. Reflejan las estructuras de Rust.

export type State =
  | "queued" | "connecting" | "asking" | "transferring" | "paused" | "reconnecting"
  | "completed" | "rejected" | "cancelled" | "failed";

export interface Peer { id: string; name: string; user: string }

export interface Transfer {
  id: string; sending: boolean; peer_id: string; peer_name: string; peer_user: string; known: boolean;
  code: string; state: State; message: string; items: string[]; items_total: number;
  files_total: number; files_done: number; skipped: number; failed: string[]; conflicts: number;
  bytes_total: number; bytes_done: number; file: string; file_size: number; file_done: number;
  speed: number; paused_here: boolean; folder: string;
}

export type Duplicates = "ask" | "rename" | "replace" | "skip";

export interface Settings {
  language: string;
  device_name: string; download_dir: string; confirm: "always" | "unknown"; duplicates: Duplicates;
  discover_on_start: boolean; theme: "system" | "light" | "dark"; max_gb: number; buffer_kb: number;
}

export interface Init {
  languages: [code: string, name: string][]; texts: Record<string, string | Record<string, string>>;
  settings: Settings; sharing: boolean; network: boolean; user: string; version: string;
  peers: Peer[]; transfers: Transfer[]; screenshot: boolean;
}

export interface HistoryEntry {
  when: number; sent: boolean; peer: string; title: string; more: number; files: number; bytes: number; state: State;
}

export type NodeEvent =
  | { type: "peers"; data: Peer[] }
  | { type: "transfer"; data: Transfer }
  | { type: "status"; data: { sharing: boolean; network: boolean } };

export type DragEvent =
  | { type: "enter" | "over" | "drop"; position: { x: number; y: number }; paths?: string[] }
  | { type: "leave" };

interface Tauri {
  core: { invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> };
  event: { listen<T>(name: string, f: (e: { payload: T }) => void): Promise<() => void> };
  webview: { getCurrentWebview(): { onDragDropEvent(f: (e: { payload: DragEvent }) => void): Promise<() => void> } };
}

const tauri = (window as unknown as { __TAURI__: Tauri }).__TAURI__;

export const invoke = tauri.core.invoke;
export const listen = <T>(name: string, f: (data: T) => void) => tauri.event.listen<T>(name, (e) => f(e.payload));
export const onDrag = (f: (e: DragEvent) => void) =>
  tauri.webview.getCurrentWebview().onDragDropEvent((e) => f(e.payload));
