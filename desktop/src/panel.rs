//! O aplicativo: estado, projetos, logs, configuração, dependências, backup e atualização.

use crate::{
    client::{Client, Msg},
    os,
    setup::{sentence, Plan},
    tray::{self, Level},
    ui::*,
};
use iced::{
    task,
    widget::{column, container, row, text, Space},
    Alignment, Element, Length, Task,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Projects,
    Logs,
    Config,
    Tools,
    Backup,
    About,
}

const PAGES: [(Page, &str, Icon); 7] = [
    (Page::Home, "Início", Icon::house),
    (Page::Projects, "Projetos", Icon::boxes),
    (Page::Logs, "Logs", Icon::logs),
    (Page::Config, "Configuração", Icon::settings),
    (Page::Tools, "Dependências", Icon::wrench),
    (Page::Backup, "Backup", Icon::archive),
    (Page::About, "Atualização", Icon::download),
];

/// De onde vêm os logs na tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Server,
    Runtime(String),
    Build(String),
}

const PERIODS: [(&str, &str); 4] = [("", "Últimas linhas"), ("1h", "1 hora"), ("24h", "24 horas"), ("7d", "7 dias")];

/// Uma ação que muda algo: só roda depois de a pessoa ler o efeito.
#[derive(Debug, Clone)]
pub struct Ask {
    title: String,
    effect: String,
    label: &'static str,
    danger: bool,
    args: Vec<String>,
}

type Answer = Result<(u8, Value), String>;

pub struct Panel {
    page: Page,
    client: Option<Client>,
    admin: Option<Client>,
    offline: Option<String>,
    status: Option<Value>,
    asking: bool,
    config: Vec<Value>,
    drafts: HashMap<String, String>,
    plan: Option<Plan>,
    backups: Option<Vec<Value>>,
    with_projects: bool,
    source: Source,
    period: &'static str,
    logs: VecDeque<String>,
    follow: Option<task::Handle>,
    ask: Option<Ask>,
    working: Option<String>,
    said: Option<(bool, String)>,
    page_error: Option<String>,
    updating: bool,
    autostart: bool,
    ticks: u32,
}

