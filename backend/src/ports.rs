//! Alocação de portas internas (127.0.0.1).

use anyhow::{bail, Result};
use sqlx::SqlitePool;

/// Menor porta livre da faixa que não esteja no banco nem em uso no sistema.
pub async fn allocate(db: &SqlitePool, range: (u16, u16)) -> Result<u16> {
    let used = crate::repo::used_ports(db).await?;
    for port in range.0..=range.1 {
        if used.contains(&(port as i64)) {
            continue;
        }
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return Ok(port);
        }
    }
    bail!("nenhuma porta livre entre {} e {}", range.0, range.1)
}
