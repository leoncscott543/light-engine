//! Frozen, exact payload inspection. Rendering never reads backend state.

use std::cell::Cell;

use light_contracts::{
    Binary64, BitPattern, ObservationMeta, ParticleField, ParticleFrame, SimSnapshot,
};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use crate::action::Action;
use crate::avatars;
use crate::hit::HitMap;
use crate::theme;
use crate::widgets::{self, Button, panel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Simulation,
    Particle(u64),
}

#[derive(Clone)]
struct Value {
    path: String,
    decimal: String,
    bits: BitPattern,
    binary64: Option<Binary64>,
}

impl Value {
    fn float(path: impl Into<String>, value: f64) -> Self {
        Self {
            path: path.into(),
            decimal: format!("{value:.17e}"),
            bits: BitPattern::from_f64(value),
            binary64: Some(Binary64::from_value(value)),
        }
    }

    fn integer(path: &str, value: u64) -> Self {
        Self {
            path: path.into(),
            decimal: value.to_string(),
            bits: BitPattern::from_u64(value),
            binary64: None,
        }
    }

    fn integer32(path: &str, value: u32) -> Self {
        Self {
            path: path.into(),
            decimal: value.to_string(),
            bits: BitPattern::from_le_bytes(32, value.to_le_bytes().to_vec(), vec![0xff; 4])
                .expect("u32 representation"),
            binary64: None,
        }
    }
}

#[derive(Clone)]
struct Capture {
    source: Source,
    meta: ObservationMeta,
    tick: u64,
    values: Vec<Value>,
}

impl Capture {
    fn simulation(snapshot: &SimSnapshot) -> Self {
        let mut values = vec![
            Value::integer("tick", snapshot.tick),
            Value::float("sim_time", snapshot.sim_time),
            Value::float("config.dt", snapshot.config.dt),
            Value::integer("config.seed", snapshot.config.seed),
            Value::float("invariants.energy", snapshot.invariants.energy),
            Value::float(
                "invariants.initial_energy",
                snapshot.invariants.initial_energy,
            ),
            Value::float(
                "invariants.symplectic_error",
                snapshot.invariants.symplectic_error,
            ),
        ];
        for (path, components) in [
            ("invariants.momentum", snapshot.invariants.momentum),
            (
                "invariants.angular_momentum",
                snapshot.invariants.angular_momentum,
            ),
        ] {
            for (index, value) in components.into_iter().enumerate() {
                values.push(Value::float(format!("{path}.{index}"), value));
            }
        }
        values.extend([
            Value::float("perf.particles_per_sec", snapshot.perf.particles_per_sec),
            Value::float("perf.lane_utilization", snapshot.perf.lane_utilization),
            Value::integer("perf.memory_bytes", snapshot.perf.memory_bytes),
            Value::integer32("config.particle_count", snapshot.config.particle_count),
            Value::integer32("config.target_rate", snapshot.config.target_rate),
        ]);
        Self {
            source: Source::Simulation,
            meta: snapshot.meta.clone(),
            tick: snapshot.tick,
            values,
        }
    }

    fn particle(frame: &ParticleFrame, selected: usize) -> Option<Self> {
        let row = frame.rows.get(selected)?;
        Some(Self {
            source: Source::Particle(row.index),
            meta: frame.meta.clone(),
            tick: frame.tick,
            values: ParticleField::ALL
                .into_iter()
                .map(|field| {
                    // ParticleRow is f64 even for logical IDs: report its actual
                    // contract representation instead of silently converting it.
                    Value::float(format!("particles.{}", field.name()), row.get(field))
                })
                .collect(),
        })
    }

    fn comparable(&self, previous: &Self) -> bool {
        self.source == previous.source
            && self.meta.provenance.producer == previous.meta.provenance.producer
            && self.meta.provenance.run_id.as_ref().is_some_and(|run| {
                !run.is_empty() && previous.meta.provenance.run_id.as_ref() == Some(run)
            })
            && self.meta.sequence > previous.meta.sequence
    }
}

