//! `--screenshot`: imagen del contenido de la ventana, aunque esté tapada.

use std::{path::Path, sync::mpsc, time::Duration};
use tauri::WebviewWindow;
use webview2_com::{CapturePreviewCompletedHandler, Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG};
use windows::{
    core::HSTRING,
    Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::Com::{STGM_CREATE, STGM_READWRITE, STGM_SHARE_EXCLUSIVE},
        UI::Shell::SHCreateStreamOnFileEx,
    },
};

/// Llamar fuera del hilo principal: espera a que WebView2 termine.
pub fn save(window: &WebviewWindow, file: &Path) -> bool {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let (tx, rx) = mpsc::channel();
    let path = HSTRING::from(file);
    let asked = window.with_webview(move |w| {
        let failed = tx.clone();
        let start = || -> windows::core::Result<()> {
            // SAFETY: se ejecuta en el hilo de la interfaz, dueño de WebView2.
            unsafe {
                let stream = SHCreateStreamOnFileEx(
                    &path,
                    (STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE).0,
                    FILE_ATTRIBUTE_NORMAL.0,
                    true,
                    None,
                )?;
                let kept = stream.clone();
                let done = CapturePreviewCompletedHandler::create(Box::new(move |r| {
                    let _ = kept.Commit(Default::default());
                    let _ = tx.send(r.is_ok());
                    Ok(())
                }));
                w.controller().CoreWebView2()?.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &done,
                )
            }
        };
        if start().is_err() {
            let _ = failed.send(false);
        }
    });
    asked.is_ok() && rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false)
}
