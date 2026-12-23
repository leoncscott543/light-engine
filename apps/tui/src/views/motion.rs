//! Frame-local effects for the laboratory. Hosts still own cadence and input.
//!
//! The view first paints its content and registers hit targets. We then tint
//! existing cells, leaving glyphs and geometry intact. Overlays are rendered
//! last and keep their own focus. Activity and provenance colors belong to
//! the views that display the underlying data.

use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier};
use tachyonfx::{Effect, EffectTimer, Interpolation, fx};

use crate::action::Action;
use crate::app::{App, Tab};
use crate::explorer::ExplorerAction;
use crate::hit::HitMap;
use crate::theme::{self, Palette, Theme};

const VIEW_MS: u32 = 360;
const HOVER_MS: u32 = 420;
const RESPONSE_MS: u32 = 280;
const OVERLAY_MS: u32 = 380;

/// Effects belong to each presentation. Two windows can share a simulation
/// and still transition independently when their tabs or pointers change.
#[derive(Default)]
pub(crate) struct Motion {
    scene: Option<(Tab, Theme, Rect)>,
    hovered: Option<(Rect, Action)>,
    entrance: Option<Timed>,
    tab_response: Option<Timed>,
    glint: Option<Timed>,
    selection: Option<Action>,
    activation: Option<(Action, Option<Rect>)>,
    controls: Vec<(Rect, Action)>,
    response: Option<Timed>,
    overlay: Option<Rect>,
    overlay_reveal: Option<Timed>,
    inspected_field: Option<usize>,
    field_response: Option<Timed>,
    notice: Option<Instant>,
    notice_response: Option<Timed>,
}

struct Timed {
    effect: Effect,
    area: Rect,
    started: Duration,
    processed_ms: u64,
}

impl Timed {
    fn new(effect: Effect, area: Rect, now: Duration) -> Self {
        Self {
            effect,
            area,
            started: now,
            processed_ms: 0,
        }
    }

    /// Advance with elapsed host time. A frame delayed past the end renders
    /// the steady state immediately, without replaying skipped frames.
    fn paint(active: &mut Option<Self>, now: Duration, buffer: &mut Buffer) {
        if let Some(animation) = active {
            // TachyonFX uses millisecond timers. Quantize the whole elapsed
            // interval so fractional frame durations never accumulate drift.
            let elapsed_ms = now.saturating_sub(animation.started).as_millis() as u64;
            let delta = elapsed_ms.saturating_sub(animation.processed_ms);
            animation.processed_ms = elapsed_ms;
            animation
                .effect
                .process(Duration::from_millis(delta), buffer, animation.area);
            if animation.effect.done() {
                *active = None;
            }
        }
    }
}

impl Motion {
    /// Input acknowledgement is a visual response to intent. Completion is
    /// still owned by the command or benchmark provider.
    fn responds_to(action: Action) -> bool {
        matches!(
            action,
            Action::ToggleRun
                | Action::Step(_)
                | Action::ResetSession
                | Action::RunBench
                | Action::CancelBench
                | Action::ToggleFollow
                | Action::Explore(
                    ExplorerAction::Refresh
                        | ExplorerAction::CycleColormap
                        | ExplorerAction::ToggleLive
                        | ExplorerAction::ToggleZoom
                )
        )
    }

    pub(crate) fn activate(&mut self, action: Action) {
        if Self::responds_to(action) {
            // A submitted action can disable the button before the next
            // draw. Keep its last visible rectangle for the press response.
            let previous = self
                .controls
                .iter()
                .find_map(|&(area, candidate)| (candidate == action).then_some(area));
            self.activation = Some((action, previous));
        }
    }

