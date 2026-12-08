//! MaxiCode (ISO/IEC 16023) symbols, as UPS prints on its shipping labels: modes 2 and 3
//! with a structured carrier message (postal code, country, and class of service), and
//! mode 4 for any text. The bit positions and character sets follow the MaxiCode decoder of
//! ZXing (Apache License 2.0), which also checks every symbol in the tests, so what is
//! encoded here is exactly what a scanner reads back.
use anyhow::{Result, bail};
use std::sync::LazyLock;

/// Columns and rows of the module grid. Odd rows are shifted right by half a module.
pub const COLUMNS: usize = 30;
pub const ROWS: usize = 33;

/// Nominal symbol width in millimeters, including the half-module shift of odd rows.
pub const WIDTH_MM: f32 = 28.14;

/// A symbol: `modules[row][column]` is dark. The finder pattern in the middle is not part of
/// the grid; [`draw`] adds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub modules: [[bool; COLUMNS]; ROWS],
}

/// The carrier fields of modes 2 and 3.
#[derive(Clone, Debug, PartialEq)]
pub struct Primary {
    /// Up to 9 digits (mode 2) or 6 letters and digits (mode 3).
    pub postal_code: String,
    pub country: u16,
    pub service_class: u16,
}

// Positions of each field's bits in the primary message, counted from 1, most significant
// bit first.
const COUNTRY_BITS: [u8; 10] = [53, 54, 43, 44, 45, 46, 47, 48, 37, 38];
const SERVICE_CLASS_BITS: [u8; 10] = [55, 56, 57, 58, 59, 60, 49, 50, 51, 52];
const POSTCODE_2_LENGTH_BITS: [u8; 6] = [39, 40, 41, 42, 31, 32];
const POSTCODE_2_BITS: [u8; 30] = [
    33, 34, 35, 36, 25, 26, 27, 28, 29, 30, 19, 20, 21, 22, 23, 24, 13, 14, 15, 16, 17, 18, 7, 8,
    9, 10, 11, 12, 1, 2,
];
const POSTCODE_3_BITS: [[u8; 6]; 6] = [
    [39, 40, 41, 42, 31, 32],
    [33, 34, 35, 36, 25, 26],
    [27, 28, 29, 30, 19, 20],
    [21, 22, 23, 24, 13, 14],
    [15, 16, 17, 18, 7, 8],
    [9, 10, 11, 12, 1, 2],
];

/// Grid positions that are always dark: the orientation marks around the finder pattern.
const ORIENTATION: [(usize, usize); 7] = [
    (9, 17),
    (10, 17),
    (10, 18),
    (16, 7),
    (16, 21),
    (22, 11),
    (23, 16),
];

// Function characters of the code sets, from the private use area so they never clash with text.
const SHIFT_A: char = '\u{FFF0}';
const SHIFT_B: char = '\u{FFF1}';
const SHIFT_C: char = '\u{FFF2}';
const SHIFT_D: char = '\u{FFF3}';
const SHIFT_E: char = '\u{FFF4}';
const TWO_SHIFT_A: char = '\u{FFF5}';
const THREE_SHIFT_A: char = '\u{FFF6}';
const LATCH_A: char = '\u{FFF7}';
const LATCH_B: char = '\u{FFF8}';
const LOCK: char = '\u{FFF9}';
const ECI: char = '\u{FFFA}';
const NS: char = '\u{FFFB}';
const PAD: char = '\u{FFFC}';

