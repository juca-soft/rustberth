//! `rustberth logs`: build, execução e o log do próprio RustBerth. Lê os arquivos direto, então
//! funciona com o painel parado.

use super::{slug, Cx, Reply};
use crate::{logs, svc};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(clap::Args, Clone, Default)]
pub struct LogArgs {
    /// Nome curto do projeto (veja `rustberth projects`).
    #[arg(required_unless_present = "server")]
    pub project: Option<String>,
    /// Log do próprio RustBerth, em vez de um projeto.
    #[arg(long, conflicts_with_all = ["build", "deploy", "preview"])]
    pub server: bool,
    /// Log do último build, em vez do de execução.
    #[arg(long)]
    pub build: bool,
    /// Log de build deste deploy (id completo ou o começo dele).
    #[arg(long, value_name = "ID")]
    pub deploy: Option<String>,
    /// Execução do preview desta branch, em vez da produção.
    #[arg(long, value_name = "BRANCH")]
    pub preview: Option<String>,
    /// Quantas linhas mostrar.
    #[arg(short = 'n', long, default_value_t = 200)]
    pub lines: usize,
    /// Continua mostrando as linhas novas.
    #[arg(short, long)]
    pub follow: bool,
    /// Desde quando: 30m, 2h, 3d, 14:00 ou 2026-12-30T14:00.
    #[arg(long, value_name = "QUANDO")]
    pub since: Option<String>,
    /// Até quando, no mesmo formato.
    #[arg(long, value_name = "QUANDO")]
    pub until: Option<String>,
    /// Só as linhas com este texto.
    #[arg(short, long, value_name = "TEXTO")]
    pub grep: Option<String>,
}

