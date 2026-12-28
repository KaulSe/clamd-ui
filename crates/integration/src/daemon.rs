//! Bounded, parallel clamd requests over a local Unix socket.
use crate::scan::Event;
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::{ffi::OsStrExt, fs::OpenOptionsExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const WINDOW: usize = 8;
const TICK: Duration = Duration::from_millis(100);
const TIMEOUT: Duration = Duration::from_secs(60);
const MAX_REPLY: usize = 1024 * 1024;

pub fn scan(
    socket: &Path,
    paths: Receiver<PathBuf>,
    stop: &AtomicBool,
    paused: &AtomicBool,
    tx: &SyncSender<Event>,
    fdpass: bool,
) -> Result<()> {
    while !stop.load(Ordering::Relaxed) {
        if paused.load(Ordering::Relaxed) {
            thread::sleep(TICK);
            continue;
        }
        let first = match paths.recv_timeout(TICK) {
            Ok(path) => path,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => continue,
        };
        let mut stream = UnixStream::connect(socket).context("Cannot connect to clamd")?;
        stream.set_write_timeout(Some(TICK))?;
        stream.write_all(b"zIDSESSION\0")?;
        stream.set_nonblocking(true)?;
        let mut session = Session {
            stream,
            pending: BTreeMap::new(),
            next_id: 1,
            reply: Vec::new(),
            tx,
            fdpass,
        };
        session.run(first, &paths, stop, paused)?;
    }
    Ok(())
}

struct Session<'a> {
    stream: UnixStream,
    pending: BTreeMap<u64, (PathBuf, Instant)>,
    next_id: u64,
    reply: Vec<u8>,
    tx: &'a SyncSender<Event>,
    fdpass: bool,
}

