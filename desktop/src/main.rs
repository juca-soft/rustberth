//! Janela do RustBerth: o setup e o aplicativo de bandeja. É uma face da CLI: ver `client`.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod client;
mod embedded;
mod os;
mod panel;
mod setup;
mod tray;
mod ui;

use iced::{theme::Mode, time, window, Element, Size, Subscription, Task, Theme};
use std::time::Duration;

enum Screen {
    Setup(Box<setup::Setup>),
    Panel(Box<panel::Panel>),
}

struct App {
    screen: Screen,
    window: Option<window::Id>,
    pal: ui::Pal,
    tray: bool,
}

#[derive(Debug, Clone)]
enum Message {
    Setup(setup::Message),
    Panel(panel::Message),
    Opened(window::Id),
    Close(window::Id),
    Theme(Mode),
    Tray(tray::Action),
    Tick,
}

#[derive(Debug, Clone, Default)]
struct Args {
    setup: bool,
    remove: bool,
    go: bool,
    keep: Option<String>,
    tray: bool,
    update: bool,
    replace: bool,
}

fn parse(mut a: impl Iterator<Item = String>) -> Args {
    // o instalador com o .msi dentro só serve para o setup
    let mut r = Args { setup: embedded::MSI.is_some(), ..Default::default() };
    while let Some(x) = a.next() {
        match x.as_str() {
            "--setup" => r.setup = true,
            "--remove" => r.remove = true,
            "--go" => r.go = true,
            "--keep" => r.keep = a.next(),
            "--tray" => r.tray = true,
            "--update" => r.update = true,
            "--replace" => r.replace = true,
            _ => {}
        }
    }
    r
}

