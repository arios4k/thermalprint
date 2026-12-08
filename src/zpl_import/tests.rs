use super::*;
use rxing::BarcodeFormat;

const UPS: &[u8] = include_bytes!("../../tests/fixtures/zpl/ups-style.zpl");
const FEDEX: &[u8] = include_bytes!("../../tests/fixtures/zpl/fedex-style.zpl");
const GRAPHICS: &[u8] = include_bytes!("../../tests/fixtures/zpl/graphics.zpl");

fn dark(image: &RgbImage, x: u32, y: u32) -> bool {
    image.get_pixel(x, y)[0] < 128
}

/// Decode the barcode in a region of the label, with a white quiet zone around it.
fn decode(image: &RgbImage, x: u32, y: u32, w: u32, h: u32, format: BarcodeFormat) -> String {
    let pad = 40;
    let (cw, ch) = (w + 2 * pad, h + 2 * pad);
    let mut luma = vec![255u8; (cw * ch) as usize];
    for yy in 0..h {
        for xx in 0..w {
            if x + xx < image.width() && y + yy < image.height() && dark(image, x + xx, y + yy) {
                luma[((yy + pad) * cw + xx + pad) as usize] = 0;
            }
        }
    }
    // Scanners see a printed label at a higher resolution than one dot per module; doubling
    // the dots gives the decoder the same margin.
    let (cw, ch, luma) = (cw * 2, ch * 2, {
        let mut big = vec![255u8; (cw * ch * 4) as usize];
        for yy in 0..ch * 2 {
            for xx in 0..cw * 2 {
                big[(yy * cw * 2 + xx) as usize] = luma[((yy / 2) * cw + xx / 2) as usize];
            }
        }
        big
    });
    let mut hints = rxing::DecodeHints {
        TryHarder: Some(format != BarcodeFormat::AZTEC),
        ..Default::default()
    };
    rxing::helpers::detect_in_luma_with_hints(luma, cw, ch, Some(format), &mut hints)
        .unwrap_or_else(|e| panic!("{format:?} at {x},{y}: {e}"))
        .getText()
        .to_owned()
}

/// Read a drawn MaxiCode back by sampling each module's center.
fn read_maxicode(image: &RgbImage, left: u32, top: u32, dots_per_mm: f32) -> String {
    let pitch = crate::maxicode::WIDTH_MM * dots_per_mm / 30.5;
    let row_step = pitch * 3f32.sqrt() / 2.;
    let radius = pitch / 3f32.sqrt();
    let mut matrix = rxing::common::BitMatrix::new(30, 33).unwrap();
    for row in 0..33u32 {
        for column in 0..30u32 {
            let shift = if row % 2 == 1 { 0.5 } else { 0. };
            let x = left + ((column as f32 + 0.5 + shift) * pitch) as u32;
            let y = top + (row as f32 * row_step + radius) as u32;
            if dark(image, x, y) {
                matrix.set(column, row);
            }
        }
    }
    rxing::maxicode::decoder::decode(&matrix)
        .unwrap()
        .getText()
        .to_owned()
}

#[test]
fn files_are_recognised_as_zpl_by_content() {
    assert!(looks_like_zpl(UPS));
    assert!(looks_like_zpl(b"\n\n^xa^fo1,1^fdx^fs^xz"));
    assert!(!looks_like_zpl(b"%PDF-1.7"));
    let dir = tempfile::tempdir().unwrap();
    let prn = dir.path().join("label.prn");
    std::fs::write(&prn, UPS).unwrap();
    assert!(is_zpl_path(&prn));
    let other = dir.path().join("notes.txt");
    std::fs::write(&other, "shopping list").unwrap();
    assert!(!is_zpl_path(&other));
    assert!(is_zpl_path(std::path::Path::new("missing.ZPL")));
}

