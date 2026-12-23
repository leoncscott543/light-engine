use light_contracts::LogLevel;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::table_rules;
use crate::action::Action;
use crate::app::App;
use crate::avatars;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, Button, hovered, table_panel};

const COLUMNS: [(&str, usize); 4] = [
    ("Time (s)", 11),
    ("Level", 7),
    ("Origin", 7),
    ("Source", 13),
];

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let [bar, list] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    filter_bar(app, frame, bar, hits);
    log_list(app, frame, list, hits);
}

fn filter_bar(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let mut x = area.x + 1;
    let label = "min level ";
    frame.render_widget(
        Paragraph::new(Span::styled(label, theme::label())),
        Rect::new(x, area.y, label.len() as u16, 1),
    );
    x += label.len() as u16;
    for level in LogLevel::ALL {
        let text = format!(" {level} ");
        let w = text.len() as u16;
        if x + w > area.right() {
            return;
        }
        let rect = Rect::new(x, area.y, w, 1);
        let style = avatars::log_filter(
            level,
            level == app.logs.min_level,
            hovered(app.surface_pointer(), rect),
        );
        frame.render_widget(Paragraph::new(Span::styled(text, style)), rect);
        hits.push(rect, Action::SetLogLevel(level));
        x += w + 1;
    }

    let follow_label = if app.logs.follow {
        "following ✓"
    } else {
        "follow"
    };
    let mut follow = Button::new(follow_label, Action::ToggleFollow).key("f");
    if app.logs.follow {
        follow = follow.primary();
    }
    let buttons = [
        follow,
        Button::new("Clear", Action::ClearLogs).key("c").danger(),
    ];
    let x = x + 2;
    if x < area.right() {
        widgets::button_row(
            frame,
            Rect::new(x, area.y, area.right() - x, 1),
            &buttons,
            app.surface_pointer(),
            hits,
        );
    }
}

fn log_list(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let visible: Vec<_> = app.logs.visible().collect();
    let title = format!("Logs ({}/{})", visible.len(), app.logs.entries.len());
    let block = table_panel(&title, true);
    let block = if !app.logs.follow && app.logs.scroll > 0 {
        block.title(
            Line::from(Span::styled(
                format!(" ↑ {} newer · End to follow ", app.logs.scroll),
                theme::log_level(LogLevel::Warn),
            ))
            .right_aligned(),
        )
    } else {
        block
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height < 2 {
        return;
    }

    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let heading = table_rules::heading();
    let mut labels: Vec<Span> = Vec::with_capacity(COLUMNS.len() * 2 + 1);
    let mut dividers = [0; COLUMNS.len()];
    let mut x = inner.x;
    for (i, (label, width)) in COLUMNS.into_iter().enumerate() {
        labels.push(Span::styled(
            table_rules::fit(label, width, i == 0),
            heading,
        ));
        labels.push(table_rules::column(heading, false));
        dividers[i] = x + width as u16;
        x += width as u16 + 1;
    }
    labels.push(Span::styled(" Message", heading));
    frame.render_widget(
        Paragraph::new(Line::from(labels)).style(heading),
        Rect { height: 1, ..inner },
    );
    table_rules::header_rule(
        frame,
        Rect::new(area.x, inner.y + 1, area.width, 1),
        dividers,
    );

    let height = usize::from(body.height);
    app.logs.height.set(height);
    if visible.is_empty() {
        widgets::empty_state(
            frame,
            body,
            "no log entries",
            "at or above the selected level",
        );
        return;
    }

    let scroll_offset = app.logs.scroll.min(visible.len().saturating_sub(height));
    let end = visible.len() - scroll_offset;
    let start = end.saturating_sub(height);
    let scroll = table_rules::scroll_area(area, body);
    widgets::scrollbar(frame, scroll, visible.len(), start, height);
    widgets::scrollbar_hits(scroll, visible.len(), height, hits);
    let lines: Vec<Line> = visible[start..end]
        .iter()
        .map(|e| {
            let secs = e.at.as_secs_f64();
            let row = [
                (format!("{secs:.3}"), theme::faint()),
                (e.level.to_string(), theme::log_level(e.level)),
                (
                    e.provenance.origin.to_string(),
                    avatars::origin(e.provenance.origin),
                ),
                (e.source.to_string(), theme::dim()),
            ];
            let mut spans = Vec::with_capacity(COLUMNS.len() * 2 + 1);
            for (i, ((text, ink), (_, width))) in row.into_iter().zip(COLUMNS).enumerate() {
                spans.push(Span::styled(table_rules::fit(&text, width, i == 0), ink));
                spans.push(table_rules::column(theme::base(), false));
            }
            spans.push(Span::styled(
                format!(" {}", widgets::clean(&e.message)),
                theme::base(),
            ));
            Line::from(spans)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), body);
}