#[derive(Default)]
pub struct Inspector {
    pub open: bool,
    pub particle: bool,
    pub selected: usize,
    pub detail_scroll: u16,
    detail_max: Cell<u16>,
    viewport: widgets::Viewport,
    capture: Option<Capture>,
    previous: Option<Capture>,
}

impl Inspector {
    pub fn refresh(
        &mut self,
        snapshot: Option<&SimSnapshot>,
        particles: Option<&ParticleFrame>,
        selected: usize,
    ) {
        let next = if self.particle {
            particles.and_then(|frame| Capture::particle(frame, selected))
        } else {
            snapshot.map(Capture::simulation)
        };
        self.previous = self
            .capture
            .take()
            .filter(|previous| next.as_ref().is_some_and(|next| next.comparable(previous)));
        self.capture = next;
        self.selected = self.selected.min(self.len().saturating_sub(1));
        self.detail_scroll = 0;
    }

    pub fn len(&self) -> usize {
        self.capture
            .as_ref()
            .map_or(0, |capture| capture.values.len())
    }

    pub fn navigate(&mut self, delta: isize) {
        self.selected = (self.selected as isize)
            .saturating_add(delta)
            .clamp(0, self.len().saturating_sub(1) as isize) as usize;
        self.detail_scroll = 0;
    }

    fn delta(&self) -> Option<BitPattern> {
        let capture = self.capture.as_ref()?;
        let before = self.previous.as_ref()?;
        let current = capture.values.get(self.selected)?;
        let previous = before
            .values
            .iter()
            .find(|value| value.path == current.path)?;
        // A changed field source is not a continuation of the earlier sample.
        if capture.meta.field(&current.path) != before.meta.field(&current.path) {
            return None;
        }
        current.bits.changes_since(&previous.bits)
    }

    pub fn scroll_detail(&mut self, delta: i16) {
        self.detail_scroll = self
            .detail_scroll
            .saturating_add_signed(delta)
            .min(self.detail_max.get());
    }
}

fn details(inspector: &Inspector, capture: &Capture, value: &Value) -> Vec<Line<'static>> {
    let provenance = capture.meta.field(&value.path);
    let mut lines = vec![
        Line::styled(value.path.clone(), theme::title()),
        Line::styled(
            format!("{} / {}", provenance.origin, provenance.quality),
            avatars::origin(provenance.origin),
        ),
        widgets::kv(
            "decimal",
            Span::styled(value.decimal.clone(), theme::value()),
            11,
        ),
        widgets::kv(
            "hex",
            Span::styled(format!("0x{}", value.bits.hex()), theme::value()),
            11,
        ),
        Line::styled(
            if value.binary64.is_some() {
                "binary64 / IEEE-754".into()
            } else {
                format!("unsigned integer / {} bits", value.bits.width())
            },
            theme::dim(),
        ),
    ];
    if let Some(binary64) = value.binary64 {
        lines.push(Line::raw(format!(
            "sign {}  exponent {:011b} ({})",
            binary64.sign(),
            binary64.exponent(),
            binary64.exponent()
        )));
        lines.push(Line::raw(format!(
            "fraction {:013x}  {}",
            binary64.fraction(),
            binary64.class()
        )));
    }
    lines.push(Line::styled("API payload bits, MSB first:", theme::title()));
    let binary = value.bits.binary();
    let delta = inspector.delta().map(|delta| delta.binary());
    for (row, group) in binary.as_bytes().chunks(16).enumerate() {
        let high = usize::from(value.bits.width()) - 1 - row * 16;
        lines.push(Line::raw(format!(
            "{:02}..{:02}  {}",
            high,
            high + 1 - group.len(),
            std::str::from_utf8(group).expect("bits")
        )));
        if let Some(delta) = &delta {
            let markers: String = delta[row * 16..row * 16 + group.len()]
                .chars()
                .map(|c| if c == '1' { '^' } else { ' ' })
                .collect();
            lines.push(Line::styled(
                format!("        {markers}"),
                avatars::changed_bit(),
            ));
        }
    }
    if delta.is_none() {
        lines.push(Line::styled(
            "delta unavailable: need a later sample of the same run/field",
            theme::dim(),
        ));
    }
    let bytes = |bytes: Vec<u8>| {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    lines.push(Line::raw(format!(
        "LE bytes   {}",
        bytes(value.bits.le_bytes().to_vec())
    )));
    lines.push(Line::raw(format!(
        "BE bytes   {}",
        bytes(value.bits.le_bytes().iter().copied().rev().collect())
    )));
    lines.push(Line::styled("Source", theme::title()));
    lines.push(widgets::kv("producer", provenance.producer.clone(), 11));
    lines.push(widgets::kv(
        "version",
        provenance.producer_version.clone(),
        11,
    ));
    lines.push(widgets::kv(
        "model",
        provenance
            .model
            .as_deref()
            .unwrap_or("unspecified")
            .to_owned(),
        11,
    ));
    let unit = capture
        .meta
        .fields
        .iter()
        .filter(|field| {
            value.path == field.path
                || value
                    .path
                    .strip_prefix(&field.path)
                    .is_some_and(|tail| tail.starts_with('.'))
        })
        .max_by_key(|field| field.path.len())
        .map_or("unspecified", |field| field.unit.as_str());
    lines.push(widgets::kv("unit", unit.to_owned(), 11));
    lines.push(widgets::kv(
        "seed",
        provenance
            .seed
            .map_or_else(|| "unspecified".into(), |seed| format!("0x{seed:x}")),
        11,
    ));
    lines.push(widgets::kv(
        "lineage",
        if provenance.lineage.is_empty() {
            "unreported".into()
        } else {
            provenance.lineage.join(" -> ")
        },
        11,
    ));
    lines.push(widgets::kv(
        "validation",
        capture.meta.validation.clone(),
        11,
    ));
    lines.push(Line::styled(
        "Register capture: unavailable; no collector connected.",
        theme::dim(),
    ));
    lines.push(Line::styled(
        "Payload bits do not establish hardware register activity.",
        theme::dim(),
    ));
    lines
}

