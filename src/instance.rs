use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io,
    path::{Path, PathBuf},
};

pub(super) struct Primary {
    // The OS releases the lock even if the app exits unexpectedly.
    _lock: File,
    show_request: PathBuf,
}

impl Primary {
    pub(super) fn acquire(directory: &Path, background: bool) -> io::Result<Option<Self>> {
        fs::create_dir_all(directory)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("desktop.lock"))?;
        let show_request = directory.join("show-desktop");
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: lock,
                show_request,
            })),
            Err(TryLockError::WouldBlock) => {
                if !background {
                    match File::create_new(show_request) {
                        Ok(_) => {}
                        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok(None)
            }
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    pub(super) fn take_show_request(&self) -> bool {
        fs::remove_file(&self.show_request).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::Primary;

    #[test]
    fn repeat_launch_signals_the_existing_session() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let primary = Primary::acquire(directory.path(), false)?.unwrap();
        assert!(Primary::acquire(directory.path(), true)?.is_none());
        assert!(!primary.take_show_request());
        assert!(Primary::acquire(directory.path(), false)?.is_none());
        assert!(primary.take_show_request());
        assert!(!primary.take_show_request());
        drop(primary);
        assert!(Primary::acquire(directory.path(), false)?.is_some());
        Ok(())
    }
}
