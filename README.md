# Harbor

[![Rust](https://img.shields.io/badge/Rust-CE422B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GPUI Kit](https://img.shields.io/badge/UI-GPUI%20Kit-246145?style=flat-square)](https://gpui-kit.com/)
[![macOS and Linux](https://img.shields.io/badge/Desktop-macOS%20%7C%20Linux-56627A?style=flat-square)](../../releases/latest)
[![MIT License](https://img.shields.io/badge/License-MIT-21875A?style=flat-square)](LICENSE)
[![Latest release](https://img.shields.io/github/v/release/KaulSe/clamd-ui?style=flat-square&label=Release)](../../releases/latest)
[![macOS DMG download size](https://img.shields.io/badge/macOS%20DMG-9.5%20MB-007B6E?style=flat-square)](../../releases/latest/download/ClamAV-UI-arm64.dmg)
[![Desktop CI](https://img.shields.io/github/actions/workflow/status/KaulSe/clamd-ui/build.yml?branch=main&style=flat-square&label=Desktop%20CI)](../../actions/workflows/build.yml)

> [!NOTE]
> **Vibe coded by AI.**

Harbor brings ClamAV file scans and optional Rustinel monitoring into one native macOS and Linux app. Start a Quick Scan from Home, drop files into Scan, or schedule regular checks. Review detections from both tools in Findings.

**ClamAV works on its own.** You can use manual and scheduled scans, update signatures and manage quarantine without installing Rustinel. The executable, Homebrew cask, release filenames and existing data locations keep their original names.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/overview-dark.png">
  <img src="docs/screenshots/overview-light.png" width="940" alt="Harbor Home with Quick Scan, scheduling, scan history and signature status.">
</picture>

[See Harbor in light and dark mode](#screenshots)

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

The tray menu offers **Open Harbor**, **Findings**, **Quick Scan** and **Quit Harbor**. You can also quit from **Settings → General**, with **⌘Q** on macOS, or with **Ctrl+Q** on Linux. Closing the window keeps the session and active scans running while the icon is available. Opening Harbor again brings the existing session forward.

Home offers quick actions to scan files or folders, review scan history and update signatures. Recommendations open the relevant settings or schedules. Select **Protection → Signatures** to see the publication date and compare versions.

Turn on **Start at login** on Home or in **Settings → General** to start Harbor in the background when you next sign in. The option starts off and applies to your user account. If you move the app, turn the option off and back on from the new location to update the registered path.

On Linux, the desktop needs a StatusNotifierItem host, such as KDE Plasma's system tray or GNOME with an AppIndicator extension. If the tray is unavailable, Harbor opens its window at login and exits when you close the last window.

## Scan engine and signatures

**Settings → Scanner** shows the local configuration reported by `clamconf`. The app uses the discovered Unix socket on first setup. It sends a bounded number of requests through one `clamd` session per scan. If the daemon cannot open files you can read, choose **Pass file descriptors**. Only use this with a trusted socket because the receiving process gains read access to those files.

Choose **Always use clamscan** to run standalone. This mode also runs when the daemon is unavailable at startup of a scan. The app builds a private temporary file list before launching one scanner process. Standalone controls in `settings.yaml` cover archive scanning, potentially unwanted applications, encrypted files, multiple matches, official databases and scan limits. Daemon settings remain under the control of `clamd.conf`.

**Findings → Scan history** reports exceeded limits as coverage warnings. Standalone scans request limit alerts automatically. If the app cannot verify that `AlertExceedsMax` is enabled for your daemon, it warns that some content may go unchecked. Enable `AlertExceedsMax yes` in the daemon configuration and restart the service to get explicit alerts.

**Protection → Signatures** compares the active daemon revision with the version reported by `clamscan --version`. Check the database directories if you use multiple ClamAV installations. **Inspect signatures** runs `sigtool --info` on local signature archives. The app checks for a running FreshClam process before starting an update. After a successful update it defers to `NotifyClamd` when configured, or requests a reload for a matching daemon if revisions differ. **Reload daemon** requests a signature reload. Refresh to confirm the new revision.

On Linux, **Protection** includes on-access scanning. It shows ClamOnAcc settings and offers start and stop controls for supported systemd units. These actions require system authorization and leave boot preferences unchanged. ClamOnAcc needs fanotify and a running daemon. Review copied folder directives and exclude the daemon account before applying them in `clamd.conf`. The app leaves ClamAV configuration files unchanged.

## Protection and Rustinel

**Protection** shows file scanning and endpoint monitoring together. Open **Endpoint monitoring** to set up an optional [Rustinel managed service](https://docs.rustinel.io/operations/), review recent alerts or manage a supported installation. Closing Harbor leaves both services alone.

Install Rustinel separately. The GUI checks the standard managed paths on macOS and Linux. It does not install Rustinel, add rules or change settings when you open the page. On macOS, grant [Full Disk Access](https://docs.rustinel.io/macos-permissions/) to the signed Rustinel app. A running service by itself cannot confirm sensor health.

### Optional administrator controls

Service status and readable alerts work without a helper. For service changes, diagnostics, alert permission setup and response settings, install the matching **Rustinel Controls helper** once from a trusted build. The GUI requests OS authorization for each operation. The helper exits after the request and needs no setuid bit.

- **macOS** — The disk image includes a separate `Rustinel Controls.pkg` for `/Library/PrivilegedHelperTools/clamd-ui-rustinel`. Local builds use ad hoc signing by default and the installer is unsigned unless signed separately.
- **Linux** — Install polkit with a desktop authentication agent. From the extracted archive, an administrator can run `sudo install -D -o root -g root -m 0755 libexec/clamd-ui-rustinel /usr/local/libexec/clamd-ui-rustinel`. Use a root-controlled installation directory.

In **Settings → Monitoring**, choose an installation folder with `rustinel` or `bin/rustinel`, a config file, or an alert directory. With automatic selection, the app checks the standard managed installation, then `~/rustinel` and absolute directories on its process PATH. Portable installations default to `config.toml` and `logs` in the installation folder. A readable config can specify `[alerts].directory` and `[alerts].filename`. Relative alert paths are resolved beside the config file. Choose an explicit alert directory if the agent uses a different working directory. Custom installations supply alerts through the GUI and are managed separately from the app. Each new alert location starts at the end of its existing history.

ClamAV scanner, socket and FreshClam paths are configurable under **Settings → Scanner**. Use **Detect** to restore a detected value. You can also specify absolute paths directly in the app’s `settings.yaml` using `scanner`, `socket`, and `updater`. Rustinel’s optional path keys live under `rustinel` as `installation`, `config`, and `logs`.

On macOS, **Repair ownership…** appears if the managed app has a valid Rustinel signature and files owned by a non-root account. Install the current helper, run the repair from **Protection → Endpoint monitoring** and approve it in macOS. Check Full Disk Access before starting the service.

Select **Check health** for a point-in-time Rustinel diagnostic result and telemetry freshness. **Stop** interrupts system-wide monitoring. **Restart** pauses it briefly. Neither changes boot preferences.

**Enable Alert Access** grants your account ongoing read access to operational and alert logs, including existing dated logs. This can expose sensitive file and process information. The helper creates a dedicated local group, updates permissions and the [integration group setting](https://docs.rustinel.io/security/#integration-access), and restarts a previously running service. Sign out and back in if membership has not taken effect. The app checks actual readability and displays up to 30 complete alerts from the tails of the two newest standard log files. Access errors and malformed records are reported separately.

**Read settings** displays the saved [automatic response](https://docs.rustinel.io/active-response/) mode. Turning it on permits termination after detection and can cause loss of unsaved work. Review thresholds and exclusions first. Turning it off switches to dry run. Existing settings are preserved on connection. The app cannot verify the live response mode from service status. Restart after changes if live reload is disabled.

See [platform checks, recovery and access revocation](docs/rustinel.md) before deploying administrator controls.

## Scheduled scans

Open **Schedules** to manage Quick Scan, package checks and custom folder scans. Quick Scan starts disabled and uses the folders in **Settings → Locations**. Turn it on at the suggested time or use **Edit…** to change when it runs. **New folder scan…** creates a disabled schedule with a 24-hour interval.

Package checks are optional. Choose JavaScript or Python under **Set up package scans** and select **Save preferences**, or select **Skip** to leave both off. The first six-hour interval starts when you enable a preset.

1. Review **Development folders**. The app suggests existing folders named `Projects`, `Developer` and `Code` in your home directory. Add or remove folders to change the search area for both presets.
2. Click **Edit…** to select package categories or adjust timing. Use the plus and minus buttons to adjust an interval or switch to a fixed local time. Click the day, hour and minute to cycle through values. Click **Save changes** to apply your edits or **Cancel** to discard them.
3. **Run now** works even when disabled and leaves the next scheduled time unchanged.
4. Turn on the schedule’s switch for automatic scans. Results appear in **Findings → Scan history** for the current session. Each schedule also retains its last outcome across restarts.

Schedules run while the app is open, including in the tray. Enable **Start at login** in Settings to start in the background. After sleep or a restart, each overdue schedule runs once when the scanner is free, oldest first. A canceled or failed attempt waits for the next scheduled time. You can retry manually.

### Package locations

| Preset | Installed | Stores | Caches |
| --- | --- | --- | --- |
| JavaScript | Project `node_modules` for npm, pnpm, Yarn and Bun, plus common user npm and pnpm global folders | `~/Library/pnpm/store`, `~/.local/share/pnpm/store`, `~/.pnpm-store` | `~/.npm/_cacache`, pnpm and Yarn Classic under `~/Library/Caches` or `~/.cache`, Yarn project `.yarn/cache` and global `~/.yarn/berry/cache`, and Bun `~/.bun/install/cache` |
| Python | `site-packages` in project environments, `~/.local/lib` and `~/Library/Python` | uv Python installations in `~/.local/share/uv/python` | pip and uv under `~/Library/Caches` or `~/.cache` |

Discovery uses common locations without running package managers. For system installations, relocated stores or other layouts, add a custom folder scan. Discovery respects exclusions, skips symbolic links and quarantine, and stays on each selected filesystem. A missing target or empty scan does not count as a successful clean scan.

ClamAV checks files after download or installation. An install script may already have run before the next scan. These scans do not check lockfiles against vulnerability advisories.

### Edit schedules and package locations in YAML

The **Schedules** page shows the location of `scans.yaml`, beside `settings.yaml`. The app creates that file with editable JavaScript and Python discovery rules.

To add another package manager, add a preset under `discovery.presets` and reference it in a scan under `scans`. For example, merge these entries into the generated file to scan Cargo's downloaded sources and Git checkouts.

```yaml
version: 1
discovery:
  roots: ["~/Projects", "~/Code"]
  presets:
    cargo:
      stores:
        paths:
          - ~/.cargo/registry/src
          - ~/.cargo/git/checkouts
scans:
  - id: cargo
    name: Cargo packages
    enabled: false
    scanner: clamav
    preset: cargo
    targets: [stores]
    interval: 1d
  - id: downloads
    name: Weekly downloads
    enabled: false
    scanner: clamav
    paths: ["~/Downloads"]
    time: "09:30"
    weekday: 0
```

- Define rules under `installed`, `stores` or `caches`. Use `paths` for direct scan locations, `find` for directory names or suffixes to look for under shared project roots, and `search_paths` for extra roots to search with `find`. Paths must be absolute or start with `~/`.
- Give each scan a stable, unique ID. Use the reserved `quick` preset and ID for Quick Scan. For an explicit folder scan, use `paths` at the scan level.
- Set an interval such as `30m`, `6h` or `1d`, up to 366 days. For a fixed schedule, use quoted local `time` and optionally `weekday` from 0 for Monday through 6 for Sunday.
- External edits load when idle or when opening the page. If a file is invalid or a save conflicts, correct it and click **Reload**. Saving from the UI rewrites YAML formatting and comments. Run history is stored separately in `schedule-state.yaml`.

## Findings and notifications

Open **Findings** in the sidebar or tray to review ClamAV and Rustinel findings. The sidebar badge shows up to 99+ and the page shows the exact unread count. Critical alerts come first, then lower severity levels. Within each level, the most recently received findings come first. The app assigns High to ClamAV findings and uses Rustinel’s reported severity.

Filter by source, severity and status. Use checkboxes to select findings across pages, or choose **Select all** for every matching record. Changing filters clears the selection. **Mark reviewed** clears unread status without changing files. **Quarantine** asks for confirmation and only processes eligible ClamAV files. Each file must still match its saved hash and pass a fresh detection check. The status records the action taken at the time. The Quarantine page shows the current vault contents.

The app stores local history, including paths, signatures and file hashes, in a private SQLite database under the app data directory. History persists until removed and works with floating alerts off. On first access the app skips existing Rustinel log entries. It subsequently resumes from saved positions in readable managed logs, including after a restart. Events removed from the logs before collection cannot be recovered. Malformed lines and agent lifecycle messages are skipped.

A burst updates one summary with the count and highest severity. Automatic popups open at most once every 30 seconds. **Review all** opens Findings. Closing a popup leaves its records unread.

Under **Settings → General → Notifications**, choose **Preview** to try a floating finding alert. Enable floating alerts to see new scan findings and readable managed Rustinel alerts while Harbor runs, even when minimized. These optional popups display filenames or rule names over other apps, outside the system notification service. Hover to keep a popup open. **Review** opens the scan or monitoring details. Turn on **Scan result notifications** in the same section for desktop summaries. **Quarantine** is available for a single hashed file and checks the contents and detection again before moving it. Permanent deletion stays in Quarantine.

On macOS, copy the packaged app to Applications and allow notifications when prompted. macOS can reject notification requests from apps launched from a temporary directory. If notifications arrive silently, check the app’s banner and Focus settings. On Linux, install `notify-send` (provided by `libnotify-bin` on Debian and Ubuntu) and use a desktop session with a notification service.

## Review a scan

During a scan, expand **Threats found** to review detections. **Findings → Scan history** shows scan progress, coverage warnings, and detections for the current session. Review warnings to see which paths could not be scanned. For a detection, you can quarantine the file, ignore it for this scan, or exclude it from future scans. **Quarantine** lets you restore or delete isolated files. The sidebar badge counts isolated files and disappears when there are none. Incomplete transfers appear separately on the Quarantine page.

Quick Scan uses the folders configured in Settings. Full System scans stay on the selected filesystems. If the daemon disconnects, **Retry with clamscan** starts a separate scan attempt.

## Screenshots

These captures show Harbor on macOS with test profiles and simulated findings. The first seven examples follow your preferred color scheme.

### Scan

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/scan-dark.png">
  <img src="docs/screenshots/scan-light.png" width="940" alt="Scan presets and a drop area for files and folders.">
</picture>

### Schedules

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/schedules-dark.png">
  <img src="docs/screenshots/schedules-light.png" width="940" alt="Quick Scan and optional JavaScript and Python package schedules.">
</picture>

### Protection

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/protection-dark.png">
  <img src="docs/screenshots/protection.png" width="940" alt="ClamAV file scanning and optional endpoint monitoring.">
</picture>

### Monitoring

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/rustinel-dark.png">
  <img src="docs/screenshots/rustinel.png" width="940" alt="Setup options for a separately installed Rustinel service.">
</picture>

### Signatures

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/database-dark.png">
  <img src="docs/screenshots/database-light.png" width="940" alt="ClamAV engine, signature version and updates.">
</picture>

### Scan in progress

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/running-dark.png">
  <img src="docs/screenshots/running-light.png" width="940" alt="Progress, pause and stop controls and the current folder.">
</picture>

### Settings

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/settings-dark.png">
  <img src="docs/screenshots/settings-light.png" width="940" alt="Start at login and notification preferences.">
</picture>

### Findings and quarantine

<img src="docs/screenshots/findings.png" width="940" alt="Findings sorted by severity with unread indicators, filters and bulk selection.">

<img src="docs/screenshots/activity-dark.png" width="940" alt="Scan history showing a detection and the action taken.">

<img src="docs/screenshots/quarantine-dark.png" width="680" alt="Quarantine in a compact window showing an isolated file and a separate incomplete transfer.">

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
git tag -a v0.4.0 -m 'Harbor v0.4.0'
git push origin v0.4.0
```

[Desktop CI](../../actions/workflows/build.yml) publishes the GitHub Release after the macOS and Linux jobs both pass. It attaches the Apple silicon DMG, the Linux x86-64 archive, and a verified SHA-256 file for each. Tags such as `v0.4.0-rc.1` publish as prereleases.

After a stable release is published, update the version and the Apple silicon DMG checksum in [the Homebrew cask](Casks/clamd-ui.rb). Update the macOS DMG badge from the same asset’s byte count, rounded to one decimal MB. Keep both on the stable release when publishing prereleases.

## Local data and recovery

Scan history lasts until you quit. Findings and the last outcome of each schedule persist across sessions. Preferences and quarantined content stay on the machine, in macOS Application Support or the Linux XDG directories. ClamAV logging follows the existing ClamAV configuration.

Quarantine checks the staged copy with `clamscan`, verifies its digest, and records the transfer before removing the source. It can require access to both scanners' signature databases. Restore creates its destination exclusively with private permissions. An interrupted transfer retains its record. If the original was staged, its location is recorded in the journal's `stage` column. Preserve the journal and payload together when investigating an incomplete transfer.

## License

Harbor is available under the [MIT License](LICENSE). Distributed builds include the [GPUI Kit Apache 2.0 license](licenses/gpui-kit-APACHE) and the [Lucide ISC notice](licenses/lucide-ISC).
