use super::*;
use clamd_integration::notifications::{Batch, LEVELS};

#[derive(Clone, Debug)]
enum Notice {
    Scan { attempt: usize, first: usize },
    Endpoint { rule: String, level: usize },
    Group { count: usize, highest: usize },
    Preview,
}
impl Notice {
    fn stats(&self) -> (usize, usize) {
        match self {
            Self::Preview => (0, 0),
            Self::Scan { .. } => (1, 4),
            Self::Endpoint { level, .. } => (1, *level),
            Self::Group { count, highest } => (*count, *highest),
        }
    }
    fn merge(&mut self, other: Self) {
        let (a, x) = self.stats();
        let (b, y) = other.stats();
        *self = Self::Group {
            count: a + b,
            highest: x.max(y),
        };
    }
}

// One pending summary, independent of how many sources or scans contribute.
#[derive(Default)]
struct Queue {
    pending: Option<Notice>,
    next_open: Option<Instant>,
}
impl Queue {
    fn push(&mut self, n: Notice) {
        if let Some(old) = &mut self.pending {
            old.merge(n)
        } else {
            self.pending = Some(n)
        }
    }
    fn take(&mut self, now: Instant) -> Option<Notice> {
        if self.next_open.is_some_and(|time| time > now) {
            return None;
        }
        let n = self.pending.take()?;
        self.next_open = Some(now + Duration::from_secs(30));
        Some(n)
    }
}
struct Visible {
    handle: AnyWindowHandle,
    popup: Entity<Popup>,
    deadline: Instant,
    preview: bool,
}
#[derive(Default)]
pub(super) struct Alerts {
    queue: Queue,
    preview: bool,
    opening: bool,
    visible: Option<Visible>,
}
impl Alerts {
    pub(super) fn preview(&mut self) {
        if self.visible.is_none() && !self.opening {
            self.preview = true;
        }
    }
    pub(super) fn finding(&mut self, attempt: usize, first: usize) {
        self.queue.push(Notice::Scan { attempt, first });
    }
    pub(super) fn endpoint(&mut self, b: Batch) {
        if b.count == 1 {
            self.queue.push(Notice::Endpoint {
                rule: b.rule,
                level: b.highest,
            })
        } else if b.count > 1 {
            self.queue.push(Notice::Group {
                count: b.count,
                highest: b.highest,
            })
        }
    }
    fn next(&mut self, enabled: bool, cx: &mut App) -> Option<Notice> {
        if !enabled {
            self.queue = Queue::default();
        }
        if let Some(v) = &mut self.visible {
            let open = v.handle.update(cx, |_, w, _| {
                if w.is_window_hovered() {
                    v.deadline = Instant::now() + Duration::from_secs(12);
                }
                if (!enabled && !v.preview) || Instant::now() >= v.deadline {
                    w.remove_window();
                    return false;
                }
                true
            });
            if open.unwrap_or(false) {
                if !v.preview
                    && let Some(n) = self.queue.pending.take()
                {
                    v.popup.update(cx, |p, cx| {
                        p.0.merge(n);
                        cx.notify()
                    });
                }
                return None;
            }
            self.visible = None;
        }
        if self.opening {
            return None;
        }
        if std::mem::take(&mut self.preview) {
            return Some(Notice::Preview);
        }
        self.queue.take(Instant::now())
    }
}
pub(super) fn tick(desktop: &Entity<Desktop>, cx: &mut App) {
    let Some(event) = desktop.update(cx, |s, cx| s.alerts.next(s.settings.floating_alerts, cx))
    else {
        return;
    };
    let Some(display) = cx.primary_display() else {
        return;
    };
    let area = display.visible_bounds();
    let dimensions = size(px(398.), px(182.));
    let origin = point(
        area.right() - dimensions.width - px(16.),
        area.bottom() - dimensions.height - px(16.),
    );
    let preview = matches!(event, Notice::Preview);
    desktop.update(cx, |s, _| s.alerts.opening = true);
    let task = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, dimensions))),
            display_id: Some(display.id()),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            is_movable: false,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        cx,
        move |_, cx| cx.new(|_| Popup(event)),
    );
    let desktop = desktop.clone();
    cx.spawn(async move |cx| {
        let result = task.await;
        desktop.update(cx, |s, _| {
            s.alerts.opening = false;
            match result {
                Ok((handle, popup)) => {
                    s.alerts.visible = Some(Visible {
                        handle,
                        popup,
                        deadline: Instant::now() + Duration::from_secs(12),
                        preview,
                    })
                }
                Err(error) => eprintln!("Could not show finding alert: {error:#}"),
            }
        });
    })
    .detach();
}

struct Popup(Notice);

impl Popup {
    fn review(&self, isolate: bool, window: &mut Window, cx: &mut Context<Self>) {
        let desktop = cx.global::<DesktopSession>().desktop.clone();
        desktop.update(cx, |s, cx| {
            match self.0 {
                Notice::Scan { attempt, first } => {
                    s.page = "Activity";
                    s.attempts[attempt].finding_page = first / 12;
                    if isolate && s.attempts[attempt].findings[first].hash.is_some() {
                        s.quarantine_finding(attempt, first, cx);
                    }
                }
                Notice::Endpoint { .. } => {
                    s.page = "Rustinel";
                    s.rustinel.invalidate();
                }
                Notice::Group { .. } => {
                    s.page = "Notifications";
                    s.center.reset();
                }
                Notice::Preview => s.page = "Settings",
            }
            cx.notify();
        });
        window.remove_window();
        cx.defer(show_desktop);
    }
}

impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desktop = cx.global::<DesktopSession>().desktop.read(cx);
        let (source, title, detail, can_isolate) = match &self.0 {
            Notice::Scan { attempt, first } => {
                let f = &desktop.attempts[*attempt].findings[*first];
                (
                    "ClamAV  ·  Threat detected",
                    f.path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    f.sig.clone(),
                    f.hash.is_some() && f.action.is_none(),
                )
            }
            Notice::Group { count, highest } => (
                "Notification Center",
                format!("{count} new findings"),
                format!("Highest severity · {}", LEVELS[*highest]),
                false,
            ),
            Notice::Endpoint { rule, level } => (
                "Rustinel  ·  Security alert",
                rule.clone(),
                format!("{} severity", LEVELS[*level]),
                false,
            ),
            Notice::Preview => (
                "ClamAV  ·  Preview",
                "sample-attachment.zip".into(),
                "Example detection · No action needed".into(),
                false,
            ),
        };
        let endpoint = matches!(self.0, Notice::Endpoint { .. });
        let accent = rgb(if endpoint { 0xffcc79 } else { 0xff928a });
        let muted = rgb(0xb8c3d6);
        let button = |label: &'static str, primary: bool| {
            row()
                .id(label)
                .justify_center()
                .gap_1()
                .cursor_pointer()
                .rounded(px(9.))
                .h(px(32.))
                .px_3()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(if primary {
                    rgb(0xd5e6ff)
                } else {
                    rgb(0x303d52)
                })
                .text_color(if primary {
                    rgb(0x142440)
                } else {
                    rgb(0xf4f7ff)
                })
                .hover(move |s| {
                    s.bg(if primary {
                        rgb(0xffffff)
                    } else {
                        rgb(0x415270)
                    })
                })
                .when(label == "Quarantine", |r| {
                    r.child(icon("Quarantine", 15., rgb(0x142440)))
                })
                .child(label)
        };
        let preview = matches!(self.0, Notice::Preview);
        let actions = row()
            .gap_2()
            .justify_end()
            .child(
                button(
                    if preview {
                        "Dismiss"
                    } else if matches!(self.0, Notice::Group { .. }) {
                        "Review all"
                    } else {
                        "Review"
                    },
                    !can_isolate,
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if preview {
                        w.remove_window()
                    } else {
                        s.review(false, w, cx)
                    }
                })),
            )
            .when(can_isolate, |r| {
                r.child(
                    button("Quarantine", true)
                        .on_click(cx.listener(|s, _, w, cx| s.review(true, w, cx))),
                )
            });
        div().size_full().child(
            column()
                .size_full()
                .justify_between()
                .p(px(17.))
                .rounded(px(15.))
                .border_1()
                .border_color(rgb(0x435169))
                .bg(rgb(0x162134))
                .text_color(rgb(0xf5f8ff))
                .child(
                    row()
                        .gap_2()
                        .child(icon("brand", 18., muted))
                        .child(heading(13.).text_color(muted).child(source))
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("close-alert")
                                .cursor_pointer()
                                .rounded_full()
                                .size(px(23.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(rgb(0x435169)))
                                .text_color(muted)
                                .child("×")
                                .on_click(|_, w, _| w.remove_window()),
                        ),
                )
                .child(
                    row()
                        .child(
                            row()
                                .justify_center()
                                .size(px(43.))
                                .flex_shrink_0()
                                .rounded(px(14.))
                                .bg(if endpoint {
                                    rgb(0x46392e)
                                } else {
                                    rgb(0x4b2e3b)
                                })
                                .child(icon(
                                    if endpoint { "Rustinel" } else { "warning" },
                                    25.,
                                    accent,
                                )),
                        )
                        .child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(heading(17.).truncate().child(clean(&title)))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(accent)
                                        .child(clean(&detail)),
                                ),
                        ),
                )
                .child(actions),
        )
    }
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(160)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Notice, Queue, clean};
    use std::time::{Duration, Instant};
    #[test]
    fn thousand_mixed_findings_one_summary() {
        let mut q = Queue::default();
        for first in 0..999 {
            q.push(Notice::Scan {
                attempt: first / 100,
                first,
            });
        }
        q.push(Notice::Endpoint {
            rule: "Urgent".into(),
            level: 5,
        });
        let now = Instant::now();
        assert_eq!(q.take(now).unwrap().stats(), (1000, 5));
        assert!(q.pending.is_none());
        for first in 0..500 {
            q.push(Notice::Scan { attempt: 12, first });
            assert!(
                q.take(now + Duration::from_millis(first as u64 * 40))
                    .is_none()
            );
        }
        assert_eq!(
            q.take(now + Duration::from_secs(30)).unwrap().stats(),
            (500, 4)
        );
    }
    #[test]
    fn filenames_cannot_reorder_or_add_lines() {
        assert_eq!(clean("invoice\u{202e}.pdf\n.exe"), "invoice.pdf.exe");
    }
}
