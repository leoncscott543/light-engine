use std::time::Duration;

use light_contracts::SimStatus;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::activity::{self, Pulse};
use super::{charts, table_rules};
use crate::action::Action;
use crate::app::{App, ConfigField};
use crate::avatars::{self, Signal};
use crate::fmt;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, Button, hovered, panel};

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let [left, right] =
        Layout::horizontal([Constraint::Length(44), Constraint::Min(0)]).areas(area);
    let [session, config] =
        Layout::vertical([Constraint::Length(9), Constraint::Min(0)]).areas(left);
    session_panel(app, frame, session, hits);
    config_panel(app, frame, config, hits);

    if area.width < 110 {
        let [inv, perf] =
            Layout::vertical([Constraint::Length(9), Constraint::Min(0)]).areas(right);
        invariants_panel(app, frame, inv);
        perf_panel(app, frame, perf);
        return;
    }

    let [tables, energy, sparks] = Layout::vertical([
        Constraint::Length(9),
        Constraint::Min(6),
        Constraint::Length(7),
    ])
    .areas(right);
    let [inv, perf] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(tables);
    invariants_panel(app, frame, inv);
    perf_panel(app, frame, perf);
    charts::energy(app, frame, energy, true);

    let [step, thru] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(sparks);
    let step_us: Vec<f64> = app.sim.step_us.iter().collect();
    charts::sparkline(
        frame,
        step,
        "Step time",
        &step_us,
        crate::avatars::Series::Timing,
        |us| fmt::duration(Duration::from_secs_f64(us * 1e-6)),
        false,
    );
    let throughput: Vec<f64> = app.sim.throughput.iter().collect();
    charts::sparkline(
        frame,
        thru,
        "Throughput",
        &throughput,
        crate::avatars::Series::Invariant,
        fmt::rate,
        false,
    );
}

fn session_panel(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let block = panel("Session", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [status, readouts, buttons] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    let state = app.sim.status();
    let (symbol, ink) = status_mark(app, &state);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!("{symbol} "), ink),
            Span::styled(state.to_string(), theme::sim_status(&state)),
        ])),
        status,
    );
    let [tick, time] = Layout::horizontal([Constraint::Fill(1); 2]).areas(readouts);
    let snapshot = app.sim.snapshot.as_ref();
    for (label, value, slot) in [
        ("Tick", snapshot.map(|s| fmt::count(s.tick)), tick),
        (
            "Time",
            snapshot.map(|s| format!("{:.4} s", s.sim_time)),
            time,
        ),
    ] {
        frame.render_widget(
            Paragraph::new(table_rules::reading(
                label,
                Span::styled(value.unwrap_or_else(|| "—".into()), theme::value()),
                slot.width,
                5,
            )),
            slot,
        );
    }

    let has = app.has_session();
    let running = state == SimStatus::Running;
    let pending = !app.sim.pending_fields().is_empty();
    let run_button = if running {
        Button::new("⏸ Pause", Action::ToggleRun)
            .key("space")
            .primary()
    } else {
        Button::new("▶ Start", Action::ToggleRun)
            .key("space")
            .primary()
    };
    let lifecycle = if has {
        Button::new("Destroy", Action::DestroySession)
            .key("D")
            .danger()
    } else {
        Button::new("Create", Action::CreateSession).key("n")
    };
    widgets::button_row(
        frame,
        buttons,
        &[
            run_button,
            Button::new("Step", Action::Step(1))
                .key(".")
                .enabled(has && !running),
            Button::new("+100", Action::Step(100))
                .key(">")
                .enabled(has && !running),
            lifecycle,
            Button::new("Reset", Action::ResetSession)
                .key("r")
                .enabled(has),
            Button::new("Recreate", Action::RecreateSession)
                .key("R")
                .enabled(has && pending),
        ],
        app.surface_pointer(),
        hits,
    );
}

