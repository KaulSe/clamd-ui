//! Rustinel discovery and managed service controls. Discovered binaries are display only.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod paths {
    pub const BIN: &str = "/opt/rustinel/rustinel";
    pub const UNIT: &str = "/etc/systemd/system/rustinel.service";
    pub const LOGS: &str = "/var/log/rustinel";
    pub const CONFIG: &str = "/etc/rustinel/config.toml";
    pub const HELPER: &str = "/usr/local/libexec/clamd-ui-rustinel";
}
#[cfg(target_os = "macos")]
mod paths {
    pub const BIN: &str = "/Library/Rustinel/Rustinel.app/Contents/MacOS/rustinel";
    pub const UNIT: &str = "/Library/LaunchDaemons/com.rustinel.agent.plist";
    pub const LOGS: &str = "/Library/Logs/Rustinel";
    pub const CONFIG: &str = "/Library/Application Support/Rustinel/config.toml";
    pub const HELPER: &str = "/Library/PrivilegedHelperTools/clamd-ui-rustinel";
}
pub use paths::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Locations {
    pub installation: Option<PathBuf>,
    pub config: Option<PathBuf>,
    pub logs: Option<PathBuf>,
}

pub struct Installation {
    pub binary: PathBuf,
    pub config: PathBuf,
    pub logs: PathBuf,
    pub alert_name: String,
    pub managed: bool,
}

impl Locations {
    pub fn discover(&self) -> Result<Installation> {
        self.resolve(
            &crate::settings::home(),
            std::env::var_os("PATH").as_deref(),
        )
    }

    fn resolve(&self, home: &Path, path: Option<&std::ffi::OsStr>) -> Result<Installation> {
        for p in [&self.installation, &self.config, &self.logs]
            .into_iter()
            .flatten()
        {
            ensure!(p.is_absolute(), "Rustinel paths must be absolute");
        }
        let standard = Path::new(BIN);
        let portable = |root: &Path| {
            let direct = root.join("rustinel");
            if direct.is_file() {
                direct
            } else {
                root.join("bin/rustinel")
            }
        };
        let binary = if let Some(root) = &self.installation {
            portable(root)
        } else if standard.is_file() {
            standard.into()
        } else {
            let home_install = portable(&home.join("rustinel"));
            std::iter::once(home_install)
                .chain(
                    path.into_iter()
                        .flat_map(std::env::split_paths)
                        .filter(|dir| dir.is_absolute())
                        .map(|dir| dir.join("rustinel")),
                )
                .find(|bin| bin.is_file())
                .unwrap_or_else(|| standard.into())
        };
        let root = self
            .installation
            .as_deref()
            .or_else(|| {
                binary.parent().map(|dir| {
                    if dir.ends_with("bin") {
                        dir.parent().unwrap_or(dir)
                    } else {
                        dir
                    }
                })
            })
            .unwrap_or(home);
        let managed = binary == standard && self == &Self::default();
        let config = self.config.clone().unwrap_or_else(|| {
            if binary == standard {
                CONFIG.into()
            } else {
                root.join("config.toml")
            }
        });
        let default_logs = if binary == standard {
            PathBuf::from(LOGS)
        } else {
            root.join("logs")
        };
        let mut alert_name = String::from("alerts.json");
        let mut logs = default_logs;
        // The managed config can be root-only. Its packaged log path is the fallback.
        if !managed {
            let read = read_local_config(&config);
            let config_values = match read {
                Ok(values) => Some(values),
                Err(e)
                    if self.config.is_none()
                        && e.downcast_ref::<std::io::Error>().is_some_and(|io| {
                            matches!(
                                io.kind(),
                                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                            )
                        }) =>
                {
                    None
                }
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!("Cannot read Rustinel config {}", config.display())
                    });
                }
            };
            if let Some(values) = config_values {
                let alerts = values.get("alerts");
                if let Some(dir) = alerts
                    .and_then(|table| table.get("directory"))
                    .and_then(|v| v.as_str())
                {
                    logs = config.parent().unwrap_or(root).join(dir);
                }
                if let Some(name) = alerts
                    .and_then(|table| table.get("filename"))
                    .and_then(|v| v.as_str())
                {
                    ensure!(
                        Path::new(name).file_name().is_some_and(|part| part == name),
                        "Rustinel alert filename must be a basename"
                    );
                    alert_name = name.into();
                }
            }
        }
        Ok(Installation {
            binary,
            config,
            logs: self.logs.clone().unwrap_or(logs),
            alert_name,
            managed,
        })
    }
}

