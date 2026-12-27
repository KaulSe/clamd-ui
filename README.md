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
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/scan-dark.png">
  <img src="docs/screenshots/scan-light.png" width="940" alt="ClamAV UI on macOS, Scan screen with a file drop area and three preset scans">
</picture>

<details>
<summary>Preview the Scan screen on Linux</summary>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-scan-dark.png">
  <img src="docs/screenshots/linux-preview-scan-light.png" width="940" alt="ClamAV UI Linux preview, Scan screen with a file drop area and three preset scans">
</picture>

*This preview uses the Linux controls rendered on macOS. Window borders, fonts and transparency vary by desktop.*

</details>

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

Turn on **Settings → Launch at login** to start ClamAV in the background when you next sign in. The option starts off and applies to your user account. If you move the app, turn the option off and back on from the new location to update the registered path.

On Linux, the desktop needs a StatusNotifierItem host, such as KDE Plasma's system tray or GNOME with an AppIndicator extension. If the tray is unavailable, ClamAV opens its window at login and exits when you close the last window.

## Review a scan

**Session** shows scan progress, coverage warnings, and detections. Review warnings to see which paths could not be scanned. For a detection, you can quarantine the file, ignore it for this scan, or exclude it from future scans. **Quarantine** lets you restore or delete isolated files.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/session-dark.png">
  <img src="docs/screenshots/session-light.png" width="940" alt="ClamAV UI on macOS, Session screen with a sample detection and coverage warning">
</picture>

<details>
<summary>Preview the Session screen on Linux</summary>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/linux-preview-session-dark.png">
  <img src="docs/screenshots/linux-preview-session-light.png" width="940" alt="ClamAV UI Linux preview, Session screen with a sample detection and coverage warning">
</picture>

*This preview uses the Linux controls rendered on macOS. Window borders, fonts and transparency vary by desktop.*

</details>

*The session screenshot shows sample data.*

Quick Scan uses the folders configured in Settings. Full System scans stay on the selected filesystems. If the daemon disconnects, **Retry with clamscan** starts a separate scan attempt.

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
git tag -a v0.2.0 -m 'ClamAV UI v0.2.0'
git push origin v0.2.0
```

[Desktop CI](../../actions/workflows/build.yml) publishes the GitHub Release after the macOS and Linux jobs both pass. It attaches the Apple silicon DMG, the Linux x86-64 archive, and a verified SHA-256 file for each. Tags such as `v0.2.0-rc.1` publish as prereleases.

After a stable release is published, update the version and the Apple silicon DMG checksum in [the Homebrew cask](Casks/clamd-ui.rb). Update the macOS DMG badge from the same asset’s byte count, rounded to one decimal MB. Keep both on the stable release when publishing prereleases.

## Local data and recovery

Scan results live in memory until you quit. Preferences and quarantined content stay on the machine, in macOS Application Support or the Linux XDG directories. ClamAV logging follows the existing ClamAV configuration.

Quarantine checks the staged copy with `clamscan`, verifies its digest, and records the transfer before removing the source. It can require access to both scanners' signature databases. Restore creates its destination exclusively with private permissions. An interrupted transfer retains its record. If the original was staged, its location is recorded in the journal's `stage` column. Preserve the journal and payload together when investigating an incomplete transfer.

## License

ClamAV UI is available under the [MIT License](LICENSE). Distributed builds include the [GPUI Kit Apache 2.0 license](licenses/gpui-kit-APACHE) and the [Lucide ISC notice](licenses/lucide-ISC).
