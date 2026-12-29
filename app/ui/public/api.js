// Tipos y llamadas al núcleo. Reflejan las estructuras de Rust.
const tauri = window.__TAURI__;
export const invoke = tauri.core.invoke;
export const listen = (name, f) => tauri.event.listen(name, (e) => f(e.payload));
export const onDrag = (f) => tauri.webview.getCurrentWebview().onDragDropEvent((e) => f(e.payload));
