//! Linux on-access scanning is owned by the system ClamOnAcc service.
use super::*;
use clamd_integration::{native::Config, schedules::expand};
use std::{path::Path, process::Command};

const UNITS: [&str; 2] = ["clamav-clamonacc.service", "clamonacc.service"];

#[derive(Default)]
pub(super) struct OnAccess {
    report: Option<Report>,
    pending: Option<mpsc::Receiver<Report>>,
    checked: Option<Instant>,
}

struct Report {
    config: Config,
    service: Result<Service, String>,
}

struct Service {
    unit: &'static str,
    state: String,
}

impl Service {
    fn inspect() -> Result<Self, String> {
        Self::find(|unit| systemctl(&["show", "--property=LoadState,ActiveState", unit]))
    }

    fn find(show: impl Fn(&str) -> Result<String, String>) -> Result<Self, String> {
        let mut failure = None;
        for unit in UNITS {
            let properties = match show(unit) {
                Ok(properties) => properties,
                Err(error) => {
                    failure = Some(error);
                    continue;
                }
            };
            if properties.lines().any(|line| line == "LoadState=loaded") {
                let state = properties
                    .lines()
                    .find_map(|line| line.strip_prefix("ActiveState="))
                    .ok_or("Missing systemd service state")?;
                return Ok(Self {
                    unit,
                    state: state.into(),
                });
            }
        }
        Err(failure.unwrap_or_else(|| {
            "No loaded ClamOnAcc unit found. Check the service supplied by your distribution."
                .into()
        }))
    }
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .args(["--system", "--no-pager"])
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run systemctl. {e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("systemctl failed. {}", detail.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Clone, Copy)]
enum Change {
    Start,
    Stop,
}

impl Change {
    fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
        }
    }
}

impl OnAccess {
    fn refresh(&mut self, change: Option<(Change, &'static str)>) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            // Let the system manager and its authorization agent handle privileges.
            let service = match change {
                Some((action, unit)) => {
                    systemctl(&["--no-block", action.verb(), unit]).and_then(|_| Service::inspect())
                }
                None => Service::inspect(),
            };
            let _ = tx.send(Report {
                config: Config::discover(),
                service,
            });
        });
    }
}

fn directive(path: &Path) -> Result<String, &'static str> {
    let name = path.to_str().ok_or("Choose a folder with a UTF-8 path.")?;
    if !path.is_absolute()
        || path.parent().is_none()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || name.contains(['"', '#', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(
            "Choose an absolute folder below the filesystem root without quotes, backslashes, # or control characters.",
        );
    }
    Ok(format!("OnAccessIncludePath \"{name}\""))
}

fn copy_path(path: &Path, desktop: &mut Desktop, cx: &mut Context<Desktop>) {
    desktop.notice = match directive(path) {
        Ok(line) => {
            cx.write_to_clipboard(ClipboardItem::new_string(line));
            "Copied a clamd.conf directive. Review it before applying it to the service.".into()
        }
        Err(message) => message.into(),
    };
    cx.notify();
}