#[derive(Debug, Clone)]
pub enum Message {
    Connected(Result<Client, String>),
    Unlock,
    Unlocked(Result<Client, String>),
    Tick,
    Status(Answer),
    Go(Page),
    Loaded(Page, Answer),
    Reload,
    Draft(String, String),
    SaveKey(String),
    Pick(Source),
    Period(&'static str),
    Log(Msg),
    CopyLogs,
    Ask(Ask),
    Cancel,
    Do,
    Did(Option<Client>, Answer),
    WithProjects(bool),
    ChooseBackup(String, String),
    OpenPanel(&'static str),
    Link(Answer),
    OpenUrl(String),
    Setup(&'static str),
    Autostart(bool),
    Dismiss,
    Tray(tray::Action),
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(ToString::to_string).collect()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

impl Panel {
    /// `update`: a cópia que o Windows abre para atualizar já começa atualizando.
    pub fn new(update: bool) -> (Self, Task<Message>) {
        let mut p = Self {
            page: if update { Page::About } else { Page::Home },
            client: None,
            admin: None,
            offline: None,
            status: None,
            asking: false,
            config: vec![],
            drafts: HashMap::new(),
            plan: None,
            backups: None,
            with_projects: false,
            source: Source::Server,
            period: "",
            logs: VecDeque::new(),
            follow: None,
            ask: None,
            working: None,
            said: None,
            page_error: None,
            updating: false,
            autostart: os::autostart(),
            ticks: 0,
        };
        let mut t = vec![Task::perform(Client::connect(false), Message::Connected)];
        if update {
            p.updating = true;
            p.working = Some("Atualizar o RustBerth".into());
            t.push(p.elevated(args(&["update"])));
        }
        (p, Task::batch(t))
    }

    fn best(&self) -> Option<&Client> {
        self.admin.as_ref().filter(|c| c.alive()).or(self.client.as_ref())
    }

    fn call(&self, a: &[&str], done: impl Fn(Answer) -> Message + Send + 'static) -> Task<Message> {
        let Some(c) = self.best().cloned() else { return Task::none() };
        Task::perform(c.call(args(a), Value::Null), done)
    }

    fn refresh(&mut self) -> Task<Message> {
        if self.asking {
            return Task::none();
        }
        if self.best().is_none_or(|c| !c.alive()) {
            // o motor foi trocado (atualização) ou encerrou: conecta de novo
            self.asking = true;
            return Task::perform(Client::connect(false), Message::Connected);
        }
        self.asking = true;
        self.call(&["status"], Message::Status)
    }

    /// Faltam permissões para ler a configuração e os projetos?
    fn limited(&self) -> bool {
        self.status.as_ref().is_some_and(|v| v["limited"] == true)
    }

    fn level(&self) -> Level {
        if self.offline.is_some() { Level::Down } else { Level::parse(self.status.as_ref().and_then(|v| v["level"].as_str())) }
    }

    fn load(&mut self) -> Task<Message> {
        self.page_error = None;
        let page = self.page;
        let a: &[&str] = match page {
            Page::Config => &["config", "list"],
            Page::Tools => &["setup", "--check"],
            Page::Backup => &["backup", "list"],
            Page::About => &["update", "--check"],
            Page::Logs => return self.follow_logs(),
            Page::Home | Page::Projects => return self.refresh(),
        };
        self.call(a, move |r| Message::Loaded(page, r))
    }

    fn follow_logs(&mut self) -> Task<Message> {
        self.logs.clear();
        self.follow = None;
        self.page_error = None;
        let Some(c) = self.best() else { return Task::none() };
        let mut a = vec!["logs", "--follow", "-n", "500"];
        match &self.source {
            Source::Server => a.push("--server"),
            Source::Runtime(p) => a.push(p),
            Source::Build(p) => a.extend([p.as_str(), "--build"]),
        }
        if !self.period.is_empty() {
            a.extend(["--since", self.period]);
        }
        let (t, h) = Task::run(c.stream(&a, Value::Null), Message::Log).abortable();
        self.follow = Some(h.abort_on_drop());
        t
    }

    /// Roda como administrador. No Linux a permissão vale até fechar o app; no Windows ela é
    /// pedida a cada ação.
    fn elevated(&mut self, a: Vec<String>) -> Task<Message> {
        #[cfg(windows)]
        if !os::is_admin() {
            return Task::perform(async move { tokio::task::spawn_blocking(move || os::run_admin(&a)).await.unwrap_or_else(|e| Err(e.to_string())) }, |r| Message::Did(None, r));
        }
        let have = self.admin.clone().filter(Client::alive);
        Task::perform(
            async move {
                let c = match have {
                    Some(c) => c,
                    None => match Client::connect(true).await {
                        Ok(c) => c,
                        Err(e) => return (None, Err(e)),
                    },
                };
                let mut a = a;
                a.push("--yes".into());
                let r = c.clone().call(a, Value::Null).await;
                (Some(c), r)
            },
            |(c, r)| Message::Did(c, r),
        )
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Connected(Ok(c)) => {
                let first = self.client.is_none();
                self.client = Some(c);
                self.offline = None;
                self.asking = false;
                let t = self.refresh();
                if first && self.page != Page::Home { Task::batch([t, self.load()]) } else { t }
            }
            Message::Connected(Err(e)) => {
                self.asking = false;
                self.offline = Some(e);
                tray::set(Level::Down);
                Task::none()
            }
            Message::Unlock => {
                #[cfg(windows)]
                if os::relaunch_admin("--replace") {
                    return iced::exit();
                }
                Task::perform(Client::connect(true), Message::Unlocked)
            }
            Message::Unlocked(Ok(c)) => {
                self.admin = Some(c);
                self.asking = false;
                self.said = None;
                Task::batch([self.refresh(), self.load()])
            }
            Message::Unlocked(Err(e)) => {
                self.said = Some((false, sentence(&e)));
                Task::none()
            }
            Message::Tick => {
                self.ticks += 1;
                if self.updating {
                    self.watch_update();
                }
                if self.ticks % 10 == 1 { self.refresh() } else { Task::none() }
            }
            Message::Status(r) => {
                self.asking = false;
                match r {
                    Ok((_, v)) => {
                        if let Some(old) = &self.status {
                            for (t, b) in changes(old, &v) {
                                os::notify(&t, &b);
                            }
                        }
                        self.status = Some(v);
                        self.offline = None;
                    }
                    Err(e) => self.offline = Some(e),
                }
                tray::set(self.level());
                Task::none()
            }
            Message::Go(p) => {
                self.page = p;
                self.follow = None;
                self.said = None;
                self.load()
            }
            Message::Reload => self.load(),
            Message::Loaded(p, r) => {
                if p != self.page {
                    return Task::none();
                }
                match r {
                    Err(e) => self.page_error = Some(e),
                    Ok((_, v)) => match p {
                        Page::Config => {
                            self.config = v.as_array().cloned().unwrap_or_default();
                            self.drafts.clear();
                        }
                        Page::Tools => self.plan = serde_json::from_value(v).ok(),
                        Page::Backup => self.backups = v.as_array().cloned(),
                        Page::About => {
                            if let Some(st) = &mut self.status {
                                st["checked"] = v;
                            }
                        }
                        _ => {}
                    },
                }
                Task::none()
            }
            Message::Draft(k, v) => {
                self.drafts.insert(k, v);
                Task::none()
            }
            Message::SaveKey(k) => {
                self.ask = self.key_change(&k);
                Task::none()
            }
            Message::Pick(src) => {
                self.source = src;
                self.page = Page::Logs;
                self.follow_logs()
            }
            Message::Period(p) => {
                self.period = p;
                self.follow_logs()
            }
            Message::Log(Msg::Event(v)) => {
                if self.logs.len() >= 2000 {
                    self.logs.pop_front();
                }
                self.logs.push_back(s(&v["line"]).to_string());
                Task::none()
            }
            Message::Log(Msg::Done(r)) => {
                self.page_error = r.err();
                Task::none()
            }
            Message::CopyLogs => iced::clipboard::write(self.logs.iter().cloned().collect::<Vec<_>>().join("\n")),
            Message::Ask(a) => {
                self.ask = Some(a);
                Task::none()
            }
            Message::Cancel => {
                self.ask = None;
                Task::none()
            }
            Message::Do => {
                let Some(a) = self.ask.take() else { return Task::none() };
                // no Windows o instalador fecha o app: quem acompanha é uma cópia
                #[cfg(windows)]
                if a.args[0] == "update" {
                    if os::relaunch_copy("--update").unwrap_or(false) {
                        return iced::exit();
                    }
                    self.said = Some((false, "A permissão de administrador não foi dada.".into()));
                    return Task::none();
                }
                self.updating = a.args[0] == "update";
                self.working = Some(a.title);
                self.said = None;
                self.elevated(a.args)
            }
            Message::Did(c, r) => {
                if c.is_some() {
                    self.admin = c;
                }
                match r {
                    Ok(_) if self.updating => return Task::none(),
                    Ok((_, v)) => self.said = Some((true, done_text(&v))),
                    Err(e) => {
                        self.updating = false;
                        self.said = Some((false, sentence(&e)));
                    }
                }
                self.working = None;
                self.asking = false;
                Task::batch([self.refresh(), self.load()])
            }
            Message::WithProjects(on) => {
                self.with_projects = on;
                Task::none()
            }
            Message::ChooseBackup(file, at) => {
                self.ask = Some(Ask {
                    title: "Restaurar backup".into(),
                    effect: format!("Usuários, variáveis, domínios e configuração voltam a ser os de {at}. O serviço para durante a troca. O estado de agora é guardado antes e volta sozinho se algo falhar."),
                    label: "Restaurar",
                    danger: true,
                    args: args(&["backup", "restore", &file]),
                });
                Task::none()
            }
            Message::OpenPanel(next) => {
                let Some(c) = self.best().cloned() else { return Task::none() };
                let c2 = c.clone();
                let plain = self.limited();
                Task::perform(
                    async move {
                        if plain {
                            return Err(String::new());
                        }
                        c2.call(args(&["link", "--login"]), json!({ "next": next })).await
                    },
                    Message::Link,
                )
            }
            Message::Link(Ok((_, v))) => {
                os::open_url(s(&v["link"]));
                Task::none()
            }
            // sem permissão para entrar direto, abre a tela de entrada
            Message::Link(Err(e)) => {
                let url = self.status.as_ref().map(|v| s(&v["panel"]["url"]).to_string()).unwrap_or_default();
                let up = self.status.as_ref().is_some_and(|v| v["panel"]["ok"] == true);
                if up {
                    os::open_url(&url);
                } else {
                    self.said = Some((false, if e.is_empty() { "O painel não está respondendo. Reinicie o serviço.".into() } else { sentence(&e) }));
                }
                Task::none()
            }
            Message::OpenUrl(u) => {
                os::open_url(&u);
                Task::none()
            }
            Message::Setup(mode) => {
                if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(mode).spawn()) {
                    self.said = Some((false, format!("Não consegui abrir o setup: {e}")));
                }
                Task::none()
            }
            Message::Autostart(on) => {
                match os::set_autostart(on) {
                    Ok(()) => self.autostart = on,
                    Err(e) => self.said = Some((false, format!("Não consegui mudar: {e}"))),
                }
                Task::none()
            }
            Message::Dismiss => {
                self.said = None;
                Task::none()
            }
            Message::Tray(a) => match a {
                tray::Action::Panel => self.update(Message::OpenPanel("/")),
                tray::Action::Restart => {
                    self.ask = Some(restart());
                    Task::none()
                }
                tray::Action::Logs => {
                    self.source = Source::Server;
                    self.update(Message::Go(Page::Logs))
                }
                _ => {
                    tray::set(self.level());
                    Task::none()
                }
            },
        }
    }

    fn watch_update(&mut self) {
        let Some(st) = os::helper_state().filter(|v| v["op"] == "update") else { return };
        let end = match st["step"].as_str() {
            Some("done") => (true, "RustBerth atualizado. Feche e abra este aplicativo para usar a versão nova.".to_string()),
            Some("rolled_back") => (false, format!("A versão nova não funcionou e a anterior voltou ao ar. {}", sentence(s(&st["error"])))),
            Some("failed") => (false, format!("A atualização não terminou. {}", sentence(s(&st["error"])))),
            _ => return,
        };
        // o resultado de uma atualização antiga não vale para esta
        if !recent(s(&st["at"])) {
            return;
        }
        self.updating = false;
        self.working = None;
        self.said = Some(end);
    }

    fn key_change(&self, k: &str) -> Option<Ask> {
        let new = self.drafts.get(k)?;
        let (before, restarts) = match self.config.iter().find(|c| c["key"] == k) {
            Some(c) => (shown(&c["value"]), c["restart"] == true),
            None => (self.limit(k).unwrap_or_else(|| "sem limite".into()), false),
        };
        let now = if new.trim().is_empty() { "(vazio)" } else { new.trim() };
        let mut effect = format!("De {before} para {now}.");
        let mut a = args(&["config", "set", k, new.trim()]);
        if restarts {
            effect += " O serviço reinicia para usar o valor novo: o painel, os domínios e os processos nativos param por alguns segundos.";
            a.push("--restart".into());
        }
        if k == "listen" && !["127.", "localhost", "[::1]"].iter().any(|h| now.starts_with(h)) {
            effect += " Com este endereço, outras máquinas da rede alcançam o painel, sem HTTPS.";
        }
        if k.starts_with("limits.") {
            effect += " Vale no próximo deploy ou reinício do projeto.";
        }
        Some(Ask { title: format!("Mudar {}", label(k)), effect, label: "Mudar", danger: false, args: a })
    }

    fn limit(&self, k: &str) -> Option<String> {
        let (slug, field) = k.strip_prefix("limits.")?.rsplit_once('.')?;
        let p = self.projects().iter().find(|p| p["slug"] == slug)?;
        let v = &p[if field == "cpu" { "cpu_limit" } else { "memory_limit_mb" }];
        (!v.is_null()).then(|| v.to_string())
    }

    fn projects(&self) -> &[Value] {
        self.status.as_ref().and_then(|v| v["projects"].as_array()).map_or(&[], Vec::as_slice)
    }

    // ------------------------------------------------------------ telas

    pub fn view(&self, p: Pal) -> Element<'_, Message> {
        let level = self.level();
        let mut nav = column![row![logo(28.0), text("RustBerth").size(16).font(bold())].spacing(11).align_y(Alignment::Center), Space::new().height(18)].spacing(2);
        for (page, name, ic) in PAGES {
            let on = page == self.page;
            nav = nav.push(bare(p, row![icon(ic, 16.0, if on { p.fg } else { p.fg3 }), text(name).size(BODY).color(if on { p.fg } else { p.fg2 })].spacing(11).align_y(Alignment::Center), on, Some(Message::Go(page))));
        }
        let nav = nav
            .push(Space::new().height(Length::Fill))
            .push(container(row![dot(level.color(p), 8.0), small(level.name(), p.fg2)].spacing(9).align_y(Alignment::Center)).padding([8, 12]))
            .push(btn(p, Kind::Primary, "Abrir painel", Some(Icon::external), Some(Message::OpenPanel("/"))));
        let side = container(nav).padding([22, 14]).width(210).height(Length::Fill).style(filled(p.side));

        let page = match self.page {
            Page::Home => self.home(p),
            Page::Projects => self.projects_page(p),
            Page::Logs => self.logs_page(p),
            Page::Config => self.config_page(p),
            Page::Tools => self.tools_page(p),
            Page::Backup => self.backup_page(p),
            Page::About => self.about_page(p),
        };
        let mut c = column![].spacing(12);
        if let Some(w) = &self.working {
            c = c.push(note(p, p.accent, Icon::loader, format!("{w}: em andamento.")));
        }
        if let Some((ok, t)) = &self.said {
            c = c.push(row![note(p, if *ok { p.ok } else { p.err }, if *ok { Icon::check } else { Icon::alert }, t), btn(p, Kind::Ghost, "Ok", None, Some(Message::Dismiss))].spacing(8).align_y(Alignment::Center));
        }
        let main = container(c.push(page)).padding([26, 30]).width(Length::Fill).height(Length::Fill).style(filled(p.bg));
        let base: Element<_> = row![side, main].into();
        match &self.ask {
            Some(a) => modal(
                p,
                base,
                column![
                    heading(&a.title),
                    body(&a.effect, p.fg2),
                    row![
                        Space::new().width(Length::Fill),
                        btn(p, Kind::Plain, "Cancelar", None, Some(Message::Cancel)),
                        btn(p, if a.danger { Kind::Danger } else { Kind::Primary }, a.label, None, Some(Message::Do))
                    ]
                    .spacing(10),
                ]
                .spacing(14)
                .into(),
            ),
            None => base,
        }
    }

    fn locked(&self, p: Pal) -> Element<'_, Message> {
        let why = if cfg!(windows) {
            "Este usuário não pode ler a configuração do RustBerth. Abra como administrador para ver projetos, logs e configuração."
        } else {
            "Projetos, logs e configuração são só do administrador. Desbloqueie com a sua senha: vale até você fechar o aplicativo. Para não pedir sempre, coloque seu usuário no grupo rustberth."
        };
        card(p, row![icon(Icon::lock, 18.0, p.accent), container(small(why, p.fg2)).width(Length::Fill), btn(p, Kind::Primary, if cfg!(windows) { "Abrir como administrador" } else { "Desbloquear" }, Some(Icon::unlock), Some(Message::Unlock))].spacing(14).align_y(Alignment::Center))
    }

