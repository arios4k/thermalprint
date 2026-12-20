//! Tools that read and change a label design: the AI assistant in the Label Designer calls
//! them on the open label, and the MCP server's `edit_design` tool runs the same ones on a
//! saved `.thermalprint` file, so the two can never work differently. Coordinates are
//! millimeters from the top left corner of the label.
use crate::commands::{self, NewDesign, NewObject};
use crate::design::{
    self, AlignTo, Alignment, Axis, BarcodeKind, DesignObject, Element, LabelDocument, LabelShape,
    ShapeKind, TextAlign,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Map, Value, json};
use std::path::Path;

/// What a tool did: its answer for the AI, and for tools that change the label, one short
/// line for the person describing the change.
pub struct Outcome {
    pub value: Value,
    pub change: Option<String>,
}

fn string(description: &str) -> Value {
    json!({"type": "string", "description": description})
}
fn number(description: &str) -> Value {
    json!({"type": "number", "description": description})
}
fn boolean(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}
fn ids(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": description})
}
fn schema(required: &[&str], properties: Value) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// The object schema `create_design` uses, with shapes added for the open label.
fn object_schema() -> Value {
    let mut object = crate::mcp::design_object_schema();
    object["properties"]["type"] = json!({"type": "string", "enum": ["text", "barcode", "qr", "rectangle", "ellipse", "line"]});
    object["properties"]["content"] = string(
        "The text, or the barcode or QR contents. ${name} makes a placeholder; ${serial} and ${date} are filled when printing. Shapes take no content.",
    );
    object["properties"]["stroke_mm"] = number("Shapes: line width in millimeters (default 0.5).");
    object["properties"]["filled"] = boolean("Rectangles and ellipses: fill them black.");
    object["required"] = json!(["type"]);
    object
}

/// Every tool, in a fixed order, described the way MCP describes tools.
pub fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "get_label",
            "description": "Read the label: its size, shape and every object with its id, type, content, position and size in millimeters. Call this before changing objects you have not seen.",
            "inputSchema": schema(&[], json!({})),
        }),
        json!({
            "name": "set_label",
            "description": "Change the label itself: its name, size (such as 2x1in or 50x25mm), label stock by product number, round or rectangular shape, or rotated printing. Objects keep their positions.",
            "inputSchema": schema(&[], json!({
                "title": string("The label's name."),
                "size": string("Label size such as 2x1in, 4x6in or 50x25mm."),
                "stock": string("Label stock by product number, such as DK-1201 or Avery 5160; sets the size, shape and rotation."),
                "shape": {"type": "string", "enum": ["rectangle", "circle"]},
                "rotated_printing": boolean("Design the label on its side and turn it 90° when it prints."),
            })),
        }),
        json!({
            "name": "start_from_template",
            "description": "Replace the whole label with a new design from a built-in template (see list_templates), a label stock or a size, with optional objects. Use this only when the person asks for a new label; use add_objects to add to the current one.",
            "inputSchema": schema(&[], Value::Object(crate::mcp::design_properties())),
        }),
        json!({
            "name": "add_objects",
            "description": "Add text, barcodes, QR codes and shapes to the label. Give x_mm, y_mm, width_mm and height_mm to place each one; objects without a position are stacked down the label.",
            "inputSchema": schema(&["objects"], json!({
                "objects": {"type": "array", "items": object_schema()},
            })),
        }),
        json!({
            "name": "add_image",
            "description": "Put a picture on the label from its https address, such as a PNG or JPG exported from Canva or another connected service. ThermalPrint downloads it and makes it black and white for the printer. Without a position and size it fills the label inside the margins, keeping its shape; with only a width or a height, the other follows the picture's shape.",
            "inputSchema": schema(&["url"], json!({
                "url": string("The picture's https address (PNG, JPG, WebP, BMP or TIFF)."),
                "x_mm": number("Left edge."), "y_mm": number("Top edge."),
                "width_mm": number("Width."), "height_mm": number("Height."),
                "style": {"type": "string", "enum": ["dither", "threshold", "original"], "description": "dither (default) keeps shading as fine dots, for photos and colorful designs; threshold makes crisp black and white, for logos and text; original leaves it to the printer."},
            })),
        }),
        json!({
            "name": "update_object",
            "description": "Change one object: its content, barcode type, text size and style, position, size or rotation. Only the fields given change.",
            "inputSchema": schema(&["id"], json!({
                "id": {"type": "integer", "description": "The object's id from get_label."},
                "content": string("New text, or new barcode or QR contents."),
                "barcode": string("Barcode type: code128, code39, code93, ean13, ean8, upca, itf, codabar, datamatrix, gs1-128, gs1-datamatrix."),
                "show_text": boolean("Barcodes: print the readable text."),
                "font_pt": number("Text size in points."),
                "bold": boolean("Bold text."),
                "italic": boolean("Italic text."),
                "align": {"type": "string", "enum": ["left", "center", "right"]},
                "fit": boolean("Text: shrink the text until it fits its box."),
                "x_mm": number("Left edge."), "y_mm": number("Top edge."),
                "width_mm": number("Width."), "height_mm": number("Height."),
                "rotation": number("Clockwise rotation in degrees."),
                "stroke_mm": number("Shapes: line width."),
                "filled": boolean("Rectangles and ellipses: fill them black."),
            })),
        }),
        json!({
            "name": "delete_objects",
            "description": "Remove objects from the label.",
            "inputSchema": schema(&["ids"], json!({"ids": ids("The ids of the objects to remove.")})),
        }),
        json!({
            "name": "move_objects",
            "description": "Move objects by a distance in millimeters: positive dx_mm moves right, positive dy_mm moves down.",
            "inputSchema": schema(&["ids"], json!({
                "ids": ids("The objects to move."),
                "dx_mm": number("Distance to the right."),
                "dy_mm": number("Distance down."),
            })),
        }),
        json!({
            "name": "align_objects",
            "description": "Line objects up: to the label's edges or center, or (with two or more objects) to each other. center-horizontally moves objects left or right onto a vertical center line; center-vertically moves them up or down onto a horizontal center line.",
            "inputSchema": schema(&["ids", "alignment"], json!({
                "ids": ids("The objects to align."),
                "alignment": {"type": "string", "enum": ["left", "center-horizontally", "right", "top", "center-vertically", "bottom"]},
                "to": {"type": "string", "enum": ["label", "objects"], "description": "Align to the label (default) or to the objects' combined outline."},
            })),
        }),
        json!({
            "name": "distribute_objects",
            "description": "Space three or more objects evenly, across (horizontal) or down (vertical). The outermost two stay put.",
            "inputSchema": schema(&["ids", "axis"], json!({
                "ids": ids("The objects to space out."),
                "axis": {"type": "string", "enum": ["horizontal", "vertical"]},
            })),
        }),
        json!({
            "name": "check_barcodes",
            "description": "Check every barcode and QR code on the label for valid content, size, clear space, overlap and clipping.",
            "inputSchema": schema(&[], json!({})),
        }),
    ]
}

