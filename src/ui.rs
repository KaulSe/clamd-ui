use gpui_kit::{
    component::{Theme as KitTheme, label::Label},
    prelude::*,
    *,
};
use std::{borrow::Cow, sync::Arc};

// Keep the decoded illustrations alive with the desktop, even when a page
// leaves the element tree or the window is reopened from the tray.
pub struct Illustrations {
    pub shield: Arc<RenderImage>,
    pub folder: Arc<RenderImage>,
    pub clock: Arc<RenderImage>,
    pub lock: Arc<RenderImage>,
    pub database: Arc<RenderImage>,
}

impl Illustrations {
    pub fn new(cx: &App) -> Self {
        let renderer = cx.svg_renderer();
        let render = |bytes: &[u8]| {
            // The source dimensions already cover the largest Retina layout.
            renderer
                .render_single_frame(bytes, 0.5)
                .expect("valid bundled illustration")
        };
        Self {
            shield: render(include_bytes!("shield.svg")),
            folder: render(include_bytes!("scan-folder.svg")),
            clock: render(include_bytes!("activity.svg")),
            lock: render(include_bytes!("lock.svg")),
            database: render(include_bytes!("database.svg")),
        }
    }
}

pub struct Icons;
impl AssetSource for Icons {
    fn list(&self, prefix: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(prefix)
    }
    fn load(&self, name: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let path = match name {
            "startup" => "M12 2v10 M6 5a9 9 0 1 0 12 0",
            "Protection" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 12l3 3 5-6",
            "Rustinel" => "M2 12h5l3-7 4 14 3-7h5 M4 8a9 9 0 0 1 16 0 M4 16a9 9 0 0 0 16 0",
            "Overview" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z",
            "down" => "M5 9l7 7 7-7",
            "document" => "M5 2h9l5 5v15H5z M14 2v6h5 M9 13h6 M9 17h4",
            "forward" => "M9 5l7 7-7 7",
            "brand" => {
                "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 13a4 4 0 1 1 8 0 M12 13V9 M10 13l-2-3 M14 13l2-3 M10 16h4"
            }
            "Scan" => {
                "M3 8V5q0-2 2-2h3m8 0h3q2 0 2 2v3m0 8v3q0 2-2 2h-3m-8 0H5q-2 0-2-2v-3M2 12h20"
            }
            "Scheduled Scans" => "M4 5h16v15H4z M8 3v4m8-4v4M4 10h16M9 15h6",
            "Notifications" => "M5 10a7 7 0 0 1 14 0v4l2 3H3l2-3z M9 20q3 4 6 0",
            "Activity" => "M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l4 2",
            "Quarantine" => "M4 10h16v11H4z M7 10V7a5 5 0 0 1 10 0v3M12 15v2",
            "Settings" => {
                "M4 6h4m4 0h8M4 12h10m4 0h2M4 18h3m4 0h9M12 6a2 2 0 1 0-4 0 2 2 0 1 0 4 0M18 12a2 2 0 1 0-4 0 2 2 0 1 0 4 0M11 18a2 2 0 1 0-4 0 2 2 0 1 0 4 0"
            }
            "Quick scan" => "M14 2 4 14h7l-1 8 10-12h-7z",
            "Home scan" => "M2 11 12 3l10 8M5 9v12h5v-7h4v7h5V9",
            "Full system scan" => "M3 16 6 5h12l3 11M3 15h18v5H3zM16 17.5h1",
            "verified" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M8 12l3 3 5-6",
            "warning" => "M12 2 21 6v5q0 7-9 11Q3 18 3 11V6Z M12 8v4 M12 15v.1",
            "database" | "Database" => {
                "M4 6a8 3 0 1 0 16 0 8 3 0 1 0-16 0v12a8 3 0 0 0 16 0V6M4 12a8 3 0 0 0 16 0"
            }
            "folder" => "M2 19V6q0-2 2-2h5l3 3h7q2 0 2 2v1M2 19l3-8h17l-3 9H3z",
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
    pub seafoam: Rgba,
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
            paper: pair(0xf6faff, 0x142231),
            surface: pair(0xfcfeff, 0x1d3043),
            rail: pair(0xdef0fa, 0x101d2b),
            tint: pair(0xe4f4ff, 0x243e55),
            selection: pair(0xb6ddff, 0x224f73),
            ink: pair(0x14283d, 0xeff8ff),
            muted: pair(0x50677d, 0xb4cbdf),
            line: pair(0xd3e3ed, 0x344f67),
            accent: pair(0x0869cc, 0x78cfff),
            sky: pair(0xe3f7f5, 0x14363f),
            blue: pair(0x2465a9, 0x90c6ff),
            seafoam: pair(0x007f79, 0x62e1cd),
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
}

pub fn isolated_count(items: &[clamd_integration::vault::Item]) -> usize {
    items
        .iter()
        .filter(|item| item.state == "Quarantined")
        .count()
}

pub fn quarantine_header(
    lock: Arc<RenderImage>,
    t: Palette,
    items: &[clamd_integration::vault::Item],
    compact: bool,
) -> Div {
    let count = isolated_count(items);
    let pending = items.len() - count;
    let title = match count {
        0 => "No items isolated".to_owned(),
        1 => "1 item isolated".to_owned(),
        n => format!("{n} items isolated"),
    };
    let message = match pending {
        0 if items.is_empty() => "Files you quarantine from scan results will appear here.".into(),
        0 => "Isolated files are stored separately from their original locations.".into(),
        1 => "1 incomplete transfer needs review.".into(),
        n => format!("{n} incomplete transfers need review."),
    };
    column()
        .items_center()
        .text_center()
        .when(items.is_empty(), |d| {
            d.mt(px(if compact { 16. } else { 58. }))
        })
        .child(img(lock).size(px(if compact { 128. } else { 176. })))
        .child(
            heading(if compact { 24. } else { 31. })
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
        .child(
            t.detail()
                .text_size(px(16.))
                .mb_2()
                .when(pending > 0, |d| d.text_color(t.warning))
                .child(message),
        )
}

pub fn quarantine_details(t: Palette, item: &clamd_integration::vault::Item) -> Div {
    let filename = item
        .path
        .file_name()
        .unwrap_or(item.path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let folder = item
        .path
        .parent()
        .unwrap_or(&item.path)
        .display()
        .to_string();
    let field = |label: &'static str, value: String| {
        row()
            .items_start()
            .py_2()
            .text_size(px(15.))
            .child(div().w(px(144.)).flex_shrink_0().child(label))
            .child(div().flex_1().min_w_0().text_right().child(value))
    };
    let mut panel = t
        .panel()
        .px_5()
        .py_1()
        .child(
            row()
                .py_3()
                .child(icon("document", 34., t.blue))
                .child(heading(19.).flex_1().min_w_0().child(filename)),
        )
        .child(t.rule())
        .child(field("Detected as", item.signature.clone()))
        .child(t.rule())
        .child(field("Original location", folder))
        .child(t.rule());
    if item.state == "Quarantined" {
        let timestamp = item
            .isolated_at
            .map(|time| time.format("%b %-d, %Y at %-I:%M %p").to_string())
            .unwrap_or_else(|| "Time unavailable".into());
        panel = panel.child(field("Isolated", timestamp));
    } else {
        panel = panel.child(field("Status", item.state.clone()).text_color(t.warning));
    }
    if let Some(stage) = item.stage.as_ref().filter(|p| p.exists()) {
        panel = panel
            .child(t.rule())
            .child(field("Original retained at", stage.display().to_string()));
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::isolated_count;
    #[test]
    fn quarantine_count_excludes_incomplete_transfers() {
        let item = |state: &str| clamd_integration::vault::Item {
            id: 1,
            path: "example".into(),
            state: state.into(),
            stage: None,
            signature: "test".into(),
            isolated_at: None,
        };
        assert_eq!(isolated_count(&[]), 0);
        assert_eq!(isolated_count(&[item("Transfer incomplete")]), 0);
        assert_eq!(
            isolated_count(&[
                item("Quarantined"),
                item("Transfer incomplete"),
                item("Quarantined"),
            ]),
            2
        );
    }
}
