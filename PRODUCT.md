# Product

<!-- impeccable:product-schema 1 -->

## Platform

Native desktop on macOS and Linux using Rust and GPUI.

## Users

Everyday desktop users scanning files and reviewing findings.

## Product Purpose

ClamAV UI scans files and folders with a separately installed local ClamAV engine. Users can inspect findings, see gaps in coverage and decide how to handle each file.

## Operating Context

Users drop or pick paths or run a preset scan. Session results last until quit. Quarantine and preferences persist locally.

## Capabilities and Constraints

Keep local daemon support, clamscan fallback, signature updates, configurable locations, exclusions and recovery controls. Distinguish incomplete scans and warnings from detections.
