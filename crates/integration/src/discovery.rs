use crate::{
    schedules::{Discovery, Job},
    settings::{self, Settings},
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use walkdir::WalkDir;

#[derive(Default)]
pub struct Found {
    pub paths: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub warning_count: usize,
}
impl Found {
    fn warn(&mut self, msg: String) {
        self.warning_count += 1;
        if self.warnings.len() < 8 {
            self.warnings.push(msg)
        }
    }
    fn add(&mut self, p: PathBuf) {
        if self.paths.iter().any(|q| p.starts_with(q)) {
            return;
        }
        self.paths.retain(|q| !q.starts_with(&p));
        self.paths.push(p)
    }
}
pub fn resolve(job: &Job, discovery: &Discovery, s: &Settings, stop: &AtomicBool) -> Found {
    let mut excluded = s.excluded.clone();
    excluded.push(settings::dirs().data_local_dir().join("quarantine"));
    excluded.extend(["/dev", "/sys", "/proc"].map(PathBuf::from));
    find(job, discovery, &s.quick, &excluded, &settings::home(), stop)
}
fn find(
    job: &Job,
    discovery: &Discovery,
    quick: &[PathBuf],
    excluded: &[PathBuf],
    home: &Path,
    stop: &AtomicBool,
) -> Found {
    let mut out = Found::default();
    let allowed = |p: &Path| !excluded.iter().any(|e| p.starts_with(e));
    let expand = |path: &Path| {
        path.strip_prefix("~")
            .map(|part| home.join(part))
            .unwrap_or_else(|_| path.into())
    };
    let mut direct = vec![];
    let mut trees = BTreeMap::new();
    match job.preset.as_deref() {
        None => direct.extend(job.paths.iter().map(|p| (expand(p), false))),
        Some("quick") => direct.extend(quick.iter().cloned().map(|p| (p, false))),
        Some(name) => {
            let Some(preset) = discovery.presets.get(name) else {
                out.warn(format!("Unknown discovery preset {name}"));
                return out;
            };
            for rule in job.targets.iter().filter_map(|target| preset.get(target)) {
                direct.extend(rule.paths.iter().map(|p| (expand(p), true)));
                if !rule.find.is_empty() {
                    for (path, optional) in discovery
                        .roots
                        .iter()
                        .map(|p| (p, false))
                        .chain(rule.search_paths.iter().map(|p| (p, true)))
                    {
                        let (can_skip, suffixes) = trees
                            .entry(expand(path))
                            .or_insert_with(|| (true, Vec::new()));
                        *can_skip &= optional;
                        suffixes.extend(&rule.find);
                    }
                }
            }
        }
    }
    for (root, optional) in direct {
        if stop.load(Ordering::Relaxed) {
            return out;
        }
        if !allowed(&root) {
            continue;
        }
        match fs::symlink_metadata(&root) {
            Ok(m) if m.is_dir() || m.is_file() => out.add(root),
            Ok(_) => out.warn(format!("Skipped link or special file {}", root.display())),
            Err(e) if optional && e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => out.warn(format!("{}: {e}", root.display())),
        }
    }
    for (root, (optional, suffixes)) in trees {
        if !allowed(&root) || optional && matches!(root.try_exists(), Ok(false)) {
            continue;
        }
        let mut iter = WalkDir::new(root)
            .follow_root_links(false)
            .same_file_system(true)
            .into_iter();
        while !stop.load(Ordering::Relaxed) {
            let Some(entry) = iter.next() else { break };
            match entry {
                Err(e) => out.warn(e.to_string()),
                Ok(e) if e.file_type().is_dir() => {
                    if !allowed(e.path()) {
                        iter.skip_current_dir()
                    } else if suffixes.iter().any(|suffix| e.path().ends_with(suffix)) {
                        out.add(e.into_path());
                        iter.skip_current_dir();
                    }
                }
                _ => (),
            }
        }
    }
    out.paths.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedules::Config;
    #[test]
    fn javascript_cache_selection_includes_yarn_and_bun() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let caches = [
            ".bun/install/cache",
            ".yarn/berry/cache",
            "Library/Caches/Yarn",
            "app/.yarn/cache",
        ];
        for path in caches.into_iter().chain(["app/node_modules"]) {
            fs::create_dir_all(home.join(path)).unwrap();
        }
        let discovery = Discovery {
            roots: vec![home.join("app")],
            ..Discovery::default()
        };
        let mut job = Config::initial().scans.remove(1);
        let resolve = |job: &Job| find(job, &discovery, &[], &[], home, &AtomicBool::new(false));
        job.targets = vec!["caches".into()];
        assert_eq!(resolve(&job).paths, caches.map(|path| home.join(path)));
        job.targets = vec!["installed".into()];
        assert_eq!(resolve(&job).paths, [home.join("app/node_modules")]);
    }

    #[test]
    fn yaml_can_add_a_package_manager() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join(".cargo/registry/src");
        fs::create_dir_all(&path).unwrap();
        let config: Config = serde_yaml_ng::from_str(
            r#"
version: 1
discovery:
  presets:
    cargo:
      stores:
        paths: [~/.cargo/registry/src]
scans:
  - id: cargo
    scanner: clamav
    preset: cargo
    targets: [stores]
    interval: 1d
"#,
        )
        .unwrap();
        config.validate().unwrap();
        let found = find(
            &config.scans[0],
            &config.discovery,
            &[],
            &[],
            home.path(),
            &AtomicBool::new(false),
        );
        assert_eq!(found.paths, [path]);
    }

    #[test]
    fn packages() {
        let tmp = tempfile::tempdir().unwrap();
        let h = tmp.path();
        for p in [
            "app/node_modules/.pnpm/pkg/node_modules",
            "app/.venv/lib/python3.13/site-packages",
            "skip/node_modules",
            "other/node_modules",
            ".local/share/pnpm/store",
            ".cache/pip",
        ] {
            fs::create_dir_all(h.join(p)).unwrap()
        }
        std::os::unix::fs::symlink(h.join("other"), h.join("app/link")).unwrap();
        let c = Config::initial();
        let d = Discovery {
            roots: vec![
                h.join("app"),
                h.join("app"),
                h.join("skip"),
                h.join("missing"),
            ],
            ..Discovery::default()
        };
        let run = |j: &Job| find(j, &d, &[], &[h.join("skip")], h, &AtomicBool::new(false));
        let js = run(&c.scans[1]);
        assert_eq!(
            js.paths,
            [
                h.join(".local/share/pnpm/store"),
                h.join("app/node_modules")
            ]
        );
        assert_eq!(js.warning_count, 1);
        let mut py = c.scans[2].clone();
        assert_eq!(run(&py).paths.len(), 2);
        py.targets = vec!["caches".into()];
        assert_eq!(run(&py).paths, [h.join(".cache/pip")]);
        assert!(
            find(&py, &d, &[], &[], h, &AtomicBool::new(true))
                .paths
                .is_empty()
        );
    }
}

