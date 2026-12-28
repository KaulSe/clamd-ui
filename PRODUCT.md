# Harbor

<!-- impeccable:product-schema 1 -->

## Platform

Native desktop on macOS and Linux using Rust and GPUI.

## Users

People checking downloads, scheduling regular scans, and reviewing local security findings.

## Product Purpose

Harbor combines file scanning and optional endpoint monitoring in one desktop app. ClamAV scans files and folders manually or on a schedule. Rustinel can supply process and network alerts and managed service controls.

## Operating Context

Users drop or select paths, run a preset, or schedule a scan while Harbor runs in a window or the tray. Scan history lasts until quit. Findings, schedules, quarantine and preferences persist locally.

## Capabilities and Constraints

ClamAV works independently of Rustinel. Keep daemon support, clamscan fallback, signature updates, exclusions, recovery controls and configurable locations. Expose optional monitoring through Protection. Distinguish service state, diagnostic health, log access and saved response settings. Report coverage gaps separately from detections.
