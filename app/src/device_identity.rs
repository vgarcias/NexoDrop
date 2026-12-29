//! Identidad del equipo: un certificado propio creado en el primer inicio.
//! El identificador es la huella SHA-256 del certificado, así que nadie puede
//! hacerse pasar por otro equipo sin su clave privada.

use crate::integrity::sha256_hex;
use std::{io, path::Path};

pub struct Identity {
    pub id: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> io::Result<Self> {
        let (cert_path, key_path) = (dir.join("identity.crt"), dir.join("identity.key"));
        if let (Ok(cert), Ok(key)) = (std::fs::read(&cert_path), std::fs::read(&key_path)) {
            if !cert.is_empty() && !key.is_empty() {
                return Ok(Self::from_parts(cert, key));
            }
        }
        let made = rcgen::generate_simple_self_signed(vec!["nexodrop.local".into()])
            .map_err(io::Error::other)?;
        let me = Self::from_parts(made.cert.der().to_vec(), made.signing_key.serialize_der());
        std::fs::create_dir_all(dir)?;
        std::fs::write(&key_path, &me.key_der)?;
        std::fs::write(&cert_path, &me.cert_der)?;
        Ok(me)
    }

    fn from_parts(cert_der: Vec<u8>, key_der: Vec<u8>) -> Self {
        Self { id: sha256_hex(&cert_der), cert_der, key_der }
    }
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Mi equipo".into())
}

pub fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

/// Un nombre que llega de la red se muestra en pantalla: sin caracteres de
/// control ni marcas de dirección que puedan falsear lo que se lee.
pub fn clean_name(name: &str, fallback: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(48)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() { fallback.into() } else { clean.into() }
}