    fn home(&self, p: Pal) -> Element<'_, Message> {
        let level = self.level();
        let idle = self.working.is_none();
        let head = |t: &str, sub: String| row![container(dot(level.color(p), 12.0)).padding([10, 0]), column![title(t), body(sub, p.fg2)].spacing(2).width(Length::Fill)].spacing(14);
        if let Some(e) = &self.offline {
            return column![head("Não consegui falar com o RustBerth", sentence(e)), row![btn(p, Kind::Primary, "Verificar e reparar", Some(Icon::wrench), Some(Message::Setup("--setup")))]].spacing(18).into();
        }
        let Some(v) = &self.status else { return body("Verificando…", p.fg2) };
        let (t, sub) = match level {
            Level::Ok => ("Tudo no ar", "Serviço, painel, proxy e projetos funcionando.".to_string()),
            Level::Attention => ("No ar, com avisos", "Os projetos funcionam. Veja abaixo o que pede cuidado.".into()),
            _ => ("Parado", "Algo essencial não está funcionando.".into()),
        };
        let svc = &v["service"];
        let up = svc["active"] == true;
        let known = svc["installed"] == true;
        let mut buttons = row![btn(p, if level == Level::Down { Kind::Primary } else { Kind::Plain }, if up { "Reiniciar serviço" } else { "Iniciar serviço" }, Some(if up { Icon::refresh } else { Icon::play }), (known && idle).then(|| Message::Ask(if up { restart() } else { start() })))].spacing(10);
        if up {
            buttons = buttons.push(btn(p, Kind::Plain, "Parar", Some(Icon::square), idle.then(|| Message::Ask(stop()))));
        }
        buttons = buttons.push(btn(p, Kind::Ghost, "Ver logs", Some(Icon::logs), Some(Message::Pick(Source::Server))));

