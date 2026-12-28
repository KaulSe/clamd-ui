use super::*;
use clamd_integration::native::Report;

#[derive(Default)]
pub(super) struct Diagnostics {
    report: Option<Report>,
    pending: Option<mpsc::Receiver<(Report, Option<String>)>>,
    checked: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Task {
    Refresh,
    Reload,
    Verify,
}

fn detail(t: Palette, label: &str, value: &str) -> Div {
    row()
        .items_start()
        .child(heading(14.).w(px(150.)).child(label.to_owned()))
        .child(t.detail().flex_1().child(value.to_owned()))
}

impl Desktop {
    fn inspect(&mut self, task: Task) {
        if self.diagnostics.pending.is_some() {
            return;
        }
        let settings = self.settings.clone();
        let (tx, rx) = mpsc::channel();
        self.diagnostics.pending = Some(rx);
        std::thread::spawn(move || {
            let message = if matches!(task, Task::Reload) {
                Some(match scan::reload(&settings) {
                    Ok(()) => {
                        "Daemon reload requested. Refresh to check the active version.".to_string()
                    }
                    Err(e) => format!("Daemon reload failed · {e}"),
                })
            } else {
                None
            };
            let report = Report::inspect(&settings, matches!(task, Task::Verify));
            let _ = tx.send((report, message));
        });
    }

    pub(super) fn poll_engine(&mut self) -> bool {
        if let Some(rx) = &self.diagnostics.pending {
            match rx.try_recv() {
                Ok((mut report, notice)) => {
                    if let Some(message) = notice {
                        self.notice = message
                    }
                    let version = if self.settings.standalone {
                        report.disk.as_deref()
                    } else {
                        report.active.as_deref().or(report.disk.as_deref())
                    };
                    self.database =
                        scan::DatabaseInfo::parse(version.unwrap_or("Scanner unavailable"));
                    if report.files.is_empty()
                        && let Some(previous) = &mut self.diagnostics.report
                        && previous.config.database() == report.config.database()
                        && previous.disk == report.disk
                    {
                        report.files = std::mem::take(&mut previous.files);
                    }
                    self.diagnostics.report = Some(report);
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => self.notice = "ClamAV diagnostics stopped unexpectedly.".into(),
            }
            self.diagnostics.pending = None;
            self.diagnostics.checked = Some(Instant::now());
            return true;
        }
        if !self.quitting
            && !self.updating
            && (self.diagnostics.checked.is_none()
                || matches!(
                    self.page,
                    "Overview" | "Protection" | "Database" | "Settings"
                ))
            && self
                .diagnostics
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(60))
        {
            self.inspect(Task::Refresh);
            return true;
        }
        false
    }

    pub(super) fn invalidate_diagnostics(&mut self) {
        self.diagnostics = Diagnostics::default();
    }

    pub(super) fn engine_mode(&self) -> &'static str {
        let Some(report) = &self.diagnostics.report else {
            return "Checking scanner…";
        };
        if !self.settings.standalone && report.active.is_some() {
            "Local daemon"
        } else if report.disk.is_none() {
            "Scanner unavailable"
        } else if self.settings.standalone {
            "Standalone clamscan"
        } else {
            "Daemon unreachable · clamscan fallback"
        }
    }

