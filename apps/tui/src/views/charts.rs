use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Chart, Dataset, GraphType, Sparkline};

use crate::app::App;
use crate::avatars::{self, Series};
use crate::fmt;
use crate::theme;
use crate::widgets::{self, panel};

/// Relative energy error over ticks: the primary invariant health signal.
pub fn energy(app: &App, frame: &mut Frame, area: Rect, focused: bool) {
    let points: Vec<(f64, f64)> = app.sim.energy.iter().collect();
    let latest = points.last().map(|p| p.1);
    let source = app.sim.snapshot.as_ref().map_or("UNKNOWN".into(), |s| {
        s.meta.field("invariants.energy").origin.to_string()
    });
    let title = if area.width < 50 {
        format!("Energy drift · {source}")
    } else {
        format!("Energy drift |H-H₀|/|H₀| · {source}")
    };
    let block = if focused {
        panel(&title, true)
    } else {
        widgets::linked_panel(&title, widgets::hovered(app.surface_pointer(), area))
    };
    let block = block.title(
        Line::from(Span::styled(
            format!(
                " {} ",
                widgets::fixed(&latest.map_or("—".into(), fmt::sci), 9, true)
            ),
            latest.map_or_else(theme::dim, theme::energy_error),
        ))
        .right_aligned(),
    );

    if points.len() < 2 {
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let hint = if app.has_session() {
            "Run or step to sample"
        } else {
            "no active session · press n or space"
        };
        widgets::empty_state(frame, inner, "no samples yet", hint);
        return;
    }

    let (x0, x1) = (
        points[0].0,
        points[points.len() - 1].0.max(points[0].0 + 1.0),
    );
    let peak = points.iter().map(|p| p.1).fold(0.0, f64::max).max(1e-16);
    // Decade bounds and reserved label widths prevent axis/text breathing.
    let y_max = 10.0_f64.powf(peak.log10().floor() + 1.0);
    let axis_style = theme::dim();
    let chart = Chart::new(vec![
        Dataset::default()
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(avatars::series(Series::Invariant))
            .data(&points),
    ])
    .block(block)
    .style(theme::base())
    .x_axis(
        Axis::default()
            .style(axis_style)
            .bounds([x0, x1])
            .labels(vec![
                widgets::fixed(&fmt::count(x0 as u64), 12, true),
                widgets::fixed(&fmt::count(x1 as u64), 12, true),
            ]),
    )
    .y_axis(
        Axis::default()
            .style(axis_style)
            .bounds([0.0, y_max])
            .labels(vec![
                widgets::fixed("0", 11, true),
                widgets::fixed(&fmt::sci(y_max), 11, true),
            ]),
    );
    frame.render_widget(chart, area);
}

/// Sparkline over the newest values. Viewport width fixes the readout slots,
/// including whether there's room for a peak alongside the latest sample.
pub fn sparkline(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    values: &[f64],
    role: Series,
    format: impl Fn(f64) -> String,
    focused: bool,
) {
    const VALUE_WIDTH: usize = 11;
    let latest = values.last().copied();
    let peak = values.iter().copied().fold(f64::NAN, f64::max);
    let value = |sample: Option<f64>| {
        widgets::fixed(&sample.map_or("—".into(), &format), VALUE_WIDTH, true)
    };
    let available = usize::from(area.width).saturating_sub(Span::raw(title).width() + 6);
    let block = panel(title, focused);
    let block = if available >= VALUE_WIDTH * 2 + 8 {
        let summary = format!(" {} │ peak {} ", value(latest), value(latest.map(|_| peak)));
        block.title(Line::styled(summary, theme::dim()).right_aligned())
    } else if available >= VALUE_WIDTH {
        block.title(Line::styled(format!(" {} ", value(latest)), theme::dim()).right_aligned())
    } else {
        block
    };
    let inner = block.inner(area);
    if values.is_empty() {
        frame.render_widget(block, area);
        widgets::empty_state(frame, inner, "no data", "");
        return;
    }
    frame.render_widget(block, area);
    sparkline_plot(frame, inner, values, peak, role);
}

pub(super) fn sparkline_plot(
    frame: &mut Frame,
    area: Rect,
    values: &[f64],
    peak: f64,
    role: Series,
) {
    if area.is_empty() {
        return;
    }
    let tail = &values[values.len().saturating_sub(usize::from(area.width))..];
    let max = peak.max(f64::MIN_POSITIVE);
    let style = avatars::series(role);
    if theme::current() == theme::Theme::Paper {
        let top = u32::from(area.height) * 4 - 1;
        let dots = ["⠁", "⠂", "⠄", "⡀"];
        let buffer = frame.buffer_mut();
        for (x, sample) in tail.iter().enumerate() {
            let offset = top - ((sample / max).clamp(0.0, 1.0) * f64::from(top)).round() as u32;
            buffer[(area.x + x as u16, area.y + (offset / 4) as u16)]
                .set_symbol(dots[(offset % 4) as usize])
                .set_style(style);
        }
        return;
    }
    let data: Vec<u64> = tail.iter().map(|v| (v / max * 1000.0) as u64).collect();
    frame.render_widget(Sparkline::default().style(style).max(1000).data(data), area);
}
