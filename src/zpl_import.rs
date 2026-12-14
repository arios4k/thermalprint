//! Open ZPL label files, as Shopify, eBay, ShipStation, UPS, and FedEx can save them, and draw
//! them as images so they join the import queue like a PDF page. Each `^XA … ^XZ` block is one
//! label. Text, boxes, circles, lines, stored and inline graphics, and the barcodes carriers
//! use (Code 128, Code 39, Code 93, EAN, UPC, Interleaved 2 of 5, Codabar, QR, Data Matrix,
//! PDF417, Aztec, and MaxiCode) are drawn; a barcode type that cannot be drawn stops the
//! import with its name, so a label is never printed with a code missing.
use anyhow::{Context, Result, bail};
use image::{Rgb, RgbImage};
use std::collections::HashMap;

/// The largest ZPL file read.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// The largest label drawn, in dots on each side.
const MAX_DOTS: u32 = 12_000;

/// Whether a file looks like ZPL: it has a `^XA` that starts a label.
pub fn looks_like_zpl(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(64 * 1024)];
    head.windows(3).any(|w| w.eq_ignore_ascii_case(b"^XA"))
}

/// Whether a path should be read as ZPL: a `.zpl` file, or a `.prn` or `.txt` file whose
/// content is ZPL.
pub fn is_zpl_path(path: &std::path::Path) -> bool {
    let Some(extension) = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
    else {
        return false;
    };
    match extension.as_str() {
        "zpl" => true,
        "prn" | "txt" => std::fs::read(path).is_ok_and(|bytes| looks_like_zpl(&bytes)),
        _ => false,
    }
}

/// One drawn label.
#[derive(Debug)]
pub struct Label {
    pub image: RgbImage,
    pub width_mm: f32,
    pub height_mm: f32,
    /// How many labels the file holds.
    pub count: usize,
}

/// The text of every field (`^FD`, `^FV`) in a ZPL file, in file order. Line breaks inside a
/// field block (`\&`) start a new line.
pub fn field_text(bytes: &[u8]) -> Vec<String> {
    tokenize(bytes)
        .iter()
        .filter(|command| command.name == "FD" || command.name == "FV")
        .flat_map(|command| {
            text(&command.data)
                .split("\\&")
                .map(|line| line.trim().to_owned())
                .collect::<Vec<_>>()
        })
        .filter(|line| !line.is_empty())
        .collect()
}

/// Draw label `index` (from 0) of a ZPL file.
pub fn render(bytes: &[u8], index: usize) -> Result<Label> {
    let commands = tokenize(bytes);
    let labels = split_labels(&commands);
    if labels.is_empty() {
        bail!("{}", crate::i18n::tr("The ZPL file has no labels"));
    }
    let Some(label) = labels.get(index) else {
        bail!("{}", crate::i18n::tr("Page is outside the document"));
    };
    // Graphics stored with ~DG or ~DY before a label can be used by any later label.
    let mut store = HashMap::new();
    for earlier in &labels[..index] {
        collect_graphics(earlier, &mut store);
    }
    let dots_per_mm = resolution(label);
    let mut renderer = Renderer::new(dots_per_mm, store);
    for command in label.iter() {
        renderer.command(command)?;
    }
    renderer.finish_field()?;
    let image = renderer.into_image();
    Ok(Label {
        width_mm: image.width() as f32 / dots_per_mm,
        height_mm: image.height() as f32 / dots_per_mm,
        image,
        count: labels.len(),
    })
}

/// A command: its prefix (`^` or `~`), its name in upper case, and its parameter text.
#[derive(Clone, Debug, PartialEq)]
struct Command {
    prefix: u8,
    name: String,
    data: Vec<u8>,
}

impl Command {
    fn params(&self) -> Vec<String> {
        text(&self.data)
            .split(',')
            .map(|p| p.trim().to_owned())
            .collect()
    }
}

/// Field data as text: UTF-8 when it is valid UTF-8, otherwise each byte as Latin-1.
fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Split the file into commands. `^FD` and `^FV` data runs to the next `^FS` (or any `^`),
/// and binary graphic data runs for exactly its byte count.
fn tokenize(bytes: &[u8]) -> Vec<Command> {
    let mut commands = Vec::new();
    let mut i = 0;
    let is_prefix = |b: u8| b == b'^' || b == b'~';
    while i < bytes.len() {
        if !is_prefix(bytes[i]) {
            i += 1;
            continue;
        }
        let prefix = bytes[i];
        i += 1;
        if i >= bytes.len() {
            break;
        }
        // ^A takes the font name as part of the command: ^A0, ^AB, ^A@.
        let first = bytes[i].to_ascii_uppercase();
        let name_len = if first == b'A' && prefix == b'^' {
            1
        } else {
            2
        };
        let end = (i + name_len).min(bytes.len());
        let name: String = bytes[i..end]
            .iter()
            .map(|b| b.to_ascii_uppercase() as char)
            .collect();
        i = end;
        let start = i;
        let binary = (name == "GF" || name == "DY" || name == "DG") && {
            let head = text(&bytes[start..bytes.len().min(start + 64)]);
            let format = head
                .split(',')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_uppercase();
            (name == "GF" && format == "B")
                || (name == "DY"
                    && head
                        .split(',')
                        .nth(1)
                        .is_some_and(|f| f.trim().eq_ignore_ascii_case("B")))
        };
        if binary {
            // Parameters, then exactly the byte count given.
            let (count_index, params_before_data) = if name == "GF" { (1, 4) } else { (3, 5) };
            let mut commas = 0;
            let mut j = start;
            while j < bytes.len() && commas < params_before_data {
                if bytes[j] == b',' {
                    commas += 1;
                }
                j += 1;
            }
            let params = text(&bytes[start..j]);
            let count: usize = params
                .split(',')
                .nth(count_index)
                .and_then(|c| c.trim().parse().ok())
                .unwrap_or(0);
            let data_end = (j + count).min(bytes.len());
            commands.push(Command {
                prefix,
                name,
                data: bytes[start..data_end].to_vec(),
            });
            i = data_end;
            continue;
        }
        let stop = if name == "FD" || name == "FV" {
            // Field data may hold ~ characters; it ends at the next ^.
            bytes[start..]
                .iter()
                .position(|&b| b == b'^')
                .map_or(bytes.len(), |p| start + p)
        } else {
            bytes[start..]
                .iter()
                .position(|&b| is_prefix(b))
                .map_or(bytes.len(), |p| start + p)
        };
        let mut data = bytes[start..stop].to_vec();
        if name != "FD" && name != "FV" {
            // Line breaks between commands are not part of their parameters.
            data.retain(|b| *b != b'\r' && *b != b'\n');
        }
        commands.push(Command { prefix, name, data });
        i = stop;
    }
    commands
}

/// The commands of each label, from `^XA` to `^XZ`. Downloads outside labels (~DG, ~DY) are
/// kept with the next label so its graphics are known.
fn split_labels(commands: &[Command]) -> Vec<Vec<Command>> {
    let mut labels = Vec::new();
    let mut pending: Vec<Command> = Vec::new();
    let mut current: Option<Vec<Command>> = None;
    for command in commands {
        match (command.prefix, command.name.as_str()) {
            (b'^', "XA") => {
                let mut label = std::mem::take(&mut pending);
                label.retain(|c| c.name == "DG" || c.name == "DY");
                current = Some(label);
            }
            (b'^', "XZ") => {
                if let Some(label) = current.take()
                    && label.iter().any(draws)
                {
                    labels.push(label);
                }
            }
            _ => match &mut current {
                Some(label) => label.push(command.clone()),
                None => pending.push(command.clone()),
            },
        }
    }
    if let Some(label) = current
        && label.iter().any(draws)
    {
        labels.push(label);
    }
    labels
}

