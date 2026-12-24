//! "Return an item to Amazon": open your orders on Amazon in the browser, then print the
//! label it gives you, or put its QR code on a label with the return number and product.
use super::*;
use crate::{
    design::QrCopy,
    i18n::tr,
    return_label::{self, AMAZON_SITES},
};

/// Common small label sizes, offered with the printer's own.
const SIZES: [(&str, f32, f32); 6] = [
    ("2 × 1 in", 50.8, 25.4),
    ("2.25 × 1.25 in", 57.15, 31.75),
    ("3 × 1 in", 76.2, 25.4),
    ("3 × 2 in", 76.2, 50.8),
    ("4 × 3 in", 101.6, 76.2),
    ("4 × 6 in", 101.6, 152.4),
];

type Reading = mpsc::Receiver<anyhow::Result<QrCopy>>;

#[derive(Default)]
pub(super) struct ReturnForm {
    /// The Amazon store; empty until the window is first drawn.
    site: String,
    /// Amazon gave a QR code, not a label to print.
    qr: bool,
    copy: Option<QrCopy>,
    reading: Option<Reading>,
    error: Option<String>,
    number: String,
    product: String,
    /// Label width and height in mm; zero until the window is first drawn.
    size: (f32, f32),
    /// The label as last drawn, or why it cannot be.
    preview: Option<(LabelDocument, Result<egui::TextureHandle, String>)>,
}

impl Designer {
    pub(crate) fn open_return(&mut self) {
        if self.return_form.is_none() {
            self.return_form = Some(ReturnForm {
                qr: true,
                ..Default::default()
            });
        }
    }

