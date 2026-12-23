//! A right-click menu with Cut, Copy, Paste and Select all for every text box in the app.
//! egui's text boxes have no menu of their own, only the keyboard shortcuts.
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

pub(crate) trait TextMenu {
    /// Adds the menu to a text box's response, `text` being the box's own text.
    fn text_menu(self, text: &mut dyn egui::TextBuffer) -> egui::Response;
    /// The same menu for a key or password box: it can be pasted into and cleared, but
    /// never copied out.
    fn secret_text_menu(self, text: &mut dyn egui::TextBuffer) -> egui::Response;
}

impl TextMenu for egui::Response {
    fn text_menu(self, text: &mut dyn egui::TextBuffer) -> egui::Response {
        menu(self, text, false)
    }

    fn secret_text_menu(self, text: &mut dyn egui::TextBuffer) -> egui::Response {
        menu(self, text, true)
    }
}

/// Whether Paste was chosen in the menu of the text box `id` since the last call. The window
/// only pastes text and pictures, so a box that also takes copied files asks for itself.
pub(crate) fn take_paste(ctx: &egui::Context, id: egui::Id) -> bool {
    ctx.data_mut(|data| data.remove_temp::<bool>(id.with("text-menu-paste")))
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

fn menu(response: egui::Response, text: &mut dyn egui::TextBuffer, secret: bool) -> egui::Response {
    let ctx = response.ctx.clone();
    let id = response.id;
    let key = id.with("text-menu-selection");
    let last = id.with("text-menu-last-selection");
    // egui moves the cursor to the pointer on any button press, a right-click too, so the
    // selection is remembered every frame and given back when the menu opens. The menu
    // then acts on what was selected, and the selection stays highlighted under it.
    let secondary = ctx.input(|input| {
        let pointer = &input.pointer;
        pointer.button_pressed(egui::PointerButton::Secondary)
            || pointer.button_down(egui::PointerButton::Secondary)
            || pointer.button_released(egui::PointerButton::Secondary)
    });
    if response.secondary_clicked() {
        let range: Option<CCursorRange> = ctx.data(|data| data.get_temp(last)).flatten();
        ctx.data_mut(|data| data.insert_temp(key, range));
        if let Some(range) = range
            && let Some(mut state) = TextEditState::load(&ctx, id)
        {
            state.cursor.set_char_range(Some(range));
            state.store(&ctx, id);
        }
    } else if !secondary {
        let range = TextEditState::load(&ctx, id).and_then(|state| state.cursor.char_range());
        ctx.data_mut(|data| data.insert_temp(last, range));
    }
    let characters = text.as_str().chars().count();
    let range = ctx
        .data(|data| data.get_temp::<Option<CCursorRange>>(key))
        .flatten()
        .filter(|range| range.primary.index.0.max(range.secondary.index.0) <= characters);
    let selected = range.filter(|range| !range.is_empty());
    let editable = text.is_mutable() && response.enabled();
    let items = [
        (
            Action::Cut,
            "Cut",
            editable && selected.is_some() && !secret,
        ),
        (Action::Copy, "Copy", selected.is_some() && !secret),
        (Action::Paste, "Paste", editable),
        (Action::SelectAll, "Select all", characters > 0),
    ];
    let mut chosen = None;
    response.context_menu(|ui| {
        for (action, label, enabled) in items {
            if ui
                .add_enabled(enabled, egui::Button::new(crate::i18n::tr(label)))
                .clicked()
            {
                chosen = Some(action);
                ui.close();
            }
        }
    });
    let Some(action) = chosen else {
        return response;
    };
    let mut state = TextEditState::load(&ctx, id).unwrap_or_default();
    match action {
        Action::Copy | Action::Cut => {
            let Some(range) = selected else {
                return response;
            };
            ctx.copy_text(range.slice_str(text.as_str()).to_owned());
            let cursor = if action == Action::Cut {
                CCursorRange::one(text.delete_selected(&range))
            } else {
                range
            };
            state.cursor.set_char_range(Some(cursor));
        }
        Action::Paste => {
            // The text goes in where the cursor was, over any selected text. Reading the
            // clipboard is the window's job: it pastes into the box that has the focus.
            state.cursor.set_char_range(range);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ctx.data_mut(|data| data.insert_temp(id.with("text-menu-paste"), true));
        }
        Action::SelectAll => {
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(characters),
            )));
        }
    }
    state.store(&ctx, id);
    response.request_focus();
    if action == Action::Cut {
        let mut response = response;
        response.mark_changed();
        return response;
    }
    response
}
