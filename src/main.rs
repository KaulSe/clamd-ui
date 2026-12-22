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
type Button = Stateful<Div>;
fn button(
    label: impl Into<String>,
    action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let label = SharedString::from(label.into());
    div()
        .id(label.clone())
        .focusable()
        .tab_stop(true)
        .focus(|d| d.border_2().border_color(rgb(0x54d3ac)))
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(0x243b45))
        .text_color(rgb(0xe4f2ee))
        .cursor_pointer()
        .hover(|v| v.bg(rgb(0x315563)))
        .child(label)
        .on_click(action)
}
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
    fn render_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap_3();
        match self.page {
            "Scan" => {
                let primary = div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_3()
                    .p_6()
                    .rounded_xl()
                    .bg(rgb(0x193b38))
                    .text_color(rgb(0xf4faf6))
                    .child(div().text_2xl().child("Quick scan"))
                    .child(format!(
                        "Check {} configured locations",
                        self.settings.quick.len()
                    ))
                    .child(
                        button(
                            "Start quick scan",
                            cx.listener(|s, _, _, cx| {
                                s.start("Quick Scan", s.settings.quick.clone(), false);
                                cx.notify()
                            }),
                        )
                        .bg(rgb(0x98e7bc))
                        .text_color(rgb(0x12342c))
                        .hover(|b| b.bg(rgb(0xb8f1cc))),
                    );
                body = body.child(primary);
                for (title, detail, actions) in [
                    (
                        "Custom scan",
                        "Drop files here or choose a location.",
                        &["Files…", "Folder…"][..],
                    ),
                    ("Home scan", "Scan your home directory.", &["Scan home"][..]),
                    (
                        "Full system scan",
                        "Scan the drives selected in Settings.",
                        &["Scan drives"][..],
                    ),
                ] {
                    let mut row = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py_3()
                        .border_b_1()
                        .border_color(rgb(0x82948b))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(div().text_lg().child(title))
                                .child(div().text_sm().child(detail)),
                        );
                    let mut controls = div().flex().gap_2();
                    for action in actions {
                        controls = controls.child(button(
                            *action,
                            cx.listener(move |s, _, _, cx| {
                                let roots = match *action {
                                    "Files…" => {
                                        rfd::FileDialog::new().pick_files().unwrap_or_default()
                                    }
                                    "Folder…" => {
                                        rfd::FileDialog::new().pick_folders().unwrap_or_default()
                                    }
                                    "Scan home" => vec![settings::home()],
                                    _ => s.settings.drives.clone(),
                                };
                                s.start(title, roots, false);
                                cx.notify()
                            }),
                        ));
                    }
                    row = row.child(controls);
                    body = body.child(row);
                }
                body = body.child(div().text_sm().child(format!("Engine · {}", self.version)));
            }
            "Session" => {
                if self.attempts.is_empty() {
                    body = body.child("Scans from this session appear here.")
                }
                for (i, a) in self.attempts.iter().enumerate().rev() {
                    let elapsed = if a.status == "Scanning" {
                        a.start.elapsed()
                    } else {
                        a.elapsed
                    };
                    let progress = a
                        .total
                        .map(|t| {
                            format!(
                                "{} / {t} files · {}%",
                                a.processed,
                                100 * a.processed / t.max(1)
                            )
                        })
                        .unwrap_or_else(|| format!("{} files processed", a.processed));
                    body = body
                        .child(div().text_xl().child(format!("{} · {}", a.title, a.status)))
                        .child(format!(
                            "{}   ·   {progress}   ·   {}s   ·   {} detections",
                            a.backend,
                            elapsed.as_secs(),
                            a.findings.len()
                        ))
                        .child(div().text_sm().truncate().child(a.location.clone()));
                    if a.status == "Scanning" {
                        body = body.child(button(
                            "Cancel scan",
                            cx.listener(|s, _, _, cx| {
                                s.cancel.store(true, Ordering::SeqCst);
                                s.notice = "Canceling scan…".into();
                                cx.notify()
                            }),
                        ))
                    }
                    if a.status == "Incomplete" {
                        body = body.child(button(
                            format!("Retry attempt {} with clamscan", i + 1),
                            cx.listener(move |s, _, _, cx| {
                                let a = &s.attempts[i];
                                s.start(&a.title.clone(), a.roots.clone(), true);
                                cx.notify()
                            }),
                        ))
                    }
                    if a.warning_count > 0 {
                        let label = format!(
                            "{} warnings · {} details",
                            a.warning_count,
                            if a.show_warnings { "Hide" } else { "Show" }
                        );
                        body = body.child(div().id(("warnings", i)).child(button(
                            label,
                            cx.listener(move |s, _, _, cx| {
                                s.attempts[i].show_warnings = !s.attempts[i].show_warnings;
                                cx.notify()
                            }),
                        )));
                        if a.show_warnings {
                            body = body.child(format!(
                                "Showing {} of {} coverage warnings",
                                a.errors.len(),
                                a.warning_count
                            ));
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
                            body = body.child(button(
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
                        body = body.child(format!("{} · {}", f.sig, f.path.display()));
                        if let Some(action) = &f.action {
                            body = body.child(action.clone());
                            continue;
                        }
                        for action in ["Quarantine", "Ignore", "Exclude"] {
                            body = body.child(button(
                                format!("{action} finding {}.{}", i + 1, j + 1),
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
                                                let _ = view.update(cx, |s: &mut Desktop, cx| {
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
                                            s.settings.excluded.push(f.path.clone());
                                            s.settings.save()
                                        }
                                        _ => Ok(()),
                                    };
                                    match result {
                                        Ok(()) => {
                                            s.attempts[i].findings[j].action =
                                                Some(format!("{action} completed"));
                                            s.notice = format!("{action} completed")
                                        }
                                        Err(e) => s.notice = e.to_string(),
                                    }
                                    cx.notify()
                                }),
                            ))
                        }
                    }
                }
            }
            "Quarantine" => match Vault::open().and_then(|v| v.list()) {
                Err(e) => body = body.child(e.to_string()),
                Ok(items) => {
                    if items.is_empty() {
                        body = body.child("No quarantined files.")
                    }
                    for item in items {
                        let id = item.id;
                        body = body.child(format!(
                            "{} · {} · {}",
                            item.path.display(),
                            item.signature,
                            item.state
                        ));
                        if let Some(stage) = item.stage.filter(|p| p.exists()) {
                            body = body.child(format!("Original retained at {}", stage.display()));
                        }
                        for action in ["Restore", "Delete"] {
                            let path = item.path.clone();
                            body = body.child(button(
                                format!("{action} item {id}"),
                                cx.listener(move |s, _, _, cx| {
                                    let result = if action == "Delete" {
                                        if !confirm("Permanently delete this quarantined file?") {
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
                                                    .map(|e| format!(".{}", e.to_string_lossy()))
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
                            ))
                        }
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
                    body = body.child(div().text_xl().child(group));
                    for p in paths {
                        let p = p.clone();
                        body = body.child(button(
                            format!("{group} · Remove {}", p.display()),
                            cx.listener(move |s, _, _, cx| {
                                s.group(group).retain(|v| v != &p);
                                s.save();
                                cx.notify()
                            }),
                        ))
                    }
                    body = body.child(button(
                        format!("Add to {group}"),
                        cx.listener(move |s, _, _, cx| {
                            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                                s.group(group).push(p);
                                s.save();
                                cx.notify()
                            }
                        }),
                    ))
                }
                for label in ["Scanner", "Daemon socket", "FreshClam"] {
                    let p = match label {
                        "Scanner" => &self.settings.scanner,
                        "Daemon socket" => &self.settings.socket,
                        _ => &self.settings.updater,
                    };
                    body = body.child(button(
                        format!("{label} · {}", p.display()),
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
                    ))
                }
                body = body
                    .child(format!("Signature version · {}", self.version))
                    .child(button(
                        "Update Now",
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
                    ));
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
        let light = matches!(
            window.appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let mut nav = div()
            .w(px(180.))
            .flex_shrink_0()
            .h_full()
            .p_4()
            .bg(rgb(0x12252b))
            .text_color(rgb(0xe4f2ee))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_xl().child("ClamAV"));
        for p in ["Scan", "Session", "Quarantine", "Settings"] {
            nav = nav.child(
                button(
                    p,
                    cx.listener(move |s, _, _, cx| {
                        s.page = p;
                        cx.notify()
                    }),
                )
                .bg(rgb(if self.page == p { 0x306657 } else { 0x12252b })),
            )
        }
        div()
            .size_full()
            .flex()
            .bg(rgb(if light { 0xf4f7f5 } else { 0x0d1b20 }))
            .text_color(rgb(if light { 0x18352c } else { 0xe3ede9 }))
            .child(nav)
            .child(
                div()
                    .id("panel")
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_3xl().child(if self.page == "Scan" {
                        "Scan files"
                    } else {
                        self.page
                    }))
                    .when(!self.notice.is_empty(), |el| el.child(self.notice.clone()))
                    .child(self.render_panel(cx)),
            )
            .on_drop(cx.listener(|s, p: &ExternalPaths, _, cx| {
                s.start("Custom Scan", p.paths().into(), false);
                cx.notify()
            }))
    }
}
fn main() {
    Application::new().run(|cx| {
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
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(940.), px(670.)),
                    cx,
                ))),
                ..Default::default()
            },
            |win, cx| {
                cx.new(|cx| {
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
