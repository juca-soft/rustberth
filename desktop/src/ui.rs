//! Cores, ícones e peças visuais, com as mesmas medidas e cores do painel.

use iced::{
    border,
    widget::{button, checkbox, column, container, progress_bar, row, scrollable, svg, text, text_input, toggler, Space},
    Alignment, Background, Border, Color, Element, Font, Length, Padding, Shadow, Theme, Vector,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pal {
    pub dark: bool,
    pub bg: Color,
    pub side: Color,
    pub card: Color,
    pub raised: Color,
    pub line: Color,
    pub fg: Color,
    pub fg2: Color,
    pub fg3: Color,
    pub accent: Color,
    pub ok: Color,
    pub err: Color,
    pub warn: Color,
    pub primary: Color,
}

const fn hex(c: u32) -> Color {
    Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const DARK: Pal = Pal {
    dark: true,
    bg: hex(0x111113),
    side: hex(0x0c0c0e),
    card: hex(0x18191b),
    raised: hex(0x212225),
    line: hex(0x26282c),
    fg: hex(0xedeef0),
    fg2: hex(0xb0b4ba),
    fg3: hex(0x8b8f98),
    accent: hex(0x8fb2f4),
    ok: hex(0x4cc38a),
    err: hex(0xf2777b),
    warn: hex(0xf0b04c),
    primary: hex(0x3d70d6),
};

pub const LIGHT: Pal = Pal {
    dark: false,
    bg: hex(0xffffff),
    side: hex(0xf5f5f6),
    card: hex(0xffffff),
    raised: hex(0xf1f1f3),
    line: hex(0xe7e7ea),
    fg: hex(0x18181b),
    fg2: hex(0x4f4f58),
    fg3: hex(0x696972),
    accent: hex(0x2b63cc),
    ok: hex(0x16834a),
    err: hex(0xcc2f36),
    warn: hex(0x9a5b00),
    primary: hex(0x2b63cc),
};

/// O azul da logo, usado na lateral do setup nos dois temas, como no assistente do painel.
pub const NAVY: Color = hex(0x0e1a33);

impl Pal {
    pub fn theme(&self) -> Theme {
        Theme::custom(
            "RustBerth",
            iced::theme::Palette { background: self.bg, text: self.fg, primary: self.primary, success: self.ok, warning: self.warn, danger: self.err },
        )
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

// ---------------------------------------------------------------- texto

pub const BODY: f32 = 14.0;
pub const SMALL: f32 = 13.0;

/// As fontes do painel vão junto: o Windows Server e um Linux mínimo não as têm.
pub const FONTS: [&[u8]; 3] =
    [include_bytes!("../assets/fonts/Inter-Regular.ttf"), include_bytes!("../assets/fonts/Inter-SemiBold.ttf"), include_bytes!("../assets/fonts/GeistMono-Regular.ttf")];

pub fn sans() -> Font {
    Font::with_name("Inter")
}
pub fn bold() -> Font {
    Font { weight: iced::font::Weight::Semibold, ..sans() }
}
pub fn mono() -> Font {
    Font::with_name("Geist Mono")
}

pub fn settings() -> iced::Settings {
    iced::Settings { id: Some("rustberth-app".into()), fonts: FONTS.map(Into::into).to_vec(), default_font: sans(), default_text_size: BODY.into(), ..Default::default() }
}

pub fn title<'a, M: 'a>(s: impl ToString) -> Element<'a, M> {
    text(s.to_string()).size(24).font(bold()).into()
}
pub fn heading<'a, M: 'a>(s: impl ToString) -> Element<'a, M> {
    text(s.to_string()).size(15).font(bold()).into()
}
pub fn body<'a, M: 'a>(s: impl ToString, c: Color) -> Element<'a, M> {
    text(s.to_string()).size(BODY).color(c).line_height(1.5).into()
}
pub fn small<'a, M: 'a>(s: impl ToString, c: Color) -> Element<'a, M> {
    text(s.to_string()).size(SMALL).color(c).line_height(1.45).into()
}
pub fn code<'a, M: 'a>(s: impl ToString, c: Color) -> Element<'a, M> {
    text(s.to_string()).size(12.5).font(mono()).color(c).line_height(1.5).into()
}

// ---------------------------------------------------------------- ícones

macro_rules! icons {
    ($($name:ident),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub fn data(self) -> &'static [u8] {
                match self { $(Self::$name => include_bytes!(concat!("../assets/icons/", stringify!($name), ".svg"))),* }
            }
        }
    };
}
#[allow(non_camel_case_types)]
mod icon_names {
    icons!(
        house, boxes, logs, settings, wrench, archive, check, x, alert, refresh, external, play, square, lock, unlock, arrow, back, down, up, circle, loader, download, trash, copy, github, cloud, clock
    );
}
pub use icon_names::Icon;

pub fn icon<'a, M: 'a>(i: Icon, size: f32, c: Color) -> Element<'a, M> {
    svg(svg::Handle::from_memory(i.data())).width(size).height(size).style(move |_, _| svg::Style { color: Some(c) }).into()
}

