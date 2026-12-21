//! Bring your own AI: the assistant in the Label Designer. ThermalPrint ships no AI and
//! pays for none; the person connects a service they already use (Claude, OpenAI, Gemini,
//! Grok, any OpenAI-compatible service including local models, or an AI command line tool
//! that is signed in on this computer). The AI changes the open label through the tools in
//! [`tools`], the same ones the MCP server's `edit_design` tool runs.
pub mod agent;
pub mod attachments;
pub mod command_line;
pub mod keys;
pub mod local_speech;
pub mod provider;
pub mod received;
pub mod services;
pub mod shopify;
pub mod tools;
pub mod voice;

use serde::{Deserialize, Serialize};

/// The kinds of AI service the assistant can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Claude,
    OpenAi,
    Gemini,
    Grok,
    /// Any service with an OpenAI-compatible Chat Completions API: OpenRouter, Ollama,
    /// LM Studio, and others.
    Compatible,
    /// An AI command line tool already signed in on this computer, such as Claude Code,
    /// Codex or Antigravity CLI, which edits the label through ThermalPrint's MCP server.
    CommandLine,
}

pub const KINDS: [Kind; 6] = [
    Kind::Claude,
    Kind::OpenAi,
    Kind::Gemini,
    Kind::Grok,
    Kind::Compatible,
    Kind::CommandLine,
];

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Claude => "Claude (Anthropic)",
            Kind::OpenAi => "OpenAI (GPT, Codex models)",
            Kind::Gemini => "Gemini (Google)",
            Kind::Grok => "Grok (xAI)",
            Kind::Compatible => "OpenAI-compatible or local",
            Kind::CommandLine => "AI command line tool",
        }
    }
    pub fn default_name(self) -> &'static str {
        match self {
            Kind::Claude => "Claude",
            Kind::OpenAi => "OpenAI",
            Kind::Gemini => "Gemini",
            Kind::Grok => "Grok",
            Kind::Compatible => "Local model",
            Kind::CommandLine => "Claude Code",
        }
    }
    pub fn default_base_url(self) -> &'static str {
        match self {
            Kind::Claude => "https://api.anthropic.com",
            Kind::OpenAi => "https://api.openai.com/v1",
            Kind::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Kind::Grok => "https://api.x.ai/v1",
            Kind::Compatible => "http://localhost:11434/v1",
            Kind::CommandLine => "",
        }
    }
    /// A model to start with; the model list in AI settings shows what the account offers.
    pub fn default_model(self) -> &'static str {
        match self {
            Kind::Claude => "claude-opus-5-5",
            Kind::OpenAi => "gpt-6.2-sol",
            Kind::Gemini => "gemini-3.8-flash",
            Kind::Grok => "grok-4.7",
            Kind::Compatible => "",
            Kind::CommandLine => "",
        }
    }
    /// Where to get an API key.
    pub fn key_page(self) -> Option<&'static str> {
        match self {
            Kind::Claude => Some("https://platform.claude.com/settings/keys"),
            Kind::OpenAi => Some("https://platform.openai.com/api-keys"),
            Kind::Gemini => Some("https://aistudio.google.com/apikey"),
            Kind::Grok => Some("https://console.x.ai"),
            Kind::Compatible | Kind::CommandLine => None,
        }
    }
    pub fn needs_key(self) -> bool {
        !matches!(self, Kind::Compatible | Kind::CommandLine)
    }
    pub fn wire(self) -> provider::Wire {
        match self {
            Kind::Claude => provider::Wire::Anthropic,
            _ => provider::Wire::OpenAi,
        }
    }
}

/// One AI service the person set up. The API key is not here: it is in the credential
/// store under [`Provider::id`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub base_url: String,
    pub model: String,
    /// For [`Kind::CommandLine`]: the command, with `{thermalprint}`, `{label}` and
    /// `{mcp_config}` filled in when it runs. The request is sent on standard input.
    pub command: String,
    /// Test connection succeeded with the current address, model, key and command. The
    /// chat stays off until the default provider has passed it; any change clears it.
    pub verified: bool,
    /// The speech-to-text model for voice typing. OpenAI uses its default when empty; an
    /// OpenAI-compatible service offers voice typing only when this is set.
    pub speech_model: String,
}

impl Default for Provider {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: Kind::Claude,
            name: String::new(),
            base_url: String::new(),
            model: String::new(),
            command: String::new(),
            verified: false,
            speech_model: String::new(),
        }
    }
}

