use clamd_core::{Attempt, Finding};
use clamd_integration::{scan, settings, vault};
use gpui_kit::{
    component::{
        Sizable,
        badge::Badge,
        button::{Button, ButtonVariants},
        label::Label,
        progress::Progress,
    },
    prelude::*,
    *,
};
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
mod controls;
#[cfg(target_os = "macos")]
mod glass;
use controls::Kind;
mod login;
mod tray;
mod ui;
use ui::*;
fn sidebar_width(compact: bool) -> f32 {
    if compact { 166. } else { 210. }
}

fn compact_layout(window: &Window) -> bool {
    window.viewport_size().width < px(830.)
}

struct Desktop {
    glass_sidebar: bool,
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
        if self.quitting || roots.is_empty() || self.active.swap(true, Ordering::SeqCst) {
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
    fn render_panel(&self, t: Palette, busy: bool, compact: bool, cx: &mut Context<Self>) -> Div {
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
                            .with_top_margin(),
                        ),
                    );
                    body = body.child(
                        t.detail()
                            .child(format!("{} · {} files processed", a.title, a.processed)),
                    );
                } else {
                    let files = t
                        .button(
                            "Choose files…",
                            cx.listener(|s, _, _, cx| {
                                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                                    s.start("Custom scan", paths, false);
                                    cx.notify()
                                }
                            }),
                        )
                        .kind(Kind::Files);
                    let folders = t
                        .button(
                            "Choose folder…",
                            cx.listener(|s, _, _, cx| {
                                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                                    s.start("Custom scan", paths, false);
                                    cx.notify()
                                }
                            }),
                        )
                        .kind(Kind::Folder);
                    body = body
                        .child(
                            row()
                                .id("drop")
                                .justify_between()
                                .gap_1()
                                .bg(linear_gradient(
                                    110.,
                                    linear_color_stop(t.tint, 0.60),
                                    linear_color_stop(t.sky, 1.),
                                ))
                                .rounded(px(16.))
                                .border_1()
                                .border_color(t.accent.opacity(0.16))
                                .drag_over::<ExternalPaths>(move |d, _, _, _| {
                                    d.bg(t.selection).border_color(t.accent)
                                })
                                .pl(px(if compact { 18. } else { 28. }))
                                .pr_2()
                                .py_3()
                                .min_h(px(if compact { 170. } else { 204. }))
                                .child(
                                    column()
                                        .flex_1()
                                        .min_w(px(306.))
                                        .gap_1()
                                        .child(
                                            heading(if compact { 20. } else { 22. })
                                                .child("Drop files or folders here"),
                                        )
                                        .child(
                                            t.detail()
                                                .child("Selected items are scanned immediately."),
                                        )
                                        .child(
                                            row()
                                                .flex_wrap()
                                                .gap_2()
                                                .mt_3()
                                                .child(files)
                                                .child(folders),
                                        ),
                                )
                                .child(
                                    img("scan-folder.svg")
                                        .w(px(if compact { 136. } else { 236. }))
                                        .h(px(if compact { 100. } else { 172. }))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                        .child(heading(18.).mt_4().child("Preset scans"));
                    let mut presets = t.panel();
                    let count = self.settings.quick.len();
                    let drives = self.settings.drives.len();
                    for (index, (title, detail, color, configured)) in [
                        (
                            "Quick scan",
                            format!(
                                "{count} configured {}",
                                if count == 1 { "folder" } else { "folders" }
                            ),
                            t.accent,
                            count > 0,
                        ),
                        ("Home scan", "Your entire home folder".into(), t.blue, true),
                        (
                            "Full system scan",
                            format!(
                                "{drives} {} selected in Settings",
                                if drives == 1 { "drive" } else { "drives" }
                            ),
                            t.violet,
                            drives > 0,
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if index > 0 {
                            presets = presets.child(t.rule().mx_5());
                        }
                        presets = presets.child(
                            row()
                                .px_5()
                                .py_4()
                                .gap_4()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(40.))
                                        .flex_shrink_0()
                                        .rounded(px(11.))
                                        .bg(color.opacity(0.10))
                                        .child(icon(title, 21., color)),
                                )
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
                                            if configured {
                                                "Start scan"
                                            } else {
                                                "Configure"
                                            },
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
                                        .kind(Kind::Preset)
                                        .accessibility_label(if configured {
                                            title.to_owned()
                                        } else {
                                            format!("Configure {title}")
                                        }),
                                    ),
                                ),
                        );
                    }
                    body = body.child(presets);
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
                            .with_top_margin(),
                        ),
                    )
                }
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
                    let mut header = row()
                        .flex_wrap()
                        .child(heading(18.).child(a.title.clone()))
                        .child(t.status(a.status.clone(), color))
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
                    scan_panel = scan_panel.child(header);
                    let progress = if let Some(total) = a.total.filter(|n| *n > 0) {
                        let fraction = (a.processed as f32 / total as f32).min(1.);
                        scan_panel = scan_panel.child(
                            Progress::new("scan-progress")
                                .small()
                                .color(color)
                                .value(fraction * 100.)
                                .accessibility_label("Files processed"),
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
                    scan_panel = scan_panel.child(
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
                        scan_panel = scan_panel.child(
                            div()
                                .text_color(t.warning)
                                .id(("warnings", i))
                                .child(t.button(
                                    label,
                                    cx.listener(move |s, _, _, cx| {
                                        s.attempts[i].show_warnings = !s.attempts[i].show_warnings;
                                        cx.notify()
                                    }),
                                )),
                        );
                        if a.show_warnings {
                            if a.errors.len() < a.warning_count {
                                scan_panel = scan_panel.child(format!(
                                    "Showing {} of {} coverage warnings",
                                    a.errors.len(),
                                    a.warning_count
                                ));
                            }
                            for warning in &a.errors {
                                scan_panel =
                                    scan_panel.child(div().text_sm().child(warning.clone()));
                            }
                        }
                    }
                    if a.findings.len() > 12 {
                        let pages = a.findings.len().div_ceil(12);
                        scan_panel = scan_panel
                            .child(format!("Findings · page {} of {pages}", a.finding_page + 1));
                        for (name, next) in [
                            ("Previous", a.finding_page.saturating_sub(1)),
                            ("Next", (a.finding_page + 1).min(pages - 1)),
                        ] {
                            scan_panel = scan_panel.child(t.button(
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
                        scan_panel = scan_panel
                            .child(t.rule())
                            .child(heading(15.).text_color(t.danger).child(f.sig.clone()))
                            .child(f.path.display().to_string());
                        if let Some(action) = &f.action {
                            scan_panel = scan_panel.child(action.clone());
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
                                .when(action == "Quarantine", |d| d.kind(Kind::Primary)),
                            );
                        }
                        scan_panel = scan_panel.child(controls);
                    }
                    body = body.child(scan_panel);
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
                        let mut item_panel = t
                            .panel()
                            .p_4()
                            .gap_2()
                            .child(heading(16.).child(item.signature))
                            .child(item.path.display().to_string())
                            .child(t.detail().child(item.state));
                        if let Some(stage) = item.stage.filter(|p| p.exists()) {
                            item_panel = item_panel
                                .child(format!("Original retained at {}", stage.display()));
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
                                .when(action == "Delete", |d| d.kind(Kind::Danger)),
                            );
                        }
                        body = body.child(item_panel.child(controls));
                    }
                }
            },
            _ => {
                let login_enabled = login::enabled();
                let registered = login_enabled.as_ref().is_ok_and(|enabled| *enabled);
                let mut startup = row().justify_between().child(
                    column()
                        .flex_1()
                        .gap_1()
                        .child(heading(17.).child("Launch at login"))
                        .child(t.detail().child(match &login_enabled {
                            Ok(true) => "On · Show the ClamAV icon when you sign in".into(),
                            Ok(false) => "Off · Start ClamAV when you sign in".into(),
                            Err(error) => error.to_string(),
                        })),
                );
                if login_enabled.is_ok() {
                    startup = startup.child(
                        t.button(
                            "Launch at login",
                            cx.listener(move |s, _, _, cx| {
                                let enabled = !registered;
                                s.notice = match login::set_enabled(enabled) {
                                    Ok(()) if !enabled => "Launch at login turned off".into(),
                                    Ok(()) => "Launch at login turned on".into(),
                                    Err(error) => format!("{error:#}"),
                                };
                                cx.notify();
                            }),
                        )
                        .kind(Kind::Switch(registered)),
                    );
                }
                body = body.child(t.panel().p_4().child(startup));
                for group in ["Quick Scan folders", "Full System drives", "Exclusions"] {
                    let paths = match group {
                        "Exclusions" => &self.settings.excluded,
                        "Full System drives" => &self.settings.drives,
                        _ => &self.settings.quick,
                    };
                    let mut section = t.panel().p_4().id(group).gap_2().child(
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
                                    .kind(Kind::Danger),
                                ),
                        );
                    }
                    body = body.child(section);
                }
                let mut engine = t
                    .panel()
                    .p_4()
                    .gap_3()
                    .child(heading(17.).child("Engine and signatures"));
                for label in ["Scanner", "Daemon socket", "FreshClam"] {
                    let p = match label {
                        "Scanner" => &self.settings.scanner,
                        "Daemon socket" => &self.settings.socket,
                        _ => &self.settings.updater,
                    };
                    engine = engine.child(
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
                engine = engine.child(
                    row()
                        .child(t.detail().flex_1().child(self.version.clone()))
                        .child(
                            t.button(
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
                            )
                            .when(self.updating, |button| button.kind(Kind::Loading)),
                        ),
                );
                body = body.child(engine);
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
        let t = Palette::new(window);
        let compact = compact_layout(window);
        let busy = self.active.load(Ordering::Relaxed);
        let mut nav = column()
            .w(px(sidebar_width(compact)))
            .h_full()
            .when(self.glass_sidebar, |rail| {
                rail.px(px(if compact { 16. } else { 20. }))
                    .pt(px(54.))
                    .pb(px(32.))
            })
            .when(!self.glass_sidebar, |rail| {
                rail.bg(t.rail.opacity(0.80))
                    .border_r_1()
                    .border_color(t.ink.opacity(0.10))
                    .px_3()
                    .py_6()
            })
            .gap_1()
            .child(
                row()
                    .px_2()
                    .mb_6()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(36.))
                            .rounded(px(11.))
                            .bg(rgb(0x007b6e))
                            .child(icon("brand", 25., rgb(0xffffff))),
                    )
                    .child(heading(20.).child("ClamAV")),
            );
        for p in ["Scan", "Session", "Quarantine", "Settings"] {
            let selected = self.page == p;
            let color = if selected { t.accent } else { t.ink };
            nav = nav.child(
                Button::new(p)
                    .ghost()
                    .rounded(px(14.))
                    .aria_selected(selected)
                    .accessibility_label(if busy && p == "Session" {
                        "Session, scanning"
                    } else {
                        p
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.page = p;
                        cx.notify()
                    }))
                    .h(px(40.))
                    .w_full()
                    .text_color(color)
                    .when(selected, |d| {
                        d.bg(t.selection.opacity(0.85))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(
                        row()
                            .w_full()
                            .gap_3()
                            .child(
                                Badge::new()
                                    .when(busy && p == "Session", |badge| {
                                        badge.dot().color(t.accent)
                                    })
                                    .child(icon(p, 18., color)),
                            )
                            .child(p),
                    ),
            );
        }
        let (version, status) = self
            .version
            .split_once(" · ")
            .unwrap_or((&self.version, "Signature age unknown"));
        let (state, age) = status.split_once(" (").unwrap_or((status, ""));
        let (symbol, health, summary) = match state {
            "Signatures current" => ("verified", t.success, "Current"),
            "Signatures outdated" => ("warning", t.warning, "Outdated"),
            _ => ("warning", t.warning, "Age unknown"),
        };
        let engine = version.split('/').next().unwrap_or_default();
        let entry = |symbol, color, title: &'static str, detail: Div| {
            row()
                .items_start()
                .gap_2()
                .child(div().mt(px(1.)).child(icon(symbol, 16., color)))
                .child(
                    column()
                        .flex_1()
                        .gap(px(2.))
                        .child(heading(13.).child(title))
                        .child(detail.text_size(px(12.))),
                )
        };
        nav = nav.child(div().flex_1()).child(
            column()
                .rounded(px(16.))
                .bg(t.surface.opacity(0.72))
                .border_1()
                .border_color(t.ink.opacity(0.08))
                .px(px(if compact { 9. } else { 14. }))
                .py_3()
                .gap_2()
                .child(entry(
                    "database",
                    t.accent,
                    "Local engine",
                    t.detail().child(engine.to_owned()),
                ))
                .child(div().h(px(1.)).bg(t.ink.opacity(0.09)))
                .child(entry(
                    symbol,
                    health,
                    "Signatures",
                    t.detail().child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x_1()
                            .child(
                                div()
                                    .text_color(health)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(summary),
                            )
                            .when(!age.is_empty(), |d| {
                                d.child(format!("· {}", age.trim_end_matches(')')))
                            }),
                    ),
                )),
        );

        div()
            .size_full()
            .flex()
            .text_color(t.ink)
            .text_size(px(14.))
            .child(nav)
            .child(
                div()
                    .id(self.page)
                    .bg(t.paper)
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        column()
                            .mx_auto()
                            .max_w(px(880.))
                            .px(px(if compact { 20. } else { 36. }))
                            .py_8()
                            .gap_5()
                            .child(
                                column()
                                    .gap_1()
                                    .child(heading(30.).child(Label::new(if self.page == "Scan" {
                                        "Scan files"
                                    } else {
                                        self.page
                                    })))
                                    .child(t.detail().child(match self.page {
                                        "Scan" => "Check files on this device with ClamAV.",
                                        "Session" => "Follow scan progress and review findings.",
                                        "Quarantine" => {
                                            "Review isolated files, restore them, or delete them."
                                        }
                                        _ => {
                                            "Manage scan locations, startup, and the local engine."
                                        }
                                    })),
                            )
                            .when(!self.notice.is_empty(), |d| {
                                d.child(
                                    row()
                                        .p_2()
                                        .rounded_md()
                                        .bg(t.tint)
                                        .child(div().flex_1().child(self.notice.clone()))
                                        .child(
                                            t.button(
                                                "Dismiss",
                                                cx.listener(|s, _, _, cx| {
                                                    s.notice.clear();
                                                    cx.notify()
                                                }),
                                            )
                                            .kind(Kind::Dismiss),
                                        ),
                                )
                            })
                            .child(self.render_panel(t, busy, compact, cx)),
                    ),
            )
            .on_drop(cx.listener(|s, p: &ExternalPaths, _, cx| {
                s.start("Custom scan", p.paths().into(), false);
                cx.notify()
            }))
    }
}
struct DesktopSession {
    desktop: Entity<Desktop>,
    window: Option<AnyWindowHandle>,
    opening: bool,
    tray: Option<tray::Tray>,
}