    /// The window filled in with sample values (documentation screenshots only).
    pub(crate) fn demo_return(&mut self, finished: bool) {
        let code = qrcode::QrCode::new("EXAMPLE-RETURN-DxR4tKq2RRMA-114-5551234-7654321")
            .expect("the sample fits a QR code");
        let side = (code.width() as u32 + 8) * 6;
        let image = image::RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 6) as usize, (y / 6) as usize);
            let inside = 4..code.width() + 4;
            let dark = inside.contains(&x)
                && inside.contains(&y)
                && code[(x - 4, y - 4)] == qrcode::Color::Dark;
            image::Rgb([if dark { 0 } else { 255 }; 3])
        });
        let form = ReturnForm {
            qr: true,
            copy: crate::qr_reader::read(&image).ok(),
            number: "DxR4tKq2RRMA".into(),
            product: "Wireless Noise Cancelling Headphones, Over-Ear, Black".into(),
            size: (50.8, 25.4),
            ..Default::default()
        };
        if finished {
            if let Some(copy) = &form.copy {
                let doc = return_label::build(copy, &form.number, &form.product, 50.8, 25.4);
                self.replace_document(doc, None, false);
            }
        } else {
            self.return_form = Some(form);
        }
    }

    /// The Home card that opens the window.
    pub(crate) fn return_card(&self, ui: &mut egui::Ui) -> egui::Response {
        let title = tr("Return an item to Amazon");
        let text =
            tr("Print the return label, or put Amazon's QR code on a label that fits your paper.");
        let dark = ui.visuals().dark_mode;
        let accent = crate::ui::theme::accent(ui.visuals());
        let width = ui.available_width();
        let galley = |ui: &egui::Ui, text: &str, size: f32, color: Color32| {
            ui.painter().layout(
                text.to_owned(),
                egui::FontId::proportional(size),
                color,
                width - 120.,
            )
        };
        let title_galley = galley(ui, title, 17., ui.visuals().strong_text_color());
        let text_galley = galley(ui, text, 14., ui.visuals().weak_text_color());
        let text_h = title_galley.size().y + 3. + text_galley.size().y;
        let height = (text_h + 28.).max(76.);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        let hovered = response.hovered() || response.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            16.,
            if dark {
                Color32::from_rgb(34, 42, 45)
            } else {
                Color32::WHITE
            },
            if hovered {
                Stroke::new(2., accent)
            } else {
                Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color)
            },
            StrokeKind::Inside,
        );
        let logo = Rect::from_center_size(
            Pos2::new(rect.left() + 40., rect.center().y),
            Vec2::splat(34.),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(logo), |ui| {
            ai_panel::logo_named(ui, "amazon", 34.);
        });
        let top = Pos2::new(rect.left() + 76., rect.center().y - text_h / 2.);
        let below = Vec2::new(0., title_galley.size().y + 3.);
        ui.painter().galley(top, title_galley, accent);
        ui.painter().galley(top + below, text_galley, accent);
        let tip = Pos2::new(rect.right() - 24., rect.center().y);
        for dy in [-7., 7.] {
            ui.painter()
                .line_segment([tip + Vec2::new(-5., dy), tip], Stroke::new(2.4, accent));
        }
        response
    }

    /// Whether files dropped on the window go to the return window.
    pub(crate) fn return_takes_files(&self) -> bool {
        self.return_form.is_some()
    }

    /// Use a file: a label goes to Import & Convert, a picture is searched for its QR code.
    pub(crate) fn return_read(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(form) = &mut self.return_form else {
            return;
        };
        if form.qr {
            form.read(ctx, move || {
                // Amazon's page saved as a PDF can have the code on a later page.
                let first = crate::document::load(&path, 0)?;
                let count = first.count.min(5);
                let mut result = crate::qr_reader::read(&first.image);
                for index in 1..count {
                    if result.is_ok() {
                        break;
                    }
                    if let Ok(copy) = crate::document::load(&path, index)
                        .and_then(|page| crate::qr_reader::read(&page.image))
                    {
                        result = Ok(copy);
                    }
                }
                result
            });
        } else {
            self.show_import_request = Some(path);
            self.return_form = None;
        }
    }

    pub(crate) fn return_window(
        &mut self,
        ctx: &egui::Context,
        settings: &Settings,
        printers: &[Printer],
    ) {
        let Some(mut form) = self.return_form.take() else {
            return;
        };
        if form.site.is_empty() {
            form.site = return_label::amazon_site(&settings.amazon_site).into();
        }
        if form.size.0 <= 0. {
            form.size = (settings.width_mm, settings.height_mm);
        }
        // Home can open this window before the Label Designer was ever shown.
        self.printer_sizes = printer_sizes(settings, printers);
        form.poll(ctx);
        let mut open = true;
        let mut chosen = None;
        let mut finish = false;
        egui::Window::new(tr("Return an item to Amazon"))
            .default_pos(window_start(ctx))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .inner_margin(egui::Margin::symmetric(18, 12)),
            )
            .show(ctx, |ui| {
                // As tall as its content, and scrolling only when the app window is short.
                let height = (ctx.content_rect().height() - 150.).max(240.);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        ui.set_width(460.);
                        let step = |ui: &mut egui::Ui, text: &str| {
                            ui.label(RichText::new(text).strong());
                        };
                        step(ui, tr("1. Get the label or QR code from Amazon"));
                        ui.horizontal_wrapped(|ui| {
                            ai_panel::logo_named(ui, "amazon", 22.);
                            egui::ComboBox::from_id_salt("amazon-site")
                                .selected_text(form.site.as_str())
                                .show_ui(ui, |ui| {
                                    for site in AMAZON_SITES {
                                        if ui.selectable_label(form.site == *site, *site).clicked()
                                        {
                                            form.site = (*site).into();
                                            self.amazon_site_request = Some(form.site.clone());
                                        }
                                    }
                                })
                                .response
                                .accessible_name(tr("Amazon store"));
                            if icon_button(ui, "External link", tr("Open my Amazon orders")).clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(return_label::orders_page(
                                    &form.site,
                                )));
                            }
                        });
                        ui.label(
                            RichText::new(tr("Your orders open in your browser, where you sign in to Amazon. Start or open the return there, then save its label, or save or copy a picture of its QR code. ThermalPrint never sees your Amazon account."))
                                .small()
                                .weak(),
                        );
                        ui.add_space(8.);
                        step(ui, tr("2. What did Amazon give you?"));
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut form.qr, true, tr("A QR code"));
                            ui.radio_value(&mut form.qr, false, tr("A label to print"));
                        });
                        if !form.qr {
                            ui.label(tr("Open the PDF or picture. ThermalPrint finds the label on the page and fits it to your paper."));
                            if primary_button(ui, true, "Import label", tr("Choose the label…"), Vec2::ZERO)
                                .clicked()
                            {
                                chosen = choose_file();
                            }
                            return;
                        }
                        ui.horizontal_wrapped(|ui| {
                            let ready = form.reading.is_none();
                            if icon_button_enabled(ui, ready, "Import label", tr("Choose a picture…")).clicked() {
                                chosen = choose_file();
                            }
                            if icon_button_enabled(ui, ready, "Duplicate", tr("Paste a picture")).clicked() {
                                form.paste(ctx);
                            }
                            if form.reading.is_some() {
                                ui.spinner();
                                ui.label(tr("Reading the QR code…"));
                            } else if form.copy.is_some() {
                                ui.label(
                                    RichText::new(format!("✔ {}", tr("QR code read")))
                                        .strong()
                                        .color(crate::ui::theme::accent(ui.visuals())),
                                );
                            }
                        });
                        if let Some(error) = &form.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        ui.add_space(8.);
                        step(ui, tr("3. Add the details and choose the label size"));
                        egui::Grid::new("return-details")
                            .num_columns(2)
                            .spacing([12., 8.])
                            .show(ui, |ui| {
                                for (label, text) in [
                                    ("RMA number", &mut form.number),
                                    ("Product name", &mut form.product),
                                ] {
                                    ui.label(tr(label));
                                    ui.add(
                                        egui::TextEdit::singleline(text)
                                            .hint_text(tr("Optional"))
                                            .desired_width(300.),
                                    )
                                    .text_menu(text)
                                    .accessible_name(tr(label));
                                    ui.end_row();
                                }
                                ui.label(tr("Label size"));
                                ui.horizontal_wrapped(|ui| {
                                    form.size_picker(ui, &self.printer_sizes)
                                });
                                ui.end_row();
                            });
                        let Some(copy) = &form.copy else {
                            return;
                        };
                        let doc = return_label::build(
                            copy,
                            &form.number,
                            &form.product,
                            form.size.0,
                            form.size.1,
                        );
                        if form.preview.as_ref().is_none_or(|(drawn, _)| *drawn != doc) {
                            let drawn = draw(ctx, &doc, settings.dpi);
                            form.preview = Some((doc.clone(), drawn));
                        }
                        ui.add_space(8.);
                        let ok = match form.preview.as_ref().map(|(_, drawn)| drawn) {
                            Some(Ok(texture)) => {
                                let size = texture.size_vec2();
                                let scale = (420. / size.x).min(210. / size.y).min(1.);
                                ui.vertical_centered(|ui| {
                                    egui::Frame::new()
                                        .fill(Color32::WHITE)
                                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                                        .show(ui, |ui| {
                                            ui.image((texture.id(), size * scale));
                                        });
                                });
                                true
                            }
                            Some(Err(error)) => {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                                false
                            }
                            None => false,
                        };
                        if ok
                            && return_label::module_mm(&doc, settings.dpi)
                                .is_some_and(|mm| mm < return_label::MIN_MODULE_MM)
                        {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                tr("This code has a lot of data, so its squares are very small at this size. Use a larger label, or scan a test print first."),
                            );
                        }
                        ui.add_space(6.);
                        ui.vertical_centered(|ui| {
                            finish = primary_button(
                                ui,
                                ok,
                                "Design label",
                                tr("Create the return label"),
                                Vec2::new(220., 36.),
                            )
                            .on_hover_text(tr("Opens in Label Designer, ready to check and print"))
                            .clicked();
                        });
                    });
            });
        // Ctrl+V of a screenshot works anywhere in the window.
        if form.qr && form.reading.is_none() {
            let pasted = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::PasteImage(image) => ai_files::picture(image),
                    _ => None,
                })
            });
            if let Some(image) = pasted {
                form.read_picture(ctx, image);
            }
        }
        if finish && let Some((doc, _)) = form.preview.take() {
            self.show_designer_request = true;
            self.request_action(PendingAction::Return(Box::new(doc)));
            return;
        }
        if open {
            self.return_form = Some(form);
        }
        if let Some(path) = chosen {
            self.return_read(ctx, path);
        }
    }
}