    pub(super) fn paint(&mut self, app: &App, buffer: &mut Buffer, body: Rect, hits: &HitMap) {
        let scene = (app.tab, app.theme, body);
        let previous = self.scene.replace(scene);
        if app.reduced_motion || app.show_help || app.inspector.open {
            self.hovered = None;
            self.entrance = None;
            self.tab_response = None;
            self.glint = None;
            self.response = None;
            self.activation = None;
            self.selection = None;
            self.notice_response = None;
            self.notice = None;
            self.controls.clear();
            return;
        }

        let now = app.uptime();
        let paint = Ink {
            palette: theme::palette(),
            accent: accent(app.tab, app.theme),
        };
        if previous != Some(scene) {
            self.hovered = None;
            self.glint = None;
            self.response = None;
            self.notice_response = None;
            self.notice = None;
            self.activation = None;
            // Play the handoff from the launcher as well as tab and theme
            // changes. Resizing settles at the new geometry immediately.
            self.entrance = (!body.is_empty() && previous.is_none_or(|scene| scene.2 == body))
                .then(|| Timed::new(view_sweep(paint), body, now));
            self.tab_response = self.entrance.as_ref().and_then(|_| {
                hits.area_for(Action::GoTo(app.tab))
                    .filter(|rect| rect.y < body.y)
                    .map(|rect| Timed::new(control_response(paint), rect, now))
            });
        }

        // The last registered click target owns the glint, just as it owns
        // the tap. Hovering another cell of the same target keeps its timer.
        let hovered = app
            .surface_pointer()
            .and_then(|(x, y)| hits.target_at(x, y))
            .filter(|(rect, action)| {
                rect.width > 1
                    && !matches!(
                        action,
                        Action::Noop | Action::Explore(ExplorerAction::Drill { .. })
                    )
            });
        if hovered != self.hovered {
            self.hovered = hovered;
            self.glint = hovered
                .map(|(rect, _)| rect.intersection(buffer.area))
                .filter(|rect| !rect.is_empty())
                .map(|rect| Timed::new(hover_glint(paint), rect, now));
        }

        let selection = match app.tab {
            Tab::Simulation => Some(Action::FocusField(app.sim.field)),
            Tab::Particles => Some(Action::SelectRow(app.explorer.selected)),
            Tab::Benchmarks => Some(Action::SelectRow(app.bench.selected)),
            Tab::Processes => Some(Action::SelectRow(app.procs.selected)),
            _ => None,
        };
        let changed_selection = (previous == Some(scene) && self.selection != selection)
            .then_some(selection)
            .flatten();
        self.selection = selection;
        if let Some((action, previous_area)) = self
            .activation
            .take()
            .or(changed_selection.map(|a| (a, None)))
        {
            let target = previous_area.or_else(|| hits.area_for(action));
            self.response = target
                .map(|rect| rect.intersection(buffer.area))
                .filter(|rect| !rect.is_empty())
                .map(|rect| Timed::new(control_response(paint), rect, now));
        }
        self.controls.clear();
        self.controls.extend(
            hits.targets()
                .filter(|&(_, action)| Self::responds_to(action)),
        );

        let notice = app.toast.as_ref().map(|toast| toast.at);
        if notice != self.notice {
            self.notice = notice;
            self.notice_response = notice
                .and_then(|_| hits.area_for(Action::GoTo(Tab::Logs)))
                .filter(|rect| rect.y >= body.bottom())
                .map(|rect| Timed::new(control_response(paint), rect, now));
        }

        // The smaller, local response sits above the view entrance.
        Timed::paint(&mut self.entrance, now, buffer);
        Timed::paint(&mut self.tab_response, now, buffer);
        Timed::paint(&mut self.glint, now, buffer);
        Timed::paint(&mut self.response, now, buffer);
        Timed::paint(&mut self.notice_response, now, buffer);
    }

