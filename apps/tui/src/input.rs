//! Translates terminal events into [`Action`]s. Pure: reads app state, never mutates it.

#[cfg(not(target_os = "ios"))]
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};

use crate::action::{Action, DataSection};
use crate::app::{App, Tab};
use crate::explorer::ExplorerAction;
use crate::hit::HitMap;

/// A key understood by the shared launcher and lab.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Char(char),
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Tab,
    BackTab,
    Backspace,
    Delete,
    /// An unsupported key, such as a terminal function key.
    Other,
}

/// A host event in terminal cell coordinates.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Key(Key),
    Tap { column: u16, row: u16 },
    Hover { column: u16, row: u16 },
    Scroll { up: bool },
}

#[cfg(not(target_os = "ios"))]
impl From<KeyCode> for Key {
    fn from(code: KeyCode) -> Self {
        match code {
            KeyCode::Char(c) => Self::Char(c),
            KeyCode::Enter => Self::Enter,
            KeyCode::Esc => Self::Escape,
            KeyCode::Left => Self::Left,
            KeyCode::Right => Self::Right,
            KeyCode::Up => Self::Up,
            KeyCode::Down => Self::Down,
            KeyCode::PageUp => Self::PageUp,
            KeyCode::PageDown => Self::PageDown,
            KeyCode::Home => Self::Home,
            KeyCode::End => Self::End,
            KeyCode::Tab => Self::Tab,
            KeyCode::BackTab => Self::BackTab,
            KeyCode::Backspace => Self::Backspace,
            KeyCode::Delete => Self::Delete,
            _ => Self::Other,
        }
    }
}

pub fn map_input(app: &App, hits: &HitMap, input: Input) -> Option<Action> {
    match input {
        Input::Key(key) => map_key(app, key),
        Input::Tap { column, row } => hits.at(column, row),
        Input::Hover { column, row } => Some(Action::Hover(column, row)),
        Input::Scroll { .. } if app.show_help => Some(Action::Noop),
        Input::Scroll { up } => Some(if up { Action::Up } else { Action::Down }),
    }
}

#[cfg(not(target_os = "ios"))]
pub fn map_terminal_event(app: &App, hits: &HitMap, event: Event) -> Option<Action> {
    let input = match event {
        Event::Key(key) if key.kind != KeyEventKind::Release => {
            if key.modifiers.contains(KeyModifiers::CONTROL) {
                return matches!(key.code, KeyCode::Char('c')).then_some(Action::Quit);
            }
            Input::Key(key.code.into())
        }
        Event::Mouse(mouse) => {
            let (column, row) = (mouse.column, mouse.row);
            match mouse.kind {
                MouseEventKind::Down(MouseButton::Left) => Input::Tap { column, row },
                MouseEventKind::ScrollUp => Input::Scroll { up: true },
                MouseEventKind::ScrollDown => Input::Scroll { up: false },
                MouseEventKind::Drag(MouseButton::Left)
                    if matches!(hits.at(column, row), Some(Action::ScrollTo(_))) =>
                {
                    Input::Tap { column, row }
                }
                MouseEventKind::Moved | MouseEventKind::Drag(_) => Input::Hover { column, row },
                _ => return None,
            }
        }
        _ => return None,
    };
    map_input(app, hits, input)
}