/// Deterministic cell wrapping also gives the scrollbar an exact content
/// length without relying on Ratatui's unstable rendered-line-info API.
fn wrap_details(lines: Vec<Line<'static>>, width: u16) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let mut wrapped = Vec::new();
    for line in lines {
        let mut spans = Vec::new();
        let mut used = 0;
        for span in line.spans {
            let mut text = String::new();
            for ch in span.content.chars().filter(|ch| !ch.is_control()) {
                let mut cells = Span::raw(ch.to_string()).width();
                let ch = if cells > usize::from(width) {
                    cells = 1;
                    '?'
                } else {
                    ch
                };
                if used + cells > usize::from(width) {
                    if !text.is_empty() {
                        spans.push(Span::styled(std::mem::take(&mut text), span.style));
                    }
                    wrapped.push(Line::from(std::mem::take(&mut spans)).style(line.style));
                    used = 0;
                }
                text.push(ch);
                used += cells;
            }
            if !text.is_empty() {
                spans.push(Span::styled(text, span.style));
            }
        }
        wrapped.push(Line::from(spans).style(line.style));
    }
    wrapped
}

pub fn render(
    inspector: &Inspector,
    frame: &mut Frame,
    area: Rect,
    mouse: Option<(u16, u16)>,
    hits: &mut HitMap,
) {
    // All clicks outside/inside the overlay are consumed, never sent through
    // to simulation controls underneath it.
    hits.push(area, Action::CloseOverlay);
    let popup = widgets::centered(area, 112, 40);
    frame.render_widget(Clear, popup);
    let block = panel("Inspect · frozen", true);
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    hits.push(popup, Action::Noop);
    let [metadata, content, keys] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(2),
    ])
    .areas(inner);
    let Some(capture) = &inspector.capture else {
        frame.render_widget(Paragraph::new(if inspector.particle {
            "No selected particle capture. Open Particles, obtain a completed frame, then press i."
        } else { "No simulation capture. Create a session, then press Enter to inspect it." }).wrap(Wrap { trim: false }), content);
        render_controls(frame, keys, mouse, false, hits);
        return;
    };
    let source = match capture.source {
        Source::Simulation => "simulation".into(),
        Source::Particle(index) => format!("particle {index}"),
    };
    frame.render_widget(
        Paragraph::new(vec![
            Line::styled(
                format!(
                    "FROZEN  {}  tick {}",
                    widgets::fixed(&source, 14, false),
                    capture.tick,
                ),
                theme::title(),
            ),
            Line::raw(format!(
                "Seq {}  ·  Schema {}  ·  Run {}",
                capture.meta.sequence,
                capture.meta.schema_version,
                capture
                    .meta
                    .provenance
                    .run_id
                    .as_deref()
                    .unwrap_or("unreported; deltas disabled")
            )),
            Line::styled(
                "Refresh samples once. The simulation keeps running.",
                theme::dim(),
            ),
        ]),
        metadata,
    );
    let [list, detail] = if content.width >= 64 {
        let list_width = if content.width >= 100 { 34 } else { 25 };
        Layout::horizontal([Constraint::Length(list_width), Constraint::Min(0)]).areas(content)
    } else {
        Layout::vertical([Constraint::Length(7), Constraint::Min(0)]).areas(content)
    };
    let list_block = panel("Fields", true);
    let list_inner = list_block.inner(list);
    frame.render_widget(list_block, list);
    let [heading, rule, rows] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(list_inner);
    let field_width = usize::from(heading.width.saturating_sub(8));
    let divider = heading.x + field_width as u16;
    let labels = Line::from(vec![
        Span::styled(widgets::fixed("Field", field_width, false), theme::title()),
        crate::views::table_rules::column(Style::default(), false),
        Span::styled(" Source", theme::title()),
    ]);
    frame.render_widget(Paragraph::new(labels), heading);
    crate::views::table_rules::header_rule(
        frame,
        Rect::new(list.x, rule.y, list.width, rule.height),
        [divider],
    );
    let height = usize::from(rows.height);
    let range = inspector
        .viewport
        .range(inspector.selected, capture.values.len(), height);
    let offset = range.start;
    let lines: Vec<_> = capture
        .values
        .iter()
        .enumerate()
        .skip(offset)
        .take(height)
        .map(|(index, value)| {
            let provenance = capture.meta.field(&value.path);
            let row = Rect::new(rows.x, rows.y + (index - offset) as u16, rows.width, 1);
            let selected = index == inspector.selected;
            let hovered = widgets::hovered(mouse, row);
            let style = avatars::row(selected, hovered);
            hits.push(row, Action::InspectSelect(index));
            Line::from(vec![
                Span::raw(widgets::fixed(&value.path, field_width, false)),
                crate::views::table_rules::column(style, selected || hovered),
                Span::styled(
                    format!(" {}", provenance.origin),
                    avatars::origin(provenance.origin),
                ),
            ])
            .style(style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), rows);
    widgets::scrollbar(
        frame,
        crate::views::table_rules::scroll_area(list, rows),
        capture.values.len(),
        offset,
        height,
    );
    let detail_block = panel("Value & source", false);
    let detail_inner = detail_block.inner(detail);
    frame.render_widget(detail_block, detail);
    if let Some(value) = capture.values.get(inspector.selected) {
        let lines = wrap_details(details(inspector, capture, value), detail_inner.width);
        let max = lines
            .len()
            .saturating_sub(usize::from(detail_inner.height))
            .min(usize::from(u16::MAX)) as u16;
        inspector.detail_max.set(max);
        let offset = inspector.detail_scroll.min(max);
        widgets::scrollbar(
            frame,
            detail,
            lines.len(),
            usize::from(offset),
            usize::from(detail_inner.height),
        );
        frame.render_widget(
            Paragraph::new(lines)
                .scroll((offset, 0))
                .style(theme::base()),
            detail_inner,
        );
    }
    render_controls(frame, keys, mouse, inspector.detail_max.get() > 0, hits);
}