/// Whether a tool changes the label.
pub fn is_editing(name: &str) -> bool {
    !matches!(name, "get_label" | "check_barcodes")
}

pub fn is_known(name: &str) -> bool {
    definitions().iter().any(|t| t["name"] == name)
}

fn kind_name(object: &DesignObject) -> &'static str {
    match &object.element {
        Element::Text { .. } => "text",
        Element::Barcode { .. } => "barcode",
        Element::Qr { .. } => "qr",
        Element::Image { .. } => "image",
        Element::Shape { kind, .. } => match kind {
            ShapeKind::Rectangle => "rectangle",
            ShapeKind::Ellipse => "ellipse",
            ShapeKind::Line => "line",
            ShapeKind::DividerHorizontal => "divider-horizontal",
            ShapeKind::DividerVertical => "divider-vertical",
        },
    }
}

fn barcode_name(kind: BarcodeKind) -> &'static str {
    match kind {
        BarcodeKind::Code128 => "code128",
        BarcodeKind::Code39 => "code39",
        BarcodeKind::Code93 => "code93",
        BarcodeKind::Ean13 => "ean13",
        BarcodeKind::Ean8 => "ean8",
        BarcodeKind::UpcA => "upca",
        BarcodeKind::Itf => "itf",
        BarcodeKind::Codabar => "codabar",
        BarcodeKind::DataMatrix => "datamatrix",
        BarcodeKind::Gs1128 => "gs1-128",
        BarcodeKind::Gs1DataMatrix => "gs1-datamatrix",
    }
}

fn round(value: f32) -> f64 {
    (value as f64 * 10.).round() / 10.
}

/// The label as the AI reads it.
pub fn describe(doc: &LabelDocument) -> Value {
    let objects: Vec<Value> = doc
        .objects
        .iter()
        .map(|o| {
            let mut entry = json!({
                "id": o.id,
                "type": kind_name(o),
                "x_mm": round(o.x_mm), "y_mm": round(o.y_mm),
                "width_mm": round(o.width_mm), "height_mm": round(o.height_mm),
            });
            if o.rotation != 0. {
                entry["rotation"] = json!(o.rotation);
            }
            if o.locked {
                entry["locked"] = json!(true);
            }
            match &o.element {
                Element::Text {
                    text,
                    font_pt,
                    bold,
                    align,
                } => {
                    entry["content"] = json!(text);
                    entry["font_pt"] = json!(round(*font_pt));
                    entry["bold"] = json!(bold);
                    entry["align"] = json!(match align {
                        TextAlign::Left => "left",
                        TextAlign::Center => "center",
                        TextAlign::Right => "right",
                    });
                }
                Element::Barcode {
                    kind,
                    data,
                    show_text,
                } => {
                    entry["content"] = json!(data);
                    entry["barcode"] = json!(barcode_name(*kind));
                    entry["show_text"] = json!(show_text);
                }
                Element::Qr { data } => entry["content"] = json!(data),
                Element::Shape {
                    stroke_mm, filled, ..
                } => {
                    entry["stroke_mm"] = json!(round(*stroke_mm));
                    entry["filled"] = json!(filled);
                }
                Element::Image { .. } => {}
            }
            entry
        })
        .collect();
    json!({
        "title": doc.title,
        "width_mm": round(doc.width_mm),
        "height_mm": round(doc.effective_height_mm()),
        "shape": if doc.shape == LabelShape::Circle { "circle" } else { "rectangle" },
        "rotated_printing": doc.rotated_printing,
        "objects": objects,
    })
}

