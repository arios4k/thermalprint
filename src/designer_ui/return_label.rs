//! "Return an item to Amazon": open the return in the Amazon window and put its QR code on a
//! label with the return number and product, or print the PDF label Amazon gives instead.
use super::*;
use crate::{
    amazon_window::{self, Chosen},
    design::QrCopy,
    i18n::tr,
    return_label::{self, AMAZON_SITES},
    return_page::{self, Details},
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

/// What a picture held.
struct Read {
    copy: anyhow::Result<QrCopy>,
    /// What else its page says; `None` when its words could not be read.
    details: Option<Details>,
}

#[derive(Default)]
pub(super) struct ReturnForm {
    /// The Amazon store; empty until the window is first drawn.
    site: String,
    copy: Option<QrCopy>,
    reading: Option<mpsc::Receiver<Read>>,
    /// The file window, open on its own thread so the app keeps responding.
    choosing: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// The Amazon window, while it is open; it gives nothing when it is just closed.
    amazon: Option<mpsc::Receiver<anyhow::Result<Option<Chosen>>>>,
    error: Option<String>,
    number: String,
    product: String,
    /// A print on its way, and whether the label shown was printed.
    printing: Option<mpsc::Receiver<anyhow::Result<String>>>,
    printed: bool,
    /// Label width and height in mm; zero until the window is first drawn.
    size: (f32, f32),
    /// The label as last drawn, or why it cannot be.
    preview: Option<(LabelDocument, Result<egui::TextureHandle, String>)>,
}

impl Designer {
    pub(crate) fn open_return(&mut self) {
        if self.return_form.is_none() {
            self.return_form = Some(ReturnForm::default());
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
        let Ok(copy) = crate::qr_reader::read(&image) else {
            return;
        };
        let number = "DxR4tKq2RRMA";
        let product = "Wireless Noise Cancelling Headphones, Over-Ear, Black";
        if finished {
            let doc = return_label::build(&copy, number, product, 50.8, 25.4);
            self.replace_document(doc, None, false);
            return;
        }
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(Read {
            copy: Ok(copy),
            details: Some(Details {
                number: Some(number.into()),
                product: Some(product.into()),
            }),
        });
        self.return_form = Some(ReturnForm {
            reading: Some(rx),
            size: (50.8, 25.4),
            ..Default::default()
        });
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

    /// The two ways to start: Amazon's page for a QR code, or a file for a full label.
    fn return_choices(&mut self, ui: &mut egui::Ui, form: &mut ReturnForm) {
        let ctx = ui.ctx().clone();
        ui.label(
            RichText::new(tr("What did Amazon give you?"))
                .strong()
                .size(16.),
        );
        choice(ui, "Add QR code", tr("A QR code"), |ui| {
            let steps = [
                tr("Open Amazon and sign in."),
                tr("Open the return that shows its QR code."),
                tr("Press Use this return. ThermalPrint reads the whole page for you."),
            ];
            for (index, text) in steps.into_iter().enumerate() {
                instruction(ui, index + 1, text);
            }
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                ai_panel::logo_named(ui, "amazon", 24.);
                egui::ComboBox::from_id_salt("amazon-site")
                    .selected_text(form.site.as_str())
                    .show_ui(ui, |ui| {
                        for site in AMAZON_SITES {
                            if ui.selectable_label(form.site == *site, *site).clicked() {
                                form.site = (*site).into();
                                self.amazon_site_request = Some(form.site.clone());
                            }
                        }
                    })
                    .response
                    .accessible_name(tr("Amazon store"));
                let ready = amazon_window::available() && form.amazon.is_none();
                let label = tr("Open Amazon in ThermalPrint");
                if primary_button(ui, ready, "Add QR code", label, Vec2::ZERO).clicked() {
                    form.open_amazon(&ctx);
                }
            });
            if form.amazon.is_some() {
                in_amazon(ui);
            } else if amazon_window::available() {
                let note =
                    tr("You sign in to Amazon yourself. ThermalPrint never reads your password.");
                ui.label(RichText::new(note).small().weak());
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, tr(MISSING));
            }
        });
        ui.add_space(4.);
        choice(ui, "Import label", tr("A full label (PDF)"), |ui| {
            ui.label(tr(
                "Choose the file you downloaded. ThermalPrint fits it to your paper.",
            ));
            let ready = form.choosing.is_none();
            if icon_button_enabled(ui, ready, "Import label", tr("Choose a PDF…")).clicked() {
                form.choose(&ctx);
            }
        });
    }

    /// Whether files dropped on the window go to the return window.
    pub(crate) fn return_takes_files(&self) -> bool {
        self.return_form.is_some()
    }

    /// Use a file: it is Amazon's finished label, so it goes to Import & Convert, which prints
    /// it as it is.
    pub(crate) fn return_file(&mut self, path: PathBuf) {
        self.show_import_request = Some(path);
        self.return_form = None;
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
            form.size = start_size(settings);
        }
        // Home can open this window before the Label Designer was ever shown.
        self.printer_sizes = printer_sizes(settings, printers);
        let chosen = form.poll(ctx);
        let mut open = true;
        let mut finish = false;
        // The label as drawn, when it can be printed.
        let mut ready = None;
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
                // Print stays below it, always in sight.
                let below = if form.copy.is_some() { 245. } else { 150. };
                let height = (ctx.content_rect().height() - below).max(200.);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        ui.set_width(500.);
                        progress(
                            ui,
                            match (&form.copy, form.printed || form.printing.is_some()) {
                                (None, _) => 0,
                                (Some(_), false) => 1,
                                (Some(_), true) => 2,
                            },
                        );
                        ui.separator();
                        if form.copy.is_none() && form.reading.is_none() {
                            self.return_choices(ui, &mut form);
                        }
                        if let Some(error) = &form.error {
                            ui.colored_label(ui.visuals().error_fg_color, error);
                        }
                        if form.reading.is_some() {
                            waiting(ui, tr("Reading the page…"));
                        }
                        if form.copy.is_none() {
                            return;
                        }
                        if form.amazon.is_some() {
                            in_amazon(ui);
                        }
                        ui.label(
                            RichText::new(tr("Check the details and choose the label size")).strong(),
                        );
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
                                            .desired_width(340.),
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
                                // A tall label gets more room when the app window has it.
                                let roomy = ctx.content_rect().height() > 800.;
                                let height = if roomy { 230. } else { 150. };
                                let scale = (420. / size.x).min(height / size.y).min(1.);
                                ui.vertical_centered(|ui| {
                                    let label = ui.image((texture.id(), size * scale)).rect;
                                    ui.painter().rect_stroke(
                                        label,
                                        0.,
                                        ui.visuals().widgets.noninteractive.bg_stroke,
                                        StrokeKind::Outside,
                                    );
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
                        if ok {
                            ready = Some(doc);
                        }
                    });
                if let Some(doc) = &ready {
                    let target = print_target(settings, printers, form.size);
                    finish = form.print_row(ui, doc, target);
                }
            });
        if finish && let Some((doc, _)) = form.preview.take() {
            self.show_designer_request = true;
            self.request_action(PendingAction::Return(Box::new(doc)));
            return;
        }
        if open {
            self.return_form = Some(form);
        }
        if let Some(path) = chosen {
            self.return_file(path);
        }
    }
}