impl Global for DesktopSession {}

impl DesktopSession {
    fn has_tray(&self) -> bool {
        self.tray.as_ref().is_some_and(tray::Tray::available)
    }
}

fn open_desktop(cx: &mut App, quit_on_error: bool) {
    if let Some(handle) = cx.global::<DesktopSession>().window
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        cx.activate(true);
        return;
    }

    let session = cx.global::<DesktopSession>();
    if session.opening {
        return;
    }
    let desktop = session.desktop.clone();
    cx.global_mut::<DesktopSession>().opening = true;
    #[cfg(target_os = "macos")]
    let unified = glass::supported();
    #[cfg(not(target_os = "macos"))]
    let unified = false;
    let window = gpui_kit::open_window(
        WindowOptions {
            window_background: WindowBackgroundAppearance::Blurred,
            titlebar: Some(TitlebarOptions {
                appears_transparent: unified,
                traffic_light_position: unified.then(|| point(px(26.), px(22.))),
                title: Some("ClamAV UI".into()),
            }),
            window_min_size: Some(size(px(680.), px(480.))),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(940.), px(670.)),
                cx,
            ))),
            ..Default::default()
        },
        cx,
        move |window, cx| {
            Palette::sync(window, cx);
            #[cfg(target_os = "macos")]
            desktop.update(cx, |desktop, cx| {
                desktop.glass_sidebar = glass::install(window, cx);
            });
            desktop.update(cx, |_, cx| {
                cx.observe_window_appearance(window, |_, window, cx| {
                    Palette::sync(window, cx);
                    cx.notify();
                })
                .detach();
            });
            window.on_window_should_close(cx, |_, cx| {
                if cx.global::<DesktopSession>().has_tray() {
                    return true;
                }
                if cx
                    .global::<DesktopSession>()
                    .desktop
                    .read(cx)
                    .active
                    .load(Ordering::SeqCst)
                {
                    request_quit(cx);
                    return false;
                }
                true
            });
            desktop
        },
    );
    cx.spawn(async move |cx| {
        let result = window.await;
        cx.update(|cx| {
            let session = cx.global_mut::<DesktopSession>();
            session.opening = false;
            match result {
                Ok((window, _)) => {
                    session.window = Some(window);
                    cx.activate(true);
                }
                Err(error) => {
                    eprintln!("Could not open ClamAV: {error:#}");
                    if quit_on_error {
                        cx.quit();
                    }
                }
            }
        });
    })
    .detach();
}

