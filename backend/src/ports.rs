//! Alocação de portas internas (127.0.0.1).
//!
//! Regra: cada projeto tem uma porta fixa, a menor livre da faixa. Cada preview aberto tem a
//! sua, e cada versão de container sobe numa porta nova antes de o tráfego virar para ela.

use anyhow::{bail, Result};
use sqlx::SqlitePool;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

/// Portas entregues que ainda não estão no banco (deploy em andamento).
#[derive(Clone, Default)]
pub struct PortPool {
    reserved: Arc<Mutex<HashSet<u16>>>,
}

/// Reserva: volta para a faixa ao sair de escopo. Até lá a porta precisa estar no banco ou em uso.
pub struct Reservation {
    pub port: u16,
    pool: PortPool,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.pool.reserved.lock().unwrap().remove(&self.port);
    }
}

impl PortPool {
    /// Menor porta livre da faixa que não esteja no banco, reservada nem em uso no sistema.
    pub async fn reserve(&self, db: &SqlitePool, range: (u16, u16)) -> Result<Reservation> {
        let used = crate::repo::used_ports(db).await?;
        let mut reserved = self.reserved.lock().unwrap();
        for port in range.0..=range.1 {
            if used.contains(&(port as i64)) || reserved.contains(&port) {
                continue;
            }
            if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
                reserved.insert(port);
                return Ok(Reservation { port, pool: self.clone() });
            }
        }
        bail!("nenhuma porta livre entre {} e {} (aumente port_range no rustberth.toml)", range.0, range.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reserva_nao_repete_e_volta() {
        let dir = std::env::temp_dir().join(format!("rb-ports-{}", uuid::Uuid::new_v4()));
        let db = crate::db::connect(&dir.join("t.db")).await.unwrap();
        let pool = PortPool::default();
        let a = pool.reserve(&db, (28110, 28113)).await.unwrap();
        let b = pool.reserve(&db, (28110, 28113)).await.unwrap();
        assert_ne!(a.port, b.port);
        let first = a.port;
        drop(a);
        assert_eq!(pool.reserve(&db, (28110, 28113)).await.unwrap().port, first);
        let _ = std::fs::remove_dir_all(dir);
    }
}
