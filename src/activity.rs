use super::*;
use gpui_kit::component::Disableable;

impl Desktop {
    pub(super) fn activity(
        &self,
        t: Palette,
        busy: bool,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let count = self.attempts.len();
        let scanned: usize = self.attempts.iter().map(|a| a.processed).sum();
        let detections: usize = self.attempts.iter().map(|a| a.findings.len()).sum();
        let title = match count {
            0 => "No scans yet".into(),
            1 => "1 scan this session".into(),
            _ => format!("{count} scans this session"),
        };
        let summary = if count == 0 {
            "Scan results appear here until you quit ClamAV.".into()
        } else {
            format!(
                "{scanned} files processed · {detections} {}",
                if detections == 1 {
                    "detection"
                } else {
                    "detections"
                }
            )
        };
        let diameter = match (compact, count) {
            (true, _) => 110.,
            (_, 0) => 200.,
            _ => 146.,
        };
        let mut body = column().gap_3().child(
            column()
                .items_center()
                .mb_3()
                .when(count == 0, |d| d.mt(px(if compact { 16. } else { 54. })))
                .child(img(self.illustrations.clock.clone()).size(px(diameter)))
                .child(
                    heading(if compact { 24. } else { 30. })
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(t.detail().text_size(px(16.)).child(summary))
                .when(count == 0, |d| {
                    d.child(
                        row().mt_5().child(
                            Button::new("open-scan")
                                .primary()
                                .h(px(40.))
                                .min_w(px(150.))
                                .rounded(px(20.))
                                .label("Choose scan")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.page = "Scan";
                                    cx.notify()
                                })),
                        ),
                    )
                }),
        );
        for (i, a) in self.attempts.iter().enumerate().rev() {
            let elapsed = if a.status == "Scanning" {
                a.start.elapsed()
            } else {
                a.elapsed
            };
            let mut scan_panel = t.panel().id(("scan", i)).p_4().gap_3();
            let color = match a.status.as_str() {
                "Scanning" => t.accent,
                "Incomplete" => t.warning,
                "Completed" if a.warning_count == 0 && a.findings.is_empty() => t.success,
                _ => t.muted,
            };
            let status = if a.status == "Scanning" && self.pause_started.is_some() {
                "Paused"
            } else {
                &a.status
            };
            let mut header = row()
                .flex_wrap()
                .child(
                    row()
                        .justify_center()
                        .rounded(px(9.))
                        .size(px(34.))
                        .bg(color.opacity(0.12))
                        .child(icon("Scan", 20., color)),
                )
                .child(heading(18.).child(a.title.clone()))
                .child(t.status(status.to_owned(), color))
                .child(div().flex_1());
            if a.status == "Scanning" {
                header = header
                    .child(
                        Button::new("view-scan")
                            .ghost()
                            .label("View scan")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = "Scan";
                                cx.notify()
                            })),
                    )
                    .child(
                        t.button(
                            "Cancel scan",
                            cx.listener(|s, _, _, cx| {
                                s.cancel.store(true, Ordering::SeqCst);
                                s.notice = "Canceling scan…".into();
                                cx.notify()
                            }),
                        )
                        .kind(Kind::Danger),
                    );
            } else if a.status == "Incomplete" && !busy {
                header = header.child(div().id(("retry", i)).child(t.button(
                    "Retry with clamscan",
                    cx.listener(move |s, _, _, cx| {
                        let a = &s.attempts[i];
                        s.start(&a.title.clone(), a.roots.clone(), true);
                        cx.notify()
                    }),
                )));
            }
            scan_panel = scan_panel.child(header).child(t.rule());
            let progress = if let Some(total) = a.total.filter(|n| *n > 0) {
                let fraction = (a.processed as f32 / total as f32).min(1.);
                if a.status == "Scanning" {
                    scan_panel = scan_panel.child(
                        Progress::new("scan-progress")
                            .small()
                            .color(color)
                            .value(fraction * 100.)
                            .accessibility_label("Files processed"),
                    );
                }
                format!(
                    "{} of {total} files · {}%",
                    a.processed,
                    (fraction * 100.) as usize
                )
            } else {
                format!("{} files processed", a.processed)
            };
            let n = a.findings.len();
            scan_panel = scan_panel.child(
                row()
                    .flex_wrap()
                    .child(heading(14.).child(progress))
                    .child(
                        t.detail()
                            .child(format!("{}s · {}", elapsed.as_secs(), a.backend)),
                    )
                    .child(
                        heading(14.)
                            .text_color(if n > 0 { t.danger } else { t.muted })
                            .child(format!(
                                "{n} {}",
                                if n == 1 { "detection" } else { "detections" }
                            )),
                    ),
            );
            if !a.location.is_empty() {
                scan_panel = scan_panel.child(t.detail().child(format!(
                    "{} · {}",
                    if a.status == "Scanning" {
                        "Current file"
                    } else {
                        "Last file"
                    },
                    a.location
                )))
            }
            if a.warning_count > 0 {
                let label = format!(
                    "{} coverage {} · {} details",
                    a.warning_count,
                    if a.warning_count == 1 {
                        "warning"
                    } else {
                        "warnings"
                    },
                    if a.show_warnings { "Hide" } else { "Show" }
                );
                scan_panel =
                    scan_panel.child(div().text_color(t.warning).id(("warnings", i)).child(
                        t.button(
                            label,
                            cx.listener(move |s, _, _, cx| {
                                s.attempts[i].show_warnings = !s.attempts[i].show_warnings;
                                cx.notify()
                            }),
                        ),
                    ));
                if a.show_warnings {
                    if a.errors.len() < a.warning_count {
                        scan_panel = scan_panel.child(format!(
                            "Showing {} of {} coverage warnings",
                            a.errors.len(),
                            a.warning_count
                        ));
                    }
                    for warning in &a.errors {
                        scan_panel = scan_panel.child(div().text_sm().child(warning.clone()));
                    }
                }
            }

            if !a.findings.is_empty() {
                scan_panel = scan_panel.child(self.findings(i, t, cx));
            }
            body = body.child(scan_panel);
        }
        body
    }

    pub(super) fn findings(&self, i: usize, t: Palette, cx: &mut Context<Self>) -> Div {
        let a = &self.attempts[i];
        let mut list = column().gap_2();
        if a.findings.len() > 12 {
            let pages = a.findings.len().div_ceil(12);
            let mut pager = row().justify_between().child(
                t.detail()
                    .child(format!("Page {} of {pages}", a.finding_page + 1)),
            );
            for (name, next) in [
                ("Previous", a.finding_page.saturating_sub(1)),
                ("Next", (a.finding_page + 1).min(pages - 1)),
            ] {
                pager = pager.child(
                    Button::new(name)
                        .label(name)
                        .disabled(next == a.finding_page)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.attempts[i].finding_page = next;
                            cx.notify()
                        })),
                );
            }
            list = list.child(pager);
        }
        for (j, f) in a
            .findings
            .iter()
            .enumerate()
            .skip(a.finding_page * 12)
            .take(12)
        {
            list = list
                .child(t.rule())
                .child(heading(15.).text_color(t.danger).child(f.sig.clone()))
                .child(
                    t.detail()
                        .whitespace_normal()
                        .child(f.path.display().to_string()),
                );
            if let Some(action) = &f.action {
                list = list.child(action.clone());
                continue;
            }
            let mut controls = row()
                .flex_wrap()
                .gap_2()
                .id(SharedString::from(format!("finding-{i}-{j}")));
            for (action, label) in [
                ("Quarantine", "Quarantine"),
                ("Ignore", "Ignore once"),
                ("Exclude", "Exclude from future scans"),
            ] {
                controls = controls.child(
                    t.button(
                        label,
                        cx.listener(move |s, _, _, cx| {
                            let f = &s.attempts[i].findings[j];
                            let result = match action {
                                "Quarantine" => {
                                    let path = f.path.clone();
                                    let sig = f.sig.clone();
                                    let hash = f.hash.clone();
                                    let settings = s.settings.clone();
                                    s.attempts[i].findings[j].action =
                                        Some("Verifying transfer…".into());
                                    cx.spawn(async move |view, cx| {
                                        let result = cx
                                            .background_executor()
                                            .spawn(async move {
                                                Vault::open()?.isolate(
                                                    &path,
                                                    hash.as_deref().ok_or_else(|| {
                                                        anyhow::anyhow!("Rescan before quarantine")
                                                    })?,
                                                    &sig,
                                                    |copy| {
                                                        scan::confirm_detection(
                                                            &settings, copy, &sig,
                                                        )
                                                    },
                                                )
                                            })
                                            .await;
                                        let _ = view.update(cx, |s: &mut Desktop, cx| {
                                            s.quarantine = load_quarantine();
                                            match result {
                                                Ok(()) => {
                                                    s.attempts[i].findings[j].action =
                                                        Some("Quarantined".into())
                                                }
                                                Err(e) => {
                                                    s.attempts[i].findings[j].action = None;
                                                    s.notice = e.to_string()
                                                }
                                            }
                                            cx.notify()
                                        });
                                    })
                                    .detach();
                                    cx.notify();
                                    return;
                                }
                                "Exclude" => {
                                    let mut updated = s.settings.clone();
                                    if !updated.excluded.contains(&f.path) {
                                        updated.excluded.push(f.path.clone());
                                    }
                                    updated.save().map(|_| s.settings = updated)
                                }
                                _ => Ok(()),
                            };
                            match result {
                                Ok(()) => {
                                    let message = if action == "Exclude" {
                                        "Excluded from future scans"
                                    } else {
                                        "Ignored for this scan"
                                    };
                                    s.attempts[i].findings[j].action = Some(message.into());
                                    s.notice = message.into()
                                }
                                Err(e) => s.notice = e.to_string(),
                            }
                            cx.notify()
                        }),
                    )
                    .when(action == "Quarantine", |d| d.kind(Kind::Primary)),
                );
            }
            list = list.child(controls);
        }

        list
    }
}
