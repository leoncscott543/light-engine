use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Span;
use ratatui::widgets::Paragraph;

use super::{charts, table_rules};
use crate::action::Action;
use crate::app::App;
use crate::fmt;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, hovered, panel, table_panel};

const HEADINGS: [&str; 8] = [
    "PID", "Name", "Kind", "Origin", "State", "CPU", "Memory", "Uptime",
];
const WIDE: [usize; 8] = [8, 16, 11, 8, 10, 18, 11, 10];
const COMPACT: [usize; 8] = [5, 13, 7, 7, 10, 6, 8, 7];
const NUMERIC: [bool; 8] = [true, false, false, false, false, true, true, true];

pub fn render(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let [table, detail] = Layout::vertical([Constraint::Min(5), Constraint::Length(8)]).areas(area);
    process_table(app, frame, table, hits);

    let Some(p) = app.procs.list.get(app.procs.selected) else {
        let block = panel("Process", false);
        let inner = block.inner(detail);
        frame.render_widget(block, detail);
        widgets::empty_state(frame, inner, "no processes", "the backend reports none");
        return;
    };
    let history: Vec<f64> = app
        .procs
        .cpu_history
        .get(&(p.meta.provenance.producer.clone(), p.id))
        .map(|s| s.iter().map(|c| c * 100.0).collect())
        .unwrap_or_default();
    let title = format!(
        "{} · CPU history · {}",
        p.name,
        widgets::evidence(&p.meta, "cpu")
    );
    charts::sparkline(
        frame,
        detail,
        &title,
        &history,
        crate::avatars::Series::Timing,
        |v| format!("{v:.0}%"),
        false,
    );
}

fn process_table(app: &App, frame: &mut Frame, area: Rect, hits: &mut HitMap) {
    let title = format!("Processes ({})", app.procs.list.len());
    let block = table_panel(&title, true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 2 {
        return;
    }

    let wide = usize::from(inner.width) >= WIDE.iter().sum::<usize>() + WIDE.len() - 1;
    let widths = if wide { WIDE } else { COMPACT };
    let heading = table_rules::heading();
    let header = table_rules::columns::<8>(
        std::array::from_fn(|i| {
            Span::styled(
                table_rules::fit(HEADINGS[i], widths[i], NUMERIC[i]),
                heading,
            )
        }),
        heading,
        false,
    );
    frame.render_widget(
        Paragraph::new(header).style(heading),
        Rect { height: 1, ..inner },
    );
    let dividers = widths[..widths.len() - 1]
        .iter()
        .scan(inner.x, |x, &width| {
            *x += width as u16 + 1;
            Some(*x - 1)
        });
    table_rules::header_rule(
        frame,
        Rect::new(area.x, inner.y + 1, area.width, 1),
        dividers,
    );

    let body = Rect::new(inner.x, inner.y + 2, inner.width, inner.height - 2);
    let height = body.height as usize;
    let offset = app
        .procs
        .viewport
        .range(app.procs.selected, app.procs.list.len(), height)
        .start;
    let scroll = table_rules::scroll_area(area, body);
    widgets::scrollbar(frame, scroll, app.procs.list.len(), offset, height);
    widgets::scrollbar_hits(scroll, app.procs.list.len(), height, hits);
    for (row, (i, p)) in app
        .procs
        .list
        .iter()
        .enumerate()
        .skip(offset)
        .take(height)
        .enumerate()
    {
        let rect = Rect::new(body.x, body.y + row as u16, body.width, 1);
        let selected = i == app.procs.selected;
        let hovered = hovered(app.surface_pointer(), rect);
        let style = crate::avatars::row(selected, hovered);
        let cpu = if p.meta.field("cpu").quality == light_contracts::DataQuality::Unavailable {
            "—".into()
        } else if wide {
            format!(
                "{} {:>4.0}%",
                widgets::bar(p.cpu.min(1.0), 10),
                p.cpu * 100.0
            )
        } else {
            format!("{:.0}%", p.cpu * 100.0)
        };
        let memory =
            if p.meta.field("memory_bytes").quality == light_contracts::DataQuality::Unavailable {
                "—".into()
            } else {
                fmt::bytes(p.memory_bytes)
            };
        let palette = theme::palette();
        let cell = |index: usize, value: &str, style| {
            Span::styled(
                table_rules::fit(value, widths[index], NUMERIC[index]),
                style,
            )
        };
        let state = match p.state {
            light_contracts::ProcessState::Running => format!(
                "{} running",
                super::activity::pulse(
                    super::activity::Pulse::Worker,
                    app.uptime(),
                    app.reduced_motion
                )
            ),
            _ => p.state.to_string(),
        };
        let line = table_rules::columns(
            [
                cell(0, &p.id.to_string(), style),
                cell(1, &p.name, style),
                cell(2, &p.kind.to_string(), style),
                cell(3, p.meta.label(), style),
                cell(4, &state, style.patch(theme::process_state(&p.state))),
                cell(5, &cpu, style.fg(palette.honey)),
                cell(6, &memory, style),
                cell(7, &fmt::uptime(p.uptime), style.fg(palette.text_dim)),
            ],
            style,
            selected || hovered,
        );
        frame.render_widget(Paragraph::new(line).style(style), rect);
        table_rules::selection(frame, area.x, rect, style, selected);
        hits.push(rect, Action::SelectRow(i));
    }
}
