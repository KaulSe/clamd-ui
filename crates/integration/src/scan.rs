use crate::settings::{Settings, dirs};
use anyhow::{Result, bail};
use std::{
    collections::HashSet,
    io::{Read, Write},
    os::unix::{ffi::OsStrExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
    Notice(String),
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
    let mut socket = UnixStream::connect(socket)?;
    socket.set_read_timeout(Some(Duration::from_millis(150)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    socket.write_all(cmd)?;
    let start = std::time::Instant::now();
    let mut reply = Vec::new();
    let mut buf = [0; 4096];
    while !stop.load(Ordering::Relaxed)
        && start.elapsed() < Duration::from_secs(60)
        && reply.len() < 1024 * 1024
    {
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
pub fn version(s: &Settings) -> String {
    request(&s.socket, b"zVERSION\0")
        .map(|v| String::from_utf8_lossy(&v).into_owned())
        .or_else(|_| {
            Command::new(&s.scanner)
                .arg("--version")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        })
        .unwrap_or_else(|_| "Scanner unavailable".into())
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
        let daemon =
            !force && request_cancelable(&s.socket, b"zPING\0", &stop).is_ok_and(|r| r == b"PONG");
        let _ = tx.send(Event::Backend(
            if daemon { "clamd" } else { "clamscan" }.into(),
        ));
        let (paths, rx) = mpsc::sync_channel(256);
        let cancel = stop.clone();
        let updates = tx.clone();
        let excluded = s.excluded.clone();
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
        let mut status = "Completed";
        while let Ok(p) = rx.recv() {
            // Complete the current daemon request or clamscan batch before pausing.
            while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(50));
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            if daemon {
                let mut cmd = b"zSCAN ".to_vec();
                cmd.extend(p.as_os_str().as_bytes());
                cmd.push(0);
                match request_cancelable(&s.socket, &cmd, &stop) {
                    Ok(r) => {
                        let prefix = p.as_os_str().as_bytes();
                        let message = r.strip_prefix(prefix).and_then(|v| v.strip_prefix(b": "));
                        match message {
                            Some(b"OK") => {
                                let _ = tx.send(Event::File(p, None));
                            }
                            Some(v) if v.starts_with(b"Heuristics.Limits.Exceeded") => {
                                let _ = tx.send(Event::Error(format!(
                                    "Scan limit reached · {}",
                                    p.display()
                                )));
                                let _ = tx.send(Event::File(p, None));
                            }
                            Some(v) if v.ends_with(b" FOUND") => {
                                let _ = tx.send(Event::File(
                                    p,
                                    Some(String::from_utf8_lossy(&v[..v.len() - 6]).into()),
                                ));
                            }
                            _ => {
                                let _ = tx.send(Event::Error(String::from_utf8_lossy(&r).into()));
                                let _ = tx.send(Event::File(p, None));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Event::Error(e.to_string()));
                        status = "Incomplete";
                        break;
                    }
                }
            } else {
                let mut batch = vec![p];
                batch.extend(rx.try_iter().take(31));
                match batch_scan(&s, &batch, &stop, &tx) {
                    Ok(()) => {}
                    Err(e) => {
                        let _ = tx.send(Event::Error(e.to_string()));
                        status = "Incomplete";
                        break;
                    }
                }
            }
        }
        drop(rx);
        let _ = discovery.join();
        if stop.load(Ordering::Relaxed) {
            status = "Canceled"
        }
        let _ = tx.send(Event::End(status.into()));
    });
}
fn batch_scan(
    s: &Settings,
    paths: &[PathBuf],
    stop: &AtomicBool,
    tx: &Sender<Event>,
) -> Result<()> {
    let mut child = Command::new(&s.scanner)
        .args(["--no-summary", "--stdout", "--"])
        .args(paths)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).map(|_| bytes)
    });
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
        }
        if let Some(s) = child.try_wait()? {
            break s;
        }
        thread::sleep(Duration::from_millis(50))
    };
    let output = reader.join().unwrap()?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut remaining = output.as_slice();
    for p in paths {
        let reply = remaining
            .strip_prefix(p.as_os_str().as_bytes())
            .and_then(|v| v.strip_prefix(b": "))
            .ok_or_else(|| anyhow::anyhow!("Unrecognized or missing result for {}", p.display()))?;
        let end = reply
            .iter()
            .position(|v| *v == b'\n')
            .ok_or_else(|| anyhow::anyhow!("Incomplete scanner reply"))?;
        let v = &reply[..end];
        remaining = &reply[end + 1..];
        let detection = if v == b"OK" {
            None
        } else if v.starts_with(b"Heuristics.Limits.Exceeded") {
            let _ = tx.send(Event::Error(format!(
                "Scan limit reached · {}",
                p.display()
            )));
            None
        } else if let Some(sig) = v.strip_suffix(b" FOUND") {
            Some(String::from_utf8_lossy(sig).into())
        } else {
            let _ = tx.send(Event::Error(format!(
                "{} · {}",
                p.display(),
                String::from_utf8_lossy(v)
            )));
            None
        };
        let _ = tx.send(Event::File(p.clone(), detection));
    }
    if !remaining.is_empty() || !matches!(status.code(), Some(0 | 1)) {
        bail!("Scanner reported an error ({status})")
    }
    Ok(())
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
        for force in [false, true] {
            let (tx, rx) = mpsc::sync_channel(64);
            run(
                Settings::default(),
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

    fn parse(version: &str) -> Self {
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
pub fn update(s: &Settings) -> String {
    let running = Command::new("pgrep").args(["-x", "freshclam"]).status();
    match running {
        Ok(status) if status.success() => {
            return "Managed by system · FreshClam is already running".into();
        }
        Ok(status) if status.code() == Some(1) => {}
        _ => return "Cannot verify updater status".into(),
    }
    match Command::new(&s.updater).output() {
        Ok(o) if o.status.success() => {
            let on_disk = Command::new(&s.scanner)
                .arg("--version")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok());
            let active = version(s);
            if on_disk.as_ref().and_then(|v| v.split('/').nth(1)) != active.split('/').nth(1) {
                "Signatures downloaded · daemon reload pending".into()
            } else {
                "Signature check complete".into()
            }
        }
        Ok(o) => format!(
            "Update unavailable · {}",
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => e.to_string(),
    }
}

pub fn confirm_detection(s: &Settings, path: &Path, signature: &str) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel(64);
    batch_scan(s, &[path.to_owned()], &AtomicBool::new(false), &tx)?;
    drop(tx);
    if rx
        .into_iter()
        .any(|e| matches!(e,Event::File(_,Some(sig)) if sig==signature))
    {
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
            for i in 0..3 {
                let (mut socket, _) = server.accept().unwrap();
                let mut cmd = vec![];
                BufReader::new(&socket).read_until(0, &mut cmd).unwrap();
                match i {
                    0 => socket.write_all(b"PONG\0").unwrap(),
                    1 => {
                        socket.write_all(&cmd[6..cmd.len() - 1]).unwrap();
                        socket.write_all(b": TestSignature FOUND\0").unwrap()
                    }
                    _ => {}
                }
            }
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
