use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::activity::{self, Pulse};
use crate::action::Action;
use crate::app::{App, FeedHealth, Tab};
use crate::avatars::{self, Signal};
use crate::explorer::ExplorerAction;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, hovered};

pub fn header(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    frame.render_widget(Paragraph::new("").style(avatars::toolbar()), area);

    let badge_width = super::build_indicator::width(app.build_state).min(area.width);
    let badge = Rect::new(
        area.right() - badge_width,
        area.y,
        badge_width,
        area.height.min(1),
    );
    let content_right = badge.x;
    let title = app.presentation_title.as_deref().unwrap_or("LIGHT");
    let brand = match app.presentation_view {
        Some((view, total)) if total > 1 => format!(" ◆ {title}  {view}/{total} "),
        _ => format!(" ◆ {title} "),
    };
    let brand_w = Span::raw(&brand).width() as u16;
    let brand_area = Rect {
        width: brand_w.min(content_right.saturating_sub(area.x)),
        ..area
    };
    let switch_view = app.presentation_view.is_some_and(|(_, total)| total > 1);
    let brand_style = if switch_view && hovered(app.surface_pointer(), brand_area) {
        avatars::keycap_hover(true)
    } else {
        avatars::wordmark()
    };
    frame.render_widget(Paragraph::new(Span::styled(brand, brand_style)), brand_area);
    if switch_view {
        hits.push(brand_area, Action::NextView);
    }

    let mut x = area.x + brand_w;
    if app.presentation_view.is_some() && x + 3 <= content_right {
        widgets::Button::new("+", Action::NewView).render(
            frame,
            Rect::new(x, area.y, 3, 1),
            app.surface_pointer(),
            hits,
        );
        x += 4;
    }
    let compact = content_right.saturating_sub(x) < 96;
    let short = ["Lab", "Sim", "Particles", "Bench", "Proc", "Logs", "Data"];
    let tiny = ["Ov", "Si", "Pa", "Be", "Pr", "Lo", "Te"];
    let short_width = short.iter().map(|name| name.len() + 2).sum::<usize>();
    let fits_short = short_width <= usize::from(content_right.saturating_sub(x));
    for (i, tab) in Tab::ALL.iter().enumerate() {
        let label = if !compact {
            format!(" {} {} ", i + 1, tab.title())
        } else if fits_short {
            format!(" {} ", short[i])
        } else {
            format!(" {} {} ", i + 1, tiny[i])
        };
        let w = label.chars().count() as u16;
        if x + w > content_right {
            break;
        }
        let rect = Rect::new(x, area.y, w, 1);
        let selected = *tab == app.tab;
        let label = if selected {
            format!("{}{}", avatars::selection_mark(true), &label[1..])
        } else {
            label
        };
        let style = avatars::tab(selected, hovered(app.surface_pointer(), rect));
        frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
        hits.push(rect, Action::GoTo(*tab));
        x += w;
    }

    let status = app.sim.status();
    let (mark, ink) = super::simulation::status_mark(app, &status);
    let right = Line::from(vec![
        Span::styled(format!("{mark} "), ink),
        Span::styled(format!("sim {status}"), theme::sim_status(&status)),
        Span::styled("  │  ", theme::faint()),
        Span::styled(
            format!("{} v{} ", app.backend.name, app.backend.version),
            theme::dim(),
        ),
        Span::styled(
            format!(" {} ", app.backend.kind.to_string().to_uppercase()),
            theme::key_hint(),
        ),
    ]);
    let right_w = right.width() as u16;
    if x + right_w < content_right {
        frame.render_widget(
            Paragraph::new(right)
                .alignment(Alignment::Right)
                .style(avatars::toolbar()),
            Rect::new(content_right - right_w, area.y, right_w, 1),
        );
    }
    super::build_indicator::render(
        app.build_state,
        app.uptime(),
        app.reduced_motion,
        frame,
        badge,
    );
}

