//! The right-hand column of Home on wide windows: a drawn printer printing a label, the
//! printer and this week's prints at a glance, the last few prints one click from
//! reopening, and a tip. Narrow windows show Home in one column without it.
use super::*;

/// Home gets the side column from this content width up.
pub(super) const WIDE: f32 = 1060.;
/// The side column's width range, and the gap before it.
const SIDE_MIN: f32 = 300.;
const SIDE_MAX: f32 = 370.;
pub(super) const GAP: f32 = 28.;

pub(super) fn side_width(total: f32) -> f32 {
    if total >= WIDE {
        (total * 0.28).clamp(SIDE_MIN, SIDE_MAX)
    } else {
        0.
    }
}

/// Short tips, one shown per day.
const TIPS: [&str; 6] = [
    "Drop PDF or image files anywhere on the window to import them.",
    "Press Ctrl+Enter in Import & Convert to print a label and show the next one.",
    "Put ${column} placeholders on a label and print from a spreadsheet to make one label per row.",
    "Use Watch a folder in Import & Convert's Automation tab to pick up new shipping labels by themselves.",
    "Ask AI in the Label Designer can build a label from a sentence, a photo or a connected service.",
    "Open a past label from Recent prints to check it before printing it again.",
];

/// The print counts, read again only when the counts file changes.
fn counts() -> crate::history::Counts {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Option<std::time::SystemTime>, crate::history::Counts)>> =
        Mutex::new(None);
    let stamp = crate::history::history_path()
        .map(|p| p.with_file_name("print-counts.json"))
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match &*cache {
        Some((seen, counts)) if *seen == stamp && stamp.is_some() => counts.clone(),
        _ => {
            let counts = crate::history::counts();
            *cache = Some((stamp, counts.clone()));
            counts
        }
    }
}

/// A count with thousands separated, such as 1,284.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl ThermalPrint {
    pub(super) fn home_side(&mut self, ui: &mut egui::Ui, width: f32) {
        ui.set_width(width);
        illustration(ui, width);
        ui.add_space(14.);
        self.glance_card(ui);
        ui.add_space(14.);
        tip_card(ui);
    }

    /// The printer and how many labels were printed today and this week.
    fn glance_card(&mut self, ui: &mut egui::Ui) {
        if self.capture.is_none() {
            self.refresh_history();
        }
        let today = chrono::Local::now().date_naive();
        let (day, week, month, total) = if self.capture.is_some() {
            // Screenshots show a workspace that has been in use for a while.
            (4, 37, 152, 1284)
        } else {
            let counts = counts();
            let (day, week) = counts.today_and_week(today);
            (day, week, counts.month(today), counts.total)
        };
        Self::section_frame(ui)
            .inner_margin(18)
            .corner_radius(18)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(crate::i18n::tr("At a glance"))
                        .size(16.)
                        .strong(),
                );
                ui.add_space(10.);
                ui.columns(2, |columns| {
                    stat(&mut columns[0], &grouped(day), crate::i18n::tr("Today"));
                    stat(
                        &mut columns[1],
                        &grouped(week),
                        crate::i18n::tr("This week"),
                    );
                });
                ui.add_space(4.);
                ui.columns(2, |columns| {
                    stat(
                        &mut columns[0],
                        &grouped(month),
                        crate::i18n::tr("This month"),
                    );
                    stat(
                        &mut columns[1],
                        &grouped(total),
                        crate::i18n::tr("All time"),
                    );
                });
                ui.add_space(4.);
                ui.label(
                    RichText::new(crate::i18n::tr("Labels printed on this computer"))
                        .small()
                        .weak(),
                );
                ui.add_space(12.);
                self.printer_chip(ui);
            });
    }

    /// One row of Home's Recent list.
    pub(super) fn recent_item_row(
        &self,
        ui: &mut egui::Ui,
        item: &RecentItem,
        width: f32,
    ) -> egui::Response {
        let folder = |path: &std::path::Path| {
            path.parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };
        match item {
            RecentItem::File(path) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let detail = folder(path);
                Self::recent_row(
                    ui,
                    &name,
                    &detail,
                    "Import label",
                    &path.display().to_string(),
                    false,
                    width,
                )
            }
            RecentItem::Print(index) => {
                let entry = &self.history[*index];
                let mut detail = entry.time.clone();
                if entry.copies > 1 {
                    detail.push_str(&format!(" · × {}", entry.copies));
                }
                if let Some(path) = &entry.source {
                    detail.push_str(&format!(" · {}", folder(path)));
                }
                let icon = match entry.kind {
                    crate::history::Kind::Design => "Design label",
                    crate::history::Kind::Import => "Import label",
                };
                Self::recent_row(
                    ui,
                    &entry.title,
                    &detail,
                    icon,
                    crate::i18n::tr("Open this label for review"),
                    true,
                    width,
                )
            }
        }
    }
}

