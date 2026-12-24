//! Pasting pictures, copied files and long text into the AI chat, and the preview cards that
//! show what is attached to a message.
use crate::ai::attachments::{self, Attachment};
use eframe::egui::{self, Color32, FontId, Rect, RichText, TextureHandle, Vec2, pos2, vec2};

/// The size of one preview card.
pub(crate) const CARD: Vec2 = vec2(104., 92.);
const GAP: f32 = 8.;
/// The height of the name under the preview.
const NAME: f32 = 20.;

/// What a card shows of one attachment. The picture stays on the graphics card, so a sent
/// message keeps its preview without keeping a second copy of the file.
#[derive(Clone)]
pub(crate) struct Preview {
    name: String,
    kind: &'static str,
    picture: Option<TextureHandle>,
    text: String,
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name, self.kind)
    }
}

impl Preview {
    pub(crate) fn new(ctx: &egui::Context, file: &Attachment) -> Self {
        let picture = file.preview_picture().map(|image| {
            let size = [image.width() as usize, image.height() as usize];
            ctx.load_texture(
                "ai-attachment",
                egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )
        });
        Self {
            name: file.name.clone(),
            kind: file.kind(),
            picture,
            text: file.preview_text(),
        }
    }
}

/// Something pasted into the message box that becomes an attachment.
pub(crate) enum Pasted {
    Files(Vec<std::path::PathBuf>),
    Picture(image::DynamicImage),
    LongText(String),
}

/// The files copied in the file manager, if that is what the clipboard holds.
pub(crate) fn copied_files() -> Option<Vec<std::path::PathBuf>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let files = clipboard.get().file_list().ok()?;
    (!files.is_empty()).then_some(files)
}

/// Watches for pastes. egui reports pasted text and pictures, but says
/// nothing when the clipboard is empty or holds only files (as on Windows): it takes the key press, and
/// just the release of a key that was never seen going down gets through.
#[derive(Default)]
pub(crate) struct PasteKeys {
    down: bool,
    pasted: bool,
}

impl PasteKeys {
    /// Whether these events include a paste that brought neither text nor a picture.
    fn silent_paste(&mut self, events: &[egui::Event]) -> bool {
        let mut silent = false;
        for event in events {
            match event {
                egui::Event::Paste(_) | egui::Event::PasteImage(_) => self.pasted = true,
                egui::Event::Key {
                    key: egui::Key::V | egui::Key::Insert | egui::Key::Paste,
                    pressed,
                    ..
                } => {
                    if *pressed {
                        self.down = true;
                    } else {
                        silent |= !self.down && !self.pasted;
                        *self = Self::default();
                    }
                }
                _ => {}
            }
        }
        silent
    }

    /// Whether these events include a paste of any kind, for pasting objects on the label.
    pub(crate) fn pasted(&mut self, events: &[egui::Event]) -> bool {
        self.silent_paste(events)
            || events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)))
    }

    /// Take a paste that becomes an attachment before the message box sees it. Short text is
    /// left for the box.
    pub(crate) fn take(&mut self, ui: &egui::Ui, focused: bool) -> Option<Pasted> {
        if !focused {
            *self = Self::default();
            return None;
        }
        let silent = ui.input(|input| self.silent_paste(&input.events));
        let is_paste = |event: &egui::Event| {
            matches!(event, egui::Event::Paste(_) | egui::Event::PasteImage(_))
        };
        let event = ui.input(|input| input.events.iter().find(|e| is_paste(e)).cloned());
        if event.is_none() && !silent {
            return None;
        }
        // File managers also offer copied files as text (their names or addresses), so
        // files are looked for first.
        let pasted = if let Some(files) = copied_files() {
            Pasted::Files(files)
        } else {
            match event? {
                egui::Event::PasteImage(image) => Pasted::Picture(picture(&image)?),
                egui::Event::Paste(text) if attachments::is_long(&text) => Pasted::LongText(text),
                _ => return None,
            }
        };
        ui.input_mut(|input| input.events.retain(|e| !is_paste(e)));
        Some(pasted)
    }
}

pub(super) fn picture(image: &egui::ColorImage) -> Option<image::DynamicImage> {
    let bytes = image
        .pixels
        .iter()
        .flat_map(|color| color.to_srgba_unmultiplied())
        .collect();
    image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, bytes).map(Into::into)
}

/// Preview cards in rows. With `removable`, each has a × and the one pressed is returned.
pub(crate) fn cards(ui: &mut egui::Ui, files: &[&Preview], removable: bool) -> Option<usize> {
    let columns = (((ui.available_width() + GAP) / (CARD.x + GAP)) as usize).max(1);
    let mut remove = None;
    for (row, chunk) in files.chunks(columns).enumerate() {
        let width = chunk.len() as f32 * (CARD.x + GAP) - GAP;
        let (rect, _) = ui.allocate_exact_size(vec2(width, CARD.y), egui::Sense::hover());
        for (column, file) in chunk.iter().enumerate() {
            let index = row * columns + column;
            let min = rect.min + vec2(column as f32 * (CARD.x + GAP), 0.);
            if card(ui, Rect::from_min_size(min, CARD), index, file, removable) {
                remove = Some(index);
            }
        }
    }
    remove
}