#[test]
fn a_ups_style_label_draws_its_text_boxes_and_scannable_codes() {
    let label = render(UPS, 0).unwrap();
    assert_eq!(label.count, 1);
    assert_eq!((label.image.width(), label.image.height()), (812, 1218));
    assert!((label.width_mm - 101.5).abs() < 0.1, "{}", label.width_mm);
    let image = &label.image;
    // The border box, the divider, and text.
    assert!(dark(image, 11, 600) && dark(image, 400, 11) && dark(image, 400, 251));
    assert!(!dark(image, 400, 200));
    assert!((30..300).any(|x| (35..60).any(|y| dark(image, x, y))));
    // The tracking number barcode.
    assert_eq!(
        decode(image, 60, 890, 740, 220, BarcodeFormat::CODE_128),
        "1Z00004951000000001"
    );
    // The MaxiCode carries the UPS message with the postal code, country, and service.
    let text = read_maxicode(image, 30, 500, 8.);
    assert!(
        text.starts_with("[)>\u{1E}01\u{1D}96152382802\u{1D}840\u{1D}001\u{1D}1Z00004951"),
        "{text:?}"
    );
}

#[test]
fn a_fedex_style_file_holds_two_labels_with_every_kind_of_code() {
    let first = render(FEDEX, 0).unwrap();
    assert_eq!(first.count, 2);
    let image = &first.image;
    assert_eq!(
        decode(image, 30, 310, 760, 260, BarcodeFormat::PDF_417),
        "[)>\u{1E}01\u{1D}021234567890\u{1D}840\u{1D}\u{1D}794843185271\u{1D}FDEG"
    );
    assert_eq!(
        decode(image, 30, 590, 770, 220, BarcodeFormat::ITF),
        "9622001900007948431852"
    );
    assert_eq!(
        decode(image, 30, 810, 340, 300, BarcodeFormat::DATA_MATRIX),
        "FedEx 794843185271"
    );
    assert_eq!(
        decode(image, 390, 810, 400, 300, BarcodeFormat::QR_CODE),
        "https://fedex.com/track/794843185271"
    );
    // ^FR draws the text white on the black box it overlaps.
    let reversed_white = (50..330).any(|x| (1112..1150).any(|y| !dark(image, x, y)));
    assert!(reversed_white && dark(image, 45, 1105));
    // Rotated text at the right edge.
    assert!((560..600).any(|x| (950..1150).any(|y| dark(image, x, y))));
    // A circle has an empty middle; the ellipse and the diagonal line are drawn.
    assert!(dark(image, 42, 220) && !dark(image, 100, 220));
    assert!(dark(image, 202, 210) && !dark(image, 300, 210));
    assert!(dark(image, 452, 259) && dark(image, 645, 160));

    let second = render(FEDEX, 1).unwrap();
    let image = &second.image;
    assert_eq!(
        decode(image, 80, 190, 400, 180, BarcodeFormat::EAN_13),
        "5901234123457"
    );
    assert_eq!(
        decode(image, 80, 390, 400, 180, BarcodeFormat::UPC_A),
        "036000291452"
    );
    assert_eq!(
        decode(image, 80, 590, 600, 180, BarcodeFormat::CODE_39),
        "CODE39"
    );
    assert_eq!(
        decode(image, 80, 790, 300, 180, BarcodeFormat::CODE_93),
        "CODE93"
    );
    assert_eq!(
        decode(image, 395, 795, 125, 125, BarcodeFormat::AZTEC),
        "Aztec on a label"
    );
    assert!(render(FEDEX, 2).is_err());
}

#[test]
fn graphic_fields_decode_hex_compression_base64_and_stored_graphics() {
    let label = render(GRAPHICS, 0).unwrap();
    let image = &label.image;
    assert_eq!((image.width(), image.height()), (400, 300));
    // A 64 × 32 checkerboard of 8 × 8 squares, once in hex and once as :Z64:.
    for left in [10, 100] {
        for (x, y, expected) in [
            (0, 0, true),
            (8, 0, false),
            (0, 8, false),
            (8, 8, true),
            (63, 31, true),
            (56, 16, false),
        ] {
            assert_eq!(dark(image, left + x, 10 + y), expected, "{left}: {x},{y}");
        }
    }
    // The stored graphic is 8 × 8 dots of alternating rows, magnified 4 times.
    assert!(dark(image, 200, 10) && dark(image, 231, 13) && !dark(image, 232, 10));
    assert!(!dark(image, 200, 14) && dark(image, 200, 18));
    // Compressed rows: one full row, blank rows, then a full row from "!".
    assert!(dark(image, 10, 100) && dark(image, 25, 100));
    assert!(!dark(image, 10, 101) && !dark(image, 10, 104));
    assert!(dark(image, 10, 105));
}