    pub(super) fn service_panel(&self, t: Palette, cx: &Context<Self>) -> Div {
        let mut panel = t
            .panel()
            .p_4()
            .gap_3()
            .child(heading(17.).child("ClamAV services"));
        let mut actions = row().flex_wrap().gap_2();
        if self.diagnostics.pending.is_some() {
            actions = actions.child(t.detail().child("Reading ClamAV metadata…"))
        } else {
            for (name, task) in [
                ("Refresh", Task::Refresh),
                ("Reload daemon", Task::Reload),
                ("Inspect signatures", Task::Verify),
            ] {
                actions = actions.child(t.button(
                    name,
                    cx.listener(move |s, _, _, cx| {
                        s.inspect(task);
                        cx.notify();
                    }),
                ))
            }
        }
        panel = panel.child(actions);
        let Some(report) = &self.diagnostics.report else {
            return panel;
        };
        let config = &report.config;
        let fresh = &config.fresh;
        let daemon = &config.daemon;
        let field = |key: &str| daemon.get(key).map(String::as_str).unwrap_or("Unknown");
        panel = panel
            .child(detail(
                t,
                "Active daemon",
                report.active.as_deref().unwrap_or("Unreachable"),
            ))
            .child(detail(
                t,
                "On disk",
                report.disk.as_deref().unwrap_or("Unknown"),
            ))
            .child(detail(t, "FreshClam", &report.updater))
            .child(detail(
                t,
                "Checks per day",
                fresh.get("Checks").map(String::as_str).unwrap_or("Unknown"),
            ))
            .child(detail(
                t,
                "NotifyClamd",
                fresh
                    .get("NotifyClamd")
                    .map(String::as_str)
                    .unwrap_or("Unknown"),
            ))
            .child(detail(t, "Database folder", field("DatabaseDirectory")));
        if let (Some(active), Some(disk)) = (&report.active, &report.disk)
            && active.split('/').nth(1) != disk.split('/').nth(1)
        {
            panel = panel.child(t.detail().text_color(t.warning).child(
                "Daemon and disk revisions differ. Check the database folders and reload the daemon.",
            ));
        }
        if config.daemon.get("DatabaseDirectory") != fresh.get("DatabaseDirectory")
            && let Some(dir) = fresh.get("DatabaseDirectory")
        {
            panel = panel.child(detail(t, "FreshClam folder", dir))
        }
        for (file, info) in &report.files {
            let mut archive = column().gap_1().child(heading(14.).child(file.clone()));
            for line in info.lines() {
                archive = archive.child(t.detail().child(line.to_owned()));
            }
            panel = panel.child(t.rule()).child(archive);
        }
        panel
    }