/// A running simulation gets its own pulse. Held and faulted states stay fixed.
pub(super) fn status_mark(app: &App, state: &SimStatus) -> (&'static str, Style) {
    let (mark, signal) = match state {
        SimStatus::Running => (
            activity::pulse(Pulse::Simulation, app.uptime(), app.reduced_motion),
            Signal::Active,
        ),
        SimStatus::Idle | SimStatus::Inactive => ("○", Signal::Off),
        SimStatus::Paused => ("‖", Signal::Off),
        SimStatus::Faulted(_) => ("×", Signal::Off),
    };
    (mark, avatars::signal(signal))
}

fn config_panel(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let title = if app.has_session() {
        "Config"
    } else {
        "Config (draft)"
    };
    let block = panel(title, true);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let pending = app.sim.pending_fields();
    for (i, field) in ConfigField::ALL.iter().enumerate() {
        let y = inner.y + i as u16;
        if y >= inner.bottom() {
            break;
        }
        let row = Rect::new(inner.x, y, inner.width, 1);
        let value_w = 18u16;
        let x = row.right().saturating_sub(value_w + 4);
        let steppers = (x > row.x + 19).then(|| {
            [
                Rect::new(x, y, 2, 1),
                Rect::new(x + 2, y, value_w, 1),
                Rect::new(x + 2 + value_w, y, 2, 1),
            ]
        });
        let over_stepper = steppers.is_some_and(|[dec, _, inc]| {
            hovered(app.surface_pointer(), dec) || hovered(app.surface_pointer(), inc)
        });
        let selected = *field == app.sim.field;
        let row_style = crate::avatars::row(
            selected,
            hovered(app.surface_pointer(), row) && !over_stepper,
        );
        frame.render_widget(Paragraph::new("").style(row_style), row);
        hits.push(row, Action::FocusField(*field));

        let marker = if pending.contains(field) { "•" } else { " " };
        let live = if field.is_live() && app.has_session() {
            "live"
        } else {
            ""
        };
        let label = format!("{marker} {:<12}", field.label());
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(label, row_style.fg(theme::palette().text_dim)),
                Span::styled(format!("{live:<5}"), row_style.fg(theme::palette().ok)),
            ])),
            row,
        );

        // ◂ value ▸ with clickable arrows
        let Some([dec, value_area, inc]) = steppers else {
            continue;
        };
        let value = field.display(&app.sim.draft);
        let arrow =
            |r: Rect| row_style.patch(crate::avatars::stepper(hovered(app.surface_pointer(), r)));
        frame.render_widget(Paragraph::new(Span::styled(" ◂", arrow(dec))), dec);
        frame.render_widget(
            Paragraph::new(Span::styled(
                widgets::fixed(&value, usize::from(value_w), true),
                row_style,
            ))
            .style(row_style),
            value_area,
        );
        frame.render_widget(Paragraph::new(Span::styled("▸ ", arrow(inc))), inc);
        hits.push(dec, Action::AdjustField(*field, -1));
        hits.push(inc, Action::AdjustField(*field, 1));
    }

    let hint_y = inner.y + ConfigField::ALL.len() as u16 + 1;
    if hint_y < inner.bottom() {
        let hint = if !pending.is_empty() {
            Line::styled(
                "• changed — Recreate (R) to apply",
                Style::new().fg(theme::palette().warn),
            )
        } else if app.has_session() {
            Line::styled("dt is live · others need R", theme::faint())
        } else {
            Line::styled("↑↓ select · ←→ adjust · n create", theme::faint())
        };
        frame.render_widget(
            Paragraph::new(hint),
            Rect::new(inner.x + 1, hint_y, inner.width.saturating_sub(1), 1),
        );
    }
}

