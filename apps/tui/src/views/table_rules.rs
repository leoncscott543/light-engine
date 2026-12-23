//! Fine table rules that fit inside existing row geometry.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::{avatars, theme, widgets};

pub(crate) fn column(row: Style, tinted: bool) -> Span<'static> {
    let palette = theme::palette();
    let color = if tinted {
        palette.table_rule_active
    } else {
        palette.border
    };
    Span::styled("│", row.fg(color).remove_modifier(Modifier::BOLD))
}

pub(super) fn heading() -> Style {
    theme::title().bg(theme::palette().raised)
}

/// Paint a continuous rule below the header. Divider positions are absolute
/// columns, matching the separators in the header and its data rows.
pub(crate) fn header_rule(frame: &mut Frame, area: Rect, dividers: impl IntoIterator<Item = u16>) {
    if area.width < 2 || area.height == 0 {
        return;
    }
    let last = area.right() - 1;
    let style = theme::base().fg(theme::palette().border_focus);
    let buffer = frame.buffer_mut();
    for x in area.x..area.right() {
        if let Some(cell) = buffer.cell_mut((x, area.y)) {
            let symbol = if x == area.x {
                "├"
            } else if x == last {
                "┤"
            } else {
                "─"
            };
            cell.set_symbol(symbol).set_style(style);
        }
    }
    for x in dividers {
        if x > area.x
            && x < last
            && let Some(cell) = buffer.cell_mut((x, area.y))
        {
            cell.set_symbol("┼").set_style(style);
        }
    }
}

/// Keep labels, rules, and right-aligned values in fixed display cells even
/// when a provider's values gain digits or change their units.
pub(super) fn reading<'a>(
    label: &'a str,
    value: Span<'a>,
    area_width: u16,
    label_width: usize,
) -> Line<'a> {
    let width = usize::from(area_width);
    if width < 5 {
        return Line::from(Span::styled(fit(&value.content, width, true), value.style));
    }
    let label_width = label_width.min(width - 4);
    Line::from(vec![
        Span::styled(fit(label, label_width, false), theme::label()),
        Span::raw(" "),
        column(Style::default(), false),
        Span::raw(" "),
        Span::styled(
            fit(&value.content, width - label_width - 3, true),
            value.style,
        ),
    ])
}

/// Mark clipped content explicitly so a truncated number never reads as exact.
pub(super) fn fit(text: &str, width: usize, right: bool) -> String {
    if width > 0 && Span::raw(widgets::clean(text)).width() > width {
        format!("{}…", widgets::fixed(text, width - 1, false))
    } else {
        widgets::fixed(text, width, right)
    }
}

/// Adapt a table body to the scrollbar helpers, whose first and last rows
/// are reserved for the surrounding frame.
pub(crate) fn scroll_area(table: Rect, body: Rect) -> Rect {
    Rect::new(
        table.x,
        body.y.saturating_sub(1),
        table.width,
        body.height + 2,
    )
}

pub(super) fn columns<'a, const N: usize>(
    cells: [Span<'a>; N],
    style: Style,
    tinted: bool,
) -> Line<'a> {
    let mut spans = Vec::with_capacity(N.saturating_mul(2).saturating_sub(1));
    for (index, cell) in cells.into_iter().enumerate() {
        if index != 0 {
            spans.push(column(style, tinted));
        }
        spans.push(cell);
    }
    Line::from(spans)
}

pub(super) fn selection(frame: &mut Frame, gutter: u16, row: Rect, style: Style, selected: bool) {
    if selected
        && gutter < row.x
        && let Some(cell) = frame.buffer_mut().cell_mut((gutter, row.y))
    {
        cell.set_symbol(avatars::selection_mark(selected))
            .set_style(style.remove_modifier(Modifier::BOLD));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_rule_keeps_one_cell_and_inherits_row_background() {
        let selected = crate::avatars::row(true, false);
        let row = columns([Span::raw("id"), Span::raw("time")], selected, true);
        assert_eq!(row.width(), 7);
        let rule = &row.spans[1];
        assert_eq!(rule.content, "│");
        assert_eq!(rule.style.fg, Some(theme::palette().table_rule_active));
        assert_eq!(
            column(Style::new(), false).style.fg,
            Some(theme::palette().border)
        );
        assert_eq!(rule.style.bg, selected.bg);
        assert!(!rule.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn readout_divider_and_numeric_right_edge_are_fixed() {
        let short = reading("Tick", Span::raw("99"), 15, 5);
        let long = reading("Tick", Span::raw("10_000"), 15, 5);
        assert_eq!(short.width(), 15);
        assert_eq!(long.width(), 15);
        assert_eq!(short.spans[2].content, long.spans[2].content);
        assert_eq!(short.spans[4].content, "     99");
        assert_eq!(long.spans[4].content, " 10_000");
        assert_eq!(fit("1_234_567", 6, true), "1_234…");
    }
}
