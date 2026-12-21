//! `thermalprint mcp`: a Model Context Protocol server over standard input and output, so
//! AI apps on this computer (Claude Desktop, Claude Code, and others) can list printers,
//! preview, export and print labels, and create designs. Each line on standard input is
//! one JSON-RPC message and each answer is one line on standard output; nothing else is
//! written there. It opens no network port.
//!
//! It answers clients of every protocol version from 2024-11-05: older clients start with
//! `initialize`, and 2026-07-28 clients send the version with each request and may ask
//! `server/discover` first.
use crate::commands::{self, FolderOptions, JobOptions, NewDesign};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Map, Value, json};
use std::{
    io::{BufRead, Write},
    path::PathBuf,
};

/// Protocol versions this server speaks, newest first.
pub const SUPPORTED_VERSIONS: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
/// The version offered to an `initialize` that asks for one this server does not know.
const INITIALIZE_FALLBACK: &str = "2025-11-25";
const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const UNSUPPORTED_VERSION: i64 = -32022;

const INSTRUCTIONS: &str = "ThermalPrint prints shipping labels (PDF, PNG, JPEG, TIFF, BMP, WebP and ZPL files) \
and label designs (.thermalprint files) on this computer's printers, using the settings saved in the ThermalPrint app. \
Printing uses real labels: before printing something new, call preview_label (or print with dry_run true) \
and check the result, and confirm with the person when the printer, copies or count are unclear. \
Use absolute file paths; ~ means the home folder. list_printers shows printer names and media codes. \
Designs can contain ${name} placeholders: fill them with values, or print one label per row of a CSV or Excel file with data. \
${serial} counts up across a run (count) and continues where the last print ended. \
create_design makes a simple text, barcode or QR label; quick_label prints one in a single step.";

/// Serve until standard input closes. With `services`, the tools of the services connected
/// in ThermalPrint's AI settings (such as Canva) are offered too: the Label Designer's
/// assistant starts the server this way for AI apps, and other clients get only
/// ThermalPrint's own tools.
pub fn serve(input: impl BufRead, mut output: impl Write, services: bool) -> Result<()> {
    let mut server = Server {
        services,
        ..Server::default()
    };
    for line in input.lines() {
        let line = line.context("Cannot read from standard input")?;
        if line.trim().is_empty() {
            continue;
        }
        let answers = server.handle_line(&line);
        for answer in answers {
            serde_json::to_writer(&mut output, &answer)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Server {
    /// The version agreed in `initialize`, for clients that use it.
    version: Option<String>,
    /// Offer the connected services' tools too.
    services: bool,
    /// Those tools, and notes about services that can't be used, once fetched.
    remote: Option<(Vec<crate::ai::services::RemoteTool>, Vec<String>)>,
}

impl Server {
    /// The answers to one line: none for notifications, one per request.
    pub fn handle_line(&mut self, line: &str) -> Vec<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                return vec![error_response(
                    Value::Null,
                    -32700,
                    &format!("Parse error: {error}"),
                    None,
                )];
            }
        };
        match message {
            Value::Array(batch) => batch.into_iter().filter_map(|m| self.handle(m)).collect(),
            message => self.handle(message).into_iter().collect(),
        }
    }

    fn handle(&mut self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response to something this server never asks, or nonsense.
            return id.map(|id| error_response(id, -32600, "Invalid request: no method", None));
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            // Notifications (initialized, cancelled, …) need no answer.
            return None;
        };
        if let Some(requested) = params
            .get("_meta")
            .and_then(|m| m.get(VERSION_META))
            .and_then(Value::as_str)
            && !SUPPORTED_VERSIONS.contains(&requested)
        {
            return Some(error_response(
                id,
                UNSUPPORTED_VERSION,
                "Unsupported protocol version",
                Some(json!({"supported": SUPPORTED_VERSIONS, "requested": requested})),
            ));
        }
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "server/discover" => Ok(discover()),
            "ping" => Ok(json!({})),
            "tools/list" if self.services => {
                let mut list = tools();
                if !self.remote().0.is_empty() {
                    list.push(crate::ai::received::definition());
                }
                list.extend(self.remote().0.iter().map(|t| {
                    json!({"name": t.name, "description": format!("{} (from {})", t.description, t.service.name), "inputSchema": t.schema})
                }));
                Ok(json!({"tools": list}))
            }
            "tools/list" => Ok(json!({
                "tools": tools(),
                "ttlMs": 3_600_000,
                "cacheScope": "public",
            })),
            "tools/call" if self.services && params["name"] == crate::ai::received::TOOL => {
                let args = params["arguments"].as_object().cloned().unwrap_or_default();
                let (text, failed) = match crate::ai::received::call(&args) {
                    Ok(file) => (file.for_ai(), false),
                    Err(error) => (format!("{error:#}"), true),
                };
                Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
            }
            "tools/call" => match self.remote_tool(&params) {
                Some(tool) => {
                    let args = params["arguments"].as_object().cloned().unwrap_or_default();
                    let (mut text, failed) = crate::ai::services::call(&tool, args);
                    // A label just bought is kept and opened in ThermalPrint at once.
                    if !failed
                        && let Some(Ok(file)) = crate::ai::received::capture(
                            &tool.service.name,
                            &tool.remote_name,
                            &text,
                        )
                    {
                        text.push_str(&format!("\n\n{}", file.for_ai()));
                    }
                    Ok(json!({"content": [{"type": "text", "text": text}], "isError": failed}))
                }
                None => call_tool(&params),
            },
            "resources/list" => {
                Ok(json!({"resources": [], "ttlMs": 3_600_000, "cacheScope": "public"}))
            }
            "resources/templates/list" => {
                Ok(json!({"resourceTemplates": [], "ttlMs": 3_600_000, "cacheScope": "public"}))
            }
            "prompts/list" => {
                Ok(json!({"prompts": [], "ttlMs": 3_600_000, "cacheScope": "public"}))
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(mut result) => {
                if let Some(object) = result.as_object_mut() {
                    object.insert("resultType".into(), json!("complete"));
                    object.insert(
                        "_meta".into(),
                        json!({"io.modelcontextprotocol/serverInfo": server_info()}),
                    );
                }
                json!({"jsonrpc": "2.0", "id": id, "result": result})
            }
            Err((code, message)) => error_response(id, code, &message, None),
        })
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(INITIALIZE_FALLBACK);
        let version = if SUPPORTED_VERSIONS.contains(&requested) {
            requested
        } else {
            INITIALIZE_FALLBACK
        };
        self.version = Some(version.to_owned());
        let mut instructions = INSTRUCTIONS.to_owned();
        if self.services {
            let (tools, notes) = self.remote();
            instructions.push_str(&crate::ai::services::instructions(tools, notes));
        }
        json!({
            "protocolVersion": version,
            "capabilities": capabilities(),
            "serverInfo": server_info(),
            "instructions": instructions,
        })
    }

    /// The connected services' tools, fetched the first time they are needed.
    fn remote(&mut self) -> &(Vec<crate::ai::services::RemoteTool>, Vec<String>) {
        if self.remote.is_none() {
            let fetched = if self.services {
                crate::ai::services::gather(&crate::ai::services::saved())
            } else {
                Default::default()
            };
            self.remote = Some(fetched);
        }
        self.remote.get_or_insert_with(Default::default)
    }

    /// The connected service tool a `tools/call` asks for, if it is one.
    fn remote_tool(&mut self, params: &Value) -> Option<crate::ai::services::RemoteTool> {
        if !self.services {
            return None;
        }
        let name = params.get("name").and_then(Value::as_str)?;
        if !name.contains("__") {
            return None;
        }
        self.remote().0.iter().find(|t| t.name == name).cloned()
    }
}

