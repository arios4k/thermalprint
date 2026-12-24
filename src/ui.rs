mod about;
mod home_side;
mod label_check;
mod navigation;
mod notices;
mod screenshots;
pub(crate) mod text_menu;
pub(crate) mod theme;
mod window_chrome;
mod workflows;
use crate::{
    autoprint, design,
    designer_ui::Designer,
    detection::{self, Crop, Detection},
    document::{self, Page},
    export,
    layout::{self, Output},
    printing::{self, Printer},
    settings::{Mode, Scale, Settings, ThemeChoice},
};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use text_menu::TextMenu;

/// The file endings for a file window. Linux compares names letter by letter, so capital
/// endings such as .JPG are listed too.
pub(crate) fn any_case(endings: &[&str]) -> Vec<String> {
    endings
        .iter()
        .flat_map(|ending| [ending.to_lowercase(), ending.to_uppercase()])
        .collect()
}

/// A file window for labels and pictures, where "All files" shows files with other names.
pub(crate) fn label_file_dialog() -> rfd::FileDialog {
    let endings = any_case(&[
        "pdf", "png", "jpg", "jpeg", "jfif", "webp", "bmp", "tif", "tiff", "zpl", "prn",
    ]);
    let dialog = rfd::FileDialog::new().add_filter(crate::i18n::tr("PDFs and pictures"), &endings);
    // The Mac file window joins all filters into one, so it has no use for this one.
    if cfg!(target_os = "macos") {
        dialog
    } else {
        dialog.add_filter(crate::i18n::tr("All files"), &["*"])
    }
}

/// The tabs of Print Center.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PrintTab {
    Printer,
    Stock,
    History,
}

