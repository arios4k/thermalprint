//! Editable, versioned label document. Coordinates and dimensions are millimeters.
//! No UI or printer dependency lives in this module.
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FORMAT_VERSION: u32 = 1;

pub fn is_design_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("thermalprint"))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarcodeKind {
    Code128,
    Code39,
    Ean13,
    UpcA,
    Ean8,
    /// Interleaved 2 of 5: digits only, in an even count.
    Itf,
    Codabar,
    Code93,
    /// A compact square 2D symbol (ECC 200) for small parts and labels.
    DataMatrix,
    /// GS1-128: a Code 128 barcode of GS1 element strings such as `(01)…(10)…`.
    Gs1128,
    /// A Data Matrix that carries GS1 element strings.
    Gs1DataMatrix,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Line,
    DividerHorizontal,
    DividerVertical,
}
/// The die-cut shape of the label stock: a rectangle, or a circle inside it, as on round
/// thermal sticker rolls. The canvas and the paper stay rectangular; only the printed area
/// takes the shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelShape {
    #[default]
    Rectangle,
    /// Round stickers, such as 2 in circle thermal labels.
    Circle,
}
fn is_rectangle_label(shape: &LabelShape) -> bool {
    *shape == LabelShape::Rectangle
}
/// Lettering that follows an arc instead of a straight line, as around the rim of a round
/// sticker. Angles are degrees clockwise from the top of the arc (twelve o'clock); the text is
/// centred between them. An `end_deg` below `start_deg` runs the other way, which turns the
/// letters to read from the outside, as at the bottom of a badge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextCurve {
    /// Distance from the centre of the text box to the letter baseline, in millimeters.
    pub radius_mm: f32,
    /// Where the arc begins, in degrees clockwise from the top.
    pub start_deg: f32,
    /// Where the arc ends, in degrees clockwise from the top.
    pub end_deg: f32,
}
impl Default for TextCurve {
    fn default() -> Self {
        Self {
            radius_mm: 20.,
            start_deg: -60.,
            end_deg: 60.,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Element {
    Text {
        text: String,
        font_pt: f32,
        bold: bool,
        align: TextAlign,
    },
    Barcode {
        kind: BarcodeKind,
        data: String,
        show_text: bool,
    },
    Qr {
        data: String,
    },
    Shape {
        kind: ShapeKind,
        stroke_mm: f32,
        filled: bool,
    },
    Image {
        data_base64: String,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DesignObject {
    pub id: u64,
    pub x_mm: f32,
    pub y_mm: f32,
    pub width_mm: f32,
    pub height_mm: f32,
    /// Clockwise degrees. X/Y locate the rotated bounding box.
    #[serde(serialize_with = "serialize_rotation")]
    pub rotation: f32,
    pub element: Element,
    /// A locked object cannot be moved, resized, rotated, or deleted from the canvas.
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Mirror the object before it is rotated.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_x: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_y: bool,
    /// Per-type options added after format 1; defaults keep older files unchanged.
    #[serde(default, skip_serializing_if = "ObjectOptions::is_default")]
    pub options: ObjectOptions,
}
fn is_false(value: &bool) -> bool {
    !*value
}

/// How an image is reduced to the black and white a thermal printer prints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageMode {
    /// Draw the picture as it is and let the printer driver convert it.
    #[default]
    Original,
    /// Every pixel becomes black or white around a cut-off.
    Threshold,
    /// Error-diffusion dithering, which keeps shading in photos.
    Dither,
}
/// QR error-correction level: more correction survives more damage but needs a bigger code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum QrLevel {
    Low,
    #[default]
    Medium,
    Quartile,
    High,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectOptions {
    /// Text: break long lines at word ends so they fit the box width.
    pub wrap: bool,
    /// Text: shrink the font until the text fits the box.
    pub fit: bool,
    /// Text: multiplier on the normal line height.
    pub line_spacing: f32,
    pub italic: bool,
    /// Text: white letters on a black box.
    pub inverse: bool,
    pub image_mode: ImageMode,
    /// Image: -1 (flat) to 1 (harsh); 0 leaves contrast unchanged.
    pub contrast: f32,
    /// Image: the black and white cut-off for Threshold, 0 to 255.
    pub threshold: u8,
    /// Image: swap black and white.
    pub invert: bool,
    /// Barcode: readable text size in points; 0 chooses a size automatically.
    pub barcode_text_pt: f32,
    /// Barcode: put the readable text above the bars.
    pub text_above: bool,
    /// Text: follow an arc instead of a straight line. `None` keeps straight text.
    pub curve: Option<TextCurve>,
    pub qr_level: QrLevel,
    /// QR: a picture shown in the middle of the code, as base64 PNG data. Empty for none.
    pub qr_logo: String,
    /// QR: the width of the cleared box behind the logo, in percent of the code's width.
    /// It is limited so the code still scans; see [`qr_logo_max_percent`].
    pub qr_logo_percent: u8,
    /// Text: the name of a font installed in the fonts folder; empty is the built-in font.
    pub font: String,
    /// QR: an exact copy of a code read from a picture. Used while the content is still the
    /// text it was read as; see [`ObjectOptions::copied_qr`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qr_copy: Option<QrCopy>,
}
/// A QR code as it was read from a picture: everything stored in it, not just its text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QrCopy {
    /// The size, 1 (21 modules per side) to 40 (177).
    pub version: i16,
    pub level: QrLevel,
    /// The data codewords, as base64.
    pub codewords: String,
    /// The content as readers show it.
    pub text: String,
}
impl Default for ObjectOptions {
    fn default() -> Self {
        Self {
            wrap: false,
            fit: false,
            line_spacing: 1.,
            italic: false,
            inverse: false,
            image_mode: ImageMode::Original,
            contrast: 0.,
            threshold: 128,
            invert: false,
            barcode_text_pt: 0.,
            text_above: false,
            curve: None,
            qr_level: QrLevel::Medium,
            qr_logo: String::new(),
            qr_logo_percent: QR_LOGO_DEFAULT_PERCENT,
            font: String::new(),
            qr_copy: None,
        }
    }
}
impl ObjectOptions {
    /// The exact copy to print for a QR code with this content. Changing the content, or
    /// adding a logo, makes a new code instead.
    pub fn copied_qr(&self, data: &str) -> Option<&QrCopy> {
        self.qr_copy
            .as_ref()
            .filter(|copy| copy.text == data && self.qr_logo.is_empty())
    }
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<()> {
        if !self.line_spacing.is_finite() || !(0.5..=3.).contains(&self.line_spacing) {
            bail!("{}", crate::i18n::tr("Invalid line spacing"));
        }
        if !self.contrast.is_finite() || !(-1.0..=1.).contains(&self.contrast) {
            bail!("{}", crate::i18n::tr("Invalid image contrast"));
        }
        if !self.barcode_text_pt.is_finite()
            || !(self.barcode_text_pt == 0. || (2.0..=60.).contains(&self.barcode_text_pt))
        {
            bail!("{}", crate::i18n::tr("Invalid barcode text size"));
        }
        if !self.font.is_empty() && !crate::fonts::is_valid_name(&self.font) {
            bail!("{}", crate::i18n::tr("Invalid font name"));
        }
        if let Some(curve) = self.curve {
            if !curve.radius_mm.is_finite() || !(1.0..=2000.).contains(&curve.radius_mm) {
                bail!("{}", crate::i18n::tr("Invalid curve radius"));
            }
            if !curve.start_deg.is_finite()
                || !curve.end_deg.is_finite()
                || curve.start_deg.abs() > 3600.
                || curve.end_deg.abs() > 3600.
            {
                bail!("{}", crate::i18n::tr("Invalid curve angle"));
            }
            if (curve.end_deg - curve.start_deg).abs() < 1. {
                bail!(
                    "{}",
                    crate::i18n::tr("The curve needs an arc of at least 1 degree")
                );
            }
        }
        if self.qr_logo.len() > QR_LOGO_MAX_BASE64 {
            bail!("{}", crate::i18n::tr("QR logo is too large"));
        }
        if let Some(copy) = &self.qr_copy {
            crate::qr_reader::modules(copy)?;
        }
        if !(1..=100).contains(&self.qr_logo_percent) {
            bail!("{}", crate::i18n::tr("Invalid QR logo size"));
        }
        Ok(())
    }
}

/// A QR code with a logo always uses the highest error correction and at least this many modules
/// per side (version 5), so the logo box can never reach a corner pattern or the timing lines.
pub const QR_LOGO_MIN_MODULES: u32 = 37;
pub const QR_LOGO_DEFAULT_PERCENT: u8 = 20;
pub const QR_LOGO_MIN_PERCENT: u8 = 10;
/// The longest base64 text kept for a QR logo (about 1 MB of image data).
pub const QR_LOGO_MAX_BASE64: usize = 1_400_000;
/// The longest side, in pixels, of a QR logo once it is stored in the design.
pub const QR_LOGO_MAX_PIXELS: u32 = 256;

/// The largest logo box, as a percent of the QR code's width, that still scans. A logo hides
/// the modules behind it, and High error correction can rebuild a limited share of them, so the
/// box is held well below that limit. The figure is checked by decoding rendered codes in the
/// tests, for a solid black logo, which is the hardest case.
pub fn qr_logo_max_percent(_modules: u32) -> u8 {
    #[cfg(test)]
    if let Some(limit) = TEST_LIMIT.with(|cell| cell.get()) {
        return limit;
    }
    QR_LOGO_LIMIT_PERCENT
}
#[cfg(test)]
thread_local! {
    /// Lets a test look past the limit to see where scanning really stops.
    pub(crate) static TEST_LIMIT: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
}
const QR_LOGO_LIMIT_PERCENT: u8 = 30;

/// Where objects are aligned to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignTo {
    /// The combined outline of the selected objects.
    Selection,
    /// The label itself.
    Label,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Left,
    CenterHorizontally,
    Right,
    Top,
    CenterVertically,
    Bottom,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// How far a curved text's lettering reaches from the label centre, in millimeters: the arc
/// itself, plus about one em for the height of the letters.
fn curved_text_reach(
    object: &DesignObject,
    text: &str,
    font_pt: f32,
    curve: TextCurve,
    centre: (f32, f32),
) -> f32 {
    let em = font_pt.max(3.) * 25.4 / 72.;
    let radius = curve.radius_mm;
    let box_centre = (
        object.x_mm + object.width_mm / 2.,
        object.y_mm + object.height_mm / 2.,
    );
    let span = (curve.end_deg - curve.start_deg).to_radians().abs();
    let middle = ((curve.start_deg + curve.end_deg) / 2. + object.rotation).to_radians();
    // Roughly the width the letters take on the arc, never more than the whole arc.
    let used = (text.chars().count() as f32 * em * 0.55).min(span * radius);
    let half = (used / 2. / radius).min(span / 2.);
    let mut reach: f32 = 0.;
    for step in 0..=16 {
        let angle = middle - half + 2. * half * step as f32 / 16.;
        let x = box_centre.0 + radius * angle.sin();
        let y = box_centre.1 - radius * angle.cos();
        reach = reach.max(((x - centre.0).powi(2) + (y - centre.1).powi(2)).sqrt());
    }
    reach + em
}

fn outline(object: &DesignObject) -> (f32, f32, f32, f32) {
    let (width, height) = object.rotated_size_mm();
    (
        object.x_mm,
        object.y_mm,
        object.x_mm + width,
        object.y_mm + height,
    )
}

impl LabelDocument {
    /// The object's display name, with its number added when another object on the label
    /// has the same name, so every entry in a list can be told apart.
    pub fn object_name(&self, object: &DesignObject) -> String {
        let name = object.display_name();
        let shared = self
            .objects
            .iter()
            .any(|other| other.id != object.id && other.display_name() == name);
        if shared && !name.ends_with(&format!("#{}", object.id)) {
            format!("{name} #{}", object.id)
        } else {
            name
        }
    }

    /// Align the chosen unlocked objects. Rotated objects are aligned by their outline.
    pub fn align(&mut self, ids: &[u64], alignment: Alignment, to: AlignTo) {
        let chosen: Vec<usize> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| ids.contains(&o.id) && !o.locked)
            .map(|(index, _)| index)
            .collect();
        if chosen.is_empty() || (to == AlignTo::Selection && chosen.len() < 2) {
            return;
        }
        let frame = match to {
            AlignTo::Label => (0., 0., self.width_mm, self.height_mm),
            AlignTo::Selection => chosen
                .iter()
                .map(|&i| outline(&self.objects[i]))
                .fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| {
                    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
                }),
        };
        for index in chosen {
            let object = &mut self.objects[index];
            let (x0, y0, x1, y1) = outline(object);
            match alignment {
                Alignment::Left => object.x_mm += frame.0 - x0,
                Alignment::Right => object.x_mm += frame.2 - x1,
                Alignment::CenterHorizontally => {
                    object.x_mm += (frame.0 + frame.2) / 2. - (x0 + x1) / 2.
                }
                Alignment::Top => object.y_mm += frame.1 - y0,
                Alignment::Bottom => object.y_mm += frame.3 - y1,
                Alignment::CenterVertically => {
                    object.y_mm += (frame.1 + frame.3) / 2. - (y0 + y1) / 2.
                }
            }
        }
    }

    /// Spread three or more unlocked objects so the gaps between them are equal. The two
    /// outermost objects stay where they are.
    pub fn distribute(&mut self, ids: &[u64], axis: Axis) {
        let mut chosen: Vec<usize> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| ids.contains(&o.id) && !o.locked)
            .map(|(index, _)| index)
            .collect();
        if chosen.len() < 3 {
            return;
        }
        let span = |o: &DesignObject| {
            let (x0, y0, x1, y1) = outline(o);
            match axis {
                Axis::Horizontal => (x0, x1),
                Axis::Vertical => (y0, y1),
            }
        };
        chosen.sort_by(|&a, &b| {
            let (a, b) = (span(&self.objects[a]), span(&self.objects[b]));
            (a.0 + a.1).total_cmp(&(b.0 + b.1))
        });
        let first = span(&self.objects[chosen[0]]).0;
        let last = span(&self.objects[*chosen.last().unwrap()]).1;
        let sizes: f32 = chosen
            .iter()
            .map(|&i| span(&self.objects[i]).1 - span(&self.objects[i]).0)
            .sum();
        let gap = (last - first - sizes) / (chosen.len() - 1) as f32;
        let mut cursor = first;
        for index in chosen {
            let (start, end) = span(&self.objects[index]);
            let object = &mut self.objects[index];
            match axis {
                Axis::Horizontal => object.x_mm += cursor - start,
                Axis::Vertical => object.y_mm += cursor - start,
            }
            cursor += end - start + gap;
        }
    }

