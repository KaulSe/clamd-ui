use super::*;
use gpui_kit::component::Disableable;
use std::f32::consts::TAU;

fn ring(t: Palette, diameter: f32, fraction: Option<f32>, elapsed: Duration) -> Div {
    let label = fraction.map(|f| format!("{}%", (f * 100.).floor() as u32));
    let phase = if fraction.is_some() {
        0.
    } else {
        (elapsed.as_secs_f32() / 2.).fract()
    };
    let sweep = fraction.unwrap_or(0.28);
    let arc = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let width = diameter * 0.09;
            let radius = (diameter - width) / 2.;
            let point_at = |turn: f32| {
                let angle = (phase + turn) * TAU;
                center + point(px(radius * angle.sin()), px(-radius * angle.cos()))
            };
            let mut track = PathBuilder::stroke(px(width * 0.8));
            track.move_to(point_at(0.));
            for step in 1..=144 {
                track.line_to(point_at(step as f32 / 144.));
            }
            if let Ok(path) = track.build() {
                window.paint_path(path, t.muted.opacity(0.16));
            }
            // Overlapping round samples give the sweep rounded ends and a
            // continuous blue-to-turquoise gradient along its circumference.
            let steps = (sweep * TAU * radius).ceil() as usize;
            for i in 0..steps {
                let ratio = i as f32 / steps.saturating_sub(1).max(1) as f32;
                let position = point_at(ratio * sweep);
                let color = Rgba {
                    r: 0.06,
                    g: 0.38 + 0.43 * ratio,
                    b: 0.98 - 0.11 * ratio,
                    a: 1.,
                };
                let half = px(width / 2.);
                let rect = Bounds::new(position - point(half, half), size(px(width), px(width)));
                window.paint_quad(fill(rect, color).corner_radii(half));
            }
        },
    )
    .absolute()
    .size_full();
    row()
        .relative()
        .size(px(diameter))
        .justify_center()
        .child(arc)
        .when_some(label, |d, label| {
            d.child(heading(diameter * 0.25).child(label))
        })
        .when(fraction.is_none(), |d| {
            d.child(icon("Scan", diameter * 0.34, t.blue))
        })
}

fn detail_row(
    compact: bool,
    symbol: &'static str,
    color: u32,
    label: &'static str,
    value: String,
) -> Div {
    row()
        .w_full()
        .min_h(px(if compact { 41. } else { 51. }))
        .px_4()
        .py_1()
        .child(
            row()
                .justify_center()
                .flex_shrink_0()
                .size(px(30.))
                .rounded(px(8.))
                .bg(rgb(color))
                .child(icon(symbol, 19., rgb(0xffffff))),
        )
        .child(div().text_size(px(16.)).flex_shrink_0().child(label))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .whitespace_normal()
                .child(value),
        )
}

fn details(t: Palette, compact: bool, rows: [(&'static str, u32, &'static str, String); 3]) -> Div {
    let mut list = t.panel().w_full();
    for (index, (symbol, color, label, value)) in rows.into_iter().enumerate() {
        if index > 0 {
            list = list.child(t.rule());
        }
        list = list.child(detail_row(compact, symbol, color, label, value));
    }
    list
}

fn dashboard(
    compact: bool,
    headline: &'static str,
    subtitle: String,
    t: Palette,
    graphic: impl IntoElement,
    actions: Option<Div>,
    list: Div,
) -> Div {
    column()
        .items_center()
        .gap(px(if compact { 6. } else { 12. }))
        .child(graphic)
        .child(
            heading(if compact { 24. } else { 31. })
                .font_weight(FontWeight::BOLD)
                .child(headline),
        )
        .child(t.detail().text_center().text_size(px(17.)).child(subtitle))
        .when_some(actions, |d, actions| {
            d.child(actions.my(px(if compact { 4. } else { 10. })))
        })
        .child(list)
}

