//! Criptografia das env vars em repouso (ChaCha20-Poly1305).
//! A chave fica em `<data_dir>/master.key`, fora do banco.

use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    ChaCha20Poly1305, Key, Nonce,
};
use std::path::Path;

#[derive(Clone)]
pub struct SecretBox {
    cipher: ChaCha20Poly1305,
}

impl SecretBox {
    /// Lê a chave, ou cria uma nova se não existir.
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let key_bytes = if path.exists() {
            let raw = std::fs::read_to_string(path).context("lendo master.key")?;
            B64.decode(raw.trim()).context("master.key inválida")?
        } else {
            let key = ChaCha20Poly1305::generate_key(&mut OsRng);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, B64.encode(key))?;
            restrict_permissions(path);
            key.to_vec()
        };
        if key_bytes.len() != 32 {
            return Err(anyhow!("master.key precisa ter 32 bytes"));
        }
        Ok(Self { cipher: ChaCha20Poly1305::new(Key::from_slice(&key_bytes)) })
    }

    pub fn encrypt(&self, plain: &str) -> Result<String> {
        let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
        let ct = self
            .cipher
            .encrypt(&nonce, plain.as_bytes())
            .map_err(|_| anyhow!("falha ao criptografar"))?;
        let mut out = nonce.to_vec();
        out.extend(ct);
        Ok(B64.encode(out))
    }

    pub fn decrypt(&self, enc: &str) -> Result<String> {
        let raw = B64.decode(enc)?;
        if raw.len() < 12 {
            return Err(anyhow!("valor criptografado curto demais"));
        }
        let (nonce, ct) = raw.split_at(12);
        let pt = self
            .cipher
            .decrypt(Nonce::from_slice(nonce), ct)
            .map_err(|_| anyhow!("falha ao descriptografar (master.key trocada?)"))?;
        Ok(String::from_utf8(pt)?)
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(windows)]
fn restrict_permissions(_path: &Path) {
    // TODO(fase 2): ACL restrita ao usuário do RustBerth (icacls /inheritance:r /grant:r <user>:F)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("rb-test-{}", uuid::Uuid::new_v4()));
        let sb = SecretBox::load_or_create(&dir.join("master.key")).unwrap();
        let enc = sb.encrypt("segredo").unwrap();
        assert_eq!(sb.decrypt(&enc).unwrap(), "segredo");
        let _ = std::fs::remove_dir_all(dir);
    }
}
