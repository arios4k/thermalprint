//! Connected services: MCP servers on the web, such as Canva, whose tools the assistant
//! offers to every AI next to ThermalPrint's own. The person signs in to each service once
//! in AI settings (in the browser, with the service's own sign-in page) and the sign-in is
//! kept in the system's password store. The AIs that ThermalPrint talks to directly get the
//! tools in their tool list; AI apps on this computer get them through ThermalPrint's MCP
//! server, which passes them on (`thermalprint mcp --services`), so nothing has to be set
//! up in each app. Services are only reached while one is connected and turned on.
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// The MCP version ThermalPrint asks for; servers may answer with an older one.
const PROTOCOL: &str = "2025-06-18";
/// The longest text one service tool result may hand the AI.
const MAX_RESULT_CHARS: usize = 60_000;
/// How long a fetched tool list is reused before the service is asked again.
const TOOL_LIST_AGE: Duration = Duration::from_secs(10 * 60);
/// How long ThermalPrint waits for the person to finish signing in in the browser.
const SIGN_IN_TIME: Duration = Duration::from_secs(5 * 60);

/// How the person connects a built-in service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connect {
    /// Sign in in the browser, on the service's own page (an MCP server with OAuth).
    Browser,
    /// Shopify: the store's address and the keys of the app the person makes for
    /// ThermalPrint in their store (see [`super::shopify`]).
    ShopifyApp,
}

/// A service that comes with ThermalPrint: id, name, address, what it adds, what plan it
/// needs, and its website.
pub struct BuiltIn {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub about: &'static str,
    /// Whether a free account is enough, in a few words for the person.
    pub plan: &'static str,
    pub website: &'static str,
    /// The permissions to ask for, when the service would otherwise ask for everything it
    /// can do. `None` asks for what the service names.
    pub scope: Option<&'static str>,
    pub connect: Connect,
}

/// The services listed in AI settings before anything is added. More can be added here.
pub const BUILT_IN: [BuiltIn; 5] = [
    BuiltIn {
        id: "canva",
        name: "Canva",
        url: "https://mcp.canva.com/mcp",
        about: "Find your Canva designs and put them on labels, or let the AI make new designs in your Canva account.",
        plan: "Free account works",
        website: "https://www.canva.com",
        scope: None,
        connect: Connect::Browser,
    },
    BuiltIn {
        id: "shippo",
        name: "Shippo",
        url: "https://mcp.shippo.com",
        about: "Compare shipping rates, buy USPS, UPS, FedEx and other carrier labels, track packages, and print the labels on your thermal printer at 4 x 6 in. The AI asks before it buys a label.",
        plan: "Free account works; you pay only for the labels you buy",
        website: "https://goshippo.com",
        scope: None,
        connect: Connect::Browser,
    },
    BuiltIn {
        id: "shopify",
        name: "Shopify",
        url: "https://admin.shopify.com",
        about: "Read your store's orders and products to make packing slips, shipping, product, price and barcode labels. The AI only reads your store; it never changes it.",
        plan: "Connecting is free; you need a Shopify store (its free trial works)",
        website: "https://www.shopify.com",
        scope: None,
        connect: Connect::ShopifyApp,
    },
    BuiltIn {
        id: "square",
        name: "Square",
        url: "https://mcp.squareup.com/mcp",
        about: "Read the items, prices, SKUs and stock in your Square catalog to make price tags, shelf labels and barcode stickers. The AI only reads your account; it never changes it.",
        plan: "Free account works",
        website: "https://squareup.com",
        scope: Some("ITEMS_READ INVENTORY_READ MERCHANT_PROFILE_READ ORDERS_READ CUSTOMERS_READ"),
        connect: Connect::Browser,
    },
    BuiltIn {
        id: "airtable",
        name: "Airtable",
        url: "https://mcp.airtable.com/mcp",
        about: "Fill batch labels from the rows of your Airtable bases, such as addresses, inventory, asset tags or name badges.",
        plan: "Free account works",
        website: "https://airtable.com",
        scope: None,
        connect: Connect::Browser,
    },
];

/// One connected service as saved in the settings. Its sign-in is not here: it is in the
/// credential store under [`Service::secret_name`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Service {
    pub id: String,
    pub name: String,
    /// The MCP server's web address (Streamable HTTP).
    pub url: String,
    /// The AIs may use it. A connected service can be turned off without signing out.
    pub enabled: bool,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            url: String::new(),
            enabled: true,
        }
    }
}

impl Service {
    /// A service the person adds by its address.
    pub fn custom(name: &str, url: &str) -> Self {
        Self {
            id: format!("service-{}", chrono::Local::now().timestamp_millis()),
            name: name.trim().to_owned(),
            url: url.trim().to_owned(),
            enabled: true,
        }
    }

