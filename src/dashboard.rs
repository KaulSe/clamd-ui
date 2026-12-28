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
            let steps = (sweep * TAU * radius).ceil() as usize;
            for i in 0..steps {
                let ratio = i as f32 / steps.saturating_sub(1).max(1) as f32;
                let position = point_at(ratio * sweep);
                let color = t.accent;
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
            d.child(icon("Scan", diameter * 0.34, t.emphasis))
        })
}

fn detail_row(
    t: Palette,
    compact: bool,
    symbol: &'static str,
    color: Rgba,
    label: &'static str,
    value: String,
) -> Div {
    row()
        .w_full()
        .min_h(px(if compact { 36. } else { 48. }))
        .px_4()
        .py_1()
        .child(icon(symbol, 19., color))
        .child(div().text_size(px(14.)).flex_shrink_0().child(label))
        .child(
            t.detail()
                .flex_1()
                .min_w_0()
                .text_right()
                .whitespace_normal()
                .child(value),
        )
}

// All curves share the same endpoints at the left, then fan out around the status mark.
fn waves(color: Rgba, compact: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let at = |x: f32, y: f32| bounds.origin + point(px(x * w), px(y * h));
            for n in 0..24 {
                let f = n as f32 / 23.;
                let mut line = PathBuilder::stroke(px(1.));
                line.move_to(at(0., 1.02));
                line.cubic_bezier_to(
                    at(1., 0.12 + f * 0.88),
                    at(0.39, 1. - f * 0.07),
                    at(0.48, -0.38 + f * 1.6),
                );
                if let Ok(path) = line.build() {
                    window.paint_path(path, color.opacity(0.21));
                }
            }
        },
    )
    .absolute()
    .right_0()
    .top_0()
    .h_full()
    .w(relative(if compact { 0.32 } else { 0.48 }))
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
        let (service, service_color) = self.rustinel.status(t);
        let monitoring = !matches!(
            service,
            "Not installed" | "Checking…" | "Service not installed"
        );
        let unread = self.center.unread;
        let (headline, detail, destination, action, color) = if busy {
            let status = if self.cancel.load(Ordering::Relaxed) {
                "Stopping scan…"
            } else if self.pause_started.is_some() {
                "Scan paused"
            } else {
                "Scan in progress"
            };
            (
                status,
                last.map_or_else(String::new, |a| {
                    format!("{} · {} processed", a.title, files(a.processed))
                }),
                "Scan",
                "View scan",
                t.emphasis,
            )
        } else if unread > 0 {
            (
                "Findings to review",
                format!(
                    "{unread} unread {}",
                    if unread == 1 { "finding" } else { "findings" }
                ),
                "Notifications",
                "Review findings",
                t.warning,
            )
        } else if let Some(a) = last
            .filter(|a| !a.findings.is_empty() || a.status != "Completed" || a.warning_count > 0)
        {
            let title = if !a.findings.is_empty() {
                "Detections in the last scan"
            } else if a.status == "Canceled" {
                "Scan canceled"
            } else {
                "Review scan coverage"
            };
            (
                title,
                format!("{} · {} processed", a.title, files(a.processed)),
                "Activity",
                "View results",
                if a.findings.is_empty() {
                    t.warning
                } else {
                    t.danger
                },
            )
        } else if version == "Checking ClamAV…" {
            (
                "Checking scanner…",
                "Reading local engine information.".into(),
                "Scan",
                "Scan options",
                t.emphasis,
            )
        } else if signatures != "Up to date" {
            let title = if version == "Scanner unavailable" {
                "Scanner unavailable"
            } else {
                "Check signatures"
            };
            (
                title,
                format!("{version} · {signatures}"),
                "Database",
                "Check signatures",
                t.warning,
            )
        } else if matches!(service, "Failed" | "Stopped") {
            (
                "Monitoring needs attention",
                format!("Rustinel service · {service}"),
                "Rustinel",
                "View monitoring",
                service_color,
            )
        } else {
            let detail = last.map_or_else(
                || "Choose a file or run a quick scan.".into(),
                |a| format!("{} · {} checked", a.title, files(a.processed)),
            );
            (
                if last.is_some() {
                    "No detections in last scan"
                } else {
                    "Ready to scan"
                },
                detail,
                "Scan",
                "Scan options",
                t.emphasis,
            )
        };
        let quick = destination == "Scan" && !busy;
        let mut actions = row().gap_2().flex_wrap();
        if quick {
            actions = actions.child(self.preset_button(cx));
        }
        actions = actions.child(
            Button::new("home-action")
                .label(action)
                .h(px(38.))
                .rounded(px(9.))
                .px_3()
                .when(!quick, |b| b.primary())
                .on_click(cx.listener(move |s, _, _, cx| {
                    if destination == "Notifications" {
                        s.center.unread_findings();
                    }
                    s.navigate(destination);
                    cx.notify()
                })),
        );
        if !busy && !quick {
            actions = actions.child(self.preset_button(cx).outline());
        }
        let diameter = if compact { 74. } else { 110. };
        let mark = if busy {
            let a = last.expect("a running scan has an attempt");
            let fraction = a
                .total
                .filter(|&n| n > 0)
                .map(|total| (a.processed as f32 / total as f32).min(1.));
            ring(
                t,
                diameter,
                fraction,
                self.pause_started
                    .unwrap_or_else(Instant::now)
                    .duration_since(a.start)
                    .saturating_sub(self.pause_duration),
            )
        } else {
            row().justify_center().child(icon(
                if quick { "brand" } else { "warning" },
                diameter,
                color,
            ))
        };
        let banner = row()
            .relative()
            .overflow_hidden()
            .rounded(px(16.))
            .bg(if color == t.warning {
                t.warning.opacity(0.09)
            } else if color == t.danger {
                t.danger.opacity(0.09)
            } else {
                t.tint
            })
            .px(px(if compact { 16. } else { 26. }))
            .py(px(if compact { 12. } else { 24. }))
            .child(waves(color, compact))
            .child(
                column()
                    .flex_1()
                    .gap_1()
                    .child(
                        heading(if compact { 22. } else { 28. })
                            .font_weight(FontWeight::BOLD)
                            .child(headline),
                    )
                    .child(div().text_size(px(14.)).text_color(t.muted).child(detail))
                    .child(actions.mt_3()),
            )
            .child(mark.mr(px(if compact { 2. } else { 18. })));
        let mut shortcuts = row().gap_2();
        for (symbol, label) in [
            ("document", "Scan files"),
            ("folder", "Scan folder"),
            ("Activity", "Scan history"),
            (
                "Database",
                if self.updating {
                    "Updating…"
                } else if compact {
                    "Update now"
                } else {
                    "Update signatures"
                },
            ),
        ] {
            let update = symbol == "Database";
            let disabled =
                (busy && matches!(symbol, "document" | "folder")) || (update && self.updating);
            shortcuts = shortcuts.child(
                Button::new(label)
                    .flex_1()
                    .min_w_0()
                    .px_0()
                    .rounded(px(11.))
                    .h(px(if compact { 62. } else { 82. }))
                    .disabled(disabled)
                    .accessibility_label(if update { "Update signatures" } else { label })
                    .when(update, |b| b.tooltip("Update ClamAV signatures"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        match symbol {
                            "document" => s.choose_scan(false),
                            "folder" => s.choose_scan(true),
                            "Database" => s.update_database(cx),
                            _ => s.navigate("Activity"),
                        }
                        cx.notify()
                    }))
                    .child(
                        column()
                            .items_center()
                            .gap_2()
                            .child(icon(symbol, if compact { 20. } else { 24. }, t.emphasis))
                            .child(heading(if compact { 13. } else { 14. }).child(label)),
                    ),
            );
        }
        let mut advice = vec![];
        if version == "Scanner unavailable" {
            advice.push((
                "Engine",
                "Check the scanner path",
                "Choose the ClamAV executable in Settings.",
            ));
        } else if signatures == "Update needed" {
            advice.push((
                "Database",
                "Refresh your signatures",
                "Your local database is more than two days old.",
            ));
        }
        if matches!(service, "Stopped" | "Failed") {
            advice.push((
                "Rustinel",
                "Review endpoint monitoring",
                "The Rustinel service isn’t running.",
            ));
        }
        if self.settings.quick.is_empty() {
            advice.push((
                "Locations",
                "Choose Quick Scan folders",
                "Add the locations you check most often.",
            ));
        }
        let scheduled = self
            .schedules
            .store
            .as_ref()
            .is_some_and(|s| s.config.scans.iter().any(|j| j.enabled));
        if self.schedules.error.is_empty() && !scheduled {
            advice.push((
                "Scheduled Scans",
                "Schedule a recurring scan",
                "Choose when to check your files automatically.",
            ));
        } else if scheduled && matches!(login::enabled(), Ok(false)) {
            advice.push((
                "General",
                "Start Harbor at login",
                "Keep scheduled scans running after you sign in.",
            ));
        }
        let mut body = column()
            .gap(px(if compact { 7. } else { 12. }))
            .child(banner)
            .child(heading(16.).mt_1().child("Quick actions"))
            .child(shortcuts);
        if !advice.is_empty() {
            let mut list = t.panel().overflow_hidden();
            for (i, (page, title, reason)) in advice.into_iter().enumerate() {
                list = list
                    .when(i > 0, |d| d.child(t.rule()))
                    .child(self.detail_link(t, cx, page, title, reason.into(), None));
            }
            body = body
                .child(heading(16.).mt_1().child("Recommendations"))
                .child(list);
        }
        if scheduled && self.schedules.error.is_empty() {
            body = body.child(t.panel().overflow_hidden().child(self.detail_link(
                t,
                cx,
                "Scheduled Scans",
                "Next scan",
                self.schedules.next_run(),
                None,
            )));
        }
        let mut summary = row()
            .flex_wrap()
            .gap_2()
            .child(icon("Protection", 18., t.emphasis))
            .child(heading(13.).text_color(t.ink).child("Protection"))
            .child(t.detail().child(format!("Signatures · {signatures}")));
        if monitoring {
            summary = summary.child(
                t.detail()
                    .text_color(service_color)
                    .child(format!("Rustinel · {service}")),
            );
        }
        body.child(
            t.list_button("home-protection", cx)
                .h(px(42.))
                .px_2()
                .accessibility_label("View protection")
                .tooltip(self.database_tooltip())
                .on_click(cx.listener(|s, _, _, cx| {
                    s.navigate("Protection");
                    cx.notify()
                }))
                .child(
                    summary
                        .w_full()
                        .child(div().flex_1())
                        .child(icon("forward", 16., t.muted)),
                ),
        )
    }

    pub(super) fn database_page(&self, t: Palette, compact: bool, cx: &mut Context<Self>) -> Div {
        let engine = &self.database.engine;
        let headline = match self.database.age_hours() {
            Some(hours) if hours > 48 => "Signatures need an update",
            Some(_) => "Signatures are up to date",
            None => "Signature age unknown",
        };
        let details = t
            .panel()
            .child(detail_row(
                t,
                compact,
                "database",
                t.emphasis,
                "Local engine",
                engine.to_owned(),
            ))
            .child(t.rule())
            .child(detail_row(
                t,
                compact,
                "verified",
                t.emphasis,
                "Database version",
                self.database
                    .revision
                    .clone()
                    .unwrap_or_else(|| "Unavailable".into()),
            ))
            .child(t.rule())
            .child(detail_row(
                t,
                compact,
                "Activity",
                t.emphasis,
                "Published",
                self.database.timestamp(),
            ));
        let actions = row().child(
            Button::new("update-database")
                .primary()
                .rounded(px(9.))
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

        let subtitle = match self.database.age_hours() {
            Some(0) => "Published less than an hour ago".into(),
            Some(1) => "Published an hour ago".into(),
            Some(hours) => format!("Published {hours} hours ago"),
            None => "ClamAV did not report a publication date.".into(),
        };
        column()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .gap_3()
                    .py_2()
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(heading(19.).child(headline))
                            .child(t.detail().child(subtitle)),
                    )
                    .child(actions),
            )
            .child(details)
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
                    .rounded(px(9.))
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
                    .rounded(px(9.))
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
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "Waiting for first file…".into());
        let count = a.findings.len();
        let disclosure = t
            .list_button("live-findings", cx)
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
                    t,
                    compact,
                    "warning",
                    if count > 0 { t.danger } else { t.muted },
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
                t,
                compact,
                "folder",
                t.emphasis,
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
                t,
                compact,
                "folder",
                t.emphasis,
                "Current folder",
                folder,
            ));
        column()
            .gap_4()
            .items_center()
            .child(ring(
                t,
                if compact { 112. } else { 178. },
                fraction,
                elapsed,
            ))
            .child(
                column()
                    .gap_1()
                    .items_center()
                    .child(heading(if compact { 22. } else { 26. }).child(headline))
                    .child(t.detail().text_center().child(subtitle)),
            )
            .child(actions)
            .child(list)
    }
}
