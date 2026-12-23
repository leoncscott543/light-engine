//! Workload selection and measurements from the current benchmark provider.

use std::time::Duration;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Bar, BarChart, BarGroup, Paragraph};

use super::{activity, charts, table_rules};
use crate::action::Action;
use crate::app::{App, BenchRecord, RunState};
use crate::avatars::{self, Series};
use crate::fmt;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, Button, hovered, panel, table_panel};

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let compact = area.width < 100 || area.height < 24;
    let [list, detail] = Layout::horizontal([
        Constraint::Length(if compact { 26 } else { 40 }),
        Constraint::Min(0),
    ])
    .areas(area);
    bench_list(app, frame, list, hits);

    let Some(desc) = app.bench.selected() else {
        let block = panel("Details", false);
        let inner = block.inner(detail);
        frame.render_widget(block, detail);
        widgets::empty_state(
            frame,
            inner,
            "no benchmarks registered",
            "This provider has no workloads available",
        );
        return;
    };
    let record = app.bench.records.get(&desc.id);

    let [head, progress, samples, bottom] = Layout::vertical([
        Constraint::Length(if compact { 6 } else { 8 }),
        Constraint::Length(3),
        Constraint::Length(if compact { 4 } else { 8 }),
        Constraint::Min(5),
    ])
    .areas(detail);

    header_panel(app, frame, head, hits, compact);
    progress_panel(app, record, frame, progress);

    let values: Vec<f64> = record
        .map(|r| r.samples.iter().map(|d| d.as_secs_f64() * 1e6).collect())
        .unwrap_or_default();
    charts::sparkline(
        frame,
        samples,
        "Samples",
        &values,
        Series::Timing,
        |us| fmt::duration(Duration::from_secs_f64(us * 1e-6)),
        false,
    );

    let [hist, stats] =
        Layout::horizontal([Constraint::Percentage(60), Constraint::Percentage(40)]).areas(bottom);
    histogram(record, frame, hist);
    stats_panel(record, frame, stats);
}

fn bench_list(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let title = format!("Benchmarks ({})", app.bench.list.len());
    let block = table_panel(&title, true);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.bench.list.is_empty() {
        widgets::empty_state(frame, inner, "nothing registered", "");
        return;
    }

    let group_w = if inner.width < 32 { 0 } else { 8 };
    let badge_w = 8;
    let name_w = usize::from(inner.width)
        .saturating_sub(1 + badge_w + 1 + if group_w > 0 { group_w + 1 } else { 0 });
    let heading = table_rules::heading();
    let divider = table_rules::column(heading, false);
    let mut labels = vec![Span::raw(" ")];
    if group_w > 0 {
        labels.push(Span::styled(
            widgets::fixed("Group", group_w, false),
            heading,
        ));
        labels.push(divider.clone());
    }
    labels.extend([
        Span::styled(widgets::fixed("Workload", name_w, false), heading),
        divider,
        Span::styled(widgets::fixed("Time", badge_w, true), heading),
    ]);
    frame.render_widget(
        Paragraph::new(Line::from(labels)),
        Rect { height: 1, ..inner },
    );
    let badge_divider = inner.right().saturating_sub(badge_w as u16 + 1);
    let group_divider = (group_w > 0).then_some(inner.x + 1 + group_w as u16);
    let body = Rect::new(
        inner.x,
        inner.y.saturating_add(2),
        inner.width,
        inner.height.saturating_sub(2),
    );
    table_rules::header_rule(
        frame,
        Rect::new(
            area.x,
            inner.y.saturating_add(1),
            area.width,
            u16::from(inner.height >= 2),
        ),
        group_divider.into_iter().chain([badge_divider]),
    );
    let height = usize::from(body.height);
    let offset = app
        .bench
        .viewport
        .range(app.bench.selected, app.bench.list.len(), height)
        .start;
    let scroll_area = table_rules::scroll_area(area, body);
    widgets::scrollbar(frame, scroll_area, app.bench.list.len(), offset, height);
    widgets::scrollbar_hits(scroll_area, app.bench.list.len(), height, hits);
    let palette = theme::palette();
    let elapsed = app.uptime();
    let reduced = app.reduced_motion;
    for (row, (i, desc)) in app
        .bench
        .list
        .iter()
        .enumerate()
        .skip(offset)
        .take(height)
        .enumerate()
    {
        let rect = Rect::new(body.x, body.y + row as u16, body.width, 1);
        let selected = i == app.bench.selected;
        let hovered = hovered(app.surface_pointer(), rect);
        let style = avatars::row(selected, hovered);
        let record = app.bench.records.get(&desc.id);
        let badge = match record {
            Some(r) if r.state == RunState::Running => {
                // Show 100% only once the provider has delivered every sample.
                let percent =
                    r.samples.len().saturating_mul(100) / r.config.samples.max(1) as usize;
                format!("{:>3}%", percent.min(100))
            }
            Some(BenchRecord { stats: Some(s), .. }) => fmt::duration(s.mean),
            Some(r) if r.state == RunState::Cancelled => "cancel".into(),
            Some(r) if r.state == RunState::Failed => "failed".into(),
            _ => String::new(),
        };
        let name = desc
            .id
            .0
            .split_once('/')
            .map_or(desc.id.0.as_str(), |(_, n)| n);
        let active = app.bench.active.as_ref() == Some(&desc.id);
        // The active ID can arrive before the first record. The fixed mark
        // column keeps names aligned while the provider starts the workload.
        let (marker, ink) = match (active, record) {
            (true, record) if record.is_none_or(activity::awaiting_first_sample_after_warmup) => (
                activity::pulse(activity::Pulse::Warmup, elapsed, reduced),
                palette.warn,
            ),
            (true, _) => activity::benchmark_mark(RunState::Running, elapsed, reduced),
            (false, Some(record)) if record.state != RunState::Running => {
                activity::benchmark_mark(record.state, elapsed, reduced)
            }
            _ => (" ", palette.text_dim),
        };
        let mut cells = vec![Span::styled(marker, style.fg(ink))];
        let divider = table_rules::column(style, selected || hovered);
        if group_w > 0 {
            cells.push(Span::styled(
                widgets::fixed(&desc.group, group_w, false),
                style.fg(palette.text_dim),
            ));
            cells.push(divider.clone());
        }
        cells.extend([
            Span::styled(widgets::fixed(name, name_w, false), style),
            divider,
            Span::styled(
                widgets::fixed(&badge, badge_w, true),
                style.fg(palette.gold),
            ),
        ]);
        frame.render_widget(Paragraph::new(Line::from(cells)).style(style), rect);
        table_rules::selection(frame, area.x, rect, style, selected);
        hits.push(rect, Action::SelectRow(i));
    }
}

