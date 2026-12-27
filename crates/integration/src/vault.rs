use crate::settings::dirs;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File},
    io,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};
fn digest(path: &Path) -> Result<Vec<u8>> {
    let mut h = Sha256::new();
    io::copy(&mut File::open(path)?, &mut h)?;
    Ok(h.finalize().to_vec())
}
pub fn fingerprint(path: &Path) -> Result<Vec<u8>> {
    let m = path.symlink_metadata()?;
    ensure!(
        m.is_file() && m.nlink() == 1,
        "Only regular files with one link can be isolated"
    );
    digest(path)
}
pub struct Vault {
    dir: PathBuf,
    db: Connection,
}
pub struct Item {
    pub id: i64,
    pub path: PathBuf,
    pub state: String,
    pub stage: Option<PathBuf>,
    pub signature: String,
    pub isolated_at: Option<chrono::DateTime<chrono::Local>>,
}
impl Vault {
    pub fn open() -> Result<Self> {
        Self::at(dirs().data_local_dir().join("quarantine"))
    }
    fn at(dir: PathBuf) -> Result<Self> {
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        let m = dir.symlink_metadata()?;
        ensure!(
            m.is_dir() && m.permissions().mode() & 0o077 == 0,
            "Quarantine folder must be private"
        );
        let db = Connection::open(dir.join("index.sqlite"))?;
        db.execute_batch("CREATE TABLE IF NOT EXISTS items(id INTEGER PRIMARY KEY AUTOINCREMENT,path BLOB NOT NULL,hash BLOB NOT NULL,state TEXT NOT NULL,stage BLOB,signature TEXT)")?;
        // Older vaults have no recorded isolation time. Serialize the schema
        // change if a scan and the quarantine page open the vault together.
        let has_timestamp = |conn: &Connection| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('items') WHERE name='isolated_at')",
                [],
                |row| row.get::<_, bool>(0),
            )
        };
        if !has_timestamp(&db)? {
            let tx = rusqlite::Transaction::new_unchecked(
                &db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            if !has_timestamp(&tx)? {
                tx.execute("ALTER TABLE items ADD COLUMN isolated_at INTEGER", [])?;
            }
            tx.commit()?;
        }
        Ok(Self { dir, db })
    }
    pub fn list(&self) -> Result<Vec<Item>> {
        let mut q = self.db.prepare(
            "SELECT id,path,state,stage,signature,isolated_at FROM items ORDER BY id DESC",
        )?;
        Ok(q.query_map([], |r| {
            Ok(Item {
                id: r.get(0)?,
                path: OsString::from_vec(r.get(1)?).into(),
                state: r.get(2)?,
                stage: r
                    .get::<_, Option<Vec<u8>>>(3)?
                    .map(|v| PathBuf::from(OsString::from_vec(v))),
                signature: r.get(4)?,
                isolated_at: r
                    .get::<_, Option<i64>>(5)?
                    .and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0))
                    .map(|date| date.with_timezone(&chrono::Local)),
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
    pub fn isolate(
        &self,
        p: &Path,
        expected: &[u8],
        sig: &str,
        verify: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        ensure!(fingerprint(p)? == expected, "File changed. Scan it again.");
        let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
        io::copy(&mut File::open(p)?, &mut temp)?;
        temp.as_file().sync_all()?;
        ensure!(digest(temp.path())? == expected, "Copy verification failed");
        verify(temp.path())?;
        self.db.execute(
            "INSERT INTO items(path,hash,state,signature) VALUES(?,?,'Transfer incomplete',?)",
            params![p.as_os_str().as_bytes(), expected, sig],
        )?;
        let id = self.db.last_insert_rowid();
        let dest = self.dir.join(id.to_string());
        temp.persist_noclobber(&dest)?;
        File::open(&self.dir)?.sync_all()?;
        // Capture the directory entry before rechecking it, so a replacement at the original path is never unlinked.
        let stage = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .prefix(".clamd-review-")
            .tempdir_in(p.parent().context("missing parent")?)?
            .keep();
        let held = stage.join("original");
        self.db.execute(
            "UPDATE items SET stage=? WHERE id=?",
            params![held.as_os_str().as_bytes(), id],
        )?;
        fs::rename(p, &held)?;
        ensure!(
            fingerprint(&held)? == expected,
            "Source changed. Preserved at {}",
            held.display()
        );
        fs::remove_file(held)?;
        fs::remove_dir(stage)?;
        self.db.execute(
            "UPDATE items SET state='Quarantined',stage=NULL,isolated_at=unixepoch() WHERE id=?",
            [id],
        )?;
        Ok(())
    }
    pub fn restore(&self, id: i64, target: &Path) -> Result<()> {
        let hash: Vec<u8> = self
            .db
            .query_row("SELECT hash FROM items WHERE id=?", [id], |r| r.get(0))?;
        let src = self.dir.join(id.to_string());
        let mut tmp = tempfile::NamedTempFile::new_in(target.parent().context("missing parent")?)?;
        io::copy(&mut File::open(&src)?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        ensure!(digest(tmp.path())? == hash, "Copy verification failed");
        tmp.persist_noclobber(target)?;
        File::open(target.parent().unwrap())?.sync_all()?;
        self.delete(id)
    }
    pub fn delete(&self, id: i64) -> Result<()> {
        let state: String = self
            .db
            .query_row("SELECT state FROM items WHERE id=?", [id], |r| r.get(0))?;
        ensure!(
            state == "Quarantined",
            "Incomplete transfer requires review. Stored copy retained."
        );
        fs::remove_file(self.dir.join(id.to_string()))?;
        self.db.execute("DELETE FROM items WHERE id=?", [id])?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_refuses_overwrite_and_survives_restart() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("example");
        let dir = temp.path().join("store");
        fs::write(&path, "original")?;
        let v = Vault::at(dir.clone())?;
        v.isolate(&path, &fingerprint(&path)?, "test", |_| Ok(()))?;
        assert!(!path.exists());
        drop(v);
        let v = Vault::at(dir)?;
        let items = v.list()?;
        assert!(items[0].isolated_at.is_some());
        let id = items[0].id;
        fs::write(&path, "replacement")?;
        assert!(v.restore(id, &path).is_err());
        assert_eq!(fs::read(&path)?, b"replacement");
        let restored = temp.path().join("restored");
        v.restore(id, &restored)?;
        assert_eq!(fs::read(restored)?, b"original");
        assert!(v.list()?.is_empty());
        Ok(())
    }
    #[test]
    fn legacy_items_keep_an_unknown_isolation_time() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("store");
        DirBuilder::new().mode(0o700).create(&dir)?;
        let db = Connection::open(dir.join("index.sqlite"))?;
        db.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY, path BLOB, hash BLOB, state TEXT, stage BLOB, signature TEXT);
             INSERT INTO items VALUES(1, CAST('/example' AS BLOB), X'00', 'Quarantined', NULL, 'test');",
        )?;
        drop(db);
        let items = Vault::at(dir)?.list()?;
        assert_eq!(items[0].path, Path::new("/example"));
        assert!(items[0].isolated_at.is_none());
        Ok(())
    }

    #[test]
    fn changed_source_preserved() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("source");
        fs::write(&path, "original")?;
        let hash = fingerprint(&path)?;
        fs::write(&path, "new")?;
        assert!(
            Vault::at(temp.path().join("store"))?
                .isolate(&path, &hash, "test", |_| Ok(()))
                .is_err()
        );
        assert_eq!(fs::read(path)?, b"new");
        Ok(())
    }
}
