//! One-shot administrator tool. Installed separately, never setuid.
//! Only fixed operations on a verified managed installation are accepted.
use anyhow::{Context, Result, bail, ensure};
use clamd_integration::rustinel::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use toml_edit::{DocumentMut, Item, Table, value};

fn revision(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn flag(doc: &DocumentMut, section: &str, key: &str, default: bool) -> Result<bool> {
    match doc.get(section).and_then(|v| v.get(key)) {
        Some(v) => v.as_bool().context("Unsupported boolean setting"),
        None => Ok(default),
    }
}
fn section<'a>(doc: &'a mut DocumentMut, key: &str) -> Result<&'a mut Table> {
    doc.entry(key)
        .or_insert(Item::Table(Table::new()))
        .as_table_mut()
        .context("Unsupported inline configuration")
}
fn change_response(doc: &mut DocumentMut, enable: bool) -> Result<()> {
    let table = section(doc, "response")?;
    for key in ["enabled", "prevention_enabled"] {
        if !enable && key == "enabled" {
            continue;
        }
        let mut next = toml_edit::Value::from(enable);
        if let Some(old) = table.get(key) {
            *next.decor_mut() = old
                .as_value()
                .context("Invalid response flag")?
                .decor()
                .clone();
        }
        table[key] = Item::Value(next);
    }
    Ok(())
}

fn read_config() -> Result<String> {
    let path = Path::new(CONFIG);
    trusted(path, false)?;
    let m = fs::metadata(path)?;
    ensure!(
        m.mode() & 0o007 == 0 && m.len() < 4 * 1024 * 1024,
        "Expected private managed configuration"
    );
    Ok(fs::read_to_string(path)?)
}
fn save(old: &str, new: &str, gid: u32, mode: u32) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(Path::new(CONFIG).parent().unwrap())?;
    tmp.write_all(new.as_bytes())?;
    std::os::unix::fs::chown(tmp.path(), None, Some(gid))?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
    tmp.as_file().sync_all()?;
    ensure!(
        read_config()? == old,
        "Configuration changed. Read settings again."
    );
    tmp.persist(CONFIG).map_err(|e| e.error)?;
    ensure!(
        read_config()? == new,
        "Could not verify saved configuration"
    );
    Ok(())
}

fn system(path: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(path)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .current_dir("/")
        .args(args)
        .output()?;
    ensure!(out.status.success(), "System account operation failed");
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}
#[cfg(target_os = "macos")]
fn group(op: &str, name: &str, user: &str) -> Result<()> {
    let args = match op {
        "create" => vec!["-o", "create", name],
        "add" => vec!["-o", "edit", "-a", user, "-t", "user", name],
        _ => vec!["-o", "delete", name],
    };
    system("/usr/sbin/dseditgroup", &args).map(drop)
}
#[cfg(target_os = "linux")]
fn group(op: &str, name: &str, user: &str) -> Result<()> {
    match op {
        "create" => system("/usr/sbin/groupadd", &["--system", name]),
        "add" => system("/usr/bin/gpasswd", &["-a", user, name]),
        _ => system("/usr/sbin/groupdel", &[name]),
    }
    .map(drop)
}
fn gid(name: &str) -> Option<u32> {
    let n = std::ffi::CString::new(name).ok()?;
    // Single-threaded helper, copy the result before the next account lookup.
    unsafe { libc::getgrnam(n.as_ptr()).as_ref().map(|g| g.gr_gid) }
}

