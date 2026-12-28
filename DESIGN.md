---
name: Harbor
description: Native desktop controls for local scans and optional endpoint monitoring.
colors:
  paper: "#F4F7F6"
  paper-dark: "#101D20"
  surface: "#FFFFFF"
  surface-dark: "#192A2D"
  rail: "#102F33"
  rail-dark: "#0B191C"
  tint: "#E0F3ED"
  tint-dark: "#1D3E3B"
  selection: "#C9EEE1"
  selection-dark: "#245349"
  ink: "#122E31"
  ink-dark: "#EFFBF6"
  muted: "#4C6567"
  muted-dark: "#B5CCCA"
  line: "#D8E4E1"
  line-dark: "#304648"
  accent: "#006E5C"
  accent-dark: "#6EE5BF"
  emphasis: "#005F51"
  emphasis-dark: "#97F2D3"
  seafoam: "#007664"
  seafoam-dark: "#62E1CD"
  danger: "#A02634"
  danger-dark: "#FF9FA9"
  warning: "#874400"
  warning-dark: "#FFC372"
  success: "#006848"
  success-dark: "#69D7AD"
  rail-mint: "#84F1CB"
  rail-text: "#D0E5E3"
  rail-selected: "#22544E"
  rail-hover: "#204548"
  rail-pressed: "#26554F"
  rail-unread: "#FFCD86"
typography:
  headline:
    fontSize: "28px"
    fontWeight: 600
  scan-status:
    fontSize: "28px"
    fontWeight: 700
  section:
    fontSize: "16px"
    fontWeight: 600
  panel-title:
    fontSize: "17px"
    fontWeight: 600
  row-label:
    fontSize: "14px"
    fontWeight: 600
  body:
    fontSize: "14px"
  detail:
    fontSize: "13px"
  status:
    fontSize: "12px"
    fontWeight: 500
rounded:
  tab: "8px"
  control: "9px"
  row: "10px"
  panel: "14px"
  banner: "16px"
spacing:
  tight: "4px"
  small: "8px"
  row: "12px"
  inset: "16px"
  gutter: "36px"
  compact-gutter: "20px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.surface}"
    height: "38px"
    rounded: "{rounded.control}"
    padding: "0 20px"
  button-primary-dark:
    backgroundColor: "{colors.accent-dark}"
    textColor: "{colors.rail-dark}"
  button-primary-hover:
    backgroundColor: "{colors.emphasis}"
  button-primary-pressed:
    backgroundColor: "{colors.success}"
  button-standard:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    height: "34px"
    rounded: "{rounded.control}"
    padding: "0 16px"
  button-outline:
    textColor: "{colors.accent}"
    height: "38px"
    rounded: "{rounded.control}"
  button-danger:
    textColor: "{colors.danger}"
    rounded: "{rounded.control}"
    height: "34px"
  navigation-selected:
    backgroundColor: "{colors.rail-selected}"
    textColor: "{colors.rail-mint}"
    height: "42px"
    rounded: "{rounded.control}"
  tab-selected:
    backgroundColor: "{colors.selection}"
    textColor: "{colors.emphasis}"
    height: "32px"
    rounded: "{rounded.tab}"
  panel:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.panel}"
  link-row:
    height: "50px"
    rounded: "{rounded.row}"
    typography: "{typography.row-label}"
  status-success:
    textColor: "{colors.success}"
    typography: "{typography.status}"
    padding: "4px 8px"
  banner-ready:
    backgroundColor: "{colors.tint}"
    textColor: "{colors.ink}"
    rounded: "{rounded.banner}"
    padding: "24px 26px"
---

# Harbor design system

## Overview

**Creative North Star** “A modern account statement”

Harbor is a native Rust and GPUI application for macOS and Linux. A pine navigation rail anchors the window. In the work area, aligned labels and fine rules make it easy to compare scan results and see what needs attention.

The shield and engraved waves identify Harbor. On Home, the shield gives way to live progress while the scan runs. The status and its next action stay together.

**Key characteristics**

- Persistent navigation with text labels
- Ruled groups of related rows
- Plain-language status beside each signal

## Colors

Follow the window appearance. Each `-dark` token replaces its light counterpart. The rail keeps its mint selection, pale labels and amber unread count in both appearances.

- **Teal** marks the main action and focus ring. Use emphasis for icons and primary hover, mint for selected tabs and a softer tint for the ready state.
- **Spruce ink** carries headings and labels. Muted text carries supporting values. Mineral paper surrounds the brighter panel surfaces.
- **Green** indicates a positive result, **amber** calls for review and **red** marks danger or a destructive action.

**The Status Rule.** Name the state in words wherever color signals risk.

## Typography

Inherit the GPUI theme font on each platform. Use semibold page titles and a bold scan headline. Both start at 28 px. In compact panels the page title drops to 24 px, the Home title to 23 px and the scan headline to 22 px.

Use section headings above groups and panel titles inside them. Keep row labels semibold, supporting values muted and status badges medium weight.

## Layout

The window opens at 940 × 670 and supports 680 × 480. Measurements are logical pixels. The rail stays fixed while the centered work column scrolls vertically, up to 880 px wide.

| Dimension | Default | Compact |
| --- | --- | --- |
| Width below 830 px | 204 px rail, 36 px side insets | 165 px rail, 20 px side insets |
| Height below 610 px | 42 px navigation rows, 22 px vertical insets | 36 px navigation rows, 12 px vertical insets |

Either threshold activates compact panels. Home quick actions shrink from 82 to 62 px high. Let action groups and tabs wrap. Leave 44 px above the brand on macOS and 22 px on Linux.

## Elevation & Depth

Keep the work area flat. A one-pixel border separates a panel from the paper. Matching rules divide its rows without a shadow under each item.

## Shapes

Use the tightest corners on tabs, slightly larger corners on buttons and rows, and the broadest corners on panels and the status banner. Draw icons with rounded strokes. Reserve circles for indicators, selectors and progress.

## Components

- **Navigation.** Pair each rail label with a 19 px icon. Keep the parent selected on detail views. Anchor Settings at the bottom. Show positive counts up to 99, then display “99+”.
- **Actions.** Use a filled button for the next step. When review takes priority, outline the scan preset. Destructive actions use red text on a 9% tint, rising to 14% on hover and 18% when pressed.
- **Controls.** Use GPUI Kit switches for persistent toggles and native dialogs for file selection and confirmation.
- **Home status.** Keep text and actions on the left. Clip the wave lines to the banner and place the shield or progress ring on the right. Reduce the mark from 110 to 74 px in compact panels.
- **Quick actions.** Keep file and folder pickers, history and signature updates directly accessible. Show recommendations only when a specific change is available. Link each recommendation to the relevant control.
- **Rows.** Put the label first, the current value at the right and a chevron at the end of links. Group Protection links under File protection and Live monitoring. Keep status in the row and open administrative controls on the detail page. Use a colored dot and a short label on a 10% tint for status badges.
- **Progress.** Show a percentage only with a positive total. Otherwise rotate a short arc around the scan icon. Pause the motion when the scan pauses.

## Do's and Don'ts

- **Do** distinguish incomplete coverage from a detection.
- **Do** keep scanner availability separate from optional monitoring.
- **Don't** treat a running service as proof of sensor health.
- **Don't** count incomplete transfers as isolated files.