        let problems: Vec<Element<_>> = v["problems"].as_array().into_iter().flatten().map(|x| note(p, if level == Level::Down { p.err } else { p.warn }, Icon::alert, sentence(s(x)))).collect();
        let light = |ok: bool| if ok { p.ok } else { p.err };
        let line = |color, name: &'static str, val: String| -> Element<'_, Message> { row![dot(color, 8.0), container(body(name, p.fg)).width(120), small(val, p.fg2)].spacing(12).align_y(Alignment::Center).into() };
        let mut rows = vec![
            line(if known { light(up) } else { p.fg3 }, "Serviço", if up { "Ativo, inicia com o sistema".into() } else if known { "Parado".into() } else { "Não instalado".into() }),
            line(light(v["panel"]["ok"] == true), "Painel", s(&v["panel"]["url"]).into()),
        ];
        if self.limited() {
            return scroll(p, column![head(t, sub), buttons, column(problems).spacing(8), list(p, rows), self.locked(p)].spacing(18)).height(Length::Fill).into();
        }
        rows.push(line(light(v["proxy"]["ok"] == true), "Proxy", s(&v["proxy"]["listen"]).into()));
        rows.push(line(light(v["docker"]["ok"] == true), "Docker", v["docker"]["version"].as_str().unwrap_or("Não respondeu").into()));
        let tools: Vec<String> = v["toolchains"].as_array().into_iter().flatten().filter_map(|t| Some(format!("{} {}", t["name"].as_str()?, t["version"].as_str()?))).collect();
        rows.push(row![dot(p.fg3, 8.0), container(body("Ferramentas", p.fg)).width(120), small(if tools.is_empty() { "Nenhuma".into() } else { tools.join(", ") }, p.fg2)].spacing(12).align_y(Alignment::Center).into());