fn read_local_config(path: &Path) -> Result<toml_edit::DocumentMut> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    ensure!(
        file.metadata()?.is_file(),
        "Rustinel config must be a regular file"
    );
    let mut raw = String::new();
    file.take(1024 * 1024 + 1).read_to_string(&mut raw)?;
    ensure!(raw.len() <= 1024 * 1024, "Rustinel config is too large");
    raw.parse()
        .map_err(|_| anyhow::anyhow!("Invalid Rustinel TOML"))
}

pub fn trusted(path: &Path, dir: bool) -> Result<()> {
    for p in path.ancestors() {
        let m = fs::symlink_metadata(p)?;
        ensure!(
            m.uid() == 0
                && m.mode() & 0o022 == 0
                && if p == path && !dir {
                    m.is_file() && m.nlink() == 1
                } else {
                    m.is_dir()
                },
            "Untrusted ownership, link or permissions on {}",
            p.display()
        );
    }
    Ok(())
}

pub fn managed() -> Result<()> {
    trusted(Path::new(BIN), false)?;
    managed_unit()
}

fn managed_unit() -> Result<()> {
    trusted(Path::new(UNIT), false)?;
    let unit = fs::read_to_string(UNIT)?;
    ensure!(matches_unit(&unit), "Custom Rustinel service definition");
    Ok(())
}

#[cfg(target_os = "macos")]
mod repair;
#[cfg(target_os = "macos")]
pub use repair::{repair_bundle, repair_needed};

fn matches_unit(unit: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        let expected = format!("ExecStart={BIN} run --config {CONFIG} --no-console");
        unit.lines()
            .filter(|l| l.starts_with("ExecStart="))
            .eq([expected.as_str()])
    }
    #[cfg(target_os = "macos")]
    {
        let expected = format!(
            "<key>ProgramArguments</key><array><string>{BIN}</string><string>run</string><string>--config</string><string>{CONFIG}</string><string>--no-console</string></array>"
        );
        unit.lines()
            .map(str::trim)
            .collect::<String>()
            .contains(&expected)
    }
}

fn execute(cmd: Command, timeout: u64) -> Result<String> {
    capture(cmd, timeout, false)
}

fn capture(mut cmd: Command, timeout: u64, diagnostics: bool) -> Result<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        stdout
            .take(1024 * 1024)
            .read_to_string(&mut out)
            .map(|_| out)
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success() || diagnostics,
                "Request denied, cancelled or failed"
            );
            let out = reader
                .join()
                .map_err(|_| anyhow::anyhow!("Process output unavailable"))??;
            return Ok(out.trim().to_owned());
        }
        if start.elapsed() > Duration::from_secs(timeout) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Request timed out. Check service state before retrying.")
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

pub fn service(verb: &str) -> Result<String> {
    managed()?;
    ensure!(
        matches!(verb, "status" | "start" | "stop" | "restart"),
        "Unsupported action"
    );
    let mut cmd = Command::new(BIN);
    cmd.current_dir("/")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .args(["service", verb]);
    execute(cmd, if verb == "status" { 6 } else { 75 })
}

/// Report only allowlisted diagnostic fields. The full report may include private paths.
pub fn health() -> Result<String> {
    managed()?;
    let mut cmd = Command::new(BIN);
    cmd.current_dir("/")
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .args(["doctor", "--json"]);
    let raw = capture(cmd, 25, true)?;
    summarize_health(&raw)
}

fn summarize_health(raw: &str) -> Result<String> {
    let data: serde_json::Value = serde_json::from_str(raw)?;
    let status = match data["status"].as_str() {
        Some("pass") => "Passed",
        Some("warn") => "Warning",
        Some("fail") => "Failed",
        _ => bail!("Unknown diagnostic report"),
    };
    let freshness = match data["telemetry_snapshot"]["state"].as_str() {
        Some("fresh") => "current",
        Some("historical") => "historical",
        Some("stale") => "stale",
        _ => "unavailable",
    };
    Ok(format!("Diagnostics: {status}  ·  Telemetry: {freshness}"))
}

fn state(s: &str) -> &'static str {
    match s {
        "running" => "Running",
        "starting" => "Starting",
        "stopping" => "Stopping",
        "stopped" => "Stopped",
        "failed" => "Failed",
        "not-installed" => "Service not installed",
        _ => "Unknown",
    }
}

#[derive(Default, Debug)]
pub struct Feed {
    pub alerts: Vec<Alert>,
    pub skipped: usize,
}
#[derive(Debug)]
pub struct Alert {
    pub time: String,
    pub rule: String,
    pub severity: String,
    pub subject: String,
}
pub(crate) fn alert(line: &[u8]) -> Option<Alert> {
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    let field = |key: &str| {
        v.get(key)?.as_str().map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(140)
                .collect::<String>()
        })
    };
    Some(Alert {
        time: field("@timestamp")?,
        rule: field("rule.name")?,
        severity: field("edr.rule.severity").unwrap_or_else(|| "Unknown".into()),
        subject: field("file.path")
            .or_else(|| field("process.name"))
            .or_else(|| field("event.action"))
            .unwrap_or_default(),
    })
}