#[test]
fn compressed_hex_rows_follow_the_zpl_rules() {
    // "J0" is ten zeros; "gF" is twenty Fs; a comma ends a row; a colon repeats it.
    assert_eq!(hex_rows(b"J0,", 5, 5), vec![0; 5]);
    assert_eq!(hex_rows(b"gF", 10, 10), vec![0xFF; 10]);
    assert_eq!(hex_rows(b"F0,:", 4, 2), vec![0xF0, 0, 0xF0, 0]);
    assert_eq!(hex_rows(b"ab", 1, 1), vec![0xAB]);
}

#[test]
fn field_hex_escapes_and_code_128_invocation_codes() {
    assert_eq!(unhex(b"A_1DB_5fC", b'_'), b"A\x1DB_C");
    assert_eq!(unhex(b"50_25", b'_'), b"50%");
    assert_eq!(unhex(b"end_", b'_'), b"end_");
    assert_eq!(
        code128_content(">;>8123", 'N'),
        ("\u{F1}123".into(), "123".into())
    );
    assert_eq!(code128_content("A>0B", 'N'), ("A>B".into(), "A>B".into()));
    assert_eq!(
        code128_content("(00)123(10)A", 'D'),
        ("\u{F1}00123".to_owned() + "10A", "(00)123(10)A".into())
    );
}

#[test]
fn field_data_may_contain_tildes_and_line_breaks_are_ignored_between_commands() {
    let commands = tokenize(b"^XA\r\n^FO10,20\r\n^FDa~b^FS\r\n^XZ");
    let names: Vec<_> = commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["XA", "FO", "FD", "FS", "XZ"]);
    assert_eq!(commands[1].params(), ["10", "20"]);
    assert_eq!(commands[2].data, b"a~b");
}

#[test]
fn the_resolution_is_judged_from_the_label_size() {
    let at = |zpl: &[u8]| {
        let commands = tokenize(zpl);
        resolution(&split_labels(&commands)[0])
    };
    assert_eq!(at(b"^XA^PW812^LL1218^FO10,10^FDx^FS^XZ"), 8.);
    assert_eq!(at(b"^XA^PW1200^LL1800^FO10,10^FDx^FS^XZ"), 12.);
    assert_eq!(at(b"^XA^FO2000,3000^FDx^FS^XZ"), 24.);
    let label = render(b"^XA^PW1200^LL1800^FO100,100^A0N,50,50^FDx^FS^XZ", 0).unwrap();
    assert!((label.width_mm - 100.).abs() < 0.1 && (label.height_mm - 150.).abs() < 0.1);
}

#[test]
fn labels_without_a_size_fit_what_they_draw() {
    let label = render(b"^XA^FO20,20^GB100,50,50^FS^XZ", 0).unwrap();
    assert!(label.image.width() >= 120 && label.image.height() >= 70);
    assert!(label.image.width() <= 812 && label.image.height() <= 1218);
}

#[test]
fn unsupported_codes_and_empty_files_are_refused_with_a_reason() {
    let error = render(b"^XA^FO10,10^BZN,40^FD12345^FS^XZ", 0)
        .unwrap_err()
        .to_string();
    assert!(error.contains("^BZ"), "{error}");
    assert!(render(b"^XA^XZ", 0).is_err());
    assert!(render(b"not zpl", 0).is_err());
    let error = render(b"^XA^FO10,10^XGR:MISSING.GRF^FS^XZ", 0)
        .unwrap_err()
        .to_string();
    assert!(error.contains("MISSING.GRF"), "{error}");
}

#[test]
fn zpl_files_join_the_import_queue_one_page_per_label() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labels.zpl");
    std::fs::write(&path, FEDEX).unwrap();
    let page = crate::document::load(&path, 1).unwrap();
    assert_eq!((page.index, page.count), (1, 2));
    assert!((page.width_mm - 101.5).abs() < 0.1 && (page.height_mm - 152.25).abs() < 0.1);
    assert!(crate::document::load(&path, 2).is_err());
}