/// Whether a command puts anything on the label.
fn draws(command: &Command) -> bool {
    matches!(
        command.name.as_str(),
        "FD" | "FV" | "GB" | "GC" | "GE" | "GD" | "GF" | "XG" | "IM" | "IL" | "SN"
    )
}

fn collect_graphics(label: &[Command], store: &mut HashMap<String, Bitmap>) {
    for command in label {
        if let Ok(Some((name, bitmap))) = download(command) {
            store.insert(name, bitmap);
        }
    }
}

/// The printer resolution the file was written for, in dots per millimeter. ZPL has no
/// resolution of its own, so it is judged from the label width and the furthest position:
/// a 4 × 6 in label is 812 × 1218 dots at 203 dpi and 1200 × 1800 at 300 dpi.
fn resolution(label: &[Command]) -> f32 {
    let mut width = 0u32;
    let mut length = 0u32;
    let mut furthest = (0u32, 0u32);
    for command in label {
        let params = command.params();
        let number = |i: usize| {
            params
                .get(i)
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0)
        };
        match command.name.as_str() {
            "PW" => width = number(0),
            "LL" => length = number(0),
            "FO" | "FT" => furthest = (furthest.0.max(number(0)), furthest.1.max(number(1))),
            _ => {}
        }
    }
    let across = width.max(furthest.0);
    let along = length.max(furthest.1);
    if across <= 880 && along <= 1700 {
        8.
    } else if across <= 1300 && along <= 2500 {
        12.
    } else {
        24.
    }
}

/// A black and white picture, `true` for black.
#[derive(Clone, Debug, PartialEq)]
struct Bitmap {
    width: u32,
    height: u32,
    dots: Vec<bool>,
}

impl Bitmap {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            dots: vec![false; width as usize * height as usize],
        }
    }
    fn get(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.height && self.dots[(y * self.width + x) as usize]
    }
    fn set(&mut self, x: i64, y: i64) {
        if x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height {
            self.dots[(y as u32 * self.width + x as u32) as usize] = true;
        }
    }
    fn fill(&mut self, x: i64, y: i64, w: i64, h: i64) {
        for yy in y.max(0)..(y + h).min(self.height as i64) {
            for xx in x.max(0)..(x + w).min(self.width as i64) {
                self.dots[(yy as u32 * self.width + xx as u32) as usize] = true;
            }
        }
    }
    /// Turned for a field orientation: N normal, R 90° clockwise, I 180°, B 270°.
    fn rotated(&self, orientation: char) -> Bitmap {
        let (w, h) = (self.width, self.height);
        let mut out = match orientation {
            'R' | 'B' => Bitmap::new(h, w),
            _ => Bitmap::new(w, h),
        };
        for y in 0..h {
            for x in 0..w {
                if !self.get(x, y) {
                    continue;
                }
                let (nx, ny) = match orientation {
                    'R' => (h - 1 - y, x),
                    'I' => (w - 1 - x, h - 1 - y),
                    'B' => (y, w - 1 - x),
                    _ => (x, y),
                };
                out.set(nx as i64, ny as i64);
            }
        }
        out
    }
}

/// Where a point of an upright field lands once the field is turned.
fn rotate_point(x: i64, y: i64, w: i64, h: i64, orientation: char) -> (i64, i64) {
    match orientation {
        'R' => (h - y, x),
        'I' => (w - x, h - y),
        'B' => (y, w - x),
        _ => (x, y),
    }
}

#[derive(Clone, Copy, Debug)]
struct Font {
    name: char,
    orientation: Option<char>,
    height: u32,
    width: u32,
}

#[derive(Clone, Debug)]
struct Block {
    width: u32,
    lines: u32,
    spacing: i32,
    justify: char,
}

#[derive(Clone, Debug)]
enum Barcode {
    Code128 {
        mode: char,
    },
    Code39,
    Code93,
    Ean13,
    Ean8,
    UpcA,
    Interleaved,
    Codabar {
        start: char,
        stop: char,
    },
    Qr {
        magnification: u32,
    },
    DataMatrix {
        module: u32,
    },
    Pdf417 {
        row_height: u32,
        security: u32,
        columns: u32,
        rows: u32,
    },
    Aztec {
        magnification: u32,
    },
    MaxiCode {
        mode: u8,
    },
}

#[derive(Clone, Debug)]
struct BarcodeField {
    kind: Barcode,
    orientation: Option<char>,
    height: Option<u32>,
    interpretation: bool,
    above: bool,
}

#[derive(Clone, Debug)]
enum Graphic {
    Box {
        w: u32,
        h: u32,
        t: u32,
        white: bool,
        rounding: u32,
    },
    Circle {
        d: u32,
        t: u32,
        white: bool,
    },
    Ellipse {
        w: u32,
        h: u32,
        t: u32,
        white: bool,
    },
    Diagonal {
        w: u32,
        h: u32,
        t: u32,
        white: bool,
        right_leaning: bool,
    },
    Picture(Bitmap),
}

/// The field being built between ^FO/^FT and ^FS.
#[derive(Default)]
struct Field {
    origin: Option<(i64, i64, bool)>,
    font: Option<Font>,
    block: Option<Block>,
    reverse: bool,
    hex: Option<u8>,
    data: Option<Vec<u8>>,
    barcode: Option<BarcodeField>,
    graphic: Option<Graphic>,
}

struct Renderer {
    dots_per_mm: f32,
    canvas: Bitmap,
    used: (u32, u32),
    width: Option<u32>,
    length: Option<u32>,
    home: (i64, i64),
    font: Font,
    orientation: char,
    module: u32,
    ratio: f32,
    bar_height: u32,
    reverse_all: bool,
    invert: bool,
    mirror: bool,
    field: Field,
    store: HashMap<String, Bitmap>,
}

impl Renderer {
    fn new(dots_per_mm: f32, store: HashMap<String, Bitmap>) -> Self {
        let side = (MAX_DOTS as f32).min(dots_per_mm * 400.) as u32;
        Self {
            dots_per_mm,
            canvas: Bitmap::new(side, side),
            used: (0, 0),
            width: None,
            length: None,
            home: (0, 0),
            font: Font {
                name: 'A',
                orientation: None,
                height: 9,
                width: 5,
            },
            orientation: 'N',
            module: 2,
            ratio: 3.,
            bar_height: 10,
            reverse_all: false,
            invert: false,
            mirror: false,
            field: Field::default(),
            store,
        }
    }

