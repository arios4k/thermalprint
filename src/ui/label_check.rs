use super::{Message, ThermalPrint};
use crate::{
    i18n::tr,
    label_check::{self, Report},
    layout::Output,
    settings::Mode,
};
use eframe::egui::{self, Color32, Rect, RichText, Stroke, StrokeKind, Vec2};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    media_size: Option<(f32, f32)>,
    offset: (f32, f32),
}

impl ThermalPrint {
    pub(super) fn label_check_target(&self) -> Target {
        Target {
            media_size: self
                .printers
                .iter()
                .find(|printer| printer.name == self.settings.printer)
                .and_then(|printer| printer.selected_media_size(&self.settings).ok()),
            offset: (self.settings.offset_x_mm, self.settings.offset_y_mm),
        }
    }

    pub(super) fn label_check_controls(&mut self, ui: &mut egui::Ui) {
        let ready = !self.busy && !self.dirty && self.output.is_some() && self.drag.is_none();
        ui.horizontal_wrapped(|ui| {
            if crate::designer_ui::icon_button_enabled(
                ui,
                ready && !self.checking_label,
                "Status",
                tr("Check label"),
            )
            .on_hover_text(tr("Compare barcodes in the original and prepared label"))
            .clicked()
                && let (Some(page), Some(output)) = (self.page.clone(), self.output.clone())
            {
                self.label_check = None;
                self.checking_label = true;
                let target = self.label_check_target();
                let tx = self.tx.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = std::panic::catch_unwind(|| {
                        let fitted = match target.media_size {
                            Some((w, h)) if (w, h) != (output.width_mm, output.height_mm) => {
                                Some(output.fit_to_media(w, h)?)
                            }
                            _ => None,
                        };
                        let prepared = fitted.as_ref().unwrap_or(&output);
                        if target.offset == (0., 0.) {
                            label_check::compare(&page.image, &prepared.image)
                        } else {
                            let shifted = prepared.shifted(target.offset.0, target.offset.1);
                            label_check::compare(&page.image, &shifted.image)
                        }
                    })
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Label Check worker failed")));
                    let _ = tx.send(Message::LabelChecked(output, target, result));
                    ctx.request_repaint();
                });
            }
            if self.checking_label {
                ui.spinner();
                ui.label(tr("Checking barcodes…"));
            }
        });
        if let Some(report) = self.current_label_check() {
            let text = if report.missing > 0 {
                crate::i18n::trf!(
                    "{matched} matched, {missing} missing or unreadable. Check the crop and label size.",
                    matched = report.matched,
                    missing = report.missing
                )
            } else if report.matched > 0 {
                crate::i18n::trf!(
                    "Matching barcode values ({count}). Scan a test print to confirm.",
                    count = report.matched
                )
            } else {
                tr("No barcode could be read in the original. The label could not be verified.")
                    .into()
            };
            let has_locations = !report.locations.is_empty();
            ui.label(RichText::new(text).small());
            if has_locations
                && !self.original
                && crate::designer_ui::icon_button(ui, "Preview", tr("Show code locations"))
                    .clicked()
            {
                self.original = true;
                self.zoom = 1.;
            }
        }
    }

    fn current_label_check(&self) -> Option<&Report> {
        let (target, report) = self.label_check.as_ref()?;
        (!self.dirty
            && self.drag.is_none()
            && self.output.is_some()
            && *target == self.label_check_target())
        .then_some(report)
    }

    pub(super) fn finish_label_check(
        &mut self,
        output: &Arc<Output>,
        target: Target,
        result: anyhow::Result<Report>,
    ) {
        self.checking_label = false;
        if self.dirty
            || self.drag.is_some()
            || target != self.label_check_target()
            || !self
                .output
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, output))
        {
            return;
        }
        match result {
            Ok(report) => {
                if !report.locations.is_empty() {
                    self.original = true;
                    self.zoom = 1.;
                }
                self.label_check = Some((target, report));
            }
            Err(_) => self
                .notices
                .push(tr("Label Check could not finish. Try again."), true, None),
        }
    }

    pub(super) fn draw_label_check_markers(&self, ui: &egui::Ui, page: Rect) {
        if let Some(report) = self.current_label_check() {
            let stroke = Stroke::new(3., Color32::from_rgb(227, 112, 24));
            // Locations are on the page as loaded; the view may show it turned.
            let turn = self
                .page
                .as_ref()
                .filter(|_| self.crop.angle != 0. && self.settings.mode != Mode::FullPage)
                .map(|p| p.image.dimensions());
            for location in &report.locations {
                if let Some((w, h)) = turn {
                    let (turned_w, turned_h) = crate::straighten::size(w, h, self.crop.angle);
                    let corners = [
                        (location.x, location.y),
                        (location.x + location.w, location.y),
                        (location.x + location.w, location.y + location.h),
                        (location.x, location.y + location.h),
                    ]
                    .map(|(x, y)| {
                        let (tx, ty) = crate::straighten::forward(
                            w,
                            h,
                            self.crop.angle,
                            (x * w as f32, y * h as f32),
                        );
                        page.min
                            + Vec2::new(
                                tx / turned_w as f32 * page.width(),
                                ty / turned_h as f32 * page.height(),
                            )
                    });
                    ui.painter()
                        .add(egui::Shape::closed_line(corners.to_vec(), stroke));
                    continue;
                }
                let marker = Rect::from_min_size(
                    page.min + Vec2::new(location.x * page.width(), location.y * page.height()),
                    Vec2::new(location.w * page.width(), location.h * page.height()),
                );
                ui.painter()
                    .rect_stroke(marker, 0., stroke, StrokeKind::Inside);
            }
        }
    }
}
