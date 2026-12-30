//! Presets de frameworks e detecção automática (como o "Application Preset" da Vercel).
//!
//! Cada preset sabe qual driver usar e quais comandos sugerir. `{pm}` vira o gerenciador
//! de pacotes detectado pelo lockfile; `$PORT` é substituído pela porta interna na hora
//! de rodar (funciona igual no Linux e no Windows).

use crate::models::DriverKind;
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub language: &'static str,
    pub driver: DriverKind,
    pub install: Option<&'static str>,
    pub build: Option<&'static str>,
    pub output: &'static str,
    pub start: Option<&'static str>,
    pub container_port: Option<i64>,
    /// Observação mostrada no painel (requisito do framework).
    pub note: Option<&'static str>,
    /// Serviço web que o RustBerth sabe empacotar sozinho: com Docker, o painel sugere container.
    pub container_ready: bool,
}

#[allow(clippy::too_many_arguments)]
const fn p(
    id: &'static str,
    name: &'static str,
    language: &'static str,
    driver: DriverKind,
    install: Option<&'static str>,
    build: Option<&'static str>,
    output: &'static str,
    start: Option<&'static str>,
) -> Preset {
    Preset { id, name, language, driver, install, build, output, start, container_port: None, note: None, container_ready: false }
}

use DriverKind::{Container, Native, Static};

pub fn presets() -> Vec<Preset> {
    let mut list = vec![
        // ---- front-end estático
        p("vite", "Vite", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "dist", None),
        p("astro", "Astro", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "dist", None),
        p("angular", "Angular", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "dist/{name}/browser", None),
        p("cra", "Create React App", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "build", None),
        p("gatsby", "Gatsby", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "public", None),
        p("docusaurus", "Docusaurus", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "build", None),
        p("vue", "Vue CLI", "JavaScript", Static, Some("{pm} install"), Some("{pm} run build"), "dist", None),
        p("html", "HTML estático", "HTML", Static, None, None, ".", None),
        // ---- Node com servidor
        p("nextjs", "Next.js", "JavaScript", Native, Some("{pm} install"), Some("{pm} run build"), "", Some("{pm} run start")),
        p("nuxt", "Nuxt", "JavaScript", Native, Some("{pm} install"), Some("{pm} run build"), "", Some("node .output/server/index.mjs")),
        p("sveltekit", "SvelteKit", "JavaScript", Native, Some("{pm} install"), Some("{pm} run build"), "", Some("node build")),
        p("remix", "Remix", "JavaScript", Native, Some("{pm} install"), Some("{pm} run build"), "", Some("{pm} run start")),
        p("nestjs", "NestJS", "TypeScript", Native, Some("{pm} install"), Some("{pm} run build"), "", Some("node dist/main")),
        p("hono", "Hono (Node)", "TypeScript", Native, Some("{pm} install"), Some("{pm} run build --if-present"), "", Some("{pm} start")),
        p("express", "Express", "JavaScript", Native, Some("{pm} install"), None, "", Some("{pm} start")),
        p("node", "Node.js", "JavaScript", Native, Some("{pm} install"), Some("{pm} run build --if-present"), "", Some("{pm} start")),
        // ---- Python
        p("fastapi", "FastAPI", "Python", Native, None, None, "", Some("uvicorn {module}:app --host 127.0.0.1 --port $PORT")),
        p("flask", "Flask", "Python", Native, None, None, "", Some("python -m flask --app {module} run --host 127.0.0.1 --port $PORT")),
        p("django", "Django", "Python", Native, None, None, "", Some("python manage.py runserver 127.0.0.1:$PORT --noreload")),
        p("streamlit", "Streamlit", "Python", Native, None, None, "", Some("streamlit run {entry} --server.port $PORT --server.address 127.0.0.1 --server.headless true")),
        p("python", "Python (script, bot, RPA)", "Python", Native, None, None, "", Some("python {entry}")),
        // ---- outras linguagens
        p("go", "Go", "Go", Native, None, Some("go build -o {bin} ."), "", Some("{run_bin}")),
        p("rust", "Rust", "Rust", Native, None, Some("cargo build --release"), "", Some("{run_cargo_bin}")),
        p("php", "PHP", "PHP", Native, Some("composer install --no-dev"), None, "", Some("php -S 127.0.0.1:$PORT -t {php_root}")),
        p("docker", "Dockerfile", "Container", Container, None, None, "", None),
        p("other", "Outro", "Qualquer", Native, None, None, "", None),
    ];
    for preset in list.iter_mut() {
        // "python" é script, bot ou RPA: continua como processo
        preset.container_ready = crate::imagegen::supported(preset.id) && preset.id != "python";
        preset.note = match preset.id {
            "sveltekit" => Some("Precisa do @sveltejs/adapter-node"),
            "remix" | "nextjs" => Some("O app lê a porta da variável PORT"),
            "express" | "hono" | "node" => Some("O app precisa escutar na variável PORT"),
            "flask" | "django" => Some("Servidor de desenvolvimento; para produção prefira gunicorn ou waitress"),
            "php" => Some("Servidor embutido do PHP; para Laravel completo prefira Dockerfile"),
            "docker" => Some("Usa o Dockerfile do repositório"),
            _ => None,
        };
        if preset.id == "docker" {
            preset.container_port = Some(3000);
        }
    }
    list
}