/// The tabs of the Import & Convert sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ImportTab {
    Label,
    Automation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    Home,
    Designer,
    Import,
    PrintCenter,
}
enum Message {
    Loaded(Arc<Page>, Detection),
    CropAssisted(Arc<Page>, Crop, anyhow::Result<Option<Crop>>),
    /// The page was straightened and its label looked for again from the Crop label step.
    Straightened(Arc<Page>, Detection),
    /// The automatic crop, found again for new paper.
    Redetected(Arc<Page>, Detection),
    LabelChecked(
        Arc<Output>,
        label_check::Target,
        anyhow::Result<crate::label_check::Report>,
    ),
    Files(Vec<PathBuf>),
    BatchDone {
        /// Queue positions that were submitted.
        printed: Vec<usize>,
        total: usize,
        detail: String,
    },
    Rendered(Arc<Output>),
    /// The printer list, or why it could not be read. Finding printers never blocks other work.
    Printers(Result<Vec<Printer>, String>),
    Done(String),
    /// One queued label was submitted; the index is its place in the queue.
    /// A label from the watch folder was printed by itself.
    AutoPrinted {
        path: PathBuf,
        page: usize,
        detail: String,
    },
    PrintedOne {
        detail: String,
        index: Option<usize>,
    },
    Cancelled,
    Error(String),
    /// Printed labels to move to Processed, each with the name it gets there, if any.
    Named {
        dir: PathBuf,
        files: Vec<(PathBuf, Option<String>)>,
    },
}
#[derive(Clone, Copy)]
enum DragKind {
    Draw,
    Move,
    Corner(usize),
}
#[derive(Clone)]
struct QueueItem {
    /// A small preview, made when the label has been shown once.
    thumb: Option<egui::TextureHandle>,
    path: PathBuf,
    page: usize,
    crop: Crop,
    reviewed: bool,
    mode: Mode,
}
struct Drag {
    start: Pos2,
    crop: Crop,
    kind: DragKind,
}
/// A label waiting out its countdown before it prints by itself.
struct AutoJob {
    id: u64,
    path: PathBuf,
    /// Which page of the file; the page itself is loaded again when it is time to print, so
    /// a burst of files does not keep every full-size page in memory.
    page: usize,
    crop: Crop,
    due: Instant,
    fingerprint: String,
}
pub struct ThermalPrint {
    settings: Settings,
    tray: Option<crate::background::Tray>,
    tray_ready: bool,
    tray_error: Option<String>,
    background_startup: crate::background::Startup,
    background_hidden: bool,
    window_can_hide: bool,
    last_tray_check: Instant,
    explicit_quit: bool,
    setup_step: Option<usize>,
    /// Printer discovery is running in the background.
    finding_printers: bool,
    /// The stock profile waiting for the user to confirm its deletion.
    stock_delete: Option<String>,
    /// The profile just saved, confirmed on screen until the next one is started.
    stock_saved: Option<String>,
    /// The Print Center tab in view.
    print_tab: PrintTab,
    /// The Import & Convert sidebar tab in view.
    import_tab: ImportTab,
    /// The open step of Import & Convert (1 extract, 2 paper, 3 print); 0 when all are closed.
    import_step: u8,
    stock_name: String,
    reprint_entry: Option<crate::history::Entry>,
    duplicate_clear: bool,
    /// The window's X was pressed with background printing on, and the person has not yet
    /// chosen to keep ThermalPrint running in the tray.
    close_to_tray_prompt: bool,
    area: Area,
    designer: Designer,
    page: Option<Arc<Page>>,
    detection: Option<Detection>,
    assisted_crop: Option<Crop>,
    finding_crop: bool,
    /// The page is being straightened in the background.
    straightening: bool,
    /// The paper the automatic crop was found for (see [`detection::target`]).
    detected_for: Option<(f32, f32)>,
    checking_label: bool,
    label_check: Option<(label_check::Target, crate::label_check::Report)>,
    crop: Crop,
    output: Option<Arc<Output>>,
    original_texture: Option<egui::TextureHandle>,
    output_texture: Option<egui::TextureHandle>,
    icon_texture: egui::TextureHandle,
    app_icons: about::AppIcons,
    printers: Vec<Printer>,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
    busy: bool,
    status: String,
    error: bool,
    dirty: bool,
    original: bool,
    zoom: f32,
    reviewed: bool,
    drag: Option<Drag>,
    startup_file: Option<PathBuf>,
    /// Looks for a newer release on macOS; see [`crate::updates`].
    updates: crate::updates::Checker,
    watcher: Option<crate::watch::Watcher>,
    history: Vec<crate::history::Entry>,
    history_stamp: Option<std::time::SystemTime>,
    history_query: String,
    last_watch: Instant,
    /// The next watcher started is the one at app start, which also picks up labels saved
    /// while the app was closed.
    resume_watch: bool,
    /// When the watch folder's check time was last saved.
    watch_checked_saved: Instant,
    notices: notices::Notices,
    /// Why the watch folder is not working, shown beside its controls.
    watch_error: Option<String>,
    last_error: String,
    /// Labels from the last session that can be put back in the queue.
    restore_offer: Option<Vec<crate::settings::SavedItem>>,
    /// Files the watcher just added, so labels that arrive by themselves can be told from
    /// labels you add by hand.
    watch_arrivals: HashSet<PathBuf>,
    auto_jobs: Vec<AutoJob>,
    auto_paused: bool,
    auto_limit: autoprint::RateLimit,
    auto_limit_told: bool,
    /// Labels already printed automatically in this session; each prints once.
    auto_done: HashSet<PathBuf>,
    auto_next_id: u64,
    auto_in_flight: Option<PathBuf>,
    /// The first-time warning for automatic printing is open.
    auto_confirm: bool,
    /// Set by Print and next, so the next label is shown once this one is printed.
    advance_next: bool,
    queue: Vec<QueueItem>,
    selected: Option<usize>,
    pending_files: std::collections::VecDeque<PathBuf>,
    /// Printed labels whose ship-to names are being read before they move to Processed.
    naming: HashSet<PathBuf>,
    loading_selection: Option<usize>,
    about_open: bool,
    license_open: bool,
    terms_open: bool,
    terms_search: String,
    capture: Option<screenshots::Capture>,
}
impl ThermalPrint {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let screenshot_directory = std::env::var_os("THERMALPRINT_SCREENSHOTS").map(PathBuf::from);
        let screenshot_style =
            std::env::var("THERMALPRINT_SCREENSHOTS_STYLE").unwrap_or_else(|_| "light".into());
        // Choose the language first: default settings include text written in it.
        // Documentation screenshots always use English, whatever the system language.
        if screenshot_directory.is_some() {
            // THERMALPRINT_SCREENSHOTS_LANGUAGE (es, de, fr, pt, it, id) previews a translation.
            crate::i18n::set_resolved(
                std::env::var("THERMALPRINT_SCREENSHOTS_LANGUAGE")
                    .map_or(crate::i18n::Resolved::English, |code| {
                        crate::i18n::detect(&code)
                    }),
            );
        } else {
            crate::i18n::init();
        }
        let settings = if screenshot_directory.is_some() {
            Settings {
                theme: if screenshot_style == "dark" {
                    ThemeChoice::Dark
                } else {
                    ThemeChoice::Light
                },
                ..Settings::default()
            }
        } else {
            // Light or dark always follows the system. A choice saved by an older
            // version is ignored; only screenshot capture forces one.
            Settings {
                theme: ThemeChoice::System,
                ..Settings::load()
            }
        };
        cc.egui_ctx.set_theme(match settings.theme {
            ThemeChoice::System => egui::ThemePreference::System,
            ThemeChoice::Light => egui::ThemePreference::Light,
            ThemeChoice::Dark => egui::ThemePreference::Dark,
        });
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, settings.compact_layout);
        let (tx, rx) = mpsc::channel();
        let icon_image =
            image::load_from_memory(include_bytes!("../data/org.thermalprint.ThermalPrint.png"))
                .expect("bundled icon must decode")
                .to_rgba8();
        let icon_texture = cc.egui_ctx.load_texture(
            "thermalprint-icon",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon_image.width() as usize, icon_image.height() as usize],
                icon_image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let launch = crate::background::Launch::from_args(std::env::args_os().skip(1));
        let background_startup = screenshot_directory.is_none()
            && settings.background_printing
            && launch.background_only();
        let mut app = Self {
            settings,
            area: Area::Home,
            designer: Designer::new(),
            page: None,
            detection: None,
            assisted_crop: None,
            finding_crop: false,
            straightening: false,
            detected_for: None,
            checking_label: false,
            label_check: None,
            crop: Crop::FULL,
            output: None,
            original_texture: None,
            output_texture: None,
            icon_texture,
            app_icons: about::AppIcons::load(&cc.egui_ctx),
            printers: vec![],
            tx,
            rx,
            busy: false,
            status: crate::i18n::tr("Ready · Your documents stay on this computer").into(),
            error: false,
            dirty: false,
            original: false,
            zoom: 1.,
            reviewed: false,
            drag: None,
            startup_file: launch.file,
            updates: Default::default(),
            tray: None,
            tray_ready: false,
            tray_error: None,
            background_startup: crate::background::Startup::new(background_startup),
            background_hidden: false,
            window_can_hide: crate::background::window_can_hide(cc),
            last_tray_check: Instant::now() - Duration::from_secs(1),
            explicit_quit: false,
            setup_step: None,
            finding_printers: false,
            stock_delete: None,
            stock_saved: None,
            print_tab: PrintTab::Printer,
            import_tab: ImportTab::Label,
            import_step: 1,
            stock_name: String::new(),
            reprint_entry: None,
            duplicate_clear: false,
            close_to_tray_prompt: false,
            watcher: None,
            history: vec![],
            history_stamp: None,
            history_query: String::new(),
            last_watch: Instant::now(),
            resume_watch: true,
            watch_checked_saved: Instant::now(),
            notices: notices::Notices::default(),
            watch_error: None,
            last_error: String::new(),
            restore_offer: None,
            watch_arrivals: HashSet::new(),
            auto_jobs: Vec::new(),
            auto_paused: false,
            auto_limit: autoprint::RateLimit::default(),
            auto_limit_told: false,
            auto_done: HashSet::new(),
            auto_next_id: 0,
            auto_in_flight: None,
            auto_confirm: false,
            advance_next: false,
            queue: vec![],
            selected: None,
            pending_files: std::collections::VecDeque::new(),
            naming: HashSet::new(),
            loading_selection: None,
            about_open: false,
            license_open: false,
            terms_open: false,
            terms_search: String::new(),
            capture: None,
        };
        // Create and verify the tray from the running event loop, not the constructor.
        app.sync_watcher();
        if let Some(directory) = screenshot_directory {
            screenshots::seed(&mut app, &cc.egui_ctx);
            app.capture = Some(screenshots::Capture::new(directory, screenshot_style));
        } else {
            app.designer.enable_recovery();
            app.refresh_printers();
            let saved: Vec<_> = app
                .settings
                .saved_queue
                .iter()
                .filter(|item| item.path.is_file())
                .cloned()
                .collect();
            // The app always starts on Home; the offer is shown there and in Import & Convert.
            if !saved.is_empty() {
                app.restore_offer = Some(saved);
            }
        }
        app
    }
    fn task(&mut self, status: &str, f: impl FnOnce() -> anyhow::Result<Message> + Send + 'static) {
        self.busy = true;
        self.error = false;
        self.status = status.into();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let message = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => {
                    tracing::error!(error=%e,"Operation failed");
                    Message::Error(format!("{e:#}"))
                }
                Err(_) => Message::Error(
                    crate::i18n::tr("Processing failed unexpectedly. Try another document.").into(),
                ),
            };
            let _ = tx.send(message);
        });
    }
    fn refresh_printers(&mut self) {
        if self.finding_printers {
            return;
        }
        // Runs beside other work: a slow or stuck printer queue never makes the app wait.
        self.finding_printers = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(printing::discover)
                .map_err(|_| crate::i18n::tr("Could not read the printer list").to_owned())
                .and_then(|r| r.map_err(|e| format!("{e:#}")));
            let _ = tx.send(Message::Printers(result));
        });
    }
    fn load(&mut self, path: PathBuf, index: usize) {
        let target = detection::target(&self.settings);
        self.task(
            crate::i18n::tr("Rendering document at 300 DPI…"),
            move || {
                let page = Arc::new(document::load(&path, index)?);
                let detection = detection::detect_page(&page, target, detection::Straighten::Auto);
                Ok(Message::Loaded(page, detection))
            },
        );
    }
    fn open(&mut self) {
        self.open_in(None);
    }
    /// Choose label files, starting in `dir` when it exists.
    fn open_in(&mut self, dir: Option<PathBuf>) {
        self.task(crate::i18n::tr("Choose shipping labels…"), move || {
            let mut dialog = label_file_dialog();
            if let Some(dir) = dir.filter(|d| d.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            Ok(dialog
                .pick_files()
                .map(Message::Files)
                .unwrap_or(Message::Cancelled))
        });
    }
    /// Start or stop the folder watcher to match the saved settings.
    fn sync_watcher(&mut self) {
        // Only the check when the app opens can pick up labels saved while it was closed.
        let at_start = std::mem::take(&mut self.resume_watch);
        let wanted = self
            .settings
            .watch_enabled
            .then(|| self.settings.watch_folder.clone())
            .flatten();
        let Some(folder) = wanted else {
            self.watcher = None;
            self.watch_error = None;
            return;
        };
        if self.watcher.as_ref().is_some_and(|w| w.dir() == folder) {
            return;
        }
        // When the app opens, labels saved after the folder was last checked arrived while it
        // was closed and are imported. Turning watching on, or choosing another folder, still
        // leaves the files already there alone.
        let resume_from = at_start
            .then_some(self.settings.watch_checked_at)
            .flatten()
            .map(|seconds| std::time::UNIX_EPOCH + Duration::from_secs(seconds));
        let started = crate::watch::check(&folder).and_then(|()| match resume_from {
            Some(checked_at) => crate::watch::Watcher::resume(&folder, checked_at),
            None => crate::watch::Watcher::new(&folder),
        });
        match started {
            Ok(watcher) => {
                self.watcher = Some(watcher);
                self.watch_error = None;
                if resume_from.is_none() {
                    self.save_watch_checked();
                }
            }
            Err(error) => {
                self.watcher = None;
                self.settings.watch_enabled = false;
                self.status = crate::i18n::trf!(
                    "Watch folder is off · {error}",
                    error = format!("{:#}", error)
                );
                self.watch_error = Some(self.status.clone());
                self.error = true;
            }
        }
    }
    /// Remember when the watch folder was checked, so labels saved there while the app is
    /// closed are imported when it opens again.
    fn save_watch_checked(&mut self) {
        let Some(watcher) = &self.watcher else {
            return;
        };
        let seconds = watcher
            .checked_at()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.watch_checked_saved = Instant::now();
        if self.settings.watch_checked_at != Some(seconds) {
            self.settings.watch_checked_at = Some(seconds);
            self.persist();
        }
    }
    fn watch_tick(&mut self, ctx: &egui::Context) {
        let Some(watcher) = self.watcher.as_mut() else {
            return;
        };
        ctx.request_repaint_after(Duration::from_secs(2));
        if self.busy || self.last_watch.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_watch = Instant::now();
        let scanned = watcher.scan();
        let closed: HashSet<PathBuf> = scanned
            .as_ref()
            .map(|files| {
                files
                    .iter()
                    .filter(|file| watcher.arrived_while_closed(file))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        // Saved once a minute, and whenever labels arrive.
        if scanned.as_ref().is_ok_and(|files| !files.is_empty())
            || self.watch_checked_saved.elapsed() >= Duration::from_secs(60)
        {
            self.save_watch_checked();
        }
        match scanned {
            Ok(files) => {
                if self.watch_error.take().is_some() {
                    self.notices.push(
                        crate::i18n::tr("The watch folder is readable again"),
                        false,
                        None,
                    );
                }
                if files.is_empty() {
                    return;
                }
                // Labels saved while the app was closed are treated like any arrival: with
                // automatic printing on, they print after the usual Cancel countdown.
                let while_closed = closed.len();
                if self.settings.auto_print {
                    self.watch_arrivals.extend(files.iter().cloned());
                }
                if while_closed > 0 {
                    let text = if self.settings.auto_print {
                        crate::i18n::trf!(
                            "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder and will print automatically. Press Cancel or Pause auto-print to stop them.",
                            while_closed = while_closed
                        )
                    } else {
                        crate::i18n::trf!(
                            "{while_closed} label(s) saved while ThermalPrint was closed were added from the watch folder.",
                            while_closed = while_closed
                        )
                    };
                    self.notices.push(text, false, None);
                }
                let count = files.len();
                let visible = matches!(self.area, Area::Home | Area::Import);
                if visible {
                    self.area = Area::Import;
                }
                self.append_files(files);
                if !visible {
                    let text = crate::i18n::trf!(
                        "{count} new label(s) from the watch folder are waiting in Import & Convert",
                        count = count
                    );
                    self.status = text.clone();
                    self.notices.push(text, false, None);
                }
            }
            Err(error) => {
                // A drive that is briefly unavailable should not switch watching off for good.
                let text = crate::i18n::trf!(
                    "Cannot read the watch folder, still trying · {error}",
                    error = format!("{:#}", error)
                );
                if self.watch_error.is_none() {
                    self.notices.push(text.clone(), true, None);
                }
                self.watch_error = Some(text);
            }
        }
    }
    /// The watch folder's status line, with Pause auto-print and any folder error. It shows
    /// on both tabs of the sidebar, so automatic printing is never out of sight.
    fn watch_status(&mut self, ui: &mut egui::Ui) {
        if self.watcher.is_some() || (self.capture.is_some() && self.settings.watch_enabled) {
            let name = self
                .settings
                .watch_folder
                .as_ref()
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let green = Color32::from_rgb(40, 150, 90);
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4., green);
                let mut text = format!("{} {name}", crate::i18n::tr("Watching"));
                if self.settings.auto_print {
                    text.push_str(" · ");
                    text.push_str(crate::i18n::tr(if self.auto_paused {
                        "auto-print paused"
                    } else {
                        "auto-print on"
                    }));
                }
                ui.label(RichText::new(text).small().color(green));
                if self.settings.auto_print
                    && ui
                        .scope(|ui| {
                            let (icon, label) = if self.auto_paused {
                                ("Play", "Resume auto-print")
                            } else {
                                ("Pause", "Pause auto-print")
                            };
                            crate::designer_ui::icon_button(ui, icon, crate::i18n::tr(label))
                        })
                        .inner
                        .on_hover_text(crate::i18n::tr(
                            "Stop or restart printing labels by themselves. Waiting labels stay in the queue.",
                        ))
                        .clicked()
                {
                    let paused = !self.auto_paused;
                    self.set_auto_paused(paused);
                }
            });
        }
        if let Some(error) = self.watch_error.clone() {
            ui.label(
                RichText::new(error)
                    .small()
                    .color(Color32::from_rgb(200, 65, 55)),
            );
            if self.watcher.is_none()
                && self.settings.watch_folder.is_some()
                && crate::designer_ui::icon_button(
                    ui,
                    "Play",
                    crate::i18n::tr("Turn watching back on"),
                )
                .clicked()
            {
                self.settings.watch_enabled = true;
                self.watch_error = None;
                self.sync_watcher();
                self.persist();
            }
        }
    }
    /// Background printing, the watch folder, and automatic printing: the Automation tab.
    fn watch_controls(&mut self, ui: &mut egui::Ui) {
        self.background_controls(ui);
        egui::CollapsingHeader::new(crate::i18n::tr("Watch a folder"))
            .default_open(true)
            .show(ui, |ui| {
            ui.label(RichText::new(crate::i18n::tr("Add new PDF and image labels automatically when they appear in a folder, such as Downloads. Files already there when you turn this on are ignored; labels saved while ThermalPrint is closed are added when it opens.")).small().weak());
            let folder = self.settings.watch_folder.clone();
            ui.horizontal_wrapped(|ui| {
                if crate::designer_ui::icon_button(ui, "Folder", crate::i18n::tr("Choose folder…")).clicked()
                    && let Some(picked) = rfd::FileDialog::new().pick_folder()
                {
                    self.settings.watch_folder = Some(picked);
                    self.settings.watch_enabled = true;
                    self.sync_watcher();
                    self.persist();
                }
                if folder.is_some() && crate::designer_ui::icon_button(ui, "Clear", crate::i18n::tr("Clear")).clicked() {
                    self.settings.watch_folder = None;
                    self.settings.watch_enabled = false;
                    self.sync_watcher();
                    self.persist();
                }
            });
            match &folder {
                Some(folder) => {
                    ui.label(RichText::new(folder.display().to_string()).small());
                    if let Some(hint) = crate::watch::current_snap_hint(folder) {
                        ui.label(RichText::new(hint).small().weak());
                    }
                }
                None => {
                    ui.label(RichText::new(crate::i18n::tr("No folder chosen")).small().weak());
                }
            }
            let mut enabled = self.settings.watch_enabled;
            if ui
                .add_enabled(folder.is_some(), egui::Checkbox::new(&mut enabled, crate::i18n::tr("Watch for new labels")))
                .changed()
            {
                self.settings.watch_enabled = enabled;
                self.sync_watcher();
                self.persist();
            }
            if ui
                .add_enabled(
                    folder.is_some(),
                    egui::Checkbox::new(
                        &mut self.settings.move_printed,
                        crate::i18n::tr("Move printed labels to a Processed folder"),
                    ),
                )
                .on_hover_text(crate::i18n::tr(
                    "After printing, labels from the watch folder are removed from the queue and moved into a Processed folder inside it. Labels added from elsewhere are not moved.",
                ))
                .changed()
            {
                self.persist();
            }
            let rename = ui.indent("rename-processed", |ui| {
                ui.add_enabled(
                    folder.is_some() && self.settings.move_printed,
                    egui::Checkbox::new(
                        &mut self.settings.rename_processed,
                        crate::i18n::tr("Name processed labels by date and recipient"),
                    ),
                )
                .on_hover_text(crate::i18n::tr(
                    "Moved labels are renamed to the print date and the ship-to name, such as 2026-12-14_Jane_Doe.pdf. Spaces in the name become underscores. A label whose name cannot be read keeps its own file name.",
                ))
                .changed()
            });
            if rename.inner {
                self.persist();
            }
            if folder.is_some() && !self.printers.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("Printer for watched labels")).small());
                let current = self
                    .settings
                    .watch_printer
                    .clone()
                    .unwrap_or_else(|| crate::i18n::tr("Current printer").to_owned());
                let mut chosen: Option<Option<String>> = None;
                egui::ComboBox::from_id_salt("watch-printer")
                    .selected_text(current)
                    .width(ui.available_width() - 12.)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                self.settings.watch_printer.is_none(),
                                crate::i18n::tr("Current printer"),
                            )
                            .clicked()
                        {
                            chosen = Some(None);
                        }
                        for printer in &self.printers {
                            if ui
                                .selectable_label(
                                    self.settings.watch_printer.as_deref()
                                        == Some(printer.name.as_str()),
                                    &printer.name,
                                )
                                .clicked()
                            {
                                chosen = Some(Some(printer.name.clone()));
                            }
                        }
                    });
                if let Some(choice) = chosen {
                    self.settings.watch_printer = choice;
                    self.persist();
                }
            }
            ui.separator();
            let mut auto = self.settings.auto_print;
            if ui
                .add_enabled(
                    folder.is_some(),
                    egui::Checkbox::new(&mut auto, crate::i18n::tr("Print labels automatically")),
                )
                .on_hover_text(crate::i18n::tr(
                    "Print labels that land in this folder by themselves. Only single-page labels whose crop needs no review print; the rest wait in the queue. Off until you turn it on.",
                ))
                .changed()
            {
                if !auto {
                    self.settings.auto_print = false;
                    self.auto_jobs.clear();
                    self.persist();
                } else if self.settings.auto_print_warned {
                    self.settings.auto_print = true;
                    self.auto_paused = false;
                    self.persist();
                } else {
                    // Ask first; the choice is applied when the warning is accepted.
                    self.auto_confirm = true;
                }
            }
            if self.settings.auto_print {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Only files named"));
                    let mut pattern = self.settings.auto_print_pattern.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut pattern)
                                .hint_text("label*.pdf, order-*")
                                .desired_width(150.),
                        )
                        .text_menu(&mut pattern)
                        .on_hover_text(crate::i18n::tr(
                            "Leave empty to print every label. Use * for any letters and ? for one letter; separate several names with commas.",
                        ))
                        .accessible_name(crate::i18n::tr("File names that print automatically"))
                        .changed()
                    {
                        self.settings.auto_print_pattern = pattern
                            .chars()
                            .take(crate::autoprint::MAX_PATTERN_CHARS)
                            .collect();
                        self.persist();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("Most per minute"));
                    if ui
                        .add(
                            egui::DragValue::new(&mut self.settings.auto_print_per_minute)
                                .range(1..=crate::autoprint::MAX_PER_MINUTE),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "A burst of files cannot print more labels than this in one minute; the rest wait.",
                        ))
                        .accessible_name(crate::i18n::tr("Most labels printed automatically per minute"))
                        .changed()
                    {
                        self.persist();
                    }
                });
            }
            if let Some(dir) = &folder
                && crate::designer_ui::icon_button_enabled(ui, !self.busy, "Folder", crate::i18n::tr("Add from Processed…"))
                    .on_hover_text(crate::i18n::tr(
                        "Choose labels from the Processed folder to print them again",
                    ))
                    .clicked()
            {
                self.open_in(Some(dir.join(crate::watch::PROCESSED_DIR)));
            }
        });
    }
    fn save_selection(&mut self) {
        if let Some(i) = self.selected
            && let Some(item) = self.queue.get_mut(i)
        {
            item.crop = self.crop;
            item.reviewed = self.reviewed;
            item.mode = self.settings.mode;
        }
    }
    fn select(&mut self, i: usize) {
        if self.busy || i >= self.queue.len() {
            return;
        }
        self.save_selection();
        let item = &self.queue[i];
        self.loading_selection = Some(i);
        self.load(item.path.clone(), item.page);
    }
    fn append_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.save_selection();
        self.pending_files.extend(files);
        self.load_next_file();
    }
    /// Files a connected service returned through the AI assistant, such as a shipping
    /// label just bought: queued in Import & Convert, and shown there when asked.
    fn take_received_files(&mut self) {
        let files: Vec<PathBuf> = std::mem::take(&mut self.designer.import_request)
            .into_iter()
            .filter(|p| p.is_file() && !self.queue.iter().any(|q| &q.path == p))
            .collect();
        self.append_files(files);
        if let Some(path) = self.designer.show_import_request.take() {
            self.area = Area::Import;
            self.import_tab = ImportTab::Label;
            match self.queue.iter().position(|q| q.path == path) {
                Some(i) if self.selected != Some(i) => self.select(i),
                Some(_) => {}
                None if self.pending_files.contains(&path) => {}
                None => self.append_files(vec![path]),
            }
        }
    }
    fn load_next_file(&mut self) {
        if let Some(path) = self.pending_files.pop_front() {
            self.loading_selection = None;
            self.load(path, 0);
        }
    }
    fn print_all(&mut self) {
        self.save_selection();
        if self.busy || self.queue.is_empty() {
            return;
        }
        let Some(printer) = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer)
            .cloned()
        else {
            self.status = "Select a printer".into();
            return;
        };
        if self.settings.media.is_empty() {
            self.status = crate::i18n::tr("Select printer media").into();
            return;
        }
        if self.queue.iter().any(|i| !i.reviewed) {
            self.status = crate::i18n::tr("Review every queued label before printing all").into();
            self.error = true;
            return;
        }
        let queue = self.queue.clone();
        let settings = self.settings.clone();
        let keep_going = settings.keep_going;
        self.task(
            printing::platform_message(
                crate::i18n::tr("Submitting labels to CUPS in order…"),
                crate::i18n::tr("Submitting labels to Windows in order…"),
            ),
            move || {
                let total = queue.len();
                let mut printed = Vec::new();
                let mut failed: Vec<(usize, String)> = Vec::new();
                for (index, item) in queue.iter().enumerate() {
                    let result = (|| -> anyhow::Result<()> {
                        let page = document::load(&item.path, item.page)?;
                        let crop = if item.mode == Mode::FullPage {
                            Crop::FULL
                        } else {
                            item.crop
                        };
                        let output = layout::render(&page, crop, &settings)?;
                        printing::submit(&output, &settings, &printer)?;
                        crate::history::record(
                            crate::history::import_entry(
                                &item.path,
                                item.page,
                                &settings.printer,
                                settings.copies,
                            )
                            .with_settings(&settings, Some(crop)),
                        );
                        Ok(())
                    })();
                    match result {
                        Ok(()) => printed.push(index),
                        Err(e) => {
                            failed.push((index, format!("{e:#}")));
                            if !keep_going {
                                break;
                            }
                        }
                    }
                }
                let detail = match failed.first() {
                    None => printing::platform_message(
                        crate::i18n::tr("All labels submitted to CUPS in order"),
                        crate::i18n::tr("All labels submitted to Windows in order"),
                    )
                    .to_string(),
                    Some((index, e)) if keep_going => crate::i18n::trf!("{count} label(s) failed and stayed in the queue · first, label {value}: {e}", count = failed.len(), value = index + 1, e = e),
                    Some((index, e)) => crate::i18n::trf!("Stopped at label {value}: {e}", value = index + 1, e = e),
                };
                Ok(Message::BatchDone {
                    printed,
                    total,
                    detail,
                })
            },
        );
    }
    fn render(&mut self) {
        let Some(page) = self.page.clone() else {
            return;
        };
        let crop = if self.settings.mode == Mode::FullPage {
            Crop::FULL
        } else {
            self.crop
        };
        let settings = self.settings.clone();
        self.output = None;
        self.label_check = None;
        self.output_texture = None;
        self.dirty = false;
        self.task(crate::i18n::tr("Preparing label…"), move || {
            Ok(Message::Rendered(Arc::new(layout::render(
                &page, crop, &settings,
            )?)))
        });
    }
    fn texture(ctx: &egui::Context, name: &str, image: &image::RgbImage) -> egui::TextureHandle {
        let im = if image.width() > 1600 || image.height() > 1600 {
            image::imageops::thumbnail(image, 1600, 1600)
        } else {
            image.clone()
        };
        ctx.load_texture(
            name,
            egui::ColorImage::from_rgb([im.width() as usize, im.height() as usize], im.as_raw()),
            egui::TextureOptions::LINEAR,
        )
    }
    /// Put labels from the last session back in the queue. They need to be reviewed again.
    fn restore_queue(&mut self, offer: Vec<crate::settings::SavedItem>) {
        self.restore_offer = None;
        self.area = Area::Import;
        for saved in offer {
            self.queue.push(QueueItem {
                thumb: None,
                path: saved.path,
                page: saved.page,
                crop: saved.crop,
                reviewed: self.settings.trust_auto_crop,
                mode: Mode::Automatic,
            });
        }
        if !self.queue.is_empty() {
            self.select(0);
        }
    }
    /// Remember the queue so it survives a restart or crash.
    fn remember_queue(&mut self) {
        if self.capture.is_some() || self.restore_offer.is_some() {
            return;
        }
        let current: Vec<crate::settings::SavedItem> = self
            .queue
            .iter()
            .map(|item| crate::settings::SavedItem {
                path: item.path.clone(),
                page: item.page,
                crop: item.crop,
            })
            .collect();
        if current != self.settings.saved_queue {
            self.settings.saved_queue = current;
            self.persist();
        }
    }
    fn thumbnail(ctx: &egui::Context, image: &image::RgbImage) -> egui::TextureHandle {
        let scale = (96. / image.width() as f32).min(136. / image.height() as f32);
        let width = ((image.width() as f32 * scale) as u32).max(1);
        let height = ((image.height() as f32 * scale) as u32).max(1);
        let small = image::imageops::thumbnail(image, width, height);
        Self::texture(ctx, "thumb", &small)
    }
    /// Labels from the watch folder can have their own printer.
    fn apply_watch_printer(&mut self, path: &std::path::Path) {
        let (Some(dir), Some(name)) = (
            self.settings.watch_folder.clone(),
            self.settings.watch_printer.clone(),
        ) else {
            return;
        };
        let from_watch_folder = path.parent() == Some(dir.as_path())
            || path.parent() == Some(dir.join(crate::watch::PROCESSED_DIR).as_path());
        if !from_watch_folder
            || self.settings.printer == name
            || !self.printers.iter().any(|p| p.name == name)
        {
            return;
        }
        if !self.settings.switch_printer(&name) {
            self.settings.media.clear();
            self.settings.resolution.clear();
        }
        self.notices.push(
            crate::i18n::trf!(
                "Printer switched to {name} for labels from the watch folder",
                name = name
            ),
            false,
            None,
        );
    }
    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            if !matches!(
                msg,
                Message::Printers(_)
                    | Message::CropAssisted(..)
                    | Message::Straightened(..)
                    | Message::Redetected(..)
                    | Message::LabelChecked(..)
            ) {
                self.busy = false;
            }
            match msg {
                Message::Files(files) => self.append_files(files),
                Message::CropAssisted(page, original_crop, result) => {
                    self.finding_crop = false;
                    if self.settings.mode == Mode::Automatic
                        && self.crop == original_crop
                        && self
                            .page
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &page))
                    {
                        match result {
                            Ok(Some(crop)) => {
                                self.assisted_crop = Some(crop);
                                self.original = true;
                                self.zoom = 1.;
                            }
                            Ok(None) => {
                                self.notices.push(
                                    crate::i18n::tr("No clear shipping label found. Choose a region or adjust the crop manually."),
                                    false,
                                    None,
                                );
                            }
                            Err(error) => {
                                self.notices.push(format!("{error:#}"), true, None);
                            }
                        }
                    }
                }
                Message::Straightened(page, found) => {
                    self.straightening = false;
                    if self.settings.mode == Mode::Manual
                        && self
                            .page
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &page))
                    {
                        self.straightened(found);
                    }
                }
                Message::Redetected(page, found) => {
                    self.straightening = false;
                    let unchanged = self
                        .detection
                        .as_ref()
                        .is_some_and(|d| d.proposed == self.crop);
                    if self.settings.mode == Mode::Automatic
                        && unchanged
                        && self
                            .page
                            .as_ref()
                            .is_some_and(|current| Arc::ptr_eq(current, &page))
                    {
                        self.crop = found.proposed;
                        self.reviewed = !found.needs_review || self.settings.trust_auto_crop;
                        if let Some(item) = self.selected.and_then(|i| self.queue.get_mut(i)) {
                            item.crop = found.proposed;
                            item.reviewed = self.reviewed;
                        }
                        self.assisted_crop = None;
                        self.detection = Some(found);
                        self.dirty = true;
                    }
                }
                Message::LabelChecked(output, target, result) => {
                    self.finish_label_check(&output, target, result);
                }
                Message::Loaded(page, d) => {
                    self.label_check = None;
                    self.assisted_crop = None;
                    let auto = (page.clone(), d.needs_review, d.proposed);
                    let selected = if let Some(i) = self.loading_selection.take() {
                        i
                    } else {
                        let i = self.queue.len();
                        self.queue.push(QueueItem {
                            thumb: None,
                            path: page.path.clone(),
                            page: page.index,
                            crop: d.proposed,
                            reviewed: !d.needs_review || self.settings.trust_auto_crop,
                            mode: Mode::Automatic,
                        });
                        if page.count > 1 {
                            for n in 0..page.count {
                                if n != page.index {
                                    self.queue.push(QueueItem {
                                        thumb: None,
                                        path: page.path.clone(),
                                        page: n,
                                        crop: Crop::FULL,
                                        reviewed: self.settings.trust_auto_crop,
                                        mode: Mode::Automatic,
                                    });
                                }
                            }
                        }
                        i
                    };
                    self.selected = Some(selected);
                    if self.queue[selected].thumb.is_none() {
                        self.queue[selected].thumb = Some(Self::thumbnail(ctx, &page.image));
                    }
                    self.apply_watch_printer(&page.path);
                    self.settings.remember(page.path.clone());
                    self.original_texture = Some(Self::texture(ctx, "original", &page.image));
                    self.crop = self.queue[selected].crop;
                    self.reviewed = self.queue[selected].reviewed;
                    self.settings.mode = self.queue[selected].mode;
                    self.detection = Some(d);
                    self.detected_for = detection::target(&self.settings);
                    self.page = Some(page);
                    self.output = None;
                    self.output_texture = None;
                    self.original = self.settings.mode == Mode::Manual;
                    self.dirty = true;
                    self.zoom = 1.;
                    self.status = crate::i18n::trf!(
                        "Label {value} of {count} ready for review",
                        value = selected + 1,
                        count = self.queue.len()
                    );
                    self.persist();
                    self.consider_auto_print(auto.0, auto.1, auto.2);
                    if !self.pending_files.is_empty() {
                        self.load_next_file();
                    }
                }
                Message::Named { dir, files } => self.move_to_processed(dir, files),
                Message::AutoPrinted { path, page, detail } => {
                    self.auto_in_flight = None;
                    self.auto_done.insert(path.clone());
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.status = crate::i18n::trf!(
                        "Printed automatically · {name} · {detail}",
                        name = name,
                        detail = detail
                    );
                    self.error = false;
                    self.notices.push(
                        crate::i18n::trf!("Printed automatically: {name}", name = name),
                        false,
                        None,
                    );
                    self.finish_auto_printed(path, page);
                }
                Message::Rendered(output) => {
                    self.output_texture = Some(Self::texture(ctx, "output", &output.image));
                    self.status = if output.clipped {
                        crate::i18n::tr("Adjust layout to resolve clipping").into()
                    } else {
                        crate::i18n::tr("Label ready · Inspect barcode detail before printing")
                            .into()
                    };
                    self.output = Some(output);
                }
                Message::Printers(Err(e)) => {
                    self.finding_printers = false;
                    self.status = crate::i18n::trf!("Could not list printers: {e}", e = e);
                    self.error = true;
                }
                Message::Printers(Ok(p)) => {
                    self.finding_printers = false;
                    self.printers = p;
                    if !self
                        .printers
                        .iter()
                        .any(|p| p.name == self.settings.printer)
                    {
                        let chosen = self
                            .printers
                            .iter()
                            .find(|p| p.is_default)
                            .or(self.printers.first())
                            .map(|p| p.name.clone())
                            .unwrap_or_default();
                        if !self.settings.switch_printer(&chosen) {
                            self.settings.media.clear();
                            self.settings.resolution.clear();
                        }
                    }
                    self.status = if self.printers.is_empty() {
                        printing::snap_connection_hint()
                            .unwrap_or(crate::i18n::tr("No printers found. Add a label printer in your system settings; export is available."))
                            .into()
                    } else {
                        printing::platform_message(
                            crate::i18n::tr("CUPS printers refreshed"),
                            crate::i18n::tr("Windows printers refreshed"),
                        )
                        .into()
                    };
                }
                Message::BatchDone {
                    printed,
                    total,
                    detail,
                } => {
                    let submitted = printed.len();
                    self.status = crate::i18n::trf!(
                        "{detail} · {submitted}/{total} submitted",
                        detail = detail,
                        submitted = submitted,
                        total = total
                    );
                    self.error = submitted < total;
                    self.notices.push(self.status.clone(), self.error, None);
                    self.finish_printed(printed);
                }
                Message::PrintedOne { detail, index } => {
                    self.status = detail.clone();
                    self.error = false;
                    self.notices.push(detail, false, None);
                    self.finish_printed(index.into_iter().collect());
                    if std::mem::take(&mut self.advance_next)
                        && !self.settings.move_printed
                        && let Some(i) = index
                        && i + 1 < self.queue.len()
                    {
                        self.select(i + 1);
                    }
                }
                Message::Done(s) => {
                    self.status = s;
                    self.error = false;
                }
                Message::Cancelled => self.status = crate::i18n::tr("Ready").into(),
                Message::Error(e) => {
                    self.advance_next = false;
                    if let Some(path) = self.auto_in_flight.take() {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.pause_auto(format!("{name}: {e}"));
                    }
                    self.status = e;
                    self.error = true;
                    self.dirty = false;
                }
            }
        }
    }
    fn persist(&mut self) {
        if self.capture.is_some() {
            return;
        }
        self.settings.store_profile();
        if let Err(e) = self.settings.save() {
            self.status = crate::i18n::trf!("Could not save preferences: {e}", e = e);
            self.error = true;
        }
    }
    /// Why the Print button is unavailable, in words, or `None` when printing can start.
    fn print_blocker(&self) -> Option<&'static str> {
        if self.busy {
            Some("Wait for the current operation to finish")
        } else if self.page.is_none() {
            Some("Add a label first")
        } else if self.dirty || self.output.is_none() {
            Some("The preview is still being prepared")
        } else if self.output.as_ref().is_some_and(|o| o.clipped) {
            Some("The label would be clipped. Adjust the layout")
        } else if !self.reviewed {
            Some("Tick Reviewed once you have checked the crop")
        } else if self.settings.printer.is_empty() {
            Some("Choose a printer")
        } else if self.settings.media.is_empty() {
            Some("Choose printer media")
        } else {
            None
        }
    }
    fn ready(&self) -> bool {
        !self.busy
            && !self.dirty
            && self.reviewed
            && self.output.as_ref().is_some_and(|o| !o.clipped)
    }
    fn print(&mut self) {
        if !self.ready() {
            return;
        }
        let Some(printer) = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer)
            .cloned()
        else {
            self.status = printing::platform_message(
                crate::i18n::tr("Select a CUPS printer"),
                crate::i18n::tr("Select a Windows printer"),
            )
            .into();
            self.error = true;
            return;
        };
        let output = self.output.clone().unwrap();
        let settings = self.settings.clone();
        let index = self.selected.filter(|&i| i < self.queue.len());
        let source = index
            .and_then(|i| self.queue.get(i))
            .map(|item| (item.path.clone(), item.page));
        let crop = if settings.mode == Mode::FullPage {
            Crop::FULL
        } else {
            self.crop
        };
        self.persist();
        self.task(
            printing::platform_message(
                crate::i18n::tr("Submitting to CUPS…"),
                crate::i18n::tr("Submitting to Windows…"),
            ),
            move || {
                let submitted = printing::submit(&output, &settings, &printer)?;
                if let Some((path, page)) = source {
                    crate::history::record(
                        crate::history::import_entry(
                            &path,
                            page,
                            &settings.printer,
                            settings.copies,
                        )
                        .with_settings(&settings, Some(crop)),
                    );
                }
                Ok(Message::PrintedOne {
                    detail: crate::i18n::trf!(
                        "Submitted · {submitted}. Use Job status to check the queue.",
                        submitted = submitted
                    ),
                    index,
                })
            },
        );
    }
    /// Take printed labels out of the queue and move their files to the Processed folder.
    /// Files still needed by another queued page (multi-page PDFs) stay until the last one.
    fn finish_printed(&mut self, mut indices: Vec<usize>) {
        if !self.settings.move_printed || indices.is_empty() {
            return;
        }
        let Some(dir) = self.settings.watch_folder.clone() else {
            return;
        };
        indices.sort_unstable();
        indices.dedup();
        indices.retain(|&i| i < self.queue.len());
        let Some(&first) = indices.first() else {
            return;
        };
        let mut printed = Vec::new();
        for &i in indices.iter().rev() {
            printed.push(self.queue.remove(i).path);
        }
        self.selected = None;
        self.page = None;
        self.output = None;
        self.original_texture = None;
        self.output_texture = None;
        // The label that took the printed one's place, or the last one if it was at the end.
        if !self.queue.is_empty() {
            self.select(first.min(self.queue.len() - 1));
        }
        self.archive_printed(dir, printed);
    }
    /// Move printed files into the Processed folder, tell the user, and offer Undo. With
    /// "Name processed labels by date and recipient" on, the ship-to names are read first,
    /// away from the screen, and the files move when they are known.
    fn archive_printed(&mut self, dir: PathBuf, mut printed: Vec<PathBuf>) {
        printed.sort();
        printed.dedup();
        printed.retain(|path| {
            !self.queue.iter().any(|item| item.path == *path) && !self.naming.contains(path)
        });
        if printed.is_empty() {
            return;
        }
        if !self.settings.rename_processed {
            let files = printed.into_iter().map(|path| (path, None)).collect();
            self.move_to_processed(dir, files);
            return;
        }
        self.naming.extend(printed.iter().cloned());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let date = crate::ship_to::today();
            let files = printed
                .into_iter()
                .map(|path| {
                    let stem = std::panic::catch_unwind(|| crate::ship_to::name_in_file(&path))
                        .ok()
                        .flatten()
                        .and_then(|name| crate::ship_to::file_stem(&date, &name));
                    (path, stem)
                })
                .collect();
            let _ = tx.send(Message::Named { dir, files });
        });
    }
    /// Move printed files into the Processed folder, renamed to the stem beside each one when
    /// there is one, tell the user, and offer Undo.
    fn move_to_processed(&mut self, dir: PathBuf, files: Vec<(PathBuf, Option<String>)>) {
        let mut moves: notices::Moves = Vec::new();
        let mut failed = None;
        for (path, stem) in files {
            self.naming.remove(&path);
            if self.queue.iter().any(|item| item.path == path) {
                continue;
            }
            match crate::watch::archive(&path, &dir, stem.as_deref()) {
                Ok(Some(new)) => {
                    // Keep the recent-files list pointing at the file's new location.
                    for recent in self.settings.recent.iter_mut().filter(|r| **r == path) {
                        *recent = new.clone();
                    }
                    if let Err(error) = crate::history::relocate(&path, &new) {
                        self.notices.push(
                            crate::i18n::trf!(
                                "Cannot update print history: {error}",
                                error = format!("{:#}", error)
                            ),
                            true,
                            None,
                        );
                    }
                    moves.push((path, new));
                }
                Ok(None) => {}
                Err(error) => failed = Some(format!("{error:#}")),
            }
        }
        if !moves.is_empty() {
            self.persist();
        }
        if let Some(e) = failed {
            self.notices.push(
                crate::i18n::trf!(
                    "Printed, but could not move a label to Processed · {e}",
                    e = e
                ),
                true,
                None,
            );
        }
        if !moves.is_empty() {
            self.notices.push(
                crate::i18n::trf!(
                    "{count} label(s) moved to {value}",
                    count = moves.len(),
                    value = crate::watch::PROCESSED_DIR
                ),
                false,
                Some(moves),
            );
        }
    }
    /// A label from the watch folder printed by itself: take it out of the queue and move its
    /// file, without disturbing the label you are looking at.
    fn finish_auto_printed(&mut self, path: PathBuf, page: usize) {
        if !self.settings.move_printed {
            return;
        }
        let Some(dir) = self.settings.watch_folder.clone() else {
            return;
        };
        self.save_selection();
        let Some(index) = self
            .queue
            .iter()
            .position(|item| item.path == path && item.page == page)
        else {
            return;
        };
        if self.selected == Some(index) {
            self.finish_printed(vec![index]);
            return;
        }
        self.queue.remove(index);
        if let Some(selected) = self.selected
            && selected > index
        {
            self.selected = Some(selected - 1);
        }
        self.archive_printed(dir, vec![path]);
    }
    /// The printer for an automatic print, or what is missing.
    fn auto_printer(&self) -> Result<printing::Printer, &'static str> {
        if self.settings.printer.is_empty() {
            return Err(crate::i18n::tr("no printer is selected"));
        }
        let Some(printer) = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer)
        else {
            return Err(crate::i18n::tr("the selected printer is not available"));
        };
        if self.settings.media.is_empty() {
            return Err(crate::i18n::tr("no printer media is selected"));
        }
        Ok(printer.clone())
    }
    /// A label has just arrived from the watch folder: decide whether it prints by itself.
    fn consider_auto_print(&mut self, page: Arc<Page>, needs_review: bool, crop: Crop) {
        if !self.watch_arrivals.remove(&page.path) || !self.settings.auto_print {
            return;
        }
        let name = page
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let arrival = autoprint::Arrival {
            name: &name,
            needs_review,
            pages: page.count,
            already_printed: false,
        };
        if let Err(skip) = autoprint::decide(&arrival, &self.settings.auto_print_pattern) {
            if let Some(message) = skip.message() {
                self.notices.push(format!("{name} {message}"), false, None);
            }
            return;
        }
        if self.auto_paused {
            self.notices.push(
                crate::i18n::trf!(
                    "Automatic printing is paused, so {name} was not printed.",
                    name = name
                ),
                false,
                None,
            );
            return;
        }
        if let Err(reason) = self.auto_printer() {
            self.notices.push(
                crate::i18n::trf!(
                    "{name} was not printed automatically · {reason}",
                    name = name,
                    reason = reason
                ),
                true,
                None,
            );
            return;
        }
        if self.auto_jobs.iter().any(|job| job.path == page.path) {
            return;
        }
        let fingerprint = match crate::duplicates::fingerprint(&page.path, page.index) {
            Ok(fingerprint) => fingerprint,
            Err(e) => {
                self.pause_auto(crate::i18n::trf!(
                    "Cannot check duplicate labels: {e}",
                    e = format!("{:#}", e)
                ));
                return;
            }
        };
        match crate::duplicates::contains(&fingerprint) {
            Ok(true) => {
                self.notices.push(crate::i18n::trf!("{name} matches a label already submitted or awaiting review. Use Print manually for another copy.", name = name), false, None);
                return;
            }
            Err(e) => {
                self.pause_auto(crate::i18n::trf!(
                    "Cannot check duplicate labels: {e}",
                    e = format!("{:#}", e)
                ));
                return;
            }
            Ok(false) => {}
        }
        if self
            .auto_jobs
            .iter()
            .any(|job| job.fingerprint == fingerprint)
        {
            return;
        }
        self.auto_next_id += 1;
        self.auto_jobs.push(AutoJob {
            id: self.auto_next_id,
            path: page.path.clone(),
            page: page.index,
            crop,
            due: Instant::now() + autoprint::COUNTDOWN,
            fingerprint,
        });
    }
    /// Start the next automatic print whose countdown has run out, when the app is free and
    /// the per-minute limit allows it.
    fn auto_print_tick(&mut self, ctx: &egui::Context) {
        if self.auto_jobs.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let now = Instant::now();
        let Some(position) = self.auto_jobs.iter().position(|job| job.due <= now) else {
            return;
        };
        if self.busy {
            return;
        }
        let per_minute = self.settings.auto_print_per_minute;
        if !self.auto_limit.allow(now, per_minute) {
            if !self.auto_limit_told {
                self.auto_limit_told = true;
                self.notices.push(
                    crate::i18n::trf!("Automatic printing is limited to {per_minute} labels per minute; the rest are waiting.", per_minute = per_minute),
                    false,
                    None,
                );
            }
            return;
        }
        self.auto_limit_told = false;
        let job = self.auto_jobs.remove(position);
        self.start_auto_print(job);
    }
    fn start_auto_print(&mut self, job: AutoJob) {
        let printer = match self.auto_printer() {
            Ok(printer) => printer,
            Err(reason) => {
                self.pause_auto(reason.to_string());
                return;
            }
        };
        let settings = Self::automatic_settings(self.settings.clone());
        let name = job
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.auto_in_flight = Some(job.path.clone());
        self.task(
            &crate::i18n::trf!("Printing {name} automatically…", name = name),
            move || {
                let page = document::load(&job.path, job.page)?;
                let output = layout::render(&page, job.crop, &settings)?;
                if crate::duplicates::fingerprint(&job.path, job.page)? != job.fingerprint {
                    anyhow::bail!(
                        "{}",
                        crate::i18n::tr(
                            "The label changed during its countdown. Review it before printing."
                        )
                    );
                }
                crate::duplicates::reserve(&job.fingerprint)?;
                let submitted = printing::submit(&output, &settings, &printer)?;
                // Preserve the reservation even when this final bookkeeping write fails.
                if let Err(error) = crate::duplicates::submitted(&job.fingerprint) {
                    tracing::warn!(%error, "Cannot finalize automatic print reservation");
                }
                crate::history::record(
                    crate::history::import_entry(
                        &job.path,
                        job.page,
                        &settings.printer,
                        settings.copies,
                    )
                    .with_settings(&settings, Some(job.crop)),
                );
                Ok(Message::AutoPrinted {
                    path: job.path,
                    page: job.page,
                    detail: submitted,
                })
            },
        );
    }
    /// Automatic printing sends one copy of each label, whatever Copies says for printing by
    /// hand, so one arriving file can never turn into a stack of labels.
    fn automatic_settings(mut settings: Settings) -> Settings {
        settings.copies = 1;
        settings
    }
    /// Stop automatic printing after a problem, so one fault does not repeat on every file.
    fn pause_auto(&mut self, reason: String) {
        self.status = crate::i18n::trf!("Automatic printing paused · {reason}", reason = reason);
        self.error = true;
        self.auto_paused = true;
        self.auto_jobs.clear();
        self.notices.push(
            crate::i18n::trf!("Automatic printing is paused · {reason}", reason = reason),
            true,
            None,
        );
    }
    /// Pause or resume automatic printing by hand.
    fn set_auto_paused(&mut self, paused: bool) {
        self.auto_paused = paused;
        if paused {
            let waiting = self.auto_jobs.len();
            self.auto_jobs.clear();
            let text = if waiting > 0 {
                crate::i18n::trf!(
                    "Automatic printing is paused. {waiting} waiting label(s) stay in the queue.",
                    waiting = waiting
                )
            } else {
                crate::i18n::tr("Automatic printing is paused.").to_string()
            };
            self.notices.push(text, false, None);
        } else {
            self.notices
                .push(crate::i18n::tr("Automatic printing resumed."), false, None);
        }
    }
    /// The first-time warning shown before automatic printing is turned on.
    fn auto_print_confirm(&mut self, ctx: &egui::Context) {
        if !self.auto_confirm {
            return;
        }
        let downloads = directories::UserDirs::new()
            .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf));
        let in_downloads =
            self.settings.watch_folder.as_deref().is_some_and(|folder| {
                autoprint::looks_like_downloads(folder, downloads.as_deref())
            });
        egui::Window::new(crate::i18n::tr("Print labels automatically?"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .show(ctx, |ui| {
                ui.set_max_width(430.);
                ui.label(crate::i18n::tr(
                    "Every label that lands in the watch folder will print by itself, without you pressing Print. A folder used only for labels is safest.",
                ));
                if in_downloads {
                    ui.add_space(6.);
                    ui.label(
                        RichText::new(crate::i18n::tr(
                            "This looks like your Downloads folder: an invoice or any other PDF saved there could print too. A separate folder just for labels is safer.",
                        ))
                        .color(Color32::from_rgb(200, 65, 55)),
                    );
                }
                ui.add_space(6.);
                ui.label(crate::i18n::tr(
                    "Only single-page labels whose crop needs no review print. Each one waits 5 seconds with a Cancel button, and Pause stops everything.",
                ));
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if crate::designer_ui::primary_button(ui, true, "Check", crate::i18n::tr("Turn on"), Vec2::new(110., 34.))
                        .clicked()
                    {
                        self.settings.auto_print = true;
                        self.settings.auto_print_warned = true;
                        self.auto_paused = false;
                        self.auto_confirm = false;
                        self.persist();
                    }
                    if crate::designer_ui::icon_button_styled(ui, true, "Close", crate::i18n::tr("Cancel"), false, Vec2::new(90., 34.))
                        .clicked()
                    {
                        self.auto_confirm = false;
                    }
                });
            });
    }
    /// Move labels back out of Processed and add them to the queue again.
    fn undo_moves(&mut self, moves: notices::Moves) {
        let mut restored = Vec::new();
        for (original, archived) in &moves {
            match crate::watch::restore(original, archived) {
                Ok(true) => {
                    for recent in self.settings.recent.iter_mut().filter(|r| *r == archived) {
                        *recent = original.clone();
                    }
                    if let Err(error) = crate::history::relocate(archived, original) {
                        self.notices.push(
                            crate::i18n::trf!(
                                "Cannot update print history: {error}",
                                error = format!("{:#}", error)
                            ),
                            true,
                            None,
                        );
                    }
                    restored.push(original.clone());
                }
                Ok(false) => {}
                Err(error) => self.notices.push(format!("{error:#}"), true, None),
            }
        }
        if restored.is_empty() {
            self.notices.push(
                crate::i18n::tr("Nothing to undo: the files were already moved or replaced"),
                true,
                None,
            );
            return;
        }
        if let Some(watcher) = self.watcher.as_mut() {
            for path in &restored {
                watcher.mark_seen(path);
            }
        }
        let count = restored.len();
        self.area = Area::Import;
        self.append_files(restored);
        self.persist();
        self.notices.push(
            crate::i18n::trf!(
                "{count} label(s) moved back to the watch folder and added to the queue",
                count = count
            ),
            false,
            None,
        );
    }
    /// Open the manual page that explains the screen you are on.
    fn open_manual(&self, ctx: &egui::Context) {
        let page = match self.area {
            Area::Home => "",
            Area::Designer => "designer.html",
            Area::Import => "import.html",
            Area::PrintCenter => "print-center.html",
        };
        ctx.open_url(egui::OpenUrl::new_tab(crate::help::manual_page(page)));
    }
    fn print_alignment_test(&mut self) {
        let Some(printer) = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer)
            .cloned()
        else {
            self.status = printing::platform_message(
                crate::i18n::tr("Select a CUPS printer"),
                crate::i18n::tr("Select a Windows printer"),
            )
            .into();
            self.error = true;
            return;
        };
        let mut settings = self.settings.clone();
        settings.copies = 1;
        self.persist();
        self.task(crate::i18n::tr("Submitting alignment test…"), move || {
            let output = printing::alignment_test_output(&settings, &printer)?;
            Ok(Message::Done(crate::i18n::trf!(
                "Alignment test submitted · {value}",
                value = printing::submit(&output, &settings, &printer)?
            )))
        });
    }
    fn export(&mut self, pdf: bool) {
        if !self.ready() {
            return;
        }
        let output = self.output.clone().unwrap();
        self.task(crate::i18n::tr("Exporting label…"), move || {
            let extension = if pdf { "pdf" } else { "png" };
            if let Some(mut path) = rfd::FileDialog::new()
                .add_filter(extension, &[extension])
                .set_file_name(format!("label.{extension}"))
                .save_file()
            {
                if path.extension().is_none() {
                    path.set_extension(extension);
                }
                export::save(&output, &path)?;
                Ok(Message::Done(crate::i18n::trf!(
                    "Exported {value}",
                    value = path.display()
                )))
            } else {
                Ok(Message::Cancelled)
            }
        });
    }
    fn open_path(&mut self, path: PathBuf) {
        if design::is_design_path(&path) {
            self.area = Area::Designer;
            self.designer.request_open(path);
        } else {
            self.area = Area::Import;
            self.append_files(vec![path]);
        }
    }
    /// A short checklist for new users, shown until a printer and media are chosen.
    fn first_steps(&mut self, ui: &mut egui::Ui) {
        let printer = !self.settings.printer.is_empty();
        let media = !self.settings.media.is_empty();
        if self.settings.setup_dismissed || (printer && media) || self.capture.is_some() {
            return;
        }
        ui.add_space(14.);
        Self::section_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::tr("Get ready to print")).strong());
            let found = !self.printers.is_empty();
            for (done, text) in [
                (
                    printer,
                    if found {
                        "Choose your label printer in Import & Convert"
                    } else {
                        "Add your label printer in your system settings, then reopen the app"
                    },
                ),
                (media, "Choose the label size your printer has loaded"),
                (
                    self.settings.watch_folder.is_some(),
                    "Optional: watch a folder such as Downloads so new labels appear by themselves",
                ),
            ] {
                ui.label(format!(
                    "{}  {}",
                    if done { "[x]" } else { "[  ]" },
                    crate::i18n::tr(text)
                ));
            }
            ui.horizontal(|ui| {
                if crate::designer_ui::icon_button(
                    ui,
                    "Import label",
                    crate::i18n::tr("Open Import & Convert"),
                )
                .clicked()
                {
                    self.area = Area::Import;
                }
                if crate::designer_ui::icon_button(ui, "Hide", crate::i18n::tr("Hide this"))
                    .clicked()
                {
                    self.settings.setup_dismissed = true;
                    self.persist();
                }
            });
        });
    }
    fn home(&mut self, ui: &mut egui::Ui) {
        // A centered page, so it does not stretch across a very wide window. Wide windows
        // get a side column with an illustration, prints at a glance and a tip.
        let available = ui.available_width();
        let total = (available - 48.).clamp(320., 1400.);
        let side = home_side::side_width(total);
        let main = if side > 0. {
            (total - side - home_side::GAP).min(1040.)
        } else {
            total.min(1040.)
        };
        let used = if side > 0. {
            main + home_side::GAP + side
        } else {
            main
        };
        let margin = ((available - used) / 2.).max(0.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.add_space(margin);
            ui.vertical(|ui| {
                ui.set_width(main);
                ui.spacing_mut().item_spacing.x = 8.;
                self.home_content(ui, main, side == 0.);
            });
            if side > 0. {
                ui.add_space(home_side::GAP);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.add_space(26.);
                    self.home_side(ui, side);
                });
            }
        });
    }
    fn home_content(&mut self, ui: &mut egui::Ui, width: f32, chip: bool) {
        let dark = ui.visuals().dark_mode;
        let accent = if dark {
            Color32::from_rgb(88, 199, 173)
        } else {
            Color32::from_rgb(28, 111, 100)
        };
        ui.add_space(26.);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(crate::i18n::tr("WORKSPACE"))
                        .size(12.)
                        .strong()
                        .color(accent),
                );
                ui.label(
                    RichText::new(crate::i18n::tr("Your label workspace"))
                        .size(34.)
                        .strong(),
                );
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Design a custom label or prepare a downloaded shipping label.",
                    ))
                    .size(15.)
                    .weak(),
                );
            });
            if chip {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                    self.printer_chip(ui);
                });
            }
        });
        ui.add_space(22.);
        self.restore_card(ui);
        ui.columns(2, |columns| {
            if Self::home_card(
                &mut columns[0],
                "Create a label",
                "Build something of your own",
                "Add text, shapes, barcodes and QR codes to a precisely sized canvas.",
                "Create new label",
                "Design label",
            )
            .clicked()
            {
                self.designer.request_new();
                self.area = Area::Designer;
            }
            if Self::home_card(
                &mut columns[1],
                "Import & convert",
                "Get existing labels ready to print",
                "Open PDFs or images, remove instructions, review crops, then print in order.",
                "Open existing labels",
                "Import label",
            )
            .clicked()
            {
                self.area = Area::Import;
                self.open();
            }
        });
        ui.add_space(16.);
        if self.designer.return_card(ui).clicked() {
            self.designer.open_return();
        }
        self.first_steps(ui);
        // Recent work comes first, so it is one click away when you come back.
        if !self.settings.recent.is_empty() {
            ui.add_space(30.);
            self.recent_documents(ui, width);
        }
        ui.add_space(30.);
        Self::section_title(ui, "Templates");
        let gap = 12.;
        let columns = (((width + gap) / (180. + gap)).floor() as usize).clamp(2, 6);
        let tile = (width - gap * (columns as f32 - 1.)) / columns as f32 - 0.05;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for (i, t) in design::TEMPLATES.iter().enumerate() {
                if Self::template_tile(ui, t.name, Vec2::new(tile, 104.))
                    .on_hover_text(crate::i18n::tr(t.description))
                    .clicked()
                {
                    self.designer.request_template(i);
                    self.area = Area::Designer;
                }
            }
        });
        if self.settings.recent.is_empty() {
            ui.add_space(30.);
            self.recent_documents(ui, width);
        }
        ui.add_space(28.);
    }
    /// Labels opened or printed before, in one list, one click from reopening: files
    /// opened but not printed yet first, then printed labels (designs too), newest first.
    fn recent_documents(&mut self, ui: &mut egui::Ui, width: f32) {
        Self::section_title(ui, "Recent");
        if self.capture.is_none() {
            self.refresh_history();
        }
        let items = home_side::merged_recent(&self.settings.recent, &self.history, 8);
        if items.is_empty() {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Nothing here yet. Labels you open or print will appear here.",
                ))
                .weak(),
            );
        }
        let mut open = None;
        for item in &items {
            if self.recent_item_row(ui, item, width).clicked() {
                open = Some(item.clone());
            }
        }
        if !self.history.is_empty()
            && ui
                .link(crate::i18n::tr("See all prints in Print Center"))
                .clicked()
        {
            self.area = Area::PrintCenter;
            self.print_tab = PrintTab::History;
        }
        match open {
            Some(home_side::RecentItem::File(path)) => {
                self.area = Area::Import;
                self.append_files(vec![path]);
            }
            Some(home_side::RecentItem::Print(index)) => {
                let entry = self.history[index].clone();
                self.reopen(&entry);
            }
            None => {}
        }
    }
    /// A small "More below" pill at the bottom of a scrolled page while more of it is
    /// hidden underneath.
    fn more_below_hint<R>(ui: &mut egui::Ui, output: &egui::scroll_area::ScrollAreaOutput<R>) {
        let hidden =
            output.content_size.y - output.inner_rect.height() - output.state.clamped_offset().y;
        if hidden < 48. {
            return;
        }
        let text = crate::i18n::tr("More below");
        let font = egui::TextStyle::Small.resolve(ui.style());
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, ui.visuals().text_color());
        let size = Vec2::new(galley.size().x + 40., 26.);
        let rect =
            Rect::from_center_size(output.inner_rect.center_bottom() - Vec2::new(0., 22.), size);
        let painter = ui.painter();
        painter.rect(
            rect,
            13.,
            theme::card_fill(ui.visuals()),
            Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color),
            StrokeKind::Inside,
        );
        let color = ui.visuals().text_color();
        painter.galley(
            Pos2::new(rect.left() + 14., rect.center().y - galley.size().y / 2.),
            galley,
            color,
        );
        let tip = Pos2::new(rect.right() - 15., rect.center().y + 2.);
        painter.line(
            vec![tip + Vec2::new(-4., -4.), tip, tip + Vec2::new(4., -4.)],
            Stroke::new(1.6, color),
        );
    }
    /// Offer to bring back the queue from the last session, above the start cards on Home.
    fn restore_card(&mut self, ui: &mut egui::Ui) {
        let Some(offer) = self.restore_offer.clone() else {
            return;
        };
        let accent = theme::accent(ui.visuals());
        Self::section_frame(ui)
            .inner_margin(20)
            .corner_radius(16)
            .stroke(Stroke::new(1.5, accent))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(crate::i18n::tr("Restore your last queue?"))
                        .size(18.)
                        .strong(),
                );
                ui.label(
                    RichText::new(crate::i18n::trf!(
                        "{count} label(s) were still in the queue when you last closed the app.",
                        count = offer.len()
                    ))
                    .weak(),
                );
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    let _ = accent;
                    if crate::designer_ui::primary_button(
                        ui,
                        !self.busy,
                        "Restore",
                        crate::i18n::tr("Restore"),
                        Vec2::new(150., 44.),
                    )
                    .clicked()
                    {
                        self.restore_queue(offer);
                    }
                    if crate::designer_ui::icon_button_styled(
                        ui,
                        true,
                        "Delete",
                        crate::i18n::tr("Discard"),
                        false,
                        Vec2::new(120., 44.),
                    )
                    .clicked()
                    {
                        self.restore_offer = None;
                    }
                });
            });
        ui.add_space(16.);
    }
    fn section_title(ui: &mut egui::Ui, title: &str) {
        ui.label(RichText::new(crate::i18n::tr(title)).size(20.).strong());
        ui.add_space(8.);
    }
    /// The selected printer as a compact chip; clicking it opens Print Center.
    fn printer_chip(&mut self, ui: &mut egui::Ui) {
        let found = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer);
        let (text, hint, online) = match found {
            Some(p) => (
                p.name.chars().take(30).collect::<String>(),
                crate::i18n::tr(printing::thermal_hint(p)).to_string(),
                true,
            ),
            None => (
                crate::i18n::tr("No printer selected").to_owned(),
                crate::i18n::tr("No printer selected. Export is available without a printer.")
                    .to_owned(),
                false,
            ),
        };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text_width = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(text_width + 50., 36.), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
        let dark = ui.visuals().dark_mode;
        let hovered = response.hovered() || response.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            18.,
            if dark {
                Color32::from_rgb(34, 42, 45)
            } else {
                Color32::WHITE
            },
            Stroke::new(
                1.,
                if hovered {
                    Color32::from_rgb(36, 146, 126)
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke.color
                },
            ),
            StrokeKind::Inside,
        );
        ui.painter().circle_filled(
            Pos2::new(rect.left() + 20., rect.center().y),
            5.,
            if online {
                Color32::from_rgb(40, 150, 90)
            } else {
                ui.visuals().weak_text_color()
            },
        );
        ui.painter().text(
            Pos2::new(rect.left() + 34., rect.center().y),
            egui::Align2::LEFT_CENTER,
            &text,
            font,
            ui.visuals().text_color(),
        );
        let response =
            response.on_hover_text(format!("{}: {hint}", crate::i18n::tr("Printer status")));
        if response.clicked() {
            self.area = Area::PrintCenter;
        }
    }
    /// A large template button: an icon badge above the template's name.
    fn template_tile(ui: &mut egui::Ui, name: &str, size: Vec2) -> egui::Response {
        let shown = crate::i18n::tr(name);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shown));
        let dark = ui.visuals().dark_mode;
        let accent = Color32::from_rgb(36, 146, 126);
        let hovered = response.hovered() || response.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            14.,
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
        let badge = Rect::from_min_size(rect.min + Vec2::splat(14.), Vec2::splat(42.));
        ui.painter().rect_filled(
            badge,
            12.,
            accent.gamma_multiply(if dark { 0.25 } else { 0.10 }),
        );
        crate::designer_ui::paint_tool_icon(
            ui.painter(),
            badge.center(),
            accent,
            crate::designer_ui::template_icon(name),
        );
        ui.painter()
            .with_clip_rect(rect.shrink2(Vec2::new(6., 0.)))
            .text(
                Pos2::new(rect.left() + 16., rect.bottom() - 14.),
                egui::Align2::LEFT_BOTTOM,
                shown,
                egui::FontId::proportional(15.),
                ui.visuals().strong_text_color(),
            );
        response
    }
    /// One recently opened file: its name and folder, clickable across the whole row.
    fn recent_row(
        ui: &mut egui::Ui,
        name: &str,
        detail: &str,
        icon: &str,
        hover: &str,
        printed: bool,
        width: f32,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 54.), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let dark = ui.visuals().dark_mode;
        let accent = theme::accent(ui.visuals());
        let hovered = response.hovered() || response.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            12.,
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
        let badge = Rect::from_center_size(
            Pos2::new(rect.left() + 32., rect.center().y),
            Vec2::splat(36.),
        );
        ui.painter().rect_filled(
            badge,
            10.,
            accent.gamma_multiply(if dark { 0.25 } else { 0.10 }),
        );
        crate::designer_ui::paint_tool_icon(ui.painter(), badge.center(), accent, icon);
        // A pill at the right: Printed (with a check) or Not printed.
        let pill_text = crate::i18n::tr(if printed { "Printed" } else { "Not printed" });
        let pill_font = egui::FontId::proportional(12.);
        let pill_galley =
            ui.painter()
                .layout_no_wrap(pill_text.to_owned(), pill_font.clone(), Color32::WHITE);
        let pill_width = pill_galley.size().x + if printed { 36. } else { 22. };
        let pill = Rect::from_center_size(
            Pos2::new(rect.right() - 16. - pill_width / 2., rect.center().y),
            Vec2::new(pill_width, 24.),
        );
        let (pill_fill, pill_color) = if printed {
            (theme::ACCENT_LIGHT, Color32::WHITE)
        } else if dark {
            (Color32::from_rgb(52, 60, 64), ui.visuals().text_color())
        } else {
            (
                Color32::from_rgb(236, 239, 241),
                Color32::from_rgb(70, 78, 82),
            )
        };
        ui.painter().rect_filled(pill, 12., pill_fill);
        let mut label_x = pill.left() + 11.;
        if printed {
            let c = Pos2::new(pill.left() + 15., pill.center().y);
            let tick = Stroke::new(1.8, Color32::WHITE);
            ui.painter()
                .line_segment([c + Vec2::new(-4., 0.), c + Vec2::new(-1., 3.)], tick);
            ui.painter()
                .line_segment([c + Vec2::new(-1., 3.), c + Vec2::new(4.5, -3.5)], tick);
            label_x += 14.;
        }
        ui.painter().text(
            Pos2::new(label_x, pill.center().y),
            egui::Align2::LEFT_CENTER,
            pill_text,
            pill_font,
            pill_color,
        );
        let text_x = rect.left() + 64.;
        let max_width = (pill.left() - text_x - 12.).max(40.);
        let clip = ui.painter().with_clip_rect(Rect::from_min_max(
            Pos2::new(text_x, rect.top()),
            Pos2::new(text_x + max_width, rect.bottom()),
        ));
        clip.text(
            Pos2::new(text_x, rect.top() + 9.),
            egui::Align2::LEFT_TOP,
            name,
            egui::FontId::proportional(15.),
            ui.visuals().strong_text_color(),
        );
        clip.text(
            Pos2::new(text_x, rect.top() + 30.),
            egui::Align2::LEFT_TOP,
            detail,
            egui::FontId::proportional(12.),
            ui.visuals().weak_text_color(),
        );
        ui.add_space(2.);
        response.on_hover_text(hover)
    }
    fn select_default_media(&mut self) {
        let previous = (
            self.settings.media.clone(),
            self.settings.width_mm,
            self.settings.height_mm,
        );
        let Some(printer) = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer)
        else {
            return;
        };
        let media = printer.matching_media(self.settings.width_mm, self.settings.height_mm);
        if self.settings.media != media.as_deref().unwrap_or("") {
            self.settings.media = media.clone().unwrap_or_default();
        }
        if self.settings.media != "Custom"
            && let Ok((width, height)) = printer.selected_media_size(&self.settings)
        {
            self.settings.width_mm = width;
            self.settings.height_mm = height;
        }
        if previous
            != (
                self.settings.media.clone(),
                self.settings.width_mm,
                self.settings.height_mm,
            )
        {
            self.persist();
        }
    }
    fn print_readiness(&mut self, ui: &mut egui::Ui, imported_label: bool) {
        let printer = self
            .printers
            .iter()
            .find(|p| p.name == self.settings.printer);
        let state = if self.busy || (imported_label && self.dirty) {
            Some(("Preparing", "Wait for the current operation to finish."))
        } else if imported_label && self.page.is_none() {
            Some((
                "Add a label",
                "Import a PDF or image to start preparing a print.",
            ))
        } else if imported_label && self.output.as_ref().is_some_and(|o| o.clipped) {
            Some((
                "Adjust the layout",
                "The label would be clipped. Use Fit within paper or change the output dimensions.",
            ))
        } else if imported_label && !self.reviewed {
            Some((
                "Review the crop",
                "Check the original crop and barcode edges, then confirm the review in Extract.",
            ))
        } else if imported_label && self.output.is_none() {
            Some(("Preparing preview", "The label preview is being generated."))
        } else if printer.is_none() {
            Some((
                "Choose a printer",
                "Select an available printer before printing. You can still export a prepared label.",
            ))
        } else if printer.is_some_and(|p| {
            self.settings.media != "Custom" && !p.media.contains(&self.settings.media)
                || self.settings.media == "Custom" && !p.custom_media
        }) {
            Some((
                "Choose printer media",
                "Select a supported media size that matches the loaded labels.",
            ))
        } else {
            None
        };
        if let Some((title, text)) = state {
            crate::help::notice(ui, title, text, true);
        } else if let Some(p) = printer {
            if let Some(message) = p.media_mismatch(
                &self.settings.media,
                self.settings.width_mm,
                self.settings.height_mm,
            ) {
                crate::help::notice(ui, "Label size differs from printer media", &message, true);
                ui.label(RichText::new(crate::i18n::tr("If the loaded paper matches the printer media, match the output below. Otherwise select media that matches the label size you want.")).small().weak());
                if crate::designer_ui::icon_button(
                    ui,
                    "Ruler",
                    crate::i18n::tr("Match output to printer media"),
                )
                .on_hover_text(crate::i18n::tr(
                    "Update the output width and height to match the selected printer stock",
                ))
                .clicked()
                    && let Ok((width, height)) = p.selected_media_size(&self.settings)
                {
                    self.settings.width_mm = width;
                    self.settings.height_mm = height;
                    self.dirty = self.page.is_some();
                    self.persist();
                }
            } else {
                let verified = self.settings.media == "Custom"
                    || p.media_sizes.contains_key(&self.settings.media);
                let title = if imported_label && verified {
                    "Ready to submit"
                } else if verified {
                    "Printer configured"
                } else {
                    "Verify the loaded stock"
                };
                let text = if !verified {
                    "The driver does not report dimensions for this media. Check that the loaded labels match the output size."
                } else if imported_label {
                    "Crop reviewed and output prepared. Check the loaded stock before printing."
                } else {
                    "Media matches the output dimensions. Import or design a label to print."
                };
                crate::help::notice(ui, title, text, !verified);
            }
        }
    }
    fn print_center(&mut self, ui: &mut egui::Ui) {
        ui.heading(
            RichText::new(crate::i18n::tr("Print Center"))
                .size(26.)
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
        ui.label(
            RichText::new(crate::i18n::tr(
                "Set up your printer and check your next print run.",
            ))
            .weak(),
        );
        ui.add_space(8.);
        let old = self.settings.clone();
        self.stock_quick_switch(ui, "center-stock");
        ui.add_space(4.);
        theme::tabs(
            ui,
            &mut self.print_tab,
            &[
                (PrintTab::Printer, "Printer", "Print device"),
                (PrintTab::Stock, "Label stock", "Profile"),
                (PrintTab::History, "Recent prints", "Status"),
            ],
        );
        ui.add_space(8.);
        match self.print_tab {
            PrintTab::Printer => {
                self.stock_setup(ui);
                ui.add_space(12.);
                if ui.available_width() >= 900. {
                    ui.columns(2, |columns| {
                        self.print_settings(&mut columns[0]);
                        self.print_overview(&mut columns[1]);
                    });
                } else {
                    self.print_settings(ui);
                    ui.add_space(12.);
                    self.print_overview(ui);
                }
            }
            PrintTab::Stock => self.stock_profiles(ui),
            PrintTab::History => {
                self.refresh_history();
                if self.history.is_empty() {
                    ui.label(crate::i18n::tr(
                        "Labels you print are listed here, so you can open or reprint them.",
                    ));
                }
                self.recent_prints(ui);
            }
        }
        if serde_json::to_string(&old).ok() != serde_json::to_string(&self.settings).ok() {
            self.persist();
        }
    }
    /// Reload the history file when another print (including a Designer print) changed it.
    fn refresh_history(&mut self) {
        if self.capture.is_some() {
            return;
        }
        let stamp = crate::history::history_path()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        if stamp != self.history_stamp || (stamp.is_none() && !self.history.is_empty()) {
            self.history_stamp = stamp;
            self.history = crate::history::load();
        }
    }
    /// Open a past label for review. Nothing is printed until the user presses Print.
    fn reopen(&mut self, entry: &crate::history::Entry) {
        use crate::history::Kind;
        match (entry.kind, &entry.design, &entry.source) {
            (Kind::Design, Some(doc), _) => {
                self.area = Area::Designer;
                self.designer.request_copy(doc.clone());
            }
            (Kind::Design, None, Some(path)) if path.is_file() => {
                self.area = Area::Designer;
                self.designer.request_open(path.clone());
            }
            (Kind::Import, _, Some(path)) if path.is_file() => {
                self.area = Area::Import;
                self.append_files(vec![path.clone()]);
            }
            _ => {
                self.status = crate::i18n::tr(
                    "That label is no longer available. Add the file again with Add labels…",
                )
                .into();
                self.error = true;
            }
        }
    }
    fn recent_prints(&mut self, ui: &mut egui::Ui) {
        self.refresh_history();
        if self.history.is_empty() {
            return;
        }
        ui.add_space(12.);
        let mut open = None;
        let mut clear = false;
        let mut reprint = None;
        Self::section_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            Self::center_heading(ui, crate::i18n::tr("Recent prints"), "Status");
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Open a past label to review it. Nothing prints until you press Print.",
                ))
                .small()
                .weak(),
            );
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.history_query)
                        .hint_text(crate::i18n::tr("Search")),
                )
                .text_menu(&mut self.history_query)
                .accessible_name(crate::i18n::tr("Recent prints"));
                if !self.history_query.is_empty()
                    && crate::designer_ui::icon_button(ui, "Clear", crate::i18n::tr("Clear"))
                        .clicked()
                {
                    self.history_query.clear();
                }
            });
            let query = self.history_query.to_lowercase();
            let filtered: Vec<_> = self
                .history
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    entry.title.to_lowercase().contains(&query)
                        || entry.printer.to_lowercase().contains(&query)
                })
                .collect();
            if filtered.is_empty() {
                ui.label(crate::i18n::tr("No matches"));
            }
            for (index, entry) in filtered {
                ui.horizontal_wrapped(|ui| {
                    if crate::designer_ui::icon_button(ui, "Import label", crate::i18n::tr("Open"))
                        .on_hover_text(crate::i18n::tr("Open this label for review"))
                        .clicked()
                    {
                        open = Some(index);
                    }
                    if crate::designer_ui::icon_button_enabled(
                        ui,
                        !self.busy && entry.settings.is_some(),
                        "Print device",
                        crate::i18n::tr("Reprint…"),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Review and reprint with the recorded settings",
                    ))
                    .clicked()
                    {
                        reprint = Some(index);
                    }
                    ui.label(RichText::new(&entry.title).strong());
                    if let Some(settings) = &entry.settings {
                        ui.label(format!(
                            "{:.1} × {:.1} mm · {} DPI · {}",
                            settings.width_mm, settings.height_mm, settings.dpi, settings.media
                        ));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{} · {} × {}",
                            entry.time, entry.printer, entry.copies
                        ))
                        .small()
                        .weak(),
                    );
                });
            }
            if crate::designer_ui::icon_button(ui, "Delete", crate::i18n::tr("Clear history"))
                .clicked()
            {
                clear = true;
            }
        });
        if let Some(index) = reprint {
            self.reprint_entry = Some(self.history[index].clone());
        }
        if clear {
            crate::history::clear();
            self.history.clear();
            self.history_stamp = None;
        } else if let Some(index) = open {
            let entry = self.history[index].clone();
            self.reopen(&entry);
        }
    }
    fn center_heading(ui: &mut egui::Ui, title: &str, icon: &str) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.), Sense::hover());
            let accent = theme::accent(ui.visuals());
            crate::designer_ui::paint_tool_icon_scaled(
                ui.painter(),
                rect.center(),
                accent,
                icon,
                0.85,
            );
            ui.label(
                RichText::new(title)
                    .size(17.)
                    .strong()
                    .color(ui.visuals().strong_text_color()),
            );
        });
        ui.add_space(4.);
    }
    fn print_settings(&mut self, ui: &mut egui::Ui) {
        Self::section_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            Self::center_heading(ui, crate::i18n::tr("Printer & media"), "Print device");
            ui.label(crate::i18n::tr("Printer queue"));
            self.printer_picker(ui, "center-printer");
            if let Some(p) = self.selected_printer().cloned() {
                self.media_picker(ui, "center-media");
                ui.label(RichText::new(crate::i18n::tr("Choose the paper or labels loaded in the printer. Custom uses the output dimensions.")).small().weak());
                if !p.resolutions.is_empty() {
                    ui.collapsing(crate::i18n::tr("Advanced driver resolution"), |ui| {
                    ui.label(crate::i18n::tr("Printer resolution"));
                    egui::ComboBox::from_id_salt("center-resolution")
                        .selected_text(if self.settings.resolution.is_empty() {
                            crate::i18n::tr("Driver default")
                        } else {
                            &self.settings.resolution
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.settings.resolution,
                                String::new(),
                                crate::i18n::tr("Driver default"),
                            );
                            for r in &p.resolutions {
                                ui.selectable_value(&mut self.settings.resolution, r.clone(), r);
                            }
                        });
                    });
                }
            }
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Output settings")).strong());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Copies"));
                ui.add(egui::DragValue::new(&mut self.settings.copies).range(1..=999));
                ui.label(crate::i18n::tr("Rendering DPI")).on_hover_text(crate::help::explanation("DPI"));
                egui::ComboBox::from_id_salt("center-dpi")
                    .selected_text(self.settings.dpi.to_string())
                    .show_ui(ui, |ui| {
                        for dpi in [203, 300, 600] {
                            ui.selectable_value(&mut self.settings.dpi, dpi, dpi.to_string());
                        }
                    });
            });
            ui.label(crate::i18n::tr("Output label size"));
            self.paper_size_picker(ui, "center-label-size");
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Width"));
                ui.add(
                    egui::DragValue::new(&mut self.settings.width_mm)
                        .range(1.0..=2000.0)
                        .suffix(" mm"),
                );
                ui.label(crate::i18n::tr("Height"));
                ui.add(
                    egui::DragValue::new(&mut self.settings.height_mm)
                        .range(1.0..=2000.0)
                        .suffix(" mm"),
                );
            });
            if crate::designer_ui::icon_action(ui, "Rotate stock", "Swap portrait / landscape", "Swap label width and height", true, false).clicked() {
                std::mem::swap(&mut self.settings.width_mm, &mut self.settings.height_mm);
            }
            ui.label(RichText::new(crate::i18n::tr("These dimensions control the output and stock preview. Match them to the printer media size above.")).small().weak());
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Alignment")).strong());
            ui.label(RichText::new(crate::i18n::tr("Settings above are remembered for each printer. Use the offset if labels print slightly off-center.")).small().weak());
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Horizontal"));
                ui.add(
                    egui::DragValue::new(&mut self.settings.offset_x_mm)
                        .range(-crate::settings::MAX_OFFSET_MM..=crate::settings::MAX_OFFSET_MM)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .accessible_name(crate::i18n::tr("Horizontal print offset in millimeters"));
                ui.label(crate::i18n::tr("Vertical"));
                ui.add(
                    egui::DragValue::new(&mut self.settings.offset_y_mm)
                        .range(-crate::settings::MAX_OFFSET_MM..=crate::settings::MAX_OFFSET_MM)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .accessible_name(crate::i18n::tr("Vertical print offset in millimeters"));
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Safe margin"));
                ui.add(
                    egui::DragValue::new(&mut self.settings.safe_margin_mm)
                        .range(0.0..=crate::settings::MAX_SAFE_MARGIN_MM)
                        .speed(0.1)
                        .suffix(" mm"),
                )
                .accessible_name(crate::i18n::tr("Safe margin in millimeters"));
            });
            ui.label(RichText::new(crate::i18n::tr("Keeps designs this far from the label's edge. Use it when your printer cuts off the edges but its driver reports no unprintable border. It is remembered for each printer.")).small().weak());
            ui.horizontal(|ui| {
                if crate::designer_ui::icon_button_enabled(ui, !self.busy && !self.settings.printer.is_empty(), "Print device", crate::i18n::tr("Print alignment test"))
                    .on_hover_text(crate::i18n::tr("Prints a ruler label with a 1 mm border so you can measure the offset"))
                    .clicked()
                {
                    self.print_alignment_test();
                }
                if crate::designer_ui::icon_button_enabled(ui, self.settings.offset_x_mm != 0. || self.settings.offset_y_mm != 0., "Restore", crate::i18n::tr("Reset offset"))
                    .clicked()
                {
                    self.settings.offset_x_mm = 0.;
                    self.settings.offset_y_mm = 0.;
                }
            });
        });
    }
    fn print_overview(&mut self, ui: &mut egui::Ui) {
        Self::section_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            Self::center_heading(ui, crate::i18n::tr("Label stock"), "Blank custom");
            ui.horizontal(|ui| {
                let (area, _) = ui.allocate_exact_size(Vec2::new(112., 138.), Sense::hover());
                let size = Vec2::new(
                    self.settings.width_mm.max(1.),
                    self.settings.height_mm.max(1.),
                );
                let scale = (88. / size.x).min(114. / size.y);
                let paper = Rect::from_center_size(area.center(), size * scale);
                ui.painter().rect_filled(paper, 4., Color32::WHITE);
                ui.painter().rect_stroke(
                    paper,
                    4.,
                    Stroke::new(1.5, Color32::from_rgb(128, 151, 145)),
                    StrokeKind::Inside,
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} × {} mm",
                            self.settings.width_mm, self.settings.height_mm
                        ))
                        .size(21.)
                        .strong(),
                    );
                    ui.label(format!(
                        "{} DPI · {}",
                        self.settings.dpi,
                        if self.settings.copies == 1 {
                            crate::i18n::tr("1 copy").to_string()
                        } else {
                            crate::i18n::tr("{count} copies")
                                .replace("{count}", &self.settings.copies.to_string())
                        }
                    ));
                    ui.label(
                        RichText::new(crate::i18n::tr("Output label proportions"))
                            .small()
                            .weak(),
                    );
                    ui.label(
                        crate::i18n::tr("Printer media: {media}").replace(
                            "{media}",
                            &match self.settings.media.as_str() {
                                "" => crate::i18n::tr("Not selected").to_string(),
                                "Custom" => crate::i18n::tr("Custom — matches output").to_string(),
                                media => self
                                    .printers
                                    .iter()
                                    .find(|p| p.name == self.settings.printer)
                                    .map(|p| p.media_label(media))
                                    .unwrap_or_else(|| media.into()),
                            },
                        ),
                    );
                });
            });
        });
        ui.add_space(12.);
        Self::section_frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            Self::center_heading(ui, crate::i18n::tr("Queue & diagnostics"), "Choose a label template");
            ui.horizontal(|ui| { ui.label(crate::i18n::tr(printing::platform_message("Printing service: CUPS", "Printing service: Windows"))); crate::help::hint(ui, crate::help::PRINT_SERVICE); });
            self.print_readiness(ui, false);
            ui.add_space(6.);
            ui.label(crate::i18n::tr("{count} imported labels queued").replace("{count}", &self.queue.len().to_string()));
            if crate::designer_ui::icon_action(ui, "Import label", "Open import queue", "Open imported labels for review", true, false).clicked() {
                self.area = Area::Import;
            }
            if crate::designer_ui::icon_action(ui, "Status", printing::platform_message("Check CUPS job status", crate::i18n::tr("Check Windows print queue status")), "Check jobs submitted to the selected printer", !self.settings.printer.is_empty() && !self.busy, false).clicked() {
                let p = self.settings.printer.clone();
                if !p.is_empty() {
                    self.task(printing::platform_message(crate::i18n::tr("Checking CUPS queue…"), crate::i18n::tr("Checking Windows print queue…")), move || {
                        Ok(Message::Done(printing::job_status(&p)?))
                    });
                }
            }
            ui.label(RichText::new(crate::i18n::tr(printing::platform_message("A successful submission means CUPS accepted the job; check physical output and barcode readability.", crate::i18n::tr("Windows accepted the job. Check the printed label and scan its barcode.")))).small().weak());

        });
    }
    /// A large action card. The whole card is one button, with a big call-to-action at the bottom.
    fn home_card(
        ui: &mut egui::Ui,
        title: &str,
        subtitle: &str,
        description: &str,
        action: &str,
        icon: &str,
    ) -> egui::Response {
        // One accent for every main action: the app's teal, dark enough for white text.
        let fill = theme::ACCENT_LIGHT;
        let accent = theme::accent(ui.visuals());
        let (title, subtitle, description, action) = (
            crate::i18n::tr(title),
            crate::i18n::tr(subtitle),
            crate::i18n::tr(description),
            crate::i18n::tr(action),
        );
        let dark = ui.visuals().dark_mode;
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 300.), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, action));
        let hovered = response.hovered() || response.has_focus();
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.painter().rect(
            rect,
            22.,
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
        let inner = rect.shrink(26.);
        let badge = Rect::from_min_size(inner.min, Vec2::splat(64.));
        ui.painter().rect_filled(
            badge,
            18.,
            accent.gamma_multiply(if dark { 0.25 } else { 0.12 }),
        );
        crate::designer_ui::paint_tool_icon(ui.painter(), badge.center(), accent, icon);
        let text_color = ui.visuals().strong_text_color();
        let weak_color = ui.visuals().weak_text_color();
        let title_rect = ui.painter().text(
            Pos2::new(inner.left(), badge.bottom() + 16.),
            egui::Align2::LEFT_TOP,
            title,
            egui::FontId::proportional(28.),
            text_color,
        );
        let subtitle_rect = ui.painter().text(
            Pos2::new(inner.left(), title_rect.bottom() + 4.),
            egui::Align2::LEFT_TOP,
            subtitle,
            egui::FontId::proportional(16.),
            text_color,
        );
        let galley = ui.painter().layout(
            description.to_owned(),
            egui::FontId::proportional(14.),
            ui.visuals().weak_text_color(),
            inner.width(),
        );
        ui.painter().galley(
            Pos2::new(inner.left(), subtitle_rect.bottom() + 8.),
            galley,
            weak_color,
        );
        // The big button.
        let button = Rect::from_min_max(
            Pos2::new(inner.left(), inner.bottom() - 60.),
            inner.right_bottom(),
        );
        ui.painter().rect_filled(
            button,
            14.,
            if hovered {
                fill.lerp_to_gamma(Color32::BLACK, 0.12)
            } else {
                fill
            },
        );
        ui.painter().text(
            button.center(),
            egui::Align2::CENTER_CENTER,
            action,
            egui::FontId::proportional(19.),
            Color32::WHITE,
        );
        let tip = Pos2::new(button.right() - 26., button.center().y);
        let chevron = Stroke::new(2.4, Color32::WHITE);
        ui.painter()
            .line_segment([tip + Vec2::new(-5., -7.), tip], chevron);
        ui.painter()
            .line_segment([tip + Vec2::new(-5., 7.), tip], chevron);
        response
    }
    fn section_frame(ui: &egui::Ui) -> egui::Frame {
        theme::card(ui)
    }
    fn import_step_heading(ui: &mut egui::Ui, title: &str, icon: &str) {
        let accent = theme::accent(ui.visuals());
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.), Sense::hover());
            crate::designer_ui::paint_tool_icon(ui.painter(), rect.center(), accent, icon);
            ui.label(
                RichText::new(crate::i18n::tr(title))
                    .size(15.)
                    .strong()
                    .color(accent),
            );
        });
    }
    /// The header of one Import & Convert step: its number, name and a one-line summary.
    /// Clicking it opens that step and closes the others. Returns whether it is open.
    fn import_step_open(
        &mut self,
        ui: &mut egui::Ui,
        step: u8,
        title: &str,
        icon: &str,
        summary: &str,
    ) -> bool {
        let open = self.import_step == step;
        let accent = theme::accent(ui.visuals());
        let title = crate::i18n::tr(title);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                open,
                format!("{title} · {summary}"),
            )
        });
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let painter = ui.painter();
        crate::designer_ui::paint_tool_icon(
            painter,
            Pos2::new(rect.left() + 12., rect.center().y),
            accent,
            icon,
        );
        painter.text(
            Pos2::new(rect.left() + 30., rect.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(15.),
            accent,
        );
        // The chevron points down when the step is open.
        let tip = Pos2::new(rect.right() - 8., rect.center().y);
        let chevron = Stroke::new(1.8, ui.visuals().text_color());
        let points = if open {
            [
                tip + Vec2::new(-9., -3.),
                tip + Vec2::new(-4.5, 2.),
                tip + Vec2::new(0., -3.),
            ]
        } else {
            [
                tip + Vec2::new(-6., -5.),
                tip + Vec2::new(-1.5, 0.),
                tip + Vec2::new(-6., 5.),
            ]
        };
        painter.line(points.to_vec(), chevron);
        if !open {
            let title_width = painter
                .layout_no_wrap(title.to_owned(), egui::FontId::proportional(15.), accent)
                .size()
                .x;
            let room = rect.width() - title_width - 30. - 30.;
            let galley = painter.layout(
                summary.to_owned(),
                egui::TextStyle::Small.resolve(ui.style()),
                ui.visuals().weak_text_color(),
                room.max(20.),
            );
            if galley.rows.len() == 1 {
                painter.galley(
                    Pos2::new(
                        rect.right() - 22. - galley.size().x,
                        rect.center().y - galley.size().y / 2.,
                    ),
                    galley,
                    ui.visuals().weak_text_color(),
                );
            }
        }
        crate::designer_ui::focus_ring(ui, &response);
        if response.clicked() {
            self.import_step = if open { 0 } else { step };
        }
        self.import_step == step
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.heading(
            RichText::new(crate::i18n::tr("Prepare your label"))
                .size(22.)
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
        ui.add_space(6.);
        if crate::designer_ui::icon_action(
            ui,
            "Import label",
            "Add labels…",
            "Import PDF or image labels (Ctrl+O)",
            !self.busy,
            false,
        )
        .clicked()
        {
            self.open();
        }
        if let Some(offer) = self.restore_offer.clone() {
            crate::help::notice(
                ui,
                "Restore your last queue?",
                &crate::i18n::trf!(
                    "{count} label(s) were still in the queue when you last closed the app.",
                    count = offer.len()
                ),
                false,
            );
            ui.horizontal(|ui| {
                if crate::designer_ui::icon_button_enabled(
                    ui,
                    !self.busy,
                    "Restore",
                    crate::i18n::tr("Restore"),
                )
                .clicked()
                {
                    self.restore_queue(offer);
                }
                if crate::designer_ui::icon_button(ui, "Delete", crate::i18n::tr("Discard"))
                    .clicked()
                {
                    self.restore_offer = None;
                }
            });
        }
        theme::tabs(
            ui,
            &mut self.import_tab,
            &[
                (ImportTab::Label, "Label", "Import label"),
                (ImportTab::Automation, "Automation", "Refresh"),
            ],
        );
        self.watch_status(ui);
        if self.import_tab == ImportTab::Automation {
            self.watch_controls(ui);
            return;
        }
        if !self.queue.is_empty() {
            ui.add_space(8.);
            ui.label(
                RichText::new(
                    crate::i18n::tr("Print queue · {count} labels")
                        .replace("{count}", &self.queue.len().to_string()),
                )
                .strong(),
            );
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        crate::i18n::tr("Label {n} of {total}")
                            .replace(
                                "{n}",
                                &self
                                    .loading_selection
                                    .or(self.selected)
                                    .map_or(0, |i| i + 1)
                                    .to_string(),
                            )
                            .replace("{total}", &self.queue.len().to_string()),
                    )
                    .strong(),
                );
                if crate::designer_ui::icon_action(
                    ui,
                    "Previous",
                    "",
                    "View the previous label (Alt+Left)",
                    !self.busy && self.selected.is_some_and(|i| i > 0),
                    false,
                )
                .clicked()
                {
                    self.select(self.selected.unwrap() - 1);
                }
                if crate::designer_ui::icon_action(
                    ui,
                    "Next",
                    "",
                    "View the next label (Alt+Right)",
                    !self.busy && self.selected.is_some_and(|i| i + 1 < self.queue.len()),
                    false,
                )
                .clicked()
                {
                    self.select(self.selected.unwrap() + 1);
                }
            });
            let mut action = None;
            if self.queue.len() > 1 {
                egui::ScrollArea::horizontal()
                    .id_salt("queue-thumbnails")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let size = Vec2::new(44., 62.);
                            for (i, item) in self.queue.iter().enumerate() {
                                let selected = self.selected == Some(i);
                                let name =
                                    item.path.file_name().unwrap_or_default().to_string_lossy();
                                let button = match &item.thumb {
                                    Some(thumb) => egui::Button::image(
                                        egui::Image::new(thumb).fit_to_exact_size(size),
                                    ),
                                    None => egui::Button::new((i + 1).to_string()).min_size(size),
                                };
                                let response = ui
                                    .add_enabled(!self.busy, button.selected(selected))
                                    .on_hover_text(format!("{} · {name}", i + 1));
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        crate::i18n::trf!(
                                            "Label {value} of {count}: {name}",
                                            value = i + 1,
                                            count = self.queue.len(),
                                            name = name
                                        ),
                                    )
                                });
                                if response.clicked() {
                                    action = Some(i);
                                }
                            }
                        });
                    });
            }
            egui::CollapsingHeader::new(crate::i18n::tr("Queued labels"))
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("import-queue-list")
                        .max_height(150.)
                        .show(ui, |ui| {
                            for (i, item) in self.queue.iter().enumerate() {
                                let name =
                                    item.path.file_name().unwrap_or_default().to_string_lossy();
                                let label = format!(
                                    "{}  {} · page {}  {}",
                                    i + 1,
                                    name,
                                    item.page + 1,
                                    if item.reviewed {
                                        crate::i18n::tr("Ready")
                                    } else {
                                        crate::i18n::tr("Review")
                                    }
                                );
                                if ui
                                    .selectable_label(self.selected == Some(i), label)
                                    .clicked()
                                {
                                    action = Some(i);
                                }
                            }
                        });
                });
            if let Some(i) = action {
                self.select(i);
            }
            ui.horizontal(|ui| {
                if crate::designer_ui::icon_action(
                    ui,
                    "Move up",
                    "",
                    "Move label earlier in the print queue",
                    !self.busy && self.selected.is_some_and(|i| i > 0),
                    false,
                )
                .clicked()
                {
                    self.save_selection();
                    let i = self.selected.unwrap();
                    self.queue.swap(i, i - 1);
                    self.selected = Some(i - 1);
                }
                if crate::designer_ui::icon_action(
                    ui,
                    "Move down",
                    "",
                    "Move label later in the print queue",
                    !self.busy && self.selected.is_some_and(|i| i + 1 < self.queue.len()),
                    false,
                )
                .clicked()
                {
                    self.save_selection();
                    let i = self.selected.unwrap();
                    self.queue.swap(i, i + 1);
                    self.selected = Some(i + 1);
                }
                if crate::designer_ui::icon_action(
                    ui,
                    "Delete",
                    "",
                    "Remove this label from the import queue",
                    !self.busy && self.selected.is_some(),
                    false,
                )
                .clicked()
                {
                    let next = self.selected.unwrap().min(self.queue.len() - 1);
                    self.queue.remove(self.selected.unwrap());
                    self.selected = None;
                    self.page = None;
                    self.output = None;
                    self.original_texture = None;
                    self.output_texture = None;
                    if !self.queue.is_empty() {
                        self.select(next.min(self.queue.len() - 1));
                    }
                }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Print all options"))
                .id_salt("import-print-all-options")
                .show(ui, |ui| {
                    if ui
                        .checkbox(
                            &mut self.settings.trust_auto_crop,
                            crate::i18n::tr("Skip review for automatic crops"),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Labels added from now on count as reviewed, so Print all does not wait for you to check each crop. Turn this on only for labels whose layout you trust.",
                        ))
                        .changed()
                    {
                        self.persist();
                    }
                    if ui
                        .checkbox(
                            &mut self.settings.keep_going,
                            crate::i18n::tr("Keep going if a label fails"),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Print all skips a label that fails and continues with the rest. Failed labels stay in the queue.",
                        ))
                        .changed()
                    {
                        self.persist();
                    }
                });
            if crate::designer_ui::icon_button_styled(
                ui,
                !self.busy && !self.settings.printer.is_empty() && !self.settings.media.is_empty(),
                "Print device",
                &crate::i18n::tr("Print all {count} labels in order")
                    .replace("{count}", &self.queue.len().to_string()),
                false,
                Vec2::new(ui.available_width(), 38.),
            )
            .clicked()
            {
                self.print_all();
            }
        }
        if !self.settings.recent.is_empty() {
            let mut chosen = None;
            egui::ComboBox::from_id_salt("recent")
                .selected_text(crate::i18n::tr("Recently opened"))
                .width(ui.available_width() - 12.)
                .show_ui(ui, |ui| {
                    for path in &self.settings.recent {
                        if ui
                            .selectable_label(
                                false,
                                path.file_name().unwrap_or_default().to_string_lossy(),
                            )
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            chosen = Some(path.clone());
                        }
                    }
                });
            if !self.busy
                && let Some(p) = chosen
            {
                self.append_files(vec![p]);
            }
        }
        ui.separator();
        ui.add_enabled_ui(!self.busy,|ui| {
            if let Some(page)=self.page.clone(){
                ui.label(RichText::new(page.path.file_name().unwrap_or_default().to_string_lossy()).strong());
                ui.label(RichText::new(format!("{:.1} × {:.1} mm · {} × {} px",page.width_mm,page.height_mm,page.image.width(),page.image.height())).small().weak());
                if page.count>1 {let mut index=page.index+1;ui.horizontal(|ui|{ui.label(crate::i18n::tr("Page"));if ui.add(egui::DragValue::new(&mut index).range(1..=page.count)).changed() && let Some(i)=self.queue.iter().position(|q|q.path==page.path&&q.page==index-1){self.select(i);}ui.label(crate::i18n::tr("of {total}").replace("{total}",&page.count.to_string()));});}
            }else{ui.label(crate::i18n::tr("Drop a downloaded label anywhere."));ui.label(RichText::new("PDF · PNG · JPEG · TIFF · BMP · WebP").small().weak()).on_hover_text(crate::help::tooltip("PDF · PNG · JPEG · TIFF · BMP · WebP"));}
            ui.add_space(12.);
            Self::section_frame(ui).show(ui, |ui| { ui.set_width(ui.available_width());
            let summary = format!(
                "{} · {}",
                crate::i18n::tr(match self.settings.mode {
                    Mode::Automatic => "Automatic",
                    Mode::Manual => "Manual",
                    Mode::FullPage => "Full page",
                }),
                crate::i18n::tr(if self.reviewed { "Reviewed" } else { "Review" })
            );
            if !self.import_step_open(ui, 1, "01  EXTRACT", "Crop label", &summary) { return; }
            let old_mode=self.settings.mode;
            ui.horizontal_wrapped(|ui|{for (mode, icon, label, tip) in [
                (Mode::Automatic, "Auto extract", "Automatic", "Automatically detect the label region"),
                (Mode::Manual, "Crop label", "Manual", "Manually adjust the crop on the original document"),
                (Mode::FullPage, "Blank custom", "Full page", "Use the entire page without cropping"),
            ] { if crate::designer_ui::icon_action(ui, icon, label, tip, true, self.settings.mode == mode).clicked() { self.settings.mode = mode; } }});
            if self.settings.mode!=old_mode {self.assisted_crop=None;self.dirty=true;self.drag=None;self.zoom=1.;match self.settings.mode {Mode::Automatic=>{self.original=false;if let Some(d)=&self.detection {self.crop=d.proposed;self.reviewed = !d.needs_review;}},Mode::Manual=>{self.original=true;self.reviewed=false;},Mode::FullPage=>{self.original=false;self.reviewed=true;}}}
            if self.settings.mode==Mode::Automatic && let Some(d)=self.detection.clone(){ui.label(RichText::new(d.message).small());if !d.candidates.is_empty(){ui.horizontal_wrapped(|ui|{for (i,c) in d.candidates.iter().enumerate(){if ui.selectable_label(self.crop==*c,crate::i18n::trf!("Region {value}", value = i+1)).clicked(){self.assisted_crop=None;self.crop = *c;self.dirty=true;self.original=true;self.reviewed=false;}}});}}
            if self.settings.mode==Mode::Automatic && let Some(d)=self.detection.clone() && d.candidates.len()>1 && d.proposed==Crop::FULL
                && crate::designer_ui::icon_button(ui, "Import label", &crate::i18n::trf!("Queue all {count} detected regions", count = d.candidates.len())).clicked()
                && let (Some(i),Some(page))=(self.selected,self.page.as_ref()) {
                        let items=d.candidates.into_iter().map(|crop|QueueItem{thumb:None,path:page.path.clone(),page:page.index,crop,reviewed:false,mode:Mode::Automatic}).collect::<Vec<_>>();
                        self.assisted_crop=None;
                        self.queue.splice(i..=i,items);
                        self.crop=self.queue[i].crop;
                        self.reviewed=false;
                        self.original=true;
                        self.dirty=true;
                        self.status=crate::i18n::tr("Review each detected region before printing all").into();
            }
            self.assist_crop_controls(ui);
            if self.settings.mode==Mode::Manual {self.straighten_controls(ui);ui.label(RichText::new(crate::i18n::tr("Drag to draw. Drag inside to move; drag a corner to resize. Crop coordinates refer to the original page.")).small());}
            if self.page.is_some()&&self.settings.mode!=Mode::FullPage {
                if crate::designer_ui::icon_action(ui, "Fit preview", "Reset to entire page", "Reset the crop to use the entire original page", true, false).clicked(){self.assisted_crop=None;self.crop=Crop::turned(self.crop.angle);self.dirty=true;self.reviewed=false;}
                ui.checkbox(&mut self.reviewed,crate::i18n::tr("I checked the crop and barcode edges"));
            }
            });
            ui.add_space(10.);
            Self::section_frame(ui).show(ui, |ui| { ui.set_width(ui.available_width());
            let summary = format!("{:.1} × {:.1} mm", self.settings.width_mm, self.settings.height_mm);
            if !self.import_step_open(ui, 2, "02  PAPER & LAYOUT", "Choose a label template", &summary) { return; }
            let before=serde_json::to_string(&self.settings).unwrap_or_default();
            self.paper_size_picker(ui, "paper");
            ui.horizontal(|ui|{ui.label(crate::i18n::tr("W"));ui.add(egui::DragValue::new(&mut self.settings.width_mm).range(10.0..=500.0).speed(0.1).suffix(" mm"));ui.label(crate::i18n::tr("H"));ui.add(egui::DragValue::new(&mut self.settings.height_mm).range(10.0..=500.0).speed(0.1).suffix(" mm"));});
            if crate::designer_ui::icon_action(ui, "Rotate stock", "Swap portrait / landscape", "Swap label width and height", true, false).clicked(){std::mem::swap(&mut self.settings.width_mm,&mut self.settings.height_mm);}
            egui::CollapsingHeader::new(crate::i18n::tr("Advanced layout & resolution")).show(ui, |ui| {
            ui.horizontal(|ui|{ui.label(crate::i18n::tr("Rotate"));egui::ComboBox::from_id_salt("rotation").selected_text(format!("{}°",self.settings.rotation)).show_ui(ui,|ui|{for r in [0,90,180,270]{ui.selectable_value(&mut self.settings.rotation,r,format!("{r}°"));}});ui.label(crate::i18n::tr("Rendering DPI")).on_hover_text(crate::help::explanation("DPI"));egui::ComboBox::from_id_salt("dpi").selected_text(self.settings.dpi.to_string()).width(60.).show_ui(ui,|ui|{for dpi in [203,300,600]{ui.selectable_value(&mut self.settings.dpi,dpi,dpi.to_string());}});});
            egui::ComboBox::from_id_salt("scale").selected_text(crate::i18n::tr(match self.settings.scale {Scale::Fit=>"Fit within paper",Scale::Actual=>"Actual size",Scale::Custom=>"Custom scale"})).show_ui(ui,|ui|{ui.selectable_value(&mut self.settings.scale,Scale::Fit,crate::i18n::tr("Fit within paper"));ui.selectable_value(&mut self.settings.scale,Scale::Actual,crate::i18n::tr("Actual size"));ui.selectable_value(&mut self.settings.scale,Scale::Custom,crate::i18n::tr("Custom scale"));});
            if self.settings.scale==Scale::Custom {ui.add(egui::Slider::new(&mut self.settings.scale_percent,10.0..=400.0).suffix("%"));}
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Margins & image enhancement")).show(ui,|ui|{
                ui.add(egui::DragValue::new(&mut self.settings.margin_mm).range(0.0..=20.0).speed(0.1).prefix("Margin ").suffix(" mm"));
                ui.checkbox(&mut self.settings.enhance,crate::i18n::tr("Black-and-white threshold (advanced)"));ui.label(RichText::new(crate::i18n::tr("Default processing preserves tones. Thresholding can damage fine barcode detail.")).small());
            });
            if before!=serde_json::to_string(&self.settings).unwrap_or_default(){self.dirty=true;}
            });
            ui.add_space(10.);
            Self::section_frame(ui).show(ui, |ui| { ui.set_width(ui.available_width());
            let summary = if self.settings.printer.is_empty() {
                crate::i18n::tr("No printer").to_owned()
            } else {
                self.settings.printer.clone()
            };
            if !self.import_step_open(ui, 3, "03  PRINT & EXPORT", "Print device", &summary) { return; }
            ui.horizontal(|ui| { ui.label(crate::i18n::tr(printing::platform_message("Printing service: CUPS", "Printing service: Windows"))); crate::help::hint(ui, crate::help::PRINT_SERVICE); });
            self.stock_quick_switch(ui, "import-stock");
            self.printer_picker(ui, "printer");
            if let Some(p)=self.selected_printer().cloned(){
                self.media_picker(ui, "media");
                if !p.resolutions.is_empty(){ui.collapsing(crate::i18n::tr("Advanced driver resolution"), |ui| {egui::ComboBox::from_id_salt("resolution").selected_text(if self.settings.resolution.is_empty(){"Driver default resolution"}else{&self.settings.resolution}).show_ui(ui,|ui|{ui.selectable_value(&mut self.settings.resolution,String::new(),crate::i18n::tr("Driver default resolution"));for r in &p.resolutions{ui.selectable_value(&mut self.settings.resolution,r.clone(),r);}});});}
            }
            ui.horizontal(|ui|{ui.label(crate::i18n::tr("Copies"));ui.add(egui::DragValue::new(&mut self.settings.copies).range(1..=999));if crate::designer_ui::icon_action(ui, "Refresh", "", printing::platform_message("Refresh available CUPS printers", crate::i18n::tr("Refresh available Windows printers")), !self.busy, false).clicked(){self.refresh_printers();}});
            self.print_readiness(ui, true);
            if !self.settings.printer.is_empty() {
                ui.label(
                    RichText::new(crate::i18n::trf!("{value}: {copies} × {width_mm} × {height_mm} mm · {printer} · {dpi} dpi", value = crate::i18n::tr("Will print"), copies = self.settings.copies, width_mm = format!("{:.1}", self.settings.width_mm), height_mm = format!("{:.1}", self.settings.height_mm), printer = self.settings.printer, dpi = self.settings.dpi))
                    .small()
                    .weak(),
                );
            }
            let can_print = self.ready() && !self.settings.printer.is_empty() && !self.settings.media.is_empty();
            if Self::print_button(ui, crate::i18n::tr("Print label   Ctrl+P"), Vec2::new(ui.available_width(), 42.), can_print).clicked() {
                self.print();
            }
            ui.horizontal(|ui|{if crate::designer_ui::icon_action(ui, "Export document", "PDF", "Export the prepared label as PDF", self.ready(), false).clicked(){self.export(true);}
                if crate::designer_ui::icon_action(ui, "Add image / logo...", "PNG", "Export the prepared label as PNG", self.ready(), false).clicked(){self.export(false);}});
            if crate::designer_ui::icon_action(ui, "Status", "Job status", printing::platform_message("Check jobs submitted to the selected CUPS printer", crate::i18n::tr("Check jobs submitted to the selected Windows printer")), !self.settings.printer.is_empty() && !self.busy, false).clicked(){let p=self.settings.printer.clone();self.task(printing::platform_message(crate::i18n::tr("Checking CUPS queue…"), crate::i18n::tr("Checking Windows print queue…")),move||Ok(Message::Done(printing::job_status(&p)?)));}
            });
        });
    }
    /// Moving through the queue, confirming the crop, and printing, next to the preview.
    /// The main print button: a filled button with the printer icon and a label.
    fn print_button(ui: &mut egui::Ui, label: &str, size: Vec2, enabled: bool) -> egui::Response {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text_width = ui
            .painter()
            .layout_no_wrap(label.into(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let size = Vec2::new(size.x.max(text_width + 62.), size.y);
        let response = ui.add_enabled(
            enabled,
            egui::Button::new("")
                .min_size(size)
                .corner_radius(8.)
                .fill(Color32::from_rgb(28, 111, 100)),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        let color = if enabled {
            Color32::WHITE
        } else {
            ui.visuals().weak_text_color()
        };
        // The icon, a gap, and the label are centered together.
        let left = response.rect.center().x - (22. + 8. + text_width) / 2.;
        let y = response.rect.center().y;
        crate::designer_ui::paint_tool_icon(
            ui.painter(),
            Pos2::new(left + 11., y),
            color,
            "Print device",
        );
        ui.painter().text(
            Pos2::new(left + 30., y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            color,
        );
        response
    }
    fn action_bar(&mut self, ui: &mut egui::Ui) {
        let blocker = self.print_blocker();
        let (count, busy) = (self.queue.len(), self.busy);
        let shown = self.loading_selection.or(self.selected);
        let selected = self.selected;
        let mut reviewed = self.reviewed;
        let (mut go_to, mut print) = (None, false);
        egui::containers::Sides::new().show(
            ui,
            |ui| {
                if count > 1 {
                    if crate::designer_ui::icon_action(
                        ui,
                        "Previous",
                        "",
                        "View the previous label (Alt+Left)",
                        !busy && selected.is_some_and(|i| i > 0),
                        false,
                    )
                    .clicked()
                    {
                        go_to = selected.map(|i| i - 1);
                    }
                    ui.label(
                        RichText::new(
                            crate::i18n::tr("Label {n} of {total}")
                                .replace("{n}", &shown.map_or(0, |i| i + 1).to_string())
                                .replace("{total}", &count.to_string()),
                        )
                        .strong(),
                    );
                    if crate::designer_ui::icon_action(
                        ui,
                        "Next",
                        "",
                        "View the next label (Alt+Right)",
                        !busy && selected.is_some_and(|i| i + 1 < count),
                        false,
                    )
                    .clicked()
                    {
                        go_to = selected.map(|i| i + 1);
                    }
                }
            },
            |ui| {
                // This side is laid out right to left, so Print comes first.
                let response = Self::print_button(
                    ui,
                    crate::i18n::tr("Print this label"),
                    Vec2::new(96., 36.),
                    blocker.is_none(),
                );
                let response = match blocker {
                    Some(reason) => response.on_disabled_hover_text(crate::i18n::tr(reason)),
                    None => response.on_hover_text(crate::i18n::tr("Print this label (Ctrl+P)")),
                };
                print = response.clicked();
                ui.checkbox(&mut reviewed, crate::i18n::tr("Reviewed"))
                    .on_hover_text(crate::i18n::tr("I checked the crop and barcode edges"));
            },
        );
        self.reviewed = reviewed;
        if let Some(i) = go_to {
            self.select(i);
        }
        if print {
            self.print();
        }
    }
    fn assist_crop_controls(&mut self, ui: &mut egui::Ui) {
        use crate::i18n::tr;

        if self.settings.mode != Mode::Automatic
            || !self
                .detection
                .as_ref()
                .is_some_and(|d| d.needs_review && d.candidates.len() > 1)
            || self.page.is_none()
        {
            return;
        }
        if let Some(crop) = self.assisted_crop {
            ui.label(
                RichText::new(tr(
                    "The blue outline on the original page shows the suggested crop.",
                ))
                .small(),
            );
            ui.horizontal_wrapped(|ui| {
                if crate::designer_ui::icon_button(ui, "Check", tr("Use suggested crop")).clicked()
                {
                    self.assisted_crop = None;
                    self.settings.mode = Mode::Manual;
                    self.crop = crop;
                    self.original = true;
                    self.reviewed = false;
                    self.drag = None;
                    self.dirty = true;
                }
                if crate::designer_ui::icon_button(ui, "Close", tr("Dismiss suggestion")).clicked()
                {
                    self.assisted_crop = None;
                }
            });
        } else if crate::designer_ui::icon_action(
            ui,
            "Auto extract",
            "Assist Crop",
            "Use local text recognition to suggest a shipping label region",
            !self.finding_crop,
            false,
        )
        .clicked()
            && let (Some(page), Some(detection)) = (self.page.clone(), self.detection.as_ref())
        {
            let candidates = detection.candidates.clone();
            self.finding_crop = true;
            let tx = self.tx.clone();
            let ctx = ui.ctx().clone();
            let original_crop = self.crop;
            std::thread::spawn(move || {
                // The candidates are regions of the straightened page.
                let angle = original_crop.angle;
                let result = if angle == 0. {
                    detection::ocr::suggest(&page.image, &candidates)
                } else {
                    detection::ocr::suggest(
                        &crate::straighten::image(&page.image, angle),
                        &candidates,
                    )
                }
                .map(|found| found.map(|crop| Crop { angle, ..crop }));
                let _ = tx.send(Message::CropAssisted(page, original_crop, result));
                ctx.request_repaint();
            });
        }
        if self.finding_crop {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Looking for shipping label text…"));
            });
        }
    }

    /// When the paper changes while an automatic crop is shown, finds the crop again: a
    /// smaller paper can pick a different region or turn a sideways label.
    fn redetect_for_new_paper(&mut self, ctx: &egui::Context) {
        let target = detection::target(&self.settings);
        if target == self.detected_for || self.straightening || self.drag.is_some() {
            return;
        }
        self.detected_for = target;
        let unchanged = self
            .detection
            .as_ref()
            .is_some_and(|d| d.proposed == self.crop);
        let Some(page) = self
            .page
            .clone()
            .filter(|_| unchanged && self.settings.mode == Mode::Automatic)
        else {
            return;
        };
        self.straightening = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let found = detection::detect_page(&page, target, detection::Straighten::Auto);
            let _ = tx.send(Message::Redetected(page, found));
            ctx.request_repaint();
        });
    }

    /// The paper's shape (width / height) that a shape-locked manual crop keeps.
    fn label_shape(&self) -> Option<f32> {
        detection::target(&self.settings).map(|(w, h)| w / h)
    }

    /// The size in pixels of the page as the crop sees it: turned by the crop's angle.
    fn turned_size(&self) -> Option<(f32, f32)> {
        self.page.as_ref().map(|page| {
            let (w, h) =
                crate::straighten::size(page.image.width(), page.image.height(), self.crop.angle);
            (w as f32, h as f32)
        })
    }

    /// Takes a straightened page's new crop from [`detection::detect_page`].
    fn straightened(&mut self, found: Detection) {
        let angle = found.proposed.angle;
        let mut crop = found.proposed;
        if self.settings.keep_label_shape
            && let (Some(shape), Some(page)) = (self.label_shape(), self.page.as_ref())
        {
            let (w, h) = crate::straighten::size(page.image.width(), page.image.height(), angle);
            crop = detection::reshaped(crop, shape, w as f32, h as f32);
        }
        self.crop = crop;
        self.reviewed = false;
        self.drag = None;
        self.dirty = true;
        let turn = angle - (angle / 90.).round() * 90.;
        self.status = if turn == 0. {
            crate::i18n::tr(
                "The page already looks straight. The crop box was placed around the label.",
            )
            .into()
        } else {
            crate::i18n::trf!("Straightened by {value}°.", value = format!("{turn:.1}"))
        };
    }

    /// Straighten and shape-lock controls of a manual crop.
    fn straighten_controls(&mut self, ui: &mut egui::Ui) {
        use crate::i18n::tr;
        let Some(page) = self.page.clone() else {
            return;
        };
        ui.add_space(4.);
        ui.label(RichText::new(tr("Straighten")).strong());
        ui.horizontal_wrapped(|ui| {
            if crate::designer_ui::icon_action(
                ui,
                "Auto extract",
                "Straighten automatically",
                "Level a crooked label and put the crop box around it",
                !self.straightening && !self.busy,
                false,
            )
            .clicked()
            {
                self.straightening = true;
                let tx = self.tx.clone();
                let ctx = ui.ctx().clone();
                let target = detection::target(&self.settings);
                // The quarter turn stays as the person set it; only the tilt is measured.
                let quarter = (self.crop.angle / 90.).round() * 90.;
                std::thread::spawn(move || {
                    let turned = crate::straighten::page(&page, quarter);
                    let tilt = crate::straighten::estimate(&turned.image).unwrap_or(0.);
                    let found = detection::detect_page(
                        &page,
                        target,
                        detection::Straighten::Angle(quarter + tilt),
                    );
                    let _ = tx.send(Message::Straightened(page, found));
                    ctx.request_repaint();
                });
            }
            if self.straightening {
                ui.spinner();
            }
        });
        ui.horizontal_wrapped(|ui| {
            let quarter = (self.crop.angle / 90.).round() * 90.;
            let mut tilt = self.crop.angle - quarter;
            let before = tilt;
            if ui
                .small_button("−")
                .on_hover_text(tr("Turn a tenth of a degree counterclockwise"))
                .clicked()
            {
                tilt -= 0.1;
            }
            ui.add(
                egui::Slider::new(&mut tilt, -45.0..=45.0)
                    .step_by(0.1)
                    .fixed_decimals(1)
                    .suffix("°"),
            )
            .on_hover_text(tr(
                "Drag until the label's lines are level with the crop box",
            ));
            if ui
                .small_button("+")
                .on_hover_text(tr("Turn a tenth of a degree clockwise"))
                .clicked()
            {
                tilt += 0.1;
            }
            if tilt != before {
                self.crop.angle = crate::straighten::normalized(quarter + tilt.clamp(-45., 45.));
                self.crop = self.crop.bounded();
                self.reviewed = false;
                self.dirty = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if crate::designer_ui::icon_action(
                ui,
                "Rotate 90",
                "Turn 90°",
                "Turn the page a quarter counterclockwise, for a label printed sideways",
                true,
                false,
            )
            .clicked()
            {
                self.crop = detection::quarter_turned_back(self.crop);
                self.reviewed = false;
                self.dirty = true;
            }
            if crate::designer_ui::icon_action(
                ui,
                "Refresh",
                "Undo turns",
                "Show the page as it was, without any turn",
                self.crop.angle != 0.,
                false,
            )
            .clicked()
            {
                self.crop = Crop::FULL;
                self.reviewed = false;
                self.dirty = true;
            }
        });
        let Some(shape) = self.label_shape() else {
            return;
        };
        let (w, h) = if self.settings.rotation % 180 == 90 {
            (self.settings.height_mm, self.settings.width_mm)
        } else {
            (self.settings.width_mm, self.settings.height_mm)
        };
        let size = if (w / 25.4 * 4.).fract().abs() < 0.01 && (h / 25.4 * 4.).fract().abs() < 0.01 {
            format!("{} × {} in", trim_number(w / 25.4), trim_number(h / 25.4))
        } else {
            format!("{w:.0} × {h:.0} mm")
        };
        ui.add_space(4.);
        let keep = ui
            .checkbox(
                &mut self.settings.keep_label_shape,
                crate::i18n::trf!("Keep the label's shape ({size})", size = size),
            )
            .on_hover_text(tr("The crop box keeps the shape of the label paper, so the label fills it without empty bands"));
        if keep.changed() {
            self.persist();
        }
        if self.settings.keep_label_shape
            && let Some((pw, ph)) = self.turned_size()
            && crate::designer_ui::icon_action(
                ui,
                "Fit preview",
                "Fit crop box to label shape",
                "Make the crop box the label's shape around what it holds now",
                true,
                false,
            )
            .clicked()
        {
            self.crop = detection::reshaped(self.crop, shape, pw, ph);
            self.reviewed = false;
            self.dirty = true;
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            Self::import_step_heading(ui, "Preview", "Preview");
            if crate::designer_ui::icon_action(
                ui,
                "Crop label",
                "Original / crop",
                "View the original document and adjust the crop",
                true,
                self.original,
            )
            .clicked()
            {
                self.original = true;
            }
            if crate::designer_ui::icon_action(
                ui,
                "Blank custom",
                "Thermal label",
                "Preview the final label as it will print",
                true,
                !self.original,
            )
            .clicked()
            {
                self.original = false;
            }
            if crate::designer_ui::icon_action(
                ui,
                "Zoom out",
                "",
                "Zoom out",
                self.zoom > 0.25,
                false,
            )
            .clicked()
            {
                self.zoom = (self.zoom / 1.25).max(0.25);
            }
            if crate::designer_ui::icon_action(ui, "Zoom in", "", "Zoom in", self.zoom < 6., false)
                .clicked()
            {
                self.zoom = (self.zoom * 1.25).min(6.);
            }
            if crate::designer_ui::icon_action(
                ui,
                "Fit preview",
                "",
                "Fit label to the preview area",
                true,
                false,
            )
            .clicked()
            {
                self.zoom = 1.;
            }
            ui.label(format!("{:.0}%", self.zoom * 100.));
        });
        if self.page.is_some() {
            self.action_bar(ui);
            self.label_check_controls(ui);
        }
        ui.separator();
        if self.page.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.15);
                ui.add(egui::Image::new(&self.icon_texture).fit_to_exact_size(Vec2::splat(94.)));
                ui.add_space(18.);
                ui.label(
                    RichText::new(crate::i18n::tr("Labels, ready to go."))
                        .size(28.)
                        .strong(),
                );
                ui.add_space(12.);
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Drop PDFs or images to build a print queue",
                    ))
                    .size(16.),
                );
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "From any marketplace or carrier. No account needed.",
                    ))
                    .weak(),
                );
                ui.add_space(20.);
                if crate::designer_ui::icon_action(
                    ui,
                    "Import label",
                    "Add labels…",
                    "Import PDF or image labels (Ctrl+O)",
                    !self.busy,
                    false,
                )
                .clicked()
                {
                    self.open();
                }
            });
            return;
        }
        if let Some(output) = &self.output {
            for warning in &output.warnings {
                ui.colored_label(Color32::from_rgb(180, 110, 20), warning);
            }
        }
        if !self.reviewed {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Check the original crop, then confirm it in the left panel.",
                ))
                .color(Color32::from_rgb(180, 110, 20)),
            );
        }
        ui.label(
            RichText::new(crate::i18n::tr(if self.original {
                "Original document · Green boundary is the crop · Crop before rotating"
            } else {
                "Paper boundary · Final output uses the full-resolution render"
            }))
            .small()
            .weak(),
        );
        let texture = if self.original {
            self.original_texture.clone()
        } else {
            self.output_texture.clone()
        };
        let Some(texture) = texture else {
            ui.spinner();
            return;
        };
        let available = ui.available_size() - Vec2::splat(40.);
        // The original page is shown turned as the crop turns it.
        let turned = self.turned_size().filter(|_| {
            self.original && self.crop.angle != 0. && self.settings.mode != Mode::FullPage
        });
        let aspect = turned.map_or(texture.size_vec2(), |(w, h)| Vec2::new(w, h));
        let fit = (available.x / aspect.x)
            .min(available.y / aspect.y)
            .max(0.05);
        let size = aspect * fit * self.zoom;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (outer, _) = ui.allocate_exact_size(
                    Vec2::new(size.x.max(available.x), size.y.max(available.y)) + Vec2::splat(24.),
                    Sense::hover(),
                );
                let rect = Rect::from_center_size(outer.center(), size);
                ui.painter()
                    .rect_filled(rect.expand(3.), 2., Color32::from_gray(130));
                if let (Some(page), Some(_)) = (self.page.as_ref(), turned) {
                    ui.painter().rect_filled(rect, 0., Color32::WHITE);
                    paint_turned(
                        ui.painter(),
                        texture.id(),
                        rect,
                        page.image.dimensions(),
                        self.crop.angle,
                    );
                } else {
                    ui.painter().image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                        Color32::WHITE,
                    );
                }
                if self.original {
                    self.draw_label_check_markers(ui, rect);
                }
                if self.original && self.settings.mode != Mode::FullPage {
                    let crop_rect = Rect::from_min_size(
                        rect.min + Vec2::new(self.crop.x * size.x, self.crop.y * size.y),
                        Vec2::new(self.crop.w * size.x, self.crop.h * size.y),
                    );
                    let color = Color32::from_rgb(0, 170, 130);
                    ui.painter().rect_stroke(
                        crop_rect,
                        0.,
                        Stroke::new(2., color),
                        StrokeKind::Inside,
                    );
                    for p in [
                        crop_rect.left_top(),
                        crop_rect.right_top(),
                        crop_rect.right_bottom(),
                        crop_rect.left_bottom(),
                    ] {
                        ui.painter().rect_filled(
                            Rect::from_center_size(p, Vec2::splat(9.)),
                            2.,
                            color,
                        );
                    }
                    if let Some(crop) = self.assisted_crop {
                        let suggested = Rect::from_min_size(
                            rect.min + Vec2::new(crop.x * size.x, crop.y * size.y),
                            Vec2::new(crop.w * size.x, crop.h * size.y),
                        );
                        ui.painter().rect_stroke(
                            suggested.shrink(2.),
                            0.,
                            Stroke::new(3., Color32::from_rgb(46, 101, 190)),
                            StrokeKind::Inside,
                        );
                    }
                    if self.settings.mode == Mode::Manual && !self.busy {
                        let response =
                            ui.interact(rect, ui.scope_id().with("crop-editor"), Sense::drag());
                        if response.drag_started()
                            && let Some(pos) = response.interact_pointer_pos()
                        {
                            let corners = [
                                crop_rect.left_top(),
                                crop_rect.right_top(),
                                crop_rect.right_bottom(),
                                crop_rect.left_bottom(),
                            ];
                            let kind = if let Some(i) =
                                corners.iter().position(|c| c.distance(pos) < 16.)
                            {
                                DragKind::Corner(i)
                            } else if crop_rect.contains(pos) {
                                DragKind::Move
                            } else {
                                DragKind::Draw
                            };
                            self.drag = Some(Drag {
                                start: Pos2::new(
                                    (pos.x - rect.min.x) / size.x,
                                    (pos.y - rect.min.y) / size.y,
                                ),
                                crop: self.crop,
                                kind,
                            });
                        }
                        if response.dragged()
                            && let (Some(d), Some(pos)) =
                                (&self.drag, response.interact_pointer_pos())
                        {
                            let p = Pos2::new(
                                ((pos.x - rect.min.x) / size.x).clamp(0., 1.),
                                ((pos.y - rect.min.y) / size.y).clamp(0., 1.),
                            );
                            let c = d.crop;
                            // Drawn and resized boxes keep the label's shape when asked.
                            let shaped = self
                                .label_shape()
                                .filter(|_| self.settings.keep_label_shape)
                                .zip(self.turned_size());
                            let from = |anchor: Pos2| match shaped {
                                Some((shape, (w, h))) => detection::shaped_box(
                                    (anchor.x, anchor.y),
                                    (p.x, p.y),
                                    shape,
                                    w,
                                    h,
                                    c.angle,
                                ),
                                None => Crop {
                                    x: p.x.min(anchor.x),
                                    y: p.y.min(anchor.y),
                                    w: (p.x - anchor.x).abs(),
                                    h: (p.y - anchor.y).abs(),
                                    angle: c.angle,
                                },
                            };
                            self.crop = match d.kind {
                                DragKind::Move => Crop {
                                    x: (c.x + p.x - d.start.x).clamp(0., 1. - c.w),
                                    y: (c.y + p.y - d.start.y).clamp(0., 1. - c.h),
                                    ..c
                                },
                                DragKind::Draw => from(d.start),
                                DragKind::Corner(i) => from(match i {
                                    0 => Pos2::new(c.x + c.w, c.y + c.h),
                                    1 => Pos2::new(c.x, c.y + c.h),
                                    2 => Pos2::new(c.x, c.y),
                                    _ => Pos2::new(c.x + c.w, c.y),
                                }),
                            }
                            .bounded();
                            self.reviewed = false;
                        }
                        if response.drag_stopped() {
                            self.drag = None;
                            self.dirty = true;
                        }
                    }
                }
            });
    }
}
impl eframe::App for ThermalPrint {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.capture.is_none() {
            ctx.request_repaint_after(Duration::from_millis(250));
            if self.background_startup.waiting()
                && ctx.input(|input| {
                    input.pointer.any_pressed()
                        || input
                            .events
                            .iter()
                            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }))
                })
            {
                self.background_startup.cancel();
            }
            if let Some(path) = crate::background::open_request() {
                self.show_window(ctx);
                if let Some(path) = path {
                    self.startup_file = Some(path);
                }
            }
            // Finder sends opened files and Dock clicks as Apple events, not arguments.
            #[cfg(target_os = "macos")]
            for request in crate::macos::take_requests() {
                self.show_window(ctx);
                if let crate::macos::Request::Open(path) = request {
                    self.startup_file = Some(path);
                }
            }
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            if self.updates.poll(&mut self.settings, now) {
                self.persist();
            }
            // ⌘Q quits like Quit in the main menu, so unsaved designs are still offered
            // for saving, and background printing does not keep the app open.
            if cfg!(target_os = "macos")
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q))
            {
                self.explicit_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.maintain_tray(ctx);
            if self.explicit_quit
                && !ctx.input(|i| i.viewport().close_requested())
                && !self.designer.close_is_pending_or_approved()
            {
                self.explicit_quit = false;
            }
            let action = self.tray.as_ref().and_then(|tray| tray.action());
            match action {
                Some(crate::background::Action::Open) => self.show_window(ctx),
                Some(crate::background::Action::Pause) => {
                    self.set_auto_paused(!self.auto_paused);
                }
                Some(crate::background::Action::Quit) => {
                    self.explicit_quit = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None => {}
            }
            if ctx.input(|i| i.viewport().close_requested())
                && !self.explicit_quit
                && self.settings.background_printing
                && self.tray_ready
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                // The first time, say why the window goes away and how to quit instead.
                if self.settings.close_to_tray_confirmed {
                    self.hide_to_tray(ctx);
                } else {
                    self.close_to_tray_prompt = true;
                    self.show_window(ctx);
                }
            } else {
                self.designer.protect_window_close(ctx);
            }
        }
        self.poll(ctx);
        self.watch_tick(ctx);
        self.auto_print_tick(ctx);
        self.remember_queue();
    }

    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if self.capture.is_some() {
            // Documentation capture is unattended; ignore incidental pointer/scroll input.
            input.events.clear();
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Center macOS's own window buttons in ThermalPrint's taller title bar.
        frame.set_traffic_lights_position(
            &ctx,
            egui::Rangef::new(0., window_chrome::HEADER_HEIGHT),
            window_chrome::TRAFFIC_LIGHTS_MARGIN,
        );
        self.reprint_confirmation(&ctx);
        // Errors are also shown as a message that stays until it has been read.
        if self.error && self.status != self.last_error {
            self.last_error = self.status.clone();
            self.notices.push(self.status.clone(), true, None);
        } else if !self.error {
            self.last_error.clear();
        }
        if let Some(mut capture) = self.capture.take() {
            capture.tick(self, &ctx);
            self.capture = Some(capture);
        }
        self.select_default_media();
        if !self.busy
            && let Some(path) = self.startup_file.take()
        {
            self.open_path(path);
        }
        if !self.busy {
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect::<Vec<_>>()
            });
            if !dropped.is_empty() && self.designer.return_takes_files() {
                self.designer.return_read(&ctx, dropped[0].clone());
            } else if !dropped.is_empty()
                && self.area == Area::Designer
                && self.designer.ai_takes_dropped_files(&self.settings)
            {
                // With the AI assistant open, dropped files are attached to the message.
                self.designer.ai_attach(&ctx, dropped);
            } else if dropped.len() == 1 && design::is_design_path(&dropped[0]) {
                self.open_path(dropped[0].clone());
            } else if !dropped.is_empty() {
                self.area = Area::Import;
                self.append_files(dropped);
            }
            self.take_received_files();
            if !self.about_open
                && !self.license_open
                && !self.terms_open
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O))
            {
                self.area = Area::Import;
                self.open();
            }
            if !self.about_open
                && !self.license_open
                && !self.terms_open
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::P))
            {
                self.print();
            }
            if self.area == Area::Import
                && !self.about_open
                && !self.license_open
                && !self.terms_open
            {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
                    && self.ready()
                {
                    // Print this label, then show the next one.
                    self.advance_next = true;
                    self.print();
                }
                if let Some(i) = self.selected {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft))
                        && i > 0
                    {
                        self.select(i - 1);
                    } else if ctx
                        .input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight))
                        && i + 1 < self.queue.len()
                    {
                        self.select(i + 1);
                    }
                }
            }
        }
        // F1 works everywhere, including while a dialog is open.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.open_manual(&ctx);
        }
        // A split header like Voltkit's (libadwaita): the app name and main menu over the
        // navigation, the page title centered over the content, then help and the window
        // buttons.
        let navigation_width = if self.area == Area::Designer && self.designer.focus_canvas {
            0.
        } else if self.settings.navigation_collapsed {
            60.
        } else {
            200.
        };
        let page_title = match self.area {
            Area::Home => "Home",
            Area::Designer => "Label Designer",
            Area::Import => "Import & Convert",
            Area::PrintCenter => "Print Center",
        };
        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(ui.visuals().panel_fill))
            .show_separator_line(false)
            .exact_size(window_chrome::HEADER_HEIGHT)
            .show(ui, |ui| {
                let bar = Rect::from_min_size(
                    ui.max_rect().min,
                    Vec2::new(ui.max_rect().width(), window_chrome::HEADER_HEIGHT),
                );
                window_chrome::drag_area(ui, bar);
                // macOS keeps its native window buttons at the left end of the bar.
                let lead = window_chrome::LEADING_INSET;
                let menu_center = if navigation_width > 0. {
                    let side =
                        Rect::from_min_size(bar.min, Vec2::new(navigation_width, bar.height()));
                    // Carry the navigation's divider up through the header.
                    ui.painter().vline(
                        side.right(),
                        side.y_range(),
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                    if self.settings.navigation_collapsed {
                        if lead > 0. {
                            Pos2::new(bar.left() + lead + 20., bar.center().y)
                        } else {
                            side.center()
                        }
                    } else {
                        // The window buttons leave no room for the name on macOS.
                        if lead == 0. {
                            window_chrome::title_text(
                                ui,
                                Pos2::new(side.left() + 18., side.center().y),
                                "ThermalPrint",
                            );
                        }
                        Pos2::new(side.right() - 24., side.center().y)
                    }
                } else {
                    Pos2::new(bar.left() + lead + 24., bar.center().y)
                };
                let content = Rect::from_min_max(
                    Pos2::new(bar.left() + navigation_width, bar.top()),
                    bar.max,
                );
                let mut title_left = content.left() + 18.;
                if lead > 0. {
                    title_left = title_left.max(menu_center.x + 30.);
                }
                window_chrome::title_text(
                    ui,
                    Pos2::new(title_left, content.center().y),
                    crate::i18n::tr(page_title),
                );
                let closes_to_tray = self.settings.background_printing && self.tray_ready;
                let controls_left = window_chrome::controls(ui, bar, closes_to_tray);

                let menu = window_chrome::flat_button(ui, menu_center, "Main menu")
                    .on_hover_text(crate::i18n::tr("Main menu"));
                for offset in [-5., 0., 5.] {
                    let center = menu.rect.center() + Vec2::new(0., offset);
                    ui.painter().line_segment(
                        [center - Vec2::new(7., 0.), center + Vec2::new(7., 0.)],
                        Stroke::new(1.8, ui.visuals().strong_text_color()),
                    );
                }
                if self
                    .capture
                    .as_ref()
                    .is_some_and(|capture| capture.showing("main-menu"))
                {
                    egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&menu));
                }
                egui::Popup::menu(&menu).show(|ui| {
                    ui.set_min_width(164.);
                    if crate::designer_ui::icon_button(ui, "Book", crate::i18n::tr("Help & Manual"))
                        .clicked()
                    {
                        self.open_manual(&ctx);
                        ui.close();
                    }
                    if crate::designer_ui::icon_button(
                        ui,
                        "Help",
                        crate::i18n::tr("Printing terms"),
                    )
                    .clicked()
                    {
                        self.terms_open = true;
                        ui.close();
                    }
                    if crate::designer_ui::icon_button(
                        ui,
                        "Info",
                        crate::i18n::tr("About ThermalPrint"),
                    )
                    .clicked()
                    {
                        self.about_open = true;
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .checkbox(
                            &mut self.settings.compact_layout,
                            crate::i18n::tr("Compact layout"),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Tighter spacing, so more fits on a small screen",
                        ))
                        .changed()
                    {
                        theme::apply(&ctx, self.settings.compact_layout);
                        self.persist();
                    }
                    if crate::updates::ENABLED
                        && ui
                            .checkbox(
                                &mut self.settings.check_for_updates,
                                crate::i18n::tr("Check for updates"),
                            )
                            .on_hover_text(crate::i18n::tr(
                                "Once a day, look on GitHub for a newer version of ThermalPrint",
                            ))
                            .changed()
                    {
                        self.persist();
                    }
                    ui.separator();
                    if crate::designer_ui::icon_button(ui, "Quit", crate::i18n::tr("Quit"))
                        .clicked()
                    {
                        self.explicit_quit = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                let help_center = Pos2::new(controls_left - 24., bar.center().y);
                if let Some(version) =
                    crate::updates::Checker::available(&self.settings).map(str::to_owned)
                {
                    let text =
                        crate::i18n::trf!("Version {version} is available", version = version);
                    let width = ui
                        .painter()
                        .layout_no_wrap(
                            text.clone(),
                            egui::TextStyle::Button.resolve(ui.style()),
                            ui.visuals().text_color(),
                        )
                        .size()
                        .x
                        + 24.;
                    let right = help_center.x - 24.;
                    let rect = Rect::from_min_max(
                        Pos2::new(right - width, help_center.y - 14.),
                        Pos2::new(right, help_center.y + 14.),
                    );
                    let notice = ui
                        .put(rect, egui::Button::new(text).corner_radius(14.))
                        .on_hover_text(crate::i18n::tr(
                            "Open the download page for the new version",
                        ));
                    if notice.clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(crate::updates::RELEASE_PAGE));
                        self.settings.dismissed_release = version;
                        self.persist();
                    }
                }
                let help = window_chrome::flat_button(ui, help_center, "Help")
                    .on_hover_text(crate::i18n::tr("Open the user manual in your browser (F1)"));
                ui.painter().text(
                    help.rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "?",
                    egui::FontId::proportional(18.),
                    ui.visuals().strong_text_color(),
                );
                if help.clicked() {
                    self.open_manual(&ctx);
                }
            });
        if self.area != Area::Designer || !self.designer.focus_canvas {
            egui::Panel::left("workspace-navigation")
                .default_size(if self.settings.navigation_collapsed {
                    60.
                } else {
                    200.
                })
                .exact_size(if self.settings.navigation_collapsed {
                    60.
                } else {
                    200.
                })
                .resizable(false)
                .show(ui, |ui| {
                    ui.add_space(12.);
                    let action = if self.settings.navigation_collapsed {
                        "Expand navigation"
                    } else {
                        "Collapse navigation"
                    };
                    let toggle = ui
                        .add(
                            egui::Button::new("")
                                .frame(false)
                                .min_size(Vec2::splat(36.)),
                        )
                        .accessible_name(action)
                        .on_hover_text(action);
                    toggle.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), action)
                    });
                    if toggle.hovered() || toggle.has_focus() {
                        ui.painter().rect_stroke(
                            toggle.rect.shrink(1.),
                            8.,
                            Stroke::new(
                                2.,
                                if ui.visuals().dark_mode {
                                    Color32::from_rgb(140, 185, 255)
                                } else {
                                    ui.visuals().selection.bg_fill
                                },
                            ),
                            StrokeKind::Inside,
                        );
                    }
                    crate::designer_ui::paint_tool_icon(
                        ui.painter(),
                        toggle.rect.center(),
                        ui.visuals().text_color(),
                        action,
                    );
                    if toggle.clicked() {
                        self.settings.navigation_collapsed = !self.settings.navigation_collapsed;
                        self.persist();
                    }
                    ui.add_space(8.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.;
                        for (area, icon, label, tip) in [
                            (
                                Area::Home,
                                "Home",
                                "Home",
                                "Open your workspace and label templates",
                            ),
                            (
                                Area::Designer,
                                "Design label",
                                "Label Designer",
                                "Create and edit a custom label",
                            ),
                            (
                                Area::Import,
                                "Import label",
                                "Import & Convert",
                                "Import, crop, and prepare existing labels",
                            ),
                            (
                                Area::PrintCenter,
                                "Print device",
                                "Print Center",
                                "Configure printer, stock, and queue settings",
                            ),
                        ] {
                            if navigation::item(
                                ui,
                                icon,
                                if self.settings.navigation_collapsed {
                                    ""
                                } else {
                                    label
                                },
                                tip,
                                self.area == area,
                            )
                            .clicked()
                            {
                                self.area = area;
                            }
                        }
                    });
                });
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if self.busy {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.status).color(if self.error {
                    Color32::from_rgb(200, 65, 55)
                } else {
                    ui.visuals().text_color()
                }));
                if crate::designer_ui::icon_button(ui, "Messages", crate::i18n::tr("Messages"))
                    .on_hover_text(crate::i18n::tr("Show recent messages"))
                    .clicked()
                {
                    self.notices.toggle_history();
                }
            });
        });
        self.notices.countdowns = self
            .auto_jobs
            .iter()
            .map(|job| notices::Countdown {
                id: job.id,
                text: job
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                due: job.due,
            })
            .collect();
        self.auto_print_confirm(&ctx);
        match self.notices.show(&ctx, !self.busy) {
            Some(notices::Action::Undo(moves)) => self.undo_moves(moves),
            Some(notices::Action::CancelPrint(id)) => {
                self.auto_jobs.retain(|job| job.id != id);
                self.notices.push(
                    crate::i18n::tr("Automatic print cancelled. The label stays in the queue."),
                    false,
                    None,
                );
            }
            None => {}
        }
        match self.area {
            Area::Home => {
                egui::CentralPanel::default().show(ui, |ui| {
                    let output = egui::ScrollArea::vertical().show(ui, |ui| self.home(ui));
                    Self::more_below_hint(ui, &output);
                });
            }
            Area::Designer => {
                self.designer
                    .default_font
                    .clone_from(&self.settings.last_font);
                self.designer.show(ui, &self.settings, &self.printers);
                if let Some(font) = self.designer.last_font_request.take() {
                    self.settings.last_font = font;
                    self.persist();
                }
                if let Some(footer) = self.designer.footer_request.take() {
                    self.settings.footer = footer;
                    self.persist();
                }
                if let Some(media) = self.designer.media_request.take() {
                    self.settings.media = media;
                    self.persist();
                }
                if let Some((providers, default)) = self.designer.ai_settings_request.take() {
                    self.settings.ai_providers = providers;
                    self.settings.ai_default = default;
                    self.persist();
                }
                if let Some(services) = self.designer.ai_services_request.take() {
                    self.settings.ai_services = services;
                    self.persist();
                }
                if let Some(cloud) = self.designer.ai_voice_request.take() {
                    self.settings.ai_voice_cloud = cloud;
                    self.persist();
                }
                if std::mem::take(&mut self.designer.printable_note_dismiss_request) {
                    self.settings.printable_note_dismissed = true;
                    self.persist();
                }
                if let Some(margin) = self.designer.safe_margin_request.take() {
                    self.settings.safe_margin_mm =
                        margin.clamp(0., crate::settings::MAX_SAFE_MARGIN_MM);
                    self.persist();
                }
            }
            Area::PrintCenter => {
                egui::CentralPanel::default().show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| self.print_center(ui));
                });
            }
            Area::Import => {
                // The steps sit on the right, like the Designer's properties, with the
                // label in the middle.
                egui::Panel::right("import-steps")
                    .frame(
                        egui::Frame::new()
                            .fill(if ui.visuals().dark_mode {
                                Color32::from_rgb(31, 35, 38)
                            } else {
                                Color32::from_rgb(243, 245, 246)
                            })
                            .inner_margin(14),
                    )
                    .default_size(420.)
                    .size_range(330.0..=480.0)
                    .resizable(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.;
                        egui::ScrollArea::vertical().show(ui, |ui| self.sidebar(ui));
                    });
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(if ui.visuals().dark_mode {
                                Color32::from_rgb(24, 27, 30)
                            } else {
                                Color32::from_rgb(250, 251, 251)
                            })
                            .inner_margin(18),
                    )
                    .show(ui, |ui| self.preview(ui));
            }
        }
        if self.terms_open {
            egui::Window::new(crate::i18n::tr("Printing terms"))
                .id(egui::Id::unique("printing-terms-window"))
                .default_width(600.)
                .default_height(580.)
                .max_width((ctx.content_rect().width() - 48.).max(260.))
                .max_height((ctx.content_rect().height() - 48.).max(260.))
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .resizable(true)
                .open(&mut self.terms_open)
                .show(&ctx, |ui| crate::help::glossary(ui, &mut self.terms_search));
        }
        if self.about_open {
            let (close, license, _) = about::show(&ctx, &self.icon_texture, &self.app_icons);
            if license {
                self.license_open = true;
            }
            if close && !self.license_open {
                self.about_open = false;
            }
        }
        if self.license_open {
            let response =
                egui::Modal::new(egui::Id::unique("thermalprint-license")).show(&ctx, |ui| {
                    ui.set_width((ctx.content_rect().width() - 72.).clamp(260., 480.));
                    ui.horizontal(|ui| {
                        ui.heading(crate::i18n::tr("MIT License"));
                        if crate::designer_ui::icon_button(ui, "Back", crate::i18n::tr("Back"))
                            .clicked()
                        {
                            ui.close();
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 160.).max(200.))
                        .show(ui, |ui| {
                            ui.label(include_str!("../LICENSE"));
                        });
                });
            if response.should_close() {
                self.license_open = false;
            }
        }
        self.designer
            .return_window(&ctx, &self.settings, &self.printers, self.window_can_hide);
        if let Some(site) = self.designer.amazon_site_request.take() {
            self.settings.amazon_site = site;
            self.persist();
        }
        self.designer.confirm_pending(&ctx);
        if std::mem::take(&mut self.designer.show_designer_request) {
            self.area = Area::Designer;
        }
        self.close_to_tray_dialog(&ctx);
        window_chrome::resize_edges(&ctx);
        self.save_selection();
        self.redetect_for_new_paper(&ctx);
        if self.dirty && !self.busy && self.drag.is_none() {
            self.render();
            self.persist();
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.finding_printers {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    fn save(&mut self, _: &mut dyn eframe::Storage) {
        self.persist();
    }
}

/// A number with at most two decimals and no trailing zeros, such as 4, 2.25 or 1.5.
fn trim_number(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Paints a page's texture into `rect` turned by `angle` degrees clockwise, where `rect`
/// is the whole turned page (see [`crate::straighten::size`]).
fn paint_turned(
    painter: &egui::Painter,
    texture: egui::TextureId,
    rect: Rect,
    (width, height): (u32, u32),
    angle: f32,
) {
    let (turned_w, _) = crate::straighten::size(width, height, angle);
    let scale = rect.width() / turned_w as f32;
    let mut mesh = egui::Mesh::with_texture(texture);
    let (w, h) = (width as f32, height as f32);
    for (x, y, u, v) in [
        (0., 0., 0., 0.),
        (w, 0., 1., 0.),
        (w, h, 1., 1.),
        (0., h, 0., 1.),
    ] {
        let (tx, ty) = crate::straighten::forward(width, height, angle, (x, y));
        mesh.vertices.push(egui::epaint::Vertex {
            pos: rect.min + Vec2::new(tx, ty) * scale,
            uv: Pos2::new(u, v),
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.with_clip_rect(rect).add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod automatic_copy_test {
    use super::*;

    #[test]
    fn automatic_printing_always_sends_one_copy() {
        let settings = Settings {
            copies: 5,
            ..Settings::default()
        };
        assert_eq!(ThermalPrint::automatic_settings(settings.clone()).copies, 1);
        assert_eq!(settings.copies, 5);
    }
}