fn header_panel(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap, compact: bool) {
    let Some(desc) = app.bench.selected() else {
        return;
    };
    let title = format!("{} workload · {}", desc.meta.provenance.origin, desc.id);
    let block = panel(&title, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [info, config, _, buttons] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(
                format!("Timing · {}", widgets::evidence(&desc.meta, "timing")),
                theme::base(),
            ),
            Line::styled(widgets::clean(&desc.description), theme::dim()),
        ]),
        info,
    );

    let c = app.bench.config;
    let mut x = config.x;
    for (label, value, action) in [
        (
            if compact { "samp" } else { "samples" },
            c.samples,
            Action::AdjustSamples as fn(i32) -> Action,
        ),
        (
            if compact { "warm" } else { "warmup" },
            c.warmup_iters,
            Action::AdjustWarmup,
        ),
        (
            if compact { "iters" } else { "iters/sample" },
            c.iters_per_sample,
            Action::AdjustItersPerSample,
        ),
    ] {
        x = stepper(
            app,
            frame,
            Rect {
                x,
                width: config.right().saturating_sub(x),
                ..config
            },
            label,
            &widgets::fixed(&value.to_string(), if compact { 4 } else { 6 }, true),
            action,
            hits,
        ) + 2;
    }

    let running = app.bench.active.is_some();
    let busy_other = running && app.bench.active.as_ref() != Some(&desc.id);
    widgets::button_row(
        frame,
        buttons,
        &[
            Button::new("▶ Run", Action::RunBench)
                .key("enter")
                .primary()
                .enabled(!running),
            Button::new("Cancel", Action::CancelBench)
                .key("x")
                .danger()
                .enabled(running),
        ],
        app.surface_pointer(),
        hits,
    );
    if busy_other {
        let note = "another benchmark is running";
        let w = note.len() as u16;
        if buttons.width > w + 24 {
            frame.render_widget(
                Paragraph::new(Span::styled(note, Style::new().fg(theme::palette().warn))),
                Rect::new(buttons.right() - w, buttons.y, w, 1),
            );
        }
    }
}

/// `label ◂ value ▸` with clickable arrows. Returns the x just past it.
fn stepper(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    label: &str,
    value_s: &str,
    action: fn(i32) -> Action,
    hits: &mut HitMap,
) -> u16 {
    let label_s = format!("{label} ");
    let lw = label_s.chars().count() as u16;
    let vw = value_s.chars().count() as u16;
    if area.x + lw + vw + 4 > area.right() {
        return area.right();
    }
    let y = area.y;
    let dec = Rect::new(area.x + lw, y, 2, 1);
    let val = Rect::new(dec.right(), y, vw, 1);
    let inc = Rect::new(val.right(), y, 2, 1);
    let arrow = |r| avatars::stepper(hovered(app.surface_pointer(), r));
    frame.render_widget(
        Paragraph::new(Span::styled(label_s, theme::label())),
        Rect::new(area.x, y, lw, 1),
    );
    frame.render_widget(Paragraph::new(Span::styled(" ◂", arrow(dec))), dec);
    frame.render_widget(Paragraph::new(Span::styled(value_s, avatars::field())), val);
    frame.render_widget(Paragraph::new(Span::styled("▸ ", arrow(inc))), inc);
    hits.push(dec, action(-1));
    hits.push(inc, action(1));
    inc.right()
}

