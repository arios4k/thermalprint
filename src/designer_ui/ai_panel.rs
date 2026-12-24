//! The AI assistant panel of the Label Designer: a chat with the AI service the person
//! set up (bring your own AI), and the AI settings window. Every change the AI makes is
//! applied to the open label at once, and each request is one undo step.
use super::ai_files::{self, Pasted, Preview};
use super::{Designer, icon_button, icon_button_enabled, primary_button, window_start};
use crate::ai::{
    self, Kind, Provider,
    agent::{self, Event, Running},
    attachments::Attachment,
    provider::{Call, Msg, ToolResult},
};
use crate::design::LabelDocument;
use crate::printing::Printer;
use crate::settings::Settings;
use crate::ui::text_menu::TextMenu;
use eframe::egui::{self, Color32, RichText, Vec2};
use std::sync::{Arc, mpsc};

/// One message in the chat as the person sees it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bubble {
    pub from_ai: bool,
    pub text: String,
    /// Previews of the files attached to the person's message.
    pub files: Vec<Preview>,
    /// What the AI changed on the label while writing this reply.
    pub changes: Vec<String>,
    pub error: bool,
    /// Finished files from connected services, such as a shipping label just bought, saved
    /// on the computer and opened in Import & Convert.
    pub received: Vec<ai::received::Received>,
}

/// The test of one provider in AI settings, running in the background.
struct Test {
    id: String,
    result: mpsc::Receiver<Result<(String, Vec<String>), String>>,
}

/// The AI settings window: a working copy of the providers, saved as it changes.
pub(crate) struct SettingsWindow {
    providers: Vec<Provider>,
    default: String,
    chosen: usize,
    /// Showing "Which AI do you use?" to add another.
    adding: bool,
    key: String,
    note: Option<(String, bool)>,
    models: std::collections::HashMap<String, Vec<String>>,
    test: Option<Test>,
    voice_cloud: bool,
    /// Showing the Connected services tab instead of the AIs.
    services_tab: bool,
    services: super::ai_services::ServicesState,
}

#[derive(Default)]
pub(crate) struct AiPanel {
    pub open: bool,
    input: String,
    /// The conversation as sent to the provider, and which provider it was sent to.
    history: Vec<Msg>,
    history_provider: String,
    pub(crate) bubbles: Vec<Bubble>,
    running: Option<Running>,
    /// The tool the AI is using now, for the working line.
    working: Option<String>,
    /// A print the AI asked for, waiting for the person's yes: copies, call and answer.
    print_request: Option<(u16, Call, mpsc::Sender<ToolResult>)>,
    /// The label before the AI's first change in this chat, for "Revert all AI changes".
    baseline: Option<LabelDocument>,
    /// The current request has already saved an undo step.
    request_undo: bool,
    settings: Option<SettingsWindow>,
    pub(crate) focus_input: bool,
    /// Files attached to the message being written.
    attachments: Vec<(Attachment, Preview)>,
    paste_keys: ai_files::PasteKeys,
    /// Why a file could not be attached.
    attach_note: Option<String>,
    /// Voice typing: the recording in progress, the text on its way back, and why it failed.
    recording: Option<ai::voice::Recording>,
    transcribing: Option<mpsc::Receiver<Result<String, String>>>,
    voice_note: Option<String>,
    /// Offering the one-time speech model download, and the download in progress.
    speech_offer: bool,
    speech_download: Option<ai::local_speech::Download>,
    /// How tall the controls under the conversation were last frame, so the conversation
    /// fills exactly the rest.
    composer_height: f32,
}

/// A short "working" line for a tool name.
fn working_line(tool: &str) -> String {
    match tool {
        "get_label" => crate::i18n::tr("Reading the label…").into(),
        "check_barcodes" => crate::i18n::tr("Checking barcodes…").into(),
        "search_stock" | "list_templates" | "list_printers" => {
            crate::i18n::tr("Looking things up…").into()
        }
        agent::PRINT_TOOL | agent::PRINT_FILE_TOOL => {
            crate::i18n::tr("Waiting for you to confirm printing…").into()
        }
        agent::SERVICES_TOOL => crate::i18n::tr("Connecting your services…").into(),
        "add_image" => crate::i18n::tr("Adding the picture…").into(),
        name if name.contains("__") => crate::i18n::trf!(
            "Using {service}…",
            service = service_name(name.split("__").next().unwrap_or_default())
        ),
        _ => crate::i18n::tr("Changing the label…").into(),
    }
}

/// A service's name from the start of its tool names, such as `canva` → Canva.
fn service_name(prefix: &str) -> String {
    ai::services::BUILT_IN
        .iter()
        .find(|b| b.id == prefix)
        .map(|b| b.name.to_owned())
        .unwrap_or_else(|| prefix.to_owned())
}