fn render_controls(
    frame: &mut Frame,
    area: Rect,
    mouse: Option<(u16, u16)>,
    can_scroll: bool,
    hits: &mut HitMap,
) {
    let [buttons, legend] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    widgets::button_row(
        frame,
        buttons,
        &[
            Button::new("Close", Action::CloseOverlay).key("Esc"),
            Button::new("Refresh", Action::InspectRefresh).key("Enter"),
            Button::new("Source", Action::InspectSource).key("p"),
            Button::new("Detail ↑", Action::InspectScroll(-1))
                .key("[")
                .enabled(can_scroll),
            Button::new("Detail ↓", Action::InspectScroll(1))
                .key("]")
                .enabled(can_scroll),
        ],
        mouse,
        hits,
    );
    frame.render_widget(
        Paragraph::new(Line::styled(
            "? = unobserved bit  ^ = changed known bit",
            theme::dim(),
        )),
        legend,
    );
}

#[cfg(test)]
mod tests {
    use light_contracts::Provenance;

    use super::*;
    use light_contracts::{SimClient, SimCommand, SimConfig};
    use light_mock::MockClient;
    use ratatui::{Terminal, backend::TestBackend};

    fn snapshot() -> SimSnapshot {
        let client = MockClient::with_session(1, SimConfig::default());
        client.snapshot().unwrap()
    }

