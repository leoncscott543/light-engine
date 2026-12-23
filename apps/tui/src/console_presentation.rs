use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use light_contracts::ParticleQuery;
use light_tui::desktop::{App, Tab, Theme};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
struct ViewState {
    tab: usize,
    theme: String,
    query: String,
    editor: Option<(String, usize)>,
    bench: Option<String>,
    telemetry_scroll: usize,
}

impl ViewState {
    fn capture(app: &App) -> Self {
        Self {
            tab: app.tab.index(),
            theme: app.theme.name().into(),
            query: app.explorer.query.to_string(),
            editor: app
                .explorer
                .editing
                .then(|| (app.explorer.input.clone(), app.explorer.cursor)),
            bench: app.bench.selected().map(|bench| bench.id.0.clone()),
            telemetry_scroll: app.telemetry_scroll,
        }
    }

    fn apply(self, app: &mut App) {
        if let Some(tab) = Tab::ALL.get(self.tab) {
            app.tab = *tab;
        }
        if let Some(theme) = Theme::parse(&self.theme) {
            app.theme = theme;
        }
        if let Ok(query) = ParticleQuery::parse(&self.query) {
            app.explorer.input = query.to_string();
            app.explorer.query = query;
        }
        if let Some((draft, cursor)) = self.editor {
            app.explorer.cursor = cursor.min(draft.chars().count());
            app.explorer.input = draft;
            app.explorer.editing = true;
        }
        if let Some(index) = app
            .bench
            .list
            .iter()
            .position(|item| Some(&item.id.0) == self.bench.as_ref())
        {
            app.bench.selected = index;
        }
        app.telemetry_scroll = self.telemetry_scroll;
    }
}

#[derive(Deserialize, Serialize)]
pub struct Checkpoint {
    version: u8,
    active: usize,
    views: Vec<ViewState>,
}

impl Checkpoint {
    pub fn load() -> io::Result<Option<Self>> {
        let Some(path) = checkpoint_path() else {
            return Ok(None);
        };
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let checkpoint: Self = serde_json::from_reader(file.take(1024 * 1024))?;
        Ok((checkpoint.version == 1).then_some(checkpoint))
    }

    pub fn apply(
        self,
        first: App,
        mut build: impl FnMut() -> io::Result<App>,
    ) -> (Vec<App>, usize) {
        let mut views = vec![first];
        for (index, state) in self.views.into_iter().enumerate() {
            if index > 0 {
                match build() {
                    Ok(app) => views.push(app),
                    Err(_) => break,
                }
            }
            state.apply(&mut views[index]);
        }
        let active = self.active.min(views.len() - 1);
        (views, active)
    }

    pub fn save<'a>(
        views: impl IntoIterator<Item = &'a Mutex<App>>,
        active: usize,
    ) -> io::Result<()> {
        let Some(path) = checkpoint_path() else {
            return Ok(());
        };
        let data = Self {
            version: 1,
            active,
            views: views
                .into_iter()
                .map(|view| {
                    view.lock()
                        .map(|app| ViewState::capture(&app))
                        .map_err(|_| io::Error::other("view worker stopped"))
                })
                .collect::<io::Result<_>>()?,
        };
        let temp = path.with_extension("tmp");
        serde_json::to_writer(File::create(&temp)?, &data)?;
        fs::rename(temp, path)
    }
}

fn checkpoint_path() -> Option<PathBuf> {
    std::env::var_os(light_tui::reload::SIGNAL_ENV)
        .map(PathBuf::from)
        .map(|path| path.with_extension("views.json"))
}

pub struct TitleMonitor {
    updates: Receiver<String>,
    stop: Arc<AtomicBool>,
}

impl TitleMonitor {
    pub fn from_env() -> io::Result<Option<Self>> {
        let Some(path) = std::env::var_os("LIGHT_TUI_DEV_TITLE").map(PathBuf::from) else {
            return Ok(None);
        };
        let auto = std::env::var_os("LIGHT_TUI_DEV_AUTO").map(PathBuf::from);
        let preview = auto
            .as_ref()
            .map(|path| path.with_file_name("preview-title.txt"));
        let (sender, updates) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        thread::Builder::new()
            .name("light-dev-title".into())
            .spawn(move || {
                let mut last = None;
                while !worker_stop.load(Ordering::Relaxed) {
                    let paused = auto
                        .as_ref()
                        .and_then(|path| read_small(path).ok())
                        .is_some_and(|mode| mode.trim() == "off");
                    if (last.is_none() || !paused)
                        && let Ok(text) = read_title(&path, preview.as_deref())
                    {
                        let title = text.trim();
                        if !title.is_empty()
                            && title.chars().count() <= 24
                            && !title.chars().any(char::is_control)
                            && last.as_deref() != Some(title)
                        {
                            match sender.try_send(title.to_owned()) {
                                Ok(()) => last = Some(title.to_owned()),
                                Err(TrySendError::Full(_)) => {}
                                Err(TrySendError::Disconnected(_)) => break,
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(40));
                }
            })?;
        Ok(Some(Self { updates, stop }))
    }

    pub fn poll(&self) -> Option<String> {
        self.updates.try_recv().ok()
    }
}

fn read_title(path: &Path, preview: Option<&Path>) -> io::Result<String> {
    if let Some(preview) = preview
        && preview
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(2))
        && let Ok(title) = read_small(preview)
    {
        return Ok(title);
    }
    read_small(path)
}

impl Drop for TitleMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read_small(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?.take(257).read_to_string(&mut text)?;
    if text.len() > 256 {
        return Err(io::Error::other(
            "development presentation value is too large",
        ));
    }
    Ok(text)
}
