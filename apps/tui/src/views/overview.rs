use light_contracts::{DataOrigin, SimSnapshot, SimStatus};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::{charts, table_rules};
use crate::action::Action;
use crate::app::{App, Tab};
use crate::avatars::{self, Series};
use crate::fmt;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, Button, StatCard, panel};

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let compact = area.width < 128;
    let readings_height = if compact { 6 } else { 5 };
    let summary_height = if area.height < readings_height + 5 + 9 {
        8
    } else {
        9
    };
    let [readings, charts, summary] = Layout::vertical([
        Constraint::Length(readings_height),
        Constraint::Min(5),
        Constraint::Length(summary_height),
    ])
    .areas(area);

    let right_width = ((area.width / 5) * 2).max(33).min(area.width / 2);
    let columns = Layout::horizontal([Constraint::Fill(1), Constraint::Length(right_width)]);
    render_readings(app, frame, readings, hits, compact, &columns);
    render_charts(app, frame, charts, hits, &columns);
    let [bench, system] = columns.areas(summary);
    bench_summary(app, frame, bench, hits);
    system_panel(app, frame, system);
}

fn render_charts(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap, columns: &Layout) {
    let [energy, step] = columns.areas(area);
    charts::energy(app, frame, energy, false);
    hits.push(energy, Action::GoTo(Tab::Simulation));
    let step_us: Vec<f64> = app.sim.step_us.iter().collect();
    charts::sparkline(
        frame,
        step,
        "Step time",
        &step_us,
        Series::Timing,
        |us| fmt::duration(std::time::Duration::from_secs_f64(us * 1e-6)),
        false,
    );
}

struct Reading {
    title: &'static str,
    origin: Option<DataOrigin>,
    value: Span<'static>,
    detail: Span<'static>,
}

impl Reading {
    fn heading(&self) -> String {
        self.origin.map_or_else(
            || self.title.into(),
            |origin| format!("{} · {origin}", self.title),
        )
    }

    fn measured(self, width: u16) -> Line<'static> {
        let source = self.origin.map_or_else(
            || Span::raw("       "),
            |origin| {
                Span::styled(
                    widgets::fixed(&origin.to_string(), 7, false),
                    avatars::origin(origin),
                )
            },
        );
        let value_width = usize::from(width).saturating_sub(21);
        table_rules::columns(
            [
                Span::styled(widgets::fixed(self.title, 12, false), theme::label()),
                source,
                Span::styled(
                    table_rules::fit(&self.value.content, value_width, true),
                    self.value.style,
                ),
            ],
            theme::base(),
            false,
        )
    }
}

fn supplementary_reading(title: &'static str, value: Span<'static>, width: u16) -> Line<'static> {
    Reading {
        title,
        origin: None,
        value,
        detail: Span::default(),
    }
    .measured(width)
}

fn render_readings(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    hits: &mut HitMap,
    compact: bool,
    columns: &Layout,
) {
    let snapshot = app.sim.snapshot.as_ref();
    let session = session_reading(app, &app.sim.status(), snapshot);
    let tick = tick_reading(snapshot);
    let throughput = throughput_reading(snapshot);
    let energy = energy_reading(snapshot);

    if compact {
        let [left, right] = columns.areas(area);
        let left_w = left.width.saturating_sub(2);
        let right_w = right.width.saturating_sub(2);
        let time = snapshot.map_or_else(unavailable, |s| {
            Span::styled(format!("{:.4} s", s.sim_time), theme::value())
        });
        let particles = snapshot.map_or_else(unavailable, |s| {
            Span::styled(
                fmt::count(u64::from(s.config.particle_count)),
                theme::value(),
            )
        });
        let momentum = snapshot.map_or_else(unavailable, |s| {
            Span::styled(fmt::sci(s.invariants.momentum_magnitude()), theme::value())
        });
        reading_group(
            app,
            frame,
            left,
            hits,
            session.title,
            [
                table_rules::reading("State", session.value, left_w, 8),
                table_rules::reading(tick.title, tick.value, left_w, 8),
                table_rules::reading("Sim time", time, left_w, 8),
                session.detail.into(),
            ],
        );
        reading_group(
            app,
            frame,
            right,
            hits,
            "Measurements",
            [
                throughput.measured(right_w),
                energy.measured(right_w),
                supplementary_reading("Particles", particles, right_w),
                supplementary_reading("Momentum", momentum, right_w),
            ],
        );
        return;
    }

    let [left, right] = columns.areas(area);
    let split = Layout::horizontal([Constraint::Fill(1); 2]);
    let [session_area, tick_area] = split.areas(left);
    let [throughput_area, energy_area] = split.areas(right);
    for (reading, column) in [session, tick, throughput, energy].into_iter().zip([
        session_area,
        tick_area,
        throughput_area,
        energy_area,
    ]) {
        StatCard {
            title: &reading.heading(),
            value: reading.value.into(),
            detail: reading.detail.into(),
            action: Action::GoTo(Tab::Simulation),
        }
        .render(frame, column, app.surface_pointer(), hits);
    }
}

