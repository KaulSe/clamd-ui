use super::*;
use clamd_integration::rustinel::{Action, HELPER, Locations, Snapshot};

struct Update {
    snapshot: Snapshot,
    result: Option<anyhow::Result<String>>,
}
#[derive(Default)]
pub(super) struct Monitor {
    snapshot: Option<Snapshot>,
    pending: Option<mpsc::Receiver<Update>>,
    checked: Option<Instant>,
    message: String,
    mode: Option<Mode>,
    action: bool,
    failed: bool,
    diagnostics: Option<(String, Instant)>,
}
struct Mode {
    label: &'static str,
    automatic: bool,
    restart: bool,
    revision: String,
}
impl Mode {
    fn parse(text: &str) -> Option<Self> {
        let fields: Vec<_> = text.split_whitespace().collect();
        let ["mode", mode, reload, revision] = fields.as_slice() else {
            return None;
        };
        let label = match *mode {
            "off" => "Off",
            "dry-run" => "Dry run",
            "automatic" => "Automatic",
            _ => return None,
        };
        if revision.len() != 64 || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            label,
            automatic: *mode == "automatic",
            restart: *reload == "restart",
            revision: revision.to_string(),
        })
    }
}

impl Monitor {
    pub(super) fn status(&self, t: Palette) -> (&'static str, Rgba) {
        let status = self.snapshot.as_ref().map_or(
            if self.message.is_empty() {
                "Checking…"
            } else {
                "Unknown"
            },
            |s| s.status,
        );
        (
            status,
            match status {
                "Running" => t.success,
                "Failed" => t.danger,
                "Unknown" | "Stopped" => t.warning,
                _ => t.muted,
            },
        )
    }

    pub(super) fn invalidate(&mut self) {
        self.checked = None
    }
    fn start(&mut self, action: Option<Action>, locations: &Locations) {
        if (action.is_some() && self.snapshot.as_ref().is_none_or(|s| !s.helper))
            || self.action
            || (action.is_none() && self.pending.is_some())
        {
            return;
        }
        // Dropping an outstanding read receiver prevents stale status replacing a newer action.
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.action = action.is_some();
        if self.action {
            self.message.clear();
            self.failed = false;
            if !matches!(action, Some(Action::Inspect)) {
                self.diagnostics = None;
            }
        }
        let revision = self
            .mode
            .as_ref()
            .map(|m| m.revision.clone())
            .unwrap_or_default();
        let locations = locations.clone();
        std::thread::spawn(move || {
            let result = action.map(|a| a.request(&revision));
            let _ = tx.send(Update {
                snapshot: Snapshot::inspect(&locations),
                result,
            });
        });
    }
}

#[derive(Clone, Copy)]
enum RustinelPath {
    Installation,
    Config,
    Logs,
}

impl RustinelPath {
    fn path(self, locations: &mut Locations) -> &mut Option<PathBuf> {
        match self {
            Self::Installation => &mut locations.installation,
            Self::Config => &mut locations.config,
            Self::Logs => &mut locations.logs,
        }
    }
}

