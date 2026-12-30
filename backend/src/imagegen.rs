//! Dockerfile gerado para repositórios que não têm um.
//!
//! Duas etapas sempre: as dependências vêm antes do código (cache) e as variáveis de build só
//! existem na etapa `build`, então não ficam no histórico da imagem final.

use crate::models::Project;
use anyhow::{bail, Result};
use std::path::Path;

pub const NODE: &str = "26";
pub const PYTHON: &str = "3.13";
pub const GO: &str = "1.27";
pub const RUST: &str = "1.101";
pub const PNPM: &str = "12";

/// Frameworks que o RustBerth sabe empacotar.
pub fn supported(framework: &str) -> bool {
    language(framework).is_some()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Lang {
    Node,
    Python,
    Go,
    Rust,
}

fn language(framework: &str) -> Option<Lang> {
    Some(match framework {
        "nextjs" | "nuxt" | "sveltekit" | "remix" | "nestjs" | "hono" | "express" | "node" => Lang::Node,
        "fastapi" | "flask" | "django" | "streamlit" | "python" => Lang::Python,
        "go" => Lang::Go,
        "rust" => Lang::Rust,
        _ => return None,
    })
}

pub struct Generated {
    pub dockerfile: String,
    /// `true`: o contexto é a raiz do repositório (o lockfile do monorepo fica lá).
    pub from_root: bool,
}

/// Monta o Dockerfile. `root` é a raiz do repositório e `wd` a pasta do projeto dentro dela.
pub fn generate(project: &Project, root: &Path, wd: &Path, build_args: &[String]) -> Result<Generated> {
    let lang = match project.framework.as_deref().and_then(language).or_else(|| guess(wd)) {
        Some(l) => l,
        None => bail!(
            "não há Dockerfile em {} e a linguagem não foi reconhecida. Gero imagem para Node.js, Python, Rust e Go; para as outras, inclua um Dockerfile no repositório",
            wd.display()
        ),
    };
    for c in [&project.install_cmd, &project.build_cmd, &project.start_cmd].into_iter().flatten() {
        if c.contains('\n') {
            bail!("os comandos precisam ter uma linha só");
        }
    }
    let args: String = build_args.iter().map(|k| format!("ARG {k}\n")).collect();
    let port = project.container_port.unwrap_or(3000);
    let mut from_root = false;
    let dockerfile = match lang {
        Lang::Node => {
            from_root = !project.root_dir.is_empty() && lockfile(wd).is_none() && lockfile(root).is_some();
            node(project, root, wd, from_root, &args, port)
        }
        Lang::Python => python(project, wd, &args, port)?,
        Lang::Go => go(project, wd, &args, port),
        Lang::Rust => rust(project, wd, &args, port),
    };
    Ok(Generated { dockerfile, from_root })
}

fn guess(wd: &Path) -> Option<Lang> {
    let has = |f: &str| wd.join(f).exists();
    if has("package.json") {
        Some(Lang::Node)
    } else if has("requirements.txt") || has("pyproject.toml") {
        Some(Lang::Python)
    } else if has("go.mod") {
        Some(Lang::Go)
    } else if has("Cargo.toml") {
        Some(Lang::Rust)
    } else {
        None
    }
}

/// CMD em forma de shell com `exec`: o app recebe o SIGTERM do `docker stop`.
fn cmd(line: &str) -> String {
    let line = line.replace("127.0.0.1", "0.0.0.0").replace("localhost", "0.0.0.0");
    let compound = ["&&", "||", ";", "|"].iter().any(|s| line.contains(s));
    let line = if compound { line } else { format!("exec {line}") };
    format!("CMD {}\n", serde_json::json!(["sh", "-c", line]))
}

fn run(line: Option<&str>) -> String {
    line.map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("RUN {l}\n")).unwrap_or_default()
}

