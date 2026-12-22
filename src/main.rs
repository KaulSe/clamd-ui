use clamd_core::{Attempt, Finding};
use clamd_integration::{scan, settings, vault};
use gpui::{prelude::*, *};
use scan::Event;
use settings::Settings;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use vault::Vault;
actions!(desktop, [FocusNext, FocusPrevious]);
mod ui;
use ui::*;
struct Desktop {
    settings: Settings,
    page: &'static str,
    attempts: Vec<Attempt>,
    active: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    tx: mpsc::SyncSender<Event>,
    rx: mpsc::Receiver<Event>,
    notice: String,
    version: String,
    updating: bool,
    quitting: bool,
}
impl Desktop {
    fn start(&mut self, title: &str, roots: Vec<PathBuf>, force: bool) {
        if roots.is_empty() || self.active.swap(true, Ordering::SeqCst) {
            return;
        }
        self.cancel = Arc::new(AtomicBool::new(false));
        self.attempts.push(Attempt {
            title: title.into(),
            roots: roots.clone(),
            backend: "Connecting".into(),
            status: "Scanning".into(),
            processed: 0,
            total: None,
            findings: vec![],
            errors: vec![],
            warning_count: 0,
            show_warnings: false,
            finding_page: 0,
            location: String::new(),
            start: Instant::now(),
            elapsed: Duration::ZERO,
        });
        self.page = "Session";
        scan::run_desktop(
            self.settings.clone(),
            roots,
            force,
            self.cancel.clone(),
            self.tx.clone(),
        );
    }
    fn poll(&mut self) {
        for _ in 0..2048 {
            let Ok(e) = self.rx.try_recv() else { break };
            if let Event::Notice(n) = e {
                self.updating = false;
                self.version = scan::signature_status(&self.settings);
                self.notice = n;
                continue;
            }
            let Some(a) = self.attempts.last_mut() else {
                continue;
            };
            match e {
                Event::Count(n) => a.total = Some(n),
                Event::Backend(b) => a.backend = b,
                Event::Progress(n, path) => {
                    a.processed += n;
                    a.location = path.display().to_string();
                }
                Event::Finding(path, sig, hash) => a.findings.push(Finding {
                    path,
                    sig,
                    hash,
                    action: None,
                }),
                Event::Warnings(n, samples) => {
                    a.warning_count += n;
                    a.errors.extend(
                        samples
                            .into_iter()
                            .take(8usize.saturating_sub(a.errors.len())),
                    );
                }
                Event::File(..) | Event::Error(_) => {
                    unreachable!("desktop events are aggregated by the worker")
                }
                Event::End(s) => {
                    if self.notice == "Canceling scan…" {
                        self.notice.clear()
                    }
                    a.status = s;
                    a.elapsed = a.start.elapsed();
                    self.active.store(false, Ordering::SeqCst)
                }
                Event::Notice(_) => {}
            }
        }
    }
    fn save(&mut self) {
        self.notice = self
            .settings
            .save()
            .map(|_| "Settings saved".into())
            .unwrap_or_else(|e| e.to_string())
    }
    fn render_panel(&self, t: Theme, busy: bool, cx: &mut Context<Self>) -> Div {
        let mut body = column().gap_3();
        match self.page {
            "Scan" => {
                if busy {
                    let a = self.attempts.last().unwrap();
                    body = body.child(
                        t.empty(
                            "Scan",
                            "Scan in progress",
                            "Finish or cancel the current scan before starting another.",
                        )
                        .child(
                            t.button(
                                "View session",
                                cx.listener(|s, _, _, cx| {
                                    s.page = "Session";
                                    cx.notify()
                                }),
                            )
                            .mt_3(),
                        ),
                    );
                    body = body.child(
                        t.detail()
                            .child(format!("{} · {} files processed", a.title, a.processed)),
                    );
                } else {
                    let files = t
                        .control(
                            "files",
                            cx.listener(|s, _, _, cx| {
                                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                    s.start("Custom scan", paths, false);
                                    cx.notify()
                                }
                            }),
                        )
                        .bg(rgb(0x295bdc))
                        .text_color(white())
                        .hover(|d| d.bg(rgb(0x1944be)))
                        .gap_2()
                        .h(px(38.))
                        .child(icon("file", 16., rgb(0xffffff)))
                        .child("Choose files…");
                    let folders = t
                        .control(
                            "folders",
                            cx.listener(|s, _, _, cx| {
                                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                                    s.start("Custom scan", paths, false);
                                    cx.notify()
                                }
                            }),
                        )
                        .bg(t.paper)
                        .border_color(t.line)
                        .hover(move |d| d.bg(t.selection))
                        .gap_2()
                        .h(px(38.))
                        .child(icon("folder", 17., t.ink))
                        .child("Choose folder…");
                    body = body
                        .child(
                            column()
                                .id("drop")
                                .bg(t.tint)
                                .rounded_xl()
                                .border_1()
                                .border_color(t.selection)
                                .drag_over::<ExternalPaths>(move |d, _, _, _| {
                                    d.bg(t.selection).border_color(t.accent)
                                })
                                .items_center()
                                .py(px(22.))
                                .gap_2()
                                .child(icon("drop", 80., t.accent).h(px(61.)))
                                .child(heading(19.).mt_2().child("Drop files or folders here"))
                                .child(t.detail().child(
                                    "Scanning starts as soon as you drop or select an item.",
                                ))
                                .child(row().mt_3().child(files).child(folders)),
                        )
                        .child(heading(17.).mt_2().child("Preset scans"));
                    let count = self.settings.quick.len();
                    let drives = self.settings.drives.len();
                    for (title, detail, action, configured) in [
                        (
                            "Quick scan",
                            format!(
                                "Check {count} configured {}",
                                if count == 1 { "folder" } else { "folders" }
                            ),
                            "Quick scan",
                            count > 0,
                        ),
                        (
                            "Home scan",
                            "Check your entire home folder".into(),
                            "Scan home",
                            true,
                        ),
                        (
                            "Full system scan",
                            format!(
                                "Check {} selected in Settings",
                                if drives == 1 {
                                    "the drive"
                                } else {
                                    "all drives"
                                }
                            ),
                            "Scan drives",
                            drives > 0,
                        ),
                    ] {
                        body = body.child(t.rule()).child(
                            row()
                                .py_1()
                                .gap_4()
                                .child(icon(title, 23., t.accent))
                                .child(
                                    column()
                                        .flex_1()
                                        .gap_1()
                                        .child(heading(15.).child(title))
                                        .child(t.detail().child(if configured {
                                            detail
                                        } else {
                                            "No locations selected".into()
                                        })),
                                )
                                .child(
                                    div().id(title).child(
                                        t.button(
                                            if configured { action } else { "Configure" },
                                            cx.listener(move |s, _, _, cx| {
                                                if configured {
                                                    let roots = match title {
                                                        "Quick scan" => s.settings.quick.clone(),
                                                        "Home scan" => vec![settings::home()],
                                                        _ => s.settings.drives.clone(),
                                                    };
                                                    s.start(title, roots, false)
                                                } else {
                                                    s.page = "Settings"
                                                }
                                                cx.notify()
                                            }),
                                        )
                                        .min_w(px(112.))
                                        .text_color(t.accent),
                                    ),
                                ),
                        );
                    }
                }
            }
            "Session" => {
                if self.attempts.is_empty() {
                    body = body.child(
                        t.empty(
                            "Session",
                            "No scans this session",
                            "Scan results stay here until you quit ClamAV.",
                        )
                        .child(
                            t.button(
                                "Go to Scan",
                                cx.listener(|s, _, _, cx| {
                                    s.page = "Scan";
                                    cx.notify()
                                }),
                            )
                            .mt_3(),
                        ),
                    )
                }
                for (i, a) in self.attempts.iter().enumerate().rev() {
                    let elapsed = if a.status == "Scanning" {
                        a.start.elapsed()
                    } else {
                        a.elapsed
                    };
                    if i + 1 < self.attempts.len() {
                        body = body.child(t.rule().my_3())
                    }
                    let color = match a.status.as_str() {
                        "Scanning" => t.accent,
                        "Incomplete" => t.warning,
                        "Completed" if a.warning_count == 0 && a.findings.is_empty() => t.success,
                        _ => t.muted,
                    };
                    let mut header = row()
                        .child(heading(18.).child(a.title.clone()))
                        .child(heading(14.).text_color(color).child(a.status.clone()))
                        .child(div().flex_1());
                    if a.status == "Scanning" {
                        header = header.child(
                            t.button(
                                "Cancel scan",
                                cx.listener(|s, _, _, cx| {
                                    s.cancel.store(true, Ordering::SeqCst);
                                    s.notice = "Canceling scan…".into();
                                    cx.notify()
                                }),
                            )
                            .text_color(t.danger),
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
                    body = body.child(header);
                    let progress = if let Some(total) = a.total.filter(|n| *n > 0) {
                        let fraction = (a.processed as f32 / total as f32).min(1.);
                        body = body.child(
                            div().h(px(6.)).bg(t.selection).rounded_full().child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(relative(fraction))
                                    .bg(t.accent),
                            ),
                        );
                        format!(
                            "{} of {total} files · {}%",
                            a.processed,
                            (fraction * 100.) as usize
                        )
                    } else {
                        format!("{} files processed", a.processed)
                    };
                    let n = a.findings.len();
                    body = body.child(
                        row()
                            .flex_wrap()
                            .child(heading(14.).child(progress))
                            .child(t.detail().child(format!(
                                "{}s · {}",
                                elapsed.as_secs(),
                                a.backend
                            )))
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
                        body = body.child(t.detail().child(format!(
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
                        body = body.child(div().text_color(t.warning).id(("warnings", i)).child(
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
                                body = body.child(format!(
                                    "Showing {} of {} coverage warnings",
                                    a.errors.len(),
                                    a.warning_count
                                ));
                            }
                            for warning in &a.errors {
                                body = body.child(div().text_sm().child(warning.clone()));
                            }
                        }
                    }
                    if a.findings.len() > 12 {
                        let pages = a.findings.len().div_ceil(12);
                        body = body
                            .child(format!("Findings · page {} of {pages}", a.finding_page + 1));
                        for (name, next) in [
                            ("Previous", a.finding_page.saturating_sub(1)),
                            ("Next", (a.finding_page + 1).min(pages - 1)),
                        ] {
                            body = body.child(t.button(
                                format!("{name} findings · scan {}", i + 1),
                                cx.listener(move |s, _, _, cx| {
                                    s.attempts[i].finding_page = next;
                                    cx.notify()
                                }),
                            ));
                        }
                    }
                    for (j, f) in a
                        .findings
                        .iter()
                        .enumerate()
                        .skip(a.finding_page * 12)
                        .take(12)
                    {
                        body = body
                            .child(t.rule())
                            .child(heading(15.).text_color(t.danger).child(f.sig.clone()))
                            .child(f.path.display().to_string());
                        if let Some(action) = &f.action {
                            body = body.child(action.clone());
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
                                                                anyhow::anyhow!(
                                                                    "Rescan before quarantine"
                                                                )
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
                                                    let _ =
                                                        view.update(cx, |s: &mut Desktop, cx| {
                                                            match result {
                                                                Ok(()) => {
                                                                    s.attempts[i].findings[j]
                                                                        .action =
                                                                        Some("Quarantined".into())
                                                                }
                                                                Err(e) => {
                                                                    s.attempts[i].findings[j]
                                                                        .action = None;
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
                                                s.attempts[i].findings[j].action =
                                                    Some(message.into());
                                                s.notice = message.into()
                                            }
                                            Err(e) => s.notice = e.to_string(),
                                        }
                                        cx.notify()
                                    }),
                                )
                                .when(action == "Quarantine", |d| {
                                    d.text_color(t.accent).bg(t.tint)
                                }),
                            );
                        }
                        body = body.child(controls);
                    }
                }
            }
            "Quarantine" => match Vault::open().and_then(|v| v.list()) {
                Err(e) => body = body.child(e.to_string()),
                Ok(items) => {
                    if items.is_empty() {
                        body = body.child(t.empty(
                            "Quarantine",
                            "No quarantined files",
                            "Files you isolate from scan results will appear here.",
                        ))
                    }
                    for item in items {
                        let id = item.id;
                        body = body
                            .child(t.rule())
                            .child(heading(16.).child(item.signature))
                            .child(item.path.display().to_string())
                            .child(t.detail().child(item.state));
                        if let Some(stage) = item.stage.filter(|p| p.exists()) {
                            body = body.child(format!("Original retained at {}", stage.display()));
                        }
                        let mut controls = row().id(SharedString::from(format!("item-{id}")));
                        for action in ["Restore", "Delete"] {
                            let path = item.path.clone();
                            controls = controls.child(
                                t.button(
                                    action,
                                    cx.listener(move |s, _, _, cx| {
                                        let result = if action == "Delete" {
                                            if !confirm("Permanently delete this quarantined file?")
                                            {
                                                return;
                                            }
                                            Vault::open().and_then(|v| v.delete(id))
                                        } else {
                                            let target = if path.exists() {
                                                let name = format!(
                                                    "{}-restored{}",
                                                    path.file_stem()
                                                        .unwrap_or_default()
                                                        .to_string_lossy(),
                                                    path.extension()
                                                        .map(|e| format!(
                                                            ".{}",
                                                            e.to_string_lossy()
                                                        ))
                                                        .unwrap_or_default()
                                                );
                                                let Some(p) = rfd::FileDialog::new()
                                                    .set_directory(path.parent().unwrap())
                                                    .set_file_name(name)
                                                    .save_file()
                                                else {
                                                    return;
                                                };
                                                p
                                            } else {
                                                path.clone()
                                            };
                                            Vault::open().and_then(|v| v.restore(id, &target))
                                        };
                                        s.notice = result
                                            .map(|_| format!("{action} completed"))
                                            .unwrap_or_else(|e| e.to_string());
                                        cx.notify()
                                    }),
                                )
                                .when(action == "Delete", |d| d.text_color(t.danger)),
                            );
                        }
                        body = body.child(controls);
                    }
                }
            },
            _ => {
                for group in ["Quick Scan folders", "Full System drives", "Exclusions"] {
                    let paths = match group {
                        "Exclusions" => &self.settings.excluded,
                        "Full System drives" => &self.settings.drives,
                        _ => &self.settings.quick,
                    };
                    let mut section = column().id(group).gap_2().child(
                        row()
                            .justify_between()
                            .child(heading(17.).child(group))
                            .child(t.button(
                                "Add folder…",
                                cx.listener(move |s, _, _, cx| {
                                    if let Some(p) = rfd::FileDialog::new().pick_folder()
                                        && !s.group(group).contains(&p)
                                    {
                                        s.group(group).push(p);
                                        s.save();
                                        cx.notify()
                                    }
                                }),
                            )),
                    );
                    if paths.is_empty() {
                        section = section.child(t.detail().child(if group == "Exclusions" {
                            "No exclusions"
                        } else {
                            "No locations selected"
                        }))
                    }
                    for (i, p) in paths.iter().cloned().enumerate() {
                        section = section.child(
                            row()
                                .id(("path", i))
                                .child(icon("folder", 17., t.muted))
                                .child(div().flex_1().min_w_0().child(p.display().to_string()))
                                .child(
                                    t.button(
                                        "Remove",
                                        cx.listener(move |s, _, _, cx| {
                                            s.group(group).retain(|v| v != &p);
                                            s.save();
                                            cx.notify()
                                        }),
                                    )
                                    .text_color(t.danger),
                                ),
                        );
                    }
                    body = body.child(section).child(t.rule().my_2());
                }
                body = body.child(heading(17.).child("Engine and signatures"));
                for label in ["Scanner", "Daemon socket", "FreshClam"] {
                    let p = match label {
                        "Scanner" => &self.settings.scanner,
                        "Daemon socket" => &self.settings.socket,
                        _ => &self.settings.updater,
                    };
                    body = body.child(
                        row()
                            .id(label)
                            .child(
                                column()
                                    .flex_1()
                                    .child(heading(14.).child(label))
                                    .child(t.detail().child(p.display().to_string())),
                            )
                            .child(t.button(
                                "Choose…",
                                cx.listener(move |s, _, _, cx| {
                                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                                        match label {
                                            "Scanner" => s.settings.scanner = p,
                                            "Daemon socket" => s.settings.socket = p,
                                            _ => s.settings.updater = p,
                                        };
                                        s.save();
                                        cx.notify()
                                    }
                                }),
                            )),
                    )
                }
                body = body.child(
                    row()
                        .child(t.detail().flex_1().child(self.version.clone()))
                        .child(t.button(
                            if self.updating {
                                "Updating…"
                            } else {
                                "Update now"
                            },
                            cx.listener(|s, _, _, cx| {
                                if s.updating {
                                    return;
                                }
                                s.updating = true;
                                s.notice = "Checking signatures…".into();
                                let settings = s.settings.clone();
                                let tx = s.tx.clone();
                                std::thread::spawn(move || {
                                    let message = scan::update(&settings);
                                    let _ = tx.send(Event::Notice(message));
                                });
                                cx.notify()
                            }),
                        )),
                );
            }
        }
        body
    }
    fn group(&mut self, name: &str) -> &mut Vec<PathBuf> {
        match name {
            "Exclusions" => &mut self.settings.excluded,
            "Full System drives" => &mut self.settings.drives,
            _ => &mut self.settings.quick,
        }
    }
}
fn confirm(message: &str) -> bool {
    rfd::MessageDialog::new()
        .set_title("ClamAV")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::OkCancel)
        .show()
        == rfd::MessageDialogResult::Ok
}
impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::new(window);
        let compact = window.viewport_size().width < px(830.);
        let busy = self.active.load(Ordering::Relaxed);
        let mut nav = column()
            .w(px(if compact { 166. } else { 210. }))
            .h_full()
            .bg(t.rail)
            .border_r_1()
            .border_color(t.line)
            .px_3()
            .py_6()
            .gap_1()
            .child(
                row()
                    .px_2()
                    .mb_6()
                    .gap_2()
                    .child(icon("brand", 31., t.accent))
                    .child(heading(21.).child("ClamAV")),
            );
        for p in ["Scan", "Session", "Quarantine", "Settings"] {
            let selected = self.page == p;
            let color = if selected { t.accent } else { t.ink };
            nav = nav.child(
                t.control(
                    p,
                    cx.listener(move |s, _, _, cx| {
                        s.page = p;
                        cx.notify()
                    }),
                )
                .h(px(40.))
                .text_color(color)
                .when(selected, |d| {
                    d.bg(t.selection).font_weight(FontWeight::SEMIBOLD)
                })
                .hover(move |d| d.bg(t.selection))
                .child(icon(p, 19., color))
                .child(p)
                .when(busy && p == "Session", |d| {
                    d.child(div().size(px(7.)).rounded_full().bg(t.accent))
                }),
            );
        }
        let (version, status) = self
            .version
            .split_once(" · ")
            .unwrap_or((&self.version, "Signature age unknown"));
        let (state, age) = status.split_once(" (").unwrap_or((status, ""));
        let health = if state == "Signatures current" {
            t.success
        } else {
            t.warning
        };
        nav = nav.child(div().flex_1()).child(
            column()
                .px_2()
                .gap_1()
                .child(t.rule().mb_3())
                .child(
                    row()
                        .gap_2()
                        .child(icon("database", 16., t.muted))
                        .child(heading(13.).child("Local engine")),
                )
                .child(
                    t.detail()
                        .mt_1()
                        .child(version.split('/').next().unwrap_or_default().to_owned()),
                )
                .child(t.detail().text_color(health).child(state.to_owned()))
                .when(!age.is_empty(), |d| {
                    d.child(t.detail().child(age.trim_end_matches(')').to_owned()))
                }),
        );

        div()
            .size_full()
            .flex()
            .bg(t.paper)
            .text_color(t.ink)
            .text_size(px(14.))
            .child(nav)
            .child(
                div()
                    .id(self.page)
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        column()
                            .mx_auto()
                            .max_w(px(880.))
                            .px(px(if compact { 20. } else { 36. }))
                            .py_6()
                            .gap_4()
                            .child(heading(27.).child(if self.page == "Scan" {
                                "Scan files"
                            } else {
                                self.page
                            }))
                            .when(!self.notice.is_empty(), |d| {
                                d.child(
                                    row()
                                        .p_2()
                                        .rounded_md()
                                        .bg(t.tint)
                                        .child(div().flex_1().child(self.notice.clone()))
                                        .child(t.button(
                                            "Dismiss",
                                            cx.listener(|s, _, _, cx| {
                                                s.notice.clear();
                                                cx.notify()
                                            }),
                                        )),
                                )
                            })
                            .child(self.render_panel(t, busy, cx)),
                    ),
            )
            .on_drop(cx.listener(|s, p: &ExternalPaths, _, cx| {
                s.start("Custom scan", p.paths().into(), false);
                cx.notify()
            }))
    }
}
fn main() {
    Application::new().with_assets(Icons).run(|cx| {
        cx.on_action(|_: &FocusNext, wcx| {
            if let Some(window) = wcx.active_window() {
                let _ = window.update(wcx, |_, w, _| w.focus_next());
            }
        });
        cx.on_action(|_: &FocusPrevious, wcx| {
            if let Some(window) = wcx.active_window() {
                let _ = window.update(wcx, |_, w, _| w.focus_prev());
            }
        });
        cx.bind_keys([
            KeyBinding::new("tab", FocusNext, None),
            KeyBinding::new("shift-tab", FocusPrevious, None),
        ]);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.open_window(
            WindowOptions {
                window_min_size: Some(size(px(680.), px(480.))),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(940.), px(670.)),
                    cx,
                ))),
                ..Default::default()
            },
            |win, cx| {
                cx.new(|cx| {
                    cx.observe_window_appearance(win, |_, _, cx| cx.notify())
                        .detach();
                    let (tx, rx) = mpsc::sync_channel(128);
                    let (settings, notice) = match Settings::load() {
                        Ok(s) => (s, String::new()),
                        Err(e) => (Settings::default(), e.to_string()),
                    };
                    let version = scan::signature_status(&settings);
                    let active = Arc::new(AtomicBool::new(false));
                    let running = active.clone();
                    let cancel = Arc::new(AtomicBool::new(false));
                    let entity = cx.weak_entity();
                    win.on_window_should_close(cx, move |_, cx| {
                        if !running.load(Ordering::SeqCst) {
                            return true;
                        }
                        if !confirm(
                            "Cancel the active scan and quit? Session results will be cleared.",
                        ) {
                            return false;
                        }
                        let _ = entity.update(cx, |s: &mut Desktop, _| {
                            s.quitting = true;
                            s.cancel.store(true, Ordering::SeqCst)
                        });
                        false
                    });
                    cx.spawn(async move |view, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(150))
                                .await;
                            if view
                                .update(cx, |s: &mut Desktop, cx| {
                                    let refresh = s.active.load(Ordering::Relaxed) || s.updating;
                                    s.poll();
                                    if s.quitting && !s.active.load(Ordering::SeqCst) {
                                        cx.quit();
                                        return;
                                    }
                                    if refresh {
                                        cx.notify()
                                    }
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    Desktop {
                        settings,
                        page: "Scan",
                        attempts: vec![],
                        active,
                        cancel,
                        tx,
                        rx,
                        notice,
                        version,
                        updating: false,
                        quitting: false,
                    }
                })
            },
        )
        .unwrap();
        cx.activate(true)
    })
}
