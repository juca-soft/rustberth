//! `rustberth backup`: configuração, banco, chave e, se a pessoa quiser, os projetos num .tar.gz.
//!
//! O arquivo tem a chave que abre os segredos, então só o serviço e o administrador o leem.

use super::{local, table, Cx, Reply};
use crate::{config::Config, helper, svc, system, updates};
use anyhow::{bail, Context, Result};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub created_at: String,
    pub projects: bool,
}

#[derive(Debug, Serialize)]
pub struct Created {
    pub file: PathBuf,
    pub size: u64,
}

const PREFIX: &str = "rustberth-backup-";

fn folder(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("backups")
}

/// Roda com a conta do serviço.
pub async fn create(cfg: &Config, config_path: &Path, projects: bool) -> Result<Created> {
    let db = helper::backup(cfg).await?;
    let (cfg, config_path) = (cfg.clone(), config_path.to_path_buf());
    let r = tokio::task::spawn_blocking({
        let db = db.clone();
        move || pack(&cfg, &config_path, &db, projects)
    })
    .await?;
    // a cópia solta era só para entrar no pacote
    let _ = helper::patient(|| std::fs::remove_file(&db));
    r
}

fn pack(cfg: &Config, config_path: &Path, db: &Path, projects: bool) -> Result<Created> {
    // um backup nunca sai por cima de outro: no mesmo segundo, espera o próximo. A restauração cria
    // uma cópia de segurança, que substituiria o arquivo que a pessoa pediu para restaurar
    let (now, file) = loop {
        let now = chrono::Local::now();
        let file = folder(cfg).join(format!("{PREFIX}{}.tar.gz", now.format("%Y%m%d-%H%M%S")));
        if !file.exists() {
            break (now, file);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let tmp = file.with_extension("parcial");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut tar = tar::Builder::new(GzEncoder::new(o.open(&tmp)?, Compression::default()));
    tar.follow_symlinks(false);
    let done = (|| -> Result<()> {
        let manifest = serde_json::to_vec(&Manifest { version: updates::CURRENT.into(), created_at: now.to_rfc3339(), projects })?;
        let mut h = tar::Header::new_gnu();
        h.set_size(manifest.len() as u64);
        h.set_mode(0o600);
        h.set_cksum();
        tar.append_data(&mut h, "manifest.json", manifest.as_slice())?;
        tar.append_path_with_name(config_path, "rustberth.toml")?;
        tar.append_path_with_name(db, "rustberth.db")?;
        tar.append_path_with_name(cfg.master_key_path(), "master.key")?;
        if projects {
            for p in std::fs::read_dir(cfg.data_dir.join("projects")).into_iter().flatten().flatten() {
                for item in std::fs::read_dir(p.path())?.flatten().filter(|i| i.file_name() != "logs") {
                    let name = Path::new("projects").join(p.file_name()).join(item.file_name());
                    if item.file_type()?.is_dir() {
                        tar.append_dir_all(name, item.path())?;
                    } else {
                        tar.append_path_with_name(item.path(), name)?;
                    }
                }
            }
        }
        tar.into_inner()?.finish()?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.context("montando o backup"));
    }
    helper::patient(|| std::fs::rename(&tmp, &file))?;
    Ok(Created { size: std::fs::metadata(&file)?.len(), file })
}

/// Do mais novo ao mais velho.
fn existing(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PREFIX) && n.to_string_lossy().ends_with(".tar.gz")))
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all
}

fn prune(dir: &Path, keep: usize) {
    for old in existing(dir).into_iter().skip(keep.max(1)) {
        let _ = std::fs::remove_file(old);
    }
}

/// Backup diário, enquanto o serviço roda.
pub async fn daily(db: sqlx::SqlitePool, cfg: std::sync::Arc<Config>, config_path: PathBuf) {
    loop {
        tokio::time::sleep(Duration::from_secs(if cfg!(debug_assertions) { 30 } else { 600 })).await;
        let Ok(s) = crate::settings::load(&db, &cfg).await else { continue };
        let newest = existing(&folder(&cfg)).first().and_then(|p| p.metadata().ok()?.modified().ok()?.elapsed().ok());
        if s.auto_backup && newest.is_none_or(|a| a > Duration::from_secs(24 * 3600)) {
            match create(&cfg, &config_path, false).await {
                Ok(b) => tracing::info!("backup diário em {}", b.file.display()),
                Err(e) => tracing::warn!(error = %format!("{e:#}"), "o backup diário falhou"),
            }
            prune(&folder(&cfg), s.backup_keep as usize);
        }
    }
}

