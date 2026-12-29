//! Avisos de Windows, solo si la ventana no está a la vista.

use crate::ui::WINDOW;
use nexodrop::{
    i18n,
    transfer_engine::{State, View},
};
use tauri::{AppHandle, Manager, UserAttentionType};
use tauri_plugin_notification::NotificationExt;

/// `now` llega ya traducida.
pub fn on_change(app: &AppHandle, lang: &str, before: Option<State>, now: &View) {
    if before == Some(now.state) {
        return;
    }
    let first = now.items.first().map_or("", String::as_str);
    let more = now.items_total.saturating_sub(1);
    let what = match more {
        0 => first.to_string(),
        n => i18n::text(lang, "more", &[("name", first), ("n", &n.to_string())]),
    };
    let peer = now.peer_name.as_str();
    let say = |key: &str| i18n::text(lang, key, &[("name", peer), ("what", &what)]);
    let (title, body) = match (now.sending, now.state) {
        (false, State::Asking) => (say("n.ask"), say("n.ask.body")),
        (false, State::Completed) => (say("n.received"), say("n.received.body")),
        (true, State::Completed) => (say("n.sent"), say("n.sent.body")),
        (_, State::Failed) => (say("n.failed"), format!("{what} · {peer}. {}", now.message)),
        _ => return,
    };
    let Some(window) = app.get_webview_window(WINDOW) else { return };
    if window.is_focused().unwrap_or(true) {
        return;
    }
    let _ = window.request_user_attention(Some(UserAttentionType::Informational));
    let _ = app.notification().builder().title(title).body(body).show();
}
