#![windows_subsystem = "windows"]
//! NexoDrop: ventana y arranque. La lógica está en la biblioteca.

mod notifications;
mod screenshot;
mod ui;

use std::path::PathBuf;

#[derive(Default)]
pub struct Args {
    /// Guarda una imagen de la ventana y termina.
    pub screenshot: Option<PathBuf>,
    /// Carpeta de datos aparte: permite dos copias en un mismo equipo.
    pub profile: Option<PathBuf>,
    /// Solo habla con este mismo equipo; no toca la red.
    pub loopback: bool,
}

fn main() {
    let mut args = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--screenshot") => args.screenshot = it.next().map(PathBuf::from),
            Some("--profile") => args.profile = it.next().map(PathBuf::from),
            Some("--loopback") => args.loopback = true,
            _ => {}
        }
    }
    ui::run(args);
}
