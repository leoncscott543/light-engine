use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use serde::{Serialize, Serializer};

#[derive(Serialize)]
struct Frame<'a> {
    columns: u16,
    rows: u16,
    editing_query: bool,
    cells: Vec<StyledCell<'a>>,
}

#[derive(Serialize)]
struct StyledCell<'a> {
    x: u16,
    y: u16,
    text: &'a str,
    fg: Option<Rgb>,
    bg: Option<Rgb>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    reverse: bool,
}

struct Rgb([u8; 3]);

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut output = *b"#000000";
        for (index, value) in self.0.into_iter().enumerate() {
            output[1 + 2 * index] = HEX[usize::from(value >> 4)];
            output[2 + 2 * index] = HEX[usize::from(value & 0x0f)];
        }
        let color = std::str::from_utf8(&output).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(color)
    }
}

const ANSI: [[u8; 3]; 16] = [
    [0, 0, 0],
    [205, 0, 0],
    [0, 205, 0],
    [205, 205, 0],
    [0, 0, 238],
    [205, 0, 205],
    [0, 205, 205],
    [229, 229, 229],
    [127, 127, 127],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [92, 92, 255],
    [255, 0, 255],
    [0, 255, 255],
    [255, 255, 255],
];

fn indexed_color(index: u8) -> [u8; 3] {
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        0..=15 => ANSI[usize::from(index)],
        16..=231 => {
            let value = usize::from(index - 16);
            [CUBE[value / 36], CUBE[(value / 6) % 6], CUBE[value % 6]]
        }
        232..=255 => [8 + 10 * (index - 232); 3],
    }
}

fn rgb(color: Color) -> Option<Rgb> {
    let index = match color {
        Color::Reset => return None,
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
        Color::Rgb(r, g, b) => return Some(Rgb([r, g, b])),
        Color::Indexed(index) => index,
    };
    Some(Rgb(indexed_color(index)))
}

pub fn encode(buffer: &Buffer, editing_query: bool) -> serde_json::Result<Vec<u8>> {
    let area = buffer.area;
    let width = usize::from(area.width);
    let cells = buffer
        .content
        .iter()
        .enumerate()
        .filter_map(|(index, cell)| {
            let modifier = cell.modifier;
            let text = if modifier.contains(Modifier::HIDDEN) {
                " "
            } else {
                cell.symbol()
            };
            let fg = rgb(cell.fg);
            let bg = rgb(cell.bg);
            if text == " " && fg.is_none() && bg.is_none() && modifier.is_empty() {
                return None;
            }
            Some(StyledCell {
                x: (index % width) as u16,
                y: (index / width) as u16,
                text,
                fg,
                bg,
                bold: modifier.contains(Modifier::BOLD),
                dim: modifier.contains(Modifier::DIM),
                italic: modifier.contains(Modifier::ITALIC),
                underline: modifier.contains(Modifier::UNDERLINED),
                reverse: modifier.contains(Modifier::REVERSED),
            })
        })
        .collect();

    serde_json::to_vec(&Frame {
        columns: area.width,
        rows: area.height,
        editing_query,
        cells,
    })
}
