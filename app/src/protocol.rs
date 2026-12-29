//! Protocolo v1: tramas `[tipo u8][longitud u32 BE][contenido]` sobre TLS.

use serde::{Deserialize, Serialize};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u32 = 1;
/// La lista de archivos más grande admitida viaja en una sola trama de control.
const MAX_CONTROL: u32 = 32 * 1024 * 1024;
pub const MAX_DATA: u32 = 4 * 1024 * 1024;

pub const PLAN_SKIP: i64 = -1;
pub const PLAN_DONE: i64 = -2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileMeta {
    /// Ruta relativa con `/`, por ejemplo `Fotos/2024/a.jpg`.
    pub path: String,
    pub size: u64,
    /// Milisegundos desde 1970.
    pub modified: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub v: u32,
    pub transfer_id: String,
    pub name: String,
    pub user: String,
    pub files: Vec<FileMeta>,
    pub dirs: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Control {
    Offer(Offer),
    /// `plan[i]`: posición inicial del archivo i, `PLAN_SKIP` o `PLAN_DONE`.
    Answer { accepted: bool, reason: Option<String>, plan: Vec<i64> },
    FileStart { index: usize, offset: u64 },
    FileEnd { index: usize, sha256: String },
    /// El emisor no puede leer el archivo; el receptor descarta lo recibido.
    FileAbort { index: usize, error: String },
    FileResult { index: usize, ok: bool, error: Option<String> },
    Pause,
    Resume,
    Cancel,
    Finish,
    Ping,
}

#[derive(Debug)]
pub enum Frame {
    Control(Control),
    Data(Vec<u8>),
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, frame: &Frame) -> io::Result<()> {
    let json;
    let (kind, body): (u8, &[u8]) = match frame {
        Frame::Control(c) => {
            json = serde_json::to_vec(c)?;
            (1, &json)
        }
        Frame::Data(d) => (2, d),
    };
    let mut head = [kind, 0, 0, 0, 0];
    head[1..].copy_from_slice(&(body.len() as u32).to_be_bytes());
    w.write_all(&head).await?;
    w.write_all(body).await
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<Frame> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head).await?;
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]);
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    match head[0] {
        1 if len <= MAX_CONTROL => {
            // Crece según llega: anunciar una longitud enorme no reserva memoria.
            let mut body = Vec::with_capacity(len.min(64 * 1024) as usize);
            let got = (&mut *r).take(len as u64).read_to_end(&mut body).await?;
            if got != len as usize {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            serde_json::from_slice(&body)
                .map(Frame::Control)
                .map_err(|_| bad("mensaje no válido"))
        }
        2 if len <= MAX_DATA => {
            let mut body = vec![0u8; len as usize];
            r.read_exact(&mut body).await?;
            Ok(Frame::Data(body))
        }
        _ => Err(bad("trama no válida")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_round_trip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, &Frame::Control(Control::FileStart { index: 3, offset: 9 })).await.unwrap();
        write_frame(&mut buf, &Frame::Data(vec![1, 2, 3])).await.unwrap();
        let mut r = &buf[..];
        assert!(matches!(
            read_frame(&mut r).await.unwrap(),
            Frame::Control(Control::FileStart { index: 3, offset: 9 })
        ));
        assert!(matches!(read_frame(&mut r).await.unwrap(), Frame::Data(d) if d == [1, 2, 3]));
    }

    #[tokio::test]
    async fn oversized_and_unknown_frames_are_refused() {
        for raw in [[2u8, 0xff, 0xff, 0xff, 0xff], [1, 0xff, 0xff, 0xff, 0xff], [9, 0, 0, 0, 1]] {
            assert!(read_frame(&mut &raw[..]).await.is_err());
        }
    }
}
