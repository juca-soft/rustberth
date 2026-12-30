//! Ícone na bandeja: o estado resumido e as ações rápidas.

use crate::ui;
use iced::futures::{channel::mpsc, SinkExt, Stream};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Unknown,
    Ok,
    Attention,
    Down,
}

impl Level {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("ok") => Self::Ok,
            Some("attention") => Self::Attention,
            Some("down") => Self::Down,
            _ => Self::Unknown,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Ok => "Tudo no ar",
            Self::Attention => "Atenção",
            Self::Down => "Parado",
            Self::Unknown => "Verificando",
        }
    }
    pub fn color(self, p: ui::Pal) -> iced::Color {
        match self {
            Self::Ok => p.ok,
            Self::Attention => p.warn,
            Self::Down => p.err,
            Self::Unknown => p.fg3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A bandeja existe: fechar a janela pode deixar o app aberto.
    Ready,
    Window,
    Panel,
    Restart,
    Logs,
    Quit,
}

#[cfg_attr(windows, allow(dead_code))]
const ITEMS: [(&str, Action); 4] = [("Abrir painel", Action::Panel), ("Reiniciar serviço", Action::Restart), ("Ver logs", Action::Logs), ("Abrir RustBerth", Action::Window)];

pub fn events() -> impl Stream<Item = Action> {
    iced::stream::channel(16, async |mut out: mpsc::Sender<Action>| {
        if let Some(mut rx) = platform::start().await {
            let _ = out.send(Action::Ready).await;
            while let Some(a) = rx.recv().await {
                let _ = out.send(a).await;
            }
        }
        std::future::pending::<()>().await;
    })
}

pub use platform::set;

#[cfg(unix)]
mod platform {
    use super::*;
    use ksni::{menu::StandardItem, MenuItem, TrayMethods};
    use std::sync::OnceLock;
    use tokio::sync::mpsc;

    struct Tray {
        level: Level,
        tx: mpsc::UnboundedSender<Action>,
    }
    static HANDLE: OnceLock<ksni::Handle<Tray>> = OnceLock::new();

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            "rustberth".into()
        }
        fn title(&self) -> String {
            format!("RustBerth: {}", self.level.name())
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            [22u32, 32, 48]
                .map(|n| {
                    let mut data = ui::logo_rgba(n, Some(self.level.color(ui::DARK)));
                    for px in data.chunks_exact_mut(4) {
                        px.rotate_right(1); // RGBA → ARGB
                    }
                    ksni::Icon { width: n as i32, height: n as i32, data }
                })
                .to_vec()
        }
        fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
            let _ = self.tx.send(Action::Window);
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            let mut m: Vec<MenuItem<Self>> = vec![StandardItem { label: self.title(), enabled: false, ..Default::default() }.into(), MenuItem::Separator];
            for (label, a) in ITEMS {
                m.push(StandardItem { label: label.into(), activate: Box::new(move |t: &mut Self, _| {
                    let _ = t.tx.send(a);
                }), ..Default::default() }.into());
            }
            m.push(MenuItem::Separator);
            m.push(StandardItem { label: "Sair".into(), activate: Box::new(|t: &mut Self, _| {
                let _ = t.tx.send(Action::Quit);
            }), ..Default::default() }.into());
            m
        }
    }

    /// `None`: este ambiente não tem bandeja (GNOME sem a extensão, servidor sem tela).
    pub async fn start() -> Option<mpsc::UnboundedReceiver<Action>> {
        let (tx, rx) = mpsc::unbounded_channel();
        let h = Tray { level: Level::Unknown, tx }.spawn().await.ok()?;
        HANDLE.set(h).ok()?;
        Some(rx)
    }

    pub fn set(level: Level) {
        if let Some(h) = HANDLE.get() {
            tokio::spawn(h.update(move |t| t.level = level));
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::cell::RefCell;
    use tokio::sync::mpsc;
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    thread_local!(static TRAY: RefCell<Option<(TrayIcon, MenuItem)>> = const { RefCell::new(None) });

    fn icon(level: Level) -> Option<Icon> {
        Icon::from_rgba(ui::logo_rgba(32, Some(level.color(ui::DARK))), 32, 32).ok()
    }

    pub async fn start() -> Option<mpsc::UnboundedReceiver<Action>> {
        let (tx, rx) = mpsc::unbounded_channel();
        let menu_tx = tx.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            let a = ITEMS.iter().find(|(n, _)| e.id.0 == *n).map_or(Action::Quit, |i| i.1);
            let _ = menu_tx.send(a);
        })));
        TrayIconEvent::set_event_handler(Some(move |e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = tx.send(Action::Window);
            }
        }));
        Some(rx)
    }

    /// Chamado sempre na thread da janela, que é a única que recebe os cliques do Windows.
    pub fn set(level: Level) {
        TRAY.with_borrow_mut(|t| {
            let text = format!("RustBerth: {}", level.name());
            if let Some((tray, state)) = t {
                let _ = tray.set_icon(icon(level));
                let _ = tray.set_tooltip(Some(&text));
                state.set_text(text);
                return;
            }
            let menu = Menu::new();
            let state = MenuItem::new(&text, false, None);
            let _ = menu.append(&state);
            let _ = menu.append(&PredefinedMenuItem::separator());
            for (label, _) in ITEMS {
                let _ = menu.append(&MenuItem::with_id(label, label, true, None));
            }
            let _ = menu.append(&PredefinedMenuItem::separator());
            let _ = menu.append(&MenuItem::with_id("sair", "Sair", true, None));
            let mut b = TrayIconBuilder::new().with_menu(Box::new(menu)).with_menu_on_left_click(false).with_tooltip(text);
            if let Some(i) = icon(level) {
                b = b.with_icon(i);
            }
            *t = b.build().ok().map(|i| (i, state));
        });
    }
}