    #[test]
    fn capture_stays_frozen_and_preserves_integer_seed() {
        let mut snapshot = snapshot();
        snapshot.config.seed = u64::MAX;
        let mut inspector = Inspector::default();
        inspector.refresh(Some(&snapshot), None, 0);
        snapshot.tick = 999;
        assert_eq!(inspector.capture.as_ref().unwrap().tick, 0);
        let seed = &inspector.capture.as_ref().unwrap().values[3];
        assert_eq!(seed.bits.hex(), "ffffffffffffffff");
        assert!(seed.binary64.is_none());
        let count = inspector
            .capture
            .as_ref()
            .unwrap()
            .values
            .iter()
            .find(|value| value.path == "config.particle_count")
            .unwrap();
        assert_eq!(count.bits.width(), 32);
        assert_eq!(count.bits.hex(), "00001000");
    }

    #[test]
    fn changes_require_same_run_source_and_a_later_sequence() {
        let mut a = Capture::simulation(&snapshot());
        a.meta.provenance.run_id = Some("run-a".into());
        let mut b = a.clone();
        b.meta.sequence += 1;
        assert!(b.comparable(&a));
        assert!(!a.comparable(&a));
        b.meta.provenance.run_id = Some("run-b".into());
        assert!(!b.comparable(&a));
        b.meta.provenance.run_id = None;
        a.meta.provenance.run_id = None;
        assert!(!b.comparable(&a));
        b.meta.provenance.run_id = Some("run-a".into());
        a.meta.provenance.run_id = Some("run-a".into());
        b.source = Source::Particle(4);
        assert!(!b.comparable(&a));
    }

    #[test]
    fn particle_capture_reports_actual_contract_bits_and_field_provenance() {
        let client = MockClient::with_session(1, SimConfig::default());
        let frame = client.particles(&Default::default()).unwrap();
        let capture = Capture::particle(&frame, 0).unwrap();
        for field in ParticleField::ALL {
            assert_eq!(
                capture.values[field.index()].bits,
                BitPattern::from_f64(frame.rows[0].get(field))
            );
        }
        assert!(Capture::particle(&frame, usize::MAX).is_none());
    }

    #[test]
    fn inspector_renders_small_sizes_and_consumes_clicks() {
        let mut inspector = Inspector::default();
        inspector.refresh(Some(&snapshot()), None, 0);
        for (width, height) in [(160, 48), (100, 30), (40, 12), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut hits = HitMap::default();
            terminal
                .draw(|frame| render(&inspector, frame, frame.area(), None, &mut hits))
                .unwrap();
            assert!(hits.at(0, 0).is_some());
        }
    }