    fn command(&mut self, command: &Command) -> Result<()> {
        let params = command.params();
        let param = |i: usize| params.get(i).map(String::as_str).unwrap_or_default();
        let number = |i: usize| param(i).parse::<i64>().ok();
        let letter = |i: usize| param(i).chars().next().map(|c| c.to_ascii_uppercase());
        match command.name.as_str() {
            "FO" | "FT" => {
                if self.field.origin.is_some() && self.field_has_content() {
                    self.finish_field()?;
                }
                let typeset = command.name == "FT";
                self.field.origin = Some((
                    number(0).unwrap_or(0) + self.home.0,
                    number(1).unwrap_or(0) + self.home.1,
                    typeset,
                ));
            }
            "FS" => self.finish_field()?,
            "FD" | "FV" => self.field.data = Some(command.data.clone()),
            "SN" => self.field.data = Some(param(0).as_bytes().to_vec()),
            "FH" => {
                self.field.hex = Some(param(0).bytes().next().unwrap_or(b'_'));
            }
            "FR" => self.field.reverse = true,
            "FB" => {
                self.field.block = Some(Block {
                    width: number(0).unwrap_or(0).max(0) as u32,
                    lines: number(1).unwrap_or(1).clamp(1, 9999) as u32,
                    spacing: number(2).unwrap_or(0) as i32,
                    justify: letter(3).unwrap_or('L'),
                })
            }
            "TB" => {
                let height = number(2).unwrap_or(0).max(0) as u32;
                let font = self.field.font.unwrap_or(self.font);
                self.field.block = Some(Block {
                    width: number(1).unwrap_or(0).max(0) as u32,
                    lines: (height / font.height.max(1)).max(1),
                    spacing: 0,
                    justify: 'L',
                });
            }
            "A" => {
                let mut chars = text(&command.data).chars().collect::<Vec<_>>().into_iter();
                let name = chars.next().map(|c| c.to_ascii_uppercase()).unwrap_or('0');
                let rest: String = chars.collect();
                let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
                let orientation = parts
                    .first()
                    .and_then(|p| p.chars().next())
                    .map(|c| c.to_ascii_uppercase());
                let height = parts.get(1).and_then(|p| p.parse::<u32>().ok());
                let width = parts.get(2).and_then(|p| p.parse::<u32>().ok());
                let base = self.font;
                self.field.font = Some(sized_font(
                    name,
                    orientation.filter(|o| "NRIB".contains(*o)),
                    height,
                    width,
                    base,
                ));
            }
            "CF" => {
                let name = letter(0).unwrap_or(self.font.name);
                let height = number(1).filter(|h| *h > 0).map(|h| h as u32);
                let width = number(2).filter(|w| *w > 0).map(|w| w as u32);
                self.font = sized_font(name, None, height, width, self.font);
            }
            "FW" => {
                if let Some(o) = letter(0).filter(|o| "NRIB".contains(*o)) {
                    self.orientation = o;
                }
            }
            "BY" => {
                if let Some(module) = number(0).filter(|m| *m > 0) {
                    self.module = module.clamp(1, 10) as u32;
                }
                if let Some(ratio) = param(1).parse::<f32>().ok().filter(|r| *r >= 2.) {
                    self.ratio = ratio.min(3.);
                }
                if let Some(height) = number(2).filter(|h| *h > 0) {
                    self.bar_height = height as u32;
                }
            }
            "LH" => self.home = (number(0).unwrap_or(0), number(1).unwrap_or(0)),
            "PW" => self.width = number(0).filter(|w| *w > 0).map(|w| w as u32),
            "LL" => self.length = number(0).filter(|l| *l > 0).map(|l| l as u32),
            "LR" => self.reverse_all = letter(0) == Some('Y'),
            "PO" => self.invert = letter(0) == Some('I'),
            "PM" => self.mirror = letter(0) == Some('Y'),
            "GB" => {
                let t = number(2).unwrap_or(1).max(1) as u32;
                self.field.graphic = Some(Graphic::Box {
                    w: (number(0).unwrap_or(0).max(0) as u32).max(t),
                    h: (number(1).unwrap_or(0).max(0) as u32).max(t),
                    t,
                    white: letter(3) == Some('W'),
                    rounding: number(4).unwrap_or(0).clamp(0, 8) as u32,
                });
            }
            "GC" => {
                let d = number(0).unwrap_or(3).max(3) as u32;
                self.field.graphic = Some(Graphic::Circle {
                    d,
                    t: number(1).unwrap_or(1).max(1) as u32,
                    white: letter(2) == Some('W'),
                });
            }
            "GE" => {
                let t = number(2).unwrap_or(1).max(1) as u32;
                self.field.graphic = Some(Graphic::Ellipse {
                    w: (number(0).unwrap_or(0).max(0) as u32).max(t),
                    h: (number(1).unwrap_or(0).max(0) as u32).max(t),
                    t,
                    white: letter(3) == Some('W'),
                });
            }
            "GD" => {
                let t = number(2).unwrap_or(1).max(1) as u32;
                let orientation = param(4);
                self.field.graphic = Some(Graphic::Diagonal {
                    w: (number(0).unwrap_or(0).max(0) as u32).max(t),
                    h: (number(1).unwrap_or(0).max(0) as u32).max(1),
                    t,
                    white: letter(3) == Some('W'),
                    right_leaning: !(orientation.eq_ignore_ascii_case("L") || orientation == "\\"),
                });
            }
            "GF" => {
                let bitmap = graphic_field(&command.data)?;
                self.field.graphic = Some(Graphic::Picture(bitmap));
            }
            "DG" | "DY" => {
                if let Some((name, bitmap)) = download(command)? {
                    self.store.insert(name, bitmap);
                }
            }
            "XG" | "IM" => {
                let name = graphic_name(param(0));
                let Some(bitmap) = self.store.get(&name).cloned() else {
                    bail!(
                        "{}",
                        crate::i18n::trf!(
                            "The ZPL file uses the graphic {name}, which it never stores",
                            name = name
                        )
                    );
                };
                let (mx, my) = if command.name == "XG" {
                    (
                        number(1).unwrap_or(1).clamp(1, 10) as u32,
                        number(2).unwrap_or(1).clamp(1, 10) as u32,
                    )
                } else {
                    (1, 1)
                };
                self.field.graphic = Some(Graphic::Picture(magnify(&bitmap, mx, my)));
                if self.field.origin.is_none() {
                    self.field.origin = Some((self.home.0, self.home.1, false));
                }
            }
            "IL" => {
                let name = graphic_name(param(0));
                if let Some(bitmap) = self.store.get(&name).cloned() {
                    self.blit(&bitmap, 0, 0, false, false);
                }
            }
            "BC" => {
                self.barcode(
                    &params,
                    |p| Barcode::Code128 {
                        mode: p
                            .get(5)
                            .and_then(|m| m.chars().next())
                            .map(|c| c.to_ascii_uppercase())
                            .unwrap_or('N'),
                    },
                    1,
                    2,
                    3,
                );
            }
            "B3" => self.barcode(&params, |_| Barcode::Code39, 2, 3, 4),
            "BA" => self.barcode(&params, |_| Barcode::Code93, 1, 2, 3),
            "BE" => self.barcode(&params, |_| Barcode::Ean13, 1, 2, 3),
            "B8" => self.barcode(&params, |_| Barcode::Ean8, 1, 2, 3),
            "BU" => self.barcode(&params, |_| Barcode::UpcA, 1, 2, 3),
            "B2" => self.barcode(&params, |_| Barcode::Interleaved, 1, 2, 3),
            "BK" => self.barcode(
                &params,
                |p| Barcode::Codabar {
                    start: p.get(5).and_then(|c| c.chars().next()).unwrap_or('A'),
                    stop: p.get(6).and_then(|c| c.chars().next()).unwrap_or('A'),
                },
                2,
                3,
                4,
            ),
            "BQ" => {
                let magnification = number(2)
                    .filter(|m| *m > 0)
                    .map_or((self.dots_per_mm / 4.).round().max(1.) as u32, |m| {
                        m.clamp(1, 10) as u32
                    });
                self.set_2d(letter(0), Barcode::Qr { magnification });
            }
            "BX" => {
                let module = number(1)
                    .filter(|m| *m > 0)
                    .map_or((self.dots_per_mm / 2.).round().max(2.) as u32, |m| {
                        m.clamp(1, 100) as u32
                    });
                self.set_2d(letter(0), Barcode::DataMatrix { module });
            }
            "B7" => {
                let row_height = number(1).filter(|h| *h > 0).map(|h| h as u32).unwrap_or(0);
                self.set_2d(
                    letter(0),
                    Barcode::Pdf417 {
                        row_height,
                        security: number(2).unwrap_or(0).clamp(0, 8) as u32,
                        columns: number(3).unwrap_or(0).clamp(0, 30) as u32,
                        rows: number(4).unwrap_or(0).clamp(0, 90) as u32,
                    },
                );
            }
            "B0" | "BO" => {
                let magnification = number(1)
                    .filter(|m| *m > 0)
                    .map_or((self.dots_per_mm / 4.).round().max(1.) as u32, |m| {
                        m.clamp(1, 10) as u32
                    });
                self.set_2d(letter(0), Barcode::Aztec { magnification });
            }
            "BD" => {
                let mode = number(0).unwrap_or(2).clamp(2, 6) as u8;
                self.set_2d(None, Barcode::MaxiCode { mode });
            }
            name if command.prefix == b'^' && name.starts_with('B') && name.len() == 2 => {
                bail!(
                    "{}",
                    crate::i18n::trf!(
                        "This ZPL label uses a barcode type ThermalPrint cannot draw yet (^{name}). Print it from the carrier's PDF instead.",
                        name = name
                    )
                );
            }
            "DF" | "XF" => bail!(
                "{}",
                crate::i18n::tr(
                    "This ZPL file uses stored formats (^DF and ^XF), which ThermalPrint cannot open. Save the label from the carrier as a finished label instead."
                )
            ),
            _ => {}
        }
        Ok(())
    }