    /// Run after overlays are painted and use the same bounds that intercept
    /// taps. Resize changes settle immediately rather than replaying the reveal.
    pub(super) fn paint_overlay(&mut self, app: &App, buffer: &mut Buffer, hits: &HitMap) {
        let popup = if app.show_help || app.inspector.open {
            hits.area_for(Action::Noop)
        } else {
            None
        };
        let previous = std::mem::replace(&mut self.overlay, popup);
        let field = app.inspector.open.then_some(app.inspector.selected);
        let previous_field = std::mem::replace(&mut self.inspected_field, field);
        if app.reduced_motion {
            self.overlay_reveal = None;
            self.field_response = None;
            return;
        }
        let now = app.uptime();
        let ink = Ink {
            palette: theme::palette(),
            accent: accent(app.tab, app.theme),
        };
        if popup != previous {
            self.field_response = None;
            self.overlay_reveal = match (previous, popup) {
                (None, Some(area)) => Some(Timed::new(overlay_reveal(ink, area), buffer.area, now)),
                (Some(area), None) => Some(Timed::new(
                    view_sweep(ink),
                    area.intersection(buffer.area),
                    now,
                )),
                _ => None,
            };
        } else if field != previous_field {
            self.field_response = field
                .and_then(|index| hits.area_for(Action::InspectSelect(index)))
                .map(|area| Timed::new(control_response(ink), area, now));
        }
        Timed::paint(&mut self.overlay_reveal, now, buffer);
        Timed::paint(&mut self.field_response, now, buffer);
    }
}

/// Draw a brief mint sweep over a completed meter. Each view can render the
/// same event using the provider's receipt time, even if it missed prior frames.
pub(super) fn finish_sweep(buffer: &mut Buffer, area: Rect, age: Duration, ink: Color) {
    const FINISH_MS: u32 = 640;
    if area.is_empty() || age >= Duration::from_millis(u64::from(FINISH_MS)) {
        return;
    }
    let Color::Rgb(r, g, b) = ink else { return };
    let ink = Ink {
        palette: theme::palette(),
        accent: [r, g, b],
    };
    let mut effect = fx::effect_fn(
        ink,
        EffectTimer::from_ms(FINISH_MS, Interpolation::Linear),
        |ink, context, cells| {
            let sweep = Sweep::at(context.alpha());
            let width = f32::from(context.area.width.saturating_sub(1).max(1));
            cells.for_each_cell(|position, cell| {
                let x = f32::from(position.x - context.area.x) / width;
                cell.set_bg(ink.tint(cell.bg, sweep.at_offset(x) * 0.32));
            });
        },
    );
    effect.process(age, buffer, area);
}

/// The existing receipt rail carries a teal trace alongside the plot. Keep
/// every bin and its legend outside the effect's clip rectangle.
pub(super) fn scan_edge(buffer: &mut Buffer, plot: Rect, age: Duration) {
    const TRACE_MS: u32 = 280;
    if plot.is_empty() || plot.x == 0 || age >= Duration::from_millis(u64::from(TRACE_MS)) {
        return;
    }
    let rail = Rect::new(plot.x - 1, plot.y, 1, plot.height);
    let ink = Ink {
        palette: theme::palette(),
        accent: accent(Tab::Particles, theme::current()),
    };
    let mut effect = fx::effect_fn(
        ink,
        EffectTimer::from_ms(TRACE_MS, Interpolation::Linear),
        |ink, context, cells| {
            let sweep = Sweep::at(context.alpha());
            let height = f32::from(context.area.height.saturating_sub(1).max(1));
            cells.for_each_cell(|position, cell| {
                if cell.symbol() == "│" {
                    let y = f32::from(position.y - context.area.y) / height;
                    cell.set_fg(ink.tint(cell.fg, sweep.at_offset(y) * 0.8));
                }
            });
        },
    );
    effect.process(age, buffer, rail);
}

#[derive(Clone, Copy)]
struct Ink {
    palette: Palette,
    accent: [u8; 3],
}

impl Ink {
    fn hairline(self, symbol: &str, foreground: Color) -> bool {
        matches!(
            symbol,
            "─" | "│" | "┌" | "┐" | "└" | "┘" | "├" | "┤" | "┬" | "┴" | "┼"
        ) && [
            self.palette.border,
            self.palette.border_focus,
            self.palette.table_rule,
            self.palette.table_rule_active,
        ]
        .contains(&foreground)
    }

