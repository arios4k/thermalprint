//! "Connected services" in AI settings: Canva and any other MCP server on the web whose
//! tools the AI may use. Built-in services are always listed; the person can add others by
//! their address. Signing in happens in the browser; the sign-in is kept in the system's
//! password store.
use super::{icon_button, primary_button};
use crate::ai::services::{self, Service, SignIn, SignInEvent};
use crate::ui::text_menu::TextMenu;
use eframe::egui::{self, Color32, RichText, Vec2};
use std::sync::Arc;

/// The Connected services tab's working state.
#[derive(Default)]
pub(crate) struct ServicesState {
    pub list: Vec<Service>,
    /// A sign-in in progress: which service, the sign-in, and the page it opened.
    signing_in: Option<(String, SignIn, Option<String>)>,
    note: Option<(String, bool)>,
    /// The "Add a service" form.
    new_name: String,
    new_url: String,
    new_key: String,
    adding: bool,
    /// The Shopify form: open, and what was typed.
    shopify_open: bool,
    shopify_store: String,
    shopify_id: String,
    shopify_secret: String,
    /// Bring the Shopify form into view (documentation screenshots).
    show_shopify: bool,
    /// Whether each service has a sign-in, read once from the password store rather than
    /// on every frame.
    connected: std::collections::HashMap<String, bool>,
}

impl ServicesState {
    pub fn new(saved: &[Service]) -> Self {
        Self {
            list: services::with_built_ins(saved),
            ..Default::default()
        }
    }

    /// What to save: built-in services only when changed from how they start.
    pub fn to_save(&self) -> Vec<Service> {
        self.list
            .iter()
            .filter(|s| s.built_in().is_none() || !s.enabled)
            .cloned()
            .collect()
    }

    /// Shopify's form open and filled in (documentation screenshots only).
    pub fn demo_shopify(&mut self) {
        self.shopify_open = true;
        self.shopify_store = "northline-studio.myshopify.com".into();
        self.shopify_id = "3f2b9c0d6e1a4b7c8d9e0f1a2b3c4d5e".into();
        self.shopify_secret = "shpss_demo_0000000000000000".into();
        self.show_shopify = true;
    }

    fn is_connected(&mut self, service: &Service) -> bool {
        *self
            .connected
            .entry(service.id.clone())
            .or_insert_with(|| service.connected())
    }

    fn start_shopify(&mut self, ctx: &egui::Context, service: &Service) {
        let repaint = ctx.clone();
        let sign_in = services::connect_shopify(
            service,
            &self.shopify_store,
            &self.shopify_id,
            &self.shopify_secret,
            Arc::new(move || repaint.request_repaint()),
        );
        self.signing_in = Some((service.id.clone(), sign_in, None));
        self.note = None;
    }

    fn start_sign_in(&mut self, ctx: &egui::Context, service: &Service) {
        let repaint = ctx.clone();
        let sign_in = services::sign_in(service, Arc::new(move || repaint.request_repaint()));
        self.signing_in = Some((service.id.clone(), sign_in, None));
        self.note = None;
    }