    fn barcode(
        &mut self,
        params: &[String],
        kind: impl Fn(&[String]) -> Barcode,
        height_at: usize,
        interpretation_at: usize,
        above_at: usize,
    ) {
        let get = |i: usize| params.get(i).map(String::as_str).unwrap_or_default();
        let orientation = get(0)
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .filter(|o| "NRIB".contains(*o));
        self.field.barcode = Some(BarcodeField {
            kind: kind(params),
            orientation,
            height: get(height_at).parse::<u32>().ok().filter(|h| *h > 0),
            interpretation: !get(interpretation_at).eq_ignore_ascii_case("N"),
            above: get(above_at).eq_ignore_ascii_case("Y"),
        });
    }

    fn set_2d(&mut self, orientation: Option<char>, kind: Barcode) {
        self.field.barcode = Some(BarcodeField {
            kind,
            orientation: orientation.filter(|o| "NRIB".contains(*o)),
            height: None,
            interpretation: false,
            above: false,
        });
    }

    fn field_has_content(&self) -> bool {
        self.field.data.is_some() || self.field.graphic.is_some()
    }

    /// Draw the finished field and start a new one.
    fn finish_field(&mut self) -> Result<()> {
        let field = std::mem::take(&mut self.field);
        let Some((x, y, typeset)) = field.origin else {
            return Ok(());
        };
        let reverse = field.reverse || self.reverse_all;
        if let Some(graphic) = &field.graphic {
            let (bitmap, white) = draw_graphic(graphic);
            // Typeset graphics hang from their bottom-left corner.
            let y = if typeset { y - bitmap.height as i64 } else { y };
            self.blit(&bitmap, x, y, reverse, white);
            return Ok(());
        }
        let Some(raw) = field.data else {
            return Ok(());
        };
        let data = match field.hex {
            Some(indicator) => unhex(&raw, indicator),
            None => raw,
        };
        let content = text(&data);
        if let Some(barcode) = field.barcode {
            let orientation = barcode.orientation.unwrap_or(self.orientation);
            let (bitmap, anchor) = self.draw_barcode(&barcode, &content)?;
            self.place(&bitmap, x, y, typeset, anchor, orientation, reverse);
            return Ok(());
        }
        let font = field.font.unwrap_or(self.font);
        let orientation = field
            .font
            .and_then(|f| f.orientation)
            .unwrap_or(self.orientation);
        let (bitmap, baseline) = draw_text(&content, font, field.block.as_ref());
        self.place(&bitmap, x, y, typeset, (0, baseline), orientation, reverse);
        Ok(())
    }