    /// Ids of objects whose outline reaches into the printer's unprintable border, given as
    /// (left, top, right, bottom) margins in millimeters.
    pub fn objects_in_margins(&self, margins: (f32, f32, f32, f32)) -> Vec<u64> {
        let (left, top, right, bottom) = margins;
        let tolerance = 0.05;
        self.objects
            .iter()
            .filter(|o| {
                let (x0, y0, x1, y1) = outline(o);
                x0 < left - tolerance
                    || y0 < top - tolerance
                    || x1 > self.width_mm - right + tolerance
                    || y1 > self.height_mm - bottom + tolerance
            })
            .map(|o| o.id)
            .collect()
    }

    /// Move the chosen unlocked objects by a distance in millimeters.
    pub fn nudge(&mut self, ids: &[u64], dx_mm: f32, dy_mm: f32) {
        for object in self
            .objects
            .iter_mut()
            .filter(|o| ids.contains(&o.id) && !o.locked)
        {
            object.x_mm += dx_mm;
            object.y_mm += dy_mm;
        }
    }
}
// Keep whole-degree values compatible with existing integer-valued documents.
fn serialize_rotation<S: serde::Serializer>(angle: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    if angle.fract() == 0. && (0.0..=65535.0).contains(angle) {
        serializer.serialize_u16(*angle as u16)
    } else {
        serializer.serialize_f32(*angle)
    }
}