impl ReturnForm {
    /// Read a code in the background; large photos take a moment.
    fn read(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> anyhow::Result<QrCopy> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.error = None;
        self.copy = None;
        self.reading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    fn read_picture(&mut self, ctx: &egui::Context, image: image::DynamicImage) {
        self.read(ctx, move || {
            crate::qr_reader::read(&crate::document::opaque(image))
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(reading) = &self.reading else {
            return;
        };
        match reading.try_recv() {
            Ok(Ok(copy)) => self.copy = Some(copy),
            Ok(Err(error)) => self.error = Some(format!("{error:#}")),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some(tr("The picture could not be read").into());
            }
        }
        self.reading = None;
    }

    /// Use the picture, or the copied picture file, on the clipboard.
    fn paste(&mut self, ctx: &egui::Context) {
        if let Some(path) = ai_files::copied_files().and_then(|files| files.into_iter().next()) {
            self.read(ctx, move || {
                crate::qr_reader::read(&crate::document::load(&path, 0)?.image)
            });
            return;
        }
        let image = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_image())
            .ok()
            .and_then(|image| {
                image::RgbaImage::from_raw(
                    image.width as u32,
                    image.height as u32,
                    image.bytes.into_owned(),
                )
            });
        match image {
            Some(image) => self.read_picture(ctx, image.into()),
            None => {
                self.error = Some(
                    tr("There is no picture to paste. Copy a screenshot of the QR code first")
                        .into(),
                );
            }
        }
    }

    fn size_picker(&mut self, ui: &mut egui::Ui, printer: &[(String, String, f32, f32)]) {
        let same = |w: f32, h: f32| (w - self.size.0).abs() < 0.3 && (h - self.size.1).abs() < 0.3;
        let current = SIZES
            .iter()
            .find(|(_, w, h)| same(*w, *h))
            .map(|(name, ..)| (*name).to_owned())
            .or_else(|| {
                printer
                    .iter()
                    .find(|(_, _, w, h)| same(*w, *h))
                    .map(|(_, name, ..)| name.clone())
            })
            .unwrap_or_else(|| tr("Custom").into());
        let mut picked = None;
        egui::ComboBox::from_id_salt("return-size")
            .selected_text(current)
            .width(130.)
            .show_ui(ui, |ui| {
                for (name, w, h) in SIZES {
                    if ui.selectable_label(same(w, h), name).clicked() {
                        picked = Some((w, h));
                    }
                }
                if !printer.is_empty() {
                    ui.separator();
                }
                for (_, name, w, h) in printer {
                    if ui.selectable_label(same(*w, *h), name).clicked() {
                        picked = Some((*w, *h));
                    }
                }
            })
            .response
            .accessible_name(tr("Label size"));
        if let Some(size) = picked {
            self.size = size;
        }
        for (value, label) in [(&mut self.size.0, "Width"), (&mut self.size.1, "Height")] {
            ui.add(
                egui::DragValue::new(value)
                    .range(20.0..=300.0)
                    .speed(0.5)
                    .max_decimals(1)
                    .suffix(" mm"),
            )
            .on_hover_text(tr(label))
            .accessible_name(tr(label));
        }
    }
}

fn choose_file() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().add_filter(
        tr("Labels"),
        &[
            "png", "jpg", "jpeg", "webp", "pdf", "bmp", "tif", "tiff", "zpl", "prn",
        ],
    );
    if let Some(downloads) = directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(std::path::Path::to_path_buf))
    {
        dialog = dialog.set_directory(downloads);
    }
    dialog.pick_file()
}