    pub fn built_in(&self) -> Option<&'static BuiltIn> {
        BUILT_IN.iter().find(|b| b.id == self.id)
    }

    /// Shopify, which is reached through the store's own API rather than an MCP server.
    pub fn is_shopify(&self) -> bool {
        self.built_in()
            .is_some_and(|b| b.connect == Connect::ShopifyApp)
    }

    pub fn secret_name(&self) -> String {
        format!("service-{}", self.id)
    }

    /// Signed in, or given a key: the service can be used.
    pub fn connected(&self) -> bool {
        super::keys::load_long(&self.secret_name()).is_some()
    }

    /// Connected and turned on.
    pub fn active(&self) -> bool {
        self.enabled && self.connected()
    }

    /// Forget the sign-in or key.
    pub fn sign_out(&self) {
        super::keys::remove_long(&self.secret_name());
        forget_tools(&self.id);
    }

    /// Use a key the service gave the person, sent as a bearer token, instead of signing in.
    pub fn save_key(&self, key: &str) -> super::keys::Stored {
        forget_tools(&self.id);
        let credentials = Credentials {
            access_token: key.trim().to_owned(),
            ..Default::default()
        };
        super::keys::save_long(&self.secret_name(), &credentials.to_json())
    }

    /// The short name that starts this service's tool names, such as `canva`.
    pub fn prefix(&self) -> String {
        let mut prefix: String = self
            .name
            .to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(16)
            .collect();
        if prefix.is_empty() || prefix.starts_with(|c: char| c.is_ascii_digit()) {
            prefix.insert(0, 's');
        }
        prefix
    }
}

/// The saved services with every built-in one listed, in a fixed order: built-in first.
pub fn with_built_ins(saved: &[Service]) -> Vec<Service> {
    let mut list: Vec<Service> = BUILT_IN
        .iter()
        .map(|b| {
            saved
                .iter()
                .find(|s| s.id == b.id)
                .cloned()
                .map(|mut s| {
                    // The address and name of a built-in service follow ThermalPrint.
                    s.name = b.name.into();
                    s.url = b.url.into();
                    s
                })
                .unwrap_or_else(|| Service {
                    id: b.id.into(),
                    name: b.name.into(),
                    url: b.url.into(),
                    enabled: true,
                })
        })
        .collect();
    list.extend(
        saved
            .iter()
            .filter(|s| !BUILT_IN.iter().any(|b| b.id == s.id))
            .cloned(),
    );
    list
}

/// Whether a web address can be used for a service: https, or http to this computer.
pub fn check_url(url: &str) -> Result<()> {
    let url = url.trim();
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|start| url.starts_with(start));
    ensure!(
        url.starts_with("https://") || local,
        "Enter the server's address, starting with https://"
    );
    ensure!(
        url.len() > "https://".len() && !url.contains(char::is_whitespace),
        "Enter the server's address, starting with https://"
    );
    Ok(())
}

/// The sign-in kept for a service.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Credentials {
    pub access_token: String,
    pub refresh_token: String,
    /// When the access token runs out, in seconds since 1970; 0 when unknown.
    pub expires_at: i64,
    pub client_id: String,
    pub token_endpoint: String,
    pub resource: String,
}

impl Credentials {
    fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    fn load(service: &Service) -> Option<Self> {
        serde_json::from_str(&super::keys::load_long(&service.secret_name())?).ok()
    }
    fn save(&self, service: &Service) {
        super::keys::save_long(&service.secret_name(), &self.to_json());
    }
    fn expired(&self) -> bool {
        self.expires_at > 0 && chrono::Utc::now().timestamp() > self.expires_at - 60
    }
}

/// The service needs the person to sign in again (in AI settings).
#[derive(Debug)]
pub struct NeedsSignIn {
    /// Where the server says its sign-in is described, from its `WWW-Authenticate` answer.
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
}

impl std::fmt::Display for NeedsSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The service needs you to sign in")
    }
}

impl std::error::Error for NeedsSignIn {}

/// One parameter of a `WWW-Authenticate: Bearer …` answer, such as `resource_metadata`.
fn auth_param(header: &str, name: &str) -> Option<String> {
    let start = header.find(&format!("{name}="))? + name.len() + 1;
    let rest = &header[start..];
    let value = if let Some(quoted) = rest.strip_prefix('"') {
        quoted.split('"').next()?
    } else {
        rest.split([',', ' ']).next()?
    };
    Some(value.to_owned())
}

/// A conversation with one MCP server over Streamable HTTP.
pub struct Connection {
    url: String,
    token: Option<String>,
    session: Option<String>,
    protocol: Option<String>,
    next_id: u64,
    agent: ureq::Agent,
}

