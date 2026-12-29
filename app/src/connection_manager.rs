//! Conexiones directas TCP + TLS y el canal de tramas que usa el motor.

use crate::{
    device_identity::Identity,
    integrity::sha256_hex,
    protocol::{read_frame, write_frame, Control, Frame},
    security,
};
use rustls::pki_types::{CertificateDer, ServerName};
use std::{io, net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufWriter},
    net::TcpStream,
    sync::mpsc,
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, TlsConnector};

const CONNECT: Duration = Duration::from_secs(5);
const HANDSHAKE: Duration = Duration::from_secs(8);
/// Cada lado envía al menos un latido cada 4 s; sin nada en 25 s, se ha cortado.
const HEARTBEAT: Duration = Duration::from_secs(4);
const SILENCE: Duration = Duration::from_secs(25);
/// Tramas en cola por sentido: limita la memoria y frena al más rápido.
const QUEUE: usize = 4;

pub struct Link {
    pub tx: mpsc::Sender<Frame>,
    pub rx: mpsc::Receiver<io::Result<Frame>>,
    pub peer_id: String,
    pub code: String,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

impl Link {
    fn new<S>(stream: S, peer_id: String, code: String) -> Self
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (mut r, w) = tokio::io::split(stream);
        let (in_tx, rx) = mpsc::channel(QUEUE);
        let (tx, mut out_rx) = mpsc::channel::<Frame>(QUEUE);
        let reader = tokio::spawn(async move {
            loop {
                let got = match timeout(SILENCE, read_frame(&mut r)).await {
                    Ok(Ok(Frame::Control(Control::Ping))) => continue,
                    Ok(got) => got,
                    Err(_) => Err(io::ErrorKind::TimedOut.into()),
                };
                let ended = got.is_err();
                if in_tx.send(got).await.is_err() || ended {
                    break;
                }
            }
        });
        let writer = tokio::spawn(async move {
            let mut w = BufWriter::with_capacity(64 * 1024, w);
            loop {
                let frame = match timeout(HEARTBEAT, out_rx.recv()).await {
                    Ok(Some(f)) => f,
                    Ok(None) => break,
                    Err(_) => Frame::Control(Control::Ping),
                };
                let sent = async {
                    write_frame(&mut w, &frame).await?;
                    if out_rx.is_empty() { w.flush().await } else { Ok(()) }
                };
                if !matches!(timeout(SILENCE * 2, sent).await, Ok(Ok(()))) {
                    break;
                }
            }
            let _ = timeout(Duration::from_secs(2), w.shutdown()).await;
        });
        Self { tx, rx, peer_id, code, reader, writer }
    }

    pub async fn send(&self, c: Control) -> io::Result<()> {
        self.tx.send(Frame::Control(c)).await.map_err(|_| io::ErrorKind::BrokenPipe.into())
    }

    /// Entrega lo pendiente y espera a que el otro lado cierre. Cerrar antes de
    /// leer lo que aún llega haría que Windows descartara el último mensaje.
    pub async fn close(mut self) {
        self.tx = mpsc::channel(1).0;
        let _ = timeout(Duration::from_secs(3), async {
            while let Some(Ok(_)) = self.rx.recv().await {}
            let _ = (&mut self.writer).await;
        })
        .await;
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reader.abort();
        self.writer.abort();
    }
}

pub enum DialError {
    /// Nadie responde: firewall, aislamiento del router o equipo apagado.
    NoAnswer,
    /// El equipo responde pero NexoDrop no está escuchando.
    Refused,
    /// El certificado no es el del equipo anunciado.
    WrongIdentity,
    Other(String),
}

/// Prueba todas las direcciones del equipo a la vez y se queda con la primera.
pub async fn dial(me: &Identity, peer_id: &str, addrs: Vec<SocketAddr>) -> Result<Link, DialError> {
    let mut tries = JoinSet::new();
    for a in addrs.into_iter().filter(|a| security::is_local(a.ip())) {
        tries.spawn(async move { timeout(CONNECT, TcpStream::connect(a)).await });
    }
    let mut refused = false;
    let tcp = loop {
        match tries.join_next().await {
            Some(Ok(Ok(Ok(s)))) => break s,
            Some(Ok(Ok(Err(e)))) => refused |= e.kind() == io::ErrorKind::ConnectionRefused,
            Some(_) => {}
            None if refused => return Err(DialError::Refused),
            None => return Err(DialError::NoAnswer),
        }
    };
    drop(tries);
    let other = |e: &dyn std::fmt::Display| DialError::Other(e.to_string());
    let _ = tcp.set_nodelay(true);
    let cfg = security::client_config(me, peer_id).map_err(|e| other(&e))?;
    let name = ServerName::try_from("nexodrop.local").expect("nombre fijo válido");
    let tls = match timeout(HANDSHAKE, TlsConnector::from(cfg).connect(name, tcp)).await {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => {
            let identity = e
                .get_ref()
                .and_then(|i| i.downcast_ref::<rustls::Error>())
                .is_some_and(|e| matches!(e, rustls::Error::InvalidCertificate(_)));
            return Err(if identity { DialError::WrongIdentity } else { other(&e) });
        }
        Err(_) => return Err(DialError::NoAnswer),
    };
    let code = code_of(|out| tls.get_ref().1.export_keying_material(out, LABEL, None).map(|_| ()))
        .map_err(|e| other(&e))?;
    Ok(Link::new(tls, peer_id.into(), code))
}

pub async fn accept(acceptor: TlsAcceptor, tcp: TcpStream) -> io::Result<Link> {
    let _ = tcp.set_nodelay(true);
    let tls = timeout(HANDSHAKE, acceptor.accept(tcp)).await??;
    let conn = tls.get_ref().1;
    let cert: &CertificateDer = conn
        .peer_certificates()
        .and_then(|c| c.first())
        .ok_or_else(|| io::Error::other("sin certificado"))?;
    let peer_id = sha256_hex(cert);
    let code = code_of(|out| conn.export_keying_material(out, LABEL, None).map(|_| ())).map_err(io::Error::other)?;
    Ok(Link::new(tls, peer_id, code))
}

const LABEL: &[u8] = b"EXPORTER-nexodrop-code-v1";

fn code_of(export: impl FnOnce(&mut [u8; 4]) -> Result<(), rustls::Error>) -> Result<String, rustls::Error> {
    let mut out = [0u8; 4];
    export(&mut out)?;
    Ok(security::format_code(out))
}
