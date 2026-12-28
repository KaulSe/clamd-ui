use crate::settings::{Settings, dirs};
use anyhow::{Result, bail};
use std::{
    collections::HashSet,
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender as Sender},
    },
    thread,
    time::Duration,
};
pub enum Event {
    Progress(usize, PathBuf),
    Finding(PathBuf, String, Option<Vec<u8>>),
    Warnings(usize, Vec<String>),
    Backend(String),
    Count(usize),
    File(PathBuf, Option<String>),
    Error(String),
    End(String),
    UpdateWaiting,
    UpdateFinished(String),
}
/// Keep only a counter, the latest location, and a small sample of warnings between refreshes.
#[derive(Default)]
pub struct ProgressBatch {
    processed: usize,
    path: PathBuf,
    warnings: usize,
    samples: Vec<String>,
}
impl ProgressBatch {
    pub fn file(&mut self, path: PathBuf) {
        self.processed += 1;
        self.path = path;
    }
    pub fn warning(&mut self, msg: String) {
        self.warnings += 1;
        if self.samples.len() < 8 {
            self.samples.push(msg)
        }
    }
    pub fn flush(&mut self, tx: &Sender<Event>) {
        if self.processed > 0 {
            let _ = tx.send(Event::Progress(
                std::mem::take(&mut self.processed),
                std::mem::take(&mut self.path),
            ));
        }
        if self.warnings > 0 {
            let _ = tx.send(Event::Warnings(
                std::mem::take(&mut self.warnings),
                std::mem::take(&mut self.samples),
            ));
        }
    }
}
pub fn run_desktop(
    s: Settings,
    roots: Vec<PathBuf>,
    force: bool,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
) {
    run_desktop_pausable(s, roots, force, stop, tx, Arc::new(AtomicBool::new(false)));
}

