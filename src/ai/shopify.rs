//! Shopify as a connected service. Shopify's own MCP server can't reach an existing store
//! from an app like ThermalPrint, so ThermalPrint reads the store through Shopify's Admin
//! API instead, with an app the person makes for it in their store (Shopify's Dev
//! Dashboard): the store's address, the app's Client ID and its Client secret. Shopify
//! swaps those for an access token that lasts a day (the client credentials grant), and
//! ThermalPrint gets a new one when it runs out. An Admin API access token from an older
//! custom app (`shpat_…`) works too.
//!
//! The AI gets three tools, all read only: find orders, find products, and the store's own
//! details (for a return address). ThermalPrint never changes the store.
use super::keys;
use super::services::{NeedsSignIn, Service, Unreachable};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The Admin API version ThermalPrint asks for.
pub const API_VERSION: &str = "2026-10";
/// The most orders or products one tool call returns.
const MAX_RESULTS: u64 = 50;
/// The permissions the app needs in the store.
pub const SCOPES: &str = "read_orders, read_products";

/// What ThermalPrint keeps in the system's password store for the store.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    /// Such as `my-store.myshopify.com`.
    pub store: String,
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    /// When the access token runs out, in seconds since 1970; 0 when it doesn't.
    pub expires_at: i64,
}

impl Login {
    fn load(service: &Service) -> Option<Self> {
        serde_json::from_str(&keys::load_long(&service.secret_name())?).ok()
    }

    fn save(&self, service: &Service) -> keys::Stored {
        keys::save_long(
            &service.secret_name(),
            &serde_json::to_string(self).unwrap_or_default(),
        )
    }

    /// An Admin API access token pasted instead of an app's keys never runs out.
    fn fixed_token(&self) -> bool {
        self.client_id.is_empty()
    }

    fn expired(&self) -> bool {
        self.expires_at > 0 && chrono::Utc::now().timestamp() > self.expires_at - 300
    }
}

/// `my-store.myshopify.com` from what the person typed: the store's name, its
/// myshopify.com address, an admin page address, or `admin.shopify.com/store/my-store`.
pub fn store_address(text: &str) -> Result<String> {
    let text = text.trim().trim_end_matches('/').to_lowercase();
    let without_scheme = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(&text);
    let name = if let Some(rest) = without_scheme.strip_prefix("admin.shopify.com/store/") {
        rest.split('/').next().unwrap_or_default().to_owned()
    } else {
        let host = without_scheme.split('/').next().unwrap_or_default();
        host.strip_suffix(".myshopify.com")
            .unwrap_or(host)
            .to_owned()
    };
    #[cfg(test)]
    if name.starts_with("127.0.0.1:") {
        return Ok(name);
    }
    ensure!(
        !name.is_empty()
            && name.len() <= 60
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !name.starts_with('-'),
        "Enter your store's address, such as my-store.myshopify.com. Shopify shows it under Settings → Domains."
    );
    Ok(format!("{name}.myshopify.com"))
}

fn base(store: &str) -> String {
    #[cfg(test)]
    if store.starts_with("127.0.0.1:") {
        return format!("http://{store}");
    }
    format!("https://{store}")
}

