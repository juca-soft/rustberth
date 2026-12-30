//! Janela do setup: instala, confere, repara e remove. Quem faz o trabalho é o `rustberth setup`;
//! aqui só há telas.

use crate::{
    client::{Client, Msg},
    os,
    ui::{self, *},
};
use iced::{
    widget::{column, container, row, Space},
    Alignment, Color, Element, Length, Task,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub stage: String,
    pub state: String,
    pub installed: Option<String>,
    pub expected: String,
    pub detail: String,
    pub required: bool,
    pub fix: Option<String>,
    pub needs: Option<String>,
}

impl Item {
    pub fn todo(&self) -> bool {
        !matches!(self.state.as_str(), "ok" | "unsupported")
    }
    pub fn state_name(&self) -> &'static str {
        match self.state.as_str() {
            "ok" => "Pronto",
            "missing" => "Falta instalar",
            "outdated" => "Desatualizado",
            "broken" => "Com problema",
            "reboot" => "Falta reiniciar",
            _ => "Não disponível",
        }
    }
    pub fn color(&self, p: Pal) -> Color {
        match self.state.as_str() {
            "ok" => p.ok,
            "unsupported" => p.fg3,
            "broken" => p.err,
            _ => p.warn,
        }
    }
    /// "2.43 · esperado 2.30 ou mais nova".
    pub fn versions(&self) -> String {
        let have = self.installed.clone().unwrap_or_else(|| "não instalado".into());
        if self.expected.is_empty() { have } else { format!("{have} · esperado: {}", self.expected) }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Plan {
    pub os: String,
    pub log: String,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Deserialize)]