pub fn get(id: &str) -> Option<Preset> {
    presets().into_iter().find(|p| p.id == id)
}

/// Sugestão concreta para uma pasta: o preset com os placeholders já resolvidos.
#[derive(Debug, Clone, Serialize)]
pub struct Detection {
    pub framework: &'static str,
    pub name: &'static str,
    pub driver: DriverKind,
    pub install_cmd: Option<String>,
    pub build_cmd: Option<String>,
    pub output_dir: String,
    pub start_cmd: Option<String>,
    pub container_port: Option<i64>,
    pub package_manager: Option<&'static str>,
    pub note: Option<&'static str>,
}

/// Acesso aos arquivos de um repositório (local ou git), com caminhos relativos e `/`.
pub struct RepoView<'a> {
    pub files: &'a BTreeSet<String>,
    pub read: &'a dyn Fn(&str) -> Option<String>,
}

impl RepoView<'_> {
    fn has(&self, dir: &str, name: &str) -> bool {
        self.files.contains(&join(dir, name))
    }
    fn read(&self, dir: &str, name: &str) -> Option<String> {
        (self.read)(&join(dir, name))
    }
    fn any_suffix(&self, dir: &str, suffix: &str) -> bool {
        let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        self.files.iter().any(|f| {
            f.strip_prefix(&prefix).map(|rest| !rest.contains('/') && rest.ends_with(suffix)).unwrap_or(false)
        })
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn package_manager(view: &RepoView, dir: &str) -> &'static str {
    // o lockfile pode estar na pasta ou na raiz (monorepo)
    for d in [dir, ""] {
        if view.has(d, "pnpm-lock.yaml") {
            return "pnpm";
        }
        if view.has(d, "yarn.lock") {
            return "yarn";
        }
        if view.has(d, "bun.lockb") || view.has(d, "bun.lock") {
            return "bun";
        }
        if view.has(d, "package-lock.json") {
            return "npm";
        }
    }
    "npm"
}

