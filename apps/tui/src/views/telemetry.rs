//! Inspection surface for evidence, timing, and transport pressure.
use crate::{
    action::Action,
    app::{App, FeedHealth, p95},
    avatars, fmt,
    hit::HitMap,
    theme, widgets,
};
use light_contracts::ObservationMeta;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

mod details;

/// The five feed columns and the common readouts fit together at phone width.
fn summary(app: &App, frame: &mut Frame, area: Rect) {
    let [feeds, display] =
        Layout::vertical([Constraint::Length(8), Constraint::Min(0)]).areas(area);
    let block = widgets::panel("Feeds", true);
    let inner = block.inner(feeds);
    frame.render_widget(block, feeds);
    let snapshot = app.sim.snapshot.as_ref().map(|s| &s.meta);
    let particles = app.explorer.frame.as_ref().map(|p| &p.meta);
    let (status, ink) = match app.feed_health() {
        FeedHealth::Connecting => ("Connecting", avatars::Signal::Waiting),
        FeedHealth::NoSession => ("No session", avatars::Signal::Off),
        FeedHealth::Held => ("Held", avatars::Signal::Off),
        FeedHealth::Stale => ("Stale", avatars::Signal::Waiting),
        FeedHealth::Fresh => ("Current", avatars::Signal::Active),
        FeedHealth::Faulted => ("Faulted", avatars::Signal::Off),
    };
    let (particle_status, particle_ink) = if app.explorer.loading {
        ("Scanning", avatars::Signal::Waiting)
    } else if particles.is_none() {
        ("No sample", avatars::Signal::Off)
    } else if !app.explorer.live {
        ("Held", avatars::Signal::Off)
    } else {
        ("Auto", avatars::Signal::Active)
    };
    let age = |feed: &crate::app::FeedStats| {
        feed.last_received
            .map_or_else(|| "—".into(), |at| fmt::duration(at.elapsed()))
    };
    fn origin(meta: Option<&ObservationMeta>) -> (&'static str, Style) {
        meta.map_or_else(
            || ("—", theme::dim()),
            |meta| {
                let label = meta.label();
                let ink = if label == "MIXED" {
                    avatars::signal(avatars::Signal::Waiting)
                } else {
                    avatars::origin(meta.provenance.origin)
                };
                (label, ink)
            },
        )
    }
    let sample_age = age(&app.snapshot_feed);
    let particle_age = age(&app.particle_feed);
    let snapshot_origin = origin(snapshot);
    let particle_origin = origin(particles);
    let snapshot_hz = format!("{:.1} Hz", app.snapshot_feed.hz());
    let particle_hz = format!("{:.1} Hz", app.particle_feed.hz());
    let rows = [
        feed_row(
            [
                ("Feed", theme::title()),
                ("Source", theme::title()),
                ("State", theme::title()),
                ("Age", theme::title()),
                ("Rate", theme::title()),
            ],
            true,
        ),
        feed_row(
            [
                ("Simulation", theme::value()),
                snapshot_origin,
                (status, avatars::signal(ink)),
                (&sample_age, theme::value()),
                (&snapshot_hz, theme::value()),
            ],
            false,
        ),
        feed_row(
            [
                ("Particles", theme::value()),
                particle_origin,
                (particle_status, avatars::signal(particle_ink)),
                (&particle_age, theme::value()),
                (&particle_hz, theme::value()),
            ],
            false,
        ),
    ];
    if inner.width >= 64 && inner.height >= 4 {
        frame.render_widget(
            Paragraph::new(rows[0].clone()).style(super::table_rules::heading()),
            Rect { height: 1, ..inner },
        );
        super::table_rules::header_rule(
            frame,
            Rect::new(feeds.x, inner.y + 1, feeds.width, 1),
            [14, 27, 42, 53].map(|x| inner.x + x),
        );
        frame.render_widget(
            Paragraph::new(rows[1..].to_vec()),
            Rect::new(inner.x, inner.y + 2, inner.width, 2),
        );
        frame.render_widget(
            Paragraph::new(Line::styled(
                "Age and rate are measured here at receipt.",
                theme::dim(),
            )),
            Rect::new(inner.x + 1, inner.y + 5, inner.width - 1, 1),
        );
    }

    let [screen, delivery] = Layout::horizontal([Constraint::Fill(1); 2]).areas(display);
    let render_time = app
        .ui
        .render_ms
        .latest()
        .map_or_else(|| "—".into(), |ms| format!("{ms:.2} ms"));
    let render_p95 = if app.ui.render_ms.latest().is_some() {
        format!("{:.2} ms", p95(&app.ui.render_ms))
    } else {
        "—".into()
    };
    readouts(
        frame,
        screen,
        "Display",
        [
            (
                "Refresh",
                format!("{:.1} / {} Hz", app.ui.fps(), app.ui.target_fps),
            ),
            ("Draw time", render_time),
            ("Draw p95", render_p95),
            ("Over budget", fmt::count(app.ui.over_budget)),
        ],
    );
    let delivery_stats = app.delivery;
    let delivery_values = [
        ("Received", fmt::count(app.snapshot_feed.received)),
        (
            "Coalesced",
            delivery_stats.map_or_else(|| "—".into(), |d| fmt::count(d.snapshots_coalesced)),
        ),
        (
            "Dropped",
            delivery_stats.map_or_else(|| "—".into(), |d| fmt::count(d.notifications_dropped)),
        ),
        (
            "Queue",
            delivery_stats.map_or_else(
                || "—".into(),
                |d| format!("{} / {}", d.queue_depth, d.queue_capacity),
            ),
        ),
    ];
    readouts(frame, delivery, "Delivery", delivery_values);
}

fn feed_row<'a>(cells: [(&'a str, Style); 5], heading: bool) -> Line<'a> {
    let widths = [14, 12, 14, 10, 10];
    let spans = std::array::from_fn(|i| {
        let (value, ink) = cells[i];
        Span::styled(super::table_rules::fit(value, widths[i], i >= 3), ink)
    });
    super::table_rules::columns::<5>(
        spans,
        if heading {
            super::table_rules::heading()
        } else {
            Style::default()
        },
        false,
    )
}

fn readouts<const N: usize>(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    values: [(&str, String); N],
) {
    let block = widgets::panel(title, false);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let rows: Vec<_> = values
        .into_iter()
        .map(|(label, value)| {
            super::table_rules::reading(label, Span::styled(value, theme::value()), inner.width, 12)
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), inner);
}

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let [toolbar, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let mut button = widgets::Button::new(
        if app.telemetry_details {
            "Summary"
        } else {
            "Details"
        },
        Action::ShowDataDetails(!app.telemetry_details),
    )
    .key("d");
    if app.telemetry_details {
        button = button.primary();
    }
    frame.render_widget(
        Paragraph::new(Span::styled(" Data", theme::title())).style(avatars::toolbar()),
        toolbar,
    );
    let width = button.width().min(toolbar.width);
    button.render(
        frame,
        Rect::new(toolbar.right() - width, toolbar.y, width, 1),
        app.surface_pointer(),
        hits,
    );
    if !app.telemetry_details {
        summary(app, frame, body);
        return;
    }

    details::render(app, frame, body, hits);
}
