use super::*;
use clamd_integration::notifications::{
    Batch, Filter, History, LEVELS, PAGE, Record, SOURCES, STATES,
};
use std::collections::{BTreeMap, HashMap};
type Location = (usize, usize);

#[derive(Default)]
pub(super) struct Center {
    db: Option<History>,
    pub unread: usize,
    pub busy: bool,
    pub pending: Vec<Location>,
    live: HashMap<Location, i64>,
    filter: Filter,
    page: usize,
    count: usize,
    rows: Vec<Record>,
    selected: BTreeMap<i64, Record>,
    error: String,
    feed_error: String,
    reader: Option<mpsc::Receiver<anyhow::Result<Batch>>>,
    next: Option<Instant>,
}
impl Center {
    pub fn new() -> Self {
        let mut c = Self::default();
        match History::open() {
            Ok(db) => {
                c.db = Some(db);
                c.refresh();
            }
            Err(e) => c.error = format!("Cannot open notification history · {e}"),
        }
        c
    }
    pub(super) fn refresh_feed(&mut self) {
        self.next = None;
        self.feed_error.clear();
    }
    pub fn reset(&mut self) {
        self.filter = Filter::default();
        self.page = 0;
        self.selected.clear();
        self.refresh();
    }
    fn refresh(&mut self) {
        let Some(db) = &self.db else { return };
        let result = (|| -> anyhow::Result<()> {
            self.unread = db.unread()?;
            (self.count, self.rows) = db.page(&self.filter, self.page)?;
            if self.rows.is_empty() && self.page > 0 {
                self.page = self.count.saturating_sub(1) / PAGE;
                (_, self.rows) = db.page(&self.filter, self.page)?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            self.error = format!("History unavailable · {e}");
        }
    }
    fn change(&mut self, ids: &[i64], state: usize) {
        if let Some(db) = &mut self.db {
            if let Err(e) = db.update(ids, state) {
                self.error = format!("Could not save status · {e}");
                return;
            }
            for id in ids {
                self.selected.remove(id);
            }
            self.refresh();
        }
    }
    pub fn resolve(&mut self, i: usize, j: usize, state: usize) {
        if let Some(&id) = self.live.get(&(i, j)) {
            self.change(&[id], state);
        }
    }
    fn poll_feed(&mut self, locations: &clamd_integration::rustinel::Locations) -> Option<Batch> {
        self.db.as_ref()?;
        if let Some(rx) = &self.reader {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(_) => Err(anyhow::anyhow!("Reader interrupted")),
                Ok(r) => r,
            };
            self.reader = None;
            self.next = Some(Instant::now() + Duration::from_secs(5));
            match result {
                Ok(b) => {
                    if b.more {
                        self.next = None;
                    }
                    if b.skipped > 0 {
                        self.feed_error =
                            format!("{} malformed Rustinel records skipped", b.skipped);
                    } else if self.feed_error.starts_with("Rustinel unavailable") {
                        self.feed_error.clear();
                    }
                    return Some(b);
                }
                Err(e)
                    if e.downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {}
                Err(e) => self.feed_error = format!("Rustinel unavailable · {e}"),
            }
        }
        if self.next.is_none_or(|t| Instant::now() >= t) {
            let (tx, rx) = mpsc::channel();
            self.reader = Some(rx);
            let locations = locations.clone();
            std::thread::spawn(move || {
                let _ = tx.send(
                    locations
                        .discover()
                        .and_then(|install| History::open()?.ingest(&install)),
                );
            });
        }
        None
    }
}
impl Desktop {
    pub(super) fn poll_center(&mut self) -> bool {
        let c = &mut self.center;
        let old = (c.feed_error.clone(), c.error.clone());
        let mut changed = false;
        if let Some(batch) = c.poll_feed(&self.settings.rustinel)
            && batch.count > 0
        {
            if self.settings.floating_alerts && !self.quitting {
                self.alerts.endpoint(batch);
            }
            changed = true;
        }
        if !c.pending.is_empty()
            && let Some(db) = &mut c.db
        {
            match db.scans(c.pending.iter().map(|&(i, j)| {
                let f = &self.attempts[i].findings[j];
                (f.path.as_path(), f.sig.as_str(), f.hash.as_deref())
            })) {
                Ok(ids) => {
                    c.live.extend(c.pending.drain(..).zip(ids));
                    changed = true;
                    if c.error.starts_with("Unsaved") {
                        c.error.clear();
                    }
                }
                Err(e) => {
                    c.error = format!("Unsaved findings · retrying · {e}");
                }
            }
        }
        if changed {
            c.refresh();
        }
        changed || old.0 != c.feed_error || old.1 != c.error
    }