    /// Take in what a sign-in in progress sent.
    fn poll(&mut self, ctx: &egui::Context) {
        let Some((id, sign_in, page)) = &mut self.signing_in else {
            return;
        };
        while let Ok(event) = sign_in.events.try_recv() {
            match event {
                SignInEvent::OpenBrowser(url) => {
                    ctx.open_url(egui::OpenUrl::new_tab(&url));
                    *page = Some(url);
                }
                SignInEvent::Done(result) => {
                    let name = self
                        .list
                        .iter()
                        .find(|s| &s.id == id)
                        .map(|s| s.name.clone())
                        .unwrap_or_default();
                    if result.is_ok() && id == "shopify" {
                        self.shopify_open = false;
                        self.shopify_secret.clear();
                        self.shopify_id.clear();
                    }
                    self.note = Some(match result {
                        Ok(()) => (
                            crate::i18n::trf!(
                                "✓ {name} is connected. Ask the AI to use it, such as \"put my {name} logo on this label\".",
                                name = name
                            ),
                            false,
                        ),
                        Err(error) => (error, true),
                    });
                    if let Some(service) = self.list.iter_mut().find(|s| &s.id == id) {
                        service.enabled = true;
                    }
                    self.connected.remove(id.as_str());
                    self.signing_in = None;
                    return;
                }
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
    }
}

/// The service's logo when ThermalPrint has it, otherwise a round badge with its first
/// letter.
fn badge(ui: &mut egui::Ui, service: &Service, size: f32) {
    if let Some(built_in) = service.built_in() {
        super::ai_panel::logo_named(ui, built_in.id, size);
        return;
    }
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let color = crate::ui::theme::accent(ui.visuals());
    ui.painter().circle_filled(rect.center(), size / 2., color);
    let letter: String = service
        .name
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        letter,
        egui::FontId::proportional(size * 0.55),
        Color32::WHITE,
    );
}

/// The Connected services tab.
pub(crate) fn services_tab(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut ServicesState) {
    state.poll(ctx);
    ui.heading(crate::i18n::tr("Connected services"));
    ui.label(crate::i18n::tr(
        "Let the AI use your other apps while it works on labels, with every AI you set up. It uses a service only when you ask for it.",
    ));
    ui.label(
        RichText::new(crate::i18n::tr(
            "ThermalPrint is free. If a service needs a paid plan, you pay the service, never ThermalPrint.",
        ))
        .small(),
    );
    ui.add_space(8.);
    let mut sign_in: Option<Service> = None;
    let mut remove: Option<usize> = None;
    let signing = state.signing_in.as_ref().map(|(id, _, _)| id.clone());
    let mut cancel = false;
    let mut signed_out = None;
    let mut open_shopify = state.shopify_open;
    let mut shopify_connect: Option<Service> = None;
    let connected: Vec<bool> = state
        .list
        .clone()
        .iter()
        .map(|s| state.is_connected(s))
        .collect();
    for (index, service) in state.list.iter_mut().enumerate() {
        let connected = connected[index];
        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    badge(ui, service, 28.);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&service.name).strong());
                        let status = if signing.as_deref() == Some(service.id.as_str()) {
                            crate::i18n::tr("Signing in…").to_owned()
                        } else if connected && service.enabled {
                            crate::i18n::tr("✓ Connected").to_owned()
                        } else if connected {
                            crate::i18n::tr("Connected, turned off").to_owned()
                        } else {
                            crate::i18n::tr("Not connected").to_owned()
                        };
                        ui.label(RichText::new(status).small());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if service.built_in().is_none()
                            && icon_button(ui, "Delete", "")
                                .on_hover_text(crate::i18n::tr("Remove this service"))
                                .clicked()
                        {
                            remove = Some(index);
                        }
                        if signing.as_deref() == Some(service.id.as_str()) {
                            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                                cancel = true;
                            }
                        } else if connected {
                            if ui
                                .button(crate::i18n::tr("Sign out"))
                                .on_hover_text(crate::i18n::tr(
                                    "Forget the sign-in on this computer",
                                ))
                                .clicked()
                            {
                                service.sign_out();
                                signed_out = Some(service.id.clone());
                            }
                            ui.checkbox(&mut service.enabled, crate::i18n::tr("Use with AI"));
                        } else if primary_button(
                            ui,
                            signing.is_none(),
                            "External link",
                            crate::i18n::tr("Connect"),
                            Vec2::ZERO,
                        )
                        .on_hover_text(if service.is_shopify() {
                            crate::i18n::tr("Enter your store and its app's keys")
                        } else {
                            crate::i18n::tr("Sign in in your browser")
                        })
                        .clicked()
                        {
                            if service.is_shopify() {
                                open_shopify = !open_shopify;
                            } else {
                                sign_in = Some(service.clone());
                            }
                        }
                    });
                });
                if let Some(built_in) = service.built_in() {
                    ui.label(
                        RichText::new(format!("✓ {}", crate::i18n::tr(built_in.plan)))
                            .small()
                            .color(crate::ui::theme::accent(ui.visuals())),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr(built_in.about))
                                .small()
                                .weak(),
                        );
                        ui.hyperlink_to(
                            RichText::new(crate::i18n::tr("Website")).small(),
                            built_in.website,
                        );
                    });
                } else {
                    ui.label(RichText::new(&service.url).small().weak());
                }
                if signing.as_deref() == Some(service.id.as_str()) && !service.is_shopify() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                "Finish signing in in your browser, then come back here.",
                            ))
                            .small(),
                        );
                        if let Some((_, _, Some(page))) = &state.signing_in
                            && ui
                                .link(RichText::new(crate::i18n::tr("Open the page again")).small())
                                .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(page));
                        }
                    });
                }
                if service.is_shopify() && !connected && open_shopify {
                    let busy = signing.is_some();
                    if shopify_form(
                        ui,
                        &mut state.shopify_store,
                        &mut state.shopify_id,
                        &mut state.shopify_secret,
                        busy,
                    ) {
                        shopify_connect = Some(service.clone());
                    }
                    if state.show_shopify {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                }
            });
        ui.add_space(4.);
    }
    state.shopify_open = open_shopify;
    if let Some(service) = shopify_connect {
        state.start_shopify(ctx, &service);
    }
    if cancel && let Some((_, sign_in, _)) = state.signing_in.take() {
        sign_in
            .cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(service) = sign_in {
        state.start_sign_in(ctx, &service);
    }
    if let Some(index) = remove {
        let removed = state.list.remove(index);
        removed.sign_out();
        signed_out = Some(removed.id);
    }
    if let Some(id) = signed_out {
        state.connected.remove(&id);
    }
    if let Some((text, error)) = &state.note {
        let color = if *error {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().text_color()
        };
        ui.label(RichText::new(text).color(color));
    }
    ui.add_space(6.);
    if !state.adding {
        if icon_button(ui, "Attach", crate::i18n::tr("Add a service")).clicked() {
            state.adding = true;
        }
    } else {
        add_form(ui, ctx, state);
    }
    ui.add_space(8.);
    ui.label(
        RichText::new(crate::i18n::tr(
            "Services are reached straight from this computer, under your own account, and only while they're connected. Sign-ins are kept in your system's password store.",
        ))
        .small()
        .weak(),
    );
}