    fn neutral_surface(self, background: Color) -> bool {
        [
            self.palette.bg,
            self.palette.surface,
            self.palette.raised,
            self.palette.accent,
            self.palette.select,
            self.palette.hover,
            self.palette.hover_selected,
        ]
        .contains(&background)
    }

    fn tint(self, color: Color, strength: f32) -> Color {
        let Color::Rgb(r, g, b) = color else {
            return color;
        };
        let blend = |base: u8, accent: u8| {
            (f32::from(base) + (f32::from(accent) - f32::from(base)) * strength).round() as u8
        };
        Color::Rgb(
            blend(r, self.accent[0]),
            blend(g, self.accent[1]),
            blend(b, self.accent[2]),
        )
    }
}

/// Decorative transition hues. Simulation status, warnings, and provenance
/// continue to use their own semantic palette entries.
fn accent(tab: Tab, theme: Theme) -> [u8; 3] {
    let color: [u8; 3] = match tab {
        Tab::Overview => [30, 98, 124],
        Tab::Simulation => [110, 63, 140],
        Tab::Particles => [8, 111, 122],
        Tab::Benchmarks => [131, 70, 23],
        Tab::Processes => [45, 88, 151],
        Tab::Logs => [133, 67, 96],
        Tab::Telemetry => [24, 110, 105],
    };
    if theme.is_light() {
        color
    } else {
        color.map(|value| value.saturating_add(102))
    }
}

fn view_sweep(ink: Ink) -> Effect {
    fx::effect_fn(
        ink,
        EffectTimer::from_ms(VIEW_MS, Interpolation::Linear),
        |ink, context, cells| {
            let sweep = Sweep::at(context.alpha());
            let width = f32::from(context.area.width.saturating_sub(1).max(1));
            let height = f32::from(context.area.height.saturating_sub(1).max(1));
            cells.for_each_cell(|position, cell| {
                let column = f32::from(position.x - context.area.x) / width;
                let row = f32::from(position.y - context.area.y) / height;
                let strength = if ink.hairline(cell.symbol(), cell.fg) {
                    0.78
                } else if cell.fg == ink.palette.gold && cell.modifier.contains(Modifier::BOLD) {
                    0.65
                } else {
                    // A second, diagonal wash crosses open space between
                    // readouts. Colored bins and plotted glyphs stay intact.
                    if cell.symbol() == " " && ink.neutral_surface(cell.bg) {
                        cell.set_bg(
                            ink.tint(cell.bg, sweep.at_offset(0.7 * column + 0.3 * row) * 0.10),
                        );
                    }
                    return;
                };
                cell.set_fg(ink.tint(cell.fg, sweep.at_offset(column) * strength));
            });
        },
    )
}

fn hover_glint(ink: Ink) -> Effect {
    fx::effect_fn(
        ink,
        EffectTimer::from_ms(HOVER_MS, Interpolation::Linear),
        |ink, context, cells| {
            let area = context.area;
            let sweep = Sweep::at(context.alpha());
            let width = f32::from(area.width.saturating_sub(1).max(1));
            cells.for_each_cell(|position, cell| {
                if area.height == 1 {
                    if ink.neutral_surface(cell.bg) {
                        let offset = f32::from(position.x - area.x) / width;
                        cell.set_bg(ink.tint(cell.bg, sweep.at_offset(offset) * 0.18));
                    }
                } else if matches!(cell.symbol(), "─" | "│" | "┌" | "┐" | "└" | "┘")
                    && let Some(offset) = perimeter(area, position)
                {
                    cell.set_fg(ink.tint(cell.fg, sweep.at_offset(offset) * 0.78));
                }
            });
        },
    )
}

