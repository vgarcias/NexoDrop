//! SHA-256: integridad de archivos y huellas de certificados.

use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt};

#[derive(Default)]
pub struct Hasher(Sha256);

impl Hasher {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    pub fn finish(self) -> String {
        hex(&self.0.finalize())
    }

    /// Añade los primeros `len` bytes de un archivo que se está reanudando.
    pub async fn update_from<R: AsyncRead + Unpin>(
        &mut self,
        reader: &mut R,
        mut len: u64,
    ) -> std::io::Result<()> {
        let mut buf = vec![0u8; 256 * 1024];
        while len > 0 {
            let want = buf.len().min(len as usize);
            let n = reader.read(&mut buf[..want]).await?;
            if n == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            self.update(&buf[..n]);
            len -= n as u64;
        }
        Ok(())
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[tokio::test]
    async fn prefix_plus_rest_equals_whole() {
        let data = vec![7u8; 700_000];
        let mut h = Hasher::default();
        h.update_from(&mut &data[..], 600_000).await.unwrap();
        h.update(&data[600_000..]);
        assert_eq!(h.finish(), sha256_hex(&data));
    }
}
