//! Compact badge for the launcher build monitor. Simulation activity and
//! feed health have dedicated indicators.

use std::time::Duration;

use crate::build_status::BuildState;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::activity::{Pulse, pulse};
use crate::avatars;

fn symbol(state: BuildState, elapsed: Duration, reduced: bool) -> &'static str {
    match state {
        BuildState::Pending => pulse(Pulse::Queued, elapsed, reduced),
        BuildState::Compiling => pulse(Pulse::Compile, elapsed, reduced),
        BuildState::Success => "✓",
        BuildState::Failed | BuildState::Unavailable => "×",
        BuildState::Standalone => "□",
    }
}

/// ASCII label plus one mark and three spaces. The phase cannot move the
/// neighboring tab targets because all build marks are one cell wide.
pub fn width(state: BuildState) -> u16 {
    state.label().len() as u16 + 4
}

pub fn render(state: BuildState, elapsed: Duration, reduced: bool, frame: &mut Frame, area: Rect) {
    let mark = avatars::build(state);
    let label_style = avatars::wordmark();
    let label = if area.width >= width(state) {
        state.label()
    } else {
        ""
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {} ", symbol(state, elapsed, reduced)), mark),
            Span::styled(label, label_style),
            Span::styled(" ", label_style),
        ])),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::mock_app;
    use crate::hit::HitMap;
    use crate::theme;
    use ratatui::{Terminal, backend::TestBackend};

    fn color(state: BuildState) -> ratatui::style::Color {
        avatars::build(state).fg.expect("build badge ink")
    }

    #[test]
    fn active_build_states_have_distinct_timed_marks() {
        let origin = Duration::ZERO;
        let later = Duration::from_millis(200);
        assert_ne!(
            symbol(BuildState::Pending, origin, false),
            symbol(BuildState::Compiling, origin, false)
        );
        for state in [BuildState::Pending, BuildState::Compiling] {
            assert_ne!(symbol(state, origin, false), symbol(state, later, false));
            assert_eq!(symbol(state, origin, true), symbol(state, later, true));
        }
        for state in [
            BuildState::Success,
            BuildState::Failed,
            BuildState::Standalone,
            BuildState::Unavailable,
        ] {
            assert_eq!(symbol(state, origin, false), symbol(state, later, false));
        }
    }

    #[test]
    fn states_use_distinct_semantic_colors_and_labels() {
        assert_eq!(color(BuildState::Compiling), theme::palette().warn);
        assert_eq!(color(BuildState::Pending), theme::palette().warn);
        assert_eq!(color(BuildState::Success), theme::palette().ok);
        assert_eq!(color(BuildState::Failed), theme::palette().err);
        assert_ne!(BuildState::Failed.label(), BuildState::Success.label());
        for theme in theme::Theme::ALL {
            theme::using(theme, || {
                assert_ne!(color(BuildState::Success), color(BuildState::Failed));
                assert_ne!(color(BuildState::Pending), color(BuildState::Success));
            });
        }
    }

    #[test]
    fn badge_is_in_the_right_corner_without_covering_clickable_tabs() {
        for width in [0, 1, 3, 12, 24, 80, 160] {
            let mut terminal = Terminal::new(TestBackend::new(width, 5)).unwrap();
            let mut app = mock_app(1);
            app.build_state = BuildState::Failed;
            let mut hits = HitMap::default();
            terminal
                .draw(|frame| {
                    super::super::chrome::header(&app, frame, Rect::new(0, 0, width, 1), &mut hits);
                })
                .unwrap();
            let badge_width = super::width(app.build_state).min(width);
            for x in width.saturating_sub(badge_width)..width {
                assert!(
                    hits.at(x, 0).is_none(),
                    "badge must not overlay tab hit targets"
                );
            }
            if width >= super::width(app.build_state) {
                let buffer = terminal.backend().buffer();
                let text: String = (0..width).map(|x| buffer[(x, 0)].symbol()).collect();
                assert!(text.ends_with("build failed "), "{text}");
                assert_eq!(
                    buffer[(width - badge_width + 1, 0)].fg,
                    color(BuildState::Failed)
                );
                assert_eq!(buffer[(width - 2, 0)].fg, theme::palette().text);
            }
        }
    }
}