/// A short traveling sheen marks activation or selection in place. Only
/// theme surfaces participate, leaving heatmap cells and text values intact.
fn control_response(ink: Ink) -> Effect {
    fx::effect_fn(
        ink,
        EffectTimer::from_ms(RESPONSE_MS, Interpolation::Linear),
        |ink, context, cells| {
            let sweep = Sweep::at(context.alpha());
            let width = f32::from(context.area.width.saturating_sub(1).max(1));
            cells.for_each_cell(|position, cell| {
                if ink.neutral_surface(cell.bg) {
                    let x = f32::from(position.x - context.area.x) / width;
                    cell.set_bg(ink.tint(cell.bg, sweep.at_offset(x) * 0.29));
                }
            });
        },
    )
}

/// A transient backdrop shade and a brighter border make the modal read as
/// a separate layer. Its text and geometry are available from the first frame.
fn overlay_reveal(ink: Ink, popup: Rect) -> Effect {
    fx::effect_fn(
        (ink, popup),
        EffectTimer::from_ms(OVERLAY_MS, Interpolation::Linear),
        |(ink, popup), context, cells| {
            let sweep = Sweep::at(context.alpha());
            cells.for_each_cell(|position, cell| {
                if popup.contains(position) {
                    if ink.hairline(cell.symbol(), cell.fg) {
                        cell.set_fg(ink.tint(cell.fg, sweep.envelope * 0.87));
                    }
                } else if ink.neutral_surface(cell.bg) {
                    cell.set_bg(ink.tint(cell.bg, sweep.envelope * 0.19));
                }
            });
        },
    )
}

/// A band travels over the shape and tapers to zero at both endpoints. The
/// final animation frame and the next ordinary frame have the same colors.
struct Sweep {
    progress: f32,
    envelope: f32,
}

impl Sweep {
    fn at(progress: f32) -> Self {
        Self {
            progress,
            envelope: 16.0 * (progress * (1.0 - progress)).powi(2),
        }
    }

    fn at_offset(&self, offset: f32) -> f32 {
        let band = (1.0 - (self.progress - offset).abs() * 2.5).max(0.0);
        band * self.envelope
    }
}