impl ReturnForm {
    /// Read a code in the background; large photos take a moment.
    fn read(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Read + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.error = None;
        // Another picture is another item: its label must not keep the last one's details.
        if self.copy.is_some() {
            self.number.clear();
            self.product.clear();
        }
        self.printed = false;
        self.copy = None;
        self.reading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    /// Take what the background work finished; returns a PDF that was chosen or downloaded.
    fn poll(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if let Some(reading) = &self.reading {
            match reading.try_recv() {
                Ok(Read { copy, details }) => {
                    // The newest picture's details replace what was there.
                    if let Some(found) = &details {
                        for (field, value) in [
                            (&mut self.number, &found.number),
                            (&mut self.product, &found.product),
                        ] {
                            if let Some(value) = value {
                                value.clone_into(field);
                            }
                        }
                    }
                    match copy {
                        Ok(copy) => self.copy = Some(copy),
                        Err(error) => self.error = Some(format!("{error:#}")),
                    }
                    self.reading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some(tr("The picture could not be read").into());
                    self.reading = None;
                }
            }
        }
        if let Some(amazon) = &self.amazon {
            match amazon.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                result => {
                    self.amazon = None;
                    match result {
                        Ok(Ok(Some(Chosen::Picture(picture, page)))) => {
                            self.read(ctx, move || {
                                read_page(&crate::document::opaque(picture), page)
                            });
                        }
                        Ok(Ok(Some(Chosen::File(path)))) => return Some(path),
                        Ok(Err(error)) => {
                            tracing::warn!("Cannot get the return: {error:#}");
                            // The cause is technical; the message says what to do instead.
                            self.error = Some(error.to_string());
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(printing) = &self.printing {
            match printing.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                result => {
                    match result {
                        Ok(Ok(_)) => self.printed = true,
                        Ok(Err(error)) => self.error = Some(format!("{error:#}")),
                        Err(_) => self.error = Some(tr("The label could not be printed").into()),
                    }
                    self.printing = None;
                }
            }
        }
        match self.choosing.as_ref()?.try_recv() {
            Err(mpsc::TryRecvError::Empty) => None,
            result => {
                self.choosing = None;
                result.ok().flatten()
            }
        }
    }

    /// Show Amazon in a window of its own, until the person uses a return or closes it.
    fn open_amazon(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.amazon = Some(rx);
        let (ctx, site) = (ctx.clone(), self.site.clone());
        std::thread::spawn(move || {
            let _ = tx.send(amazon_window::take(&site));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        });
    }

    /// Open the file window.
    fn choose(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.choosing = Some(rx);
        let ctx = ctx.clone();
        let work = move || {
            let _ = tx.send(choose_file());
            ctx.request_repaint();
        };
        // macOS only allows windows on the main thread.
        if cfg!(target_os = "macos") {
            work();
        } else {
            std::thread::spawn(work);
        }
    }

    /// Print the label on `printer`, on its paper of the label's size, as the Label Designer does.
    fn print(
        &mut self,
        ctx: &egui::Context,
        doc: LabelDocument,
        settings: Settings,
        printer: Printer,
    ) {
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.printed = false;
        self.printing = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let work = || {
                let output = design_render::render_label(&doc, settings.dpi)?;
                let submitted = printing::submit(&output, &settings, &printer)?;
                crate::history::record(
                    crate::history::design_entry(&doc, None, &settings.printer, 1)
                        .with_settings(&settings, None),
                );
                Ok(submitted)
            };
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    /// Print, and what it prints on. Returns whether to open the label in Label Designer.
    fn print_row(
        &mut self,
        ui: &mut egui::Ui,
        doc: &LabelDocument,
        target: Result<(Settings, Printer), &'static str>,
    ) -> bool {
        let idle = self.printing.is_none() && self.reading.is_none();
        let label = if !idle {
            tr("Printing")
        } else if self.printed {
            tr("Print again")
        } else {
            tr("Print")
        };
        ui.add_space(6.);
        let (print, next) = ui
            .horizontal(|ui| {
                let size = Vec2::new(150., 40.);
                let print = primary_button(ui, idle && target.is_ok(), "Print device", label, size);
                (
                    print.clicked(),
                    ui.add_enabled(
                        idle && self.amazon.is_none(),
                        egui::Button::new(tr("Next return")),
                    )
                    .clicked(),
                )
            })
            .inner;
        if next {
            self.open_amazon(ui.ctx());
        }
        let done =
            tr("Sent to the printer. Stick the label on this product, then press Next return.");
        match target {
            Ok((settings, printer)) => {
                if self.printed {
                    let accent = crate::ui::theme::accent(ui.visuals());
                    let done = RichText::new(format!("✔ {done}")).strong().color(accent);
                    ui.add(egui::Label::new(done).wrap());
                } else {
                    let on =
                        crate::i18n::trf!("Prints one label on {printer}", printer = printer.name);
                    ui.label(RichText::new(on).small().weak());
                }
                if print {
                    self.print(ui.ctx(), doc.clone(), settings, printer);
                }
            }
            Err(why) => {
                ui.colored_label(ui.visuals().warn_fg_color, why);
            }
        }
        ui.horizontal(|ui| {
            let edit = icon_button(ui, "Design label", tr("Edit in Label Designer"));
            ui.label(RichText::new(tr("Optional")).small().weak());
            edit.clicked()
        })
        .inner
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

/// What the Amazon window needs, when it is not there.
const MISSING: &str = if cfg!(windows) {
    "This needs Microsoft Edge WebView2. Install it from Microsoft's website, then open ThermalPrint again."
} else {
    "This needs WebKitGTK. Install libwebkit2gtk-4.1-0 (Ubuntu, Debian) or webkit2gtk4.1 (Fedora), then open ThermalPrint again."
};

/// Shown while the person looks for the return.
const IN_AMAZON: &str =
    "Amazon is open in its own window. Open your return there, then press Use this return.";

/// Holds still, unlike [`waiting`]: this can stay for minutes, and a spinner would keep the app
/// drawing while Amazon's page needs the processor.
fn in_amazon(ui: &mut egui::Ui) {
    let accent = crate::ui::theme::accent(ui.visuals());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
        paint_tool_icon_scaled(ui.painter(), rect.center(), accent, "Info", 1.);
        ui.add(egui::Label::new(tr(IN_AMAZON)).wrap());
    });
}

fn waiting(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.add(egui::Label::new(text).wrap());
    });
}

/// Where the person is, from getting the return to the label on the product.
fn progress(ui: &mut egui::Ui, now: usize) {
    let steps = [
        tr("Get the return"),
        tr("Check the label"),
        tr("Print and stick it on"),
    ];
    let visuals = ui.visuals().clone();
    let accent = crate::ui::theme::accent(&visuals);
    let quiet = visuals.widgets.noninteractive.bg_stroke.color;
    let width = ui.available_width() / steps.len() as f32;
    let galleys: Vec<_> = steps
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let mut job = egui::text::LayoutJob::simple(
                (*text).to_owned(),
                egui::FontId::proportional(13.),
                if index == now {
                    visuals.strong_text_color()
                } else {
                    visuals.weak_text_color()
                },
                width - 12.,
            );
            job.halign = egui::Align::Center;
            ui.painter().layout_job(job)
        })
        .collect();
    let text_h = galleys.iter().map(|g| g.size().y).fold(0., f32::max);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 26. + 5. + text_h),
        Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, steps[now]));
    for (index, galley) in galleys.into_iter().enumerate() {
        let center = Pos2::new(rect.left() + width * (index as f32 + 0.5), rect.top() + 13.);
        if index > 0 {
            let line = [
                center - Vec2::new(width - 21., 0.),
                center - Vec2::new(21., 0.),
            ];
            let color = if index <= now { accent } else { quiet };
            ui.painter().line_segment(line, Stroke::new(2., color));
        }
        badge(ui, center, 13., index + 1, index <= now, index < now);
        ui.painter().galley(
            Pos2::new(center.x, rect.top() + 31.),
            galley,
            visuals.text_color(),
        );
    }
}

