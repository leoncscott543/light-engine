//! Ratatui studio presentation and operator actions.

use std::ffi::OsStr;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::Duration;

use ratatui::Frame;
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph, Sparkline};

use crate::protocol::{self, Phase, Status};

const POLL: Duration = Duration::from_millis(125);
const BASE: Color = Color::Rgb(30, 28, 26);
const PANEL: Color = Color::Rgb(39, 36, 33);
const BUTTON: Color = Color::Rgb(57, 51, 45);
const TEXT: Color = Color::Rgb(238, 231, 219);
const MUTED: Color = Color::Rgb(176, 165, 151);
const EDGE: Color = Color::Rgb(116, 106, 93);
const AMBER: Color = Color::Rgb(238, 191, 125);
const GREEN: Color = Color::Rgb(168, 196, 151);
const RED: Color = Color::Rgb(239, 159, 147);

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        ratatui::restore();
    }
}

#[derive(Clone, Copy)]
enum Control {
    Auto,
    Build,
}

struct Studio {
    directory: PathBuf,
    status: Option<Status>,
    status_error: Option<String>,
    feedback: String,
    requested_auto: Option<bool>,
    requested_build: bool,
    log_scroll: usize,
    auto_hit: Rect,
    build_hit: Rect,
    log_hit: Rect,
}

