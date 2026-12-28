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
mod activity;
mod alerts;
mod center;
mod controls;
mod dashboard;
mod engine;
#[cfg(target_os = "macos")]
mod glass;
use controls::Kind;
mod automation;
mod instance;
mod login;
#[cfg(any(target_os = "linux", test))]
mod on_access;
mod protection;
mod scheduled_scans;
mod tray;
mod ui;
use ui::*;
actions!(clamd_ui, [QuitClamAv]);
fn sidebar_width(compact: bool) -> f32 {
    if compact { 166. } else { 210. }
}

fn compact_layout(window: &Window) -> bool {
    window.viewport_size().width < px(830.)
}

fn scan_highlight(hovered: bool, window: &mut Window, cx: &mut App) -> f32 {
    gpui_kit::base::transition(
        "scan-highlight",
        if hovered { 1. } else { 0. },
        gpui_kit::base::Transition::new(Duration::from_millis(180)),
        window,
        cx,
    )
}

fn load_quarantine() -> std::result::Result<Vec<vault::Item>, String> {
    Vault::open()
        .and_then(|v| v.list())
        .map_err(|e| e.to_string())
}

struct Desktop {
    quarantine: std::result::Result<Vec<vault::Item>, String>,
    illustrations: Illustrations,
    glass_sidebar: bool,
    footer_hovered: bool,
    #[cfg(target_os = "macos")]
    scan_window: Option<glass::ScanWindow>,
    schedules: automation::Schedules,
    schedule_editor: Option<scheduled_scans::ScheduleEditor>,
    settings: Settings,
    page: &'static str,
    preset: &'static str,
    attempts: Vec<Attempt>,
    active: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    pause_started: Option<Instant>,
    findings_open: bool,
    pause_duration: Duration,
    tx: mpsc::SyncSender<Event>,
    rx: mpsc::Receiver<Event>,
    notice: String,
    #[cfg(any(target_os = "linux", test))]
    on_access: on_access::OnAccess,
    alerts: alerts::Alerts,
    center: center::Center,
    rustinel: protection::Monitor,
    diagnostics: engine::Diagnostics,
    database: scan::DatabaseInfo,
    updating: bool,
    quitting: bool,
}
impl Desktop {
    fn start(&mut self, title: &str, roots: Vec<PathBuf>, force: bool) {
        if self.quitting || roots.is_empty() || self.active.swap(true, Ordering::SeqCst) {
            return;
        }
        self.begin_attempt(title, roots.clone());
        self.page = "Scan";
        self.launch_worker(roots, force);
    }
    fn begin_attempt(&mut self, title: &str, roots: Vec<PathBuf>) {
        self.cancel = Arc::new(AtomicBool::new(false));
        self.attempts.push(Attempt {
            title: title.into(),
            roots,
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
        self.paused = Arc::new(AtomicBool::new(false));
        self.pause_started = None;
        self.findings_open = false;
        self.pause_duration = Duration::ZERO;
    }
    fn launch_worker(&self, roots: Vec<PathBuf>, force: bool) {
        scan::run_desktop_pausable(
            self.settings.clone(),
            roots,
            force,
            self.cancel.clone(),
            self.tx.clone(),
            self.paused.clone(),
        );
    }
    fn poll(&mut self) {
        self.poll_discovery();
        for _ in 0..2048 {
            let Ok(e) = self.rx.try_recv() else { break };
            if matches!(e, Event::UpdateWaiting) {
                self.notice = "Signatures downloaded · waiting for daemon reload".into();
                continue;
            }
            if let Event::UpdateFinished(n) = e {
                self.updating = false;
                self.invalidate_diagnostics();
                self.notice = n;
                continue;
            }
            let attempt_count = self.attempts.len();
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
                Event::Finding(path, sig, hash) => {
                    self.center
                        .pending
                        .push((attempt_count - 1, a.findings.len()));
                    if self.settings.floating_alerts && !self.quitting {
                        self.alerts.finding(attempt_count - 1, a.findings.len());
                    }
                    a.findings.push(Finding {
                        path,
                        sig,
                        hash,
                        action: None,
                    });
                }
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
                    let s = if s == "Completed" && a.processed == 0 && self.schedules.running_job()
                    {
                        "No files scanned".to_string()
                    } else {
                        s
                    };
                    if self.notice == "Canceling scan…" {
                        self.notice.clear()
                    }
                    if self.page == "Scan" && !self.schedules.automatic() {
                        self.page = "Activity";
                    }
                    if self.settings.notifications
                        && !self.quitting
                        && (!self.settings.floating_alerts || a.findings.is_empty())
                    {
                        automation::notify_result(&s, a.findings.len(), a.warning_count);
                    }
                    self.schedules.finish(&s, a.findings.len(), a.warning_count);
                    a.status = s;
                    a.elapsed = a.start.elapsed();
                    self.active.store(false, Ordering::SeqCst)
                }
                Event::UpdateWaiting | Event::UpdateFinished(_) => {}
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
    fn set_login(&mut self, enabled: bool) {
        self.notice = match login::set_enabled(enabled) {
            Ok(()) if self.page == "Overview" => String::new(),
            Ok(()) if enabled => "Start at login turned on".into(),
            Ok(()) => "Start at login turned off".into(),
            Err(error) => format!("{error:#}"),
        };
    }

    fn signature_summary(&self) -> (&str, &'static str) {
        let label = match self.database.age_hours() {
            Some(hours) if hours > 48 => "Update needed",
            Some(_) => "Up to date",
            None => "Age unknown",
        };
        (&self.database.engine, label)
    }

    fn database_tooltip(&self) -> String {
        if self.database.published.is_some() {
            format!("Signature database published {}", self.database.timestamp())
        } else {
            "Signature publication date unavailable".into()
        }
    }

    fn login_switch(&self, enabled: bool, t: Palette, cx: &mut Context<Self>) -> controls::Control {
        t.button(
            "Start at login",
            cx.listener(move |s, _, _, cx| {
                s.set_login(!enabled);
                cx.notify();
            }),
        )
        .kind(Kind::Switch(enabled))
    }

    fn update_database(&mut self, cx: &mut Context<Self>) {
        if self.updating {
            return;
        }
        self.updating = true;
        self.notice = "Checking signatures…".into();
        let settings = self.settings.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let message = scan::update(&settings, || {
                let _ = tx.send(Event::UpdateWaiting);
            });
            let _ = tx.send(Event::UpdateFinished(message));
        });
        cx.notify();
    }

    fn scan_title(&self) -> &'static str {
        if self.page == "Overview" {
            "Quick scan"
        } else {
            self.preset
        }
    }

