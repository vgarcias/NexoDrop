//! Avisa cuando cambian las direcciones IP. Windows llama cuando ocurre: no
//! hay que preguntar cada cierto tiempo.

use std::ffi::c_void;
use tokio::sync::mpsc;
use windows::Win32::{
    Foundation::HANDLE,
    NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, NotifyUnicastIpAddressChange, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
    },
    Networking::WinSock::AF_INET,
};

type Sender = mpsc::UnboundedSender<()>;

pub struct NetworkMonitor {
    handle: HANDLE,
    sender: *mut Sender,
}

// SAFETY: el identificador y el puntero solo se usan al crear y al destruir.
unsafe impl Send for NetworkMonitor {}
unsafe impl Sync for NetworkMonitor {}

unsafe extern "system" fn changed(ctx: *const c_void, _: *const MIB_UNICASTIPADDRESS_ROW, _: MIB_NOTIFICATION_TYPE) {
    // SAFETY: `ctx` es el Sender creado en `start`, vivo hasta cancelar el aviso.
    let _ = unsafe { &*(ctx as *const Sender) }.send(());
}

impl NetworkMonitor {
    pub fn start(tx: Sender) -> Option<Self> {
        let sender = Box::into_raw(Box::new(tx));
        let mut handle = HANDLE::default();
        // SAFETY: `sender` se libera en Drop, después de cancelar el aviso.
        let r = unsafe {
            NotifyUnicastIpAddressChange(AF_INET, Some(changed), Some(sender as *const c_void), false, &mut handle)
        };
        if r.is_err() {
            // SAFETY: no llegó a registrarse; nadie más lo usa.
            drop(unsafe { Box::from_raw(sender) });
            return None;
        }
        Some(Self { handle, sender })
    }
}

impl Drop for NetworkMonitor {
    fn drop(&mut self) {
        // SAFETY: CancelMibChangeNotify2 espera a que terminen los avisos en curso.
        unsafe {
            let _ = CancelMibChangeNotify2(self.handle);
            drop(Box::from_raw(self.sender));
        }
    }
}

/// ¿Hay alguna conexión de red local?
pub fn connected() -> bool {
    if_addrs::get_if_addrs().unwrap_or_default().iter().any(|i| {
        let ip = i.ip();
        !i.is_loopback() && ip.is_ipv4() && !i.is_link_local() && crate::security::is_local(ip)
    })
}