        let m = &v["machine"];
        let gb = |x: &Value| x.as_f64().unwrap_or(0.0) / 1e9;
        let cpu = m["cpu"].as_f64().unwrap_or(0.0) / 100.0;
        let gauge = |name: &'static str, share: f64, val: String| -> Element<'_, Message> {
            let c = if share > 0.9 { p.err } else if share > 0.75 { p.warn } else { p.primary };
            container(card(p, column![small(name, p.fg3), text(val).size(BODY).font(bold()), bar(p.raised, c, share as f32, 5.0)].spacing(8))).width(Length::Fill).into()
        };
        let use_of = |a: &Value, b: &Value| gb(a) / gb(b).max(0.001);
        let gauges = row![
            gauge("CPU", cpu, format!("{:.0}%", cpu * 100.0)),
            gauge("Memória", use_of(&m["mem_used"], &m["mem_total"]), format!("{:.1} de {:.0} GB", gb(&m["mem_used"]), gb(&m["mem_total"]))),
            gauge("Disco", use_of(&m["disk_used"], &m["disk_total"]), format!("{:.0} de {:.0} GB", gb(&m["disk_used"]), gb(&m["disk_total"]))),
        ]
        .spacing(12);
        let c = column![head(t, sub), buttons, column(problems).spacing(8), list(p, rows), gauges].spacing(18);
        scroll(p, gutter(c)).height(Length::Fill).into()
    }

    fn projects_page(&self, p: Pal) -> Element<'_, Message> {
        let head = title("Projetos");
        if self.limited() {
            return column![head, self.locked(p)].spacing(18).into();
        }
        let all = self.projects();
        if all.is_empty() {
            return column![head, body("Nenhum projeto ainda. Crie o primeiro no painel.", p.fg2), row![btn(p, Kind::Primary, "Criar no painel", Some(Icon::external), Some(Message::OpenPanel("/new")))]].spacing(14).into();
        }
        let idle = self.working.is_none();
        let rows = all
            .iter()
            .map(|x| {
                let slug = s(&x["slug"]).to_string();
                let (name, c) = match (x["state"].as_str(), x["desired"].as_str(), x["deployed"] == true) {
                    (_, _, false) => ("Sem deploy", p.fg3),
                    (Some("running"), ..) => ("No ar", p.ok),
                    (Some("crashloop"), ..) => ("Caindo", p.err),
                    (_, Some("stopped"), _) => ("Parado", p.fg3),
                    (Some("stopped"), ..) => ("Caiu", p.err),
                    _ => ("Não verificado", p.fg3),
                };
                let d = &x["last_deploy"];
                let last = match d["status"].as_str() {
                    Some("failed") => "Último deploy falhou",
                    Some("ready" | "superseded") => "Último deploy publicado",
                    Some("cancelled") => "Último deploy cancelado",
                    Some(_) => "Deploy em andamento",
                    None => "Nenhum deploy ainda",
                };
                let deploy = Ask { title: format!("Publicar {slug}"), effect: "Faz o build da versão mais nova do código e troca a que está no ar. Se falhar, a atual continua.".into(), label: "Publicar", danger: false, args: args(&["deploy", &slug]) };
                let back = Ask { title: format!("Voltar {slug}"), effect: "A produção volta para a versão que estava no ar antes desta.".into(), label: "Voltar versão", danger: true, args: args(&["rollback", &slug]) };
                let mut info = column![row![text(s(&x["name"])).size(BODY).font(bold()), badge(c, name)].spacing(10).align_y(Alignment::Center), small(last, if d["status"] == "failed" { p.err } else { p.fg2 })].spacing(3).width(Length::Fill);
                if let Some(u) = x["url"].as_str() {
                    info = info.push(code(u, p.fg3));
                }
                let mut r = row![info].spacing(4).align_y(Alignment::Center);
                if let Some(u) = x["url"].as_str() {
                    r = r.push(btn(p, Kind::Ghost, "Abrir", Some(Icon::external), Some(Message::OpenUrl(u.into()))));
                }
                let src = if x["driver"] == "static" || d["status"] == "failed" { Source::Build(slug.clone()) } else { Source::Runtime(slug.clone()) };
                r.push(btn(p, Kind::Ghost, "Logs", Some(Icon::logs), Some(Message::Pick(src))))
                    .push(btn(p, Kind::Ghost, "Voltar", Some(Icon::back), idle.then(|| Message::Ask(back))))
                    .push(btn(p, Kind::Plain, "Publicar", Some(Icon::play), idle.then(|| Message::Ask(deploy))))
                    .into()
            })
            .collect();
        column![head, scroll(p, gutter(list(p, rows))).height(Length::Fill)].spacing(16).into()
    }

    fn logs_page(&self, p: Pal) -> Element<'_, Message> {
        let head = title("Logs");
        if self.limited() && self.source != Source::Server {
            return column![head, self.locked(p)].spacing(18).into();
        }
        let mut sources = vec![("RustBerth".to_string(), Source::Server)];
        for x in self.projects() {
            let slug = s(&x["slug"]).to_string();
            if x["driver"] != "static" {
                sources.push((slug.clone(), Source::Runtime(slug.clone())));
            }
            sources.push((format!("{slug} (build)"), Source::Build(slug)));
        }
        let chip = |label: String, on: bool, m: Message| btn(p, if on { Kind::Plain } else { Kind::Ghost }, label, None, Some(m));
        let tabs = sources.into_iter().map(|(n, src)| chip(n, src == self.source, Message::Pick(src)));
        let periods = PERIODS.map(|(v, n)| chip(n.into(), v == self.period, Message::Period(v)));
        let text = if self.logs.is_empty() { "Nenhuma linha neste período.".to_string() } else { self.logs.iter().cloned().collect::<Vec<_>>().join("\n") };
        let view: Element<_> = match &self.page_error {
            Some(e) => note(p, p.warn, Icon::alert, sentence(e)),
            None => container(scroll(p, container(code(text, p.fg2)).padding(14)).anchor_bottom().height(Length::Fill)).height(Length::Fill).style(move |_| container::Style { background: Some(p.side.into()), border: iced::border::rounded(10).color(p.line).width(1), ..Default::default() }).into(),
        };
        column![head, row(tabs).spacing(4).wrap(), row![row(periods).spacing(4), Space::new().width(Length::Fill), btn(p, Kind::Ghost, "Copiar", Some(Icon::copy), Some(Message::CopyLogs))], view].spacing(12).into()
    }

    fn config_page(&self, p: Pal) -> Element<'_, Message> {
        let head = title("Configuração");
        if self.limited() {
            return column![head, self.locked(p)].spacing(18).into();
        }
        if let Some(e) = &self.page_error {
            return column![head, note(p, p.err, Icon::alert, sentence(e))].spacing(18).into();
        }
        let mut c = column![].spacing(18);
        for (group, keys) in GROUPS {
            let rows: Vec<Element<_>> = keys.iter().filter_map(|k| self.config.iter().find(|c| c["key"] == *k)).map(|k| self.key_row(p, k)).collect();
            if !rows.is_empty() {
                c = c.push(column![small(group, p.fg3), list(p, rows)].spacing(8));
            }
        }
        let limits: Vec<Element<_>> = self
            .projects()
            .iter()
            .map(|x| {
                let slug = s(&x["slug"]);
                row![container(body(s(&x["name"]), p.fg)).width(Length::Fill), self.limit_box(p, format!("limits.{slug}.cpu"), "núcleos"), self.limit_box(p, format!("limits.{slug}.memory_mb"), "MB")].spacing(12).align_y(Alignment::Center).into()
            })
            .collect();
        if !limits.is_empty() {
            c = c.push(column![small("Limites de cada projeto (vazio: sem limite)", p.fg3), list(p, limits)].spacing(8));
        }
        let st = self.status.as_ref();
        let conn = |name: &'static str, key: &str, ic: Icon, to: &'static str| -> Element<'_, Message> {
            let on = st.is_some_and(|v| v[key] == true);
            row![icon(ic, 18.0, p.fg2), container(body(name, p.fg)).width(Length::Fill), badge(if on { p.ok } else { p.fg3 }, if on { "Conectado" } else { "Não conectado" }), btn(p, Kind::Plain, if on { "Gerenciar" } else { "Conectar" }, Some(Icon::external), Some(Message::OpenPanel(to)))].spacing(12).align_y(Alignment::Center).into()
        };
        c = c.push(column![small("Conexões (abrem no painel)", p.fg3), list(p, vec![conn("GitHub", "github", Icon::github, "/settings/github"), conn("Cloudflare", "cloudflare", Icon::cloud, "/settings/cloudflare")])].spacing(8));
        column![head, scroll(p, gutter(c)).height(Length::Fill)].spacing(16).into()
    }

    fn key_row<'a>(&'a self, p: Pal, k: &'a Value) -> Element<'a, Message> {
        let key = s(&k["key"]).to_string();
        let (name, help) = (label(&key), sentence(s(&k["help"])));
        let mut info = column![text(name.clone()).size(BODY).font(bold())].spacing(1).width(Length::Fill);
        if help.trim_end_matches('.') != name {
            info = info.push(small(help, p.fg2));
        }
        if k["restart"] == true {
            info = info.push(small("Reinicia o serviço", p.fg3));
        }
        let old = raw(&k["value"]);
        let r = row![info].spacing(14).align_y(Alignment::Center);
        if let Some(on) = k["value"].as_bool() {
            // a troca pede confirmação na hora, sem passar por um rascunho
            let ask = move |v: bool| {
                let (a, b) = if v { ("não", "sim") } else { ("sim", "não") };
                Message::Ask(Ask { title: format!("Mudar {}", label(&key)), effect: format!("De {a} para {b}."), label: "Mudar", danger: false, args: args(&["config", "set", &key, b]) })
            };
            return r.push(switch(p, on, Some(ask))).into();
        }
        let now = self.drafts.get(&key).unwrap_or(&old).clone();
        let changed = now != old;
        let k2 = key.clone();
        let mut field = input(p, "vazio", &now, false, move |v| Message::Draft(k2.clone(), v)).width(230);
        if changed {
            field = field.on_submit(Message::SaveKey(key.clone()));
        }
        r.push(field).push(btn(p, Kind::Plain, "Salvar", None, changed.then(|| Message::SaveKey(key)))).into()
    }

    fn limit_box(&self, p: Pal, key: String, unit: &'static str) -> Element<'_, Message> {
        let old = self.limit(&key).unwrap_or_default();
        let now = self.drafts.get(&key).unwrap_or(&old).clone();
        let changed = now != old;
        let k2 = key.clone();
        let r = row![input(p, "—", &now, false, move |v| Message::Draft(k2.clone(), v)).width(80), small(unit, p.fg3)].spacing(8).align_y(Alignment::Center);
        if changed { r.push(btn(p, Kind::Plain, "Salvar", None, Some(Message::SaveKey(key)))).into() } else { r.into() }
    }

    fn tools_page(&self, p: Pal) -> Element<'_, Message> {
        let head = title("Dependências");
        let Some(plan) = &self.plan else {
            return column![head, match &self.page_error { Some(e) => note(p, p.err, Icon::alert, sentence(e)), None => body("Verificando…", p.fg2) }].spacing(16).into();
        };
        let todo = plan.items.iter().filter(|i| i.todo() && i.id != "tunel").count();
        let rows = plan
            .items
            .iter()
            .map(|i| {
                let mut c = column![text(&i.name).size(BODY).font(bold()), small(i.versions(), p.fg2)].spacing(1).width(Length::Fill);
                if let (true, Some(f)) = (i.todo(), &i.fix) {
                    c = c.push(small(sentence(f), p.fg3));
                }
                row![dot(i.color(p), 8.0), c, badge(i.color(p), i.state_name())].spacing(14).align_y(Alignment::Center).into()
            })
            .collect();
        let sub = if todo == 0 { format!("Tudo pronto. {}", plan.os) } else { format!("{todo} para instalar ou reparar. {}", plan.os) };
        column![
            row![column![head, body(sub, p.fg2)].spacing(2).width(Length::Fill), btn(p, Kind::Ghost, "Verificar", Some(Icon::refresh), Some(Message::Reload)), btn(p, Kind::Primary, "Reparar", Some(Icon::wrench), Some(Message::Setup("--setup")))].spacing(8),
            scroll(p, gutter(list(p, rows))).height(Length::Fill)
        ]
        .spacing(16)
        .into()
    }

    fn backup_page(&self, p: Pal) -> Element<'_, Message> {
        let head = column![title("Backup"), body("Guarda usuários, variáveis, domínios, configuração e a chave dos segredos. O diário fica ligado em Configuração.", p.fg2)].spacing(2);
        if self.limited() {
            return column![head, self.locked(p)].spacing(18).into();
        }
        let mut a = args(&["backup", "create"]);
        if self.with_projects {
            a.push("--projects".into());
        }
        let make = Ask { title: "Fazer backup".into(), effect: "O serviço continua no ar. O arquivo tem a chave dos segredos: se for copiá-lo, guarde em lugar seguro.".into(), label: "Fazer backup", danger: false, args: a };
        let tools = row![check(p, "Incluir código e arquivos dos projetos", self.with_projects, Some(Message::WithProjects)), Space::new().width(Length::Fill), btn(p, Kind::Primary, "Fazer backup", Some(Icon::archive), self.working.is_none().then_some(Message::Ask(make)))].align_y(Alignment::Center);
        let inner: Element<_> = match (&self.page_error, &self.backups) {
            (Some(e), _) => note(p, p.err, Icon::alert, sentence(e)),
            (_, None) => body("Carregando…", p.fg2),
            (_, Some(b)) if b.is_empty() => body("Nenhum backup ainda.", p.fg2),
            (_, Some(b)) => list(
                p,
                b.iter()
                    .map(|x| {
                        let at = when(s(&x["created_at"]));
                        let file = s(&x["file"]).to_string();
                        let name = PathBuf::from(&file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let what = if x["projects"] == true { "com os projetos" } else { "só configuração" };
                        row![
                            icon(Icon::archive, 16.0, p.fg3),
                            column![text(at.clone()).size(BODY).font(bold()), small(format!("Versão {}, {what}, {}", s(&x["version"]), size(x["size"].as_u64().unwrap_or(0))), p.fg2), code(name, p.fg3)].spacing(1).width(Length::Fill),
                            btn(p, Kind::Plain, "Restaurar", Some(Icon::clock), self.working.is_none().then_some(Message::ChooseBackup(file, at)))
                        ]
                        .spacing(14)
                        .align_y(Alignment::Center)
                        .into()
                    })
                    .collect(),
            ),
        };
        column![head, tools, scroll(p, gutter(inner)).height(Length::Fill)].spacing(16).into()
    }

    fn about_page(&self, p: Pal) -> Element<'_, Message> {
        let v = self.status.clone().unwrap_or_default();
        let found = &v["checked"];
        let now = s(&v["version"]).to_string();
        let mut c = column![title("Atualização"), card(p, row![logo(40.0), column![text(format!("RustBerth {now}")).size(16).font(bold()), small("Servidor, linha de comando e aplicativo são atualizados juntos.", p.fg2)].spacing(2)].spacing(16).align_y(Alignment::Center))].spacing(16);
        if let Some(e) = &self.page_error {
            c = c.push(note(p, p.warn, Icon::alert, format!("Não consegui procurar versões novas: {}", sentence(e))));
        } else if self.updating {
            let step = os::helper_state().map(|v| s(&v["step"]).to_string()).unwrap_or_default();
            c = c.push(note(p, p.accent, Icon::loader, match step.as_str() { "downloading" => "Baixando a versão nova.", "installing" => "Instalando.", "checking" => "Conferindo se a versão nova responde.", _ => "Começando." }));
        } else if found["available"] == true {
            let ver = s(&found["latest"]["version"]);
            let ask = Ask { title: format!("Atualizar para {ver}"), effect: "O painel, os domínios e os processos nativos param por alguns segundos. O banco é copiado antes e, se a versão nova não responder, a anterior volta sozinha.".into(), label: "Atualizar", danger: false, args: args(&["update"]) };
            c = c.push(card(p, column![heading(format!("A versão {ver} está disponível")), row![btn(p, Kind::Primary, "Atualizar", Some(Icon::download), self.working.is_none().then_some(Message::Ask(ask))), btn(p, Kind::Ghost, "O que mudou", Some(Icon::external), Some(Message::OpenUrl(s(&found["latest"]["url"]).into())))].spacing(10)].spacing(12)));
        } else if !found.is_null() {
            c = c.push(note(p, p.ok, Icon::check, "Você está na última versão."));
        }
        c = c.push(list(p, vec![
            row![column![body("Abrir com o sistema", p.fg), small("Fica na bandeja, com o estado do servidor e os avisos.", p.fg2)].width(Length::Fill), switch(p, self.autostart, Some(Message::Autostart))].align_y(Alignment::Center).into(),
            row![column![body("Remover o RustBerth", p.fg), small("Escolha antes o que manter neste computador.", p.fg2)].width(Length::Fill), btn(p, Kind::Danger, "Remover", Some(Icon::trash), Some(Message::Setup("--remove")))].align_y(Alignment::Center).into(),
        ]));
        scroll(p, gutter(c)).height(Length::Fill).into()
    }
}