/// `2h`, `14:00`, `2026-12-30` ou `2026-12-30T14:00`, na hora do servidor.
fn moment(text: &str, now: NaiveDateTime) -> Result<NaiveDateTime> {
    let t = text.trim();
    if let Some((n, unit)) = t.char_indices().last().map(|(i, c)| (&t[..i], c)) {
        if let Ok(n) = n.parse::<u32>() {
            let ago = match unit {
                's' => Some(Duration::seconds(n.into())),
                'm' => Some(Duration::minutes(n.into())),
                'h' => Some(Duration::hours(n.into())),
                'd' => Some(Duration::days(n.into())),
                _ => None,
            };
            if let Some(d) = ago {
                return Ok(now - d);
            }
        }
    }
    let t = t.replace(' ', "T");
    for f in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(&t, f) {
            return Ok(d);
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(&t, "%Y-%m-%d") {
        return Ok(d.and_time(NaiveTime::MIN));
    }
    let hour = NaiveTime::parse_from_str(&t, "%H:%M").with_context(|| format!("não entendi o período \"{text}\". Use 30m, 2h, 3d, 14:00 ou 2026-12-30T14:00"))?;
    let d = now.date().and_time(hour);
    // 23:00 pedido à 1h da manhã é o de ontem
    Ok(if d > now { d - Duration::days(1) } else { d })
}

enum Stamp {
    Full(NaiveDateTime),
    Time(NaiveTime),
}

fn stamp(line: &str) -> Option<Stamp> {
    if let Some(t) = line.strip_prefix('[').and_then(|l| l.get(..8)) {
        return NaiveTime::parse_from_str(t, "%H:%M:%S").ok().map(Stamp::Time);
    }
    let head = line.get(..19)?.replace(' ', "T");
    let naive = NaiveDateTime::parse_from_str(&head, "%Y-%m-%dT%H:%M:%S").ok()?;
    // log em UTC (terminado em Z) vai para a hora do servidor
    let first = line.split_whitespace().next().unwrap_or("");
    let utc = DateTime::parse_from_rfc3339(first).ok().map(|d| d.with_timezone(&Local).naive_local());
    Some(Stamp::Full(utc.unwrap_or(naive)))
}

/// Horário de cada linha. As de build só têm a hora: a data vem do fim do arquivo para trás,
/// voltando um dia quando a hora aumenta. Linha sem horário herda o da anterior.
fn date_lines(lines: &[String], last_write: NaiveDateTime) -> Vec<Option<NaiveDateTime>> {
    let mut out = vec![None; lines.len()];
    let mut after = last_write + Duration::seconds(1);
    for (i, l) in lines.iter().enumerate().rev() {
        let at = match stamp(l) {
            Some(Stamp::Full(d)) => d,
            Some(Stamp::Time(t)) => {
                let d = after.date().and_time(t);
                if d > after { d - Duration::days(1) } else { d }
            }
            None => continue,
        };
        out[i] = Some(at);
        after = at;
    }
    let mut last = None;
    for d in &mut out {
        if d.is_some() {
            last = *d;
        } else {
            *d = last;
        }
    }
    out
}

fn find(cx: &Cx, a: &LogArgs) -> Result<PathBuf> {
    let project = slug(a.project.as_deref().context("informe o projeto")?)?;
    let dir = cx.cfg()?.project_dir(project);
    let logs_dir = dir.join("logs");
    if std::fs::metadata(&dir).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
        bail!("só o administrador lê os logs. {}", crate::helper::admin_hint());
    }
    if !dir.is_dir() {
        bail!("o projeto {project} não existe ou ainda não teve deploy");
    }
    if a.build || a.deploy.is_some() {
        let want = a.deploy.as_deref().unwrap_or("");
        let mut builds: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&logs_dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                // o log de build tem o id do deploy como nome
                name.strip_suffix(".log").is_some_and(|id| uuid::Uuid::parse_str(id).is_ok() && id.starts_with(want))
            })
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        builds.sort();
        return Ok(builds.pop().context("não achei o log deste deploy")?.1);
    }
    let preview = a.preview.as_deref().map(crate::models::slugify);
    let path = logs::runtime_log_path(&dir, preview.as_deref());
    if path.exists() {
        return Ok(path);
    }
    // o nome do preview leva o projeto na frente
    let full = preview.map(|p| logs::runtime_log_path(&dir, Some(&format!("{project}-{p}"))));
    full.filter(|p| p.exists()).context("ainda não há log de execução. Para o do build, use --build")
}

fn read(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&bytes).lines().map(str::to_owned).collect()
}

/// Um arquivo e as cópias rotacionadas dele, do mais velho ao mais novo, com horário.
fn dated(path: &Path) -> Vec<(Option<NaiveDateTime>, String)> {
    let mut files: Vec<PathBuf> = (1..=3).rev().map(|i| path.with_extension(format!("log.{i}"))).collect();
    files.push(path.into());
    let mut all = vec![];
    for f in files {
        let Ok(t) = std::fs::metadata(&f).and_then(|m| m.modified()) else { continue };
        let lines = read(&f);
        let at = date_lines(&lines, DateTime::<Local>::from(t).naive_local());
        all.extend(at.into_iter().zip(lines));
    }
    all
}

