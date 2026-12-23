//! The launcher shared by the terminal and embedded app.

mod art;

#[cfg(not(target_os = "ios"))]
use std::io;
use std::time::{Duration, Instant};

#[cfg(not(target_os = "ios"))]
use ratatui::DefaultTerminal;
use ratatui::Frame;
#[cfg(not(target_os = "ios"))]
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::layout::{Position, Rect};

use crate::input::{Input, Key};
#[cfg(not(target_os = "ios"))]
use crate::reload::{SIGNAL_ENV, Signal};

const INTRO: Duration = Duration::from_millis(7_200);
const GESTURE: Duration = Duration::from_millis(360);

#[derive(Clone, Copy)]
struct Tilt {
    from: f64,
    started: Instant,
}

#[derive(Default, PartialEq)]
enum Hover {
    #[default]
    None,
    Action,
    Optics,
}

pub(crate) struct Launch {
    tilt: i16,
    movement: Option<Tilt>,
    first_frame: Option<Instant>,
    glint: Option<Instant>,
    hover: Hover,
    action: Rect,
    art: Rect,
    mono: bool,
    reduced_motion: bool,
}

impl Default for Launch {
    fn default() -> Self {
        let mono = std::env::var_os("NO_COLOR").is_some();
        Self {
            tilt: 0,
            movement: None,
            first_frame: None,
            glint: None,
            hover: Hover::None,
            action: Rect::default(),
            art: Rect::default(),
            mono,
            reduced_motion: mono || std::env::var_os("LIGHT_REDUCED_MOTION").is_some(),
        }
    }
}

pub(crate) enum Transition {
    Stay,
    Redraw,
    Enter,
    Close,
}

impl Launch {
    #[cfg(any(feature = "embedded", target_os = "ios"))]
    pub(crate) fn paint_eclipse(&self, width: u16, height: u16, pixels: &mut Vec<u8>) {
        let now = Instant::now();
        let phase = self
            .first_frame
            .map_or(0.0, |started| progress(now, started, INTRO));
        let scene = art::Eclipse::new(
            if self.reduced_motion { 1.0 } else { phase },
            self.tilt_at(now),
        );
        scene.paint_rgba(width, height, pixels);
    }

    pub(crate) fn draw(&mut self, frame: &mut Frame) {
        self.draw_at(frame, Instant::now());
    }

    #[cfg(any(feature = "embedded", target_os = "ios"))]
    pub(crate) fn art_area(&self) -> Rect {
        self.art
    }

    #[cfg(any(feature = "embedded", target_os = "ios"))]
    pub(crate) fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced || self.mono;
        if self.reduced_motion {
            self.movement = None;
            self.glint = None;
        }
    }

    fn draw_at(&mut self, frame: &mut Frame, now: Instant) {
        let started = *self.first_frame.get_or_insert(now);
        let intro = if self.reduced_motion {
            1.0
        } else {
            progress(now, started, INTRO)
        };
        let gesture = self
            .glint
            .map_or(1.0, |start| progress(now, start, GESTURE));
        let phase = if intro < 1.0 { intro } else { gesture };
        let flash = if phase < 1.0 {
            (phase * std::f64::consts::PI).sin()
        } else {
            0.0
        };
        (self.action, self.art) = art::draw(
            frame,
            art::Optics {
                tilt: self.tilt_at(now),
                reveal: intro,
                flash,
                action_hover: self.hover == Hover::Action,
                mono: self.mono,
            },
        );
    }

    #[cfg(not(target_os = "ios"))]
    fn animating(&self, now: Instant) -> bool {
        !self.reduced_motion
            && (self
                .first_frame
                .is_none_or(|start| progress(now, start, INTRO) < 1.0)
                || self
                    .glint
                    .is_some_and(|start| progress(now, start, GESTURE) < 1.0))
    }

    pub(crate) fn input(&mut self, input: Input) -> Transition {
        match input {
            Input::Key(Key::Enter) => Transition::Enter,
            Input::Key(Key::Escape | Key::Char('q')) => Transition::Close,
            Input::Key(Key::Left) => self.move_art(-1),
            Input::Key(Key::Right) => self.move_art(1),
            Input::Tap { column, row } if self.action.contains(Position::new(column, row)) => {
                Transition::Enter
            }
            Input::Tap { column, row } if self.art.contains(Position::new(column, row)) => {
                let middle = self.art.x + self.art.width / 2;
                self.move_art(if column < middle { -1 } else { 1 })
            }
            Input::Hover { column, row } => self.hover_at(Position::new(column, row)),
            _ => Transition::Stay,
        }
    }

    fn move_art(&mut self, step: i16) -> Transition {
        let next = (self.tilt + step).clamp(-8, 8);
        if self.tilt == next {
            return Transition::Stay;
        }
        if !self.reduced_motion {
            let now = Instant::now();
            self.movement = Some(Tilt {
                from: self.tilt_at(now),
                started: now,
            });
            self.glint = Some(now);
        }
        self.tilt = next;
        Transition::Redraw
    }

    fn tilt_at(&self, now: Instant) -> f64 {
        let target = f64::from(self.tilt);
        if let Some(movement) = self.movement {
            let t = progress(now, movement.started, GESTURE);
            let eased = 1.0 - (1.0 - t).powi(3);
            movement.from + (target - movement.from) * eased
        } else {
            target
        }
    }

    fn hover_at(&mut self, position: Position) -> Transition {
        let hover = if self.action.contains(position) {
            Hover::Action
        } else if self.art.contains(position) {
            Hover::Optics
        } else {
            Hover::None
        };
        if hover == self.hover {
            return Transition::Stay;
        }
        if !self.reduced_motion && hover != Hover::None {
            self.glint = Some(Instant::now());
        }
        self.hover = hover;
        Transition::Redraw
    }
}

