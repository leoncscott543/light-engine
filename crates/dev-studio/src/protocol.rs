//! Version 1 of the file-backed supervisor status and control protocol.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;

const VERSION: u64 = 1;
const MAX_STATUS_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Pending,
    Compiling,
    Ready,
    Failed,
    Superseded,
    Idle,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Compiling => "Compiling",
            Self::Ready => "Ready",
            Self::Failed => "Failed",
            Self::Superseded => "Superseded",
            Self::Idle => "Idle",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Build {
    pub phase: Phase,
    pub generation: u64,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Status {
    pub version: u64,
    pub phase: Phase,
    pub auto: bool,
    pub ui_generation: u64,
    pub compiled_generation: Option<u64>,
    pub backend_endpoint: Option<String>,
    pub uptime_ms: u64,
    pub duration_ms: Option<u64>,
    pub changed: Vec<String>,
    pub history: Vec<Build>,
    pub log_tail: Vec<String>,
}

pub fn read_status(dir: &Path) -> io::Result<Status> {
    let mut bytes = Vec::new();
    fs::File::open(dir.join("studio.json"))?
        .take(MAX_STATUS_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_STATUS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "studio status is too large",
        ));
    }
    let status: Status = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if status.version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported studio protocol version {}", status.version),
        ));
    }
    Ok(status)
}

pub fn request_auto(dir: &Path, auto: bool) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = dir.join(format!(
        ".studio-auto-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = file.write_all(if auto { b"on" } else { b"off" });
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, dir.join("studio-auto")));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn request_build(dir: &Path) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("studio-build"))?;
    Ok(())
}

#[cfg(test)]
pub(crate) const EXAMPLE: &str = r#"{
  "version": 1, "phase": "ready", "auto": true, "ui_generation": 7, "compiled_generation": 8,
  "backend_endpoint": "tcp/127.0.0.1:7447", "uptime_ms": 83244, "duration_ms": 1610,
  "changed": ["apps/tui/src/views/chrome.rs", "apps/tui/src/input.rs"],
  "history": [
    {"phase": "ready", "generation": 5, "duration_ms": 1220},
    {"phase": "failed", "generation": 6, "duration_ms": 710},
    {"phase": "ready", "generation": 7, "duration_ms": 1610}
  ],
  "log_tail": ["Compiling light_tui", "Finished dev profile"]
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_status_and_control_files_round_trip() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("light-studio-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let result = (|| {
            fs::write(dir.join("studio.json"), EXAMPLE)?;
            let status = read_status(&dir)?;
            assert_eq!(status.ui_generation, 7);
            assert_eq!(status.history[1].phase, Phase::Failed);
            fs::write(
                dir.join("studio.json"),
                EXAMPLE.replace("failed", "superseded"),
            )?;
            assert_eq!(read_status(&dir)?.history[1].phase, Phase::Superseded);
            request_auto(&dir, true)?;
            request_auto(&dir, false)?;
            assert_eq!(fs::read_to_string(dir.join("studio-auto"))?, "off");
            request_build(&dir)?;
            request_build(&dir)?;
            assert!(dir.join("studio-build").is_file());
            fs::write(
                dir.join("studio.json"),
                EXAMPLE.replace("\"version\": 1", "\"version\": 2"),
            )?;
            assert_eq!(
                read_status(&dir).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            Ok(())
        })();
        for name in ["studio.json", "studio-auto", "studio-build"] {
            let _ = fs::remove_file(dir.join(name));
        }
        fs::remove_dir(&dir)?;
        result
    }
}