pub fn log_name(name: &str, base: &str) -> bool {
    name == base
        || name
            .strip_prefix(base)
            .and_then(|s| s.strip_prefix('.'))
            .is_some_and(|date| {
                !date.is_empty() && date.bytes().all(|c| c.is_ascii_digit() || c == b'-')
            })
}

// Rebuild a bounded tail each refresh. No offset cache to invalidate on rotation or truncation.
fn read_feed(dir: &Path, base: &str) -> Result<Feed> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        if log_name(&e.file_name().to_string_lossy(), base) {
            paths.push(e.path());
        }
    }
    paths.sort_unstable();
    ensure!(!paths.is_empty(), "No managed alert files found");
    let mut feed = Feed::default();
    for p in paths.iter().rev().take(2) {
        let mut f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(p)?;
        let meta = f.metadata()?;
        ensure!(meta.is_file(), "Invalid alert file");
        let offset = meta.len().saturating_sub(512 * 1024);
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = Vec::new();
        f.take(512 * 1024).read_to_end(&mut buf)?;
        let mut lines = buf.split(|c| *c == b'\n');
        if offset != 0 {
            lines.next();
        }
        lines.next_back(); // partial last record
        for line in lines.rev().filter(|l| !l.is_empty()) {
            if let Some(a) = alert(line) {
                feed.alerts.push(a)
            } else {
                feed.skipped += 1
            }
            if feed.alerts.len() == 30 {
                return Ok(feed);
            }
        }
    }
    Ok(feed)
}

