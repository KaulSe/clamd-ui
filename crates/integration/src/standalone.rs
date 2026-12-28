//! One clamscan invocation per scan, with its input and result streams bounded in memory.
use crate::{scan::Event, settings::Settings};
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::Duration,
};

const POLL: Duration = Duration::from_millis(50);

pub fn scan(
    settings: &Settings,
    paths: Receiver<PathBuf>,
    stop: &AtomicBool,
    paused: &AtomicBool,
    tx: &SyncSender<Event>,
) -> Result<()> {
    // The spool and any aliases may live under a selected scan root.
    let aliases = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let manifest = aliases.path().join("paths");
    let mut output = BufWriter::new(File::create_new(&manifest)?);
    let mut count = 0usize;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        if paused.load(Ordering::Relaxed) {
            thread::sleep(POLL);
            continue;
        }
        let path = match paths.recv_timeout(POLL) {
            Ok(path) => path,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if path.starts_with(aliases.path()) {
            continue;
        }
        let path = std::path::absolute(path)?;
        let bytes = path.as_os_str().as_bytes();
        // --file-list uses one line per file. Never let a line break introduce a
        // new scan target. ClamAV reports the alias, so restore the path below.
        if bytes.contains(&b'\n')
            || bytes.contains(&b'\r')
            || bytes.len() + 2 >= libc::PATH_MAX as usize
        {
            let alias = aliases.path().join(count.to_string());
            ensure!(
                !alias
                    .as_os_str()
                    .as_bytes()
                    .iter()
                    .any(|b| matches!(b, b'\n' | b'\r')),
                "Temporary directory cannot be represented in a ClamAV file list"
            );
            symlink(&path, &alias).context("Cannot create private scan alias")?;
            output.write_all(alias.as_os_str().as_bytes())?;
        } else {
            output.write_all(bytes)?;
        }
        output.write_all(b"\n")?;
        count += 1;
    }
    if count == 0 || stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    output.flush()?;
    drop(output);
    let list = File::open(&manifest)?;
    let mut child = Command::new(&settings.scanner)
        .args(settings.engine.arguments())
        .args([
            "--no-summary",
            "--stdout",
            "--follow-dir-symlinks=0",
            "--follow-file-symlinks=1",
            "--file-list",
        ])
        .arg(&manifest)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Cannot start {}", settings.scanner.display()))?;
    let pipe = child.stdout.take().context("Scanner output unavailable")?;
    let status = thread::scope(|scope| {
        let reader = scope.spawn(|| {
            parse(
                BufReader::new(pipe),
                BufReader::new(list),
                aliases.path(),
                tx,
            )
        });
        let result = supervise(&mut child, stop, paused);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let parsed = reader
            .join()
            .map_err(|_| anyhow::anyhow!("Scanner reader failed"))?;
        if !stop.load(Ordering::Relaxed) {
            parsed?;
        }
        result
    })?;
    if !stop.load(Ordering::Relaxed) && !matches!(status.code(), Some(0 | 1)) {
        bail!("ClamAV reported incomplete coverage ({status})");
    }
    Ok(())
}

fn supervise(child: &mut Child, stop: &AtomicBool, paused: &AtomicBool) -> Result<ExitStatus> {
    let mut suspended = false;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            return Ok(child.wait()?);
        }
        let pause = paused.load(Ordering::Relaxed);
        if pause != suspended {
            let signal = if pause { libc::SIGSTOP } else { libc::SIGCONT };
            // SAFETY: this is our unreaped child. Its PID cannot be reused until wait.
            if unsafe { libc::kill(child.id() as libc::pid_t, signal) } == -1 {
                return Err(std::io::Error::last_os_error().into());
            }
            suspended = pause;
        }
        thread::sleep(POLL);
    }
}

fn next_path(list: &mut impl BufRead) -> Result<Option<PathBuf>> {
    let mut bytes = vec![];
    if list.read_until(b'\n', &mut bytes)? == 0 {
        return Ok(None);
    }
    bytes.pop();
    Ok(Some(OsString::from_vec(bytes).into()))
}

fn response<'a>(line: &'a [u8], path: &Path) -> Option<&'a [u8]> {
    line.strip_prefix(path.as_os_str().as_bytes())?
        .strip_prefix(b": ")
}