/// The five code sets, A to E: each character's position is its value.
static SETS: LazyLock<[Vec<char>; 5]> = LazyLock::new(|| {
    let (fs, gs, rs) = ('\u{1C}', '\u{1D}', '\u{1E}');
    let a = format!(
        "\rABCDEFGHIJKLMNOPQRSTUVWXYZ{ECI}{fs}{gs}{rs}{NS} {PAD}\"#$%&'()*+,-./0123456789:{SHIFT_B}{SHIFT_C}{SHIFT_D}{SHIFT_E}{LATCH_B}"
    );
    let b = format!(
        "`abcdefghijklmnopqrstuvwxyz{ECI}{fs}{gs}{rs}{NS}{{{PAD}}}~\u{7F};<=>?[\\]^_ ,./:@!|{PAD}{TWO_SHIFT_A}{THREE_SHIFT_A}{PAD}{SHIFT_A}{SHIFT_C}{SHIFT_D}{SHIFT_E}{LATCH_A}"
    );
    let c = format!(
        "\u{C0}\u{C1}\u{C2}\u{C3}\u{C4}\u{C5}\u{C6}\u{C7}\u{C8}\u{C9}\u{CA}\u{CB}\u{CC}\u{CD}\u{CE}\u{CF}\u{D0}\u{D1}\u{D2}\u{D3}\u{D4}\u{D5}\u{D6}\u{D7}\u{D8}\u{D9}\u{DA}{ECI}{fs}{gs}{rs}{NS}\u{DB}\u{DC}\u{DD}\u{DE}\u{DF}\u{AA}\u{AC}\u{B1}\u{B2}\u{B3}\u{B5}\u{B9}\u{BA}\u{BC}\u{BD}\u{BE}\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}{LATCH_A} {LOCK}{SHIFT_D}{SHIFT_E}{LATCH_B}"
    );
    let d = format!(
        "\u{E0}\u{E1}\u{E2}\u{E3}\u{E4}\u{E5}\u{E6}\u{E7}\u{E8}\u{E9}\u{EA}\u{EB}\u{EC}\u{ED}\u{EE}\u{EF}\u{F0}\u{F1}\u{F2}\u{F3}\u{F4}\u{F5}\u{F6}\u{F7}\u{F8}\u{F9}\u{FA}{ECI}{fs}{gs}{rs}{NS}\u{FB}\u{FC}\u{FD}\u{FE}\u{FF}\u{A1}\u{A8}\u{AB}\u{AF}\u{B0}\u{B4}\u{B7}\u{B8}\u{BB}\u{BF}\u{8A}\u{8B}\u{8C}\u{8D}\u{8E}\u{8F}\u{90}\u{91}\u{92}\u{93}\u{94}{LATCH_A} {SHIFT_C}{LOCK}{SHIFT_E}{LATCH_B}"
    );
    let e = format!(
        "\u{0}\u{1}\u{2}\u{3}\u{4}\u{5}\u{6}\u{7}\u{8}\u{9}\n\u{B}\u{C}\r\u{E}\u{F}\u{10}\u{11}\u{12}\u{13}\u{14}\u{15}\u{16}\u{17}\u{18}\u{19}\u{1A}{ECI}{PAD}{PAD}\u{1B}{NS}{fs}{gs}{rs}\u{1F}\u{9F}\u{A0}\u{A2}\u{A3}\u{A4}\u{A5}\u{A6}\u{A7}\u{A9}\u{AD}\u{AE}\u{B6}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9A}\u{9B}\u{9C}\u{9D}\u{9E}{LATCH_A} {SHIFT_C}{SHIFT_D}{LOCK}{LATCH_B}"
    );
    [a, b, c, d, e].map(|set| set.chars().collect())
});

fn value_in(set: usize, c: char) -> Option<u8> {
    SETS[set].iter().position(|&x| x == c).map(|i| i as u8)
}

/// Where each bit of each codeword sits in the grid: `[codeword][bit]` with bit 0 the most
/// significant of the codeword's six bits. Found by asking the decoder which codeword bit
/// each single module turns on.
static BIT_POSITIONS: LazyLock<Vec<[(usize, usize); 6]>> = LazyLock::new(|| {
    use rxing::common::BitMatrix;
    use rxing::maxicode::decoder::BitMatrixParser;
    let mut positions = vec![[(usize::MAX, usize::MAX); 6]; 144];
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let Ok(mut matrix) = BitMatrix::new(COLUMNS as u32, ROWS as u32) else {
                continue;
            };
            matrix.set(column as u32, row as u32);
            let codewords = BitMatrixParser::new(&matrix).readCodewords();
            if let Some((index, &value)) = codewords.iter().enumerate().find(|(_, v)| **v != 0) {
                let bit = 5 - value.trailing_zeros() as usize;
                positions[index][bit] = (row, column);
            }
        }
    }
    positions
});

fn set_bits(data: &mut [u8], positions: &[u8], value: u32) {
    let count = positions.len();
    for (i, &position) in positions.iter().enumerate() {
        if (value >> (count - 1 - i)) & 1 == 1 {
            let bit = (position - 1) as usize;
            data[bit / 6] |= 1 << (5 - bit % 6);
        }
    }
}