/// Detecta o framework de uma pasta. `None` quando não há nenhum manifesto reconhecido.
pub fn detect(view: &RepoView, dir: &str) -> Option<Detection> {
    let mut module = "main".to_string();
    let mut entry = "main.py".to_string();
    let mut bin_name = "app".to_string();
    let mut php_root = ".".to_string();
    let mut angular_name = String::from("app");
    let mut container_port = None;
    let mut pm = None;

    let id: &'static str = if view.has(dir, "Dockerfile") && !view.has(dir, "package.json") && !python_project(view, dir) {
        container_port = view.read(dir, "Dockerfile").and_then(|d| expose_port(&d));
        "docker"
    } else if let Some(pkg) = view.read(dir, "package.json") {
        let json: serde_json::Value = serde_json::from_str(&pkg).unwrap_or_default();
        let has = |name: &str| {
            ["dependencies", "devDependencies"]
                .iter()
                .any(|k| json.get(k).and_then(|d| d.get(name)).is_some())
        };
        pm = Some(package_manager(view, dir));
        if has("next") {
            "nextjs"
        } else if has("nuxt") || has("nuxt3") {
            "nuxt"
        } else if has("@sveltejs/kit") {
            "sveltekit"
        } else if has("@remix-run/node") || has("@remix-run/serve") {
            "remix"
        } else if has("astro") {
            "astro"
        } else if has("@angular/core") {
            if let Some(a) = view.read(dir, "angular.json") {
                let a: serde_json::Value = serde_json::from_str(&a).unwrap_or_default();
                if let Some(name) = a.get("projects").and_then(|p| p.as_object()).and_then(|o| o.keys().next()) {
                    angular_name = name.clone();
                }
            }
            "angular"
        } else if has("gatsby") {
            "gatsby"
        } else if has("@docusaurus/core") {
            "docusaurus"
        } else if has("react-scripts") {
            "cra"
        } else if has("@nestjs/core") {
            "nestjs"
        } else if has("vite") {
            "vite"
        } else if has("@vue/cli-service") {
            "vue"
        } else if has("hono") {
            "hono"
        } else if has("express") || has("fastify") || has("koa") {
            "express"
        } else {
            "node"
        }
    } else if python_project(view, dir) {
        let deps = [
            view.read(dir, "requirements.txt"),
            view.read(dir, "pyproject.toml"),
            view.read(dir, "Pipfile"),
        ]
        .into_iter()
        .flatten()
        .collect::<String>()
        .to_lowercase();
        // arquivo de entrada: main.py, app.py, bot.py...
        for candidate in ["main.py", "app.py", "bot.py", "run.py", "server.py", "streamlit_app.py"] {
            if view.has(dir, candidate) {
                entry = candidate.to_string();
                module = candidate.trim_end_matches(".py").to_string();
                break;
            }
        }
        if view.has(dir, "manage.py") || deps.contains("django") {
            "django"
        } else if deps.contains("fastapi") {
            "fastapi"
        } else if deps.contains("streamlit") {
            "streamlit"
        } else if deps.contains("flask") {
            "flask"
        } else {
            "python"
        }
    } else if view.has(dir, "go.mod") {
        if let Some(m) = view.read(dir, "go.mod") {
            if let Some(name) = m.lines().find_map(|l| l.strip_prefix("module ")) {
                bin_name = name.trim().rsplit('/').next().unwrap_or("app").to_string();
            }
        }
        "go"
    } else if view.has(dir, "Cargo.toml") && view.read(dir, "Cargo.toml").map(|c| c.contains("[package]")).unwrap_or(false) {
        if let Some(c) = view.read(dir, "Cargo.toml") {
            if let Ok(v) = c.parse::<toml::Table>() {
                if let Some(n) = v.get("package").and_then(|p| p.get("name")).and_then(|n| n.as_str()) {
                    bin_name = n.to_string();
                }
            }
        }
        "rust"
    } else if view.has(dir, "composer.json") || view.any_suffix(dir, ".php") {
        if view.has(dir, "public/index.php") {
            php_root = "public".into();
        }
        "php"
    } else if view.has(dir, "index.html") {
        "html"
    } else if view.has(dir, "Dockerfile") {
        container_port = view.read(dir, "Dockerfile").and_then(|d| expose_port(&d));
        "docker"
    } else {
        return None;
    };

    let preset = get(id)?;
    let exe = if cfg!(windows) { ".exe" } else { "" };
    let run_prefix = if cfg!(windows) { ".\\" } else { "./" };
    let fill = |s: &str| {
        s.replace("{pm}", pm.unwrap_or("npm"))
            .replace("{module}", &module)
            .replace("{entry}", &entry)
            .replace("{bin}", &format!("{bin_name}{exe}"))
            .replace("{run_bin}", &format!("{run_prefix}{bin_name}{exe}"))
            .replace(
                "{run_cargo_bin}",
                &format!("{run_prefix}target{sep}release{sep}{bin_name}{exe}", sep = if cfg!(windows) { "\\" } else { "/" }),
            )
            .replace("{php_root}", &php_root)
            .replace("{name}", &angular_name)
    };

    // Python com pyproject e sem requirements: instala o próprio projeto
    let install = if preset.language == "Python" && !view.has(dir, "requirements.txt") && view.has(dir, "pyproject.toml") {
        Some("pip install .".to_string())
    } else {
        preset.install.map(fill)
    };

    Some(Detection {
        framework: preset.id,
        name: preset.name,
        driver: preset.driver,
        install_cmd: install,
        build_cmd: preset.build.map(fill),
        output_dir: fill(preset.output),
        start_cmd: preset.start.map(fill),
        container_port: container_port.or(preset.container_port),
        package_manager: pm,
        note: preset.note,
    })
}