/// One entry of Home's Recent list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum RecentItem {
    /// A file opened in Import & Convert and not printed since.
    File(PathBuf),
    /// A printed label, by its place in the print history.
    Print(usize),
}

/// Opened files and printed labels in one list, each once: files not printed yet first,
/// then the print history, newest first.
pub(super) fn merged_recent(
    recent: &[PathBuf],
    history: &[crate::history::Entry],
    limit: usize,
) -> Vec<RecentItem> {
    let printed = |path: &PathBuf| history.iter().any(|e| e.source.as_ref() == Some(path));
    recent
        .iter()
        .filter(|path| !printed(path))
        .map(|path| RecentItem::File(path.clone()))
        .chain((0..history.len()).map(RecentItem::Print))
        .take(limit)
        .collect()
}

fn stat(ui: &mut egui::Ui, value: &str, label: &str) {
    let dark = ui.visuals().dark_mode;
    let accent = theme::accent(ui.visuals());
    egui::Frame::new()
        .fill(accent.gamma_multiply(if dark { 0.18 } else { 0.08 }))
        .corner_radius(12.)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(value).size(22.).strong().color(accent));
            ui.label(RichText::new(label).small().weak());
        });
}

fn tip_card(ui: &mut egui::Ui) {
    let day = chrono::Datelike::ordinal0(&chrono::Local::now()) as usize;
    let tip = crate::i18n::tr(TIPS[day % TIPS.len()]);
    let accent = theme::accent(ui.visuals());
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(accent.gamma_multiply(if dark { 0.14 } else { 0.06 }))
        .stroke(Stroke::new(1., accent.gamma_multiply(0.35)))
        .corner_radius(18.)
        .inner_margin(18)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(crate::i18n::tr("TIP"))
                    .size(12.)
                    .strong()
                    .color(accent),
            );
            ui.add_space(2.);
            ui.add(egui::Label::new(RichText::new(tip).size(14.)).wrap());
        });
}