/// A numbered circle, or a tick once that step is done.
fn badge(ui: &egui::Ui, center: Pos2, radius: f32, number: usize, filled: bool, done: bool) {
    let painter = ui.painter();
    let color = if filled {
        painter.circle_filled(center, radius, crate::ui::theme::ACCENT_LIGHT);
        Color32::WHITE
    } else {
        let edge = ui.visuals().widgets.noninteractive.bg_stroke.color;
        painter.circle_stroke(center, radius - 0.75, Stroke::new(1.5, edge));
        ui.visuals().weak_text_color()
    };
    if done {
        let tick = [(-4.5, 0.5), (-1.5, 3.5), (4.5, -3.5)];
        let points = tick.map(|(x, y)| center + Vec2::new(x, y)).to_vec();
        painter.line(points, Stroke::new(2., color));
    } else {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            number,
            egui::FontId::proportional(radius * 1.1),
            color,
        );
    }
}

/// One numbered line of what to do.
fn instruction(ui: &mut egui::Ui, number: usize, text: &str) {
    ui.scope(|ui| {
        // Closer together than buttons are.
        ui.spacing_mut().interact_size.y = 22.;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
            badge(ui, rect.center(), 10., number, true, false);
            ui.add(egui::Label::new(text).wrap());
        });
    });
}