fn main() -> iced::Result {
    let args = parse(std::env::args().skip(1));
    let mut lock = None;
    if !args.setup && !args.remove && !args.update {
        // `--replace`: o app se reabriu com outra permissão, e o anterior ainda está fechando
        for _ in 0..if args.replace { 30 } else { 1 } {
            lock = os::single_instance();
            if lock.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if lock.is_none() {
            return Ok(());
        }
    }
    let r = iced::daemon(move || boot(&args), App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .settings(ui::settings())
        .run();
    drop(lock);
    r
}

fn boot(a: &Args) -> (App, Task<Message>) {
    let (screen, start) = if a.setup || a.remove {
        let (s, t) = setup::Setup::new(a.remove, a.go, a.keep.as_deref());
        (Screen::Setup(Box::new(s)), t.map(Message::Setup))
    } else {
        let (p, t) = panel::Panel::new(a.update);
        (Screen::Panel(Box::new(p)), t.map(Message::Panel))
    };
    let mut app = App { screen, window: None, pal: ui::DARK, tray: false };
    let open = if a.tray { Task::none() } else { app.show() };
    (app, Task::batch([iced::system::theme().map(Message::Theme), open, start]))
}

impl App {
    fn show(&mut self) -> Task<Message> {
        if let Some(id) = self.window {
            return Task::batch([window::minimize(id, false), window::gain_focus(id)]);
        }
        let size = match &self.screen {
            Screen::Setup(s) if s.removing() => Size::new(600.0, 640.0),
            Screen::Setup(_) => Size::new(900.0, 640.0),
            Screen::Panel(_) => Size::new(1000.0, 700.0),
        };
        let (id, t) = window::open(window::Settings {
            size,
            min_size: Some(Size::new(size.width.min(760.0), 520.0)),
            position: window::Position::Centered,
            icon: window::icon::from_rgba(ui::logo_rgba(64, None), 64, 64).ok(),
            exit_on_close_request: false,
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific { application_id: "rustberth-app".into(), ..Default::default() },
            ..Default::default()
        });
        self.window = Some(id);
        t.map(Message::Opened)
    }

    fn update(&mut self, m: Message) -> Task<Message> {
        match (m, &mut self.screen) {
            (Message::Setup(m), Screen::Setup(s)) => s.update(m).map(Message::Setup),
            (Message::Panel(m), Screen::Panel(p)) => p.update(m).map(Message::Panel),
            (Message::Opened(id), _) => window::gain_focus(id),
            (Message::Close(id), Screen::Setup(s)) => {
                // no meio de uma instalação a janela fica: ela é a única que mostra o resultado
                if s.busy() { window::minimize(id, true) } else { iced::exit() }
            }
            (Message::Close(id), Screen::Panel(_)) => {
                if !self.tray {
                    return iced::exit();
                }
                self.window = None;
                window::close(id)
            }
            (Message::Theme(mode), _) => {
                self.pal = if mode == Mode::Light { ui::LIGHT } else { ui::DARK };
                Task::none()
            }
            (Message::Tray(a), Screen::Panel(p)) => {
                if a == tray::Action::Quit {
                    return iced::exit();
                }
                self.tray = true;
                let t = p.update(panel::Message::Tray(a)).map(Message::Panel);
                // a confirmação e os logs aparecem na janela
                if matches!(a, tray::Action::Ready | tray::Action::Panel) { t } else { Task::batch([self.show(), t]) }
            }
            (Message::Tick, Screen::Setup(s)) => s.update(setup::Message::Tick).map(Message::Setup),
            (Message::Tick, Screen::Panel(p)) => {
                let t = p.update(panel::Message::Tick).map(Message::Panel);
                if os::asked_to_show() { Task::batch([self.show(), t]) } else { t }
            }
            _ => Task::none(),
        }
    }

    fn view(&self, _: window::Id) -> Element<'_, Message> {
        match &self.screen {
            Screen::Setup(s) => s.view(self.pal).map(Message::Setup),
            Screen::Panel(p) => p.view(self.pal).map(Message::Panel),
        }
    }

    fn title(&self, _: window::Id) -> String {
        match &self.screen {
            Screen::Setup(s) if s.removing() => "Remover o RustBerth",
            Screen::Setup(_) => "Setup do RustBerth",
            Screen::Panel(_) => "RustBerth",
        }
        .into()
    }

    fn theme(&self, _: window::Id) -> Theme {
        self.pal.theme()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut s = vec![window::close_requests().map(Message::Close), iced::system::theme_changes().map(Message::Theme)];
        match &self.screen {
            Screen::Setup(x) if x.ticking() => s.push(time::every(Duration::from_secs(1)).map(|_| Message::Tick)),
            Screen::Setup(_) => {}
            Screen::Panel(_) => {
                s.push(time::every(Duration::from_secs(1)).map(|_| Message::Tick));
                s.push(Subscription::run(tray::events).map(Message::Tray));
            }
        }
        Subscription::batch(s)
    }
}

#[cfg(test)]
mod tests {
    //! Desenha todas as telas sem janela. Com `RUSTBERTH_TELAS=pasta`, grava cada uma em PNG.
    use super::*;
    use iced_test::Simulator;
    use panel::Page;
    use serde_json::json;

    fn draw<M: Clone + 'static>(name: &str, size: (f32, f32), view: impl Fn(ui::Pal) -> Element<'static, M>) {
        for (pal, suffix) in [(ui::DARK, "escuro"), (ui::LIGHT, "claro")] {
            let mut sim = Simulator::with_size(ui::settings(), size, view(pal));
            let shot = sim.snapshot(&pal.theme()).expect("a tela precisa desenhar");
            if let Some(dir) = std::env::var_os("RUSTBERTH_TELAS") {
                let _ = shot.matches_image(std::path::Path::new(&dir).join(format!("{name}-{suffix}.png")));
            }
        }
    }

    fn items() -> serde_json::Value {
        let i = |id: &str, name: &str, stage: &str, state: &str, installed: Option<&str>, expected: &str, required: bool| {
            json!({ "id": id, "name": name, "stage": stage, "state": state, "installed": installed, "expected": expected, "detail": if state == "ok" { "" } else { "não encontrado" },
                "required": required, "fix": "instale pelo setup", "needs": (id == "servico").then_some("password") })
        };
        json!({ "type": "plan", "version": "0.4.0", "os": "Windows Server 2022 Standard (build 20348)", "admin": true, "log": r"C:\ProgramData\RustBerth\setup.log", "items": [
            i("sistema", "Sistema", "sistema", "ok", Some("Windows Server 2022"), "Windows 10 ou Server 2019", true),
            i("config", "Configuração e pasta de dados", "sistema", "missing", None, r"C:\ProgramData\RustBerth\rustberth.toml", true),
            i("git", "Git", "dependencias", "ok", Some("2.56.1"), "2.30 ou mais nova", true),
            i("node", "Node.js", "dependencias", "outdated", Some("18.20.1"), "20 ou mais nova (instala a 24.21.0)", false),
            i("docker", "Docker Engine", "dependencias", "missing", None, "20.10 ou mais nova", false),
            i("compose", "Docker Compose", "dependencias", "missing", None, "2 ou mais nova", false),
            i("servico", "Serviço do RustBerth", "servico", "missing", None, "iniciando com o sistema", true),
            i("tunel", "Túnel da Cloudflare", "servico", "missing", None, "opcional", false),
            i("painel", "Painel", "painel", "missing", None, "versão 0.4.0", true),
        ]})
    }

    fn leak<T>(t: T) -> &'static T {
        Box::leak(Box::new(t))
    }

    #[tokio::test]
    async fn telas_do_setup() {
        use client::Msg;
        use setup::{Message as M, Setup};
        let ev = |v| M::Event(Msg::Event(v));
        let size = (900.0, 640.0);
        let mut s = Setup::new(false, false, None).0;
        draw("setup-1-inicio", size, { let s = leak(Setup::new(false, false, None).0); move |p| s.view(p) });
        let _ = s.update(M::Checked(Ok((0, items()))));
        let _ = s.update(M::Pick("compose".into(), false));
        draw("setup-2-escolha", size, { let s = leak(std::mem::replace(&mut s, Setup::new(false, false, None).0)); move |p| s.view(p) });

        let run = |finish: bool, details: bool| {
            let mut s = Setup::new(false, false, None).0;
            s.working_sample(items());
            for (id, v) in [("sistema", None), ("config", None), ("git", None), ("node", Some("falhou"))] {
                let _ = s.update(ev(json!({ "type": "start", "id": id })));
                let _ = s.update(ev(json!({ "type": "log", "line": format!("▸ {id}") })));
                let _ = s.update(ev(match v {
                    None => json!({ "type": "item", "id": id, "name": id, "stage": if id == "git" { "dependencias" } else { "sistema" }, "state": "ok", "installed": "2.56.1", "expected": "", "detail": "", "required": true }),
                    Some(_) => json!({ "type": "failed", "id": id, "name": "Node.js", "error": "a soma SHA-256 do arquivo baixado não confere", "fix": "confira a conexão e tente de novo" }),
                }));
            }
            let _ = s.update(ev(json!({ "type": "start", "id": "docker" })));
            if details {
                let _ = s.update(M::Details);
            }
            if finish {
                let _ = s.update(M::Event(Msg::Done(Ok((1, json!({ "reboot": false, "url": "http://127.0.0.1:29100", "setup_link": null }))))));
            }
            s
        };
        draw("setup-3-andamento", size, { let s = leak(run(false, false)); move |p| s.view(p) });
        draw("setup-4-detalhes", size, { let s = leak(run(false, true)); move |p| s.view(p) });
        draw("setup-5-fim", size, { let s = leak(run(true, false)); move |p| s.view(p) });
        let mut r = Setup::new(true, false, None).0;
        let _ = r.update(M::Keep("logs", false));
        draw("remover-1", (600.0, 640.0), { let s = leak(r); move |p| s.view(p) });
        let mut r = Setup::new(true, false, Some("projetos")).0;
        let _ = r.update(M::Ask(true));
        draw("remover-2", (600.0, 640.0), { let s = leak(r); move |p| s.view(p) });
    }

    #[tokio::test]
    async fn telas_do_app() {
        let status = json!({
            "version": "0.4.0", "level": "attention", "limited": false, "problems": ["o último deploy de loja falhou"],
            "service": { "installed": true, "active": true, "enabled": true }, "panel": { "ok": true, "url": "http://127.0.0.1:29100" },
            "proxy": { "ok": true, "listen": "127.0.0.1:29102" }, "docker": { "ok": true, "version": "29.1.3" }, "github": true, "cloudflare": false,
            "toolchains": [{ "name": "Node.js", "version": "24.21.0" }, { "name": "pnpm", "version": "12.4.2" }, { "name": "Go", "version": null }],
            "machine": { "cpu": 23.0, "mem_used": 22.6e9, "mem_total": 32.5e9, "disk_used": 230e9, "disk_total": 250e9 },
            "projects": [
                { "slug": "site", "name": "Site", "driver": "static", "desired": "running", "state": "running", "deployed": true, "url": "https://cliente.com.br", "cpu_limit": null, "memory_limit_mb": null, "last_deploy": { "status": "ready" } },
                { "slug": "loja", "name": "Loja", "driver": "container", "desired": "running", "state": "running", "deployed": true, "url": "http://127.0.0.1:29111", "cpu_limit": 0.5, "memory_limit_mb": 512, "last_deploy": { "status": "failed" } },
            ],
        });
        let mut down = status.clone();
        down["level"] = "down".into();
        down["limited"] = true.into();
        down["service"]["active"] = false.into();
        down["panel"]["ok"] = false.into();
        down["problems"] = json!(["o serviço está parado", "o painel não responde em http://127.0.0.1:29100: a porta 29100 já está em uso"]);
        let show = |name: &str, p: panel::Panel| draw(name, (1000.0, 700.0), { let p = leak(p); move |pal| p.view(pal) });
        show("app-inicio", panel::Panel::sample(Page::Home, status.clone()));
        show("app-parado", panel::Panel::sample(Page::Home, down));
        show("app-projetos", panel::Panel::sample(Page::Projects, status.clone()));
        let mut p = panel::Panel::sample(Page::Config, status.clone());
        let k = |key: &str, value: serde_json::Value, help: &str, restart: bool| json!({ "key": key, "value": value, "help": help, "restart": restart });
        p.put(Page::Config, json!([k("server_name", json!("servidor"), "nome do servidor no painel", false), k("listen", json!("127.0.0.1:29100"), "endereço e porta do painel", true),
            k("public_url", json!(null), "endereço do painel na internet", false), k("auto_update", json!(true), "instalar versões novas sozinho", false), k("auto_update_hour", json!(4), "hora da atualização automática, de 0 a 23", false)]));
        let _ = p.update(panel::Message::Draft("server_name".into(), "produção".into()));
        show("app-config", p);
        let mut p = panel::Panel::sample(Page::Tools, status.clone());
        p.put(Page::Tools, items());
        show("app-dependencias", p);
        let mut p = panel::Panel::sample(Page::Backup, status.clone());
        p.put(Page::Backup, json!([{ "file": "/var/lib/rustberth/backups/rustberth-backup-20261230-134809.tar.gz", "size": 5538, "version": "0.4.0", "created_at": "2026-12-30T13:48:09-03:00", "projects": false }]));
        show("app-backup", p);
        let mut p = panel::Panel::sample(Page::Logs, status.clone());
        for l in ["2026-12-30T10:28:27Z  INFO rustberth: RustBerth em http://127.0.0.1:29100", "2026-12-30T10:28:31Z  INFO deploy: site no ar"] {
            let _ = p.update(panel::Message::Log(client::Msg::Event(json!({ "line": l }))));
        }
        show("app-logs", p);
        let mut p = panel::Panel::sample(Page::About, status);
        p.put(Page::About, json!({ "available": true, "latest": { "version": "0.5.0", "url": "https://github.com" } }));
        show("app-atualizacao", p);
        let mut p = panel::Panel::sample(Page::Home, json!({ "level": "ok" }));
        let _ = p.update(panel::Message::Ask(panel::restart()));
        show("app-confirmar", p);
    }

    #[test]
    fn argumentos() {
        let a = parse(["--remove", "--go", "--keep", "projetos,config"].map(String::from).into_iter());
        assert!(a.remove && a.go && !a.setup);
        assert_eq!(a.keep.as_deref(), Some("projetos,config"));
    }
}
