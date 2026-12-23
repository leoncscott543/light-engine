use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph},
};

const CTA: &str = "Let there be light";
type Rgb = [u8; 3];
const VOID: Rgb = [5, 7, 10];
const ICE: Rgb = [216, 232, 240];
const CYAN: Rgb = [70, 215, 230];

pub(super) struct Optics {
    pub tilt: f64,
    pub reveal: f64,
    pub flash: f64,
    pub action_hover: bool,
    pub mono: bool,
}

fn mix(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    std::array::from_fn(|i| {
        let start = f64::from(a[i]);
        (start + (f64::from(b[i]) - start) * amount.clamp(0.0, 1.0)).round() as u8
    })
}

fn color([r, g, b]: Rgb) -> Color {
    Color::Rgb(r, g, b)
}

/// Illustrative eclipse in view coordinates. The sun passes behind an opaque
/// planet. The far ring arcs are drawn first and the near arcs cross the disk.
pub(super) struct Eclipse {
    sun_x: f64,
    sun_y: f64,
    slant: f64,
}

impl Eclipse {
    pub(super) fn new(reveal: f64, tilt: f64) -> Self {
        let t = reveal.clamp(0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        Self {
            sun_x: 0.06 + 1.63 * eased,
            sun_y: -0.10 - 0.35 * eased,
            slant: -0.26 + tilt * 0.018,
        }
    }

    fn shade(&self, x: f64, y: f64) -> Rgb {
        let planet = x.hypot(y);
        let sun = (x - self.sun_x).hypot(y - self.sun_y);
        let glow = 1.0 / (1.0 + (sun / 0.91).powi(6));
        let space = mix(VOID, [95, 40, 11], glow * 0.62);
        let solar_edge = (0.77 - sun).clamp(0.0, 0.06) / 0.06;
        let solar = mix(
            space,
            mix(
                [255, 151, 41],
                [255, 251, 212],
                (1.0 - sun / 0.9).max(0.0).sqrt(),
            ),
            solar_edge,
        );

        let ring_y = y - x * self.slant;
        let ring = x.hypot(ring_y / 0.29);
        let ring_strength = if (1.31..2.16).contains(&ring) && !(1.81..1.88).contains(&ring) {
            let grooves = 0.64 + 0.36 * (ring * 54.0).cos();
            let lighting = (0.42 + x * 0.11 + glow * 0.55).clamp(0.12, 1.0);
            grooves * lighting
        } else {
            0.0
        };
        let ring_color = mix([88, 75, 65], [233, 183, 117], glow);
        let rear = if ring_y < 0.0 {
            mix(solar, ring_color, ring_strength)
        } else {
            solar
        };
        let shadow = (1.0 - planet).clamp(0.0, 0.025) / 0.025;
        let rim = (1.0 - (1.0 - planet).abs() * 34.0).max(0.0);
        let light_side = (0.48 + x * 0.45 - y * 0.22).clamp(0.04, 1.0);
        let bands = 0.6 + 0.4 * (y * 18.0 + x * 1.4).cos();
        let disk = mix(
            [10, 12, 17],
            [157, 112, 66],
            rim * light_side * 0.78 + bands * light_side * 0.12,
        );
        let planet_layer = mix(rear, disk, shadow);
        if ring_y >= 0.0 {
            mix(planet_layer, ring_color, ring_strength)
        } else {
            planet_layer
        }
    }

    #[cfg(any(feature = "embedded", target_os = "ios"))]
    pub(super) fn paint_rgba(&self, width: u16, height: u16, pixels: &mut Vec<u8>) {
        pixels.clear();
        pixels.reserve(usize::from(width) * usize::from(height) * 4);
        let radius = (f64::from(width) / 6.4).min(f64::from(height) / 2.95);
        for py in 0..height {
            for px in 0..width {
                let x = (f64::from(px) + 0.5 - f64::from(width) * 0.46) / radius;
                let y = (f64::from(py) + 0.5 - f64::from(height) * 0.53) / radius;
                pixels.extend_from_slice(&self.shade(x, y));
                pixels.push(255);
            }
        }
    }
}

fn put(buf: &mut Buffer, x: i32, y: u16, c: char, s: Style) {
    if let Ok(x) = u16::try_from(x)
        && let Some(cell) = buf.cell_mut((x, y))
    {
        cell.set_char(c).set_style(s);
    }
}

pub(super) fn draw(frame: &mut Frame, optics: Optics) -> (Rect, Rect) {
    let area = frame.area();
    if area.is_empty() {
        return (Rect::default(), Rect::default());
    }
    if !optics.mono {
        frame.render_widget(Block::default().style(Style::new().bg(color(VOID))), area);
    }
    let art_h: u16 = if area.height >= 12 && area.width >= 8 {
        area.height.saturating_sub(7).clamp(5, 15)
    } else {
        0
    };
    let head = art_h + u16::from(art_h > 0);
    let total = (head + 4).min(area.height);
    let top = area.y.saturating_add(area.height.saturating_sub(total) / 2);
    let row = |dy: u16| {
        let y = top.saturating_add(dy).min(area.bottom().saturating_sub(1));
        Rect::new(area.x, y, area.width, 1)
    };
    let pick = |ink: Rgb| {
        if optics.mono {
            Style::default()
        } else {
            Style::new().fg(color(ink))
        }
    };

    let art_w = area.width.min(64);
    let art = Rect::new(area.x + (area.width - art_w) / 2, top, art_w, art_h);
    if art_h > 0 {
        let scene = Eclipse::new(optics.reveal, optics.tilt);
        let radius = (f64::from(art.width) / 6.4).min(f64::from(art.height) / 1.53);
        let buf = frame.buffer_mut();
        for y in 0..art.height {
            for x in 0..art.width {
                let u = (f64::from(x) + 0.5 - f64::from(art.width) * 0.46) / radius;
                let v = (f64::from(y) * 2.0 - f64::from(art.height) * 1.06) / radius;
                let upper = scene.shade(u, v + 0.5 / radius);
                let lower = scene.shade(u, v + 1.5 / radius);
                let (symbol, style) = if optics.mono {
                    let light = upper[0].max(lower[0]);
                    let symbol = match light {
                        180.. => '█',
                        85.. => '▓',
                        38.. => '░',
                        _ => ' ',
                    };
                    (symbol, Style::default())
                } else {
                    ('▀', Style::new().fg(color(upper)).bg(color(lower)))
                };
                put(buf, i32::from(art.x + x), art.y + y, symbol, style);
            }
        }
    }

    let bold = pick(mix([154, 165, 178], [255; 3], optics.reveal)).add_modifier(Modifier::BOLD);
    let hint = if area.width >= 30 {
        "← → tilt rings · Enter"
    } else {
        "<> Enter Esc"
    };
    frame.render_widget(
        Paragraph::new(hint)
            .style(pick([133, 140, 152]))
            .alignment(Alignment::Center),
        row(head + 3),
    );
    frame.render_widget(
        Paragraph::new("LIGHT ENGINE")
            .style(bold)
            .alignment(Alignment::Center),
        row(head),
    );

    let line = row(head + 2);
    let label = if line.width >= CTA.len() as u16 {
        CTA
    } else {
        "Enter"
    };
    let w = (label.len() as u16 + 4).min(line.width);
    let cta = Rect::new(line.x + (line.width - w) / 2, line.y, w, 1);
    let style = if optics.mono {
        let base = Style::new().add_modifier(Modifier::REVERSED);
        if optics.action_hover {
            base.add_modifier(Modifier::UNDERLINED)
        } else {
            base
        }
    } else {
        let fill = if optics.action_hover {
            mix(ICE, CYAN, 0.24 + optics.flash * 0.22)
        } else {
            [255; 3]
        };
        Style::new()
            .fg(Color::Black)
            .bg(color(fill))
            .add_modifier(Modifier::BOLD)
    };
    frame.render_widget(
        Paragraph::new(label)
            .style(style)
            .alignment(Alignment::Center),
        cta,
    );
    if optics.action_hover && !optics.mono && cta.width >= label.len() as u16 + 4 {
        let buf = frame.buffer_mut();
        put(buf, i32::from(cta.x), cta.y, '▏', pick([23, 110, 129]));
        put(
            buf,
            i32::from(cta.right() - 1),
            cta.y,
            '▕',
            pick([108, 74, 161]),
        );
    }
    (cta, art)
}