fn take(args: &mut Map<String, Value>, key: &str) -> Option<Value> {
    args.remove(key).filter(|v| !v.is_null())
}
fn take_f32(args: &mut Map<String, Value>, key: &str) -> Result<Option<f32>> {
    match take(args, key) {
        None => Ok(None),
        Some(v) => {
            let n = v
                .as_f64()
                .ok_or_else(|| anyhow!("{key} must be a number"))? as f32;
            ensure!(n.is_finite(), "{key} must be a number");
            Ok(Some(n))
        }
    }
}
fn take_bool(args: &mut Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match take(args, key) {
        None => Ok(None),
        Some(v) => Ok(Some(
            v.as_bool()
                .ok_or_else(|| anyhow!("{key} must be true or false"))?,
        )),
    }
}
fn take_string(args: &mut Map<String, Value>, key: &str) -> Result<Option<String>> {
    match take(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => bail!("{key} must be text"),
    }
}
fn take_ids(args: &mut Map<String, Value>) -> Result<Vec<u64>> {
    let list = match take(args, "ids") {
        Some(Value::Array(items)) => items,
        Some(one @ Value::Number(_)) => vec![one],
        _ => bail!("ids is required: a list of object ids"),
    };
    list.iter()
        .map(|v| {
            v.as_u64()
                .ok_or_else(|| anyhow!("ids must be whole numbers"))
        })
        .collect()
}
fn no_more(name: &str, args: &Map<String, Value>) -> Result<()> {
    match args.keys().next() {
        Some(key) => bail!("{name} does not take {key}"),
        None => Ok(()),
    }
}

/// Objects that exist and are not locked; locked objects are left for the person.
fn editable(doc: &LabelDocument, ids: &[u64]) -> Result<Vec<u64>> {
    ensure!(!ids.is_empty(), "Name at least one object id");
    for id in ids {
        let object = doc
            .objects
            .iter()
            .find(|o| o.id == *id)
            .ok_or_else(|| anyhow!("There is no object {id}. Call get_label for the ids"))?;
        ensure!(
            !object.locked,
            "Object {id} is locked. Ask the person to unlock it in the Label Designer first"
        );
    }
    Ok(ids.to_vec())
}

fn name_list(doc: &LabelDocument, ids: &[u64]) -> String {
    let names: Vec<String> = doc
        .objects
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| doc.object_name(o))
        .collect();
    names.join(", ")
}

fn add_shapes(
    doc: &mut LabelDocument,
    shapes: Vec<(ShapeKind, Map<String, Value>)>,
) -> Result<Vec<u64>> {
    let mut added = Vec::new();
    for (kind, mut object) in shapes {
        let stroke = take_f32(&mut object, "stroke_mm")?
            .unwrap_or(0.5)
            .clamp(0.1, 10.);
        let filled = take_bool(&mut object, "filled")?.unwrap_or(false);
        let margin = (doc.width_mm.min(doc.height_mm) * 0.06).clamp(1.5, 5.);
        let width = take_f32(&mut object, "width_mm")?.unwrap_or(doc.width_mm - 2. * margin);
        let default_height = if kind == ShapeKind::Line {
            1.
        } else {
            doc.height_mm - 2. * margin
        };
        let height = take_f32(&mut object, "height_mm")?.unwrap_or(default_height);
        let x = take_f32(&mut object, "x_mm")?.unwrap_or((doc.width_mm - width) / 2.);
        let y = take_f32(&mut object, "y_mm")?.unwrap_or((doc.height_mm - height) / 2.);
        take(&mut object, "type");
        take(&mut object, "content");
        no_more("A shape", &object)?;
        ensure!(
            width > 0. && height > 0.,
            "Shapes need a width and height above 0"
        );
        added.push(doc.add(
            Element::Shape {
                kind,
                stroke_mm: stroke,
                filled,
            },
            x,
            y,
            width,
            height,
        ));
    }
    Ok(added)
}

fn alignment(name: &str) -> Result<Alignment> {
    let squashed: String = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    Ok(match squashed.as_str() {
        "left" => Alignment::Left,
        "right" => Alignment::Right,
        "top" => Alignment::Top,
        "bottom" => Alignment::Bottom,
        "centerhorizontally" | "center" | "centre" | "horizontalcenter" => {
            Alignment::CenterHorizontally
        }
        "centervertically" | "middle" | "verticalcenter" => Alignment::CenterVertically,
        other => bail!("Unknown alignment \"{other}\""),
    })
}