fn server_info() -> Value {
    json!({
        "name": "thermalprint",
        "title": "ThermalPrint",
        "version": env!("CARGO_PKG_VERSION"),
        "websiteUrl": "https://github.com/arios4k/thermalprint",
    })
}

fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}})
}

fn discover() -> Value {
    json!({
        "supportedVersions": SUPPORTED_VERSIONS,
        "capabilities": capabilities(),
        "instructions": INSTRUCTIONS,
        "ttlMs": 3_600_000,
        "cacheScope": "public",
    })
}

fn error_response(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

// ---------------------------------------------------------------------------------------
// Tools.

fn string(description: &str) -> Value {
    json!({"type": "string", "description": description})
}
fn integer(description: &str, minimum: i64, maximum: i64) -> Value {
    json!({"type": "integer", "description": description, "minimum": minimum, "maximum": maximum})
}
fn boolean(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}

/// Printer and paper choices every printing tool takes.
fn printer_properties() -> Map<String, Value> {
    let mut p = Map::new();
    p.insert("printer".into(), string("Printer name, or a unique part of it, from list_printers. Default: the printer chosen in the app, then the system default."));
    p.insert("media".into(), string("Printer media code from list_printers, or Custom. Default: the media that matches the label size."));
    p.insert(
        "copies".into(),
        integer("Copies of each label. Default 1.", 1, 999),
    );
    p.insert("dpi".into(), json!({"type": "integer", "enum": [203, 300, 600], "description": "Print resolution. Default: the printer's saved value."}));
    p.insert(
        "size".into(),
        string("Label size for PDF and image labels, such as 4x6in or 100x150mm."),
    );
    p.insert("stock".into(), string("Label stock by product number, such as DK-1201 or Avery 5160 (see search_stock). Sheet stock prints designs several per page."));
    p.insert(
        "profile".into(),
        string("A stock profile saved in the app for this printer."),
    );
    p.insert("rotation".into(), json!({"type": "integer", "enum": [0, 90, 180, 270], "description": "PDF and image labels: rotate the label."}));
    p.insert(
        "scale".into(),
        string("PDF and image labels: fit (default), actual, or a percentage such as 85."),
    );
    p.insert(
        "force".into(),
        boolean("Print even when the automatic crop is unsure."),
    );
    p.insert(
        "no_footer".into(),
        boolean("Leave out the footer set in the app."),
    );
    p.insert(
        "dry_run".into(),
        boolean("Check everything and report what would print, but send nothing."),
    );
    p
}

/// Choices for what a file makes: pages and crop for imports; values, data and serial
/// numbers for designs.
fn label_properties() -> Map<String, Value> {
    let mut p = Map::new();
    p.insert(
        "pages".into(),
        string("PDF and ZPL files: pages such as all (default), 2, 1-3 or 1,4."),
    );
    p.insert("crop".into(), string("PDF, image and ZPL files: auto (default), full, or x,y,w,h as fractions of the page, such as 0,0,0.5,1 for the left half."));
    p.insert("straighten".into(), string("PDF, image and ZPL files: level a crooked page before cropping. auto (default with an automatic crop), off (default with full or x,y,w,h), or degrees clockwise such as -3.5 or 90. With x,y,w,h, the fractions are of the straightened page."));
    p.insert("values".into(), json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "Designs: values for ${name} placeholders, such as {\"name\": \"Ana\"}."}));
    p.insert("data".into(), string("Designs: absolute path of a CSV, TSV, Excel or LibreOffice file; one label per row, columns fill placeholders of the same name."));
    p.insert(
        "sheet".into(),
        string("Designs: the worksheet of a workbook. Default: the first."),
    );
    p.insert(
        "rows".into(),
        string("Designs: rows of the data file, such as 1-20. Default: all."),
    );
    p.insert(
        "count".into(),
        integer(
            "Designs: print this many labels, counting ${serial} up.",
            1,
            commands::MAX_LABELS as i64,
        ),
    );
    p.insert("serial_start".into(), json!({"type": "integer", "minimum": 0, "description": "Designs: the first serial number. Default: the number saved in the design."}));
    p.insert(
        "keep_serial".into(),
        boolean("Designs: do not save the next serial number into the design file."),
    );
    p.insert("raw".into(), json!({"type": "string", "enum": ["zpl", "tspl"], "description": "Designs: send ZPL or TSPL printer commands instead of a picture. Only for printer queues set up for raw commands."}));
    p
}

