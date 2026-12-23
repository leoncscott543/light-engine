//! Shared component appearance. Views supply content and state; avatars own
//! the foreground and surface pair, so every presentation uses the same roles.

use light_contracts::{DataOrigin, LogLevel};
use ratatui::style::{Color, Modifier, Style};

use crate::build_status::BuildState;
use crate::theme::{self, palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Primary,
    Normal,
    Danger,
}

pub struct ControlStyles {
    pub label: Style,
    pub shortcut: Style,
}

/// Ink for a status mark. Keep the adjacent state word legible in monochrome.
#[derive(Clone, Copy)]
pub enum Signal {
    Active,
    Off,
    Waiting,
}

pub fn signal(signal: Signal) -> Style {
    let p = palette();
    Style::new().fg(match signal {
        Signal::Active => p.ok,
        Signal::Off => p.err,
        Signal::Waiting => p.warn,
    })
}

fn pair(foreground: Color, background: Color) -> Style {
    Style::new().fg(foreground).bg(background)
}

pub fn control(kind: Control, enabled: bool, hovered: bool) -> ControlStyles {
    let p = palette();
    let style = match (kind, enabled, hovered) {
        (_, false, _) => pair(p.text_faint, p.surface),
        (Control::Primary, true, true) => pair(p.text, p.hover_selected),
        (Control::Primary, true, false) => pair(p.text, p.accent),
        (Control::Danger, true, true) => pair(p.err, p.hover),
        (Control::Danger, true, false) => pair(p.err, p.raised),
        (Control::Normal, true, true) => pair(p.text, p.hover),
        (Control::Normal, true, false) => pair(p.text, p.raised),
    };
    ControlStyles {
        label: style.add_modifier(Modifier::BOLD),
        shortcut: style,
    }
}

pub fn panel(hovered: bool) -> Style {
    let p = palette();
    pair(p.text, if hovered { p.hover } else { p.bg })
}

pub fn toolbar() -> Style {
    let p = palette();
    pair(p.text, p.raised)
}

pub fn wordmark() -> Style {
    toolbar().add_modifier(Modifier::BOLD)
}

pub fn panel_title(hovered: bool) -> Style {
    let title = theme::title();
    if hovered {
        title.add_modifier(Modifier::UNDERLINED)
    } else {
        title
    }
}

pub fn instrument() -> Style {
    let p = palette();
    pair(p.text_dim, p.surface)
}

pub fn field() -> Style {
    let p = palette();
    pair(p.text, p.surface)
}

pub fn shortcut_label(hovered: bool) -> Style {
    let p = palette();
    if hovered {
        pair(p.text, p.hover)
    } else {
        instrument()
    }
}

pub fn keycap() -> Style {
    let p = palette();
    let style = if matches!(
        theme::current(),
        theme::Theme::Paper | theme::Theme::DarkLab
    ) {
        pair(p.text, p.raised)
    } else {
        pair(p.bg, p.gold)
    };
    style.add_modifier(Modifier::BOLD)
}

pub fn keycap_hover(hovered: bool) -> Style {
    if hovered {
        pair(palette().text, palette().select).add_modifier(Modifier::BOLD)
    } else {
        keycap()
    }
}

pub fn tab(selected: bool, hovered: bool) -> Style {
    let p = palette();
    selection_style(selected, hovered, pair(p.text_dim, p.raised))
}

pub fn row(selected: bool, hovered: bool) -> Style {
    selection_style(selected, hovered, Style::new().fg(palette().text))
}

/// Tabs and rows share interaction states and provide their own resting surface.
fn selection_style(selected: bool, hovered: bool, rest: Style) -> Style {
    let p = palette();
    match (selected, hovered) {
        (true, true) => theme::selected().bg(p.hover_selected),
        (true, false) => theme::selected(),
        (_, true) => pair(p.text, p.hover),
        _ => rest,
    }
}

pub fn selection_mark(selected: bool) -> &'static str {
    if selected { "│" } else { " " }
}

pub fn origin(origin: DataOrigin) -> Style {
    let p = palette();
    Style::new().fg(match origin {
        DataOrigin::Live => p.ok,
        DataOrigin::Mock => p.warn,
        DataOrigin::Replay => p.honey,
        DataOrigin::Unknown => p.text_dim,
    })
}

pub fn changed_bit() -> Style {
    Style::new().fg(palette().gold).add_modifier(Modifier::BOLD)
}

pub fn stepper(hovered: bool) -> Style {
    let p = palette();
    pair(p.text, if hovered { p.hover } else { p.surface })
}

pub fn scrollbar_hover() -> Style {
    let p = palette();
    pair(p.text_dim, p.hover)
}

pub fn plot_background() -> Color {
    palette().surface
}

#[derive(Clone, Copy)]
pub enum Series {
    Invariant,
    Timing,
}

pub fn series(role: Series) -> Style {
    let p = palette();
    pair(
        match role {
            Series::Invariant => p.gold,
            Series::Timing => p.honey,
        },
        p.bg,
    )
}

pub fn histogram_value() -> Style {
    let p = palette();
    pair(p.bg, p.honey).add_modifier(Modifier::BOLD)
}

pub fn progress() -> Style {
    let p = palette();
    pair(p.accent, p.surface)
}

pub fn log_filter(level: LogLevel, selected: bool, hovered: bool) -> Style {
    if selected {
        tab(true, hovered)
    } else {
        notice(level, hovered)
    }
}

pub fn notice(level: LogLevel, hovered: bool) -> Style {
    let p = palette();
    theme::log_level(level).bg(if hovered { p.hover } else { p.surface })
}

pub fn build(state: BuildState) -> Style {
    let p = palette();
    let accents = theme::build_accents().unwrap_or(theme::BuildAccents {
        working: p.warn,
        ready: p.ok,
        failed: p.err,
    });
    let color = match state {
        BuildState::Pending | BuildState::Compiling => accents.working,
        BuildState::Success => accents.ready,
        BuildState::Failed | BuildState::Unavailable => accents.failed,
        BuildState::Standalone => p.text_dim,
    };
    pair(color, p.raised).add_modifier(Modifier::BOLD)
}