impl Connection {
    /// Connect and say hello. Fails with [`NeedsSignIn`] when the server wants a sign-in.
    pub fn open(url: &str, token: Option<String>) -> Result<Self> {
        let mut connection = Self {
            url: url.trim().to_owned(),
            token,
            session: None,
            protocol: None,
            next_id: 1,
            agent: super::provider::agent(),
        };
        let reply = connection.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "ThermalPrint", "version": env!("CARGO_PKG_VERSION")},
            }),
        )?;
        connection.protocol = Some(
            reply["protocolVersion"]
                .as_str()
                .unwrap_or(PROTOCOL)
                .to_owned(),
        );
        connection.send(
            &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            false,
        )?;
        Ok(connection)
    }

    /// Every tool the server offers, as it describes them.
    pub fn tools(&mut self) -> Result<Vec<Value>> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = match &cursor {
                Some(c) => json!({"cursor": c}),
                None => json!({}),
            };
            let page = self.request("tools/list", params)?;
            tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    /// Run a tool and return what the server answered (`content`, `isError`, …).
    pub fn call(&mut self, name: &str, args: Map<String, Value>) -> Result<Value> {
        self.request("tools/call", json!({"name": name, "arguments": args}))
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let reply = self
            .send(
                &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
                true,
            )?
            .ok_or_else(|| anyhow!("The service did not answer"))?;
        if let Some(error) = reply.get("error") {
            bail!(
                "{}",
                error["message"]
                    .as_str()
                    .unwrap_or("The service refused the request")
            );
        }
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    }

    fn send(&mut self, message: &Value, wants_reply: bool) -> Result<Option<Value>> {
        let mut request = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");
        if let Some(token) = &self.token {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        if let Some(session) = &self.session {
            request = request.header("Mcp-Session-Id", session);
        }
        if let Some(protocol) = &self.protocol {
            request = request.header("MCP-Protocol-Version", protocol);
        }
        let mut response = request
            .send(message.to_string())
            .map_err(|e| anyhow::Error::new(Unreachable(e.to_string())))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        if status == 401 || (status == 403 && self.token.is_none()) {
            // Some gateways (Amazon's, in front of Shippo) rename the header.
            let challenge = header("www-authenticate")
                .or_else(|| header("x-amzn-remapped-www-authenticate"))
                .unwrap_or_default();
            return Err(NeedsSignIn {
                resource_metadata: auth_param(&challenge, "resource_metadata"),
                scope: auth_param(&challenge, "scope"),
            }
            .into());
        }
        if let Some(session) = header("mcp-session-id") {
            self.session = Some(session);
        }
        let kind = header("content-type").unwrap_or_default();
        if !(200..300).contains(&status) {
            let body = response.body_mut().read_to_string().unwrap_or_default();
            bail!(
                "The service answered {status}: {}",
                body.chars().take(300).collect::<String>()
            );
        }
        if !wants_reply || status == 202 {
            return Ok(None);
        }
        let want = message["id"].clone();
        if kind.starts_with("text/event-stream") {
            let reader = response.body_mut().as_reader();
            return read_stream(reader, &want);
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_string()
            .context("The service's answer was cut off")?;
        let value: Value =
            serde_json::from_str(&body).context("The service sent an unreadable answer")?;
        // A batch answer is a list; find ours.
        if let Value::Array(items) = value {
            return Ok(items.into_iter().find(|item| item["id"] == want));
        }
        Ok(Some(value))
    }
}

/// The service could not be reached.
#[derive(Debug)]
pub struct Unreachable(pub String);

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "The service could not be reached ({})", self.0)
    }
}

impl std::error::Error for Unreachable {}

/// The answer with the id `want` from a server-sent event stream.
fn read_stream(reader: impl Read, want: &Value) -> Result<Option<Value>> {
    let mut data = String::new();
    for line in BufReader::new(reader).lines() {
        let line = line.context("The connection to the service was interrupted")?;
        if let Some(piece) = line.strip_prefix("data:") {
            data.push_str(piece.trim_start());
            continue;
        }
        if line.is_empty() && !data.is_empty() {
            if let Ok(value) = serde_json::from_str::<Value>(&data)
                && value["id"] == *want
                && (value.get("result").is_some() || value.get("error").is_some())
            {
                return Ok(Some(value));
            }
            data.clear();
        }
    }
    if let Ok(value) = serde_json::from_str::<Value>(&data)
        && value["id"] == *want
    {
        return Ok(Some(value));
    }
    Ok(None)
}

/// A connection to a service with its sign-in, refreshed first when it has run out.
fn connect(service: &Service) -> Result<Connection> {
    let mut credentials = Credentials::load(service).ok_or(NeedsSignIn {
        resource_metadata: None,
        scope: None,
    })?;
    if credentials.expired() && !credentials.refresh_token.is_empty() {
        credentials = refresh(service, &credentials)?;
    }
    let token = Some(credentials.access_token.clone()).filter(|t| !t.is_empty());
    match Connection::open(&service.url, token) {
        Err(error) if error.is::<NeedsSignIn>() && !credentials.refresh_token.is_empty() => {
            let fresh = refresh(service, &credentials)?;
            Connection::open(&service.url, Some(fresh.access_token))
        }
        other => other,
    }
}

/// Swap the refresh token for a new access token and keep it.
fn refresh(service: &Service, old: &Credentials) -> Result<Credentials> {
    let mut form = vec![
        ("grant_type", "refresh_token".to_owned()),
        ("refresh_token", old.refresh_token.clone()),
        ("client_id", old.client_id.clone()),
    ];
    if !old.resource.is_empty() {
        form.push(("resource", old.resource.clone()));
    }
    let token = match token_request(&old.token_endpoint, &form) {
        Ok(token) => token,
        Err(_) => {
            return Err(NeedsSignIn {
                resource_metadata: None,
                scope: None,
            }
            .into());
        }
    };
    let mut fresh = old.clone();
    fresh.apply(&token);
    fresh.save(service);
    Ok(fresh)
}

impl Credentials {
    fn apply(&mut self, token: &Value) {
        if let Some(access) = token["access_token"].as_str() {
            self.access_token = access.to_owned();
        }
        if let Some(refresh) = token["refresh_token"].as_str() {
            self.refresh_token = refresh.to_owned();
        }
        self.expires_at = token["expires_in"]
            .as_i64()
            .map(|seconds| chrono::Utc::now().timestamp() + seconds)
            .unwrap_or(0);
    }
}