impl Studio {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            status: None,
            status_error: None,
            feedback: String::new(),
            requested_auto: None,
            requested_build: false,
            log_scroll: 0,
            auto_hit: Rect::ZERO,
            build_hit: Rect::ZERO,
            log_hit: Rect::ZERO,
        }
    }

    fn poll(&mut self) {
        match protocol::read_status(&self.directory) {
            Ok(status) => {
                if self.requested_auto == Some(status.auto) {
                    self.requested_auto = None;
                    self.feedback = format!(
                        "Auto-build {}.",
                        if status.auto { "enabled" } else { "paused" }
                    );
                }
                if self.requested_build
                    && matches!(self.directory.join("studio-build").try_exists(), Ok(false))
                {
                    self.requested_build = false;
                    self.feedback = "Supervisor received the build request.".into();
                }
                self.status = Some(status);
                self.status_error = None;
            }
            Err(error) => {
                // Keep the last readable snapshot visible while a publisher restarts.
                self.status_error = Some(if error.kind() == io::ErrorKind::NotFound {
                    "Waiting for supervisor status. Start light-dev.".into()
                } else {
                    format!("Cannot read studio.json: {error}")
                });
            }
        }
    }

    fn control(&mut self, control: Control) {
        match control {
            Control::Auto => {
                let Some(status) = &self.status else {
                    self.feedback =
                        "Auto-build control requires a readable supervisor status.".into();
                    return;
                };
                if self.status_error.is_some() {
                    self.feedback =
                        "Auto-build control requires a readable supervisor status.".into();
                    return;
                }
                let enabled = !self.requested_auto.unwrap_or(status.auto);
                match protocol::request_auto(&self.directory, enabled) {
                    Ok(()) => {
                        self.requested_auto = Some(enabled);
                        self.feedback = format!(
                            "Requested auto-build {}.",
                            if enabled { "on" } else { "off" }
                        );
                    }
                    Err(error) => self.feedback = format!("Auto-build request failed: {error}"),
                }
            }
            Control::Build => {
                self.feedback = match protocol::request_build(&self.directory) {
                    Ok(()) => {
                        self.requested_build = true;
                        "Build requested. Waiting for the supervisor.".into()
                    }
                    Err(error) => format!("Build request failed: {error}"),
                };
            }
        }
    }

    fn input(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                KeyCode::Esc | KeyCode::Char('q') => return false,
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return false;
                }
                KeyCode::Char('a' | 'A')
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.control(Control::Auto)
                }
                KeyCode::Char('b' | 'B')
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.control(Control::Build)
                }
                KeyCode::Up => self.log_scroll = self.log_scroll.saturating_add(1),
                KeyCode::Down => self.log_scroll = self.log_scroll.saturating_sub(1),
                KeyCode::End => self.log_scroll = 0,
                _ => {}
            },
            Event::Mouse(mouse) => {
                let position = Position::new(mouse.column, mouse.row);
                match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) if self.auto_hit.contains(position) => {
                        self.control(Control::Auto);
                    }
                    MouseEventKind::Down(MouseButton::Left)
                        if self.build_hit.contains(position) =>
                    {
                        self.control(Control::Build);
                    }
                    MouseEventKind::ScrollUp if self.log_hit.contains(position) => {
                        self.log_scroll = self.log_scroll.saturating_add(1);
                    }
                    MouseEventKind::ScrollDown if self.log_hit.contains(position) => {
                        self.log_scroll = self.log_scroll.saturating_sub(1);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        true
    }

    fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        frame.render_widget(
            Block::default().style(Style::default().bg(BASE).fg(TEXT)),
            area,
        );
        self.auto_hit = Rect::ZERO;
        self.build_hit = Rect::ZERO;
        self.log_hit = Rect::ZERO;
        if area.width < 64 || area.height < 21 {
            frame.render_widget(
                Paragraph::new("LIGHT STUDIO\nResize to at least 64 × 21 cells. q quits.")
                    .style(Style::default().fg(MUTED)),
                area,
            );
            return;
        }

        let [masthead, summary, controls, body, footer] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Length(4),
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(vec![
                    Span::styled(
                        " LIGHT",
                        Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("  /  DEVELOPMENT STUDIO", Style::default().fg(TEXT)),
                ]),
                Line::styled(
                    format!(" {}", self.directory.display()),
                    Style::default().fg(MUTED),
                ),
            ]),
            masthead,
        );

        let [build, generation, backend] = Layout::horizontal([
            Constraint::Percentage(32),
            Constraint::Percentage(25),
            Constraint::Percentage(43),
        ])
        .areas(summary);
        let status = self.status.as_ref();
        let compiled_ahead = status.and_then(|status| {
            status
                .compiled_generation
                .filter(|generation| *generation > status.ui_generation)
        });
        let phase = status.map_or("Waiting", |status| {
            if compiled_ahead.is_some() && status.phase == Phase::Ready {
                "Built"
            } else {
                status.phase.label()
            }
        });
        let color = if phase == "Built" {
            AMBER
        } else {
            status.map_or(MUTED, |status| phase_color(status.phase))
        };
        let duration = status.and_then(|status| status.duration_ms).map_or_else(
            || "Last build —".into(),
            |ms| format!("Last build {}", elapsed(ms)),
        );
        card(frame, build, " Build ", phase, &duration, color);
        let generation_label = status.map_or_else(
            || "—".into(),
            |status| {
                if status.ui_generation == 0 {
                    "No active UI".into()
                } else if status.phase == Phase::Idle {
                    format!("#{} last active", status.ui_generation)
                } else {
                    format!("#{} active", status.ui_generation)
                }
            },
        );
        let uptime = status.map_or_else(
            || "Uptime —".into(),
            |status| format!("Uptime {}", elapsed(status.uptime_ms)),
        );
        card(
            frame,
            generation,
            " UI generation ",
            &generation_label,
            &status
                .and_then(|status| status.compiled_generation)
                .map_or_else(
                    || "Build generation —".into(),
                    |generation| format!("#{generation} built"),
                ),
            TEXT,
        );
        let endpoint = status
            .and_then(|status| status.backend_endpoint.as_deref())
            .unwrap_or("Not advertised");
        card(
            frame,
            backend,
            " Backend endpoint ",
            endpoint,
            &format!("{uptime} · protocol v1"),
            TEXT,
        );

        let [auto, build_now, feedback] = Layout::horizontal([
            Constraint::Length(21),
            Constraint::Length(18),
            Constraint::Min(0),
        ])
        .areas(controls);
        let auto_mode = if let Some(desired) = self.requested_auto {
            if desired {
                "On requested"
            } else {
                "Off requested"
            }
        } else {
            status.map_or("Unknown", |status| if status.auto { "On" } else { "Off" })
        };
        button(frame, auto, format!("[A] Auto {auto_mode}"));
        button(frame, build_now, "[B] Build now".into());
        self.auto_hit = auto;
        self.build_hit = build_now;
        let feedback_text = self.status_error.as_deref().unwrap_or(&self.feedback);
        frame.render_widget(
            Paragraph::new(format!(" {feedback_text}")).style(Style::default().fg(
                if self.status_error.is_some() {
                    AMBER
                } else {
                    MUTED
                },
            )),
            Rect::new(feedback.x, feedback.y + 1, feedback.width, 1),
        );

        let [rail, logs] =
            Layout::horizontal([Constraint::Percentage(43), Constraint::Min(0)]).areas(body);
        let [history, changed] =
            Layout::vertical([Constraint::Percentage(58), Constraint::Min(0)]).areas(rail);
        draw_history(frame, history, status);
        draw_changed(frame, changed, status);
        self.log_hit = logs;
        draw_logs(frame, logs, status, &mut self.log_scroll);
        frame.render_widget(
            Paragraph::new(" A Auto   B Build   ↑/↓ Log   End Latest   Q Quit")
                .style(Style::default().fg(MUTED)),
            footer,
        );
    }
}