impl Designer {
    /// Take in what the running request sent: reply text, tool calls and the end.
    pub(super) fn ai_poll(&mut self, ctx: &egui::Context, settings: &Settings) {
        self.ai_voice_poll(ctx, settings);
        let Some(running) = &self.ai.running else {
            return;
        };
        let mut events = Vec::new();
        while let Ok(event) = running.events.try_recv() {
            events.push(event);
        }
        if !events.is_empty() || self.ai.running.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        for event in events {
            match event {
                Event::Text(piece) => {
                    if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai) {
                        bubble.text.push_str(&piece);
                    }
                    self.ai.working = None;
                }
                Event::Working(tool) => self.ai.working = Some(tool),
                Event::Tool { call, reply } => {
                    if call.name == agent::PRINT_TOOL || call.name == agent::PRINT_FILE_TOOL {
                        let copies = call
                            .args
                            .get("copies")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(1)
                            .clamp(1, 999) as u16;
                        self.ai.print_request = Some((copies, call, reply));
                        continue;
                    }
                    let before = self.doc.clone();
                    let (result, change) = agent::label_tool(&mut self.doc, &call, settings.dpi);
                    if let Some(change) = change {
                        self.ai_record_change(before, change);
                    }
                    let _ = reply.send(result);
                }
                Event::Received(file) => {
                    // Kept on the computer and queued in Import & Convert at once, so a
                    // label the person paid for is never lost; printing waits for them.
                    if !self.import_request.contains(&file.path) {
                        self.import_request.push(file.path.clone());
                    }
                    if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai)
                        && !bubble.received.iter().any(|r| r.path == file.path)
                    {
                        bubble.received.push(file);
                    }
                }
                Event::Label(new) => {
                    let before = std::mem::replace(&mut self.doc, new);
                    let line = crate::i18n::tr("Updated the label").to_owned();
                    self.ai_record_change(before, line);
                }
                Event::Finished(history) => {
                    self.ai.history = history;
                    self.ai_finish();
                }
                Event::Failed { error, history } => {
                    self.ai.history = history;
                    let stopped = error == "Stopped";
                    if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai) {
                        if stopped {
                            if !bubble.text.is_empty() {
                                bubble.text.push('\n');
                            }
                            bubble.text.push_str(crate::i18n::tr("Stopped."));
                        } else {
                            bubble.error = true;
                            if !bubble.text.is_empty() {
                                bubble.text.push_str("\n\n");
                            }
                            bubble.text.push_str(&error);
                        }
                    }
                    self.ai_finish();
                }
            }
        }
    }

    /// Voice typing: put the words in the message box when they arrive, and stop a recording
    /// that reached its time limit.
    fn ai_voice_poll(&mut self, ctx: &egui::Context, settings: &Settings) {
        if let Some(receiver) = &self.ai.transcribing {
            match receiver.try_recv() {
                Ok(Ok(text)) => {
                    ai::voice::append(&mut self.ai.input, &text);
                    self.ai.focus_input = true;
                    self.ai.transcribing = None;
                }
                Ok(Err(error)) => {
                    self.ai.voice_note = Some(error);
                    self.ai.transcribing = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200))
                }
                Err(mpsc::TryRecvError::Disconnected) => self.ai.transcribing = None,
            }
        }
        if let Some(download) = &self.ai.speech_download {
            match download.finished() {
                Some(Ok(())) => {
                    self.ai.speech_download = None;
                    self.ai_voice_start();
                }
                Some(Err(error)) => {
                    self.ai.speech_download = None;
                    self.ai.voice_note = Some(error);
                }
                None => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
            }
        }
        if let Some(recording) = &self.ai.recording {
            if recording.finished() {
                self.ai_voice_stop(ctx, settings);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }

    fn ai_voice_start(&mut self) {
        self.ai.voice_note = None;
        match ai::voice::Recording::start() {
            Ok(recording) => self.ai.recording = Some(recording),
            Err(error) => self.ai.voice_note = Some(format!("{error:#}")),
        }
    }

    /// Stop recording and send the words to the AI that writes them down.
    fn ai_voice_stop(&mut self, ctx: &egui::Context, settings: &Settings) {
        let Some(recording) = self.ai.recording.take() else {
            return;
        };
        let provider = voice_provider(settings).cloned();
        let wav = match recording.finish() {
            Ok(wav) => wav,
            Err(error) => {
                self.ai.voice_note = Some(format!("{error:#}"));
                return;
            }
        };
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let text = match &provider {
                Some(provider) => {
                    ai::voice::transcribe(provider, &wav).map_err(|e| ai::explain(&e, provider))
                }
                None => ai::local_speech::transcribe(&wav)
                    .and_then(|text| {
                        if text.is_empty() {
                            anyhow::bail!("{}", crate::i18n::tr("No words were recognized. Try again a little closer to the microphone."))
                        }
                        Ok(text)
                    })
                    .map_err(|e| format!("{e:#}")),
            };
            let _ = sender.send(text);
            repaint.request_repaint();
        });
        self.ai.transcribing = Some(receiver);
    }

    /// Show an AI change on the canvas at once; the first change of a request saves the
    /// label as it was, so one Undo takes back the whole request.
    fn ai_record_change(&mut self, before: LabelDocument, change: String) {
        if self.ai.baseline.is_none() {
            self.ai.baseline = Some(before.clone());
        }
        if !self.ai.request_undo {
            self.push_undo(before);
            self.ai.request_undo = true;
        }
        let ids: Vec<u64> = self.doc.objects.iter().map(|o| o.id).collect();
        self.selected.retain(|id| ids.contains(id));
        self.changed();
        if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai) {
            bubble.changes.push(change);
        }
    }

    fn ai_finish(&mut self) {
        self.ai.running = None;
        self.ai.working = None;
        if let Some((_, call, reply)) = self.ai.print_request.take() {
            let _ = reply.send(ToolResult {
                id: call.id,
                name: call.name,
                content: "Cancelled".into(),
                is_error: true,
            });
        }
        if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai)
            && bubble.text.trim().is_empty()
        {
            bubble.text = if bubble.changes.is_empty() {
                crate::i18n::tr("Done.").into()
            } else {
                crate::i18n::tr("Done. The changes are on the label.").into()
            };
        }
        self.ai.focus_input = true;
    }

    /// Whether files dropped on the window go to the chat: the assistant is open and on.
    pub fn ai_takes_dropped_files(&self, settings: &Settings) -> bool {
        self.ai.open && settings.ai_provider().is_some_and(Provider::ready)
    }

    /// Attach files to the message being written.
    pub fn ai_attach(&mut self, ctx: &egui::Context, paths: Vec<std::path::PathBuf>) {
        self.ai.attach_note = None;
        for path in paths {
            if self
                .ai
                .attachments
                .iter()
                .any(|(a, _)| a.path.as_ref() == Some(&path))
            {
                continue;
            }
            match ai::attachments::read(&path) {
                Ok(file) => {
                    if !self.ai_add_attachment(ctx, file) {
                        break;
                    }
                }
                Err(error) => self.ai.attach_note = Some(format!("{error:#}")),
            }
        }
        self.ai.focus_input = true;
    }

    /// Add one attachment with its preview, or say that the message is full.
    fn ai_add_attachment(&mut self, ctx: &egui::Context, file: Attachment) -> bool {
        if self.ai.attachments.len() >= ai::attachments::MAX_FILES {
            self.ai.attach_note =
                Some(crate::i18n::tr("A message can carry up to 10 files.").into());
            return false;
        }
        let preview = Preview::new(ctx, &file);
        self.ai.attachments.push((file, preview));
        true
    }

    /// Attach what was pasted into the message box: files, a picture or long text.
    fn ai_paste(&mut self, ctx: &egui::Context, pasted: Pasted) {
        self.ai.attach_note = None;
        let unused = |name: &str, extension: &str| {
            let taken = |name: &str| self.ai.attachments.iter().any(|(a, _)| a.name == name);
            let mut full = format!("{name}.{extension}");
            let mut number = 2;
            while taken(&full) {
                full = format!("{name} {number}.{extension}");
                number += 1;
            }
            full
        };
        match pasted {
            Pasted::Files(paths) => self.ai_attach(ctx, paths),
            Pasted::Picture(image) => {
                let name = unused(crate::i18n::tr("Pasted image"), "png");
                match Attachment::pasted_picture(name, image) {
                    Ok(file) => {
                        self.ai_add_attachment(ctx, file);
                    }
                    Err(error) => self.ai.attach_note = Some(format!("{error:#}")),
                }
            }
            Pasted::LongText(text) => {
                let name = unused(crate::i18n::tr("Pasted text"), "txt");
                self.ai_add_attachment(ctx, Attachment::pasted_text(name, text));
            }
        }
    }

    /// Whether there is something to send: words, or files on their own.
    fn ai_can_send(&self) -> bool {
        !self.ai.input.trim().is_empty() || !self.ai.attachments.is_empty()
    }

    fn ai_send(&mut self, ctx: &egui::Context, provider: &Provider, settings: &Settings) {
        let request = self.ai.input.trim().to_owned();
        if !self.ai_can_send() || self.ai.running.is_some() {
            return;
        }
        if self.ai.history_provider != provider.id {
            // A conversation cannot move between providers; start the next one fresh.
            self.ai.history.clear();
            self.ai.history_provider = provider.id.clone();
        }
        self.ai.input.clear();
        let (attachments, files): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.ai.attachments).into_iter().unzip();
        self.ai.attach_note = None;
        self.ai.bubbles.push(Bubble {
            from_ai: false,
            text: request.clone(),
            files,
            ..Default::default()
        });
        let request = if request.is_empty() {
            "Look at the attached files.".to_owned()
        } else {
            request
        };
        self.ai.bubbles.push(Bubble {
            from_ai: true,
            ..Default::default()
        });
        self.ai.request_undo = false;
        self.ai.working = Some(String::new());
        let repaint_ctx = ctx.clone();
        self.ai.running = Some(agent::start(
            provider,
            self.ai.history.clone(),
            request,
            attachments,
            &self.doc,
            &self.selected,
            ai::services::with_built_ins(&settings.ai_services),
            Arc::new(move || repaint_ctx.request_repaint()),
        ));
    }

    fn ai_stop(&mut self) {
        if let Some(running) = &self.ai.running {
            running
                .stop
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some((_, call, reply)) = self.ai.print_request.take() {
            let _ = reply.send(ToolResult {
                id: call.id,
                name: call.name,
                content: "The person stopped the request".into(),
                is_error: true,
            });
        }
    }

    fn ai_new_chat(&mut self) {
        self.ai_stop();
        self.ai.running = None;
        self.ai.history.clear();
        self.ai.bubbles.clear();
        self.ai.baseline = None;
        self.ai.working = None;
        self.ai.attachments.clear();
        self.ai.attach_note = None;
        self.ai.focus_input = true;
    }

    fn ai_revert(&mut self) {
        if let Some(baseline) = self.ai.baseline.take() {
            self.checkpoint();
            self.doc = baseline;
            self.selected.clear();
            self.changed();
            self.status = crate::i18n::tr("AI changes reverted. Ctrl+Z brings them back.").into();
            self.error = false;
        }
    }

    pub(crate) fn ai_open_settings(&mut self, settings: &Settings) {
        let chosen = settings
            .ai_providers
            .iter()
            .position(|p| p.id == settings.ai_default)
            .unwrap_or(0);
        self.ai.settings = Some(SettingsWindow {
            providers: settings.ai_providers.clone(),
            default: settings.ai_default.clone(),
            chosen,
            adding: settings.ai_providers.is_empty(),
            key: String::new(),
            note: None,
            models: Default::default(),
            test: None,
            voice_cloud: settings.ai_voice_cloud,
            services_tab: false,
            services: super::ai_services::ServicesState::new(&settings.ai_services),
        });
    }

    /// AI settings opened on Connected services (documentation screenshots only).
    pub(crate) fn ai_demo_services_tab(&mut self) {
        if let Some(window) = &mut self.ai.settings {
            window.services_tab = true;
        }
    }

    /// AI settings on Connected services with Shopify's form open (documentation
    /// screenshots only).
    pub(crate) fn ai_demo_shopify_form(&mut self) {
        if let Some(window) = &mut self.ai.settings {
            window.services_tab = true;
            window.services.demo_shopify();
        }
    }

    /// The speech model download offer, as on the first press of the microphone
    /// (documentation screenshots only).
    pub(crate) fn ai_demo_voice_offer(&mut self) {
        self.ai.speech_offer = true;
    }

    /// A shipping label bought through Shippo, saved and waiting in Import & Convert
    /// (documentation screenshots only; nothing is bought).
    pub(crate) fn ai_demo_label_saved(&mut self) {
        let folder = std::env::temp_dir().join("thermalprint-demo-labels");
        let _ = std::fs::create_dir_all(&folder);
        let path = folder.join("2026-12-20_Jane-Doe_USPS_9400111899223344556677.pdf");
        let _ = std::fs::write(&path, b"%PDF-1.4 demo");
        self.ai.open = true;
        self.ai.bubbles = vec![
            Bubble {
                from_ai: false,
                text: crate::i18n::tr("Buy the cheapest USPS label for Jane Doe's order.").into(),
                ..Default::default()
            },
            Bubble {
                from_ai: true,
                text: crate::i18n::tr(
                    "Done. I bought USPS Ground Advantage for 5.40 USD (tracking 9400111899223344556677). The label is saved and waiting in Import & Convert, so you can check it and print it when you're ready.",
                )
                .into(),
                received: vec![ai::received::Received {
                    path,
                    service: "Shippo".into(),
                    shipping_label: true,
                    carrier: "USPS".into(),
                    level: "Ground Advantage".into(),
                    price: "5.40 USD".into(),
                    tracking: "9400111899223344556677".into(),
                    recipient: "Jane Doe".into(),
                    saved: 0,
                }],
                ..Default::default()
            },
        ];
    }

    /// A reply written in Markdown, shown formatted: a table, a heading, lists, code and
    /// a link (documentation screenshots only; nothing is bought).
    pub(crate) fn ai_demo_formatted(&mut self) {
        self.ai.open = true;
        self.ai.bubbles = vec![
            Bubble {
                from_ai: false,
                text: crate::i18n::tr("Which labels did I buy this week?").into(),
                ..Default::default()
            },
            Bubble {
                from_ai: true,
                text: crate::i18n::tr(
                    "Here are the **3 labels** you bought this week:\n\n| Recipient | Price |\n|---|---|\n| Jane Doe | 5.40 USD |\n| Ana Ruiz | 9.85 USD |\n| Sam Lee | 11.20 USD |\n\n### Next steps\n1. Press **Open label** to check one in Import & Convert.\n2. Print it when you're ready; *nothing has been printed yet*.\n\n- Tracking for Jane: `9400111899223344556677`\n- Track it on [usps.com](https://tools.usps.com/go/TrackConfirmAction)",
                )
                .into(),
                ..Default::default()
            },
        ];
    }

    /// A picture sent with a message, and a picture, a list and pasted text waiting in the
    /// message box (documentation screenshots only).
    pub(crate) fn ai_demo_attachments(&mut self, ctx: &egui::Context) {
        self.ai.open = true;
        let picture = crate::design_render::render_label(&self.doc, 203)
            .ok()
            .and_then(|label| {
                let name = format!("{}.png", crate::i18n::tr("Pasted image"));
                Attachment::pasted_picture(name, image::DynamicImage::from(label.image)).ok()
            });
        self.ai.bubbles = vec![
            Bubble {
                from_ai: false,
                text: crate::i18n::tr("Make a label that looks like this picture.").into(),
                files: picture.iter().map(|file| Preview::new(ctx, file)).collect(),
                ..Default::default()
            },
            Bubble {
                from_ai: true,
                text: crate::i18n::tr(
                    "Done. The label has the same layout as your picture, with a real barcode you can scan.",
                )
                .into(),
                ..Default::default()
            },
        ];
        let list = "name,address,city\nJane Doe,12 Oak St,Austin TX\nAna Ruiz,8 Elm Ave,Miami FL\nSam Lee,40 Pine Rd,Reno NV";
        for file in picture.into_iter().chain([
            Attachment::pasted_text("orders.csv".into(), list.into()),
            Attachment::pasted_text(
                format!("{}.txt", crate::i18n::tr("Pasted text")),
                "^XA\n^FO50,50^A0N,40^FDJane Doe^FS\n^FO50,110^A0N,30^FD12 Oak St^FS\n^FO50,160^BCN,80^FDTP-1048^FS\n^XZ".into(),
            ),
        ]) {
            self.ai_add_attachment(ctx, file);
        }
        self.ai.input = crate::i18n::tr("Now use the first address in this list").into();
    }

    /// A finished sample conversation that really changed the label (documentation
    /// screenshots only).
    pub(crate) fn ai_demo(&mut self, dpi: u32) {
        let find = |doc: &LabelDocument, start: &str| {
            doc.objects
                .iter()
                .find(|o| matches!(&o.element, crate::design::Element::Text { text, .. } if text.starts_with(start)))
                .map(|o| o.id)
        };
        let order = find(
            &self.doc,
            crate::i18n::tr("SMALL BATCH GOODS / ORDER TP-1048"),
        );
        let bottom = find(&self.doc, crate::i18n::tr("DEMO LABEL / NOT POSTAGE"));
        let mut changes = Vec::new();
        let mut run = |doc: &mut LabelDocument, name: &str, args: serde_json::Value| {
            if let serde_json::Value::Object(args) = args
                && let Ok(outcome) = ai::tools::apply(doc, name, args, dpi)
                && let Some(change) = outcome.change
            {
                changes.push(change);
            }
        };
        let before = self.doc.clone();
        if let Some(id) = order {
            run(
                &mut self.doc,
                "update_object",
                serde_json::json!({"id": id, "bold": true}),
            );
        }
        if let Some(id) = bottom {
            run(
                &mut self.doc,
                "update_object",
                serde_json::json!({"id": id, "content": crate::i18n::tr("FRAGILE · HANDLE WITH CARE"), "bold": true, "align": "center", "font_pt": 11, "x_mm": 9, "y_mm": 139.5, "width_mm": 84, "height_mm": 7}),
            );
            run(
                &mut self.doc,
                "add_objects",
                serde_json::json!({"objects": [{"type": "rectangle", "x_mm": 7, "y_mm": 138, "width_mm": 88, "height_mm": 10, "stroke_mm": 0.6}]}),
            );
        }
        self.ai.baseline = Some(before);
        self.ai.open = true;
        self.ai.bubbles = vec![
            Bubble {
                from_ai: false,
                text: crate::i18n::tr("Make the order number bold, and turn the bottom line into a FRAGILE warning in a box.").into(),
                files: Vec::new(),
                changes: Vec::new(),
                error: false,
                ..Default::default()
            },
            Bubble {
                from_ai: true,
                text: crate::i18n::tr(
                    "Done. The order line is bold, and the bottom line now reads FRAGILE · HANDLE WITH CARE in 11 pt bold, inside a box across the label. The barcode and the address didn't move. Want me to print one?",
                )
                .into(),
                files: Vec::new(),
                changes,
                error: false,
                ..Default::default()
            },
        ];
        self.ai.input = crate::i18n::tr("Print 3 copies").into();
    }

    /// The assistant panel, at the right of the Label Designer.
    pub(super) fn ai_panel(
        &mut self,
        ui: &mut egui::Ui,
        settings: &Settings,
        printers: &[Printer],
    ) {
        let ctx = ui.ctx().clone();
        let provider = settings.ai_provider().filter(|p| p.ready()).cloned();
        ui.horizontal(|ui| {
            ui.heading(crate::i18n::tr("AI assistant"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "Close", "")
                    .on_hover_text(crate::i18n::tr("Close the AI assistant"))
                    .clicked()
                {
                    self.ai.open = false;
                }
                if icon_button(ui, "Settings", "")
                    .on_hover_text(crate::i18n::tr("AI settings"))
                    .clicked()
                {
                    self.ai_open_settings(settings);
                }
                if icon_button_enabled(ui, !self.ai.bubbles.is_empty(), "New document", "")
                    .on_hover_text(crate::i18n::tr("New chat"))
                    .clicked()
                {
                    self.ai_new_chat();
                }
            });
        });
        // Choosing a provider here makes it the default, as in AI settings.
        let ready: Vec<&Provider> = settings.ai_providers.iter().filter(|p| p.ready()).collect();
        if ready.len() > 1 {
            let current = provider
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default();
            egui::ComboBox::from_id_salt("ai-provider")
                .selected_text(current)
                .width((ui.available_width() - 30.).max(120.))
                .show_ui(ui, |ui| {
                    for p in &ready {
                        let label = format!(
                            "{} · {}",
                            p.name,
                            if p.kind == Kind::CommandLine {
                                crate::i18n::tr("command line")
                            } else {
                                p.model.as_str()
                            }
                        );
                        if choice(ui, settings.ai_default == p.id, label).clicked()
                            && settings.ai_default != p.id
                        {
                            self.ai_settings_request =
                                Some((settings.ai_providers.clone(), p.id.clone()));
                        }
                    }
                });
        }
        let Some(provider) = provider else {
            ui.add_space(20.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                for kind in [
                    Kind::Claude,
                    Kind::OpenAi,
                    Kind::Gemini,
                    Kind::Grok,
                    Kind::Compatible,
                    Kind::CommandLine,
                ] {
                    logo(ui, kind, 24.).on_hover_text(crate::i18n::tr(kind.label()));
                }
            });
            ui.add_space(12.);
            ui.label(
                RichText::new(crate::i18n::tr("Connect your own AI"))
                    .strong()
                    .size(16.),
            );
            ui.add_space(4.);
            ui.label(crate::i18n::tr(
                "Describe a label in your own words and your AI makes it here. Use the AI service you already pay for: Claude, OpenAI, Gemini, Grok, a local model, or an AI command line tool. Set one up and test its connection to turn on the chat.",
            ));
            ui.add_space(14.);
            if primary_button(
                ui,
                true,
                "Settings",
                crate::i18n::tr("Set up an AI service…"),
                Vec2::ZERO,
            )
            .clicked()
            {
                self.ai_open_settings(settings);
            }
            ui.add_space(8.);
            ui.add_enabled(
                false,
                egui::TextEdit::multiline(&mut String::new())
                    .hint_text(crate::i18n::tr(
                        "The chat turns on once an AI service passes Test connection",
                    ))
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            );
            return;
        };
        ui.add_space(2.);
        ui.horizontal(|ui| {
            provider_logo(ui, &provider, 18.);
            ui.label(
                RichText::new(crate::i18n::trf!(
                    "Requests go to {provider} under your own account and costs.",
                    provider = provider.name
                ))
                .small()
                .weak(),
            );
        });
        ui.add_space(4.);
        ui.separator();
        // The composer and controls sit at the bottom; the conversation fills the rest.
        let composer_height = if self.ai.composer_height > 0. {
            self.ai.composer_height
        } else {
            150.
        };
        let conversation = (ui.available_height() - composer_height - 4.).max(80.);
        let mut sign_in_error: Option<String> = None;
        egui::ScrollArea::vertical()
            .id_salt("ai-chat")
            .max_height(conversation)
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.ai.bubbles.is_empty() {
                    ui.add_space(12.);
                    ui.label(RichText::new(crate::i18n::tr("Try asking:")).weak());
                    ui.add_space(4.);
                    for example in [
                        crate::i18n::tr("Make a 2 × 1 inch label with the product name and a Code 128 barcode for SKU-1042"),
                        crate::i18n::tr("Center everything and make the title bold"),
                        crate::i18n::tr("Add a QR code for https://example.com in the bottom right corner"),
                    ] {
                        // Wrapped, so a long example never widens the panel.
                        let visuals = ui.visuals().widgets.inactive;
                        let card = egui::Frame::new()
                            .fill(visuals.weak_bg_fill)
                            .stroke(visuals.bg_stroke)
                            .corner_radius(8.)
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(egui::Label::new(RichText::new(example).color(crate::ui::theme::accent(ui.visuals()))).wrap());
                            })
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if card.hovered() {
                            ui.painter().rect_stroke(card.rect, 8., egui::Stroke::new(1.5, crate::ui::theme::accent(ui.visuals())), egui::StrokeKind::Inside);
                        }
                        if card.clicked() {
                            self.ai.input = example.to_owned();
                            self.ai.focus_input = true;
                        }
                        ui.add_space(4.);
                    }
                }
                let width = ui.available_width();
                let count = self.ai.bubbles.len();
                for (index, bubble) in self.ai.bubbles.iter().enumerate() {
                    let last = index + 1 == count;
                    if let Some(path) = bubble_ui(ui, bubble, width, &ctx, &provider) {
                        self.show_import_request = Some(path);
                    }
                    if last
                        && bubble.error
                        && provider.kind == Kind::CommandLine
                        && ai::command_line::sign_in_words(&provider.command).is_some()
                        // Only for the not-signed-in explanation, not for every failure.
                        && bubble.text
                            == crate::i18n::trf!(
                                "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
                                name = provider.name
                            )
                    {
                        ui.horizontal(|ui| {
                            ui.add_space(26.);
                            if primary_button(ui, true, "External link", &crate::i18n::trf!("Sign in to {name}", name = provider.name), Vec2::ZERO).clicked()
                                && let Err(error) = ai::command_line::open_sign_in(&provider.command)
                            {
                                sign_in_error = Some(format!("{error:#}"));
                            }
                        });
                    }
                    if last && bubble.from_ai && self.ai.running.is_some() {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.));
                            let line = match self.ai.working.as_deref() {
                                Some(tool) if !tool.is_empty() => working_line(tool),
                                _ if bubble.text.is_empty() => crate::i18n::tr("Thinking…").into(),
                                _ => crate::i18n::tr("Writing…").into(),
                            };
                            ui.label(RichText::new(line).weak());
                        });
                    }
                    ui.add_space(10.);
                }
            });
        if let Some(text) = sign_in_error {
            self.ai.bubbles.push(Bubble {
                from_ai: true,
                text,
                files: vec![],
                changes: vec![],
                error: true,
                ..Default::default()
            });
        }
        let composer_top = ui.cursor().top();
        if let Some((copies, call, _)) = &self.ai.print_request {
            let copies = *copies;
            let file = call
                .args
                .get(agent::DOWNLOADED)
                .and_then(|v| v.as_str())
                .map(std::path::PathBuf::from);
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let printer = if settings.printer.is_empty() {
                    crate::i18n::tr("No printer").to_owned()
                } else {
                    settings.printer.clone()
                };
                ui.label(
                    RichText::new(if file.is_some() {
                        crate::i18n::trf!(
                            "The AI wants to print {copies} copies of a label from a connected service on {printer}.",
                            copies = copies,
                            printer = printer
                        )
                    } else {
                        crate::i18n::trf!(
                            "The AI wants to print {copies} copies on {printer}.",
                            copies = copies,
                            printer = printer
                        )
                    })
                    .strong(),
                );
                ui.horizontal(|ui| {
                    if primary_button(
                        ui,
                        true,
                        "Print device",
                        crate::i18n::tr("Print"),
                        Vec2::ZERO,
                    )
                    .clicked()
                        && let Some((copies, call, reply)) = self.ai.print_request.take()
                    {
                        let (content, is_error) = if let Some(path) = &file {
                            let options = crate::commands::JobOptions {
                                copies: Some(copies),
                                ..Default::default()
                            };
                            match crate::commands::print(std::slice::from_ref(path), &options) {
                                Ok(report) => (report.to_string(), false),
                                Err(error) => (format!("{error:#}"), true),
                            }
                        } else {
                            let previous = self.copies;
                            self.copies = copies;
                            self.print(settings, printers);
                            self.copies = previous;
                            if self.error {
                                (self.status.clone(), true)
                            } else {
                                (format!("Printing {copies} copies"), false)
                            }
                        };
                        if let Some(bubble) = self.ai.bubbles.last_mut().filter(|b| b.from_ai)
                            && !is_error
                        {
                            bubble.changes.push(crate::i18n::trf!(
                                "Sent {copies} copies to the printer",
                                copies = copies
                            ));
                        }
                        let _ = reply.send(ToolResult {
                            id: call.id,
                            name: call.name,
                            content,
                            is_error,
                        });
                    }
                    if icon_button(ui, "Close", crate::i18n::tr("Don't print")).clicked()
                        && let Some((_, call, reply)) = self.ai.print_request.take()
                    {
                        let _ = reply.send(ToolResult {
                            id: call.id,
                            name: call.name,
                            content: "The person chose not to print".into(),
                            is_error: true,
                        });
                    }
                });
            });
        }
        ui.separator();
        let can_revert =
            self.ai.baseline.as_ref().is_some_and(|b| *b != self.doc) && self.ai.running.is_none();
        if icon_button_enabled(ui, can_revert, "Undo", crate::i18n::tr("Revert all AI changes"))
            .on_hover_text(crate::i18n::tr(
                "Return the label to how it was before the AI's first change in this chat. Your own edits since then are undone too; Ctrl+Z brings everything back.",
            ))
            .clicked()
        {
            self.ai_revert();
        }
        if !self.ai.attachments.is_empty() {
            ui.add_space(2.);
            let remove = egui::ScrollArea::vertical()
                .id_salt("ai-attachments")
                .max_height(ai_files::CARD.y * 2. + 12.)
                .show(ui, |ui| {
                    let files: Vec<&Preview> = self.ai.attachments.iter().map(|(_, p)| p).collect();
                    ai_files::cards(ui, &files, true)
                })
                .inner;
            if let Some(index) = remove {
                self.ai.attachments.remove(index);
                self.ai.attach_note = None;
                self.ai.focus_input = true;
            }
        }
        if let Some(note) = &self.ai.attach_note {
            ui.colored_label(ui.visuals().error_fg_color, note);
        }
        if let Some(note) = &self.ai.voice_note {
            ui.colored_label(ui.visuals().error_fg_color, note);
        }
        self.ai_speech_offer(ui, settings);
        // Escape throws a recording away.
        if self.ai.recording.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            && let Some(recording) = self.ai.recording.take()
        {
            recording.cancel();
        }
        let input_id = egui::Id::unique("ai-input");
        let focused = ui.memory(|m| m.has_focus(input_id));
        // Enter sends; Shift+Enter starts a new line, as in other AI chats.
        let mut send = focused
            && self.ai.running.is_none()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if let Some(pasted) = self.ai.paste_keys.take(ui, focused) {
            self.ai_paste(&ctx, pasted);
        }
        let edit = ui
            .add(
                egui::TextEdit::multiline(&mut self.ai.input)
                    .id(input_id)
                    .hint_text(crate::i18n::tr(
                        "Describe a label or a change… (Enter sends, Shift+Enter adds a line)",
                    ))
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            )
            .text_menu(&mut self.ai.input);
        let edit = edit.accessible_name(crate::i18n::tr("Message to the AI"));
        if crate::ui::text_menu::take_paste(&ctx, input_id)
            && let Some(files) = ai_files::copied_files()
        {
            self.ai_paste(&ctx, Pasted::Files(files));
        }
        if std::mem::take(&mut self.ai.focus_input) {
            edit.request_focus();
        }
        ui.horizontal(|ui| {
            if self.ai.running.is_some() {
                if icon_button(ui, "Pause", crate::i18n::tr("Stop")).on_hover_text(crate::i18n::tr("Stop the AI. Changes already made stay on the label.")).clicked() {
                    self.ai_stop();
                }
            } else if primary_button(ui, self.ai_can_send(), "Play", crate::i18n::tr("Send"), Vec2::ZERO).clicked() {
                send = true;
            }
            if icon_button(ui, "Attach", "")
                .on_hover_text(crate::i18n::tr("Attach files: pictures, PDFs, text, CSV, spreadsheets or ZPL. You can also paste them in the message or drop them on the window."))
                .clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .add_filter(crate::i18n::tr("Files for the AI"), &crate::ui::any_case(&ai::attachments::extensions()))
                    .pick_files()
            {
                self.ai_attach(&ctx, paths);
            }
            self.ai_voice_controls(ui, settings);
            ui.label(RichText::new(&provider.name).small().weak());
        });
        let used = ui.cursor().top() - composer_top;
        if (used - self.ai.composer_height).abs() > 0.5 {
            self.ai.composer_height = used;
            ctx.request_repaint();
        }
        if send {
            self.ai_send(&ctx, &provider, settings);
        }
    }

    /// The microphone button, or the recording time and level while recording.
    fn ai_voice_controls(&mut self, ui: &mut egui::Ui, settings: &Settings) {
        let ctx = ui.ctx().clone();
        if let Some(recording) = &self.ai.recording {
            let seconds = recording.elapsed().as_secs();
            let level = recording.level();
            let stop = ui
                .add(
                    egui::Button::new(
                        RichText::new(crate::i18n::trf!("■ Done {time}", time = format!("{}:{:02}", seconds / 60, seconds % 60)))
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(0xc6, 0x28, 0x28)),
                )
                .on_hover_text(crate::i18n::tr("Stop recording and write down what you said. Escape throws the recording away."));
            // A small level meter, so it's clear the microphone hears you.
            let (rect, _) = ui.allocate_exact_size(Vec2::new(36., 8.), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 3., ui.visuals().faint_bg_color);
            let mut filled = rect;
            filled.set_width(rect.width() * level.sqrt());
            ui.painter()
                .rect_filled(filled, 3., crate::ui::theme::accent(ui.visuals()));
            if stop.clicked() {
                self.ai_voice_stop(&ctx, settings);
            }
            return;
        }
        if self.ai.transcribing.is_some() {
            ui.spinner();
            ui.label(
                RichText::new(crate::i18n::tr("Writing down what you said…"))
                    .small()
                    .weak(),
            );
            return;
        }
        if let Some(download) = &self.ai.speech_download {
            let (done, total) = download.progress();
            ui.add(
                egui::ProgressBar::new(done as f32 / total as f32)
                    .desired_width(120.)
                    .text(format!(
                        "{} / {} MB",
                        ai::local_speech::megabytes(done),
                        ai::local_speech::megabytes(total)
                    )),
            )
            .on_hover_text(crate::i18n::tr(
                "Downloading the speech model. Recording starts when it's ready.",
            ));
            if ui.small_button(crate::i18n::tr("Cancel")).clicked() {
                download.cancel();
            }
            return;
        }
        let speaker = voice_provider(settings);
        let button = icon_button(ui, "Microphone", "");
        let button = match speaker {
            Some(p) => button.on_hover_text(crate::i18n::trf!(
                "Dictate your message instead of typing it. What you say is sent to {name} to turn it into text, and you can check it before sending.",
                name = p.name
            )),
            None => button.on_hover_text(crate::i18n::tr(
                "Dictate your message instead of typing it. Speech is recognized on this computer, so it works with every AI and what you say never leaves this computer. You can check the text before sending.",
            )),
        };
        if button.clicked() {
            if speaker.is_none() && !ai::local_speech::installed() {
                self.ai.voice_note = None;
                self.ai.speech_offer = true;
            } else {
                self.ai_voice_start();
            }
        }
    }

    /// The one-time offer to download the speech model, shown above the message box.
    fn ai_speech_offer(&mut self, ui: &mut egui::Ui, settings: &Settings) {
        if !self.ai.speech_offer {
            return;
        }
        let size = ai::local_speech::model_megabytes();
        crate::ui::theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                mic_icon(ui, 32.);
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::tr("Turn on voice typing")).strong().size(15.));
                    ui.label(crate::i18n::trf!(
                        "Speech is recognized right on this computer: it's free, works with every AI and what you say never leaves this computer. It needs a one-time download of a speech model ({size} MB).",
                        size = size
                    ));
                });
            });
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if primary_button(ui, true, "Microphone", &crate::i18n::trf!("Download ({size} MB)", size = size), Vec2::ZERO).clicked() {
                    self.ai.speech_offer = false;
                    let repaint = ui.ctx().clone();
                    self.ai.speech_download = Some(ai::local_speech::Download::start(move || repaint.request_repaint()));
                }
                if ui.button(crate::i18n::tr("Not now")).clicked() {
                    self.ai.speech_offer = false;
                }
            });
            if let Some(p) = ai::voice::speech_provider(&settings.ai_providers, Some(&settings.ai_default))
                    && ui.link(crate::i18n::trf!("Use {name} instead", name = p.name)).clicked()
            {
                self.ai.speech_offer = false;
                self.ai_voice_request = Some(true);
            }
        });
        ui.add_space(4.);
    }

    /// The AI settings window: a guided setup in plain words. Pick your AI, get a key,
    /// paste it, connect. Addresses, model names and commands wait under Advanced.
    pub(super) fn ai_settings_window(&mut self, ctx: &egui::Context, settings: &Settings) {
        let Some(window) = &mut self.ai.settings else {
            return;
        };
        if let Some(test) = &window.test
            && let Ok(result) = test.result.try_recv()
        {
            let id = test.id.clone();
            window.test = None;
            if let Some(p) = window.providers.iter_mut().find(|p| p.id == id) {
                match result {
                    Ok((detail, models)) => {
                        if p.model.trim().is_empty()
                            && let Some(first) = models.first()
                        {
                            p.model = first.clone();
                        }
                        p.verified = true;
                        // The first AI that connects is the one the assistant uses.
                        if !window.providers_ready_default(&id) {
                            window.default = id.clone();
                        }
                        if !models.is_empty() {
                            window.models.insert(id, models);
                        }
                        window.note = Some((detail, false));
                    }
                    Err(error) => {
                        p.verified = false;
                        window.note = Some((error, true));
                    }
                }
            }
        }
        if window.test.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut open = true;
        let mut remove: Option<usize> = None;
        egui::Window::new(crate::i18n::tr("AI settings"))
            .default_pos(window_start(ctx))
            .open(&mut open)
            .collapsible(false)
            .default_width(720.)
            .frame(egui::Frame::window(&ctx.global_style()).inner_margin(egui::Margin::same(16)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // White on the selected tab's green, which black text can't be read on.
                    let tab = |selected: bool, text: &str| {
                        let text = RichText::new(text).strong();
                        if selected { text.color(Color32::WHITE) } else { text }
                    };
                    if ui.selectable_label(!window.services_tab, tab(!window.services_tab, crate::i18n::tr("Your AI"))).clicked() {
                        window.services_tab = false;
                    }
                    if ui.selectable_label(window.services_tab, tab(window.services_tab, crate::i18n::tr("Connected services"))).clicked() {
                        window.services_tab = true;
                    }
                });
                ui.separator();
                ui.add_space(4.);
                if window.services_tab {
                    ui.set_min_width(640.);
                    // Five built-in services and the person's own: scroll when they don't fit.
                    let room = (ctx.content_rect().height() - 220.).max(240.);
                    egui::ScrollArea::vertical()
                        .max_height(room)
                        .min_scrolled_height(room.min(560.))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            super::ai_services::services_tab(ui, ctx, &mut window.services);
                        });
                    return;
                }
                ui.horizontal_top(|ui| {
                    // Saved AI services, when there are any.
                    if !window.providers.is_empty() {
                        ui.vertical(|ui| {
                            ui.set_width(180.);
                            ui.label(RichText::new(crate::i18n::tr("Your AI services")).strong());
                            ui.add_space(6.);
                            for (index, p) in window.providers.iter().enumerate() {
                                let mark = if p.ready() { "✓" } else { "○" };
                                let mut label = format!("{} {mark}", p.name);
                                if p.id == window.default {
                                    label.push_str(&format!("\n{}", crate::i18n::tr("used by the assistant")));
                                }
                                let clicked = ui
                                    .horizontal(|ui| {
                                        provider_logo(ui, p, 20.);
                                        choice(ui, !window.adding && window.chosen == index, label).clicked()
                                    })
                                    .inner;
                                ui.add_space(2.);
                                if clicked {
                                    window.chosen = index;
                                    window.adding = false;
                                    window.key.clear();
                                    window.note = None;
                                }
                            }
                            ui.add_space(6.);
                            if icon_button(ui, "AI assistant", crate::i18n::tr("Add another AI")).clicked() {
                                window.adding = true;
                                window.note = None;
                            }
                        });
                        // A gap, not a separator: a vertical separator would stretch the
                        // window to the full height of the screen.
                        ui.add_space(24.);
                    }
                    ui.vertical(|ui| {
                        ui.set_min_width(460.);
                        ui.spacing_mut().item_spacing.y = 6.;
                        if window.adding || window.providers.is_empty() {
                            choose_kind(ui, window);
                            return;
                        }
                        let Some(p) = window.providers.get_mut(window.chosen) else {
                            return;
                        };
                        let before = p.clone();
                        provider_steps(ui, ctx, p, &mut window.key, &mut window.note, &mut window.test, &window.models);
                        if p.kind != before.kind || p.base_url != before.base_url || (p.model != before.model && p.kind != Kind::CommandLine) || p.command != before.command {
                            p.verified = false;
                        }
                        ui.add_space(8.);
                        ui.horizontal_wrapped(|ui| {
                            if p.ready() && window.default != p.id {
                                if primary_button(ui, true, "AI assistant", crate::i18n::tr("Use this AI in the assistant"), Vec2::ZERO).clicked() {
                                    window.default = p.id.clone();
                                }
                            } else if p.ready() {
                                ui.label(RichText::new(crate::i18n::tr("✓ The assistant uses this AI.")).strong());
                            }
                            if icon_button(ui, "Delete", crate::i18n::tr("Remove this AI")).clicked() {
                                remove = Some(window.chosen);
                            }
                        });
                    });
                });
                ui.add_space(10.);
                ui.separator();
                ui.add_space(4.);
                voice_settings(ui, window);
                ui.label(RichText::new(crate::i18n::tr(
                    "Your requests and the label go straight from this computer to the AI you choose, under your own account, and that service bills you for what you use. Nothing goes to ThermalPrint. Keys are kept in your system's password store.",
                )).small().weak());
            });
        if let Some(index) = remove {
            let removed = window.providers.remove(index);
            ai::keys::remove(&removed.id);
            if window.default == removed.id {
                window.default = window
                    .providers
                    .iter()
                    .find(|p| p.ready())
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
            }
            window.chosen = window.chosen.min(window.providers.len().saturating_sub(1));
            window.note = None;
        }
        if window.voice_cloud != settings.ai_voice_cloud {
            self.ai_voice_request = Some(window.voice_cloud);
        }
        let services = window.services.to_save();
        if services != settings.ai_services {
            self.ai_services_request = Some(services);
        }
        if window.providers != settings.ai_providers || window.default != settings.ai_default {
            self.ai_settings_request = Some((window.providers.clone(), window.default.clone()));
        }
        if !open {
            self.ai.settings = None;
        }
    }
}