impl Desktop {
    pub(super) fn overview(
        &self,
        t: Palette,
        busy: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let last = self.attempts.last();
        let (version, signatures) = self.signature_summary();
        let current = signatures == "Up to date";
        let headline = match last {
            _ if busy => "Scan in progress",
            Some(a) if !a.findings.is_empty() => "Detections in the last scan",
            Some(a) if a.status != "Completed" || a.warning_count > 0 => "Review scan coverage",
            _ if !current => "Check your signatures",
            Some(_) => "No threats found in the last scan",
            None => "Ready to scan",
        };
        let subtitle = last.map_or_else(
            || "No scans yet this session".into(),
            |a| {
                format!(
                    "{} · {} files processed · {}",
                    a.title, a.processed, a.status
                )
            },
        );
        let review = last.is_some_and(|a| {
            !a.findings.is_empty() || a.status != "Completed" || a.warning_count > 0
        });
        let action = (busy || review).then(|| {
            row().child(
                Button::new("overview-action")
                    .primary()
                    .label(if busy { "View scan" } else { "Review results" })
                    .rounded(px(22.))
                    .h(px(36.))
                    .min_w(px(144.))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.page = if busy { "Scan" } else { "Activity" };
                        cx.notify()
                    })),
            )
        });
        let diameter = if compact {
            108.
        } else if review || busy {
            138.
        } else {
            178.
        };
        let graphic = if !current || review || busy {
            row()
                .size(px(diameter))
                .justify_center()
                .child(icon(
                    if busy { "Scan" } else { "warning" },
                    diameter * 0.72,
                    if busy { t.blue } else { t.warning },
                ))
                .into_any_element()
        } else {
            img(self.illustrations.shield.clone())
                .size(px(diameter))
                .into_any_element()
        };
        let mut list = t.panel().w_full();
        for (symbol, color, label, value, page) in [
            (
                "database",
                0x339d78,
                "Local engine",
                version.to_owned(),
                "Database",
            ),
            (
                if current { "verified" } else { "warning" },
                if current { 0x447fe3 } else { 0xda8927 },
                "Signatures",
                signatures.to_owned(),
                "Database",
            ),
            (
                "Activity",
                0x149a9a,
                "Scans this session",
                self.attempts.len().to_string(),
                "Activity",
            ),
        ] {
            let link = Button::new(label)
                .ghost()
                .w_full()
                .p_0()
                .h(px(if compact { 41. } else { 51. }))
                .accessibility_label(format!("{label}, {value}, open {page}"))
                .when(label == "Signatures", |button| {
                    button.tooltip(self.database_tooltip())
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.page = page;
                    cx.notify()
                }))
                .child(
                    detail_row(compact, symbol, color, label, value)
                        .text_color(t.ink)
                        .child(icon("forward", 16., t.muted)),
                );
            list = list.child(link).child(t.rule());
        }
        let startup = Button::new("login-settings")
            .ghost()
            .flex_1()
            .min_w_0()
            .p_0()
            .h(px(if compact { 41. } else { 51. }))
            .accessibility_label("Start at login settings")
            .on_click(cx.listener(|s, _, _, cx| {
                s.page = "Settings";
                cx.notify()
            }))
            .child(
                detail_row(
                    compact,
                    "startup",
                    0x586cc6,
                    "Start at login",
                    String::new(),
                )
                .text_color(t.ink),
            );
        let startup = row().pr_4().child(startup);
        let startup = match login::enabled() {
            Ok(enabled) => startup.child(self.login_switch(enabled, t, cx)),
            Err(_) => startup.child(t.detail().child("Unavailable")),
        };
        dashboard(
            compact,
            headline,
            subtitle,
            t,
            graphic,
            action,
            list.child(startup),
        )
    }

    pub(super) fn database_page(&self, t: Palette, compact: bool, cx: &mut Context<Self>) -> Div {
        let engine = &self.database.engine;
        let headline = match self.database.age_hours() {
            Some(hours) if hours > 48 => "Signatures need an update",
            Some(_) => "Signatures are up to date",
            None => "Signature age unknown",
        };
        let details = details(
            t,
            compact,
            [
                ("database", 0x339d78, "Local engine", engine.to_owned()),
                (
                    "Database",
                    0x447fe3,
                    "Database version",
                    self.database
                        .revision
                        .clone()
                        .unwrap_or_else(|| "Unavailable".into()),
                ),
                ("Activity", 0x149a9a, "Published", self.database.timestamp()),
            ],
        );
        let actions = row().child(
            Button::new("update-database")
                .primary()
                .rounded(px(20.))
                .min_w(px(144.))
                .h(px(40.))
                .loading(self.updating)
                .label(if self.updating {
                    "Checking…"
                } else {
                    "Update now"
                })
                .on_click(cx.listener(|s, _, _, cx| s.update_database(cx))),
        );
        let diameter = if compact { 125. } else { 192. };
        let subtitle = match self.database.age_hours() {
            Some(0) => "Published less than an hour ago".into(),
            Some(1) => "Published an hour ago".into(),
            Some(hours) => format!("Published {hours} hours ago"),
            None => "ClamAV did not report a publication date.".into(),
        };
        column()
            .gap_3()
            .child(dashboard(
                compact,
                headline,
                subtitle,
                t,
                img(self.illustrations.database.clone()).size(px(diameter)),
                Some(actions),
                details,
            ))
            .child(self.service_panel(t, cx))
    }

    pub(super) fn current_scan(&self, t: Palette, compact: bool, cx: &mut Context<Self>) -> Div {
        let a = self.attempts.last().expect("active scan has an attempt");
        let paused = self.pause_started.is_some();
        let stopping = self.cancel.load(Ordering::Relaxed);
        let elapsed = self
            .pause_started
            .unwrap_or_else(Instant::now)
            .duration_since(a.start)
            .saturating_sub(self.pause_duration);
        let fraction = a
            .total
            .filter(|&total| total > 0)
            .map(|total| (a.processed as f32 / total as f32).min(1.));
        let headline = if stopping {
            "Stopping scan…"
        } else if paused {
            "Scan paused"
        } else if cfg!(target_os = "macos") {
            "Scanning your Mac"
        } else {
            "Scanning your device"
        };
        let subtitle = match fraction {
            _ if stopping || paused => format!("{} · {}", a.title, a.backend),
            Some(f) if f >= 1. => "Finishing scan…".into(),
            Some(f) if f > 0. && elapsed.as_secs() >= 2 => {
                let seconds = (elapsed.as_secs_f32() * (1. - f) / f).ceil() as u64;
                if seconds < 60 {
                    "Less than a minute remaining".into()
                } else {
                    format!("About {} minutes remaining", seconds.div_ceil(60))
                }
            }
            None => format!("{} · Discovering files…", a.title),
            _ => "Estimating time remaining…".into(),
        };
        let actions = row()
            .child(
                Button::new("toggle-pause")
                    .primary()
                    .rounded(px(22.))
                    .h(px(40.))
                    .w(px(124.))
                    .label(if paused { "Resume" } else { "Pause" })
                    .disabled(stopping)
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(started) = s.pause_started.take() {
                            s.pause_duration += started.elapsed();
                        } else {
                            s.pause_started = Some(Instant::now());
                        }
                        s.paused.store(s.pause_started.is_some(), Ordering::Relaxed);
                        cx.notify()
                    })),
            )
            .child(
                Button::new("stop-scan")
                    .rounded(px(22.))
                    .h(px(40.))
                    .w(px(124.))
                    .label("Stop")
                    .disabled(stopping)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.cancel.store(true, Ordering::SeqCst);
                        cx.notify()
                    })),
            );
        let folder = std::path::Path::new(&a.location)
            .parent()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Waiting for first file…".into());
        let count = a.findings.len();
        let disclosure = Button::new("live-findings")
            .ghost()
            .w_full()
            .px_0()
            .h(px(if compact { 41. } else { 51. }))
            .aria_expanded(self.findings_open)
            .accessibility_label(format!("Threats found, {count}"))
            .on_click(cx.listener(|s, _, _, cx| {
                s.findings_open = !s.findings_open;
                cx.notify()
            }))
            .child(
                detail_row(
                    compact,
                    "warning",
                    0xe84e59,
                    "Threats found",
                    count.to_string(),
                )
                .text_color(t.ink)
                .child(icon(
                    if self.findings_open {
                        "down"
                    } else {
                        "forward"
                    },
                    16.,
                    t.muted,
                )),
            );
        let list = t
            .panel()
            .w_full()
            .child(detail_row(
                compact,
                "folder",
                0x30ac69,
                "Files scanned",
                a.processed.to_string(),
            ))
            .child(t.rule())
            .child(disclosure)
            .when(self.findings_open, |d| {
                if count == 0 {
                    d.child(
                        t.detail()
                            .px_4()
                            .pb_3()
                            .child("No threats detected so far."),
                    )
                } else {
                    d.child(self.findings(self.attempts.len() - 1, t, cx).px_4().pb_3())
                }
            })
            .child(t.rule())
            .child(detail_row(
                compact,
                "folder",
                0x447fe3,
                "Current folder",
                folder,
            ));
        dashboard(
            compact,
            headline,
            subtitle,
            t,
            ring(t, if compact { 132. } else { 204. }, fraction, elapsed),
            Some(actions),
            list,
        )
    }
}