fn show_desktop(cx: &mut App) {
    open_desktop(cx, false);
}

fn request_quit(cx: &mut App) {
    let desktop = cx.global::<DesktopSession>().desktop.clone();
    if desktop.read(cx).quitting {
        return;
    }
    if !desktop.read(cx).active.load(Ordering::SeqCst) {
        cx.quit();
        return;
    }
    if confirm("Cancel the active scan and quit? Session results will be cleared.") {
        desktop.update(cx, |desktop, cx| {
            desktop.quitting = true;
            desktop.cancel.store(true, Ordering::SeqCst);
            desktop.notice = "Canceling scan…".into();
            cx.notify();
        });
    }
}

fn tick_desktop(cx: &mut App) {
    let desktop = cx.global::<DesktopSession>().desktop.clone();
    let ready_to_quit = desktop.update(cx, |desktop, cx| {
        let refresh = desktop.active.load(Ordering::Relaxed) || desktop.updating;
        desktop.poll();
        if refresh {
            cx.notify();
        }
        desktop.quitting && !desktop.active.load(Ordering::SeqCst)
    });
    if ready_to_quit {
        cx.quit();
        return;
    }

    let session = cx.global::<DesktopSession>();
    if session.tray.is_some() && !session.has_tray() {
        let was_hidden = session.window.is_none();
        cx.global_mut::<DesktopSession>().tray = None;
        if was_hidden {
            show_desktop(cx);
        }
        return;
    }
    let command = session.tray.as_ref().and_then(tray::Tray::next_command);
    match command {
        Some(tray::Command::Open) => show_desktop(cx),
        Some(tray::Command::QuickScan) => {
            desktop.update(cx, |desktop, cx| {
                if desktop.quitting {
                    return;
                }
                if desktop.active.load(Ordering::SeqCst) {
                    desktop.page = "Session";
                } else if desktop.settings.quick.is_empty() {
                    desktop.page = "Settings";
                    desktop.notice = "Add a Quick Scan folder before starting a scan.".into();
                } else {
                    desktop.start("Quick scan", desktop.settings.quick.clone(), false);
                }
                cx.notify();
            });
            show_desktop(cx);
        }
        Some(tray::Command::Quit) => {
            if desktop.read(cx).active.load(Ordering::SeqCst) {
                show_desktop(cx);
            }
            request_quit(cx);
        }
        None => {}
    }
}