impl SettingsWindow {
    /// Whether the assistant already uses a working AI other than `id`.
    fn providers_ready_default(&self, id: &str) -> bool {
        self.default != id
            && self
                .providers
                .iter()
                .any(|p| p.id == self.default && p.ready())
    }
}

/// The microphone, drawn like the toolbar icons (emoji fonts don't have it everywhere).
fn mic_icon(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    super::paint_tool_icon_scaled(
        ui.painter(),
        rect.center(),
        crate::ui::theme::accent(ui.visuals()),
        "Microphone",
        size / 24.,
    );
}

/// The AI that writes down dictation, or `None` when speech is recognized on this computer.
fn voice_provider(settings: &Settings) -> Option<&Provider> {
    settings
        .ai_voice_cloud
        .then(|| ai::voice::speech_provider(&settings.ai_providers, Some(&settings.ai_default)))
        .flatten()
}

/// Voice typing in AI settings: on this computer (the default) or with a connected AI.
fn voice_settings(ui: &mut egui::Ui, window: &mut SettingsWindow) {
    ui.horizontal(|ui| {
        mic_icon(ui, 20.);
        ui.label(RichText::new(crate::i18n::tr("Voice typing")).strong());
    });
    let cloud = ai::voice::speech_provider(&window.providers, Some(&window.default));
    let size = ai::local_speech::model_megabytes();
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut window.voice_cloud, false, crate::i18n::tr("On this computer (free, private)"));
        match cloud {
            Some(p) => {
                ui.radio_value(&mut window.voice_cloud, true, crate::i18n::trf!("With {name}", name = p.name));
            }
            None => {
                ui.add_enabled(false, egui::RadioButton::new(false, crate::i18n::tr("With a connected AI")))
                    .on_disabled_hover_text(crate::i18n::tr("Connect OpenAI, Gemini or Grok, or an OpenAI-compatible service with a speech model, to use its speech service instead."));
            }
        }
    });
    // Say why the second choice is off, and how to turn it on.
    if cloud.is_none() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "\"With a connected AI\" needs OpenAI, Gemini or Grok: Claude and AI apps on this computer can't turn speech into text.",
                ))
                .small()
                .weak(),
            );
            if !window.adding
                && !window.providers.is_empty()
                && ui
                    .link(RichText::new(crate::i18n::tr("Add one…")).small())
                    .clicked()
            {
                window.adding = true;
            }
        });
    }
    if window.voice_cloud && cloud.is_some() {
        ui.label(
            RichText::new(crate::i18n::tr(
                "What you say is sent to that service to turn it into text, under your account.",
            ))
            .small()
            .weak(),
        );
    } else if ai::local_speech::installed() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::i18n::trf!("✓ The speech model is on this computer ({size} MB). It works with every AI, and nothing you say leaves this computer.", size = size)).small());
            if ui.small_button(crate::i18n::tr("Delete the model")).on_hover_text(crate::i18n::tr("Frees the space. It is downloaded again the next time you dictate.")).clicked() {
                let _ = ai::local_speech::remove();
            }
        });
    } else {
        ui.label(RichText::new(crate::i18n::trf!("The first time you press the microphone button, ThermalPrint offers to download its speech model ({size} MB, once). After that, it works with every AI, offline, and nothing you say leaves this computer.", size = size)).small().weak());
    }
    ui.add_space(4.);
}

