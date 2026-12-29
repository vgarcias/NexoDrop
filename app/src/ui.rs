//! Puente entre la ventana (TypeScript) y el núcleo.

use crate::{notifications, screenshot, Args};
use nexodrop::{
    device_discovery::Peer,
    device_identity::{computer_name, user_name},
    firewall, i18n,
    node::{Config, Event, Node, PORT},
    settings::{Duplicates, HistoryEntry, Settings, Theme},
    transfer_engine::{Cmd, State as TransferState, View},
};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::mpsc;

pub const WINDOW: &str = "main";

struct App {
    node: Arc<Node>,
    args: Args,
    closing: AtomicBool,
    shot: AtomicBool,
}

type Shared<'a> = State<'a, App>;

#[derive(Serialize)]
struct Init {
    languages: Vec<(&'static str, &'static str)>,
    texts: &'static i18n::Texts,
    settings: Settings,
    sharing: bool,
    network: bool,
    user: String,
    version: &'static str,
    peers: Vec<Peer>,
    transfers: Vec<View>,
    screenshot: bool,
}

#[tauri::command]
async fn init(app: Shared<'_>) -> Result<Init, ()> {
    let settings = app.node.settings();
    let lang = settings.language.clone();
    Ok(Init {
        languages: i18n::languages(),
        texts: i18n::texts(&lang),
        settings,
        sharing: app.node.sharing().await,
        network: app.node.network(),
        user: user_name(),
        version: env!("CARGO_PKG_VERSION"),
        peers: app.node.peers().await,
        transfers: app.node.views().into_iter().map(|v| localize(&lang, v)).collect(),
        screenshot: app.args.screenshot.is_some(),
    })
}

/// Los mensajes del núcleo, en el idioma elegido.
fn localize(lang: &str, mut v: View) -> View {
    v.message = i18n::message(lang, &v.message);
    for line in &mut v.failed {
        *line = i18n::failed_line(lang, line);
    }
    v
}

fn say(app: &App, message: &str) -> String {
    i18n::message(&app.node.settings().language, message)
}

#[tauri::command]
async fn send_files(app: Shared<'_>, peer: String, paths: Vec<PathBuf>) -> Result<String, String> {
    app.node.send(&peer, paths).await.map_err(|e| say(&app, &e))
}

#[tauri::command]
async fn decide(app: Shared<'_>, id: String, accept: bool, policy: Option<Duplicates>) -> Result<(), ()> {
    app.node.command(&id, Cmd::Decide { accept, policy });
    Ok(())
}

#[tauri::command]
async fn act(app: Shared<'_>, id: String, what: String) -> Result<(), ()> {
    let cmd = match what.as_str() {
        "pause" => Cmd::Pause,
        "resume" => Cmd::Resume,
        "cancel" => Cmd::Cancel,
        "retry" => Cmd::Retry,
        _ => return Err(()),
    };
    app.node.command(&id, cmd);
    Ok(())
}

#[tauri::command]
fn forget_ended(app: Shared) {
    app.node.forget_ended();
}

#[tauri::command]
async fn set_sharing(app: Shared<'_>, on: bool) -> Result<(), String> {
    if on {
        app.node.start().await.map_err(|e| say(&app, &format!("No se ha podido activar: {e}")))
    } else {
        app.node.stop().await;
        Ok(())
    }
}

#[tauri::command]
async fn save_settings(handle: AppHandle, app: Shared<'_>, settings: Settings) -> Result<Settings, String> {
    let saved = app
        .node
        .set_settings(settings)
        .await
        .map_err(|e| say(&app, &format!("No se han podido guardar los ajustes: {e}")))?;
    if let Some(w) = handle.get_webview_window(WINDOW) {
        let _ = w.set_theme(theme(saved.theme));
    }
    Ok(saved)
}

fn theme(t: Theme) -> Option<tauri::Theme> {
    match t {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    }
}

#[tauri::command]
async fn pick(handle: AppHandle, app: Shared<'_>, window: tauri::WebviewWindow, folder: bool) -> Result<Vec<PathBuf>, ()> {
    let title = |key| i18n::text(&app.node.settings().language, key, &[]);
    let dialog = handle.dialog().file().set_parent(&window);
    let picked = if folder {
        dialog.set_title(title("pick.folders")).blocking_pick_folders()
    } else {
        dialog.set_title(title("pick.files")).blocking_pick_files()
    };
    Ok(picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect())
}