fn lockfile(dir: &Path) -> Option<(&'static str, &'static str)> {
    [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun"), ("package-lock.json", "npm")]
        .into_iter()
        .find(|(f, _)| dir.join(f).exists())
}

/// Major do Node pedido pelo projeto (.nvmrc ou engines.node), se for uma versão simples.
fn node_version(wd: &Path) -> String {
    let major = |s: &str| -> Option<u32> {
        let d: String = s.trim().trim_start_matches(['v', '^', '~', '>', '=', ' ']).chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok().filter(|m| (18..=40).contains(m))
    };
    if let Some(m) = std::fs::read_to_string(wd.join(".nvmrc")).ok().and_then(|s| major(&s)) {
        return m.to_string();
    }
    let engines = std::fs::read_to_string(wd.join("package.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v["engines"]["node"].as_str().map(str::to_owned));
    match engines {
        // ">=20" aceita a versão atual; "20.x" e "^20" pedem a 20
        Some(e) if !e.contains('>') && !e.contains("||") => major(&e).map_or(NODE.into(), |m| m.to_string()),
        _ => NODE.into(),
    }
}

fn node(p: &Project, root: &Path, wd: &Path, from_root: bool, args: &str, port: i64) -> String {
    let base = if from_root { root } else { wd };
    let lock = lockfile(base);
    let pm = lock.map_or("npm", |l| l.1);
    let version = node_version(wd);
    let setup = match pm {
        "pnpm" => format!("RUN npm install -g pnpm@{PNPM}\n"),
        "bun" => "RUN npm install -g bun\n".into(),
        // o yarn 1 já vem na imagem; `packageManager` no package.json escolhe outro
        _ => String::new(),
    };
    let default_install = match (pm, lock.is_some()) {
        ("pnpm", _) => "pnpm install --frozen-lockfile",
        ("yarn", _) => "yarn install --frozen-lockfile",
        ("bun", _) => "bun install --frozen-lockfile",
        (_, true) => "npm ci",
        _ => "npm install",
    };
    // "pnpm install" sugerido pela detecção vira a forma que respeita o lockfile
    let install = match p.install_cmd.as_deref().map(str::trim) {
        Some(c) if !c.is_empty() && c != format!("{pm} install") => c.to_string(),
        _ => default_install.to_string(),
    };
    let app = if from_root { format!("/app/{}", p.root_dir.trim_matches('/')) } else { "/app".into() };

    // Copiar só os manifestos antes deixa o install em cache. Num monorepo, com scripts de
    // instalação ou patches, o install pode precisar de outros arquivos: copia tudo.
    let pkg = std::fs::read_to_string(base.join("package.json")).unwrap_or_default();
    let needs_all = from_root
        || base.join("pnpm-workspace.yaml").exists()
        || base.join("patches").exists()
        || base.join("prisma").exists()
        || ["\"workspaces\"", "\"postinstall\"", "\"preinstall\"", "\"prepare\"", "\"file:", "\"link:"].iter().any(|k| pkg.contains(k));
    let deps = if needs_all {
        format!("COPY . .\nRUN {install}\n")
    } else {
        let mut files = vec!["package.json"];
        files.extend(lock.map(|l| l.0));
        files.extend([".npmrc", ".yarnrc.yml"].into_iter().filter(|f| base.join(f).exists()));
        format!("COPY {} ./\nRUN {install}\nCOPY . .\n", files.join(" "))
    };
    let start = p.start_cmd.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| format!("{pm} start"));
    format!(
        "FROM node:{version}-slim AS build\nWORKDIR /app\n{setup}{deps}{args}ENV CI=1 NEXT_TELEMETRY_DISABLED=1\nWORKDIR {app}\n{build}\n\
         FROM node:{version}-slim\n{setup}ENV NODE_ENV=production HOST=0.0.0.0 HOSTNAME=0.0.0.0 PORT={port}\nCOPY --from=build /app /app\nWORKDIR {app}\nEXPOSE {port}\n{cmd}",
        build = run(p.build_cmd.as_deref()),
        cmd = cmd(&start),
    )
}

fn python(p: &Project, wd: &Path, args: &str, port: i64) -> Result<String> {
    let Some(start) = p.start_cmd.as_deref().filter(|c| !c.trim().is_empty()) else {
        bail!("informe o comando de início para gerar a imagem Python");
    };
    let install = p.install_cmd.as_deref().map(str::trim).filter(|c| !c.is_empty());
    let has_req = wd.join("requirements.txt").exists();
    let deps = match (install, has_req) {
        (None | Some("pip install -r requirements.txt"), true) => {
            "COPY requirements.txt ./\nRUN pip install --no-cache-dir -r requirements.txt\nCOPY . .\n".to_string()
        }
        (Some(c), _) => format!("COPY . .\nRUN {c}\n"),
        (None, false) if wd.join("pyproject.toml").exists() => "COPY . .\nRUN pip install --no-cache-dir .\n".into(),
        (None, false) => "COPY . .\n".into(),
    };
    Ok(format!(
        "FROM python:{PYTHON}-slim AS build\nRUN python -m venv /venv\nENV PATH=/venv/bin:$PATH VIRTUAL_ENV=/venv\nWORKDIR /app\n{deps}{args}{build}\n\
         FROM python:{PYTHON}-slim\nENV PATH=/venv/bin:$PATH VIRTUAL_ENV=/venv PYTHONUNBUFFERED=1 PORT={port}\nCOPY --from=build /venv /venv\nCOPY --from=build /app /app\nWORKDIR /app\nEXPOSE {port}\n{cmd}",
        build = run(p.build_cmd.as_deref()),
        cmd = cmd(start),
    ))
}

fn go(p: &Project, wd: &Path, args: &str, port: i64) -> String {
    let sum = if wd.join("go.sum").exists() { " go.sum" } else { "" };
    // O comando sugerido no host (`go build -o app .`) vira a saída padrão da imagem.
    let custom = p.build_cmd.as_deref().map(str::trim).filter(|c| !c.is_empty() && !c.starts_with("go build -o "));
    let (build, start) = match custom {
        Some(c) => (c.to_string(), p.start_cmd.clone().unwrap_or_else(|| "./app".into())),
        None => {
            let pkg = p.build_cmd.as_deref().and_then(|c| c.split_whitespace().last()).filter(|l| l.starts_with('.')).unwrap_or(".");
            (format!("go build -o /app/rustberth-app {pkg}"), "./rustberth-app".into())
        }
    };
    format!(
        "FROM golang:{GO}-bookworm AS build\nWORKDIR /app\nENV CGO_ENABLED=0\nCOPY go.mod{sum} ./\nRUN go mod download\nCOPY . .\n{args}RUN {build}\n\n\
         FROM debian:bookworm-slim\nRUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata && rm -rf /var/lib/apt/lists/*\nENV PORT={port}\nCOPY --from=build /app /app\nWORKDIR /app\nEXPOSE {port}\n{cmd}",
        cmd = cmd(&start),
    )
}

fn rust(p: &Project, wd: &Path, args: &str, port: i64) -> String {
    let manifest = std::fs::read_to_string(wd.join("Cargo.toml")).unwrap_or_default();
    let table = manifest.parse::<toml::Table>().unwrap_or_default();
    let name = table
        .get("bin")
        .and_then(|b| b.as_array())
        .and_then(|b| b.first())
        .or_else(|| table.get("package"))
        .and_then(|t| t.get("name"))
        .and_then(|n| n.as_str())
        .unwrap_or("app")
        .to_string();
    let build = p.build_cmd.as_deref().map(str::trim).filter(|c| !c.is_empty()).unwrap_or("cargo build --release");
    // Um main vazio compila só as dependências. Fora do caso simples, compila tudo junto.
    let simple = wd.join("src/main.rs").exists()
        && !wd.join("build.rs").exists()
        && !wd.join("src/lib.rs").exists()
        && !["workspace", "bin", "lib"].iter().any(|k| table.contains_key(*k))
        && !manifest.contains("path =");
    let lock = if wd.join("Cargo.lock").exists() { " Cargo.lock" } else { "" };
    let deps = if simple {
        format!("COPY Cargo.toml{lock} ./\nRUN mkdir src && echo 'fn main() {{}}' > src/main.rs && cargo build --release && rm -rf src\nCOPY . .\nRUN touch src/main.rs\n")
    } else {
        "COPY . .\n".into()
    };
    // O binário vai para a raiz do app; `target/` não entra na imagem final.
    format!(
        "FROM rust:{RUST}-slim-bookworm AS build\nRUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*\nWORKDIR /app\n{deps}{args}RUN {build}\nRUN cp target/release/{name} /rustberth-app && rm -rf target\n\n\
         FROM debian:bookworm-slim\nRUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 && rm -rf /var/lib/apt/lists/*\nENV PORT={port}\nCOPY --from=build /app /app\nCOPY --from=build /rustberth-app /app/rustberth-app\nWORKDIR /app\nEXPOSE {port}\n{cmd}",
        cmd = cmd("./rustberth-app"),
    )
}

/// O que nunca deve entrar na imagem, quando o repositório não tem `.dockerignore`.
pub const DOCKERIGNORE: &str = "**/.git\n**/node_modules\n**/.venv\n**/venv\n**/__pycache__\n**/target\n**/.next\n**/.env\n**/.env.*\n!**/.env.example\n";

/// Nomes declarados com `ARG` num Dockerfile.
pub fn declared_args(dockerfile: &str) -> Vec<String> {
    dockerfile
        .lines()
        .filter_map(|l| {
            let (word, rest) = l.trim().split_once(char::is_whitespace)?;
            word.eq_ignore_ascii_case("ARG").then_some(rest)
        })
        .flat_map(|r| r.split_whitespace().map(|a| a.split('=').next().unwrap_or(a).to_string()).collect::<Vec<_>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(framework: &str, start: Option<&str>) -> Project {
        serde_json::from_value(serde_json::json!({
            "id": "1", "name": "x", "slug": "x", "driver": "container", "source_type": "git", "branch": "main",
            "root_dir": "", "output_dir": "", "dockerfile_path": "Dockerfile", "container_port": 3000,
            "start_cmd": start, "auto_deploy": true, "desktop_session": false, "desired_state": "running",
            "created_at": "", "updated_at": "", "framework": framework, "previews_enabled": true
        }))
        .unwrap()
    }

    fn dir(files: &[(&str, &str)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rb-img-{}", uuid::Uuid::new_v4()));
        for (f, c) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        }
        d
    }

    #[test]
    fn node_com_pnpm_em_cache() {
        let d = dir(&[("package.json", r#"{"engines":{"node":"22.x"}}"#), ("pnpm-lock.yaml", "")]);
        let mut p = project("express", Some("pnpm start"));
        p.install_cmd = Some("pnpm install".into());
        let g = generate(&p, &d, &d, &["API_KEY".into()]).unwrap().dockerfile;
        assert!(g.contains("FROM node:22-slim AS build"), "{g}");
        assert!(g.contains("COPY package.json pnpm-lock.yaml ./\nRUN pnpm install --frozen-lockfile\nCOPY . ."), "{g}");
        assert!(g.contains(r#"CMD ["sh","-c","exec pnpm start"]"#), "{g}");
        // a variável de build fica só na primeira etapa
        assert!(!g.split("\nFROM ").nth(1).unwrap().contains("API_KEY"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn monorepo_usa_a_raiz() {
        let d = dir(&[("package.json", "{}"), ("pnpm-lock.yaml", ""), ("apps/api/package.json", "{}")]);
        let mut p = project("hono", None);
        p.root_dir = "apps/api".into();
        let g = generate(&p, &d, &d.join("apps/api"), &[]).unwrap();
        assert!(g.from_root && g.dockerfile.contains("WORKDIR /app/apps/api"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn python_escuta_fora_do_loopback() {
        let d = dir(&[("requirements.txt", "fastapi")]);
        let g = generate(&project("fastapi", Some("uvicorn main:app --host 127.0.0.1 --port $PORT")), &d, &d, &[]).unwrap().dockerfile;
        assert!(g.contains("exec uvicorn main:app --host 0.0.0.0 --port $PORT"), "{g}");
        assert!(generate(&project("python", None), &d, &d, &[]).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn go_e_rust() {
        let d = dir(&[("go.mod", "module x"), ("Cargo.toml", "[package]\nname = \"servico\"\n"), ("src/main.rs", "")]);
        let mut p = project("go", Some("./x"));
        p.build_cmd = Some("go build -o x ./cmd/api".into());
        let g = generate(&p, &d, &d, &[]).unwrap().dockerfile;
        assert!(g.contains("RUN go build -o /app/rustberth-app ./cmd/api"), "{g}");
        let r = generate(&project("rust", None), &d, &d, &[]).unwrap().dockerfile;
        assert!(r.contains("cp target/release/servico /rustberth-app") && r.contains("fn main() {}"), "{r}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn args_declarados() {
        assert_eq!(declared_args("FROM x\nARG A\n arg B=1 C\nRUN echo ARG"), vec!["A", "B", "C"]);
    }
}
