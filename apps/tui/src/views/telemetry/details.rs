//! Pinned detail tables for acquisition timing, delivery, and contract evidence.
use crate::{
    action::{Action, DataSection, DataSource},
    app::{App, p95},
    avatars, fmt,
    hit::HitMap,
    theme, widgets,
};
use light_contracts::{ObservationMeta, Provenance};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::super::table_rules;

const SECTIONS: [(DataSection, &str, &str); 4] = [
    (DataSection::Timing, "Timing", "a"),
    (DataSection::Delivery, "Delivery", "v"),
    (DataSection::Source, "Source", "s"),
    (DataSection::Fields, "Fields", "f"),
];

const SOURCES: [(DataSource, &str); 5] = [
    (DataSource::Simulation, "Simulation"),
    (DataSource::Particles, "Particles"),
    (DataSource::Benchmark, "Benchmark"),
    (DataSource::Run, "Run"),
    (DataSource::Process, "Process"),
];

fn observation(app: &App) -> Option<&ObservationMeta> {
    match app.telemetry_source {
        DataSource::Simulation => app.sim.snapshot.as_ref().map(|value| &value.meta),
        DataSource::Particles => app.explorer.frame.as_ref().map(|value| &value.meta),
        DataSource::Benchmark => app.bench.selected().map(|value| &value.meta),
        DataSource::Run => app
            .bench
            .selected()
            .and_then(|bench| app.bench.records.get(&bench.id))
            .map(|value| &value.meta),
        DataSource::Process => app
            .procs
            .list
            .get(app.procs.selected)
            .map(|value| &value.meta),
    }
}

fn timing(app: &App) -> Vec<(&'static str, String)> {
    let age = |last: Option<std::time::Instant>| {
        last.map_or("—".into(), |time| fmt::duration(time.elapsed()))
    };
    vec![
        (
            "Display FPS / target",
            format!("{:.1} / {} Hz", app.ui.fps(), app.ui.target_fps),
        ),
        (
            "Draw time / p95",
            format!(
                "{:.2} / {:.2} ms",
                app.ui.render_ms.latest().unwrap_or(0.0),
                p95(&app.ui.render_ms)
            ),
        ),
        (
            "Frame interval p95",
            format!("{:.2} ms", p95(&app.ui.frame_interval_ms)),
        ),
        ("Draws over budget", app.ui.over_budget.to_string()),
        ("Snapshot rate", format!("{:.1} Hz", app.snapshot_feed.hz())),
        (
            "Snapshot interval p95",
            format!("{:.2} ms", p95(&app.snapshot_feed.intervals_ms)),
        ),
        ("Snapshot age", age(app.snapshot_feed.last_received)),
        (
            "Particle frame rate",
            format!("{:.1} Hz", app.particle_feed.hz()),
        ),
        ("Particle frame age", age(app.particle_feed.last_received)),
        (
            "Query reply / p95",
            format!(
                "{:.2} / {:.2} ms",
                app.query_response_ms.latest().unwrap_or(0.0),
                p95(&app.query_response_ms)
            ),
        ),
        (
            "Command reply / p95",
            format!(
                "{:.2} / {:.2} ms",
                app.command_response_ms.latest().unwrap_or(0.0),
                p95(&app.command_response_ms)
            ),
        ),
        (
            "Query execution",
            app.explorer.frame.as_ref().map_or("—".into(), |frame| {
                format!(
                    "{} · {}",
                    fmt::duration(frame.elapsed),
                    widgets::evidence(&frame.meta, "elapsed")
                )
            }),
        ),
    ]
}

fn delivery(app: &App) -> Vec<(&'static str, String)> {
    let connection = app.connection_error.as_ref().map_or_else(
        || {
            if app.backend.name == "connecting" {
                "Connecting".into()
            } else {
                "Ready".into()
            }
        },
        |error| format!("Faulted · {error}"),
    );
    let particle_mode = if app.explorer.live { "Auto" } else { "Manual" };
    let particle_state = if app.explorer.loading {
        "Query pending"
    } else {
        "Ready"
    };
    let mut rows = vec![
        ("Connection", connection),
        ("Snapshot feed", app.snapshot_health().to_string()),
        ("Snapshots received", app.snapshot_feed.received.to_string()),
        (
            "Particle acquisition",
            format!("{particle_mode} · {particle_state}"),
        ),
        (
            "Obsolete query results",
            app.discarded_particle_frames.to_string(),
        ),
    ];
    if let Some(stats) = app.delivery {
        rows.extend([
            (
                "Snapshot rate cap",
                format!(
                    "{:.1} Hz",
                    1.0 / stats.snapshot_interval.as_secs_f64().max(f64::MIN_POSITIVE)
                ),
            ),
            ("Worker uptime", fmt::uptime(stats.worker_uptime)),
            (
                "Produced / delivered",
                format!(
                    "{} / {}",
                    stats.snapshots_produced, stats.snapshots_delivered
                ),
            ),
            ("Snapshots coalesced", stats.snapshots_coalesced.to_string()),
            (
                "Notifications dropped",
                stats.notifications_dropped.to_string(),
            ),
            (
                "Queue depth / capacity",
                format!("{} / {}", stats.queue_depth, stats.queue_capacity),
            ),
        ]);
    } else {
        rows.push(("Worker delivery stats", "Unavailable".into()));
    }
    rows
}

