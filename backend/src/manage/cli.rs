//! Os comandos do `rustberth`.

use super::{backup, deploys, local, logs, settings, status, Cx, Reply};
use crate::{config, helper, installer, svc, system, updates};
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "rustberth",
    version,
    about = "Deploy estilo Vercel para os teus servidores",
    after_help = "Códigos de saída: 0 certo, 1 erro, 2 comando inválido, 3 algo essencial está parado.\n\
                  Exemplos:\n  rustberth status\n  rustberth deploy meu-app\n  rustberth logs meu-app --since 1h --follow\n  rustberth status --json"
)]
pub struct Cli {
    /// Arquivo de configuração. Padrão: ./rustberth.toml, senão o da instalação
    /// (/etc/rustberth/rustberth.toml ou %ProgramData%\RustBerth\rustberth.toml).
    #[arg(short, long, env = "RUSTBERTH_CONFIG", hide_env_values = true, value_name = "ARQUIVO", global = true)]
    pub config: Option<PathBuf>,
    /// Saída em JSON, para scripts e monitoramento.
    #[arg(long, global = true)]
    pub json: bool,
    /// Não pergunta nada: confirma tudo.
    #[arg(short, long, global = true)]
    pub yes: bool,
    /// Grava o resultado para o aplicativo, que não lê a saída de um processo elevado.
    #[arg(long, global = true, hide = true)]
    pub save_result: Option<String>,
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// Textos fixos do clap, que só existem em inglês.
const PT: [(&str, &str); 28] = [
    ("Usage:", "Uso:"),
    ("Commands:", "Comandos:"),
    ("Arguments:", "Argumentos:"),
    ("Options:", "Opções:"),
    ("[OPTIONS]", "[OPÇÕES]"),
    ("<COMMAND>", "<COMANDO>"),
    ("[COMMAND]", "[COMANDO]"),
    ("Print this message or the help of the given subcommand(s)", "Mostra esta ajuda ou a de um comando"),
    ("Print help (see more with '--help')", "Mostra a ajuda (completa com '--help')"),
    ("Print help (see a summary with '-h')", "Mostra a ajuda (resumida com '-h')"),
    ("Print help", "Mostra a ajuda"),
    ("Print version", "Mostra a versão"),
    ("[possible values: ", "[valores: "),
    ("[default: ", "[padrão: "),
    ("error:", "erro:"),
    ("tip:", "dica:"),
    ("the following required arguments were not provided:", "faltou informar:"),
    ("unrecognized subcommand", "comando desconhecido:"),
    ("some similar subcommands exist:", "comandos parecidos:"),
    ("a similar subcommand exists:", "comando parecido:"),
    ("some similar arguments exist:", "opções parecidas:"),
    ("a similar argument exists:", "opção parecida:"),
    ("a similar value exists:", "valor parecido:"),
    ("unexpected argument", "argumento desconhecido:"),
    ("invalid value", "valor inválido:"),
    ("a value is required for", "faltou o valor de"),
    ("the argument", "o argumento"),
    ("For more information, try", "Para saber mais, use"),
];

fn portuguese(text: &str) -> String {
    let mut out = PT.iter().fold(text.to_string(), |t, (en, pt)| t.replace(en, pt));
    for (en, pt) in [(" cannot be used with", " não pode ser usado com"), (" but none was supplied", ""), (" cannot be used multiple times", " só pode aparecer uma vez"), (" found\n", "\n"), (" for ", " em ")] {
        out = out.replace(en, pt);
    }
    out
}

/// Mostra a ajuda, a versão ou o erro de digitação e devolve o código de saída.
pub fn usage(e: &clap::Error) -> Result<u8> {
    use std::io::{IsTerminal, Write};
    let text = e.render();
    let color = if e.use_stderr() { std::io::stderr().is_terminal() } else { std::io::stdout().is_terminal() };
    let text = portuguese(&if color && std::env::var_os("NO_COLOR").is_none() { text.ansi().to_string() } else { text.to_string() });
    // quem lê a ajuda pode fechar o pipe antes do fim (`| head`)
    let _ = if e.use_stderr() { write!(std::io::stderr(), "{text}") } else { write!(std::io::stdout(), "{text}") };
    Ok(e.exit_code() as u8)
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Mostra o que está no ar: serviço, painel, proxy, Docker, ferramentas e projetos.
    #[command(after_help = "Sai com 3 quando algo essencial está parado.\nExemplos:\n  rustberth status\n  rustberth status --json | jq .level")]
    Status,
    /// Confere dependências, portas, permissões, certificados e disco, com o conserto de cada item.
    #[command(after_help = "Sai com 3 quando falta algo obrigatório.\nExemplo:\n  rustberth doctor")]
    Doctor,
    /// Lê e altera a configuração do servidor.
    #[command(subcommand, after_help = "Exemplos:\n  rustberth config list\n  rustberth config get listen\n  rustberth config set auto_update sim\n  rustberth config set listen 127.0.0.1:8080 --restart\n  rustberth config set limits.meu-app.memory_mb 512")]
    Config(ConfigCmd),
    /// Controla o serviço do RustBerth.
    #[command(subcommand, after_help = "Exemplos:\n  rustberth service restart\n  rustberth service stop --yes")]
    Service(ServiceCmd),
    /// Lista os projetos ou, com um nome, os deploys dele.
    #[command(after_help = "Exemplos:\n  rustberth projects\n  rustberth projects meu-app")]
    Projects {
        /// Nome curto ou id do projeto.
        project: Option<String>,
    },
    /// Publica um projeto e acompanha o log até o fim.
    #[command(after_help = "Exemplos:\n  rustberth deploy meu-app\n  rustberth deploy meu-app --ref develop\n  rustberth deploy meu-app --no-wait --json")]
    Deploy {
        /// Nome curto ou id do projeto.
        project: String,
        /// Branch, tag ou commit (projetos do GitHub ou git).
        #[arg(long = "ref")]
        git_ref: Option<String>,
        /// Não espera o deploy terminar.
        #[arg(long)]
        no_wait: bool,
    },
    /// Leva um preview para a produção.
    #[command(after_help = "Sem o id, usa o último preview pronto.\nExemplos:\n  rustberth promote meu-app\n  rustberth promote meu-app 3f2a9c")]
    Promote {
        project: String,
        /// Id do deploy de preview, ou o começo dele.
        deploy: Option<String>,
        #[arg(long)]
        no_wait: bool,
    },
    /// Volta a produção para uma versão anterior.
    #[command(after_help = "Sem o id, volta para a versão que estava no ar antes da atual.\nExemplos:\n  rustberth rollback meu-app\n  rustberth rollback meu-app 3f2a9c --yes")]
    Rollback {
        project: String,
        /// Id do deploy, ou o começo dele.
        deploy: Option<String>,
    },
    /// Mostra os logs de build, de execução ou do próprio RustBerth.
    #[command(after_help = "Exemplos:\n  rustberth logs meu-app --follow\n  rustberth logs meu-app --build\n  rustberth logs meu-app --since 2h --grep erro\n  rustberth logs --server")]
    Logs(logs::LogArgs),
    /// Atualiza o RustBerth. Se a versão nova não responder, a anterior volta sozinha.
    #[command(after_help = "Exemplos:\n  rustberth update --check\n  rustberth update")]
    Update {
        /// Só diz se há versão nova.
        #[arg(long)]
        check: bool,
        /// Mostra o andamento ou o resultado da última atualização.
        #[arg(long, conflicts_with = "check")]
        progress: bool,
    },
    /// Guarda ou restaura configuração, banco e, se quiser, projetos.
    #[command(after_help = "Exemplos:\n  rustberth backup\n  rustberth backup create --projects --output /mnt/copia.tar.gz\n  rustberth backup list\n  rustberth backup restore /mnt/copia.tar.gz")]
    Backup {
        #[command(subcommand)]
        cmd: Option<BackupCmd>,
    },
    /// Instala o que falta e registra o RustBerth para iniciar com o sistema.
    #[command(after_help = "Pode ser repetido: o que está pronto é pulado.\nExemplos:\n  rustberth setup\n  rustberth setup --check\n  rustberth setup --only docker\n  rustberth setup --yes --skip go,rust")]
    Setup {
        /// Só confere, sem instalar nada.
        #[arg(long)]
        check: bool,
        /// Só estes itens, separados por vírgula.
        #[arg(long, value_delimiter = ',', value_name = "ITENS")]
        only: Vec<String>,
        /// Todos menos estes.
        #[arg(long, value_delimiter = ',', value_name = "ITENS")]
        skip: Vec<String>,
        /// Token do Cloudflare Tunnel (instala o cloudflared como serviço).
        #[arg(long)]
        tunnel_token: Option<String>,
    },
    /// Mostra o endereço do painel e, no primeiro acesso, o link com o código.
    #[command(after_help = "Exemplos:\n  rustberth link\n  rustberth link --login")]
    Link {
        /// Gera um link que entra sem senha. Vale uma vez, por um minuto.
        #[arg(long)]
        login: bool,
    },
    /// Cria um usuário do painel ou redefine a senha dele (com o servidor rodando).
    User {
        /// Nome do usuário.
        name: String,
    },
    /// Remove o RustBerth, perguntando o que manter no servidor.
    #[command(after_help = "Exemplos:\n  rustberth uninstall\n  rustberth uninstall --yes --keep projetos,config")]
    Uninstall {
        /// O que manter: projetos,config,logs,ferramentas (ou `tudo`, `nada`).
        #[arg(long, value_name = "LISTA")]
        keep: Option<String>,
    },
    /// Gera o complemento de comandos para o terminal.
    #[command(after_help = "Exemplos:\n  rustberth completions bash > ~/.local/share/bash-completion/completions/rustberth\n  rustberth completions zsh > \"${fpath[1]}/_rustberth\"\n  rustberth completions powershell >> $PROFILE")]
    Completions { shell: clap_complete::Shell },
    /// Cria rustberth.toml, pasta de dados e chave mestra.
    Init {
        /// Pasta de dados (padrão: ./data).
        #[arg(long, default_value = "data")]
        data_dir: PathBuf,
    },
    /// Servidor principal: API, painel, builds e drivers.
    Serve {
        /// Iniciado pelo gerenciador de serviços do Windows.
        #[arg(long, hide = true)]
        service: bool,
    },
    /// Agente desktop (Windows): executa processos na sessão interativa do usuário.
    Agent,
    /// Atende o pedido de atualização ou remoção feito pelo painel.
    #[command(hide = true)]
    Helper,
    #[command(hide = true)]
    DbBackup,
    #[command(hide = true)]
    DbRestore { file: PathBuf },
    #[command(hide = true)]
    Cleanup {
        #[arg(long)]
        keep: String,
    },
    #[command(subcommand, hide = true)]
    Local(local::LocalCmd),
    #[command(hide = true)]
    Bridge,
}

#[derive(Subcommand)]
pub enum ConfigCmd {
    /// Mostra todas as chaves e os valores.
    List,
    /// Mostra o valor de uma chave.
    Get { key: String },
    /// Altera uma chave, depois de validar e mostrar o que muda.
    Set {
        key: String,
        /// Vazio ("") limpa o valor.
        #[arg(allow_hyphen_values = true)]
        value: String,
        /// Reinicia o serviço, se a mudança precisar.
        #[arg(long)]
        restart: bool,
    },
}

#[derive(Subcommand)]
pub enum BackupCmd {
    /// Cria um backup (é o padrão).
    Create {
        /// Inclui código, versões e arquivos dos projetos.
        #[arg(long)]
        projects: bool,
        /// Onde gravar. Padrão: a pasta de backups do RustBerth.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Lista os backups guardados.
    List,
    /// Volta para um backup.
    Restore { file: PathBuf },
}

#[derive(Subcommand)]
pub enum ServiceCmd {
    /// Inicia o serviço.
    Start,
    /// Para o serviço. O painel, os domínios e os processos nativos saem do ar.
    Stop,
    /// Para e inicia de novo.
    Restart,
    /// Cria e inicia o serviço. A senha do usuário vem pela entrada padrão.
    #[cfg(windows)]
    #[command(hide = true)]
    Install {
        #[arg(long)]
        user: String,
    },
    #[cfg(windows)]
    #[command(hide = true)]
    Uninstall,
}

/// Executa um comando e devolve o resultado. `serve`, `agent` e os internos ficam no `main`.
pub async fn exec(cmd: Cmd, cx: &Cx, explicit: bool) -> Result<Reply> {
    match cmd {
        Cmd::Status => status::status(cx).await,
        Cmd::Doctor => status::doctor(cx).await,
        Cmd::Config(ConfigCmd::List) => settings::list(cx).await,
        Cmd::Config(ConfigCmd::Get { key }) => settings::get(cx, &key).await,
        Cmd::Config(ConfigCmd::Set { key, value, restart }) => settings::set(cx, &key, &value, restart).await,
        Cmd::Service(c) => service(cx, &c).await,
        Cmd::Projects { project } => deploys::projects(cx, project.as_deref()).await,
        Cmd::Deploy { project, git_ref, no_wait } => deploys::deploy(cx, &project, git_ref.as_deref(), !no_wait).await,
        Cmd::Promote { project, deploy, no_wait } => deploys::promote(cx, &project, deploy.as_deref(), !no_wait).await,
        Cmd::Rollback { project, deploy } => deploys::rollback(cx, &project, deploy.as_deref()).await,
        Cmd::Logs(a) => logs::run(cx, &a).await,
        Cmd::Update { check, progress } => update(cx, check, progress).await,
        Cmd::Backup { cmd } => match cmd.unwrap_or(BackupCmd::Create { projects: false, output: None }) {
            BackupCmd::Create { projects, output } => backup::create_cmd(cx, projects, output.as_deref()).await,
            BackupCmd::List => backup::list_cmd(cx).await,
            BackupCmd::Restore { file } => backup::restore_cmd(cx, &file).await,
        },
        Cmd::Setup { check, only, skip, tunnel_token } => setup(cx, explicit, check, only, skip, tunnel_token).await,
        Cmd::Link { login } => link(cx, login).await,
        Cmd::User { name } => {
            let cfg = cx.cfg()?;
            let password = match cx.secret("password") {
                Some(p) => p,
                None if cx.json => bail!("informe a senha"),
                None => tokio::task::spawn_blocking(system::ask_password).await??,
            };
            system::save_user(&cfg, &name, &password).await?;
            Ok(Reply::done(format!("✓ {name} pode entrar no painel com a senha nova")))
        }
        Cmd::Uninstall { keep } => uninstall(cx, keep.as_deref()).await,
        Cmd::Completions { shell } => {
            let mut out = vec![];
            clap_complete::generate(shell, &mut <Cli as clap::CommandFactory>::command(), "rustberth", &mut out);
            let text = String::from_utf8(out)?;
            Ok(Reply::new(json!(text), text.trim_end()))
        }
        Cmd::Init { data_dir } => {
            init(&cx.config_path, &data_dir)?;
            Ok(Reply::done(format!("✓ criado {}\n  agora rode `rustberth serve` e abra o painel", cx.config_path.display())))
        }
        _ => bail!("este comando não pode ser usado aqui"),
    }
}

async fn service(cx: &Cx, cmd: &ServiceCmd) -> Result<Reply> {
    let (action, effect, done) = match cmd {
        ServiceCmd::Start => (svc::Action::Start, None, "✓ serviço iniciado"),
        ServiceCmd::Stop => (
            svc::Action::Stop,
            Some("O painel, os domínios, os sites estáticos e os processos nativos saem do ar até você iniciar de novo. Os containers continuam."),
            "✓ serviço parado",
        ),
        ServiceCmd::Restart => (
            svc::Action::Restart,
            Some("O painel, os domínios, os sites estáticos e os processos nativos param por alguns segundos. Os containers continuam."),
            "✓ serviço reiniciado",
        ),
        #[cfg(windows)]
        _ => bail!("este comando não pode ser usado aqui"),
    };
    helper::need_admin("service")?;
    if let Some(e) = effect {
        cx.confirm(e)?;
    }
    tokio::task::spawn_blocking(move || svc::control(action)).await??;
    if action != svc::Action::Stop {
        // iniciar não basta: o painel precisa responder
        let cfg = cx.cfg()?;
        if !helper::healthy(&cfg, updates::CURRENT, std::time::Duration::from_secs(30)).await {
            let why = tokio::task::spawn_blocking(move || svc::failure_reason(Some(&cfg))).await?;
            bail!("o serviço iniciou, mas o painel não respondeu. {}", why.unwrap_or_else(|| "Veja `rustberth logs --server`".into()));
        }
    }
    Ok(Reply::done(done))
}

async fn update(cx: &Cx, check: bool, progress: bool) -> Result<Reply> {
    if progress {
        let s = helper::state();
        let text = s.as_ref().map_or_else(|| "nenhuma atualização até agora".to_string(), |s| format!("{}: {}{}", s.at, s.step, s.error.as_ref().map_or_else(String::new, |e| format!(" ({e})"))));
        return Ok(Reply::new(serde_json::to_value(&s)?, text));
    }
    if check {
        let cfg = cx.cfg().map(|c| c.update).unwrap_or_default();
        let r = updates::latest(&reqwest::Client::new(), &cfg).await?;
        let new = r.as_ref().filter(|r| updates::is_newer(&r.version, updates::CURRENT));
        let text = match new {
            Some(r) => format!("Há uma versão nova: {} (instalada: {})\n{}", r.version, updates::CURRENT, r.url),
            None => format!("✓ {} é a última versão", updates::CURRENT),
        };
        return Ok(Reply::new(json!({ "current": updates::CURRENT, "available": new.is_some(), "latest": r }), text));
    }
    helper::need_admin("update")?;
    cx.confirm("O RustBerth baixa e instala a última versão. O painel, os domínios e os processos nativos param por alguns segundos.")?;
    if cfg!(windows) || cx.json {
        // no Windows o instalador encerra este executável: quem continua é a cópia
        helper::detach(&cx.config_path, &helper::Request::Update)?;
        return Ok(Reply::new(json!({ "started": true }), "Atualizando em segundo plano. Acompanhe com `rustberth update --progress`."));
    }
    helper::update(&cx.config_path).await?;
    Ok(Reply::new(serde_json::to_value(helper::state())?, ""))
}

async fn uninstall(cx: &Cx, keep: Option<&str>) -> Result<Reply> {
    helper::need_admin("uninstall")?;
    let keep = match (keep.map(helper::Keep::parse).transpose()?, cx.yes) {
        (Some(k), true) => k,
        // sem dizer o que apagar, nada é apagado
        (None, true) => helper::Keep::default(),
        (_, false) if cx.json => bail!("remover o RustBerth tira todos os projetos do ar. Para confirmar, repita com --yes"),
        (_, false) => match helper::ask_keep()? {
            Some(k) => k,
            None => return Ok(Reply::done("Cancelado. Nada mudou.")),
        },
    };
    if cfg!(windows) || cx.json {
        helper::detach(&cx.config_path, &helper::Request::Uninstall { keep })?;
        return Ok(Reply::new(json!({ "started": true }), "Removendo em segundo plano. Leva cerca de um minuto."));
    }
    helper::uninstall(&cx.config_path, keep).await?;
    Ok(Reply::new(Value::Null, ""))
}

struct Forward(std::sync::Arc<dyn super::Out>);
impl installer::Sink for Forward {
    fn emit(&self, event: &installer::Event) {
        self.0.event("", serde_json::to_value(event).unwrap_or_default());
    }
}

async fn setup(cx: &Cx, explicit: bool, check: bool, only: Vec<String>, skip: Vec<String>, tunnel_token: Option<String>) -> Result<Reply> {
    installer::check_ids(&only)?;
    installer::check_ids(&skip)?;
    // setup sem --config mira sempre a instalação de sistema
    let path = if explicit { cx.config_path.clone() } else { config::system_config_path() };
    let options = installer::Options { only, skip, tunnel_token: tunnel_token.or_else(|| cx.secret("tunnel_token")), password: cx.secret("password") };
    let (json, yes, out) = (cx.json, cx.yes, cx.out.clone());
    if check {
        let plan = tokio::task::spawn_blocking(move || installer::Engine::new(&path, options, &Forward(out)).check()).await?;
        let code = if plan.items.iter().any(|i| i.required && i.todo()) { super::EXIT_DOWN } else { 0 };
        return Ok(Reply { data: serde_json::to_value(&plan)?, text: system::plan_text(&plan), code });
    }
    #[cfg(windows)]
    if !helper::is_admin() && !json {
        system::elevate_setup(&path)?;
        return Ok(Reply::done("O setup continua na janela de administrador."));
    }
    helper::need_admin("setup")?;
    let done = tokio::task::spawn_blocking(move || {
        if json {
            Ok(installer::Engine::new(&path, options, &Forward(out)).apply())
        } else {
            system::setup(&path, options, yes)
        }
    })
    .await??;
    if !json {
        if let Ok(cfg) = config::Config::load(&if explicit { cx.config_path.clone() } else { config::system_config_path() }) {
            println!("{}", system::link_text(&cfg));
        }
    }
    Ok(Reply { code: u8::from(!done.failed.is_empty()), data: serde_json::to_value(&done)?, text: String::new() })
}

async fn link(cx: &Cx, login: bool) -> Result<Reply> {
    let cfg = cx.cfg()?;
    let url = cfg.local_url();
    let c = cfg.clone();
    let first = tokio::task::spawn_blocking(move || system::wait_first_access(&c.local_url())).await?;
    let first = first.with_context(|| format!("o RustBerth não respondeu em {url}. Veja `rustberth status`"))?;
    if first {
        let link = crate::auth::setup_link(&cfg);
        return Ok(Reply::new(json!({ "url": url, "link": link, "first_access": true }), system::link_text(&cfg)));
    }
    if login {
        let path = cx.api()?.post("/auth/ticket", json!({ "next": cx.input["next"] })).await?;
        let link = format!("{url}{}", path["path"].as_str().context("resposta inválida")?);
        return Ok(Reply::new(json!({ "url": url, "link": link, "first_access": false }), format!("Entra sem senha, uma vez, no próximo minuto:\n\n    {link}\n")));
    }
    Ok(Reply::new(json!({ "url": url, "link": url, "first_access": false }), system::link_text(&cfg)))
}

fn init(config_path: &Path, data_dir: &Path) -> Result<()> {
    if config_path.exists() {
        bail!("{} já existe", config_path.display());
    }
    std::fs::create_dir_all(data_dir)?;
    let data_dir = std::fs::canonicalize(data_dir)?;
    // remove o prefixo \\?\ que o canonicalize adiciona no Windows
    let data_dir = PathBuf::from(data_dir.display().to_string().trim_start_matches(r"\\?\"));
    std::fs::write(config_path, config::template(&data_dir))?;
    crate::crypto::SecretBox::load_or_create(&data_dir.join("master.key"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn comandos_validos() {
        Cli::command().debug_assert();
        for ok in [
            vec!["status", "--json"],
            vec!["setup", "--yes", "--skip", "go,rust"],
            vec!["uninstall", "-y", "--keep", "nada"],
            vec!["backup"],
            vec!["logs", "--server"],
            vec!["logs", "app", "-f", "--since", "2h"],
            vec!["config", "set", "public_url", ""],
        ] {
            assert!(Cli::try_parse_from(std::iter::once("rustberth").chain(ok.iter().copied())).is_ok(), "{ok:?}");
        }
        assert!(Cli::try_parse_from(["rustberth", "logs"]).is_err());
    }

    #[test]
    fn ajuda_e_erros_em_portugues() {
        fn visit(c: &mut clap::Command) {
            let help = portuguese(&c.render_long_help().to_string());
            for en in ["Usage", "Options", "Commands", "Arguments", "Print ", "possible values", "[default"] {
                assert!(!help.contains(en), "{}: {en}\n{help}", c.get_name());
            }
            c.get_subcommands_mut().for_each(visit);
        }
        let mut c = Cli::command();
        c.build();
        visit(&mut c);
        for (args, want) in [
            (vec!["deploy"], "erro: faltou informar:"),
            (vec!["statu"], "erro: comando desconhecido: 'statu'"),
            (vec!["status", "--xx"], "erro: argumento desconhecido: '--xx'\n"),
            (vec!["completions", "foo"], "erro: valor inválido: 'foo' em '"),
        ] {
            let e = Cli::try_parse_from(std::iter::once("rustberth").chain(args)).err().unwrap();
            let text = portuguese(&e.render().to_string());
            assert!(text.starts_with(want), "{text}");
            assert!(text.contains("Para saber mais, use '--help'."), "{text}");
        }
    }

    #[test]
    fn todo_comando_visivel_tem_ajuda() {
        for c in Cli::command().get_subcommands().filter(|c| !c.is_hide_set()) {
            assert!(c.get_about().is_some(), "{}", c.get_name());
        }
    }
}