/// "Which AI do you use?": one large button per kind of AI.
fn choose_kind(ui: &mut egui::Ui, window: &mut SettingsWindow) {
    ui.heading(crate::i18n::tr("Which AI do you use?"));
    ui.label(crate::i18n::tr(
        "Pick the AI you want to use. An AI on this computer can be free; the others use your own account. You can add more later.",
    ));
    ui.add_space(12.);
    // What runs on this computer comes first: no account or key to buy.
    let choices = [
        (
            Kind::CommandLine,
            crate::i18n::tr("An AI app on this computer"),
            crate::i18n::tr(
                "Claude Code, Codex, Antigravity CLI or GitHub Copilot, already signed in",
            ),
        ),
        (
            Kind::Compatible,
            crate::i18n::tr("Local AI or another service"),
            crate::i18n::tr("Ollama, LM Studio, OpenRouter and others"),
        ),
        (Kind::Claude, "Claude", crate::i18n::tr("From Anthropic")),
        (
            Kind::OpenAi,
            "ChatGPT / OpenAI",
            crate::i18n::tr("GPT models, including Codex models"),
        ),
        (Kind::Gemini, "Gemini", crate::i18n::tr("From Google")),
        (Kind::Grok, "Grok", crate::i18n::tr("From xAI")),
    ];
    egui::Grid::new("ai-kinds")
        .num_columns(2)
        .spacing([14., 14.])
        .show(ui, |ui| {
            for (index, (kind, title, line)) in choices.into_iter().enumerate() {
                // A card per AI: its name, and underneath who makes it, the same size for all.
                let visuals = ui.visuals().widgets.inactive;
                let card = egui::Frame::new()
                    .fill(visuals.weak_bg_fill)
                    .stroke(visuals.bg_stroke)
                    .corner_radius(8.)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(300.);
                        ui.set_min_height(44.);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            logo(ui, kind, 32.);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(title).strong().size(15.));
                                ui.add(egui::Label::new(RichText::new(line).small().weak()).wrap());
                            });
                        });
                    })
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if card.hovered() {
                    ui.painter().rect_stroke(
                        card.rect,
                        8.,
                        egui::Stroke::new(1.5, crate::ui::theme::accent(ui.visuals())),
                        egui::StrokeKind::Inside,
                    );
                }
                if card.on_hover_text(crate::i18n::tr(kind.label())).clicked()
                    && window.providers.len() < crate::settings::MAX_AI_PROVIDERS
                {
                    window.providers.push(Provider::new(kind));
                    window.chosen = window.providers.len() - 1;
                    window.adding = false;
                    window.key.clear();
                    window.note = None;
                }
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}

