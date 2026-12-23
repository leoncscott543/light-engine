//! Scoped palettes: rendering two apps or parallel tests never shares theme state.
use light_contracts::{LogLevel, ProcessState, SimStatus};
use ratatui::style::{Color, Modifier, Style};
use std::cell::Cell;

mod presets;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Paper,
    DarkLab,
    Spectrum,
    Blue,
    Amber,
    Sage,
    Graphite,
}

struct Definition {
    name: &'static str,
    light: bool,
    palette: Palette,
    build: Option<BuildAccents>,
}

#[derive(Clone, Copy)]
pub struct BuildAccents {
    pub working: Color,
    pub ready: Color,
    pub failed: Color,
}

impl Theme {
    pub const ALL: [Self; 7] = [
        Self::Paper,
        Self::DarkLab,
        Self::Spectrum,
        Self::Blue,
        Self::Amber,
        Self::Sage,
        Self::Graphite,
    ];

    fn definition(self) -> &'static Definition {
        match self {
            Self::Paper => &presets::PAPER,
            Self::DarkLab => &presets::DARK_LAB,
            Self::Spectrum => &presets::SPECTRUM,
            Self::Blue => &presets::BLUE,
            Self::Amber => &presets::AMBER,
            Self::Sage => &presets::SAGE,
            Self::Graphite => &presets::GRAPHITE,
        }
    }

    pub fn name(self) -> &'static str {
        self.definition().name
    }

    #[cfg(any(not(target_os = "ios"), test))]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.name() == value)
    }

    pub fn cycle(self, delta: i32) -> Self {
        let i = Self::ALL.iter().position(|t| *t == self).unwrap_or(0) as i32;
        Self::ALL[(i + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }

    /// Switch the primary light and dark modes. Accent presets return to Paper.
    pub const fn toggle_primary(self) -> Self {
        match self {
            Self::Paper => Self::DarkLab,
            _ => Self::Paper,
        }
    }

    pub fn is_light(self) -> bool {
        self.definition().light
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub surface: Color,
    pub raised: Color,
    pub border: Color,
    pub border_focus: Color,
    pub table_rule: Color,
    pub table_rule_active: Color,
    pub accent: Color,
    pub honey: Color,
    pub gold: Color,
    pub select: Color,
    pub hover: Color,
    pub hover_selected: Color,
    pub text: Color,
    pub text_dim: Color,
    pub text_faint: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
}

const fn rgb(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
thread_local! { static ACTIVE: Cell<Theme> = const { Cell::new(Theme::Paper) }; }

pub fn using<T>(theme: Theme, render: impl FnOnce() -> T) -> T {
    struct Reset(Theme);
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.set(self.0);
        }
    }
    let _reset = Reset(ACTIVE.replace(theme));
    render()
}

pub fn current() -> Theme {
    ACTIVE.get()
}

pub fn palette() -> Palette {
    current().definition().palette
}

pub fn build_accents() -> Option<BuildAccents> {
    current().definition().build
}

pub fn base() -> Style {
    Style::new().fg(palette().text).bg(palette().bg)
}

pub fn dim() -> Style {
    Style::new().fg(palette().text_dim)
}

pub fn faint() -> Style {
    Style::new().fg(palette().text_faint)
}

pub fn label() -> Style {
    Style::new().fg(palette().text_dim)
}

pub fn value() -> Style {
    Style::new().fg(palette().text).add_modifier(Modifier::BOLD)
}

pub fn title() -> Style {
    Style::new().fg(palette().gold).add_modifier(Modifier::BOLD)
}

pub fn border(focused: bool) -> Style {
    Style::new().fg(if focused {
        palette().border_focus
    } else {
        palette().border
    })
}

pub fn selected() -> Style {
    Style::new()
        .bg(palette().select)
        .fg(palette().text)
        .add_modifier(Modifier::BOLD)
}

pub fn key_hint() -> Style {
    crate::avatars::keycap()
}

pub fn sim_status(status: &SimStatus) -> Style {
    let color = match status {
        SimStatus::Inactive => palette().text_faint,
        SimStatus::Idle => palette().text_dim,
        SimStatus::Running => palette().ok,
        SimStatus::Paused => palette().honey,
        SimStatus::Faulted(_) => palette().err,
    };
    Style::new().fg(color).add_modifier(Modifier::BOLD)
}

pub fn process_state(state: &ProcessState) -> Style {
    let color = match state {
        ProcessState::Idle => palette().text_dim,
        ProcessState::Running => palette().ok,
        ProcessState::Stopped => palette().err,
        ProcessState::Failed(_) => palette().err,
    };
    Style::new().fg(color)
}

pub fn log_level(level: LogLevel) -> Style {
    match level {
        LogLevel::Trace => Style::new().fg(palette().text_faint),
        LogLevel::Debug => Style::new().fg(palette().text_dim),
        LogLevel::Info => Style::new().fg(palette().gold),
        LogLevel::Warn => Style::new().fg(palette().warn).add_modifier(Modifier::BOLD),
        LogLevel::Error => Style::new().fg(palette().err).add_modifier(Modifier::BOLD),
    }
}

/// Apply semantic emphasis as the relative error increases.
pub fn energy_error(rel: f64) -> Style {
    let color = if rel < 1e-6 {
        palette().ok
    } else if rel < 1e-3 {
        palette().honey
    } else if rel < 1e-1 {
        palette().warn
    } else {
        palette().err
    };
    Style::new().fg(color).add_modifier(Modifier::BOLD)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_restore_and_every_palette_has_distinct_surfaces() {
        for theme in Theme::ALL {
            assert_eq!(Theme::parse(theme.name()), Some(theme));
            using(theme, || {
                assert_eq!(current(), theme);
                let p = palette();
                assert_ne!(p.bg, p.text);
                assert_ne!(p.bg, p.border);
                using(theme.cycle(1), || assert_eq!(current(), theme.cycle(1)));
                assert_eq!(current(), theme);
            });
            assert_eq!(current(), Theme::default());
        }
        assert_eq!(
            Theme::default().cycle(Theme::ALL.len() as i32),
            Theme::default()
        );
        assert!(Theme::parse("not-a-theme").is_none());
    }

    #[test]
    fn primary_toggle_swaps_light_and_dark_and_returns_from_accent_presets() {
        assert_eq!(Theme::Paper.toggle_primary(), Theme::DarkLab);
        assert_eq!(Theme::DarkLab.toggle_primary(), Theme::Paper);
        for theme in Theme::ALL.into_iter().skip(2) {
            assert_eq!(theme.toggle_primary(), Theme::Paper);
        }
    }
}
