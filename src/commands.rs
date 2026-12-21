//! What the command line and the MCP server can do, kept apart from both: every operation
//! takes plain options and returns a JSON value, so the terminal and AI tools get the same
//! behavior and the same checks as the app. Nothing here opens a window or changes the
//! app's saved settings.
use crate::{
    batch::{self, Table},
    design::{self, BarcodeKind, Element, LabelDocument, TextAlign},
    design_render,
    detection::{self, Crop, Detection, Straighten},
    document::{self, Page},
    export,
    layout::{self, Output},
    printing::{self, Printer},
    raw::RawLanguage,
    settings::{Scale, Settings},
    stock::{self, Form, Stock},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// The most labels one command prints, as for a number range in the Designer.
pub const MAX_LABELS: usize = batch::MAX_RANGE as usize;

/// Options shared by printing, previewing and exporting. Every field is optional: what is
/// left out comes from the app's saved settings for the printer, as when printing from the
/// app. Field names are what the MCP tools take; the command line maps its flags to them.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct JobOptions {
    /// Printer name, or a unique part of it. Default: the printer chosen in the app, then
    /// the system default printer.
    pub printer: Option<String>,
    /// Printer media code, as `printers` lists it, or `Custom`.
    pub media: Option<String>,
    /// Copies of each label, 1 to 999. Default 1.
    pub copies: Option<u16>,
    /// Print resolution: 203, 300 or 600.
    pub dpi: Option<u32>,
    /// Label size for imported labels, such as `4x6in` or `100x150mm`.
    pub size: Option<String>,
    /// Label stock by product number, such as `DK-1201` or `Avery 5160`.
    pub stock: Option<String>,
    /// A stock profile saved in the app for the printer.
    pub profile: Option<String>,
    /// Pages of a PDF or ZPL file: `all`, `1`, `2-4`, `1,3`. Default: all pages.
    pub pages: Option<String>,
    /// `auto` (default), `full`, or a crop as fractions of the page: `x,y,w,h`.
    pub crop: Option<String>,
    /// Straighten a crooked page before cropping: `auto` (default with an automatic crop),
    /// `off` (default with `full` or `x,y,w,h`), or degrees clockwise such as `-3.5` or `90`.
    pub straighten: Option<String>,
    /// Imported labels: rotate by 0, 90, 180 or 270 degrees.
    pub rotation: Option<u16>,
    /// Imported labels: `fit` (default), `actual`, or a percentage such as `85`.
    pub scale: Option<String>,
    /// Print even when the automatic crop is unsure.
    pub force: bool,
    /// Designs: values for `${name}` placeholders.
    pub values: BTreeMap<String, String>,
    /// Designs: a CSV, TSV, Excel or LibreOffice file; each row is one label.
    pub data: Option<PathBuf>,
    /// The worksheet to read from a workbook. Default: the first sheet.
    pub sheet: Option<String>,
    /// Rows of the data file to print, such as `1-20`. Default: every row.
    pub rows: Option<String>,
    /// Designs: print this many labels, counting `${serial}` up from the design's number.
    pub count: Option<u32>,
    /// Designs: the first serial number. Default: the number saved in the design.
    pub serial_start: Option<u64>,
    /// Designs: leave the design file's serial number as it is after printing.
    pub keep_serial: bool,
    /// Designs: send printer commands instead of a picture: `zpl` or `tspl`.
    pub raw: Option<String>,
    /// Leave out the footer set in the app.
    pub no_footer: bool,
    /// Check everything and report what would print, but send nothing.
    pub dry_run: bool,
    /// Keep the design itself in the print history, for designs made only for this print.
    #[serde(skip)]
    pub temporary_design: bool,
}

/// A label file the command was given: an imported label or a saved design.
enum Source {
    Import(PathBuf),
    Design(PathBuf, LabelDocument),
}

fn source(path: &Path) -> Result<Source> {
    ensure!(
        path.is_file(),
        "{} is not a file. Check the path; relative paths start in the current folder.",
        path.display()
    );
    if design::is_design_path(path) {
        let doc = LabelDocument::load(path)
            .with_context(|| format!("Cannot open the design {}", path.display()))?;
        Ok(Source::Design(path.to_owned(), doc))
    } else {
        Ok(Source::Import(path.to_owned()))
    }
}

// ---------------------------------------------------------------------------------------
// Small parsers shared with the command line.

/// `4x6in`, `100x150mm`, `101.6 x 152.4` (millimeters), `2x1 in`.
pub fn parse_size(text: &str) -> Result<(f32, f32)> {
    let lower = text.trim().to_ascii_lowercase().replace(['×', '*'], "x");
    let (numbers, factor) = if let Some(rest) = lower.strip_suffix("in") {
        (rest, 25.4)
    } else if let Some(rest) = lower.strip_suffix('"') {
        (rest, 25.4)
    } else if let Some(rest) = lower.strip_suffix("mm") {
        (rest, 1.)
    } else if let Some(rest) = lower.strip_suffix("cm") {
        (rest, 10.)
    } else {
        (lower.as_str(), 1.)
    };
    let parse = |s: &str| s.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let (w, h) = numbers
        .split_once('x')
        .and_then(|(w, h)| Some((parse(w)? * factor, parse(h)? * factor)))
        .ok_or_else(|| anyhow!("Write the size as WIDTHxHEIGHT with a unit, such as 4x6in or 100x150mm (got \"{text}\")"))?;
    ensure!(
        (10. ..=500.).contains(&w) && (10. ..=500.).contains(&h),
        "Label sizes must be 10 to 500 mm on each side (got {w:.1} × {h:.1} mm)"
    );
    Ok((w, h))
}

/// `all`, `3`, `1-3,5` into zero-based indexes below `count`, in order and without repeats.
pub fn parse_list(text: Option<&str>, count: usize, what: &str) -> Result<Vec<usize>> {
    let text = text.map(str::trim).unwrap_or("all");
    if text.is_empty() || text.eq_ignore_ascii_case("all") {
        return Ok((0..count).collect());
    }
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let number = |s: &str| {
            s.trim()
                .parse::<usize>()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or_else(|| anyhow!("\"{part}\" is not a {what} number or range such as 2-4"))
        };
        let (first, last) = match part.split_once('-') {
            Some((a, b)) if b.trim().is_empty() => (number(a)?, count.max(1)),
            Some((a, b)) => (number(a)?, number(b)?),
            None => (number(part)?, number(part)?),
        };
        ensure!(
            first <= last,
            "The {what} range {part} runs backwards; write it as {last}-{first}"
        );
        ensure!(
            last <= count,
            "There is no {what} {last}: the file has {count} {what}(s)"
        );
        for index in first - 1..last {
            if !out.contains(&index) {
                out.push(index);
            }
        }
    }
    ensure!(!out.is_empty(), "Choose at least one {what}");
    Ok(out)
}

fn parse_crop(text: &str) -> Result<Option<Crop>> {
    let lower = text.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" | "auto" | "automatic" => Ok(None),
        "full" | "page" | "full-page" => Ok(Some(Crop::FULL)),
        _ => {
            let values: Vec<f32> = lower
                .split(',')
                .map(|v| v.trim().parse::<f32>())
                .collect::<Result<_, _>>()
                .map_err(|_| anyhow!("Write the crop as auto, full, or x,y,w,h fractions of the page such as 0,0,0.5,1"))?;
            let [x, y, w, h] = values[..] else {
                bail!("A crop needs four numbers: x,y,w,h");
            };
            ensure!(
                [x, y, w, h].iter().all(|v| (0. ..=1.).contains(v)) && w > 0. && h > 0.,
                "Crop values are fractions of the page from 0 to 1, such as 0,0,0.5,1 for the left half"
            );
            Ok(Some(
                Crop {
                    x,
                    y,
                    w,
                    h,
                    angle: 0.,
                }
                .bounded(),
            ))
        }
    }
}

/// How to straighten pages, from `--straighten`; `automatic` says the crop is automatic.
fn parse_straighten(text: Option<&str>, automatic: bool) -> Result<Straighten> {
    let Some(text) = text.map(|t| t.trim().to_ascii_lowercase()) else {
        return Ok(if automatic {
            Straighten::Auto
        } else {
            Straighten::Off
        });
    };
    match text.as_str() {
        "auto" | "automatic" | "on" => Ok(Straighten::Auto),
        "off" | "none" | "no" => Ok(Straighten::Off),
        degrees => {
            let angle = degrees
                .trim_end_matches('°')
                .parse::<f32>()
                .ok()
                .filter(|a| a.is_finite() && a.abs() <= 360.);
            let angle = angle.ok_or_else(|| {
                anyhow!("Write --straighten as auto, off, or degrees clockwise such as -3.5 or 90")
            })?;
            Ok(Straighten::Angle(angle))
        }
    }
}

