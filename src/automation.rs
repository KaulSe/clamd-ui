use super::*;
use chrono::Local;

pub(super) const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Desktop {
    pub(super) fn automation_settings(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let floating = self.settings.floating_alerts;
        let results = self.settings.notifications;
        let floats = t
            .button(
                "Floating finding alerts",
                cx.listener(move |s, _, _, cx| {
                    s.settings.floating_alerts = !floating;
                    s.save();
                    cx.notify();
                }),
            )
            .kind(Kind::Switch(floating));
        let summaries = t
            .button(
                "Scan result notifications",
                cx.listener(move |s, _, _, cx| {
                    s.settings.notifications = !results;
                    if s.settings.notifications {
                        request_permission();
                    }
                    s.save();
                    cx.notify();
                }),
            )
            .kind(Kind::Switch(results));
        let float_hint = "Show file names and monitoring alerts in a corner of the screen, even when the window is closed.";
        let summary_hint = "Send a desktop notification when a scan ends. Floating alerts replace this summary when a scan finds threats.";
        t.panel()
            .p_4()
            .gap_3()
            .child(heading(17.).child("Notifications"))
            .child(
                row()
                    .child(heading(14.).flex_1().child("Floating finding alerts"))
                    .child(t.button("Preview", cx.listener(|s, _, _, _| s.alerts.preview())))
                    .child(floats),
            )
            .child(t.detail().child(float_hint))
            .child(t.rule())
            .child(
                row()
                    .child(heading(14.).flex_1().child("Scan result notifications"))
                    .child(summaries),
            )
            .child(t.detail().child(summary_hint))
    }
}

pub(super) fn notify_result(status: &str, findings: usize, warnings: usize) {
    if status == "Canceled" && findings == 0 {
        return;
    }
    let title = if findings > 0 {
        "Threats detected"
    } else if status == "Completed" {
        "Scan complete"
    } else {
        "Scan interrupted"
    };
    let body = format!("{status} · {findings} detections · {warnings} coverage warnings");
    deliver(title, &body);
}

#[cfg(target_os = "linux")]
fn request_permission() {}

#[cfg(target_os = "linux")]
fn deliver(title: &str, body: &str) {
    let title = title.to_owned();
    let body = body.to_owned();
    std::thread::spawn(move || {
        if let Err(error) = std::process::Command::new("notify-send")
            .args(["--app-name=Harbor", "--", &title, &body])
            .status()
            .and_then(|status| {
                if status.success() {
                    Ok(())
                } else {
                    Err(std::io::Error::other(status.to_string()))
                }
            })
        {
            eprintln!("Desktop notification failed: {error}");
        }
    });
}

#[cfg(target_os = "macos")]
use objc2_foundation::NSObjectProtocol;
#[cfg(target_os = "macos")]
use objc2_user_notifications::*;

#[cfg(target_os = "macos")]
fn center() -> Option<objc2::rc::Retained<UNUserNotificationCenter>> {
    objc2_foundation::NSBundle::mainBundle().bundleIdentifier()?;
    let center = UNUserNotificationCenter::currentNotificationCenter();
    thread_local! {
        static DELEGATE: objc2::rc::Retained<NotificationDelegate> =
            unsafe { objc2::msg_send![<NotificationDelegate as objc2::ClassType>::class(), new] };
    }
    DELEGATE.with(|delegate| {
        center.setDelegate(Some(objc2::runtime::ProtocolObject::from_ref(&**delegate)))
    });
    Some(center)
}

