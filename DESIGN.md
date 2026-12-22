---
name: ClamAV UI
description: Native desktop file scanning and review
colors:
  paper: "#ffffff"
  paper-dark: "#191d27"
  rail: "#f2f5fb"
  rail-dark: "#121620"
  tint: "#f1f6ff"
  tint-dark: "#202c44"
  selection: "#dce7ff"
  selection-dark: "#2a406a"
  ink: "#16213b"
  ink-dark: "#f1f5ff"
  muted: "#52627c"
  muted-dark: "#aabbd5"
  line: "#d6dfea"
  line-dark: "#384356"
  accent: "#234fcb"
  accent-dark: "#99baff"
  danger: "#b32538"
  danger-dark: "#ff929a"
  warning: "#915000"
  warning-dark: "#ffc372"
  success: "#087855"
  success-dark: "#69d7ad"
  primary: "#295bdc"
  primary-hover: "#1944be"
typography:
  page: {fontSize: "27px", fontWeight: 600}
  prompt: {fontSize: "19px", fontWeight: 600}
  title: {fontSize: "18px", fontWeight: 600}
  section: {fontSize: "17px", fontWeight: 600}
  row: {fontSize: "15px", fontWeight: 600}
  body: {fontSize: "14px", fontWeight: 400}
  control: {fontSize: "14px", fontWeight: 500}
  button: {fontSize: "13px", fontWeight: 500}
  detail: {fontSize: "13px", fontWeight: 400}
rounded:
  control: "7px"
spacing:
  tight: "4px"
  icon: "8px"
  row: "12px"
  group: "16px"
components:
  choose-files:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.paper}"
    typography: "{typography.control}"
    rounded: "{rounded.control}"
    height: "38px"
    padding: "0 12px"
  choose-files-hover:
    backgroundColor: "{colors.primary-hover}"
  choose-folder:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.control}"
    rounded: "{rounded.control}"
    height: "38px"
  button:
    backgroundColor: "{colors.paper}"
    textColor: "{colors.ink}"
    typography: "{typography.button}"
    rounded: "{rounded.control}"
    height: "34px"
  button-hover:
    backgroundColor: "{colors.selection}"
  button-active:
    backgroundColor: "{colors.tint}"
  navigation-selected:
    backgroundColor: "{colors.selection}"
    textColor: "{colors.accent}"
    rounded: "{rounded.control}"
    height: "40px"
  progress:
    backgroundColor: "{colors.selection}"
    height: "6px"
---

# Design System: ClamAV UI

## Overview

**Creative North Star: "A quiet native file utility"**

Keep the file and its next action close together. A cool slate sidebar holds destinations and engine status while the main pane gives each scan room for its scope and results.

A folder framed by scan brackets marks the drop target. The same blue follows the user into Session as files are processed.

**Key Characteristics:**
- Persistent navigation with labeled icons
- Flat rows with aligned actions
- Immediate feedback on focus, drag and selection

## Colors

Use the paired dark tokens for dark and vibrant dark windows. The solid cobalt file picker keeps its white label in both appearances. Accent marks the active destination, focus border and progress fill. Muted text carries paths and scope.

**The status rule.** Use amber for incomplete coverage and warnings, red for detections and destructive actions, and green for current signatures or a completed scan with no warnings or findings.

## Typography

Inherit the GPUI font. Use semibold headings to separate page, section and row titles. Pair regular detail text with medium button labels so actions stand out beside paths.

## Layout

The window opens at 940 × 670 and supports 680 × 480. Center the scrolling content column at a maximum width of 880 px. Below 830 px, narrow the sidebar from 210 to 166 px and reduce horizontal content padding from 36 to 20 px. Keep all four destinations visible.

## Elevation & Depth

Use flat surfaces without shadows. A single pixel line separates the rail from paper and divides related rows. Tint groups the drop target and notices.

## Shapes

Use softly rounded controls and a wider curve on the drop target. Round the ends of the progress track. Draw small icons with round joins and caps.

## Components

- **Drop target** — Center the 80 × 61 px folder over the prompt and paired native picker actions. On drag, switch from tint to selection and outline in accent.
- **Controls** — Show a one-pixel accent border on focus. Selected navigation adds semibold type. Preset buttons share a minimum width of 112 px.
- **Session** — Show processed counts immediately. Add a proportional track and percentage only when the total is known and positive.

## Do's and Don'ts

- Do pair every preset with its current scope.
- Do label scan outcomes in words.
- Don't imply a clean scan when coverage is incomplete.
- Don't animate idle controls.