fn step(ui: &mut egui::Ui, number: u8, title: &str) {
    ui.add_space(10.);
    ui.label(RichText::new(format!("{number}. {title}")).strong());
}

/// The numbered steps for one AI, with Advanced folded away.
fn provider_steps(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    p: &mut Provider,
    key: &mut String,
    note: &mut Option<(String, bool)>,
    test: &mut Option<Test>,
    models: &std::collections::HashMap<String, Vec<String>>,
) {
    ui.horizontal(|ui| {
        provider_logo(ui, p, 28.);
        ui.heading(crate::i18n::trf!("Connect {name}", name = p.name));
    });
    ui.add_space(4.);
    let saved_key = ai::keys::load(&p.id);
    let mut connect = false;
    let mut number = 1;
    match p.kind {
        Kind::CommandLine => {
            step(ui, number, crate::i18n::tr("Choose your AI app"));
            number += 1;
            ui.horizontal_wrapped(|ui| {
                for (name, command) in ai::command_line::PRESETS {
                    logo_named(ui, app_logo(command), 18.);
                    if choice(ui, p.command == command, name).clicked() {
                        p.command = command.into();
                        p.name = name.into();
                    }
                }
            });
            step(
                ui,
                number,
                crate::i18n::tr("Make sure it is installed and signed in"),
            );
            number += 1;
            ui.label(crate::i18n::tr(
                "Open a terminal, start the app once and sign in with your account. ThermalPrint then uses it with your subscription, with no API key.",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to("Claude Code", "https://code.claude.com/docs/en/setup");
                ui.hyperlink_to("Codex CLI", "https://developers.openai.com/codex/cli");
                ui.hyperlink_to("Antigravity CLI", "https://antigravity.google/docs/cli/");
                ui.hyperlink_to(
                    "GitHub Copilot CLI",
                    "https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli",
                );
            });
            if ai::command_line::sign_in_words(&p.command).is_some() {
                ui.add_space(4.);
                if icon_button(ui, "External link", crate::i18n::tr("Sign in…"))
                    .on_hover_text(crate::i18n::tr(
                        "Opens a terminal window that signs you in to this AI app",
                    ))
                    .clicked()
                {
                    *note = Some(match ai::command_line::open_sign_in(&p.command) {
                        Ok(()) => (
                            crate::i18n::tr(
                                "Finish signing in in the window that opened, then press Connect.",
                            )
                            .to_owned(),
                            false,
                        ),
                        Err(error) => (format!("{error:#}"), true),
                    });
                }
            }
        }
        Kind::Compatible => {
            step(ui, number, crate::i18n::tr("Choose what you use"));
            number += 1;
            ui.horizontal_wrapped(|ui| {
                for (name, address) in [
                    ("Ollama", "http://localhost:11434/v1"),
                    ("LM Studio", "http://localhost:1234/v1"),
                    ("OpenRouter", "https://openrouter.ai/api/v1"),
                ] {
                    if choice(ui, p.base_url == address, name).clicked() {
                        p.base_url = address.into();
                        p.name = name.into();
                        p.model.clear();
                    }
                }
            });
            ui.label(RichText::new(crate::i18n::tr(
                "Local AI runs on this computer for free; start Ollama or LM Studio and download a model that supports tools first. For other services, enter their address under Advanced.",
            )).weak());
            step(
                ui,
                number,
                crate::i18n::tr("Paste your key, if the service needs one"),
            );
            number += 1;
            key_row(ui, p, key, saved_key.as_deref(), note, &mut connect);
        }
        _ => {
            step(ui, number, crate::i18n::tr("Get your key"));
            number += 1;
            ui.horizontal_wrapped(|ui| {
                if let Some(page) = p.kind.key_page()
                    && icon_button(
                        ui,
                        "External link",
                        &crate::i18n::trf!("Open the {name} key page", name = p.name),
                    )
                    .clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(page));
                }
                ui.label(
                    RichText::new(crate::i18n::tr("Sign in, create a key, and copy it.")).weak(),
                );
            });
            step(ui, number, crate::i18n::tr("Paste your key"));
            number += 1;
            key_row(ui, p, key, saved_key.as_deref(), note, &mut connect);
        }
    }
    step(ui, number, crate::i18n::tr("Connect"));
    ui.horizontal_wrapped(|ui| {
        let testing = test.is_some();
        if primary_button(
            ui,
            !testing,
            "Check",
            crate::i18n::tr("Connect"),
            Vec2::ZERO,
        )
        .clicked()
        {
            connect = true;
        }
        if testing {
            ui.add(egui::Spinner::new().size(14.));
            ui.label(crate::i18n::tr("Connecting…"));
        }
    });
    if connect && test.is_none() {
        if !key.trim().is_empty() {
            let stored = ai::keys::save(&p.id, key);
            key.clear();
            if stored == ai::keys::Stored::SessionOnly {
                *note = Some((crate::i18n::tr("This computer has no password store ThermalPrint can use, so the key is kept only until ThermalPrint closes.").into(), true));
            }
        }
        p.verified = false;
        let (sender, result) = mpsc::channel();
        let tested = p.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(test_provider(&tested));
            repaint.request_repaint();
        });
        *test = Some(Test {
            id: p.id.clone(),
            result,
        });
    }
    match note {
        Some((text, error)) => {
            let color = if *error {
                ui.visuals().error_fg_color
            } else {
                crate::ui::theme::accent(ui.visuals())
            };
            ui.colored_label(color, format!("{} {text}", if *error { "⚠" } else { "✓" }));
        }
        None if p.ready() => {
            ui.colored_label(
                crate::ui::theme::accent(ui.visuals()),
                crate::i18n::tr("✓ Connected and ready."),
            );
        }
        None => {}
    }
    model_row(
        ui,
        p,
        models.get(&p.id).map(Vec::as_slice).unwrap_or_default(),
    );
    ui.add_space(4.);
    egui::CollapsingHeader::new(crate::i18n::tr("Advanced"))
        .id_salt(("ai-advanced", p.id.clone()))
        .show(ui, |ui| {
            egui::Grid::new("ai-advanced-grid").num_columns(2).spacing([8., 6.]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut p.name).desired_width(240.)).text_menu(&mut p.name);
                ui.end_row();
                if p.kind == Kind::CommandLine {
                    ui.label(crate::i18n::tr("Command"));
                    ui.add(egui::TextEdit::multiline(&mut p.command).desired_rows(2).desired_width(300.)).text_menu(&mut p.command);
                    ui.end_row();
                } else {
                    ui.label(crate::i18n::tr("Address"));
                    ui.add(egui::TextEdit::singleline(&mut p.base_url).desired_width(300.)).text_menu(&mut p.base_url);
                    ui.end_row();
                    if matches!(p.kind, Kind::OpenAi | Kind::Compatible) {
                        ui.label(crate::i18n::tr("Speech model"));
                        ui.add(
                            egui::TextEdit::singleline(&mut p.speech_model)
                                .hint_text(if p.kind == Kind::OpenAi { ai::voice::OPENAI_SPEECH_MODEL } else { "whisper-large-v3-turbo" })
                                .desired_width(200.),
                        ).text_menu(&mut p.speech_model)
                        .on_hover_text(crate::i18n::tr("For voice typing: the model that turns speech into text. Leave it empty for OpenAI's default; for other services, enter one they offer to turn voice typing on."));
                        ui.end_row();
                    }
                }
            });
            if p.kind == Kind::CommandLine {
                ui.label(RichText::new(crate::i18n::tr(
                    "ThermalPrint sends the request on standard input. {mcp_config} is a file that connects ThermalPrint's MCP server, {thermalprint} is the ThermalPrint command and {label} is the label file.",
                )).small().weak());
            }
        });
}