/// "Add a service": any MCP server on the web, by its address.
fn add_form(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut ServicesState) {
    ui.label(RichText::new(crate::i18n::tr("Add a service")).strong());
    ui.label(
        RichText::new(crate::i18n::tr(
            "Any service that offers an MCP server on the web. Its website gives the address, which often ends in /mcp.",
        ))
        .small()
        .weak(),
    );
    egui::Grid::new("add-service")
        .num_columns(2)
        .spacing([10., 6.])
        .show(ui, |ui| {
            ui.label(crate::i18n::tr("Name"));
            ui.add(
                egui::TextEdit::singleline(&mut state.new_name)
                    .desired_width(300.)
                    .hint_text(crate::i18n::tr("Such as My Shop")),
            )
            .text_menu(&mut state.new_name);
            ui.end_row();
            ui.label(crate::i18n::tr("Address"));
            ui.add(
                egui::TextEdit::singleline(&mut state.new_url)
                    .desired_width(300.)
                    .hint_text("https://example.com/mcp"),
            )
            .text_menu(&mut state.new_url);
            ui.end_row();
            ui.label(crate::i18n::tr("Key (optional)"));
            ui.add(
                egui::TextEdit::singleline(&mut state.new_key)
                    .password(true)
                    .desired_width(300.)
                    .hint_text(crate::i18n::tr("Only if the service gave you one")),
            )
            .secret_text_menu(&mut state.new_key)
            .accessible_name(crate::i18n::tr("Key (optional)"));
            ui.end_row();
        });
    ui.horizontal(|ui| {
        let ready = !state.new_name.trim().is_empty() && !state.new_url.trim().is_empty();
        if primary_button(
            ui,
            ready && state.signing_in.is_none(),
            "Attach",
            crate::i18n::tr("Add and connect"),
            Vec2::ZERO,
        )
        .clicked()
        {
            match services::check_url(&state.new_url) {
                Err(_) => {
                    state.note = Some((
                        crate::i18n::tr("Enter the server's address, starting with https://")
                            .to_owned(),
                        true,
                    ));
                }
                Ok(()) if state.list.len() >= crate::settings::MAX_AI_PROVIDERS => {}
                Ok(()) => {
                    let service = Service::custom(&state.new_name, &state.new_url);
                    state.list.push(service.clone());
                    if state.new_key.trim().is_empty() {
                        state.start_sign_in(ctx, &service);
                    } else {
                        service.save_key(&state.new_key);
                        state.connected.remove(&service.id);
                        state.note = Some((
                            crate::i18n::trf!(
                                "✓ {name} is connected with your key.",
                                name = service.name
                            ),
                            false,
                        ));
                    }
                    state.new_name.clear();
                    state.new_url.clear();
                    state.new_key.clear();
                    state.adding = false;
                }
            }
        }
        if ui.button(crate::i18n::tr("Cancel")).clicked() {
            state.adding = false;
        }
    });
}

