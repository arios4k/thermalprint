//! Finished files that connected services return, such as a shipping label bought through
//! Shippo or a PDF exported from Canva. ThermalPrint keeps each one in the person's
//! Documents folder (Documents/ThermalPrint/Shipping labels, or Documents/ThermalPrint/From
//! services for other files) and opens it in Import & Convert, where it is checked and
//! printed like any downloaded label. Nothing prints until the person presses Print.
//!
//! The Label Designer's assistant gets them straight from the request. AI apps on the
//! computer use ThermalPrint's MCP server, a separate program, so every saved file is also
//! written to a short list (`received.jsonl`) that the app reads when the AI app finishes.
use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The tool that saves a finished file from a service and opens it in Import & Convert.
pub const TOOL: &str = "open_label_file";

/// How many saved files the list keeps.
const KEEP: usize = 100;

/// A file a service returned, saved on this computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Received {
    pub path: PathBuf,
    /// The service it came from, such as Shippo.
    pub service: String,
    /// A shipping label (rather than another file, such as a design exported as PDF).
    pub shipping_label: bool,
    pub carrier: String,
    /// The carrier's service level, such as Priority Mail.
    pub level: String,
    pub price: String,
    pub tracking: String,
    pub recipient: String,
    /// When it was saved, in seconds since 1970.
    pub saved: i64,
}

impl Received {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// One line for the person: carrier, service, price, recipient and tracking number,
    /// whichever are known.
    pub fn summary(&self) -> String {
        let carrier = [self.carrier.trim(), self.level.trim()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        [
            carrier.as_str(),
            self.price.trim(),
            self.recipient.trim(),
            self.tracking.trim(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// What the AI is told once the file is saved.
    pub fn for_ai(&self) -> String {
        format!(
            "ThermalPrint saved the {} as {} and added it to Import & Convert, where the person can see it, check it and press Print. It has not been printed. Tell the person it is ready there (they can press Open label in the chat) and don't save it again.",
            if self.shipping_label {
                "shipping label"
            } else {
                "file"
            },
            self.path.display()
        )
    }
}

/// Where files from services are kept: Documents/ThermalPrint/Shipping labels for shipping
/// labels, Documents/ThermalPrint/From services for everything else. The home folder stands
/// in for Documents on systems without one.
pub fn folder(shipping_label: bool) -> PathBuf {
    let documents = directories::UserDirs::new()
        .and_then(|d| {
            d.document_dir()
                .map(Path::to_owned)
                .or_else(|| Some(d.home_dir().join("Documents")))
        })
        .unwrap_or_else(std::env::temp_dir);
    documents.join("ThermalPrint").join(if shipping_label {
        "Shipping labels"
    } else {
        "From services"
    })
}

/// The tool's definition, the same for the Label Designer's assistant and for AI apps.
pub fn definition() -> Value {
    let text = |d: &str| json!({"type": "string", "description": d});
    json!({
        "name": TOOL,
        "description": "Save a finished file that a connected service returned, such as a shipping label just bought or found again, or a design exported as PDF, on this computer and open it in ThermalPrint's Import & Convert, where the person sees it, checks it and prints it when they are ready. Nothing is printed. Use it for files to print as they are; pictures for the label being designed go to add_image instead. Never use it for a refunded or voided label.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "url": text("The file's https address (PDF, PNG, JPG or ZPL), such as a Shippo transaction's label_url."),
                "service": text("The service it came from, such as Shippo or Canva."),
                "shipping_label": {"type": "boolean", "description": "true for a shipping label (the default), false for other files."},
                "carrier": text("For shipping labels: the carrier, such as USPS."),
                "service_level": text("For shipping labels: the carrier's service, such as Priority Mail."),
                "price": text("For shipping labels: what it cost, with the currency, such as 8.45 USD."),
                "tracking_number": text("For shipping labels: the tracking number."),
                "recipient": text("For shipping labels: who it is going to."),
            },
            "required": ["url"],
            "additionalProperties": false,
        },
    })
}

fn arg(args: &Map<String, Value>, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// Run the tool: download the file, keep it, and note it for the app.
pub fn call(args: &Map<String, Value>) -> Result<Received> {
    let details = Received {
        service: arg(args, "service"),
        shipping_label: args
            .get("shipping_label")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        carrier: arg(args, "carrier"),
        level: arg(args, "service_level"),
        price: arg(args, "price"),
        tracking: arg(args, "tracking_number"),
        recipient: arg(args, "recipient"),
        ..Default::default()
    };
    save(&arg(args, "url"), details)
}

/// Download a file from a service into its folder. The same file saved twice is kept once.
pub fn save(url: &str, details: Received) -> Result<Received> {
    let (bytes, extension) = super::tools::download_label_bytes(url)?;
    let saved = keep(&bytes, extension, details, &folder_for_details())?;
    note(&saved);
    Ok(saved)
}

/// The folder override used by tests.
fn folder_for_details() -> Option<PathBuf> {
    std::env::var_os("THERMALPRINT_RECEIVED_DIR").map(PathBuf::from)
}

/// Write the file under a readable name (date, recipient, carrier, tracking number), or
/// reuse a file with the same name and contents.
fn keep(
    bytes: &[u8],
    extension: &str,
    mut details: Received,
    base: &Option<PathBuf>,
) -> Result<Received> {
    let dir = match base {
        Some(base) => base.join(if details.shipping_label {
            "Shipping labels"
        } else {
            "From services"
        }),
        None => folder(details.shipping_label),
    };
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("Couldn't make the folder {}", dir.display()))?;
    let stem = file_stem(&details, chrono::Local::now());
    let mut path = dir.join(format!("{stem}.{extension}"));
    let mut n = 2;
    while path.exists() {
        if std::fs::read(&path).is_ok_and(|old| old == bytes) {
            break;
        }
        path = dir.join(format!("{stem}-{n}.{extension}"));
        n += 1;
    }
    if !path.exists() {
        std::fs::write(&path, bytes)
            .with_context(|| format!("Couldn't save {}", path.display()))?;
    }
    details.path = path;
    details.saved = chrono::Local::now().timestamp();
    Ok(details)
}

/// A file name from what is known about the file, such as
/// `2026-12-20_Jane-Doe_USPS_9400111899223344556677`.
fn file_stem(details: &Received, now: chrono::DateTime<chrono::Local>) -> String {
    let mut parts = vec![now.format("%Y-%m-%d").to_string()];
    if details.shipping_label {
        for part in [&details.recipient, &details.carrier, &details.tracking] {
            let clean = clean(part);
            if !clean.is_empty() {
                parts.push(clean);
            }
        }
        if parts.len() == 1 {
            parts.push(format!("label-{}", now.format("%H%M%S")));
        }
    } else {
        let service = clean(&details.service);
        parts.push(if service.is_empty() {
            "file".into()
        } else {
            service
        });
        parts.push(now.format("%H%M%S").to_string());
    }
    parts.join("_")
}

/// Letters, digits and dashes only, so the name works on every system.
fn clean(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(40).collect()
}

fn list_path() -> Option<PathBuf> {
    if let Some(dir) = folder_for_details() {
        return Some(dir.join("received.jsonl"));
    }
    directories::ProjectDirs::from("org", "ThermalPrint", "ThermalPrint")
        .map(|dirs| dirs.data_dir().join("received.jsonl"))
}

/// Add a saved file to the list the app reads after an AI app finishes.
fn note(received: &Received) {
    let Some(path) = list_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut lines: Vec<String> = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    if lines.len() >= KEEP {
        lines.drain(..lines.len() + 1 - KEEP);
        let _ = std::fs::write(&path, lines.join("\n") + "\n");
    }
    if let (Ok(line), Ok(mut file)) = (
        serde_json::to_string(received),
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path),
    ) {
        let _ = writeln!(file, "{line}");
    }
}

/// Files saved since `since` (seconds since 1970), oldest first.
pub fn since(since: i64) -> Vec<Received> {
    let Some(path) = list_path() else {
        return vec![];
    };
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Received>(line).ok())
        .filter(|r| r.saved >= since && r.path.is_file())
        .collect()
}

