//! Activity indicators driven by provider state and monotonic elapsed time.
//! Each host can render at its own cadence. A delayed frame jumps to the
//! current phase, and the indicators keep the same width across frames.

use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};
use throbber_widgets_tui::{
    ARROW, BLACK_CIRCLE, BOX_DRAWING, BRAILLE_DOUBLE, BRAILLE_EIGHT, BRAILLE_ONE, BRAILLE_SIX,
    CLOCK, QUADRANT_BLOCK, QUADRANT_BLOCK_CRACK, Set, Throbber, ThrobberState, VERTICAL_BLOCK,
};

use crate::app::{BenchRecord, RunState};
use crate::{theme, widgets};

#[derive(Clone, Copy)]
pub(crate) enum Pulse {
    Queued,
    Compile,
    Warmup,
    Sampling,
    Snapshot,
    Simulation,
    Query,
    Command,
    Worker,
    ParticleScan,
}

impl Pulse {
    fn pattern(self) -> (Set, u128) {
        match self {
            Self::Queued => (BLACK_CIRCLE, 190),
            Self::Compile => (QUADRANT_BLOCK_CRACK, 105),
            Self::Warmup => (VERTICAL_BLOCK, 130),
            Self::Sampling => (BRAILLE_SIX, 85),
            Self::Snapshot => (BRAILLE_ONE, 120),
            Self::Simulation => (BRAILLE_DOUBLE, 100),
            Self::Query => (BRAILLE_EIGHT, 85),
            Self::Command => (ARROW, 95),
            Self::Worker => (BOX_DRAWING, 160),
            Self::ParticleScan => (QUADRANT_BLOCK, 110),
        }
    }
}

/// A one-cell mark for real in-flight work. Callers retain a textual state
/// label and choose semantic ink. Reduced motion keeps the first mark static.
pub(crate) fn pulse(kind: Pulse, elapsed: Duration, reduced: bool) -> &'static str {
    let (set, period_ms) = kind.pattern();
    set.symbols[phase(elapsed, period_ms, set.symbols.len(), reduced)]
}

fn phase(elapsed: Duration, period_ms: u128, frames: usize, reduced: bool) -> usize {
    if reduced {
        0
    } else {
        (elapsed.as_millis() / period_ms % frames as u128) as usize
    }
}

/// Use a labeled throbber inside a panel that is actively waiting for data.
/// The elapsed phase also works when the widget is rebuilt on every render.
pub(super) fn waiting(
    kind: Pulse,
    elapsed: Duration,
    reduced: bool,
    label: &'static str,
) -> Line<'static> {
    let (set, period) = kind.pattern();
    let mut state = ThrobberState::default();
    state.calc_step(phase(elapsed, period, set.symbols.len(), reduced) as i8);
    Throbber::default()
        .throbber_set(set)
        .throbber_style(Style::new().fg(theme::palette().warn))
        .label(Span::styled(label, theme::value()))
        .to_line(&state)
}

/// A run with configured warmups stays in the startup phase until its first
/// measured sample. Check that the run is active before applying this rule.
pub(super) fn awaiting_first_sample_after_warmup(record: &BenchRecord) -> bool {
    record.config.warmup_iters > 0 && record.samples.is_empty()
}

/// Shared one-cell run mark for the workload list and measured progress bar.
/// The warmup clock has a separate slot in the progress bar.
pub(super) fn benchmark_mark(
    state: RunState,
    elapsed: Duration,
    reduced: bool,
) -> (&'static str, Color) {
    let p = theme::palette();
    match state {
        RunState::Running => (pulse(Pulse::Sampling, elapsed, reduced), p.ok),
        RunState::Finished => ("✓", p.ok),
        RunState::Cancelled => ("■", p.err),
        RunState::Failed => ("×", p.err),
    }
}

/// Measured progress follows the provider's sample count. A clock marks
/// startup for a run with warmups before its first sample arrives. A completed,
/// cancelled, or failed run keeps its final count and has a static status mark.
pub(crate) fn benchmark_progress(
    record: Option<&BenchRecord>,
    elapsed: Duration,
    reduced: bool,
) -> impl Widget + '_ {
    BenchmarkProgress {
        record,
        elapsed,
        reduced,
    }
}

struct BenchmarkProgress<'a> {
    record: Option<&'a BenchRecord>,
    elapsed: Duration,
    reduced: bool,
}

