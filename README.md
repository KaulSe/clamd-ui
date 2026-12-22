# ClamAV UI

A Rust and GPUI desktop frontend for a separately installed local ClamAV engine. The Scan screen accepts dropped files and folders, or starts Quick, Home and Full System scans. Session shows progress, coverage warnings and findings. Review a finding to quarantine, ignore or exclude it.

## Run

Install ClamAV and its signature database before starting. Start the optional local daemon if you want repeated scans to reuse its loaded signatures. The app falls back to the installed clamscan executable when it cannot connect. Settings lets you select the scanner, FreshClam executable, daemon socket, scan folders, mounted drives and exclusions.

Run `cargo run --locked` from the workspace. On macOS, install the Xcode command line toolchain. GPUI compiles Metal shaders at runtime. The Linux build dependencies for Ubuntu 24.04 are listed in [.github/workflows/build.yml](.github/workflows/build.yml).

Use the ClamAV icon in the macOS menu bar or Linux system tray to reopen the window, start a Quick Scan, or quit. Closing the window keeps the current session and any active scan running when the icon is available. Linux desktops need a StatusNotifierItem host, such as KDE Plasma's system tray or GNOME with an AppIndicator extension. If the tray is unavailable, closing the last window exits the app.

## Data and recovery

Ordinary scan results live in memory until quit. The app keeps preferences in settings.toml and quarantined content in a private local directory alongside index.sqlite. It uses macOS Application Support or the Linux XDG directories. ClamAV's own logging follows the existing installation's configuration.

Full System scans stay on the selected filesystems. The progress percentage measures processed files. Read coverage warnings for inaccessible paths and known limits. If the daemon disconnects, Retry starts another session entry with clamscan.

Quarantine checks the staged copy with clamscan, verifies its digest and records the transfer before removing the source. It can therefore require access to both scanners' signature databases. Restore creates its destination exclusively with private permissions. An interrupted transfer retains its record for review. Where the source was staged before interruption, the journal's stage column identifies that path. Preserve the journal and payload together when investigating an incomplete transfer.

## Verify and package

- Run `cargo test --workspace --locked` for storage and interruption tests. Socket tests require local Unix socket access.
- With a local daemon and current signatures, run `cargo test --workspace --locked -- --include-ignored` to scan disposable clean and EICAR fixtures through both backends.
- Run `scripts/package.sh` for a native build. Packages appear under target/packages. macOS defaults to ad-hoc signing for local use. Set APPLE_SIGNING_IDENTITY and optionally NOTARY_PROFILE for distribution. Linux produces a tar archive with a binary and desktop entry. Install the binary on PATH for the desktop entry to work.