struct Entry {
    path: PathBuf,
    gid: u32,
    mode: u32,
}
impl Entry {
    fn check(path: &Path) -> Result<Self> {
        trusted(path, path == Path::new(LOGS))?;
        let meta = fs::symlink_metadata(path)?;
        ensure!(
            path == Path::new(LOGS) || meta.mode() & 0o007 == 0,
            "Unexpected public log permissions"
        );
        Ok(Self {
            path: path.into(),
            gid: meta.gid(),
            mode: meta.mode() & 0o7777,
        })
    }
    fn apply(&self, gid: u32, mode: u32) -> Result<()> {
        std::os::unix::fs::chown(&self.path, None, Some(gid))?;
        fs::set_permissions(&self.path, fs::Permissions::from_mode(mode))?;
        Ok(())
    }
}
fn entries() -> Result<Vec<Entry>> {
    let mut files = vec![Entry::check(Path::new(LOGS))?];
    for e in fs::read_dir(LOGS)? {
        let e = e?;
        let n = e.file_name();
        let n = n.to_string_lossy();
        if log_name(&n, "alerts.json") || log_name(&n, "rustinel.log") {
            files.push(Entry::check(&e.path())?)
        }
    }
    Ok(files)
}
fn validate_layout(doc: &DocumentMut) -> Result<()> {
    ensure!(
        doc.get("security")
            .is_none_or(|s| s.get("integration_group").is_none()
                && s.get("integration_rules_directory").is_none()),
        "Existing integration detected. Ask its administrator to grant access."
    );
    for (key, file) in [("alerts", "alerts.json"), ("logging", "rustinel.log")] {
        let t = doc.get(key).context("Missing managed log configuration")?;
        ensure!(
            t.get("directory").and_then(Item::as_str) == Some(LOGS)
                && t.get("filename").is_none_or(|v| v.as_str() == Some(file)),
            "Custom log layout. Ask an administrator to configure access."
        );
    }
    Ok(())
}
fn grant(old: &str, mut doc: DocumentMut, uid: u32) -> Result<()> {
    ensure!((500..2147483648).contains(&uid), "Expected a local user");
    #[cfg(target_os = "linux")]
    ensure!(
        std::env::var("PKEXEC_UID").ok().as_deref() == Some(&uid.to_string()),
        "Expected the authorizing user"
    );
    let user = system("/usr/bin/id", &["-nu", &uid.to_string()])?;
    ensure!(
        !user.starts_with('-')
            && user
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            && system("/usr/bin/id", &["-u", &user])? == uid.to_string(),
        "Unsupported local account"
    );
    validate_layout(&doc)?;
    let name = format!("clamduilogs{uid}");
    ensure!(
        gid(&name).is_none(),
        "Log group already exists. Sign in again or ask an administrator to check access."
    );
    section(&mut doc, "security")?["integration_group"] = value(&name);
    let new = doc.to_string();
    let original = fs::metadata(CONFIG)?;
    let running = match service("status")?.as_str() {
        "running" => true,
        "stopped" => false,
        _ => bail!("Wait for a running or stopped service"),
    };
    entries()?;
    group("create", &name, &user)?;
    let mut changed = false;
    let mut stopped = false;
    let mut files = Vec::new();
    let result = (|| -> Result<()> {
        let id = gid(&name).context("Cannot verify new group")?;
        group("add", &name, &user)?;
        if running {
            service("stop")?;
            stopped = true;
            ensure!(service("status")? == "stopped", "Service has not stopped");
        }
        files = entries()?;
        for f in &files {
            f.apply(
                id,
                if f.path == Path::new(LOGS) {
                    0o2750
                } else {
                    0o640
                },
            )?;
        }
        save(old, &new, id, 0o600)?;
        changed = true;
        if running {
            service("start")?;
            std::thread::sleep(std::time::Duration::from_secs(2));
            ensure!(service("status")? == "running", "Service failed to start");
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut recovered = true;
        if changed && running {
            recovered &= service("stop").is_ok();
        }
        if changed || read_config().is_ok_and(|s| s == new) {
            recovered &= save(&new, old, original.gid(), original.mode()).is_ok();
        }
        for f in files.iter().rev() {
            recovered &= f.apply(f.gid, f.mode).is_ok();
        }
        recovered &= group("delete", &name, &user).is_ok();
        if stopped {
            recovered &= service("start").is_ok();
        }
        ensure!(
            recovered,
            "Recovery incomplete. Ask an administrator to check configuration, log permissions and service state."
        );
        return Err(e);
    }
    Ok(())
}
fn run() -> Result<String> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "Administrator approval required"
    );
    let args: Vec<_> = std::env::args().skip(1).collect();
    ensure!(args.len() == 2, "Invalid request");
    let (op, arg) = (args[0].as_str(), args[1].as_str());
    #[cfg(target_os = "macos")]
    if (op, arg) == ("repair-ownership", "none") {
        trusted(Path::new(UNIT), false)?;
        let unit = fs::File::open(UNIT)?;
        unit.try_lock()
            .context("Another service request is pending")?;
        return repair_bundle();
    }
    managed()?;
    // Serialize all changes across desktop sessions even when the config is replaced.
    let directory = fs::File::open(UNIT)?;
    directory
        .try_lock()
        .context("Another service request is pending")?;
    if op == "health" {
        return health();
    }
    if matches!(op, "start" | "stop" | "restart") {
        service(op)?;
        let expected = if op == "stop" { "stopped" } else { "running" };
        for _ in 0..10 {
            if service("status")? == expected {
                return Ok(format!("Service is {expected}."));
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        bail!("Service state unconfirmed. Refresh and check diagnostics.");
    }
    let old = read_config()?;
    let mut doc = old
        .parse::<DocumentMut>()
        .map_err(|_| anyhow::anyhow!("Cannot parse Rustinel configuration"))?;
    let _ = flag(&doc, "reload", "enabled", true)?;
    let _ = flag(&doc, "response", "enabled", false)?;
    let _ = flag(&doc, "response", "prevention_enabled", false)?;
    match op {
        "access" => {
            grant(&old, doc, arg.parse()?)?;
            return Ok(
                "Permissions updated. Sign out and back in if access is still pending.".into(),
            );
        }
        "enable" | "disable" => {
            ensure!(
                revision(&old) == arg,
                "Configuration changed. Read settings again."
            );
            change_response(&mut doc, op == "enable")?;
            let m = fs::metadata(CONFIG)?;
            save(&old, &doc.to_string(), m.gid(), m.mode())?;
        }
        "inspect" => (),
        _ => bail!("Unsupported request"),
    }
    let enabled = flag(&doc, "response", "enabled", false)?;
    let prevent = flag(&doc, "response", "prevention_enabled", false)?;
    let mode = if !enabled {
        "off"
    } else if prevent {
        "automatic"
    } else {
        "dry-run"
    };
    let reload = if flag(&doc, "reload", "enabled", true)? {
        "reload"
    } else {
        "restart"
    };
    Ok(format!(
        "mode {mode} {reload} {}",
        if op == "inspect" {
            revision(&old)
        } else {
            revision(&doc.to_string())
        }
    ))
}
fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args().skip(1).eq(["--repair-supported"]) {
        println!("repair-supported");
        return;
    }
    match run() {
        Ok(msg) => println!("{msg}"),
        Err(e) => println!("error {e}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_settings() -> Result<()> {
        let mut d = "[response]\nenabled = false # note\nmin_severity = 'high'\n[custom]\nuntouched = true\n".parse::<DocumentMut>()?;
        change_response(&mut d, true)?;
        assert!(d.to_string().contains("true # note"));
        assert!(flag(&d, "response", "prevention_enabled", false)?);
        change_response(&mut d, false)?;
        assert!(!flag(&d, "response", "prevention_enabled", true)?);
        assert_eq!(d["response"]["min_severity"].as_str(), Some("high"));
        assert!(flag(&d, "custom", "untouched", false)?);
        Ok(())
    }
    #[test]
    fn refuses_conflicts() {
        let s = format!("[logging]\ndirectory='{LOGS}'\n[alerts]\ndirectory='{LOGS}'\n");
        assert!(validate_layout(&s.parse().unwrap()).is_ok());
        assert!(
            validate_layout(
                &format!("{s}[security]\nintegration_group='existing'")
                    .parse()
                    .unwrap()
            )
            .is_err()
        );
        assert!(validate_layout(&s.replace(LOGS, "/tmp").parse().unwrap()).is_err());
    }
}