fn reading_group(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    hits: &mut HitMap,
    title: &str,
    lines: [Line<'static>; 4],
) {
    let hovered = widgets::hovered(app.surface_pointer(), area);
    let block = panel(title, false).style(avatars::panel(hovered));
    frame.render_widget(Paragraph::new(Vec::from(lines)).block(block), area);
    hits.push(area, Action::GoTo(Tab::Simulation));
}

fn unavailable() -> Span<'static> {
    Span::styled("—", theme::faint())
}

fn session_reading(app: &App, status: &SimStatus, snapshot: Option<&SimSnapshot>) -> Reading {
    let (mark, ink) = super::simulation::status_mark(app, status);
    Reading {
        title: "Session",
        origin: None,
        value: Span::styled(
            format!("{mark} {status}"),
            ink.add_modifier(ratatui::style::Modifier::BOLD),
        ),
        detail: snapshot.map_or_else(
            || Span::styled("press n or space to create", theme::dim()),
            |s| {
                Span::styled(
                    format!("{} · {}", s.config.integrator, s.config.layout),
                    theme::dim(),
                )
            },
        ),
    }
}

fn tick_reading(snapshot: Option<&SimSnapshot>) -> Reading {
    Reading {
        title: "Tick",
        origin: None,
        value: snapshot.map_or_else(unavailable, |s| {
            Span::styled(fmt::count(s.tick), theme::value())
        }),
        detail: snapshot.map_or_else(unavailable, |s| {
            Span::styled(format!("t = {:.4}", s.sim_time), theme::dim())
        }),
    }
}

fn throughput_reading(snapshot: Option<&SimSnapshot>) -> Reading {
    Reading {
        title: "Throughput",
        origin: Some(snapshot.map_or(DataOrigin::Unknown, |s| {
            s.meta.field("perf.particles_per_sec").origin
        })),
        value: snapshot.map_or_else(unavailable, |s| {
            Span::styled(fmt::rate(s.perf.particles_per_sec), theme::value())
        }),
        detail: snapshot.map_or_else(unavailable, |s| {
            Span::styled(
                format!(
                    "{} particles",
                    fmt::count(u64::from(s.config.particle_count))
                ),
                theme::dim(),
            )
        }),
    }
}

fn energy_reading(snapshot: Option<&SimSnapshot>) -> Reading {
    Reading {
        title: "Energy error",
        origin: Some(snapshot.map_or(DataOrigin::Unknown, |s| {
            s.meta.field("invariants.energy").origin
        })),
        value: snapshot.map_or_else(unavailable, |s| {
            s.invariants.relative_energy_error_checked().map_or_else(
                || Span::styled("undefined", theme::dim()),
                |error| Span::styled(fmt::sci(error), theme::energy_error(error)),
            )
        }),
        detail: snapshot.map_or_else(unavailable, |s| {
            Span::styled(
                format!("|p| {}", fmt::sci(s.invariants.momentum_magnitude())),
                theme::dim(),
            )
        }),
    }
}