struct Failure {
    id: String,
    error: String,
    fix: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct Summary {
    reboot: bool,
    url: Option<String>,
    setup_link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Run {
    Waiting,
    Doing,
    Ok,
    Reboot,
    Failed { error: String, fix: String },
}

const STAGES: [(&str, &str); 5] =
    [("sistema", "Verificar sistema"), ("dependencias", "Dependências"), ("servico", "Serviço"), ("painel", "Painel"), ("fim", "Conclusão")];

const KEEP: [(&str, &str, &str); 4] = [
    ("projetos", "Projetos", "Código, versões publicadas e arquivos dos projetos"),
    ("config", "Configuração", "Usuários, variáveis, domínios, rustberth.toml e a chave dos segredos"),
    ("logs", "Logs", "Histórico de build e de execução"),
    ("ferramentas", "Ferramentas", "Node.js, pnpm, Go e Rust que o RustBerth instalou"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Welcome,
    /// Texto do que está acontecendo.
    Busy(&'static str),
    Choose,
    Working,
    Done,
    Remove,
    Removing,
    Removed,
}

pub struct Setup {
    screen: Screen,
    removing: bool,
    client: Option<Client>,
    plan: Option<Plan>,
    skip: HashSet<String>,
    password: String,
    token: String,
    run: BTreeMap<String, Run>,
    log: VecDeque<String>,
    details: bool,
    summary: Summary,
    error: Option<String>,
    keep: HashSet<&'static str>,
    confirm: bool,
    seen_state: bool,
    ticks: u32,
}

#[derive(Debug, Clone)]
pub enum Message {
    Begin,
    Program(Result<(), String>),
    Connected(Result<Client, String>),
    Checked(Result<(u8, Value), String>),
    Pick(String, bool),
    Password(String),
    Token(String),
    Install,
    Event(Msg),
    Retry(Option<String>),
    Details,
    CopyLog,
    Open,
    Keep(&'static str, bool),
    Ask(bool),
    RemoveNow,
    RemoveStarted(Result<(u8, Value), String>),
    Tick,
    Reboot,
    Quit,
}

impl Setup {
    /// `go`: a permissão já foi dada e a pessoa já leu a primeira tela.
    /// `keep` só vem da própria janela, quando ela se reabre com a permissão.
    pub fn new(removing: bool, go: bool, keep: Option<&str>) -> (Self, Task<Message>) {
        let s = Self {
            screen: if removing { Screen::Remove } else { Screen::Welcome },
            removing,
            client: None,
            plan: None,
            skip: HashSet::new(),
            password: String::new(),
            token: String::new(),
            run: BTreeMap::new(),
            log: VecDeque::new(),
            details: false,
            summary: Summary::default(),
            error: None,
            keep: KEEP.iter().map(|k| k.0).filter(|k| keep.is_none_or(|l| l.split(',').any(|x| x == *k))).collect(),
            confirm: false,
            seen_state: false,
            ticks: 0,
        };
        let start = match (go, removing) {
            (true, false) => Task::done(Message::Begin),
            (true, true) => Task::done(Message::RemoveNow),
            _ => Task::none(),
        };
        (s, start)
    }

    /// Enquanto remove, o andamento vem de um arquivo.
    pub fn ticking(&self) -> bool {
        self.screen == Screen::Removing
    }

    pub fn removing(&self) -> bool {
        self.removing
    }

    /// Fechar agora deixaria uma instalação pela metade?
    pub fn busy(&self) -> bool {
        matches!(self.screen, Screen::Working | Screen::Removing)
    }

    fn connect() -> Task<Message> {
        Task::perform(Client::connect(true), Message::Connected)
    }

    fn check(&mut self) -> Task<Message> {
        self.screen = Screen::Busy("Verificando o sistema");
        let Some(c) = self.client.clone() else { return Task::none() };
        Task::perform(c.call(vec!["setup".into(), "--check".into()], Value::Null), Message::Checked)
    }

    fn chosen(&self) -> impl Iterator<Item = &Item> {
        self.plan.iter().flat_map(|p| &p.items).filter(|i| i.todo() && !self.skip.contains(&i.id) && (i.id != "tunel" || !self.token.trim().is_empty()))
    }

    fn needs_password(&self) -> bool {
        self.chosen().any(|i| i.needs.as_deref() == Some("password"))
    }

    fn apply(&mut self, only: Vec<String>) -> Task<Message> {
        let Some(c) = &self.client else { return Task::none() };
        let mut args = vec!["setup".to_string()];
        if only.is_empty() {
            let skip: Vec<&str> = self.skip.iter().map(String::as_str).collect();
            if !skip.is_empty() {
                args.extend(["--skip".into(), skip.join(",")]);
            }
            self.run = self.plan.iter().flat_map(|p| &p.items).filter(|i| !self.skip.contains(&i.id) && i.state != "unsupported" && (i.id != "tunel" || !i.todo() || !self.token.trim().is_empty())).map(|i| (i.id.clone(), Run::Waiting)).collect();
        } else {
            args.extend(["--only".into(), only.join(",")]);
            for id in only {
                self.run.insert(id, Run::Waiting);
            }
        }
        self.screen = Screen::Working;
        self.error = None;
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        // senha e token vão pela entrada padrão: argumento qualquer usuário da máquina vê
        let input = json!({ "password": self.password, "tunnel_token": self.token.trim() });
        Task::run(c.stream(&refs, input), Message::Event)
    }

    pub fn update(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Begin => {
                self.error = None;
                if !os::is_admin() && !os::ASKS_INLINE {
                    if os::relaunch_admin("--setup --go") {
                        return iced::exit();
                    }
                    self.error = Some("Sem a permissão de administrador não dá para instalar. Clique em começar para tentar de novo.".into());
                    return Task::none();
                }
                if crate::embedded::MSI.is_some() {
                    self.screen = Screen::Busy("Copiando o RustBerth");
                    return Task::perform(async { tokio::task::spawn_blocking(crate::embedded::install).await.unwrap_or_else(|e| Err(e.to_string())) }, Message::Program);
                }
                self.screen = Screen::Busy("Esperando a permissão de administrador");
                Self::connect()
            }
            Message::Program(Ok(())) => Self::connect(),
            Message::Program(Err(e)) => self.fail(e),
            Message::Connected(Err(e)) => self.fail(e),
            Message::Connected(Ok(c)) => {
                self.client = Some(c.clone());
                if !self.removing {
                    return self.check();
                }
                self.screen = Screen::Removing;
                self.ticks = 0;
                let args = ["uninstall", "--yes", "--keep", &self.keep_list()].map(String::from).to_vec();
                Task::perform(c.call(args, Value::Null), Message::RemoveStarted)
            }
            Message::Checked(r) => {
                match r.and_then(|(_, v)| serde_json::from_value::<Plan>(v).map_err(|e| format!("resposta inválida: {e}"))) {
                    Ok(p) => {
                        self.plan = Some(p);
                        self.screen = Screen::Choose;
                    }
                    Err(e) => return self.fail(e),
                }
                Task::none()
            }
            Message::Pick(id, on) => {
                if on {
                    self.skip.remove(&id);
                } else {
                    // sem o Docker não há Compose
                    if id == "docker" || id == "wsl" {
                        self.skip.extend(["docker", "compose"].map(String::from));
                    }
                    self.skip.insert(id);
                }
                Task::none()
            }
            Message::Password(s) => {
                self.password = s;
                Task::none()
            }
            Message::Token(s) => {
                self.token = s;
                Task::none()
            }
            Message::Install => {
                if self.needs_password() && self.password.is_empty() {
                    self.error = Some("Informe a senha do Windows: é com ela que o serviço inicia junto com o servidor.".into());
                    return Task::none();
                }
                self.apply(vec![])
            }
            Message::Event(Msg::Event(v)) => {
                self.event(&v);
                Task::none()
            }
            Message::Event(Msg::Done(r)) => {
                // a senha já foi usada
                self.password.clear();
                self.screen = Screen::Done;
                match r {
                    Ok((_, v)) => self.summary = serde_json::from_value(v).unwrap_or_default(),
                    Err(e) => self.error = Some(e),
                }
                let opened = self.failures().is_empty() && self.error.is_none() && !self.summary.reboot;
                if opened { Task::done(Message::Open) } else { Task::none() }
            }
            Message::Retry(id) => {
                let ids = id.map_or_else(|| self.failures().into_iter().map(|(i, ..)| i.id.clone()).collect(), |i| vec![i]);
                if ids.iter().any(|i| i == "servico") && self.item("servico").is_some_and(|i| i.needs.is_some()) && self.password.is_empty() {
                    self.error = Some("Informe a senha do Windows para tentar o serviço de novo.".into());
                    return Task::none();
                }
                self.apply(ids)
            }
            Message::Details => {
                self.details = !self.details;
                Task::none()
            }
            Message::CopyLog => iced::clipboard::write(self.log.iter().cloned().collect::<Vec<_>>().join("\n")),
            Message::Open => {
                if let Some(u) = self.summary.setup_link.as_ref().or(self.summary.url.as_ref()) {
                    os::open_url(u);
                }
                Task::none()
            }
            Message::Keep(k, on) => {
                if on {
                    self.keep.insert(k);
                } else {
                    self.keep.remove(k);
                }
                Task::none()
            }
            Message::Ask(on) => {
                self.confirm = on;
                Task::none()
            }
            Message::RemoveNow => {
                self.confirm = false;
                self.error = None;
                // o Windows não apaga um programa aberto: quem acompanha a remoção é uma cópia
                #[cfg(windows)]
                if !os::is_admin() || std::env::current_exe().is_ok_and(|e| e.starts_with(os::install_dir())) {
                    if os::relaunch_copy(&format!("--remove --go --keep {}", self.keep_list())).unwrap_or(false) {
                        return iced::exit();
                    }
                    return self.fail("a permissão de administrador não foi dada".into());
                }
                self.screen = Screen::Busy("Esperando a permissão de administrador");
                Self::connect()
            }
            Message::RemoveStarted(Err(e)) => self.fail(e),
            Message::RemoveStarted(Ok(_)) => Task::none(),
            Message::Tick => {
                self.ticks += 1;
                match os::helper_state().filter(|s| s["op"] == "uninstall") {
                    Some(s) if s["step"] == "failed" => {
                        self.seen_state = true;
                        // o arquivo pode ser o de uma tentativa anterior: espera o novo aparecer
                        if self.ticks > 3 {
                            return self.fail(s["error"].as_str().unwrap_or("a remoção falhou").into());
                        }
                    }
                    Some(_) => self.seen_state = true,
                    // o ajudante apaga a própria pasta no fim
                    None if !os::engine().exists() => {
                        self.client = None;
                        let _ = os::set_autostart(false);
                        self.screen = Screen::Removed;
                    }
                    None => {}
                }
                Task::none()
            }
            Message::Reboot => {
                #[cfg(windows)]
                os::win::hidden("shutdown", &["/r", "/t", "5"]);
                iced::exit()
            }
            Message::Quit => iced::exit(),
        }
    }

    fn keep_list(&self) -> String {
        let l: Vec<&str> = KEEP.iter().map(|k| k.0).filter(|k| self.keep.contains(k)).collect();
        if l.is_empty() { "nada".into() } else { l.join(",") }
    }

    fn fail(&mut self, e: String) -> Task<Message> {
        self.screen = if self.removing { Screen::Remove } else { Screen::Welcome };
        self.error = Some(e);
        Task::none()
    }

    fn event(&mut self, v: &Value) {
        let id = v["id"].as_str().unwrap_or("").to_string();
        match v["type"].as_str() {
            Some("plan") => {
                if let Ok(p) = serde_json::from_value(v.clone()) {
                    self.plan = Some(p);
                }
            }
            Some("start") => {
                self.run.insert(id, Run::Doing);
            }
            Some("item") => {
                if let Ok(i) = serde_json::from_value::<Item>(v.clone()) {
                    self.run.insert(id, if i.state == "reboot" { Run::Reboot } else { Run::Ok });
                    if let Some(old) = self.plan.as_mut().and_then(|p| p.items.iter_mut().find(|o| o.id == i.id)) {
                        *old = i;
                    }
                }
            }
            Some("failed") => {
                if let Ok(f) = serde_json::from_value::<Failure>(v.clone()) {
                    self.run.insert(f.id, Run::Failed { error: f.error, fix: f.fix });
                }
            }
            Some("log") => {
                if self.log.len() >= 2000 {
                    self.log.pop_front();
                }
                self.log.push_back(v["line"].as_str().unwrap_or("").into());
            }
            _ => {}
        }
    }

    fn item(&self, id: &str) -> Option<&Item> {
        self.plan.as_ref()?.items.iter().find(|i| i.id == id)
    }

    fn failures(&self) -> Vec<(&Item, &str, &str)> {
        self.plan
            .iter()
            .flat_map(|p| &p.items)
            .filter_map(|i| match self.run.get(&i.id) {
                Some(Run::Failed { error, fix }) => Some((i, error.as_str(), fix.as_str())),
                _ => None,
            })
            .collect()
    }

    /// (prontos, total) dos itens de uma etapa, ou de todas.
    fn progress(&self, stage: Option<&str>) -> (usize, usize) {
        let mine = self.plan.iter().flat_map(|p| &p.items).filter(|i| stage.is_none_or(|s| i.stage == s)).filter_map(|i| self.run.get(&i.id));
        mine.fold((0, 0), |(d, t), r| (d + usize::from(!matches!(r, Run::Waiting | Run::Doing)), t + 1))
    }

    // ------------------------------------------------------------ telas

    pub fn view(&self, p: Pal) -> Element<'_, Message> {
        let page = match self.screen {
            Screen::Welcome => self.welcome(p),
            Screen::Busy(what) => busy(p, what),
            Screen::Choose => self.choose(p),
            Screen::Working => self.working(p),
            Screen::Done => self.done(p),
            Screen::Remove => self.remove(p),
            Screen::Removing => busy(p, "Removendo o RustBerth. Leva cerca de um minuto"),
            Screen::Removed => self.removed(p),
        };
        let main = container(page).padding([32, 40]).width(Length::Fill).height(Length::Fill).style(filled(p.bg));
        let base: Element<_> = if self.removing { main.into() } else { row![self.rail(), main].into() };
        if self.confirm { modal(p, base, self.confirm_remove(p)) } else { base }
    }

    /// Lateral com as etapas, a mesma do assistente do painel.
    fn rail(&self) -> Element<'_, Message> {
        let white = |a| alpha(Color::WHITE, a);
        let green = DARK.ok;
        let mut c = column![row![logo(32.0), iced::widget::text("RustBerth").size(17).font(bold()).color(Color::WHITE)].spacing(12).align_y(Alignment::Center), Space::new().height(30)].spacing(4);
        let working = matches!(self.screen, Screen::Working | Screen::Done);
        for (id, name) in STAGES {
            let (done, total) = self.progress(Some(id));
            let (state, share) = match (self.screen, id) {
                (Screen::Done, "fim") => (2, 1.0),
                (Screen::Busy(_), "sistema") => (1, 0.0),
                (Screen::Choose, "sistema") => (2, 1.0),
                _ if working && id != "fim" && total == 0 => (2, 1.0),
                _ if working && total > 0 && done == total => (if self.failed(id) { 3 } else { 2 }, 1.0),
                _ if working && total > 0 && (done > 0 || self.doing(id)) => (1, done as f32 / total as f32),
                _ => (0, 0.0),
            };
            let mark: Element<_> = match state {
                2 => container(icon(Icon::check, 13.0, NAVY)).center(22).style(move |_| round(green)).into(),
                3 => container(icon(Icon::x, 13.0, NAVY)).center(22).style(move |_| round(DARK.err)).into(),
                1 => container(dot(NAVY, 8.0)).center(22).style(move |_| round(Color::WHITE)).into(),
                _ => container(Space::new()).center(22).style(move |_| round(white(0.12))).into(),
            };
            let mut line = column![iced::widget::text(name).size(14).font(if state == 1 { bold() } else { sans() }).color(white(if state == 0 { 0.65 } else { 1.0 }))].spacing(6);
            if state == 1 && working {
                line = line.push(bar(white(0.18), Color::WHITE, share, 3.0));
            }
            c = c.push(container(row![mark, line].spacing(12).align_y(Alignment::Center)).padding([9, 10]).width(Length::Fill).style(move |_| container::Style {
                background: (state == 1).then(|| white(0.09).into()),
                border: iced::border::rounded(10),
                ..Default::default()
            }));
        }
        container(c).padding([28, 18]).width(240).height(Length::Fill).style(filled(NAVY)).into()
    }

    fn doing(&self, stage: &str) -> bool {
        self.plan.iter().flat_map(|p| &p.items).any(|i| i.stage == stage && self.run.get(&i.id) == Some(&Run::Doing))
    }

    fn failed(&self, stage: &str) -> bool {
        self.failures().iter().any(|(i, ..)| i.stage == stage)
    }

    fn problem(&self, p: Pal) -> Option<Element<'_, Message>> {
        self.error.as_ref().map(|e| note(p, p.err, Icon::alert, sentence(e)))
    }

    fn welcome(&self, p: Pal) -> Element<'_, Message> {
        let mut c = column![
            title("Instale o RustBerth neste computador"),
            body("Ele publica seus projetos a cada push, com domínio e HTTPS. O setup confere o que já existe, instala só o que falta e pode ser aberto de novo para verificar ou reparar.", p.fg2),
            card(
                p,
                column![
                    row![icon(Icon::lock, 16.0, p.accent), heading("Vai pedir permissão de administrador, uma vez")].spacing(10).align_y(Alignment::Center),
                    small("Ela é usada para instalar programas, criar o serviço que inicia com o sistema e ajustar as permissões das pastas. Os programas vêm dos sites oficiais e têm a soma conferida antes de instalar.", p.fg2),
                ]
                .spacing(8)
            ),
        ]
        .spacing(18);
        c = c.push(self.problem(p));
        foot(c, row![Space::new().width(Length::Fill), btn(p, Kind::Primary, "Começar", Some(Icon::arrow), Some(Message::Begin))])
    }