fn invariants_panel(app: &App, frame: &mut Frame, area: Rect) {
    let title = format!(
        "Invariants · {}",
        app.sim
            .snapshot
            .as_ref()
            .map_or("UNKNOWN", |s| s.meta.label())
    );
    let block = panel(&title, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(s) = &app.sim.snapshot else {
        widgets::empty_state(frame, inner, "no session", "invariants appear once created");
        return;
    };
    let inv = &s.invariants;
    let rel = inv.relative_energy_error_checked();
    let l = inv.angular_momentum;
    let reading = |label, value| table_rules::reading(label, value, inner.width, 11);
    let lines = vec![
        reading(
            "H",
            Span::styled(format!("{:.6e}", inv.energy), theme::value()),
        ),
        reading(
            "H₀",
            Span::styled(format!("{:.6e}", inv.initial_energy), theme::value()),
        ),
        reading(
            "|ΔH|/|H₀|",
            rel.map_or_else(
                || Span::styled("undefined", theme::dim()),
                |e| Span::styled(fmt::sci(e), theme::energy_error(e)),
            ),
        ),
        reading(
            "|p|",
            Span::styled(fmt::sci(inv.momentum_magnitude()), theme::value()),
        ),
        reading(
            "|L|",
            Span::styled(
                fmt::sci(
                    l.iter()
                        .fold(0.0_f64, |norm, component| norm.hypot(*component)),
                ),
                theme::value(),
            ),
        ),
        reading(
            "ω error",
            Span::styled(fmt::sci(inv.symplectic_error), theme::value()),
        ),
        reading(
            "symplectic",
            Span::styled(
                if s.config.integrator.is_symplectic() {
                    "yes"
                } else {
                    "no"
                },
                theme::value(),
            ),
        ),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn perf_panel(app: &App, frame: &mut Frame, area: Rect) {
    let title = format!(
        "Performance · {}",
        app.sim
            .snapshot
            .as_ref()
            .map_or("UNKNOWN", |s| s.meta.label())
    );
    let block = panel(&title, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(s) = &app.sim.snapshot else {
        widgets::empty_state(
            frame,
            inner,
            "no session",
            "performance appears once created",
        );
        return;
    };
    let p = &s.perf;
    let reading = |label, value| table_rules::reading(label, value, inner.width, 11);
    let [text, _, gauge_label, gauge] = Layout::vertical([
        Constraint::Length(4),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let lines = vec![
        reading(
            "step",
            Span::styled(fmt::duration(p.step_time), theme::value()),
        ),
        reading(
            "throughput",
            Span::styled(fmt::rate(p.particles_per_sec), theme::value()),
        ),
        reading(
            "memory",
            Span::styled(fmt::bytes(p.memory_bytes), theme::value()),
        ),
        reading(
            "layout",
            Span::styled(s.config.layout.to_string(), theme::value()),
        ),
    ];
    frame.render_widget(Paragraph::new(lines), text);
    frame.render_widget(
        Paragraph::new(Span::styled("SIMD lane utilization", theme::label())),
        gauge_label,
    );
    frame.render_widget(
        widgets::progress(
            if p.lane_utilization.is_finite() {
                p.lane_utilization.clamp(0.0, 1.0)
            } else {
                0.0
            },
            format!("{:.1}%", p.lane_utilization * 100.0),
        ),
        gauge,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;

    #[test]
    fn stepper_hover_stays_inside_the_control() {
        let mut app = crate::app::testing::mock_app(3);
        let field = ConfigField::Timestep;
        let mut terminal = Terminal::new(TestBackend::new(44, 12)).unwrap();
        let mut hits = HitMap::default();
        terminal
            .draw(|frame| config_panel(&app, frame, frame.area(), &mut hits))
            .unwrap();
        let before = terminal.backend().buffer().clone();
        let action = Action::AdjustField(field, 1);
        let (x, y) = (0..12)
            .flat_map(|y| (0..44).map(move |x| (x, y)))
            .find(|&(x, y)| hits.at(x, y) == Some(action))
            .unwrap();
        let label = (0..x)
            .find(|&col| hits.at(col, y) == Some(Action::FocusField(field)))
            .unwrap();
        app.update(Action::Hover(x, y));
        hits.clear();
        terminal
            .draw(|frame| config_panel(&app, frame, frame.area(), &mut hits))
            .unwrap();
        let after = terminal.backend().buffer();
        assert_ne!(after[(x, y)].style(), before[(x, y)].style());
        assert_eq!(after[(label, y)], before[(label, y)]);
        assert_eq!(hits.at(x, y), Some(action));
    }
}
