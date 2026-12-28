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
    pub floating_alerts: bool,
    pub standalone: bool,
    pub fdpass: bool,
    pub engine: Engine,
    pub rustinel: crate::rustinel::Locations,
}
pub fn binary(name: &str) -> PathBuf {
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
            floating_alerts: false,
            standalone: false,
            fdpass: false,
            engine: Engine::default(),
            rustinel: Default::default(),
        }
    }
}
pub const SETTINGS_FILE: &str = "settings.yaml";

pub(crate) fn read_optional(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("Cannot read {}", path.display())),
    }
}

pub(crate) fn atomic(path: &Path, raw: &str) -> Result<()> {
    use std::io::Write;
    let dir = path.parent().context("Configuration path has no parent")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(raw.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

impl Settings {
    pub fn load() -> Result<Self> {
        Self::load_from(dirs().config_dir())
    }

    fn load_from(dir: &Path) -> Result<Self> {
        let path = dir.join(SETTINGS_FILE);
        let Some(raw) = read_optional(&path)? else {
            let mut settings = Self::default();
            if let Some(socket) = crate::native::Config::discover().socket() {
                settings.socket = socket.to_owned();
            }
            return Ok(settings);
        };
        let settings: Self = serde_yaml_ng::from_str(&raw).context("Invalid settings.yaml")?;
        let engine = &settings.engine;
        anyhow::ensure!(
            engine.max_file_mb > 0
                && engine.max_scan_mb >= engine.max_file_mb
                && engine.recursion > 0,
            "Invalid settings.yaml. Engine limits must be positive and max_scan_mb must be at least max_file_mb."
        );
        Ok(settings)
    }

    pub fn save(&self) -> Result<()> {
        atomic(
            &dirs().config_dir().join(SETTINGS_FILE),
            &serde_yaml_ng::to_string(self)?,
        )
        .context("Cannot save settings")
    }
}

pub fn detected_socket() -> PathBuf {
    crate::native::Config::discover()
        .socket()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Settings::default().socket)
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

#[derive(Serialize, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Engine {
    pub detect_pua: bool,
    pub encrypted_archives: bool,
    pub encrypted_documents: bool,
    pub all_match: bool,
    pub archives: bool,
    pub official_only: bool,
    pub max_file_mb: u32,
    pub max_scan_mb: u32,
    pub recursion: u32,
}
impl Default for Engine {
    fn default() -> Self {
        Self {
            detect_pua: false,
            encrypted_archives: false,
            encrypted_documents: false,
            all_match: false,
            archives: true,
            official_only: false,
            max_file_mb: 100,
            max_scan_mb: 400,
            recursion: 17,
        }
    }
}
impl Engine {
    pub fn arguments(&self) -> Vec<String> {
        let mut args = vec![
            "--alert-exceeds-max=yes".into(),
            format!("--max-filesize={}M", self.max_file_mb),
            format!("--max-scansize={}M", self.max_scan_mb),
            format!("--max-recursion={}", self.recursion),
        ];
        for (flag, value) in [
            ("detect-pua", self.detect_pua),
            ("alert-encrypted-archive", self.encrypted_archives),
            ("alert-encrypted-doc", self.encrypted_documents),
            ("allmatch", self.all_match),
            ("scan-archive", self.archives),
            ("official-db-only", self.official_only),
        ] {
            args.push(format!("--{flag}={}", if value { "yes" } else { "no" }))
        }
        args
    }
}