pub fn rotated_size(width: f32, height: f32, degrees: f32) -> (f32, f32) {
    let degrees = degrees.rem_euclid(360.);
    if degrees == 0. || degrees == 180. {
        return (width, height);
    }
    if degrees == 90. || degrees == 270. {
        return (height, width);
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    (
        width * cos.abs() + height * sin.abs(),
        width * sin.abs() + height * cos.abs(),
    )
}

impl DesignObject {
    pub fn rotated_size_mm(&self) -> (f32, f32) {
        rotated_size(self.width_mm, self.height_mm, self.rotation)
    }
    pub fn center_mm(&self) -> (f32, f32) {
        let (width, height) = self.rotated_size_mm();
        (self.x_mm + width / 2., self.y_mm + height / 2.)
    }
    pub fn rotate_to(&mut self, degrees: f32) {
        if !degrees.is_finite() {
            return;
        }
        let (cx, cy) = self.center_mm();
        self.rotation = degrees.rem_euclid(360.);
        let (width, height) = self.rotated_size_mm();
        self.x_mm = cx - width / 2.;
        self.y_mm = cy - height / 2.;
    }
    /// A name people recognize: the kind of object and what it says, such as
    /// "Barcode: TP-1048", or the kind and number for shapes and pictures.
    pub fn display_name(&self) -> String {
        let content = match &self.element {
            Element::Text { text, .. } => text.lines().map(str::trim).find(|l| !l.is_empty()),
            Element::Barcode { data, .. } | Element::Qr { data } => {
                Some(data.trim()).filter(|d| !d.is_empty())
            }
            Element::Shape { .. } | Element::Image { .. } => None,
        };
        match content {
            Some(content) => {
                const MAX: usize = 22;
                let short: String = if content.chars().count() > MAX {
                    content.chars().take(MAX - 1).collect::<String>() + "…"
                } else {
                    content.to_owned()
                };
                format!("{}: {short}", crate::i18n::tr(self.label()))
            }
            None => format!("{} #{}", crate::i18n::tr(self.label()), self.id),
        }
    }
    pub fn label(&self) -> &'static str {
        match &self.element {
            Element::Text { .. } => crate::i18n::tr("Text"),
            Element::Barcode { .. } => crate::i18n::tr("Barcode"),
            Element::Qr { .. } => "QR code",
            Element::Shape { kind, .. } => match kind {
                ShapeKind::Rectangle => crate::i18n::tr("Rectangle"),
                ShapeKind::Ellipse => crate::i18n::tr("Ellipse"),
                ShapeKind::Line => crate::i18n::tr("Line"),
                ShapeKind::DividerHorizontal => crate::i18n::tr("Horizontal divider"),
                ShapeKind::DividerVertical => crate::i18n::tr("Vertical divider"),
            },
            Element::Image { .. } => crate::i18n::tr("Image"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelDocument {
    pub version: u32,
    pub title: String,
    pub width_mm: f32,
    pub height_mm: f32,
    pub serial_number: u64,
    pub objects: Vec<DesignObject>,
    pub next_id: u64,
    /// Spacing of the guide grid in millimeters; snapping moves in steps of a fifth of it.
    #[serde(default = "default_grid")]
    pub grid_mm: f32,
    /// For continuous rolls: print only as long as the content, plus a bottom margin.
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_length: bool,
    #[serde(
        default = "default_auto_margin",
        skip_serializing_if = "is_default_auto_margin"
    )]
    pub auto_margin_mm: f32,
    /// Rotated printing: the canvas (`width_mm` × `height_mm`) is the label turned on its
    /// side, so wide content reads straight while you design it, and the label is rotated
    /// 90° when it prints so it fits the label stock as loaded.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rotated_printing: bool,
    /// With rotated printing, rotate counterclockwise instead of clockwise.
    #[serde(default, skip_serializing_if = "is_false")]
    pub rotate_counterclockwise: bool,
    /// Round die-cut stock: the label is the largest circle the canvas holds, and everything
    /// outside that circle prints white.
    #[serde(default, skip_serializing_if = "is_rectangle_label")]
    pub shape: LabelShape,
    /// Print every run from the same serial number. Normally the serial number moves past the
    /// last number printed, so the next print continues where the last one ended.
    #[serde(default, skip_serializing_if = "is_false")]
    pub keep_serial: bool,
}
pub const DEFAULT_AUTO_MARGIN_MM: f32 = 2.;
fn default_auto_margin() -> f32 {
    DEFAULT_AUTO_MARGIN_MM
}
fn is_default_auto_margin(value: &f32) -> bool {
    (*value - DEFAULT_AUTO_MARGIN_MM).abs() < f32::EPSILON
}
pub const DEFAULT_GRID_MM: f32 = 5.;
fn default_grid() -> f32 {
    DEFAULT_GRID_MM
}
impl LabelDocument {
    pub fn blank(width_mm: f32, height_mm: f32) -> Self {
        Self {
            version: FORMAT_VERSION,
            title: crate::i18n::tr("Untitled label").into(),
            width_mm,
            height_mm,
            serial_number: 1,
            objects: vec![],
            next_id: 1,
            grid_mm: DEFAULT_GRID_MM,
            auto_length: false,
            auto_margin_mm: DEFAULT_AUTO_MARGIN_MM,
            rotated_printing: false,
            rotate_counterclockwise: false,
            shape: LabelShape::Rectangle,
            keep_serial: false,
        }
    }
    /// Whether any text, barcode, or QR content uses `${serial}`.
    pub fn uses_serial(&self) -> bool {
        self.objects.iter().any(|o| match &o.element {
            Element::Text { text, .. } => text.contains("${serial"),
            Element::Barcode { data, .. } | Element::Qr { data } => data.contains("${serial"),
            _ => false,
        })
    }
    /// The serial number after printing `printed` labels numbered from `start` by `step`.
    pub fn serial_after(start: u64, step: u64, printed: u64) -> u64 {
        start.saturating_add(step.saturating_mul(printed))
    }
    /// The label as the printer sees it, width × length in millimeters: the canvas, or for
    /// rotated printing the canvas rotated to fit the stock.
    pub fn paper_size_mm(&self) -> (f32, f32) {
        let (w, h) = (self.width_mm, self.effective_height_mm());
        if self.rotated_printing {
            (h, w)
        } else {
            (w, h)
        }
    }
    /// Turn rotated printing on or off. The canvas turns (width and height swap) and the
    /// paper stays the same; objects keep their positions. Auto-length grows the printed
    /// length downwards, so it is turned off with rotated printing.
    pub fn set_rotated_printing(&mut self, rotated: bool) {
        if rotated == self.rotated_printing {
            return;
        }
        let height = self.effective_height_mm();
        self.height_mm = self.width_mm;
        self.width_mm = height;
        self.rotated_printing = rotated;
        if rotated {
            self.auto_length = false;
        }
    }
    /// A printer's unprintable border, given as (left, top, right, bottom) of the paper,
    /// as it falls on the canvas. With rotated printing the paper is the canvas turned
    /// clockwise (or counterclockwise), so each paper edge lands on a different canvas edge.
    pub fn border_on_canvas(&self, paper: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
        let (left, top, right, bottom) = paper;
        match (self.rotated_printing, self.rotate_counterclockwise) {
            (false, _) => paper,
            // Turning clockwise puts the canvas's top on the paper's right edge.
            (true, false) => (top, right, bottom, left),
            (true, true) => (bottom, left, top, right),
        }
    }
    /// The length that is printed: the set height, or with auto-length the lowest edge of
    /// any object plus the bottom margin (never less than 5 mm).
    pub fn effective_height_mm(&self) -> f32 {
        if !self.auto_length {
            return self.height_mm;
        }
        let lowest = self.objects.iter().map(|o| outline(o).3).fold(0., f32::max);
        (lowest + self.auto_margin_mm).clamp(5., 2000.)
    }
    /// The printed area as a circle, in millimeters: center and diameter. The circle is the
    /// largest one the canvas holds, so square stock gives a round label that fills it.
    pub fn circle_mm(&self) -> (f32, f32, f32) {
        let height = self.effective_height_mm();
        (self.width_mm / 2., height / 2., self.width_mm.min(height))
    }

    /// Ids of objects whose outline reaches outside a round die cut. Rectangle labels report
    /// nothing: objects past their edge are covered by the printable border check.
    pub fn objects_outside_shape(&self) -> Vec<u64> {
        if self.shape == LabelShape::Rectangle {
            return vec![];
        }
        let (cx, cy, diameter) = self.circle_mm();
        let radius = diameter / 2.;
        self.objects
            .iter()
            .filter(|o| {
                if let (Element::Text { text, font_pt, .. }, Some(curve)) =
                    (&o.element, o.options.curve)
                {
                    // Curved text fills a box the size of the sticker, so its corners say
                    // nothing about where the letters are: judge the arc instead.
                    return curved_text_reach(o, text, *font_pt, curve, (cx, cy)) > radius + 0.05;
                }
                let (x0, y0, x1, y1) = outline(o);
                [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                    .iter()
                    .any(|&(x, y)| (x - cx).powi(2) + (y - cy).powi(2) > radius * radius + 0.05)
            })
            .map(|o| o.id)
            .collect()
    }

    /// Choose the die-cut shape. Round stock is a fixed square, so auto-length is turned off
    /// and the canvas is squared to its shorter side; objects keep their positions.
    pub fn set_shape(&mut self, shape: LabelShape) {
        self.shape = shape;
        if shape == LabelShape::Circle {
            self.auto_length = false;
            let side = self.width_mm.min(self.height_mm);
            self.width_mm = side;
            self.height_mm = side;
        }
    }

    pub fn add(
        &mut self,
        element: Element,
        x_mm: f32,
        y_mm: f32,
        width_mm: f32,
        height_mm: f32,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.objects.push(DesignObject {
            id,
            x_mm,
            y_mm,
            width_mm,
            height_mm,
            rotation: 0.,
            element,
            locked: false,
            flip_x: false,
            flip_y: false,
            options: ObjectOptions::default(),
        });
        id
    }
    pub fn validate(&self) -> Result<()> {
        if self.version != FORMAT_VERSION {
            bail!(
                "{}",
                crate::i18n::trf!(
                    "Unsupported .thermalprint version {version}",
                    version = self.version
                )
            );
        }
        if self.title.len() > 256 || self.objects.len() > 1000 {
            bail!("{}", crate::i18n::tr("Design exceeds document limits"));
        }
        if ![self.width_mm, self.height_mm]
            .iter()
            .all(|v| v.is_finite() && *v > 0. && *v <= 2000.)
        {
            bail!("{}", crate::i18n::tr("Invalid label dimensions"));
        }
        if !self.grid_mm.is_finite() || !(0.5..=50.).contains(&self.grid_mm) {
            bail!("{}", crate::i18n::tr("Invalid grid size"));
        }
        if !self.auto_margin_mm.is_finite() || !(0. ..=50.).contains(&self.auto_margin_mm) {
            bail!("{}", crate::i18n::tr("Invalid bottom margin"));
        }
        let mut seen = std::collections::HashSet::new();
        for o in &self.objects {
            o.options.validate()?;
            if !seen.insert(o.id)
                || ![o.x_mm, o.y_mm, o.width_mm, o.height_mm]
                    .iter()
                    .all(|v| v.is_finite())
                || o.width_mm <= 0.
                || o.height_mm <= 0.
                || o.width_mm > 2000.
                || o.height_mm > 2000.
                || !o.rotation.is_finite()
            {
                bail!("{}", crate::i18n::tr("Invalid design object"));
            }
            match &o.element {
                Element::Text { text, font_pt, .. }
                    if text.len() > 20000
                        || !font_pt.is_finite()
                        || !(3.0..=300.0).contains(font_pt) =>
                {
                    bail!("{}", crate::i18n::tr("Invalid text object"))
                }
                Element::Barcode { data, .. } | Element::Qr { data } if data.len() > 2048 => {
                    bail!("{}", crate::i18n::tr("Barcode data is too long"))
                }
                Element::Shape { stroke_mm, .. }
                    if !stroke_mm.is_finite() || !(0.05..=20.0).contains(stroke_mm) =>
                {
                    bail!("{}", crate::i18n::tr("Invalid line width"))
                }
                Element::Image { data_base64 } if data_base64.len() > 12_000_000 => {
                    bail!(
                        "{}",
                        crate::i18n::tr("Embedded image exceeds the 9 MB limit")
                    )
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        if std::fs::metadata(path)?.len() > 16_000_000 {
            bail!("{}", crate::i18n::tr("Design file exceeds 16 MB"));
        }
        let d: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        d.validate()?;
        Ok(d)
    }
}
/// The diameters round die-cut stock is sold in, as the label and its menu name them. The Label
/// Designer's size menu and Print Center's output sizes both read this list, so the two can
/// never offer different sizes. Any other diameter is typed into the Diameter field.
pub const ROUND_STOCK_MM: &[(&str, f32)] = &[
    ("1 in (25.4 mm)", 25.4),
    ("1.5 in (38.1 mm)", 38.1),
    ("2 in (50.8 mm)", 50.8),
    ("2.25 in (57.2 mm)", 57.15),
    ("2.5 in (63.5 mm)", 63.5),
    ("3 in (76.2 mm)", 76.2),
    ("3.5 in (88.9 mm)", 88.9),
    ("4 in (101.6 mm)", 101.6),
];

#[derive(Clone)]
pub struct Template {
    pub name: &'static str,
    pub description: &'static str,
    pub width_mm: f32,
    pub height_mm: f32,
}
pub const TEMPLATES: &[Template] = &[
    Template {
        name: "Blank custom",
        description: "Start with an empty canvas",
        width_mm: 101.6,
        height_mm: 152.4,
    },
    Template {
        name: "Shipping 4 × 6",
        description: "Custom shipment address layout",
        width_mm: 101.6,
        height_mm: 152.4,
    },
    Template {
        name: "Return address",
        description: "Compact sender details",
        width_mm: 50.8,
        height_mm: 25.4,
    },
    Template {
        name: "Product barcode",
        description: "Product name and Code 128",
        width_mm: 50.8,
        height_mm: 25.4,
    },
    Template {
        name: "Inventory",
        description: "Item and stock code",
        width_mm: 76.2,
        height_mm: 50.8,
    },
    Template {
        name: "QR code",
        description: "Scannable URL or text",
        width_mm: 50.8,
        height_mm: 50.8,
    },
    Template {
        name: "Asset tracking",
        description: "Asset name and code",
        width_mm: 76.2,
        height_mm: 38.1,
    },
    Template {
        name: "Shelf",
        description: "Large location text",
        width_mm: 101.6,
        height_mm: 50.8,
    },
    Template {
        name: "Price tag",
        description: "Product and price",
        width_mm: 50.8,
        height_mm: 25.4,
    },
    Template {
        name: "Name label",
        description: "Large centered name",
        width_mm: 76.2,
        height_mm: 38.1,
    },
    Template {
        name: "Fragile",
        description: "Handling warning",
        width_mm: 101.6,
        height_mm: 50.8,
    },
    Template {
        name: "Cable flag",
        description: "Matching cable IDs on both sides of a fold",
        width_mm: 76.2,
        height_mm: 25.4,
    },
    Template {
        name: "Price and barcode",
        description: "Product, price, and scannable stock code",
        width_mm: 76.2,
        height_mm: 50.8,
    },
    Template {
        name: "Shelf barcode",
        description: "Shelf location with a stock barcode",
        width_mm: 101.6,
        height_mm: 38.1,
    },
    Template {
        name: "Small product QR",
        description: "Compact product details and QR code",
        width_mm: 38.1,
        height_mm: 25.4,
    },
    Template {
        name: "Round 2 in",
        description: "Round product sticker with a QR code",
        width_mm: 50.8,
        height_mm: 50.8,
    },
    Template {
        name: "Round rim text",
        description: "Round sticker with lettering along the rim",
        width_mm: 50.8,
        height_mm: 50.8,
    },
];
/// Add text that follows an arc, in a box the size of the whole label so no letter is clipped.
fn add_curved_text(d: &mut LabelDocument, body: &str, pt: f32, bold: bool, curve: TextCurve) {
    let (width_mm, height_mm) = (d.width_mm, d.height_mm);
    let id = d.add(
        Element::Text {
            text: body.to_owned(),
            font_pt: pt,
            bold,
            align: TextAlign::Center,
        },
        0.,
        0.,
        width_mm,
        height_mm,
    );
    if let Some(object) = d.objects.iter_mut().find(|object| object.id == id) {
        object.options.curve = Some(curve);
    }
}
pub fn from_template(index: usize) -> LabelDocument {
    let t = &TEMPLATES[index.min(TEMPLATES.len() - 1)];
    let mut d = LabelDocument::blank(t.width_mm, t.height_mm);
    d.title = crate::i18n::tr(t.name).into();
    let width = d.width_mm;
    let text = |s: &str, size: f32, bold: bool, align: TextAlign| Element::Text {
        text: s.into(),
        font_pt: size,
        bold,
        align,
    };
    let code = |s: &str| Element::Barcode {
        kind: BarcodeKind::Code128,
        data: s.into(),
        show_text: true,
    };
    match index {
        1 => {
            d.add(
                text(
                    crate::i18n::tr("CUSTOM SHIPPING LABEL · NOT POSTAGE"),
                    8.,
                    true,
                    TextAlign::Center,
                ),
                4.,
                3.,
                width - 8.,
                7.,
            );
            d.add(
                text(
                    crate::i18n::tr("FROM\nYour name\nStreet address\nCity, region ZIP"),
                    10.,
                    false,
                    TextAlign::Left,
                ),
                6.,
                15.,
                width - 12.,
                32.,
            );
            d.add(
                Element::Shape {
                    kind: ShapeKind::DividerHorizontal,
                    stroke_mm: 0.4,
                    filled: false,
                },
                6.,
                50.,
                width - 12.,
                1.,
            );
            d.add(
                text(
                    crate::i18n::tr("SHIP TO\nRecipient name\nStreet address\nCity, region ZIP"),
                    16.,
                    true,
                    TextAlign::Left,
                ),
                6.,
                57.,
                width - 12.,
                48.,
            );
            d.add(
                text(
                    crate::i18n::tr(
                        "Add your own reference or QR code. This label is not carrier postage.",
                    ),
                    8.,
                    false,
                    TextAlign::Center,
                ),
                6.,
                120.,
                width - 12.,
                18.,
            );
        }
        2 => {
            d.add(
                text(
                    crate::i18n::tr("Your name\nStreet address\nCity, region ZIP"),
                    9.,
                    false,
                    TextAlign::Left,
                ),
                3.,
                3.,
                width - 6.,
                19.,
            );
        }
        3 => {
            d.add(
                text(
                    crate::i18n::tr("PRODUCT NAME"),
                    12.,
                    true,
                    TextAlign::Center,
                ),
                3.,
                2.,
                width - 6.,
                6.,
            );
            d.add(code("SKU-001"), 4., 9., width - 8., 13.);
        }
        4 | 6 => {
            d.add(
                text(
                    if index == 4 {
                        crate::i18n::tr("INVENTORY ITEM")
                    } else {
                        crate::i18n::tr("ASSET NAME")
                    },
                    13.,
                    true,
                    TextAlign::Left,
                ),
                4.,
                3.,
                width - 8.,
                10.,
            );
            d.add(code("ASSET-001"), 5., 17., width - 10., 20.);
        }
        5 => {
            d.add(
                Element::Qr {
                    data: "https://example.com".into(),
                },
                8.,
                6.,
                width - 16.,
                width - 16.,
            );
        }
        7 => {
            d.add(
                text(
                    crate::i18n::tr("AISLE A · BIN 01"),
                    22.,
                    true,
                    TextAlign::Center,
                ),
                5.,
                14.,
                width - 10.,
                20.,
            );
        }
        8 => {
            d.add(
                text(crate::i18n::tr("PRODUCT NAME"), 10., false, TextAlign::Left),
                3.,
                3.,
                width - 6.,
                7.,
            );
            d.add(
                text(crate::i18n::tr("$9.99"), 22., true, TextAlign::Right),
                3.,
                11.,
                width - 6.,
                11.,
            );
        }
        9 => {
            d.add(
                text(crate::i18n::tr("YOUR NAME"), 24., true, TextAlign::Center),
                4.,
                9.,
                width - 8.,
                20.,
            );
        }
        11 => {
            d.add(
                text(crate::i18n::tr("CABLE A-01"), 12., true, TextAlign::Center),
                2.,
                7.,
                32.,
                9.,
            );
            d.add(
                text(crate::i18n::tr("CABLE A-01"), 12., true, TextAlign::Center),
                42.,
                7.,
                32.,
                9.,
            );
            d.add(
                Element::Shape {
                    kind: ShapeKind::DividerVertical,
                    stroke_mm: 0.2,
                    filled: false,
                },
                38.,
                2.,
                0.5,
                21.,
            );
        }
        12 => {
            d.add(
                text(crate::i18n::tr("PRODUCT NAME"), 12., true, TextAlign::Left),
                3.,
                3.,
                70.,
                8.,
            );
            d.add(
                text(crate::i18n::tr("$9.99"), 22., true, TextAlign::Right),
                3.,
                13.,
                70.,
                12.,
            );
            d.add(code("SKU-001"), 4., 29., 68., 17.);
        }
        13 => {
            d.add(
                text(
                    crate::i18n::tr("AISLE A · BIN 01"),
                    18.,
                    true,
                    TextAlign::Center,
                ),
                3.,
                2.,
                95.,
                10.,
            );
            d.add(code("BIN-A-01"), 5., 16., 91., 17.);
        }
        16 => {
            // Lettering that follows the rim of a 2 in circle sticker.
            d.set_shape(LabelShape::Circle);
            add_curved_text(
                &mut d,
                "THERMALPRINT",
                7.5,
                true,
                TextCurve {
                    radius_mm: 22.,
                    start_deg: -62.,
                    end_deg: 62.,
                },
            );
            add_curved_text(
                &mut d,
                "ROUND LABEL",
                6.,
                false,
                TextCurve {
                    radius_mm: 22.,
                    start_deg: 242.,
                    end_deg: 118.,
                },
            );
        }
        15 => {
            // Round die-cut stock: everything outside the 2 in circle prints white.
            d.set_shape(LabelShape::Circle);
            d.add(
                Element::Qr {
                    data: "https://example.com".into(),
                },
                13.4,
                6.,
                24.,
                24.,
            );
            d.add(
                text("SKU-001", 9., false, TextAlign::Center),
                8.,
                34.,
                34.8,
                6.,
            );
        }
        14 => {
            d.add(
                text(crate::i18n::tr("PRODUCT"), 8., true, TextAlign::Left),
                2.,
                2.,
                34.,
                5.,
            );
            d.add(
                Element::Qr {
                    data: "SKU-001".into(),
                },
                2.,
                8.,
                15.,
                15.,
            );
            d.add(
                text("SKU-001", 7., false, TextAlign::Left),
                19.,
                10.,
                17.,
                8.,
            );
        }
        10 => {
            d.add(
                text(
                    crate::i18n::tr("FRAGILE\nHANDLE WITH CARE"),
                    24.,
                    true,
                    TextAlign::Center,
                ),
                4.,
                9.,
                width - 8.,
                34.,
            );
        }
        _ => {}
    }
    // Translations are longer than English: let template text shrink to stay in its box.
    for object in &mut d.objects {
        if matches!(object.element, Element::Text { .. }) {
            object.options.fit = true;
        }
    }
    d
}
#[derive(Clone, Debug)]
pub struct OpenDesign {
    pub document: LabelDocument,
    pub path: Option<PathBuf>,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn templates_round_trip() {
        for i in 0..TEMPLATES.len() {
            let d = from_template(i);
            d.validate().unwrap();
            let bytes = serde_json::to_vec(&d).unwrap();
            let read: LabelDocument = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(d, read);
        }
    }
    #[test]
    fn curved_text_saves_loads_and_is_validated() {
        let doc = from_template(16);
        assert_eq!(
            doc.objects
                .iter()
                .filter(|object| object.options.curve.is_some())
                .count(),
            2,
            "both rim texts follow an arc"
        );
        let saved = serde_json::to_value(&doc).unwrap();
        let loaded: LabelDocument = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(serde_json::to_value(&loaded).unwrap(), saved);
        // A design saved before curves existed carries no curve and stays straight.
        let straight = serde_json::json!({
            "version": 1, "title": "t", "width_mm": 50.8, "height_mm": 50.8,
            "serial_number": 1, "objects": [{
                "id": 1, "x_mm": 0.0, "y_mm": 0.0, "width_mm": 50.8, "height_mm": 10.0,
                "rotation": 0.0, "element": {
                    "type": "Text", "text": "x", "font_pt": 10.0, "bold": false,
                    "align": "Center"
                }, "options": {"fit": true}
            }], "next_id": 2
        });
        let older: LabelDocument = serde_json::from_value(straight).unwrap();
        assert_eq!(older.objects[0].options.curve, None);

        let mut bad = LabelDocument::blank(50.8, 50.8);
        bad.add(
            Element::Text {
                text: "x".into(),
                font_pt: 10.,
                bold: false,
                align: TextAlign::Center,
            },
            0.,
            0.,
            50.,
            50.,
        );
        bad.objects[0].options.curve = Some(TextCurve {
            radius_mm: 0.,
            ..TextCurve::default()
        });
        assert!(bad.validate().is_err(), "a radius of zero is refused");
        bad.objects[0].options.curve = Some(TextCurve {
            start_deg: 30.,
            end_deg: 30.2,
            ..TextCurve::default()
        });
        assert!(
            bad.validate().is_err(),
            "an arc under one degree is refused"
        );
        bad.objects[0].options.curve = Some(TextCurve::default());
        bad.validate().unwrap();
    }

    #[test]
    fn the_round_stock_list_covers_every_size_these_rolls_are_sold_in() {
        assert_eq!(ROUND_STOCK_MM.len(), 8);
        assert_eq!(ROUND_STOCK_MM.first().unwrap().1, 25.4);
        assert_eq!(ROUND_STOCK_MM.last().unwrap().1, 101.6);
        for &(name, mm) in ROUND_STOCK_MM {
            assert!((25.4..=101.6).contains(&mm), "{name}");
            let mut doc = LabelDocument::blank(mm, mm);
            doc.set_shape(LabelShape::Circle);
            doc.validate().unwrap();
            assert_eq!(doc.circle_mm(), (mm / 2., mm / 2., mm), "{name}");
        }
    }

    #[test]
    fn curved_text_is_judged_by_its_letters_not_its_box() {
        let doc = from_template(16);
        assert!(
            doc.objects_outside_shape().is_empty(),
            "rim lettering sits inside the circle"
        );
        let mut far = from_template(16);
        for object in &mut far.objects {
            if let Some(curve) = object.options.curve.as_mut() {
                curve.radius_mm = 30.;
            }
        }
        assert_eq!(
            far.objects_outside_shape().len(),
            2,
            "an arc that crosses the die cut is still named"
        );
    }

    #[test]
    fn the_round_template_is_a_two_inch_circle_whose_content_stays_inside() {
        let index = TEMPLATES
            .iter()
            .position(|template| template.name == "Round 2 in")
            .expect("the round template is offered");
        let doc = from_template(index);
        assert_eq!(doc.shape, LabelShape::Circle);
        assert_eq!((doc.width_mm, doc.height_mm), (50.8, 50.8));
        assert_eq!(doc.circle_mm(), (25.4, 25.4, 50.8));
        assert!(
            doc.objects_outside_shape().is_empty(),
            "template content stays inside the circle"
        );
        doc.validate().unwrap();
    }

    #[test]
    fn rejects_nonfinite_geometry() {
        let mut d = LabelDocument::blank(50.8, 25.4);
        d.add(Element::Qr { data: "abc".into() }, f32::NAN, 1., 5., 5.);
        assert!(d.validate().is_err());
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::*;

    #[test]
    fn fractional_rotation_round_trips_and_keeps_the_center_fixed() {
        let mut doc = from_template(0);
        doc.add(
            Element::Shape {
                kind: ShapeKind::Rectangle,
                stroke_mm: 0.4,
                filled: true,
            },
            20.,
            30.,
            40.,
            10.,
        );
        let object = &mut doc.objects[0];
        let center = object.center_mm();
        object.rotate_to(37.25);
        assert_eq!(object.rotation, 37.25);
        let rotated_center = object.center_mm();
        assert!((center.0 - rotated_center.0).abs() < 0.0001);
        assert!((center.1 - rotated_center.1).abs() < 0.0001);
        doc.validate().unwrap();
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<LabelDocument>(&json).unwrap(), doc);
        doc.objects[0].rotate_to(-12.5);
        assert_eq!(doc.objects[0].rotation, 347.5);
    }

    #[test]
    fn whole_degree_serialization_remains_compatible_and_nonfinite_angles_are_rejected() {
        let mut doc = from_template(1);
        doc.objects[0].rotation = 90.;
        let json = serde_json::to_value(&doc).unwrap();
        assert_eq!(json["objects"][0]["rotation"].as_u64(), Some(90));
        assert_eq!(
            serde_json::from_value::<LabelDocument>(json)
                .unwrap()
                .objects[0]
                .rotation,
            90.
        );
        doc.objects[0].rotation = f32::NAN;
        assert!(doc.validate().is_err());
        doc.objects[0].rotation = f32::INFINITY;
        assert!(doc.validate().is_err());
    }
}

#[cfg(test)]
mod arrangement_tests {
    use super::*;

    fn rect(doc: &mut LabelDocument, x: f32, y: f32, w: f32, h: f32) -> u64 {
        doc.add(
            Element::Shape {
                kind: ShapeKind::Rectangle,
                stroke_mm: 0.4,
                filled: false,
            },
            x,
            y,
            w,
            h,
        )
    }
    fn bounds(doc: &LabelDocument, id: u64) -> (f32, f32, f32, f32) {
        outline(doc.objects.iter().find(|o| o.id == id).unwrap())
    }

    #[test]
    fn objects_align_to_each_edge_and_center_of_the_selection() {
        let mut doc = LabelDocument::blank(100., 100.);
        let (a, b) = (
            rect(&mut doc, 10., 20., 10., 10.),
            rect(&mut doc, 40., 50., 20., 5.),
        );
        let both = [a, b];
        doc.align(&both, Alignment::Left, AlignTo::Selection);
        assert_eq!((bounds(&doc, a).0, bounds(&doc, b).0), (10., 10.));
        doc.align(&both, Alignment::Right, AlignTo::Selection);
        assert_eq!((bounds(&doc, a).2, bounds(&doc, b).2), (30., 30.));
        doc.align(&both, Alignment::Top, AlignTo::Selection);
        assert_eq!((bounds(&doc, a).1, bounds(&doc, b).1), (20., 20.));
        doc.align(&both, Alignment::Bottom, AlignTo::Selection);
        assert_eq!((bounds(&doc, a).3, bounds(&doc, b).3), (30., 30.));
        doc.align(&both, Alignment::CenterVertically, AlignTo::Selection);
        let (ay, by) = (bounds(&doc, a), bounds(&doc, b));
        assert_eq!((ay.1 + ay.3) / 2., (by.1 + by.3) / 2.);
    }

    #[test]
    fn centering_on_the_label_works_for_one_object_and_uses_the_rotated_outline() {
        let mut doc = LabelDocument::blank(100., 60.);
        let id = rect(&mut doc, 0., 0., 20., 10.);
        doc.align(&[id], Alignment::CenterHorizontally, AlignTo::Label);
        doc.align(&[id], Alignment::CenterVertically, AlignTo::Label);
        assert_eq!(bounds(&doc, id), (40., 25., 60., 35.));
        doc.objects[0].rotate_to(90.);
        doc.align(&[id], Alignment::CenterHorizontally, AlignTo::Label);
        doc.align(&[id], Alignment::CenterVertically, AlignTo::Label);
        assert_eq!(bounds(&doc, id), (45., 20., 55., 40.));
        // Aligning a single object to its own selection does nothing.
        doc.align(&[id], Alignment::Left, AlignTo::Selection);
        assert_eq!(bounds(&doc, id), (45., 20., 55., 40.));
    }

    #[test]
    fn distributing_equalizes_the_gaps_and_keeps_the_outer_objects() {
        let mut doc = LabelDocument::blank(200., 50.);
        let a = rect(&mut doc, 0., 0., 10., 10.);
        let b = rect(&mut doc, 20., 0., 30., 10.);
        let c = rect(&mut doc, 70., 0., 10., 10.);
        doc.distribute(&[a, b, c], Axis::Horizontal);
        let (ab, bb, cb) = (bounds(&doc, a), bounds(&doc, b), bounds(&doc, c));
        assert_eq!((ab.0, cb.2), (0., 80.), "outer objects stay put");
        assert!((bb.0 - ab.2 - (cb.0 - bb.2)).abs() < 1e-4, "equal gaps");
        // Two objects cannot be distributed.
        let before = doc.clone();
        doc.distribute(&[a, b], Axis::Horizontal);
        assert_eq!(doc, before);
    }

    #[test]
    fn objects_touching_the_unprintable_border_are_reported() {
        let mut doc = LabelDocument::blank(100., 60.);
        let inside = rect(&mut doc, 5., 5., 10., 10.);
        let left_edge = rect(&mut doc, 1., 20., 10., 10.);
        let bottom_edge = rect(&mut doc, 20., 52., 10., 8.);
        let margins = (2.5, 2.5, 2.5, 2.0);
        assert_eq!(doc.objects_in_margins(margins), [left_edge, bottom_edge]);
        assert!(!doc.objects_in_margins(margins).contains(&inside));
        assert!(doc.objects_in_margins((0., 0., 0., 0.)).is_empty());
    }

    #[test]
    fn a_round_label_squares_the_canvas_and_keeps_a_fixed_length() {
        let mut doc = LabelDocument::blank(101.6, 50.8);
        doc.auto_length = true;
        doc.set_shape(LabelShape::Circle);
        assert_eq!(doc.shape, LabelShape::Circle);
        assert_eq!((doc.width_mm, doc.height_mm), (50.8, 50.8));
        assert!(!doc.auto_length, "round stock is a fixed length");
        assert_eq!(doc.circle_mm(), (25.4, 25.4, 50.8));
        doc.set_shape(LabelShape::Rectangle);
        assert_eq!((doc.width_mm, doc.height_mm), (50.8, 50.8));
    }

    #[test]
    fn round_labels_report_objects_that_reach_outside_the_circle() {
        let mut doc = LabelDocument::blank(50.8, 50.8);
        doc.set_shape(LabelShape::Circle);
        let centered = rect(&mut doc, 15., 15., 20., 20.);
        let corner = rect(&mut doc, 0., 0., 12., 12.);
        assert_eq!(doc.objects_outside_shape(), [corner]);
        assert!(!doc.objects_outside_shape().contains(&centered));
        doc.set_shape(LabelShape::Rectangle);
        assert!(doc.objects_outside_shape().is_empty());
    }

    #[test]
    fn every_diameter_sold_for_round_stock_is_supported() {
        for mm in [50.8_f32, 57.15, 63.5, 76.2, 101.6] {
            let mut doc = LabelDocument::blank(mm, mm);
            doc.set_shape(LabelShape::Circle);
            assert_eq!(doc.circle_mm(), (mm / 2., mm / 2., mm));
            doc.validate().unwrap();
        }
    }

    #[test]
    fn rectangle_labels_are_saved_without_a_shape_and_older_files_load_as_rectangles() {
        let doc = LabelDocument::blank(50., 30.);
        assert!(!serde_json::to_string(&doc).unwrap().contains("shape"));
        let old = r#"{"version":1,"title":"t","width_mm":50.0,"height_mm":50.0,"serial_number":1,"objects":[],"next_id":1}"#;
        let loaded: LabelDocument = serde_json::from_str(old).unwrap();
        assert_eq!(loaded.shape, LabelShape::Rectangle);
        let mut round = doc.clone();
        round.set_shape(LabelShape::Circle);
        let back: LabelDocument =
            serde_json::from_str(&serde_json::to_string(&round).unwrap()).unwrap();
        assert_eq!(back, round);
    }

    #[test]
    fn locked_objects_are_never_moved() {
        let mut doc = LabelDocument::blank(100., 100.);
        let (a, b) = (
            rect(&mut doc, 10., 10., 10., 10.),
            rect(&mut doc, 50., 50., 10., 10.),
        );
        doc.objects[1].locked = true;
        doc.align(&[a, b], Alignment::Left, AlignTo::Label);
        assert_eq!(bounds(&doc, b).0, 50.);
        assert_eq!(bounds(&doc, a).0, 0.);
        doc.nudge(&[a, b], 1., 2.);
        assert_eq!((bounds(&doc, a).0, bounds(&doc, a).1), (1., 12.));
        assert_eq!((bounds(&doc, b).0, bounds(&doc, b).1), (50., 50.));
    }

    #[test]
    fn older_files_load_and_new_options_survive_a_round_trip() {
        let old = r#"{"version":1,"title":"t","width_mm":50.0,"height_mm":30.0,"serial_number":1,"objects":[{"id":1,"x_mm":1.0,"y_mm":1.0,"width_mm":10.0,"height_mm":5.0,"rotation":0,"element":{"type":"Text","text":"x","font_pt":10.0,"bold":false,"align":"Left"}}],"next_id":2}"#;
        let doc: LabelDocument = serde_json::from_str(old).unwrap();
        doc.validate().unwrap();
        assert_eq!(
            (
                doc.grid_mm,
                doc.objects[0].locked,
                doc.objects[0].options.clone()
            ),
            (5., false, ObjectOptions::default())
        );
        let mut changed = doc.clone();
        changed.objects[0].locked = true;
        changed.objects[0].flip_x = true;
        changed.objects[0].options.wrap = true;
        changed.objects[0].options.image_mode = ImageMode::Dither;
        changed.grid_mm = 2.;
        let back: LabelDocument =
            serde_json::from_str(&serde_json::to_string(&changed).unwrap()).unwrap();
        assert_eq!(back, changed);
        let plain = serde_json::to_string(&doc).unwrap();
        assert!(
            !plain.contains("locked") && !plain.contains("options"),
            "defaults are not written"
        );
    }

    #[test]
    fn out_of_range_options_are_rejected() {
        let mut doc = LabelDocument::blank(50., 30.);
        let id = rect(&mut doc, 1., 1., 5., 5.);
        doc.objects
            .iter_mut()
            .find(|o| o.id == id)
            .unwrap()
            .options
            .line_spacing = 9.;
        assert!(doc.validate().is_err());
        doc.objects[0].options.line_spacing = 1.;
        doc.grid_mm = 0.;
        assert!(doc.validate().is_err());
    }
}

#[cfg(test)]
mod rotated_printing_tests {
    use super::*;

    #[test]
    fn rotated_printing_turns_the_canvas_but_not_the_paper() {
        let mut doc = LabelDocument::blank(101.6, 152.4);
        doc.auto_length = true;
        doc.add(
            Element::Shape {
                kind: ShapeKind::Rectangle,
                stroke_mm: 0.5,
                filled: false,
            },
            0.,
            0.,
            10.,
            150.,
        );
        let paper = doc.paper_size_mm();
        doc.set_rotated_printing(true);
        assert!(doc.rotated_printing && !doc.auto_length);
        assert_eq!((doc.width_mm, doc.height_mm), (paper.1, paper.0));
        assert_eq!(doc.paper_size_mm(), paper);
        // Objects stay where they were; only the canvas turns.
        assert_eq!((doc.objects[0].x_mm, doc.objects[0].y_mm), (0., 0.));
        doc.set_rotated_printing(true);
        assert_eq!(doc.paper_size_mm(), paper);
        doc.set_rotated_printing(false);
        assert_eq!((doc.width_mm, doc.height_mm), paper);
    }

    #[test]
    fn the_printer_border_lands_on_the_matching_canvas_edges() {
        let paper = (1., 2., 3., 4.); // left, top, right, bottom of the printed label
        let mut doc = LabelDocument::blank(152.4, 101.6);
        assert_eq!(doc.border_on_canvas(paper), paper);
        doc.rotated_printing = true;
        // Turned clockwise to print: canvas left → paper top, canvas top → paper right,
        // canvas right → paper bottom, canvas bottom → paper left.
        assert_eq!(doc.border_on_canvas(paper), (2., 3., 4., 1.));
        doc.rotate_counterclockwise = true;
        assert_eq!(doc.border_on_canvas(paper), (4., 1., 2., 3.));
    }

    #[test]
    fn unrotated_files_are_saved_as_before_and_rotated_printing_survives_a_round_trip() {
        let doc = LabelDocument::blank(101.6, 152.4);
        let json = serde_json::to_string(&doc).unwrap();
        assert!(!json.contains("rotated_printing") && !json.contains("rotate_counterclockwise"));
        let mut rotated = doc.clone();
        rotated.set_rotated_printing(true);
        rotated.rotate_counterclockwise = true;
        let json = serde_json::to_string(&rotated).unwrap();
        assert_eq!(
            serde_json::from_str::<LabelDocument>(&json).unwrap(),
            rotated
        );
    }
}

#[cfg(test)]
mod naming_tests {
    use super::*;

    #[test]
    fn objects_are_named_by_what_they_say_and_numbered_only_when_names_repeat() {
        let mut doc = LabelDocument::blank(100., 100.);
        let text = |text: &str| Element::Text {
            text: text.into(),
            font_pt: 12.,
            bold: false,
            align: TextAlign::Left,
        };
        let title = doc.add(text("\n  NORTHLINE STUDIO \nSecond line"), 0., 0., 10., 10.);
        let code = doc.add(
            Element::Barcode {
                kind: BarcodeKind::Code128,
                data: "A very long product reference code".into(),
                show_text: true,
            },
            0.,
            0.,
            10.,
            10.,
        );
        let box_id = doc.add(
            Element::Shape {
                kind: ShapeKind::Rectangle,
                stroke_mm: 0.4,
                filled: false,
            },
            0.,
            0.,
            10.,
            10.,
        );
        let first = doc.add(text("FROM"), 0., 0., 10., 10.);
        let second = doc.add(text("FROM"), 0., 0., 10., 10.);
        let name = |id| doc.object_name(doc.objects.iter().find(|o| o.id == id).unwrap());
        assert_eq!(name(title), "Text: NORTHLINE STUDIO");
        assert_eq!(name(code), "Barcode: A very long product r…");
        assert_eq!(name(box_id), format!("Rectangle #{box_id}"));
        assert_eq!(name(first), format!("Text: FROM #{first}"));
        assert_eq!(name(second), format!("Text: FROM #{second}"));
    }
}
