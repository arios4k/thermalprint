//! A short list of recent prints so a label can be reopened and printed again.
//! Reopening never prints on its own: you review the label first.
use crate::design::LabelDocument;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_ENTRIES: usize = 50;
/// Unsaved designs are kept as a snapshot only when small enough for the history file.
const MAX_SNAPSHOT_BYTES: usize = 256_000;
const MAX_TEXT: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A PDF or image label, reopened in Import & Convert.
    #[default]
    Import,
    /// A label design, reopened in the Label Designer.
    Design,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub time: String,
    pub printer: String,
    pub title: String,
    pub copies: u16,
    pub kind: Kind,
    /// The imported file, or the saved design file.
    pub source: Option<PathBuf>,
    pub page: usize,
    /// The design as printed, for designs that were never saved.
    pub design: Option<LabelDocument>,
    pub settings: Option<crate::settings::Settings>,
    pub crop: Option<crate::detection::Crop>,
    pub fingerprint: Option<String>,
    pub raw_zpl: bool,
    /// Sent as raw TSPL. Kept separate from `raw_zpl` so older history files still load.
    pub raw_tspl: bool,
}

impl Entry {
    pub fn with_raw(mut self, raw: Option<crate::raw::RawLanguage>) -> Self {
        self.raw_zpl = raw == Some(crate::raw::RawLanguage::Zpl);
        self.raw_tspl = raw == Some(crate::raw::RawLanguage::Tspl);
        self
    }
    /// The printer language this label was sent in, or `None` for the printer driver.
    pub fn raw_language(&self) -> Option<crate::raw::RawLanguage> {
        if self.raw_tspl {
            Some(crate::raw::RawLanguage::Tspl)
        } else if self.raw_zpl {
            Some(crate::raw::RawLanguage::Zpl)
        } else {
            None
        }
    }
    pub fn with_settings(
        mut self,
        settings: &crate::settings::Settings,
        crop: Option<crate::detection::Crop>,
    ) -> Self {
        let mut saved = settings.clone();
        saved.recent.clear();
        saved.saved_queue.clear();
        saved.profiles.clear();
        saved.stock_profiles.clear();
        saved.active_stock = None;
        saved.print_history.clear();
        self.settings = Some(saved);
        self.crop = crop;
        self.fingerprint = self
            .source
            .as_ref()
            .and_then(|p| crate::duplicates::fingerprint(p, self.page).ok());
        self
    }
}
pub fn now() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

pub fn import_entry(path: &Path, page: usize, printer: &str, copies: u16) -> Entry {
    Entry {
        time: now(),
        printer: printer.into(),
        title: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::i18n::tr("Imported label").into()),
        copies,
        kind: Kind::Import,
        source: Some(path.to_owned()),
        page,
        design: None,
        ..Default::default()
    }
}

pub fn design_entry(doc: &LabelDocument, path: Option<&Path>, printer: &str, copies: u16) -> Entry {
    let snapshot = serde_json::to_vec(doc)
        .is_ok_and(|bytes| bytes.len() <= MAX_SNAPSHOT_BYTES)
        .then(|| doc.clone());
    Entry {
        time: now(),
        printer: printer.into(),
        title: doc.title.clone(),
        copies,
        kind: Kind::Design,
        source: path.map(Path::to_owned),
        page: 0,
        design: snapshot,
        ..Default::default()
    }
}

pub fn history_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
        .map(|dirs| dirs.config_dir().join("history.json"))
}

fn clean(mut entries: Vec<Entry>) -> Vec<Entry> {
    entries.retain(|e| e.design.as_ref().is_none_or(|d| d.validate().is_ok()));
    for entry in &mut entries {
        entry.title.truncate(MAX_TEXT);
        entry.printer.truncate(MAX_TEXT);
        entry.time.truncate(32);
        entry.copies = entry.copies.clamp(1, 999);
    }
    entries.truncate(MAX_ENTRIES);
    entries
}

