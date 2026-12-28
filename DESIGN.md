# ClamAV UI design

ClamAV UI uses GPUI Kit for navigation, status badges, and scan progress. On macOS 26 and later, GPUI's `NativeView` hosts AppKit glass buttons and an `NSSwitch` for launch at login. Linux and earlier macOS releases use capsule-shaped GPUI Kit buttons and GPUI Kit switches with the same action handlers. The window follows the system appearance. Native file pickers and confirmation dialogs handle file selection and destructive actions.

## Colors

| Role | Light | Dark |
| --- | --- | --- |
| Workspace | `#F6FAFF` | `#142231` |
| Fallback sidebar (80% opacity) | `#DEF0FA` | `#101D2B` |
| Panels | `#FCFEFF` | `#1D3043` |
| Accent | `#0869CC` | `#78CFFF` |

Blue marks the main scan action and active destination. Green indicates positive status. The Scan badge appears during a scan, and the sidebar pairs the local engine version with a short signature status. Hovering over the signature status reveals the publication date. Use amber for coverage warnings and red for detections and destructive actions. Pair status colors with text.

## Layout

On macOS 26 and later, an AppKit `NSGlassEffectView` sits behind the navigation with a 9-point inset and 23-point corner radius. The transparent title bar places the window controls above the brand. Older macOS versions and Linux use a translucent sidebar with blur where supported.

The window opens at 940 × 670 and supports a minimum size of 680 × 480. Below 830 px wide, the sidebar narrows from 210 to 166 px and content padding decreases from 36 to 20 px. The work area scrolls independently of navigation and engine status.

- **Overview** shows the latest scan outcome, local engine status, and the Start at login switch. Quick Scan floats at the bottom of the window.
- **Scan** pairs drag and drop with presets and file pickers. During a scan, the progress ring sits above live counts, expandable findings, and the full current folder path.
- **Scheduled Scans** groups Quick Scan, package presets and custom folders. Each schedule shows its next run and latest result. Users can preview targets, edit timing or run a scan manually.
- **Activity** groups each attempt with its progress, scan coverage, and file actions. A total greater than zero enables the progress bar and percentage.
- **Quarantine** groups each isolated item with its original path, state, and recovery actions.
- **Database** shows the local engine version, signature revision and publication time. It shares the update action with Settings.
- **Settings** groups startup, scan locations, exclusions, and engine configuration into panels.