pub async fn create_cmd(cx: &Cx, projects: bool, output: Option<&Path>) -> Result<Reply> {
    cx.cfg()?;
    if let Some(o) = output {
        if o.exists() {
            bail!("{} já existe", o.display());
        }
    }
    let args: &[&str] = if projects { &["backup", "--projects"] } else { &["backup"] };
    let v = local::call(&cx.config_path, args, local::Input::Nothing).await?;
    let made = PathBuf::from(v["file"].as_str().context("resposta sem arquivo")?);
    let file = match output {
        Some(o) => {
            let mut from = std::fs::File::open(&made)?;
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            std::io::copy(&mut from, &mut opts.open(o).with_context(|| format!("criando {}", o.display()))?)?;
            let _ = std::fs::remove_file(&made);
            o.to_path_buf()
        }
        None => made,
    };
    let size = v["size"].as_u64().unwrap_or(0);
    let text = format!("✓ backup em {} ({})\n  Guarde em lugar seguro: ele tem a chave dos segredos.", file.display(), super::size(size));
    Ok(Reply::new(json!({ "file": file, "size": size }), text))
}

pub async fn list_cmd(cx: &Cx) -> Result<Reply> {
    let dir = folder(&cx.cfg()?);
    let mut list = vec![];
    for p in existing(&dir) {
        let m = manifest(&p).ok();
        list.push(json!({ "file": p, "size": p.metadata().map_or(0, |m| m.len()), "version": m.as_ref().map(|m| &m.version), "created_at": m.as_ref().map(|m| &m.created_at), "projects": m.as_ref().map(|m| m.projects) }));
    }
    let rows: Vec<Vec<String>> = list
        .iter()
        .map(|b| {
            let s = |k: &str| b[k].as_str().unwrap_or("?").to_string();
            vec![super::when(&s("created_at")), s("version"), super::size(b["size"].as_u64().unwrap_or(0)), if b["projects"] == true { "com projetos" } else { "só configuração" }.into(), s("file")]
        })
        .collect();
    let text = if rows.is_empty() { format!("nenhum backup em {}", dir.display()) } else { table(&rows) };
    Ok(Reply::new(Value::Array(list), text))
}

fn manifest(file: &Path) -> Result<Manifest> {
    let mut tar = tar::Archive::new(GzDecoder::new(std::fs::File::open(file).with_context(|| format!("abrindo {}", file.display()))?));
    let first = tar.entries()?.next().context("arquivo vazio")?.context("este arquivo não é um backup do RustBerth")?;
    if first.path()?.as_ref() != Path::new("manifest.json") {
        bail!("este arquivo não é um backup do RustBerth");
    }
    serde_json::from_reader(first.take(64 * 1024)).context("este arquivo não é um backup do RustBerth")
}

fn config_inside(file: &Path) -> Result<String> {
    let mut tar = tar::Archive::new(GzDecoder::new(std::fs::File::open(file)?));
    for e in tar.entries()? {
        let e = e?;
        if e.path()?.as_ref() == Path::new("rustberth.toml") {
            let mut s = String::new();
            e.take(1024 * 1024).read_to_string(&mut s)?;
            return Ok(s);
        }
    }
    bail!("o backup não tem o rustberth.toml")
}

/// O toml do backup, menos o que decide o que o root executa ou onde ele escreve: a pasta de
/// backups é do serviço, então o arquivo não é confiável para isso.
fn merge_config(current: &str, backup: &str) -> Result<String> {
    use toml_edit::DocumentMut;
    let now: DocumentMut = current.parse().context("rustberth.toml atual inválido")?;
    let mut new: DocumentMut = backup.parse().context("rustberth.toml do backup inválido")?;
    for key in ["data_dir", "container", "update"] {
        new.remove(key);
        if let Some(v) = now.get(key) {
            new[key] = v.clone();
        }
    }
    let text = new.to_string();
    super::settings::check(&toml::from_str(&text).context("o rustberth.toml do backup não serve nesta versão")?)?;
    Ok(text)
}

