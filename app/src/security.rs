//! TLS 1.3 con certificado en ambos extremos y reglas de quién puede conectar.

use crate::{device_identity::Identity, integrity::sha256_hex};
use rustls::{
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{ring, verify_tls13_signature, CryptoProvider},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, Error, ServerConfig,
    SignatureScheme,
};
use std::{net::IpAddr, sync::Arc};

/// `expected`: huella exigida. El emisor siempre sabe a quién llama; el
/// receptor acepta cualquier certificado porque decide la persona, pero la
/// firma demuestra que el otro extremo tiene la clave de esa huella.
#[derive(Debug)]
struct Fingerprint {
    expected: Option<String>,
    provider: Arc<CryptoProvider>,
}

impl Fingerprint {
    fn check(&self, cert: &CertificateDer<'_>) -> Result<(), Error> {
        match &self.expected {
            Some(id) if *id != sha256_hex(cert) => Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            )),
            _ => Ok(()),
        }
    }

    fn signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

const ONLY_TLS13: Error = Error::PeerIncompatible(rustls::PeerIncompatible::Tls12NotOffered);

impl ServerCertVerifier for Fingerprint {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        self.check(cert).map(|_| ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(ONLY_TLS13)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ClientCertVerifier for Fingerprint {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        self.check(cert).map(|_| ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(ONLY_TLS13)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.signature(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

// `ring` no trae claves poscuánticas y rustls lo marca como obsoleto. La
// alternativa exige compilar C en cada equipo de desarrollo; para una sesión
// efímera dentro de la red local no compensa.
#[allow(deprecated)]
fn verifier(expected: Option<String>) -> Arc<Fingerprint> {
    Arc::new(Fingerprint { expected, provider: Arc::new(ring::default_provider()) })
}

pub fn server_config(me: &Identity) -> Result<Arc<ServerConfig>, Error> {
    let v = verifier(None);
    let mut cfg = ServerConfig::builder_with_provider(v.provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_client_cert_verifier(v)
        .with_single_cert(
            vec![CertificateDer::from(me.cert_der.clone())],
            PrivatePkcs8KeyDer::from(me.key_der.clone()).into(),
        )?;
    cfg.send_tls13_tickets = 0;
    Ok(Arc::new(cfg))
}

pub fn client_config(me: &Identity, expected_id: &str) -> Result<Arc<ClientConfig>, Error> {
    let v = verifier(Some(expected_id.into()));
    let mut cfg = ClientConfig::builder_with_provider(v.provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(v)
        .with_client_auth_cert(
            vec![CertificateDer::from(me.cert_der.clone())],
            PrivatePkcs8KeyDer::from(me.key_der.clone()).into(),
        )?;
    cfg.resumption = rustls::client::Resumption::disabled();
    Ok(Arc::new(cfg))
}

/// Código de 6 cifras propio de esta sesión TLS. Con un intermediario habría
/// dos sesiones y las pantallas mostrarían códigos distintos.
pub fn format_code(material: [u8; 4]) -> String {
    let n = u32::from_be_bytes(material) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// Solo direcciones de red local: nunca se habla con Internet.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local() || v4.is_loopback(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local(IpAddr::V4(v4)),
            None => {
                v6.is_loopback()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_addresses() {
        for ok in ["192.168.1.4", "10.0.0.9", "172.20.3.3", "169.254.7.7", "127.0.0.1", "fe80::1"] {
            assert!(is_local(ok.parse().unwrap()), "{ok}");
        }
        for bad in ["8.8.8.8", "172.32.0.1", "2001:4860:4860::8888", "::ffff:1.1.1.1"] {
            assert!(!is_local(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn code_keeps_zeros() {
        assert_eq!(format_code([0, 0, 0, 7]), "000 007");
    }
}