pub struct Snapshot {
    pub status: &'static str,
    pub detail: String,
    pub helper: bool,
    #[cfg(target_os = "macos")]
    pub ownership_repair: bool,
    pub feed: Result<Feed>,
    pub access_needed: bool,
}
impl Snapshot {
    pub fn inspect(locations: &Locations) -> Self {
        let mut s = Self {
            status: "Unknown",
            detail: String::new(),
            helper: false,
            #[cfg(target_os = "macos")]
            ownership_repair: false,
            feed: Err(anyhow::anyhow!("Alert history unavailable")),
            access_needed: false,
        };
        let install = match locations.discover() {
            Ok(install) => install,
            Err(e) => {
                s.detail = format!("{e:#}");
                return s;
            }
        };
        let binary_present = install.binary.is_file();
        s.feed = read_feed(&install.logs, &install.alert_name);
        if !install.managed {
            s.status = if binary_present || s.feed.is_ok() || install.logs.is_dir() {
                "External"
            } else {
                "Not installed"
            };
            s.detail = format!(
                "Alerts from {}/{}. Manage this agent outside ClamAV UI.",
                install.logs.display(),
                install.alert_name
            );
        } else if !binary_present {
            s.status = "Not installed";
            s.detail = "No Rustinel installation found.".into();
        } else {
            s.helper = trusted(Path::new(HELPER), false).is_ok();
            match service("status") {
                Ok(value) => s.status = state(&value),
                Err(e) => {
                    s.detail = format!("Cannot verify managed service. {e}");
                    #[cfg(target_os = "macos")]
                    if repair_needed().unwrap_or(false) {
                        s.ownership_repair = true;
                        s.detail =
                            "The managed Rustinel app has files owned by a non-root account."
                                .into();
                    }
                }
            }
        }
        s.access_needed = s.feed.as_ref().is_err_and(|e| {
            e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied)
        });
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    #[cfg(target_os = "macos")]
    RepairOwnership,
    Start,
    Stop,
    Restart,
    Access,
    Inspect,
    Health,
    Enable,
    Disable,
}
impl Action {
    pub fn verb(self) -> &'static str {
        match self {
            #[cfg(target_os = "macos")]
            Self::RepairOwnership => "repair-ownership",
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Access => "access",
            Self::Health => "health",
            Self::Inspect => "inspect",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
    pub fn request(self, revision: &str) -> Result<String> {
        #[cfg(target_os = "macos")]
        let repairing = self == Self::RepairOwnership;
        #[cfg(not(target_os = "macos"))]
        let repairing = false;
        if !repairing {
            managed()?;
        }
        trusted(Path::new(HELPER), false).context("Install the administrator helper first")?;
        #[cfg(target_os = "macos")]
        if repairing {
            ensure!(repair_needed()?, "Rustinel ownership is already correct");
            let mut probe = Command::new(HELPER);
            probe.arg("--repair-supported");
            ensure!(
                execute(probe, 5).is_ok_and(|response| response == "repair-supported"),
                "Install the updated Rustinel Controls.pkg from the ClamAV UI disk image, then retry."
            );
        }
        let arg = match self {
            Self::Access => unsafe { libc::getuid() }.to_string(),
            Self::Enable | Self::Disable => {
                ensure!(
                    revision.len() == 64 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Read settings again"
                );
                revision.to_owned()
            }
            _ => "none".to_owned(),
        };
        #[cfg(target_os = "macos")]
        let mut cmd = Command::new("/usr/bin/osascript");
        #[cfg(target_os = "macos")]
        cmd.arg("-e").arg(format!(
            r#"do shell script "{HELPER} {} {arg}" with administrator privileges"#,
            self.verb()
        ));
        #[cfg(target_os = "linux")]
        let mut cmd = Command::new("/usr/bin/pkexec");
        #[cfg(target_os = "linux")]
        cmd.args([HELPER, self.verb(), &arg]);
        let output = execute(cmd, 240)?;
        if let Some(error) = output.strip_prefix("error ") {
            bail!("{error}")
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn status_is_conservative() {
        for (input, expected) in [
            ("running", "Running"),
            ("not-installed", "Service not installed"),
            ("stopped", "Stopped"),
            ("starting", "Starting"),
            ("failed", "Failed"),
            ("not running", "Unknown"),
        ] {
            assert_eq!(state(input), expected)
        }
    }
    #[test]
    fn private_report_is_summarized() {
        let report =
            r#"{"status":"warn","telemetry_snapshot":{"state":"stale"},"private":"secret"}"#;
        assert_eq!(
            summarize_health(report).unwrap(),
            "Diagnostics: Warning  ·  Telemetry: stale"
        );
        assert!(summarize_health("{}").is_err());
    }
    #[test]
    fn invalid_unit_is_rejected() {
        assert!(!matches_unit(&format!("# {BIN} {CONFIG}")))
    }
    #[test]
    fn rotating_feed() -> Result<()> {
        let d = tempfile::tempdir()?;
        let record = r#"{"@timestamp":"now","rule.name":"test","edr.rule.severity":"high","process.name":"demo"}"#;
        let file = d.path().join("alerts.json.2026-01-01");
        fs::write(&file, format!("bad\n{record}\n{record}"))?;
        let feed = read_feed(d.path(), "alerts.json")?;
        assert_eq!((feed.alerts.len(), feed.skipped), (1, 1));
        assert_eq!(feed.alerts[0].subject, "demo");
        fs::write(
            d.path().join("alerts.json.2026-01-02"),
            format!("{record}\n").repeat(45),
        )?;
        assert_eq!(read_feed(d.path(), "alerts.json")?.alerts.len(), 30);
        fs::write(file, "")?;
        assert_eq!(read_feed(d.path(), "alerts.json")?.alerts.len(), 30);
        Ok(())
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn portable_install_resolves_relative_log_directory_and_custom_filename() -> Result<()> {
        let home = tempfile::tempdir()?;
        let root = home.path().join("rustinel");
        fs::create_dir_all(root.join("bin"))?;
        let binary = root.join("bin/rustinel");
        fs::write(&binary, "Never executed")?;
        fs::write(
            root.join("config.toml"),
            "[alerts]\ndirectory = 'out'\nfilename = 'events.ndjson'\n",
        )?;
        // Simulate selecting the folder even on a host with a managed installation.
        let locations = Locations {
            installation: Some(root.clone()),
            ..Default::default()
        };
        let found = locations.resolve(home.path(), None)?;
        assert_eq!(found.binary, binary);
        assert_eq!(found.logs, root.join("out"));
        assert_eq!(found.alert_name, "events.ndjson");
        assert!(!found.managed);
        Ok(())
    }

    #[test]
    fn custom_config_and_log_directory_take_precedence() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let config = root.join("agent.toml");
        fs::write(
            &config,
            "[alerts]\ndirectory = '/somewhere/else'\nfilename = 'events.ndjson'\n",
        )?;
        let locations = Locations {
            config: Some(config.clone()),
            logs: Some(root.join("selected")),
            ..Default::default()
        };
        let found = locations.resolve(root, Some(OsStr::new("relative/path")))?;
        assert_eq!(found.config, config);
        assert_eq!(found.logs, root.join("selected"));
        assert_eq!(found.alert_name, "events.ndjson");
        assert!(!found.managed);
        fs::write(&found.config, "[alerts]\nfilename = '../events.ndjson'\n")?;
        assert!(locations.resolve(root, None).is_err());
        Ok(())
    }
}