/// Ask Shopify for an access token with the app's keys.
fn new_token(login: &mut Login) -> Result<()> {
    let mut response = super::provider::agent()
        .post(&format!("{}/admin/oauth/access_token", base(&login.store)))
        .header("Accept", "application/json")
        .config()
        .http_status_as_error(false)
        .build()
        .send_form([
            ("grant_type", "client_credentials"),
            ("client_id", login.client_id.as_str()),
            ("client_secret", login.client_secret.as_str()),
        ])
        .map_err(|e| anyhow::Error::new(Unreachable(e.to_string())))?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    if let Some(token) = value["access_token"].as_str().filter(|_| status == 200) {
        login.access_token = token.to_owned();
        login.expires_at = value["expires_in"]
            .as_i64()
            .map(|seconds| chrono::Utc::now().timestamp() + seconds)
            .unwrap_or(0);
        return Ok(());
    }
    let reason = value["error_description"]
        .as_str()
        .or(value["error"].as_str())
        .or(value["errors"].as_str())
        .unwrap_or("");
    if status == 404 {
        bail!(
            "Shopify couldn't find the store {}. Check its address under Settings → Domains in your Shopify admin.",
            login.store
        );
    }
    if reason.contains("shop_not_permitted") {
        bail!(
            "The app belongs to another Shopify organization than {}. Make the app in the Dev Dashboard of the organization that owns the store.",
            login.store
        );
    }
    bail!(
        "Shopify didn't accept the Client ID and Client secret{}. Copy both again from the app's Settings in the Dev Dashboard, and check that the app is installed in your store.",
        if reason.is_empty() {
            String::new()
        } else {
            format!(" ({reason})")
        }
    )
}

/// Check the store's address and keys, keep them in the password store, and return the
/// store's name. `secret` is the app's Client secret, or an Admin API access token
/// (`shpat_…`) with an empty `client_id`.
pub fn connect(service: &Service, store: &str, client_id: &str, secret: &str) -> Result<String> {
    let store = store_address(store)?;
    let client_id = client_id.trim();
    let secret = secret.trim();
    ensure!(
        !secret.is_empty(),
        "Paste the app's Client secret from the Dev Dashboard."
    );
    let mut login = Login {
        store,
        ..Default::default()
    };
    if client_id.is_empty() {
        ensure!(
            secret.starts_with("shpat_"),
            "Paste the app's Client ID too. Both are under the app's Settings in the Dev Dashboard."
        );
        login.access_token = secret.to_owned();
    } else {
        login.client_id = client_id.to_owned();
        login.client_secret = secret.to_owned();
        new_token(&mut login)?;
    }
    let shop = graphql(&login, "{ shop { name } }", json!({}))?;
    login.save(service);
    Ok(shop["shop"]["name"]
        .as_str()
        .unwrap_or(&login.store)
        .to_owned())
}

/// The store's sign-in, with a new access token first when it has run out.
fn login(service: &Service) -> Result<Login> {
    let mut login = Login::load(service).ok_or(NeedsSignIn {
        resource_metadata: None,
        scope: None,
    })?;
    if login.expired() && !login.fixed_token() {
        new_token(&mut login).map_err(|_| NeedsSignIn {
            resource_metadata: None,
            scope: None,
        })?;
        login.save(service);
    }
    Ok(login)
}

/// Shopify refused the token: the app was removed from the store or its keys changed.
#[derive(Debug)]
struct TokenRefused;

impl std::fmt::Display for TokenRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shopify refused the access token")
    }
}

impl std::error::Error for TokenRefused {}

fn graphql(login: &Login, query: &str, variables: Value) -> Result<Value> {
    let mut response = super::provider::agent()
        .post(&format!(
            "{}/admin/api/{API_VERSION}/graphql.json",
            base(&login.store)
        ))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("X-Shopify-Access-Token", &login.access_token)
        .config()
        .http_status_as_error(false)
        .build()
        .send(json!({"query": query, "variables": variables}).to_string())
        .map_err(|e| anyhow::Error::new(Unreachable(e.to_string())))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_string()
        .context("Shopify's answer was cut off")?;
    if status == 401 {
        return Err(TokenRefused.into());
    }
    if status == 402 || status == 423 {
        bail!("Shopify says the store {} is closed or locked", login.store);
    }
    let value: Value = serde_json::from_str(&body).map_err(|_| {
        anyhow!(
            "Shopify answered {status}: {}",
            body.chars().take(200).collect::<String>()
        )
    })?;
    if let Some(errors) = value["errors"].as_array().filter(|e| !e.is_empty()) {
        let denied = errors
            .iter()
            .any(|e| e["extensions"]["code"] == "ACCESS_DENIED");
        if denied || status == 403 {
            bail!(
                "The ThermalPrint app in your store doesn't have permission for this. In the Dev Dashboard, give the app the {SCOPES} scopes, release a new version, and update it in your store."
            );
        }
        let messages: Vec<&str> = errors
            .iter()
            .filter_map(|e| e["message"].as_str())
            .collect();
        bail!("Shopify refused the request: {}", messages.join("; "));
    }
    if let Some(text) = value["errors"].as_str() {
        bail!("Shopify refused the request: {text}");
    }
    ensure!(status == 200, "Shopify answered {status}");
    Ok(value["data"].clone())
}

