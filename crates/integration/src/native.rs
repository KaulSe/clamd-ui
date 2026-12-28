//! Read the configuration reported by ClamAV without modifying system files.
use crate::settings::{Settings, binary};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Default)]
pub struct Config {
    pub directory: Option<PathBuf>,
    pub daemon: BTreeMap<String, String>,
    pub fresh: BTreeMap<String, String>,
    pub error: Option<String>,
}

impl Config {
    pub fn discover() -> Self {
        match Command::new(binary("clamconf")).env("LC_ALL", "C").output() {
            Ok(output) => Self::parse(&String::from_utf8_lossy(&output.stdout)),
            Err(error) => Self {
                error: Some(format!("Cannot run clamconf · {error}")),
                ..Self::default()
            },
        }
    }

    fn parse(raw: &str) -> Self {
        let mut config = Self::default();
        let mut section = "";
        for line in raw.lines() {
            if let Some(dir) = line.strip_prefix("Checking configuration files in ") {
                config.directory = Some(PathBuf::from(dir.trim()));
            } else if let Some(file) = line.strip_prefix("Config file: ") {
                section = file.trim();
            } else {
                let allowed = match section {
                    "clamd.conf" => &mut config.daemon,
                    "freshclam.conf" => &mut config.fresh,
                    _ => continue,
                };
                let Some((key, value)) = line
                    .split_once(" = ")
                    .or_else(|| line.strip_suffix(" disabled").map(|key| (key, "no")))
                else {
                    continue;
                };
                // Do not retain proxy credentials or unrelated system information.
                if matches!(
                    key,
                    "LocalSocket"
                        | "DatabaseDirectory"
                        | "MaxFileSize"
                        | "MaxScanSize"
                        | "MaxRecursion"
                        | "MaxThreads"
                        | "AlertExceedsMax"
                        | "NotifyClamd"
                        | "Checks"
                        | "SelfCheck"
                        | "ExcludePath"
                        | "DetectPUA"
                        | "AlertEncrypted"
                        | "AlertEncryptedArchive"
                        | "AlertEncryptedDoc"
                        | "ScanArchive"
                        | "OfficialDatabaseOnly"
                ) || key.starts_with("OnAccess")
                {
                    let value = value.trim_matches('"').replace("\", \"", ", ");
                    allowed.insert(key.to_owned(), value);
                }
            }
        }
        if config.daemon.is_empty() || config.fresh.is_empty() {
            config.error = Some(
                "clamconf could not read all service settings. Check clamd.conf and freshclam.conf.".into(),
            );
        }
        config
    }

    pub fn socket(&self) -> Option<&Path> {
        self.daemon
            .get("LocalSocket")
            .map(Path::new)
            .filter(|p| p.is_absolute())
    }

    pub fn database(&self) -> Option<&Path> {
        self.daemon
            .get("DatabaseDirectory")
            .or_else(|| self.fresh.get("DatabaseDirectory"))
            .map(Path::new)
            .filter(|p| p.is_absolute())
    }

    pub fn daemon_for(&self, socket: &Path) -> bool {
        self.socket().is_some_and(|p| {
            p == socket
                || p.canonicalize()
                    .is_ok_and(|a| socket.canonicalize().is_ok_and(|b| a == b))
        })
    }
}

pub fn updater_running() -> Result<bool> {
    let status = Command::new("pgrep")
        .args(["-x", "freshclam"])
        .output()?
        .status;
    ensure!(
        matches!(status.code(), Some(0 | 1)),
        "Cannot determine FreshClam status"
    );
    Ok(status.success())
}

#[derive(Default)]
pub struct Report {
    pub config: Config,
    pub updater: String,
    pub active: Option<String>,
    pub disk: Option<String>,
    pub files: Vec<(String, String)>,
}

pub fn disk_version(s: &Settings) -> Option<String> {
    Command::new(&s.scanner)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}
impl Report {
    pub fn inspect(s: &Settings, verify: bool) -> Self {
        let config = Config::discover();
        let updater = match updater_running() {
            Ok(true) => "Running".into(),
            Ok(false) => "Idle".into(),
            Err(_) => "Unknown".into(),
        };
        let mut files = Vec::new();
        if verify && let Some(dir) = config.database() {
            match std::fs::read_dir(dir) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if matches!(
                            path.extension().and_then(|e| e.to_str()),
                            Some("cld" | "cvd" | "cud")
                        ) && entry.file_type().is_ok_and(|t| t.is_file())
                        {
                            files.push((
                                entry.file_name().to_string_lossy().into_owned(),
                                info(&path).unwrap_or_else(|e| format!("{e:#}")),
                            ));
                        }
                    }
                }
                Err(e) => files.push(("Database directory".into(), e.to_string())),
            }
            files.sort();
            if files.is_empty() {
                files.push((
                    "Database directory".into(),
                    "No signature archives found".into(),
                ))
            }
        }
        Self {
            config,
            updater,
            active: crate::scan::daemon_version(s),
            disk: disk_version(s),
            files,
        }
    }
}
fn info(path: &Path) -> Result<String> {
    let output = Command::new(binary("sigtool"))
        .arg("--info")
        .arg(path)
        .env("LC_ALL", "C")
        .output()
        .context("Cannot start sigtool")?;
    let text = String::from_utf8_lossy(&output.stdout);
    ensure!(
        output.status.success(),
        "sigtool could not verify this archive"
    );
    let details = text
        .lines()
        .filter(|line| {
            [
                "Build time:",
                "Version:",
                "Signatures:",
                "Functionality level:",
                "Verification ",
            ]
            .iter()
            .any(|key| line.starts_with(key))
        })
        .collect::<Vec<_>>()
        .join(" · ");
    ensure!(!details.is_empty(), "No archive metadata reported");
    Ok(details)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires clamconf, sigtool and installed ClamAV signatures"]
    fn inspect_installed_signatures() {
        let report = Report::inspect(&Settings::default(), true);
        assert!(report.disk.is_some());
        assert!(
            report
                .files
                .iter()
                .any(|(name, info)| name.starts_with("daily.")
                    && info.contains("Signatures:")
                    && info.contains("Verification OK")),
            "{:?}",
            report.files
        );
    }

    #[test]
    fn config_sections_are_independent() {
        let c = Config::parse(
            "Checking configuration files in /etc/clamav\nConfig file: clamd.conf\nLocalSocket = \"/run/clamd.sock\"\nAlertExceedsMax disabled\nDatabaseDirectory = \"/one\"\nConfig file: freshclam.conf\nDatabaseDirectory = \"/two\"\nChecks = \"12\"\nHTTPProxyPassword = \"unused\"\n",
        );
        assert_eq!(c.socket(), Some(Path::new("/run/clamd.sock")));
        assert_eq!(c.daemon["AlertExceedsMax"], "no");
        assert_eq!(c.fresh["Checks"], "12");
        assert_eq!(c.database(), Some(Path::new("/one")));
        assert!(!c.fresh.contains_key("HTTPProxyPassword"));
    }
}