impl Provider {
    pub fn new(kind: Kind) -> Self {
        let id = format!(
            "{}-{}",
            match kind {
                Kind::Claude => "claude",
                Kind::OpenAi => "openai",
                Kind::Gemini => "gemini",
                Kind::Grok => "grok",
                Kind::Compatible => "compatible",
                Kind::CommandLine => "cli",
            },
            chrono::Local::now().timestamp_millis()
        );
        Self {
            id,
            kind,
            name: kind.default_name().into(),
            base_url: kind.default_base_url().into(),
            model: kind.default_model().into(),
            command: if kind == Kind::CommandLine {
                command_line::PRESETS[0].1.into()
            } else {
                String::new()
            },
            verified: false,
            speech_model: String::new(),
        }
    }

    pub fn endpoint(&self) -> provider::Endpoint {
        provider::Endpoint {
            wire: self.kind.wire(),
            base_url: if self.base_url.trim().is_empty() {
                self.kind.default_base_url().into()
            } else {
                self.base_url.trim().into()
            },
            api_key: keys::load(&self.id),
            model: self.model.trim().into(),
        }
    }

    /// Whether the chat can use this provider: nothing is missing and it passed Test
    /// connection.
    pub fn ready(&self) -> bool {
        self.verified && self.problem().is_none()
    }

    /// What is missing before this provider can be used, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        match self.kind {
            Kind::CommandLine if self.command.trim().is_empty() => {
                Some("Enter the command that runs the AI tool.")
            }
            Kind::CommandLine => None,
            _ if self.model.trim().is_empty() => Some("Choose a model."),
            _ if self.kind.needs_key() && keys::load(&self.id).is_none() => {
                Some("Add your API key.")
            }
            _ => None,
        }
    }
}

/// A failed request explained in plain words, with what to do about it.
pub fn explain(error: &anyhow::Error, provider: &Provider) -> String {
    let name = provider.name.as_str();
    if let Some(service) = error.downcast_ref::<provider::ServiceError>() {
        let lower = service.message.to_lowercase();
        return match service.status {
            401 => crate::i18n::trf!(
                "This key isn't valid. Copy it again from the {name} website and paste it here.",
                name = name
            ),
            403 => crate::i18n::trf!(
                "This key isn't allowed to use {name} yet. Check the key's permissions or billing on the {name} website.",
                name = name
            ),
            404 => crate::i18n::trf!(
                "{name} doesn't offer the model \"{model}\". Choose another model under Advanced.",
                name = name,
                model = provider.model
            ),
            402 | 429 => crate::i18n::trf!(
                "Your {name} account is out of credit or busy right now. Check your plan on the {name} website, or wait a minute and try again.",
                name = name
            ),
            400 if ["image", "pdf", "document", "file", "vision", "multimodal"]
                .iter()
                .any(|w| lower.contains(w)) =>
            {
                crate::i18n::trf!(
                    "This model can't read one of the attached files. Remove the attachment, or choose a model that reads pictures and PDFs. ({name}: {message})",
                    name = name,
                    message = service.message
                )
            }
            500..=599 => crate::i18n::trf!(
                "{name} is having trouble right now. Try again in a few minutes.",
                name = name
            ),
            _ => crate::i18n::trf!(
                "{name} answered: {message}",
                name = name,
                message = service.message
            ),
        };
    }
    if let Some(unreachable) = error.downcast_ref::<provider::Unreachable>() {
        return if provider.kind == Kind::Compatible {
            crate::i18n::trf!(
                "ThermalPrint couldn't reach {address}. Make sure the AI program is running, then try again.",
                address = unreachable.address
            )
        } else {
            crate::i18n::trf!(
                "ThermalPrint couldn't reach {name}. Check your internet connection and try again.",
                name = name
            )
        };
    }
    if error.is::<command_line::NotFound>() {
        return crate::i18n::trf!(
            "ThermalPrint couldn't find {name}. Install it, or give its full path in AI settings, then try again.",
            name = name
        );
    }
    if let Some(command_line::ConfinedSnap(snap)) = error.downcast_ref() {
        return if command_line::tool(&provider.command).as_deref() == Some("copilot") {
            crate::i18n::trf!(
                "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install GitHub's own Copilot CLI instead (in a terminal: npm install -g @github/copilot), then try again.",
                name = name,
                snap = snap
            )
        } else {
            crate::i18n::trf!(
                "{name} is installed as the Snap package \"{snap}\", which is sealed off from the rest of the computer, so it can't reach ThermalPrint. Install {name} another way, such as with its own installer or npm, then try again.",
                name = name,
                snap = snap
            )
        };
    }
    if error.is::<command_line::McpBlocked>() {
        return crate::i18n::trf!(
            "{name} can't use ThermalPrint's tools because your organization's Copilot policy turns off MCP servers. Ask your GitHub organization's admin to allow MCP servers in Copilot, or use another AI.",
            name = name
        );
    }
    let text = format!("{error:#}");
    let lower = text.to_lowercase();
    if provider.kind == Kind::CommandLine && lower.contains("exceeded your monthly quota") {
        return crate::i18n::trf!(
            "Your {name} plan has used up this month's requests. Wait for it to reset, raise the limit in your GitHub Copilot settings, or use another AI.",
            name = name
        );
    }
    if provider.kind == Kind::CommandLine && lower.contains("access denied by policy") {
        return crate::i18n::trf!(
            "GitHub said your account can't use {name}. Check that your GitHub account has a Copilot plan. If Copilot comes from your work or school, ask the organization's admin to turn on Copilot CLI.",
            name = name
        );
    }
    if provider.kind == Kind::CommandLine && lower.contains("classic personal access token") {
        return crate::i18n::trf!(
            "{name} doesn't accept classic GitHub tokens (ghp_…). Remove the COPILOT_GITHUB_TOKEN setting from your computer, or replace it with a fine-grained token that has the Copilot Requests permission, then press Sign in.",
            name = name
        );
    }
    if provider.kind == Kind::CommandLine && command_line::google_sign_in_retired(&text) {
        return crate::i18n::tr("Google no longer lets personal Google accounts use Gemini CLI, so signing in again won't help. Switch to Antigravity CLI, Google's replacement, under An AI app on this computer, or use the Gemini card in AI settings with a key from Google AI Studio.").to_owned();
    }
    if provider.kind == Kind::CommandLine && command_line::looks_signed_out(&text) {
        return crate::i18n::trf!(
            "You're not signed in to {name}. Press Sign in, finish signing in in the window that opens, then send your message again.",
            name = name
        );
    }
    text
}

