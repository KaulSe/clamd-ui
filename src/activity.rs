use super::*;
use gpui_kit::component::Disableable;

impl Desktop {
    pub(super) fn quarantine_finding(&mut self, i: usize, j: usize, cx: &mut Context<Self>) {
        let f = &self.attempts[i].findings[j];
        if f.action.is_some() {
            return;
        }
        let path = f.path.clone();
        let sig = f.sig.clone();
        let hash = f.hash.clone();
        let settings = self.settings.clone();
        self.attempts[i].findings[j].action = Some("Verifying transfer…".into());
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    Vault::open()?.isolate(
                        &path,
                        hash.as_deref()
                            .ok_or_else(|| anyhow::anyhow!("Rescan before quarantine"))?,
                        &sig,
                        |copy| scan::confirm_detection(&settings, copy, &sig),
                    )
                })
                .await;
            let _ = view.update(cx, |s: &mut Desktop, cx| {
                s.quarantine = load_quarantine();
                match result {
                    Ok(()) => {
                        s.center.resolve(i, j, 2);
                        s.attempts[i].findings[j].action = Some("Quarantined".into());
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
    }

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
            "Scan results appear here until you quit Harbor.".into()
        } else {
            format!(
                "{} processed · {detections} {}",
                files(scanned),
                if detections == 1 {
                    "detection"
                } else {
                    "detections"
                }
            )
        };
        if count == 0 {
            return column()
                .items_center()
                .text_center()
                .gap_2()
                .mt(px(if compact { 16. } else { 54. }))
                .child(icon("Activity", if compact { 52. } else { 72. }, t.accent))
                .child(heading(if compact { 22. } else { 26. }).child(title))
                .child(t.detail().text_size(px(15.)).child(summary))
                .child(
                    row().mt_3().child(
                        Button::new("open-scan")
                            .primary()
                            .h(px(38.))
                            .min_w(px(146.))
                            .rounded(px(9.))
                            .label("Choose scan")
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.page = "Scan";
                                cx.notify()
                            })),
                    ),
                );
        }
        let mut body = column().gap_3().child(
            row()
                .flex_wrap()
                .gap_2()
                .child(heading(16.).child(title))
                .child(t.detail().child(summary)),
        );
        for (i, a) in self.attempts.iter().enumerate().rev() {
            let elapsed = if a.status == "Scanning" {
                a.start.elapsed()
            } else {
                a.elapsed
            };
            let mut scan_panel = t.panel().id(("scan", i)).p_4().gap_3();
            let (status, color) = match a.status.as_str() {
                "Scanning" if self.cancel.load(Ordering::Relaxed) => ("Stopping…", t.muted),
                "Scanning" if self.pause_started.is_some() => ("Paused", t.warning),
                "Scanning" => ("Scanning", t.accent),
                "Completed" if !a.findings.is_empty() => ("Detections", t.danger),
                "Completed" if a.warning_count > 0 => ("Completed with warnings", t.warning),
                "Completed" => ("Completed", t.success),
                "Canceled" => ("Canceled", t.muted),
                other => (other, t.warning),
            };
            let mut header = row()
                .flex_wrap()
                .child(icon("Scan", 20., color))
                .child(heading(17.).child(a.title.clone()))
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
                    "{} of {} · {}%",
                    a.processed,
                    files(total),
                    (fraction * 100.) as usize
                )
            } else {
                format!("{} processed", files(a.processed))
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
            if !a.location.is_empty() && a.location != "Finding scan targets…" {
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
            if f.hash.is_none() {
                list = list.child(
                    t.detail()
                        .text_color(t.warning)
                        .child("Rescan this file before quarantining it."),
                );
            }
            for (action, label) in [
                ("Quarantine", "Quarantine"),
                ("Ignore", "Ignore once"),
                ("Exclude", "Exclude from future scans"),
            ] {
                if action == "Quarantine" && f.hash.is_none() {
                    continue;
                }
                controls = controls.child(
                    t.button(
                        label,
                        cx.listener(move |s, _, _, cx| {
                            let f = &s.attempts[i].findings[j];
                            let result = match action {
                                "Quarantine" => {
                                    s.quarantine_finding(i, j, cx);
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
                                    s.center
                                        .resolve(i, j, if action == "Exclude" { 4 } else { 3 });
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
