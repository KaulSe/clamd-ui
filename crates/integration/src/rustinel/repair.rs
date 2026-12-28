use super::{BIN, capture, managed, managed_unit, trusted};
use anyhow::{Context, Result, ensure};
use std::{fs, os::unix::fs::MetadataExt, path::Path, process::Command};

const BUNDLE: &str = "/Library/Rustinel/Rustinel.app";
const VENDOR_SIGNATURE: &str = r#"anchor apple generic and identifier "io.rustinel.agent" and certificate leaf[subject.OU] = "37TYDYTJ3M""#;

// Installer applies root/wheel ownership without needing App Management permission
// for the GUI. Disable relocation so the portable Rustinel copy cannot be replaced.
const COMPONENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><array><dict>
<key>RootRelativeBundlePath</key><string>Rustinel.app</string>
<key>BundleIsRelocatable</key><false/>
<key>BundleIsVersionChecked</key><false/>
<key>BundleHasStrictIdentifier</key><true/>
<key>BundleOverwriteAction</key><string>upgrade</string>
</dict></array></plist>"#;

fn bundle_needs_ownership(path: &Path) -> Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        (metadata.is_dir() || (metadata.is_file() && metadata.nlink() == 1))
            && metadata.mode() & 0o022 == 0,
        "Unexpected file or permissions in the Rustinel bundle"
    );
    let mut needs_ownership = metadata.uid() != 0;
    if metadata.is_dir() {
        for entry in fs::read_dir(path)? {
            needs_ownership |= bundle_needs_ownership(&entry?.path())?;
        }
    }
    Ok(needs_ownership)
}

/// Detect the managed layout with a vendor-signed bundle and mixed file ownership.
pub fn repair_needed() -> Result<bool> {
    let bundle = Path::new(BUNDLE);
    managed_unit()?;
    trusted(Path::new("/Library/Rustinel"), true)?;
    if !bundle_needs_ownership(bundle)? {
        return Ok(false);
    }
    verify_signature(bundle)?;
    Ok(true)
}

fn tool(path: &str) -> Command {
    let mut cmd = Command::new(path);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .current_dir("/");
    cmd
}

fn verify_signature(path: &Path) -> Result<()> {
    let mut cmd = tool("/usr/bin/codesign");
    cmd.args(["--verify", "--strict", "--deep", "--all-architectures"])
        .arg(format!("-R={VENDOR_SIGNATURE}"))
        .arg(path);
    capture(cmd, 20, false).context("Could not verify Rustinel’s vendor signature")?;
    Ok(())
}

fn prepare_package(stage: &Path) -> Result<std::path::PathBuf> {
    let payload = stage.join("payload");
    fs::create_dir(&payload)?;
    let bundle = payload.join("Rustinel.app");
    let mut copy = tool("/usr/bin/ditto");
    copy.args(["--noacl", BUNDLE]).arg(&bundle);
    capture(copy, 45, false).context("Could not stage the installed Rustinel app")?;

    // Check the private copy again before handing it to the privileged installer.
    bundle_needs_ownership(&bundle)?;
    verify_signature(&bundle)?;
    let components = stage.join("components.plist");
    fs::write(&components, COMPONENTS)?;
    let pkg = stage.join("repair.pkg");
    let mut build = tool("/usr/bin/pkgbuild");
    build
        .arg("--root")
        .arg(&payload)
        .arg("--component-plist")
        .arg(&components)
        .args([
            "--ownership",
            "recommended",
            "--install-location",
            "/Library/Rustinel",
            "--identifier",
            "org.clamdui.rustinel-bundle-repair",
            "--version",
            "1",
        ])
        .arg(&pkg);
    capture(build, 60, false).context("macOS could not build the Rustinel repair package")?;
    Ok(pkg)
}

/// Reinstall the same signed bundle with system ownership using macOS Installer.
pub fn repair_bundle() -> Result<String> {
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "Administrator approval required"
    );
    ensure!(repair_needed()?, "Rustinel ownership is already correct");
    let stage = tempfile::Builder::new()
        .prefix("clamdui-rustinel-")
        .tempdir_in("/private/tmp")?;
    let pkg = prepare_package(stage.path())?;
    let mut install = tool("/usr/sbin/installer");
    install.arg("-pkg").arg(pkg).args(["-target", "/"]);
    capture(install, 90, false)
        .context("macOS Installer could not complete the Rustinel ownership repair")?;
    verify_signature(Path::new(BUNDLE))?;
    managed()?;
    ensure!(
        !bundle_needs_ownership(Path::new(BUNDLE))?,
        "Some bundle files still need system ownership"
    );
    ensure!(
        Path::new(BIN).is_file(),
        "Rustinel executable is missing after repair"
    );
    Ok(
        "Rustinel ownership repaired. Check service status and Full Disk Access before starting."
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn bundle_check_rejects_symbolic_links() -> Result<()> {
        let bundle = tempfile::tempdir()?;
        symlink("/bin/sh", bundle.path().join("link"))?;
        assert!(bundle_needs_ownership(bundle.path()).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires a vendor-signed managed Rustinel install on macOS"]
    fn creates_root_owned_package_from_installed_bundle() -> Result<()> {
        let stage = tempfile::tempdir()?;
        verify_signature(Path::new(BUNDLE))?;
        let pkg = prepare_package(stage.path())?;
        let expanded = stage.path().join("expanded");
        let mut expand = tool("/usr/sbin/pkgutil");
        expand.arg("--expand").arg(pkg).arg(&expanded);
        capture(expand, 30, false)?;
        let mut bom = tool("/usr/bin/lsbom");
        bom.arg(expanded.join("Bom"));
        let entries = capture(bom, 10, false)?;
        ensure!(
            entries.lines().any(|entry| {
                let fields: Vec<_> = entry.split('\t').collect();
                fields
                    .first()
                    .is_some_and(|p| p.ends_with("/Contents/MacOS/rustinel"))
                    && fields.get(2) == Some(&"0/0")
            }),
            "Rustinel payload executable must be owned by root/wheel"
        );
        Ok(())
    }
}