fn map_key(app: &App, key: Key) -> Option<Action> {
    if app.inspector.open {
        return match key {
            Key::Char('i') | Key::Escape => Some(Action::CloseOverlay),
            Key::Char('q') => Some(Action::Quit),
            Key::Enter => Some(Action::InspectRefresh),
            Key::Char('p') => Some(Action::InspectSource),
            Key::Up | Key::Char('k') => Some(Action::Up),
            Key::Down | Key::Char('j') => Some(Action::Down),
            Key::PageUp => Some(Action::PageUp),
            Key::PageDown => Some(Action::PageDown),
            Key::Home => Some(Action::Home),
            Key::End => Some(Action::End),
            Key::Char('[') => Some(Action::InspectScroll(-1)),
            Key::Char(']') => Some(Action::InspectScroll(1)),
            _ => None,
        };
    }
    if app.tab == Tab::Particles && app.explorer.editing {
        return map_editor_key(key).map(Action::Explore);
    }
    if app.show_help {
        return match key {
            Key::Char('q') => Some(Action::Quit),
            _ => Some(Action::CloseOverlay),
        };
    }

    let global = match key {
        Key::Char('q') => Some(Action::Quit),
        Key::Char('?') => Some(Action::ToggleHelp),
        Key::Char('i') => Some(Action::ToggleInspector),
        Key::Char('p') => Some(Action::TogglePrimaryTheme),
        Key::Char('t') => Some(Action::CycleTheme(1)),
        Key::Char('T') => Some(Action::CycleTheme(-1)),
        Key::Escape => Some(Action::CloseOverlay),
        Key::Tab => Some(Action::NextTab),
        Key::BackTab => Some(Action::PrevTab),
        Key::Char(c @ '1'..='7') => Some(Action::GoTo(Tab::ALL[c as usize - '1' as usize])),
        Key::Up | Key::Char('k') => Some(Action::Up),
        Key::Down | Key::Char('j') => Some(Action::Down),
        Key::PageUp => Some(Action::PageUp),
        Key::PageDown => Some(Action::PageDown),
        Key::Home | Key::Char('g') => Some(Action::Home),
        Key::End | Key::Char('G') => Some(Action::End),
        Key::Char(' ') => Some(Action::ToggleRun),
        Key::Char('n') => Some(Action::CreateSession),
        Key::Char('D') => Some(Action::DestroySession),
        Key::Char('R') => Some(Action::RecreateSession),
        Key::Char('.') => Some(Action::Step(1)),
        Key::Char('>') => Some(Action::Step(100)),
        _ => None,
    };
    global.or_else(|| map_tab_key(app, key))
}

fn map_tab_key(app: &App, code: Key) -> Option<Action> {
    let left = matches!(code, Key::Left | Key::Char('h' | '-'));
    let right = matches!(code, Key::Right | Key::Char('l' | '+' | '='));
    let delta = if left { -1 } else { 1 };

    match app.tab {
        Tab::Overview | Tab::Simulation => match code {
            Key::Char('r') => Some(Action::ResetSession),
            _ if (left || right) && app.tab == Tab::Simulation => {
                Some(Action::AdjustField(app.sim.field, delta))
            }
            _ => None,
        },
        Tab::Particles => {
            let e = |a| Some(Action::Explore(a));
            match code {
                Key::Char('/' | 'e') => e(ExplorerAction::EditQuery),
                Key::Char('x') => e(ExplorerAction::CycleX(1)),
                Key::Char('X') => e(ExplorerAction::CycleX(-1)),
                Key::Char('y') => e(ExplorerAction::CycleY(1)),
                Key::Char('Y') => e(ExplorerAction::CycleY(-1)),
                Key::Char('m') => e(ExplorerAction::CycleMode),
                Key::Char('f') => e(ExplorerAction::CycleField(1)),
                Key::Char('F') => e(ExplorerAction::CycleField(-1)),
                Key::Char('c') => e(ExplorerAction::CycleColormap),
                Key::Char('o') => e(ExplorerAction::ToggleLog),
                Key::Char('a') => e(ExplorerAction::ToggleLive),
                Key::Char('z') => e(ExplorerAction::ToggleZoom),
                Key::Char('r') => e(ExplorerAction::ResetQuery),
                Key::Char('s') => e(ExplorerAction::SortBy(app.explorer.heat_field)),
                Key::Enter => e(ExplorerAction::Refresh),
                Key::Backspace => e(ExplorerAction::PopFilter),
                _ if left || right => e(ExplorerAction::CycleField(delta)),
                _ => None,
            }
        }
        Tab::Benchmarks => match code {
            Key::Char('r') | Key::Enter => Some(Action::RunBench),
            Key::Char('x') => Some(Action::CancelBench),
            Key::Char('[') => Some(Action::AdjustWarmup(-1)),
            Key::Char(']') => Some(Action::AdjustWarmup(1)),
            Key::Char('{') => Some(Action::AdjustItersPerSample(-1)),
            Key::Char('}') => Some(Action::AdjustItersPerSample(1)),
            _ if left || right => Some(Action::AdjustSamples(delta)),
            _ => None,
        },
        Tab::Telemetry => match code {
            Key::Char('d') => Some(Action::ShowDataDetails(!app.telemetry_details)),
            Key::Char('a') if app.telemetry_details => {
                Some(Action::ShowDataSection(DataSection::Timing))
            }
            Key::Char('v') if app.telemetry_details => {
                Some(Action::ShowDataSection(DataSection::Delivery))
            }
            Key::Char('s') if app.telemetry_details => {
                Some(Action::ShowDataSection(DataSection::Source))
            }
            Key::Char('f') if app.telemetry_details => {
                Some(Action::ShowDataSection(DataSection::Fields))
            }
            _ => None,
        },
        Tab::Processes => None,
        Tab::Logs => match code {
            Key::Char('f') => Some(Action::ToggleFollow),
            Key::Char('c') => Some(Action::ClearLogs),
            Key::Char('v') => Some(Action::CycleLogLevel),
            _ => None,
        },
    }
}