/// Run one tool on a label. A change that leaves the label invalid is undone and reported
/// as an error, so the label is never left half changed.
pub fn apply(
    doc: &mut LabelDocument,
    name: &str,
    args: Map<String, Value>,
    dpi: u32,
) -> Result<Outcome> {
    let before = doc.clone();
    let result = run(doc, name, args, dpi).and_then(|outcome| {
        doc.validate()?;
        Ok(outcome)
    });
    if result.is_err() {
        *doc = before;
    }
    result
}

fn run(
    doc: &mut LabelDocument,
    name: &str,
    mut args: Map<String, Value>,
    dpi: u32,
) -> Result<Outcome> {
    let change = |text: String, value: Value| {
        Ok(Outcome {
            value,
            change: Some(text),
        })
    };
    match name {
        "get_label" => {
            no_more(name, &args)?;
            Ok(Outcome {
                value: describe(doc),
                change: None,
            })
        }
        "check_barcodes" => {
            no_more(name, &args)?;
            let value = match crate::design_render::check_codes(doc, dpi) {
                Ok(message) => json!({"ok": true, "message": message}),
                Err(error) => json!({"ok": false, "message": format!("{error:#}")}),
            };
            Ok(Outcome {
                value,
                change: None,
            })
        }
        "set_label" => {
            let mut done = Vec::new();
            if let Some(stock) = take_string(&mut args, "stock")? {
                let spec = NewDesign {
                    stock: Some(stock.clone()),
                    ..Default::default()
                };
                let sized = commands::build_design(&spec)?;
                doc.set_rotated_printing(false);
                doc.width_mm = sized.width_mm;
                doc.height_mm = sized.height_mm;
                doc.rotated_printing = sized.rotated_printing;
                doc.auto_length = sized.auto_length;
                doc.set_shape(sized.shape);
                done.push(format!("stock {stock}"));
            }
            if let Some(size) = take_string(&mut args, "size")? {
                (doc.width_mm, doc.height_mm) = commands::parse_size(&size)?;
                done.push(format!("size {size}"));
            }
            if let Some(shape) = take_string(&mut args, "shape")? {
                doc.set_shape(match shape.to_ascii_lowercase().as_str() {
                    "circle" | "round" => LabelShape::Circle,
                    "rectangle" => LabelShape::Rectangle,
                    other => bail!("shape is rectangle or circle (got \"{other}\")"),
                });
                done.push(format!("shape {shape}"));
            }
            if let Some(rotated) = take_bool(&mut args, "rotated_printing")? {
                doc.set_rotated_printing(rotated);
                done.push(
                    if rotated {
                        "rotated printing on"
                    } else {
                        "rotated printing off"
                    }
                    .into(),
                );
            }
            if let Some(title) = take_string(&mut args, "title")? {
                doc.title = title.trim().chars().take(100).collect();
                done.push(format!("name \"{}\"", doc.title));
            }
            no_more(name, &args)?;
            ensure!(
                !done.is_empty(),
                "Give at least one of title, size, stock, shape or rotated_printing"
            );
            change(
                crate::i18n::tr("Changed the label settings").to_owned(),
                describe(doc),
            )
        }
        "start_from_template" => {
            let spec: NewDesign = serde_json::from_value(Value::Object(args))
                .map_err(|e| anyhow!("Invalid arguments: {e}"))?;
            *doc = commands::build_design(&spec)?;
            change(
                crate::i18n::trf!(
                    "Started a new label: {name} ({size})",
                    name = doc.title,
                    size = format!("{:.0} × {:.0} mm", doc.width_mm, doc.height_mm)
                ),
                describe(doc),
            )
        }
        "add_objects" => {
            let objects = match take(&mut args, "objects") {
                Some(Value::Array(items)) => items,
                Some(one @ Value::Object(_)) => vec![one],
                _ => bail!("objects is required: a list of objects"),
            };
            no_more(name, &args)?;
            ensure!(!objects.is_empty(), "objects is empty");
            ensure!(objects.len() <= 200, "Add at most 200 objects at a time");
            let mut codes = Vec::new();
            let mut shapes = Vec::new();
            for object in objects {
                let Value::Object(map) = object else {
                    bail!("Each object must be an object with a type");
                };
                let kind = map
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match kind.as_str() {
                    "rectangle" => shapes.push((ShapeKind::Rectangle, map)),
                    "ellipse" | "circle" => shapes.push((ShapeKind::Ellipse, map)),
                    "line" => shapes.push((ShapeKind::Line, map)),
                    _ => codes.push(
                        serde_json::from_value::<NewObject>(Value::Object(map))
                            .map_err(|e| anyhow!("Invalid object: {e}"))?,
                    ),
                }
            }
            let mut added = commands::place_objects(doc, &codes)?;
            added.extend(add_shapes(doc, shapes)?);
            let names = name_list(doc, &added);
            change(
                crate::i18n::trf!("Added {names}", names = names),
                json!({"added_ids": added, "label": describe(doc)}),
            )
        }
        "add_image" => {
            let bytes = match take_string(&mut args, "data_base64")? {
                Some(data) => {
                    use base64::Engine;
                    base64::engine::general_purpose::STANDARD
                        .decode(data.trim())
                        .context("The picture data is not valid")?
                }
                None => {
                    let url = take_string(&mut args, "url")?
                        .ok_or_else(|| anyhow!("url is required: the picture's https address"))?;
                    download_image(&url)?
                }
            };
            args.remove("url");
            let x = take_f32(&mut args, "x_mm")?;
            let y = take_f32(&mut args, "y_mm")?;
            let width = take_f32(&mut args, "width_mm")?;
            let height = take_f32(&mut args, "height_mm")?;
            let style = take_string(&mut args, "style")?;
            no_more(name, &args)?;
            let mode = match style.as_deref() {
                None | Some("dither") => design::ImageMode::Dither,
                Some("threshold") => design::ImageMode::Threshold,
                Some("original") => design::ImageMode::Original,
                Some(other) => bail!("style is dither, threshold or original, not {other}"),
            };
            let (png, pixels) = label_picture(&bytes)?;
            let label_height = doc.effective_height_mm();
            let (width, height) = picture_size(pixels, (doc.width_mm, label_height), width, height);
            let x = x.unwrap_or((doc.width_mm - width) / 2.);
            let y = y.unwrap_or((label_height - height) / 2.);
            let id = {
                use base64::Engine;
                doc.add(
                    Element::Image {
                        data_base64: base64::engine::general_purpose::STANDARD.encode(png),
                    },
                    x,
                    y,
                    width,
                    height,
                )
            };
            if let Some(object) = doc.objects.iter_mut().find(|o| o.id == id) {
                object.options.image_mode = mode;
            }
            change(
                crate::i18n::tr("Added a picture").to_owned(),
                json!({"added_ids": [id], "label": describe(doc)}),
            )
        }
        "update_object" => {
            let id = take(&mut args, "id")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| anyhow!("id is required"))?;
            editable(doc, &[id])?;
            let content = take_string(&mut args, "content")?;
            let barcode = take_string(&mut args, "barcode")?;
            let show_text = take_bool(&mut args, "show_text")?;
            let font_pt = take_f32(&mut args, "font_pt")?;
            let bold = take_bool(&mut args, "bold")?;
            let italic = take_bool(&mut args, "italic")?;
            let align = take_string(&mut args, "align")?;
            let fit = take_bool(&mut args, "fit")?;
            let x = take_f32(&mut args, "x_mm")?;
            let y = take_f32(&mut args, "y_mm")?;
            let width = take_f32(&mut args, "width_mm")?;
            let height = take_f32(&mut args, "height_mm")?;
            let rotation = take_f32(&mut args, "rotation")?;
            let stroke = take_f32(&mut args, "stroke_mm")?;
            let filled = take_bool(&mut args, "filled")?;
            no_more(name, &args)?;
            let new_kind = barcode
                .as_deref()
                .map(|b| commands::barcode_kind(Some(b)))
                .transpose()?;
            let object = doc
                .objects
                .iter_mut()
                .find(|o| o.id == id)
                .context("No such object")?;
            let before = doc_name_of(object);
            match &mut object.element {
                Element::Text {
                    text,
                    font_pt: size,
                    bold: b,
                    align: a,
                } => {
                    if let Some(c) = content {
                        *text = c;
                    }
                    if let Some(f) = font_pt {
                        *size = f.clamp(4., 200.);
                    }
                    if let Some(v) = bold {
                        *b = v;
                    }
                    if let Some(v) = align {
                        *a = match v.to_ascii_lowercase().as_str() {
                            "left" => TextAlign::Left,
                            "right" => TextAlign::Right,
                            "center" | "centre" => TextAlign::Center,
                            other => bail!("align is left, center or right (got \"{other}\")"),
                        };
                    }
                    if let Some(v) = italic {
                        object.options.italic = v;
                    }
                    if let Some(v) = fit {
                        object.options.fit = v;
                    }
                }
                Element::Barcode {
                    kind,
                    data,
                    show_text: shown,
                } => {
                    if let Some(c) = content {
                        *data = c;
                    }
                    if let Some(k) = new_kind {
                        *kind = k;
                    }
                    if let Some(v) = show_text {
                        *shown = v;
                    }
                }
                Element::Qr { data } => {
                    if let Some(c) = content {
                        *data = c;
                    }
                }
                Element::Shape {
                    stroke_mm,
                    filled: f,
                    ..
                } => {
                    if let Some(s) = stroke {
                        *stroke_mm = s.clamp(0.1, 10.);
                    }
                    if let Some(v) = filled {
                        *f = v;
                    }
                }
                Element::Image { .. } => {}
            }
            if let Some(v) = x {
                object.x_mm = v;
            }
            if let Some(v) = y {
                object.y_mm = v;
            }
            if let Some(v) = width {
                ensure!(v > 0., "width_mm must be above 0");
                object.width_mm = v;
            }
            if let Some(v) = height {
                ensure!(v > 0., "height_mm must be above 0");
                object.height_mm = v;
            }
            if let Some(v) = rotation {
                object.rotate_to(v);
            }
            let after = doc
                .objects
                .iter()
                .find(|o| o.id == id)
                .map(|o| doc.object_name(o))
                .unwrap_or(before);
            change(
                crate::i18n::trf!("Changed {names}", names = after),
                describe(doc),
            )
        }
        "delete_objects" => {
            let wanted = editable(doc, &take_ids(&mut args)?)?;
            no_more(name, &args)?;
            let names = name_list(doc, &wanted);
            doc.objects.retain(|o| !wanted.contains(&o.id));
            change(
                crate::i18n::trf!("Removed {names}", names = names),
                describe(doc),
            )
        }
        "move_objects" => {
            let wanted = editable(doc, &take_ids(&mut args)?)?;
            let dx = take_f32(&mut args, "dx_mm")?.unwrap_or(0.);
            let dy = take_f32(&mut args, "dy_mm")?.unwrap_or(0.);
            no_more(name, &args)?;
            doc.nudge(&wanted, dx, dy);
            change(
                crate::i18n::trf!("Moved {names}", names = name_list(doc, &wanted)),
                describe(doc),
            )
        }
        "align_objects" => {
            let wanted = editable(doc, &take_ids(&mut args)?)?;
            let how = take_string(&mut args, "alignment")?
                .ok_or_else(|| anyhow!("alignment is required"))?;
            let to = match take_string(&mut args, "to")?.as_deref() {
                None | Some("label") => AlignTo::Label,
                Some("objects" | "selection") => AlignTo::Selection,
                Some(other) => bail!("to is label or objects (got \"{other}\")"),
            };
            no_more(name, &args)?;
            ensure!(
                to == AlignTo::Label || wanted.len() >= 2,
                "Aligning to the objects needs two or more objects"
            );
            doc.align(&wanted, alignment(&how)?, to);
            change(
                crate::i18n::trf!("Aligned {names}", names = name_list(doc, &wanted)),
                describe(doc),
            )
        }
        "distribute_objects" => {
            let wanted = editable(doc, &take_ids(&mut args)?)?;
            let axis = match take_string(&mut args, "axis")?.as_deref() {
                Some("horizontal") => Axis::Horizontal,
                Some("vertical") => Axis::Vertical,
                _ => bail!("axis is horizontal or vertical"),
            };
            no_more(name, &args)?;
            ensure!(
                wanted.len() >= 3,
                "Spacing objects evenly needs three or more"
            );
            doc.distribute(&wanted, axis);
            change(
                crate::i18n::trf!("Spaced out {names}", names = name_list(doc, &wanted)),
                describe(doc),
            )
        }
        other => bail!("Unknown tool: {other}"),
    }
}

