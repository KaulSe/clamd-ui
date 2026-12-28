use super::*;
use automation::DAYS;
use chrono::{Local, TimeZone, Timelike};
use clamd_integration::schedules::{Job, TARGETS};
use gpui_kit::base::{Dialog, DialogChangeReason};
use gpui_kit::component::checkbox::Checkbox;

pub(super) fn stamp(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%b %d, %H:%M").to_string())
        .unwrap_or_default()
}
fn action(
    t: Palette,
    cx: &Context<Desktop>,
    label: impl Into<SharedString>,
    f: impl Fn(&mut Desktop) + 'static,
) -> controls::Control {
    t.button(
        label,
        cx.listener(move |s, _, _, cx| {
            f(s);
            cx.notify()
        }),
    )
}
fn edit(
    t: Palette,
    cx: &Context<Desktop>,
    j: &Job,
    label: impl Into<SharedString>,
    f: impl Fn(&mut Job) + 'static,
) -> controls::Control {
    let id = j.id.clone();
    action(t, cx, label, move |s| {
        s.schedules.change(|c| {
            if let Some(job) = c.scans.iter_mut().find(|job| job.id == id) {
                f(job)
            }
        })
    })
}
fn frequency(j: &Job) -> String {
    if let Some(span) = &j.interval {
        return format!("Every {span}");
    }
    format!(
        "{} at {}",
        j.weekday.map(|d| DAYS[d as usize]).unwrap_or("Daily"),
        j.time.as_deref().unwrap_or_default()
    )
}
fn root_panel(roots: &[PathBuf], t: Palette, cx: &Context<Desktop>) -> Div {
    let add = action(t, cx, "Add folder…", |s| {
        if let Some(root) = rfd::FileDialog::new().pick_folder() {
            s.schedules.change(|c| {
                let paths = &mut c.discovery.roots;
                if !paths
                    .iter()
                    .any(|p| clamd_integration::schedules::expand(p) == root)
                {
                    paths.push(root)
                }
            })
        }
    });
    let help = "Search these folders for project paths defined in scans.yaml.";
    let mut panel = t
        .panel()
        .p_4()
        .gap_2()
        .child(
            row()
                .justify_between()
                .child(heading(16.).child("Development folders"))
                .child(add),
        )
        .child(t.detail().child(help));
    for (i, p) in roots.iter().enumerate() {
        let path = p.clone();
        panel = panel.child(
            row()
                .id(("root", i))
                .child(t.detail().flex_1().child(p.display().to_string()))
                .child(action(t, cx, "Remove", move |s| {
                    s.schedules
                        .change(|c| c.discovery.roots.retain(|p| p != &path))
                })),
        )
    }
    panel
}
impl Desktop {
    pub(super) fn schedule_page(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let ui = &self.schedules;
        let mut body = column().gap_3();
        if !ui.error.is_empty() {
            return body.child(
                t.panel()
                    .p_4()
                    .gap_2()
                    .child(heading(17.).child("Check schedule configuration"))
                    .child(t.detail().text_color(t.danger).child(ui.error.clone()))
                    .child(
                        t.detail().child(
                            settings::dirs()
                                .config_dir()
                                .join(clamd_integration::schedules::SCANS_FILE)
                                .display()
                                .to_string(),
                        ),
                    )
                    .child(row().child(action(t, cx, "Reload", |s| s.reload_schedules()))),
            );
        }
        let Some(store) = &ui.store else { return body };
        let c = &store.config;
        let mut setup = None;
        if ui.setup() {
            let help = "Choose which dependencies to scan every six hours. You can change these choices later.";
            let mut welcome = t
                .panel()
                .p_4()
                .gap_3()
                .child(heading(19.).child("Set up package scans"))
                .child(t.detail().child(help));
            for (i, name) in [
                "JavaScript · npm, pnpm, Yarn and Bun",
                "Python · environments and pip",
            ]
            .iter()
            .enumerate()
            {
                let on = ui.choices[i];
                welcome = welcome.child(
                    Checkbox::new(("package", i))
                        .label(*name)
                        .checked(on)
                        .on_change(cx.listener(move |s, checked: &bool, _, cx| {
                            s.schedules.choices[i] = *checked;
                            cx.notify()
                        })),
                );
            }
            setup = Some(
                welcome.child(
                    row()
                        .justify_end()
                        .child(action(t, cx, "Skip", |s| s.schedules.complete_setup(false)))
                        .child(
                            action(t, cx, "Save preferences", |s| {
                                s.schedules.complete_setup(true)
                            })
                            .kind(Kind::Primary),
                        ),
                ),
            );
        }
        let add = t.button(
            "New folder scan…",
            cx.listener(|s, _, window, cx| {
                if let Some(paths) = rfd::FileDialog::new()
                    .pick_folders()
                    .filter(|v| !v.is_empty())
                {
                    let id = format!("custom-{}", Local::now().timestamp_millis());
                    let mut job = Job::custom(id, paths);
                    job.name = job.paths[0]
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    s.open_schedule_editor(job, true, window, cx);
                }
            }),
        );
        let help = "Schedules run while Harbor is open, including in the tray. Missed runs catch up once when idle.";
        body = body.child(t.detail().child(help)).child(
            row()
                .flex_wrap()
                .gap_2()
                .child(add.kind(Kind::Primary))
                .child(action(t, cx, "Reload", |s| s.reload_schedules()))
                .child(action(t, cx, "Scan history", |s| s.page = "Activity")),
        );
        for j in &c.scans {
            if ui.setup() && matches!(j.id.as_str(), "javascript" | "python") {
                continue;
            }

            let r = &store.state.records[&j.id];
            let next = r
                .due
                .map(|d| {
                    if d <= Local::now().timestamp() {
                        "Waiting for scanner".into()
                    } else {
                        format!("Next {}", stamp(d))
                    }
                })
                .unwrap_or_else(|| "Disabled".into());
            let run = j.id.clone();
            let job = j.clone();
            let mut panel = t.panel().p_4().gap_2().child(
                row()
                    .justify_between()
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(heading(17.).child(j.title().to_string()))
                            .child(t.detail().child(format!("{} · {next}", frequency(j)))),
                    )
                    .child(
                        edit(t, cx, j, format!("Schedule {}", j.title()), |j| {
                            j.enabled = !j.enabled
                        })
                        .kind(Kind::Switch(j.enabled)),
                    ),
            );
            if let Some(at) = r.attempt {
                panel = panel.child(t.detail().child(format!("{} · {}", stamp(at), r.outcome)))
            }
            panel = panel.child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(action(t, cx, "Run now", move |s| s.run_job(&run, false)))
                    .child(t.button(
                        "Edit…",
                        cx.listener(move |s, _, window, cx| {
                            s.open_schedule_editor(job.clone(), false, window, cx);
                        }),
                    )),
            );
            body = body.child(div().id(SharedString::from(j.id.clone())).child(panel))
        }
        body.children(setup)
            .child(root_panel(&c.discovery.roots, t, cx))
            .child(t.detail().child(format!(
                "Configuration · {}",
                settings::dirs()
                    .config_dir()
                    .join(clamd_integration::schedules::SCANS_FILE)
                    .display()
            )))
    }
}
fn editor(j: &Job, available: &[&'static str], t: Palette, cx: &Context<Desktop>) -> Div {
    let mut timing = row().flex_wrap().gap_2();
    if let Some(span) = &j.interval {
        timing = timing.child(draft_edit(t, cx, "Use fixed time", |j| {
            j.interval = None;
            j.time = Some("09:00".into())
        }));
        let (n, u) = span.split_at(span.len() - 1);
        let n = n.parse::<u32>().unwrap();
        let max = match u {
            "m" => 366 * 1440,
            "h" => 366 * 24,
            _ => 366,
        };
        for (label, v) in [("−", n.saturating_sub(1).max(1)), ("+", (n + 1).min(max))] {
            let value = format!("{v}{u}");
            timing = timing.child(draft_edit(t, cx, label, move |j| {
                j.interval = Some(value.clone())
            }))
        }
        let (unit, limit) = match u {
            "m" => ("h", 366 * 24),
            "h" => ("d", 366),
            _ => ("m", 366 * 1440),
        };
        timing = timing.child(draft_edit(
            t,
            cx,
            match unit {
                "m" => "Use minutes",
                "h" => "Use hours",
                _ => "Use days",
            },
            move |j| j.interval = Some(format!("{}{unit}", n.min(limit))),
        ))
    } else {
        timing = timing
            .child(draft_edit(t, cx, "Use interval", |j| {
                j.interval = Some("6h".into());
                j.time = None;
                j.weekday = None
            }))
            .child(draft_edit(
                t,
                cx,
                j.weekday.map(|v| DAYS[v as usize]).unwrap_or("Daily"),
                |j| {
                    j.weekday = match j.weekday {
                        None => Some(0),
                        Some(6) => None,
                        Some(d) => Some(d + 1),
                    }
                },
            ));
        let time = j.local_time().expect("validated fixed time");
        let (h, m) = (time.hour(), time.minute());
        timing = timing
            .child(draft_edit(t, cx, format!("{h:02} h"), move |j| {
                j.time = Some(format!("{:02}:{m:02}", (h + 1) % 24))
            }))
            .child(draft_edit(t, cx, format!("{m:02} min"), move |j| {
                j.time = Some(format!("{h:02}:{:02}", (m + 1) % 60))
            }))
    }
    let mut content = column()
        .gap_2()
        .pt_2()
        .child(heading(15.).child("Timing"))
        .child(t.detail().child(if j.interval.is_some() {
            "Adjust the interval or choose a fixed local time."
        } else {
            "Click the day, hour or minute to change the local time."
        }))
        .child(timing);
    match j.preset.as_deref() {
        Some("quick") => {
            content.child(t.detail().child("Quick Scan uses the folders in Settings."))
        }
        Some(_) => {
            let mut categories = row().gap_2().flex_wrap();
            for &key in available {
                let on = j.targets.iter().any(|v| v == key);
                categories = categories.child(Checkbox::new(key).checked(on).label(key).on_change(
                    cx.listener(move |s, checked: &bool, _, cx| {
                        if let Some(editor) = &mut s.schedule_editor {
                            let targets = &mut editor.draft.targets;
                            if *checked {
                                if !targets.iter().any(|k| k == key) {
                                    targets.push(key.into());
                                }
                            } else if targets.len() > 1 {
                                targets.retain(|v| v != key);
                            }
                            editor.error.clear();
                            cx.notify();
                        }
                    }),
                ));
            }
            content
                .child(t.detail().child("Choose at least one package category."))
                .child(categories)
        }
        None => {
            for (i, p) in j.paths.iter().enumerate() {
                let path = p.clone();
                let mut item = row()
                    .id(("path", i))
                    .child(t.detail().flex_1().child(p.display().to_string()));
                if j.paths.len() > 1 {
                    item = item.child(draft_edit(t, cx, "Remove", move |j| {
                        j.paths.retain(|p| p != &path)
                    }))
                }
                content = content.child(item)
            }
            content.child(draft_edit(t, cx, "Add folder…", |j| {
                if let Some(path) = rfd::FileDialog::new().pick_folder()
                    && !j.paths.contains(&path)
                {
                    j.paths.push(path)
                }
            }))
        }
    }
}

pub(super) struct ScheduleEditor {
    original: Option<Job>,
    draft: Job,
    error: String,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

fn draft_edit(
    t: Palette,
    cx: &Context<Desktop>,
    label: impl Into<SharedString>,
    change: impl Fn(&mut Job) + 'static,
) -> controls::Control {
    action(t, cx, label, move |s| {
        if let Some(edit) = &mut s.schedule_editor {
            change(&mut edit.draft);
            edit.error.clear();
        }
    })
}

impl Desktop {
    fn open_schedule_editor(
        &mut self,
        job: Job,
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        self.schedule_editor = Some(ScheduleEditor {
            original: (!new).then(|| job.clone()),
            draft: job,
            error: String::new(),
            previous_focus: window.focused(cx),
            focus: focus.clone(),
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_schedule_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.schedule_editor.take()
            && let Some(previous) = editor.previous_focus
        {
            window.focus(&previous, cx);
        }
        cx.notify();
    }

    fn save_schedule_editor(&mut self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.schedule_editor else {
            return;
        };
        let result = (|| {
            let store = self
                .schedules
                .store
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("Schedule configuration is unavailable."))?;
            let mut config = store.config.clone();
            let index = config
                .scans
                .iter()
                .position(|job| job.id == editor.draft.id);
            anyhow::ensure!(
                index.map(|i| &config.scans[i]) == editor.original.as_ref(),
                "This schedule changed on disk. Cancel and reopen it to edit the current version."
            );
            match (index, delete) {
                (Some(i), true) => {
                    config.scans.remove(i);
                }
                (Some(i), false) => config.scans[i] = editor.draft.clone(),
                (None, false) => config.scans.push(editor.draft.clone()),
                (None, true) => return Ok(()),
            }
            store.save(config)
        })();
        match result {
            Ok(()) => self.close_schedule_editor(window, cx),
            Err(error) => {
                editor.error = format!("{error:#}");
                cx.notify();
            }
        }
    }

    pub(super) fn schedule_dialog(
        &self,
        t: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Dialog> {
        let state = self.schedule_editor.as_ref()?;
        let job = &state.draft;
        let new = state.original.is_none();
        let preset = job.preset.as_ref().and_then(|name| {
            self.schedules
                .store
                .as_ref()?
                .config
                .discovery
                .presets
                .get(name)
        });
        let available: Vec<_> = TARGETS
            .into_iter()
            .filter(|key| preset.is_some_and(|p| p.contains_key(*key)))
            .collect();
        let title = if new {
            "New folder scan"
        } else {
            "Edit scheduled scan"
        };
        let mut footer = row().justify_between().gap_2();
        if !new && job.preset.is_none() {
            footer = footer.child(
                t.button(
                    "Delete schedule",
                    cx.listener(|s, _, window, cx| {
                        if confirm("Remove this schedule? Your files will be kept.") {
                            s.save_schedule_editor(true, window, cx);
                        }
                    }),
                )
                .kind(Kind::Danger),
            );
        }
        let buttons = row()
            .gap_2()
            .child(t.button(
                "Cancel",
                cx.listener(|s, _, window, cx| s.close_schedule_editor(window, cx)),
            ))
            .child(
                t.button(
                    if new { "Create scan" } else { "Save changes" },
                    cx.listener(|s, _, window, cx| {
                        s.save_schedule_editor(false, window, cx);
                    }),
                )
                .kind(Kind::Primary),
            );
        let popup =
            t.panel()
                .occlude()
                .w(px(530.))
                .max_w(window.viewport_size().width - px(36.))
                .max_h(window.viewport_size().height - px(48.))
                .p_5()
                .gap_3()
                .child(
                    column().gap_1().child(heading(21.).child(title)).child(
                        t.detail()
                            .child(format!("{} · {}", job.title(), frequency(job))),
                    ),
                )
                .child(
                    div()
                        .id("schedule-editor-fields")
                        .min_h_0()
                        .flex_shrink(1.)
                        .overflow_y_scroll()
                        .child(editor(job, &available, t, cx)),
                )
                .when(!state.error.is_empty(), |d| {
                    d.child(t.detail().text_color(t.danger).child(state.error.clone()))
                })
                .child(footer.child(div().flex_1()).child(buttons));
        let desktop = cx.entity().downgrade();
        Some(
            Dialog::new(cx)
                .accessibility_label(title)
                .focus_handle(state.focus.clone())
                .close_on_backdrop_press(false)
                .on_open_change(move |open, reason, window, cx| {
                    if !open {
                        let _ = desktop.update(cx, |s, cx| match reason {
                            DialogChangeReason::Cancel => s.close_schedule_editor(window, cx),
                            DialogChangeReason::Confirm => {
                                s.save_schedule_editor(false, window, cx)
                            }
                            _ => (),
                        });
                    }
                })
                .backdrop(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(black().opacity(0.38))
                        .occlude(),
                )
                .popup(popup),
        )
    }
}