/// Shopify's form: the store's address and the keys of the app made for ThermalPrint in the
/// store, with the steps to make it. Returns true when Connect was pressed.
fn shopify_form(
    ui: &mut egui::Ui,
    store: &mut String,
    client_id: &mut String,
    secret: &mut String,
    busy: bool,
) -> bool {
    ui.add_space(4.);
    ui.label(
        RichText::new(crate::i18n::tr(
            "Shopify asks for a small app of your own, made once in your store. It's free and takes about five minutes:",
        ))
        .small(),
    );
    for step in [
        "1. Open the Shopify Dev Dashboard (dev.shopify.com) with your store's account and create an app named ThermalPrint.",
        "2. Create a version of the app with the scopes read_orders and read_products, and release it.",
        "3. On the app's overview page, press Install app and choose your store.",
        "4. Copy the Client ID and Client secret from the app's Settings and paste them here.",
    ] {
        ui.label(RichText::new(crate::i18n::tr(step)).small().weak());
    }
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to(
            RichText::new(crate::i18n::tr("Open the Dev Dashboard")).small(),
            "https://dev.shopify.com/dashboard",
        );
        ui.hyperlink_to(
            RichText::new(crate::i18n::tr("Step-by-step guide")).small(),
            "https://arios4k.github.io/thermalprint/manual/connected-services.html#shopify",
        );
    });
    let mut pressed = false;
    egui::Grid::new("shopify-connect")
        .num_columns(2)
        .spacing([10., 6.])
        .show(ui, |ui| {
            ui.label(crate::i18n::tr("Store"));
            ui.add(
                egui::TextEdit::singleline(store)
                    .desired_width(300.)
                    .hint_text("my-store.myshopify.com"),
            )
            .text_menu(store);
            ui.end_row();
            ui.label(crate::i18n::tr("Client ID"));
            ui.add(egui::TextEdit::singleline(client_id).desired_width(300.))
                .text_menu(client_id);
            ui.end_row();
            ui.label(crate::i18n::tr("Client secret"));
            ui.add(
                egui::TextEdit::singleline(secret)
                    .password(true)
                    .desired_width(300.)
                    .hint_text(crate::i18n::tr("Or an Admin API access token (shpat_…)")),
            )
            .secret_text_menu(secret)
            .accessible_name(crate::i18n::tr("Client secret"));
            ui.end_row();
        });
    let ready = !store.trim().is_empty() && !secret.trim().is_empty() && !busy;
    if primary_button(ui, ready, "Check", crate::i18n::tr("Connect"), Vec2::ZERO).clicked() {
        pressed = true;
    }
    pressed
}