fn map_editor_key(code: Key) -> Option<ExplorerAction> {
    use ExplorerAction as A;
    Some(match code {
        Key::Char(c) => A::Insert(c),
        Key::Backspace => A::Backspace,
        Key::Delete => A::Delete,
        Key::Left => A::Cursor(-1),
        Key::Right => A::Cursor(1),
        Key::Home => A::CursorHome,
        Key::End => A::CursorEnd,
        Key::Up => A::History(-1),
        Key::Down => A::History(1),
        Key::Tab => A::Complete,
        Key::Enter => A::Submit,
        Key::Escape => A::CancelEdit,
        _ => return None,
    })
}

#[cfg(all(test, not(target_os = "ios")))]
mod tests {
    use super::map_terminal_event as map;
    use ratatui::crossterm::event::{KeyEvent, KeyEventState, MouseEvent};
    use ratatui::layout::Rect;

    use super::*;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    #[test]
    fn keys_are_contextual() {
        let mut app = crate::app::testing::mock_app(1);
        let hits = HitMap::default();
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('q'))),
            Some(Action::Quit)
        );
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('3'))),
            Some(Action::GoTo(Tab::Particles))
        );
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('4'))),
            Some(Action::GoTo(Tab::Benchmarks))
        );
        app.update(Action::GoTo(Tab::Benchmarks));
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('r'))),
            Some(Action::RunBench)
        );
        app.update(Action::GoTo(Tab::Simulation));
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('r'))),
            Some(Action::ResetSession)
        );
        app.update(Action::ToggleHelp);
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('r'))),
            Some(Action::CloseOverlay)
        );
    }

    #[test]
    fn inspector_keys_capture_input_without_triggering_simulation() {
        let mut app = crate::app::testing::mock_app(1);
        let hits = HitMap::default();
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('i'))),
            Some(Action::ToggleInspector)
        );
        app.update(Action::ToggleInspector);
        assert_eq!(
            map(&app, &hits, key(KeyCode::Enter)),
            Some(Action::InspectRefresh)
        );
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('p'))),
            Some(Action::InspectSource)
        );
        assert_eq!(map(&app, &hits, key(KeyCode::Char(' '))), None);
        assert_eq!(map(&app, &hits, key(KeyCode::Char('n'))), None);
        assert_eq!(
            map(&app, &hits, key(KeyCode::Esc)),
            Some(Action::CloseOverlay)
        );
    }

    #[test]
    fn query_editor_captures_text() {
        let mut app = crate::app::testing::mock_app(1);
        let hits = HitMap::default();
        app.update(Action::GoTo(Tab::Particles));
        assert_eq!(
            map(&app, &hits, key(KeyCode::Char('/'))),
            Some(Action::Explore(ExplorerAction::EditQuery))
        );
        app.update(Action::Explore(ExplorerAction::EditQuery));
        for (code, expected) in [
            (KeyCode::Char('q'), ExplorerAction::Insert('q')),
            (KeyCode::Char('3'), ExplorerAction::Insert('3')),
            (KeyCode::Enter, ExplorerAction::Submit),
            (KeyCode::Esc, ExplorerAction::CancelEdit),
            (KeyCode::Tab, ExplorerAction::Complete),
        ] {
            assert_eq!(map(&app, &hits, key(code)), Some(Action::Explore(expected)));
        }
    }

    #[test]
    fn clicks_resolve_through_hit_map() {
        let app = crate::app::testing::mock_app(1);
        let mut hits = HitMap::default();
        hits.push(Rect::new(5, 5, 3, 1), Action::RunBench);
        let click = |x, y| {
            Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            })
        };
        assert_eq!(map(&app, &hits, click(6, 5)), Some(Action::RunBench));
        assert_eq!(map(&app, &hits, click(0, 0)), None);
    }
}