fn token_request(endpoint: &str, form: &[(&str, String)]) -> Result<Value> {
    ensure!(!endpoint.is_empty(), "The service has no token address");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut response = super::provider::agent()
        .post(endpoint)
        .header("Accept", "application/json")
        .send_form(pairs)
        .map_err(|e| anyhow::Error::new(Unreachable(e.to_string())))?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    if status != 200 || value["access_token"].as_str().is_none() {
        bail!(
            "The service refused the sign-in: {}",
            value["error_description"]
                .as_str()
                .or(value["error"].as_str())
                .unwrap_or(&body)
        );
    }
    Ok(value)
}

// ---------------------------------------------------------------------------------------
// Sign-in: OAuth 2.1 with PKCE in the person's browser, as MCP servers expect. ThermalPrint
// registers itself with the service (dynamic client registration), so no developer account
// is needed, and catches the answer on a one-time address on this computer.

/// What a sign-in in progress tells AI settings.
pub enum SignInEvent {
    /// Open this page in the browser.
    OpenBrowser(String),
    /// Finished: connected, or why not.
    Done(Result<(), String>),
}

pub struct SignIn {
    pub events: mpsc::Receiver<SignInEvent>,
    pub cancel: std::sync::Arc<AtomicBool>,
}

/// Start signing in to a service in the background.
pub fn sign_in(service: &Service, repaint: std::sync::Arc<dyn Fn() + Send + Sync>) -> SignIn {
    let (sender, events) = mpsc::channel();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let service = service.clone();
    std::thread::Builder::new()
        .name("service-sign-in".into())
        .spawn(move || {
            let send = |event| {
                let _ = sender.send(event);
                repaint();
            };
            let result = run_sign_in(&service, &|url| send(SignInEvent::OpenBrowser(url)), &stop)
                .map_err(|error| explain(&error, &service.name));
            send(SignInEvent::Done(result));
        })
        .ok();
    SignIn { events, cancel }
}