#[cfg(test)]
mod pipeline {
    use super::*;
    use crate::{
        scan::{self, Event},
        schedules::Config,
    };
    use std::{
        sync::{Arc, mpsc},
        time::Duration,
    };

    fn package_scan(available: bool) {
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("app/node_modules/demo");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("index.js"), "export default 42").unwrap();
        let mut settings = Settings::default();
        if !available {
            settings.scanner = dir.path().join("no-scanner");
            settings.socket = dir.path().join("no-daemon");
        }
        let mut config = Config::initial();
        config.scans[1].targets = vec!["installed".into()];
        config.discovery.roots = vec![dir.path().into()];
        let stop = Arc::new(AtomicBool::new(false));
        // Use the fixture as the user's home to avoid discovering their actual packages.
        let found = find(
            &config.scans[1],
            &config.discovery,
            &[],
            &[],
            dir.path(),
            &stop,
        );
        assert_eq!(found.paths, vec![package.parent().unwrap().to_path_buf()]);
        let (tx, rx) = mpsc::sync_channel(128);
        scan::run_desktop(settings, found.paths, false, stop, tx);
        let mut processed = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(120)).unwrap() {
                Event::Progress(n, _) => processed += n,
                Event::End(status) => {
                    assert_eq!(status, if available { "Completed" } else { "Incomplete" });
                    assert_eq!(processed, usize::from(available));
                    break;
                }
                _ => (),
            }
        }
    }
    #[test]
    fn unavailable_scanner_is_incomplete() {
        package_scan(false)
    }
    #[test]
    #[ignore = "requires local ClamAV signatures"]
    fn real_package_scan() {
        package_scan(true)
    }
}