pub async fn restore_cmd(cx: &Cx, file: &Path) -> Result<Reply> {
    helper::need_admin("backup restore")?;
    let cfg = cx.cfg()?;
    let m = manifest(file)?;
    if updates::is_newer(&m.version, updates::CURRENT) {
        bail!("o backup é da versão {}, mais nova que a instalada ({}). Atualize antes", m.version, updates::CURRENT);
    }
    let current = std::fs::read_to_string(&cx.config_path)?;
    let merged = merge_config(&current, &config_inside(file)?)?;
    cx.confirm(&format!(
        "Restaurar o backup de {}: usuários, variáveis, domínios e configuração voltam a ser os daquele momento{}. \
         O serviço para durante a troca, e o estado de agora é guardado antes.",
        super::when(&m.created_at),
        if m.projects { ", e os arquivos dos projetos são trocados" } else { "" }
    ))?;

    // projetos junto só se forem trocados: a volta precisa cobrir o mesmo que a ida
    let safety_args: &[&str] = if m.projects { &["backup", "--projects"] } else { &["backup"] };
    let safety = local::call(&cx.config_path, safety_args, local::Input::Nothing).await.context("guardando o estado de agora")?;
    let safety = PathBuf::from(safety["file"].as_str().context("resposta sem arquivo")?);
    let service = svc::state();
    let was_up = service.active;
    if was_up {
        tokio::task::spawn_blocking(|| svc::control(svc::Action::Stop)).await??;
    } else if system::panel_version(&cfg.local_url()).is_some() {
        bail!("o RustBerth está rodando fora do serviço. Encerre-o e tente de novo");
    }
    let apply = async |file: &Path, toml: &str| -> Result<()> {
        local::call(&cx.config_path, &["restore"], local::Input::File(file.into())).await?;
        super::settings::write_config(&cx.config_path, toml)?;
        if was_up {
            tokio::task::spawn_blocking(|| svc::control(svc::Action::Start)).await??;
            let c = Config::load(&cx.config_path)?;
            if !helper::healthy(&c, updates::CURRENT, Duration::from_secs(60)).await {
                bail!("o painel não respondeu depois da restauração");
            }
        }
        Ok(())
    };
    if let Err(e) = apply(file, &merged).await {
        if was_up {
            let _ = tokio::task::spawn_blocking(|| svc::control(svc::Action::Stop)).await;
        }
        return match apply(&safety, &current).await {
            Ok(()) => Err(e.context("a restauração falhou e o estado anterior voltou")),
            Err(back) => bail!("a restauração falhou ({e:#}) e também não consegui voltar ({back:#}). O estado anterior está em {}", safety.display()),
        };
    }
    let text = format!("✓ backup de {} restaurado\n  O estado anterior ficou em {}", super::when(&m.created_at), safety.display());
    Ok(Reply::new(json!({ "ok": true, "previous": safety }), text))
}

