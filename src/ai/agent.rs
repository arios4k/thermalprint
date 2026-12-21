//! One request to the AI, run in the background: the AI writes, asks for tools, reads their
//! results and writes again until it is done. Tools that touch the open label (and
//! printing, which needs the person's yes) are sent to the Label Designer to run; read-only
//! lookups such as label stock search run here, through the MCP server's own code.
use super::provider::{self, Call, Msg, ToolDef, ToolResult};
use super::{Kind, Provider};
use crate::design::LabelDocument;
use serde_json::{Map, Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// The most tool rounds one request may take, so a confused model cannot loop forever.
const MAX_ROUNDS: usize = 40;

/// MCP server tools the assistant may use as they are, unchanged. All of them only read.
pub const SHARED_TOOLS: [&str; 3] = ["search_stock", "list_templates", "list_printers"];

/// The "working" line while the connected services' tools are fetched.
pub const SERVICES_TOOL: &str = "connected services";

/// The tool that prints the open label. The person confirms every print.
pub const PRINT_TOOL: &str = "print_label";

/// The tool that prints a label file from the web, such as a shipping label bought through
/// a connected service. The person confirms every print here too.
pub const PRINT_FILE_TOOL: &str = "print_label_file";

/// Where [`PRINT_FILE_TOOL`]'s downloaded file is handed to the Label Designer.
pub const DOWNLOADED: &str = "downloaded_path";

/// What the background request tells the Label Designer.
pub enum Event {
    /// More of the AI's reply, as it is written.
    Text(String),
    /// The AI is using a tool, named for the "working" line.
    Working(String),
    /// Run a tool on the open label (or print it) and send back the result.
    Tool {
        call: Call,
        reply: mpsc::Sender<ToolResult>,
    },
    /// A command line tool changed the label file.
    Label(LabelDocument),
    /// A connected service returned a finished file (such as a shipping label just bought),
    /// now saved on the computer, to open in Import & Convert.
    Received(super::received::Received),
    /// The request finished; the conversation now includes it.
    Finished(Vec<Msg>),
    /// The request failed or was stopped; the conversation keeps what was done.
    Failed { error: String, history: Vec<Msg> },
}

pub struct Running {
    pub events: mpsc::Receiver<Event>,
    pub stop: Arc<AtomicBool>,
}

/// Every tool the AI is offered: the label tools, lookups, printing, and the tools of the
/// connected services.
pub fn tool_defs(remote: &[super::services::RemoteTool]) -> Vec<ToolDef> {
    let mut defs: Vec<ToolDef> = super::tools::definitions()
        .into_iter()
        .map(|t| ToolDef {
            name: t["name"].as_str().unwrap_or_default().to_owned(),
            description: t["description"].as_str().unwrap_or_default().to_owned(),
            schema: t["inputSchema"].clone(),
        })
        .collect();
    for tool in crate::mcp::tools() {
        if SHARED_TOOLS.iter().any(|name| tool["name"] == *name) {
            defs.push(ToolDef {
                name: tool["name"].as_str().unwrap_or_default().to_owned(),
                description: tool["description"].as_str().unwrap_or_default().to_owned(),
                schema: tool["inputSchema"].clone(),
            });
        }
    }
    defs.push(ToolDef {
        name: PRINT_TOOL.into(),
        description: "Print the open label on the printer selected in ThermalPrint. Use only when the person asks to print. ThermalPrint asks the person to confirm before anything prints.".into(),
        schema: json!({
            "type": "object",
            "properties": {"copies": {"type": "integer", "minimum": 1, "maximum": 999, "description": "How many copies (default 1)."}},
            "additionalProperties": false,
        }),
    });
    if !remote.is_empty() {
        defs.push(ToolDef {
            name: PRINT_FILE_TOOL.into(),
            description: "Print a label file from an https address, such as a shipping label bought through a connected service (PDF, PNG, JPG or ZPL). It is cropped to the label and fitted to the printer's labels, as in Import & Convert. Use only when the person wants it printed. ThermalPrint asks the person to confirm before anything prints.".into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "The label file's https address."},
                    "copies": {"type": "integer", "minimum": 1, "maximum": 999, "description": "How many copies (default 1)."},
                },
                "required": ["url"],
                "additionalProperties": false,
            }),
        });
    }
    if !remote.is_empty() {
        let tool = super::received::definition();
        defs.push(ToolDef {
            name: super::received::TOOL.into(),
            description: tool["description"].as_str().unwrap_or_default().to_owned(),
            schema: tool["inputSchema"].clone(),
        });
    }
    defs.extend(remote.iter().map(|tool| ToolDef {
        name: tool.name.clone(),
        description: format!("{} (from {})", tool.description, tool.service.name),
        schema: tool.schema.clone(),
    }));
    defs
}

/// The person's words with the label as it is now, which the AI reads with every request.
pub fn user_turn(request: &str, doc: &LabelDocument, selected: &[u64]) -> String {
    let selection = if selected.is_empty() {
        String::new()
    } else {
        format!("\nSelected objects: {selected:?}")
    };
    format!(
        "{request}\n\n<label>\n{}\n</label>{selection}",
        super::tools::describe(doc)
    )
}