pub fn load_from(path: &Path) -> Vec<Entry> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<Entry>>(&bytes).ok())
        .map(clean)
        .unwrap_or_default()
}

pub fn load() -> Vec<Entry> {
    history_path().map(|p| load_from(&p)).unwrap_or_default()
}

/// Add an entry at the top, replacing an older entry for the same label.
pub fn record_to(path: &Path, entry: Entry) -> Result<()> {
    // The app and the command line can record at the same moment.
    crate::duplicates::locked(path, || record_unlocked(path, entry))
}
fn record_unlocked(path: &Path, entry: Entry) -> Result<()> {
    let mut entries = load_from(path);
    count_to(&counts_path(path), &entries, &entry);
    entries.retain(|e| {
        !(e.kind == entry.kind
            && e.source == entry.source
            && e.page == entry.page
            && e.title == entry.title)
    });
    entries.insert(0, entry);
    let entries = clean(entries);
    save_to(path, &entries)
}
fn save_to(path: &Path, entries: &[Entry]) -> Result<()> {
    let parent = path
        .parent()
        .context(crate::i18n::tr("History path has no folder"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(file.as_file_mut(), entries)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

/// Best effort: a history write problem must never fail a print that already succeeded.
pub fn record(entry: Entry) {
    if let Some(fingerprint) = &entry.fingerprint
        && let Err(error) = crate::duplicates::submitted(fingerprint)
    {
        tracing::warn!(%error,"Cannot remember duplicate protection after printing");
    }
    if let Some(path) = history_path()
        && let Err(error) = record_to(&path, entry)
    {
        tracing::warn!(%error, "Could not save print history");
    }
}

/// Labels printed, counting copies: in all, and per day for the last few weeks. Kept apart
/// from the history list, which holds only the latest labels and can be cleared, so the
/// counts on Home stay right.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub total: u64,
    /// Labels per day, by date (`YYYY-MM-DD`).
    pub days: std::collections::BTreeMap<String, u64>,
}

/// How many days of daily counts are kept.
const COUNT_DAYS: usize = 60;

impl Counts {
    /// Labels printed on `today` and in the seven days up to it.
    pub fn today_and_week(&self, today: chrono::NaiveDate) -> (u64, u64) {
        let day = |d: chrono::NaiveDate| {
            self.days
                .get(&d.format("%Y-%m-%d").to_string())
                .copied()
                .unwrap_or(0)
        };
        let week = (0..7).map(|n| day(today - chrono::Duration::days(n))).sum();
        (day(today), week)
    }

    /// Labels printed in `today`'s calendar month.
    pub fn month(&self, today: chrono::NaiveDate) -> u64 {
        let prefix = today.format("%Y-%m-").to_string();
        self.days
            .iter()
            .filter(|(date, _)| date.starts_with(&prefix))
            .map(|(_, n)| n)
            .sum()
    }

    fn add(&mut self, time: &str, copies: u64) {
        self.total += copies;
        if let Some(date) = time.get(..10) {
            *self.days.entry(date.to_owned()).or_default() += copies;
        }
        while self.days.len() > COUNT_DAYS {
            let oldest = self.days.keys().next().cloned().unwrap_or_default();
            self.days.remove(&oldest);
        }
    }
}

fn counts_path(history: &Path) -> PathBuf {
    history.with_file_name("print-counts.json")
}

pub fn load_counts_from(path: &Path) -> Option<Counts> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

/// The counts on this computer. Before the first count was kept, the history list stands in.
pub fn counts() -> Counts {
    let Some(history) = history_path() else {
        return Counts::default();
    };
    load_counts_from(&counts_path(&history)).unwrap_or_else(|| seed(&load_from(&history)))
}

fn seed(entries: &[Entry]) -> Counts {
    let mut counts = Counts::default();
    for entry in entries.iter().rev() {
        counts.add(&entry.time, u64::from(entry.copies.max(1)));
    }
    counts
}

/// Count a print. Best effort, like the rest of the history.
fn count_to(path: &Path, earlier: &[Entry], entry: &Entry) {
    let mut counts = load_counts_from(path).unwrap_or_else(|| seed(earlier));
    counts.add(&entry.time, u64::from(entry.copies.max(1)));
    if let Ok(bytes) = serde_json::to_vec(&counts) {
        let _ = std::fs::write(path, bytes);
    }
}

/// Keep reprints working when a watched file moves to or from Processed.
pub fn relocate(old: &Path, new: &Path) -> Result<()> {
    let path = history_path().context(crate::i18n::tr("No history folder"))?;
    relocate_in(&path, old, new)
}
fn relocate_in(path: &Path, old: &Path, new: &Path) -> Result<()> {
    crate::duplicates::locked(path, || relocate_unlocked(path, old, new))
}
fn relocate_unlocked(path: &Path, old: &Path, new: &Path) -> Result<()> {
    let mut entries = load_from(path);
    let mut changed = false;
    for entry in &mut entries {
        if entry.source.as_deref() == Some(old) {
            entry.source = Some(new.to_owned());
            changed = true;
        }
    }
    if changed {
        save_to(path, &entries)?;
    }
    Ok(())
}
pub fn clear() {
    if let Some(path) = history_path() {
        let _ = crate::duplicates::locked(&path, || Ok(std::fs::remove_file(&path)?));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str) -> Entry {
        import_entry(Path::new(&format!("/tmp/{title}.pdf")), 0, "ORGSTA", 1)
    }

    #[test]
    fn labels_are_counted_for_all_time_even_after_the_history_is_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut first = entry("a");
        first.time = "2026-12-01 10:00".into();
        first.copies = 3;
        // The first count starts from the labels already in the history.
        save_to(&path, &[first]).unwrap();
        let mut second = entry("b");
        second.time = "2026-12-20 10:00".into();
        second.copies = 2;
        record_to(&path, second.clone()).unwrap();
        std::fs::remove_file(&path).unwrap();
        record_to(&path, second).unwrap();
        let counts = load_counts_from(&counts_path(&path)).unwrap();
        assert_eq!(counts.total, 7);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert_eq!(counts.today_and_week(today), (4, 4));
        assert_eq!(counts.month(today), 7);
        assert_eq!(
            counts.today_and_week(chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap()),
            (0, 3)
        );
    }

    #[test]
    fn prints_recorded_at_the_same_moment_are_all_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || record_to(&path, entry(&format!("label {i}"))).unwrap())
            })
            .collect();
        writers.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(load_from(&path).len(), 8);
    }

    #[test]
    fn newest_first_and_the_same_label_is_not_listed_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        for title in ["a", "b", "a"] {
            record_to(&path, entry(title)).unwrap();
        }
        let titles: Vec<_> = load_from(&path).into_iter().map(|e| e.title).collect();
        assert_eq!(titles, ["a.pdf", "b.pdf"]);
    }

    #[test]
    fn the_list_is_capped_and_survives_a_missing_or_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        assert!(load_from(&path).is_empty());
        std::fs::write(&path, b"not json").unwrap();
        assert!(load_from(&path).is_empty());
        for i in 0..(MAX_ENTRIES + 5) {
            record_to(&path, entry(&i.to_string())).unwrap();
        }
        assert_eq!(load_from(&path).len(), MAX_ENTRIES);
    }

    #[test]
    fn unsaved_designs_keep_a_snapshot_and_big_ones_do_not() {
        let mut doc = LabelDocument::blank(50., 30.);
        assert!(design_entry(&doc, None, "P", 2).design.is_some());
        doc.add(
            crate::design::Element::Image {
                data_base64: "A".repeat(MAX_SNAPSHOT_BYTES + 1),
            },
            1.,
            1.,
            10.,
            10.,
        );
        let big = design_entry(&doc, Some(Path::new("/tmp/x.thermalprint")), "P", 1);
        assert!(big.design.is_none());
        assert_eq!(
            big.source.as_deref(),
            Some(Path::new("/tmp/x.thermalprint"))
        );
    }

    #[test]
    fn invalid_snapshots_and_out_of_range_values_are_cleaned_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut bad = design_entry(&LabelDocument::blank(50., 30.), None, "P", 0);
        bad.design.as_mut().unwrap().version = 99;
        let mut loud = entry("x");
        loud.copies = 60_000;
        loud.title = "t".repeat(1000);
        std::fs::write(&path, serde_json::to_vec(&[bad, loud]).unwrap()).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!((loaded[0].copies, loaded[0].title.len()), (999, MAX_TEXT));
    }
}