/// What the AI is told about ThermalPrint and the label it is working on.
pub const SYSTEM_PROMPT: &str = "You are the AI assistant inside ThermalPrint, a desktop app for designing and printing labels on thermal label printers. You work on the label open in the Label Designer by calling the tools you are given. Each request includes the label as it is now, as JSON.

How labels work:
- Measurements are millimeters from the label's top left corner; x grows to the right and y grows down. 1 inch is 25.4 mm.
- Objects are text, barcode, qr, rectangle, ellipse, line, divider and image. Each has an id; use the ids from the label JSON.
- Keep every object inside the label, with about 1.5 to 3 mm of margin from the edges, and keep barcodes and QR codes from overlapping anything.
- Text shrinks to fit its box. Placeholders such as ${name} are filled from a spreadsheet when printing; ${serial} numbers labels and ${date} is the print date.
- Barcodes: code128 for general text, ean13/upca for retail products, gs1-128 for logistics data, datamatrix or qr for small 2D codes.

How to work:
- Make the change the person asks for with as few tool calls as you can, then reply in one to three short sentences saying what you changed. Answer in the person's language.
- Use add_objects for new content and add_image for a picture from an https address. Use update_object, move_objects, align_objects and delete_objects to change what is there. Use start_from_template only when the person asks for a new label.
- Run check_barcodes after adding or changing barcodes and fix what it reports.
- Locked objects belong to the person: leave them alone.
- Never print unless the person asks you to print. Printing asks the person to confirm.
- If a request is unclear, make a sensible label and say what you assumed.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_cli_turned_away_by_google_is_not_called_signed_out() {
        let provider = Provider::new(Kind::CommandLine);
        let error = anyhow::anyhow!(
            "The AI tool stopped with exit status: 1. An unexpected critical error occurred: This client is no longer supported for Gemini Code Assist for individuals. See https://geminicli.com/docs/get-started/authentication/#set-gcp"
        );
        let text = explain(&error, &provider);
        assert!(text.starts_with("Google no longer lets"), "{text}");
        let signed_out = explain(&anyhow::anyhow!("Error: Not logged in"), &provider);
        assert!(
            signed_out.starts_with("You're not signed in"),
            "{signed_out}"
        );
    }

    #[test]
    fn new_providers_start_with_working_defaults() {
        for kind in KINDS {
            let provider = Provider::new(kind);
            assert!(!provider.name.is_empty());
            if kind == Kind::CommandLine {
                assert!(
                    provider.command.contains("{mcp_config}")
                        || provider.command.contains("claude")
                );
            } else {
                assert!(provider.base_url.starts_with("http"));
            }
        }
        assert_eq!(Provider::new(Kind::Claude).model, "claude-opus-5-5");
        assert_eq!(
            Provider::new(Kind::Claude).problem(),
            Some("Add your API key.")
        );
    }

    #[test]
    fn providers_saved_by_older_versions_still_load() {
        let provider: Provider = serde_json::from_str(r#"{"kind":"Grok","name":"Mine"}"#).unwrap();
        assert_eq!(provider.kind, Kind::Grok);
        assert_eq!(provider.endpoint().base_url, "https://api.x.ai/v1");
    }
}