impl Widget for BenchmarkProgress<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.is_empty() {
            return;
        }

        let p = theme::palette();
        buf.set_style(area, theme::base().bg(p.surface));
        let Some(record) = self.record else {
            Paragraph::new(Line::styled("○ not run yet", theme::dim()).centered())
                .render(area, buf);
            return;
        };

        let counts = format!("{}/{} samples", record.samples.len(), record.config.samples);
        if record.state == RunState::Running && awaiting_first_sample_after_warmup(record) {
            let mut clock = ThrobberState::default();
            let index = phase(self.elapsed, 150, CLOCK.symbols.len(), self.reduced);
            if index > 0 {
                clock.calc_step(index as i8);
            }
            let widget = Throbber::default()
                .throbber_set(CLOCK)
                .throbber_style(Style::new().fg(p.warn))
                .label(Span::styled(
                    format!("warming up · {counts}"),
                    theme::value(),
                ));
            Paragraph::new(widget.to_line(&clock).centered()).render(area, buf);
            return;
        }

        let (mark, ink) = benchmark_mark(record.state, self.elapsed, self.reduced);
        let label = match record.state {
            RunState::Running if record.samples.is_empty() => format!("first sample · {counts}"),
            RunState::Running => format!("running · {counts}"),
            RunState::Finished => format!("finished · {counts}"),
            RunState::Cancelled => format!("cancelled · {counts}"),
            RunState::Failed => format!(
                "failed · {counts} · {}",
                widgets::clean(record.error.as_deref().unwrap_or("unknown error"))
            ),
        };

        // A frame can move the highlight within the measured portion. Only
        // samples received from the provider can extend that portion.
        let fill = (record.progress() * f64::from(area.width)).floor() as u16;
        let sweep = phase(self.elapsed, 90, usize::from(fill).max(1), self.reduced);
        for offset in 0..fill {
            let color = if record.state == RunState::Running {
                let position = f64::from(offset) / f64::from(area.width.saturating_sub(1).max(1));
                let hue = mix(p.warn, p.ok, position);
                let strength = if !self.reduced && usize::from(offset).abs_diff(sweep) <= 1 {
                    0.32
                } else {
                    0.22
                };
                mix(p.surface, hue, strength)
            } else {
                mix(p.surface, ink, 0.22)
            };
            let column = Rect::new(area.x + offset, area.y, 1, area.height);
            buf.set_style(column, Style::new().bg(color));
        }

        Paragraph::new(
            Line::from(vec![
                Span::styled(format!("{mark} "), Style::new().fg(ink)),
                Span::styled(label, theme::value()),
            ])
            .centered(),
        )
        .render(area, buf);
        if !self.reduced
            && let Some(at) = record.finished_at
        {
            super::motion::finish_sweep(buf, area, at.elapsed(), p.ok);
        }
    }
}

fn mix(from: Color, to: Color, fraction: f64) -> Color {
    match (from, to) {
        (Color::Rgb(r, g, b), Color::Rgb(tr, tg, tb)) => {
            let channel = |start, end| {
                let start = f64::from(start);
                (start + (f64::from(end) - start) * fraction).round() as u8
            };
            Color::Rgb(channel(r, tr), channel(g, tg), channel(b, tb))
        }
        _ => from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulse_markers_fit_one_cell_and_respect_reduced_motion() {
        for kind in [
            Pulse::Queued,
            Pulse::Compile,
            Pulse::Warmup,
            Pulse::Sampling,
            Pulse::Snapshot,
            Pulse::Simulation,
            Pulse::Query,
            Pulse::Command,
            Pulse::Worker,
            Pulse::ParticleScan,
        ] {
            let (set, period) = kind.pattern();
            let later = Duration::from_millis(period as u64);
            assert_eq!(Span::raw(pulse(kind, later, false)).width(), 1);
            assert_ne!(
                pulse(kind, Duration::ZERO, false),
                pulse(kind, later, false)
            );
            assert_eq!(pulse(kind, later, true), set.symbols[0]);
        }
    }

    #[test]
    fn benchmark_progress_fills_only_measured_samples_and_keeps_cancelled_text() {
        let mut record = BenchRecord {
            meta: light_contracts::ObservationMeta::new(light_contracts::Provenance::mock(
                "test", 0,
            )),
            config: light_contracts::BenchRunConfig {
                samples: 4,
                ..Default::default()
            },
            state: RunState::Running,
            samples: vec![Duration::from_millis(1); 2],
            stats: None,
            error: None,
            finished_at: None,
        };
        let area = Rect::new(0, 0, 38, 1);
        let mut first = Buffer::empty(area);
        let mut later = Buffer::empty(area);
        benchmark_progress(Some(&record), Duration::ZERO, true).render(area, &mut first);
        benchmark_progress(Some(&record), Duration::from_secs(10), true).render(area, &mut later);
        assert_eq!(first, later);
        assert_ne!(first[(18, 0)].bg, theme::palette().surface);
        assert_eq!(first[(19, 0)].bg, theme::palette().surface);

        record.state = RunState::Cancelled;
        benchmark_progress(Some(&record), Duration::ZERO, false).render(area, &mut first);
        benchmark_progress(Some(&record), Duration::from_secs(10), false).render(area, &mut later);
        assert_eq!(first, later);
        let line = first
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(line.contains("■ cancelled · 2/4 samples"), "{line}");
    }
}
