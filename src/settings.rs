use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Mode {
    #[default]
    Automatic,
    Manual,
    FullPage,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Scale {
    #[default]
    Fit,
    Actual,
    Custom,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}
/// Per-printer settings remembered when you switch queues.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrinterProfile {
    pub media: String,
    pub resolution: String,
    pub dpi: u32,
    pub width_mm: f32,
    pub height_mm: f32,
    pub copies: u16,
    /// Shift printed content to correct a printer that feeds slightly off-center.
    pub offset_x_mm: f32,
    pub offset_y_mm: f32,
    /// Keep designs this far from the label's edge, for printers whose driver reports no
    /// unprintable border but still cut the edges off.
    pub safe_margin_mm: f32,
}
impl Default for PrinterProfile {
    fn default() -> Self {
        Self {
            media: String::new(),
            resolution: String::new(),
            dpi: 203,
            width_mm: 101.6,
            height_mm: 152.4,
            copies: 1,
            offset_x_mm: 0.,
            offset_y_mm: 0.,
            safe_margin_mm: 0.,
        }
    }
}
/// The largest safe margin, in millimeters.
pub const MAX_SAFE_MARGIN_MM: f32 = 10.;
/// The largest alignment correction, in millimeters, in either direction.
pub const MAX_OFFSET_MM: f32 = 10.;
pub const MAX_PROFILES: usize = 50;
/// The most AI services kept in AI settings.
pub const MAX_AI_PROVIDERS: usize = 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub width_mm: f32,
    pub height_mm: f32,
    pub margin_mm: f32,
    pub dpi: u32,
    pub rotation: u16,
    pub scale: Scale,
    pub scale_percent: f32,
    pub mode: Mode,
    pub copies: u16,
    pub printer: String,
    pub media: String,
    pub resolution: String,
    pub enhance: bool,
    pub theme: ThemeChoice,
    pub recent: Vec<PathBuf>,
    pub print_history: Vec<String>,
    /// Whether the navigation sidebar is collapsed to icons.
    pub navigation_collapsed: bool,
    /// Tighter spacing throughout the interface.
    pub compact_layout: bool,
    pub offset_x_mm: f32,
    pub offset_y_mm: f32,
    /// The safe margin for the selected printer; see [`PrinterProfile::safe_margin_mm`].
    pub safe_margin_mm: f32,
    /// The font last chosen for label text, which new text starts with; empty for the
    /// default font (DejaVu Sans).
    pub last_font: String,
    /// The Amazon store whose orders page "Return an item to Amazon" opens; empty to follow
    /// the language.
    pub amazon_site: String,
    pub profiles: BTreeMap<String, PrinterProfile>,
    /// A folder to watch for new label files, and whether watching is on.
    pub watch_folder: Option<PathBuf>,
    pub watch_enabled: bool,
    /// Move labels from the watch folder into a Processed subfolder once printed.
    pub move_printed: bool,
    /// When moving a printed label to Processed, name it `<date>_<ship-to name>`. Off by
    /// default; labels whose name cannot be read keep their own file name.
    pub rename_processed: bool,
    /// Treat every automatic crop as reviewed, so Print all does not wait for a review.
    pub trust_auto_crop: bool,
    /// While drawing or resizing a manual crop, keep the box the shape of the label paper.
    pub keep_label_shape: bool,
    /// When a label fails in Print all, skip it and continue with the rest.
    pub keep_going: bool,
    /// A printer to switch to whenever a label from the watch folder is shown.
    pub watch_printer: Option<String>,
    /// When the watch folder was last checked, in seconds since 1970. When the app opens,
    /// labels saved there after this time arrived while it was closed and are imported.
    pub watch_checked_at: Option<u64>,
    /// Labels still waiting in the queue when the app last closed.
    pub saved_queue: Vec<SavedItem>,
    /// The first-run checklist on Home was closed.
    pub setup_dismissed: bool,
    /// Print labels that land in the watch folder by themselves. Off until you turn it on.
    pub auto_print: bool,
    pub background_printing: bool,
    /// Closing the window with background printing on was explained once and the person
    /// chose to keep ThermalPrint running in the tray, so later closes hide it silently.
    pub close_to_tray_confirmed: bool,
    pub start_at_login: bool,
    pub stock_profiles: BTreeMap<String, StockProfile>,
    /// The stock profile last loaded or saved, shown as the active one.
    pub active_stock: Option<String>,
    /// The warning about automatic printing was shown and accepted once.
    pub auto_print_warned: bool,
    /// Only files whose names match this filter print automatically; empty allows every file.
    pub auto_print_pattern: String,
    /// The most labels printed automatically per minute.
    pub auto_print_per_minute: u8,
    /// The optional message and QR code printed along the bottom of each label.
    pub footer: crate::footer::Footer,
    /// The Designer's note that the printer reports no unprintable border was hidden. The
    /// same explanation stays on "Show printable area" in the View menu.
    pub printable_note_dismissed: bool,
    /// Mac only: look up the latest release on GitHub at most once a day.
    pub check_for_updates: bool,
    /// When the latest release was last looked up, in seconds since 1970.
    pub update_checked_at: Option<u64>,
    /// The newest version found on GitHub, such as `1.3.0`; empty before the first check.
    pub latest_release: String,
    /// A newer version whose notice was clicked, so it is not offered again.
    pub dismissed_release: String,
    /// The AI services set up for the Label Designer's assistant. Their API keys are kept
    /// in the operating system's credential store, never here.
    pub ai_providers: Vec<crate::ai::Provider>,
    /// The id of the provider the assistant uses.
    pub ai_default: String,
    /// Voice typing goes to a connected AI's speech service instead of being recognized on
    /// this computer.
    #[serde(default)]
    pub ai_voice_cloud: bool,
    /// Connected services (MCP servers on the web, such as Canva) whose tools the assistant
    /// offers to the AI. Their sign-ins are in the credential store, never here.
    #[serde(default)]
    pub ai_services: Vec<crate::ai::services::Service>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockProfile {
    pub printer: String,
    pub settings: PrinterProfile,
}
/// The key a stock profile is saved under: its printer and name, so two printers can each
/// have a profile with the same name.
pub fn stock_key(printer: &str, name: &str) -> String {
    format!("{printer} · {}", name.trim())
}
/// The name the person gave a stock profile, without its printer.
pub fn stock_display_name(key: &str) -> &str {
    key.split_once(" · ").map_or(key, |(_, name)| name)
}
/// A queued label remembered between sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedItem {
    pub path: PathBuf,
    pub page: usize,
    pub crop: crate::detection::Crop,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            width_mm: 101.6,
            height_mm: 152.4,
            margin_mm: 2.0,
            dpi: 203,
            rotation: 0,
            scale: Scale::Fit,
            scale_percent: 100.0,
            mode: Mode::Automatic,
            copies: 1,
            printer: String::new(),
            media: String::new(),
            resolution: String::new(),
            enhance: false,
            theme: ThemeChoice::System,
            recent: vec![],
            print_history: vec![],
            navigation_collapsed: false,
            compact_layout: false,
            offset_x_mm: 0.,
            offset_y_mm: 0.,
            safe_margin_mm: 0.,
            last_font: String::new(),
            amazon_site: String::new(),
            profiles: BTreeMap::new(),
            watch_folder: None,
            watch_enabled: false,
            move_printed: false,
            rename_processed: false,
            trust_auto_crop: false,
            keep_label_shape: true,
            keep_going: false,
            watch_printer: None,
            watch_checked_at: None,
            saved_queue: vec![],
            setup_dismissed: false,
            auto_print: false,
            background_printing: false,
            close_to_tray_confirmed: false,
            start_at_login: false,
            stock_profiles: BTreeMap::new(),
            active_stock: None,
            auto_print_warned: false,
            auto_print_pattern: String::new(),
            auto_print_per_minute: crate::autoprint::DEFAULT_PER_MINUTE,
            footer: crate::footer::Footer::default(),
            printable_note_dismissed: false,
            check_for_updates: true,
            update_checked_at: None,
            latest_release: String::new(),
            dismissed_release: String::new(),
            ai_providers: vec![],
            ai_default: String::new(),
            ai_voice_cloud: false,
            ai_services: vec![],
        }
    }
}
impl Settings {
    /// The AI service the assistant uses, if one is chosen.
    pub fn ai_provider(&self) -> Option<&crate::ai::Provider> {
        self.ai_providers.iter().find(|p| p.id == self.ai_default)
    }
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
            .map(|p| p.config_dir().join("settings.json"))
    }
    pub fn load() -> Self {
        Self::path()
            .and_then(|p| {
                let bytes = std::fs::read(&p).ok()?;
                let parsed = serde_json::from_slice::<Self>(&bytes);
                if let Err(error) = &parsed {
                    // Keep the unreadable file: saving defaults over it would lose every saved
                    // printer and stock profile for good.
                    let backup = p.with_extension(format!("json.unreadable-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
                    tracing::warn!(%error, backup = %backup.display(), "Settings could not be read; keeping a copy");
                    let _ = std::fs::write(&backup, &bytes);
                }
                parsed.ok()
            })
            .map(|mut s| {
                // Config files are input, too. Keep allocations and CUPS arguments bounded.
                s.width_mm = finite(s.width_mm, 101.6).clamp(10., 500.);
                s.height_mm = finite(s.height_mm, 152.4).clamp(10., 500.);
                s.margin_mm = finite(s.margin_mm, 2.).clamp(0., 20.);
                s.scale_percent = finite(s.scale_percent, 100.).clamp(10., 400.);
                s.dpi = if [203, 300, 600].contains(&s.dpi) {
                    s.dpi
                } else {
                    203
                };
                s.rotation = (s.rotation / 90 % 4) * 90;
                s.copies = s.copies.clamp(1, 999);
                s.recent.truncate(8);
                s.print_history.truncate(50);
                s.ai_providers.truncate(MAX_AI_PROVIDERS);
                s.ai_services.truncate(MAX_AI_PROVIDERS);
                s.offset_x_mm = finite(s.offset_x_mm, 0.).clamp(-MAX_OFFSET_MM, MAX_OFFSET_MM);
                s.offset_y_mm = finite(s.offset_y_mm, 0.).clamp(-MAX_OFFSET_MM, MAX_OFFSET_MM);
                s.safe_margin_mm = finite(s.safe_margin_mm, 0.).clamp(0., MAX_SAFE_MARGIN_MM);
                s.auto_print_per_minute = s
                    .auto_print_per_minute
                    .clamp(1, crate::autoprint::MAX_PER_MINUTE);
                s.auto_print_pattern = s
                    .auto_print_pattern
                    .chars()
                    .take(crate::autoprint::MAX_PATTERN_CHARS)
                    .collect();
                s.footer.clean();
                while s.profiles.len() > MAX_PROFILES {
                    s.profiles.pop_last();
                }
                while s.stock_profiles.len() > MAX_PROFILES {
                    s.stock_profiles.pop_last();
                }
                if s
                    .active_stock
                    .as_ref()
                    .is_some_and(|key| !s.stock_profiles.contains_key(key))
                {
                    s.active_stock = None;
                }
                for stock in s.stock_profiles.values_mut() {
                    stock.settings.clean();
                }
                for profile in s.profiles.values_mut() {
                    profile.clean();
                }
                s
            })
            .unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        if let Some(p) = Self::path() {
            std::fs::create_dir_all(p.parent().unwrap())?;
            let mut file = tempfile::NamedTempFile::new_in(p.parent().unwrap())?;
            serde_json::to_writer_pretty(file.as_file_mut(), self)?;
            file.as_file().sync_all()?;
            file.persist(p)?;
        }
        Ok(())
    }
    /// Capture the values that belong to the selected printer.
    pub fn current_profile(&self) -> PrinterProfile {
        PrinterProfile {
            media: self.media.clone(),
            resolution: self.resolution.clone(),
            dpi: self.dpi,
            width_mm: self.width_mm,
            height_mm: self.height_mm,
            copies: self.copies,
            offset_x_mm: self.offset_x_mm,
            offset_y_mm: self.offset_y_mm,
            safe_margin_mm: self.safe_margin_mm,
        }
    }
    /// Remember the current values for the selected printer.
    pub fn store_profile(&mut self) {
        if !self.printer.is_empty()
            && (self.profiles.len() < MAX_PROFILES || self.profiles.contains_key(&self.printer))
        {
            self.profiles
                .insert(self.printer.clone(), self.current_profile());
        }
    }
    /// Switch to a printer, saving the old one's values and restoring the new one's.
    /// Returns whether a saved profile was applied.
    pub fn switch_printer(&mut self, name: &str) -> bool {
        self.store_profile();
        self.printer = name.to_owned();
        let Some(profile) = self.profiles.get(name).cloned() else {
            self.offset_x_mm = 0.;
            self.offset_y_mm = 0.;
            self.safe_margin_mm = 0.;
            return false;
        };
        self.media = profile.media;
        self.resolution = profile.resolution;
        self.dpi = profile.dpi;
        self.width_mm = profile.width_mm;
        self.height_mm = profile.height_mm;
        self.copies = profile.copies;
        self.offset_x_mm = profile.offset_x_mm;
        self.offset_y_mm = profile.offset_y_mm;
        self.safe_margin_mm = profile.safe_margin_mm;
        true
    }
    pub fn apply_profile(&mut self, profile: &PrinterProfile) {
        self.media = profile.media.clone();
        self.resolution = profile.resolution.clone();
        self.dpi = profile.dpi;
        self.width_mm = profile.width_mm;
        self.height_mm = profile.height_mm;
        self.copies = profile.copies;
        self.offset_x_mm = profile.offset_x_mm;
        self.offset_y_mm = profile.offset_y_mm;
        self.safe_margin_mm = profile.safe_margin_mm;
    }
    pub fn remember(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(8);
    }
}
impl PrinterProfile {
    fn clean(&mut self) {
        if ![203, 300, 600].contains(&self.dpi) {
            self.dpi = 203;
        }
        self.width_mm = finite(self.width_mm, 101.6).clamp(10., 500.);
        self.height_mm = finite(self.height_mm, 152.4).clamp(10., 500.);
        self.copies = self.copies.clamp(1, 999);
        self.offset_x_mm = finite(self.offset_x_mm, 0.).clamp(-MAX_OFFSET_MM, MAX_OFFSET_MM);
        self.offset_y_mm = finite(self.offset_y_mm, 0.).clamp(-MAX_OFFSET_MM, MAX_OFFSET_MM);
        self.safe_margin_mm = finite(self.safe_margin_mm, 0.).clamp(0., MAX_SAFE_MARGIN_MM);
    }
}
fn finite(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

#[cfg(test)]
mod sidebar_tests {
    use super::*;

    #[test]
    fn sidebar_state_defaults_to_expanded_and_round_trips() {
        assert!(!Settings::default().navigation_collapsed);
        // Preferences saved before this setting existed still load.
        let old: Settings = serde_json::from_str(r#"{"copies": 2}"#).unwrap();
        assert!(!old.navigation_collapsed);
        let saved = serde_json::to_string(&Settings {
            navigation_collapsed: true,
            ..Settings::default()
        })
        .unwrap();
        assert!(
            serde_json::from_str::<Settings>(&saved)
                .unwrap()
                .navigation_collapsed
        );
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn switching_printers_restores_each_printers_own_values() {
        let mut s = Settings {
            printer: "A".into(),
            media: "w4h6".into(),
            dpi: 300,
            offset_x_mm: 1.5,
            ..Settings::default()
        };
        assert!(!s.switch_printer("B"), "unknown printers start clean");
        assert_eq!(s.offset_x_mm, 0.);
        s.media = "LB06".into();
        s.offset_y_mm = -2.;
        assert!(s.switch_printer("A"));
        assert_eq!((s.media.as_str(), s.dpi, s.offset_x_mm), ("w4h6", 300, 1.5));
        assert!(s.switch_printer("B"));
        assert_eq!((s.media.as_str(), s.offset_y_mm), ("LB06", -2.));
    }

    #[test]
    fn profiles_round_trip_and_older_files_still_load() {
        let old: Settings = serde_json::from_str(r#"{"copies": 3}"#).unwrap();
        assert!(old.profiles.is_empty() && old.offset_x_mm == 0.);
        let mut s = Settings {
            printer: "A".into(),
            offset_x_mm: 2.,
            ..Settings::default()
        };
        s.store_profile();
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.profiles["A"].offset_x_mm, 2.);
    }

    #[test]
    fn automatic_printing_is_off_by_default_and_the_choice_is_remembered() {
        let fresh = Settings::default();
        assert!(!fresh.auto_print && !fresh.auto_print_warned);
        assert_eq!(
            fresh.auto_print_per_minute,
            crate::autoprint::DEFAULT_PER_MINUTE
        );
        let old: Settings = serde_json::from_str(r#"{"copies": 2}"#).unwrap();
        assert!(
            !old.auto_print,
            "settings saved before this feature stay off"
        );
        let chosen = Settings {
            auto_print: true,
            auto_print_warned: true,
            auto_print_pattern: "label*.pdf".into(),
            auto_print_per_minute: 4,
            ..Settings::default()
        };
        let back: Settings =
            serde_json::from_str(&serde_json::to_string(&chosen).unwrap()).unwrap();
        assert!(back.auto_print && back.auto_print_warned);
        assert_eq!(
            (back.auto_print_pattern.as_str(), back.auto_print_per_minute),
            ("label*.pdf", 4)
        );
    }

    #[test]
    fn the_safe_margin_is_kept_for_each_printer_and_clamped() {
        let mut s = Settings {
            printer: "A".into(),
            safe_margin_mm: 2.5,
            ..Settings::default()
        };
        assert!(
            !s.switch_printer("B"),
            "a new printer starts with no safe margin"
        );
        assert_eq!(s.safe_margin_mm, 0.);
        s.safe_margin_mm = 1.;
        assert!(s.switch_printer("A"));
        assert_eq!(s.safe_margin_mm, 2.5);
        assert!(s.switch_printer("B"));
        assert_eq!(s.safe_margin_mm, 1.);
        let old: Settings = serde_json::from_str(r#"{"copies": 3}"#).unwrap();
        assert_eq!(old.safe_margin_mm, 0., "older files have none");
        let mut profile = PrinterProfile {
            safe_margin_mm: 999.,
            ..Default::default()
        };
        profile.clean();
        assert_eq!(profile.safe_margin_mm, MAX_SAFE_MARGIN_MM);
        profile.safe_margin_mm = f32::NAN;
        profile.clean();
        assert_eq!(profile.safe_margin_mm, 0.);
    }

    #[test]
    fn bad_profile_values_are_clamped() {
        let mut profile = PrinterProfile {
            offset_x_mm: 999.,
            dpi: 7,
            copies: 0,
            ..Default::default()
        };
        profile.clean();
        assert_eq!(
            (profile.offset_x_mm, profile.dpi, profile.copies),
            (MAX_OFFSET_MM, 203, 1)
        );
    }
}

#[cfg(test)]
mod stock_profile_tests {
    use super::*;

    #[test]
    fn one_printer_keeps_several_named_profiles() {
        let a = stock_key("HP", " Letter paper ");
        let b = stock_key("HP", "4x6 labels");
        assert_ne!(a, b);
        assert_eq!(stock_display_name(&a), "Letter paper");
        assert_eq!(
            stock_display_name(&stock_key("Zebra", "4x6 labels")),
            "4x6 labels"
        );
        assert_ne!(b, stock_key("Zebra", "4x6 labels"));
    }
    #[test]
    fn stock_profiles_keep_media_alignment_and_dimensions_per_printer() {
        let mut settings = Settings {
            printer: "Thermal".into(),
            width_mm: 50.8,
            height_mm: 25.4,
            offset_x_mm: 1.5,
            media: "2x1".into(),
            ..Default::default()
        };
        let profile = settings.current_profile();
        settings.stock_profiles.insert(
            "Thermal · 2x1".into(),
            StockProfile {
                printer: settings.printer.clone(),
                settings: profile.clone(),
            },
        );
        let mut restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        restored.width_mm = 101.6;
        restored.offset_x_mm = 0.;
        restored.apply_profile(&profile);
        assert_eq!(restored.width_mm, 50.8);
        assert_eq!(restored.offset_x_mm, 1.5);
        assert_eq!(restored.media, "2x1");
        assert_eq!(restored.stock_profiles.len(), 1);
    }
}