/// The largest picture download add_image accepts.
const MAX_PICTURE_BYTES: u64 = 20 * 1024 * 1024;
/// Pictures are kept at most this many pixels across: more than a label printer prints.
const MAX_PICTURE_PIXELS: u32 = 2400;

/// Download a picture for add_image. Only https addresses are fetched.
pub fn download_image(url: &str) -> Result<Vec<u8>> {
    let url = url.trim();
    ensure!(
        url.starts_with("https://"),
        "add_image needs an https address for the picture"
    );
    let mut response = crate::ai::provider::agent()
        .get(url)
        .call()
        .map_err(|e| anyhow!("Couldn't download the picture: {e}"))?;
    let status = response.status().as_u16();
    ensure!(
        status == 200,
        "Couldn't download the picture: the address answered {status}. Export or download it again to get a fresh address."
    );
    response
        .body_mut()
        .with_config()
        .limit(MAX_PICTURE_BYTES)
        .read_to_vec()
        .context("Couldn't download the picture, or it is larger than 20 MB")
}

/// Download a label file, such as a shipping label a connected service bought, to print it:
/// a PDF, PNG, JPG or ZPL file from an https address. Returns where it was saved.
pub fn download_label(url: &str) -> Result<std::path::PathBuf> {
    let url = url.trim();
    ensure!(
        url.starts_with("https://"),
        "The label's address must start with https://"
    );
    let mut response = crate::ai::provider::agent()
        .get(url)
        .call()
        .map_err(|e| anyhow!("Couldn't download the label: {e}"))?;
    let status = response.status().as_u16();
    ensure!(
        status == 200,
        "Couldn't download the label: the address answered {status}"
    );
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_PICTURE_BYTES)
        .read_to_vec()
        .context("Couldn't download the label, or it is larger than 20 MB")?;
    let extension = label_kind(&bytes).ok_or_else(|| {
        anyhow!(
            "The address didn't give a label file ThermalPrint can print (PDF, PNG, JPG or ZPL)"
        )
    })?;
    let folder = std::env::temp_dir().join("thermalprint-labels");
    std::fs::create_dir_all(&folder).context("Couldn't save the label")?;
    let path = folder.join(format!(
        "label-{}.{extension}",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
    ));
    std::fs::write(&path, &bytes).context("Couldn't save the label")?;
    Ok(path)
}

