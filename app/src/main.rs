#![windows_subsystem = "windows"]
//! NexoDrop: ventana y arranque. La lógica está en la biblioteca.

mod notifications;
mod screenshot;
mod ui;

use nexodrop::firewall;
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
            // Las usan el instalador y el botón «Permitir», ya con permiso de administrador.
            Some("--firewall-allow") => firewall_and_exit(|exe| firewall::allow(exe, false)),
            Some("--firewall-allow-current") => firewall_and_exit(|exe| firewall::allow(exe, true)),
            Some("--firewall-remove") => firewall_and_exit(|_| firewall::remove()),
            _ => {}
        }
    }
    ui::run(args);
}

fn firewall_and_exit(f: impl FnOnce(&std::path::Path) -> windows::core::Result<()>) -> ! {
    let ok = std::env::current_exe().is_ok_and(|exe| f(&exe).is_ok());
    std::process::exit(!ok as i32)
}