    /// Put an upright field bitmap on the label. `^FO` places the top-left of the turned
    /// field at the origin; `^FT` places the field's anchor (a text baseline, or a barcode's
    /// bottom-left corner) there.
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        bitmap: &Bitmap,
        x: i64,
        y: i64,
        typeset: bool,
        anchor: (i64, i64),
        orientation: char,
        reverse: bool,
    ) {
        let turned = bitmap.rotated(orientation);
        let (left, top) = if typeset {
            let (ax, ay) = rotate_point(
                anchor.0,
                anchor.1,
                bitmap.width as i64,
                bitmap.height as i64,
                orientation,
            );
            (x - ax, y - ay)
        } else {
            (x, y)
        };
        self.blit(&turned, left, top, reverse, false);
    }

    /// Copy black dots onto the label: as black, as white (`white`), or flipping what is
    /// there (`reverse`).
    fn blit(&mut self, bitmap: &Bitmap, left: i64, top: i64, reverse: bool, white: bool) {
        let canvas = &mut self.canvas;
        for y in 0..bitmap.height {
            let cy = top + y as i64;
            if cy < 0 || cy >= canvas.height as i64 {
                continue;
            }
            for x in 0..bitmap.width {
                if !bitmap.dots[(y * bitmap.width + x) as usize] {
                    continue;
                }
                let cx = left + x as i64;
                if cx < 0 || cx >= canvas.width as i64 {
                    continue;
                }
                let index = (cy as u32 * canvas.width + cx as u32) as usize;
                canvas.dots[index] = if reverse { !canvas.dots[index] } else { !white };
                if !white {
                    self.used.0 = self.used.0.max(cx as u32 + 1);
                    self.used.1 = self.used.1.max(cy as u32 + 1);
                }
            }
        }
    }

    fn draw_barcode(&self, field: &BarcodeField, content: &str) -> Result<(Bitmap, (i64, i64))> {
        let module = self.module;
        let height = field.height.unwrap_or(self.bar_height).max(1);
        let one_d = |modules: Vec<bool>, wide_runs: bool, label: String| -> (Bitmap, (i64, i64)) {
            let bars = scale_bars(&modules, module, wide_runs.then_some(self.ratio));
            let width = bars.len() as u32;
            let text_height = if field.interpretation {
                (module * 9 + 2).clamp(12, 60)
            } else {
                0
            };
            let gap = if field.interpretation {
                module.max(2)
            } else {
                0
            };
            let total = height + text_height + gap;
            let mut bitmap = Bitmap::new(width.max(1), total);
            let bar_top = if field.above {
                (text_height + gap) as i64
            } else {
                0
            };
            for (x, dark) in bars.iter().enumerate() {
                if *dark {
                    bitmap.fill(x as i64, bar_top, 1, height as i64);
                }
            }
            if field.interpretation {
                let font = Font {
                    name: 'D',
                    orientation: None,
                    height: text_height,
                    width: text_height * 5 / 9,
                };
                let (line, _) = draw_text(&label, font, None);
                let x = (width as i64 - line.width as i64) / 2;
                let y = if field.above {
                    0
                } else {
                    (height + gap) as i64
                };
                for ly in 0..line.height {
                    for lx in 0..line.width {
                        if line.get(lx, ly) {
                            bitmap.set(x + lx as i64, y + ly as i64);
                        }
                    }
                }
            }
            (bitmap, (0, bar_top + height as i64))
        };
        let failed = |error: rxing::Exceptions| {
            anyhow::anyhow!(
                "{}",
                crate::i18n::trf!(
                    "A barcode in the ZPL file cannot be drawn: {error}",
                    error = error
                )
            )
        };
        use rxing::oned::OneDimensionalCodeWriter as _;
        Ok(match &field.kind {
            Barcode::Code128 { mode } => {
                let (encoded, label) = code128_content(content, *mode);
                let modules = rxing::oned::Code128Writer
                    .encode_oned(&encoded)
                    .map_err(failed)?;
                one_d(modules, false, label)
            }
            Barcode::Code39 => {
                let modules = rxing::oned::Code39Writer
                    .encode_oned(content)
                    .map_err(failed)?;
                one_d(modules, true, format!("*{content}*"))
            }
            Barcode::Code93 => {
                let modules = rxing::oned::Code93Writer
                    .encode_oned(content)
                    .map_err(failed)?;
                one_d(modules, false, content.to_owned())
            }
            Barcode::Ean13 => {
                let digits = digits_only(content, 12);
                let modules = rxing::oned::EAN13Writer
                    .encode_oned(&digits)
                    .map_err(failed)?;
                let full = with_check_digit(&digits);
                one_d(modules, false, full)
            }
            Barcode::Ean8 => {
                let digits = digits_only(content, 7);
                let modules = rxing::oned::EAN8Writer
                    .encode_oned(&digits)
                    .map_err(failed)?;
                one_d(modules, false, with_check_digit(&digits))
            }
            Barcode::UpcA => {
                let digits = digits_only(content, 11);
                // UPC-A is EAN-13 with a leading zero.
                let modules = rxing::oned::EAN13Writer
                    .encode_oned(&format!("0{digits}"))
                    .map_err(failed)?;
                one_d(modules, false, with_check_digit(&digits))
            }
            Barcode::Interleaved => {
                let mut digits: String = content.chars().filter(char::is_ascii_digit).collect();
                if digits.len() % 2 == 1 {
                    digits.insert(0, '0');
                }
                let modules = rxing::oned::ITFWriter
                    .encode_oned(&digits)
                    .map_err(failed)?;
                one_d(modules, true, digits)
            }
            Barcode::Codabar { start, stop } => {
                let encoded = format!("{start}{content}{stop}");
                let modules = rxing::oned::CodaBarWriter
                    .encode_oned(&encoded)
                    .map_err(failed)?;
                one_d(modules, true, content.to_owned())
            }
            Barcode::Qr { magnification } => {
                let (level, payload) = qr_payload(content);
                let code = qrcode::QrCode::with_error_correction_level(payload.as_bytes(), level)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
                let width = code.width() as u32;
                let colors = code.to_colors();
                let grid = Bitmap {
                    width,
                    height: width,
                    dots: colors.iter().map(|c| *c == qrcode::Color::Dark).collect(),
                };
                let bitmap = magnify(&grid, *magnification, *magnification);
                let height = bitmap.height as i64;
                (bitmap, (0, height))
            }
            Barcode::DataMatrix { module } => {
                let (gs1, payload) = data_matrix_payload(content);
                let symbols = datamatrix::SymbolList::default();
                let code = if gs1 {
                    datamatrix::DataMatrix::encode_gs1(payload.as_bytes(), symbols)
                } else {
                    datamatrix::DataMatrix::encode(payload.as_bytes(), symbols)
                }
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                let map = code.bitmap();
                let mut grid = Bitmap::new(map.width() as u32, map.height() as u32);
                for (x, y) in map.pixels() {
                    grid.set(x as i64, y as i64);
                }
                let bitmap = magnify(&grid, *module, *module);
                let height = bitmap.height as i64;
                (bitmap, (0, height))
            }
            Barcode::Pdf417 {
                row_height,
                security,
                columns,
                rows,
            } => {
                let mut encoder = rxing::pdf417::encoder::PDF417::new();
                if *columns > 0 || *rows > 0 {
                    let (min_c, max_c) = if *columns > 0 {
                        (*columns, *columns)
                    } else {
                        (1, 30)
                    };
                    let (min_r, max_r) = if *rows > 0 { (*rows, *rows) } else { (3, 90) };
                    encoder.setDimensions(max_c, min_c, max_r, min_r);
                }
                let level = if *security == 0 {
                    auto_pdf417_level(content.len())
                } else {
                    *security
                };
                encoder
                    .generateBarcodeLogic(content, level)
                    .map_err(failed)?;
                let matrix = encoder
                    .getBarcodeMatrix()
                    .as_ref()
                    .context("PDF417")?
                    .getMatrix();
                let symbol_rows = matrix.len().max(1) as u32;
                let row_height = if *row_height > 0 {
                    *row_height
                } else {
                    (height / symbol_rows).max(module * 2)
                };
                let width = matrix.first().map_or(0, Vec::len) as u32;
                let mut bitmap = Bitmap::new(width * module, symbol_rows * row_height);
                // The encoder lists rows from the bottom up.
                for (row, cells) in matrix.iter().rev().enumerate() {
                    for (column, &dark) in cells.iter().enumerate() {
                        if dark == 1 {
                            bitmap.fill(
                                (column as u32 * module) as i64,
                                (row as u32 * row_height) as i64,
                                module as i64,
                                row_height as i64,
                            );
                        }
                    }
                }
                let height = bitmap.height as i64;
                (bitmap, (0, height))
            }
            Barcode::Aztec { magnification } => {
                use rxing::Writer as _;
                let matrix = rxing::aztec::AztecWriter
                    .encode(content, &rxing::BarcodeFormat::AZTEC, 0, 0)
                    .map_err(failed)?;
                let mut grid = Bitmap::new(matrix.getWidth(), matrix.getHeight());
                for y in 0..matrix.getHeight() {
                    for x in 0..matrix.getWidth() {
                        if matrix.get(x, y) {
                            grid.set(x as i64, y as i64);
                        }
                    }
                }
                let bitmap = magnify(&grid, *magnification, *magnification);
                let height = bitmap.height as i64;
                (bitmap, (0, height))
            }
            Barcode::MaxiCode { mode } => {
                let symbol = maxicode_symbol(*mode, content)?;
                let (w, h) = crate::maxicode::size(self.dots_per_mm);
                let mut bitmap = Bitmap::new(w, h);
                crate::maxicode::draw(&symbol, self.dots_per_mm, |x, y| {
                    bitmap.set(x as i64, y as i64)
                });
                (bitmap, (0, h as i64))
            }
        })
    }

    fn into_image(self) -> RgbImage {
        let dots = self.dots_per_mm;
        let default_w = (4. * 25.4 * dots).round() as u32;
        let default_h = (6. * 25.4 * dots).round() as u32;
        let width = self
            .width
            .unwrap_or_else(|| {
                self.used
                    .0
                    .max(default_w.min(self.used.0.max(1) * 2))
                    .max(1)
            })
            .min(self.canvas.width);
        let height = self
            .length
            .unwrap_or_else(|| {
                self.used.1.max(1).max(if self.used.1 > default_h / 2 {
                    default_h
                } else {
                    1
                })
            })
            .max(self.used.1.min(self.canvas.height))
            .min(self.canvas.height);
        RgbImage::from_fn(width.max(1), height.max(1), |x, y| {
            let (mut sx, mut sy) = (x, y);
            if self.mirror {
                sx = width - 1 - sx;
            }
            if self.invert {
                sx = width - 1 - sx;
                sy = height - 1 - sy;
            }
            if self.canvas.get(sx, sy) {
                Rgb([0, 0, 0])
            } else {
                Rgb([255, 255, 255])
            }
        })
    }
}

