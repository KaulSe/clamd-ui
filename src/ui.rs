use gpui::{prelude::*, *};
use std::borrow::Cow;

pub struct Icons;
impl AssetSource for Icons {
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
    fn load(&self, name: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let path = match name {
            "brand" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 13a4 4 0 1 1 8 0 M12 13V9 M10 13l-2-3 M14 13l2-3 M10 16h4",
            "Scan" => "M3 8V5q0-2 2-2h3m8 0h3q2 0 2 2v3m0 8v3q0 2-2 2h-3m-8 0H5q-2 0-2-2v-3M2 12h20",
            "Session" => "M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l4 2",
            "Quarantine" => "M4 10h16v11H4z M7 10V7a5 5 0 0 1 10 0v3M12 15v2",
            "Settings" => "M4 6h4m4 0h8M4 12h10m4 0h2M4 18h3m4 0h9M12 6a2 2 0 1 0-4 0 2 2 0 1 0 4 0M18 12a2 2 0 1 0-4 0 2 2 0 1 0 4 0M11 18a2 2 0 1 0-4 0 2 2 0 1 0 4 0",
            "Quick scan" => "M14 2 4 14h7l-1 8 10-12h-7z",
            "Home scan" => "M2 11 12 3l10 8M5 9v12h5v-7h4v7h5V9",
            "Full system scan" => "M3 16 6 5h12l3 11M3 15h18v5H3zM16 17.5h1",
            "database" => "M4 6a8 3 0 1 0 16 0 8 3 0 1 0-16 0v12a8 3 0 0 0 16 0V6M4 12a8 3 0 0 0 16 0",
            "folder" => "M2 19V6q0-2 2-2h5l3 3h7q2 0 2 2v1M2 19l3-8h17l-3 9H3z",
            "file" => "M5 2h9l5 5v15H5zM13 2v6h6M9 13h6m-6 4h4",
            "drop" => return Ok(Some(Cow::Borrowed(br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="76" viewBox="0 0 100 76">
<path opacity=".34" d="M17 57V18Q17 13 22 13H40L47 20H75Q81 20 81 26V58Z"/>
<path opacity=".83" d="M26 30L29 7L63 11L69 19L67 30Z"/>
<path d="M17 58L23 33Q24 29 28 29H83Q87 29 86 33L80 59Q79 63 75 63H22Q17 63 17 58Z"/>
<path fill="none" stroke="black" stroke-width="3" stroke-linecap="round" d="M4 19V10Q4 5 9 5H17M83 5H91Q96 5 96 10V19M4 57V66Q4 71 9 71H17M83 71H91Q96 71 96 66V57"/></svg>"#))),
            _ => return Ok(None),
        };
        Ok(Some(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" fill="none" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="{path}"/></svg>"#).into_bytes().into()))
    }
}

pub fn row() -> Div {
    div().flex().items_center().gap_3()
}
pub fn column() -> Div {
    div().flex().flex_col().min_w_0().flex_shrink_0()
}
pub fn heading(size: f32) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).text_size(px(size))
}
pub fn icon(name: &'static str, size: f32, color: Rgba) -> Svg {
    svg()
        .path(name)
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}
#[derive(Clone, Copy)]
pub struct Theme {
    pub paper: Rgba,
    pub rail: Rgba,
    pub tint: Rgba,
    pub selection: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
}
impl Theme {
    pub fn new(window: &Window) -> Self {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let pair = |day, night| rgb(if dark { night } else { day });
        Self {
            paper: pair(0xffffff, 0x191d27),
            rail: pair(0xf2f5fb, 0x121620),
            tint: pair(0xf1f6ff, 0x202c44),
            selection: pair(0xdce7ff, 0x2a406a),
            ink: pair(0x16213b, 0xf1f5ff),
            muted: pair(0x52627c, 0xaabbd5),
            line: pair(0xd6dfea, 0x384356),
            accent: pair(0x234fcb, 0x99baff),
            danger: pair(0xb32538, 0xff929a),
            warning: pair(0x915000, 0xffc372),
            success: pair(0x087855, 0x69d7ad),
        }
    }
    pub fn detail(self) -> Div {
        div().text_size(px(13.)).text_color(self.muted)
    }
    pub fn rule(self) -> Div {
        div().h(px(1.)).bg(self.line).flex_shrink_0()
    }
    pub fn control(
        self,
        id: impl Into<ElementId>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_shrink_0()
            .rounded(px(7.))
            .border_1()
            .border_color(transparent_black())
            .focus(move |d| d.border_color(self.accent))
            .px_3()
            .h(px(34.))
            .font_weight(FontWeight::MEDIUM)
            .on_click(action)
    }
    pub fn button(
        self,
        label: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let label = label.into();
        self.control(label.clone(), action)
            .justify_center()
            .text_size(px(13.))
            .border_color(self.line)
            .bg(self.paper)
            .hover(move |d| d.bg(self.selection))
            .active(move |d| d.bg(self.tint))
            .child(label)
    }
    pub fn empty(self, name: &'static str, title: &'static str, copy: &'static str) -> Div {
        column()
            .items_center()
            .py(px(90.))
            .gap_2()
            .child(icon(name, 36., self.accent))
            .child(heading(18.).mt_2().child(title))
            .child(self.detail().child(copy))
    }
}
