# ClamAV UI

[![Rust](https://img.shields.io/badge/Rust-CE422B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GPUI Kit](https://img.shields.io/badge/UI-GPUI%20Kit-246145?style=flat-square)](https://gpui-kit.com/)
[![macOS and Linux](https://img.shields.io/badge/Desktop-macOS%20%7C%20Linux-56627A?style=flat-square)](../../releases/latest)
[![MIT License](https://img.shields.io/badge/License-MIT-21875A?style=flat-square)](LICENSE)
[![Latest release](https://img.shields.io/github/v/release/KaulSe/clamd-ui?style=flat-square&label=Release)](../../releases/latest)
[![macOS DMG download size](https://img.shields.io/badge/macOS%20DMG-9.5%20MB-007B6E?style=flat-square)](../../releases/latest/download/ClamAV-UI-arm64.dmg)
[![Desktop CI](https://img.shields.io/github/actions/workflow/status/KaulSe/clamd-ui/build.yml?branch=main&style=flat-square&label=Desktop%20CI)](../../actions/workflows/build.yml)

> [!NOTE]
> **Vibe coded by AI.**

ClamAV UI is a native macOS and Linux app for running local ClamAV scans and reviewing what they find. Drop a file or folder to scan it, run a preset scan, or start a Quick Scan from the menu bar or system tray.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/overview-dark.png">
  <img src="docs/screenshots/overview-light.png" width="940" alt="Overview on macOS. Scan readiness, signature status and start at login.">
</picture>

[More macOS screenshots](#screenshots) · [Linux previews](#linux-previews)

## Get started

1. **Install ClamAV and its signature database** using your platform's package manager or the [ClamAV installation guide](https://docs.clamav.net/manual/Installing.html). Start the optional `clamd` daemon to reuse loaded signatures across scans.
2. **Get the app** from the [latest GitHub release](../../releases/latest), or build it with `cargo run --locked`. The app uses `clamscan` when it cannot connect to the local daemon.
3. **Run a scan** from the Scan screen. Use **Settings** to choose scan locations, exclusions, scanner and updater executables, or the daemon socket.

The macOS DMG contains an ad-hoc-signed app. Copy it to a stable location such as Applications. The Linux archive contains the binary and a desktop entry. Install the binary on your PATH for the desktop entry to work.

### Homebrew on Apple silicon

The Homebrew cask installs the stable app and the `clamav` formula. The DMG size above covers the compressed app download only. ClamAV and its signature database take additional space.

```sh
brew tap kaulse/clamd-ui https://github.com/KaulSe/clamd-ui.git
brew install --cask kaulse/clamd-ui/clamd-ui
```

For a fresh ClamAV installation, copy `freshclam.conf.sample` to `freshclam.conf` in `$(brew --prefix)/etc/clamav`, comment out the `Example` line, and run `freshclam` to download signatures. See the [ClamAV setup guide](https://docs.clamav.net/manual/Usage/Configuration.html) for configuration details. To install just the scanner, use `brew install clamav`.

## Menu bar and system tray

The ClamAV icon offers **Open ClamAV**, **Quick Scan**, and **Quit**. Closing the window keeps the current session and any active scan running while the icon is available.

On Overview, hover over **Signatures** to see the publication date. Click **Local engine** or **Signatures** to open **Database**, where you can check versions and run **Update now**.

Turn on **Start at login** in Overview or Settings to start ClamAV in the background when you next sign in. The option starts off and applies to your user account. If you move the app, turn the option off and back on from the new location to update the registered path.

On Linux, the desktop needs a StatusNotifierItem host, such as KDE Plasma's system tray or GNOME with an AppIndicator extension. If the tray is unavailable, ClamAV opens its window at login and exits when you close the last window.

## Notifications and scheduled scans

In **Settings → Notifications and scheduled scans**, turn on scan result notifications or set a daily or weekly Quick Scan. Click the day, hour, or minute to adjust the schedule. Scheduled scans use your Quick Scan folders and local time. If ClamAV is running later on the scheduled day, it can catch up once the app is idle. Enable **Start at login** to keep ClamAV available in the background after signing in.

On macOS, copy the packaged app to Applications and allow notifications when prompted. macOS can reject notification requests from apps launched from a temporary directory. If notifications arrive silently, check the app’s banner and Focus settings. On Linux, install `notify-send` (provided by `libnotify-bin` on Debian and Ubuntu) and use a desktop session with a notification service.

## Review a scan

During a scan, expand **Threats found** to review detections. **Activity** shows scan progress, coverage warnings, and detections for the current session. Review warnings to see which paths could not be scanned. For a detection, you can quarantine the file, ignore it for this scan, or exclude it from future scans. **Quarantine** lets you restore or delete isolated files. The sidebar badge counts isolated files and disappears when there are none. Incomplete transfers appear separately on the Quarantine page.

Quick Scan uses the folders configured in Settings. Full System scans stay on the selected filesystems. If the daemon disconnects, **Retry with clamscan** starts a separate scan attempt.

## Screenshots

The macOS screenshots below and the Linux previews use sample files and scan results. Images follow your light or dark theme.

### Scan

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/scan-dark.png">
  <img src="docs/screenshots/scan-light.png" width="940" alt="Scan on macOS. Scan presets and a drop area for files and folders.">
</picture>

### Scan in progress

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/running-dark.png">
  <img src="docs/screenshots/running-light.png" width="940" alt="Scan in progress on macOS. Progress ring, scan controls and the current folder.">
</picture>

### Activity

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/activity-dark.png">
  <img src="docs/screenshots/activity-light.png" width="940" alt="Activity on macOS. Completed quick scan with a quarantined detection.">
</picture>

### Quarantine

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/quarantine-dark.png">
  <img src="docs/screenshots/quarantine-light.png" width="940" alt="Quarantine on macOS. One isolated file with its signature, original path and recovery options.">
</picture>

### Database

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/database-dark.png">
  <img src="docs/screenshots/database-light.png" width="940" alt="Database on macOS. Local ClamAV engine and signature database details.">
</picture>

### Settings

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/settings-dark.png">
  <img src="docs/screenshots/settings-light.png" width="940" alt="Settings on macOS. Startup preferences, notifications, scheduled scans and scan locations.">
</picture>

### Linux previews

<details>
<summary>Show all seven Linux previews</summary>

These previews show the Linux controls rendered on macOS. Window borders, fonts and transparency vary by desktop.

**Overview**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-overview-dark.png">
  <img src="docs/screenshots/linux-preview-overview-light.png" width="940" alt="Overview on Linux preview. Scan readiness, signature status and start at login.">
</picture>

**Scan**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-scan-dark.png">
  <img src="docs/screenshots/linux-preview-scan-light.png" width="940" alt="Scan on Linux preview. Scan presets and a drop area for files and folders.">
</picture>

**Scan in progress**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-running-dark.png">
  <img src="docs/screenshots/linux-preview-running-light.png" width="940" alt="Scan in progress on Linux preview. Progress ring, scan controls and the current folder.">
</picture>

**Activity**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-activity-dark.png">
  <img src="docs/screenshots/linux-preview-activity-light.png" width="940" alt="Activity on Linux preview. Completed quick scan with a quarantined detection.">
</picture>

**Quarantine**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-quarantine-dark.png">
  <img src="docs/screenshots/linux-preview-quarantine-light.png" width="940" alt="Quarantine on Linux preview. One isolated file with its signature, original path and recovery options.">
</picture>

**Database**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-database-dark.png">
  <img src="docs/screenshots/linux-preview-database-light.png" width="940" alt="Database on Linux preview. Local ClamAV engine and signature database details.">
</picture>

**Settings**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-settings-dark.png">
  <img src="docs/screenshots/linux-preview-settings-light.png" width="940" alt="Settings on Linux preview. Startup preferences, notifications, scheduled scans and scan locations.">
</picture>

</details>

## Build and test

Install Rust 1.100 or later. On macOS, install the Xcode Command Line Tools. GPUI compiles Metal shaders at runtime. On Ubuntu, install the development packages listed in [the CI workflow](.github/workflows/build.yml).

```sh
cargo run --locked
cargo test --workspace --locked
scripts/package.sh
```

Local socket access is required for the daemon tests. With both scanners available, a running daemon, and up-to-date signatures, run `cargo test --workspace --locked -- --include-ignored` to exercise both backends with disposable clean and standard EICAR test files.

Packages and SHA-256 files appear in `target/packages`. For macOS distribution, the packaging script accepts `APPLE_SIGNING_IDENTITY` and an optional `NOTARY_PROFILE`.

## Publish a release

Tag and push the commit you want to release.

```sh
git tag -a v0.4.0 -m 'ClamAV UI v0.4.0'
git push origin v0.4.0
```

[Desktop CI](../../actions/workflows/build.yml) publishes the GitHub Release after the macOS and Linux jobs both pass. It attaches the Apple silicon DMG, the Linux x86-64 archive, and a verified SHA-256 file for each. Tags such as `v0.4.0-rc.1` publish as prereleases.

After a stable release is published, update the version and the Apple silicon DMG checksum in [the Homebrew cask](Casks/clamd-ui.rb). Update the macOS DMG badge from the same asset’s byte count, rounded to one decimal MB. Keep both on the stable release when publishing prereleases.

## Local data and recovery

Scan results live in memory until you quit. Preferences and quarantined content stay on the machine, in macOS Application Support or the Linux XDG directories. ClamAV logging follows the existing ClamAV configuration.

Quarantine checks the staged copy with `clamscan`, verifies its digest, and records the transfer before removing the source. It can require access to both scanners' signature databases. Restore creates its destination exclusively with private permissions. An interrupted transfer retains its record. If the original was staged, its location is recorded in the journal's `stage` column. Preserve the journal and payload together when investigating an incomplete transfer.

## License

ClamAV UI is available under the [MIT License](LICENSE). Distributed builds include the [GPUI Kit Apache 2.0 license](licenses/gpui-kit-APACHE) and the [Lucide ISC notice](licenses/lucide-ISC).