fn card(ui: &mut egui::Ui, rect: Rect, index: usize, file: &Preview, removable: bool) -> bool {
    let visuals = ui.visuals().clone();
    let id = ui.scope_id().with(("ai-file", index));
    let title = format!("{} · {}", file.name, crate::i18n::tr(file.kind));
    let response = ui.interact(rect, id, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &title));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect(
        rect,
        8.,
        crate::ui::theme::card_fill(&visuals),
        egui::Stroke::new(1., visuals.widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );
    let mut area = rect.shrink(5.);
    area.max.y = rect.max.y - NAME;
    if let Some(picture) = &file.picture {
        let size = picture.size_vec2();
        let scale = (area.width() / size.x).min(area.height() / size.y).min(1.);
        egui::Image::new(picture).corner_radius(3.).paint_at(
            &ui.new_child(egui::UiBuilder::new().max_rect(area)),
            Rect::from_center_size(area.center(), size * scale),
        );
    } else {
        // The start of the text, as on a tiny page.
        if removable {
            area.max.x -= 20.;
        }
        let start = file.text.lines().take(8).collect::<Vec<_>>().join("\n");
        painter
            .with_clip_rect(area.intersect(painter.clip_rect()))
            .text(
                area.min,
                egui::Align2::LEFT_TOP,
                start,
                FontId::monospace(7.5),
                visuals.text_color(),
            );
    }
    let mut name = egui::text::LayoutJob::simple_singleline(
        file.name.clone(),
        FontId::proportional(11.),
        visuals.text_color(),
    );
    name.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 12.);
    let name = painter.layout_job(name);
    painter.galley(
        pos2(
            rect.min.x + 6.,
            rect.max.y - NAME / 2. - name.size().y / 2. - 1.,
        ),
        name,
        visuals.text_color(),
    );
    response.on_hover_ui(|ui| {
        ui.set_max_width(420.);
        ui.label(RichText::new(&title).strong());
        if let Some(picture) = &file.picture {
            ui.add(egui::Image::new(picture).max_size(vec2(400., 400.)));
        } else {
            ui.add(egui::Label::new(RichText::new(&file.text).monospace().size(11.)).wrap());
        }
    });
    removable && remove_button(ui, rect, id)
}

/// The × in the corner of a card.
fn remove_button(ui: &mut egui::Ui, card: Rect, id: egui::Id) -> bool {
    let center = pos2(card.max.x - 13., card.min.y + 13.);
    let label = crate::i18n::tr("Remove this file");
    let button = ui
        .interact(
            Rect::from_center_size(center, Vec2::splat(24.)),
            id.with("remove"),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = if button.hovered() {
        Color32::from_rgb(0xc6, 0x28, 0x28)
    } else {
        Color32::from_rgb(0x42, 0x42, 0x42)
    };
    let painter = ui.painter();
    painter.circle(center, 9., fill, egui::Stroke::new(1., Color32::WHITE));
    if button.has_focus() {
        painter.circle_stroke(center, 11., ui.visuals().selection.stroke);
    }
    for (x, y) in [(3., 3.), (3., -3.)] {
        painter.line_segment(
            [center - vec2(x, y), center + vec2(x, y)],
            egui::Stroke::new(1.6, Color32::WHITE),
        );
    }
    button.on_hover_text(label).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(pressed: bool) -> egui::Event {
        egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }
    }

    #[test]
    fn a_paste_without_text_or_picture_is_noticed_once() {
        let mut keys = PasteKeys::default();
        // Files only: the press never arrives.
        assert!(keys.silent_paste(&[key(false)]));
        // Typing the letter v.
        assert!(!keys.silent_paste(&[key(true)]));
        assert!(!keys.silent_paste(&[key(false)]));
        // Text was pasted: the box already has it when the key comes up.
        assert!(!keys.silent_paste(&[egui::Event::Paste("hi".into())]));
        assert!(!keys.silent_paste(&[key(false)]));
        assert!(keys.silent_paste(&[key(false)]));
    }

    #[test]
    fn pasted_pictures_keep_their_colors() {
        let image = egui::ColorImage::new([2, 1], vec![Color32::RED, Color32::TRANSPARENT]);
        let picture = picture(&image).unwrap().into_rgba8();
        assert_eq!(picture.dimensions(), (2, 1));
        assert_eq!(picture.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(picture.get_pixel(1, 0).0[3], 0);
    }
}