    pub(super) fn engine_panel(&self, t: Palette, cx: &Context<Self>) -> Div {
        let mut panel = t
            .panel()
            .p_4()
            .gap_3()
            .child(heading(17.).child("Scan engine"));
        let settings = &self.settings;
        let engine = &settings.engine;
        let mut controls = row().flex_wrap().gap_2().child(t.button(
            if settings.standalone {
                "Use daemon when available"
            } else {
                "Always use clamscan"
            },
            cx.listener(|s, _, _, cx| {
                s.settings.standalone = !s.settings.standalone;
                s.invalidate_diagnostics();
                s.save();
                cx.notify()
            }),
        ));
        if !settings.standalone {
            controls = controls.child(t.button(
                if settings.fdpass {
                    "Use file paths"
                } else {
                    "Pass file descriptors"
                },
                cx.listener(|s, _, _, cx| {
                    s.settings.fdpass = !s.settings.fdpass;
                    s.save();
                    cx.notify()
                }),
            ))
        }
        panel = panel
            .child(t.detail().child(if settings.standalone {
                "Standalone clamscan for all scans"
            } else if settings.fdpass {
                "Local daemon · files opened by this app and passed over the configured Unix socket. Only use a trusted daemon."
            } else {
                "Local daemon · files opened by clamd, with clamscan fallback"
            }))
            .child(controls);
        if let Some(report) = &self.diagnostics.report {
            let config = &report.config;
            if let Some(error) = &config.error {
                panel = panel.child(t.detail().text_color(t.warning).child(error.clone()))
            }
            if let Some(dir) = &config.directory {
                panel = panel.child(detail(t, "Configuration", &dir.display().to_string()))
            }
            if let Some(socket) = config.socket()
                && socket != settings.socket
            {
                let path = socket.to_owned();
                panel = panel
                    .child(detail(t, "Discovered socket", &path.display().to_string()))
                    .child(row().child(t.button(
                        "Use discovered socket",
                        cx.listener(move |s, _, _, cx| {
                            s.settings.socket = path.clone();
                            s.save();
                            s.invalidate_diagnostics();
                            cx.notify()
                        }),
                    )))
            }
            if !config.daemon.is_empty() {
                panel = panel.child(heading(15.).child("Daemon settings · clamd.conf"));
                let field = |key: &str| {
                    config
                        .daemon
                        .get(key)
                        .map(String::as_str)
                        .unwrap_or("Unknown")
                };
                for (title, key) in [
                    ("Workers", "MaxThreads"),
                    ("File limit (bytes)", "MaxFileSize"),
                    ("Scan limit (bytes)", "MaxScanSize"),
                    ("Archive depth", "MaxRecursion"),
                    ("Limit alerts", "AlertExceedsMax"),
                    ("Archive scanning", "ScanArchive"),
                    ("PUA detection", "DetectPUA"),
                    ("Exclusions", "ExcludePath"),
                ] {
                    panel = panel.child(detail(t, title, field(key)));
                }
                if field("AlertExceedsMax") == "no" {
                    panel = panel.child(t.detail().text_color(t.warning).child(
                        "Enable AlertExceedsMax in clamd.conf and restart clamd to report scan limits.",
                    ));
                }
            }
        }
        panel = panel
            .child(t.rule())
            .child(heading(15.).child("Standalone clamscan"))
            .child(t.detail().child(
                "Applies to standalone scans and retries. Scan limit warnings are always enabled.",
            ));
        type Toggle = (&'static str, bool, fn(&mut settings::Engine));
        let switches: [Toggle; 6] = [
            ("Scan archives", engine.archives, |e| {
                e.archives = !e.archives
            }),
            (
                "Potentially unwanted applications",
                engine.detect_pua,
                |e| e.detect_pua = !e.detect_pua,
            ),
            (
                "Alert on encrypted archives",
                engine.encrypted_archives,
                |e| e.encrypted_archives = !e.encrypted_archives,
            ),
            (
                "Alert on encrypted documents",
                engine.encrypted_documents,
                |e| e.encrypted_documents = !e.encrypted_documents,
            ),
            ("Find all matching signatures", engine.all_match, |e| {
                e.all_match = !e.all_match
            }),
            ("Official databases only", engine.official_only, |e| {
                e.official_only = !e.official_only
            }),
        ];
        for (label, on, toggle) in switches {
            panel = panel.child(
                row()
                    .id(label)
                    .justify_between()
                    .child(heading(14.).flex_1().child(label))
                    .child(
                        t.button(
                            label,
                            cx.listener(move |s, _, _, cx| {
                                toggle(&mut s.settings.engine);
                                s.save();
                                cx.notify()
                            }),
                        )
                        .kind(Kind::Switch(on)),
                    ),
            )
        }
        let sizes: &[u32] = &[25, 50, 100, 200, 400, 800, 1024, 2048];
        for (label, value, choices) in [
            ("File limit (MiB)", engine.max_file_mb, sizes),
            ("Container limit (MiB)", engine.max_scan_mb, sizes),
            ("Archive depth", engine.recursion, &[5, 10, 17, 25, 40][..]),
        ] {
            panel = panel.child(
                row()
                    .id(label)
                    .justify_between()
                    .child(heading(14.).child(label))
                    .child(t.button(
                        value.to_string(),
                        cx.listener(move |s, _, _, cx| {
                            let next = choices
                                .iter()
                                .copied()
                                .find(|&n| n > value)
                                .unwrap_or(choices[0]);
                            let engine = &mut s.settings.engine;
                            match label {
                                "File limit (MiB)" => {
                                    engine.max_file_mb = next;
                                    engine.max_scan_mb = engine.max_scan_mb.max(next)
                                }
                                "Container limit (MiB)" => {
                                    engine.max_scan_mb = next;
                                    engine.max_file_mb = engine.max_file_mb.min(next)
                                }
                                _ => engine.recursion = next,
                            }
                            s.save();
                            cx.notify()
                        }),
                    )),
            )
        }
        panel.child(t.detail().child("Click a limit to cycle through values. The container limit includes the original file."))
    }
}