/// The earlier conversation as plain text, for command line tools that start fresh each time.
fn transcript(history: &[Msg]) -> String {
    let mut lines = Vec::new();
    for msg in history.iter().rev().take(12).rev() {
        match msg {
            Msg::User { text, .. } => {
                let request = text.split("\n\n<label>").next().unwrap_or(text);
                lines.push(format!("Person: {request}"));
            }
            Msg::Assistant { text, .. } if !text.trim().is_empty() => {
                lines.push(format!("You: {}", text.trim()))
            }
            _ => {}
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("Conversation so far:\n{}\n\n", lines.join("\n"))
    }
}

/// Start a request in the background. `repaint` wakes the window when something arrives.
#[allow(clippy::too_many_arguments)]
pub fn start(
    provider: &Provider,
    mut history: Vec<Msg>,
    request: String,
    attachments: Vec<super::attachments::Attachment>,
    doc: &LabelDocument,
    selected: &[u64],
    services: Vec<super::services::Service>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) -> Running {
    let (sender, events) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let provider = provider.clone();
    let doc = doc.clone();
    let turn = user_turn(&request, &doc, selected);
    let send = move |event: Event| {
        let _ = sender.send(event);
        repaint();
    };
    std::thread::Builder::new()
        .name("ai-request".into())
        .spawn(move || {
            if provider.kind == Kind::CommandLine {
                let started = chrono::Local::now().timestamp();
                let earlier = transcript(&history);
                let mut on_text = |piece: &str| send(Event::Text(piece.to_owned()));
                let result = super::command_line::run(&provider.command, &provider.model, &doc, &request, &attachments, &earlier, &mut on_text, &flag);
                history.push(Msg::User { text: turn, attachments: vec![] });
                match result {
                    Ok((answer, changed)) => {
                        if let Some(new) = changed {
                            send(Event::Label(new));
                        }
                        // Files the AI app saved through ThermalPrint's MCP server.
                        for file in super::received::since(started) {
                            send(Event::Received(file));
                        }
                        history.push(Msg::Assistant { raw: Value::Null, text: answer, calls: vec![] });
                        send(Event::Finished(history));
                    }
                    Err(error) => send(Event::Failed { error: format!("{error:#}"), history }),
                }
                return;
            }
            history.push(Msg::User { text: turn, attachments });
            let endpoint = provider.endpoint();
            if services.iter().any(|s| s.active()) {
                send(Event::Working(SERVICES_TOOL.into()));
            }
            let (remote, notes) = super::services::gather(&services);
            let system = format!("{}{}", super::SYSTEM_PROMPT, super::services::instructions(&remote, &notes));
            let defs = tool_defs(&remote);
            for _ in 0..MAX_ROUNDS {
                let mut on_text = |piece: &str| send(Event::Text(piece.to_owned()));
                let reply = match provider::chat(&endpoint, &system, &defs, &history, &mut on_text, &flag) {
                    Ok(reply) => reply,
                    Err(error) => {
                        let error = if flag.load(Ordering::Relaxed) { "Stopped".to_owned() } else { super::explain(&error, &provider) };
                        send(Event::Failed { error, history });
                        return;
                    }
                };
                let calls = match &reply {
                    Msg::Assistant { calls, .. } => calls.clone(),
                    _ => vec![],
                };
                history.push(reply);
                if calls.is_empty() {
                    send(Event::Finished(history));
                    return;
                }
                let mut results = Vec::new();
                for call in calls {
                    if flag.load(Ordering::Relaxed) {
                        results.push(ToolResult { id: call.id.clone(), name: call.name.clone(), content: "Stopped by the person".into(), is_error: true });
                        continue;
                    }
                    send(Event::Working(call.name.clone()));
                    results.push(run_tool(call, &remote, &send, &flag));
                }
                history.push(Msg::Results(results));
                if flag.load(Ordering::Relaxed) {
                    send(Event::Failed { error: "Stopped".into(), history });
                    return;
                }
            }
            send(Event::Failed { error: "The AI used too many steps for one request and was stopped. Try a smaller request.".into(), history });
        })
        .ok();
    Running { events, stop }
}

fn run_tool(
    mut call: Call,
    remote: &[super::services::RemoteTool],
    send: &impl Fn(Event),
    stop: &AtomicBool,
) -> ToolResult {
    let id = call.id.clone();
    let name = call.name.clone();
    if let Some(tool) = remote.iter().find(|t| t.name == name) {
        let (mut content, is_error) = super::services::call(tool, call.args);
        if !is_error {
            match super::received::capture(&tool.service.name, &tool.remote_name, &content) {
                Some(Ok(file)) => {
                    content.push_str(&format!("\n\n{}", file.for_ai()));
                    send(Event::Received(file));
                }
                Some(Err(error)) => content.push_str(&format!(
                    "\n\nThermalPrint couldn't save this label by itself ({error:#}). Save it with {} once it is ready.",
                    super::received::TOOL
                )),
                None => {}
            }
        }
        return ToolResult {
            id,
            name,
            content,
            is_error,
        };
    }
    if let Err(error) = super::tools::prefetch(&name, &mut call.args) {
        return ToolResult {
            id,
            name,
            content: format!("{error:#}"),
            is_error: true,
        };
    }
    if name == super::received::TOOL {
        return match super::received::call(&call.args) {
            Ok(file) => {
                let content = file.for_ai();
                send(Event::Received(file));
                ToolResult {
                    id,
                    name,
                    content,
                    is_error: false,
                }
            }
            Err(error) => ToolResult {
                id,
                name,
                content: format!("{error:#}"),
                is_error: true,
            },
        };
    }
    if SHARED_TOOLS.contains(&name.as_str()) {
        return match crate::mcp::call_shared(&name, call.args) {
            Ok(value) => ToolResult {
                id,
                name,
                content: value.to_string(),
                is_error: false,
            },
            Err(error) => ToolResult {
                id,
                name,
                content: format!("{error:#}"),
                is_error: true,
            },
        };
    }
    if name == PRINT_FILE_TOOL {
        let url = call
            .args
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match super::received::download_label(&url) {
            Ok(path) => {
                call.args
                    .insert(DOWNLOADED.into(), json!(path.to_string_lossy()));
            }
            Err(error) => {
                return ToolResult {
                    id,
                    name,
                    content: format!("{error:#}"),
                    is_error: true,
                };
            }
        }
    }
    if !super::tools::is_known(&name) && name != PRINT_TOOL && name != PRINT_FILE_TOOL {
        return ToolResult {
            id,
            name: name.clone(),
            content: format!("There is no tool called {name}"),
            is_error: true,
        };
    }
    let (reply, answer) = mpsc::channel();
    send(Event::Tool { call, reply });
    loop {
        match answer.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) if !stop.load(Ordering::Relaxed) => continue,
            _ => {
                return ToolResult {
                    id,
                    name,
                    content: "Stopped by the person".into(),
                    is_error: true,
                };
            }
        }
    }
}

