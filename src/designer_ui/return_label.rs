//! "Return an item to Amazon": open your orders on Amazon in the browser, then print the
//! label it gives you, or put its QR code on a label with the return number and product.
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
    /// A small view of it, when it could be opened.
    view: Option<image::RgbImage>,
    copy: anyhow::Result<QrCopy>,
    /// What else its page says; `None` when its words could not be read.
    details: Option<Details>,
}
/// Longest side, in pixels, of the view of the chosen picture.
const VIEW: u32 = 240;

#[derive(Default)]
pub(super) struct ReturnForm {
    /// The Amazon store; empty until the window is first drawn.
    site: String,
    /// Amazon gave a QR code, not a label to print.
    qr: bool,
    copy: Option<QrCopy>,
    reading: Option<mpsc::Receiver<Read>>,
    /// The picture last pasted, dropped or chosen.
    picture: Option<egui::TextureHandle>,
    /// The file window, open on its own thread so the app keeps responding.
    choosing: Option<mpsc::Receiver<Option<PathBuf>>>,
    /// A screenshot being taken; it holds nothing when it was cancelled.
    capturing: Option<mpsc::Receiver<anyhow::Result<Option<Chosen>>>>,
    /// The picture comes from the Amazon window, which is open.
    in_amazon: bool,
    paste_keys: ai_files::PasteKeys,
    pasted_file: Option<PathBuf>,
    error: Option<String>,
    number: String,
    product: String,
    /// What the picture's page says, already copied to the two fields above.
    details: Option<Details>,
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
            view: Some(image),
            copy: Ok(copy),
            details: Some(Details {
                number: Some(number.into()),
                product: Some(product.into()),
            }),
        });
        self.return_form = Some(ReturnForm {
            qr: true,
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

    /// Whether files dropped on the window go to the return window.
    pub(crate) fn return_takes_files(&self) -> bool {
        self.return_form.is_some()
    }

    /// Use a file: a picture is searched for its QR code. A PDF is Amazon's finished label, so it
    /// goes to Import & Convert, which prints it as it is.
    pub(crate) fn return_read(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(form) = &mut self.return_form else {
            return;
        };
        let pdf = path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("pdf"));
        if form.qr && !pdf {
            form.read(ctx, move || read_file(&path));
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
        window_can_hide: bool,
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
                let below = if form.copy.is_some() { 225. } else { 150. };
                let height = (ctx.content_rect().height() - below).max(200.);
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
                            if amazon_window::available()
                                && icon_button_enabled(ui, form.capturing.is_none(), "Add QR code", tr("Open Amazon in ThermalPrint")).clicked()
                            {
                                form.open_amazon(ctx);
                            }
                        });
                        // Once a picture is in, the steps make room for the label.
                        if form.copy.is_none() {
                        ui.label(
                            RichText::new(if amazon_window::available() {
                                tr("Open your orders in your browser or in ThermalPrint, sign in to Amazon there, and open the return that shows the QR code. ThermalPrint keeps its own sign-in on this computer until you press Sign out and forget. It never reads your password, and reads only the page that is open, and only when you press Use this return.")
                            } else {
                                tr("Your orders open in your browser, where you sign in to Amazon. Start or open the return there, then save its label, or save or copy a picture of its QR code. ThermalPrint never sees your Amazon account.")
                            })
                                .small()
                                .weak(),
                        );
                        }
                        ui.add_space(8.);
                        step(ui, tr("2. What did Amazon give you?"));
                        ui.horizontal_wrapped(|ui| {
                            ui.radio_value(&mut form.qr, true, tr("A QR code"));
                            ui.radio_value(&mut form.qr, false, tr("A label to print"));
                        });
                        if !form.qr {
                            ui.label(tr("Open the PDF or picture. ThermalPrint finds the label on the page and fits it to your paper."));
                            if primary_button(ui, form.choosing.is_none(), "Import label", tr("Choose a PDF or picture…"), Vec2::ZERO)
                                .clicked()
                            {
                                form.choose(ctx);
                            }
                            return;
                        }
                        if form.copy.is_none() {
                        capture_guide(ui);
                        }
                        if form.paste_area(ui).clicked() {
                            form.paste(ctx);
                        }
                        ui.add_space(4.);
                        ui.horizontal_wrapped(|ui| {
                            let ready = form.reading.is_none();
                            if icon_button_enabled(ui, ready && !form.in_amazon, "Crop label", tr("Take a screenshot")).clicked() {
                                form.capture(ctx, window_can_hide);
                            }
                            if icon_button_enabled(ui, ready && form.choosing.is_none(), "Import label", tr("Choose a PDF or picture…")).clicked() {
                                form.choose(ctx);
                            }
                        });
                        if form.copy.is_none() {
                            ui.label(
                                RichText::new(tr("A PDF opens in Import & Convert, and its label prints unchanged."))
                                    .small()
                                    .weak(),
                            );
                        }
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
                                let scale = (420. / size.x).min(150. / size.y).min(1.);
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
                        if ok {
                            ready = Some(doc);
                        }
                    });
                if let Some(doc) = &ready {
                    let target = print_target(settings, printers, form.size);
                    finish = form.print_row(ui, doc, target);
                }
            });
        // Pasting works anywhere in the window; text pasted into a box stays there.
        if form.qr && form.reading.is_none() {
            let typing = ctx.egui_wants_keyboard_input();
            let (picture, pasted) = ctx.input(|input| {
                let picture = input.events.iter().find_map(|event| match event {
                    egui::Event::PasteImage(image) => ai_files::picture(image),
                    _ => None,
                });
                (picture, form.paste_keys.pasted(&input.events))
            });
            if let Some(image) = picture {
                form.read_picture(ctx, image);
            } else if pasted && !typing {
                form.paste(ctx);
            }
        }
        if finish && let Some((doc, _)) = form.preview.take() {
            self.show_designer_request = true;
            self.request_action(PendingAction::Return(Box::new(doc)));
            return;
        }
        let file = chosen.or(form.pasted_file.take());
        if open {
            self.return_form = Some(form);
        }
        if let Some(path) = file {
            self.return_read(ctx, path);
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
        self.picture = None;
        self.details = None;
        self.reading = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }

    fn read_picture(&mut self, ctx: &egui::Context, image: image::DynamicImage) {
        self.read(ctx, move || read_image(&crate::document::opaque(image)));
    }

    /// Take what the background work finished; returns a file chosen in the file window.
    fn poll(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if let Some(reading) = &self.reading {
            match reading.try_recv() {
                Ok(Read {
                    view,
                    copy,
                    details,
                }) => {
                    self.picture = view.map(|view| {
                        let size = [view.width() as usize, view.height() as usize];
                        ctx.load_texture(
                            "return-picture",
                            egui::ColorImage::from_rgb(size, view.as_raw()),
                            egui::TextureOptions::LINEAR,
                        )
                    });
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
                    self.details = details;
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
        if let Some(capturing) = &self.capturing {
            match capturing.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                result => {
                    self.capturing = None;
                    self.in_amazon = false;
                    match result {
                        Ok(Ok(Some(Chosen::Picture(picture, page)))) => {
                            self.read(ctx, move || {
                                read_page(&crate::document::opaque(picture), page)
                            });
                        }
                        Ok(Ok(Some(Chosen::File(path)))) => self.pasted_file = Some(path),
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

    /// Let the person select the return page on the screen, with this window out of the way.
    /// Wayland cannot bring a minimized window back, so there it stays; its screenshot tool
    /// can pick a window behind this one.
    fn capture(&mut self, ctx: &egui::Context, window_can_hide: bool) {
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.capturing = Some(rx);
        let ctx = ctx.clone();
        if window_can_hide {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        std::thread::spawn(move || {
            if window_can_hide {
                // Give the desktop time to finish hiding it.
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let _ = tx.send(
                crate::screenshot::take()
                    .map(|picture| picture.map(|picture| Chosen::Picture(picture, None))),
            );
            if window_can_hide {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            ctx.request_repaint();
        });
    }

    /// Show Amazon in a window of its own, until the person uses a return or closes it.
    fn open_amazon(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.error = None;
        self.qr = true;
        self.capturing = Some(rx);
        self.in_amazon = true;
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
        let (print, edit) = ui
            .horizontal(|ui| {
                let size = Vec2::new(150., 40.);
                let print = primary_button(ui, idle && target.is_ok(), "Print device", label, size);
                (
                    print.clicked(),
                    ui.button(tr("Edit in Label Designer")).clicked(),
                )
            })
            .inner;
        let done = tr("Sent to the printer. Paste the next return when you are ready.");
        match target {
            Ok((settings, printer)) => {
                if self.printed {
                    let accent = crate::ui::theme::accent(ui.visuals());
                    ui.label(RichText::new(format!("✔ {done}")).strong().color(accent));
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
        edit
    }

    /// The box that shows where to paste or drop the QR code, then the picture itself.
    fn paste_area(&self, ui: &mut egui::Ui) -> egui::Response {
        let accent = crate::ui::theme::accent(ui.visuals());
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 112.), Sense::click());
        let title = tr("Paste the return page or QR code here");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        let dropping = ui.input(|input| !input.raw.hovered_files.is_empty());
        let active = response.hovered() || response.has_focus() || dropping;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter()
            .rect_filled(rect, 10., ui.visuals().faint_bg_color);
        let edge = rect.shrink(1.);
        ui.painter().extend(egui::Shape::dashed_line(
            &[
                edge.left_top(),
                edge.right_top(),
                edge.right_bottom(),
                edge.left_bottom(),
                edge.left_top(),
            ],
            Stroke::new(if active { 2.5 } else { 1.5 }, accent),
            7.,
            5.,
        ));
        let mut inner = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(10.))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let ui = &mut inner;
        if self.reading.is_some() {
            ui.spinner();
            ui.label(tr("Reading the picture…"));
        } else if let Some(picture) = &self.picture {
            ui.add(
                egui::Image::new(picture)
                    .max_size(Vec2::new(150., 92.))
                    .sense(Sense::hover()),
            );
            ui.add_space(8.);
            if self.copy.is_some() {
                ui.vertical(|ui| {
                    ui.add_space(8.);
                    let mut found = vec![tr("QR code read")];
                    let details = self.details.clone().unwrap_or_default();
                    if details.number.is_some() {
                        found.push(tr("RMA number read"));
                    }
                    if details.product.is_some() {
                        found.push(tr("Product name read"));
                    }
                    let all = found.len() == 3;
                    for text in found {
                        ui.label(RichText::new(format!("✔ {text}")).strong().color(accent));
                    }
                    let next = if all {
                        tr("Check the details below before you print.")
                    } else {
                        tr("Type what is missing below, or take the screenshot again with it in the picture.")
                    };
                    ui.add(egui::Label::new(RichText::new(next).small()).wrap());
                });
            }
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(8.);
                let keys = if cfg!(target_os = "macos") {
                    "Cmd+V"
                } else {
                    "Ctrl+V"
                };
                let how = tr("Click here or press {keys} to paste the picture you copied, or drop its file here.")
                    .replace("{keys}", keys);
                ui.add(
                    egui::Label::new(RichText::new(title).size(16.).strong().color(accent))
                        .selectable(false),
                );
                ui.add(egui::Label::new(how).selectable(false).wrap());
            });
        }
        response
    }

    /// Use the picture, or the copied picture file, on the clipboard.
    fn paste(&mut self, ctx: &egui::Context) {
        if let Some(path) = ai_files::copied_files().and_then(|files| files.into_iter().next()) {
            self.pasted_file = Some(path);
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
                    tr("There is no picture to paste yet. Take a screenshot of the return page, or right-click the QR code in your browser and choose Copy image, then paste again")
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

/// What to select on the return page, with a drawing of it.
fn capture_guide(ui: &mut egui::Ui) {
    ui.horizontal_top(|ui| {
        let (page, _) = ui.allocate_exact_size(Vec2::new(116., 96.), Sense::hover());
        sample_page(ui, page);
        ui.add_space(4.);
        ui.vertical(|ui| {
            ui.label(RichText::new(tr("What to capture")).strong());
            ui.label(tr("Open the return page in your browser, click Take a screenshot, and select one return: the whole QR code, the product name and the RMA number."));
            ui.label(
                RichText::new(tr("Leave out other products, ads and QR codes. If it does not all fit on the screen, zoom out in your browser."))
                    .small()
                    .weak(),
            );
        });
    });
}

/// A made-up return page with a dashed selection around the parts to capture.
fn sample_page(ui: &egui::Ui, page: Rect) {
    let painter = ui.painter();
    let gray = Color32::from_gray(205);
    let ink = Color32::from_gray(60);
    let at = |x: f32, y: f32, w: f32, h: f32| {
        Rect::from_min_size(page.min + Vec2::new(x, y), Vec2::new(w, h))
    };
    painter.rect(
        page,
        6.,
        Color32::WHITE,
        Stroke::new(1., gray),
        StrokeKind::Inside,
    );
    // Page parts that are left out.
    for part in [
        at(8., 7., 30., 5.),
        at(78., 7., 30., 5.),
        at(8., 84., 46., 5.),
        at(62., 84., 46., 5.),
    ] {
        painter.rect_filled(part, 2., gray);
    }
    // A QR code: three corner squares and some dots.
    let cell = 3.;
    let origin = page.min + Vec2::new(15., 28.);
    let square = |x: f32, y: f32, size: f32, color: Color32| {
        let min = origin + Vec2::new(x, y) * cell;
        painter.rect_filled(
            Rect::from_min_size(min, Vec2::splat(size * cell)),
            0.,
            color,
        );
    };
    for (x, y) in [(0., 0.), (8., 0.), (0., 8.)] {
        square(x, y, 5., ink);
        square(x + 1., y + 1., 3., Color32::WHITE);
        square(x + 1.5, y + 1.5, 2., ink);
    }
    for (x, y) in [
        (6., 1.),
        (6., 4.),
        (1., 6.),
        (4., 6.),
        (7., 6.),
        (10., 6.),
        (12., 7.),
        (6., 8.),
        (8., 9.),
        (10., 10.),
        (7., 11.),
        (12., 12.),
        (9., 12.),
        (12., 9.),
    ] {
        square(x, y, 1., ink);
    }
    // The product name, and the return number below it.
    for part in [at(62., 32., 40., 5.), at(62., 40., 30., 5.)] {
        painter.rect_filled(part, 2., ink);
    }
    painter.text(
        page.min + Vec2::new(62., 58.),
        egui::Align2::LEFT_CENTER,
        "RMA",
        egui::FontId::proportional(11.),
        ink,
    );
    painter.rect_filled(at(62., 65., 34., 4.), 2., ink);
    let selection = at(7., 19., 102., 59.);
    painter.extend(egui::Shape::dashed_line(
        &[
            selection.left_top(),
            selection.right_top(),
            selection.right_bottom(),
            selection.left_bottom(),
            selection.left_top(),
        ],
        Stroke::new(2., Color32::from_rgb(20, 118, 104)),
        5.,
        3.,
    ));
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

/// Find the QR code and the return's details in a picture file.
fn read_file(path: &std::path::Path) -> Read {
    match crate::document::load(path, 0) {
        Ok(page) => read_image(&page.image),
        Err(error) => Read {
            view: None,
            copy: Err(error),
            details: None,
        },
    }
}

fn read_image(image: &image::RgbImage) -> Read {
    read_page(image, None)
}

/// Read a picture of a page, whose words are known when it comes from the Amazon window.
fn read_page(image: &image::RgbImage, page: Option<return_page::Page>) -> Read {
    let (copy, at) = match crate::qr_reader::read_at(image) {
        Ok((copy, at)) => (Ok(copy), at),
        Err(error) => (Err(error), (0., 0.)),
    };
    let longest = image.width().max(image.height()).max(1);
    let side = |length: u32| (length * VIEW.min(longest) / longest).max(1);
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
    Read {
        view: Some(image::imageops::thumbnail(
            image,
            side(image.width()),
            side(image.height()),
        )),
        copy,
        details,
    }
}

fn choose_file() -> Option<PathBuf> {
    let mut dialog = crate::ui::label_file_dialog();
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
            designer.return_window(ui.ctx(), settings, &[], true);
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
        assert_eq!(designer.show_import_request.take(), Some(path));
        assert!(!designer.return_takes_files());

        // So does a PDF, even when a QR code was expected.
        let pdf = folder.path().join("Return label.PDF");
        designer.open_return();
        designer.return_read(&ctx, pdf.clone());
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
        form.read_picture(&ctx, next.into());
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