#[cfg(test)]
mod recipe_tests {
    use super::*;
    #[test]
    fn records_page_crop_and_rendering_settings_without_queue_state() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("label.pdf");
        std::fs::write(&source, b"sample").unwrap();
        let settings = crate::settings::Settings {
            rotation: 90,
            dpi: 300,
            scale_percent: 80.,
            ..Default::default()
        };
        let crop = crate::detection::Crop {
            x: 0.1,
            y: 0.2,
            w: 0.6,
            h: 0.7,
            angle: -3.5,
        };
        let entry = import_entry(&source, 2, "printer", 1).with_settings(&settings, Some(crop));
        let restored: Entry = serde_json::from_slice(&serde_json::to_vec(&entry).unwrap()).unwrap();
        assert_eq!(restored.page, 2);
        assert_eq!(restored.crop, Some(crop));
        assert_eq!(restored.settings.unwrap().rotation, 90);
        assert_eq!(
            restored.fingerprint,
            Some(crate::duplicates::fingerprint(&source, 2).unwrap())
        );
    }
}

#[cfg(test)]
mod relocation_tests {
    use super::*;
    #[test]
    fn archived_labels_and_undo_keep_the_reprint_source() {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join("history.json");
        let a = dir.path().join("label.png");
        let b = dir.path().join("Processed/label.png");
        record_to(&history, import_entry(&a, 0, "printer", 1)).unwrap();
        relocate_in(&history, &a, &b).unwrap();
        assert_eq!(load_from(&history)[0].source, Some(b.clone()));
        relocate_in(&history, &b, &a).unwrap();
        assert_eq!(load_from(&history)[0].source, Some(a));
    }