/// One of the two things Amazon can give, in a frame of its own.
fn choice(ui: &mut egui::Ui, icon: &str, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    let accent = crate::ui::theme::accent(ui.visuals());
    egui::Frame::group(ui.style())
        .corner_radius(12.)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.), Sense::hover());
                paint_tool_icon_scaled(ui.painter(), rect.center(), accent, icon, 1.3);
                ui.label(RichText::new(title).strong().size(17.));
            });
            ui.add_space(2.);
            content(ui);
        });
}

/// The paper in use when it is a label. A code for a return never needs a full page.
fn start_size(settings: &Settings) -> (f32, f32) {
    let (width, height) = (settings.width_mm, settings.height_mm);
    if width.min(height) > 110. || width.max(height) > 160. {
        (SIZES[0].1, SIZES[0].2)
    } else {
        (width, height)
    }
}

/// The settings and printer for a label of this size, or what is missing.
fn print_target(
    settings: &Settings,
    printers: &[Printer],
    (width, height): (f32, f32),
) -> Result<(Settings, Printer), &'static str> {
    let printer = printers
        .iter()
        .find(|printer| printer.name == settings.printer)
        .ok_or_else(|| tr("Choose a printer in Print Center"))?;
    let matches = |code: &String| {
        printer
            .media_sizes
            .get(code)
            .is_some_and(|(w, h)| (w - width).abs() < 1. && (h - height).abs() < 1.)
    };
    // The paper already chosen comes first: a printer can have several of one size.
    let media = std::iter::once(&settings.media)
        .chain(&printer.media)
        .find(|code| matches(code))
        .ok_or_else(|| {
            tr("Your printer has no paper of this size. Choose one of its sizes above, or edit the label in Label Designer.")
        })?;
    let settings = Settings {
        media: media.clone(),
        copies: 1,
        footer: Default::default(),
        ..settings.clone()
    };
    Ok((settings, printer.clone()))
}

