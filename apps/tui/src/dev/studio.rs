use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use light_tui::build_status::BuildState;
use serde::Serialize;

const ENTRIES: usize = 32;

pub fn lock(directory: &Path) -> io::Result<File> {
    fs::create_dir_all(directory)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("studio.lock"))?;
    lock.try_lock().map_err(|error| {
        io::Error::other(format!(
            "studio already has a supervisor or could not acquire its lock: {error}"
        ))
    })?;
    Ok(lock)
}

#[derive(Serialize)]
struct Build {
    phase: &'static str,
    generation: u64,
    duration_ms: u64,
}

#[derive(Serialize)]
struct Status<'a> {
    version: u8,
    phase: &'static str,
    auto: bool,
    ui_generation: u64,
    compiled_generation: u64,
    backend_endpoint: Option<&'a str>,
    uptime_ms: u64,
    duration_ms: Option<u64>,
    changed: &'a VecDeque<String>,
    history: &'a VecDeque<Build>,
    log_tail: Vec<String>,
}

pub struct Studio {
    directory: PathBuf,
    started: Instant,
    last_publish: Option<Instant>,
    changed: VecDeque<String>,
    history: VecDeque<Build>,
    pub auto: bool,
    compiled: u64,
    endpoint: Option<String>,
}

impl Studio {
    pub fn new(directory: &Path, endpoint: Option<String>) -> Self {
        Self {
            directory: directory.to_owned(),
            started: Instant::now(),
            last_publish: None,
            changed: VecDeque::new(),
            history: VecDeque::new(),
            auto: true,
            compiled: 0,
            endpoint,
        }
    }

    pub fn controls(&mut self) -> io::Result<bool> {
        self.auto = match fs::read_to_string(self.directory.join("studio-auto")) {
            Ok(mode) => mode.trim() != "off",
            Err(error) if error.kind() == io::ErrorKind::NotFound => true,
            Err(error) => return Err(error),
        };
        match fs::remove_file(self.directory.join("studio-build")) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub fn changes(&mut self, files: impl IntoIterator<Item = String>) {
        for file in files {
            self.changed.retain(|old| old != &file);
            push(&mut self.changed, file);
        }
    }

    pub fn completed(&mut self, phase: &'static str, duration: Duration) {
        if phase == "ready" {
            self.compiled += 1;
        }
        push(
            &mut self.history,
            Build {
                phase,
                generation: self.compiled,
                duration_ms: ms(duration),
            },
        );
    }

    pub fn publish(
        &mut self,
        build: Option<BuildState>,
        generation: u64,
        finished: bool,
    ) -> io::Result<()> {
        let now = Instant::now();
        if !finished
            && self
                .last_publish
                .is_some_and(|then| now.duration_since(then) < Duration::from_millis(200))
        {
            return Ok(());
        }
        self.last_publish = Some(now);
        let phase = if finished {
            "idle"
        } else {
            match build {
                Some(BuildState::Pending) => "pending",
                Some(BuildState::Compiling) => "compiling",
                Some(BuildState::Success) => "ready",
                Some(BuildState::Failed) => "failed",
                _ => "idle",
            }
        };
        let status = Status {
            version: 1,
            phase,
            auto: self.auto,
            ui_generation: generation,
            compiled_generation: self.compiled,
            backend_endpoint: self.endpoint.as_deref(),
            uptime_ms: ms(now.duration_since(self.started)),
            duration_ms: self.history.back().map(|entry| entry.duration_ms),
            changed: &self.changed,
            history: &self.history,
            log_tail: log_tail(&self.directory.join("build.log")).unwrap_or_default(),
        };
        let temp = self.directory.join("studio.json.tmp");
        serde_json::to_writer(File::create(&temp)?, &status)?;
        fs::rename(temp, self.directory.join("studio.json"))
    }
}

fn log_tail(path: &Path) -> io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(4096)))?;
    let mut bytes = Vec::new();
    file.take(4096).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text
        .lines()
        .rev()
        .take(10)
        .map(|line| {
            line.chars()
                .filter(|c| !c.is_control() || *c == '\t')
                .take(240)
                .collect()
        })
        .collect::<Vec<_>>();
    lines.reverse();
    Ok(lines)
}

fn push<T>(queue: &mut VecDeque<T>, item: T) {
    if queue.len() >= ENTRIES {
        queue.pop_front();
    }
    queue.push_back(item);
}

fn ms(duration: Duration) -> u64 {
    duration.as_millis().try_into().unwrap_or(u64::MAX)
}