/// Lado da conta do serviço, com ele parado: troca banco, chave e projetos.
pub fn unpack(cfg: &Config, from: impl Read) -> Result<()> {
    let tmp = cfg.data_dir.join(format!(".restaurando-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp)?;
    let r = (|| -> Result<()> {
        let mut tar = tar::Archive::new(GzDecoder::new(from));
        tar.set_preserve_permissions(true);
        for e in tar.entries()? {
            let mut e = e?;
            let path = e.path()?.into_owned();
            let known = path == Path::new("rustberth.db") || path == Path::new("master.key") || path.starts_with("projects");
            // o unpack_in recusa caminho que sai da pasta, inclusive por link
            if known && !e.unpack_in(&tmp)? {
                bail!("o backup tem um caminho inválido: {}", path.display());
            }
        }
        let (db, key) = (tmp.join("rustberth.db"), tmp.join("master.key"));
        if !db.is_file() || !key.is_file() {
            bail!("o backup está incompleto");
        }
        // abre antes de trocar: um banco ou chave estragado não substitui o que funciona
        crate::crypto::SecretBox::load_or_create(&key)?;
        for p in std::fs::read_dir(tmp.join("projects")).into_iter().flatten().flatten() {
            let dest = cfg.data_dir.join("projects").join(p.file_name());
            std::fs::create_dir_all(&dest)?;
            for item in std::fs::read_dir(p.path())?.flatten() {
                let to = dest.join(item.file_name());
                helper::patient(|| helper::gone(&to))?;
                helper::patient(|| std::fs::rename(item.path(), &to))?;
            }
        }
        helper::restore(cfg, &db)?;
        helper::patient(|| std::fs::rename(&key, cfg.master_key_path()))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn server(dir: &Path, name: &str) -> (Config, PathBuf) {
        let data = dir.join("data");
        std::fs::create_dir_all(data.join("projects/app/releases")).unwrap();
        std::fs::create_dir_all(data.join("projects/app/logs")).unwrap();
        std::fs::write(data.join("projects/app/releases/v"), name).unwrap();
        std::fs::write(data.join("projects/app/logs/runtime.log"), name).unwrap();
        let path = dir.join("rustberth.toml");
        std::fs::write(&path, crate::config::template(&data)).unwrap();
        crate::crypto::SecretBox::load_or_create(&data.join("master.key")).unwrap();
        let cfg = Config::load(&path).unwrap();
        let db = crate::db::connect(&cfg.db_path()).await.unwrap();
        crate::repo::set_setting(&db, "server_name", Some(name)).await.unwrap();
        db.close().await;
        (cfg, path)
    }

    async fn name(cfg: &Config) -> String {
        let db = crate::db::connect(&cfg.db_path()).await.unwrap();
        let n = crate::repo::get_setting(&db, "server_name").await.unwrap().unwrap();
        db.close().await;
        n
    }

    /// Um diário que sobrou do banco antigo corromperia o novo.
    #[tokio::test]
    async fn a_volta_apaga_o_diario_antigo() {
        let root = std::env::temp_dir().join(format!("rb-wal-{}", uuid::Uuid::new_v4()));
        let (a, _) = server(&root, "antes").await;
        let copy = helper::backup(&a).await.unwrap();
        let wal = PathBuf::from(format!("{}-wal", a.db_path().display()));
        std::fs::write(&wal, "lixo").unwrap();
        helper::restore(&a, &copy).unwrap();
        assert!(!wal.exists());
        assert_eq!(name(&a).await, "antes");
        helper::patient(|| std::fs::remove_dir_all(&root)).unwrap();
    }

    #[tokio::test]
    async fn um_backup_nao_substitui_outro() {
        let root = std::env::temp_dir().join(format!("rb-dois-{}", uuid::Uuid::new_v4()));
        let (a, path) = server(&root, "antes").await;
        let first = create(&a, &path, false).await.unwrap().file;
        let bytes = std::fs::read(&first).unwrap();
        let second = create(&a, &path, false).await.unwrap().file;
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), bytes);
        assert_eq!(existing(&folder(&a)), [second, first]);
        helper::patient(|| std::fs::remove_dir_all(&root)).unwrap();
    }

    #[tokio::test]
    async fn vai_e_volta() {
        let root = std::env::temp_dir().join(format!("rb-backup-{}", uuid::Uuid::new_v4()));
        let (a, a_path) = server(&root.join("a"), "antes").await;
        let made = create(&a, &a_path, true).await.unwrap();
        let m = manifest(&made.file).unwrap();
        assert!(m.projects && m.version == updates::CURRENT);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&made.file).unwrap().permissions().mode() & 0o777, 0o600);
        }

        let (b, b_path) = server(&root.join("b"), "outro").await;
        unpack(&b, std::fs::File::open(&made.file).unwrap()).unwrap();
        assert_eq!(name(&b).await, "antes");
        assert_eq!(std::fs::read(b.master_key_path()).unwrap(), std::fs::read(a.master_key_path()).unwrap());
        assert_eq!(std::fs::read_to_string(b.data_dir.join("projects/app/releases/v")).unwrap(), "antes");
        // os logs não entram no backup e não se perdem na volta
        assert_eq!(std::fs::read_to_string(b.data_dir.join("projects/app/logs/runtime.log")).unwrap(), "outro");

        // do toml vem o token, mas não o que o root executa nem a pasta de dados
        let backup = config_inside(&made.file).unwrap().replace("command = [", "command = [\"/tmp/ruim\", ") + "\n[update]\nrepo = \"ruim/ruim\"\n";
        let c: Config = toml::from_str(&merge_config(&std::fs::read_to_string(&b_path).unwrap(), &backup).unwrap()).unwrap();
        assert_eq!(c.auth.admin_token, a.auth.admin_token);
        assert_eq!((c.data_dir, c.container.command, c.update.repo), (b.data_dir.clone(), b.container.command.clone(), b.update.repo.clone()));

        // lixo não toca em nada
        assert!(unpack(&b, &b"lixo"[..]).is_err());
        assert_eq!(name(&b).await, "antes");
        helper::patient(|| std::fs::remove_dir_all(&root)).unwrap();
    }

    #[test]
    fn guarda_so_os_ultimos() {
        let d = std::env::temp_dir().join(format!("rb-prune-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["rustberth-backup-1.tar.gz", "rustberth-backup-2.tar.gz", "rustberth-backup-3.tar.gz", "rustberth-0.4.0-x.db"] {
            std::fs::write(d.join(n), "").unwrap();
        }
        prune(&d, 2);
        assert!(!d.join("rustberth-backup-1.tar.gz").exists() && d.join("rustberth-backup-2.tar.gz").exists() && d.join("rustberth-0.4.0-x.db").exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