    fn choose(&self, p: Pal) -> Element<'_, Message> {
        let Some(plan) = &self.plan else { return busy(p, "Verificando o sistema") };
        let todo = plan.items.iter().filter(|i| i.todo() && i.id != "tunel").count();
        let mut c = column![].spacing(14);
        for (stage, name) in STAGES {
            let rows: Vec<Element<_>> = plan.items.iter().filter(|i| i.stage == stage).map(|i| self.choice(p, i)).collect();
            if !rows.is_empty() {
                c = c.push(column![small(name, p.fg3), list(p, rows)].spacing(8));
            }
        }
        if self.needs_password() {
            let why = self.item("servico").map_or("", |i| i.detail.as_str());
            c = c.push(card(p, column![heading("Senha do Windows"), small(format!("O serviço roda com o seu usuário para enxergar os seus projetos, e o Windows exige a senha para iniciá-lo sozinho. Ela vai direto para o Windows, e o RustBerth não a guarda. {}", sentence(why)), p.fg2), input(p, "Senha", &self.password, true, Message::Password).on_submit(Message::Install)].spacing(10)));
        }
        if self.item("tunel").is_some_and(Item::todo) {
            c = c.push(card(p, column![heading("Cloudflare Tunnel (opcional)"), small("Se você já tem um túnel, cole o token para conectá-lo agora. Também dá para fazer isso depois, no painel.", p.fg2), input(p, "Token do túnel", &self.token, true, Message::Token)].spacing(10)));
        }
        let (t, sub) = if todo == 0 {
            ("Está tudo pronto".to_string(), "Nada precisa de reparo. Dá para verificar de novo ou abrir o painel.".to_string())
        } else {
            (if todo == 1 { "Falta 1 item".into() } else { format!("Faltam {todo} itens") }, "Os obrigatórios já estão marcados. Os outros só limitam os projetos que dependem deles.".into())
        };
        let head = column![title(t), body(format!("{sub} {}", plan.os), p.fg2), self.problem(p).unwrap_or_else(|| Space::new().into())].spacing(6);
        let buttons = row![btn(p, Kind::Ghost, "Verificar de novo", Some(Icon::refresh), Some(Message::Connected(self.client.clone().ok_or_else(String::new)))), Space::new().width(Length::Fill)].spacing(10);
        let buttons = if self.chosen().next().is_some() {
            buttons.push(btn(p, Kind::Primary, if plan.items.iter().any(|i| i.id == "servico" && !i.todo()) { "Reparar" } else { "Instalar" }, Some(Icon::download), Some(Message::Install)))
        } else {
            // passa pelos itens, já prontos, e termina no painel
            buttons.push(btn(p, Kind::Primary, "Abrir o painel", Some(Icon::external), Some(Message::Install)))
        };
        column![head, scroll(p, gutter(column![Space::new().height(14), c])).height(Length::Fill), container(buttons).padding(pad(14.0, 0.0, 0.0))].into()
    }

    fn choice<'a>(&'a self, p: Pal, i: &'a Item) -> Element<'a, Message> {
        let text = column![iced::widget::text(&i.name).size(BODY).font(bold()), small(i.versions(), p.fg2)].spacing(1).width(Length::Fill);
        let text = if i.todo() && !i.detail.is_empty() { text.push(small(sentence(&i.detail), p.fg3)) } else { text };
        let right: Element<_> = if i.todo() && !i.required && i.id != "tunel" {
            let id = i.id.clone();
            check(p, "Instalar", !self.skip.contains(&i.id), Some(move |on| Message::Pick(id.clone(), on)))
        } else {
            badge(i.color(p), i.state_name())
        };
        row![dot(i.color(p), 8.0), text, right].spacing(14).align_y(Alignment::Center).into()
    }

    fn working(&self, p: Pal) -> Element<'_, Message> {
        let (done, total) = self.progress(None);
        let now = self.plan.iter().flat_map(|p| &p.items).find(|i| self.run.get(&i.id) == Some(&Run::Doing));
        let head = column![
            title(now.map_or("Conferindo".to_string(), |i| format!("Instalando: {}", i.name))),
            body("Alguns downloads são grandes. Pode deixar esta janela aberta e voltar depois.", p.fg2),
            Space::new().height(6),
            bar(p.raised, p.primary, done as f32 / total.max(1) as f32, 8.0),
            small(format!("{done} de {total} itens"), p.fg3),
        ]
        .spacing(8);
        let failed = self.failures().len();
        let mut c = column![head].spacing(16);
        if failed > 0 {
            c = c.push(note(p, p.warn, Icon::alert, if failed == 1 { "Um item falhou. O resto continua, e no fim dá para tentar de novo só ele.".into() } else { format!("{failed} itens falharam. O resto continua, e no fim dá para tentar de novo só eles.") }));
        }
        let middle: Element<_> = if self.details { self.log_view(p) } else { self.steps(p) };
        column![c, container(middle).padding(pad(16.0, 0.0, 14.0)).height(Length::Fill), row![self.details_button(p)]].into()
    }

    fn details_button(&self, p: Pal) -> Element<'_, Message> {
        btn(p, Kind::Ghost, if self.details { "Ocultar detalhes" } else { "Ver detalhes" }, Some(if self.details { Icon::up } else { Icon::down }), Some(Message::Details))
    }

    fn steps(&self, p: Pal) -> Element<'_, Message> {
        let rows = self.plan.iter().flat_map(|p| &p.items).filter_map(|i| Some((i, self.run.get(&i.id)?))).map(|(i, r)| {
            let (ic, color, text) = match r {
                Run::Waiting => (Icon::circle, p.fg3, "Na fila".to_string()),
                Run::Doing => (Icon::loader, p.accent, "Instalando".into()),
                Run::Ok => (Icon::check, p.ok, i.installed.clone().unwrap_or_else(|| "Pronto".into())),
                Run::Reboot => (Icon::refresh, p.warn, "Continua depois de reiniciar".into()),
                Run::Failed { .. } => (Icon::x, p.err, "Falhou".into()),
            };
            row![icon(ic, 16.0, color), container(body(&i.name, p.fg)).width(Length::Fill), small(text, if r == &Run::Waiting { p.fg3 } else { color })].spacing(12).align_y(Alignment::Center).into()
        });
        scroll(p, gutter(list(p, rows.collect()))).height(Length::Fill).into()
    }

    fn log_view(&self, p: Pal) -> Element<'_, Message> {
        let from = self.log.len().saturating_sub(400);
        let lines = self.log.iter().skip(from).cloned().collect::<Vec<_>>().join("\n");
        let path = self.plan.as_ref().map_or("", |p| p.log.as_str());
        column![
            container(scroll(p, container(code(lines, p.fg2)).padding(14)).anchor_bottom().height(Length::Fill)).height(Length::Fill).style(move |_| container::Style {
                background: Some(p.side.into()),
                border: iced::border::rounded(10).color(p.line).width(1),
                ..Default::default()
            }),
            row![small(format!("Completo em {path}"), p.fg3), Space::new().width(Length::Fill), btn(p, Kind::Ghost, "Copiar", Some(Icon::copy), Some(Message::CopyLog))].align_y(Alignment::Center),
        ]
        .spacing(6)
        .into()
    }

    fn done(&self, p: Pal) -> Element<'_, Message> {
        let failures = self.failures();
        let link = self.summary.setup_link.as_ref().or(self.summary.url.as_ref());
        let (t, sub) = if self.summary.reboot {
            ("Falta reiniciar o Windows", "O WSL2 só funciona depois de reiniciar. O setup abre sozinho quando você entrar de novo e continua daqui.")
        } else if self.error.is_some() || !failures.is_empty() {
            ("Quase lá", "O que deu certo já está funcionando. Veja o que faltou e tente de novo só esses itens.")
        } else if self.summary.setup_link.is_some() {
            ("RustBerth instalado", "Abri o assistente no navegador para você criar o administrador. Se ele não apareceu, use o botão abaixo.")
        } else {
            ("Tudo pronto", "O RustBerth está no ar e inicia junto com o sistema.")
        };
        let mut c = column![title(t), body(sub, p.fg2)].spacing(10);
        if let Some(e) = self.problem(p) {
            c = c.push(e);
        }
        if let Some(u) = &self.summary.url {
            c = c.push(card(p, column![small("Endereço do painel neste computador", p.fg3), code(u, p.fg)].spacing(4)));
        }
        let retry_service = failures.iter().any(|(i, ..)| i.needs.as_deref() == Some("password"));
        for (i, error, fix) in &failures {
            let again = Message::Retry(Some(i.id.clone()));
            c = c.push(card(
                p,
                row![
                    container(icon(Icon::x, 16.0, p.err)).padding([3, 0]),
                    column![heading(&i.name), small(sentence(error), p.fg2), small(format!("Próximo passo: {fix}"), p.fg)].spacing(4).width(Length::Fill),
                    btn(p, Kind::Plain, "Tentar de novo", Some(Icon::refresh), Some(again)),
                ]
                .spacing(12),
            ));
        }
        if retry_service {
            c = c.push(input(p, "Senha do Windows", &self.password, true, Message::Password));
        }
        if self.details {
            c = c.push(container(self.log_view(p)).height(260));
        }
        let mut b = row![self.details_button(p), Space::new().width(Length::Fill)].spacing(10);
        if failures.len() > 1 {
            b = b.push(btn(p, Kind::Plain, "Tentar todos de novo", Some(Icon::refresh), Some(Message::Retry(None))));
        }
        b = b.push(btn(p, Kind::Plain, "Fechar", None, Some(Message::Quit)));
        if self.summary.reboot {
            b = b.push(btn(p, Kind::Primary, "Reiniciar agora", Some(Icon::refresh), Some(Message::Reboot)));
        } else if link.is_some() {
            b = b.push(btn(p, Kind::Primary, if self.summary.setup_link.is_some() { "Abrir o assistente" } else { "Abrir o painel" }, Some(Icon::external), Some(Message::Open)));
        }
        foot(scroll(p, gutter(c.spacing(14))), b)
    }

    // ------------------------------------------------------------ remoção

    fn remove(&self, p: Pal) -> Element<'_, Message> {
        let rows = KEEP
            .iter()
            .map(|(id, name, what)| {
                row![column![iced::widget::text(*name).size(BODY).font(bold()), small(what, p.fg2)].width(Length::Fill), switch(p, self.keep.contains(id), Some(move |on| Message::Keep(id, on)))]
                    .spacing(14)
                    .align_y(Alignment::Center)
                    .into()
            })
            .collect();
        let mut c = column![
            row![logo(36.0), title("Remover o RustBerth")].spacing(14).align_y(Alignment::Center),
            body("O painel, os domínios e todos os projetos saem do ar. Escolha o que manter neste computador: instalar de novo continua de onde parou.", p.fg2),
            column![small("Manter", p.fg3), list(p, rows)].spacing(8),
        ]
        .spacing(16);
        if self.keep.contains("projetos") && !self.keep.contains("config") {
            c = c.push(note(p, p.warn, Icon::alert, "Sem a configuração, os arquivos dos projetos ficam, mas o RustBerth não os reconhece ao reinstalar."));
        }
        c = c.push(self.problem(p));
        foot(
            scroll(p, gutter(c)),
            row![Space::new().width(Length::Fill), btn(p, Kind::Plain, "Cancelar", None, Some(Message::Quit)), btn(p, Kind::Danger, "Remover", Some(Icon::trash), Some(Message::Ask(true)))].spacing(10),
        )
    }

    fn confirm_remove(&self, p: Pal) -> Element<'_, Message> {
        let lost: Vec<&str> = KEEP.iter().filter(|k| !self.keep.contains(k.0)).map(|k| k.1).collect();
        let what = if lost.is_empty() { "Nada é apagado além do programa.".to_string() } else { format!("Vai ser apagado, sem volta: {}.", lost.join(", ").to_lowercase()) };
        column![
            heading("Remover o RustBerth agora?"),
            body(format!("Todos os projetos deste computador saem do ar. {what}"), p.fg2),
            row![Space::new().width(Length::Fill), btn(p, Kind::Plain, "Cancelar", None, Some(Message::Ask(false))), btn(p, Kind::Danger, "Remover", Some(Icon::trash), Some(Message::RemoveNow))].spacing(10),
        ]
        .spacing(14)
        .into()
    }

    fn removed(&self, p: Pal) -> Element<'_, Message> {
        let kept: Vec<&str> = KEEP.iter().filter(|k| self.keep.contains(k.0)).map(|k| k.1).collect();
        let text = if kept.is_empty() { "Nada ficou neste computador.".to_string() } else { format!("Ficaram neste computador: {}.", kept.join(", ").to_lowercase()) };
        foot(
            column![icon(Icon::check, 36.0, p.ok), title("RustBerth removido"), body(text, p.fg2)].spacing(14),
            row![Space::new().width(Length::Fill), btn(p, Kind::Primary, "Fechar", None, Some(Message::Quit))],
        )
    }
}