fn python_project(view: &RepoView, dir: &str) -> bool {
    view.has(dir, "requirements.txt") || view.has(dir, "pyproject.toml") || view.has(dir, "Pipfile") || view.has(dir, "manage.py")
}

fn expose_port(dockerfile: &str) -> Option<i64> {
    dockerfile.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix("EXPOSE ").or_else(|| l.strip_prefix("expose "))?;
        rest.split_whitespace().next()?.split('/').next()?.parse().ok()
    })
}

/// Pastas ignoradas ao listar um repositório.
pub const IGNORED_DIRS: &[&str] = &[
    ".git", "node_modules", ".venv", "venv", "__pycache__", "target", "dist", "build", ".next", ".nuxt",
    ".output", ".svelte-kit", "vendor", ".turbo", ".cache", "coverage",
];

/// Diretórios (até `max_depth`) a partir da lista de arquivos, com o framework de cada um.
pub fn directory_tree(view: &RepoView, max_depth: usize) -> Vec<(String, Option<Detection>)> {
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    dirs.insert(String::new());
    for f in view.files {
        let parts: Vec<&str> = f.split('/').collect();
        for depth in 1..parts.len().min(max_depth + 1) {
            let d = parts[..depth].join("/");
            if parts[..depth].iter().any(|p| IGNORED_DIRS.contains(p)) {
                break;
            }
            dirs.insert(d);
        }
    }
    dirs.into_iter().map(|d| { let det = detect(view, &d); (d, det) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn view_of(files: &[(&str, &str)]) -> (BTreeSet<String>, HashMap<String, String>) {
        let set = files.iter().map(|(p, _)| p.to_string()).collect();
        let map = files.iter().map(|(p, c)| (p.to_string(), c.to_string())).collect();
        (set, map)
    }

    fn run(files: &[(&str, &str)], dir: &str) -> Option<Detection> {
        let (set, map) = view_of(files);
        let read = |p: &str| map.get(p).cloned();
        let view = RepoView { files: &set, read: &read };
        detect(&view, dir)
    }

    #[test]
    fn vite_com_pnpm() {
        let d = run(
            &[("package.json", r#"{"devDependencies":{"vite":"^7"}}"#), ("pnpm-lock.yaml", "")],
            "",
        )
        .unwrap();
        assert_eq!(d.framework, "vite");
        assert_eq!(d.install_cmd.as_deref(), Some("pnpm install"));
        assert_eq!(d.output_dir, "dist");
    }

    #[test]
    fn next_em_monorepo() {
        let d = run(&[("apps/web/package.json", r#"{"dependencies":{"next":"15"}}"#), ("yarn.lock", "")], "apps/web").unwrap();
        assert_eq!(d.framework, "nextjs");
        assert_eq!(d.start_cmd.as_deref(), Some("yarn run start"));
    }

    #[test]
    fn fastapi() {
        let d = run(&[("requirements.txt", "fastapi\nuvicorn"), ("app.py", "")], "").unwrap();
        assert_eq!(d.framework, "fastapi");
        assert_eq!(d.start_cmd.as_deref(), Some("uvicorn app:app --host 127.0.0.1 --port $PORT"));
    }

    #[test]
    fn bot_python() {
        let d = run(&[("requirements.txt", "playwright\npywin32"), ("bot.py", "")], "").unwrap();
        assert_eq!(d.framework, "python");
        assert_eq!(d.start_cmd.as_deref(), Some("python bot.py"));
    }

    #[test]
    fn dockerfile_porta() {
        let d = run(&[("Dockerfile", "FROM node\nEXPOSE 8080\n")], "").unwrap();
        assert_eq!(d.framework, "docker");
        assert_eq!(d.container_port, Some(8080));
    }

    #[test]
    fn arvore_ignora_node_modules() {
        let (set, map) = view_of(&[
            ("package.json", r#"{"devDependencies":{"vite":"1"}}"#),
            ("api/requirements.txt", "flask"),
            ("node_modules/x/package.json", "{}"),
        ]);
        let read = |p: &str| map.get(p).cloned();
        let view = RepoView { files: &set, read: &read };
        let tree = directory_tree(&view, 3);
        let names: Vec<_> = tree.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(names, vec!["", "api"]);
        assert_eq!(tree[1].1.as_ref().unwrap().framework, "flask");
    }
}