fn phase_color(phase: Phase) -> Color {
    match phase {
        Phase::Ready => GREEN,
        Phase::Failed => RED,
        Phase::Pending | Phase::Compiling => AMBER,
        Phase::Idle | Phase::Superseded => MUTED,
    }
}

fn elapsed(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", ms as f64 / 1000.0)
    } else {
        format!("{}m {:02}s", ms / 60_000, (ms / 1000) % 60)
    }
}

fn panel(title: &str) -> Block<'_> {
    Block::bordered()
        .title(title)
        .title_style(Style::default().fg(MUTED))
        .border_style(Style::default().fg(EDGE))
        .style(Style::default().bg(PANEL))
        .padding(Padding::horizontal(1))
}

fn card(frame: &mut Frame, area: Rect, title: &str, primary: &str, secondary: &str, color: Color) {
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(
                primary,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Line::styled(secondary, Style::default().fg(MUTED)),
        ])
        .block(panel(title)),
        area,
    );
}

fn button(frame: &mut Frame, area: Rect, label: String) {
    frame.render_widget(
        Paragraph::new(label)
            .centered()
            .block(Block::bordered().border_style(Style::default().fg(EDGE)))
            .style(Style::default().bg(BUTTON).fg(AMBER)),
        area,
    );
}

fn draw_history(frame: &mut Frame, area: Rect, status: Option<&Status>) {
    let panel = panel(" Build history / duration ");
    let inner = panel.inner(area);
    frame.render_widget(panel, area);
    let history = status.map_or(&[][..], |status| &status.history[..]);
    if history.is_empty() {
        frame.render_widget(
            Paragraph::new("No completed builds yet.").style(Style::default().fg(MUTED)),
            inner,
        );
        return;
    }
    let chart_height = if inner.height >= 4 { 2 } else { 0 };
    let [chart, rows] =
        Layout::vertical([Constraint::Length(chart_height), Constraint::Min(0)]).areas(inner);
    let durations: Vec<_> = history
        .iter()
        .rev()
        .filter_map(|build| build.duration_ms)
        .take(chart.width as usize)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if !chart.is_empty() && !durations.is_empty() {
        frame.render_widget(
            Sparkline::default()
                .data(&durations)
                .style(Style::default().fg(AMBER)),
            chart,
        );
    }
    let lines: Vec<_> = history
        .iter()
        .rev()
        .take(rows.height as usize)
        .map(|build| {
            let duration = build.duration_ms.map_or_else(|| "—".into(), elapsed);
            Line::from(vec![
                Span::styled(
                    format!("#{:<5} ", build.generation),
                    Style::default().fg(MUTED),
                ),
                Span::styled(
                    format!("{:<10}", build.phase.label()),
                    Style::default().fg(phase_color(build.phase)),
                ),
                Span::styled(duration, Style::default().fg(TEXT)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), rows);
}

fn draw_changed(frame: &mut Frame, area: Rect, status: Option<&Status>) {
    let changed = status.map_or(&[][..], |status| &status.changed[..]);
    let title = format!(" Changed files / {} ", changed.len());
    let panel = panel(&title);
    let inner = panel.inner(area);
    frame.render_widget(panel, area);
    let lines: Vec<_> = if changed.is_empty() {
        vec![Line::styled(
            "No changed paths reported.",
            Style::default().fg(MUTED),
        )]
    } else {
        changed
            .iter()
            .take(inner.height as usize)
            .map(|path| Line::raw(path.as_str()))
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(TEXT)),
        inner,
    );
}

fn draw_logs(frame: &mut Frame, area: Rect, status: Option<&Status>, scroll: &mut usize) {
    let logs = status.map_or(&[][..], |status| &status.log_tail[..]);
    let panel = panel(if *scroll == 0 {
        " Build output / latest "
    } else {
        " Build output / scrolled "
    });
    let inner = panel.inner(area);
    frame.render_widget(panel, area);
    let visible = inner.height as usize;
    *scroll = (*scroll).min(logs.len().saturating_sub(visible));
    let end = logs.len() - *scroll;
    let start = end.saturating_sub(visible);
    let lines: Vec<_> = if logs.is_empty() {
        vec![Line::styled(
            "No build output reported.",
            Style::default().fg(MUTED),
        )]
    } else {
        logs[start..end]
            .iter()
            .map(|line| Line::raw(line.as_str()))
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(TEXT)),
        inner,
    );
}

fn directory(args: impl IntoIterator<Item = std::ffi::OsString>) -> io::Result<Option<PathBuf>> {
    let mut args = args.into_iter();
    let directory = match args.next().as_deref() {
        None => PathBuf::from("target/simtui-dev"),
        Some(arg) if arg == OsStr::new("--help") || arg == OsStr::new("-h") => return Ok(None),
        Some(arg) if arg == OsStr::new("--dir") => PathBuf::from(args.next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "--dir requires a directory")
        })?),
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: light-studio [--dir <path>]",
            ));
        }
    };
    if args.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: light-studio [--dir <path>]",
        ));
    }
    Ok(Some(directory))
}