#[tauri::command]
async fn pick_destination(handle: AppHandle, app: Shared<'_>, window: tauri::WebviewWindow) -> Result<Option<PathBuf>, ()> {
    let title = i18n::text(&app.node.settings().language, "pick.dir", &[]);
    let dialog = handle.dialog().file().set_parent(&window).set_title(title);
    Ok(dialog.blocking_pick_folder().and_then(|p| p.into_path().ok()))
}

/// Solo abre la carpeta de una transferencia conocida o la de destino: la
/// ventana no puede pedir que se abra una ruta cualquiera.
#[tauri::command]
fn open_folder(app: Shared, id: Option<String>) {
    let dir = match id {
        Some(id) => app.node.view(&id).map(|v| v.folder),
        None => Some(app.node.settings().download_dir),
    };
    if let Some(dir) = dir.filter(|d| d.is_dir()) {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

#[tauri::command]
async fn history(app: Shared<'_>) -> Result<Vec<HistoryEntry>, ()> {
    Ok(app.node.store().history())
}

#[tauri::command]
async fn clear_history(app: Shared<'_>) -> Result<(), ()> {
    app.node.store().clear_history().map_err(|_| ())
}

#[tauri::command]
async fn firewall_status(app: Shared<'_>) -> Result<Option<firewall::Status>, ()> {
    if app.args.loopback || app.args.screenshot.is_some() {
        return Ok(None);
    }
    let check = || firewall::status(&std::env::current_exe().ok()?).ok();
    tokio::task::spawn_blocking(check).await.map_err(|_| ())
}

#[tauri::command]
async fn allow_firewall() -> bool {
    let ask = || std::env::current_exe().is_ok_and(|exe| firewall::ask_to_allow(&exe));
    tokio::task::spawn_blocking(ask).await.unwrap_or(false)
}

#[tauri::command]
fn close_now(handle: AppHandle) {
    shut_down(&handle);
}

#[tauri::command]
async fn screenshot_ready(handle: AppHandle) -> Result<(), ()> {
    tokio::task::spawn_blocking(move || take_screenshot(&handle)).await.map_err(|_| ())
}

fn take_screenshot(handle: &AppHandle) {
    let app = handle.state::<App>();
    let Some(file) = &app.args.screenshot else { return };
    if app.shot.swap(true, Ordering::SeqCst) {
        return;
    }
    let ok = handle.get_webview_window(WINDOW).is_some_and(|w| screenshot::save(&w, file));
    if !ok {
        std::process::exit(1);
    }
    shut_down(handle);
}

/// Oculta la ventana al momento, cierra toda la red y termina el proceso.
fn shut_down(handle: &AppHandle) {
    let app = handle.state::<App>();
    if app.closing.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(w) = handle.get_webview_window(WINDOW) {
        let _ = w.hide();
    }
    let (node, handle) = (app.node.clone(), handle.clone());
    tauri::async_runtime::spawn(async move {
        // Pase lo que pase, no queda un proceso oculto.
        let _ = tokio::time::timeout(Duration::from_secs(8), node.stop()).await;
        handle.exit(0);
    });
}

async fn forward(handle: AppHandle, mut events: mpsc::UnboundedReceiver<Event>) {
    let mut last: HashMap<String, TransferState> = HashMap::new();
    while let Some(e) = events.recv().await {
        let e = match e {
            Event::Transfer(v) => {
                let lang = handle.state::<App>().node.settings().language;
                let v = localize(&lang, *v);
                notifications::on_change(&handle, &lang, last.insert(v.id.clone(), v.state), &v);
                Event::Transfer(Box::new(v))
            }
            other => other,
        };
        let _ = handle.emit("node", &e);
    }
}

const DATA_FILES: [&str; 5] = ["settings.json", "known.json", "history.json", "identity.crt", "identity.key"];

/// Ajustes y equipos conocidos de cuando la aplicación se llamaba LocalDrop.
fn adopt_old_data(new: &Path) {
    let Some(old) = new.parent().map(|p| p.join("app.localdrop.desktop")) else { return };
    if new.join("identity.crt").exists() || !old.join("identity.crt").exists() {
        return;
    }
    if std::fs::create_dir_all(new).is_ok() {
        for f in DATA_FILES {
            let _ = std::fs::copy(old.join(f), new.join(f));
        }
    }
}

/// Versión portable: junto al programa hay un archivo `portable.txt`. Los datos
/// van en una carpeta por equipo, porque la identidad debe ser única: con la
/// misma copiada en dos PC, ninguno vería al otro.
fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let here = exe.parent()?;
    if !here.join("portable.txt").is_file() {
        return None;
    }
    let computer: String = computer_name().chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).collect();
    let dir = here.join("Datos").join(format!("PC-{computer}"));
    // En una carpeta protegida contra escritura se usan los datos normales.
    let probe = dir.join("prueba.tmp");
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&probe, b"")).ok()?;
    let _ = std::fs::remove_file(probe);
    Some(dir)
}