/// The crop to use on `page`: the automatic one when `choice` is `None`, otherwise the
/// chosen one turned as `straighten` says.
fn crop_for(
    page: &Page,
    choice: Option<Crop>,
    straighten: Straighten,
    settings: &Settings,
) -> (Crop, Option<Detection>) {
    match choice {
        None => {
            let found = detection::detect_page(page, detection::target(settings), straighten);
            (found.proposed, Some(found))
        }
        Some(crop) => {
            let angle = match straighten {
                Straighten::Auto => crate::straighten::estimate(&page.image).unwrap_or(0.),
                Straighten::Off => 0.,
                Straighten::Angle(angle) => angle,
            };
            (
                Crop {
                    angle: crate::straighten::normalized(angle),
                    ..crop
                },
                None,
            )
        }
    }
}

fn parse_raw(text: Option<&str>) -> Result<Option<RawLanguage>> {
    match text.map(|t| t.trim().to_ascii_lowercase()) {
        None => Ok(None),
        Some(t) if t.is_empty() || t == "none" || t == "driver" => Ok(None),
        Some(t) => RawLanguage::from_extension(&t)
            .map(Some)
            .ok_or_else(|| anyhow!("The printer language must be zpl or tspl (got \"{t}\")")),
    }
}

/// Find label stock by product number or name. The best match wins; an unclear query is
/// refused with the matches, so a wrong size never prints.
pub fn find_stock(query: &str) -> Result<&'static Stock> {
    let found = stock::search(query, |s| s);
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let wanted = squash(query);
    if let Some(exact) = found.iter().find(|s| {
        squash(s.product) == wanted
            || squash(&s.title()) == wanted
            || s.product.split(['/', ',']).any(|p| squash(p) == wanted)
    }) {
        return Ok(exact);
    }
    match found.as_slice() {
        [] => bail!(
            "No label stock matches \"{query}\". Try `thermalprint stock {query}` with fewer words"
        ),
        [one] => Ok(one),
        many => bail!(
            "\"{query}\" matches {} stocks, such as {}. Use the full product number",
            many.len(),
            many.iter()
                .take(5)
                .map(|s| s.title())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

// ---------------------------------------------------------------------------------------
// Printers and settings.

fn media_json(printer: &Printer) -> Vec<Value> {
    let mut media: Vec<Value> = printer
        .media
        .iter()
        .map(|code| {
            let size = printer.media_sizes.get(code);
            json!({
                "code": code,
                "label": printer.media_label(code),
                "width_mm": size.map(|s| round1(s.0)),
                "height_mm": size.map(|s| round1(s.1)),
            })
        })
        .collect();
    if printer.custom_media {
        media.push(json!({"code": "Custom", "label": printer.media_label("Custom")}));
    }
    media
}

fn round1(value: f32) -> f64 {
    (f64::from(value) * 10.).round() / 10.
}

/// Every printer the system offers, with its media and the app's saved choices for it.
pub fn printers() -> Result<Value> {
    let settings = Settings::load();
    let printers = printing::discover()?;
    Ok(json!({
        "printers": printers.iter().map(|p| {
            let saved = settings.profiles.get(&p.name);
            json!({
                "name": p.name,
                "default": p.is_default,
                "chosen_in_app": settings.printer == p.name,
                "description": p.description,
                "kind": printing::thermal_hint(p),
                "problem": p.problem,
                "resolutions": p.resolutions,
                "media": media_json(p),
                "saved": saved.map(|s| json!({
                    "media": s.media,
                    "dpi": s.dpi,
                    "width_mm": round1(s.width_mm),
                    "height_mm": round1(s.height_mm),
                    "offset_x_mm": s.offset_x_mm,
                    "offset_y_mm": s.offset_y_mm,
                    "safe_margin_mm": s.safe_margin_mm,
                })),
                "stock_profiles": settings.stock_profiles.iter()
                    .filter(|(_, profile)| profile.printer == p.name)
                    .map(|(key, _)| crate::settings::stock_display_name(key))
                    .collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    }))
}

fn pick_printer(printers: &[Printer], wanted: Option<&str>, chosen: &str) -> Result<Printer> {
    ensure!(
        !printers.is_empty(),
        "{}",
        printing::platform_message(
            "No printers found. Add the printer in your system's printer settings (CUPS) first.",
            "No printers found. Add the printer in Windows Settings > Printers & scanners first."
        )
    );
    let names = || {
        printers
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some(wanted) = wanted.map(str::trim).filter(|w| !w.is_empty()) {
        if let Some(p) = printers.iter().find(|p| p.name == wanted) {
            return Ok(p.clone());
        }
        if let Some(p) = printers
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(wanted))
        {
            return Ok(p.clone());
        }
        let lower = wanted.to_lowercase();
        let partial: Vec<&Printer> = printers
            .iter()
            .filter(|p| p.name.to_lowercase().contains(&lower))
            .collect();
        return match partial.as_slice() {
            [one] => Ok((*one).clone()),
            [] => bail!("No printer is called \"{wanted}\". Printers: {}", names()),
            _ => bail!(
                "\"{wanted}\" matches several printers: {}. Use the full name",
                partial
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
    }
    if let Some(p) = printers.iter().find(|p| p.name == chosen) {
        return Ok(p.clone());
    }
    if let Some(p) = printers.iter().find(|p| p.is_default) {
        return Ok(p.clone());
    }
    if let [one] = printers {
        return Ok(one.clone());
    }
    bail!("Choose a printer with --printer. Printers: {}", names())
}

/// What a job will use: the settings it prints with, the printer, and notes worth showing.
struct Job {
    settings: Settings,
    printer: Printer,
    notes: Vec<String>,
}

/// The settings for a job: the app's saved settings, switched to the chosen printer and
/// its saved profile, then the options given. `label` is a design's paper size; imports
/// use the label size in the settings.
fn prepare_job(
    options: &JobOptions,
    printers: &[Printer],
    label: Option<(f32, f32)>,
) -> Result<Job> {
    let mut settings = Settings::load();
    let printer = pick_printer(printers, options.printer.as_deref(), &settings.printer)?;
    let mut notes = Vec::new();
    if settings.printer != printer.name {
        settings.switch_printer(&printer.name);
    }
    if let Some(name) = options.profile.as_deref() {
        let profile = settings
            .stock_profiles
            .iter()
            .find(|(key, profile)| {
                profile.printer == printer.name
                    && crate::settings::stock_display_name(key).eq_ignore_ascii_case(name.trim())
            })
            .map(|(_, profile)| profile.settings.clone())
            .ok_or_else(|| {
                anyhow!(
                    "{} has no saved stock profile called \"{name}\". Save one in the app's Print Center first",
                    printer.name
                )
            })?;
        settings.apply_profile(&profile);
    }
    let mut size_given = false;
    if let Some(size) = options.size.as_deref() {
        let (w, h) = parse_size(size)?;
        (settings.width_mm, settings.height_mm) = (w, h);
        size_given = true;
    }
    if let Some(query) = options.stock.as_deref() {
        let stock = find_stock(query)?;
        if !matches!(stock.form, Form::Sheet { .. }) {
            let (w, h) = stock.layout().paper_mm;
            (settings.width_mm, settings.height_mm) = (w, h);
            size_given = true;
        }
    }
    if let Some((w, h)) = label {
        (settings.width_mm, settings.height_mm) = (w, h);
    }
    if let Some(media) = options.media.as_deref().map(str::trim) {
        let code = if media.eq_ignore_ascii_case("custom") {
            "Custom".to_owned()
        } else {
            printer
                .media
                .iter()
                .find(|code| code.as_str() == media)
                .or_else(|| printer.media.iter().find(|c| c.eq_ignore_ascii_case(media)))
                .or_else(|| {
                    printer
                        .media
                        .iter()
                        .find(|c| printer.media_label(c).eq_ignore_ascii_case(media))
                })
                .cloned()
                .ok_or_else(|| {
                    anyhow!(
                        "{} has no media \"{media}\". Its media: {}",
                        printer.name,
                        printer.media.join(", ")
                    )
                })?
        };
        settings.media = code;
    } else if size_given || label.is_some() || settings.media.is_empty() {
        // Match the label size, as the app does when the size changes.
        let offered = settings.media == "Custom" && printer.custom_media
            || printer.media.contains(&settings.media);
        let fits = offered
            && printer
                .media_mismatch(&settings.media, settings.width_mm, settings.height_mm)
                .is_none();
        if !fits {
            match printer.matching_media(settings.width_mm, settings.height_mm) {
                Some(media) => settings.media = media,
                None if offered => notes.push(format!(
                    "No media of {} matches {:.1} × {:.1} mm; the label is scaled to fit {}",
                    printer.name,
                    settings.width_mm,
                    settings.height_mm,
                    printer.media_label(&settings.media)
                )),
                None => bail!(
                    "Choose media with --media. {} offers: {}",
                    printer.name,
                    printer.media.join(", ")
                ),
            }
        }
    }
    if label.is_none()
        && settings.media != "Custom"
        && let Ok((w, h)) = printer.selected_media_size(&settings)
    {
        (settings.width_mm, settings.height_mm) = (w, h);
    }
    if let Some(dpi) = options.dpi {
        ensure!(
            [203, 300, 600].contains(&dpi),
            "The resolution must be 203, 300 or 600 dpi"
        );
        settings.dpi = dpi;
    }
    apply_import_options(&mut settings, options)?;
    let copies = options.copies.unwrap_or(1);
    ensure!(
        (1..=999).contains(&copies),
        "Copies must be between 1 and 999"
    );
    settings.copies = copies;
    if options.no_footer {
        settings.footer = crate::footer::Footer::default();
    }
    if let Some(problem) = &printer.problem {
        notes.push(format!("{}: {problem}", printer.name));
    }
    Ok(Job {
        settings,
        printer,
        notes,
    })
}

fn apply_import_options(settings: &mut Settings, options: &JobOptions) -> Result<()> {
    if let Some(rotation) = options.rotation {
        ensure!(
            rotation % 90 == 0 && rotation < 360,
            "The rotation must be 0, 90, 180 or 270"
        );
        settings.rotation = rotation;
    }
    if let Some(scale) = options.scale.as_deref() {
        let lower = scale.trim().to_ascii_lowercase();
        match lower.as_str() {
            "fit" => settings.scale = Scale::Fit,
            "actual" => settings.scale = Scale::Actual,
            number => {
                let percent: f32 = number
                    .trim_end_matches('%')
                    .trim()
                    .parse()
                    .ok()
                    .filter(|p: &f32| (10. ..=400.).contains(p))
                    .ok_or_else(|| {
                        anyhow!("The scale must be fit, actual, or 10 to 400 percent")
                    })?;
                settings.scale = Scale::Custom;
                settings.scale_percent = percent;
            }
        }
    }
    Ok(())
}

/// Settings for previews and exports, which need no printer: the saved settings with the
/// size, resolution and import options given.
fn offline_settings(options: &JobOptions) -> Result<Settings> {
    let mut settings = Settings::load();
    if let Some(size) = options.size.as_deref() {
        (settings.width_mm, settings.height_mm) = parse_size(size)?;
    }
    if let Some(query) = options.stock.as_deref() {
        let stock = find_stock(query)?;
        if !matches!(stock.form, Form::Sheet { .. }) {
            (settings.width_mm, settings.height_mm) = stock.layout().paper_mm;
        }
    }
    if let Some(dpi) = options.dpi {
        ensure!(
            [203, 300, 600].contains(&dpi),
            "The resolution must be 203, 300 or 600 dpi"
        );
        settings.dpi = dpi;
    }
    apply_import_options(&mut settings, options)?;
    settings.footer = crate::footer::Footer::default();
    Ok(settings)
}

/// The app's saved settings, without history and queue details.
pub fn show_settings() -> Result<Value> {
    let s = Settings::load();
    Ok(json!({
        "settings_file": directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
            .map(|p| p.config_dir().join("settings.json")),
        "printer": s.printer,
        "media": s.media,
        "dpi": s.dpi,
        "label_width_mm": round1(s.width_mm),
        "label_height_mm": round1(s.height_mm),
        "margin_mm": s.margin_mm,
        "rotation": s.rotation,
        "scale": format!("{:?}", s.scale),
        "scale_percent": s.scale_percent,
        "crop_mode": format!("{:?}", s.mode),
        "offset_x_mm": s.offset_x_mm,
        "offset_y_mm": s.offset_y_mm,
        "safe_margin_mm": s.safe_margin_mm,
        "footer_active": s.footer.is_active(),
        "watch_folder": s.watch_folder,
        "watch_enabled": s.watch_enabled,
        "move_printed": s.move_printed,
        "rename_processed": s.rename_processed,
        "trust_auto_crop": s.trust_auto_crop,
        "auto_print": s.auto_print,
        "auto_print_pattern": s.auto_print_pattern,
        "auto_print_per_minute": s.auto_print_per_minute,
        "saved_printers": s.profiles.keys().collect::<Vec<_>>(),
        "stock_profiles": s.stock_profiles.keys().collect::<Vec<_>>(),
        "templates_folder": crate::user_templates::templates_dir(),
    }))
}

/// The print queue of a printer.
pub fn status(printer: Option<&str>) -> Result<Value> {
    let settings = Settings::load();
    let printers = printing::discover()?;
    let printer = pick_printer(&printers, printer, &settings.printer)?;
    Ok(json!({
        "printer": printer.name,
        "problem": printer.problem,
        "status": printing::job_status(&printer.name)?,
    }))
}

// ---------------------------------------------------------------------------------------
// Labels: rendering.

/// One rendered label, ready to print or save.
struct Rendered {
    output: Output,
    /// For designs sent as printer commands.
    raw: Option<Vec<u8>>,
    description: String,
}

/// Rendered pages of an imported label: page index, crop, and the label.
type ImportPages = Vec<(usize, Crop, Rendered)>;

/// Render the chosen pages of an imported label.
fn render_import(
    path: &Path,
    options: &JobOptions,
    settings: &Settings,
) -> Result<(ImportPages, Vec<String>)> {
    let first =
        document::load(path, 0).with_context(|| format!("Cannot read {}", path.display()))?;
    let pages = parse_list(options.pages.as_deref(), first.count, "page")?;
    ensure!(
        pages.len() <= MAX_LABELS,
        "A command prints at most {MAX_LABELS} labels"
    );
    let crop_choice = parse_crop(options.crop.as_deref().unwrap_or("auto"))?;
    let straighten = parse_straighten(options.straighten.as_deref(), crop_choice.is_none())?;
    let mut notes = Vec::new();
    let mut rendered = Vec::new();
    for index in pages {
        let page = if index == 0 {
            first.clone()
        } else {
            document::load(path, index)?
        };
        let name = page_name(path, index, first.count);
        let crop = match crop_for(&page, crop_choice, straighten, settings) {
            (crop, None) => crop,
            (_, Some(found)) => {
                if found.needs_review && !options.force && !settings.trust_auto_crop {
                    bail!(
                        "The automatic crop of {name} is unsure: {} Look at it with `thermalprint preview`, then use --crop full, --crop x,y,w,h, or --force",
                        found.message
                    );
                }
                if found.needs_review {
                    notes.push(format!("{name}: {}", found.message));
                }
                found.proposed
            }
        };
        let output = layout::render(&page, crop, settings)?;
        if output.clipped {
            bail!(
                "{name}: {}",
                output
                    .clipping_message()
                    .unwrap_or("content would be clipped")
            );
        }
        notes.extend(output.warnings.iter().map(|w| format!("{name}: {w}")));
        rendered.push((
            index,
            crop,
            Rendered {
                output,
                raw: None,
                description: name,
            },
        ));
    }
    Ok((rendered, notes))
}

fn page_name(path: &Path, index: usize, count: usize) -> String {
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if count > 1 {
        format!("{file} page {}", index + 1)
    } else {
        file
    }
}

/// The labels a design makes with the options: one, a number range, or a row per data row.
/// Every placeholder must have a value, and every label must render, before any prints.
fn design_labels(doc: &LabelDocument, options: &JobOptions) -> Result<Vec<LabelDocument>> {
    let mut doc = doc.clone();
    if let Some(start) = options.serial_start {
        doc.serial_number = start;
    }
    if !options.values.is_empty() {
        let table = Table {
            headers: options.values.keys().cloned().collect(),
            rows: vec![options.values.values().cloned().collect()],
        };
        let serial = doc.serial_number;
        doc = batch::apply_row(&doc, &table, 0);
        doc.serial_number = serial;
    }
    let labels: Vec<LabelDocument> = if let Some(path) = &options.data {
        let table = read_table(path, options.sheet.as_deref())?;
        let found = batch::compare(&doc, &table);
        ensure!(
            found.missing.is_empty(),
            "The data file has no column for {}. Its columns: {}",
            found.missing.join(", "),
            table.headers.join(", ")
        );
        let rows = parse_list(options.rows.as_deref(), table.rows.len(), "row")?;
        rows.iter()
            .enumerate()
            .map(|(n, &row)| {
                let mut label = batch::apply_row(&doc, &table, row);
                // Serial numbers count the labels printed, not the rows skipped.
                label.serial_number = doc.serial_number.saturating_add(n as u64);
                label
            })
            .collect()
    } else {
        let count = options.count.unwrap_or(1).max(1) as usize;
        (0..count)
            .map(|i| batch::apply_range(&doc, doc.serial_number, 1, i))
            .collect()
    };
    ensure!(!labels.is_empty(), "There is nothing to print");
    ensure!(
        labels.len() <= MAX_LABELS,
        "A command prints at most {MAX_LABELS} labels; print the rest with --rows or another run"
    );
    let missing = batch::variables(&labels[0]);
    ensure!(
        missing.is_empty(),
        "Give a value for {} with --set NAME=VALUE (values in MCP), or a data file with --data",
        missing
            .iter()
            .map(|m| format!("${{{m}}}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(labels)
}

fn read_table(path: &Path, sheet: Option<&str>) -> Result<Table> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let workbook = batch::is_workbook(&name);
    let limit = if workbook {
        batch::MAX_WORKBOOK_BYTES
    } else {
        batch::MAX_BYTES
    };
    let size = std::fs::metadata(path)
        .with_context(|| format!("Cannot read {}", path.display()))?
        .len();
    ensure!(
        size as usize <= limit,
        "{name} is larger than {} MB",
        limit / 1_000_000
    );
    let bytes = std::fs::read(path)?;
    if workbook {
        let sheets = batch::workbook_sheets(&bytes)?;
        let chosen = match sheet {
            Some(wanted) => sheets
                .iter()
                .find(|s| s.eq_ignore_ascii_case(wanted.trim()))
                .cloned()
                .ok_or_else(|| {
                    anyhow!(
                        "{name} has no sheet \"{wanted}\". Sheets: {}",
                        sheets.join(", ")
                    )
                })?,
            None => sheets
                .first()
                .cloned()
                .ok_or_else(|| anyhow!("{name} has no sheets"))?,
        };
        batch::parse_workbook(&bytes, &chosen)
    } else {
        batch::parse_table(&bytes)
    }
}

/// The distance the footer keeps from the edges, as in the Designer.
fn footer_edge(settings: &Settings, printer: Option<&Printer>) -> f32 {
    let border = printer
        .and_then(|p| p.printable_margins_mm(&settings.media))
        .map_or(0., |(left, _, right, bottom)| left.max(right).max(bottom));
    settings.safe_margin_mm.max(border)
}

fn render_design(
    labels: &[LabelDocument],
    settings: &Settings,
    edge: f32,
    raw: Option<RawLanguage>,
) -> Result<Vec<Rendered>> {
    // Codes that overlap other objects may not scan, so the Designer will not print them.
    let (_, overlaps) = design_render::render_preview(&labels[0], settings.dpi)?;
    if let Some(warning) = design_render::overlap_warning(&labels[0], &overlaps) {
        bail!("{warning}");
    }
    batch::preflight_with("Label", labels.len(), settings.dpi, |i| labels[i].clone())
        .map_err(|problems| anyhow!("Nothing was printed. {}", problems.join(" · ")))?;
    labels
        .iter()
        .enumerate()
        .map(|(n, label)| {
            let output =
                design_render::render_with_footer(label, settings.dpi, &settings.footer, edge)?;
            let raw = raw
                .map(|language| {
                    language.encode_for_print(label, settings.dpi, &settings.footer, edge)
                })
                .transpose()?;
            Ok(Rendered {
                output,
                raw,
                description: if labels.len() > 1 {
                    format!("{} #{}", label.title, n + 1)
                } else {
                    label.title.clone()
                },
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------
// Labels: printing.

/// Print label files: PDFs, images and ZPL files are cropped and fitted as in Import &
/// Convert; `.thermalprint` designs print as in the Label Designer.
pub fn print(paths: &[PathBuf], options: &JobOptions) -> Result<Value> {
    ensure!(!paths.is_empty(), "Name at least one label file to print");
    let sources = paths
        .iter()
        .map(|p| source(p))
        .collect::<Result<Vec<_>>>()?;
    let printers = printing::discover()?;
    let mut reports = Vec::new();
    let mut total = 0;
    for source in sources {
        let report = match source {
            Source::Import(path) => print_import(&path, options, &printers)?,
            Source::Design(path, doc) => print_design(&path, &doc, options, &printers)?,
        };
        total += report["labels"].as_u64().unwrap_or(0);
        reports.push(report);
    }
    Ok(json!({
        "dry_run": options.dry_run,
        "labels": total,
        "files": reports,
    }))
}

fn print_import(path: &Path, options: &JobOptions, printers: &[Printer]) -> Result<Value> {
    ensure!(
        options.data.is_none()
            && options.values.is_empty()
            && options.count.is_none()
            && options.raw.is_none(),
        "--set, --data, --count and --raw are for .thermalprint designs; {} is an imported label",
        path.display()
    );
    let job = prepare_job(options, printers, None)?;
    let (rendered, mut notes) = render_import(path, options, &job.settings)?;
    notes.splice(0..0, job.notes.clone());
    let mut sent = Vec::new();
    if !options.dry_run {
        for (index, crop, label) in &rendered {
            let result = printing::submit(&label.output, &job.settings, &job.printer)
                .with_context(|| format!("Stopped at {}", label.description))?;
            crate::history::record(
                crate::history::import_entry(
                    path,
                    *index,
                    &job.settings.printer,
                    job.settings.copies,
                )
                .with_settings(&job.settings, Some(*crop)),
            );
            sent.push(result);
        }
    }
    Ok(json!({
        "file": path,
        "kind": "import",
        "printer": job.printer.name,
        "media": job.settings.media,
        "dpi": job.settings.dpi,
        "copies": job.settings.copies,
        "labels": rendered.len(),
        "pages": rendered.iter().map(|(i, _, _)| i + 1).collect::<Vec<_>>(),
        "size_mm": rendered.first().map(|(_, _, r)| [round1(r.output.width_mm), round1(r.output.height_mm)]),
        "submitted": sent,
        "notes": notes,
    }))
}

fn print_design(
    path: &Path,
    doc: &LabelDocument,
    options: &JobOptions,
    printers: &[Printer],
) -> Result<Value> {
    ensure!(
        options.pages.is_none() && options.crop.is_none() && options.straighten.is_none(),
        "--pages, --crop and --straighten are for imported labels; {} is a design",
        path.display()
    );
    let raw = parse_raw(options.raw.as_deref())?;
    let labels = design_labels(doc, options)?;
    let sheet = sheet_stock(options)?;
    let paper = match &sheet {
        Some((_, spec)) => spec.page.size_mm(),
        None => labels[0].paper_size_mm(),
    };
    let job = prepare_job(options, printers, Some(paper))?;
    let edge = footer_edge(&job.settings, Some(&job.printer));
    let mut notes = job.notes.clone();
    if let Some(warning) = job
        .printer
        .media_mismatch(&job.settings.media, paper.0, paper.1)
    {
        notes.push(warning);
    }
    let printed_count;
    let mut sent = Vec::new();
    if let Some((stock, spec)) = sheet {
        ensure!(
            raw.is_none(),
            "Sheets print through the printer driver, not as {}",
            raw.map(|r| r.name()).unwrap_or_default()
        );
        let rendered = render_design(&labels, &job.settings, edge, None)?;
        let outputs: Vec<Output> = rendered.into_iter().map(|r| r.output).collect();
        let pages = crate::sheet::compose(&outputs, &spec)?;
        notes.push(format!(
            "{} label(s) on {} sheet(s) of {}",
            labels.len(),
            pages.len(),
            stock.title()
        ));
        if !options.dry_run {
            for (n, page) in pages.iter().enumerate() {
                sent.push(
                    printing::submit(page, &job.settings, &job.printer).with_context(|| {
                        format!("Stopped at sheet {} of {}", n + 1, pages.len())
                    })?,
                );
            }
        }
        printed_count = labels.len();
    } else {
        let rendered = render_design(&labels, &job.settings, edge, raw)?;
        if !options.dry_run {
            for label in &rendered {
                let result = match (&label.raw, raw) {
                    (Some(bytes), Some(language)) => {
                        printing::submit_raw(bytes, language, &job.settings, &job.printer)
                    }
                    _ => printing::submit(&label.output, &job.settings, &job.printer),
                }
                .with_context(|| format!("Stopped at {}", label.description))?;
                sent.push(result);
            }
        }
        printed_count = rendered.len();
    }
    let mut next_serial = None;
    if !options.dry_run {
        let mut entry = crate::history::design_entry(
            doc,
            Some(path),
            &job.settings.printer,
            job.settings.copies,
        )
        .with_settings(&job.settings, None)
        .with_raw(raw);
        if labels.len() > 1 || !options.values.is_empty() || options.temporary_design {
            // A run or filled-in label is not the saved design, so keep what printed.
            entry.design = Some(labels[0].clone());
            entry.source = None;
            entry.fingerprint = None;
            if labels.len() > 1 {
                entry.title = format!("{} · batch of {}", doc.title, labels.len());
            }
        }
        crate::history::record(entry);
        // Continue the serial number after the last label, as the Designer does.
        if doc.uses_serial() && !doc.keep_serial && !options.keep_serial {
            let start = labels[0].serial_number;
            let next = LabelDocument::serial_after(start, 1, printed_count as u64);
            if next != doc.serial_number {
                let mut saved = doc.clone();
                saved.serial_number = next;
                saved.save(path).with_context(|| {
                    format!(
                        "Printed, but could not save the next serial number in {}",
                        path.display()
                    )
                })?;
                next_serial = Some(next);
            }
        }
    }
    Ok(json!({
        "file": path,
        "kind": "design",
        "title": doc.title,
        "printer": job.printer.name,
        "media": job.settings.media,
        "dpi": job.settings.dpi,
        "copies": job.settings.copies,
        "printer_language": raw.map(|r| r.name()),
        "labels": printed_count,
        "size_mm": [round1(paper.0), round1(paper.1)],
        "first_serial": doc.uses_serial().then_some(labels[0].serial_number),
        "next_serial": next_serial,
        "submitted": sent,
        "notes": notes,
    }))
}

fn sheet_stock(options: &JobOptions) -> Result<Option<(&'static Stock, crate::sheet::SheetSpec)>> {
    let Some(query) = options.stock.as_deref() else {
        return Ok(None);
    };
    let stock = find_stock(query)?;
    Ok(stock.sheet_spec().map(|spec| (stock, spec)))
}

/// Print the alignment test page that Print Center offers.
pub fn alignment_test(options: &JobOptions) -> Result<Value> {
    let printers = printing::discover()?;
    let job = prepare_job(options, &printers, None)?;
    let output = printing::alignment_test_output(&job.settings, &job.printer)?;
    let sent = if options.dry_run {
        None
    } else {
        Some(printing::submit(&output, &job.settings, &job.printer)?)
    };
    Ok(json!({
        "printer": job.printer.name,
        "media": job.settings.media,
        "size_mm": [round1(output.width_mm), round1(output.height_mm)],
        "dry_run": options.dry_run,
        "submitted": sent,
        "notes": job.notes,
    }))
}

// ---------------------------------------------------------------------------------------
// Labels: previews, exports and information.

/// The labels a file makes, rendered without a printer, for previews and exports.
fn render_offline(path: &Path, options: &JobOptions) -> Result<(Vec<Rendered>, Vec<String>)> {
    let settings = offline_settings(options)?;
    match source(path)? {
        Source::Import(path) => {
            let preview = JobOptions {
                force: true,
                ..options.clone()
            };
            let (rendered, notes) = render_import(&path, &preview, &settings)?;
            Ok((rendered.into_iter().map(|(_, _, r)| r).collect(), notes))
        }
        Source::Design(_, doc) => {
            let labels = design_labels(&doc, options)?;
            let raw = parse_raw(options.raw.as_deref())?;
            let mut rendered = render_design(&labels, &settings, 0., None)?;
            if let Some(language) = raw {
                for (label, doc) in rendered.iter_mut().zip(&labels) {
                    label.raw = Some(language.encode(doc, settings.dpi)?);
                }
            }
            if let Some((_, spec)) = sheet_stock(options)? {
                let outputs: Vec<Output> = rendered.into_iter().map(|r| r.output).collect();
                let pages = crate::sheet::compose(&outputs, &spec)?;
                let count = pages.len();
                rendered = pages
                    .into_iter()
                    .enumerate()
                    .map(|(n, output)| Rendered {
                        output,
                        raw: None,
                        description: format!("sheet {} of {count}", n + 1),
                    })
                    .collect();
            }
            Ok((rendered, vec![]))
        }
    }
}

/// Save labels as PNG, PDF, SVG, ZPL or TSPL. Several labels are numbered `name-1.png`, ….
pub fn export(path: &Path, output: &Path, options: &JobOptions) -> Result<Value> {
    let extension = output
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    ensure!(
        ["png", "pdf", "svg", "zpl", "tspl"].contains(&extension.as_str()),
        "Name the output file .png, .pdf, .svg, .zpl or .tspl"
    );
    let language = RawLanguage::from_extension(&extension);
    let options = JobOptions {
        raw: language.map(|l| l.extension().to_owned()),
        ..options.clone()
    };
    let (rendered, notes) = render_offline(path, &options)?;
    let mut written = Vec::new();
    for (n, label) in rendered.iter().enumerate() {
        let target = if rendered.len() == 1 {
            output.to_owned()
        } else {
            let stem = output
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "label".into());
            output.with_file_name(format!("{stem}-{}.{extension}", n + 1))
        };
        match language {
            Some(language) => {
                let bytes = match &label.raw {
                    Some(bytes) => bytes.clone(),
                    None => match language {
                        RawLanguage::Zpl => crate::zpl::encode_output(&label.output)?,
                        RawLanguage::Tspl => crate::tspl::encode_output(&label.output)?,
                    },
                };
                std::fs::write(&target, bytes)
                    .with_context(|| format!("Cannot write {}", target.display()))?;
            }
            None => export::save(&label.output, &target)
                .with_context(|| format!("Cannot write {}", target.display()))?,
        }
        written.push(target);
    }
    Ok(json!({
        "file": path,
        "written": written,
        "size_mm": rendered.first().map(|r| [round1(r.output.width_mm), round1(r.output.height_mm)]),
        "notes": notes,
    }))
}

/// A PNG of the first label a file makes, made small enough to show in a chat, with what
/// it is. The PNG is base64 under `png_base64`.
pub fn preview(path: &Path, options: &JobOptions, max_pixels: u32) -> Result<Value> {
    let (rendered, notes) = render_offline(path, options)?;
    let first = rendered
        .first()
        .ok_or_else(|| anyhow!("There is nothing to preview"))?;
    let image = &first.output.image;
    let small = if image.width().max(image.height()) > max_pixels {
        image::imageops::thumbnail(
            image,
            (image.width() * max_pixels / image.width().max(image.height())).max(1),
            (image.height() * max_pixels / image.width().max(image.height())).max(1),
        )
    } else {
        image.clone()
    };
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(small)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    use base64::Engine as _;
    Ok(json!({
        "file": path,
        "label": first.description,
        "labels": rendered.len(),
        "size_mm": [round1(first.output.width_mm), round1(first.output.height_mm)],
        "dpi": first.output.dpi,
        "notes": notes,
        "png_base64": base64::engine::general_purpose::STANDARD.encode(png),
    }))
}

/// What a label file is: pages, size, crop proposal and ship-to name for imports; size,
/// placeholders and serial number for designs.
pub fn inspect(path: &Path) -> Result<Value> {
    match source(path)? {
        Source::Import(path) => {
            let page = document::load(&path, 0)
                .with_context(|| format!("Cannot read {}", path.display()))?;
            let found = detection::detect_page(&page, None, Straighten::Auto);
            let ship_to = std::panic::catch_unwind(|| crate::ship_to::name_in_file(&path))
                .ok()
                .flatten();
            Ok(json!({
                "file": path,
                "kind": "import",
                "format": path.extension().map(|e| e.to_string_lossy().to_lowercase()),
                "pages": page.count,
                "page_size_mm": [round1(page.width_mm), round1(page.height_mm)],
                "automatic_crop": {
                    "x": found.proposed.x, "y": found.proposed.y,
                    "w": found.proposed.w, "h": found.proposed.h,
                    "straighten_degrees": found.proposed.angle,
                    "needs_review": found.needs_review,
                    "message": found.message,
                },
                "ship_to_name": ship_to,
            }))
        }
        Source::Design(path, doc) => {
            let (w, h) = doc.paper_size_mm();
            Ok(json!({
                "file": path,
                "kind": "design",
                "title": doc.title,
                "size_mm": [round1(doc.width_mm), round1(doc.height_mm)],
                "paper_mm": [round1(w), round1(h)],
                "rotated_printing": doc.rotated_printing,
                "round": doc.shape == design::LabelShape::Circle,
                "continuous": doc.auto_length,
                "objects": doc.objects.iter().map(|o| json!({
                    "id": o.id,
                    "type": o.display_name(),
                    "x_mm": round1(o.x_mm), "y_mm": round1(o.y_mm),
                    "width_mm": round1(o.width_mm), "height_mm": round1(o.height_mm),
                    "content": match &o.element {
                        Element::Text { text, .. } => Some(text.clone()),
                        Element::Barcode { data, .. } | Element::Qr { data } => Some(data.clone()),
                        _ => None,
                    },
                })).collect::<Vec<_>>(),
                "variables": batch::variables(&doc),
                "uses_serial": doc.uses_serial(),
                "serial_number": doc.serial_number,
                "keep_serial": doc.keep_serial,
            }))
        }
    }
}

/// The recipient name on a shipping label, as "Name processed labels by date and
/// recipient" reads it.
pub fn ship_to(path: &Path) -> Result<Value> {
    ensure!(path.is_file(), "{} is not a file", path.display());
    let name = std::panic::catch_unwind(|| crate::ship_to::name_in_file(path))
        .ok()
        .flatten();
    let stem = name
        .as_deref()
        .and_then(|n| crate::ship_to::file_stem(&crate::ship_to::today(), n));
    Ok(json!({
        "file": path,
        "ship_to_name": name,
        "processed_name": stem.map(|s| format!(
            "{s}{}",
            path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
        )),
    }))
}

// ---------------------------------------------------------------------------------------
// Stock, templates and new designs.

/// Label stock that matches a product number, brand, use or size.
pub fn stock_search(query: &str) -> Value {
    let found = stock::search(query, |s| s);
    json!({
        "query": query,
        "matches": found.len(),
        "stock": found.iter().take(100).map(|s| {
            let layout = s.layout();
            json!({
                "name": s.title(),
                "brand": s.brand,
                "product": s.product,
                "use": s.used_for.name(),
                "size": s.size_text(),
                "width_mm": round1(s.width_mm),
                "length_mm": round1(s.length_mm),
                "form": match s.form {
                    Form::Roll => "roll",
                    Form::Continuous => "continuous",
                    Form::Round => "round",
                    Form::Sheet { .. } => "sheet",
                },
                "rotated_printing": layout.rotated_printing,
                "sheet": s.sheet_spec().map(|spec| json!({
                    "page_mm": [round1(spec.page.width_mm), round1(spec.page.height_mm)],
                    "columns": spec.columns,
                    "rows": spec.rows,
                })),
            })
        }).collect::<Vec<_>>(),
    })
}

/// Built-in templates and the templates saved in the app.
pub fn templates() -> Value {
    json!({
        "built_in": design::TEMPLATES.iter().enumerate().map(|(i, t)| json!({
            "number": i + 1,
            "name": t.name,
            "description": t.description,
            "size_mm": [round1(t.width_mm), round1(t.height_mm)],
        })).collect::<Vec<_>>(),
        "saved": crate::user_templates::list().iter().map(|t| json!({
            "name": t.name,
            "path": t.path,
        })).collect::<Vec<_>>(),
        "templates_folder": crate::user_templates::templates_dir(),
    })
}

/// One object for [`new_design`]. Without a position, objects are stacked down the label.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewObject {
    /// `text`, `barcode` or `qr`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The text, or the barcode or QR contents. `${name}` makes a placeholder.
    pub content: String,
    /// Barcodes: `code128` (default), `code39`, `code93`, `ean13`, `ean8`, `upca`, `itf`,
    /// `codabar`, `datamatrix`, `gs1-128`, `gs1-datamatrix`.
    pub barcode: Option<String>,
    /// Text size in points; the text also shrinks to fit its box. Default 24.
    pub font_pt: Option<f32>,
    pub bold: bool,
    /// Text: `left`, `center` (default) or `right`.
    pub align: Option<String>,
    pub x_mm: Option<f32>,
    pub y_mm: Option<f32>,
    pub width_mm: Option<f32>,
    pub height_mm: Option<f32>,
}

/// What a new design starts from.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewDesign {
    /// A built-in template by name or number, or the path of a saved template.
    pub template: Option<String>,
    /// Label stock by product number; sets the size, shape and rotation.
    pub stock: Option<String>,
    /// A label size such as `2x1in` or `50x25mm`.
    pub size: Option<String>,
    pub title: Option<String>,
    pub objects: Vec<NewObject>,
    /// Replace an existing file.
    pub overwrite: bool,
}

pub fn barcode_kind(name: Option<&str>) -> Result<BarcodeKind> {
    let squashed: String = name
        .unwrap_or("code128")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    Ok(match squashed.as_str() {
        "code128" | "128" => BarcodeKind::Code128,
        "code39" | "39" => BarcodeKind::Code39,
        "code93" | "93" => BarcodeKind::Code93,
        "ean13" => BarcodeKind::Ean13,
        "ean8" => BarcodeKind::Ean8,
        "upca" | "upc" => BarcodeKind::UpcA,
        "itf" | "interleaved2of5" => BarcodeKind::Itf,
        "codabar" => BarcodeKind::Codabar,
        "datamatrix" => BarcodeKind::DataMatrix,
        "gs1128" => BarcodeKind::Gs1128,
        "gs1datamatrix" => BarcodeKind::Gs1DataMatrix,
        other => bail!(
            "Unknown barcode type \"{other}\". Use code128, code39, code93, ean13, ean8, upca, itf, codabar, datamatrix, gs1-128 or gs1-datamatrix"
        ),
    })
}

/// Make the document for a new design, without saving it.
pub fn build_design(spec: &NewDesign) -> Result<LabelDocument> {
    let mut doc = if let Some(template) = spec.template.as_deref() {
        let trimmed = template.trim();
        let by_number = trimmed
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=design::TEMPLATES.len()).contains(n))
            .map(|n| n - 1);
        let by_name = design::TEMPLATES.iter().position(|t| {
            let squash = |s: &str| {
                s.chars()
                    .filter(|c| c.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect::<String>()
            };
            squash(t.name) == squash(trimmed)
        });
        if let Some(index) = by_number.or(by_name) {
            design::from_template(index)
        } else if let Some(saved) = crate::user_templates::list()
            .into_iter()
            .find(|t| t.name.eq_ignore_ascii_case(trimmed))
        {
            LabelDocument::load(&saved.path)?
        } else if Path::new(trimmed).is_file() {
            LabelDocument::load(Path::new(trimmed))?
        } else {
            bail!("No template is called \"{template}\". See `thermalprint templates`")
        }
    } else {
        LabelDocument::blank(101.6, 152.4)
    };
    if let Some(query) = spec.stock.as_deref() {
        let stock = find_stock(query)?;
        let layout = stock.layout();
        let (w, h) = layout.paper_mm;
        if layout.rotated_printing {
            (doc.width_mm, doc.height_mm) = (h, w);
        } else {
            (doc.width_mm, doc.height_mm) = (w, h);
        }
        doc.set_rotated_printing(false);
        doc.rotated_printing = layout.rotated_printing;
        doc.auto_length = layout.auto_length;
        if layout.round {
            doc.set_shape(design::LabelShape::Circle);
        }
    }
    if let Some(size) = spec.size.as_deref() {
        (doc.width_mm, doc.height_mm) = parse_size(size)?;
    }
    if let Some(title) = &spec.title {
        doc.title = title.trim().chars().take(100).collect();
    }
    place_objects(&mut doc, &spec.objects)?;
    doc.validate()?;
    Ok(doc)
}

/// Add objects to a design, as `create_design` places them: objects without a position are
/// stacked down the label in order. Returns the ids of the new objects.
pub fn place_objects(doc: &mut LabelDocument, objects: &[NewObject]) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    let margin = (doc.width_mm.min(doc.height_mm) * 0.06).clamp(1.5, 5.);
    let unplaced = objects
        .iter()
        .filter(|o| o.x_mm.is_none() && o.y_mm.is_none())
        .count()
        .max(1) as f32;
    let row = (doc.height_mm - 2. * margin) / unplaced;
    let mut next_y = margin;
    for object in objects {
        let element = match object.kind.trim().to_ascii_lowercase().as_str() {
            "text" => Element::Text {
                text: object.content.clone(),
                font_pt: object.font_pt.unwrap_or(24.).clamp(4., 200.),
                bold: object.bold,
                align: match object
                    .align
                    .as_deref()
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("left") => TextAlign::Left,
                    Some("right") => TextAlign::Right,
                    _ => TextAlign::Center,
                },
            },
            "barcode" => Element::Barcode {
                kind: barcode_kind(object.barcode.as_deref())?,
                data: object.content.clone(),
                show_text: true,
            },
            "qr" | "qrcode" | "qr-code" => Element::Qr {
                data: object.content.clone(),
            },
            other => bail!("Objects are text, barcode or qr (got \"{other}\")"),
        };
        ensure!(
            !object.content.trim().is_empty(),
            "A {} object needs content",
            object.kind
        );
        let placed = object.x_mm.is_some() || object.y_mm.is_some();
        let is_qr = matches!(element, Element::Qr { .. })
            || matches!(
                element,
                Element::Barcode {
                    kind: BarcodeKind::DataMatrix | BarcodeKind::Gs1DataMatrix,
                    ..
                }
            );
        let full_width = doc.width_mm - 2. * margin;
        let height = object.height_mm.unwrap_or(if placed {
            row.min(20.)
        } else {
            (row - 1.).max(3.)
        });
        let width = object.width_mm.unwrap_or(if is_qr {
            height.min(full_width)
        } else {
            full_width
        });
        let height = if is_qr && object.height_mm.is_none() {
            width.min(height)
        } else {
            height
        };
        let x = object.x_mm.unwrap_or((doc.width_mm - width) / 2.).max(0.);
        let y = match object.y_mm {
            Some(y) => y,
            None if placed => margin,
            None => {
                let y = next_y + ((row - 1.).max(3.) - height).max(0.) / 2.;
                next_y += row;
                y
            }
        };
        let id = doc.add(element, x, y, width, height);
        ids.push(id);
        if let Some(added) = doc.objects.iter_mut().find(|o| o.id == id)
            && matches!(added.element, Element::Text { .. })
        {
            added.options.fit = true;
            added.options.wrap = true;
        }
    }
    Ok(ids)
}

/// Save a new design, from a template, stock or size, with optional objects.
pub fn new_design(output: &Path, spec: &NewDesign) -> Result<Value> {
    ensure!(
        design::is_design_path(output),
        "Name the new design with the .thermalprint extension"
    );
    ensure!(
        spec.overwrite || !output.exists(),
        "{} already exists. Choose another name or pass --overwrite",
        output.display()
    );
    let doc = build_design(spec)?;
    doc.save(output)
        .with_context(|| format!("Cannot save {}", output.display()))?;
    let mut info = inspect(output)?;
    info["created"] = json!(true);
    Ok(info)
}

// ---------------------------------------------------------------------------------------
// History.

/// Recent prints, newest first, numbered for `reprint`.
pub fn history(limit: usize) -> Value {
    let entries = crate::history::load();
    json!({
        "entries": entries.iter().take(limit).enumerate().map(|(i, e)| json!({
            "number": i + 1,
            "time": e.time,
            "title": e.title,
            "printer": e.printer,
            "copies": e.copies,
            "kind": match e.kind {
                crate::history::Kind::Import => "import",
                crate::history::Kind::Design => "design",
            },
            "source": e.source,
            "page": e.page + 1,
            "printer_language": e.raw_language().map(|r| r.name()),
            "can_reprint": e.settings.is_some(),
        })).collect::<Vec<_>>(),
        "total": entries.len(),
    })
}

/// Print a history entry again with the settings it printed with, as History's Reprint
/// does. A changed source file is refused, so a different label never prints by mistake.
pub fn reprint_entry(entry: crate::history::Entry, printer: &Printer) -> Result<String> {
    let settings = entry.settings.clone().ok_or_else(|| {
        anyhow!("This history entry has no saved settings. Open the label and print it again")
    })?;
    if let Some(language) = entry.raw_language() {
        let doc = entry.design.as_ref().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::i18n::trf!(
                    "Open this saved design for review before sending raw {value} again.",
                    value = language.name()
                )
            )
        })?;
        let detail = printing::submit_raw(
            &language.encode_for_print(
                doc,
                settings.dpi,
                &settings.footer,
                settings.safe_margin_mm,
            )?,
            language,
            &settings,
            printer,
        )?;
        let mut repeated = entry;
        repeated.time = crate::history::now();
        crate::history::record(repeated);
        return Ok(detail);
    }
    let output = match entry.kind {
        crate::history::Kind::Design => {
            let doc = if let Some(doc) = &entry.design {
                doc.clone()
            } else {
                let path = entry
                    .source
                    .as_ref()
                    .ok_or_else(|| anyhow!("{}", crate::i18n::tr("Saved design is unavailable")))?;
                if entry.fingerprint.as_ref()
                    != Some(&crate::duplicates::fingerprint(path, entry.page)?)
                {
                    bail!(
                        "{}",
                        crate::i18n::tr(
                            "The saved design changed. Open it for review before printing."
                        )
                    );
                }
                LabelDocument::load(path)?
            };
            design_render::render_with_footer(
                &doc,
                settings.dpi,
                &settings.footer,
                settings.safe_margin_mm,
            )?
        }
        crate::history::Kind::Import => {
            let path = entry
                .source
                .as_ref()
                .ok_or_else(|| anyhow!("{}", crate::i18n::tr("Source label is unavailable")))?;
            if entry.fingerprint.as_ref()
                != Some(&crate::duplicates::fingerprint(path, entry.page)?)
            {
                bail!(
                    "{}",
                    crate::i18n::tr(
                        "The source label changed. Open it for review before printing."
                    )
                );
            }
            let page = document::load(path, entry.page)?;
            layout::render(&page, entry.crop.unwrap_or(Crop::FULL), &settings)?
        }
    };
    let detail = printing::submit(&output, &settings, printer)?;
    let mut repeated = entry;
    repeated.time = crate::history::now();
    crate::history::record(repeated);
    Ok(detail)
}

/// Reprint history entry `number` (1 is the newest).
pub fn reprint(number: usize, dry_run: bool) -> Result<Value> {
    let entries = crate::history::load();
    let entry = number
        .checked_sub(1)
        .and_then(|i| entries.get(i))
        .cloned()
        .ok_or_else(|| {
            anyhow!(
                "There is no history entry {number}; history has {} entr{}",
                entries.len(),
                if entries.len() == 1 { "y" } else { "ies" }
            )
        })?;
    let printers = printing::discover()?;
    let printer = printers
        .iter()
        .find(|p| p.name == entry.printer)
        .cloned()
        .ok_or_else(|| {
            anyhow!(
                "{}",
                crate::i18n::tr(
                    "The recorded printer is unavailable. Open the label and choose a printer."
                )
            )
        })?;
    let title = entry.title.clone();
    let submitted = if dry_run {
        None
    } else {
        Some(reprint_entry(entry, &printer)?)
    };
    Ok(json!({
        "number": number,
        "title": title,
        "printer": printer.name,
        "dry_run": dry_run,
        "submitted": submitted,
    }))
}

// ---------------------------------------------------------------------------------------
// Folders.

/// How [`process_folder`] handles a folder of arriving labels.
#[derive(Clone, Debug, Default)]
pub struct FolderOptions {
    pub job: JobOptions,
    /// Move printed labels into the folder's `Processed` subfolder. Default: the app's
    /// "Move printed labels" setting.
    pub move_printed: Option<bool>,
    /// Name moved labels `<date>_<ship-to name>`. Default: the app's setting.
    pub rename: Option<bool>,
    /// Only print files whose names match, such as `label*.pdf, *.zpl`. Default: the
    /// app's automatic printing filter.
    pub pattern: Option<String>,
    /// Print labels with the same content as one printed automatically before.
    pub allow_duplicates: bool,
    /// Keep watching for new labels instead of stopping when the folder is done.
    pub watch: bool,
    /// When watching, also print the labels already in the folder.
    pub include_existing: bool,
    /// Most labels per minute. Default: the app's automatic printing limit.
    pub per_minute: Option<u8>,
}

/// Print the labels in a folder, or keep watching it, following the app's rules for
/// automatic printing: one-page labels whose crop needs no review, no duplicates, a
/// per-minute limit. `report` is called for each file handled.
pub fn process_folder(
    folder: &Path,
    options: &FolderOptions,
    mut report: impl FnMut(&Value),
    keep_going: &dyn Fn() -> bool,
) -> Result<Value> {
    ensure!(folder.is_dir(), "{} is not a folder", folder.display());
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    crate::watch::check(&folder)?;
    let settings = Settings::load();
    let move_printed = options.move_printed.unwrap_or(settings.move_printed);
    let rename = options.rename.unwrap_or(settings.rename_processed);
    let pattern = options
        .pattern
        .clone()
        .unwrap_or_else(|| settings.auto_print_pattern.clone());
    let per_minute = options
        .per_minute
        .unwrap_or(settings.auto_print_per_minute)
        .clamp(1, crate::autoprint::MAX_PER_MINUTE);
    let printers = printing::discover()?;
    let job = prepare_job(&options.job, &printers, None)?;
    let mut watcher = if options.watch && !options.include_existing {
        crate::watch::Watcher::new(&folder)?
    } else {
        crate::watch::Watcher::resume(&folder, SystemTime::UNIX_EPOCH)?
    };
    let mut limit = crate::autoprint::RateLimit::default();
    let (mut printed, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    let mut results = Vec::new();
    let mut idle_scans = 0;
    loop {
        if !keep_going() {
            break;
        }
        let ready = watcher.scan()?;
        if ready.is_empty() {
            idle_scans += 1;
            // Files must keep the same size for one scan before they are read, so a folder
            // is done after a second empty scan.
            if !options.watch && idle_scans >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(if options.watch {
                1000
            } else {
                600
            }));
            continue;
        }
        idle_scans = 0;
        for path in ready {
            while !limit.allow(Instant::now(), per_minute) {
                if !keep_going() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            let result = process_one(
                &path,
                &folder,
                &job,
                options,
                &pattern,
                move_printed,
                rename,
            );
            let value = match result {
                Ok(value) => value,
                Err(error) => {
                    json!({"file": path, "result": "failed", "reason": format!("{error:#}")})
                }
            };
            match value["result"].as_str() {
                Some("printed") | Some("would print") => printed += 1,
                Some("failed") => failed += 1,
                _ => skipped += 1,
            }
            report(&value);
            results.push(value);
        }
    }
    Ok(json!({
        "folder": folder,
        "printer": job.printer.name,
        "dry_run": options.job.dry_run,
        "printed": printed,
        "skipped": skipped,
        "failed": failed,
        "files": results,
        "notes": job.notes,
    }))
}

fn process_one(
    path: &Path,
    folder: &Path,
    job: &Job,
    options: &FolderOptions,
    pattern: &str,
    move_printed: bool,
    rename: bool,
) -> Result<Value> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let page = document::load(path, 0)?;
    let found = detection::detect_page(&page, detection::target(&job.settings), Straighten::Auto);
    let fingerprint = crate::duplicates::fingerprint(path, 0)?;
    let already = !options.allow_duplicates && crate::duplicates::contains(&fingerprint)?;
    let arrival = crate::autoprint::Arrival {
        name: &name,
        needs_review: found.needs_review && !options.job.force && !job.settings.trust_auto_crop,
        pages: page.count,
        already_printed: already,
    };
    if let Err(skip) = crate::autoprint::decide(&arrival, pattern) {
        let reason = match skip {
            crate::autoprint::Skip::AlreadyPrinted => {
                "matches a label already printed automatically; use `thermalprint print` for another copy".to_owned()
            }
            crate::autoprint::Skip::NameFilter => format!("its name does not match \"{pattern}\""),
            crate::autoprint::Skip::MultiPage => "has several pages; print it with `thermalprint print`".to_owned(),
            crate::autoprint::Skip::NeedsReview => format!("the automatic crop is unsure: {}", found.message),
        };
        return Ok(json!({"file": path, "result": "skipped", "reason": reason}));
    }
    let output = layout::render(&page, found.proposed, &job.settings)?;
    if output.clipped {
        bail!(
            "{}",
            output
                .clipping_message()
                .unwrap_or("content would be clipped")
        );
    }
    if options.job.dry_run {
        return Ok(json!({"file": path, "result": "would print"}));
    }
    if !options.allow_duplicates {
        crate::duplicates::reserve(&fingerprint)?;
    }
    let submitted = printing::submit(&output, &job.settings, &job.printer)?;
    if !options.allow_duplicates
        && let Err(error) = crate::duplicates::submitted(&fingerprint)
    {
        tracing::warn!(%error, "Cannot finalize automatic print reservation");
    }
    let mut moved = None;
    if move_printed {
        let stem = if rename {
            std::panic::catch_unwind(|| crate::ship_to::name_in_file(path))
                .ok()
                .flatten()
                .and_then(|n| crate::ship_to::file_stem(&crate::ship_to::today(), &n))
        } else {
            None
        };
        moved = crate::watch::archive(path, folder, stem.as_deref())?;
    }
    let source = moved.clone().unwrap_or_else(|| path.to_owned());
    crate::history::record(
        crate::history::import_entry(&source, 0, &job.settings.printer, job.settings.copies)
            .with_settings(&job.settings, Some(found.proposed)),
    );
    Ok(json!({
        "file": path,
        "result": "printed",
        "submitted": submitted,
        "moved_to": moved,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_need_a_clear_unit() {
        let (w, h) = parse_size("4x6in").unwrap();
        assert!((w - 101.6).abs() < 0.01 && (h - 152.4).abs() < 0.01);
        assert_eq!(parse_size("100 × 150 mm").unwrap(), (100., 150.));
        assert_eq!(parse_size("50x25").unwrap(), (50., 25.));
        assert!(parse_size("4x6x").is_err());
        assert!(parse_size("1x1mm").is_err());
    }

    #[test]
    fn page_lists_are_one_based_and_checked() {
        assert_eq!(parse_list(None, 3, "page").unwrap(), vec![0, 1, 2]);
        assert_eq!(parse_list(Some("2"), 3, "page").unwrap(), vec![1]);
        assert_eq!(parse_list(Some("1,3,1"), 3, "page").unwrap(), vec![0, 2]);
        assert_eq!(parse_list(Some("2-"), 4, "page").unwrap(), vec![1, 2, 3]);
        assert!(parse_list(Some("4"), 3, "page").is_err());
        assert!(parse_list(Some("3-1"), 3, "page").is_err());
        assert!(parse_list(Some("0"), 3, "page").is_err());
    }

    #[test]
    fn straightening_is_auto_with_an_automatic_crop_and_off_otherwise() {
        assert_eq!(parse_straighten(None, true).unwrap(), Straighten::Auto);
        assert_eq!(parse_straighten(None, false).unwrap(), Straighten::Off);
        assert_eq!(
            parse_straighten(Some("off"), true).unwrap(),
            Straighten::Off
        );
        assert_eq!(
            parse_straighten(Some("AUTO"), false).unwrap(),
            Straighten::Auto
        );
        assert_eq!(
            parse_straighten(Some("-3.5°"), true).unwrap(),
            Straighten::Angle(-3.5)
        );
        assert!(parse_straighten(Some("crooked"), true).is_err());
        assert!(parse_straighten(Some("NaN"), true).is_err());
    }
    #[test]
    fn crops_are_auto_full_or_four_fractions() {
        assert_eq!(parse_crop("auto").unwrap(), None);
        assert_eq!(parse_crop("full").unwrap(), Some(Crop::FULL));
        let half = parse_crop("0,0,0.5,1").unwrap().unwrap();
        assert!((half.w - 0.5).abs() < 1e-6);
        assert!(parse_crop("0,0,2,1").is_err());
        assert!(parse_crop("0,0,1").is_err());
    }

    #[test]
    fn stock_is_found_by_product_number() {
        assert_eq!(find_stock("dk1201").unwrap().product, "DK-1201");
        assert!(find_stock("zzzz-no-such-stock").is_err());
    }

    #[test]
    fn values_fill_placeholders_and_missing_ones_are_named() {
        let doc = build_design(&NewDesign {
            size: Some("50x25mm".into()),
            objects: vec![
                NewObject {
                    kind: "text".into(),
                    content: "Hello ${name}".into(),
                    ..Default::default()
                },
                NewObject {
                    kind: "barcode".into(),
                    content: "SKU-${serial}".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(batch::variables(&doc), vec!["name".to_owned()]);
        let error = design_labels(&doc, &JobOptions::default()).unwrap_err();
        assert!(format!("{error}").contains("${name}"));
        let mut options = JobOptions {
            count: Some(3),
            serial_start: Some(7),
            ..Default::default()
        };
        options.values.insert("name".into(), "Ana".into());
        let labels = design_labels(&doc, &options).unwrap();
        assert_eq!(labels.len(), 3);
        assert_eq!(labels[2].serial_number, 9);
        assert!(batch::variables(&labels[0]).is_empty());
        let rendered = render_design(&labels, &Settings::default(), 0., None).unwrap();
        assert_eq!(rendered.len(), 3);
    }

    #[test]
    fn new_designs_stack_objects_inside_the_label() {
        let doc = build_design(&NewDesign {
            stock: Some("DK-1201".into()),
            title: Some("Address".into()),
            objects: vec![
                NewObject {
                    kind: "text".into(),
                    content: "Ana Rivera".into(),
                    bold: true,
                    ..Default::default()
                },
                NewObject {
                    kind: "qr".into(),
                    content: "https://example.com".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
        .unwrap();
        assert_eq!(doc.title, "Address");
        assert_eq!(doc.objects.len(), 2);
        for object in &doc.objects {
            assert!(object.x_mm >= 0. && object.x_mm + object.width_mm <= doc.width_mm + 0.01);
            assert!(object.y_mm >= 0. && object.y_mm + object.height_mm <= doc.height_mm + 0.01);
        }
        assert!(
            build_design(&NewDesign {
                objects: vec![NewObject {
                    kind: "circle".into(),
                    content: "x".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .is_err()
        );
    }

    #[test]
    fn designs_export_to_every_format() {
        let dir = tempfile::tempdir().unwrap();
        let design = dir.path().join("label.thermalprint");
        new_design(
            &design,
            &NewDesign {
                size: Some("50x25mm".into()),
                objects: vec![NewObject {
                    kind: "text".into(),
                    content: "Box ${serial}".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .unwrap();
        for extension in ["png", "pdf", "svg", "zpl", "tspl"] {
            let out = dir.path().join(format!("out.{extension}"));
            let result = export(&design, &out, &JobOptions::default()).unwrap();
            assert_eq!(result["written"].as_array().unwrap().len(), 1);
            assert!(std::fs::metadata(&out).unwrap().len() > 0, "{extension}");
        }
        let run = export(
            &design,
            &dir.path().join("run.png"),
            &JobOptions {
                count: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(run["written"].as_array().unwrap().len(), 3);
        assert!(dir.path().join("run-3.png").is_file());
        let shown = preview(&design, &JobOptions::default(), 200).unwrap();
        assert!(!shown["png_base64"].as_str().unwrap().is_empty());
        let info = inspect(&design).unwrap();
        assert_eq!(info["kind"], "design");
        assert_eq!(info["uses_serial"], true);
    }

    #[test]
    fn imported_images_export_and_are_inspected() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("label.png");
        let mut image = image::RgbImage::from_pixel(600, 900, image::Rgb([255; 3]));
        for y in 100..800 {
            for x in 100..500 {
                if (x / 4 + y / 4) % 2 == 0 {
                    image.put_pixel(x, y, image::Rgb([0; 3]));
                }
            }
        }
        image.save(&png).unwrap();
        let info = inspect(&png).unwrap();
        assert_eq!(info["kind"], "import");
        assert_eq!(info["pages"], 1);
        let out = dir.path().join("fitted.pdf");
        export(
            &png,
            &out,
            &JobOptions {
                size: Some("4x6in".into()),
                crop: Some("full".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(String::from_utf8_lossy(&std::fs::read(&out).unwrap()).starts_with("%PDF"));
        let error = export(&png, &dir.path().join("x.doc"), &JobOptions::default()).unwrap_err();
        assert!(format!("{error}").contains(".png"));
    }
}
