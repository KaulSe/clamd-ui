use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
pub struct Finding {
    pub path: PathBuf,
    pub sig: String,
    pub action: Option<String>,
    pub hash: Option<Vec<u8>>,
}
pub struct Attempt {
    pub title: String,
    pub roots: Vec<PathBuf>,
    pub backend: String,
    pub status: String,
    pub processed: usize,
    pub total: Option<usize>,
    pub findings: Vec<Finding>,
    pub show_warnings: bool,
    pub warning_count: usize,
    pub finding_page: usize,
    pub errors: Vec<String>,
    pub location: String,
    pub start: Instant,
    pub elapsed: Duration,
}