/// Connect Shopify in the background with the store's address and its app's keys.
pub fn connect_shopify(
    service: &Service,
    store: &str,
    client_id: &str,
    secret: &str,
    repaint: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> SignIn {
    let (sender, events) = mpsc::channel();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let service = service.clone();
    let (store, client_id, secret) = (store.to_owned(), client_id.to_owned(), secret.to_owned());
    std::thread::Builder::new()
        .name("shopify-connect".into())
        .spawn(move || {
            let result = super::shopify::connect(&service, &store, &client_id, &secret)
                .map(|_| ())
                .map_err(|error| explain(&error, &service.name));
            forget_tools(&service.id);
            let _ = sender.send(SignInEvent::Done(result));
            repaint();
        })
        .ok();
    SignIn { events, cancel }
}

fn get_json(url: &str) -> Option<Value> {
    let mut response = super::provider::agent()
        .get(url)
        .header("Accept", "application/json")
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    serde_json::from_str(&response.body_mut().read_to_string().ok()?).ok()
}

/// `https://host` from `https://host/path`.
fn origin(url: &str) -> String {
    let after = url.find("://").map_or(0, |i| i + 3);
    let end = url[after..].find('/').map_or(url.len(), |i| after + i);
    url[..end].to_owned()
}

/// The path of a URL without a trailing slash, such as `/mcp`; empty for the root.
fn path(url: &str) -> String {
    let after = url.find("://").map_or(0, |i| i + 3);
    url[after..]
        .find('/')
        .map(|i| {
            url[after + i..]
                .split(['?', '#'])
                .next()
                .unwrap_or_default()
        })
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_owned()
}

/// Where to sign in: the protected resource's description (RFC 9728), then its
/// authorization server's (RFC 8414 or OpenID).
fn discover(service: &Service, hint: &NeedsSignIn) -> Result<(Value, String, Option<String>)> {
    let url = service.url.trim();
    let base = origin(url);
    let resource_meta = hint
        .resource_metadata
        .as_deref()
        .and_then(get_json)
        .or_else(|| {
            get_json(&format!(
                "{base}/.well-known/oauth-protected-resource{}",
                path(url)
            ))
        })
        .or_else(|| get_json(&format!("{base}/.well-known/oauth-protected-resource")));
    let issuer = resource_meta
        .as_ref()
        .and_then(|m| m["authorization_servers"][0].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| base.clone());
    let resource = resource_meta
        .as_ref()
        .and_then(|m| m["resource"].as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| url.to_owned());
    let fixed = service.built_in().and_then(|b| b.scope).map(str::to_owned);
    let scope = fixed.or_else(|| hint.scope.clone()).or_else(|| {
        resource_meta.as_ref().and_then(|m| {
            let list: Vec<&str> = m["scopes_supported"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            (!list.is_empty()).then(|| list.join(" "))
        })
    });
    let issuer_base = origin(&issuer);
    let issuer_path = path(&issuer);
    let candidates = [
        format!("{issuer_base}/.well-known/oauth-authorization-server{issuer_path}"),
        format!("{issuer_base}/.well-known/openid-configuration{issuer_path}"),
        format!("{issuer_base}{issuer_path}/.well-known/openid-configuration"),
        format!("{issuer_base}/.well-known/oauth-authorization-server"),
    ];
    let server = candidates.iter().find_map(|c| get_json(c)).ok_or_else(|| {
        anyhow!(
            "{} doesn't say how to sign in. If it gave you a key, paste it instead.",
            service.name
        )
    })?;
    Ok((server, resource, scope))
}

fn random_text(bytes: usize) -> Result<String> {
    use base64::Engine;
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|e| anyhow!("No random numbers: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buffer))
}

fn challenge(verifier: &str) -> String {
    use base64::Engine;
    use sha2::Digest;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(verifier.as_bytes()))
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'+', _) => out.push(b' '),
            (_, Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (byte, None) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The query of a request line such as `GET /callback?code=…&state=… HTTP/1.1`.
fn query_params(request_line: &str) -> HashMap<String, String> {
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();
    target
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

fn run_sign_in(service: &Service, open: &dyn Fn(String), stop: &AtomicBool) -> Result<()> {
    check_url(&service.url)?;
    // Ask the server first: it may need no sign-in, or say where its sign-in is described.
    let hint = match Connection::open(&service.url, None) {
        Ok(_) => {
            // Open to everyone: remember that it is connected, with no token.
            Credentials::default().save_open(service);
            forget_tools(&service.id);
            return Ok(());
        }
        Err(error) => error.downcast::<NeedsSignIn>()?,
    };
    let (server, resource, scope) = discover(service, &hint)?;
    let authorize = server["authorization_endpoint"]
        .as_str()
        .ok_or_else(|| anyhow!("{} has no sign-in page", service.name))?
        .to_owned();
    let token_endpoint = server["token_endpoint"]
        .as_str()
        .ok_or_else(|| anyhow!("{} has no token address", service.name))?
        .to_owned();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .context("Couldn't open a sign-in address on this computer")?;
    let redirect = format!(
        "http://127.0.0.1:{}/callback",
        listener.local_addr()?.port()
    );
    let registration = server["registration_endpoint"].as_str().ok_or_else(|| {
        anyhow!(
            "{} doesn't let apps register for sign-in. If it gave you a key, paste it instead.",
            service.name
        )
    })?;
    let mut response = super::provider::agent()
        .post(registration)
        .send_json(json!({
            "client_name": "ThermalPrint",
            "client_uri": env!("CARGO_PKG_REPOSITORY"),
            "redirect_uris": [redirect],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }))
        .map_err(|e| anyhow::Error::new(Unreachable(e.to_string())))?;
    let body = response.body_mut().read_to_string().unwrap_or_default();
    let registered: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let client_id = registered["client_id"]
        .as_str()
        .ok_or_else(|| {
            anyhow!(
                "{} refused to register ThermalPrint: {}",
                service.name,
                body.chars().take(200).collect::<String>()
            )
        })?
        .to_owned();
    let verifier = random_text(48)?;
    let state = random_text(24)?;
    let mut page = format!(
        "{authorize}{}response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state={}&resource={}",
        if authorize.contains('?') { "&" } else { "?" },
        encode(&client_id),
        encode(&redirect),
        challenge(&verifier),
        encode(&state),
        encode(&resource),
    );
    if let Some(scope) = &scope {
        page.push_str(&format!("&scope={}", encode(scope)));
    }
    open(page);
    let code = wait_for_code(&listener, &state, stop)?;
    let token = token_request(
        &token_endpoint,
        &[
            ("grant_type", "authorization_code".into()),
            ("code", code),
            ("redirect_uri", redirect),
            ("client_id", client_id.clone()),
            ("code_verifier", verifier),
            ("resource", resource.clone()),
        ],
    )?;
    let mut credentials = Credentials {
        client_id,
        token_endpoint,
        resource,
        ..Default::default()
    };
    credentials.apply(&token);
    credentials.save(service);
    forget_tools(&service.id);
    // Check that the new sign-in works and the tools can be listed.
    tools_of(service).map(|_| ())
}

impl Credentials {
    /// A server that needs no sign-in is remembered with an empty token.
    fn save_open(&self, service: &Service) {
        let open = Credentials {
            access_token: String::new(),
            ..self.clone()
        };
        super::keys::save_long(&service.secret_name(), &open.to_json());
    }
}

/// Wait for the browser to come back with the sign-in code.
fn wait_for_code(listener: &TcpListener, state: &str, stop: &AtomicBool) -> Result<String> {
    listener.set_nonblocking(true)?;
    let started = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            bail!("Sign-in cancelled");
        }
        if started.elapsed() > SIGN_IN_TIME {
            bail!("Signing in took too long. Press Connect to try again.");
        }
        let (mut stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line)?;
        let params = query_params(&line);
        if !line.contains("/callback") || params.get("state").map(String::as_str) != Some(state) {
            let _ = stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            continue;
        }
        let (title, text, result) = match (params.get("code"), params.get("error")) {
            (Some(code), _) => (
                "Connected",
                "You're signed in. You can close this tab and go back to ThermalPrint.",
                Ok(code.clone()),
            ),
            (None, error) => (
                "Not connected",
                "Signing in didn't finish. Go back to ThermalPrint and press Connect to try again.",
                Err(anyhow!(
                    "Signing in didn't finish ({})",
                    params
                        .get("error_description")
                        .or(error)
                        .map(String::as_str)
                        .unwrap_or("no code")
                )),
            ),
        };
        let page = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>ThermalPrint</title></head><body style=\"font-family:sans-serif;text-align:center;margin-top:15vh\"><h1>{title}</h1><p>{text}</p></body></html>"
        );
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        return result;
    }
}

/// A failed sign-in or tool call in plain words.
pub fn explain(error: &anyhow::Error, name: &str) -> String {
    if error.is::<NeedsSignIn>() {
        return crate::i18n::trf!(
            "Your {name} sign-in has run out. Open AI settings and press Connect next to {name}.",
            name = name
        );
    }
    if error.is::<Unreachable>() {
        return crate::i18n::trf!(
            "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
            name = name
        );
    }
    format!("{error:#}")
}

// ---------------------------------------------------------------------------------------
// The tools of the connected services, as the AIs see them: each name starts with the
// service's prefix, such as `canva__export-design`, so two services can't clash with each
// other or with ThermalPrint's tools.

/// One service tool, with the name the AI uses and the service's own name for it.
#[derive(Clone, Debug)]
pub struct RemoteTool {
    pub service: Service,
    pub name: String,
    pub remote_name: String,
    pub description: String,
    pub schema: Value,
}

/// Each service's tool list and when it was fetched.
type ToolLists = HashMap<String, (Instant, Vec<Value>)>;

static TOOL_CACHE: LazyLock<Mutex<ToolLists>> = LazyLock::new(Default::default);

fn forget_tools(id: &str) {
    TOOL_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(id);
}

/// The tools one service offers, from a recent list when there is one.
fn tools_of(service: &Service) -> Result<Vec<Value>> {
    if service.is_shopify() {
        return Ok(super::shopify::tools());
    }
    if let Some((when, tools)) = TOOL_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&service.id)
        && when.elapsed() < TOOL_LIST_AGE
    {
        return Ok(tools.clone());
    }
    let tools = connect(service)?.tools()?;
    TOOL_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(service.id.clone(), (Instant::now(), tools.clone()));
    Ok(tools)
}