    fn scan_label(&self) -> &'static str {
        if !self.preset_configured() {
            "Set up"
        } else if self.page == "Overview" {
            "Quick Scan"
        } else {
            "Scan"
        }
    }

    fn start_preset(&mut self) {
        let roots = match self.scan_title() {
            "Quick scan" => self.settings.quick.clone(),
            "Home scan" => vec![settings::home()],
            _ => self.settings.drives.clone(),
        };
        if roots.is_empty() {
            self.page = "Settings";
        } else {
            self.start(self.scan_title(), roots, false);
        }
    }

    fn preset_configured(&self) -> bool {
        match self.scan_title() {
            "Quick scan" => !self.settings.quick.is_empty(),
            "Home scan" => true,
            _ => !self.settings.drives.is_empty(),
        }
    }

    fn scan_footer(
        &self,
        t: Palette,
        diameter: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let title = self.scan_title();
        let configured = self.preset_configured();
        let label = self.scan_label();
        let hover = scan_highlight(self.footer_hovered, window, cx);
        let face = row()
            .id("scan-face")
            .size(px(diameter))
            .justify_center()
            .rounded_full()
            .bg(linear_gradient(
                165. - 12. * hover,
                linear_color_stop(rgb(0x2cbfe9), 0.),
                linear_color_stop(rgb(0x0758c9), 0.9),
            ))
            .border_2()
            .border_color(white().opacity(0.68 + 0.26 * hover))
            .shadow(vec![BoxShadow {
                inset: false,
                color: rgb(0x146ebb).opacity(0.25 + 0.12 * hover).into(),
                offset: point(px(0.), px(6.)),
                blur_radius: px(16. + hover * 5.),
                spread_radius: px(2.),
            }])
            .on_hover(cx.listener(|s, hovered: &bool, _, cx| {
                s.footer_hovered = *hovered;
                cx.notify();
            }))
            .active(|style| style.bg(rgb(0x0758a8)))
            .child(
                heading(if label == "Scan" {
                    19.
                } else {
                    diameter * 0.145
                })
                .text_color(white())
                .child(label),
            );
        let button = Button::new("start-preset")
            .ghost()
            .p_0()
            .size(px(diameter))
            .rounded(px(diameter / 2.))
            .accessibility_label(format!(
                "{} {title}",
                if configured { "Start" } else { "Configure" }
            ))
            .on_click(cx.listener(|s, _, _, cx| {
                s.start_preset();
                cx.notify()
            }))
            .child(face);
        row()
            .relative()
            .justify_center()
            .flex_shrink_0()
            .h(px(diameter + 32.))
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .w_full()
                    .h(px(diameter / 2. + 16.))
                    .border_t_1()
                    .border_color(t.surface.opacity(0.85))
                    .bg(t.surface.opacity(0.48)),
            )
            .child(button)
    }
    fn render_panel(&self, t: Palette, busy: bool, compact: bool, cx: &mut Context<Self>) -> Div {
        let mut body = column().gap_3();
        match self.page {
            "Scheduled Scans" => return self.schedule_page(t, cx),
            "Protection" | "Rustinel" => return self.protection_page(t, cx),
            "Database" => return self.database_page(t, compact, cx),
            "Overview" => return self.overview(t, busy, compact, cx),
            "Scan" if busy => return self.current_scan(t, compact, cx),
            "Scan" => {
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
                let artwork = column()
                    .items_center()
                    .flex_1()
                    .child(
                        img(self.illustrations.folder.clone())
                            .w_full()
                            .h(px(if compact { 156. } else { 246. }))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(heading(15.).child("Drop files or folders here"));
                let mut presets = column()
                    .w(px(if compact { 276. } else { 326. }))
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(if compact { 30. } else { 38. }))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Scan files"),
                    )
                    .child(
                        t.detail()
                            .text_size(px(15.))
                            .mb_4()
                            .child("Check your device for malware with ClamAV."),
                    );
                let count = self.settings.quick.len();
                let drives = self.settings.drives.len();
                for (title, detail, color, configured) in [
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
                        t.seafoam,
                        drives > 0,
                    ),
                ] {
                    let description = if configured {
                        detail
                    } else {
                        "Configure locations".into()
                    };
                    let selected = self.preset == title;
                    presets = presets.child(
                        Button::new(title)
                            .ghost()
                            .w_full()
                            .h(px(if compact { 56. } else { 64. }))
                            .rounded(px(14.))
                            .aria_selected(selected)
                            .when(selected, |d| d.bg(t.selection.opacity(0.65)))
                            .accessibility_label(format!("{title}, {description}"))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.preset = title;
                                if !configured {
                                    s.page = "Settings"
                                }
                                cx.notify()
                            }))
                            .child(
                                row()
                                    .w_full()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(38.))
                                            .rounded_full()
                                            .bg(color.opacity(0.13))
                                            .child(icon(title, 20., color)),
                                    )
                                    .child(
                                        column()
                                            .flex_1()
                                            .items_start()
                                            .child(heading(16.).text_color(t.ink).child(title))
                                            .child(t.detail().child(description)),
                                    )
                                    .child(if configured {
                                        div()
                                            .size(px(17.))
                                            .rounded_full()
                                            .border_1()
                                            .border_color(if selected {
                                                t.accent
                                            } else {
                                                t.muted.opacity(0.55)
                                            })
                                            .when(selected, |d| {
                                                d.p(px(3.)).child(
                                                    div().size_full().rounded_full().bg(t.accent),
                                                )
                                            })
                                    } else {
                                        div().child(icon("forward", 16., t.muted))
                                    }),
                            ),
                    );
                }
                body =
                    body.child(
                        row()
                            .id("drop")
                            .rounded(px(22.))
                            .drag_over::<ExternalPaths>(move |d, _, _, _| d.bg(t.selection))
                            .gap(px(if compact { 8. } else { 24. }))
                            .child(artwork)
                            .child(presets.child(
                                row().gap_2().mt_4().flex_wrap().child(files).child(folders),
                            )),
                    );
            }
            "Notifications" => return self.notifications(t, cx),
            "Activity" => return self.activity(t, busy, compact, cx),
            "Quarantine" => match &self.quarantine {
                Err(e) => body = body.child(e.to_string()),
                Ok(items) => {
                    body = body.child(quarantine_header(
                        self.illustrations.lock.clone(),
                        t,
                        items,
                        compact,
                    ));
                    for item in items {
                        let id = item.id;
                        let item_panel = quarantine_details(t, item);
                        let mut controls = row()
                            .justify_end()
                            .id(SharedString::from(format!("item-{id}")));
                        for action in ["Restore", "Delete"] {
                            let path = item.path.clone();
                            controls = controls.child(
                                Button::new(action)
                                    .label(if action == "Delete" {
                                        "Delete…"
                                    } else {
                                        "Restore"
                                    })
                                    .accessibility_label(format!("{action} {}", path.display()))
                                    .rounded(px(18.))
                                    .min_w(px(112.))
                                    .h(px(36.))
                                    .on_click(cx.listener(move |s, _, _, cx| {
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
                                        s.quarantine = load_quarantine();
                                        s.notice = result
                                            .map(|_| format!("{action} completed"))
                                            .unwrap_or_else(|e| e.to_string());
                                        cx.notify()
                                    }))
                                    .when(action == "Delete", |d| d.danger()),
                            );
                        }
                        body = body.child(item_panel).child(controls.mb_3());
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
                        .child(heading(17.).child("Start at login"))
                        .child(t.detail().child(match &login_enabled {
                            Ok(true) => "On · Show the ClamAV icon when you sign in".into(),
                            Ok(false) => "Off · Start ClamAV when you sign in".into(),
                            Err(error) => error.to_string(),
                        })),
                );
                if login_enabled.is_ok() {
                    startup = startup.child(self.login_switch(registered, t, cx));
                }
                body = body.child(t.panel().p_4().child(startup));
                body = body.child(self.automation_settings(t, cx));
                body = body.child(
                    t.panel().p_4().child(
                        row()
                            .justify_between()
                            .flex_wrap()
                            .child(heading(17.).child("Desktop session"))
                            .child(t.button("Quit ClamAV UI", |_, _, cx| request_quit(cx))),
                    ),
                );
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
                                        s.invalidate_diagnostics();
                                        cx.notify()
                                    }
                                }),
                            ))
                            .child(t.button(
                                "Detect",
                                cx.listener(move |s, _, _, cx| {
                                    match label {
                                        "Scanner" => {
                                            s.settings.scanner = settings::binary("clamscan")
                                        }
                                        "Daemon socket" => {
                                            s.settings.socket = settings::detected_socket()
                                        }
                                        _ => s.settings.updater = settings::binary("freshclam"),
                                    }
                                    s.save();
                                    s.invalidate_diagnostics();
                                    cx.notify();
                                }),
                            )),
                    )
                }
                engine = engine.child(
                    row()
                        .child(t.detail().flex_1().child(format!(
                            "{} · {}",
                            self.database.engine,
                            self.database_tooltip()
                        )))
                        .child(
                            t.button(
                                if self.updating {
                                    "Updating…"
                                } else {
                                    "Update now"
                                },
                                cx.listener(|s, _, _, cx| s.update_database(cx)),
                            )
                            .when(self.updating, |button| button.kind(Kind::Loading)),
                        ),
                );
                body = body
                    .child(engine)
                    .child(self.engine_panel(t, cx))
                    .child(self.rustinel_paths(t, cx));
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
        let show_scan =
            matches!(self.page, "Overview" | "Scan") && !busy && self.schedule_editor.is_none();
        let diameter = if window.viewport_size().height < px(580.) {
            78.
        } else {
            100.
        };
        #[cfg(target_os = "macos")]
        let floating = {
            if show_scan {
                glass::ScanWindow::sync(self, window, diameter, cx);
            } else {
                self.scan_window = None;
            }
            self.scan_window.is_some()
        };
        #[cfg(not(target_os = "macos"))]
        let floating = false;
        if !show_scan || floating {
            self.footer_hovered = false;
        }
        let footer_height = if floating {
            diameter / 2. + 16.
        } else {
            diameter + 32.
        };
        let short = window.viewport_size().height < px(630.);
        let nav_height = if short {
            30.
        } else if window.viewport_size().height < px(710.) {
            35.
        } else {
            40.
        };
        let compact_panel = compact
            || short
            || (self.page == "Overview"
                && show_scan
                && window.viewport_size().height - px(footer_height) < px(580.));
        let mut nav = column()
            .w(px(sidebar_width(compact)))
            .h_full()
            .when(self.glass_sidebar, |rail| {
                rail.bg(t.rail.opacity(0.68))
                    .px(px(if compact { 16. } else { 20. }))
                    .pt(px(54.))
                    .pb(px(if short { 10. } else { 32. }))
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
                    .mb(px(if short { 6. } else { 24. }))
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(36.))
                            .rounded(px(11.))
                            .bg(rgb(0x1478d2))
                            .child(icon("brand", 25., rgb(0xffffff))),
                    )
                    .child(heading(20.).child("ClamAV")),
            );
        for p in [
            "Overview",
            "Scan",
            "Scheduled Scans",
            "Activity",
            "Notifications",
            "Quarantine",
            "Database",
            "Protection",
            "Rustinel",
            "Settings",
        ] {
            let selected = self.page == p;
            let count = if p == "Notifications" {
                self.center.unread
            } else if p == "Quarantine" {
                self.quarantine.as_deref().map_or(0, isolated_count)
            } else {
                0
            };
            let color = if selected { t.accent } else { t.ink };
            nav = nav.child(
                Button::new(p)
                    .ghost()
                    .rounded(px(14.))
                    .aria_selected(selected)
                    .accessibility_label(if busy && p == "Scan" {
                        "Scan in progress".to_owned()
                    } else if p == "Notifications" && count > 0 {
                        format!("Notifications, {count} unread")
                    } else if count > 0 {
                        format!("Quarantine, {count} isolated")
                    } else {
                        p.to_owned()
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if p == "Quarantine" {
                            s.quarantine = load_quarantine();
                        }
                        if p == "Scheduled Scans" {
                            s.reload_schedules();
                        }
                        s.page = p;
                        s.rustinel.invalidate();
                        cx.notify()
                    }))
                    .h(px(nav_height))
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
                                    .when(count > 0, |badge| badge.count(count).color(t.warning))
                                    .when(busy && p == "Scan", |badge| badge.dot().color(t.accent))
                                    .child(icon(p, 20., if selected { t.accent } else { t.muted })),
                            )
                            .child(div().text_size(px(15.)).child(
                                if compact && p == "Notifications" {
                                    "Alerts"
                                } else if compact && p == "Scheduled Scans" {
                                    "Schedules"
                                } else {
                                    p
                                },
                            )),
                    ),
            );
        }
        let (engine, summary) = self.signature_summary();
        let (symbol, health) = if summary == "Up to date" {
            ("verified", t.success)
        } else {
            ("warning", t.warning)
        };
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
        if window.viewport_size().height >= px(606.) {
            nav = nav.child(div().flex_1()).child(
                Button::new("sidebar-database")
                    .ghost()
                    .w_full()
                    .h_auto()
                    .p_0()
                    .accessibility_label(format!("Database, {engine}, {summary}"))
                    .tooltip(self.database_tooltip())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.page = "Database";
                        cx.notify()
                    }))
                    .child(
                        column()
                            .w_full()
                            .text_color(t.ink)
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
                                t.detail()
                                    .text_color(health)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(summary),
                            )),
                    ),
            );
        }
        div()
            .size_full()
            .flex()
            .text_color(t.ink)
            .text_size(px(14.))
            .child(nav)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .bg(linear_gradient(
                        138.,
                        linear_color_stop(t.paper, 0.),
                        linear_color_stop(t.sky, 1.),
                    ))
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .child(
                        div()
                            .id(self.page)
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .child(
                                column()
                                    .mx_auto()
                                    .max_w(px(880.))
                                    .px(px(if compact { 20. } else { 36. }))
                                    .py(px(if short { 12. } else { 22. }))
                                    .gap(px(if short { 6. } else { 14. }))
                                    .when(show_scan && self.page == "Scan", |d| {
                                        d.py_2()
                                            .min_h(
                                                window.viewport_size().height - px(footer_height),
                                            )
                                            .justify_center()
                                    })
                                    .when(self.page != "Scan" || busy, |d| {
                                        d.child(heading(30.).child(Label::new(self.page)))
                                    })
                                    .when(
                                        !self.schedules.error.is_empty()
                                            && self.page != "Scheduled Scans",
                                        |d| {
                                            d.child(t.detail().text_color(t.danger).child(
                                                "Check Scheduled Scans for a configuration error.",
                                            ))
                                        },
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
                                    .child(self.render_panel(t, busy, compact_panel, cx)),
                            ),
                    )
                    .when(floating, |d| d.pb(px(footer_height)))
                    .when(show_scan && !floating, |d| {
                        d.child(self.scan_footer(t, diameter, window, cx))
                    }),
            )
            .children(self.schedule_dialog(t, window, cx))
            .on_drop(cx.listener(|s, p: &ExternalPaths, _, cx| {
                if s.schedule_editor.is_none() {
                    s.start("Custom scan", p.paths().into(), false);
                }
                cx.notify()
            }))
    }
}
struct DesktopSession {
    instance: Option<instance::Primary>,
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
                cx.observe_window_bounds(window, |_, _, cx| cx.notify())
                    .detach();
            });
            desktop.update(cx, |_, cx| {
                cx.observe_window_appearance(window, |_, window, cx| {
                    Palette::sync(window, cx);
                    cx.notify();
                })
                .detach();
            });
            window.on_window_should_close(cx, |_, cx| {
                #[cfg(target_os = "macos")]
                cx.global::<DesktopSession>()
                    .desktop
                    .clone()
                    .update(cx, |desktop, _| desktop.scan_window = None);
                if cx.global::<DesktopSession>().has_tray() {
                    return true;
                }
                let desktop = cx.global::<DesktopSession>().desktop.read(cx);
                if desktop.active.load(Ordering::SeqCst) || desktop.center.busy {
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
    if desktop.read(cx).center.busy {
        desktop.update(cx, |s, cx| {
            s.notice = "Finish quarantining files before quitting.".into();
            cx.notify()
        });
        return;
    }
    if desktop.read(cx).quitting {
        return;
    }
    if !desktop.read(cx).active.load(Ordering::SeqCst) {
        cx.quit();
        return;
    }
    if confirm("Cancel the active scan and quit? Activity results will be cleared.") {
        desktop.update(cx, |desktop, cx| {
            desktop.quitting = true;
            desktop.cancel.store(true, Ordering::SeqCst);
            desktop.notice = "Canceling scan…".into();
            cx.notify();
        });
    }
}

fn tick_desktop(cx: &mut App) {
    if cx
        .global::<DesktopSession>()
        .instance
        .as_ref()
        .is_some_and(instance::Primary::take_show_request)
    {
        show_desktop(cx);
    }
    let desktop = cx.global::<DesktopSession>().desktop.clone();
    let ready_to_quit = desktop.update(cx, |desktop, cx| {
        let refresh = desktop.active.load(Ordering::Relaxed) || desktop.updating;
        #[cfg(any(target_os = "linux", test))]
        let refresh = desktop.poll_on_access() || refresh;
        let refresh = desktop.poll_rustinel() || refresh;
        let refresh = desktop.poll_engine() || refresh;
        desktop.poll();
        let refresh = desktop.poll_center() || refresh;
        if desktop.run_due_scan() || refresh {
            cx.notify();
        }
        desktop.quitting && !desktop.active.load(Ordering::SeqCst)
    });
    if ready_to_quit {
        cx.quit();
        return;
    }

    alerts::tick(&desktop, cx);
    let session = cx.global::<DesktopSession>();
    if session.tray.is_some() && !session.has_tray() {
        let was_hidden = session.window.is_none();
        cx.global_mut::<DesktopSession>().tray = None;
        if was_hidden {
            show_desktop(cx);
        }
        return;
    }
    if let Some(tray) = &session.tray {
        tray.unread(desktop.read(cx).center.unread);
    }
    let command = session.tray.as_ref().and_then(tray::Tray::next_command);
    match command {
        Some(tray::Command::Notifications) => {
            desktop.update(cx, |s, cx| {
                s.page = "Notifications";
                s.center.reset();
                cx.notify()
            });
            show_desktop(cx);
        }
        Some(tray::Command::Open) => show_desktop(cx),
        Some(tray::Command::QuickScan) => {
            desktop.update(cx, |desktop, cx| {
                if desktop.quitting {
                    return;
                }
                if desktop.active.load(Ordering::SeqCst) {
                    desktop.page = "Scan";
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
    let session_dir = settings::dirs().data_local_dir().join("desktop-session");
    let instance = match instance::Primary::acquire(&session_dir, background) {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => return,
        Err(error) => {
            eprintln!("Could not coordinate ClamAV UI launches: {error}");
            None
        }
    };
    let app = gpui_kit::application().with_assets(Icons);
    app.on_reopen(|cx| {
        if cx.has_global::<DesktopSession>() {
            show_desktop(cx);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        let quit_key = if cfg!(target_os = "macos") {
            "cmd-q"
        } else {
            "ctrl-q"
        };
        cx.bind_keys([KeyBinding::new(quit_key, QuitClamAv, None)]);
        cx.on_action(|_: &QuitClamAv, cx| request_quit(cx));
        #[cfg(target_os = "macos")]
        cx.set_menus([
            Menu::new("ClamAV UI").items([MenuItem::action("Quit ClamAV UI", QuitClamAv)])
        ]);
        let desktop = cx.new(|cx| {
            let (tx, rx) = mpsc::sync_channel(128);
            let (settings, notice) = match Settings::load() {
                Ok(settings) => (settings, String::new()),
                Err(error) => (Settings::default(), error.to_string()),
            };
            let schedules = automation::Schedules::open(&notice);
            let page = if schedules.setup() {
                "Scheduled Scans"
            } else {
                "Overview"
            };
            Desktop {
                schedules,
                schedule_editor: None,
                illustrations: Illustrations::new(cx),
                glass_sidebar: false,
                footer_hovered: false,
                #[cfg(target_os = "macos")]
                scan_window: None,
                #[cfg(any(target_os = "linux", test))]
                on_access: Default::default(),
                rustinel: Default::default(),
                alerts: Default::default(),
                center: center::Center::new(),
                diagnostics: Default::default(),
                database: scan::DatabaseInfo::parse("Checking ClamAV…"),
                settings,
                page,
                preset: "Quick scan",
                quarantine: load_quarantine(),
                attempts: vec![],
                active: Arc::new(AtomicBool::new(false)),
                paused: Arc::new(AtomicBool::new(false)),
                pause_started: None,
                findings_open: false,
                pause_duration: Duration::ZERO,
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
            instance,
            desktop,
            window: None,
            opening: false,
            tray,
        });
        cx.on_window_closed(|cx, id| {
            if cx
                .global::<DesktopSession>()
                .window
                .is_some_and(|w| w.window_id() == id)
            {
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