/// Which model this AI uses, in plain view: the recommended one, the ones the account
/// offers (listed after Connect, such as the models installed in Ollama), or any other name.
fn model_row(ui: &mut egui::Ui, p: &mut Provider, listed: &[String]) {
    let mut options: Vec<(String, String)> = Vec::new();
    if p.kind == Kind::CommandLine {
        options.push((
            String::new(),
            crate::i18n::tr("The app's own default").to_owned(),
        ));
        for model in ai::command_line::suggested_models(&p.command) {
            options.push(((*model).to_owned(), (*model).to_owned()));
        }
    } else {
        let recommended = p.kind.default_model();
        if !recommended.is_empty() {
            options.push((
                recommended.to_owned(),
                crate::i18n::trf!("{model} (recommended)", model = recommended),
            ));
        }
    }
    for model in listed {
        if !options.iter().any(|(m, _)| m == model) {
            options.push((model.clone(), model.clone()));
        }
    }
    // A model typed by hand stays in its own field; picking "Other model…" opens it.
    let other_id = egui::Id::unique(("ai-model-other", p.id.clone()));
    let listed_now = options.iter().any(|(m, _)| *m == p.model.trim());
    let mut other = ui.data(|d| d.get_temp::<bool>(other_id)).unwrap_or(false) || !listed_now;
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Model")).strong());
        let current = if other {
            crate::i18n::tr("Other model…").to_owned()
        } else {
            options
                .iter()
                .find(|(m, _)| *m == p.model.trim())
                .map(|(_, label)| label.clone())
                .unwrap_or_default()
        };
        egui::ComboBox::from_id_salt(("ai-model", p.id.clone()))
            .selected_text(current)
            .width(260.)
            .show_ui(ui, |ui| {
                for (model, label) in &options {
                    if choice(ui, !other && p.model.trim() == model, label.as_str()).clicked() {
                        p.model = model.clone();
                        other = false;
                    }
                }
                ui.separator();
                if choice(ui, other, crate::i18n::tr("Other model…")).clicked() {
                    other = true;
                }
            });
        if other {
            ui.add(
                egui::TextEdit::singleline(&mut p.model)
                    .hint_text(crate::i18n::tr("Model name"))
                    .desired_width(200.),
            )
            .text_menu(&mut p.model);
        }
    });
    ui.data_mut(|d| d.insert_temp(other_id, other));
    let hint = if p.kind == Kind::CommandLine {
        crate::i18n::tr("Leave it on the app's default, or pick a model your plan includes.")
    } else if listed.is_empty() {
        crate::i18n::tr(
            "The recommended model is chosen for you. After Connect, the list shows every model your account offers.",
        )
    } else {
        crate::i18n::tr(
            "The list shows every model your account offers. Changing it needs Connect again.",
        )
    };
    ui.label(RichText::new(hint).small().weak());
}