fn object_schema(required: &[&str], properties: Map<String, Value>) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn with(mut base: Map<String, Value>, more: Map<String, Value>) -> Map<String, Value> {
    base.extend(more);
    base
}

fn props(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn annotations(title: &str, read_only: bool, idempotent: bool) -> Value {
    json!({
        "title": title,
        "readOnlyHint": read_only,
        "destructiveHint": false,
        "idempotentHint": idempotent,
        "openWorldHint": false,
    })
}

pub(crate) fn design_object_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "type": {"type": "string", "enum": ["text", "barcode", "qr"]},
            "content": {"type": "string", "description": "The text, or the barcode or QR contents. ${name} makes a placeholder; ${serial} and ${date} are filled when printing."},
            "barcode": {"type": "string", "description": "Barcode type: code128 (default), code39, code93, ean13, ean8, upca, itf, codabar, datamatrix, gs1-128, gs1-datamatrix."},
            "font_pt": {"type": "number", "description": "Text size in points (default 24); text also shrinks to fit."},
            "bold": {"type": "boolean"},
            "align": {"type": "string", "enum": ["left", "center", "right"]},
            "x_mm": {"type": "number"}, "y_mm": {"type": "number"},
            "width_mm": {"type": "number"}, "height_mm": {"type": "number"}
        },
        "required": ["type", "content"],
        "additionalProperties": false,
        "description": "Objects without a position are stacked down the label in order."
    })
}

pub(crate) fn design_properties() -> Map<String, Value> {
    props(&[
        (
            "template",
            string(
                "A built-in template by name or number (see list_templates), or a saved template.",
            ),
        ),
        (
            "stock",
            string("Label stock by product number; sets the size, shape and rotation."),
        ),
        (
            "size",
            string("Label size such as 2x1in or 50x25mm. Default 4x6in."),
        ),
        ("title", string("The label's name.")),
        (
            "objects",
            json!({"type": "array", "items": design_object_schema()}),
        ),
    ])
}