/// The kind of label file, from its first bytes.
fn label_kind(bytes: &[u8]) -> Option<&'static str> {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).into_owned();
    if bytes.starts_with(b"%PDF") {
        Some("pdf")
    } else if bytes.starts_with(b"\x89PNG") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if start.trim_start().starts_with("^XA") || start.contains("^XA") {
        Some("zpl")
    } else {
        None
    }
}

/// Download add_image's picture ahead of time, so the Label Designer doesn't wait for the
/// network while it applies the change.
pub fn prefetch(name: &str, args: &mut Map<String, Value>) -> Result<()> {
    if name == "add_image"
        && !args.contains_key("data_base64")
        && let Some(Value::String(url)) = args.get("url")
    {
        use base64::Engine;
        let bytes = download_image(url)?;
        args.remove("url");
        args.insert(
            "data_base64".into(),
            Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)),
        );
    }
    Ok(())
}

/// The picture as PNG, made smaller when it is far larger than a label needs, and its size
/// in pixels.
fn label_picture(bytes: &[u8]) -> Result<(Vec<u8>, (u32, u32))> {
    let picture = image::load_from_memory(bytes).context(
        "That address isn't a picture ThermalPrint can read (PNG, JPG, WebP, BMP or TIFF)",
    )?;
    let picture = if picture.width().max(picture.height()) > MAX_PICTURE_PIXELS {
        picture.resize(
            MAX_PICTURE_PIXELS,
            MAX_PICTURE_PIXELS,
            image::imageops::FilterType::Triangle,
        )
    } else {
        picture
    };
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok((png, (picture.width().max(1), picture.height().max(1))))
}