fn parse(
    mut output: impl BufRead,
    mut list: impl BufRead,
    aliases: &Path,
    tx: &SyncSender<Event>,
) -> Result<()> {
    let mut next = next_path(&mut list)?;
    let mut last: Option<(PathBuf, PathBuf)> = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if output.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let bytes = line.strip_suffix(b"\n").unwrap_or(&line);
        let text = bytes.strip_prefix(b"WARNING: ").unwrap_or(bytes);
        let first = next
            .as_deref()
            .is_some_and(|path| response(text, path).is_some());
        if first {
            let path = next.take().context("Missing scan target")?;
            let actual = if path.parent() == Some(aliases) {
                fs::read_link(&path)?
            } else {
                path.clone()
            };
            last = Some((path, actual));
            next = next_path(&mut list)?;
        }
        let Some((result, actual)) = last
            .as_ref()
            .and_then(|(path, original)| response(text, path).map(|result| (result, original)))
        else {
            let _ = tx.send(Event::Error(String::from_utf8_lossy(bytes).into_owned()));
            continue;
        };
        let mut signature = None;
        if result.starts_with(b"Heuristics.Limits.Exceeded") {
            let _ = tx.send(Event::Error(format!(
                "Scan limit reached · {} · {}",
                actual.display(),
                String::from_utf8_lossy(result)
            )));
        } else if let Some(name) = result.strip_suffix(b" FOUND") {
            signature = Some(String::from_utf8_lossy(name).into_owned());
        } else if !matches!(result, b"OK" | b"Empty file")
            && (first || result != b"Virus(es) detected ERROR")
        {
            let _ = tx.send(Event::Error(format!(
                "{} · {}",
                actual.display(),
                String::from_utf8_lossy(result)
            )));
        }
        if first {
            let _ = tx.send(Event::File(actual.clone(), signature));
        } else if let Some(sig) = signature {
            let _ = tx.send(Event::Finding(actual.clone(), sig, None));
        }
    }
    if let Some(missed) = next {
        bail!("Missing clamscan result for {}", missed.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn counts_once_per_path_and_separates_limits_from_detections() {
        let (tx, rx) = mpsc::sync_channel(16);
        let list = b"/a: \xff\n/b\n/c\n";
        let result = b"/a: \xff: One FOUND\n/a: \xff: Two FOUND\n/b: Heuristics.Limits.Exceeded.MaxFileSize FOUND\n/b: Virus(es) detected ERROR\n/c: Empty file\n";
        parse(&result[..], &list[..], Path::new("/aliases"), &tx).unwrap();
        assert!(
            matches!(rx.try_recv(),Ok(Event::File(p, Some(sig))) if p.as_os_str().as_bytes() == b"/a: \xff" && sig=="One")
        );
        assert!(matches!(rx.try_recv(),Ok(Event::Finding(_, sig, None)) if sig=="Two"));
        assert!(matches!(rx.try_recv(),Ok(Event::Error(error)) if error.contains("MaxFileSize")));
        assert!(matches!(rx.try_recv(),Ok(Event::File(p,None)) if p==Path::new("/b")));
        assert!(matches!(rx.try_recv(),Ok(Event::File(p,None)) if p==Path::new("/c")));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn one_invocation_handles_more_than_a_batch() {
        let temp = tempfile::tempdir().unwrap();
        let scanner = temp.path().join("scanner");
        fs::write(
            &scanner,
            br#"#!/bin/sh
echo invocation >> "$0.calls"
while [ "$#" -gt 0 ]; do
    if [ "$1" = "--file-list" ]; then
        while IFS= read -r path; do
            printf '%s: OK\n' "$path"
        done < "$2"
        exit 0
    fi
    shift
done
exit 2
"#,
        )
        .unwrap();
        fs::set_permissions(&scanner, fs::Permissions::from_mode(0o700)).unwrap();
        let settings = Settings {
            scanner,
            ..Settings::default()
        };
        let (paths, rx) = mpsc::channel();
        for n in 0..512 {
            paths.send(temp.path().join(format!("file {n}"))).unwrap();
        }
        drop(paths);
        let (tx, events) = mpsc::sync_channel(1024);
        scan(
            &settings,
            rx,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &tx,
        )
        .unwrap();
        assert_eq!(events.try_iter().count(), 512);
        assert_eq!(
            fs::read_to_string(temp.path().join("scanner.calls")).unwrap(),
            "invocation\n"
        );
    }

    #[test]
    fn missing_result_is_not_success() {
        let (tx, _) = mpsc::sync_channel(1);
        assert!(
            parse(
                &b"/a: OK\n"[..],
                &b"/a\n/b\n"[..],
                Path::new("/aliases"),
                &tx
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "requires local clamscan signatures"]
    fn real_file_list_with_newline_and_limit() {
        let temp = tempfile::tempdir().unwrap();
        let awkward = temp.path().join("two\nlines: name");
        let oversized = temp.path().join("large");
        fs::write(&awkward, "hello scanner").unwrap();
        File::create(&oversized)
            .unwrap()
            .set_len(2 * 1024 * 1024)
            .unwrap();
        let mut settings = Settings::default();
        settings.engine.max_file_mb = 1;
        let (paths, rx) = mpsc::channel();
        paths.send(awkward.clone()).unwrap();
        paths.send(oversized.clone()).unwrap();
        drop(paths);
        let (tx, events) = mpsc::sync_channel(16);
        let result = scan(
            &settings,
            rx,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
            &tx,
        );
        assert!(matches!(events.try_recv(), Ok(Event::File(p, None)) if p==awkward));
        assert!(matches!(events.try_recv(), Ok(Event::Error(msg)) if msg.contains("MaxFileSize")));
        assert!(matches!(events.try_recv(), Ok(Event::File(p, None)) if p==oversized));
        if let Err(e) = result {
            assert!(e.to_string().contains("incomplete coverage"))
        }
    }
}