/// Encode text as codewords of the code sets, starting in set A. Runs of nine or more digits
/// use numeric shortening; other characters latch or shift to the set that has them.
fn encode_text(text: &str) -> Result<Vec<u8>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut set = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let digits = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits >= 9 && set <= 1 {
            let value: u32 = chars[i..i + 9]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or_default();
            out.push(value_in(set, NS).unwrap_or(31));
            for shift in [24, 18, 12, 6, 0] {
                out.push(((value >> shift) & 0x3F) as u8);
            }
            i += 9;
            continue;
        }
        if let Some(v) = value_in(set, c) {
            out.push(v);
            i += 1;
            continue;
        }
        let Some(target) = (0..5).find(|&s| value_in(s, c).is_some()) else {
            bail!(
                "{}",
                crate::i18n::trf!(
                    "MaxiCode cannot encode the character {value}",
                    value = format!("U+{:04X}", c as u32)
                )
            );
        };
        // How many characters from here are in the target set but not the current one.
        let run = chars[i..]
            .iter()
            .take_while(|&&c| value_in(target, c).is_some() && value_in(set, c).is_none())
            .count();
        // Sets A and B latch to each other for longer runs; everything else is shifted to for
        // one character (or two or three, from B back to A).
        let (code, taken) = match (set, target) {
            (0, 1) if run > 1 => (LATCH_B, 0),
            (1, 0) if run > 3 => (LATCH_A, 0),
            (1, 0) if run == 3 => (THREE_SHIFT_A, 3),
            (1, 0) if run == 2 => (TWO_SHIFT_A, 2),
            (_, 0) => (SHIFT_A, 1),
            (_, 1) => (SHIFT_B, 1),
            (_, 2) => (SHIFT_C, 1),
            (_, 3) => (SHIFT_D, 1),
            _ => (SHIFT_E, 1),
        };
        out.push(value_in(set, code).unwrap_or_default());
        if taken == 0 {
            set = target;
            continue;
        }
        for &c in &chars[i..i + taken] {
            out.push(value_in(target, c).unwrap_or_default());
        }
        i += taken;
    }
    Ok(out)
}

fn reed_solomon(data: &[u8], ec: usize) -> Result<Vec<u8>> {
    use rxing::common::reedsolomon::{PredefinedGenericGF, ReedSolomonEncoder};
    let mut encoder = ReedSolomonEncoder::new(PredefinedGenericGF::MaxicodeField64.into())
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut words: Vec<i32> = data.iter().map(|&b| i32::from(b)).collect();
    words.resize(data.len() + ec, 0);
    encoder
        .encode(&mut words, ec)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(words[data.len()..].iter().map(|&w| w as u8).collect())
}

/// Encode a symbol. Modes 2 and 3 need the carrier fields; mode 2 takes a numeric postal
/// code and mode 3 an alphanumeric one. Mode 4 (and 5 and 6, encoded as 4) carries text only.
pub fn encode(mode: u8, primary: Option<&Primary>, message: &str) -> Result<Symbol> {
    let mut data = [0u8; 94];
    let pad = value_in(0, PAD).unwrap_or(33);
    let secondary_start;
    match (mode, primary) {
        (2 | 3, Some(primary)) => {
            if primary.country > 999 || primary.service_class > 999 {
                bail!(
                    "{}",
                    crate::i18n::tr("MaxiCode country and service class have three digits")
                );
            }
            let numeric = !primary.postal_code.is_empty()
                && primary.postal_code.len() <= 9
                && primary.postal_code.chars().all(|c| c.is_ascii_digit());
            if mode == 2 && numeric {
                data[0] |= 2;
                set_bits(
                    &mut data,
                    &POSTCODE_2_BITS,
                    primary.postal_code.parse().unwrap_or_default(),
                );
                set_bits(
                    &mut data,
                    &POSTCODE_2_LENGTH_BITS,
                    primary.postal_code.len() as u32,
                );
            } else {
                data[0] |= 3;
                let mut postal: Vec<char> =
                    primary.postal_code.to_uppercase().chars().take(6).collect();
                postal.resize(6, ' ');
                for (bits, c) in POSTCODE_3_BITS.iter().zip(postal) {
                    let Some(value) = value_in(0, c).filter(|v| *v < 64) else {
                        bail!(
                            "{}",
                            crate::i18n::tr(
                                "The MaxiCode postal code has a character it cannot carry"
                            )
                        );
                    };
                    set_bits(&mut data, bits, u32::from(value));
                }
            }
            set_bits(&mut data, &COUNTRY_BITS, u32::from(primary.country));
            set_bits(
                &mut data,
                &SERVICE_CLASS_BITS,
                u32::from(primary.service_class),
            );
            secondary_start = 10;
        }
        (2 | 3, None) => bail!(
            "{}",
            crate::i18n::tr(
                "MaxiCode modes 2 and 3 need a postal code, country, and service class"
            )
        ),
        _ => {
            data[0] = 4;
            secondary_start = 1;
        }
    }
    let text = encode_text(message)?;
    if text.len() > data.len() - secondary_start {
        bail!(
            "{}",
            crate::i18n::tr("The MaxiCode message is too long for one symbol")
        );
    }
    for (i, slot) in data[secondary_start..].iter_mut().enumerate() {
        *slot = text.get(i).copied().unwrap_or(pad);
    }
    let mut codewords = [0u8; 144];
    codewords[..10].copy_from_slice(&data[..10]);
    codewords[10..20].copy_from_slice(&reed_solomon(&data[..10], 10)?);
    codewords[20..104].copy_from_slice(&data[10..94]);
    for parity in 0..2 {
        let half: Vec<u8> = data[10 + parity..94].iter().step_by(2).copied().collect();
        for (k, ec) in reed_solomon(&half, 20)?.into_iter().enumerate() {
            codewords[104 + parity + 2 * k] = ec;
        }
    }
    let mut modules = [[false; COLUMNS]; ROWS];
    for (index, bits) in BIT_POSITIONS.iter().enumerate() {
        for (bit, &(row, column)) in bits.iter().enumerate() {
            if row < ROWS && (codewords[index] >> (5 - bit)) & 1 == 1 {
                modules[row][column] = true;
            }
        }
    }
    for (row, column) in ORIENTATION {
        modules[row][column] = true;
    }
    Ok(Symbol { modules })
}