    /// Naming a processed label by date and recipient changes only its name: the content
    /// fingerprint that duplicate protection and reprints use stays the same, so the same
    /// label dropped in the watch folder again is still recognised.
    #[test]
    fn renamed_processed_labels_keep_duplicate_protection_and_reprints() {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join("history.json");
        let original = dir.path().join("ups-label-8812.pdf");
        std::fs::write(&original, b"%PDF-1 SHIP TO Jane Doe").unwrap();
        let printed = crate::duplicates::fingerprint(&original, 0).unwrap();
        let entry = import_entry(&original, 0, "printer", 1)
            .with_settings(&crate::settings::Settings::default(), None);
        record_to(&history, entry).unwrap();
        let moved = crate::watch::archive(&original, dir.path(), Some("2026-12-14_Jane_Doe"))
            .unwrap()
            .unwrap();
        assert_eq!(moved.file_name().unwrap(), "2026-12-14_Jane_Doe.pdf");
        relocate_in(&history, &original, &moved).unwrap();
        let entry = &load_from(&history)[0];
        assert_eq!(entry.source, Some(moved.clone()));
        // A reprint from history still finds the same label at its new name.
        assert_eq!(
            entry.fingerprint,
            Some(crate::duplicates::fingerprint(&moved, 0).unwrap())
        );
        // The same label saved to the watch folder again, under any name, matches.
        let again = dir.path().join("ups-label-8812 (1).pdf");
        std::fs::write(&again, b"%PDF-1 SHIP TO Jane Doe").unwrap();
        assert_eq!(crate::duplicates::fingerprint(&again, 0).unwrap(), printed);
    }
}