/// Run a query, with a new access token once if Shopify refused the old one.
fn query(service: &Service, query: &str, variables: Value) -> Result<Value> {
    let mut login = login(service)?;
    match graphql(&login, query, variables.clone()) {
        Err(error) if error.is::<TokenRefused>() && !login.fixed_token() => {
            new_token(&mut login).map_err(|_| NeedsSignIn {
                resource_metadata: None,
                scope: None,
            })?;
            login.save(service);
            graphql(&login, query, variables).map_err(|error| {
                if error.is::<TokenRefused>() {
                    NeedsSignIn {
                        resource_metadata: None,
                        scope: None,
                    }
                    .into()
                } else {
                    error
                }
            })
        }
        Err(error) if error.is::<TokenRefused>() => Err(NeedsSignIn {
            resource_metadata: None,
            scope: None,
        }
        .into()),
        other => other,
    }
}

/// The tools the AI is offered, described as an MCP server would.
pub fn tools() -> Vec<Value> {
    let search_and_limit = |search: &str| {
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "description": search},
                "limit": {"type": "integer", "minimum": 1, "maximum": MAX_RESULTS, "description": "How many to return, newest first for orders (default 10)."},
            },
            "additionalProperties": false,
        })
    };
    vec![
        json!({
            "name": "find_orders",
            "description": "Find orders in the person's Shopify store, newest first: order number, date, payment and fulfillment status, ship-to name and address, shipping method, weight, note, and each item with its SKU, barcode, quantity and price. Use it for packing slips, shipping and address labels. Read only.",
            "inputSchema": search_and_limit("Shopify order search, such as \"name:#1001\", \"fulfillment_status:unfulfilled\", \"created_at:>2026-12-01\" or a customer's name. Leave out for the latest orders."),
        }),
        json!({
            "name": "find_products",
            "description": "Find products in the person's Shopify store: title, vendor, type, status, picture address (for add_image), web address (for a QR code), and each variant with its SKU, barcode, price and compare-at price. Use it for product, price, shelf and barcode labels. Read only.",
            "inputSchema": search_and_limit("Shopify product search, such as a product name, \"sku:ABC-1\", \"barcode:0123456789012\", \"vendor:Acme\" or \"tag:sale\". Leave out to list products."),
        }),
        json!({
            "name": "get_store",
            "description": "The Shopify store's name, web address, currency and business address (for a return address on labels). Read only.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
        }),
    ]
}

const ORDERS: &str = "query($q: String, $n: Int!) { orders(first: $n, query: $q, sortKey: CREATED_AT, reverse: true) { nodes { name createdAt displayFinancialStatus displayFulfillmentStatus note totalWeight totalPriceSet { shopMoney { amount currencyCode } } shippingLine { title } shippingAddress { name company address1 address2 city province provinceCode zip country countryCodeV2 phone } lineItems(first: 50) { nodes { title variantTitle quantity sku vendor variant { barcode } originalUnitPriceSet { shopMoney { amount currencyCode } } } } } } }";

const PRODUCTS: &str = "query($q: String, $n: Int!) { products(first: $n, query: $q, sortKey: TITLE) { nodes { title vendor productType status handle onlineStoreUrl featuredMedia { preview { image { url } } } variants(first: 50) { nodes { title sku barcode price compareAtPrice } } } } }";

const STORE: &str = "{ shop { name myshopifyDomain currencyCode primaryDomain { url } billingAddress { company address1 address2 city province zip country phone } } }";