impl Desktop {
    pub(super) fn poll_on_access(&mut self) -> bool {
        let access = &mut self.on_access;
        if let Some(rx) = &access.pending {
            match rx.try_recv() {
                Ok(report) => access.report = Some(report),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.notice = "Could not read the ClamOnAcc service status.".into();
                }
            }
            access.checked = Some(Instant::now());
            access.pending = None;
            return true;
        }
        if self.page == "Protection"
            && !self.quitting
            && access
                .checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            access.refresh(None);
            return true;
        }
        false
    }

    pub(super) fn on_access_page(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let mut service = t.panel().p_4().gap_2().child(
            row()
                .justify_between()
                .child(heading(17.).child("ClamOnAcc"))
                .child(
                    t.button(
                        "Refresh",
                        cx.listener(|s, _, _, cx| {
                            s.on_access.refresh(None);
                            cx.notify();
                        }),
                    )
                    .when(self.on_access.pending.is_some(), |b| b.kind(Kind::Loading)),
                ),
        );
        let Some(report) = &self.on_access.report else {
            return column().child(service.child(t.detail().child("Checking the system service…")));
        };
        let config = &report.config;
        match &report.service {
            Ok(status) => {
                let unit = status.unit;
                let active = status.state == "active";
                let mut controls = row()
                    .flex_wrap()
                    .child(t.status(
                        status.state.clone(),
                        if active { t.success } else { t.muted },
                    ))
                    .child(t.detail().child(unit));
                if matches!(status.state.as_str(), "active" | "inactive" | "failed")
                    && self.on_access.pending.is_none()
                {
                    let change = if active { Change::Stop } else { Change::Start };
                    let message = if active {
                        format!(
                            "Stop {unit}? This pauses on-access scanning system-wide until the service starts again."
                        )
                    } else {
                        format!(
                            "Start {unit} with the system ClamAV configuration? Linux may request authorization."
                        )
                    };
                    let button = t
                        .button(
                            if active {
                                "Stop service"
                            } else {
                                "Start service"
                            },
                            cx.listener(move |s, _, _, cx| {
                                if confirm(&message) {
                                    s.on_access.refresh(Some((change, unit)));
                                    cx.notify();
                                }
                            }),
                        )
                        .kind(if active { Kind::Danger } else { Kind::Primary });
                    controls = controls.child(button);
                }
                let help = "The system service runs independently of the desktop app. Start and stop leave boot preferences unchanged.";
                service = service.child(controls).child(t.detail().child(help));
            }
            Err(error) => {
                service = service.child(t.detail().text_color(t.warning).child(error.clone()))
            }
        }
        let mut settings_panel = t
            .panel()
            .p_4()
            .gap_2()
            .child(heading(17.).child("System configuration"));
        if let Some(dir) = &config.directory {
            settings_panel = settings_panel.child(
                t.detail()
                    .child(dir.join("clamd.conf").display().to_string()),
            );
        }
        if let Some(error) = &config.error {
            settings_panel =
                settings_panel.child(t.detail().text_color(t.warning).child(error.clone()));
        }
        for (key, label) in [
            ("OnAccessPrevention", "Configured mode"),
            ("OnAccessIncludePath", "Included paths"),
            ("OnAccessMountPath", "Mount points"),
            ("OnAccessExcludePath", "Excluded paths"),
            ("OnAccessExcludeUname", "Excluded users"),
            ("OnAccessExcludeUID", "Excluded user IDs"),
            ("OnAccessMaxFileSize", "Maximum bytes per file"),
        ] {
            if let Some(value) = config.daemon.get(key) {
                let value = match (key, value.as_str()) {
                    ("OnAccessPrevention", "no") => "Notify only",
                    ("OnAccessPrevention", "yes") => "Prevention",
                    (_, "no") => "None",
                    _ => value.as_str(),
                };
                settings_panel = settings_panel.child(
                    row()
                        .items_start()
                        .child(heading(14.).child(label))
                        .child(t.detail().flex_1().text_right().child(value.to_owned())),
                );
            }
        }
        let requirements = "ClamOnAcc needs Linux fanotify and a running clamd. Exclude the daemon account with OnAccessExcludeUname or OnAccessExcludeUID to prevent repeated scans. Prevention can slow access to busy folders.";
        settings_panel = settings_panel
            .child(t.rule())
            .child(t.detail().child(requirements));
        let copy = t.button(
            "Choose folder…",
            cx.listener(|s, _, _, cx| {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    copy_path(&path, s, cx);
                }
            }),
        );
        let instructions = "Choose a folder or copy a development folder from scans.yaml. Add the copied line to the service’s clamd.conf, then restart clamd and ClamOnAcc to apply it.";
        let mut folders = t
            .panel()
            .p_4()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(heading(17.).child("Watch folders"))
                    .child(copy),
            )
            .child(t.detail().child(instructions));
        if let Some(store) = &self.schedules.store {
            for (index, root) in store.config.discovery.roots.iter().enumerate() {
                let path = expand(root);
                folders = folders.child(
                    row()
                        .id(("on-access-root", index))
                        .child(t.detail().flex_1().child(path.display().to_string()))
                        .child(t.button(
                            "Copy directive",
                            cx.listener(move |s, _, _, cx| {
                                copy_path(&path, s, cx);
                            }),
                        )),
                );
            }
        }
        column()
            .gap_3()
            .child(service)
            .child(settings_panel)
            .child(folders)
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, Service, directive};
    #[test]
    fn checks_alternate_unit_when_first_is_missing() {
        let status = Service::find(|unit| match unit {
            "clamonacc.service" => Ok("LoadState=loaded\nActiveState=active".into()),
            _ => Err("Unit missing".into()),
        })
        .unwrap();
        assert_eq!(status.unit, "clamonacc.service");
        assert_eq!(status.state, "active");
        assert!(Service::find(|_| Ok("LoadState=not-found\nActiveState=inactive".into())).is_err());
    }

    #[test]
    fn copied_directive_quotes_one_absolute_folder() {
        assert_eq!(
            directive(Path::new("/work/my projects")),
            Ok("OnAccessIncludePath \"/work/my projects\"".into())
        );
        for path in [
            "/",
            "/tmp/..",
            "relative",
            "/folder\nExample yes",
            "/folder\"",
        ] {
            assert!(directive(Path::new(path)).is_err());
        }
    }
}
