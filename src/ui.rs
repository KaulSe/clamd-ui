use gpui_kit::{
    component::{Theme as KitTheme, label::Label},
    prelude::*,
    *,
};
use std::borrow::Cow;

pub struct Icons;
impl AssetSource for Icons {
    fn list(&self, prefix: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(prefix)
    }
    fn load(&self, name: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let path = match name {
            "brand" => {
                "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 13a4 4 0 1 1 8 0 M12 13V9 M10 13l-2-3 M14 13l2-3 M10 16h4"
            }
            "Scan" => {
                "M3 8V5q0-2 2-2h3m8 0h3q2 0 2 2v3m0 8v3q0 2-2 2h-3m-8 0H5q-2 0-2-2v-3M2 12h20"
            }
            "Session" => "M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l4 2",
            "Quarantine" => "M4 10h16v11H4z M7 10V7a5 5 0 0 1 10 0v3M12 15v2",
            "Settings" => {
                "M4 6h4m4 0h8M4 12h10m4 0h2M4 18h3m4 0h9M12 6a2 2 0 1 0-4 0 2 2 0 1 0 4 0M18 12a2 2 0 1 0-4 0 2 2 0 1 0 4 0M11 18a2 2 0 1 0-4 0 2 2 0 1 0 4 0"
            }
            "Quick scan" => "M14 2 4 14h7l-1 8 10-12h-7z",
            "Home scan" => "M2 11 12 3l10 8M5 9v12h5v-7h4v7h5V9",
            "Full system scan" => "M3 16 6 5h12l3 11M3 15h18v5H3zM16 17.5h1",
            "verified" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 12l3 3 5-6",
            "warning" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M12 8v4 M12 15v.1",
            "database" => {
                "M4 6a8 3 0 1 0 16 0 8 3 0 1 0-16 0v12a8 3 0 0 0 16 0V6M4 12a8 3 0 0 0 16 0"
            }
            "folder" => "M2 19V6q0-2 2-2h5l3 3h7q2 0 2 2v1M2 19l3-8h17l-3 9H3z",
            "scan-folder.svg" => return Ok(Some(Cow::Borrowed(include_bytes!("scan-folder.svg")))),
            _ => return gpui_kit::assets::Assets.load(name),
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
pub struct Palette {
    pub paper: Rgba,
    pub rail: Rgba,
    pub surface: Rgba,
    pub tint: Rgba,
    pub selection: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub sky: Rgba,
    pub blue: Rgba,
    pub violet: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
}
impl Palette {
    pub fn new(window: &Window) -> Self {
        let dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let pair = |day, night| rgb(if dark { night } else { day });
        Self {
            paper: pair(0xffffff, 0x141b20),
            surface: pair(0xffffff, 0x1b252b),
            rail: pair(0xf3f7f8, 0x10161b),
            tint: pair(0xeffaf7, 0x19312e),
            selection: pair(0xd7f2eb, 0x20433e),
            ink: pair(0x152c34, 0xeff8f8),
            muted: pair(0x546b75, 0xa7bbc5),
            line: pair(0xdce6e9, 0x304048),
            accent: pair(0x006e61, 0x73e2c7),
            sky: pair(0xd9f2f6, 0x1b3946),
            blue: pair(0x2969b1, 0x89bfff),
            violet: pair(0x7550bc, 0xbf9fff),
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
    pub fn panel(self) -> Div {
        column()
            .rounded(px(14.))
            .border_1()
            .border_color(self.line)
            .bg(self.surface)
    }
    pub fn status(self, label: impl Into<SharedString>, color: Rgba) -> Div {
        row()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(color.opacity(0.10))
            .text_color(color)
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .child(div().size(px(6.)).rounded_full().bg(color))
            .child(Label::new(label).text_color(color))
    }
    pub fn sync(window: &mut Window, cx: &mut App) {
        let palette = Self::new(window);
        KitTheme::sync_system_appearance(Some(window), cx);
        KitTheme::update(cx, |theme| {
            let colors = &mut theme.colors;
            theme.radius = px(8.);
            colors.button = palette.surface.into();
            colors.button_hover = palette.tint.into();
            colors.button_active = palette.selection.into();
            colors.button_foreground = palette.ink.into();
            // The workspace paints its own solid background over the blurred window.
            colors.background = transparent_black();
            colors.foreground = palette.ink.into();
            colors.border = palette.line.into();
            colors.accent = palette.selection.into();
            colors.accent_foreground = palette.accent.into();
            let primary = Hsla::from(palette.accent);
            colors.primary = primary;
            colors.button_primary = primary;
            colors.button_primary_hover = primary.opacity(0.88);
            colors.button_primary_active = primary.opacity(0.78);
            let foreground = if theme.mode.is_dark() {
                palette.rail.into()
            } else {
                white()
            };
            colors.primary_foreground = foreground;
            colors.button_primary_foreground = foreground;
            colors.ring = primary;
        });
    }
    pub fn empty(self, name: &'static str, title: &'static str, copy: &'static str) -> Div {
        column()
            .items_center()
            .px_5()
            .py(px(66.))
            .text_center()
            .bg(self.surface)
            .rounded(px(14.))
            .border_1()
            .border_color(self.line)
            .gap_2()
            .child(icon(name, 36., self.accent))
            .child(heading(18.).mt_2().child(Label::new(title)))
            .child(self.detail().child(Label::new(copy)))
    }
}
