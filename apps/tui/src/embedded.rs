//! Ratatui launcher and lab in a host-owned view with no terminal I/O.

use std::time::Instant;

use light_contracts::{BenchClient, SimConnection};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

use crate::app::App;
use crate::hit::HitMap;
use crate::launch::{Launch, Transition};
use crate::{input, views};

pub use crate::input::{Input, Key};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Screen {
    Launch,
    Lab,
    Closed,
}

/// Owns presentation state and the handles to the host's simulation and
/// benchmark clients. The embedding host controls frame cadence and input.
pub struct LightSurface {
    screen: Screen,
    launch: Launch,
    app: App,
    terminal: Terminal<TestBackend>,
    hits: HitMap,
}

impl LightSurface {
    pub fn new(sim: Box<dyn SimConnection>, bench: Box<dyn BenchClient>) -> Self {
        let terminal = Terminal::new(TestBackend::new(1, 1)).unwrap_or_else(|never| match never {});
        Self {
            screen: Screen::Launch,
            launch: Launch::default(),
            app: App::new(sim, bench),
            terminal,
            hits: HitMap::default(),
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Paint the shared launch scene at display resolution for graphical hosts.
    /// The terminal buffer still owns the layout, controls, and input regions.
    pub fn launch_eclipse(&self, width: u16, height: u16, pixels: &mut Vec<u8>) {
        self.launch
            .paint_eclipse(width.min(720), height.min(360), pixels);
    }

    /// Last launch-art bounds in cells, shared with tap handling.
    pub fn launch_art_area(&self) -> ratatui::layout::Rect {
        self.launch.art_area()
    }

    /// A host can offer a full-size dismiss button while the lab owns focus.
    pub fn overlay_open(&self) -> bool {
        self.screen == Screen::Lab && (self.app.show_help || self.app.inspector.open)
    }

    /// Apply the embedding host's reduced-motion preference to every screen.
    pub fn set_reduced_motion(&mut self, value: bool) {
        self.app.reduced_motion = value;
        self.launch.set_reduced_motion(value);
    }

    /// The host can present its system keyboard while the query is being edited.
    pub fn wants_query_input(&self) -> bool {
        self.screen == Screen::Lab
            && self.app.tab == crate::app::Tab::Particles
            && self.app.explorer.editing
            && !self.app.inspector.open
    }

    /// Update and render into a grid of styled cells. Each dimension must be
    /// at least one. The host displays the returned frame and maps taps back
    /// to its zero-based cell coordinates.
    pub fn frame(&mut self, columns: u16, rows: u16) -> &Buffer {
        assert!(columns > 0 && rows > 0, "frame dimensions must be positive");
        let area = self.terminal.backend().buffer().area;
        if (area.width, area.height) != (columns, rows) {
            self.terminal.backend_mut().resize(columns, rows);
        }

        match self.screen {
            Screen::Launch => {
                self.terminal
                    .draw(|frame| self.launch.draw(frame))
                    .unwrap_or_else(|never| match never {});
            }
            Screen::Lab => {
                self.app.tick();
                self.hits.clear();
                let render_start = Instant::now();
                self.terminal
                    .draw(|frame| views::render(&self.app, frame, &mut self.hits))
                    .unwrap_or_else(|never| match never {});
                self.app.record_frame(render_start.elapsed());
            }
            Screen::Closed => {
                self.terminal
                    .draw(|_| {})
                    .unwrap_or_else(|never| match never {});
            }
        }
        self.terminal.backend().buffer()
    }

    pub fn input(&mut self, input: Input) -> Screen {
        match self.screen {
            Screen::Launch => match self.launch.input(input) {
                Transition::Enter => self.screen = Screen::Lab,
                Transition::Close => self.screen = Screen::Closed,
                Transition::Stay | Transition::Redraw => {}
            },
            Screen::Lab => {
                if let Some(action) = input::map_input(&self.app, &self.hits, input) {
                    self.app.update(action);
                    if !self.app.running {
                        self.screen = Screen::Closed;
                    }
                }
            }
            Screen::Closed => {}
        }
        self.screen
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use light_contracts::SimStatus;

    use crate::action::Action;
    use crate::app::{RunState, Tab, testing::mock_clients};

    use super::*;

    const COLUMNS: u16 = 72;
    const ROWS: u16 = 22;

    fn tap_label(surface: &mut LightSurface, label: &str) -> Screen {
        let buffer = surface.frame(COLUMNS, ROWS);
        let label = label.chars().collect::<Vec<_>>();
        for row in 0..ROWS {
            let cells = (0..COLUMNS).map(|column| buffer[(column, row)].symbol().chars().next());
            let cells = cells.collect::<Vec<_>>();
            if let Some(column) = cells
                .windows(label.len())
                .position(|cells| cells.iter().copied().eq(label.iter().copied().map(Some)))
            {
                return surface.input(Input::Tap {
                    column: column as u16,
                    row,
                });
            }
        }
        panic!("visible label not found: {label:?}");
    }

    fn tap_action(surface: &mut LightSurface, action: Action) {
        surface.frame(COLUMNS, ROWS);
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                if surface.hits.at(column, row) == Some(action) {
                    assert_eq!(surface.input(Input::Tap { column, row }), Screen::Lab);
                    return;
                }
            }
        }
        panic!("no touch target for {action:?}");
    }

    #[test]
    fn compact_surface_accepts_a_touch_only_lab_workflow() {
        let (sim, bench) = mock_clients(42);
        let mut surface = LightSurface::new(sim, bench);
        surface.frame(COLUMNS, ROWS);
        assert_eq!(
            surface.input(Input::Tap { column: 16, row: 6 }),
            Screen::Launch
        );
        assert_eq!(tap_label(&mut surface, "Let there be light"), Screen::Lab);

        tap_action(&mut surface, Action::GoTo(Tab::Simulation));
        tap_action(&mut surface, Action::ToggleRun);
        assert_eq!(surface.app.sim.status(), SimStatus::Running);
        tap_action(&mut surface, Action::ToggleRun);
        assert_eq!(surface.app.sim.status(), SimStatus::Paused);
        let tick = surface.app.sim.snapshot.as_ref().unwrap().tick;
        tap_action(&mut surface, Action::Step(1));
        assert_eq!(surface.app.sim.snapshot.as_ref().unwrap().tick, tick + 1);

        tap_action(&mut surface, Action::ToggleInspector);
        assert!(surface.app.inspector.open);
        assert_eq!(tap_label(&mut surface, "Close"), Screen::Lab);
        assert!(!surface.app.inspector.open);

        tap_action(&mut surface, Action::GoTo(Tab::Benchmarks));
        tap_action(&mut surface, Action::SelectRow(1));
        assert_eq!(surface.app.bench.selected, 1);
        // Keep the workload in flight while drawing the cancel target.
        surface.app.bench.config.samples = 1000;
        surface.app.bench.config.iters_per_sample = 100;
        tap_action(&mut surface, Action::RunBench);
        let id = surface.app.bench.selected().unwrap().id.clone();
        assert_eq!(surface.app.bench.active.as_ref(), Some(&id));
        tap_action(&mut surface, Action::CancelBench);
        let deadline = Instant::now() + Duration::from_secs(5);
        while surface.app.bench.active.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
            surface.frame(COLUMNS, ROWS);
        }
        assert_eq!(surface.app.bench.records[&id].state, RunState::Cancelled);
    }
}