/// Every tool, in a fixed order.
pub fn tools() -> Vec<Value> {
    let job = with(printer_properties(), label_properties());
    vec![
        json!({
            "name": "list_printers",
            "title": "List printers",
            "description": "List the printers on this computer with their media codes and sizes, resolutions, problems, and the settings saved for them in ThermalPrint.",
            "inputSchema": object_schema(&[], Map::new()),
            "annotations": annotations("List printers", true, true),
        }),
        json!({
            "name": "printer_status",
            "title": "Printer status",
            "description": "Show a printer's state and the jobs waiting in its queue.",
            "inputSchema": object_schema(&[], props(&[("printer", string("Printer name. Default: the printer chosen in the app."))])),
            "annotations": annotations("Printer status", true, true),
        }),
        json!({
            "name": "inspect_label",
            "title": "Inspect a label file",
            "description": "Describe a label file. For PDFs, images and ZPL: pages, page size, the automatic crop and whether it needs review, and the recipient's name. For .thermalprint designs: size, objects, ${placeholders} and serial number.",
            "inputSchema": object_schema(&["path"], props(&[("path", string("Absolute path of the label file."))])),
            "annotations": annotations("Inspect a label file", true, true),
        }),
        json!({
            "name": "preview_label",
            "title": "Preview a label",
            "description": "Render the first label a file makes, exactly as it will print, and return it as a picture. Takes the same choices as print_labels. Prints nothing.",
            "inputSchema": object_schema(&["path"], with(props(&[("path", string("Absolute path of the label file."))]), with(label_properties(), props(&[
                ("size", string("Label size for PDF and image labels, such as 4x6in.")),
                ("stock", string("Label stock by product number.")),
                ("dpi", json!({"type": "integer", "enum": [203, 300, 600]})),
                ("rotation", json!({"type": "integer", "enum": [0, 90, 180, 270]})),
                ("scale", string("fit, actual, or a percentage.")),
            ])))),
            "annotations": annotations("Preview a label", true, true),
        }),
        json!({
            "name": "print_labels",
            "title": "Print labels",
            "description": "Print label files on a printer. PDFs, images and ZPL files are cropped to the label and fitted to the media as in ThermalPrint's Import & Convert; .thermalprint designs print as in the Label Designer, with placeholders, data files and serial numbers. Every label is checked before the first one is sent. Uses real labels: preview first or use dry_run when unsure.",
            "inputSchema": object_schema(&["paths"], with(props(&[("paths", json!({"type": "array", "items": {"type": "string"}, "minItems": 1, "description": "Absolute paths of the label files, or https addresses of label files to download and print (such as a shipping label bought through Shippo)."}))]), job.clone())),
            "annotations": annotations("Print labels", false, false),
        }),
        json!({
            "name": "export_labels",
            "title": "Export labels",
            "description": "Save the labels a file makes as PNG, PDF, SVG, ZPL or TSPL; the output's extension chooses. Several labels are saved as name-1.ext, name-2.ext, and so on.",
            "inputSchema": object_schema(&["path", "output"], with(props(&[
                ("path", string("Absolute path of the label file.")),
                ("output", string("Absolute path of the file to write, ending in .png, .pdf, .svg, .zpl or .tspl.")),
            ]), job.clone())),
            "annotations": annotations("Export labels", false, true),
        }),
        json!({
            "name": "search_stock",
            "title": "Search label stock",
            "description": "Find label stock (DYMO, Brother DK, Avery sheets, common thermal sizes) by product number, brand, use or size.",
            "inputSchema": object_schema(&["query"], props(&[("query", string("Product number, brand, use or size, such as dk1201, avery address or 4x6. Empty lists everything."))])),
            "annotations": annotations("Search label stock", true, true),
        }),
        json!({
            "name": "list_templates",
            "title": "List templates",
            "description": "List the built-in label templates and the templates saved in the app.",
            "inputSchema": object_schema(&[], Map::new()),
            "annotations": annotations("List templates", true, true),
        }),
        json!({
            "name": "create_design",
            "title": "Create a label design",
            "description": "Create a .thermalprint label design from a template, stock or size, with optional text, barcode and QR objects. The person can open it in ThermalPrint's Label Designer; print it with print_labels.",
            "inputSchema": object_schema(&["output"], with(props(&[
                ("output", string("Absolute path of the new design, ending in .thermalprint.")),
                ("overwrite", boolean("Replace an existing file.")),
            ]), design_properties())),
            "annotations": annotations("Create a label design", false, true),
        }),
        json!({
            "name": "quick_label",
            "title": "Print a quick label",
            "description": "Make a simple label from text, barcode and QR objects and print it in one step. With dry_run, returns a preview picture instead of printing. Add save_as to keep the design.",
            "inputSchema": object_schema(&["objects"], with(with(design_properties(), props(&[
                ("save_as", string("Absolute path to save the design, ending in .thermalprint."))
            ])), with(printer_properties(), props(&[
                ("values", json!({"type": "object", "additionalProperties": {"type": "string"}})),
                ("count", integer("Print this many labels, counting ${serial} up.", 1, commands::MAX_LABELS as i64)),
                ("serial_start", json!({"type": "integer", "minimum": 0})),
                ("raw", json!({"type": "string", "enum": ["zpl", "tspl"]})),
            ])))),
            "annotations": annotations("Print a quick label", false, false),
        }),
        json!({
            "name": "print_history",
            "title": "Print history",
            "description": "List recent prints, newest first, numbered for reprint.",
            "inputSchema": object_schema(&[], props(&[("limit", integer("How many entries. Default 20.", 1, 500))])),
            "annotations": annotations("Print history", true, true),
        }),
        json!({
            "name": "reprint",
            "title": "Reprint from history",
            "description": "Print a history entry again with the settings it printed with. A label whose file changed since is refused.",
            "inputSchema": object_schema(&["number"], props(&[
                ("number", integer("The entry's number from print_history; 1 is the newest.", 1, 500)),
                ("dry_run", boolean("Check it, but send nothing.")),
            ])),
            "annotations": annotations("Reprint from history", false, false),
        }),
        json!({
            "name": "process_folder",
            "title": "Print a folder of labels",
            "description": "Print every label in a folder once, following ThermalPrint's automatic printing rules: one-page labels whose crop needs no review, never a label already printed automatically, a per-minute limit. Can move printed labels to the folder's Processed subfolder and name them by date and recipient.",
            "inputSchema": object_schema(&["folder"], with(printer_properties(), props(&[
                ("folder", string("Absolute path of the folder.")),
                ("move_printed", boolean("Move printed labels into the Processed subfolder. Default: the app's setting.")),
                ("rename", boolean("Name moved labels <date>_<ship-to name>. Default: the app's setting.")),
                ("pattern", string("Only files whose names match, such as label*.pdf, *.zpl. Default: the app's filter.")),
                ("allow_duplicates", boolean("Print labels that printed automatically before.")),
                ("per_minute", integer("Most labels per minute.", 1, 60)),
            ]))),
            "annotations": annotations("Print a folder of labels", false, false),
        }),
        json!({
            "name": "read_ship_to",
            "title": "Read the recipient",
            "description": "Read the recipient's name from a shipping label (PDF text, ZPL, or OCR for pictures when Tesseract is installed) and the processed file name it would get.",
            "inputSchema": object_schema(&["path"], props(&[("path", string("Absolute path of the label file."))])),
            "annotations": annotations("Read the recipient", true, true),
        }),
        json!({
            "name": "show_settings",
            "title": "Show settings",
            "description": "Show the ThermalPrint settings that printing starts from: chosen printer, media, label size, resolution, folder automation. The tools never change them.",
            "inputSchema": object_schema(&[], Map::new()),
            "annotations": annotations("Show settings", true, true),
        }),
        json!({
            "name": "print_alignment_test",
            "title": "Print an alignment test",
            "description": "Print the alignment test page, to check that labels print centered.",
            "inputSchema": object_schema(&[], props(&[
                ("printer", string("Printer name.")),
                ("media", string("Media code.")),
                ("dry_run", boolean("Check it, but send nothing.")),
            ])),
            "annotations": annotations("Print an alignment test", false, false),
        }),
        json!({
            "name": "edit_design",
            "title": "Edit a label design",
            "description": edit_design_description(),
            "inputSchema": object_schema(&["path", "operations"], props(&[
                ("path", string("The .thermalprint design to change.")),
                ("operations", json!({
                    "type": "array",
                    "description": "Steps to run in order. Each names a tool and its arguments.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "tool": {"type": "string", "enum": crate::ai::tools::definitions().iter().map(|t| t["name"].clone()).collect::<Vec<_>>()},
                            "arguments": {"type": "object", "description": "The tool's arguments; see the tool list in the description of each step tool below."},
                        },
                        "required": ["tool"],
                        "additionalProperties": false,
                    },
                })),
            ])),
            "annotations": annotations("Edit a label design", false, false),
        }),
    ]
}