/// Read a picture of a page, whose words are known when it comes from the Amazon window.
fn read_page(image: &image::RgbImage, page: Option<return_page::Page>) -> Read {
    let (copy, at) = match crate::qr_reader::read_at(image) {
        Ok((copy, at)) => (Ok(copy), at),
        Err(error) => (Err(error), (0., 0.)),
    };
    let details = copy.as_ref().ok().and_then(|copy| {
        if let Some(page) = &page {
            let found = return_page::find_on(page, at, &copy.text);
            if found.product.is_some() {
                return Some(found);
            }
        }
        let lines = return_page::picture_lines(image);
        // The code itself can hold the number even when no words could be read.
        let found = return_page::find(lines.as_deref().unwrap_or_default(), &copy.text);
        (lines.is_some() || found != Details::default()).then_some(found)
    });
    Read { copy, details }
}

fn choose_file() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf", "PDF"]);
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
    fn a_page_becomes_a_preview_at_the_paper_size() {
        let code = qrcode::QrCode::new("RETURN-1").unwrap();
        let side = (code.width() as u32 + 8) * 5;
        let page = image::RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 5) as usize, (y / 5) as usize);
            let inside = 4..code.width() + 4;
            let dark = inside.contains(&x)
                && inside.contains(&y)
                && code[(x - 4, y - 4)] == qrcode::Color::Dark;
            image::Rgb([if dark { 0 } else { 255 }; 3])
        });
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
        let form = designer.return_form.as_mut().unwrap();
        form.read(&ctx, move || read_page(&page, None));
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

        // There it is changed like any other label, and the code still is Amazon's.
        let qr = &mut designer.doc.objects[0];
        (qr.x_mm, qr.width_mm, qr.height_mm) = (2., 20., 20.);
        let added = Element::Text {
            text: "Box 2".into(),
            font_pt: 9.,
            bold: false,
            align: TextAlign::Left,
        };
        designer.doc.add(added, 24., 4., 20., 8.);
        let output = design_render::render_label(&designer.doc, 203).unwrap();
        let copy = crate::qr_reader::read(&output.image).unwrap();
        assert_eq!(copy.text, "RETURN-1");

        // A PDF goes to Import & Convert instead.
        let pdf = PathBuf::from("Return label.PDF");
        designer.return_file(pdf.clone());
        assert_eq!(designer.show_import_request, Some(pdf));
        assert!(!designer.return_takes_files());
    }

    #[test]
    fn the_next_picture_never_keeps_the_last_items_details() {
        let ctx = egui::Context::default();
        let mut designer = Designer::new();
        designer.demo_return(false);
        let form = designer.return_form.as_mut().unwrap();
        form.poll(&ctx);
        assert_eq!(form.number, "DxR4tKq2RRMA");
        assert!(form.product.starts_with("Wireless"));
        // Only a code this time, so nothing is known about the item.
        let code = qrcode::QrCode::new("NEXT").unwrap();
        let side = (code.width() as u32 + 8) * 5;
        let next = image::RgbImage::from_fn(side, side, |x, y| {
            let (x, y) = ((x / 5) as usize, (y / 5) as usize);
            let inside = 4..code.width() + 4;
            let dark = inside.contains(&x)
                && inside.contains(&y)
                && code[(x - 4, y - 4)] == qrcode::Color::Dark;
            image::Rgb([if dark { 0 } else { 255 }; 3])
        });
        form.printed = true;
        form.read(&ctx, move || read_page(&next, None));
        for _ in 0..200 {
            form.poll(&ctx);
            if form.reading.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(form.copy.as_ref().unwrap().text, "NEXT");
        assert_eq!((form.number.as_str(), form.product.as_str()), ("", ""));
        assert!(!form.printed);
    }

    #[test]
    fn printing_uses_the_printers_paper_of_the_labels_size_or_says_why_not() {
        let mut printer = Printer {
            name: "Thermal".into(),
            media: vec!["big".into(), "small".into()],
            ..Default::default()
        };
        printer.media_sizes.insert("big".into(), (101.6, 152.4));
        printer.media_sizes.insert("small".into(), (50.8, 25.4));
        let settings = Settings {
            printer: "Thermal".into(),
            media: "big".into(),
            copies: 5,
            ..Default::default()
        };
        let printers = [printer];
        let (used, _) = print_target(&settings, &printers, (50.8, 25.4)).unwrap();
        assert_eq!((used.media.as_str(), used.copies), ("small", 1));
        assert!(print_target(&settings, &printers, (76.2, 25.4)).is_err());
        assert!(print_target(&settings, &[], (50.8, 25.4)).is_err());
    }

    #[test]
    fn full_page_paper_starts_with_a_small_label() {
        let size = |width_mm, height_mm| {
            start_size(&Settings {
                width_mm,
                height_mm,
                ..Default::default()
            })
        };
        assert_eq!(size(215.9, 279.4), (50.8, 25.4));
        assert_eq!(size(101.6, 152.4), (101.6, 152.4));
        assert_eq!(size(62., 29.), (62., 29.));
    }
}