/// The symbol's size in dots at `dots_per_mm`: width and height.
pub fn size(dots_per_mm: f32) -> (u32, u32) {
    let pitch = WIDTH_MM * dots_per_mm / 30.5;
    let height = pitch * (32. * 3f32.sqrt() / 2. + 2. / 3f32.sqrt());
    ((pitch * 30.5).ceil() as u32, height.ceil() as u32)
}

/// Draw the symbol at `dots_per_mm`: hexagonal modules and the bullseye finder pattern.
/// `dark(x, y)` is called for every dark dot, relative to the symbol's top-left corner.
pub fn draw(symbol: &Symbol, dots_per_mm: f32, mut dark: impl FnMut(u32, u32)) {
    let pitch = WIDTH_MM * dots_per_mm / 30.5;
    let row_step = pitch * 3f32.sqrt() / 2.;
    let radius = pitch / 3f32.sqrt();
    let (width, height) = size(dots_per_mm);
    let center = |row: usize, column: usize| {
        let shift = if row % 2 == 1 { 0.5 } else { 0. };
        (
            (column as f32 + 0.5 + shift) * pitch,
            row as f32 * row_step + radius,
        )
    };
    // Modules are drawn slightly small, as printers do, so neighbours stay apart.
    let inner = radius * 0.92;
    let half_width = inner * 3f32.sqrt() / 2.;
    for (row, modules) in symbol.modules.iter().enumerate() {
        for (column, _) in modules.iter().enumerate().filter(|(_, dark)| **dark) {
            let (cx, cy) = center(row, column);
            let (x0, x1) = (
                (cx - half_width).floor().max(0.) as u32,
                (cx + half_width).ceil() as u32,
            );
            let (y0, y1) = (
                (cy - inner).floor().max(0.) as u32,
                (cy + inner).ceil() as u32,
            );
            for y in y0..y1.min(height) {
                for x in x0..x1.min(width) {
                    let (dx, dy) = ((x as f32 + 0.5 - cx).abs(), (y as f32 + 0.5 - cy).abs());
                    if dx <= half_width && dy <= inner - dx / 3f32.sqrt() {
                        dark(x, y);
                    }
                }
            }
        }
    }
    // The bullseye: three dark rings around a light center, sized for a nominal 28.14 mm symbol.
    let (cx, cy) = center(16, 14);
    let scale = dots_per_mm * (pitch / dots_per_mm) / (WIDTH_MM / 30.5);
    let rings =
        [(0.51, 1.18), (1.86, 2.53), (3.20, 3.87)].map(|(a, b): (f32, f32)| (a * scale, b * scale));
    let outer = rings[2].1;
    for y in (cy - outer).floor().max(0.) as u32..((cy + outer).ceil() as u32).min(height) {
        for x in (cx - outer).floor().max(0.) as u32..((cx + outer).ceil() as u32).min(width) {
            let distance = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            if rings.iter().any(|(a, b)| distance >= *a && distance <= *b) {
                dark(x, y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read a symbol back with the ZXing decoder.
    fn decode(symbol: &Symbol) -> String {
        let mut matrix = rxing::common::BitMatrix::new(COLUMNS as u32, ROWS as u32).unwrap();
        for (row, modules) in symbol.modules.iter().enumerate() {
            for (column, dark) in modules.iter().enumerate() {
                if *dark {
                    matrix.set(column as u32, row as u32);
                }
            }
        }
        rxing::maxicode::decoder::decode(&matrix)
            .unwrap()
            .getText()
            .to_owned()
    }

    #[test]
    fn every_codeword_bit_has_its_own_module() {
        let mut seen = std::collections::HashSet::new();
        for bits in BIT_POSITIONS.iter() {
            for &(row, column) in bits {
                assert!(row < ROWS && column < COLUMNS);
                assert!(seen.insert((row, column)));
            }
        }
        assert_eq!(seen.len(), 864);
    }

    #[test]
    fn a_ups_style_mode_2_symbol_reads_back_exactly() {
        let primary = Primary {
            postal_code: "152382802".into(),
            country: 840,
            service_class: 1,
        };
        let message = "[)>\u{1E}01\u{1D}961Z00004951\u{1D}UPSN\u{1D}06X610\u{1D}159\u{1D}1234567\u{1D}1/1\u{1D}10.1\u{1D}Y\u{1D}\u{1D}PITTSBURGH\u{1D}PA\u{1E}\u{4}";
        let symbol = encode(2, Some(&primary), message).unwrap();
        assert_eq!(
            decode(&symbol),
            "[)>\u{1E}01\u{1D}96152382802\u{1D}840\u{1D}001\u{1D}1Z00004951\u{1D}UPSN\u{1D}06X610\u{1D}159\u{1D}1234567\u{1D}1/1\u{1D}10.1\u{1D}Y\u{1D}\u{1D}PITTSBURGH\u{1D}PA\u{1E}\u{4}"
        );
    }

    #[test]
    fn mode_3_carries_letters_in_the_postal_code() {
        let primary = Primary {
            postal_code: "B1050".into(),
            country: 56,
            service_class: 999,
        };
        let symbol = encode(3, Some(&primary), "Hello, MaxiCode").unwrap();
        assert_eq!(
            decode(&symbol),
            "B1050 \u{1D}056\u{1D}999\u{1D}Hello, MaxiCode"
        );
    }

    #[test]
    fn mode_4_text_uses_every_code_set_and_numeric_shortening() {
        let text = "Ünïcode café: 123456789012 lower UPPER mIxEd ~{}";
        let symbol = encode(4, None, text).unwrap();
        assert_eq!(decode(&symbol), text);
    }

    #[test]
    fn too_long_or_impossible_messages_are_refused() {
        assert!(encode(4, None, &"x".repeat(200)).is_err());
        assert!(encode(4, None, "emoji 😀").is_err());
        assert!(encode(2, None, "no primary").is_err());
    }

    #[test]
    fn drawing_puts_dark_modules_where_the_grid_says() {
        let symbol = encode(4, None, "THERMALPRINT").unwrap();
        let dpmm = 8.;
        let (w, h) = size(dpmm);
        assert!(
            (220..=230).contains(&w) && (205..=220).contains(&h),
            "{w}×{h}"
        );
        let mut dots = vec![false; (w * h) as usize];
        draw(&symbol, dpmm, |x, y| dots[(y * w + x) as usize] = true);
        let pitch = WIDTH_MM * dpmm / 30.5;
        let row_step = pitch * 3f32.sqrt() / 2.;
        let radius = pitch / 3f32.sqrt();
        for (row, modules) in symbol.modules.iter().enumerate() {
            for (column, dark) in modules.iter().enumerate() {
                let shift = if row % 2 == 1 { 0.5 } else { 0. };
                let x = ((column as f32 + 0.5 + shift) * pitch) as u32;
                let y = (row as f32 * row_step + radius) as u32;
                // The bullseye covers the middle of the grid.
                if (11..=21).contains(&row) && (9..=19).contains(&column) {
                    continue;
                }
                assert_eq!(
                    dots[(y * w + x) as usize],
                    *dark,
                    "row {row} column {column}"
                );
            }
        }
    }
}