/// Where a picture goes when the AI gave no size, or only one side: inside the label's
/// margins, keeping the picture's shape.
fn picture_size(
    pixels: (u32, u32),
    label: (f32, f32),
    width: Option<f32>,
    height: Option<f32>,
) -> (f32, f32) {
    let ratio = pixels.1 as f32 / pixels.0 as f32;
    match (width, height) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * ratio),
        (None, Some(h)) => (h / ratio, h),
        (None, None) => {
            let margin = 2.;
            let room = (
                (label.0 - 2. * margin).max(1.),
                (label.1 - 2. * margin).max(1.),
            );
            if room.1 / room.0 > ratio {
                (room.0, room.0 * ratio)
            } else {
                (room.1 / ratio, room.1)
            }
        }
    }
}

fn doc_name_of(object: &DesignObject) -> String {
    object.display_name()
}

/// Run label tools, in order, on a saved design and save it. Used by the MCP server's
/// `edit_design` tool. Nothing is saved unless every step succeeds.
pub fn edit_file(path: &Path, operations: &[Value], dpi: u32) -> Result<Value> {
    ensure!(
        design::is_design_path(path),
        "edit_design works on .thermalprint designs"
    );
    let mut doc =
        LabelDocument::load(path).with_context(|| format!("Cannot open {}", path.display()))?;
    ensure!(!operations.is_empty(), "operations is empty");
    let mut changes = Vec::new();
    let mut answers = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        let tool = operation
            .get("tool")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Step {}: name the tool", index + 1))?;
        let args = match operation.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => bail!("Step {}: arguments must be an object", index + 1),
        };
        ensure!(is_known(tool), "Step {}: unknown tool {tool}", index + 1);
        let outcome = apply(&mut doc, tool, args, dpi)
            .with_context(|| format!("Step {} ({tool})", index + 1))?;
        if let Some(change) = outcome.change {
            changes.push(change);
        } else {
            answers.push(json!({"step": index + 1, "tool": tool, "result": outcome.value}));
        }
    }
    if !changes.is_empty() {
        doc.save(path)
            .with_context(|| format!("Cannot save {}", path.display()))?;
    }
    Ok(json!({
        "path": path,
        "saved": !changes.is_empty(),
        "changes": changes,
        "results": answers,
        "label": describe(&doc),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn pictures_are_placed_in_the_label_keeping_their_shape() {
        assert_eq!(picture_size((200, 100), (54., 25.), None, None), (42., 21.));
        assert_eq!(
            picture_size((100, 100), (100., 150.), None, None),
            (96., 96.)
        );
        assert_eq!(
            picture_size((200, 100), (54., 25.), Some(20.), None),
            (20., 10.)
        );
        assert_eq!(
            picture_size((200, 100), (54., 25.), None, Some(5.)),
            (10., 5.)
        );
        let mut doc = LabelDocument::blank(54., 25.);
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(200, 100)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let data = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&png)
        };
        let args = json!({"data_base64": data, "style": "threshold"});
        let outcome = apply(
            &mut doc,
            "add_image",
            args.as_object().unwrap().clone(),
            203,
        )
        .unwrap();
        assert_eq!(outcome.change.as_deref(), Some("Added a picture"));
        let object = doc.objects.last().unwrap();
        assert_eq!(
            (object.x_mm, object.y_mm, object.width_mm, object.height_mm),
            (6., 2., 42., 21.)
        );
        assert_eq!(object.options.image_mode, design::ImageMode::Threshold);
        let plain = json!({"url": "http://example.com/a.png"});
        let Err(error) = apply(
            &mut doc,
            "add_image",
            plain.as_object().unwrap().clone(),
            203,
        ) else {
            panic!("an http address must be refused");
        };
        assert!(error.to_string().contains("https"), "{error}");
    }

    #[test]
    fn downloaded_labels_are_named_by_what_they_are() {
        assert_eq!(label_kind(b"%PDF-1.7 ..."), Some("pdf"));
        assert_eq!(label_kind(b"\x89PNG\r\n\x1a\n"), Some("png"));
        assert_eq!(label_kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(label_kind(b"\n^XA^FO50,50^FDHi^FS^XZ"), Some("zpl"));
        assert_eq!(label_kind(b"<html>"), None);
        assert!(download_label("http://example.com/label.pdf").is_err());
    }

    #[test]
    fn every_tool_has_an_object_schema_and_a_description() {
        let tools = definitions();
        assert!(tools.len() >= 10);
        for tool in &tools {
            assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
            assert!(tool["description"].as_str().unwrap().len() > 20);
        }
    }

    #[test]
    fn objects_are_added_changed_aligned_and_removed() {
        let mut doc = LabelDocument::blank(50.8, 25.4);
        let added = apply(
            &mut doc,
            "add_objects",
            args(json!({"objects": [
                {"type": "text", "content": "Hello", "x_mm": 2, "y_mm": 2, "width_mm": 20, "height_mm": 6},
                {"type": "barcode", "content": "ABC123"},
                {"type": "rectangle", "x_mm": 1, "y_mm": 1, "width_mm": 48, "height_mm": 23}
            ]})),
            203,
        )
        .unwrap();
        assert!(added.change.unwrap().starts_with("Added"));
        assert_eq!(doc.objects.len(), 3);
        let text = doc.objects[0].id;
        apply(
            &mut doc,
            "update_object",
            args(json!({"id": text, "content": "World", "bold": true})),
            203,
        )
        .unwrap();
        assert!(
            matches!(&doc.objects[0].element, Element::Text { text, bold: true, .. } if text == "World")
        );
        apply(
            &mut doc,
            "align_objects",
            args(json!({"ids": [text], "alignment": "center-horizontally"})),
            203,
        )
        .unwrap();
        assert!((doc.objects[0].x_mm + 10. - 25.4).abs() < 0.01);
        apply(
            &mut doc,
            "delete_objects",
            args(json!({"ids": [text]})),
            203,
        )
        .unwrap();
        assert_eq!(doc.objects.len(), 2);
    }

    #[test]
    fn locked_objects_and_bad_input_leave_the_label_unchanged() {
        let mut doc = LabelDocument::blank(50.8, 25.4);
        let id = doc.add(Element::Qr { data: "x".into() }, 1., 1., 10., 10.);
        doc.objects[0].locked = true;
        let before = doc.clone();
        assert!(
            apply(
                &mut doc,
                "move_objects",
                args(json!({"ids": [id], "dx_mm": 5})),
                203
            )
            .is_err()
        );
        assert!(apply(&mut doc, "update_object", args(json!({"id": 99})), 203).is_err());
        assert!(
            apply(
                &mut doc,
                "set_label",
                args(json!({"size": "nonsense"})),
                203
            )
            .is_err()
        );
        assert!(
            apply(
                &mut doc,
                "add_objects",
                args(json!({"objects": [{"type": "barcode", "content": "x", "barcode": "nope"}]})),
                203
            )
            .is_err()
        );
        assert_eq!(doc, before);
    }

    #[test]
    fn a_saved_design_is_edited_step_by_step_and_saved_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("label.thermalprint");
        LabelDocument::blank(101.6, 152.4).save(&path).unwrap();
        let result = edit_file(
            &path,
            &[
                json!({"tool": "set_label", "arguments": {"size": "2x1in", "title": "Bin"}}),
                json!({"tool": "add_objects", "arguments": {"objects": [{"type": "qr", "content": "BIN-7"}]}}),
                json!({"tool": "get_label"}),
            ],
            203,
        )
        .unwrap();
        assert_eq!(result["saved"], true);
        assert_eq!(result["changes"].as_array().unwrap().len(), 2);
        let saved = LabelDocument::load(&path).unwrap();
        assert_eq!(saved.title, "Bin");
        assert_eq!(saved.objects.len(), 1);
        // A failing step saves nothing.
        assert!(
            edit_file(
                &path,
                &[json!({"tool": "delete_objects", "arguments": {"ids": [42]}})],
                203
            )
            .is_err()
        );
        assert_eq!(LabelDocument::load(&path).unwrap(), saved);
    }
}