#[cfg(target_os = "macos")]
fn request_permission() {
    if let Some(center) = center() {
        let completion = block2::RcBlock::new(|granted: objc2::runtime::Bool, _| {
            if !granted.as_bool() {
                eprintln!("ClamAV notification permission was not granted");
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert,
            &completion,
        );
    }
}

#[cfg(target_os = "macos")]
fn deliver(title: &str, body: &str) {
    use objc2_foundation::NSString;
    if let Some(center) = center() {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let id = NSString::from_str(&format!(
            "scan-{}",
            Local::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let request =
            UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
        let completion = block2::RcBlock::new(|error: *mut objc2_foundation::NSError| {
            if let Some(error) = unsafe { error.as_ref() } {
                eprintln!("Desktop notification failed: {error}");
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&completion));
    }
}

#[cfg(target_os = "macos")]
objc2::define_class!(
    #[unsafe(super(objc2_foundation::NSObject))]
    #[name = "ClamdUINotificationDelegate"]
    struct NotificationDelegate;

    unsafe impl NSObjectProtocol for NotificationDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for NotificationDelegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        #[allow(non_snake_case)]
        fn userNotificationCenter_willPresentNotification_withCompletionHandler(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion_handler
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }
    }
);

use clamd_integration::{
    discovery::{self, Found},
    schedules::{Config, Job, Store},
};

pub(super) struct Schedules {
    pub store: Option<Store>,
    lock: Option<std::fs::File>,
    pub error: String,
    pub choices: [bool; 2],
    running: Option<String>,
    finding: Option<mpsc::Receiver<Found>>,
    checked: Option<Instant>,
}
impl Schedules {
    pub fn open(load_error: &str) -> Self {
        let mut s = Self {
            store: None,
            lock: None,
            error: String::new(),
            choices: [false; 2],
            running: None,
            finding: None,
            checked: None,
        };
        if load_error.is_empty() {
            s.reload()
        } else {
            s.error = format!("Cannot load settings.yaml. {load_error}")
        }
        s
    }
    pub(super) fn next_run(&self) -> String {
        if !self.error.is_empty() {
            return "Check configuration".into();
        }
        let Some(store) = &self.store else {
            return "Unavailable".into();
        };
        let next = store
            .config
            .scans
            .iter()
            .filter(|j| j.enabled)
            .filter_map(|j| Some((store.state.records.get(&j.id)?.due?, j.title())))
            .min();
        match next {
            Some((due, name)) if due <= Local::now().timestamp() => format!("{name} · Waiting"),
            Some((due, name)) => format!("{name} · {}", scheduled_scans::stamp(due)),
            None => "Set up a schedule".into(),
        }
    }
    pub fn setup(&self) -> bool {
        self.store.as_ref().is_some_and(|s| s.state.setup)
    }
    pub fn reload(&mut self) {
        let result = if let Some(store) = &mut self.store {
            store.reload().and_then(|_| store.persist())
        } else {
            if self.lock.is_none() {
                match Store::acquire_lock() {
                    Ok(lock) => self.lock = Some(lock),
                    Err(e) => {
                        self.error = format!("{e:#}");
                        return;
                    }
                }
            }
            Store::open().map(|store| self.store = Some(store))
        };
        self.error = result.err().map(|e| format!("{e:#}")).unwrap_or_default();
    }
    pub fn change(&mut self, edit: impl FnOnce(&mut Config)) {
        let Some(store) = &mut self.store else { return };
        if !self.error.is_empty() {
            return;
        }
        let mut config = store.config.clone();
        edit(&mut config);
        if let Err(e) = store.save(config) {
            self.error = format!("{e:#}")
        }
    }
    pub fn complete_setup(&mut self, save: bool) {
        if save {
            let choices = self.choices;
            self.change(|c| {
                for j in &mut c.scans {
                    match j.id.as_str() {
                        "javascript" => j.enabled = choices[0],
                        "python" => j.enabled = choices[1],
                        _ => (),
                    }
                }
            })
        }
        if self.error.is_empty()
            && let Some(s) = &mut self.store
        {
            s.state.setup = false;
            if let Err(e) = s.persist() {
                s.state.setup = true;
                self.error = e.to_string()
            }
        }
    }
    pub(super) fn finish(&mut self, status: &str, findings: usize, warnings: usize) {
        if let Some(id) = self.running.take()
            && let Some(s) = &mut self.store
            && let Some(j) = s.config.scans.iter().find(|j| j.id == id)
        {
            let result = format!("{status} · {findings} detections · {warnings} warnings");
            s.state.finish(
                j,
                result,
                status == "Completed" && warnings == 0,
                Local::now(),
            );
            if let Err(e) = s.persist() {
                self.error = format!("{e:#}")
            }
        }
    }
    pub fn automatic(&self) -> bool {
        self.running.as_ref().is_some_and(|id| {
            self.store
                .as_ref()
                .is_some_and(|s| s.state.is_automatic(id))
        })
    }
}
fn worker(
    job: Job,
    config: Config,
    settings: Settings,
    stop: Arc<AtomicBool>,
) -> mpsc::Receiver<Found> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(discovery::resolve(
            &job,
            &config.discovery,
            &settings,
            &stop,
        ));
    });
    rx
}
impl Desktop {
    pub(super) fn reload_schedules(&mut self) {
        if self.schedules.store.is_none() {
            match Settings::load() {
                Ok(settings) => self.settings = settings,
                Err(e) => {
                    self.schedules.error = format!("Cannot load settings.yaml. {e:#}");
                    return;
                }
            }
        }
        self.schedules.reload();
    }
    pub(super) fn run_job(&mut self, id: &str, auto: bool) {
        if self.quitting || self.active.load(Ordering::SeqCst) {
            self.notice = "A scan is already running.".into();
            return;
        }
        let Some(s) = &mut self.schedules.store else {
            return;
        };
        if !auto {
            match s.reload() {
                Err(e) => {
                    self.schedules.error = format!("{e:#}");
                    return;
                }
                Ok(true) => {
                    self.notice = "Schedule changed on disk. Review it before running.".into();
                    return;
                }
                _ => (),
            }
        }
        let Some(j) = s.config.scans.iter().find(|j| j.id == id).cloned() else {
            return;
        };
        if auto && !j.enabled {
            return;
        }
        let before = s.state.clone();
        s.state.begin(&j, auto, Local::now());
        if let Err(e) = s.persist() {
            s.state = before;
            self.schedules.error = format!("{e:#}");
            return;
        }
        let c = s.config.clone();
        self.active.store(true, Ordering::SeqCst);
        self.begin_attempt(
            &format!(
                "{} · {}",
                j.title(),
                if auto { "Scheduled" } else { "Manual" }
            ),
            vec![],
        );
        self.attempts.last_mut().unwrap().location = "Finding scan targets…".into();
        self.schedules.running = Some(j.id.clone());
        self.schedules.finding = Some(worker(j, c, self.settings.clone(), self.cancel.clone()));
        if !auto {
            self.page = "Scan"
        }
    }
    pub(super) fn poll_discovery(&mut self) {
        let Some(rx) = &self.schedules.finding else {
            return;
        };
        let result = rx.try_recv();
        if matches!(result, Err(mpsc::TryRecvError::Empty)) {
            return;
        }
        self.schedules.finding = None;
        let a = self.attempts.last_mut().unwrap();
        let status = if self.cancel.load(Ordering::Relaxed) {
            "Canceled"
        } else if let Ok(found) = result {
            a.warning_count = found.warning_count;
            a.errors = found.warnings;
            if !found.paths.is_empty() {
                a.roots = found.paths.clone();
                self.launch_worker(found.paths, false);
                return;
            }
            "No targets found"
        } else {
            "Discovery failed"
        };
        let _ = self.tx.try_send(Event::End(status.into()));
    }
    pub(super) fn run_due_scan(&mut self) -> bool {
        if self.quitting
            || self.active.load(Ordering::Relaxed)
            || self
                .schedules
                .checked
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        self.schedules.checked = Some(Instant::now());
        let Some(store) = &mut self.schedules.store else {
            return false;
        };
        if !self.schedules.error.is_empty() {
            return false;
        }
        let changed = match store.reload() {
            Ok(changed) => changed,
            Err(e) => {
                self.schedules.error = format!("{e:#}");
                return true;
            }
        };
        if let Some(id) = store.state.due(Local::now().timestamp()) {
            self.run_job(&id, true);
            return true;
        }
        changed
    }
}