/// Whether a service tool buys a shipping label, from its name, such as Shippo's
/// `create_shipping_label` or `create_transaction`. Tools that only list or look up
/// labels don't count: past labels are opened only after the person says which one.
pub fn buys_label(remote_name: &str) -> bool {
    let name = remote_name.to_lowercase().replace('-', "_");
    let reads = ["list", "get", "search", "find", "track", "refund", "rate"];
    if reads.iter().any(|w| name.starts_with(w)) {
        return false;
    }
    let buys = name.contains("purchase") || name.contains("buy");
    let creates =
        name.contains("create") && (name.contains("label") || name.contains("transaction"));
    buys || creates
}

/// The first value after any of `keys` in a tool's text answer: in JSON (`"key": "value"`)
/// or written out (`Key: value`).
fn value_after(text: &str, keys: &[&str]) -> Option<String> {
    let lower = text.to_lowercase();
    for key in keys {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let start = from + at + key.len();
            from = start;
            let rest = &text[start..];
            let rest = rest.trim_start_matches(['"', '\'', '*', '_', ' ', ':', '=', '\t']);
            let value: String = rest
                .chars()
                .take_while(|c| {
                    !c.is_whitespace()
                        && !matches!(c, '"' | '\'' | ',' | '}' | ']' | ')' | '<' | '>')
                })
                .collect();
            let value = value.trim_end_matches(['.', ';']).to_owned();
            if !value.is_empty() && value != "null" {
                return Some(value);
            }
        }
    }
    None
}