/// Draw the label as it prints.
fn draw(ctx: &egui::Context, doc: &LabelDocument, dpi: u32) -> Result<egui::TextureHandle, String> {
    let output = design_render::render_label(doc, dpi).map_err(|error| format!("{error:#}"))?;
    let size = [
        output.image.width() as usize,
        output.image.height() as usize,
    ];
    Ok(ctx.load_texture(
        "return-label",
        egui::ColorImage::from_rgb(size, output.image.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(designer: &mut Designer, ctx: &egui::Context, settings: &Settings) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000., 800.))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            designer.return_window(ui.ctx(), settings, &[]);
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn a_saved_picture_becomes_a_preview_at_the_paper_size() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("qr.png");
        let code = qrcode::QrCode::new("RETURN-1").unwrap();
        let side = (code.width() as u32 + 8) * 5;
        image::GrayImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 5) as usize, (y / 5) as usize);
            let inside = 4..code.width() + 4;
            let dark = inside.contains(&x)
                && inside.contains(&y)
                && code[(x - 4, y - 4)] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        })
        .save(&path)
        .unwrap();
        let settings = Settings {
            width_mm: 50.8,
            height_mm: 25.4,
            amazon_site: "amazon.de".into(),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut designer = Designer::new();
        assert!(!designer.return_takes_files());
        designer.open_return();
        assert!(designer.return_takes_files());
        frame(&mut designer, &ctx, &settings);
        designer.return_read(&ctx, path.clone());
        for _ in 0..200 {
            frame(&mut designer, &ctx, &settings);
            let form = designer.return_form.as_ref().unwrap();
            if form.preview.is_some() || form.error.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let form = designer.return_form.as_mut().unwrap();
        assert_eq!((form.site.as_str(), &form.error), ("amazon.de", &None));
        let (doc, drawn) = form.preview.take().unwrap();
        assert!(drawn.is_ok());
        assert_eq!((doc.width_mm, doc.height_mm), (50.8, 25.4));
        designer.apply_action(PendingAction::Return(Box::new(doc)));
        assert!(designer.is_modified() && designer.doc.objects.len() == 1);

        // A label to print goes to Import & Convert instead.
        designer.return_form.as_mut().unwrap().qr = false;
        designer.return_read(&ctx, path.clone());
        assert_eq!(designer.show_import_request, Some(path));
        assert!(!designer.return_takes_files());
    }
}