fn round(c: Color) -> container::Style {
    container::Style { background: Some(c.into()), border: iced::border::rounded(99), ..Default::default() }
}

fn foot<'a>(c: impl Into<Element<'a, Message>>, buttons: iced::widget::Row<'a, Message>) -> Element<'a, Message> {
    column![container(c).height(Length::Fill), container(buttons.width(Length::Fill)).padding(pad(14.0, 0.0, 0.0))].into()
}

fn busy<'a>(p: Pal, what: &'a str) -> Element<'a, Message> {
    container(column![icon(Icon::loader, 28.0, p.accent), ui::heading(what)].spacing(16).align_x(Alignment::Center)).center(Length::Fill).into()
}

/// Mensagens do motor começam em minúscula e sem ponto: aqui elas são frases.
pub fn sentence(s: &str) -> String {
    let s = s.trim();
    let mut it = s.chars();
    let Some(first) = it.next() else { return String::new() };
    let dot = if s.ends_with(['.', '!', '?', ':']) { "" } else { "." };
    format!("{}{}{dot}", first.to_uppercase(), it.as_str())
}

#[cfg(test)]
impl Setup {
    /// Instalação começando, sem o motor.
    pub fn working_sample(&mut self, plan: Value) {
        self.event(&plan);
        self.run = self.plan.iter().flat_map(|p| &p.items).filter(|i| i.id != "tunel").map(|i| (i.id.clone(), Run::Waiting)).collect();
        self.screen = Screen::Working;
    }
}