/// After a service tool bought a label, save it at once, so a label the person paid for is
/// never lost even if the AI forgets to open it. Returns nothing for other tools.
pub fn capture(service: &str, remote_name: &str, text: &str) -> Option<Result<Received>> {
    if !buys_label(remote_name) {
        return None;
    }
    let url = value_after(text, &["label_url", "label url", "labelurl"])
        .filter(|u| u.starts_with("https://"))?;
    let lower = text.to_lowercase();
    if lower.contains("\"status\": \"error\"") || lower.contains("\"status\":\"error\"") {
        return Some(Err(anyhow!("The label was not bought")));
    }
    let details = Received {
        service: service.to_owned(),
        shipping_label: true,
        carrier: value_after(text, &["\"provider\"", "carrier\"", "carrier:"]).unwrap_or_default(),
        level: String::new(),
        price: String::new(),
        tracking: value_after(text, &["tracking_number", "tracking number"]).unwrap_or_default(),
        recipient: String::new(),
        ..Default::default()
    };
    Some(save(&url, details))
}

/// A label file to print from an https address, kept with the shipping labels so it can be
/// opened again later. Returns where it was saved.
pub fn download_label(url: &str) -> Result<PathBuf> {
    // Printed at once, so it is not opened in Import & Convert as well.
    let (bytes, extension) = super::tools::download_label_bytes(url)?;
    let saved = keep(
        &bytes,
        extension,
        Received {
            shipping_label: true,
            ..Default::default()
        },
        &folder_for_details(),
    )?;
    ensure!(saved.path.is_file(), "Couldn't save the label");
    Ok(saved.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tools_that_buy_labels_are_captured() {
        for name in [
            "create_shipping_label",
            "create_transaction",
            "transactions-create",
            "purchase_label",
            "buy_label",
        ] {
            assert!(buys_label(name), "{name}");
        }
        for name in [
            "list_transactions",
            "get_transaction",
            "create_refund",
            "list_shipments",
            "get_shipping_rates",
            "create_shipment",
            "validate_address",
            "track_package",
        ] {
            assert!(!buys_label(name), "{name}");
        }
    }

    #[test]
    fn label_address_and_tracking_are_read_from_json_or_text() {
        let json = r#"{"status": "SUCCESS", "label_url": "https://shippo-delivery.s3.amazonaws.com/abc.pdf?Expires=1", "tracking_number": "9400111899223344556677"}"#;
        assert_eq!(
            value_after(json, &["label_url"]).unwrap(),
            "https://shippo-delivery.s3.amazonaws.com/abc.pdf?Expires=1"
        );
        assert_eq!(
            value_after(json, &["tracking_number"]).unwrap(),
            "9400111899223344556677"
        );
        let prose =
            "Label bought.\n**Label URL:** https://example.com/l.pdf.\nTracking number: 1Z999";
        assert_eq!(
            value_after(prose, &["label_url", "label url"]).unwrap(),
            "https://example.com/l.pdf"
        );
        assert_eq!(value_after(prose, &["tracking number"]).unwrap(), "1Z999");
        assert!(value_after(r#"{"label_url": null}"#, &["label_url"]).is_none());
        // A label that was only listed is never saved by itself.
        assert!(capture("Shippo", "list_transactions", json).is_none());
    }

    #[test]
    fn files_get_readable_names_and_are_kept_once() {
        let dir = tempfile::tempdir().unwrap();
        let base = Some(dir.path().to_owned());
        let details = Received {
            service: "Shippo".into(),
            shipping_label: true,
            carrier: "USPS".into(),
            tracking: "9400 1118".into(),
            recipient: "Jane O'Doe".into(),
            ..Default::default()
        };
        let first = keep(b"%PDF-1", "pdf", details.clone(), &base).unwrap();
        let name = first.file_name();
        assert!(name.ends_with("_Jane-O-Doe_USPS_9400-1118.pdf"), "{name}");
        assert!(first.path.starts_with(dir.path().join("Shipping labels")));
        let again = keep(b"%PDF-1", "pdf", details.clone(), &base).unwrap();
        assert_eq!(again.path, first.path);
        let other = keep(b"%PDF-2", "pdf", details, &base).unwrap();
        assert!(other.file_name().ends_with("_9400-1118-2.pdf"));
        let export = keep(
            b"\x89PNG",
            "png",
            Received {
                service: "Canva".into(),
                ..Default::default()
            },
            &base,
        )
        .unwrap();
        assert!(export.path.starts_with(dir.path().join("From services")));
        assert!(export.file_name().contains("_Canva_"));
        assert_eq!(
            first.summary(),
            "USPS · Jane O'Doe · 9400 1118",
            "unknown details are left out"
        );
    }

    #[test]
    fn the_tool_never_prints_and_needs_an_address() {
        let tool = definition();
        assert_eq!(tool["name"], TOOL);
        assert_eq!(tool["inputSchema"]["required"], json!(["url"]));
        assert!(
            tool["description"]
                .as_str()
                .unwrap()
                .contains("Nothing is printed")
        );
        let mut args = Map::new();
        args.insert("url".into(), json!("http://example.com/x.pdf"));
        assert!(call(&args).is_err());
    }
}
