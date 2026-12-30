//! Automação do Cloudflare Tunnel (ingress) e DNS (CNAME).
//! Requer túnel gerenciado remotamente (criado no painel Zero Trust).

use crate::config::CloudflareConfig;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

const API: &str = "https://api.cloudflare.com/client/v4";

#[derive(Clone)]
pub struct Cloudflare {
    cfg: CloudflareConfig,
    http: reqwest::Client,
    /// O ingress é lido, alterado e gravado inteiro: uma mudança por vez.
    ingress: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl Cloudflare {
    pub fn new(cfg: CloudflareConfig, http: reqwest::Client) -> Self {
        Self { cfg, http, ingress: Default::default() }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut req = self.http.request(method, format!("{API}{path}")).bearer_auth(&self.cfg.api_token);
        if let Some(b) = body {
            req = req.json(&b);
        }
        let v: Value = req.send().await?.json().await.context("resposta inválida da Cloudflare")?;
        if v.get("success").and_then(|s| s.as_bool()) != Some(true) {
            bail!("Cloudflare API: {}", v.get("errors").cloned().unwrap_or(Value::Null));
        }
        Ok(v["result"].clone())
    }

    fn tunnel_cname(&self) -> String {
        format!("{}.cfargotunnel.com", self.cfg.tunnel_id)
    }

    async fn get_ingress(&self) -> Result<(Value, Vec<Value>)> {
        let path = format!("/accounts/{}/cfd_tunnel/{}/configurations", self.cfg.account_id, self.cfg.tunnel_id);
        let result = self.call(reqwest::Method::GET, &path, None).await?;
        let config = result.get("config").cloned().unwrap_or_else(|| json!({}));
        let ingress = config.get("ingress").and_then(|i| i.as_array()).cloned().unwrap_or_default();
        Ok((config, ingress))
    }

    async fn put_ingress(&self, mut config: Value, ingress: Vec<Value>) -> Result<()> {
        config["ingress"] = Value::Array(normalize(ingress));
        let path = format!("/accounts/{}/cfd_tunnel/{}/configurations", self.cfg.account_id, self.cfg.tunnel_id);
        self.call(reqwest::Method::PUT, &path, Some(json!({ "config": config }))).await?;
        Ok(())
    }

    async fn zone_id_for(&self, hostname: &str) -> Result<String> {
        // tenta app.cliente.com.br → cliente.com.br → com.br
        let labels: Vec<&str> = hostname.split('.').collect();
        for i in 0..labels.len().saturating_sub(1) {
            let candidate = labels[i..].join(".");
            let r = self
                .call(reqwest::Method::GET, &format!("/zones?name={candidate}"), None)
                .await?;
            if let Some(id) = r.as_array().and_then(|a| a.first()).and_then(|z| z["id"].as_str()) {
                return Ok(id.to_string());
            }
        }
        bail!("nenhuma zona da conta corresponde a {hostname}")
    }

    /// Aponta `hostname` para `127.0.0.1:<port>` (ingress + CNAME).
    pub async fn publish(&self, hostname: &str, port: u16) -> Result<()> {
        let _one = self.ingress.lock().await;
        let (config, mut ingress) = self.get_ingress().await?;
        let service = format!("http://127.0.0.1:{port}");
        ingress.retain(|r| r.get("hostname").and_then(|h| h.as_str()) != Some(hostname));
        ingress.insert(0, json!({ "hostname": hostname, "service": service }));
        self.put_ingress(config, ingress).await?;

        let zone = self.zone_id_for(hostname).await?;
        let existing = self
            .call(reqwest::Method::GET, &format!("/zones/{zone}/dns_records?type=CNAME&name={hostname}"), None)
            .await?;
        let record = json!({
            "type": "CNAME", "name": hostname, "content": self.tunnel_cname(),
            "proxied": true, "comment": "gerenciado pelo RustBerth"
        });
        match existing.as_array().and_then(|a| a.first()).and_then(|r| r["id"].as_str()) {
            Some(id) => {
                self.call(reqwest::Method::PUT, &format!("/zones/{zone}/dns_records/{id}"), Some(record)).await?;
            }
            None => {
                self.call(reqwest::Method::POST, &format!("/zones/{zone}/dns_records"), Some(record)).await?;
            }
        }
        Ok(())
    }

    /// Remove a regra de ingress e o CNAME (só se o CNAME apontar para este túnel).
    pub async fn unpublish(&self, hostname: &str) -> Result<()> {
        let _one = self.ingress.lock().await;
        let (config, mut ingress) = self.get_ingress().await?;
        ingress.retain(|r| r.get("hostname").and_then(|h| h.as_str()) != Some(hostname));
        self.put_ingress(config, ingress).await?;

        let zone = self.zone_id_for(hostname).await?;
        let existing = self
            .call(reqwest::Method::GET, &format!("/zones/{zone}/dns_records?type=CNAME&name={hostname}"), None)
            .await?;
        if let Some(rec) = existing.as_array().and_then(|a| a.first()) {
            if rec["content"].as_str() == Some(&self.tunnel_cname()) {
                let id = rec["id"].as_str().unwrap_or_default();
                self.call(reqwest::Method::DELETE, &format!("/zones/{zone}/dns_records/{id}"), None).await?;
            }
        }
        Ok(())
    }
}

/// Garante exatamente uma regra catch-all `http_status:404`, sempre no final.
fn normalize(mut ingress: Vec<Value>) -> Vec<Value> {
    ingress.retain(|r| r.get("hostname").is_some());
    ingress.push(json!({ "service": "http_status:404" }));
    ingress
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catch_all_fica_no_fim() {
        let v = normalize(vec![
            json!({"service": "http_status:404"}),
            json!({"hostname": "a.x.com", "service": "http://127.0.0.1:1"}),
        ]);
        assert_eq!(v.len(), 2);
        assert_eq!(v[1]["service"], "http_status:404");
    }
}