pub fn run() -> io::Result<()> {
    let Some(directory) = directory(std::env::args_os().skip(1))? else {
        println!(
            "light-studio [--dir <path>]\nDefaults to target/simtui-dev. A toggles auto-build, B requests a build, Q quits."
        );
        return Ok(());
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::other(
            "light-studio requires an interactive terminal",
        ));
    }
    let mut studio = Studio::new(directory);
    let _guard = TerminalGuard;
    let mut terminal = ratatui::try_init()?;
    execute!(io::stdout(), EnableMouseCapture)?;
    loop {
        studio.poll();
        terminal.draw(|frame| studio.draw(frame))?;
        if event::poll(POLL)? && !studio.input(event::read()?) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn dashboard_displays_protocol_data_and_click_targets() {
        let mut studio = Studio::new(PathBuf::from("target/simtui-dev"));
        studio.status = Some(serde_json::from_str(protocol::EXAMPLE).expect("valid fixture"));
        let mut terminal = Terminal::new(TestBackend::new(104, 28)).expect("in-memory backend");
        terminal.draw(|frame| studio.draw(frame)).expect("render");
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        for label in [
            "DEVELOPMENT STUDIO",
            "Ready",
            "#7 active",
            "#8 built",
            "1.61 s",
            "Auto On",
            "Build now",
            "chrome.rs",
            "Finished dev profile",
        ] {
            assert!(rendered.contains(label), "missing {label:?}");
        }
        assert!(!studio.auto_hit.is_empty());
        assert!(!studio.build_hit.is_empty());
        terminal.backend_mut().resize(40, 12);
        terminal
            .draw(|frame| studio.draw(frame))
            .expect("compact render");
        assert!(studio.auto_hit.is_empty());
        assert!(studio.build_hit.is_empty());
    }
}
