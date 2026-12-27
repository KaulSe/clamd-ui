use super::*;
use chrono::{Datelike, Local, Timelike};

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl Desktop {
    pub(super) fn run_due_scan(&mut self) -> bool {
        let schedule = &self.settings.scan_schedule;
        if !schedule.enabled
            || self.quitting
            || self.active.load(Ordering::Relaxed)
            || self.settings.quick.is_empty()
        {
            return false;
        }
        let now = Local::now();
        if schedule
            .weekday
            .is_some_and(|day| u32::from(day) != now.weekday().num_days_from_monday())
            || (now.hour(), now.minute()) < (u32::from(schedule.hour), u32::from(schedule.minute))
        {
            return false;
        }
        let today = now.date_naive().to_string();
        if schedule
            .last_run
            .as_ref()
            .is_some_and(|last| last >= &today)
        {
            return false;
        }
        self.settings.scan_schedule.last_run = Some(today);
        if let Err(error) = self.settings.save() {
            self.notice = format!("Could not record the scheduled scan: {error}");
        }
        self.start("Scheduled Quick Scan", self.settings.quick.clone(), false);
        true
    }

    pub(super) fn automation_settings(&self, t: Palette, cx: &mut Context<Self>) -> Div {
        let schedule = &self.settings.scan_schedule;
        let frequency = schedule
            .weekday
            .and_then(|day| DAYS.get(day as usize))
            .copied()
            .unwrap_or("Every day");
        t.panel().p_4().gap_3()
            .child(heading(17.).child("Notifications and scheduled scans"))
            .child(row().justify_between()
                .child(heading(14.).child("Scan result notifications"))
                .child(t.button(if self.settings.notifications { "Disable notifications" } else { "Enable notifications" },
                    cx.listener(|s, _, _, cx| {
                        s.settings.notifications = !s.settings.notifications;
                        if s.settings.notifications { request_permission(); }
                        s.save();
                        cx.notify();
                    }))))
            .child(row().justify_between()
                .child(heading(14.).child(if schedule.enabled { "Scheduled Quick Scan · On" } else { "Scheduled Quick Scan · Off" }))
                .child(t.button(if schedule.enabled { "Disable schedule" } else { "Enable schedule" },
                    cx.listener(|s, _, _, cx| {
                        s.settings.scan_schedule.enabled = !s.settings.scan_schedule.enabled;
                        s.save();
                        cx.notify();
                    }))))
            .child(row().flex_wrap().gap_2()
                .child(t.button(frequency, cx.listener(|s, _, _, cx| {
                    let day = &mut s.settings.scan_schedule.weekday;
                    *day = match *day { None => Some(0), Some(n) if n < 6 => Some(n+1), _ => None };
                    s.save();
                    cx.notify();
                })))
                .child(t.button(format!("{:02} h", schedule.hour), cx.listener(|s, _, _, cx| {
                    let hour = &mut s.settings.scan_schedule.hour;
                    *hour = hour.wrapping_add(1) % 24;
                    s.save();
                    cx.notify();
                })))
                .child(t.button(format!("{:02} min", schedule.minute), cx.listener(|s, _, _, cx| {
                    let minute = &mut s.settings.scan_schedule.minute;
                    *minute = ((*minute / 5 + 1) % 12) * 5;
                    s.save();
                    cx.notify();
                }))))
            .child(t.detail().child("Click the day, hour or minutes to change the schedule. Uses local time and Quick Scan folders while ClamAV is running, including in the background."))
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
            .args(["--app-name=ClamAV UI", "--", &title, &body])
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