/// The tools of every active service, and a note for the AI about each service that could
/// not be used (so it can tell the person what to do).
pub fn gather(services: &[Service]) -> (Vec<RemoteTool>, Vec<String>) {
    let mut tools = Vec::new();
    let mut notes = Vec::new();
    for service in services.iter().filter(|s| s.active()) {
        match tools_of(service) {
            Ok(list) => {
                let prefix = service.prefix();
                for tool in list {
                    let Some(remote_name) = tool["name"].as_str() else {
                        continue;
                    };
                    let name = tool_name(&prefix, remote_name);
                    if tools.iter().any(|t: &RemoteTool| t.name == name) {
                        continue;
                    }
                    tools.push(RemoteTool {
                        service: service.clone(),
                        name,
                        remote_name: remote_name.to_owned(),
                        description: tool["description"].as_str().unwrap_or_default().to_owned(),
                        schema: clean_schema(tool["inputSchema"].clone()),
                    });
                }
            }
            Err(error) => notes.push(format!(
                "{} is connected but can't be used right now: {}",
                service.name,
                explain(&error, &service.name)
            )),
        }
    }
    (tools, notes)
}

/// `canva__export-design`: only letters, digits, `_` and `-`, at most 64 characters, as
/// every AI service accepts.
fn tool_name(prefix: &str, remote: &str) -> String {
    let clean: String = remote
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut name = format!("{prefix}__{clean}");
    name.truncate(64);
    name
}