fn progress_panel(app: &App, record: Option<&BenchRecord>, frame: &mut Frame, area: Rect) {
    let block = panel("Progress", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(
        activity::benchmark_progress(record, app.uptime(), app.reduced_motion),
        inner,
    );
}

fn histogram(record: Option<&BenchRecord>, frame: &mut Frame, area: Rect) {
    let block = panel("Histogram", false);
    let inner = block.inner(area);
    let samples = record.map_or(&[][..], |r| r.samples.as_slice());
    if samples.len() < 2 || inner.width < 8 {
        frame.render_widget(block, area);
        widgets::empty_state(frame, inner, "No samples", "Run the benchmark");
        return;
    }

    let ns: Vec<f64> = samples.iter().map(|d| d.as_nanos() as f64).collect();
    let (lo, hi) = ns
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let bar_w = 3u16;
    let bins = ((inner.width / (bar_w + 1)) as usize).clamp(1, 24);
    let span = (hi - lo).max(1.0);
    let mut counts = vec![0u64; bins];
    for v in &ns {
        let b = (((v - lo) / span) * bins as f64) as usize;
        counts[b.min(bins - 1)] += 1;
    }
    // Keep unit-bearing bounds in a fixed axis row. Per-bar labels are
    // narrower than even short timings and can read as cropped numbers.
    let (plot, axis) = if inner.height >= 2 {
        let [plot, axis] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);
        (plot, axis)
    } else {
        (inner, Rect::default())
    };
    let bars: Vec<Bar> = counts
        .iter()
        .map(|c| {
            Bar::new(*c)
                .style(avatars::series(Series::Timing))
                .value_style(avatars::histogram_value())
        })
        .collect();
    frame.render_widget(block, area);
    frame.render_widget(
        BarChart::default()
            .bar_width(bar_w)
            .bar_gap(1)
            .data(BarGroup::default().bars(&bars)),
        plot,
    );
    if !axis.is_empty() {
        let [min, max] = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).areas(axis);
        let bound = |ns| {
            Line::styled(
                fmt::duration(Duration::from_nanos(ns as u64)),
                theme::label(),
            )
        };
        frame.render_widget(Paragraph::new(bound(lo)), min);
        frame.render_widget(Paragraph::new(bound(hi).right_aligned()), max);
    }
}

fn stats_panel(record: Option<&BenchRecord>, frame: &mut Frame, area: Rect) {
    let block = panel("Stats", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let stats = record.and_then(|r| {
        r.stats
            .or_else(|| light_contracts::BenchStats::from_samples(&r.samples))
    });
    let d = |get: fn(light_contracts::BenchStats) -> Duration| stats.map(|s| fmt::duration(get(s)));
    let compact = inner.width < 24;
    let mut metrics = vec![
        ("n", stats.map(|s| s.count.to_string())),
        ("mean", d(|s| s.mean)),
        ("p95", d(|s| s.p95)),
        ("p99", d(|s| s.p99)),
        ("min", d(|s| s.min)),
        ("max", d(|s| s.max)),
        ("p50", d(|s| s.p50)),
        ("σ", d(|s| s.stddev)),
    ];
    if !compact {
        metrics.push((
            "CV",
            stats.map(|s| {
                if s.mean.is_zero() {
                    "—".into()
                } else {
                    format!(
                        "{:.1}%",
                        s.stddev.as_secs_f64() / s.mean.as_secs_f64() * 100.0
                    )
                }
            }),
        ));
    }
    // Measure from panel geometry, never from the latest sample text.
    let label_w = 5;
    let value_w = usize::from(inner.width).saturating_sub(label_w + 1);
    let lines: Vec<_> = metrics
        .into_iter()
        .map(|(label, value)| {
            let (value, style) = value
                .as_deref()
                .map_or(("—", theme::dim()), |value| (value, theme::value()));
            Line::from(vec![
                Span::styled(widgets::fixed(label, label_w, false), theme::label()),
                table_rules::column(Style::default(), false),
                Span::styled(widgets::fixed(value, value_w, true), style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn compact_benchmark_keeps_controls_and_column_rules_in_place() {
        let mut app = crate::app::testing::mock_app(7);
        let mut terminal = Terminal::new(TestBackend::new(72, 22)).unwrap();
        let mut hits = HitMap::default();
        terminal
            .draw(|f| render(&app, f, f.area(), &mut hits))
            .unwrap();
        for action in [
            Action::RunBench,
            Action::AdjustSamples(1),
            Action::AdjustWarmup(1),
            Action::AdjustItersPerSample(1),
        ] {
            assert!(hits.area_for(action).is_some(), "{action:?}");
        }
        let before = hits.area_for(Action::AdjustSamples(1));
        let col = 16;
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(col, 2)].symbol(), "┼");
        assert_eq!(buffer[(col, 3)].symbol(), "│");
        app.bench.config.samples = 1_000;
        hits.clear();
        terminal
            .draw(|f| render(&app, f, f.area(), &mut hits))
            .unwrap();
        assert_eq!(hits.area_for(Action::AdjustSamples(1)), before);
    }
}