/// A font with its size, from a ^A or ^CF command. Fonts A to H are the printer's bitmap
/// fonts, sized in steps of their cell; any other name is the scalable font.
fn sized_font(
    name: char,
    orientation: Option<char>,
    height: Option<u32>,
    width: Option<u32>,
    base: Font,
) -> Font {
    let cell = bitmap_cell(name);
    match cell {
        Some((h0, w0)) => {
            let mh = height.map_or(1, |h| (h as f32 / h0 as f32).round().max(1.) as u32);
            let mw = width.map_or(mh, |w| (w as f32 / w0 as f32).round().max(1.) as u32);
            Font {
                name,
                orientation,
                height: h0 * mh,
                width: w0 * mw,
            }
        }
        None => {
            let height = height.filter(|h| *h > 0).unwrap_or(if base.name == name {
                base.height
            } else {
                15
            });
            let width = width.filter(|w| *w > 0).unwrap_or(height);
            Font {
                name,
                orientation,
                height,
                width,
            }
        }
    }
}

/// Character cell height and width of the bitmap fonts at 8 dots/mm.
fn bitmap_cell(name: char) -> Option<(u32, u32)> {
    Some(match name {
        'A' => (9, 5),
        'B' => (11, 7),
        'C' | 'D' => (18, 10),
        'E' => (28, 15),
        'F' => (26, 13),
        'G' => (60, 40),
        'H' => (21, 13),
        _ => return None,
    })
}

fn scalable_font() -> &'static fontdue::Font {
    static FONT: std::sync::OnceLock<fontdue::Font> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        fontdue::Font::from_bytes(
            include_bytes!("../assets/fonts/NotoSans-CondensedBold.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .expect("bundled font")
    })
}

fn fixed_font() -> &'static fontdue::Font {
    static FONT: std::sync::OnceLock<fontdue::Font> = std::sync::OnceLock::new();
    FONT.get_or_init(|| {
        fontdue::Font::from_bytes(
            include_bytes!("../assets/fonts/DejaVuSansMono-Bold.ttf") as &[u8],
            fontdue::FontSettings::default(),
        )
        .expect("bundled font")
    })
}

/// Draw text upright. Returns the bitmap and the baseline of the first line, from its top.
fn draw_text(content: &str, font: Font, block: Option<&Block>) -> (Bitmap, i64) {
    let height = font.height.max(1) as f32;
    let fixed = bitmap_cell(font.name).is_some();
    let face = if fixed { fixed_font() } else { scalable_font() };
    // The scalable font's em is the field height; bitmap fonts fill their cell with capitals.
    let px = if fixed { height * 1.25 } else { height };
    let stretch = if fixed {
        // A monospaced advance of 0.6 em, fitted to the cell width plus a small gap.
        (font.width as f32 * 1.15) / (0.6 * px)
    } else {
        font.width as f32 / height * 0.95
    };
    let baseline = if fixed {
        height.round() as i64
    } else {
        (height * 0.78).round() as i64
    };
    let line_height = (height + block.map_or(0, |b| b.spacing) as f32).max(1.);
    let advance = |c: char| face.metrics(c, px).advance_width * stretch;
    let width_of = |line: &str| line.chars().map(advance).sum::<f32>();
    // Split into lines: \& breaks a line in a field block, and words wrap at its width.
    let mut lines: Vec<String> = Vec::new();
    match block {
        Some(block) => {
            for paragraph in content.split("\\&") {
                if block.width == 0 {
                    lines.push(paragraph.to_owned());
                    continue;
                }
                let mut line = String::new();
                for word in paragraph.split(' ') {
                    let candidate = if line.is_empty() {
                        word.to_owned()
                    } else {
                        format!("{line} {word}")
                    };
                    if !line.is_empty() && width_of(&candidate) > block.width as f32 {
                        lines.push(std::mem::take(&mut line));
                        line = word.to_owned();
                    } else {
                        line = candidate;
                    }
                }
                lines.push(line);
            }
            lines.truncate(block.lines as usize);
            // A block always takes the room of all its lines.
            while lines.len() < block.lines as usize {
                lines.push(String::new());
            }
        }
        None => lines.push(content.to_owned()),
    }
    let widest = lines
        .iter()
        .map(|l| width_of(l).ceil() as u32)
        .max()
        .unwrap_or(0);
    let width = block
        .filter(|b| b.width > 0)
        .map_or(widest, |b| b.width)
        .max(1);
    let total_height =
        ((lines.len() as f32 - 1.) * line_height + height + height * 0.25).ceil() as u32;
    let mut bitmap = Bitmap::new(width, total_height.max(1));
    for (n, line) in lines.iter().enumerate() {
        let line_width = width_of(line);
        let left = match block.map(|b| b.justify) {
            Some('C') => (width as f32 - line_width) / 2.,
            Some('R') => width as f32 - line_width,
            _ => 0.,
        };
        let base_y = baseline as f32 + n as f32 * line_height;
        let mut pen = left;
        for c in line.chars() {
            let (metrics, coverage) = face.rasterize(c, px);
            let glyph_top = base_y - (metrics.ymin as f32 + metrics.height as f32);
            for gy in 0..metrics.height {
                for gx in 0..metrics.width {
                    if coverage[gy * metrics.width + gx] < 110 {
                        continue;
                    }
                    let x0 = pen + (metrics.xmin as f32 + gx as f32) * stretch;
                    let x1 = pen + (metrics.xmin as f32 + gx as f32 + 1.) * stretch;
                    let y = (glyph_top + gy as f32).round() as i64;
                    let mut x = x0.round() as i64;
                    while (x as f32) < x1.round().max(x0.round() + 1.) {
                        bitmap.set(x, y);
                        x += 1;
                    }
                }
            }
            pen += metrics.advance_width * stretch;
        }
    }
    (bitmap, baseline)
}

/// Bars one dot per module widened to the module width. With a ratio, runs longer than one
/// module are wide elements and get `ratio` times the narrow width.
fn scale_bars(modules: &[bool], module: u32, ratio: Option<f32>) -> Vec<bool> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < modules.len() {
        let dark = modules[i];
        let run = modules[i..].iter().take_while(|m| **m == dark).count();
        let width = match ratio {
            Some(ratio) if run > 1 => (module as f32 * ratio).round() as usize,
            Some(_) => module as usize,
            None => run * module as usize,
        };
        out.extend(std::iter::repeat_n(dark, width));
        i += run;
    }
    out
}

/// Code 128 field data as the encoder takes it, and as the line under the barcode shows it.
/// Subset changes (>9, >:, >;, >5, >6, >7) are left to the encoder, which picks the shortest
/// form; >8 is FNC1. In UCC/EAN mode (D) the data is GS1 element strings in parentheses.
fn code128_content(data: &str, mode: char) -> (String, String) {
    const FNC1: char = '\u{00F1}';
    if mode == 'D' {
        let plain: String = data
            .chars()
            .filter(|c| !matches!(c, '(' | ')' | ' '))
            .collect();
        return (format!("{FNC1}{plain}"), data.to_owned());
    }
    if mode == 'A' {
        return (data.to_owned(), data.to_owned());
    }
    let mut encoded = String::new();
    let mut shown = String::new();
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '>'
            && let Some(&code) = chars.peek()
        {
            chars.next();
            match code {
                '<' | '0' => {
                    encoded.push('>');
                    shown.push('>');
                }
                '=' => {
                    encoded.push('~');
                    shown.push('~');
                }
                '8' => encoded.push(FNC1),
                _ => {}
            }
            continue;
        }
        encoded.push(c);
        shown.push(c);
    }
    (encoded, shown)
}

