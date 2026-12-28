//! Private notification history. Log offsets and events commit together.
use crate::{rustinel, settings};
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File},
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

pub const LEVELS: [&str; 6] = ["Unknown", "Info", "Low", "Medium", "High", "Critical"];
pub const SOURCES: [&str; 2] = ["ClamAV", "Rustinel"];
pub const STATES: [&str; 5] = ["Unread", "Reviewed", "Quarantined", "Ignored", "Excluded"];
pub const PAGE: usize = 12;
#[derive(Clone, Default)]
pub struct Filter {
    pub source: Option<usize>,
    pub level: Option<usize>,
    pub state: Option<usize>,
}
#[derive(Clone, Debug)]
pub struct Record {
    pub id: i64,
    pub time: String,
    pub source: usize,
    pub level: usize,
    pub title: String,
    pub subject: PathBuf,
    pub hash: Option<Vec<u8>>,
    pub state: usize,
}
impl Record {
    pub fn eligible(&self) -> bool {
        self.source == 0 && self.hash.is_some() && self.state < 2
    }
}
pub struct History(Connection);
#[derive(Default)]
pub struct Batch {
    pub count: usize,
    pub highest: usize,
    pub rule: String,
    pub skipped: usize,
    pub more: bool,
}
impl History {
    pub fn open() -> Result<Self> {
        Self::at(&settings::dirs().data_local_dir().join("notifications"))
    }
    fn at(dir: &Path) -> Result<Self> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let m = dir.symlink_metadata()?;
        ensure!(
            m.is_dir() && m.mode() & 0o077 == 0,
            "Notification directory must be private"
        );
        let db = Connection::open(dir.join("history.sqlite"))?;
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS events(
            id INTEGER PRIMARY KEY, time TEXT NOT NULL, source INTEGER NOT NULL,
            level INTEGER NOT NULL,title TEXT NOT NULL,subject BLOB NOT NULL,
            hash BLOB,state INTEGER NOT NULL DEFAULT 0);
            CREATE INDEX IF NOT EXISTS priority ON events(level DESC,id DESC);
            CREATE INDEX IF NOT EXISTS status ON events(state);
            CREATE TABLE IF NOT EXISTS offsets(file TEXT PRIMARY KEY,pos INTEGER,anchor BLOB);",
        )?;
        Ok(Self(db))
    }

    pub fn scans<'a>(
        &mut self,
        findings: impl Iterator<Item = (&'a Path, &'a str, Option<&'a [u8]>)>,
    ) -> Result<Vec<i64>> {
        let tx = self.0.transaction()?;
        let mut ids = Vec::new();
        let now = chrono::Utc::now().to_rfc3339();
        {
            let mut q = tx.prepare(
                "INSERT INTO events(time,source,level,title,subject,hash) VALUES(?,0,4,?,?,?)",
            )?;
            for (path, sig, hash) in findings {
                ids.push(q.insert(params![now, sig, path.as_os_str().as_bytes(), hash])?);
            }
        }
        tx.commit()?;
        Ok(ids)
    }
    pub fn unread(&self) -> Result<usize> {
        Ok(self
            .0
            .query_row("SELECT count(*) FROM events WHERE state=0", [], |r| {
                r.get::<_, i64>(0)
            })? as usize)
    }
    pub fn update(&mut self, ids: &[i64], state: usize) -> Result<()> {
        ensure!(
            (1..STATES.len()).contains(&state),
            "Invalid notification state"
        );
        let tx = self.0.transaction()?;
        {
            let mut q = tx.prepare(
                "UPDATE events SET state=? WHERE id=? AND state<2 AND (source=0 OR ?=1)",
            )?;
            for id in ids {
                q.execute(params![state as i64, id, state as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn page(&self, f: &Filter, page: usize) -> Result<(usize, Vec<Record>)> {
        self.query(f, PAGE as i64, (page * PAGE) as i64)
    }
    pub fn all(&self, f: &Filter) -> Result<Vec<Record>> {
        Ok(self.query(f, -1, 0)?.1)
    }
    fn query(&self, f: &Filter, limit: i64, offset: i64) -> Result<(usize, Vec<Record>)> {
        let tx = self.0.unchecked_transaction()?;
        let clause = " WHERE (?1 IS NULL OR source=?1) AND (?2 IS NULL OR level=?2) AND (?3 IS NULL OR state=?3)";
        let count = tx.query_row(
            &format!("SELECT count(*) FROM events{clause}"),
            params![
                f.source.map(|i| i as i64),
                f.level.map(|i| i as i64),
                f.state.map(|i| i as i64)
            ],
            |r| r.get::<_, i64>(0),
        )? as usize;
        let mut q = tx.prepare(&format!(
            "SELECT id,time,source,level,title,subject,hash,state FROM events{clause}
             ORDER BY level DESC,id DESC LIMIT ?4 OFFSET ?5"
        ))?;
        let rows = q
            .query_map(
                params![
                    f.source.map(|i| i as i64),
                    f.level.map(|i| i as i64),
                    f.state.map(|i| i as i64),
                    limit,
                    offset
                ],
                |r| {
                    Ok(Record {
                        id: r.get(0)?,
                        time: r.get(1)?,
                        source: r.get::<_, i64>(2)? as usize,
                        level: r.get::<_, i64>(3)? as usize,
                        title: r.get(4)?,
                        subject: OsString::from_vec(r.get(5)?).into(),
                        hash: r.get(6)?,
                        state: r.get::<_, i64>(7)? as usize,
                    })
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok((count, rows))
    }
    pub fn ingest(&mut self, installation: &rustinel::Installation) -> Result<Batch> {
        self.read_logs(&installation.logs, &installation.alert_name)
    }
    fn read_logs(&mut self, dir: &Path, base: &str) -> Result<Batch> {
        // Keep the original marker for existing managed histories.
        let source = if dir == Path::new(rustinel::LOGS) && base == "alerts.json" {
            "initialized".to_owned()
        } else {
            format!("source:{:x?}:{base}", dir.as_os_str().as_bytes())
        };
        let mut paths = Vec::new();
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // A service installed after startup may create its first file between polls.
                self.0.execute(
                    "INSERT OR IGNORE INTO offsets(file,pos) VALUES(?,0)",
                    [&source],
                )?;
                return Ok(Batch::default());
            }
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let e = entry?;
            if rustinel::log_name(&e.file_name().to_string_lossy(), base) {
                paths.push(e.path());
            }
        }
        paths.sort();
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // First connection starts at EOF. Every subsequent connection resumes, even after quit.
        let baseline = tx.execute(
            "INSERT OR IGNORE INTO offsets(file,pos) VALUES(?,0)",
            [&source],
        )? == 1;
        let mut batch = Batch::default();
        let mut budget = 4 * 1024 * 1024;
        for path in paths {
            let mut file = File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(path)?;
            let m = file.metadata()?;
            ensure!(m.is_file(), "Invalid Rustinel alert file");
            let key = format!("{}:{}:{:?}", m.dev(), m.ino(), m.created().ok());
            let previous = tx
                .query_row("SELECT pos,anchor FROM offsets WHERE file=?", [&key], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?))
                })
                .optional()?;
            let new_source_file = baseline && previous.is_none();
            let (mut pos, anchor) = previous.unwrap_or_default();
            if new_source_file {
                // Do not discard a record still being written when first connected.
                pos = last_complete_line(&mut file, m.len())?;
            } else if pos > m.len() || anchor != checkpoint(&mut file, pos)? {
                pos = 0;
            }
            if !new_source_file && pos == m.len() {
                continue;
            }
            file.seek(SeekFrom::Start(pos))?;
            let mut reader = BufReader::new(&mut file);
            let mut line = Vec::new();
            let mut insert = tx.prepare_cached(
                "INSERT INTO events(time,source,level,title,subject) VALUES(?,1,?,?,?)",
            )?;
            while !new_source_file && pos < m.len() {
                line.clear();
                let n = reader
                    .by_ref()
                    .take(4 * 1024 * 1024)
                    .read_until(b'\n', &mut line)?;
                if !line.ends_with(b"\n") {
                    if n == 4 * 1024 * 1024 {
                        pos += n as u64;
                        batch.skipped += 1;
                        batch.more = true;
                    }
                    break;
                }
                pos += n as u64;
                budget -= n as i64;
                match rustinel::alert(&line) {
                    None => batch.skipped += 1,
                    Some(a) if !a.rule.starts_with("agent::lifecycle::") => {
                        let level = match a.severity.to_ascii_lowercase().as_str() {
                            "informational" | "info" => 1,
                            "low" => 2,
                            "medium" | "moderate" => 3,
                            "high" => 4,
                            "critical" => 5,
                            _ => 0,
                        };
                        insert.execute(params![
                            a.time,
                            level as i64,
                            a.rule,
                            a.subject.as_bytes()
                        ])?;
                        if level >= batch.highest {
                            batch.highest = level;
                            batch.rule = a.rule;
                        }
                        batch.count += 1;
                    }
                    _ => {}
                }
                if budget <= 0 {
                    batch.more = true;
                    break;
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO offsets VALUES(?,?,?)",
                params![key, pos as i64, checkpoint(&mut file, pos)?],
            )?;
            if batch.more {
                break;
            }
        }
        tx.commit()?;
        Ok(batch)
    }
}

fn last_complete_line(file: &mut File, mut end: u64) -> Result<u64> {
    let mut buffer = [0; 4096];
    while end > 0 {
        let start = end.saturating_sub(buffer.len() as u64);
        let chunk = &mut buffer[..(end - start) as usize];
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(chunk)?;
        if let Some(i) = chunk.iter().rposition(|&b| b == b'\n') {
            return Ok(start + i as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

fn checkpoint(file: &mut File, pos: u64) -> Result<Vec<u8>> {
    let mut bytes = vec![0; pos.min(64) as usize];
    file.seek(SeekFrom::Start(pos - bytes.len() as u64))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashSet, io::Write};

    fn event(i: usize) -> String {
        let level = if i.is_multiple_of(10) {
            "Critical"
        } else {
            "Low"
        };
        format!(
            r#"{{"@timestamp":"2026-01-15T10:00:00Z","rule.name":"Rule {i}","edr.rule.severity":"{level}","process.name":"demo"}}"#
        )
    }
    #[test]
    fn thousand_mixed_records_rotate_resume_and_bulk_review() -> Result<()> {
        let d = tempfile::tempdir()?;
        let dir = d.path().join("db");
        let p = d.path().join("alerts.json");
        let mut f = File::create(&p)?;
        writeln!(f, "{}", event(99999))?;
        write!(f, "{}", event(0))?;
        let mut h = History::at(&dir)?;
        assert_eq!(h.read_logs(d.path(), "alerts.json")?.count, 0);
        writeln!(f)?;
        for i in 1..399 {
            writeln!(f, "{}", event(i))?;
        }
        write!(f, "{}", event(399))?;
        let b = h.read_logs(d.path(), "alerts.json")?;
        assert_eq!((b.count, b.highest), (399, 5));
        assert_eq!(h.read_logs(d.path(), "alerts.json")?.count, 0);
        drop(h);
        writeln!(f)?;
        fs::rename(&p, d.path().join("alerts.json.2026-01-15"))?;
        let mut f = File::create(&p)?;
        for i in 400..600 {
            writeln!(f, "{}", event(i))?;
        }
        writeln!(
            f,
            "{}",
            event(800).replace("Rule 800", "agent::lifecycle::stopping")
        )?;
        writeln!(f, "invalid")?;
        let mut h = History::at(&dir)?;
        let b = h.read_logs(d.path(), "alerts.json")?;
        assert_eq!((b.count, b.skipped), (201, 1));
        let hash = [3u8; 32];
        let paths: Vec<_> = (0..400)
            .map(|i| PathBuf::from(format!("file-{i}")))
            .collect();
        let ids = h.scans(
            paths
                .iter()
                .map(|p| (p.as_path(), "Demo", Some(hash.as_slice()))),
        )?;
        assert_eq!(h.unread()?, 1000);
        let all = h.all(&Filter::default())?;
        assert_eq!(all.len(), 1000);
        assert!(all[..60].iter().all(|r| r.level == 5));
        assert_eq!(all.iter().filter(|r| r.eligible()).count(), 400);
        let names: HashSet<_> = all
            .iter()
            .filter(|r| r.source == 1)
            .map(|r| r.title.clone())
            .collect();
        assert_eq!(names, (0..600).map(|i| format!("Rule {i}")).collect());
        let filter = Filter {
            source: Some(1),
            level: Some(5),
            state: Some(0),
        };
        let critical = h.all(&filter)?;
        assert_eq!(critical.len(), 60);
        let selected: Vec<_> = critical.iter().map(|r| r.id).collect();
        h.update(&selected, 1)?;
        h.update(&ids[..50], 2)?;
        h.update(&ids, 1)?;
        drop(h);
        let mut h = History::at(&dir)?;
        assert_eq!(h.unread()?, 540);
        assert_eq!(h.read_logs(d.path(), "alerts.json")?.count, 0);
        assert!(h.all(&filter)?.is_empty());
        assert_eq!(
            h.page(
                &Filter {
                    state: Some(2),
                    ..Default::default()
                },
                4
            )?
            .1
            .len(),
            2
        );
        assert_eq!(h.all(&Filter::default())?.len(), 1000);
        Ok(())
    }

    #[test]
    fn custom_log_source_baselines_once_and_resumes_after_switching() -> Result<()> {
        let d = tempfile::tempdir()?;
        let logs = d.path().join("custom");
        fs::create_dir(&logs)?;
        let file = logs.join("events.ndjson.2026-01-15");
        let mut f = File::create(&file)?;
        writeln!(f, "{}", event(0))?;
        let mut history = History::at(&d.path().join("db"))?;
        history.read_logs(d.path(), "alerts.json")?;
        assert_eq!(history.read_logs(&logs, "events.ndjson")?.count, 0);
        writeln!(f, "{}", event(1))?;
        assert_eq!(history.read_logs(&logs, "events.ndjson")?.count, 1);
        history.read_logs(d.path(), "alerts.json")?;
        drop(history);
        writeln!(f, "{}", event(2))?;
        let mut history = History::at(&d.path().join("db"))?;
        assert_eq!(history.read_logs(&logs, "events.ndjson")?.count, 1);
        assert_eq!(history.unread()?, 2);
        Ok(())
    }

    #[test]
    fn first_file_created_between_polls() -> Result<()> {
        let d = tempfile::tempdir()?;
        let logs = d.path().join("logs");
        let mut h = History::at(&d.path().join("db"))?;
        assert_eq!(h.read_logs(&logs, "alerts.json")?.count, 0);
        fs::create_dir(&logs)?;
        fs::write(logs.join("alerts.json"), format!("{}\n", event(1)))?;
        assert_eq!(h.read_logs(&logs, "alerts.json")?.count, 1);
        assert_eq!(h.read_logs(&logs, "alerts.json")?.count, 0);
        Ok(())
    }

    #[test]
    fn replay_after_failed_commit_and_large_batch() -> Result<()> {
        let d = tempfile::tempdir()?;
        let mut h = History::at(&d.path().join("db"))?;
        h.read_logs(d.path(), "alerts.json")?;
        let p = d.path().join("alerts.json");
        let mut file = File::create(&p)?;
        for i in 0..700 {
            writeln!(file, "{}{}", event(i), " ".repeat(7000))?;
        }
        h.0.execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'full'); END;",
        )?;
        assert!(h.read_logs(d.path(), "alerts.json").is_err());
        assert_eq!(h.unread()?, 0);
        h.0.execute_batch("DROP TRIGGER fail;")?;
        let b = h.read_logs(d.path(), "alerts.json")?;
        assert!(b.more);
        assert_eq!(b.count + h.read_logs(d.path(), "alerts.json")?.count, 700);
        assert_eq!(h.unread()?, 700);
        fs::write(&p, format!("{}\n", event(701)))?;
        assert_eq!(h.read_logs(d.path(), "alerts.json")?.count, 1);
        assert_eq!(h.unread()?, 701);
        Ok(())
    }
}