/// Clockwise distance along the painted border, in [0, 1). Inset content is
/// outside the path, so hover leaves charts and data values alone.
fn perimeter(area: Rect, position: Position) -> Option<f32> {
    let x = u32::from(position.x - area.x);
    let y = u32::from(position.y - area.y);
    let w = u32::from(area.width - 1);
    let h = u32::from(area.height - 1);
    let offset = match (x, y) {
        (_, 0) => x,
        (x, y) if x == w => w + y,
        (x, y) if y == h => w + h + w - x,
        (0, y) => 2 * w + h + h - y,
        _ => return None,
    };
    Some(offset as f32 / (2 * (w + h)) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_keeps_its_target_after_the_button_disables() {
        let area = Rect::new(2, 3, 8, 1);
        let mut motion = Motion {
            controls: vec![(area, Action::RunBench)],
            ..Motion::default()
        };
        motion.activate(Action::RunBench);
        motion.controls.clear();
        assert_eq!(motion.activation, Some((Action::RunBench, Some(area))));
    }

    #[test]
    fn short_frames_accumulate_elapsed_time() {
        let area = Rect::new(0, 0, 10, 1);
        let ink = Ink {
            palette: theme::palette(),
            accent: [30, 98, 124],
        };
        let mut buffer = Buffer::empty(area);
        let mut effect = Some(Timed::new(control_response(ink), area, Duration::ZERO));
        for frame in 1..=8 {
            Timed::paint(&mut effect, Duration::from_micros(frame * 750), &mut buffer);
        }
        assert_eq!(effect.unwrap().processed_ms, 6);
    }

    #[test]
    fn activation_tints_the_surface_and_keeps_the_label() {
        let area = Rect::new(0, 0, 10, 1);
        let palette = theme::palette();
        let ink = Ink {
            palette,
            accent: accent(Tab::Overview, Theme::Paper),
        };
        let mut buffer = Buffer::empty(area);
        buffer[(4, 0)]
            .set_symbol("S")
            .set_bg(palette.surface)
            .set_fg(palette.text);
        let base = buffer.clone();
        let mut effect = Some(Timed::new(control_response(ink), area, Duration::ZERO));
        Timed::paint(&mut effect, Duration::from_millis(90), &mut buffer);
        assert_ne!(buffer[(4, 0)].bg, base[(4, 0)].bg);
        assert_eq!(buffer[(4, 0)].symbol(), base[(4, 0)].symbol());
        assert_eq!(buffer[(4, 0)].fg, base[(4, 0)].fg);
        let mut settled = base.clone();
        Timed::paint(&mut effect, Duration::from_millis(400), &mut settled);
        assert!(effect.is_none());
        assert_eq!(settled, base);
    }

    #[test]
    fn view_sweep_recolors_labels_and_rules_without_changing_text_or_data() {
        let area = Rect::new(0, 0, 15, 3);
        let palette = theme::palette();
        let paint = Ink {
            palette,
            accent: accent(Tab::Simulation, Theme::Paper),
        };
        let mut base = Buffer::empty(area);
        base[(4, 0)].set_symbol("─").set_fg(palette.border);
        base[(5, 0)].set_symbol("S").set_fg(palette.gold);
        base[(5, 0)].modifier = Modifier::BOLD;
        base[(6, 1)].set_symbol("7").set_fg(palette.ok);

        let mut active = Some(Timed::new(view_sweep(paint), area, Duration::ZERO));
        let mut buffer = base.clone();
        Timed::paint(&mut active, Duration::from_millis(50), &mut buffer);
        assert_ne!(buffer[(4, 0)].fg, base[(4, 0)].fg);
        assert_ne!(buffer[(5, 0)].fg, base[(5, 0)].fg);
        assert_eq!(buffer[(5, 0)].symbol(), "S");
        assert_eq!(buffer[(6, 1)], base[(6, 1)]);

        let mut settled = base.clone();
        Timed::paint(&mut active, Duration::from_secs(1), &mut settled);
        assert!(active.is_none());
        assert_eq!(settled, base);
    }

    #[test]
    fn panel_glint_follows_the_border_and_preserves_the_chart() {
        let area = Rect::new(0, 0, 9, 5);
        let palette = theme::palette();
        let paint = Ink {
            palette,
            accent: accent(Tab::Overview, Theme::Paper),
        };
        let mut buffer = Buffer::empty(area);
        buffer[(8, 4)].set_symbol("┘").set_fg(palette.border);
        buffer[(4, 2)].set_symbol("─").set_fg(palette.border);
        let mut active = Some(Timed::new(hover_glint(paint), area, Duration::ZERO));
        Timed::paint(&mut active, Duration::from_millis(210), &mut buffer);
        assert_ne!(buffer[(8, 4)].fg, palette.border);
        assert_eq!(buffer[(4, 2)].fg, palette.border);
    }

    #[test]
    fn nested_hit_takes_priority_and_reduced_motion_drops_active_effects() {
        let mut app = crate::app::testing::mock_app(3);
        app.reduced_motion = false;
        app.mouse = Some((8, 2));
        let area = Rect::new(0, 0, 20, 5);
        let nested = Rect::new(4, 2, 8, 1);
        let mut hits = HitMap::default();
        hits.push(area, Action::GoTo(Tab::Simulation));
        hits.push(nested, Action::RunBench);

        let mut motion = Motion::default();
        let mut buffer = Buffer::empty(area);
        motion.paint(&app, &mut buffer, area, &hits);
        assert_eq!(motion.hovered, Some((nested, Action::RunBench)));
        assert!(motion.glint.is_some());

        app.tab = Tab::Simulation;
        motion.paint(&app, &mut buffer, area, &hits);
        assert!(motion.entrance.is_some());

        let before = buffer.clone();
        app.reduced_motion = true;
        motion.paint(&app, &mut buffer, area, &hits);
        assert!(motion.entrance.is_none() && motion.glint.is_none());
        assert_eq!(buffer, before);
    }
}