    fn isolate_selected(&mut self, cx: &mut Context<Self>) {
        if self.center.busy {
            return;
        }
        let targets: Vec<_> = self
            .center
            .selected
            .values()
            .filter(|r| r.eligible())
            .cloned()
            .collect();
        let total = targets.len();
        if total == 0
            || !confirm(&format!(
                "Quarantine {total} selected ClamAV files? Each file will be verified again. Changed files and other alerts will be skipped."
            ))
        {
            return;
        }
        self.quarantine_records(targets, cx);
    }

    fn quarantine_records(&mut self, targets: Vec<Record>, cx: &mut Context<Self>) {
        let total = targets.len();
        let locations: HashMap<_, _> = self.center.live.iter().map(|(&l, &id)| (id, l)).collect();
        for r in &targets {
            if let Some(&(i, j)) = locations.get(&r.id) {
                let f = &self.attempts[i].findings[j];
                if f.action.is_some() {
                    self.notice =
                        "A selected file is already being handled. Refresh your selection.".into();
                    cx.notify();
                    return;
                }
            }
        }
        for r in &targets {
            if let Some(&(i, j)) = locations.get(&r.id) {
                self.attempts[i].findings[j].action = Some("Verifying transfer…".into());
            }
        }
        let settings = self.settings.clone();
        self.center.busy = true;
        self.notice = format!("Verifying {total} files…");
        cx.spawn(async move |view, cx| {
            let mut ok = 0;
            let mut failure = None;
            for (index, r) in targets.into_iter().enumerate() {
                let id = r.id;
                let settings = settings.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        Vault::open()?.isolate(
                            &r.subject,
                            r.hash
                                .as_deref()
                                .ok_or_else(|| anyhow::anyhow!("Rescan before quarantine"))?,
                            &r.title,
                            |copy| scan::confirm_detection(&settings, copy, &r.title),
                        )
                    })
                    .await;
                let success = result.is_ok();
                if let Err(e) = result {
                    failure = Some(e.to_string());
                } else {
                    ok += 1;
                }
                let _ = view.update(cx, |s: &mut Desktop, cx| {
                    if let Some(&(i, j)) = locations.get(&id) {
                        s.attempts[i].findings[j].action = success.then(|| "Quarantined".into());
                    }
                    if success {
                        s.center.change(&[id], 2);
                    }
                    s.notice = format!("Checked {} of {total} · {ok} quarantined", index + 1);
                    cx.notify()
                });
            }
            let _ = view.update(cx, |s, cx| {
                s.center.busy = false;
                s.quarantine = load_quarantine();
                if let Some(e) = failure {
                    s.notice = format!("{ok} of {total} quarantined · Last error · {e}");
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn notifications(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let c = &self.center;
        let mut body = column().gap_3();
        for message in [&c.error, &c.feed_error] {
            if !message.is_empty() {
                body = body.child(t.detail().text_color(t.danger).child(message.clone()));
            }
        }
        let mut panel = t.panel().p_4().gap_2().child(
            row()
                .flex_wrap()
                .child(heading(18.).child(format!("{} unread", c.unread)))
                .child(
                    t.detail()
                        .child(format!("{} matching · Highest severity first", c.count)),
                )
                .child(div().flex_1())
                .child(
                    Button::new("reset")
                        .ghost()
                        .label("Reset filters")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.center.reset();
                            cx.notify()
                        })),
                ),
        );
        for (index, (name, labels, active)) in [
            ("Source", &SOURCES[..], c.filter.source),
            ("Severity", &LEVELS[..], c.filter.level),
            ("Status", &STATES[..], c.filter.state),
        ]
        .into_iter()
        .enumerate()
        {
            let mut line = row()
                .gap_1()
                .flex_wrap()
                .child(t.detail().w(px(62.)).child(name));
            for (pos, label) in std::iter::once("All")
                .chain(labels.iter().copied())
                .enumerate()
            {
                let value = pos.checked_sub(1);
                let on = active == value;
                line = line.child(
                    Button::new(("filter", index * 10 + pos))
                        .ghost()
                        .small()
                        .rounded(px(9.))
                        .px_2()
                        .aria_selected(on)
                        .label(label)
                        .when(on, |b| b.bg(t.selection).text_color(t.accent))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let c = &mut s.center;
                            match index {
                                0 => c.filter.source = value,
                                1 => c.filter.level = value,
                                _ => c.filter.state = value,
                            }
                            c.page = 0;
                            c.selected.clear();
                            c.refresh();
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(line);
        }
        body = body.child(panel);
        if c.rows.is_empty() {
            return body.child(
                t.panel()
                    .p_4()
                    .gap_2()
                    .child(heading(16.).child("No matching findings"))
                    .child(t.detail().child(
                        "New ClamAV detections and accessible Rustinel alerts appear here.",
                    )),
            );
        }
        let selected = c.selected.len();
        let eligible = c.selected.values().filter(|r| r.eligible()).count();
        let mut actions = row().flex_wrap().gap_2().child(
            t.button(
                "Select all",
                cx.listener(|s, _, _, cx| {
                    let c = &mut s.center;
                    if let Some(db) = &c.db {
                        match db.all(&c.filter) {
                            Ok(rows) => c.selected = rows.into_iter().map(|r| (r.id, r)).collect(),
                            Err(e) => {
                                c.selected.clear();
                                c.error = e.to_string();
                            }
                        }
                    }
                    cx.notify()
                }),
            )
            .in_window(),
        );
        if selected > 0 {
            actions = actions.child(
                t.button(
                    format!("Clear ({selected})"),
                    cx.listener(|s, _, _, cx| {
                        s.center.selected.clear();
                        cx.notify()
                    }),
                )
                .in_window(),
            );
            if !c.busy && c.selected.values().any(|r| r.state == 0) {
                actions = actions.child(
                    t.button(
                        "Mark reviewed",
                        cx.listener(|s, _, _, cx| {
                            let ids: Vec<_> = s.center.selected.keys().copied().collect();
                            s.center.change(&ids, 1);
                            cx.notify()
                        }),
                    )
                    .in_window(),
                );
            }
            if !c.busy && eligible > 0 {
                actions = actions.child(
                    t.button(
                        format!("Quarantine ({eligible})"),
                        cx.listener(|s, _, _, cx| s.isolate_selected(cx)),
                    )
                    .kind(Kind::Primary)
                    .in_window(),
                );
            }
        }
        let pages = c.count.div_ceil(PAGE);
        actions = actions
            .child(div().flex_1())
            .child(t.detail().child(format!("{} / {pages}", c.page + 1)));
        for (label, page) in [
            ("Previous", c.page.saturating_sub(1)),
            ("Next", (c.page + 1).min(pages - 1)),
        ] {
            if page != c.page {
                actions = actions.child(
                    t.button(
                        label,
                        cx.listener(move |s, _, _, cx| {
                            s.center.page = page;
                            s.center.refresh();
                            cx.notify()
                        }),
                    )
                    .in_window(),
                );
            }
        }
        let mut list = t.panel().p_3().gap_2().child(actions);
        for r in &c.rows {
            let id = r.id;
            let on = c.selected.contains_key(&id);
            let severity = match r.level {
                5 => t.danger,
                4 => t.warning,
                _ => t.muted,
            };
            let time = chrono::DateTime::parse_from_rfc3339(&r.time)
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%b %d, %Y · %H:%M:%S")
                        .to_string()
                })
                .unwrap_or_else(|_| r.time.clone());
            let item = row()
                .id(("notification", id as usize))
                .rounded(px(10.))
                .p_2()
                .cursor_pointer()
                .when(on, |d| d.bg(t.selection))
                .hover(|d| d.bg(t.tint))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let c = &mut s.center;
                    if c.selected.remove(&id).is_none()
                        && let Some(row) = c.rows.iter().find(|r| r.id == id)
                    {
                        c.selected.insert(id, row.clone());
                    }
                    cx.notify()
                }))
                .child(
                    div()
                        .size(px(18.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(if on { t.accent } else { t.muted })
                        .when(on, |d| {
                            d.bg(t.accent)
                                .text_color(rgb(0xffffff))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child("✓")
                        }),
                )
                .child(
                    column()
                        .flex_1()
                        .gap_1()
                        .child(
                            row()
                                .gap_2()
                                .flex_wrap()
                                .child(t.status(LEVELS[r.level], severity))
                                .child(t.detail().child(SOURCES[r.source]))
                                .child(t.detail().child(time))
                                .child(div().flex_1())
                                .child(
                                    heading(12.)
                                        .text_color(if r.state == 0 { t.accent } else { t.muted })
                                        .child(STATES[r.state]),
                                ),
                        )
                        .child(heading(15.).whitespace_normal().child(r.title.clone()))
                        .child(
                            t.detail()
                                .whitespace_normal()
                                .child(r.subject.display().to_string()),
                        ),
                );
            list = list.child(t.rule()).child(item);
        }
        body.child(list)
    }
}