pub const LOGO: &[u8] = include_bytes!("../../docs/assets/logo.svg");

pub fn logo<'a, M: 'a>(size: f32) -> Element<'a, M> {
    svg(svg::Handle::from_memory(LOGO)).width(size).height(size).into()
}

// ---------------------------------------------------------------- peças

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Plain,
    Ghost,
    Danger,
}

pub fn btn<'a, M: Clone + 'a>(p: Pal, kind: Kind, label: impl ToString, ic: Option<Icon>, msg: Option<M>) -> Element<'a, M> {
    let on = msg.is_some();
    let fg = match kind {
        Kind::Primary => Color::WHITE,
        Kind::Danger => p.err,
        _ => p.fg,
    };
    let fg = if on { fg } else { alpha(fg, 0.5) };
    let mut r = row![].spacing(8).align_y(Alignment::Center);
    if let Some(i) = ic {
        r = r.push(icon(i, 15.0, fg));
    }
    let r = r.push(text(label.to_string()).size(BODY).font(bold()).color(fg));
    button(r)
        .padding([8, 14])
        .on_press_maybe(msg)
        .style(move |_, st| {
            let (base, hover, line) = match kind {
                Kind::Primary => (p.primary, Color { r: p.primary.r * 0.9, g: p.primary.g * 0.9, b: p.primary.b * 0.9, a: 1.0 }, Color::TRANSPARENT),
                Kind::Ghost => (Color::TRANSPARENT, p.raised, Color::TRANSPARENT),
                Kind::Plain | Kind::Danger => (p.card, p.raised, p.line),
            };
            let bg = match st {
                button::Status::Hovered | button::Status::Pressed => hover,
                button::Status::Disabled => alpha(base, 0.5),
                button::Status::Active => base,
            };
            button::Style { background: Some(bg.into()), text_color: fg, border: border::rounded(8).color(line).width(1), ..Default::default() }
        })
        .into()
}

/// Linha clicável, sem cara de botão.
pub fn bare<'a, M: Clone + 'a>(p: Pal, inner: impl Into<Element<'a, M>>, active: bool, msg: Option<M>) -> Element<'a, M> {
    button(inner.into())
        .padding([8, 12])
        .width(Length::Fill)
        .on_press_maybe(msg)
        .style(move |_, st| {
            let bg = if active || matches!(st, button::Status::Hovered | button::Status::Pressed) { Some(if p.dark { p.raised } else { p.line }.into()) } else { None };
            button::Style { background: bg, text_color: p.fg, border: border::rounded(8), ..Default::default() }
        })
        .into()
}

fn frame(bg: Color, line: Color, radius: f32) -> container::Style {
    container::Style { background: Some(bg.into()), border: border::rounded(radius).color(line).width(1), ..Default::default() }
}

pub fn card<'a, M: 'a>(p: Pal, inner: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(inner).padding(18).width(Length::Fill).style(move |_| frame(p.card, p.line, 12.0)).into()
}

/// Aviso com a cor do estado: ícone, texto e, embaixo, o que mais couber.
pub fn note<'a, M: 'a>(p: Pal, c: Color, ic: Icon, s: impl ToString) -> Element<'a, M> {
    container(row![icon(ic, 16.0, c), container(small(s, p.fg)).width(Length::Fill)].spacing(10))
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_| frame(alpha(c, 0.10), alpha(c, 0.35), 10.0))
        .into()
}

pub fn badge<'a, M: 'a>(c: Color, s: impl ToString) -> Element<'a, M> {
    container(text(s.to_string()).size(12).font(bold()).color(c)).padding([3, 9]).style(move |_| frame(alpha(c, 0.12), Color::TRANSPARENT, 99.0)).into()
}

pub fn dot<'a, M: 'a>(c: Color, size: f32) -> Element<'a, M> {
    container(Space::new().width(size).height(size)).style(move |_| frame(c, Color::TRANSPARENT, size)).into()
}

pub fn hline<'a, M: 'a>(c: Color) -> Element<'a, M> {
    container(Space::new().width(Length::Fill).height(1)).style(move |_| container::Style { background: Some(c.into()), ..Default::default() }).into()
}

/// Linhas separadas por um traço, dentro de um quadro.
pub fn list<'a, M: 'a>(p: Pal, rows: Vec<Element<'a, M>>) -> Element<'a, M> {
    let mut c = column![];
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            c = c.push(hline(p.line));
        }
        c = c.push(container(r).padding([12, 16]).width(Length::Fill));
    }
    container(c).width(Length::Fill).style(move |_| frame(p.card, p.line, 12.0)).into()
}

pub fn bar<'a, M: 'a>(track: Color, fill: Color, value: f32, height: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0))
        .girth(height)
        .style(move |_| progress_bar::Style { background: track.into(), bar: fill.into(), border: border::rounded(height / 2.0) })
        .into()
}