fn source(meta: &ObservationMeta) -> Vec<(&'static str, String)> {
    let provenance = &meta.provenance;
    let timestamp = meta
        .captured_at
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or("—".into(), |time| {
            format!(
                "{}.{:03} Unix seconds (UTC)",
                time.as_secs(),
                time.subsec_millis()
            )
        });
    let optional = |value: Option<&str>| {
        value
            .filter(|text| !text.is_empty())
            .unwrap_or("—")
            .to_string()
    };
    vec![
        (
            "Payload evidence",
            format!("{} · {} default", meta.label(), provenance.origin),
        ),
        ("Schema", meta.schema_version.to_string()),
        ("Producer", provenance.producer.clone()),
        (
            "Producer version",
            optional(Some(&provenance.producer_version)),
        ),
        ("Run ID", optional(provenance.run_id.as_deref())),
        ("Sequence", meta.sequence.to_string()),
        ("Model", optional(provenance.model.as_deref())),
        (
            "Seed",
            provenance
                .seed
                .map_or("—".into(), |seed| format!("{seed:#x}")),
        ),
        ("Precision", meta.precision.to_string()),
        ("Unit system", meta.unit_system.to_string()),
        ("Validation", meta.validation.clone()),
        ("Capture time", timestamp),
        (
            "Producer uptime",
            meta.producer_uptime.map_or("—".into(), fmt::uptime),
        ),
        (
            "Expected interval",
            meta.expected_interval.map_or("—".into(), fmt::duration),
        ),
        ("Lineage", optional(Some(&provenance.lineage.join(", ")))),
    ]
}

/// Wrap long producer strings within their own column so exact IDs and paths
/// stay readable on a narrow terminal without moving adjacent columns.
fn wrap(value: &str, width: usize) -> Vec<String> {
    let value = widgets::clean(value);
    if Span::raw(value.as_str()).width() <= width {
        return vec![value];
    }
    let mut lines = Vec::new();
    let mut rest = value.as_str();
    while !rest.is_empty() {
        let mut used = 0;
        let mut end = rest.len();
        for (offset, ch) in rest.char_indices() {
            let cells = Span::raw(ch.to_string()).width();
            if used + cells > width {
                end = offset;
                break;
            }
            used += cells;
        }
        if end == 0 {
            // A single wide glyph can exceed a narrow terminal cell.
            end = rest.chars().next().map_or(0, char::len_utf8);
        } else if end < rest.len()
            && let Some(space) = rest[..end].rfind(' ')
            && space > 0
        {
            end = space;
        }
        lines.push(rest[..end].trim_end().to_owned());
        rest = rest[end..].trim_start();
    }
    lines
}

fn cell(value: &str, width: usize, right: bool, style: Style) -> Span<'static> {
    Span::styled(
        format!(
            " {} ",
            table_rules::fit(value, width.saturating_sub(2), right)
        ),
        style,
    )
}