fn main() {
    let background = std::env::args_os().skip(1).any(|arg| arg == "--background");
    let app = gpui_kit::application().with_assets(Icons);
    app.on_reopen(|cx| {
        if cx.has_global::<DesktopSession>() {
            show_desktop(cx);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        let desktop = cx.new(|_| {
            let (tx, rx) = mpsc::sync_channel(128);
            let (settings, notice) = match Settings::load() {
                Ok(settings) => (settings, String::new()),
                Err(error) => (Settings::default(), error.to_string()),
            };
            Desktop {
                glass_sidebar: false,
                version: scan::signature_status(&settings),
                settings,
                page: "Scan",
                attempts: vec![],
                active: Arc::new(AtomicBool::new(false)),
                cancel: Arc::new(AtomicBool::new(false)),
                tx,
                rx,
                notice,
                updating: false,
                quitting: false,
            }
        });
        let tray = match tray::Tray::new() {
            Ok(tray) => Some(tray),
            Err(error) => {
                eprintln!("ClamAV tray unavailable: {error:#}");
                None
            }
        };
        cx.set_global(DesktopSession {
            desktop,
            window: None,
            opening: false,
            tray,
        });
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                let session = cx.global_mut::<DesktopSession>();
                session.window = None;
                if !session.has_tray() {
                    cx.quit();
                }
            }
        })
        .detach();
        if !background {
            open_or_quit(cx);
        } else if !cx.global::<DesktopSession>().has_tray() {
            start_without_tray(cx);
        }
        cx.spawn(async |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                cx.update(tick_desktop);
            }
        })
        .detach();
    });
}

fn open_or_quit(cx: &mut App) {
    open_desktop(cx, true);
}

#[cfg(target_os = "macos")]
fn start_without_tray(cx: &mut App) {
    open_or_quit(cx);
}

#[cfg(target_os = "linux")]
fn start_without_tray(cx: &mut App) {
    // At login the desktop shell and its StatusNotifierItem host may still be starting.
    cx.spawn(async |cx| {
        for _ in 0..5 {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            if let Ok(tray) = cx
                .background_executor()
                .spawn(async { tray::Tray::new() })
                .await
            {
                cx.update(|cx| cx.global_mut::<DesktopSession>().tray = Some(tray));
                return;
            }
        }
        cx.update(open_or_quit);
    })
    .detach();
}