/// Sin WebView2 no hay ventana posible. El instalador lo añade; la versión
/// portable no puede, así que lo explica en lugar de no hacer nada.
fn has_webview() -> bool {
    if tauri::webview_version().is_ok() {
        return true;
    }
    use windows::{core::w, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION}};
    // SAFETY: textos fijos terminados en cero y sin ventana propietaria.
    unsafe {
        MessageBoxW(
            None,
            w!("This Windows is missing a Microsoft component called “WebView2 Runtime”.\n\nInstall NexoDrop with its installer, which adds it, or download WebView2 from the Microsoft website and open NexoDrop again.\n\n—\n\nA este Windows le falta un componente de Microsoft llamado «WebView2 Runtime».\n\nInstala NexoDrop con su instalador, que lo añade, o descarga WebView2 desde la web de Microsoft y vuelve a abrir NexoDrop."),
            w!("NexoDrop"),
            MB_ICONINFORMATION,
        );
    }
    false
}

pub fn run(args: Args) {
    if !has_webview() {
        return;
    }
    let mut builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init());
    if args.profile.is_none() && args.screenshot.is_none() {
        // Abrirla otra vez trae al frente la ventana que ya existe.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window(WINDOW) {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }));
    }
    builder
        .setup(move |app| {
            // La captura usa datos aparte: así funciona con NexoDrop abierto y
            // no toca los temporales de un envío en marcha.
            let own = args.profile.is_none() && args.screenshot.is_none();
            let data_dir = match &args.profile {
                Some(p) => std::path::absolute(p)?,
                None if own => match portable_dir() {
                    Some(p) => p,
                    None => {
                        let dir = app.path().app_data_dir()?;
                        adopt_old_data(&dir);
                        dir
                    }
                },
                None => app.path().app_data_dir()?.join("captura"),
            };
            let downloads =
                if own { app.path().download_dir()?.join("NexoDrop") } else { data_dir.join("Recibidos") };
            let (tx, rx) = mpsc::unbounded_channel();
            let shot = args.screenshot.is_some();
            let cfg = Config {
                data_dir: data_dir.clone(),
                default_download: downloads,
                port: PORT,
                loopback: args.loopback || shot,
            };
            let node = Node::new(cfg, tx)?;
            let settings = node.settings();
            app.manage(App { node: node.clone(), args, closing: AtomicBool::new(false), shot: AtomicBool::new(false) });

            let mut w = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::default())
                .title("NexoDrop")
                .inner_size(880.0, 680.0)
                .min_inner_size(380.0, 520.0)
                .theme(theme(settings.theme))
                .data_directory(data_dir.join("webview"));
            if shot {
                // Sin quitar el foco, detrás de lo demás y sin dejar de dibujar.
                w = w.focused(false).always_on_bottom(true).skip_taskbar(true).additional_browser_args(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion \
                     --disable-backgrounding-occluded-windows --disable-renderer-backgrounding",
                );
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    // Si la página no llegara a avisar, se intenta igualmente.
                    std::thread::sleep(Duration::from_secs(12));
                    take_screenshot(&handle);
                });
            }
            let w = w.build()?;
            let handle = app.handle().clone();
            w.on_window_event(move |e| {
                if let WindowEvent::CloseRequested { api, .. } = e {
                    api.prevent_close();
                    if handle.state::<App>().node.busy() {
                        let _ = handle.emit("confirm-close", ());
                    } else {
                        shut_down(&handle);
                    }
                }
            });
            tauri::async_runtime::spawn(forward(app.handle().clone(), rx));
            if settings.discover_on_start {
                tauri::async_runtime::spawn(async move { node.start().await });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            init, send_files, decide, act, forget_ended, set_sharing, save_settings, pick, pick_destination,
            open_folder, history, clear_history, firewall_status, allow_firewall, close_now, screenshot_ready
        ])
        .run(tauri::generate_context!())
        .expect("no se ha podido abrir la ventana");
}