fn progress(now: Instant, started: Instant, duration: Duration) -> f64 {
    (now.saturating_duration_since(started).as_secs_f64() / duration.as_secs_f64()).min(1.0)
}

#[cfg(not(target_os = "ios"))]
pub fn run(terminal: &mut DefaultTerminal) -> io::Result<bool> {
    let reload = Signal::from_env();
    let watch = std::env::var_os(SIGNAL_ENV).is_some();
    let mut launch = Launch::default();
    let mut redraw = true;
    let mut animate = false;
    let mut next_frame = Instant::now();
    loop {
        if reload.requested()? {
            return Ok(false);
        }
        let now = Instant::now();
        if redraw || (animate && now >= next_frame) {
            terminal.draw(|frame| launch.draw(frame))?;
            redraw = false;
            animate = launch.animating(now);
            next_frame = now + Duration::from_millis(40);
        }
        // Poll only while an effect or a development watch is active.
        let timeout = if animate {
            Some(next_frame.saturating_duration_since(Instant::now()))
        } else {
            watch.then_some(Duration::from_millis(100))
        };
        if let Some(timeout) = timeout
            && !event::poll(timeout)?
        {
            continue;
        }
        let transition = match event::read()? {
            Event::Resize(_, _) => Transition::Redraw,
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                    return Ok(false);
                }
                launch.input(Input::Key(key.code.into()))
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => launch
                .input(Input::Tap {
                    column: mouse.column,
                    row: mouse.row,
                }),
            Event::Mouse(mouse)
                if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(_)) =>
            {
                launch.input(Input::Hover {
                    column: mouse.column,
                    row: mouse.row,
                })
            }
            _ => Transition::Stay,
        };
        match transition {
            Transition::Enter => return Ok(true),
            Transition::Close => return Ok(false),
            Transition::Redraw => redraw = true,
            Transition::Stay => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;

    #[test]
    fn intro_animates_without_moving_the_touch_target() {
        let mut launch = Launch {
            reduced_motion: false,
            mono: false,
            ..Launch::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(72, 28)).unwrap();
        let now = Instant::now();
        terminal.draw(|frame| launch.draw_at(frame, now)).unwrap();
        let initial = terminal.backend().buffer().clone();
        let action = launch.action;
        terminal
            .draw(|frame| launch.draw_at(frame, now + INTRO / 2))
            .unwrap();
        assert_ne!(&initial, terminal.backend().buffer());
        assert_eq!(launch.action, action);
        assert!(matches!(
            launch.input(Input::Tap {
                column: action.x + action.width / 2,
                row: action.y,
            }),
            Transition::Enter
        ));
    }

    #[test]
    fn reduced_motion_shows_the_complete_scene_immediately() {
        let mut launch = Launch {
            reduced_motion: true,
            ..Launch::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(46, 19)).unwrap();
        let now = Instant::now();
        terminal.draw(|frame| launch.draw_at(frame, now)).unwrap();
        let initial = terminal.backend().buffer().clone();
        terminal
            .draw(|frame| launch.draw_at(frame, now + INTRO))
            .unwrap();
        assert_eq!(&initial, terminal.backend().buffer());
        assert!(matches!(
            launch.input(Input::Key(Key::Right)),
            Transition::Redraw
        ));
        assert_eq!(launch.tilt_at(now + INTRO), 1.0);
    }
}
