//! Firewall de Windows: saber si deja pasar a NexoDrop y, con permiso de
//! administrador, crear una regla limitada a la red local.

use serde::Serialize;
use std::path::Path;
use windows::{
    core::{w, Interface, BSTR, PCWSTR},
    Win32::{
        Foundation::{CloseHandle, VARIANT_FALSE, VARIANT_TRUE},
        NetworkManagement::WindowsFirewall::*,
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
            Ole::IEnumVARIANT,
            Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE},
            Variant::VARIANT,
        },
        UI::{
            Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
};

const RULE: &str = "NexoDrop (red local)";
const ANY_PROTOCOL: i32 = 256;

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

/// Requiere administrador. `include_current`: también en la red actual aunque
/// Windows la considere pública (la persona lo ha pedido con el botón).
pub fn allow(exe: &Path, include_current: bool) -> windows::core::Result<()> {
    let _com = Com::new();
    let policy = policy()?;
    let mut profiles = NET_FW_PROFILE2_DOMAIN.0 | NET_FW_PROFILE2_PRIVATE.0;
    // SAFETY: llamadas COM simples sobre objetos válidos.
    unsafe {
        if include_current {
            profiles |= policy.CurrentProfileTypes()?;
        }
        for r in rules_for(&policy, exe)? {
            if r.Action()? == NET_FW_ACTION_BLOCK {
                // La crea Windows si alguien cierra su aviso sin permitir.
                r.SetEnabled(VARIANT_FALSE)?;
            } else if r.Name()?.to_string() == RULE {
                profiles |= r.Profiles()?;
            }
        }
        remove_rule(&policy)?;
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        rule.SetName(&BSTR::from(RULE))?;
        rule.SetDescription(&BSTR::from("Permite que NexoDrop reciba archivos de equipos de la misma red local."))?;
        rule.SetApplicationName(&BSTR::from(exe.to_string_lossy().as_ref()))?;
        rule.SetProtocol(ANY_PROTOCOL)?;
        rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
        rule.SetDirection(NET_FW_RULE_DIR_IN)?;
        rule.SetProfiles(profiles)?;
        rule.SetAction(NET_FW_ACTION_ALLOW)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        policy.Rules()?.Add(&rule)
    }
}

unsafe fn remove_rule(policy: &INetFwPolicy2) -> windows::core::Result<()> {
    let (rules, name) = (policy.Rules()?, BSTR::from(RULE));
    for _ in 0..16 {
        if rules.Item(&name).is_err() {
            break;
        }
        rules.Remove(&name)?;
    }
    Ok(())
}

pub fn remove() -> windows::core::Result<()> {
    let _com = Com::new();
    // SAFETY: COM inicializado en este hilo.
    unsafe { remove_rule(&policy()?) }
}

/// Vuelve a abrir este mismo programa como administrador solo para crear la
/// regla. Windows muestra su aviso habitual; si se rechaza, devuelve `false`.
pub fn ask_to_allow(exe: &Path) -> bool {
    let _com = Com::new();
    let file: Vec<u16> = exe.to_string_lossy().encode_utf16().chain([0]).collect();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: w!("--firewall-allow-current"),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: las cadenas viven hasta el final y el proceso se cierra una vez.
    unsafe {
        if ShellExecuteExW(&mut info).is_err() || info.hProcess.is_invalid() {
            return false;
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        code == 0
    }
}