    #[test]
    fn inspector_rows_and_controls_follow_the_pointer() {
        let mut inspector = Inspector::default();
        inspector.refresh(Some(&snapshot()), None, 0);
        let mut terminal = Terminal::new(TestBackend::new(112, 40)).unwrap();
        let mut hits = HitMap::default();
        terminal
            .draw(|frame| render(&inspector, frame, frame.area(), None, &mut hits))
            .unwrap();
        let before = terminal.backend().buffer().clone();

        for action in [
            Action::InspectSelect(inspector.selected),
            Action::InspectSelect(1),
            Action::InspectRefresh,
        ] {
            let position = (0..40)
                .flat_map(|y| (0..112).map(move |x| (x, y)))
                .find(|&(x, y)| hits.at(x, y) == Some(action))
                .unwrap();
            hits.clear();
            terminal
                .draw(|frame| render(&inspector, frame, frame.area(), Some(position), &mut hits))
                .unwrap();
            let after = terminal.backend().buffer();
            assert_eq!(before[position].symbol(), after[position].symbol());
            assert_ne!(
                before[position].style(),
                after[position].style(),
                "{action:?}"
            );
            assert_eq!(hits.at(position.0, position.1), Some(action));
        }
    }

    #[test]
    fn one_refresh_compares_exact_bits_in_the_same_field() {
        let mut client = MockClient::with_session(1, SimConfig::default());
        let mut inspector = Inspector::default();
        let mut a = client.snapshot().unwrap();
        a.meta.provenance.run_id = Some("fixture".into());
        inspector.refresh(Some(&a), None, 0);
        client.command(SimCommand::Step(1)).unwrap();
        let mut b = client.snapshot().unwrap();
        b.meta.provenance.run_id = Some("fixture".into());
        b.meta.sequence = a.meta.sequence + 1;
        inspector.refresh(Some(&b), None, 0);
        assert_eq!(inspector.delta().unwrap().hex(), "0000000000000001");
    }

    #[test]
    fn changed_field_provenance_invalidates_delta() {
        let mut a = snapshot();
        a.meta.provenance.run_id = Some("fixture".into());
        let mut b = a.clone();
        b.meta.sequence += 1;
        b.meta = b
            .meta
            .with_field("tick", "1", Provenance::live("different-source"));
        let mut inspector = Inspector::default();
        inspector.refresh(Some(&a), None, 0);
        inspector.refresh(Some(&b), None, 0);
        assert!(inspector.delta().is_none());
    }

    #[test]
    fn renderer_shows_exact_fields_and_can_reach_the_last_detail_line() {
        let mut inspector = Inspector::default();
        let snapshot = snapshot();
        inspector.refresh(Some(&snapshot), None, 0);
        inspector.selected = 2; // config.dt / f64
        let mut terminal = Terminal::new(TestBackend::new(112, 40)).unwrap();
        let mut hits = HitMap::default();
        terminal
            .draw(|frame| render(&inspector, frame, frame.area(), None, &mut hits))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("FROZEN"));
        assert!(text.contains("MOCK / synthetic"));
        assert!(text.contains("3f50624dd2f1a9fc"));
        assert!(text.contains("sign 0  exponent"));
        inspector.scroll_detail(i16::MAX);
        terminal
            .draw(|frame| render(&inspector, frame, frame.area(), None, &mut hits))
            .unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("hardware register activity"));
        assert!(inspector.detail_scroll < 100);
    }

    #[test]
    fn overlay_blocks_simulation_commands_and_uses_completed_values() {
        let mut app = crate::app::testing::mock_app(1);
        app.update(Action::CreateSession);
        app.update(Action::ToggleInspector);
        assert!(app.inspector.open);
        app.update(Action::Step(100));
        app.update(Action::DestroySession);
        assert_eq!(app.sim.snapshot.as_ref().unwrap().tick, 0);
        assert!(app.has_session());
        app.sim.snapshot.as_mut().unwrap().tick = 100;
        assert_eq!(app.inspector.capture.as_ref().unwrap().tick, 0);
        app.update(Action::InspectRefresh);
        assert_eq!(app.inspector.capture.as_ref().unwrap().tick, 100);
        app.update(Action::CloseOverlay);
        assert!(!app.inspector.open);
    }
}