pub fn run_desktop_pausable(
    s: Settings,
    roots: Vec<PathBuf>,
    force: bool,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    paused: Arc<AtomicBool>,
) {
    let (raw, events) = mpsc::sync_channel(256);
    run_pausable(s, roots, force, stop, raw, paused);
    thread::spawn(move || {
        let mut batch = ProgressBatch::default();
        let mut last = std::time::Instant::now();
        loop {
            match events.recv_timeout(Duration::from_millis(100)) {
                Ok(Event::File(path, sig)) => {
                    if let Some(sig) = sig {
                        let hash = crate::vault::fingerprint(&path).ok();
                        if tx.send(Event::Finding(path.clone(), sig, hash)).is_err() {
                            return;
                        }
                    }
                    batch.file(path)
                }
                Ok(Event::Finding(path, sig, None)) => {
                    let hash = crate::vault::fingerprint(&path).ok();
                    if tx.send(Event::Finding(path, sig, hash)).is_err() {
                        return;
                    }
                }
                Ok(Event::Error(e)) => batch.warning(e),
                Ok(event) => {
                    batch.flush(&tx);
                    if tx.send(event).is_err() {
                        return;
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if last.elapsed() >= Duration::from_millis(100) {
                batch.flush(&tx);
                last = std::time::Instant::now()
            }
        }
        batch.flush(&tx);
    });
}
fn request(socket: &Path, cmd: &[u8]) -> Result<Vec<u8>> {
    request_cancelable(socket, cmd, &AtomicBool::new(false))
}
fn request_cancelable(socket: &Path, cmd: &[u8], stop: &AtomicBool) -> Result<Vec<u8>> {
    request_with_timeout(socket, cmd, stop, Duration::from_secs(60))
}
fn request_with_timeout(
    socket: &Path,
    cmd: &[u8],
    stop: &AtomicBool,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let mut socket = UnixStream::connect(socket)?;
    socket.set_read_timeout(Some(Duration::from_millis(150)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    socket.write_all(cmd)?;
    let start = std::time::Instant::now();
    let mut reply = Vec::new();
    let mut buf = [0; 4096];
    while !stop.load(Ordering::Relaxed) && start.elapsed() < timeout && reply.len() < 1024 * 1024 {
        match socket.read(&mut buf) {
            Ok(0) => bail!("Incomplete daemon reply"),
            Ok(n) => {
                if let Some(end) = buf[..n].iter().position(|v| *v == 0) {
                    reply.extend_from_slice(&buf[..end]);
                    return Ok(reply);
                }
                reply.extend_from_slice(&buf[..n]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Daemon request interrupted or timed out")
}
pub fn daemon_version(s: &Settings) -> Option<String> {
    request_with_timeout(
        &s.socket,
        b"zVERSION\0",
        &AtomicBool::new(false),
        Duration::from_secs(1),
    )
    .ok()
    .map(|v| String::from_utf8_lossy(&v).into_owned())
}
pub fn version(s: &Settings) -> String {
    daemon_version(s)
        .or_else(|| crate::native::disk_version(s))
        .unwrap_or_else(|| "Scanner unavailable".into())
}

pub fn reload(s: &Settings) -> Result<()> {
    let reply = request(&s.socket, b"zRELOAD\0")?;
    if reply != b"RELOADING" {
        bail!(
            "Reload rejected by clamd: {}",
            String::from_utf8_lossy(&reply)
        )
    }
    Ok(())
}

pub fn run(
    s: Settings,
    roots: Vec<PathBuf>,
    force: bool,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
) {
    run_pausable(s, roots, force, stop, tx, Arc::new(AtomicBool::new(false)));
}

fn run_pausable(
    s: Settings,
    roots: Vec<PathBuf>,
    force: bool,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    paused: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        let daemon = !s.standalone
            && !force
            && request_cancelable(&s.socket, b"zPING\0", &stop).is_ok_and(|r| r == b"PONG");
        let _ = tx.send(Event::Backend(
            if daemon { "clamd" } else { "clamscan" }.into(),
        ));
        let (paths, rx) = mpsc::sync_channel(256);
        let cancel = stop.clone();
        let updates = tx.clone();
        let excluded = s.excluded.clone();
        let mut file_limit = None;
        if daemon {
            let config = crate::native::Config::discover();
            if !config.daemon_for(&s.socket) {
                let _ = tx.send(Event::Error(
                    "Cannot verify scan limits for this daemon socket.".into(),
                ));
            } else if config
                .daemon
                .get("AlertExceedsMax")
                .is_none_or(|v| v != "yes")
            {
                file_limit = config
                    .daemon
                    .get("MaxFileSize")
                    .and_then(|v| v.parse::<u64>().ok())
                    .filter(|v| *v > 0);
                let _ = tx.send(Event::Error("AlertExceedsMax is off or unavailable in clamd.conf. Archive and recursion limits may leave content unchecked.".into()));
            }
        }
        let discovery = thread::spawn(move || {
            let selected: HashSet<_> = roots.into_iter().collect();
            let mut total = 0;
            let vault = dirs().data_local_dir().join("quarantine");
            for root in &selected {
                for entry in walkdir::WalkDir::new(root)
                    .same_file_system(true)
                    .follow_root_links(false)
                    .into_iter()
                    .filter_entry(|e| {
                        (e.depth() == 0 || !selected.contains(e.path()))
                            && !excluded
                                .iter()
                                .chain([&vault])
                                .any(|p| e.path().starts_with(p))
                            && !["/proc", "/sys", "/dev"]
                                .iter()
                                .any(|p| e.path().starts_with(p))
                    })
                {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    match entry {
                        Ok(e) if e.file_type().is_file() => {
                            if let Some(limit) = file_limit
                                && e.metadata().is_ok_and(|m| m.len() > limit)
                            {
                                let _ = updates.send(Event::Error(format!(
                                    "{} exceeds the configured daemon file limit of {limit} bytes",
                                    e.path().display()
                                )));
                            }
                            if paths.send(e.into_path()).is_err() {
                                return;
                            }
                            total += 1
                        }
                        Err(e) => {
                            let _ = updates.send(Event::Error(e.to_string()));
                        }
                        _ => {}
                    }
                }
            }
            let _ = updates.send(Event::Count(total));
        });
        let result = if daemon {
            crate::daemon::scan(&s.socket, rx, &stop, &paused, &tx, s.fdpass)
        } else {
            crate::standalone::scan(&s, rx, &stop, &paused, &tx)
        };
        let discovery_result = discovery.join();
        let status = if stop.load(Ordering::Relaxed) {
            "Canceled"
        } else if let Err(e) = result {
            let _ = tx.send(Event::Error(format!("{e:#}")));
            "Incomplete"
        } else if discovery_result.is_err() {
            let _ = tx.send(Event::Error("File discovery stopped unexpectedly".into()));
            "Incomplete"
        } else {
            "Completed"
        };
        let _ = tx.send(Event::End(status.into()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires local ClamAV signatures and a running daemon"]
    fn real_backends_agree() {
        let temp = tempfile::tempdir().unwrap();
        let clean = temp.path().join("clean");
        std::fs::write(&clean, b"hello scanner").unwrap();
        let sample = temp.path().join("sample");
        std::fs::write(
            &sample,
            br"X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*",
        )
        .unwrap();
        for (force, fdpass) in [(false, false), (false, true), (true, false)] {
            let (tx, rx) = mpsc::sync_channel(64);
            run(
                Settings {
                    fdpass,
                    ..Settings::default()
                },
                vec![temp.path().into()],
                force,
                Arc::new(AtomicBool::new(false)),
                tx,
            );
            let mut hits = vec![];
            let mut files = 0;
            loop {
                match rx.recv_timeout(Duration::from_secs(120)).unwrap() {
                    Event::Backend(v) => assert_eq!(v, if force { "clamscan" } else { "clamd" }),
                    Event::File(p, s) => {
                        files += 1;
                        if s.is_some() {
                            hits.push(p)
                        }
                    }
                    Event::Error(s)
                        if s.starts_with("AlertExceedsMax")
                            || s.starts_with("Cannot verify scan limits") => {}
                    Event::Error(s) => panic!("{s}"),
                    Event::End(s) => {
                        assert_eq!(s, "Completed");
                        break;
                    }
                    _ => {}
                }
            }
            assert_eq!(hits.as_slice(), std::slice::from_ref(&sample));
            assert_eq!(files, 2);
        }
    }
}
pub struct DatabaseInfo {
    pub engine: String,
    pub revision: Option<String>,
    pub published: Option<chrono::DateTime<chrono::Local>>,
}

impl DatabaseInfo {
    pub fn load(settings: &Settings) -> Self {
        Self::parse(&version(settings))
    }

    pub fn parse(version: &str) -> Self {
        let mut fields = version.trim().split('/');
        let engine = fields
            .next()
            .filter(|v| !v.is_empty())
            .unwrap_or("Scanner unavailable")
            .to_owned();
        let revision = fields.next().filter(|v| !v.is_empty()).map(str::to_owned);
        let published = fields
            .next()
            .and_then(|d| chrono::NaiveDateTime::parse_from_str(d.trim(), "%a %b %e %T %Y").ok())
            .and_then(|t| t.and_local_timezone(chrono::Local).earliest());
        Self {
            engine,
            revision,
            published,
        }
    }

    pub fn age_hours(&self) -> Option<i64> {
        self.published
            .map(|date| (chrono::Local::now() - date).num_hours().max(0))
    }

    pub fn timestamp(&self) -> String {
        self.published
            .map(|date| date.format("%b %-d, %Y at %-I:%M %p").to_string())
            .unwrap_or_else(|| "Unavailable".into())
    }
}

pub fn signature_status(s: &Settings) -> String {
    let v = version(s);
    match DatabaseInfo::parse(&v).age_hours() {
        Some(hours) => format!(
            "{v} · {} ({hours}h old)",
            if hours > 48 {
                "Signatures outdated"
            } else {
                "Signatures current"
            }
        ),
        None => format!("{v} · Signature age unknown"),
    }
}
pub fn update(s: &Settings, on_waiting: impl FnOnce()) -> String {
    match crate::native::updater_running() {
        Ok(true) => return "FreshClam is already running. Refreshed signature status.".into(),
        Ok(false) => (),
        Err(e) => return format!("Cannot verify FreshClam status: {e}"),
    }
    let daemon_before = if s.standalone {
        None
    } else {
        daemon_version(s)
    };
    match Command::new(&s.updater).output() {
        Ok(o) if o.status.success() => {
            if let Some(before) = daemon_before
                && let (Some(disk), active) = (
                    crate::native::disk_version(s),
                    daemon_version(s).unwrap_or(before),
                )
                && let Some(revision) = database_revision(&disk)
                && database_revision(&active).is_some_and(|active| active != revision)
            {
                on_waiting();
                let config = crate::native::Config::discover();
                if config.daemon_for(&s.socket)
                    && config.fresh.get("NotifyClamd").is_none_or(|v| v == "no")
                    && let Err(e) = reload(s)
                {
                    return format!("Signatures downloaded · reload failed: {e}");
                }
                return if wait_for_revision(s, revision, Duration::from_secs(30)) {
                    format!("Signatures updated · daemon loaded revision {revision}")
                } else {
                    format!(
                        "Signatures downloaded · daemon did not confirm revision {revision} within 30 seconds"
                    )
                };
            }
            "Signature check complete".into()
        }
        Ok(o) => format!(
            "Update unavailable · {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => e.to_string(),
    }
}

fn database_revision(version: &str) -> Option<&str> {
    version.split('/').nth(1).filter(|v| !v.is_empty())
}

fn wait_for_revision(s: &Settings, revision: &str, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if daemon_version(s).as_deref().and_then(database_revision) == Some(revision) {
            return true;
        }
        thread::sleep(
            Duration::from_millis(500)
                .min(deadline.saturating_duration_since(std::time::Instant::now())),
        );
    }
    false
}

pub fn confirm_detection(s: &Settings, path: &Path, signature: &str) -> Result<()> {
    let (paths, files) = mpsc::sync_channel(1);
    paths.send(path.to_owned())?;
    drop(paths);
    let (tx, rx) = mpsc::sync_channel(32);
    let confirmed = thread::scope(|scope| -> Result<bool> {
        let worker = scope.spawn(move || {
            crate::standalone::scan(
                s,
                files,
                &AtomicBool::new(false),
                &AtomicBool::new(false),
                &tx,
            )
        });
        let mut matched = false;
        for event in rx {
            if let Event::File(_, Some(sig)) | Event::Finding(_, sig, _) = event {
                matched |= sig == signature;
            }
        }
        worker
            .join()
            .map_err(|_| anyhow::anyhow!("Confirmation worker stopped"))??;
        Ok(matched)
    })?;
    if confirmed {
        Ok(())
    } else {
        bail!("Detection could not be confirmed on the staged copy. Original retained.")
    }
}
#[cfg(test)]
mod interruptions {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        os::unix::net::UnixListener,
    };
    #[test]
    fn waits_until_daemon_reports_downloaded_revision() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = Settings {
            socket: tmp.path().join("socket"),
            ..Default::default()
        };
        let server = UnixListener::bind(&settings.socket).unwrap();
        let worker = thread::spawn(move || {
            for revision in ["27177", "28224"] {
                let (mut client, _) = server.accept().unwrap();
                let mut cmd = vec![];
                BufReader::new(&client).read_until(0, &mut cmd).unwrap();
                assert_eq!(cmd, b"zVERSION\0");
                client
                    .write_all(format!("ClamAV 1.5.5/{revision}/date\0").as_bytes())
                    .unwrap();
            }
        });
        assert!(wait_for_revision(
            &settings,
            "28224",
            Duration::from_secs(3)
        ));
        worker.join().unwrap();
    }

    #[test]
    fn reload_requires_daemon_acknowledgement() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = Settings {
            socket: tmp.path().join("socket"),
            ..Default::default()
        };
        let server = UnixListener::bind(&settings.socket).unwrap();
        let handle = thread::spawn(move || {
            for reply in ["RELOADING", "UNKNOWN COMMAND"] {
                let (mut client, _) = server.accept().unwrap();
                let mut cmd = vec![];
                BufReader::new(&client).read_until(0, &mut cmd).unwrap();
                assert_eq!(cmd, b"zRELOAD\0");
                client.write_all(format!("{reply}\0").as_bytes()).unwrap();
            }
        });
        reload(&settings).unwrap();
        assert!(reload(&settings).is_err());
        handle.join().unwrap();
    }

    #[test]
    fn disconnect_keeps_completed_results() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = Settings {
            socket: tmp.path().join("socket"),
            ..Default::default()
        };
        let server = UnixListener::bind(&settings.socket).unwrap();
        let file = tmp.path().join("one");
        let other = tmp.path().join("two");
        std::fs::write(&file, b"sample").unwrap();
        std::fs::write(&other, b"other").unwrap();
        let handle = thread::spawn(move || {
            let (mut ping, _) = server.accept().unwrap();
            let mut cmd = vec![];
            BufReader::new(&ping).read_until(0, &mut cmd).unwrap();
            ping.write_all(b"PONG\0").unwrap();
            let (mut socket, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            cmd.clear();
            reader.read_until(0, &mut cmd).unwrap();
            assert_eq!(cmd, b"zIDSESSION\0");
            cmd.clear();
            reader.read_until(0, &mut cmd).unwrap();
            let mut other = vec![];
            reader.read_until(0, &mut other).unwrap();
            socket.write_all(b"1: ").unwrap();
            socket.write_all(&cmd[6..cmd.len() - 1]).unwrap();
            socket.write_all(b": TestSignature FOUND\0").unwrap();
        });
        let (tx, rx) = mpsc::sync_channel(64);
        run(
            settings,
            vec![file, other],
            false,
            Arc::new(AtomicBool::new(false)),
            tx,
        );
        let mut hits = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::End(v) => {
                    assert_eq!(v, "Incomplete");
                    break;
                }
                Event::File(_, Some(_)) => hits += 1,
                _ => {}
            }
        }
        assert_eq!(hits, 1);
        handle.join().unwrap();
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;
    #[test]
    fn million_results_fit_in_one_progress_batch() {
        let mut batch = ProgressBatch::default();
        for _ in 0..1_000_000 {
            batch.file(PathBuf::from("sample"));
            batch.warning("permission denied".into());
        }
        let (tx, rx) = mpsc::sync_channel(2);
        batch.flush(&tx);
        assert!(matches!(rx.recv().unwrap(), Event::Progress(1_000_000, _)));
        assert!(
            matches!(rx.recv().unwrap(),Event::Warnings(1_000_000,samples) if samples.len()==8)
        );
        batch.flush(&tx);
        assert!(rx.try_recv().is_err());
    }
    #[test]
    fn cancel_during_silent_daemon_reply() {
        use std::os::unix::net::UnixListener;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("socket");
        let socket = UnixListener::bind(&path).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let worker = thread::spawn(move || request_cancelable(&path, b"zPING\0", &flag));
        let (_connection, _) = socket.accept().unwrap();
        let start = std::time::Instant::now();
        stop.store(true, Ordering::Relaxed);
        assert!(worker.join().unwrap().is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
