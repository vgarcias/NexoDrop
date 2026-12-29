//! Firewall de Windows, solo de lectura: saber si deja pasar a NexoDrop. La
//! regla la crea el instalador (installer/hooks.nsh) o la propia persona.

use serde::Serialize;
use std::path::Path;
use windows::{
    core::Interface,
    Win32::{
        Foundation::VARIANT_TRUE,
        NetworkManagement::WindowsFirewall::*,
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            Ole::IEnumVARIANT,
            Variant::VARIANT,
        },
    },
};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Status {
    /// El firewall de la red actual bloquearía las conexiones entrantes.
    pub blocked: bool,
    /// Windows tiene la red actual marcada como pública.
    pub public: bool,
}

struct Com;
impl Com {
    fn new() -> Self {
        // SAFETY: emparejado con CoUninitialize en Drop, en el mismo hilo.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: ver `new`.
        unsafe { CoUninitialize() }
    }
}

fn policy() -> windows::core::Result<INetFwPolicy2> {
    // SAFETY: COM está inicializado en este hilo por quien llama.
    unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }
}

/// Reglas de entrada activas que se refieren a este ejecutable.
fn rules_for(policy: &INetFwPolicy2, exe: &Path) -> windows::core::Result<Vec<INetFwRule>> {
    let exe = exe.to_string_lossy().to_lowercase();
    let mut found = Vec::new();
    // SAFETY: llamadas COM con punteros válidos durante cada llamada.
    unsafe {
        let all: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
        loop {
            let mut item = [VARIANT::default()];
            let mut got = 0u32;
            if all.Next(&mut item, &mut got).is_err() || got == 0 {
                break;
            }
            let Ok(rule) = IDispatch::try_from(&item[0]).and_then(|d| d.cast::<INetFwRule>()) else { continue };
            let same = rule.ApplicationName().is_ok_and(|a| a.to_string().to_lowercase() == exe);
            if same && rule.Direction()? == NET_FW_RULE_DIR_IN && rule.Enabled()? == VARIANT_TRUE {
                found.push(rule);
            }
        }
    }
    Ok(found)
}

pub fn status(exe: &Path) -> windows::core::Result<Status> {
    let _com = Com::new();
    let policy = policy()?;
    // SAFETY: llamadas COM simples sobre un objeto válido.
    unsafe {
        let now = policy.CurrentProfileTypes()?;
        let public = now & NET_FW_PROFILE2_PUBLIC.0 != 0;
        let active = [NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC]
            .into_iter()
            .any(|p| now & p.0 != 0 && policy.get_FirewallEnabled(p).is_ok_and(|v| v.as_bool()));
        if !active {
            return Ok(Status { blocked: false, public });
        }
        let (mut allowed, mut denied) = (0, 0);
        for r in rules_for(&policy, exe)? {
            let (profiles, action) = (r.Profiles()?, r.Action()?);
            if action == NET_FW_ACTION_ALLOW { allowed |= profiles } else { denied |= profiles }
        }
        Ok(Status { blocked: now & allowed & !denied != now, public })
    }
}

/// Abre la página de Windows «Permitir que las aplicaciones se comuniquen a
/// través del firewall». El permiso lo da la persona allí: NexoDrop nunca
/// cambia el firewall ni se ejecuta como administrador.
pub fn open_settings() -> bool {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::process::Command::new(Path::new(&root).join("System32").join("control.exe"))
        .args(["/name", "Microsoft.WindowsFirewall", "/page", "pageConfigureApps"])
        .spawn()
        .is_ok()
}