fn key_row(
    ui: &mut egui::Ui,
    p: &mut Provider,
    key: &mut String,
    saved: Option<&str>,
    note: &mut Option<(String, bool)>,
    connect: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        let field = ui
            .add(
                egui::TextEdit::singleline(key)
                    .password(true)
                    .desired_width(260.)
                    .hint_text(match saved {
                        Some(saved) => {
                            crate::i18n::trf!("Saved key {key}", key = ai::keys::masked(saved))
                        }
                        None => crate::i18n::tr("Paste your key here").to_owned(),
                    }),
            )
            .secret_text_menu(key);
        let field = field.accessible_name(crate::i18n::tr("API key"));
        if field.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && !key.trim().is_empty()
        {
            *connect = true;
        }
        if saved.is_some() && ui.small_button(crate::i18n::tr("Remove key")).clicked() {
            ai::keys::remove(&p.id);
            p.verified = false;
            *note = None;
        }
    });
}

/// Connect: list the models (which checks the address and key without spending any
/// credit) and make sure the chosen model is offered. For an AI app, check that it starts.
fn test_provider(p: &Provider) -> Result<(String, Vec<String>), String> {
    if p.kind == Kind::CommandLine {
        if let Some(problem) = p.problem() {
            return Err(crate::i18n::tr(problem).into());
        }
        return ai::command_line::check(&p.command)
            .map(|version| (crate::i18n::trf!("Found {tool}. The AI assistant is ready.", tool = if version.is_empty() { p.name.clone() } else { version }), vec![]))
            .map_err(|e| if e.is::<ai::command_line::SignedOut>() {
                crate::i18n::trf!("You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then press Connect again.", name = p.name)
            } else if e.is::<ai::command_line::NotFound>() {
                ai::explain(&e, p)
            } else {
                crate::i18n::trf!("ThermalPrint couldn't start {name}. Install it, open it once in a terminal to sign in, then press Connect again.", name = p.name)
            });
    }
    if p.kind.needs_key() && ai::keys::load(&p.id).is_none() {
        return Err(crate::i18n::tr("Paste your key first.").into());
    }
    let models = ai::provider::list_models(&p.endpoint()).map_err(|e| ai::explain(&e, p))?;
    let model = if p.model.trim().is_empty() {
        models.first().cloned().ok_or_else(|| crate::i18n::tr("Connected, but there are no models yet. Download a model in your AI program, then press Connect again.").to_owned())?
    } else {
        p.model.trim().to_owned()
    };
    if !models.is_empty() && !models.contains(&model) {
        return Err(crate::i18n::trf!(
            "Connected, but your account doesn't offer the model \"{model}\". Open Advanced and choose a model from the list.",
            model = model
        ));
    }
    Ok((
        crate::i18n::trf!(
            "Connected to {name}. The AI assistant is ready.",
            name = p.name
        ),
        models,
    ))
}

