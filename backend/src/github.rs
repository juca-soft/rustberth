//! Integração com o GitHub: validação de webhook e listagem de repositórios.
//! Fase 3: substituir o PAT por GitHub App (fluxo de manifest).

use anyhow::{bail, Result};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// Valida `X-Hub-Signature-256: sha256=<hex>` em tempo constante.
pub fn verify_signature(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(sig) = header.and_then(|h| h.strip_prefix("sha256=")) else { return false };
    let Ok(expected) = hex::decode(sig) else { return false };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac aceita qualquer chave");
    mac.update(body);
    mac.verify_slice(&expected).is_ok()
}

#[derive(Debug, Deserialize)]
pub struct PushEvent {
    #[serde(rename = "ref")]
    pub git_ref: String,
    pub after: String,
    pub deleted: Option<bool>,
    pub repository: PushRepo,
}

#[derive(Debug, Deserialize)]
pub struct PushRepo {
    pub full_name: String,
}

impl PushEvent {
    pub fn branch(&self) -> Option<&str> {
        self.git_ref.strip_prefix("refs/heads/")
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RepoSummary {
    pub full_name: String,
    pub clone_url: String,
    pub default_branch: String,
    pub private: bool,
    pub pushed_at: Option<String>,
}

pub async fn list_repos(http: &reqwest::Client, token: &str) -> Result<Vec<RepoSummary>> {
    let resp = http
        .get("https://api.github.com/user/repos?per_page=100&sort=pushed&affiliation=owner,collaborator,organization_member")
        .bearer_auth(token)
        .header("User-Agent", "rustberth")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !resp.status().is_success() {
        bail!("GitHub respondeu {}", resp.status());
    }
    Ok(resp.json().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assinatura() {
        // exemplo da documentação do GitHub
        let secret = "It's a Secret to Everybody";
        let body = b"Hello, World!";
        let sig = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(verify_signature(secret, body, Some(sig)));
        assert!(!verify_signature(secret, b"outro", Some(sig)));
        assert!(!verify_signature(secret, body, None));
    }
}
