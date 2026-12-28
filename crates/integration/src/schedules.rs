use crate::settings::{self, atomic, read_optional};
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Datelike, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
    pub scanner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekday: Option<u8>,
}
pub const TARGETS: [&str; 3] = ["installed", "stores", "caches"];
const DEFAULT_CONFIG: &str = include_str!("default-scans.yaml");
pub fn expand(p: &Path) -> PathBuf {
    p.strip_prefix("~")
        .map(|part| settings::home().join(part))
        .unwrap_or_else(|_| p.into())
}
impl Job {
    pub fn custom(id: String, paths: Vec<PathBuf>) -> Self {
        Self {
            id,
            name: String::new(),
            enabled: false,
            scanner: "clamav".into(),
            preset: None,
            paths,
            targets: vec![],
            interval: Some("24h".into()),
            time: None,
            weekday: None,
        }
    }
    pub fn title(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
    pub fn seconds(&self) -> Option<i64> {
        let raw = self.interval.as_deref()?;
        let (n, unit) = raw.split_at_checked(raw.len().checked_sub(1)?)?;
        let factor = match unit {
            "m" => 60,
            "h" => 3600,
            "d" => 86400,
            _ => return None,
        };
        n.parse::<i64>()
            .ok()?
            .checked_mul(factor)
            .filter(|s| (60..=366 * 86400).contains(s))
    }
    pub fn local_time(&self) -> Option<NaiveTime> {
        NaiveTime::parse_from_str(self.time.as_ref()?, "%H:%M").ok()
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            self.targets.iter().collect::<HashSet<_>>().len() == self.targets.len(),
            "Duplicate package category"
        );
        ensure!(
            self.paths.iter().collect::<HashSet<_>>().len() == self.paths.len(),
            "Duplicate scan path"
        );
        ensure!(
            !self.id.is_empty()
                && self
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
            "Use letters, numbers, - or _ in schedule IDs"
        );
        ensure!(self.scanner == "clamav", "Unknown scanner");
        ensure!(
            matches!((&self.interval,&self.time),(Some(_),None) if self.seconds().is_some() && self.weekday.is_none())
                || matches!((&self.interval,&self.time),(None,Some(_)) if self.local_time().is_some() && self.weekday.is_none_or(|d|d<7)),
            "Choose an interval (1m–366d) or local time HH:MM and optional weekday 0–6"
        );
        ensure!(
            (self.id == "quick") == (self.preset.as_deref() == Some("quick")),
            "Quick Scan uses the reserved ID quick"
        );
        match self.preset.as_deref() {
            Some("quick") => ensure!(
                self.paths.is_empty() && self.targets.is_empty(),
                "Quick Scan uses Settings folders"
            ),
            Some(_) => ensure!(
                self.paths.is_empty()
                    && !self.targets.is_empty()
                    && self.targets.iter().all(|s| TARGETS.contains(&s.as_str())),
                "Select at least one valid package category"
            ),
            None => ensure!(
                !self.paths.is_empty() && self.targets.is_empty(),
                "Custom scans require paths"
            ),
        }
        Ok(())
    }
    // Walk local minutes through a daylight saving gap. Use the first occurrence of a repeated hour.
    fn calendar(&self, now: DateTime<Local>) -> i64 {
        let t = self.local_time().expect("validated schedule");
        for day in 0..=8 {
            let date = now.date_naive() + chrono::Duration::days(day);
            if self
                .weekday
                .is_some_and(|d| d as u32 != date.weekday().num_days_from_monday())
            {
                continue;
            }
            for minute in 0..180 {
                if let Some(at) = Local
                    .from_local_datetime(&(date.and_time(t) + chrono::Duration::minutes(minute)))
                    .earliest()
                {
                    if at > now {
                        return at.timestamp();
                    }
                    break;
                }
            }
        }
        unreachable!("a weekly time occurs within eight days")
    }
    fn next(&self, now: DateTime<Local>, previous: Option<i64>) -> i64 {
        if let Some(interval) = self.seconds() {
            let base = previous.unwrap_or(now.timestamp());
            return base + (1 + (now.timestamp() - base).max(0) / interval) * interval;
        }
        self.calendar(now)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Discovery {
    #[serde(default)]
    pub roots: Vec<PathBuf>,
    #[serde(default = "default_presets")]
    pub presets: BTreeMap<String, BTreeMap<String, PackagePaths>>,
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            presets: default_presets(),
        }
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PackagePaths {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub find: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub search_paths: Vec<PathBuf>,
}

fn default_presets() -> BTreeMap<String, BTreeMap<String, PackagePaths>> {
    bundled_config().discovery.presets
}

fn bundled_config() -> Config {
    serde_yaml_ng::from_str(DEFAULT_CONFIG).expect("bundled scan configuration must be valid")
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub discovery: Discovery,
    pub scans: Vec<Job>,
}
impl Config {
    pub fn initial() -> Self {
        let mut config = bundled_config();
        config.discovery.roots.retain(|p| expand(p).is_dir());
        config
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.scans.is_empty(), "Keep at least one [[scans]] entry");
        ensure!(self.version == 1, "Unsupported scans.yaml version");
        let mut ids = HashSet::new();
        for j in &self.scans {
            ensure!(ids.insert(&j.id), "Duplicate ID {}", j.id);
            j.validate().with_context(|| j.id.clone())?;
            if let Some(name) = j.preset.as_deref().filter(|name| *name != "quick") {
                let preset = self
                    .discovery
                    .presets
                    .get(name)
                    .with_context(|| format!("Unknown discovery preset {name}"))?;
                for target in &j.targets {
                    ensure!(
                        preset.contains_key(target),
                        "{name} has no {target} discovery rules"
                    );
                }
            }
        }
        let rules = self
            .discovery
            .presets
            .values()
            .flat_map(|preset| preset.values());
        for rule in rules.clone() {
            for suffix in &rule.find {
                ensure!(
                    !suffix.as_os_str().is_empty()
                        && suffix
                            .components()
                            .all(|c| matches!(c, std::path::Component::Normal(_))),
                    "Discovery find entries must be relative directory names or suffixes"
                );
            }
        }
        for p in self
            .discovery
            .roots
            .iter()
            .chain(self.scans.iter().flat_map(|j| &j.paths))
            .chain(rules.flat_map(|rule| rule.paths.iter().chain(&rule.search_paths)))
        {
            ensure!(
                expand(p).is_absolute()
                    && !p
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir)),
                "Use absolute paths or ~/ without .."
            );
        }
        Ok(())
    }
}
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Record {
    timing: String,
    pub due: Option<i64>,
    pub attempt: Option<i64>,
    pub success: Option<i64>,
    pub outcome: String,
    automatic: bool,
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct State {
    pub setup: bool,
    pub records: BTreeMap<String, Record>,
}
impl State {
    fn reconcile(&mut self, c: &Config, now: DateTime<Local>) {
        self.records
            .retain(|id, _| c.scans.iter().any(|j| j.id == *id));
        for j in &c.scans {
            let r = self.records.entry(j.id.clone()).or_default();
            let key = format!(
                "{} {:?} {:?} {:?}",
                j.enabled, j.interval, j.time, j.weekday
            );
            if key != r.timing {
                r.timing = key;
                r.due = j.enabled.then(|| j.next(now, None));
            }
        }
    }
    pub fn is_automatic(&self, id: &str) -> bool {
        self.records.get(id).is_some_and(|r| r.automatic)
    }
    pub fn due(&self, now: i64) -> Option<String> {
        self.records
            .iter()
            .filter_map(|(id, r)| Some((r.due?, id)))
            .filter(|(at, _)| *at <= now)
            .min()
            .map(|(_, id)| id.clone())
    }
    pub fn begin(&mut self, j: &Job, auto: bool, now: DateTime<Local>) {
        let r = self.records.get_mut(&j.id).unwrap();
        if auto {
            r.due = Some(j.next(now, r.due))
        }
        r.attempt = Some(now.timestamp());
        r.automatic = auto;
        r.outcome = "Running".into();
    }
    pub fn finish(&mut self, j: &Job, outcome: String, ok: bool, now: DateTime<Local>) {
        let Some(r) = self.records.get_mut(&j.id) else {
            return;
        };
        if r.automatic && r.due.is_some_and(|d| d <= now.timestamp()) {
            r.due = Some(j.next(now, r.due))
        }
        if ok {
            r.success = Some(now.timestamp())
        }
        r.outcome = outcome;
    }
}

pub const SCANS_FILE: &str = "scans.yaml";
pub const STATE_FILE: &str = "schedule-state.yaml";

pub struct Store {
    pub config: Config,
    pub state: State,
    raw: String,
    path: PathBuf,
    state_path: PathBuf,
}
impl Store {
    pub fn acquire_lock() -> Result<fs::File> {
        let d = settings::dirs();
        let data = d.data_local_dir();
        fs::create_dir_all(data)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join("scheduler.lock"))?;
        lock.try_lock().context(
            "Another ClamAV window may be scheduling scans. Close the other app and reload.",
        )?;
        Ok(lock)
    }
    pub fn open() -> Result<Self> {
        let d = settings::dirs();
        let fresh = !d.config_dir().join(settings::SETTINGS_FILE).try_exists()?
            && !d.data_local_dir().join("quarantine").try_exists()?;
        Self::load(d.config_dir(), d.data_local_dir(), fresh)
    }
    fn load(dir: &Path, data: &Path, fresh: bool) -> Result<Self> {
        let path = dir.join(SCANS_FILE);
        let state_path = data.join(STATE_FILE);
        let yaml = read_optional(&path)?;
        let saved_state = read_optional(&state_path)?;
        let config: Config = match &yaml {
            Some(raw) => serde_yaml_ng::from_str(raw).context("Invalid scans.yaml")?,
            None if saved_state.is_none() => Config::initial(),
            None => bail!("Cannot read scans.yaml"),
        };
        let mut state: State = match saved_state {
            Some(raw) => serde_yaml_ng::from_str(&raw).context("Invalid schedule-state.yaml")?,
            None => State {
                setup: fresh && yaml.is_none(),
                ..Default::default()
            },
        };
        config.validate()?;
        let creating = yaml.is_none();
        let raw = match yaml {
            Some(raw) => raw,
            None => serde_yaml_ng::to_string(&config)?,
        };
        let now = Local::now();
        state.reconcile(&config, now);
        for j in &config.scans {
            if state.records[&j.id].outcome == "Running" {
                state.finish(j, "Interrupted".into(), false, now)
            }
        }
        let s = Self {
            config,
            state,
            raw,
            path,
            state_path,
        };
        if creating {
            atomic(&s.path, &s.raw)?;
        }
        s.persist()?;
        Ok(s)
    }
    pub fn persist(&self) -> Result<()> {
        atomic(&self.state_path, &serde_yaml_ng::to_string(&self.state)?)
            .context("Cannot save schedule state")
    }
    pub fn reload(&mut self) -> Result<bool> {
        let raw = fs::read_to_string(&self.path).context("Cannot read scans.yaml")?;
        if raw == self.raw {
            return Ok(false);
        }
        let c: Config = serde_yaml_ng::from_str(&raw).context("Invalid scans.yaml")?;
        c.validate()?;
        self.apply(c, raw)?;
        Ok(true)
    }
    fn apply(&mut self, c: Config, raw: String) -> Result<()> {
        let mut state = self.state.clone();
        state.reconcile(&c, Local::now());
        atomic(&self.state_path, &serde_yaml_ng::to_string(&state)?)?;
        self.config = c;
        self.raw = raw;
        self.state = state;
        Ok(())
    }
    pub fn save(&mut self, c: Config) -> Result<()> {
        c.validate()?;
        ensure!(
            self.raw == fs::read_to_string(&self.path)?,
            "scans.yaml changed. Reload before editing."
        );
        if c == self.config {
            return Ok(());
        }
        let raw = serde_yaml_ng::to_string(&c)?;
        atomic(&self.path, &raw)?;
        self.apply(c, raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use tempfile::tempdir;
    #[test]
    fn file_and_ui_edits() {
        let d = tempdir().unwrap();
        let open = || Store::load(d.path(), d.path(), true).unwrap();
        let mut s = open();
        assert!(s.state.setup);
        assert!(s.config.scans.iter().all(|j| !j.enabled));
        s.state.setup = false;
        s.persist().unwrap();
        let annotated = format!("# my schedules\n{}", s.raw);
        fs::write(&s.path, &annotated).unwrap();
        assert!(s.save(s.config.clone()).is_err());
        assert!(s.reload().unwrap());
        let mut c = s.config.clone();
        c.scans[1].enabled = true;
        c.scans[0].weekday = Some(2);
        c.discovery.roots = vec!["~/Development".into()];
        c.scans
            .push(Job::custom("docs".into(), vec!["~/Documents".into()]));
        s.save(c.clone()).unwrap();
        let mut s = open();
        assert!(!s.state.setup);
        assert_eq!(s.config, c);
        c.scans.pop();
        c.scans[0].weekday = None;
        c.scans[0].time = None;
        c.scans[0].interval = Some("30m".into());
        s.save(c.clone()).unwrap();
        assert_eq!(open().config, c);
        fs::write(&s.path, "invalid!").unwrap();
        assert!(s.reload().is_err());
        assert_eq!(s.config, c);
        assert_eq!(fs::read_to_string(&s.path).unwrap(), "invalid!");
    }
    #[test]
    fn validates_before_dispatch() {
        let c = Config::initial();
        for (k, v) in [
            ("scanner", "other"),
            ("interval", "0m"),
            ("interval", "9999999999999999999999d"),
            ("interval", "é"),
            ("preset", "other"),
            ("id", "quick"),
            ("time", "08:00"),
        ] {
            let mut value = serde_yaml_ng::to_value(&c).unwrap();
            value["scans"][1][k] = serde_yaml_ng::Value::String(v.into());
            assert!(
                serde_yaml_ng::from_value::<Config>(value)
                    .unwrap()
                    .validate()
                    .is_err(),
                "{k} {v}"
            )
        }
        let mut other = c;
        other
            .scans
            .push(Job::custom("bad".into(), vec!["~/../other".into()]));
        assert!(other.validate().is_err());
    }
    #[test]
    fn restart_preserves_next_run_and_reports_interruption() {
        let dir = tempdir().unwrap();
        let open = || Store::load(dir.path(), dir.path(), false).unwrap();
        let mut s = open();
        let mut config = s.config.clone();
        config.scans[1].enabled = true;
        s.save(config).unwrap();
        let next_run = s.state.records["javascript"].due;
        s.state.begin(&s.config.scans[1], false, Local::now());
        s.persist().unwrap();
        let s = open();
        assert_eq!(s.state.records["javascript"].outcome, "Interrupted");
        assert_eq!(s.state.records["javascript"].due, next_run);
        assert_eq!(s.config.scans.len(), 3);
    }
    #[test]
    fn intervals_coalesce_and_manual_runs_keep_cadence() {
        let now = Local::now();
        let mut c = Config::initial();
        c.scans[1].enabled = true;
        c.scans[2].enabled = true;
        let mut s = State::default();
        s.reconcile(&c, now);
        let at = |h| now + Duration::hours(h);
        assert_eq!(s.due(at(5).timestamp()), None);
        assert_eq!(s.due(at(14).timestamp()).as_deref(), Some("javascript"));
        let j = &c.scans[1];
        s.begin(j, true, at(14));
        assert_eq!(s.records[&j.id].due, Some(at(18).timestamp()));
        assert_eq!(s.due(at(14).timestamp()).as_deref(), Some("python"));
        s.finish(j, "Canceled".into(), false, at(19));
        assert_eq!(s.records[&j.id].due, Some(at(24).timestamp()));
        s.begin(j, false, at(20));
        s.finish(j, "Completed".into(), true, at(21));
        assert_eq!(s.records[&j.id].due, Some(at(24).timestamp()));
        assert_eq!(s.records[&j.id].success, Some(at(21).timestamp()));
        c.scans[1].enabled = false;
        s.reconcile(&c, at(22));
        assert_eq!(s.records["javascript"].due, None);
    }
}