/// Run one of the tools and return its answer as text for the AI.
pub fn call(service: &Service, name: &str, mut args: Map<String, Value>) -> Result<String> {
    let search = args
        .remove("query")
        .and_then(|v| v.as_str().map(str::to_owned))
        .filter(|q| !q.trim().is_empty());
    let limit = args
        .remove("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, MAX_RESULTS);
    let variables = json!({"q": search, "n": limit});
    let answer = match name {
        "find_orders" => {
            let data = query(service, ORDERS, variables)?;
            json!({"orders": orders(&data)})
        }
        "find_products" => {
            let data = query(service, PRODUCTS, variables)?;
            json!({"products": products(&data)})
        }
        "get_store" => query(service, STORE, json!({}))?["shop"].clone(),
        other => bail!("There is no Shopify tool called {other}"),
    };
    Ok(answer.to_string())
}

/// `"12.50 USD"` from a Shopify money bag.
fn money(bag: &Value) -> Value {
    let money = &bag["shopMoney"];
    match (money["amount"].as_str(), money["currencyCode"].as_str()) {
        (Some(amount), Some(currency)) => json!(format!("{amount} {currency}")),
        _ => Value::Null,
    }
}

/// The orders, shortened to what labels need and without empty fields.
fn orders(data: &Value) -> Vec<Value> {
    let list = data["orders"]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    list.iter()
        .map(|order| {
            let items: Vec<Value> = order["lineItems"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|item| {
                    tidy(json!({
                        "title": item["title"],
                        "variant": item["variantTitle"],
                        "quantity": item["quantity"],
                        "sku": item["sku"],
                        "barcode": item["variant"]["barcode"],
                        "vendor": item["vendor"],
                        "price": money(&item["originalUnitPriceSet"]),
                    }))
                })
                .collect();
            tidy(json!({
                "order": order["name"],
                "date": order["createdAt"],
                "payment": order["displayFinancialStatus"],
                "fulfillment": order["displayFulfillmentStatus"],
                "total": money(&order["totalPriceSet"]),
                "weight_grams": order["totalWeight"],
                "shipping_method": order["shippingLine"]["title"],
                "ship_to": tidy(order["shippingAddress"].clone()),
                "note": order["note"],
                "items": items,
            }))
        })
        .collect()
}

fn products(data: &Value) -> Vec<Value> {
    let list = data["products"]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    list.iter()
        .map(|product| {
            let variants: Vec<Value> = product["variants"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|variant| {
                    tidy(json!({
                        "title": variant["title"],
                        "sku": variant["sku"],
                        "barcode": variant["barcode"],
                        "price": variant["price"],
                        "compare_at_price": variant["compareAtPrice"],
                    }))
                })
                .collect();
            tidy(json!({
                "title": product["title"],
                "vendor": product["vendor"],
                "type": product["productType"],
                "status": product["status"],
                "url": product["onlineStoreUrl"],
                "picture": product["featuredMedia"]["preview"]["image"]["url"],
                "variants": variants,
            }))
        })
        .collect()
}

/// Leave out empty values, so the AI reads less.
fn tidy(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(_, v)| match v {
                    Value::Null => false,
                    Value::String(s) => !s.is_empty(),
                    Value::Array(a) => !a.is_empty(),
                    Value::Object(o) => !o.is_empty(),
                    _ => true,
                })
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn store_addresses_are_read_however_they_are_typed() {
        for typed in [
            "my-store",
            "my-store.myshopify.com",
            "https://my-store.myshopify.com/admin",
            "https://admin.shopify.com/store/my-store/orders",
            " My-Store.myshopify.com/ ",
        ] {
            assert_eq!(
                store_address(typed).unwrap(),
                "my-store.myshopify.com",
                "{typed}"
            );
        }
        assert!(store_address("").is_err());
        assert!(store_address("my store").is_err());
        assert!(store_address("https://example.com/shop").is_err());
    }

    /// A stand-in store: hands out a token for the right keys and answers GraphQL queries
    /// only with that token.
    fn mock_store() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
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
                let body = String::from_utf8(body).unwrap();
                let (status, text) = if head.starts_with("POST /admin/oauth/access_token") {
                    if body.contains("client_secret=right")
                        && body.contains("grant_type=client_credentials")
                    {
                        (200, json!({"access_token": "tok", "scope": "read_orders,read_products", "expires_in": 86399}).to_string())
                    } else {
                        (400, json!({"error": "invalid_client"}).to_string())
                    }
                } else if !head.to_lowercase().contains("x-shopify-access-token: tok") {
                    (
                        401,
                        "{\"errors\":\"[API] Invalid API key or access token\"}".to_owned(),
                    )
                } else if body.contains("orders(") {
                    (200, json!({"data": {"orders": {"nodes": [{
                        "name": "#1001", "createdAt": "2026-12-19T10:00:00Z", "displayFulfillmentStatus": "UNFULFILLED",
                        "note": null, "totalPriceSet": {"shopMoney": {"amount": "25.0", "currencyCode": "USD"}},
                        "shippingLine": {"title": "Standard"},
                        "shippingAddress": {"name": "Ana Ruiz", "address1": "1 Main St", "address2": null, "city": "Austin", "zip": "78701"},
                        "lineItems": {"nodes": [{"title": "Mug", "variantTitle": null, "quantity": 2, "sku": "MUG-1", "variant": {"barcode": "012345678905"}, "originalUnitPriceSet": {"shopMoney": {"amount": "12.5", "currencyCode": "USD"}}}]}
                    }]}}}).to_string())
                } else if body.contains("products(") {
                    (200, json!({"errors": [{"message": "Access denied for products field.", "extensions": {"code": "ACCESS_DENIED"}}]}).to_string())
                } else {
                    (
                        200,
                        json!({"data": {"shop": {"name": "Ana's Mugs"}}}).to_string(),
                    )
                };
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        address
    }

    #[test]
    fn a_store_is_read_with_the_apps_keys() {
        let store = mock_store();
        let mut login = Login {
            store: store.clone(),
            client_id: "id".into(),
            client_secret: "wrong".into(),
            ..Default::default()
        };
        let refused = new_token(&mut login).unwrap_err().to_string();
        assert!(refused.contains("Client ID and Client secret"), "{refused}");
        login.client_secret = "right".into();
        new_token(&mut login).unwrap();
        assert_eq!(login.access_token, "tok");
        assert!(login.expires_at > chrono::Utc::now().timestamp() + 80_000);
        let shop = graphql(&login, "{ shop { name } }", json!({})).unwrap();
        assert_eq!(shop["shop"]["name"], "Ana's Mugs");
        let data = graphql(&login, ORDERS, json!({"q": null, "n": 10})).unwrap();
        let list = orders(&data);
        assert_eq!(list[0]["order"], "#1001");
        assert_eq!(list[0]["total"], "25.0 USD");
        assert_eq!(list[0]["ship_to"]["name"], "Ana Ruiz");
        assert!(list[0]["ship_to"].get("address2").is_none());
        assert!(list[0].get("note").is_none());
        assert_eq!(list[0]["items"][0]["barcode"], "012345678905");
        let denied = graphql(&login, PRODUCTS, json!({"q": null, "n": 10}))
            .unwrap_err()
            .to_string();
        assert!(denied.contains("read_products"), "{denied}");
        login.access_token = "old".into();
        let error = graphql(&login, "{ shop { name } }", json!({})).unwrap_err();
        assert!(error.is::<TokenRefused>());
    }

    #[test]
    fn every_tool_is_described_for_the_ai() {
        let list = tools();
        let names: Vec<&str> = list.iter().filter_map(|t| t["name"].as_str()).collect();
        assert_eq!(names, ["find_orders", "find_products", "get_store"]);
        for tool in &list {
            assert_eq!(tool["inputSchema"]["type"], "object");
            assert!(tool["description"].as_str().unwrap().contains("Read only"));
        }
    }
}