impl Session<'_> {
    fn run(
        &mut self,
        first: PathBuf,
        paths: &Receiver<PathBuf>,
        stop: &AtomicBool,
        paused: &AtomicBool,
    ) -> Result<()> {
        let mut next = Some(first);
        let mut finished = false;
        while !stop.load(Ordering::Relaxed) {
            // Drain the issued requests before pausing. Reopen after a long pause
            // so the daemon's idle timeout cannot interrupt a resumed scan.
            if !finished
                && next.is_none()
                && !paused.load(Ordering::Relaxed)
                && self.pending.len() < WINDOW
            {
                match paths.try_recv() {
                    Ok(path) => next = Some(path),
                    Err(TryRecvError::Disconnected) => finished = true,
                    Err(TryRecvError::Empty) if self.pending.is_empty() => {
                        match paths.recv_timeout(TICK) {
                            Ok(path) => next = Some(path),
                            Err(_) => finished = true,
                        }
                    }
                    Err(TryRecvError::Empty) => (),
                }
            }
            if let Some(path) = next.take() {
                self.submit(path, stop)?;
                continue;
            }
            if self.pending.is_empty() {
                self.stream.write_all(b"zEND\0")?;
                return Ok(());
            }
            self.pump(false)?;
        }
        Ok(())
    }

    fn submit(&mut self, path: PathBuf, stop: &AtomicBool) -> Result<()> {
        let file = if self.fdpass {
            match open_regular(&path) {
                Ok(file) => Some(file),
                Err(e) => {
                    self.tx
                        .send(Event::Error(format!("{}: {e}", path.display())))?;
                    return Ok(());
                }
            }
        } else {
            None
        };
        let mut command = Vec::new();
        if self.fdpass {
            command.extend_from_slice(b"zFILDES\0");
        } else {
            command.extend_from_slice(b"zSCAN ");
            command.extend_from_slice(path.as_os_str().as_bytes());
            command.push(0);
        }
        let mut bytes = &command[..];
        let start = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            ensure!(start.elapsed() < TIMEOUT, "Timed out sending to clamd");
            let result = if bytes.is_empty() {
                if let Some(fd) = &file {
                    send_descriptor(&self.stream, fd)
                } else {
                    break;
                }
            } else {
                self.stream.write(bytes)
            };
            match result {
                Ok(0) => bail!("clamd disconnected during request"),
                Ok(_) if bytes.is_empty() => break,
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                // clamd may be waiting for us to receive results before reading
                // additional requests, so drain replies even during a partial write.
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => self.pump(true)?,
                Err(e) => return Err(e.into()),
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        self.pending.insert(self.next_id, (path, start));
        self.next_id += 1;
        Ok(())
    }

    fn pump(&mut self, writing: bool) -> Result<()> {
        if let Some((_, (path, start))) = self.pending.first_key_value() {
            ensure!(
                start.elapsed() < TIMEOUT,
                "clamd timed out scanning {}",
                path.display()
            );
        }
        let mut descriptor = libc::pollfd {
            fd: self.stream.as_raw_fd(),
            events: libc::POLLIN | if writing { libc::POLLOUT } else { 0 },
            revents: 0,
        };
        // SAFETY: descriptor points to one initialized pollfd with a live socket.
        let ready = unsafe { libc::poll(&mut descriptor, 1, TICK.as_millis() as i32) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                return Ok(());
            }
            return Err(error.into());
        }
        if ready == 0 || descriptor.revents == libc::POLLOUT {
            return Ok(());
        }
        let mut buf = [0; 16384];
        let n = match self.stream.read(&mut buf) {
            Ok(0) => bail!(
                "clamd disconnected with {} outstanding requests",
                self.pending.len()
            ),
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                ) =>
            {
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        for part in buf[..n].split_inclusive(|&b| b == 0) {
            self.reply.extend_from_slice(part);
            ensure!(self.reply.len() <= MAX_REPLY, "Oversized clamd reply");
            if part.ends_with(&[0]) {
                self.reply.pop();
                self.handle_reply()?;
                self.reply.clear();
            }
        }
        Ok(())
    }

    fn handle_reply(&mut self) -> Result<()> {
        let (id, result) = split(&self.reply).context("Missing clamd session ID")?;
        let id = std::str::from_utf8(id)?.parse::<u64>()?;
        let (path, _) = self
            .pending
            .remove(&id)
            .context("Unknown clamd session ID")?;
        let verdict = if self.fdpass {
            split(result)
                .filter(|(label, _)| label.starts_with(b"fd[") && label.ends_with(b"]"))
                .map(|(_, v)| v)
        } else {
            result
                .strip_prefix(path.as_os_str().as_bytes())
                .and_then(|v| v.strip_prefix(b": "))
        };
        let signature = match verdict {
            Some(b"OK") => None,
            Some(v) if v.starts_with(b"Heuristics.Limits.Exceeded") => {
                self.tx.send(Event::Error(format!(
                    "Scan limit reached · {}",
                    path.display()
                )))?;
                None
            }
            Some(v) if v.ends_with(b" FOUND") => {
                Some(String::from_utf8_lossy(&v[..v.len() - 6]).into_owned())
            }
            _ => {
                self.tx.send(Event::Error(format!(
                    "{}: {}",
                    path.display(),
                    String::from_utf8_lossy(result)
                )))?;
                return Ok(());
            }
        };
        self.tx.send(Event::File(path, signature))?;
        Ok(())
    }
}

fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = bytes.iter().position(|&b| b == b':')?;
    Some((&bytes[..colon], bytes[colon..].strip_prefix(b": ")?))
}

fn open_regular(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    Ok(file)
}