/// The edit_design description lists every step tool with its arguments, so an AI app
/// can call it without another lookup.
fn edit_design_description() -> String {
    let mut text = String::from(
        "Change a saved .thermalprint design step by step with the same label tools the AI assistant in ThermalPrint's Label Designer uses. Measurements are millimeters from the label's top left corner. The file is saved once, only if every step succeeds. Step tools and their arguments:",
    );
    for tool in crate::ai::tools::definitions() {
        let schema = &tool["inputSchema"];
        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let args: Vec<String> = schema["properties"]
            .as_object()
            .map(|p| {
                p.keys()
                    .map(|k| {
                        if required.contains(&k.as_str()) {
                            k.clone()
                        } else {
                            format!("{k}?")
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        text.push_str(&format!(
            "\n- {}({}): {}",
            tool["name"].as_str().unwrap_or_default(),
            args.join(", "),
            tool["description"].as_str().unwrap_or_default()
        ));
    }
    text.push_str("\nadd_objects objects take type (text, barcode, qr, rectangle, ellipse, line), content, barcode, font_pt, bold, align, x_mm, y_mm, width_mm, height_mm, stroke_mm and filled.");
    text
}

/// Run one of the read-only MCP tools for the Label Designer's AI assistant, with the same
/// code and answers the MCP server gives.
pub fn call_shared(name: &str, args: Map<String, Value>) -> Result<Value> {
    ensure!(
        crate::ai::agent::SHARED_TOOLS.contains(&name),
        "{name} is not available to the assistant"
    );
    Ok(run_tool(name, args)?.value)
}

/// A label file to print: a path, or an https address (such as a shipping label bought
/// through a connected service), which is downloaded first.
fn label_path(path: &str) -> Result<PathBuf> {
    if path.trim().starts_with("https://") {
        return crate::ai::received::download_label(path);
    }
    Ok(expand(path))
}

/// `~` and `~/…` mean the home folder; other paths are used as given.
fn expand(path: &str) -> PathBuf {
    let trimmed = path.trim();
    if (trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\"))
        && let Some(home) = directories::BaseDirs::new().map(|d| d.home_dir().to_owned())
    {
        return home.join(trimmed[1..].trim_start_matches(['/', '\\']));
    }
    PathBuf::from(trimmed)
}

/// Take a key out of the arguments.
fn take(args: &mut Map<String, Value>, key: &str) -> Option<Value> {
    args.remove(key).filter(|v| !v.is_null())
}
fn take_string(args: &mut Map<String, Value>, key: &str) -> Result<Option<String>> {
    match take(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => bail!("{key} must be a string (got {other})"),
    }
}
fn require_path(args: &mut Map<String, Value>, key: &str) -> Result<PathBuf> {
    take_string(args, key)?
        .filter(|s| !s.trim().is_empty())
        .map(|s| expand(&s))
        .ok_or_else(|| anyhow!("{key} is required"))
}

/// The remaining arguments as print options. Placeholder values may come as numbers.
fn job_options(mut args: Map<String, Value>) -> Result<JobOptions> {
    if let Some(Value::Object(values)) = args.get_mut("values") {
        for value in values.values_mut() {
            if !value.is_string() {
                let text = if value.is_null() {
                    String::new()
                } else {
                    value.to_string()
                };
                *value = Value::String(text);
            }
        }
    }
    if let Some(Value::String(data)) = args.get("data") {
        let expanded = expand(data);
        args.insert("data".into(), json!(expanded));
    }
    if let Some(Value::Number(n)) = args.get("scale").cloned() {
        args.insert("scale".into(), json!(n.to_string()));
    }
    serde_json::from_value(Value::Object(args)).map_err(|e| anyhow!("Invalid arguments: {e}"))
}

fn call_tool(params: &Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_owned()))?;
    if !tools().iter().any(|t| t["name"] == name) {
        return Err((-32602, format!("Unknown tool: {name}")));
    }
    let args = match params.get("arguments") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(args)) => args.clone(),
        Some(_) => return Err((-32602, "Tool arguments must be an object".to_owned())),
    };
    let outcome = std::panic::catch_unwind(|| run_tool(name, args)).unwrap_or_else(|_| {
        Err(anyhow!(
            "ThermalPrint stopped unexpectedly while running {name}"
        ))
    });
    Ok(match outcome {
        Ok(ToolOutput { value, image }) => {
            let mut content = Vec::new();
            if let Some(png) = image {
                content.push(json!({"type": "image", "data": png, "mimeType": "image/png"}));
            }
            content.push(json!({"type": "text", "text": serde_json::to_string_pretty(&value).unwrap_or_default()}));
            json!({"content": content, "structuredContent": value, "isError": false})
        }
        Err(error) => json!({
            "content": [{"type": "text", "text": format!("{error:#}")}],
            "isError": true,
        }),
    })
}

struct ToolOutput {
    value: Value,
    image: Option<String>,
}
impl From<Value> for ToolOutput {
    fn from(value: Value) -> Self {
        ToolOutput { value, image: None }
    }
}

/// Size of preview pictures sent to the AI app, in pixels along the longer side.
const PREVIEW_PIXELS: u32 = 1000;

fn split_image(mut value: Value) -> ToolOutput {
    let image = value
        .as_object_mut()
        .and_then(|o| o.remove("png_base64"))
        .and_then(|v| v.as_str().map(str::to_owned));
    ToolOutput { value, image }
}

fn run_tool(name: &str, mut args: Map<String, Value>) -> Result<ToolOutput> {
    let no_more = |args: &Map<String, Value>| -> Result<()> {
        match args.keys().next() {
            Some(key) => bail!("{name} does not take {key}"),
            None => Ok(()),
        }
    };
    Ok(match name {
        "list_printers" => {
            no_more(&args)?;
            commands::printers()?.into()
        }
        "printer_status" => {
            let printer = take_string(&mut args, "printer")?;
            no_more(&args)?;
            commands::status(printer.as_deref())?.into()
        }
        "inspect_label" => {
            let path = require_path(&mut args, "path")?;
            no_more(&args)?;
            commands::inspect(&path)?.into()
        }
        "preview_label" => {
            let path = require_path(&mut args, "path")?;
            let mut options = job_options(args)?;
            options.count = None;
            if options.data.is_some() && options.rows.is_none() {
                options.rows = Some("1".into());
            }
            if options.pages.is_none() {
                options.pages = Some("1".into());
            }
            split_image(commands::preview(&path, &options, PREVIEW_PIXELS)?)
        }
        "print_labels" => {
            let paths = match take(&mut args, "paths") {
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(label_path)
                            .ok_or_else(|| anyhow!("paths must be strings"))?
                    })
                    .collect::<Result<Vec<_>>>()?,
                Some(Value::String(one)) => vec![label_path(&one)?],
                _ => bail!("paths is required: a list of label files"),
            };
            commands::print(&paths, &job_options(args)?)?.into()
        }
        "export_labels" => {
            let path = require_path(&mut args, "path")?;
            let output = require_path(&mut args, "output")?;
            commands::export(&path, &output, &job_options(args)?)?.into()
        }
        "search_stock" => {
            let query = take_string(&mut args, "query")?.unwrap_or_default();
            no_more(&args)?;
            commands::stock_search(&query).into()
        }
        "list_templates" => {
            no_more(&args)?;
            commands::templates().into()
        }
        "create_design" => {
            let output = require_path(&mut args, "output")?;
            let spec: NewDesign = serde_json::from_value(Value::Object(args))
                .map_err(|e| anyhow!("Invalid arguments: {e}"))?;
            commands::new_design(&output, &spec)?.into()
        }
        "quick_label" => {
            let mut design = Map::new();
            for key in ["template", "stock", "size", "title", "objects"] {
                if let Some(value) = take(&mut args, key) {
                    design.insert(key.into(), value);
                }
            }
            let save_as = take_string(&mut args, "save_as")?.map(|s| expand(&s));
            let mut spec: NewDesign = serde_json::from_value(Value::Object(design.clone()))
                .map_err(|e| anyhow!("Invalid arguments: {e}"))?;
            spec.title.get_or_insert_with(|| "Quick label".into());
            if save_as.is_some() {
                spec.overwrite = false;
            }
            let temporary_design = save_as.is_none();
            let dir = tempfile::tempdir()?;
            let path = save_as.unwrap_or_else(|| dir.path().join("quick.thermalprint"));
            commands::new_design(&path, &spec)?;
            let mut options = job_options(args)?;
            options.temporary_design = temporary_design;
            // The stock sized the design; only sheet stock still matters when printing.
            if let Some(stock) = design.get("stock").and_then(Value::as_str)
                && commands::find_stock(stock)?.sheet_spec().is_some()
            {
                options.stock = Some(stock.to_owned());
            }
            let image = if options.dry_run {
                split_image(commands::preview(&path, &options, PREVIEW_PIXELS)?).image
            } else {
                None
            };
            ToolOutput {
                value: commands::print(&[path], &options)?,
                image,
            }
        }
        "print_history" => {
            let limit = take(&mut args, "limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(20) as usize;
            no_more(&args)?;
            commands::history(limit).into()
        }
        "reprint" => {
            let number = take(&mut args, "number")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| anyhow!("number is required"))? as usize;
            let dry_run = take(&mut args, "dry_run")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            no_more(&args)?;
            commands::reprint(number, dry_run)?.into()
        }
        "process_folder" => {
            let folder = require_path(&mut args, "folder")?;
            let flag = |args: &mut Map<String, Value>, key: &str| {
                take(args, key).and_then(|v| v.as_bool())
            };
            let move_printed = flag(&mut args, "move_printed");
            let rename = flag(&mut args, "rename");
            let allow_duplicates = flag(&mut args, "allow_duplicates").unwrap_or(false);
            let pattern = take_string(&mut args, "pattern")?;
            let per_minute = take(&mut args, "per_minute")
                .and_then(|v| v.as_u64())
                .map(|n| n.clamp(1, 60) as u8);
            let options = FolderOptions {
                job: job_options(args)?,
                move_printed,
                rename,
                pattern,
                allow_duplicates,
                watch: false,
                include_existing: true,
                per_minute,
            };
            commands::process_folder(&folder, &options, |_| {}, &|| true)?.into()
        }
        "read_ship_to" => {
            let path = require_path(&mut args, "path")?;
            no_more(&args)?;
            commands::ship_to(&path)?.into()
        }
        "show_settings" => {
            no_more(&args)?;
            commands::show_settings()?.into()
        }
        "print_alignment_test" => commands::alignment_test(&job_options(args)?)?.into(),
        "edit_design" => {
            let path = require_path(&mut args, "path")?;
            let operations = match take(&mut args, "operations") {
                Some(Value::Array(items)) => items,
                _ => bail!("operations is required: a list of steps"),
            };
            no_more(&args)?;
            crate::ai::tools::edit_file(&path, &operations, crate::settings::Settings::load().dpi)?
                .into()
        }
        other => bail!("Unknown tool: {other}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(server: &mut Server, message: Value) -> Value {
        let answers = server.handle_line(&message.to_string());
        assert_eq!(answers.len(), 1, "{message}");
        answers.into_iter().next().unwrap()
    }

    #[test]
    fn older_clients_initialize_and_list_tools() {
        let mut server = Server::default();
        let answer = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        );
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answer["result"]["serverInfo"]["name"], "thermalprint");
        assert!(
            server
                .handle_line(
                    &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string()
                )
                .is_empty()
        );
        let unknown = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}),
        );
        assert_eq!(unknown["result"]["protocolVersion"], INITIALIZE_FALLBACK);
        let list = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        );
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 15);
        for tool in tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
            assert!(tool["description"].as_str().unwrap().len() > 20);
        }
        assert_eq!(
            ask(
                &mut server,
                json!({"jsonrpc": "2.0", "id": 4, "method": "ping"})
            )["result"]["resultType"],
            "complete"
        );
    }

    #[test]
    fn stateless_clients_discover_and_unknown_versions_are_refused() {
        let mut server = Server::default();
        let meta = |v: &str| json!({"_meta": {VERSION_META: v, "io.modelcontextprotocol/clientCapabilities": {}}});
        let found = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": "a", "method": "server/discover", "params": meta("2026-07-28")}),
        );
        assert_eq!(found["result"]["supportedVersions"][0], "2026-07-28");
        assert!(found["result"]["ttlMs"].is_number());
        let refused = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": "b", "method": "tools/list", "params": meta("1900-01-01")}),
        );
        assert_eq!(refused["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(refused["error"]["data"]["requested"], "1900-01-01");
        let missing = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 9, "method": "nope"}),
        );
        assert_eq!(missing["error"]["code"], -32601);
        let broken = server.handle_line("{not json");
        assert_eq!(broken[0]["error"]["code"], -32700);
    }

    #[test]
    fn tools_report_problems_as_tool_errors() {
        let mut server = Server::default();
        let answer = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "inspect_label", "arguments": {"path": "/no/such/label.pdf"}}}),
        );
        assert_eq!(answer["result"]["isError"], true);
        assert!(
            answer["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("not a file")
        );
        let unknown = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "launch_rockets"}}),
        );
        assert_eq!(unknown["error"]["code"], -32602);
        let extra = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "search_stock", "arguments": {"query": "dk1201", "colour": "red"}}}),
        );
        assert_eq!(extra["result"]["isError"], true);
    }

    #[test]
    fn designs_are_created_previewed_and_inspected_through_tools() {
        let dir = tempfile::tempdir().unwrap();
        let design = dir.path().join("box.thermalprint");
        let mut server = Server::default();
        let created = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "create_design", "arguments": {
                "output": design, "size": "2x1in", "title": "Box",
                "objects": [{"type": "text", "content": "Box ${number}"}, {"type": "barcode", "content": "BOX-${number}"}]
            }}}),
        );
        assert_eq!(created["result"]["isError"], false, "{created}");
        assert_eq!(
            created["result"]["structuredContent"]["variables"][0],
            "number"
        );
        let shown = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "preview_label", "arguments": {
                "path": design, "values": {"number": 7}
            }}}),
        );
        assert_eq!(shown["result"]["isError"], false, "{shown}");
        assert_eq!(shown["result"]["content"][0]["type"], "image");
        assert_eq!(shown["result"]["content"][0]["mimeType"], "image/png");
        let stock = ask(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "search_stock", "arguments": {"query": "dk1201"}}}),
        );
        assert!(
            stock["result"]["structuredContent"]["matches"]
                .as_u64()
                .unwrap()
                >= 1
        );
    }

    #[test]
    fn the_server_answers_line_by_line_until_input_ends() {
        let input = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}}).to_string(),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
            String::new(),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(),
        ]
        .join("\n");
        let mut output = Vec::new();
        serve(std::io::Cursor::new(input), &mut output, false).unwrap();
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["id"], 2);
    }

    #[test]
    fn home_paths_expand() {
        let home = directories::BaseDirs::new().unwrap().home_dir().to_owned();
        assert_eq!(expand("~/labels/a.pdf"), home.join("labels/a.pdf"));
        assert_eq!(expand("/tmp/a.pdf"), PathBuf::from("/tmp/a.pdf"));
    }
}
