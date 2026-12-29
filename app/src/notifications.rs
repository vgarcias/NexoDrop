//! Avisos de Windows, solo si la ventana no está a la vista.

use crate::ui::WINDOW;
use nexodrop::transfer_engine::{State, View};
use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

pub fn on_change(app: &AppHandle, before: Option<State>, now: &View) {
    if before == Some(now.state) {
        return;
    }
    let what = match now.items_total {
        1 => format!("«{}»", now.items.first().map_or("", String::as_str)),
        n => format!("{n} elementos"),
    };
    let peer = &now.peer_name;
    let (title, body) = match (now.sending, now.state) {
        (false, State::Asking) => (format!("{peer} quiere enviarte algo"), format!("{what}. Abre NexoDrop para aceptar o rechazar.")),
        (false, State::Completed) => ("Archivos recibidos".into(), format!("{what} de {peer}, comprobado y guardado.")),
        (true, State::Completed) => ("Envío terminado".into(), format!("{what} ya está en {peer}.")),
        (_, State::Failed) => ("No se ha completado la transferencia".into(), format!("{what} · {peer}. {}", now.message)),
        _ => return,
    };
    let Some(window) = app.get_webview_window(WINDOW) else { return };
    if window.is_focused().unwrap_or(true) {
        return;
    }
    let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    let _ = app.notification().builder().title(title).body(body).show();
}