fn send_descriptor(stream: &UnixStream, file: &File) -> io::Result<usize> {
    let mut byte = 0u8;
    let mut data = libc::iovec {
        iov_base: (&raw mut byte).cast(),
        iov_len: 1,
    };
    let size = size_of::<RawFd>() as u32;
    // SAFETY: The zeroed msghdr is initialized with one valid byte and an
    // aligned control buffer sized for a single descriptor. Both descriptors
    // remain borrowed until sendmsg returns. The kernel copies the ancillary data.
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        let mut control = [0usize; 8];
        let space = libc::CMSG_SPACE(size) as usize;
        assert!(space <= size_of_val(&control));
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = space as _;
        msg.msg_iov = &mut data;
        msg.msg_iovlen = 1;
        let header = libc::CMSG_FIRSTHDR(&msg);
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(size) as _;
        libc::CMSG_DATA(header)
            .cast::<RawFd>()
            .write_unaligned(file.as_raw_fd());
        let n = libc::sendmsg(stream.as_raw_fd(), &msg, libc::MSG_NOSIGNAL);
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        os::unix::net::UnixListener,
        sync::mpsc,
    };

    fn command(reader: &mut BufReader<UnixStream>) -> Vec<u8> {
        let mut bytes = Vec::new();
        reader.read_until(0, &mut bytes).unwrap();
        bytes
    }

    #[test]
    fn bounded_pipeline_matches_fragmented_replies_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("socket");
        let listener = UnixListener::bind(&socket).unwrap();
        let daemon = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(stream);
            assert_eq!(command(&mut reader), b"zIDSESSION\0");
            for i in 1..=WINDOW {
                assert_eq!(command(&mut reader), format!("zSCAN file {i}\0").as_bytes());
            }
            reader.get_mut().write_all(b"2: file 2: Sample").unwrap();
            reader.get_mut().write_all(b".Signature FOUND\0").unwrap();
            assert_eq!(
                command(&mut reader),
                format!("zSCAN file {}\0", WINDOW + 1).as_bytes()
            );
            let mut replies =
                String::from("1: file 1: Heuristics.Limits.Exceeded.MaxFileSize FOUND\0");
            for i in 3..=WINDOW + 1 {
                replies.push_str(&format!("{i}: file {i}: OK\0"));
            }
            reader.get_mut().write_all(replies.as_bytes()).unwrap();
            assert_eq!(command(&mut reader), b"zEND\0");
        });
        let (paths, rx) = mpsc::channel();
        for i in 1..=WINDOW + 1 {
            paths.send(format!("file {i}").into()).unwrap()
        }
        drop(paths);
        let (tx, events) = mpsc::sync_channel(64);
        scan(
            &socket,
            rx,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &tx,
            false,
        )
        .unwrap();
        daemon.join().unwrap();
        assert!(
            matches!(events.recv().unwrap(),Event::File(p,Some(sig)) if p==Path::new("file 2") && sig=="Sample.Signature")
        );
        assert!(matches!(events.recv().unwrap(),Event::Error(s) if s.contains("limit")));
        assert_eq!(events.try_iter().count(), WINDOW);
    }

    #[test]
    #[ignore = "requires local ClamAV signatures and a running daemon"]
    fn real_descriptor_session() {
        let dir = tempfile::tempdir().unwrap();
        let (paths, rx) = mpsc::channel();
        // A path that disappeared between discovery and open must not consume
        // a request ID or shift subsequent replies onto the wrong files.
        let missing = dir.path().join("missing");
        paths.send(missing).unwrap();
        for i in 0..24 {
            let path = dir.path().join(format!("test: {i}"));
            std::fs::write(&path, "export default 42").unwrap();
            paths.send(path).unwrap()
        }
        drop(paths);
        let (tx, events) = mpsc::sync_channel(64);
        scan(
            &crate::settings::Settings::default().socket,
            rx,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &tx,
            true,
        )
        .unwrap();
        assert!(matches!(events.recv().unwrap(), Event::Error(msg) if msg.contains("missing")));
        let mut files = 0;
        for event in events.try_iter() {
            match event {
                Event::File(path, None) => {
                    assert!(path.is_file());
                    files += 1
                }
                Event::Error(msg) => panic!("{msg}"),
                _ => panic!("Unexpected scan result"),
            }
        }
        assert_eq!(files, 24)
    }
}
