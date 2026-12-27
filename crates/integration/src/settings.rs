use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub fn dirs() -> directories::ProjectDirs {
    directories::ProjectDirs::from("org", "ClamdUI", "ClamdUI").expect("user directory required")
}
pub fn home() -> PathBuf {
    directories::BaseDirs::new().unwrap().home_dir().into()
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub quick: Vec<PathBuf>,
    pub drives: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    pub socket: PathBuf,
    pub scanner: PathBuf,
    pub updater: PathBuf,
    pub notifications: bool,
    pub scan_schedule: ScanSchedule,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanSchedule {
    pub enabled: bool,
    pub hour: u8,
    pub minute: u8,
    pub weekday: Option<u8>,
    pub last_run: Option<String>,
}

impl Default for ScanSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            hour: 9,
            minute: 0,
            weekday: None,
            last_run: None,
        }
    }
}

fn binary(name: &str) -> PathBuf {
    [
        "/opt/homebrew/bin",
        "/usr/local/clamav/bin",
        "/usr/bin",
        "/usr/local/bin",
    ]
    .iter()
    .map(|d| Path::new(d).join(name))
    .find(|p| p.is_file())
    .unwrap_or(name.into())
}
impl Default for Settings {
    fn default() -> Self {
        let h = home();
        let mut quick = vec![h.join("Downloads"), h.join("Desktop"), std::env::temp_dir()];
        for d in if cfg!(target_os = "macos") {
            ["Applications", "Library/LaunchAgents"]
        } else {
            [".local/bin", ".config/autostart"]
        } {
            quick.push(h.join(d))
        }
        Self {
            quick,
            drives: default_drives(),
            excluded: vec![],
            socket: [
                "/run/clamav/clamd.ctl",
                "/tmp/clamd.sock",
                "/opt/homebrew/var/run/clamav/clamd.sock",
            ]
            .iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
            .unwrap_or("/run/clamav/clamd.ctl".into()),
            scanner: binary("clamscan"),
            updater: binary("freshclam"),
            notifications: false,
            scan_schedule: ScanSchedule::default(),
        }
    }
}
impl Settings {
    pub fn load() -> Result<Self> {
        let p = dirs().config_dir().join("settings.toml");
        if !p.exists() {
            return Ok(Self::default());
        }
        Ok(toml::from_str(&fs::read_to_string(p)?)?)
    }
    pub fn save(&self) -> Result<()> {
        let d = dirs();
        fs::create_dir_all(d.config_dir())?;
        let mut f = tempfile::NamedTempFile::new_in(d.config_dir())?;
        use std::io::Write;
        f.write_all(toml::to_string(self)?.as_bytes())?;
        f.persist(d.config_dir().join("settings.toml"))
            .context("save settings")?;
        Ok(())
    }
}

fn default_drives() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("/")];
    #[cfg(target_os = "macos")]
    if Path::new("/System/Volumes/Data").is_dir() {
        roots.push("/System/Volumes/Data".into());
    }
    #[cfg(target_os = "linux")]
    if let Ok(o) = std::process::Command::new("lsblk")
        .args(["--pairs", "--paths", "--output", "MOUNTPOINT,RM,HOTPLUG"])
        .output()
    {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            if line.contains("RM=\"0\"") && line.contains("HOTPLUG=\"0\"") {
                if let Some(p) = line
                    .strip_prefix("MOUNTPOINT=\"")
                    .and_then(|v| v.split('"').next())
                    .filter(|p| p.starts_with('/') && !p.contains('\\'))
                {
                    let path = PathBuf::from(p);
                    if !roots.contains(&path) {
                        roots.push(path)
                    }
                }
            }
        }
    }
    roots
}