/// A thermal printer printing a shipping label, drawn in the app's colors.
fn illustration(ui: &mut egui::Ui, width: f32) {
    let height = 236.;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let dark = ui.visuals().dark_mode;
    let accent = theme::accent(ui.visuals());
    let painter = ui.painter_at(rect);
    // A soft vertical gradient behind everything.
    let (top, bottom) = if dark {
        (Color32::from_rgb(24, 58, 54), Color32::from_rgb(28, 36, 39))
    } else {
        (
            Color32::from_rgb(214, 238, 232),
            Color32::from_rgb(244, 249, 247),
        )
    };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    // Rounded corners: the gradient is clipped to a rounded card by painting it inside a
    // shape, then covering the corners with the page color.
    painter.add(egui::Shape::mesh(mesh));
    let page = ui.visuals().panel_fill;
    let radius = 20.;
    for (corner, inward) in [
        (rect.left_top(), Vec2::new(1., 1.)),
        (rect.right_top(), Vec2::new(-1., 1.)),
        (rect.left_bottom(), Vec2::new(1., -1.)),
        (rect.right_bottom(), Vec2::new(-1., -1.)),
    ] {
        let center = corner + inward * radius;
        let mut points = vec![corner];
        for step in 0..=8 {
            let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 8.;
            let (s, c) = angle.sin_cos();
            // Quarter circle from the corner's horizontal edge to its vertical edge.
            points.push(center + Vec2::new(-inward.x * c, -inward.y * s) * radius);
        }
        painter.add(egui::Shape::convex_polygon(points, page, Stroke::NONE));
    }
    // Floating dots for a little life.
    for (dx, dy, r, a) in [
        (0.12, 0.18, 5., 0.35),
        (0.86, 0.22, 7., 0.25),
        (0.9, 0.7, 4., 0.4),
        (0.08, 0.78, 6., 0.2),
        (0.22, 0.5, 3., 0.4),
    ] {
        painter.circle_filled(
            Pos2::new(
                rect.left() + rect.width() * dx,
                rect.top() + rect.height() * dy,
            ),
            r,
            accent.gamma_multiply(a),
        );
    }
    let center_x = rect.center().x;
    // The label coming out of the printer, slightly tilted feel via offset shadow.
    let label = Rect::from_min_size(
        Pos2::new(center_x - 58., rect.top() + 24.),
        Vec2::new(116., 128.),
    );
    let paper = if dark {
        Color32::from_rgb(236, 240, 238)
    } else {
        Color32::WHITE
    };
    let ink = Color32::from_rgb(28, 34, 36);
    painter.rect_filled(
        label.translate(Vec2::new(4., 5.)),
        8.,
        Color32::from_black_alpha(if dark { 70 } else { 22 }),
    );
    painter.rect(
        label,
        8.,
        paper,
        Stroke::new(1., Color32::from_black_alpha(30)),
        StrokeKind::Inside,
    );
    let inner = label.shrink(11.);
    // Address lines.
    for (i, w) in [0.55, 0.85, 0.7].iter().enumerate() {
        let y = inner.top() + 4. + i as f32 * 9.;
        painter.line_segment(
            [
                Pos2::new(inner.left(), y),
                Pos2::new(inner.left() + inner.width() * w, y),
            ],
            Stroke::new(
                if i == 0 { 3.5 } else { 2.5 },
                ink.gamma_multiply(if i == 0 { 1. } else { 0.55 }),
            ),
        );
    }
    // A small QR-like block and a divider.
    let qr = Rect::from_min_size(
        Pos2::new(inner.right() - 22., inner.top()),
        Vec2::splat(22.),
    );
    let cells = [0b11101, 0b10101, 0b11011, 0b00110, 0b11101_u8];
    let cell = qr.width() / 5.;
    for (row, bits) in cells.iter().enumerate() {
        for col in 0..5 {
            if bits >> (4 - col) & 1 == 1 {
                painter.rect_filled(
                    Rect::from_min_size(
                        qr.min + Vec2::new(col as f32 * cell, row as f32 * cell),
                        Vec2::splat(cell),
                    ),
                    0.,
                    ink,
                );
            }
        }
    }
    let divider = inner.top() + 34.;
    painter.line_segment(
        [
            Pos2::new(inner.left(), divider),
            Pos2::new(inner.right(), divider),
        ],
        Stroke::new(1.5, ink.gamma_multiply(0.5)),
    );
    // Barcode.
    let bars = [
        3., 1., 2., 1., 1., 3., 2., 1., 1., 2., 3., 1., 2., 1., 1., 2., 1., 3., 1., 2., 1., 1., 3.,
    ];
    let total: f32 = bars.iter().sum::<f32>() * 2.;
    let unit = inner.width() / total;
    let mut x = inner.left();
    for (i, w) in bars.iter().enumerate() {
        let bar = w * unit;
        if i % 2 == 0 {
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x, divider + 8.), Vec2::new(bar, 38.)),
                0.,
                ink,
            );
        }
        x += bar * 2.;
    }
    // The tracking line under the barcode.
    painter.line_segment(
        [
            Pos2::new(inner.left() + 14., divider + 54.),
            Pos2::new(inner.right() - 14., divider + 54.),
        ],
        Stroke::new(2., ink.gamma_multiply(0.45)),
    );
    // The printer, in front of the label's bottom edge.
    let body = Rect::from_min_size(
        Pos2::new(center_x - 92., label.bottom() - 18.),
        Vec2::new(184., 70.),
    );
    let (shell, shade) = if dark {
        (Color32::from_rgb(52, 64, 68), Color32::from_rgb(40, 50, 53))
    } else {
        (Color32::from_rgb(54, 66, 70), Color32::from_rgb(38, 47, 50))
    };
    painter.rect_filled(
        body.translate(Vec2::new(0., 6.)),
        18.,
        Color32::from_black_alpha(if dark { 80 } else { 30 }),
    );
    painter.rect_filled(body, 18., shell);
    // The paper slot.
    let slot = Rect::from_center_size(Pos2::new(center_x, body.top() + 10.), Vec2::new(136., 7.));
    painter.rect_filled(slot, 3.5, shade);
    // Lid line, status light and button.
    painter.line_segment(
        [
            Pos2::new(body.left() + 16., body.top() + 30.),
            Pos2::new(body.right() - 16., body.top() + 30.),
        ],
        Stroke::new(1., Color32::from_white_alpha(28)),
    );
    painter.circle_filled(
        Pos2::new(body.right() - 30., body.bottom() - 20.),
        5.,
        Color32::from_rgb(88, 214, 150),
    );
    painter.circle_filled(
        Pos2::new(body.right() - 30., body.bottom() - 20.),
        9.,
        Color32::from_rgba_unmultiplied(88, 214, 150, 40),
    );
    painter.rect_filled(
        Rect::from_center_size(
            Pos2::new(body.left() + 34., body.bottom() - 20.),
            Vec2::new(28., 8.),
        ),
        4.,
        shade,
    );
    // The label drawn again over the slot so it looks like it comes out of it.
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(label.left(), body.top() + 6.),
            Pos2::new(label.right(), body.top() + 10.),
        ),
        0.,
        paper,
    );
    // Accent check badge: printed.
    let check = Pos2::new(label.right() + 6., label.top() + 6.);
    painter.circle_filled(check, 15., theme::ACCENT_LIGHT);
    let tick = Stroke::new(2.6, Color32::WHITE);
    painter.line_segment(
        [check + Vec2::new(-6., 0.), check + Vec2::new(-1.5, 5.)],
        tick,
    );
    painter.line_segment(
        [check + Vec2::new(-1.5, 5.), check + Vec2::new(6.5, -5.)],
        tick,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_and_printed_labels_are_one_list_without_repeats() {
        let import = |path: &str| crate::history::Entry {
            source: Some(PathBuf::from(path)),
            ..Default::default()
        };
        let design = crate::history::Entry::default();
        let history = [import("/a.pdf"), design];
        let recent = [PathBuf::from("/new.pdf"), PathBuf::from("/a.pdf")];
        assert_eq!(
            merged_recent(&recent, &history, 8),
            vec![
                RecentItem::File(PathBuf::from("/new.pdf")),
                RecentItem::Print(0),
                RecentItem::Print(1),
            ]
        );
        assert_eq!(merged_recent(&recent, &history, 2).len(), 2);
    }

    #[test]
    fn large_counts_are_grouped() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(1284), "1,284");
        assert_eq!(grouped(1_000_000), "1,000,000");
    }

    #[test]
    fn the_side_column_only_shows_on_wide_windows() {
        assert_eq!(side_width(900.), 0.);
        assert!(side_width(1192.) >= SIDE_MIN);
        assert!(side_width(2000.) <= SIDE_MAX);
    }
}