impl Desktop {
    pub(super) fn rustinel_paths(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let config = &self.settings.rustinel;
        let mut panel = t.panel().p_4().gap_3()
            .child(heading(17.).child("Rustinel locations"))
            .child(t.detail().child("Harbor detects Rustinel automatically. Custom locations let you read alerts from a separate installation. Service controls require the default managed installation."));
        for (field, label, value, folder) in [
            (
                RustinelPath::Installation,
                "Installation folder",
                &config.installation,
                true,
            ),
            (RustinelPath::Config, "Config file", &config.config, false),
            (RustinelPath::Logs, "Alert directory", &config.logs, true),
        ] {
            let mut line = row().id(label).flex_wrap().child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(heading(14.).child(label))
                    .child(
                        t.detail().whitespace_normal().child(
                            value
                                .as_ref()
                                .map_or_else(|| "Automatic".into(), |p| p.display().to_string()),
                        ),
                    ),
            );
            if !self.rustinel.action {
                line = line.child(t.button(
                    "Choose…",
                    cx.listener(move |s, _, _, cx| {
                        let dialog = rfd::FileDialog::new().set_title(label);
                        let path = if folder {
                            dialog.pick_folder()
                        } else {
                            dialog.pick_file()
                        };
                        if let Some(path) = path {
                            let mut locations = s.settings.rustinel.clone();
                            *field.path(&mut locations) = Some(path);
                            s.set_rustinel_locations(locations);
                            cx.notify();
                        }
                    }),
                ));
                if value.is_some() {
                    line = line.child(t.button(
                        "Use default",
                        cx.listener(move |s, _, _, cx| {
                            let mut locations = s.settings.rustinel.clone();
                            *field.path(&mut locations) = None;
                            s.set_rustinel_locations(locations);
                            cx.notify();
                        }),
                    ));
                }
            }
            panel = panel.child(t.rule()).child(line);
        }
        panel.child(row().child(t.button(
            "View monitoring",
            cx.listener(|s, _, _, cx| {
                s.navigate("Rustinel");
                cx.notify()
            }),
        )))
    }

    fn set_rustinel_locations(&mut self, locations: Locations) {
        if self.rustinel.action {
            return;
        }
        let mut updated = self.settings.clone();
        updated.rustinel = locations;
        match updated.save() {
            Ok(()) => {
                self.settings = updated;
                self.rustinel = Monitor::default();
                self.center.refresh_feed();
                self.notice = "Rustinel locations saved".into();
            }
            Err(e) => self.notice = e.to_string(),
        }
    }

    pub(super) fn poll_rustinel(&mut self) -> bool {
        let m = &mut self.rustinel;
        if let Some(rx) = &m.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => {
                    m.failed = true;
                    m.diagnostics = None;
                    m.snapshot = None;
                    m.mode = None;
                    m.message = "Refresh failed. Retry to check the service.".into()
                }
                Ok(u) => {
                    if m.snapshot
                        .as_ref()
                        .is_none_or(|prev| prev.status != u.snapshot.status)
                    {
                        m.diagnostics = None;
                        m.message.clear();
                        m.failed = false;
                    }
                    if let Some(result) = u.result {
                        m.failed = result.is_err();
                        m.message = match result {
                            Ok(text) => {
                                if text.starts_with("Diagnostics:") {
                                    m.diagnostics = Some((text, Instant::now()));
                                    String::new()
                                } else if let Some(mode) = Mode::parse(&text) {
                                    m.mode = Some(mode);
                                    String::new()
                                } else {
                                    text
                                }
                            }
                            Err(e) => {
                                m.mode = None;
                                format!("{e:#}")
                            }
                        };
                    }
                    if !u.snapshot.helper
                        || !matches!(u.snapshot.status, "Running" | "Stopped" | "Failed")
                    {
                        m.mode = None;
                        m.diagnostics = None;
                    }
                    m.snapshot = Some(u.snapshot);
                }
            }
            m.pending = None;
            m.checked = Some(Instant::now());
            m.action = false;
            return true;
        }
        if matches!(self.page, "Overview" | "Protection" | "Rustinel")
            && !self.quitting
            && m.checked.is_none_or(|t| {
                t.elapsed() >= Duration::from_secs(if self.page == "Rustinel" { 4 } else { 15 })
            })
        {
            m.start(None, &self.settings.rustinel);
            return true;
        }
        false
    }

    pub(super) fn protection_page(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let m = &self.rustinel;
        let mut page = column().gap_3();
        if self.page == "Protection" {
            let (engine, summary) = self.signature_summary();
            let (status, color) = m.status(t);
            let info = match &m.snapshot {
                Some(r) if r.status == "Not installed" => {
                    "Set up optional monitoring with Rustinel"
                }
                Some(r) if r.status == "External" => "Rustinel · Managed separately",
                Some(r) if r.access_needed => "Rustinel · Alert access required",
                Some(r) if r.feed.is_err() => "Rustinel · Alerts unavailable",
                Some(_) => "Rustinel · Process and network activity",
                None => "Rustinel service",
            };
            let mode = self.engine_mode();
            let files = t
                .panel()
                .overflow_hidden()
                .child(self.detail_link(
                    t,
                    cx,
                    "Engine",
                    "File scanner",
                    engine.to_owned(),
                    Some((
                        if mode.starts_with("Daemon unreachable") {
                            "Fallback"
                        } else {
                            mode
                        },
                        if mode == "Scanner unavailable" || mode.starts_with("Daemon unreachable") {
                            t.warning
                        } else {
                            t.muted
                        },
                    )),
                ))
                .child(t.rule())
                .child(self.detail_link(
                    t,
                    cx,
                    "Database",
                    "Signatures",
                    self.database.timestamp(),
                    Some((
                        summary,
                        if summary == "Up to date" {
                            t.success
                        } else {
                            t.warning
                        },
                    )),
                ))
                .child(t.rule())
                .child(self.detail_link(
                    t,
                    cx,
                    "Scheduled Scans",
                    "Scheduled scans",
                    self.schedules.next_run(),
                    None,
                ));
            page = page
                .child(heading(17.).child("File protection"))
                .child(files)
                .child(heading(17.).mt_2().child("Live monitoring"))
                .child(t.panel().overflow_hidden().child(self.detail_link(
                    t,
                    cx,
                    "Rustinel",
                    "Endpoint monitoring",
                    info.into(),
                    Some((status, color)),
                )));
            #[cfg(any(target_os = "linux", test))]
            {
                page = page.child(self.on_access_page(t, cx));
            }
            return page;
        }
        let (status, color) = m.status(t);
        let locations = || {
            t.button(
                "Configure locations",
                cx.listener(|s, _, _, cx| {
                    s.open_settings("Rustinel");
                    cx.notify()
                }),
            )
        };
        let refresh = t
            .button(
                "Refresh",
                cx.listener(|s, _, _, cx| {
                    s.rustinel.start(None, &s.settings.rustinel);
                    cx.notify()
                }),
            )
            .when(m.pending.is_some(), |b| b.kind(Kind::Loading));
        let header = row()
            .flex_wrap()
            .gap_2()
            .child(icon("Rustinel", 21., t.emphasis))
            .child(heading(17.).child("Rustinel service"))
            .child(t.status(status, color))
            .child(div().flex_1())
            .child(
                row()
                    .gap_2()
                    .when(status != "Not installed", |d| d.child(locations()))
                    .child(refresh),
            );
        let mut service = t.panel().p_4().gap_3().child(header);
        let action = |a: Action, label: &'static str, prompt: &'static str| {
            t.button(
                label,
                cx.listener(move |s, _, _, cx| {
                    if confirm(prompt) {
                        s.rustinel.start(Some(a), &s.settings.rustinel);
                    }
                    cx.notify();
                }),
            )
        };
        if let Some(r) = &m.snapshot {
            if r.status == "Not installed" {
                service=service.child(t.detail().child("Rustinel can monitor process and network activity alongside ClamAV scans. ClamAV works independently."))
                    .child(t.rule())
                    .child(heading(15.).child("Set up Rustinel"))
                    .child(t.detail().child("Install the managed service separately, then refresh this page. For an existing installation, choose its folder or alert directory."));
                if self.settings.rustinel.installation.is_some()
                    || self.settings.rustinel.logs.is_some()
                    || self.settings.rustinel.config.is_some()
                {
                    service = service.child(
                        t.detail()
                            .text_color(t.warning)
                            .child("No installation found at the configured locations."),
                    );
                }
                #[cfg(target_os = "macos")]
                {
                    service=service.child(t.detail().child("On macOS, grant Full Disk Access to the signed Rustinel app in System Settings."));
                }
                service = service.child(
                    row()
                        .flex_wrap()
                        .child(
                            t.button("Installation guide", |_, _, cx| {
                                cx.open_url("https://docs.rustinel.io/operations/")
                            })
                            .kind(Kind::Primary),
                        )
                        .child(locations()),
                );
                return page.child(service);
            } else {
                if !r.detail.is_empty() {
                    service = service.child(t.detail().child(r.detail.clone()));
                }
                if r.status == "Service not installed" {
                    service = service.child(t.detail().text_color(t.warning).child(
                        "The Rustinel binary is present, but the managed service is missing.",
                    ));
                }

                if let Some((details, when)) = &m.diagnostics {
                    service = service.child(t.detail().child(format!(
                        "{details}  ·  Checked {}s ago",
                        when.elapsed().as_secs()
                    )));
                } else if r.status != "External" {
                    service =
                        service.child(t.detail().child("Sensor health has not been verified."));
                }
                if !m.message.is_empty() {
                    service = service.child(
                        t.detail()
                            .when(m.failed, |d| d.text_color(t.danger))
                            .child(m.message.clone()),
                    )
                }
                if m.action {
                    service = service.child(
                        t.detail()
                            .child("Waiting for authorization or service confirmation…"),
                    )
                } else if !r.helper && !matches!(r.status, "External" | "Service not installed") {
                    let hint = if cfg!(target_os = "macos") {
                        "install Rustinel Controls.pkg from the ClamAV UI disk image."
                    } else {
                        "install the libexec helper from the Linux archive and enable polkit."
                    };
                    service = service.child(t.detail().child(format!(
                        "For administrator controls, {hint} Helper path · {HELPER}"
                    )));
                }
                #[cfg(target_os = "macos")]
                if r.ownership_repair && !m.action && r.helper {
                    let prompt = "Repair ownership of the signed Rustinel app using macOS Installer? Administrator approval is required. Review Full Disk Access after the repair.";
                    service = service
                        .child(t.detail().child(
                            "Repair the signed app’s ownership to enable service controls.",
                        ));
                    service = service.child(
                        row().child(
                            action(Action::RepairOwnership, "Repair ownership…", prompt)
                                .kind(Kind::Primary),
                        ),
                    );
                }
                if !m.action && r.helper && matches!(r.status, "Running" | "Stopped" | "Failed") {
                    let prompt = "Run Rustinel diagnostics with administrator approval? Only the result and telemetry freshness are displayed.";
                    let mut buttons = row().gap_2().flex_wrap().child(action(
                        Action::Health,
                        "Check health",
                        prompt,
                    ));
                    if r.status == "Running" {
                        let restart = "Restart Rustinel? Monitoring will pause briefly.";
                        let stop =
                            "Stop Rustinel monitoring system-wide until the service starts again?";
                        buttons = buttons
                            .child(action(Action::Restart, "Restart", restart))
                            .child(action(Action::Stop, "Stop", stop).kind(Kind::Danger));
                    } else {
                        buttons = buttons.child(
                            action(
                                Action::Start,
                                "Start",
                                "Start the Rustinel service with its existing settings?",
                            )
                            .kind(Kind::Primary),
                        )
                    }
                    service = service.child(buttons);
                }
            }
        } else {
            service = service.child(t.detail().child(if m.message.is_empty() {
                "Checking the local service…".to_owned()
            } else {
                m.message.clone()
            }))
        }
        page = page.child(service);
        let Some(r) = &m.snapshot else { return page };
        let can_request =
            r.helper && !m.action && matches!(r.status, "Running" | "Stopped" | "Failed");
        let mut response = column()
            .flex_1()
            .gap_2()
            .child(heading(17.).child("Automatic response"));
        let mut policy = row().p_4();
        if let Some(mode) = &m.mode {
            let mut line = row().flex_wrap().child(t.detail().child(format!(
                "Last read: {}  ·  Live state unconfirmed",
                mode.label
            )));
            if can_request {
                let control = if mode.automatic {
                    action(
                        Action::Disable,
                        "Automatic response",
                        "Switch to dry run and continue monitoring without terminating processes?",
                    )
                } else {
                    let prompt = "Allow Rustinel to terminate processes after detection? A false positive can close a legitimate process and lose unsaved work. Existing thresholds and exclusions will apply.";
                    action(Action::Enable, "Automatic response", prompt)
                };
                line = line.child(control.kind(Kind::Switch(mode.automatic)));
            }
            response = response.child(line);
            if mode.restart {
                response = response.child(
                    t.detail()
                        .child("Live reload is disabled. Restart after changing settings."),
                )
            }
        } else {
            let hint = "Read the saved policy to see whether Rustinel can stop detected processes.";
            response = response.child(t.detail().child(hint));
        }
        if can_request {
            let prompt = "Read Rustinel’s response settings with administrator approval? This does not change them.";
            policy = policy
                .child(response)
                .child(action(Action::Inspect, "Read settings", prompt));
        } else {
            policy = policy.child(response);
        }
        let show_response = matches!(r.status, "Running" | "Stopped" | "Failed") && r.helper;
        let mut alerts =
            t.panel()
                .p_4()
                .gap_3()
                .child(
                    row()
                        .justify_between()
                        .child(heading(17.).child("Recent alerts"))
                        .child(t.button(
                            "View findings",
                            cx.listener(|s, _, _, cx| {
                                s.center.rustinel_history();
                                s.page = "Notifications";
                                cx.notify()
                            }),
                        )),
                )
                .child(t.detail().child(
                    "These entries come from local logs. New alerts also appear in Findings.",
                ));
        match &r.feed {
            Err(_) if r.access_needed => {
                alerts =
                    alerts.child(t.detail().child(
                        "Access required. Rustinel keeps its local alerts private by default.",
                    ));
                if can_request {
                    let prompt = "Grant your account continuing read access to Rustinel operational and alert logs? This creates a dedicated local group and briefly stops and restarts a running service. You may need to sign in again.";
                    let button =
                        action(Action::Access, "Enable Alert Access", prompt).kind(Kind::Primary);
                    alerts = alerts.child(row().child(button));
                }
            }
            Err(e) => {
                alerts = alerts.child(
                    t.detail()
                        .text_color(t.warning)
                        .child(format!("Cannot read alerts · {e}")),
                )
            }
            Ok(feed) => {
                if feed.skipped > 0 {
                    alerts = alerts.child(
                        t.detail()
                            .text_color(t.warning)
                            .child(format!("Skipped {} unreadable records.", feed.skipped)),
                    )
                }
                if feed.alerts.is_empty() {
                    alerts = alerts.child(
                        t.detail()
                            .child("No complete alerts in the latest log entries."),
                    )
                }
                for a in &feed.alerts {
                    let color = match a.severity.to_ascii_lowercase().as_str() {
                        "high" | "critical" => t.danger,
                        "medium" => t.warning,
                        _ => t.muted,
                    };
                    alerts = alerts.child(t.rule()).child(
                        column()
                            .gap_1()
                            .child(
                                row()
                                    .flex_wrap()
                                    .child(t.status(a.severity.clone(), color))
                                    .child(heading(14.).flex_1().child(a.rule.clone())),
                            )
                            .child(t.detail().child(local_timestamp(&a.time)))
                            .child(t.detail().child(a.subject.clone())),
                    );
                }
            }
        }
        page.when(show_response, |d| d.child(t.panel().child(policy)))
            .child(alerts)
    }
}

#[cfg(test)]
mod tests {
    use super::Mode;
    #[test]
    fn mode_is_never_assumed() {
        let rev = "a".repeat(64);
        assert!(
            Mode::parse(&format!("mode automatic restart {rev}"))
                .unwrap()
                .restart
        );
        assert!(
            !Mode::parse(&format!("mode dry-run reload {rev}"))
                .unwrap()
                .automatic
        );
        assert!(Mode::parse("mode automatic reload bad").is_none());
        assert!(Mode::parse(&format!("mode unknown reload {rev}")).is_none());
    }
}