pub fn instruments(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    frame.render_widget(Paragraph::new("").style(avatars::instrument()), area);
    if area.height == 0 {
        return;
    }
    let (origin, origin_ink) = app.sim.snapshot.as_ref().map_or(("—", theme::dim()), |s| {
        let label = s.meta.label();
        let ink = if label == "MIXED" {
            avatars::signal(Signal::Waiting)
        } else {
            avatars::origin(s.meta.provenance.origin)
        };
        (label, ink)
    });
    let health = app.feed_health();
    let (mark, signal) = match health {
        FeedHealth::Fresh => (
            activity::pulse(Pulse::Snapshot, app.uptime(), app.reduced_motion),
            Signal::Active,
        ),
        FeedHealth::Connecting => (
            activity::pulse(Pulse::Queued, app.uptime(), app.reduced_motion),
            Signal::Waiting,
        ),
        FeedHealth::Stale => ("!", Signal::Waiting),
        FeedHealth::Faulted => ("×", Signal::Off),
        FeedHealth::Held | FeedHealth::NoSession => ("○", Signal::Off),
    };
    let age = app
        .snapshot_feed
        .last_received
        .map_or("—".into(), |t| crate::fmt::duration(t.elapsed()));
    let timing = if area.width < 100 {
        format!(
            " │ SNAP {}Hz │ UI {}Hz",
            widgets::fixed(&format!("{:.1}", app.snapshot_feed.hz()), 5, true),
            widgets::fixed(&format!("{:.1}", app.ui.fps()), 5, true)
        )
    } else {
        format!(
            " │ SNAP {} Hz {} │ UI {}/{} Hz",
            widgets::fixed(&format!("{:.1}", app.snapshot_feed.hz()), 5, true),
            widgets::fixed(&age, 8, true),
            widgets::fixed(&format!("{:.1}", app.ui.fps()), 5, true),
            widgets::fixed(&app.ui.target_fps.to_string(), 3, false),
        )
    };
    let theme_label = format!(" p {} ", app.theme.name());
    let w = (theme_label.len() as u16).min(area.width);
    let left_w = area.width.saturating_sub(w + 1);
    let mut spans = vec![
        Span::styled(" SIM ", theme::dim()),
        Span::styled(format!("{origin:7} "), origin_ink),
        Span::styled(mark, avatars::signal(signal)),
        Span::styled(format!(" {:10}", health.label()), theme::dim()),
    ];
    if app.awaiting_command() {
        // A pending command temporarily occupies the same readout slot as
        // timing. It cannot push the theme control or neighboring labels.
        spans.push(Span::styled(" │ ", theme::dim()));
        spans.extend(
            activity::waiting(Pulse::Command, app.uptime(), app.reduced_motion, "Sending").spans,
        );
    } else {
        spans.push(Span::styled(timing, theme::dim()));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)),
        Rect::new(area.x, area.y, left_w, 1),
    );
    let rect = Rect::new(area.right() - w, area.y, w, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(
            theme_label,
            avatars::keycap_hover(hovered(app.surface_pointer(), rect)),
        )),
        rect,
    );
    hits.push(rect, Action::TogglePrimaryTheme);
}

fn hints(app: &App, compact: bool) -> Vec<(&'static str, &'static str, Action)> {
    let mut v = match app.tab {
        Tab::Overview => vec![
            ("space", "run/pause", Action::ToggleRun),
            (".", "step", Action::Step(1)),
            ("r", "reset", Action::ResetSession),
        ],
        Tab::Simulation => vec![
            ("space", "run/pause", Action::ToggleRun),
            (".", "step", Action::Step(1)),
            ("←→", "adjust", Action::AdjustField(app.sim.field, 1)),
            ("R", "recreate", Action::RecreateSession),
        ],
        Tab::Particles if app.explorer.editing => vec![
            ("enter", "apply", Action::Explore(ExplorerAction::Submit)),
            ("esc", "cancel", Action::Explore(ExplorerAction::CancelEdit)),
            ("tab", "complete", Action::Explore(ExplorerAction::Complete)),
            (
                "↑↓",
                "history",
                Action::Explore(ExplorerAction::History(-1)),
            ),
        ],
        Tab::Particles => vec![
            ("/", "query", Action::Explore(ExplorerAction::EditQuery)),
            (
                "z",
                if app.explorer.zoom {
                    "table"
                } else {
                    "heatmap"
                },
                Action::Explore(ExplorerAction::ToggleZoom),
            ),
            ("x y", "axes", Action::Explore(ExplorerAction::CycleX(1))),
            ("m", "mode", Action::Explore(ExplorerAction::CycleMode)),
            (
                "←→",
                "field",
                Action::Explore(ExplorerAction::CycleField(1)),
            ),
            (
                "c",
                "colors",
                Action::Explore(ExplorerAction::CycleColormap),
            ),
            (
                "⌫",
                "pop filter",
                Action::Explore(ExplorerAction::PopFilter),
            ),
            ("a", "auto", Action::Explore(ExplorerAction::ToggleLive)),
        ],
        Tab::Benchmarks => vec![
            ("enter", "run", Action::RunBench),
            ("x", "cancel", Action::CancelBench),
            ("←→", "samples", Action::AdjustSamples(1)),
        ],
        Tab::Processes => vec![("↑↓", "select", Action::Down)],
        Tab::Telemetry if app.telemetry_details => vec![
            ("d", "summary", Action::ShowDataDetails(false)),
            ("↑↓", "scroll", Action::Down),
            ("pgdn", "page", Action::PageDown),
        ],
        Tab::Telemetry => vec![("d", "details", Action::ShowDataDetails(true))],
        Tab::Logs => vec![
            ("f", "follow", Action::ToggleFollow),
            ("v", "level", Action::CycleLogLevel),
            ("c", "clear", Action::ClearLogs),
        ],
    };
    let inspect = ("i", "bits", Action::ToggleInspector);
    if compact {
        // Keep inspection reachable from every compact tab, including Particles.
        v.insert(0, inspect);
    } else {
        v.push(inspect);
    }
    v.extend([
        ("p", "theme", Action::TogglePrimaryTheme),
        ("tab", "next", Action::NextTab),
        ("?", "help", Action::ToggleHelp),
        ("q", "quit", Action::Quit),
    ]);
    v
}