const GROUPS: [(&str, &[&str]); 5] = [
    ("Servidor", &["server_name", "listen", "public_url"]),
    ("Domínios", &["preview_domain", "proxy_listen"]),
    ("Atualizações", &["update_check", "auto_update", "auto_update_hour"]),
    ("Backup", &["auto_backup", "backup_keep"]),
    ("Avançado", &["log_retention_days", "keep_releases", "port_range", "container.command", "update.repo"]),
];

fn label(k: &str) -> String {
    match k {
        "server_name" => "Nome do servidor",
        "listen" => "Endereço e porta do painel",
        "public_url" => "Endereço público do painel",
        "preview_domain" => "Domínio dos previews",
        "proxy_listen" => "Endereço e porta dos domínios",
        "update_check" => "Avisar de versão nova",
        "auto_update" => "Atualizar sozinho",
        "auto_update_hour" => "Hora da atualização",
        "auto_backup" => "Backup diário",
        "backup_keep" => "Backups guardados",
        "log_retention_days" => "Dias de logs",
        "keep_releases" => "Versões por projeto",
        "port_range" => "Portas dos projetos",
        "container.command" => "Comando dos containers",
        "update.repo" => "Origem das atualizações",
        k => return k.strip_prefix("limits.").map_or_else(|| k.into(), |l| format!("limite de {l}")),
    }
    .into()
}