/// Some AI services refuse JSON Schema keywords they don't use, so those are left out.
fn clean_schema(mut schema: Value) -> Value {
    fn walk(value: &mut Value) {
        match value {
            Value::Object(map) => {
                for key in ["$schema", "$id", "$comment"] {
                    map.remove(key);
                }
                map.values_mut().for_each(walk);
            }
            Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    if !schema.is_object() {
        schema = json!({"type": "object", "properties": {}});
    }
    walk(&mut schema);
    if schema.get("type").is_none() {
        schema["type"] = json!("object");
    }
    schema
}

/// Run a service tool for the AI. Returns the text for the AI and whether it failed.
pub fn call(tool: &RemoteTool, args: Map<String, Value>) -> (String, bool) {
    if tool.service.is_shopify() {
        return match super::shopify::call(&tool.service, &tool.remote_name, args) {
            Ok(text) => (text, false),
            Err(error) => (explain(&error, &tool.service.name), true),
        };
    }
    let result = connect(&tool.service).and_then(|mut c| c.call(&tool.remote_name, args));
    match result {
        Ok(reply) => {
            let failed = reply["isError"].as_bool().unwrap_or(false);
            (result_text(&reply), failed)
        }
        Err(error) => (explain(&error, &tool.service.name), true),
    }
}

/// A tool result as text: its text parts, links and structured content.
pub fn result_text(reply: &Value) -> String {
    let mut parts = Vec::new();
    for item in reply["content"].as_array().into_iter().flatten() {
        match item["type"].as_str() {
            Some("text") => parts.push(item["text"].as_str().unwrap_or_default().to_owned()),
            Some("resource_link") => parts.push(format!(
                "Link: {} {}",
                item["name"].as_str().unwrap_or_default(),
                item["uri"].as_str().unwrap_or_default()
            )),
            Some("resource") => {
                if let Some(text) = item["resource"]["text"].as_str() {
                    parts.push(text.to_owned());
                } else if let Some(uri) = item["resource"]["uri"].as_str() {
                    parts.push(format!("Resource: {uri}"));
                }
            }
            Some(kind) => parts.push(format!("({kind} left out)")),
            None => {}
        }
    }
    if parts.is_empty()
        && let Some(structured) = reply.get("structuredContent")
    {
        parts.push(structured.to_string());
    }
    let mut text = parts.join("\n");
    if text.chars().count() > MAX_RESULT_CHARS {
        text = text.chars().take(MAX_RESULT_CHARS).collect();
        text.push_str("\n… (cut off)");
    }
    text
}

/// What the AI is told about the connected services, appended to its instructions.
pub fn instructions(tools: &[RemoteTool], notes: &[String]) -> String {
    let mut names: Vec<&str> = tools.iter().map(|t| t.service.name.as_str()).collect();
    names.dedup();
    let mut text = String::new();
    if !names.is_empty() {
        text.push_str(&format!(
            "\n\nConnected services: {}. Their tools start with the service's name, such as {}. Use them when the person asks for something from that service. To put a picture or design from a service on the label, export or download it as a PNG (or JPG) and pass its https address to add_image; for a design that fills the label, ask for a size in pixels close to the label at its print resolution and place it at the label's full size. Thermal printers print black and white only.",
            names.join(", "),
            tools.first().map(|t| t.name.as_str()).unwrap_or_default()
        ));
        text.push_str(" A finished file to print as it is (such as a shipping label, or a design the person asks to export as a PDF to print) goes to open_label_file, which saves it on the computer and opens it in Import & Convert; nothing prints until the person presses Print. Pictures, designs and data for the label being designed keep going onto the label with add_image and the other label tools, as before.");
        if names.contains(&"Canva") {
            text.push_str(" Canva: find designs with search-designs, check get-export-formats, then export-design with type png and width/height in pixels; it returns a download address for add_image.");
        }
        if names.contains(&"Shippo") {
            text.push_str(" Shippo: buying a label charges the person's Shippo account. Compare rates first, tell the person the carrier, service and price, and buy only after they say yes. Buy the label as a 4 x 6 in PDF (label file type PDF_4x6) unless the person's labels are another size. Never buy the same shipment twice. Once it is bought, ThermalPrint saves the label and opens it in Import & Convert by itself; if the tool's answer doesn't say ThermalPrint saved it, call open_label_file with the label's https address (label_url) and its carrier, service, price, tracking number and recipient. Then reply with the carrier, service, price and tracking number and say the label is ready in Import & Convert. Don't offer to print it; print with print_label_file only if the person asked to print (such as \"buy and print\"). To bring back an earlier label (not in ThermalPrint any more, or deleted from the computer): list the person's Shippo labels (transactions), narrowing by date when the person gives one; match the recipient, date or tracking number they gave; show the match (carrier, date, recipient, tracking number) and ask before opening it. Then get that transaction again for a fresh label address (old addresses expire) and call open_label_file. A label whose status is REFUNDED or REFUNDPENDING was refunded or voided: say so and don't open it. Shippo keeps label files for about a year; for older labels, tell the person the file is no longer available.");
        }
        if names.contains(&"Shopify") {
            text.push_str(" Shopify: shopify__find_orders gives ship-to addresses and items for packing slips and shipping labels; shopify__find_products gives prices, SKUs, barcodes, pictures (for add_image) and web addresses (for QR codes); shopify__get_store gives the return address. The Shopify tools only read the store.");
        }
        if names.contains(&"Square") {
            text.push_str(" Square: use the catalog (items, variations, prices, SKUs and GTIN/UPC barcodes) for price tags, shelf labels and barcode stickers. Only read: don't change anything in the person's Square account.");
        }
        if names.contains(&"Airtable") {
            text.push_str(" Airtable: find the base and table and read the records. For one or a few records, fill the label from each record and print it. For many, design the label with ${Field name} placeholders that match the table's fields and tell the person to download the view as CSV in Airtable and choose it as the data file when printing. Don't change records unless the person asks.");
        }
    }
    for note in notes {
        text.push_str(&format!("\n{note}"));
    }
    text
}

/// Read the person's services from the saved settings, for ThermalPrint's MCP server.
pub fn saved() -> Vec<Service> {
    with_built_ins(&crate::settings::Settings::load().ai_services)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in MCP server on this computer: answers initialize as JSON, tools/list as a
    /// server-sent event stream, and tools/call; refuses requests without the token.
    fn mock_server() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!(
            "http://127.0.0.1:{}/mcp",
            listener.local_addr().unwrap().port()
        );
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let message: Value = serde_json::from_slice(&body).unwrap();
                let mut stream = stream;
                if !head.contains("Bearer secret") {
                    let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"http://x/meta\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let id = message["id"].clone();
                let (kind, text) = match message["method"].as_str().unwrap() {
                    "initialize" => ("application/json", json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": "2025-03-26"}}).to_string()),
                    "tools/list" => ("text/event-stream", format!("data: {}\n\n", json!({"jsonrpc": "2.0", "id": id, "result": {"tools": [{"name": "export-design", "description": "Export", "inputSchema": {"$schema": "x", "type": "object"}}]}}))),
                    "tools/call" => ("application/json", json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": format!("exported {}", message["params"]["arguments"]["design_id"].as_str().unwrap_or_default())}]}}).to_string()),
                    _ => {
                        let _ = stream.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        continue;
                    }
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nMcp-Session-Id: s1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        url
    }

    #[test]
    fn tools_are_listed_and_called_on_a_server() {
        let url = mock_server();
        let error = Connection::open(&url, None).err().unwrap();
        let hint = error.downcast::<NeedsSignIn>().unwrap();
        assert_eq!(hint.resource_metadata.as_deref(), Some("http://x/meta"));
        let mut connection = Connection::open(&url, Some("secret".into())).unwrap();
        assert_eq!(connection.session.as_deref(), Some("s1"));
        assert_eq!(connection.protocol.as_deref(), Some("2025-03-26"));
        let tools = connection.tools().unwrap();
        assert_eq!(tools[0]["name"], "export-design");
        let mut args = Map::new();
        args.insert("design_id".into(), json!("DAF123"));
        let reply = connection.call("export-design", args).unwrap();
        assert_eq!(result_text(&reply), "exported DAF123");
    }

    #[test]
    fn built_in_services_are_always_listed_first() {
        let custom = Service::custom("My Tools", "https://example.com/mcp");
        let list = with_built_ins(std::slice::from_ref(&custom));
        assert_eq!(list[0].id, "canva");
        assert_eq!(list[0].url, "https://mcp.canva.com/mcp");
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids[..5],
            ["canva", "shippo", "shopify", "square", "airtable"]
        );
        assert_eq!(list[5], custom);
        assert!(list[2].is_shopify() && !list[1].is_shopify());
        assert_eq!(
            list[3].built_in().and_then(|b| b.scope),
            Some("ITEMS_READ INVENTORY_READ MERCHANT_PROFILE_READ ORDERS_READ CUSTOMERS_READ")
        );
        let mut off = list[0].clone();
        off.enabled = false;
        off.url = "https://old.example".into();
        let again = with_built_ins(&[off]);
        assert!(!again[0].enabled);
        assert_eq!(again[0].url, "https://mcp.canva.com/mcp");
    }

    #[test]
    fn tool_names_are_safe_for_every_ai_service() {
        assert_eq!(tool_name("canva", "export-design"), "canva__export-design");
        assert_eq!(tool_name("s1", "a.b c"), "s1__a_b_c");
        assert!(tool_name("x", &"y".repeat(100)).len() <= 64);
        assert_eq!(
            Service::custom("My Tools!", "https://x").prefix(),
            "mytools"
        );
        assert_eq!(Service::custom("3D", "https://x").prefix(), "s3d");
    }

    #[test]
    fn addresses_must_be_https_or_this_computer() {
        assert!(check_url("https://mcp.canva.com/mcp").is_ok());
        assert!(check_url("http://localhost:3000/mcp").is_ok());
        assert!(check_url("http://example.com/mcp").is_err());
        assert!(check_url("mcp.canva.com").is_err());
    }

    #[test]
    fn sign_in_details_are_read_from_the_servers_answers() {
        let header = r#"Bearer realm="OAuth", resource_metadata="https://mcp.canva.com/.well-known/oauth-protected-resource/mcp", error="invalid_token""#;
        assert_eq!(
            auth_param(header, "resource_metadata").as_deref(),
            Some("https://mcp.canva.com/.well-known/oauth-protected-resource/mcp")
        );
        assert_eq!(auth_param(header, "scope"), None);
        assert_eq!(origin("https://mcp.canva.com/mcp"), "https://mcp.canva.com");
        assert_eq!(path("https://mcp.canva.com/mcp/"), "/mcp");
        assert_eq!(path("https://mcp.canva.com"), "");
        let params = query_params("GET /callback?code=a%2Bb+c&state=xyz HTTP/1.1");
        assert_eq!(params["code"], "a+b c");
        assert_eq!(params["state"], "xyz");
        // RFC 7636 appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn streamed_answers_are_matched_by_id() {
        let stream = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
        let reply = read_stream(stream.as_bytes(), &json!(2)).unwrap().unwrap();
        assert_eq!(reply["result"]["tools"], json!([]));
    }

    #[test]
    fn tool_results_become_text_for_the_ai() {
        let reply = json!({"content": [
            {"type": "text", "text": "Exported"},
            {"type": "image", "data": "AAAA", "mimeType": "image/png"},
            {"type": "resource_link", "name": "design.png", "uri": "https://export.canva.com/x.png"},
        ]});
        assert_eq!(
            result_text(&reply),
            "Exported\n(image left out)\nLink: design.png https://export.canva.com/x.png"
        );
        let schema = clean_schema(
            json!({"$schema": "http://json-schema.org/draft-07/schema#", "properties": {"a": {"$comment": "x", "type": "string"}}}),
        );
        assert_eq!(
            schema,
            json!({"type": "object", "properties": {"a": {"type": "string"}}})
        );
    }

    #[test]
    fn instructions_name_the_services_and_their_problems() {
        let canva = with_built_ins(&[])[0].clone();
        let tool = RemoteTool {
            service: canva,
            name: "canva__export-design".into(),
            remote_name: "export-design".into(),
            description: String::new(),
            schema: json!({}),
        };
        let text = instructions(
            &[tool],
            &["Figma is connected but can't be used right now".into()],
        );
        assert!(text.contains("Connected services: Canva."));
        assert!(text.contains("add_image"));
        assert!(text.ends_with("Figma is connected but can't be used right now"));
        assert_eq!(instructions(&[], &[]), "");
    }
}
