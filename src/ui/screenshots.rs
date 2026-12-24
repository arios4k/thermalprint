//! Deterministic, opt-in documentation captures using only synthetic demo data.
use super::*;
use crate::design::{Element, LabelDocument, ShapeKind, TextAlign};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const SCREENS: &[&str] = &[
    "home",
    "designer",
    "import",
    "print-center",
    "printing-terms",
    "about",
    "rotation",
    "save-changes",
];

/// Extra screens for the user manual. They are produced only when named in
/// `THERMALPRINT_SCREENSHOTS_ONLY` (comma separated), so the README set stays small.
const MANUAL_SCREENS: &[&str] = &[
    "main-menu",
    "home-restore",
    "import-autoprint",
    "import-background",
    "print-history",
    "history-reprint",
    "designer-templates",
    "print-center-stock",
    "import-autoprint-warning",
    "designer-safe-margin",
    "designer-qr-logo",
    "designer-text",
    "import-watch",
    "print-center-full",
    "designer-footer",
    "designer-overlap",
    "designer-code-check",
    "printer-setup",
    "batch",
    "barcode-types",
    "alignment-test",
    "designer-arrange",
    "designer-printable",
    "designer-image",
    "designer-gallery",
    "designer-sheet",
    "designer-range",
    "designer-gs1",
    "designer-rotated",
    "designer-fonts",
    "designer-round",
    "designer-curved-text",
    "assist-crop",
    "straighten-crop",
    "label-check",
    "ai-assistant",
    "ai-settings",
    "ai-choose",
    "ai-voice",
    "ai-services",
    "ai-shopify",
    "ai-label-saved",
    "ai-formatted",
    "ai-attachments",
    "amazon-return",
    "amazon-return-start",
    "amazon-return-label",
];

/// The screens to capture: the README set, or the named ones.
fn scenes() -> Vec<&'static str> {
    let Ok(only) = std::env::var("THERMALPRINT_SCREENSHOTS_ONLY") else {
        return SCREENS.to_vec();
    };
    let wanted: Vec<&str> = only.split(',').map(str::trim).collect();
    // "save-changes" leaves a prompt open, so it must come last.
    let mut names: Vec<&'static str> = SCREENS
        .iter()
        .chain(MANUAL_SCREENS)
        .copied()
        .filter(|name| *name != "save-changes" && wanted.contains(name))
        .collect();
    if wanted.contains(&"save-changes") {
        names.push("save-changes");
    }
    names
}

pub(super) struct Capture {
    directory: PathBuf,
    style: String,
    scenes: Vec<&'static str>,
    index: usize,
    prepared: bool,
    requested: bool,
    saved: Arc<AtomicBool>,
    since: Instant,
}

impl Capture {
    pub(super) fn showing(&self, scene: &str) -> bool {
        self.scenes.get(self.index).copied() == Some(scene)
    }

    pub(super) fn new(directory: PathBuf, style: String) -> Self {
        Self {
            directory,
            style,
            scenes: scenes(),
            index: 0,
            prepared: false,
            requested: false,
            saved: Arc::new(AtomicBool::new(false)),
            since: Instant::now(),
        }
    }