pub async fn run(cx: &Cx, a: &LogArgs) -> Result<Reply> {
    let now = Local::now().naive_local();
    let since = a.since.as_deref().map(|s| moment(s, now)).transpose()?;
    let until = a.until.as_deref().map(|s| moment(s, now)).transpose()?;
    let needle = a.grep.as_deref().map(str::to_lowercase);
    let wanted = |l: &str| needle.as_ref().is_none_or(|n| l.to_lowercase().contains(n));

    let path = if a.server { None } else { Some(find(cx, a)?) };
    let mut start = path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
    let mut lines: Vec<(Option<NaiveDateTime>, String)> = match &path {
        Some(p) => dated(p),
        None => {
            let cfg = cx.cfg().ok();
            let lines = svc::own_log(cfg.as_ref(), 5000);
            date_lines(&lines, now).into_iter().zip(lines).collect()
        }
    };
    let undated = (since.is_some() || until.is_some()) && lines.iter().any(|(d, _)| d.is_none());
    lines.retain(|(d, l)| wanted(l) && since.is_none_or(|s| d.is_none_or(|d| d >= s)) && until.is_none_or(|u| d.is_none_or(|d| d <= u)));
    let from = lines.len().saturating_sub(a.lines);
    let mut shown: Vec<String> = lines.drain(from..).map(|(_, l)| l).collect();

    if !a.follow {
        let mut text = shown.join("\n");
        if undated {
            text += "\n(este log tem linhas sem horário: elas aparecem mesmo fora do período)";
        }
        return Ok(Reply::new(json!({ "lines": shown, "undated": undated }), text));
    }
    let mut seen = svc::own_log(None, 5000).last().cloned();
    loop {
        for l in shown.drain(..) {
            cx.out.event(&l, json!({ "line": l }));
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        match &path {
            Some(p) => shown = grown(p, &mut start),
            None => {
                let all = svc::own_log(cx.cfg().ok().as_ref(), 500);
                let new = all.iter().rposition(|l| Some(l) == seen.as_ref()).map_or(0, |i| i + 1);
                shown = all[new..].to_vec();
                seen = all.last().cloned().or(seen);
            }
        }
        shown.retain(|l| wanted(l));
    }
}

/// Linhas inteiras escritas desde `start`. O arquivo que diminuiu foi rotacionado.
fn grown(path: &Path, start: &mut u64) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return vec![] };
    let len = f.metadata().map_or(0, |m| m.len());
    if len < *start {
        *start = 0;
    }
    let mut buf = vec![];
    if len == *start || f.seek(SeekFrom::Start(*start)).is_err() || f.read_to_end(&mut buf).is_err() {
        return vec![];
    }
    let Some(end) = buf.iter().rposition(|b| *b == b'\n') else { return vec![] };
    *start += end as u64 + 1;
    String::from_utf8_lossy(&buf[..end]).lines().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap()
    }

    #[test]
    fn periodo() {
        let now = at("2026-12-30T01:30:00");
        assert_eq!(moment("2h", now).unwrap(), at("2026-12-29T23:30:00"));
        assert_eq!(moment("23:00", now).unwrap(), at("2026-12-29T23:00:00"));
        assert_eq!(moment("2026-12-01 08:15", now).unwrap(), at("2026-12-01T08:15:00"));
        assert_eq!(moment("2026-12-01", now).unwrap(), at("2026-12-01T00:00:00"));
        for ruim in ["", "ontem", "h", "25:00", "é"] {
            assert!(moment(ruim, now).is_err(), "{ruim}");
        }
    }

    #[test]
    fn data_das_linhas_so_com_hora() {
        let l: Vec<String> = ["sem hora", "[23:59:00] a", "continua", "[00:01:00] b", "2026-12-30 00:02:00 c"].map(String::from).to_vec();
        let d = date_lines(&l, at("2026-12-30T00:02:00"));
        assert_eq!(d[0], None);
        assert_eq!(d[1], Some(at("2026-12-29T23:59:00")));
        assert_eq!(d[2], d[1]);
        assert_eq!(d[3], Some(at("2026-12-30T00:01:00")));
    }

    #[test]
    fn so_linhas_inteiras_e_rotacao() {
        let p = std::env::temp_dir().join(format!("rb-grown-{}", uuid::Uuid::new_v4()));
        std::fs::write(&p, "um\ndo").unwrap();
        let mut start = 0;
        assert_eq!(grown(&p, &mut start), ["um"]);
        std::fs::write(&p, "um\ndois\n").unwrap();
        assert_eq!(grown(&p, &mut start), ["dois"]);
        std::fs::write(&p, "x\n").unwrap();
        assert_eq!(grown(&p, &mut start), ["x"]);
        std::fs::remove_file(p).unwrap();
    }
}