fn raw(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

fn shown(v: &Value) -> String {
    let r = raw(v);
    if r.is_empty() { "(vazio)".into() } else { r }
}

fn size(b: u64) -> String {
    if b < 1_000_000 { format!("{} kB", (b / 1000).max(1)) } else { format!("{:.1} MB", b as f64 / 1e6) }
}

/// `2026-12-30T13:48:09-03:00` → `30/12/2026 13:48`. O arquivo já traz a hora do servidor.
fn when(at: &str) -> String {
    let (Some(d), Some(t)) = (at.get(..10), at.get(11..16)) else { return at.into() };
    let mut x = d.split('-');
    match (x.next(), x.next(), x.next()) {
        (Some(y), Some(m), Some(d)) => format!("{d}/{m}/{y} {t}"),
        _ => at.into(),
    }
}

/// O horário, em UTC, é dos últimos 15 minutos?
fn recent(at: &str) -> bool {
    let secs = |s: &str| -> Option<i64> {
        let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
        let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
        // dias desde 1970, pelo calendário gregoriano
        let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
        let days = 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 + (m2 * 306 + 5) / 10 + d - 1 - 719_468;
        Some(days * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    secs(at).is_some_and(|t| (now - t).abs() < 900)
}

fn done_text(v: &Value) -> String {
    match (v["message"].as_str(), v["key"].as_str(), v["file"].as_str(), v["status"].as_str()) {
        (Some(m), ..) => sentence(m),
        (_, Some(k), ..) => format!("{} agora é {}.", label(k), shown(&v["value"])),
        (_, _, Some(f), _) => format!("Backup pronto em {f}"),
        (.., Some("ready")) => "Publicado.".into(),
        (.., Some("failed")) => format!("O deploy falhou. {}", sentence(s(&v["error"]))),
        _ => "Pronto.".into(),
    }
}

fn service(verb: &'static str, title: &str, effect: &str, label: &'static str, danger: bool) -> Ask {
    Ask { title: title.into(), effect: effect.into(), label, danger, args: args(&["service", verb]) }
}
fn start() -> Ask {
    service("start", "Iniciar o serviço", "O painel, os domínios e os projetos voltam ao ar.", "Iniciar", false)
}
fn stop() -> Ask {
    service("stop", "Parar o serviço", "O painel, os domínios, os sites estáticos e os processos nativos saem do ar até você iniciar de novo. Os containers continuam.", "Parar", true)
}
pub fn restart() -> Ask {
    service("restart", "Reiniciar o serviço", "O painel, os domínios, os sites estáticos e os processos nativos param por alguns segundos. Os containers continuam.", "Reiniciar", false)
}

/// O que mudou entre duas leituras e merece um aviso.
fn changes(old: &Value, new: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    let before: HashMap<&str, &str> = old["deployments"].as_array().into_iter().flatten().map(|d| (s(&d["id"]), s(&d["status"]))).collect();
    let newest = old["deployments"].as_array().into_iter().flatten().map(|d| s(&d["created_at"])).max().unwrap_or("");
    let done = |st: &str| matches!(st, "ready" | "failed" | "cancelled" | "superseded");
    // sem a lista anterior (bloqueado ou banco fora) tudo pareceria novo
    if old["deployments"].is_array() {
        for d in new["deployments"].as_array().into_iter().flatten() {
            let was = before.get(s(&d["id"]));
            let fresh = was.map_or(s(&d["created_at"]) > newest, |w| !done(w));
            let name = s(&d["project_name"]);
            match d["status"].as_str() {
                Some("ready") if fresh => out.push((format!("{name} publicado"), s(&d["message"]).lines().next().unwrap_or("").into())),
                Some("failed") if fresh => out.push((format!("O deploy de {name} falhou"), sentence(s(&d["error"])))),
                _ => {}
            }
        }
    }
    if new["level"] == "down" && old["level"] != "down" {
        out.push(("RustBerth parado".into(), sentence(s(&new["problems"][0]))));
    } else if old["level"] == "down" && new["level"] != "down" {
        out.push(("RustBerth de volta ao ar".into(), String::new()));
    }
    if new["update"]["available"] == true && new["update"]["latest"]["version"] != old["update"]["latest"]["version"] {
        out.push((format!("RustBerth {} disponível", s(&new["update"]["latest"]["version"])), "Abra o aplicativo para atualizar.".into()));
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    impl Panel {
        /// Estado pronto para desenhar uma tela sem o motor.
        pub fn sample(page: Page, status: Value) -> Self {
            let mut p = Self::new(false).0;
            p.page = page;
            p.status = Some(status);
            p
        }
        pub fn put(&mut self, page: Page, v: Value) {
            let _ = self.update(Message::Loaded(page, Ok((0, v))));
        }
    }

    #[test]
    fn avisa_so_o_que_mudou() {
        let d = |id: &str, st: &str, at: &str| json!({ "id": id, "status": st, "project_name": "Site", "created_at": at, "error": "sem espaço", "message": "feat: x\n\ny" });
        let old = json!({ "level": "ok", "deployments": [d("b", "building", "2"), d("a", "ready", "1")] });
        assert!(changes(&old, &old).is_empty());
        let new = json!({ "level": "down", "problems": ["o serviço está parado"], "deployments": [d("c", "failed", "3"), d("b", "ready", "2"), d("a", "ready", "1"), d("velho", "ready", "0")] });
        let got = changes(&old, &new);
        assert_eq!(got.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["O deploy de Site falhou", "Site publicado", "RustBerth parado"]);
        assert_eq!((got[1].1.as_str(), got[2].1.as_str()), ("feat: x", "O serviço está parado."));
        // ao desbloquear, o histórico não vira uma chuva de avisos
        assert!(changes(&json!({ "level": "down" }), &json!({ "level": "down", "deployments": [d("a", "ready", "1")] })).is_empty());
    }

    #[test]
    fn mudanca_mostra_antes_e_depois() {
        let mut p = Panel::sample(Page::Config, json!({ "projects": [{ "slug": "app", "cpu_limit": 0.5 }] }));
        p.config = vec![json!({ "key": "listen", "value": "127.0.0.1:29100", "restart": true })];
        p.drafts.insert("listen".into(), " 0.0.0.0:80 ".into());
        p.drafts.insert("limits.app.cpu".into(), "1".into());
        let a = p.key_change("listen").unwrap();
        assert!(a.effect.starts_with("De 127.0.0.1:29100 para 0.0.0.0:80.") && a.effect.contains("outras máquinas"));
        assert_eq!(a.args, ["config", "set", "listen", "0.0.0.0:80", "--restart"]);
        assert!(p.key_change("limits.app.cpu").unwrap().effect.starts_with("De 0.5 para 1."));
    }

    #[test]
    fn horarios() {
        assert_eq!(when("2026-12-30T13:48:09-03:00"), "30/12/2026 13:48");
        assert!(!recent("2026-01-01T00:00:00Z") && !recent("lixo"));
    }
}
