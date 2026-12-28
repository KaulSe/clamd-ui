use super::*;
use gpui_kit::component::button::ButtonCustomVariant;

fn section(page: &'static str) -> &'static str {
    match page {
        "Database" | "Rustinel" => "Protection",
        "Activity" => "Notifications",
        _ => page,
    }
}

fn title(page: &'static str) -> &'static str {
    match section(page) {
        "Overview" => "Home",
        "Scheduled Scans" => "Schedules",
        "Notifications" => "Findings",
        name => name,
    }
}

impl Desktop {
    pub(super) fn detail_link(
        &self,
        t: Palette,
        cx: &Context<Self>,
        page: &'static str,
        label: &'static str,
        detail: String,
        status: Option<(&'static str, Rgba)>,
    ) -> Button {
        let (target, symbol) = match page {
            "Engine" => ("Settings", "Scan"),
            "Locations" => ("Settings", "folder"),
            "General" => ("Settings", "startup"),
            _ => (page, page),
        };
        let spoken = format!("{label}, {detail}, {}", status.map_or("", |s| s.0));
        t.list_button(label, cx)
            .h(px(68.))
            .px_3()
            .accessibility_label(spoken)
            .when(page == "Database", |b| b.tooltip(self.database_tooltip()))
            .on_click(cx.listener(move |s, _, _, cx| {
                if target == "Settings" {
                    s.open_settings(page)
                } else {
                    s.navigate(target)
                }
                cx.notify()
            }))
            .child(
                row()
                    .w_full()
                    .child(
                        row()
                            .justify_center()
                            .rounded(px(10.))
                            .size(px(38.))
                            .bg(t.tint)
                            .flex_shrink_0()
                            .child(icon(symbol, 21., t.emphasis)),
                    )
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(heading(15.).text_color(t.ink).child(label))
                            .child(t.detail().truncate().child(detail)),
                    )
                    .when_some(status, |d, (text, color)| d.child(t.status(text, color)))
                    .child(icon("forward", 16., t.muted)),
            )
    }

    pub(super) fn navigate(&mut self, page: &'static str) {
        match page {
            "Quarantine" => self.quarantine = load_quarantine(),
            "Scheduled Scans" => self.reload_schedules(),
            "Overview" | "Rustinel" | "Protection" => self.rustinel.invalidate(),
            _ => (),
        }
        self.page = page;
    }

    pub(super) fn navigation(
        &self,
        t: Palette,
        busy: bool,
        compact: bool,
        short: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let mint = rgb(0x84f1cb);
        let text = rgb(0xd0e5e3);
        let mut rail = column()
            .id("navigation")
            .w(px(sidebar_width(compact)))
            .h_full()
            .bg(t.rail)
            .text_color(text)
            .px_3()
            .pt(px(if cfg!(target_os = "macos") { 44. } else { 22. }))
            .pb_4()
            .gap_1()
            .child(
                row()
                    .px_2()
                    .gap_2()
                    .mb(px(if short { 10. } else { 24. }))
                    .child(icon("brand", 34., mint))
                    .child(
                        heading(23.)
                            .font_weight(FontWeight::BOLD)
                            .text_color(white())
                            .child("Harbor"),
                    ),
            );
        for page in [
            "Overview",
            "Protection",
            "Scan",
            "Scheduled Scans",
            "Notifications",
            "Quarantine",
            "Settings",
        ] {
            if page == "Settings" {
                rail = rail.child(div().flex_1());
            }
            if page == "Notifications" || page == "Settings" {
                rail = rail.child(
                    div()
                        .mx_2()
                        .my(px(if short { 4. } else { 10. }))
                        .h(px(1.))
                        .bg(text.opacity(0.16)),
                );
            }
            let active = section(self.page) == page;
            let color = if active { mint } else { text };
            let count = match page {
                "Notifications" => self.center.unread,
                "Quarantine" => self.quarantine.as_deref().map_or(0, isolated_count),
                _ => 0,
            };
            let name = title(page);
            let label = match page {
                "Scan" if busy => "Scan in progress".into(),
                "Notifications" => format!("Findings, {count} unread"),
                "Quarantine" => format!("Quarantine, {count} isolated"),
                _ => name.to_string(),
            };
            let style = ButtonCustomVariant::new(cx)
                .foreground(color.into())
                .hover(rgb(0x204548).into())
                .active(rgb(0x26554f).into());
            rail = rail.child(
                Button::new(page)
                    .custom(style)
                    .w_full()
                    .h(px(if short { 36. } else { 42. }))
                    .px_3()
                    .rounded(px(0.))
                    .aria_selected(active)
                    .accessibility_label(label)
                    .when(active, |b| {
                        b.bg(rgb(0x22544e)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.navigate(page);
                        cx.notify()
                    }))
                    .child(
                        row()
                            .w_full()
                            .gap(px(if compact { 8. } else { 12. }))
                            .text_color(color)
                            .child(icon(page, 19., color))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(if compact { 13. } else { 15. }))
                                    .child(name),
                            )
                            .when(busy && page == "Scan", |d| {
                                d.child(div().size(px(7.)).rounded_full().bg(mint))
                            })
                            .when(count > 0, |d| {
                                d.child(
                                    heading(12.)
                                        .text_color(if page == "Notifications" {
                                            rgb(0xffcd86)
                                        } else {
                                            color
                                        })
                                        .child(if count > 99 {
                                            "99+".into()
                                        } else {
                                            count.to_string()
                                        }),
                                )
                            }),
                    ),
            );
        }
        rail
    }

    pub(super) fn section_tabs(
        &self,
        t: Palette,
        cx: &Context<Self>,
        tabs: &[(&'static str, &'static str)],
    ) -> Div {
        let settings = self.page == "Settings";
        let current = if settings {
            self.settings_tab
        } else {
            self.page
        };
        let mut buttons = row().gap_1().flex_wrap();
        for &(page, name) in tabs {
            let active = current == page;
            buttons = buttons.child(
                Button::new(page)
                    .ghost()
                    .label(name)
                    .aria_selected(active)
                    .px_3()
                    .h(px(32.))
                    .rounded(px(8.))
                    .when(active, |b| {
                        b.bg(t.selection)
                            .text_color(t.emphasis)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if settings {
                            s.open_settings(page)
                        } else {
                            s.navigate(page)
                        }
                        cx.notify()
                    })),
            );
        }
        buttons
    }

    pub(super) fn page_heading(&self, t: Palette, compact: bool, cx: &Context<Self>) -> Div {
        if self.page == "Overview" {
            return row()
                .flex_wrap()
                .justify_between()
                .child(heading(if compact { 23. } else { 28. }).child("Security overview"))
                .when_some(login::enabled().ok(), |d, on| {
                    d.child(
                        row()
                            .gap_2()
                            .child(t.detail().child("Start at login"))
                            .child(self.login_switch(on, t, cx)),
                    )
                });
        }
        let mut top = column()
            .gap_2()
            .child(heading(if compact { 24. } else { 28. }).child(title(self.page)));
        if matches!(self.page, "Database" | "Rustinel") {
            let name = if self.page == "Database" {
                "Signatures"
            } else {
                "Endpoint monitoring"
            };
            return row()
                .gap_2()
                .child(
                    Button::new("back-protection")
                        .ghost()
                        .label("Protection")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.navigate("Protection");
                            cx.notify()
                        })),
                )
                .child(icon("forward", 16., t.muted))
                .child(heading(if compact { 20. } else { 24. }).child(name));
        }
        let tabs: &[(&str, &str)] = match section(self.page) {
            "Notifications" => &[
                ("Notifications", "All findings"),
                ("Activity", "Scan history"),
            ],
            _ => return top,
        };
        top = top.child(self.section_tabs(t, cx, tabs));
        top
    }
}

#[cfg(test)]
mod tests {
    use super::{section, title};
    #[test]
    fn detail_routes_keep_their_parent_selected() {
        for page in ["Rustinel", "Database"] {
            assert_eq!(section(page), "Protection");
        }
        assert_eq!(title("Activity"), "Findings");
        assert_eq!(title("Scan"), "Scan");
    }
}