fn digits_only(data: &str, count: usize) -> String {
    data.chars()
        .filter(char::is_ascii_digit)
        .take(count)
        .collect()
}

/// EAN and UPC data with its check digit, as the line under the barcode shows it.
fn with_check_digit(digits: &str) -> String {
    let sum: u32 = digits
        .chars()
        .rev()
        .enumerate()
        .map(|(i, c)| c.to_digit(10).unwrap_or(0) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    format!("{digits}{}", (10 - sum % 10) % 10)
}

/// QR field data starts with the error correction level and input mode, as `QA,` or
/// `MM,` followed by a character mode such as `A` or `B0012`.
fn qr_payload(data: &str) -> (qrcode::EcLevel, String) {
    let mut chars = data.chars();
    let level = match chars.next().map(|c| c.to_ascii_uppercase()) {
        Some('H') => qrcode::EcLevel::H,
        Some('Q') => qrcode::EcLevel::Q,
        Some('L') => qrcode::EcLevel::L,
        _ => qrcode::EcLevel::M,
    };
    let manual = chars.next().is_some_and(|c| c.eq_ignore_ascii_case(&'M'));
    let Some((_, rest)) = data.split_once(',') else {
        return (level, data.to_owned());
    };
    if !manual {
        return (level, rest.to_owned());
    }
    // Manual input: N, A, or K and the data, or B with a four-digit byte count.
    let mut rest = rest.chars();
    let payload = match rest.next().map(|c| c.to_ascii_uppercase()) {
        Some('B') => rest.skip(4).collect(),
        Some('N' | 'A' | 'K') => rest.collect(),
        Some(c) => std::iter::once(c).chain(rest).collect(),
        None => String::new(),
    };
    (level, payload)
}

/// Data Matrix field data: `_1` (after ^FH) or `~1` marks FNC1 for GS1 data.
fn data_matrix_payload(data: &str) -> (bool, String) {
    for marker in ["~1", "\u{1D}"] {
        if let Some(rest) = data.strip_prefix(marker) {
            return (true, rest.replace("~1", "\u{1D}"));
        }
    }
    (false, data.to_owned())
}

/// The ZPL default for PDF417 security: more error correction for longer data.
fn auto_pdf417_level(length: usize) -> u32 {
    match length {
        0..=40 => 2,
        41..=160 => 3,
        161..=320 => 4,
        _ => 5,
    }
}

/// MaxiCode field data. Modes 2 and 3 start with the high priority message: three digits of
/// service class, three of country, then the postal code (nine digits for mode 2, six
/// characters for mode 3).
fn maxicode_symbol(mode: u8, data: &str) -> Result<crate::maxicode::Symbol> {
    if mode == 2 || mode == 3 {
        let chars: Vec<char> = data.chars().collect();
        let postal_len = if mode == 2 { 9 } else { 6 };
        if chars.len() < 6 + postal_len {
            bail!(
                "{}",
                crate::i18n::tr(
                    "A MaxiCode in the ZPL file is missing its postal code, country, or service class"
                )
            );
        }
        let number = |from: usize| {
            chars[from..from + 3]
                .iter()
                .collect::<String>()
                .parse::<u16>()
                .ok()
        };
        let (Some(service_class), Some(country)) = (number(0), number(3)) else {
            bail!(
                "{}",
                crate::i18n::tr(
                    "A MaxiCode in the ZPL file is missing its postal code, country, or service class"
                )
            );
        };
        let postal_code: String = chars[6..6 + postal_len]
            .iter()
            .collect::<String>()
            .trim()
            .to_owned();
        let message: String = chars[6 + postal_len..].iter().collect();
        let primary = crate::maxicode::Primary {
            postal_code,
            country,
            service_class,
        };
        return crate::maxicode::encode(mode, Some(&primary), &message);
    }
    crate::maxicode::encode(4, None, data)
}

/// Replace `_XX` hex escapes (or another indicator set by ^FH) with their bytes.
fn unhex(data: &[u8], indicator: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == indicator
            && i + 2 < data.len()
            && let Some(byte) = std::str::from_utf8(&data[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

fn magnify(bitmap: &Bitmap, mx: u32, my: u32) -> Bitmap {
    let mut out = Bitmap::new(bitmap.width * mx, bitmap.height * my);
    for y in 0..bitmap.height {
        for x in 0..bitmap.width {
            if bitmap.get(x, y) {
                out.fill((x * mx) as i64, (y * my) as i64, mx as i64, my as i64);
            }
        }
    }
    out
}

/// Draw a box, circle, ellipse, line, or picture. Returns the bitmap and whether it draws white.
fn draw_graphic(graphic: &Graphic) -> (Bitmap, bool) {
    match graphic {
        Graphic::Box {
            w,
            h,
            t,
            white,
            rounding,
        } => {
            let mut bitmap = Bitmap::new(*w, *h);
            let radius = (*rounding as f32 / 8.) * (*w).min(*h) as f32 / 2.;
            let inside = |x: f32, y: f32, left: f32, top: f32, right: f32, bottom: f32, r: f32| {
                if x < left || x > right || y < top || y > bottom {
                    return false;
                }
                let cx = x.clamp(left + r, right - r);
                let cy = y.clamp(top + r, bottom - r);
                (x - cx).powi(2) + (y - cy).powi(2) <= r * r
            };
            let (fw, fh, ft) = (*w as f32, *h as f32, *t as f32);
            for y in 0..*h {
                for x in 0..*w {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let outer = inside(px, py, 0., 0., fw, fh, radius);
                    let inner = inside(px, py, ft, ft, fw - ft, fh - ft, (radius - ft).max(0.));
                    if outer && !inner {
                        bitmap.set(x as i64, y as i64);
                    }
                }
            }
            (bitmap, *white)
        }
        Graphic::Circle { d, t, white } => (ellipse(*d, *d, *t), *white),
        Graphic::Ellipse { w, h, t, white } => (ellipse(*w, *h, *t), *white),
        Graphic::Diagonal {
            w,
            h,
            t,
            white,
            right_leaning,
        } => {
            let mut bitmap = Bitmap::new(*w, *h);
            let span = (*w - (*t).min(*w)) as f32;
            for y in 0..*h {
                let progress = if *h > 1 {
                    y as f32 / (*h - 1) as f32
                } else {
                    0.
                };
                let start = if *right_leaning {
                    (1. - progress) * span
                } else {
                    progress * span
                };
                bitmap.fill(start.round() as i64, y as i64, *t as i64, 1);
            }
            (bitmap, *white)
        }
        Graphic::Picture(bitmap) => (bitmap.clone(), false),
    }
}

fn ellipse(w: u32, h: u32, t: u32) -> Bitmap {
    let mut bitmap = Bitmap::new(w, h);
    let (a, b) = (w as f32 / 2., h as f32 / 2.);
    let (ia, ib) = ((a - t as f32).max(0.), (b - t as f32).max(0.));
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - a, y as f32 + 0.5 - b);
            let outside_outer = (dx / a).powi(2) + (dy / b).powi(2) > 1.;
            let inside_inner = ia > 0. && ib > 0. && (dx / ia).powi(2) + (dy / ib).powi(2) < 1.;
            if !outside_outer && !inside_inner {
                bitmap.set(x as i64, y as i64);
            }
        }
    }
    bitmap
}

/// A ^GF graphic field: `format,data bytes,total bytes,bytes per row,data`.
fn graphic_field(data: &[u8]) -> Result<Bitmap> {
    let mut parts = data.splitn(5, |b| *b == b',');
    let format = parts
        .next()
        .map(text)
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let _data_bytes = parts.next();
    let total: usize = parts
        .next()
        .map(text)
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    let row_bytes: usize = parts
        .next()
        .map(text)
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    let payload = parts.next().unwrap_or_default();
    picture(&format, payload, total, row_bytes)
}

/// Decode graphic data: ASCII hex with ZPL run-length compression, :Z64: or :B64: base64,
/// or raw binary.
fn picture(format: &str, payload: &[u8], total: usize, row_bytes: usize) -> Result<Bitmap> {
    if row_bytes == 0 || total == 0 || row_bytes > 4096 || total > 64 * 1024 * 1024 {
        bail!(
            "{}",
            crate::i18n::tr("A graphic in the ZPL file has no size")
        );
    }
    let bytes = match format {
        "B" => payload.to_vec(),
        _ => {
            let trimmed: Vec<u8> = payload
                .iter()
                .copied()
                .filter(|b| !b.is_ascii_whitespace())
                .collect();
            if let Some(encoded) = trimmed.strip_prefix(b":Z64:") {
                let encoded = encoded.split(|b| *b == b':').next().unwrap_or_default();
                let compressed = base64_decode(encoded)?;
                let mut out = Vec::new();
                use std::io::Read as _;
                flate2::read::ZlibDecoder::new(compressed.as_slice())
                    .take(total as u64)
                    .read_to_end(&mut out)?;
                out
            } else if let Some(encoded) = trimmed.strip_prefix(b":B64:") {
                let encoded = encoded.split(|b| *b == b':').next().unwrap_or_default();
                base64_decode(encoded)?
            } else {
                hex_rows(&trimmed, total, row_bytes)
            }
        }
    };
    let rows = total / row_bytes;
    let width = (row_bytes * 8) as u32;
    let mut bitmap = Bitmap::new(width, rows as u32);
    for (i, byte) in bytes.iter().take(rows * row_bytes).enumerate() {
        for bit in 0..8 {
            if byte & (0x80 >> bit) != 0 {
                let x = (i % row_bytes) * 8 + bit;
                bitmap.set(x as i64, (i / row_bytes) as i64);
            }
        }
    }
    Ok(bitmap)
}

fn base64_decode(encoded: &[u8]) -> Result<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .context(crate::i18n::tr("A graphic in the ZPL file is damaged"))
}

