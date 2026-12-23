use anyhow::{Context, Result};
use clamd_integration::settings;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
fn registration_path() -> PathBuf {
    settings::home().join("Library/LaunchAgents/org.clamdui.desktop.login.plist")
}

#[cfg(target_os = "linux")]
fn registration_path() -> PathBuf {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| settings::home().join(".config"));
    config.join("autostart/org.clamdui.desktop.login.desktop")
}

pub fn enabled() -> Result<bool> {
    registration_path()
        .try_exists()
        .context("Could not read the login registration")
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    let path = registration_path();
    let result = if enabled {
        let executable = env::current_exe().context("Could not locate ClamAV UI")?;
        register(&path, &entry(&executable)?)
    } else {
        unregister(&path)
    };
    result.with_context(|| format!("Could not update {}", path.display()))
}

fn register(path: &Path, contents: &str) -> Result<()> {
    let directory = path.parent().context("Invalid login registration path")?;
    fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(contents.as_bytes())?;
    file.persist(path)?;
    Ok(())
}

fn unregister(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn path_text(path: &Path) -> Result<&str> {
    let text = path
        .to_str()
        .context("The ClamAV UI path must be valid UTF-8 for launch at login")?;
    anyhow::ensure!(
        !text.chars().any(char::is_control),
        "The ClamAV UI path contains control characters"
    );
    Ok(text)
}

#[cfg(target_os = "macos")]
fn entry(executable: &Path) -> Result<String> {
    // Open a packaged app through Launch Services so an existing instance can be reused.
    let args = if let Some(bundle) = executable
        .ancestors()
        .nth(3)
        .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
    {
        vec![
            "/usr/bin/open",
            "-g",
            "-a",
            path_text(bundle)?,
            "--args",
            "--background",
        ]
    } else {
        vec![path_text(executable)?, "--background"]
    };

    let mut arguments = String::new();
    for arg in args {
        let escaped = arg
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        arguments.push_str(&format!("    <string>{escaped}</string>\n"));
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         <key>Label</key><string>org.clamdui.desktop.login</string>\n\
         <key>ProgramArguments</key><array>\n{arguments}</array>\n\
         <key>RunAtLoad</key><true/>\n\
         <key>LimitLoadToSessionType</key><string>Aqua</string>\n\
         </dict>\n</plist>\n"
    ))
}

#[cfg(target_os = "linux")]
fn entry(executable: &Path) -> Result<String> {
    let path = path_text(executable)?;
    anyhow::ensure!(
        !path.contains('='),
        "The desktop entry executable path cannot contain '='"
    );
    // Exec is parsed as a desktop entry string, then as a quoted command argument.
    let mut quoted = String::new();
    for character in path.chars() {
        match character {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                quoted.push_str(r"\\");
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(character),
        }
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=ClamAV UI\nExec=\"{quoted}\" --background\nTerminal=false\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_can_be_enabled_and_disabled() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("login").join("clamd-ui");
        let entry = entry(Path::new("/opt/ClamAV UI/bin/clamd-ui"))?;
        register(&path, &entry)?;
        assert_eq!(fs::read_to_string(&path)?, entry);
        assert!(entry.contains("--background"));
        unregister(&path)?;
        unregister(&path)?;
        assert!(!path.try_exists()?);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn packaged_app_uses_launch_services() -> Result<()> {
        let entry = entry(Path::new(
            "/Applications/Clam & AV.app/Contents/MacOS/clamd-ui",
        ))?;
        assert!(entry.contains("<string>/usr/bin/open</string>"));
        assert!(entry.contains("<string>/Applications/Clam &amp; AV.app</string>"));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_entry_quotes_exec_path() -> Result<()> {
        let entry = entry(Path::new(r#"/opt/Clam AV/50% $bin\test"#))?;
        assert!(entry.contains(r#"Exec="/opt/Clam AV/50%% \\$bin\\\\test" --background"#));
        Ok(())
    }
}