struct Table<const N: usize> {
    widths: [usize; N],
    titles: [&'static str; N],
    rows: Vec<Line<'static>>,
}

impl<const N: usize> Table<N> {
    fn new(widths: [usize; N], titles: [&'static str; N]) -> Self {
        Self {
            widths,
            titles,
            rows: Vec::new(),
        }
    }

    fn row(&mut self, cells: [(&str, Style, bool); N]) {
        let values =
            std::array::from_fn::<_, N, _>(|i| wrap(cells[i].0, self.widths[i].saturating_sub(2)));
        let height = values.iter().map(Vec::len).max().unwrap_or(0);
        for y in 0..height {
            self.rows.push(table_rules::columns(
                std::array::from_fn::<_, N, _>(|i| {
                    cell(
                        values[i].get(y).map_or("", String::as_str),
                        self.widths[i],
                        cells[i].2,
                        cells[i].1,
                    )
                }),
                theme::base(),
                false,
            ));
        }
    }

    fn draw(self, app: &App, frame: &mut Frame, outer: Rect, inner: Rect, hits: &mut HitMap) {
        let header = Rect { height: 1, ..inner };
        let header_style = table_rules::heading();
        frame.render_widget(
            Paragraph::new(table_rules::columns(
                std::array::from_fn::<_, N, _>(|i| {
                    cell(self.titles[i], self.widths[i], false, header_style)
                }),
                header_style,
                false,
            )),
            header,
        );
        let dividers = self.widths[..N - 1].iter().scan(inner.x, |x, width| {
            let divider = *x + *width as u16;
            *x = divider + 1;
            Some(divider)
        });
        table_rules::header_rule(
            frame,
            Rect {
                y: inner.y + 1,
                height: 1,
                ..outer
            },
            dividers,
        );

        let body = Rect {
            y: inner.y + 2,
            height: inner.height - 2,
            ..inner
        };
        let visible = usize::from(body.height);
        let total = self.rows.len();
        app.telemetry_height.set(visible);
        app.telemetry_rows.set(total);
        let offset = app.telemetry_scroll.min(total.saturating_sub(visible));
        frame.render_widget(
            Paragraph::new(
                self.rows
                    .into_iter()
                    .skip(offset)
                    .take(visible)
                    .collect::<Vec<_>>(),
            ),
            body,
        );
        let scroll = table_rules::scroll_area(outer, body);
        widgets::scrollbar(frame, scroll, total, offset, visible);
        widgets::scrollbar_hits(scroll, total, visible, hits);
    }
}

fn fields(meta: &ObservationMeta, table: &mut Table<4>) {
    let mut append = |path: &str, evidence: &Provenance, unit: &str, uncertainty: Option<&str>| {
        table.row([
            (path, theme::label(), false),
            (
                &evidence.origin.to_string(),
                avatars::origin(evidence.origin),
                false,
            ),
            (&evidence.quality.to_string(), theme::value(), false),
            (unit, theme::value(), false),
        ]);
        if let Some(uncertainty) = uncertainty {
            table.row([
                ("  ↳ Abs. uncertainty", theme::dim(), false),
                ("", theme::dim(), false),
                ("", theme::dim(), false),
                (uncertainty, theme::value(), false),
            ]);
        }
    };
    append("Payload default", &meta.provenance, "—", None);
    for field in &meta.fields {
        append(
            &field.path,
            &field.provenance,
            &field.unit,
            field.uncertainty.as_deref(),
        );
    }
}

fn buttons<const N: usize>(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    hits: &mut HitMap,
    options: [(widgets::Button<'static>, bool); N],
) -> u16 {
    let buttons =
        options.map(|(button, selected)| if selected { button.primary() } else { button });
    widgets::button_row(frame, area, &buttons, app.surface_pointer(), hits)
}

pub(super) fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    app.telemetry_height.set(0);
    app.telemetry_rows.set(0);
    if area.is_empty() {
        return;
    }
    let section = app.telemetry_section;
    let mut used = buttons(
        app,
        frame,
        area,
        hits,
        SECTIONS.map(|(value, label, key)| {
            (
                widgets::Button::new(label, Action::ShowDataSection(value)).key(key),
                value == section,
            )
        }),
    );
    let has_source = matches!(section, DataSection::Source | DataSection::Fields);
    if has_source && used < area.height {
        let remaining = Rect {
            y: area.y + used,
            height: area.height - used,
            ..area
        };
        used += buttons(
            app,
            frame,
            remaining,
            hits,
            SOURCES.map(|(value, label)| {
                (
                    widgets::Button::new(label, Action::ShowDataSource(value)),
                    value == app.telemetry_source,
                )
            }),
        );
    }
    let height = area.height.saturating_sub(used);
    let outer = Rect {
        y: area.y + used.min(area.height),
        height,
        ..area
    };
    let title = match section {
        DataSection::Timing => "Timing · local receipt clock",
        DataSection::Delivery => "Delivery",
        DataSection::Source => "Payload provenance",
        DataSection::Fields => "Field evidence",
    };
    let panel = widgets::panel(title, true);
    let inner = panel.inner(outer);
    frame.render_widget(panel, outer);
    let width = usize::from(inner.width);
    if inner.height < 3 || width < 25 {
        return;
    }

    let meta = observation(app);
    if has_source && meta.is_none() {
        widgets::empty_state(
            frame,
            inner,
            "No payload received",
            "Select another source or wait for an observation.",
        );
        return;
    }
    if section == DataSection::Fields {
        let origin = (width / 8).clamp(8, 11);
        let quality = (width / 5).clamp(8, 13);
        let unit = (width / 4).clamp(5, 24);
        let path = width - origin - quality - unit - 3;
        let mut table = Table::new(
            [path, origin, quality, unit],
            ["Field", "Origin", "Quality", "Unit"],
        );
        if let Some(meta) = meta {
            fields(meta, &mut table);
        }
        table.draw(app, frame, outer, inner, hits);
        return;
    }
    let label = (width / 2).min(25);
    let mut table = Table::new(
        [label, width - label - 1],
        [if has_source { "Property" } else { "Metric" }, "Value"],
    );
    let rows = match section {
        DataSection::Timing => timing(app),
        DataSection::Delivery => delivery(app),
        DataSection::Source => meta.map(source).unwrap_or_default(),
        DataSection::Fields => unreachable!("fields use their own columns"),
    };
    for (label, value) in rows {
        table.row([
            (label, theme::label(), false),
            (&value, theme::value(), !has_source),
        ]);
    }
    table.draw(app, frame, outer, inner, hits);
}