/// One message in the chat. Returns a saved file to show in Import & Convert when the
/// person presses its Open button.
fn bubble_ui(
    ui: &mut egui::Ui,
    bubble: &Bubble,
    width: f32,
    ctx: &egui::Context,
    provider: &Provider,
) -> Option<std::path::PathBuf> {
    let mut open = None;
    let visuals = ui.visuals().clone();
    let (fill, text_color) = if bubble.from_ai {
        (
            visuals.faint_bg_color,
            if bubble.error {
                visuals.error_fg_color
            } else {
                visuals.text_color()
            },
        )
    } else {
        // The same deep green as the Send button, so white text reads well in both themes.
        (crate::ui::theme::ACCENT_LIGHT, Color32::WHITE)
    };
    // A column at most 86% as wide as the chat, at the left for the AI and at the right for
    // the person; the bubble hugs its text inside it.
    let max = (width * 0.86 - if bubble.from_ai { 26. } else { 0. }).max(120.);
    let (outer, inner) = if bubble.from_ai {
        (
            egui::Layout::left_to_right(egui::Align::TOP),
            egui::Layout::top_down(egui::Align::Min),
        )
    } else {
        (
            egui::Layout::right_to_left(egui::Align::TOP),
            egui::Layout::top_down(egui::Align::Max),
        )
    };
    ui.with_layout(outer, |ui| {
        if bubble.from_ai {
            ui.add_space(2.);
            provider_logo(ui, provider, 18.);
            ui.add_space(2.);
        }
        ui.allocate_ui_with_layout(Vec2::new(max, 0.), inner, |ui| {
            egui::Frame::new()
                .fill(fill)
                .corner_radius(12.)
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_max_width(max - 20.);
                    if !bubble.files.is_empty() {
                        let files: Vec<&Preview> = bubble.files.iter().collect();
                        ai_files::cards(ui, &files, false);
                        if !bubble.text.is_empty() {
                            ui.add_space(4.);
                        }
                    }
                    if bubble.from_ai && !bubble.error && !bubble.text.is_empty() {
                        // Replies are written in Markdown: show them formatted.
                        super::ai_markdown::show(
                            ui,
                            &bubble.text,
                            super::ai_markdown::Colors {
                                text: text_color,
                                link: visuals.hyperlink_color,
                                code_background: visuals.code_bg_color,
                            },
                        );
                    } else if !bubble.text.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(&bubble.text).color(text_color))
                                .selectable(true)
                                .wrap(),
                        );
                    }
                    for change in &bubble.changes {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("✓ {change}"))
                                    .small()
                                    .color(text_color),
                            )
                            .wrap(),
                        );
                    }
                    for file in &bubble.received {
                        if received_card(ui, file) {
                            open = Some(file.path.clone());
                        }
                    }
                    if bubble.from_ai && !bubble.text.is_empty() {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(crate::i18n::tr("Copy"))
                                .on_hover_text(crate::i18n::tr("Copy this reply"))
                                .clicked()
                            {
                                ctx.copy_text(if bubble.error {
                                    bubble.text.clone()
                                } else {
                                    super::ai_markdown::plain(&bubble.text)
                                });
                            }
                        });
                    }
                });
        });
    });
    open
}

/// A file a connected service returned, as a card in the AI's reply: what it is, where it
/// was saved, and a button that shows it in Import & Convert. Returns true when pressed.
fn received_card(ui: &mut egui::Ui, file: &ai::received::Received) -> bool {
    let accent = crate::ui::theme::accent(ui.visuals());
    let mut pressed = false;
    ui.add_space(6.);
    egui::Frame::new()
        .fill(crate::ui::theme::card_fill(ui.visuals()))
        .stroke(egui::Stroke::new(1., accent))
        .corner_radius(10.)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = if file.shipping_label {
                crate::i18n::tr("Shipping label saved")
            } else {
                crate::i18n::tr("File saved")
            };
            let from = if file.service.is_empty() {
                title.to_owned()
            } else {
                format!("{title} · {}", file.service)
            };
            ui.label(RichText::new(from).strong());
            let summary = file.summary();
            if !summary.is_empty() {
                ui.add(egui::Label::new(RichText::new(summary)).wrap());
            }
            ui.add(
                egui::Label::new(
                    RichText::new(crate::i18n::trf!(
                        "{name} in Documents › ThermalPrint › {folder}",
                        name = file.file_name(),
                        folder = crate::i18n::tr(if file.shipping_label {
                            "Shipping labels"
                        } else {
                            "From services"
                        })
                    ))
                    .small()
                    .weak(),
                )
                .wrap(),
            )
            .on_hover_text(file.path.display().to_string());
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Not printed yet. Check it in Import & Convert, then press Print.",
                ))
                .small(),
            );
            ui.add_space(4.);
            let action = if file.shipping_label {
                crate::i18n::tr("Open label")
            } else {
                crate::i18n::tr("Open file")
            };
            if primary_button(ui, file.path.is_file(), "Import label", action, Vec2::ZERO).clicked()
            {
                pressed = true;
            }
        });
    pressed
}

/// A selectable row whose text stays readable on the accent fill: egui draws
/// a selected label's text in the normal text color, which is dark on the
/// green selection in the light theme.
fn choice(ui: &mut egui::Ui, selected: bool, text: impl Into<String>) -> egui::Response {
    let text = RichText::new(text.into());
    let text = if selected {
        text.color(egui::Color32::WHITE)
    } else {
        text
    };
    ui.selectable_label(selected, text)
}

/// The logo of a kind of AI, from the MIT-licensed Lobe Icons (assets/ai). One-color
/// logos are drawn in the text color so they read in both themes.
pub(crate) fn logo(ui: &mut egui::Ui, kind: Kind, size: f32) -> egui::Response {
    logo_named(
        ui,
        match kind {
            Kind::Claude => "claude",
            Kind::OpenAi => "openai",
            Kind::Gemini => "gemini",
            Kind::Grok => "grok",
            Kind::Compatible => "ollama",
            Kind::CommandLine => "terminal",
        },
        size,
    )
}

/// The logo of one connected AI: for an AI app, the app's own logo when ThermalPrint
/// knows it, otherwise a terminal.
pub(crate) fn provider_logo(ui: &mut egui::Ui, p: &Provider, size: f32) -> egui::Response {
    if p.kind == Kind::CommandLine {
        logo_named(ui, app_logo(&p.command), size)
    } else {
        logo(ui, p.kind, size)
    }
}

fn app_logo(command: &str) -> &'static str {
    match ai::command_line::tool(command).as_deref() {
        Some("claude") => "claudecode",
        Some("codex") => "codex",
        Some("agy") => "antigravity",
        Some("gemini") => "geminicli",
        Some("copilot") => "githubcopilot",
        _ => "terminal",
    }
}

pub(crate) fn logo_named(ui: &mut egui::Ui, name: &'static str, size: f32) -> egui::Response {
    let (bytes, colored): (&[u8], bool) = match name {
        "claude" => (include_bytes!("../../assets/ai/claude.png"), true),
        "openai" => (include_bytes!("../../assets/ai/openai.png"), false),
        "gemini" => (include_bytes!("../../assets/ai/gemini.png"), true),
        "grok" => (include_bytes!("../../assets/ai/grok.png"), false),
        "ollama" => (include_bytes!("../../assets/ai/ollama.png"), false),
        "claudecode" => (include_bytes!("../../assets/ai/claudecode.png"), true),
        "codex" => (include_bytes!("../../assets/ai/codex.png"), true),
        "geminicli" => (include_bytes!("../../assets/ai/geminicli.png"), true),
        "antigravity" => (include_bytes!("../../assets/ai/antigravity.png"), true),
        "githubcopilot" => (include_bytes!("../../assets/ai/githubcopilot.png"), false),
        "canva" => (include_bytes!("../../assets/ai/canva.png"), true),
        "shippo" => (include_bytes!("../../assets/ai/shippo.png"), false),
        "shopify" => (include_bytes!("../../assets/ai/shopify.png"), true),
        "square" => (include_bytes!("../../assets/ai/square.png"), false),
        "amazon" => (include_bytes!("../../assets/ai/amazon.png"), false),
        "airtable" => (include_bytes!("../../assets/ai/airtable.png"), true),
        _ => (include_bytes!("../../assets/ai/terminal.png"), false),
    };
    let id = egui::Id::unique(("ai-logo", name));
    let texture = ui
        .ctx()
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = image::load_from_memory(bytes)
                .map(|i| i.to_rgba8())
                .unwrap_or_default();
            let size = [image.width() as usize, image.height() as usize];
            let texture = ui.ctx().load_texture(
                format!("ai-logo-{name}"),
                egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                egui::TextureOptions::LINEAR,
            );
            ui.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let tint = if colored {
        Color32::WHITE
    } else {
        ui.visuals().strong_text_color()
    };
    ui.add(egui::Image::new((texture.id(), Vec2::splat(size))).tint(tint))
}