/// Run a label tool on the open label, for the Label Designer. Returns the result for the
/// AI and the change line for the person.
pub fn label_tool(doc: &mut LabelDocument, call: &Call, dpi: u32) -> (ToolResult, Option<String>) {
    let args: Map<String, Value> = call.args.clone();
    match super::tools::apply(doc, &call.name, args, dpi) {
        Ok(outcome) => (
            ToolResult {
                id: call.id.clone(),
                name: call.name.clone(),
                content: outcome.value.to_string(),
                is_error: false,
            },
            outcome.change,
        ),
        Err(error) => (
            ToolResult {
                id: call.id.clone(),
                name: call.name.clone(),
                content: format!("{error:#}"),
                is_error: true,
            },
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ai_is_offered_label_tools_lookups_and_printing() {
        let names: Vec<String> = tool_defs(&[]).into_iter().map(|t| t.name).collect();
        for name in [
            "get_label",
            "add_objects",
            "align_objects",
            "search_stock",
            "list_templates",
            PRINT_TOOL,
        ] {
            assert!(names.iter().any(|n| n == name), "{name}");
        }
        // Nothing that writes files or prints without asking comes from the MCP server.
        assert!(
            !names
                .iter()
                .any(|n| n == "print_labels" || n == "export_labels" || n == "process_folder")
        );
    }

    #[test]
    fn label_files_can_be_printed_once_a_service_is_connected() {
        let alone: Vec<String> = tool_defs(&[]).into_iter().map(|t| t.name).collect();
        assert!(!alone.iter().any(|n| n == PRINT_FILE_TOOL));
        let shippo = super::super::services::with_built_ins(&[])
            .into_iter()
            .find(|s| s.id == "shippo")
            .unwrap();
        let tool = super::super::services::RemoteTool {
            service: shippo,
            name: "shippo__get_rates".into(),
            remote_name: "get_rates".into(),
            description: "Rates".into(),
            schema: json!({"type": "object"}),
        };
        let with: Vec<String> = tool_defs(&[tool]).into_iter().map(|t| t.name).collect();
        assert!(with.iter().any(|n| n == PRINT_FILE_TOOL));
        assert!(with.iter().any(|n| n == super::super::received::TOOL));
        assert!(!alone.iter().any(|n| n == super::super::received::TOOL));
        assert!(with.iter().any(|n| n == "shippo__get_rates"));
    }

    #[test]
    fn each_request_carries_the_label_and_the_selection() {
        let mut doc = LabelDocument::blank(50., 25.);
        doc.add(
            crate::design::Element::Qr { data: "x".into() },
            1.,
            1.,
            10.,
            10.,
        );
        let turn = user_turn("center it", &doc, &[1]);
        assert!(turn.starts_with("center it"));
        assert!(turn.contains("\"qr\"") && turn.contains("Selected objects: [1]"));
        let earlier = transcript(&[
            Msg::User {
                text: turn,
                attachments: vec![],
            },
            Msg::Assistant {
                raw: Value::Null,
                text: "Done.".into(),
                calls: vec![],
            },
        ]);
        assert_eq!(
            earlier,
            "Conversation so far:\nPerson: center it\nYou: Done.\n\n"
        );
    }
}