fn bench_summary(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let title = format!(
        "Benchmarks · {} workload",
        app.bench
            .selected()
            .map_or("UNKNOWN".into(), |d| d.meta.provenance.origin.to_string())
    );
    let block = panel(&title, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    hits.push(area, Action::GoTo(Tab::Benchmarks));

    let [info, gauge, _, buttons] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    let selected = app.bench.selected();
    let shown = app.bench.active.as_ref().or(selected.map(|d| &d.id));
    let record = shown.and_then(|id| app.bench.records.get(id));

    let mut lines = vec![widgets::kv(
        "registered",
        Span::styled(app.bench.list.len().to_string(), theme::value()),
        12,
    )];
    if let Some(id) = shown {
        lines.push(widgets::kv(
            "benchmark",
            Span::styled(id.to_string(), theme::value()),
            12,
        ));
    }
    if let Some(stats) = record.and_then(|r| r.stats) {
        lines.push(widgets::kv(
            "mean / p99",
            Span::styled(
                format!(
                    "{} / {}",
                    fmt::duration(stats.mean),
                    fmt::duration(stats.p99)
                ),
                theme::value(),
            ),
            12,
        ));
    }
    frame.render_widget(Paragraph::new(lines), info);

    frame.render_widget(
        super::activity::benchmark_progress(record, app.uptime(), app.reduced_motion),
        gauge,
    );

    let running = app.bench.active.is_some();
    let run_label = if buttons.width < 41 {
        "Run"
    } else {
        "Run selected"
    };
    widgets::button_row(
        frame,
        buttons,
        &[
            Button::new(run_label, Action::RunBench)
                .key("enter")
                .primary()
                .enabled(!running && selected.is_some()),
            Button::new("Cancel", Action::CancelBench)
                .key("x")
                .danger()
                .enabled(running),
            Button::new("Open", Action::GoTo(Tab::Benchmarks)).key("4"),
        ],
        app.surface_pointer(),
        hits,
    );
    if let Some((x, y)) = app.surface_pointer()
        && hits.target_at(x, y) == Some((area, Action::GoTo(Tab::Benchmarks)))
    {
        let x = area.x.saturating_add(2);
        let width = Span::raw(&title)
            .width()
            .min(usize::from(area.width.saturating_sub(3)));
        frame.buffer_mut().set_style(
            Rect::new(x, area.y, width as u16, 1),
            avatars::panel_title(true),
        );
    }
}

fn system_panel(app: &App, frame: &mut Frame, area: Rect) {
    let block = panel("Dashboard", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [text, spark] = Layout::vertical([Constraint::Length(5), Constraint::Min(1)]).areas(inner);

    let render_ms = app.ui.render_ms.latest().unwrap_or(0.0);
    let compact = inner.width < 34;
    let label_width = if compact { 6 } else { 9 };
    let backend = |info: &light_contracts::BackendInfo| {
        let name = if compact {
            format!("{} {}", info.name, info.kind)
        } else {
            format!("{} ({})", info.name, info.kind)
        };
        Span::styled(name, theme::value())
    };
    let reading = |label, value| table_rules::reading(label, value, text.width, label_width);
    let lines = vec![
        reading("Sim", backend(&app.backend)),
        reading("Bench", backend(&app.bench_backend)),
        reading(
            "Uptime",
            Span::styled(fmt::uptime(app.uptime()), theme::value()),
        ),
        reading(
            "FPS",
            Span::styled(format!("{:.0}", app.ui.fps()), theme::value()),
        ),
        reading(
            "Render",
            Span::styled(format!("{render_ms:.2} ms"), theme::value()),
        ),
    ];
    frame.render_widget(Paragraph::new(lines), text);

    let values: Vec<f64> = app.ui.render_ms.iter().collect();
    let width = spark.width as usize;
    let tail = &values[values.len().saturating_sub(width)..];
    let max = tail.iter().copied().fold(f64::MIN_POSITIVE, f64::max);
    charts::sparkline_plot(frame, spark, tail, max, Series::Timing);
}

#[cfg(test)]
mod tests {
    use light_contracts::{Integrator, Layout as ParticleLayout, Provenance};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    #[test]
    fn streaming_readouts_keep_their_dividers_and_right_edges() {
        let mut app = crate::app::testing::mock_app(7);
        app.update(Action::CreateSession);
        app.reduced_motion = true;
        let mut terminal = Terminal::new(TestBackend::new(72, 22)).unwrap();
        for (tick, rate, expected_tick, expected_rate) in [
            (99, 1_900.0, "99", "1.90 k/s"),
            (1_000_000, 1_230_000_000.0, "1_000_000", "1.23 G/s"),
        ] {
            let snapshot = app.sim.snapshot.as_mut().unwrap();
            snapshot.tick = tick;
            snapshot.perf.particles_per_sec = rate;
            terminal
                .draw(|frame| crate::views::render(&app, frame, &mut HitMap::default()))
                .unwrap();
            let buffer = terminal.backend().buffer();
            let row = |y| (0..72).map(|x| buffer[(x, y)].symbol()).collect::<Vec<_>>();
            let tick_row = row(4);
            assert_eq!(tick_row[10], "│");
            assert_eq!(
                tick_row[38 - expected_tick.len()..38].concat(),
                expected_tick
            );
            let rate_row = row(3);
            assert_eq!(rate_row[52], "│");
            assert_eq!(rate_row[60], "│");
            assert_eq!(
                rate_row[71 - expected_rate.len()..71].concat(),
                expected_rate
            );
            // Both stacked panels share the same outer split at column 39.
            for y in [3, 9, 17] {
                assert_eq!(buffer[(39, y)].symbol(), "│");
            }
        }
    }

    #[test]
    fn compact_overview_shows_complete_readings_and_keeps_actions() {
        let mut app = crate::app::testing::mock_app(7);
        app.bench_backend.name = "light-bench/mock".into();
        app.update(Action::CreateSession);
        let snapshot = app.sim.snapshot.as_mut().unwrap();
        snapshot.config.integrator = Integrator::SymplecticEuler;
        snapshot.config.layout = ParticleLayout::AoSoA { lanes: u16::MAX };
        snapshot.perf.particles_per_sec = 123_456_000.0;
        snapshot.invariants.initial_energy = 8.0;
        snapshot.invariants.energy = 9.0;
        snapshot.meta = snapshot.meta.clone().with_field(
            "invariants.energy",
            "reduced energy",
            Provenance::live("energy-test"),
        );
        for tick in 1..=4 {
            let tick = f64::from(tick);
            app.sim.energy.push((tick, tick * 1e-5));
            app.sim.step_us.push(tick * 100.0);
        }

        let mut terminal = Terminal::new(TestBackend::new(72, 22)).unwrap();
        let mut hits = HitMap::default();
        terminal
            .draw(|frame| crate::views::render(&app, frame, &mut hits))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let lines: Vec<String> = (0..22)
            .map(|y| (0..72).map(|x| buffer[(x, y)].symbol()).collect())
            .collect();
        for reading in [
            "symplectic euler · AoSoA x65535",
            "Throughput  │MOCK   │123.46 M/s",
            "Energy error│LIVE   │   1.25e-1",
            "Energy drift",
            "Step time",
            "Dashboard",
            "Bench  │ light-bench/mock local",
            "Uptime │",
            "Render │",
        ] {
            assert!(
                lines.iter().any(|line| line.contains(reading)),
                "missing {reading}: {lines:#?}"
            );
        }
        assert!(
            lines
                .iter()
                .flat_map(|line| line.chars())
                .any(|cell| ('\u{2801}'..='\u{28ff}').contains(&cell)),
            "missing energy chart"
        );
        assert!(
            lines[9..12]
                .iter()
                .flat_map(|line| line.chars().skip(40))
                .any(|cell| matches!(cell, '⠁' | '⠂' | '⠄' | '⡀')),
            "missing step-time sparkline"
        );
        for action in [
            Action::RunBench,
            Action::GoTo(Tab::Simulation),
            Action::GoTo(Tab::Benchmarks),
        ] {
            assert!(
                (2..21).any(|y| (0..72).any(|x| hits.at(x, y) == Some(action))),
                "missing {action:?}"
            );
        }
    }
}