    pub(super) fn tick(&mut self, app: &mut ThermalPrint, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(80));
        if self.saved.swap(false, Ordering::SeqCst) {
            self.index += 1;
            self.prepared = false;
            self.requested = false;
        }
        if self.index >= self.scenes.len() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let scene = self.scenes[self.index];
        // Reference images are drawn directly, not screenshotted.
        if matches!(scene, "barcode-types" | "alignment-test") {
            if self.style == "light" {
                save_reference(scene, &self.directory);
            }
            self.index += 1;
            return;
        }
        if !self.prepared {
            app.area = match scene {
                "designer"
                | "rotation"
                | "save-changes"
                | "designer-text"
                | "batch"
                | "designer-arrange"
                | "designer-printable"
                | "designer-image"
                | "designer-gallery"
                | "designer-sheet"
                | "designer-range"
                | "designer-gs1"
                | "designer-qr-logo"
                | "designer-safe-margin"
                | "designer-rotated"
                | "designer-fonts"
                | "designer-footer"
                | "designer-overlap"
                | "designer-code-check"
                | "designer-templates"
                | "designer-round"
                | "designer-curved-text"
                | "ai-assistant"
                | "ai-settings"
                | "ai-choose"
                | "ai-voice"
                | "ai-services"
                | "ai-shopify"
                | "ai-label-saved"
                | "ai-formatted"
                | "ai-attachments"
                | "amazon-return-label" => Area::Designer,
                "import"
                | "import-watch"
                | "import-autoprint"
                | "import-autoprint-warning"
                | "import-background"
                | "assist-crop"
                | "straighten-crop"
                | "label-check" => Area::Import,
                "print-center" | "print-center-full" | "printer-setup" | "print-history"
                | "print-center-stock" | "history-reprint" => Area::PrintCenter,
                _ => Area::Home,
            };
            app.terms_open = scene == "printing-terms";
            app.about_open = scene == "about";
            match scene {
                "rotation" => {
                    if let Some(id) = app
                        .designer
                        .doc
                        .objects
                        .iter()
                        .find(|object| matches!(object.element, Element::Qr { .. }))
                        .map(|object| object.id)
                    {
                        app.designer.select_object(id);
                        app.designer.rotate_selected_to(23.5);
                    }
                }
                "save-changes" => app.designer.request_new(),
                "ai-choose" => {
                    app.designer.ai.open = true;
                    app.designer.ai_open_settings(&app.settings);
                }
                "ai-assistant" | "ai-settings" | "ai-voice" | "ai-services" | "ai-shopify"
                | "ai-label-saved" | "ai-formatted" | "ai-attachments" => {
                    let mut claude = crate::ai::Provider::new(crate::ai::Kind::Claude);
                    claude.id = "claude-demo".into();
                    claude.verified = true;
                    let mut gemini = crate::ai::Provider::new(crate::ai::Kind::Gemini);
                    gemini.id = "gemini-demo".into();
                    gemini.verified = true;
                    crate::ai::keys::remember_for_session("claude-demo", "sk-ant-demo-0000000000000000demo");
                    crate::ai::keys::remember_for_session("gemini-demo", "AIza-demo-00000000000000000demo");
                    app.settings.ai_providers = vec![claude, gemini];
                    app.settings.ai_default = "claude-demo".into();
                    if scene == "ai-assistant" {
                        app.designer.ai_demo(app.settings.dpi);
                    } else if scene == "ai-label-saved" {
                        app.designer.ai_demo_label_saved();
                    } else if scene == "ai-formatted" {
                        app.designer.ai_demo_formatted();
                    } else if scene == "ai-attachments" {
                        app.designer.ai_demo_attachments(ctx);
                    } else if scene == "ai-services" {
                        // Canva and Shippo signed in (made-up sign-ins, never saved); the
                        // other built-in services not connected yet.
                        crate::ai::keys::remember_for_session("service-canva", r#"1:{"access_token":"demo"}"#);
                        crate::ai::keys::remember_for_session("service-shippo", r#"1:{"access_token":"demo"}"#);
                        app.settings.ai_services = Vec::new();
                        app.designer.ai.open = true;
                        app.designer.ai_open_settings(&app.settings);
                        app.designer.ai_demo_services_tab();
                    } else if scene == "ai-shopify" {
                        app.settings.ai_services = Vec::new();
                        app.designer.ai.open = true;
                        app.designer.ai_open_settings(&app.settings);
                        app.designer.ai_demo_shopify_form();
                    } else if scene == "ai-voice" {
                        app.designer.ai_demo(app.settings.dpi);
                        app.designer.ai_demo_voice_offer();
                    } else {
                        app.designer.ai.open = true;
                        app.designer.ai_open_settings(&app.settings);
                    }
                }
                "designer-text" => {
                    if let Some(id) = app
                        .designer
                        .doc
                        .objects
                        .iter()
                        .find(|object| matches!(&object.element, Element::Text { text, .. } if text.starts_with("Alex")))
                        .map(|object| object.id)
                    {
                        app.designer.select_object(id);
                    }
                }
                "designer-gallery" => app.designer.demo_window("gallery"),
                "amazon-return" => {
                    if let Some(printer) = app.printers.first_mut() {
                        printer.media.push("2x1".into());
                        printer.media_sizes.insert("2x1".into(), (50.8, 25.4));
                    }
                    app.designer.demo_return(false);
                }
                "amazon-return-start" => app.designer.open_return(),
                "amazon-return-label" => app.designer.demo_return(true),
                "designer-sheet" | "designer-range" => {
                    if let Some(printer) = app.printers.first_mut() {
                        printer.media.push("A4".into());
                    }
                    app.designer.doc = batch_demo_design();
                    app.designer
                        .demo_window(scene.trim_start_matches("designer-"));
                }
                "designer-gs1" => {
                    let mut doc = app.designer.doc.clone();
                    if let Some(object) = doc
                        .objects
                        .iter_mut()
                        .find(|o| matches!(o.element, Element::Barcode { .. }))
                    {
                        object.element = Element::Barcode {
                            kind: crate::design::BarcodeKind::Gs1128,
                            data: "(01)0950600013435(10)LOT7".into(),
                            show_text: true,
                        };
                    }
                    app.designer.doc = doc;
                }
                "designer-arrange" => {
                    let ids: Vec<u64> = app
                        .designer
                        .doc
                        .objects
                        .iter()
                        .filter(|o| matches!(o.element, Element::Text { .. }))
                        .map(|o| o.id)
                        .take(4)
                        .collect();
                    app.designer.select_objects(&ids);
                }
                "designer-printable" => {
                    if let Some(printer) = app.printers.first_mut() {
                        printer
                            .media_margins
                            .insert("4x6".into(), (2.54, 2.03, 2.54, 2.54));
                    }
                    app.designer.doc.title = crate::i18n::tr("Label with an object near the edge").into();
                    app.designer.doc.add(
                        Element::Text {
                            text: crate::i18n::tr("TOO CLOSE TO THE EDGE").into(),
                            font_pt: 9.,
                            bold: true,
                            align: TextAlign::Left,
                        },
                        0.8,
                        147.,
                        60.,
                        5.,
                    );
                }
                "import-autoprint-warning" => {
                    app.import_tab = ImportTab::Automation;
                    app.settings.watch_folder = Some(PathBuf::from("/home/demo/Downloads"));
                    app.settings.watch_enabled = true;
                    app.auto_confirm = true;
                }
                "assist-crop" => {
                    // A page whose packing slip and label are separate content groups, so
                    // automatic cropping proposes two regions and asks for a review.
                    let (output, page) = assist_crop_demo();
                    app.import_tab = ImportTab::Label;
                    app.settings.mode = Mode::Automatic;
                    app.crop = crate::detection::Crop::FULL;
                    app.original = false;
                    app.reviewed = false;
                    app.dirty = false;
                    app.drag = None;
                    app.assisted_crop = None;
                    app.detection = Some(crate::detection::detect(&page.image));
                    app.original_texture =
                        Some(ThermalPrint::texture(ctx, "assist-crop-original", &page.image));
                    app.output_texture =
                        Some(ThermalPrint::texture(ctx, "assist-crop-output", &output.image));
                    let thumb = ThermalPrint::thumbnail(ctx, &page.image);
                    app.queue = vec![QueueItem {
                        thumb: Some(thumb),
                        path: page.path.clone(),
                        page: 0,
                        crop: app.crop,
                        reviewed: false,
                        mode: Mode::Automatic,
                    }];
                    app.selected = Some(0);
                    app.page = Some(page);
                    app.output = Some(output);
                    app.settings.recent = vec![
                        PathBuf::from("/home/demo/Downloads/assist-crop-sample.png"),
                        PathBuf::from("/home/demo/Downloads/demo-order-1048.pdf"),
                    ];
                    app.status = crate::i18n::tr(
                        "Label ready · Inspect barcode detail before printing",
                    )
                    .into();
                }
                "straighten-crop" => {
                    // A 4 × 6 label printed crooked on a US Letter page, straightened and
                    // cropped to the label's shape as Straighten automatically does.
                    seed(app, ctx);
                    let page = straighten_demo(app);
                    app.import_tab = ImportTab::Label;
                    app.import_step = 1;
                    app.settings.mode = Mode::Manual;
                    app.settings.width_mm = 101.6;
                    app.settings.height_mm = 152.4;
                    app.settings.rotation = 0;
                    app.settings.keep_label_shape = true;
                    let found = crate::detection::detect_page(
                        &page,
                        crate::detection::target(&app.settings),
                        crate::detection::Straighten::Auto,
                    );
                    app.page = Some(page.clone());
                    app.straightened(found.clone());
                    let output = crate::layout::render(&page, app.crop, &app.settings)
                        .expect("render the straightened demo");
                    app.detection = Some(found);
                    app.original_texture =
                        Some(ThermalPrint::texture(ctx, "straighten-original", &page.image));
                    app.output_texture =
                        Some(ThermalPrint::texture(ctx, "straighten-output", &output.image));
                    let thumb = ThermalPrint::thumbnail(ctx, &page.image);
                    app.queue = vec![QueueItem {
                        thumb: Some(thumb),
                        path: page.path.clone(),
                        page: 0,
                        crop: app.crop,
                        reviewed: false,
                        mode: Mode::Manual,
                    }];
                    app.selected = Some(0);
                    app.output = Some(Arc::new(output));
                    app.original = true;
                    app.zoom = 1.;
                    app.reviewed = false;
                    app.dirty = false;
                    app.drag = None;
                    app.label_check = None;
                }
                "label-check" => {
                    // Start from the demo label, so the scene does not depend on the previous one.
                    seed(app, ctx);
                    // The crop leaves out the QR code, so the check reports it as missing.
                    let page = app.page.clone().expect("seeded demo page");
                    let mut doc = app.designer.doc.clone();
                    doc.objects
                        .retain(|object| !matches!(object.element, Element::Qr { .. }));
                    let output = crate::design_render::render_label(&doc, 203)
                        .expect("render the label without its QR code");
                    let report = crate::label_check::compare(&page.image, &output.image)
                        .expect("compare the demo label");
                    app.output_texture = Some(ThermalPrint::texture(
                        ctx,
                        "label-check-output",
                        &output.image,
                    ));
                    app.output = Some(Arc::new(output));
                    app.crop = crate::detection::Crop {
                        x: 100. / 1678.,
                        y: 590. / 2373.,
                        w: 812. / 1678.,
                        h: 748. / 2373.,
                        angle: 0.,
                    };
                    app.settings.mode = Mode::Manual;
                    app.original = true;
                    app.zoom = 1.;
                    app.reviewed = true;
                    app.dirty = false;
                    app.drag = None;
                    app.checking_label = false;
                    let target = app.label_check_target();
                    app.label_check = Some((target, report));
                    app.status = crate::i18n::tr(
                        "Label ready · Inspect barcode detail before printing",
                    )
                    .into();
                }
                "import-autoprint" => {
                    app.import_tab = ImportTab::Automation;
                    app.settings.watch_folder = Some(PathBuf::from("/home/demo/Labels"));
                    app.settings.watch_enabled = true;
                    app.settings.move_printed = true;
                    app.settings.auto_print = true;
                    app.settings.auto_print_warned = true;
                    app.settings.auto_print_pattern = "label*.pdf".into();
                    app.auto_next_id = 1;
                    app.auto_jobs.push(super::AutoJob {
                        fingerprint: "demo".into(),
                        id: 1,
                        path: PathBuf::from("/home/demo/Labels/label-1049.pdf"),
                        page: 0,
                        crop: crate::detection::Crop::FULL,
                        due: std::time::Instant::now() + std::time::Duration::from_secs(4),
                    });
                }
                "designer-safe-margin" => {
                    // A thermal printer whose driver reports no unprintable border.
                    app.settings.safe_margin_mm = 2.;
                    app.designer.doc.title = crate::i18n::tr("Label with a safe margin").into();
                    app.designer.doc.add(
                        Element::Text {
                            text: crate::i18n::tr("NEAR THE EDGE").into(),
                            font_pt: 9.,
                            bold: true,
                            align: TextAlign::Left,
                        },
                        0.8,
                        147.,
                        60.,
                        5.,
                    );
                }
                "designer-image" => {
                    let mut photo = image::GrayImage::new(96, 96);
                    for (x, y, pixel) in photo.enumerate_pixels_mut() {
                        let dx = x as f32 - 48.;
                        let dy = y as f32 - 48.;
                        let shade = 255. - ((dx * dx + dy * dy).sqrt() * 5.3).min(255.);
                        *pixel = image::Luma([shade as u8]);
                    }
                    let mut png = Vec::new();
                    photo
                        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                        .expect("encode demo picture");
                    let mut doc = app.designer.doc.clone();
                    doc.objects.clear();
                    doc.title = crate::i18n::tr("Photo label").into();
                    let id = doc.add(
                        Element::Image {
                            data_base64: base64::Engine::encode(
                                &base64::engine::general_purpose::STANDARD,
                                &png,
                            ),
                        },
                        30.,
                        40.,
                        40.,
                        40.,
                    );
                    if let Some(object) = doc.objects.iter_mut().find(|o| o.id == id) {
                        object.options.image_mode = crate::design::ImageMode::Dither;
                        object.options.contrast = 0.3;
                    }
                    app.designer.doc = doc;
                    app.designer.select_object(id);
                }
                "designer-qr-logo" => {
                    // A simple round badge: a black ring around a black dot.
                    let badge = image::RgbaImage::from_fn(160, 160, |x, y| {
                        let distance = ((x as f32 - 80.).powi(2) + (y as f32 - 80.).powi(2)).sqrt();
                        if distance <= 76. && (distance >= 54. || distance <= 26.) {
                            image::Rgba([0, 0, 0, 255])
                        } else if distance <= 76. {
                            image::Rgba([255, 255, 255, 255])
                        } else {
                            image::Rgba([0, 0, 0, 0])
                        }
                    });
                    let png = crate::symbols::png_bytes(&badge).expect("encode demo logo");
                    let mut doc = app.designer.doc.clone();
                    doc.objects.clear();
                    doc.title = crate::i18n::tr("Scan to track").into();
                    let id = doc.add(
                        Element::Qr {
                            data: "https://example.com/track/TP-1048".into(),
                        },
                        25.,
                        35.,
                        50.,
                        50.,
                    );
                    if let Some(object) = doc.objects.iter_mut().find(|o| o.id == id) {
                        object.options.qr_level = crate::design::QrLevel::High;
                        object.options.qr_logo = crate::design_render::prepare_qr_logo(&png)
                            .expect("prepare demo logo");
                        object.options.image_mode = crate::design::ImageMode::Threshold;
                        object.options.qr_logo_percent = 28;
                    }
                    app.designer.doc = doc;
                    app.designer.select_object(id);
                }
                "home-restore" => {
                    app.restore_offer = Some(
                        (1..=3)
                            .map(|i| crate::settings::SavedItem {
                                path: PathBuf::from(format!("demo-order-{}.pdf", 1047 + i)),
                                page: 0,
                                crop: crate::detection::Crop::FULL,
                            })
                            .collect(),
                    );
                }
                "home" => {
                    app.settings.recent = vec![
                        PathBuf::from("/home/demo/Downloads/demo-order-1048.pdf"),
                        PathBuf::from("/home/demo/Downloads/demo-order-1047.pdf"),
                        PathBuf::from("/home/demo/Documents/Labels/demo-return-label.png"),
                    ];
                    // Home counts this week's prints, so the demo prints are dated today.
                    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                    app.history = demo_history()
                        .into_iter()
                        .map(|mut entry| {
                            entry.time = format!("{today}{}", &entry.time[10..]);
                            entry
                        })
                        .collect();
                    // Printed from a file Recent documents lists, so Home leaves it out of
                    // Recent prints.
                    app.history[1].source =
                        Some(PathBuf::from("/home/demo/Downloads/demo-order-1048.pdf"));
                }
                "import-watch" => {
                    app.import_tab = ImportTab::Automation;
                    app.settings.watch_folder = Some(PathBuf::from("/home/demo/Downloads"));
                    app.settings.watch_enabled = true;
                    app.settings.move_printed = true;
                    app.settings.rename_processed = true;
                }
                "print-center-full" => app.history = demo_history(),
                "print-history" => {
                    app.history = demo_history();
                    app.print_tab = PrintTab::History;
                }
                "history-reprint" => {
                    app.history = demo_history();
                    app.print_tab = PrintTab::History;
                    let mut entry = app.history[2].clone();
                    entry.settings = Some(Settings {
                        printer: crate::i18n::tr("Demo thermal printer").into(),
                        media: "4 × 6 in".into(),
                        ..Settings::default()
                    });
                    app.reprint_entry = Some(entry);
                }
                "designer-templates" => app.designer.demo_templates = true,
                "designer-round" | "designer-curved-text" => {
                    let name = if scene == "designer-round" {
                        "Round 2 in"
                    } else {
                        "Round rim text"
                    };
                    let index = crate::design::TEMPLATES
                        .iter()
                        .position(|template| template.name == name)
                        .expect("the round templates are offered");
                    app.designer.doc = crate::design::from_template(index);
                    app.designer.grid = true;
                    app.designer.status = "Round label · 2 in circle".into();
                    // The demo printer starts with 4 × 6 media; give it the 2 in square the
                    // round templates use, so the screenshot has no media mismatch warning.
                    if let Some(printer) = app.printers.first_mut() {
                        if !printer.media.iter().any(|media| media == "2x2") {
                            printer.media.push("2x2".into());
                        }
                        printer.media_sizes.insert("2x2".into(), (50.8, 50.8));
                        printer
                            .media_labels
                            .insert("2x2".into(), "2 × 2 in".into());
                    }
                    app.settings.media = "2x2".into();
                    app.settings.width_mm = 50.8;
                    app.settings.height_mm = 50.8;
                    if scene == "designer-round" {
                        app.designer.show_label_tab();
                    }
                    if scene == "designer-curved-text"
                        && let Some(id) = app
                            .designer
                            .doc
                            .objects
                            .iter()
                            .find(|object| object.options.curve.is_some())
                            .map(|object| object.id)
                    {
                        app.designer.select_object(id);
                    }
                }
                "print-center-stock" => {
                    app.print_tab = PrintTab::Stock;
                    // Fictional profiles: two for the demo printer, one for an office printer.
                    let printer = app.settings.printer.clone();
                    let labels = crate::settings::StockProfile {
                        printer: printer.clone(),
                        settings: app.settings.current_profile(),
                    };
                    let small = crate::settings::StockProfile {
                        printer: printer.clone(),
                        settings: crate::settings::PrinterProfile {
                            media: "4x4".into(),
                            height_mm: 101.6,
                            ..app.settings.current_profile()
                        },
                    };
                    let office = crate::settings::StockProfile {
                        printer: crate::i18n::tr("Office inkjet").into(),
                        settings: crate::settings::PrinterProfile {
                            media: "Legal".into(),
                            dpi: 300,
                            width_mm: 215.9,
                            height_mm: 355.6,
                            ..app.settings.current_profile()
                        },
                    };
                    for (name, stock) in [
                        (crate::i18n::tr("Shipping 4 × 6"), labels),
                        (crate::i18n::tr("Square 4 × 4"), small),
                        (crate::i18n::tr("Legal paper"), office),
                    ] {
                        let key = crate::settings::stock_key(&stock.printer, name);
                        app.settings.stock_profiles.insert(key, stock);
                    }
                    app.settings.active_stock =
                        Some(crate::settings::stock_key(&printer, crate::i18n::tr("Shipping 4 × 6")));
                }
                "import-background" => {
                    app.import_tab = ImportTab::Automation;
                    app.settings.watch_folder = Some(PathBuf::from("/home/demo/Labels"));
                    app.settings.watch_enabled = true;
                }
                "designer-footer" => {
                    app.settings.footer.message_enabled = true;
                    app.settings.footer.qr_enabled = true;
                    app.settings.footer.align = crate::footer::FooterAlign::Right;
                    let doc = app.designer.doc.clone();
                    app.designer.demo_document(doc);
                    app.designer.footer_open = true;
                }
                "designer-code-check" => {
                    let index = crate::design::TEMPLATES
                        .iter()
                        .position(|t| t.name == "Small product QR")
                        .unwrap_or(0);
                    let doc = crate::design::from_template(index);
                    app.designer.status = crate::design_render::check_codes(&doc, app.settings.dpi)
                        .unwrap_or_else(|e| format!("{e:#}"));
                    app.designer.demo_document(doc);
                }
                "designer-overlap" => {
                    app.settings.footer = crate::footer::Footer::default();
                    // A box dropped over the barcode: the canvas stays editable and warns.
                    let mut doc = app.designer.doc.clone();
                    if let Some(code) = doc
                        .objects
                        .iter()
                        .find(|o| matches!(o.element, Element::Barcode { .. } | Element::Qr { .. }))
                        .cloned()
                    {
                        let id = doc.add(
                            Element::Shape {
                                kind: ShapeKind::Rectangle,
                                stroke_mm: 0.6,
                                filled: false,
                            },
                            code.x_mm + code.width_mm * 0.55,
                            code.y_mm + code.height_mm * 0.3,
                            code.width_mm * 0.6,
                            code.height_mm * 0.6,
                        );
                        app.designer.demo_document(doc);
                        app.designer.select_object(id);
                    }
                }
                "printer-setup" => {
                    app.setup_step = Some(1);
                    app.stock_name = crate::i18n::tr("Shipping 4 × 6").into();
                }
                "designer-rotated" => app.designer.demo_document(rotated_demo_design()),
                "designer-fonts" => {
                    // THERMALPRINT_SCREENSHOTS_FONT gives the text a font before the chooser opens.
                    if let Ok(font) = std::env::var("THERMALPRINT_SCREENSHOTS_FONT")
                        && let Some(text) = app
                            .designer
                            .doc
                            .objects
                            .iter_mut()
                            .find(|o| matches!(o.element, Element::Text { .. }))
                    {
                        text.options.font = font;
                    }
                    app.designer.demo_font_chooser(
                        &std::env::var("THERMALPRINT_SCREENSHOTS_FONT_SEARCH").unwrap_or_default(),
                    );
                }
                "batch" => {
                    app.designer.doc = batch_demo_design();
                    app.designer.demo_batch(DEMO_CSV.as_bytes());
                }
                _ => {}
            }
            self.since = Instant::now();
            self.prepared = true;
        }
        if !self.requested && self.since.elapsed() > Duration::from_millis(1200) && !app.busy {
            std::fs::create_dir_all(&self.directory).expect("create screenshot output directory");
            let path = self.directory.join(format!("{}-{}.png", scene, self.style));
            let saved = self.saved.clone();
            let ctx = ctx.clone();
            ctx.clone().request_screenshot(move |image| {
                let pixels: Vec<u8> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                image::save_buffer(
                    &path,
                    &pixels,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                )
                .expect("save documentation screenshot");
                println!("Saved {}", path.display());
                saved.store(true, Ordering::SeqCst);
                ctx.request_repaint();
            });
            self.requested = true;
        }
    }
}

pub(super) fn seed(app: &mut ThermalPrint, ctx: &egui::Context) {
    app.settings.printer = crate::i18n::tr("Demo thermal printer").into();
    app.settings.media = "4x6".into();
    app.printers = vec![Printer {
        name: app.settings.printer.clone(),
        is_default: true,
        description: crate::i18n::tr("Demo thermal printer · example queue").into(),
        media: vec!["4x6".into(), "4x4".into()],
        media_labels: [
            ("4x6".into(), "4 × 6 in".into()),
            ("4x4".into(), "4 × 4 in".into()),
        ]
        .into(),
        media_sizes: [
            ("4x6".into(), (101.6, 152.4)),
            ("4x4".into(), (101.6, 101.6)),
        ]
        .into(),
        media_margins: Default::default(),
        resolutions: vec!["203dpi".into(), "300dpi".into()],
        resolution_option: "Resolution".into(),
        custom_media: true,
        problem: None,
    }];
    let mut doc = LabelDocument::blank(101.6, 152.4);
    doc.title = crate::i18n::tr("Northline · shipping label").into();
    let mut text = |content: &str, font_pt, bold, x, y, w, h| {
        doc.add(
            Element::Text {
                text: content.into(),
                font_pt,
                bold,
                align: TextAlign::Left,
            },
            x,
            y,
            w,
            h,
        );
    };
    text("NORTHLINE STUDIO", 17., true, 7., 7., 88., 10.);
    text(
        crate::i18n::tr("SMALL BATCH GOODS / ORDER TP-1048"),
        8.,
        false,
        7.,
        18.,
        88.,
        6.,
    );
    text(
        crate::i18n::tr("FROM\nNorthline Studio\n42 Demo Lane\nExample City, CA 00000"),
        10.,
        false,
        7.,
        31.,
        57.,
        28.,
    );
    text(crate::i18n::tr("SHIP TO"), 9., true, 7., 69., 80., 7.);
    text(
        crate::i18n::tr("Alex Morgan\n123 Example Street\nSample City, CA 00000"),
        15.,
        true,
        7.,
        79.,
        88.,
        29.,
    );
    text(
        crate::i18n::tr("DEMO LABEL / NOT POSTAGE"),
        8.,
        false,
        7.,
        140.,
        88.,
        6.,
    );
    doc.add(
        Element::Shape {
            kind: ShapeKind::DividerHorizontal,
            stroke_mm: 0.4,
            filled: false,
        },
        7.,
        63.,
        88.,
        1.,
    );
    doc.add(
        Element::Barcode {
            kind: crate::design::BarcodeKind::Code128,
            data: "TP-1048-DEMO".into(),
            show_text: true,
        },
        7.,
        115.,
        88.,
        20.,
    );
    doc.add(
        Element::Qr {
            data: "https://example.com/order/TP-1048".into(),
        },
        70.,
        31.,
        24.,
        24.,
    );
    let output = crate::design_render::render_label(&doc, 203).expect("render demo label");
    let barcode_id = doc
        .objects
        .iter()
        .find(|object| matches!(object.element, Element::Barcode { .. }))
        .map(|object| object.id);
    app.designer.doc = doc;
    if let Some(id) = barcode_id {
        app.designer.select_object(id);
    }
    app.designer.grid = true;
    app.designer.status =
        crate::i18n::tr("Sample design · editable text, barcode, and QR code").into();
    let mut page_image = image::RgbImage::from_pixel(1678, 2373, image::Rgb([255; 3]));
    image::imageops::replace(&mut page_image, &output.image, 100, 120);
    app.crop = Crop {
        x: 100. / 1678.,
        y: 120. / 2373.,
        w: output.image.width() as f32 / 1678.,
        h: output.image.height() as f32 / 2373.,
        angle: 0.,
    };
    let page = Arc::new(Page {
        image: page_image,
        width_mm: 210.,
        height_mm: 297.,
        index: 0,
        count: 1,
        path: PathBuf::from("demo-shipping-label.pdf"),
    });
    app.detection = Some(detection::detect(&page.image));
    app.original_texture = Some(ThermalPrint::texture(ctx, "demo-original", &page.image));
    app.output_texture = Some(ThermalPrint::texture(ctx, "demo-output", &output.image));
    let demo_thumb = ThermalPrint::thumbnail(ctx, &page.image);
    app.page = Some(page);
    app.output = Some(Arc::new(output));
    app.reviewed = true;
    app.settings.mode = Mode::Manual;
    app.selected = Some(0);
    app.queue = (1..=3)
        .map(|i| QueueItem {
            thumb: Some(demo_thumb.clone()),
            path: PathBuf::from(format!("demo-order-{}.pdf", 1047 + i)),
            page: 0,
            crop: app.crop,
            reviewed: true,
            mode: Mode::Manual,
        })
        .collect();
    app.status = crate::i18n::tr("Demo workspace · All sample labels are fictional").into();
}

/// The seeded demo label, bordered and printed 4.5° crooked on a US Letter page at 203 DPI.
fn straighten_demo(app: &ThermalPrint) -> Arc<Page> {
    let mut label = crate::design_render::render_label(&app.designer.doc, 203)
        .expect("render demo label")
        .image;
    let (w, h) = label.dimensions();
    for y in 0..h {
        for x in 0..w {
            if x < 6 || y < 6 || x >= w - 6 || y >= h - 6 {
                label.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
    }
    let crooked = crate::straighten::image(&label, -4.5);
    let mut page = image::RgbImage::from_pixel(1726, 2233, image::Rgb([255; 3]));
    image::imageops::replace(&mut page, &crooked, 330, 140);
    Arc::new(Page {
        image: page,
        width_mm: 215.9,
        height_mm: 279.4,
        index: 0,
        count: 1,
        path: PathBuf::from("crooked-label-letter.pdf"),
    })
}

/// A small imported page with a packing slip above the label, in two bordered groups
/// that automatic cropping treats as separate regions needing review.
fn assist_crop_demo() -> (Arc<crate::layout::Output>, Arc<Page>) {
    let mut doc = LabelDocument::blank(67.7, 76.2);
    doc.title = "Assist Crop sample".into();
    let text = |doc: &mut LabelDocument, content: &str, font_pt, bold, x, y, w, h| {
        doc.add(
            Element::Text {
                text: content.into(),
                font_pt,
                bold,
                align: TextAlign::Left,
            },
            x,
            y,
            w,
            h,
        );
    };
    for (x, y, w, h) in [(6., 6., 55., 19.), (6., 42., 55., 28.)] {
        doc.add(
            Element::Shape {
                kind: ShapeKind::Rectangle,
                stroke_mm: 0.3,
                filled: false,
            },
            x,
            y,
            w,
            h,
        );
    }
    text(&mut doc, "NORTHLINE STUDIO", 7., true, 8., 9.5, 50., 4.5);
    text(
        &mut doc,
        crate::i18n::tr("Fragile carton"),
        6.5,
        false,
        8.,
        15.,
        50.,
        4.5,
    );
    text(
        &mut doc,
        crate::i18n::tr("SHIP TO"),
        7.,
        true,
        9.,
        45.,
        49.,
        4.,
    );
    text(
        &mut doc,
        crate::i18n::tr("Alex Morgan\n123 Example Street\nSample City, CA 00000"),
        10.,
        true,
        9.,
        50.,
        49.,
        14.,
    );
    text(
        &mut doc,
        crate::i18n::tr("DEMO LABEL / NOT POSTAGE"),
        6.5,
        false,
        7.5,
        65.,
        52.,
        4.,
    );
    let output = crate::design_render::render_label(&doc, 300).expect("render the crop sample");
    let page = Arc::new(Page {
        image: output.image.clone(),
        width_mm: 67.7,
        height_mm: 76.2,
        index: 0,
        count: 1,
        path: PathBuf::from("assist-crop-sample.png"),
    });
    (Arc::new(output), page)
}

const DEMO_CSV: &str = "Name,City,SKU\nAda Lovelace,London,SKU-1001\nGrace Hopper,New York,SKU-1002\nAlan Turing,Manchester,SKU-1003\n";

/// A wide 4 × 6 inch label designed on its side with rotated printing.
fn rotated_demo_design() -> LabelDocument {
    let mut doc = LabelDocument::blank(101.6, 152.4);
    doc.set_rotated_printing(true);
    doc.title = crate::i18n::tr("Fragile carton").into();
    let text = |doc: &mut LabelDocument, content: &str, pt, bold, y, h| {
        doc.add(
            Element::Text {
                text: content.into(),
                font_pt: pt,
                bold,
                align: TextAlign::Left,
            },
            8.,
            y,
            136.,
            h,
        );
    };
    text(&mut doc, "NORTHLINE STUDIO", 26., true, 7., 13.);
    text(
        &mut doc,
        crate::i18n::tr("Handle with care · this side up · order TP-1048"),
        11.,
        false,
        22.,
        7.,
    );
    doc.add(
        Element::Shape {
            kind: ShapeKind::DividerHorizontal,
            stroke_mm: 0.6,
            filled: false,
        },
        8.,
        32.,
        136.,
        2.,
    );
    doc.add(
        Element::Barcode {
            kind: crate::design::BarcodeKind::Code128,
            data: "TP-1048-DEMO".into(),
            show_text: true,
        },
        8.,
        40.,
        100.,
        30.,
    );
    doc.add(
        Element::Qr {
            data: "https://example.com/track/TP-1048".into(),
        },
        116.,
        40.,
        28.,
        28.,
    );
    text(
        &mut doc,
        crate::i18n::tr("DEMO LABEL / NOT POSTAGE"),
        8.,
        false,
        88.,
        5.,
    );
    doc
}

fn batch_demo_design() -> LabelDocument {
    let mut doc = LabelDocument::blank(101.6, 50.8);
    doc.title = crate::i18n::tr("Customer label").into();
    let text = |doc: &mut LabelDocument, content: &str, pt, bold, y, h| {
        doc.add(
            Element::Text {
                text: content.into(),
                font_pt: pt,
                bold,
                align: TextAlign::Left,
            },
            5.,
            y,
            90.,
            h,
        );
    };
    text(
        &mut doc,
        crate::i18n::tr("Ship to: ${Name}"),
        16.,
        true,
        5.,
        10.,
    );
    text(&mut doc, "${City}   #${serial}", 12., false, 17., 8.);
    doc.add(
        Element::Barcode {
            kind: crate::design::BarcodeKind::Code128,
            data: "${SKU}".into(),
            show_text: true,
        },
        5.,
        28.,
        60.,
        16.,
    );
    doc.add(
        Element::Qr {
            data: "https://example.com/${SKU}".into(),
        },
        72.,
        26.,
        20.,
        20.,
    );
    doc
}

fn demo_history() -> Vec<crate::history::Entry> {
    use crate::history::{Entry, Kind};
    let entry = |time: &str, title: &str, copies, kind| Entry {
        time: time.into(),
        printer: crate::i18n::tr("Demo thermal printer").into(),
        title: title.into(),
        copies,
        kind,
        ..Default::default()
    };
    vec![
        entry(
            "2026-11-07 09:14",
            &format!(
                "{} · {} 3",
                crate::i18n::tr("Customer label"),
                crate::i18n::tr("batch of")
            ),
            1,
            Kind::Design,
        ),
        entry("2026-11-07 09:02", "demo-order-1048.pdf", 1, Kind::Import),
        entry(
            "2026-11-06 16:40",
            crate::i18n::tr("Shelf tag"),
            2,
            Kind::Design,
        ),
    ]
}

/// Images that are drawn straight from the renderer: a sheet of every barcode type, and
/// the alignment test label.
fn save_reference(scene: &str, directory: &std::path::Path) {
    std::fs::create_dir_all(directory).expect("create output directory");
    let image = match scene {
        "alignment-test" => crate::calibration::alignment_test(101.6, 152.4, 203).image,
        _ => {
            crate::design_render::render_label(&barcode_sheet(), 300)
                .expect("render barcode sheet")
                .image
        }
    };
    let path = directory.join(format!("{scene}.png"));
    image.save(&path).expect("save reference image");
    println!("Saved {}", path.display());
}

fn barcode_sheet() -> LabelDocument {
    use crate::design::BarcodeKind::{
        Codabar, Code39, Code93, Code128, DataMatrix, Ean8, Ean13, Itf, UpcA,
    };
    let rows = [
        (Code128, "Code 128", "SKU-48213"),
        (Code39, "Code 39", "THERMAL"),
        (Code93, "Code 93", "TP-93"),
        (Ean13, "EAN-13", "5901234123457"),
        (Ean8, "EAN-8", "55123457"),
        (UpcA, "UPC-A", "036000291452"),
        (Itf, "ITF (Interleaved 2 of 5)", "12345670"),
        (Codabar, "Codabar", "A40156B"),
        (DataMatrix, "Data Matrix", "TP-1048-DEMO"),
    ];
    let mut doc = LabelDocument::blank(100., 150.);
    doc.title = "Barcode types".into();
    for (index, (kind, name, data)) in rows.into_iter().enumerate() {
        let y = 4. + index as f32 * 15.5;
        doc.add(
            Element::Text {
                text: name.into(),
                font_pt: 8.,
                bold: true,
                align: TextAlign::Left,
            },
            4.,
            y,
            60.,
            5.,
        );
        let (x, width, height) = if kind == DataMatrix {
            (4., 12., 12.)
        } else {
            (4., 70., 9.)
        };
        doc.add(
            Element::Barcode {
                kind,
                data: data.into(),
                show_text: false,
            },
            x,
            y + 5.,
            width,
            height,
        );
    }
    doc
}