pub fn footer(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    frame.render_widget(Paragraph::new("").style(avatars::instrument()), area);
    let toast_width = if app.toast.is_some() {
        area.width.min(18)
    } else {
        0
    };
    let controls_right = area.right().saturating_sub(toast_width);
    let mut x = area.x + 1;
    for (key, label, action) in hints(app, area.width < 100) {
        let key_s = format!(" {key} ");
        let label_s = format!(" {label} ");
        let w = (key_s.chars().count() + label_s.chars().count()) as u16;
        if x + w > controls_right {
            break;
        }
        let rect = Rect::new(x, area.y, w, 1);
        let hover = hovered(app.surface_pointer(), rect);
        let label_style = avatars::shortcut_label(hover);
        let line = Line::from(vec![
            Span::styled(key_s, avatars::keycap_hover(hover)),
            Span::styled(label_s, label_style),
        ]);
        frame.render_widget(Paragraph::new(line), rect);
        hits.push(rect, action);
        x += w + 1;
    }

    if let Some(toast) = &app.toast {
        let text = format!(" {} · {} ", toast.level, widgets::clean(&toast.text));
        let w = area.right().saturating_sub(x).max(toast_width);
        let rect = Rect::new(area.right() - w, area.y, w, 1);
        let style = avatars::notice(toast.level, hovered(app.surface_pointer(), rect));
        let label = widgets::fixed(&text, usize::from(w), false);
        frame.render_widget(Paragraph::new(Span::styled(label, style)), rect);
        hits.push(rect, Action::GoTo(Tab::Logs));
    }
}

const HELP: &[(&str, &str)] = &[
    ("i", "inspect exact bits (frozen capture)"),
    ("1-7 / tab", "switch tab (or click a tab)"),
    ("p", "switch Paper / Dark"),
    ("t / T", "next / previous palette"),
    ("↑↓ j k / wheel", "move selection, scroll"),
    ("pgup pgdn home end", "jump"),
    ("", ""),
    ("space", "start / pause (creates a session if none)"),
    ("n", "create session from draft config"),
    (". / >", "step 1 / 100 while paused"),
    ("r", "reset session (sim & overview tabs)"),
    ("R / D", "recreate / destroy session"),
    ("←→ h l - +", "adjust selected config field"),
    ("", ""),
    ("/ e", "particles: edit query (tab completes)"),
    ("x X  y Y", "heatmap axes"),
    ("m  ←→ f F", "bin mode, aggregated field"),
    ("c / o / z", "colormap, log scale, zoom heatmap"),
    ("click heatmap", "drill into bin (⌫ pops, r resets)"),
    ("click header / s", "sort table by column / heat field"),
    ("a / enter", "auto refresh, refresh now"),
    ("", ""),
    ("enter / r", "run selected benchmark"),
    ("x", "cancel running benchmark"),
    ("←→  [ ]  { }", "samples, warmup, iters per sample"),
    ("", ""),
    ("f / v / c", "logs: follow, min level, clear"),
    ("?  esc  q", "help, close, quit"),
];

pub fn help(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    hits.push(area, Action::CloseOverlay);
    let popup = widgets::centered(area, 64, HELP.len() as u16 + 4);
    frame.render_widget(Clear, popup);
    let block = widgets::panel("Controls", true);
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let mut lines: Vec<Line> = HELP
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(format!(" {k:<20}"), theme::title()),
                Span::styled(*d, theme::base()),
            ])
        })
        .collect();
    lines.truncate(usize::from(inner.height.saturating_sub(1)));
    frame.render_widget(Paragraph::new(lines), inner);
    // Clicks inside the popup should not close it.
    hits.push(popup, Action::Noop);
    let close = widgets::Button::new("Close", Action::CloseOverlay).key("Esc");
    let row = inner.bottom().saturating_sub(1);
    if inner.height > 0 {
        close.render(
            frame,
            Rect::new(inner.x, row, close.width().min(inner.width), 1),
            app.mouse,
            hits,
        );
    }
}