/// ASCII hex graphic data with ZPL compression: G–Y repeat the next digit 1–19 times, g–z
/// add 20–400, a comma fills the rest of the row with zeros, ! with ones, and a colon repeats
/// the previous row.
fn hex_rows(data: &[u8], total: usize, row_bytes: usize) -> Vec<u8> {
    let row_digits = row_bytes * 2;
    let mut digits: Vec<u8> = Vec::with_capacity(total * 2);
    let mut row: Vec<u8> = Vec::with_capacity(row_digits);
    let mut previous: Vec<u8> = vec![b'0'; row_digits];
    let mut count = 0usize;
    let push_row = |row: &mut Vec<u8>, previous: &mut Vec<u8>, digits: &mut Vec<u8>| {
        row.resize(row_digits, b'0');
        digits.extend_from_slice(row);
        *previous = std::mem::take(row);
    };
    for &c in data {
        if digits.len() >= total * 2 {
            break;
        }
        match c {
            b'G'..=b'Y' => count += (c - b'G' + 1) as usize,
            b'g'..=b'z' => count += (c - b'g' + 1) as usize * 20,
            b',' => {
                row.resize(row_digits, b'0');
                push_row(&mut row, &mut previous, &mut digits);
                count = 0;
            }
            b'!' => {
                row.resize(row_digits, b'F');
                push_row(&mut row, &mut previous, &mut digits);
                count = 0;
            }
            b':' => {
                if row.is_empty() {
                    row = previous.clone();
                }
                push_row(&mut row, &mut previous, &mut digits);
                count = 0;
            }
            c if c.is_ascii_hexdigit() => {
                let repeat = count.max(1);
                count = 0;
                for _ in 0..repeat {
                    row.push(c.to_ascii_uppercase());
                    if row.len() == row_digits {
                        push_row(&mut row, &mut previous, &mut digits);
                    }
                }
            }
            _ => {}
        }
    }
    if !row.is_empty() {
        push_row(&mut row, &mut previous, &mut digits);
    }
    digits
        .chunks(2)
        .map(|pair| {
            let hex = std::str::from_utf8(pair).unwrap_or("00");
            u8::from_str_radix(hex, 16).unwrap_or(0)
        })
        .collect()
}

/// A stored graphic's name: device prefix removed, upper case, `.GRF` when none is given.
fn graphic_name(name: &str) -> String {
    let name = name.trim();
    let name = name.split_once(':').map_or(name, |(_, rest)| rest);
    let name = name.to_ascii_uppercase();
    if name.contains('.') {
        name
    } else {
        format!("{name}.GRF")
    }
}

/// A ~DG (graphic) or ~DY (file) download: its name and picture.
fn download(command: &Command) -> Result<Option<(String, Bitmap)>> {
    match command.name.as_str() {
        "DG" => {
            let mut parts = command.data.splitn(4, |b| *b == b',');
            let name = graphic_name(&text(parts.next().unwrap_or_default()));
            let total: usize = parts
                .next()
                .map(text)
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0);
            let row_bytes: usize = parts
                .next()
                .map(text)
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0);
            let payload = parts.next().unwrap_or_default();
            Ok(Some((name, picture("A", payload, total, row_bytes)?)))
        }
        "DY" => {
            // ~DYname,data format,extension,total bytes,bytes per row,data
            let mut parts = command.data.splitn(6, |b| *b == b',');
            let base = text(parts.next().unwrap_or_default());
            let format = text(parts.next().unwrap_or_default())
                .trim()
                .to_ascii_uppercase();
            let extension = text(parts.next().unwrap_or_default())
                .trim()
                .to_ascii_uppercase();
            let total: usize = parts
                .next()
                .map(text)
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0);
            let row_bytes: usize = parts
                .next()
                .map(text)
                .and_then(|t| t.trim().parse().ok())
                .unwrap_or(0);
            let payload = parts.next().unwrap_or_default();
            let (ext_name, bitmap) = match extension.as_str() {
                "P" | "PNG" => {
                    let bytes = match format.as_str() {
                        "B" => payload.to_vec(),
                        _ => {
                            let trimmed: Vec<u8> = payload
                                .iter()
                                .copied()
                                .filter(|b| !b.is_ascii_whitespace())
                                .collect();
                            if let Some(encoded) = trimmed.strip_prefix(b":B64:") {
                                base64_decode(
                                    encoded.split(|b| *b == b':').next().unwrap_or_default(),
                                )?
                            } else {
                                hex_rows(&trimmed, total, total.max(1))
                            }
                        }
                    };
                    let image = image::load_from_memory(&bytes)
                        .context(crate::i18n::tr("A graphic in the ZPL file is damaged"))?
                        .to_luma8();
                    let mut bitmap = Bitmap::new(image.width(), image.height());
                    for (x, y, p) in image.enumerate_pixels() {
                        if p[0] < 128 {
                            bitmap.set(x as i64, y as i64);
                        }
                    }
                    ("PNG", bitmap)
                }
                "G" | "GRF" => {
                    let format = if format == "B" { "B" } else { "A" };
                    ("GRF", picture(format, payload, total, row_bytes)?)
                }
                _ => return Ok(None),
            };
            let base = graphic_name(&base);
            let stem = base
                .rsplit_once('.')
                .map_or(base.as_str(), |(stem, _)| stem);
            Ok(Some((format!("{stem}.{ext_name}"), bitmap)))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests;