pub fn check<'a, M: 'a>(p: Pal, label: &str, on: bool, msg: Option<impl Fn(bool) -> M + 'a>) -> Element<'a, M> {
    checkbox(on)
        .label(label.to_string())
        .size(18)
        .spacing(10)
        .text_size(BODY)
        .on_toggle_maybe(msg)
        .style(move |_, st| {
            let (on, off) = match st {
                checkbox::Status::Active { is_checked } | checkbox::Status::Hovered { is_checked } => (is_checked, false),
                checkbox::Status::Disabled { is_checked } => (is_checked, true),
            };
            let fade = if off { 0.45 } else { 1.0 };
            checkbox::Style {
                background: if on { alpha(p.primary, fade).into() } else { p.card.into() },
                icon_color: Color::WHITE,
                border: border::rounded(5).color(if on { alpha(p.primary, fade) } else { p.fg3 }).width(1),
                text_color: Some(alpha(p.fg, fade)),
            }
        })
        .into()
}

pub fn switch<'a, M: 'a>(p: Pal, on: bool, msg: Option<impl Fn(bool) -> M + 'a>) -> Element<'a, M> {
    toggler(on)
        .size(22)
        .on_toggle_maybe(msg)
        .style(move |_, st| {
            let on = matches!(st, toggler::Status::Active { is_toggled: true } | toggler::Status::Hovered { is_toggled: true } | toggler::Status::Disabled { is_toggled: true });
            toggler::Style {
                background: if on { p.primary } else { p.fg3 }.into(),
                background_border_width: 0.0,
                background_border_color: Color::TRANSPARENT,
                foreground: Color::WHITE.into(),
                foreground_border_width: 0.0,
                foreground_border_color: Color::TRANSPARENT,
                text_color: None,
                border_radius: None,
                padding_ratio: 0.12,
            }
        })
        .into()
}

pub fn input<'a, M: Clone + 'a>(p: Pal, hint: &str, value: &str, secret: bool, msg: impl Fn(String) -> M + 'a) -> text_input::TextInput<'a, M> {
    text_input(hint, value).on_input(msg).secure(secret).size(BODY).padding([9, 12]).style(move |_, st| text_input::Style {
        background: p.card.into(),
        border: border::rounded(8).color(if matches!(st, text_input::Status::Focused { .. }) { p.primary } else { p.line }).width(1),
        icon: p.fg3,
        placeholder: p.fg3,
        value: p.fg,
        selection: alpha(p.primary, 0.35),
    })
}

pub fn scroll<'a, M: 'a>(p: Pal, inner: impl Into<Element<'a, M>>) -> scrollable::Scrollable<'a, M> {
    scrollable(inner).width(Length::Fill).style(move |t, st| {
        let mut s = scrollable::default(t, st);
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller { background: Background::Color(alpha(p.fg3, 0.45)), border: border::rounded(4) },
        };
        s.vertical_rail = rail;
        s.horizontal_rail = rail;
        s
    })
}

/// Caixa por cima da tela, com o resto escurecido.
pub fn modal<'a, M: Clone + 'a>(p: Pal, under: Element<'a, M>, inner: Element<'a, M>) -> Element<'a, M> {
    let sheet = container(inner).padding(24).max_width(480).style(move |_| container::Style {
        shadow: Shadow { color: alpha(Color::BLACK, 0.35), offset: Vector::new(0.0, 8.0), blur_radius: 28.0 },
        ..frame(p.card, p.line, 14.0)
    });
    let veil = container(sheet).center(Length::Fill).padding(20).style(|_| container::Style { background: Some(alpha(Color::BLACK, 0.5).into()), ..Default::default() });
    iced::widget::stack![under, iced::widget::opaque(veil)].into()
}

pub fn filled(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(c.into()), ..Default::default() }
}

/// Conteúdo de uma área com rolagem: deixa livre o espaço da barra.
pub fn gutter<'a, M: 'a>(inner: impl Into<Element<'a, M>>) -> container::Container<'a, M> {
    container(inner).padding(Padding { top: 0.0, right: 16.0, bottom: 10.0, left: 0.0 })
}

pub fn pad(top: f32, x: f32, bottom: f32) -> Padding {
    Padding { top, right: x, bottom, left: x }
}

/// A logo em RGBA, para a janela e a bandeja. `mark` é a bolinha com a cor do estado.
pub fn logo_rgba(size: u32, mark: Option<Color>) -> Vec<u8> {
    use resvg::{tiny_skia, usvg};
    let mut px = tiny_skia::Pixmap::new(size, size).expect("tamanho válido");
    let tree = usvg::Tree::from_data(LOGO, &usvg::Options::default()).expect("logo válida");
    let k = size as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut px.as_mut());
    if let Some(c) = mark {
        let s = size as f32;
        for (r, c) in [(s * 0.27, Color::WHITE), (s * 0.20, c)] {
            let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            let [r8, g8, b8, _] = c.into_rgba8();
            paint.set_color_rgba8(r8, g8, b8, 255);
            if let Some(path) = tiny_skia::PathBuilder::from_circle(s * 0.74, s * 0.74, r) {
                px.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
        }
    }
    px.pixels().iter().flat_map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect()
}
