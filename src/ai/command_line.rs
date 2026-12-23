//! Using an AI command line tool that is already installed and signed in on this computer
//! (Claude Code, Codex, Antigravity CLI, GitHub Copilot CLI, or another) instead of an API key. ThermalPrint saves
//! the open label to a private temporary folder, starts the tool there with ThermalPrint's
//! own MCP server (`thermalprint mcp`) connected, sends the request on standard input, and
//! reads the label back when the tool finishes. The tool runs as an ordinary program the
//! person installed; ThermalPrint adds no helper program of its own.
use crate::design::LabelDocument;
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::json;
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The AI tool's program isn't installed, or isn't where its command says.
#[derive(Debug)]
pub struct NotFound(pub PathBuf);

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot find {}", self.0.display())
    }
}

impl std::error::Error for NotFound {}

/// The AI tool says nobody is signed in to it.
#[derive(Debug)]
pub struct SignedOut;

impl std::fmt::Display for SignedOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The AI tool is not signed in")
    }
}

impl std::error::Error for SignedOut {}

/// The person's organization doesn't let GitHub Copilot use MCP servers other than GitHub's
/// own, so Copilot can't reach ThermalPrint's tools and can't change the label.
#[derive(Debug)]
pub struct McpBlocked;

impl std::fmt::Display for McpBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Third-party MCP servers are disabled by the organization's Copilot policy")
    }
}

impl std::error::Error for McpBlocked {}

/// The AI tool is a strictly confined Snap package. Such a Snap has its own private `/tmp`
/// and can't open hidden folders or programs outside its sandbox, so it can't read the label
/// folder ThermalPrint makes or start ThermalPrint's MCP server.
#[derive(Debug)]
pub struct ConfinedSnap(pub String);

impl std::fmt::Display for ConfinedSnap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is a confined Snap package", self.0)
    }
}

impl std::error::Error for ConfinedSnap {}

/// The Snap that `program` runs, when it is a strictly confined one. `root` is `/` outside
/// tests. Commands in `/snap/bin` are links to `snap` (named after the Snap, or
/// `snap.app`), or, for an alias, to the `snap.app` command it stands for.
fn confined_snap(program: &Path, root: &Path) -> Option<String> {
    let bin = root.join("snap/bin");
    let name = program.file_name()?.to_string_lossy().into_owned();
    if program.parent()? != bin {
        return None;
    }
    let target = std::fs::read_link(program).ok()?;
    let command = match target.file_name()?.to_string_lossy().into_owned() {
        snap if snap == "snap" => name,
        other => other,
    };
    let snap = command.split('.').next()?.to_owned();
    let meta =
        std::fs::read_to_string(root.join("snap").join(&snap).join("current/meta/snap.yaml"))
            .ok()?;
    // Strict is the default when snap.yaml doesn't say.
    let classic = meta
        .lines()
        .any(|line| line.trim_start().starts_with("confinement:") && line.contains("classic"));
    (!classic).then_some(snap)
}

/// What GitHub Copilot CLI writes when an organization policy turns off MCP servers.
const MCP_BLOCKED: &str = "third-party mcp servers are disabled";

/// GitHub Copilot CLI uses `GH_TOKEN` or `GITHUB_TOKEN` before the account the person signed
/// in with. A classic token (`ghp_…`), which `gh` and many scripts use, is refused by Copilot
/// with an error in non-interactive runs, so it is left out and Copilot uses the sign-in.
fn drop_classic_tokens(process: &mut Command, var: impl Fn(&str) -> Option<String>) {
    for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if var(name).is_some_and(|token| token.trim().starts_with("ghp_")) {
            process.env_remove(name);
        }
    }
}

/// Ready-made commands for the common tools. `{mcp_config}` is a file that connects
/// ThermalPrint's MCP server, `{thermalprint}` is the ThermalPrint command, `{label}` is
/// the label file and `{request_file}` is a file holding the request, for tools that take it
/// as an argument instead of on standard input. Antigravity CLI reads the server from
/// `.agents/mcp_config.json` in the folder it runs in, which ThermalPrint writes too, as it
/// does `.gemini/settings.json` for Gemini CLI commands saved by earlier versions. Google
/// stopped serving Gemini CLI to personal Google accounts in June 2026 and replaced it with
/// Antigravity CLI. GitHub Copilot CLI reads the request from standard input when it is
/// piped; `-s` keeps its output to the answer, `--allow-tool=thermalprint` lets it call
/// ThermalPrint's tools without asking (it can't ask without a terminal), and its built-in
/// GitHub server is left out because labels don't need it.
pub const PRESETS: [(&str, &str); 4] = [
    (
        "Claude Code",
        "claude -p --mcp-config {mcp_config} --strict-mcp-config --allowedTools mcp__thermalprint",
    ),
    (
        "Codex CLI",
        "codex exec --skip-git-repo-check -c mcp_servers.thermalprint.command='{thermalprint}' -c mcp_servers.thermalprint.args=['mcp','--services'] -",
    ),
    (
        "Antigravity CLI",
        "agy --settings agy-settings.json -p \"Read the file {request_file} and do what it asks.\"",
    ),
    (
        "GitHub Copilot",
        "copilot -s --no-color --no-ask-user --disable-builtin-mcps --additional-mcp-config @{mcp_config} --allow-tool=thermalprint",
    ),
];

/// Codex commands saved before 1.5.0 start ThermalPrint's MCP server without the connected
/// services; this adds them.
fn with_services(command: &str) -> String {
    command.replace(
        "mcp_servers.thermalprint.args=['mcp']",
        "mcp_servers.thermalprint.args=['mcp','--services']",
    )
}

/// The longest a command line tool may take for one request.
const TIME_LIMIT: Duration = Duration::from_secs(15 * 60);

/// The command another program uses to start ThermalPrint's MCP server.
pub fn thermalprint_command() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("thermalprint"));
    if std::env::var_os("SNAP").is_some() {
        return PathBuf::from("/snap/bin/thermalprint");
    }
    if cfg!(windows) {
        // The Microsoft Store version is started through its command alias.
        if exe.to_string_lossy().contains("WindowsApps")
            && let Some(local) = std::env::var_os("LOCALAPPDATA")
        {
            let alias = PathBuf::from(local).join(r"Microsoft\WindowsApps\thermalprint.exe");
            if alias.exists() {
                return alias;
            }
        }
        if let Some(cli) = exe.parent().map(|dir| dir.join("thermalprint-cli.exe"))
            && cli.exists()
        {
            return cli;
        }
    }
    exe
}

/// Split a command into words. Double quotes group words and are removed; everything else,
/// single quotes included, is kept as typed.
pub fn split(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in command.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(current);
    }
    words
}

fn fill(word: &str, values: &[(&str, &Path)]) -> String {
    let mut word = word.to_owned();
    for (name, value) in values {
        word = word.replace(&format!("{{{name}}}"), &value.to_string_lossy());
    }
    word
}

/// Where AI tools are looked for: PATH, then the PATH a terminal gets and the folders their
/// installers use. Apps started from Finder, the Dock or a desktop launcher get only the
/// system folders, so a tool installed by Homebrew, npm or its own installer is missing there.
fn search_path() -> &'static OsString {
    static PATH: OnceLock<OsString> = OnceLock::new();
    PATH.get_or_init(|| {
        let own = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&own).collect();
        #[cfg(unix)]
        {
            if let Some(shell) = login_shell_path() {
                dirs.extend(std::env::split_paths(&shell));
            }
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                dirs.extend([home.join(".local/bin"), home.join(".npm-global/bin")]);
            }
            dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        }
        let mut seen = std::collections::HashSet::new();
        dirs.retain(|dir| seen.insert(dir.clone()));
        std::env::join_paths(dirs).unwrap_or(own)
    })
}

/// The PATH the person's login shell sets up, which is where version managers such as nvm
/// put the tools they install. Interactive so that `.zshrc` and `.bashrc` run too.
#[cfg(unix)]
fn login_shell_path() -> Option<OsString> {
    // Shell start-up files may print their own text first.
    const MARK: &str = "__THERMALPRINT_PATH__";
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".into());
    let mut child = Command::new(shell)
        .args(["-i", "-l", "-c", &format!("printf '{MARK}%s' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (status, out) = finish(&mut child, Duration::from_secs(3)).ok()?;
    let path = out.rsplit_once(MARK)?.1.trim();
    (status.success() && !path.is_empty()).then(|| path.into())
}

/// Find a program the way a terminal would, including `.cmd` scripts on Windows.
fn resolve(program: &str) -> PathBuf {
    let path = Path::new(program);
    if path.components().count() > 1 {
        return path.to_path_buf();
    }
    let names: Vec<String> = if cfg!(windows) && path.extension().is_none() {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{program}.{ext}"))
            .collect()
    } else {
        vec![program.to_owned()]
    };
    let found: Vec<PathBuf> = std::env::split_paths(search_path())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .filter(|candidate| candidate.is_file())
        .collect();
    // A sealed-off Snap can't reach ThermalPrint, so another copy of the tool wins, such as
    // one installed with npm into a folder only the person's terminal knows about.
    found
        .iter()
        .find(|candidate| confined_snap(candidate, Path::new("/")).is_none())
        .or(found.first())
        .cloned()
        .unwrap_or_else(|| path.to_path_buf())
}

/// A command that starts `program`, through `cmd.exe` for Windows scripts, with the PATH
/// it was found on so that tools started by a script (such as `node`) are found too.
fn tool_command(program: &Path) -> Command {
    let script = program
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut process = if script {
        let mut c = Command::new("cmd.exe");
        c.arg("/D").arg("/C").arg(program);
        c
    } else {
        Command::new(program)
    };
    process.env("PATH", search_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    process
}

fn spawn_error(program: &Path, error: std::io::Error) -> anyhow::Error {
    if error.kind() == std::io::ErrorKind::NotFound {
        anyhow::Error::new(NotFound(program.to_path_buf()))
    } else {
        anyhow!(
            "Cannot start {}: {error}. Check that it runs in a terminal, or give its full path in AI settings",
            program.display()
        )
    }
}

/// Wait up to `limit` for a started program and return how it ended and its output.
fn finish(child: &mut Child, limit: Duration) -> Result<(ExitStatus, String)> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut out = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                let _ = stdout.read_to_string(&mut out);
            }
            return Ok((status, out));
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            bail!("did not answer within {} seconds", limit.as_secs());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Run `program` with `args` and return how it ended and its output.
fn output(program: &Path, args: &[&str], limit: Duration) -> Result<(ExitStatus, String)> {
    let mut child = tool_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| spawn_error(program, e))?;
    finish(&mut child, limit).with_context(|| format!("{}", program.display()))
}

/// The request as the command line tool reads it.
pub fn prompt(
    label: &Path,
    request: &str,
    files: &[PathBuf],
    transcript: &str,
    doc: &LabelDocument,
) -> String {
    let attached = if files.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = files.iter().map(|f| format!("- {}", f.display())).collect();
        format!(
            "The person attached these files; read them for context:\n{}\n\n",
            list.join("\n")
        )
    };
    format!(
        "{system}\n\nThe label is the ThermalPrint design file {path}. Change it only with the thermalprint MCP server's edit_design tool (path {path}); call it with the tool names and arguments described in its schema. Do not edit the file any other way and do not print.\n\n{attached}{transcript}The label now:\n{label_json}\n\nRequest: {request}",
        system = super::SYSTEM_PROMPT,
        path = label.display(),
        label_json = super::tools::describe(doc),
    )
}

/// Run the tool on the label. `on_text` receives the tool's output as it is written.
/// Returns the tool's answer and the changed label, if it changed.
#[allow(clippy::too_many_arguments)]
pub fn run(
    command: &str,
    model: &str,
    doc: &LabelDocument,
    request: &str,
    attachments: &[super::attachments::Attachment],
    transcript: &str,
    on_text: &mut dyn FnMut(&str),
    stop: &AtomicBool,
) -> Result<(String, Option<LabelDocument>)> {
    let words = split(&with_services(command));
    ensure!(
        !words.is_empty(),
        "Enter the command that runs the AI tool in AI settings"
    );
    let dir = tempfile::Builder::new()
        .prefix("thermalprint-ai-")
        .tempdir()?;
    let label = dir.path().join("label.thermalprint");
    doc.save(&label)?;
    let thermalprint = thermalprint_command();
    // `--services` passes on the tools of the services connected in AI settings, such as
    // Canva, so the AI app needs no setup of its own for them.
    let server = json!({"command": thermalprint, "args": ["mcp", "--services"]});
    let mcp_config = dir.path().join("mcp.json");
    // Claude Code and GitHub Copilot CLI both read this file. Copilot needs the type to know
    // the server is a program to start rather than a web address.
    let mut local = server.clone();
    local["type"] = json!("stdio");
    std::fs::write(
        &mcp_config,
        serde_json::to_vec_pretty(&json!({"mcpServers": {"thermalprint": local}}))?,
    )?;
    let gemini = dir.path().join(".gemini");
    std::fs::create_dir_all(&gemini)?;
    let mut trusted = server.clone();
    trusted["trust"] = json!(true);
    std::fs::write(
        gemini.join("settings.json"),
        serde_json::to_vec_pretty(&json!({"mcpServers": {"thermalprint": trusted}}))?,
    )?;
    let agents = dir.path().join(".agents");
    std::fs::create_dir_all(&agents)?;
    std::fs::write(
        agents.join("mcp_config.json"),
        serde_json::to_vec_pretty(&json!({"mcpServers": {"thermalprint": server}}))?,
    )?;
    // Antigravity CLI takes extra settings for this run only: its folder is trusted and
    // ThermalPrint's tools may be used without asking, as nobody is there to answer.
    std::fs::write(
        dir.path().join("agy-settings.json"),
        serde_json::to_vec_pretty(&json!({
            "trustedWorkspaces": [dir.path()],
            "permissions": {"allow": ["mcp(thermalprint/*)"]},
        }))?,
    )?;
    // Attached files, and pasted pictures and text, are saved next to the label, where the tool may read them.
    let folder = dir.path().join("attachments");
    let mut files = Vec::new();
    for (index, file) in attachments.iter().enumerate() {
        std::fs::create_dir_all(&folder)?;
        files.push(
            file.save_in(&folder, index + 1)
                .with_context(|| format!("Cannot pass {} to the AI app", file.name))?,
        );
    }
    let text = prompt(&label, request, &files, transcript, doc);
    let request_file = dir.path().join("request.md");
    std::fs::write(&request_file, &text)?;
    let values = [
        ("thermalprint", thermalprint.as_path()),
        ("label", label.as_path()),
        ("mcp_config", mcp_config.as_path()),
        ("request_file", request_file.as_path()),
    ];
    let program = resolve(&fill(&words[0], &values));
    if let Some(snap) = confined_snap(&program, Path::new("/")) {
        return Err(ConfinedSnap(snap).into());
    }
    // Antigravity CLI that nobody is signed in to opens a browser sign-in and waits instead
    // of failing, so ask first and say so at once.
    if tool(command).as_deref() == Some("agy")
        && let Ok((status, _)) = output(&program, &["login", "--status"], Duration::from_secs(30))
        && status.code() == Some(1)
    {
        return Err(SignedOut.into());
    }
    let mut args: Vec<String> = words[1..].iter().map(|w| fill(w, &values)).collect();
    // Codex reads the request from "-" at the end, so the model goes before that.
    let at = if args.last().is_some_and(|a| a == "-") {
        args.len() - 1
    } else {
        args.len()
    };
    args.splice(at..at, model_words(command, model));
    let mut process = tool_command(&program);
    if tool(command).as_deref() == Some("copilot") {
        drop_classic_tokens(&mut process, |name| std::env::var(name).ok());
    }
    let mut child = process
        .args(&args)
        .current_dir(dir.path())
        // Gemini CLI refuses to run without a prompt in a folder nobody has trusted. This
        // folder is ThermalPrint's own, made just now for this request, so it is trusted.
        // Older Gemini CLI versions and other tools ignore the variable.
        .env("GEMINI_CLI_TRUST_WORKSPACE", "true")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_error(&program, e))?;
    if let Some(mut stdin) = child.stdin.take() {
        // A tool that does not read its input closes the pipe early; that is not an error.
        let _ = stdin.write_all(text.as_bytes());
    }
    let (lines, output) = std::sync::mpsc::channel::<String>();
    let stdout = child.stdout.take().context("No output from the AI tool")?;
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = std::io::Read::read_to_string(&mut stderr, &mut text);
        }
        text
    });
    let started = Instant::now();
    let mut answer = String::new();
    let status = loop {
        while let Ok(line) = output.try_recv() {
            let piece = format!("{line}\n");
            on_text(&piece);
            answer.push_str(&piece);
        }
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Stopped");
        }
        if started.elapsed() > TIME_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            bail!("The AI tool took longer than 15 minutes and was stopped");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    std::thread::sleep(Duration::from_millis(50));
    while let Ok(line) = output.try_recv() {
        let piece = format!("{line}\n");
        on_text(&piece);
        answer.push_str(&piece);
    }
    let errors = errors.join().unwrap_or_default();
    let changed = LabelDocument::load(&label).ok().filter(|new| new != doc);
    // Copilot still answers when its organization blocks MCP servers, but without
    // ThermalPrint's tools it can't change the label.
    if changed.is_none()
        && format!("{errors}\n{answer}")
            .to_lowercase()
            .contains(MCP_BLOCKED)
    {
        return Err(McpBlocked.into());
    }
    if !status.success() {
        let errors = strip_colors(&errors);
        let tail: String = errors
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "The AI tool stopped with {status}.{}",
            if tail.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", tail.trim())
            }
        );
    }
    Ok((answer.trim().to_owned(), changed))
}

/// Remove terminal color codes (such as `ESC[31m`) that tools write into their errors.
fn strip_colors(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                // Parameters and spacing come first; one letter (or similar) ends the code.
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The command that signs in to a known AI tool, for a terminal window. Claude Code,
/// Codex, Antigravity CLI and GitHub Copilot CLI have a login command; Gemini CLI asks to sign in when it first
/// starts.
pub fn sign_in_words(command: &str) -> Option<Vec<String>> {
    let words = split(command);
    let program = words.first()?.clone();
    let name = Path::new(&program)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    match name.as_str() {
        "codex" | "copilot" => Some(vec![program, "login".into()]),
        "claude" => Some(vec![program, "auth".into(), "login".into()]),
        "agy" => Some(vec![program, "login".into()]),
        "gemini" => Some(vec![program]),
        _ => None,
    }
}

/// Models to offer for a known AI tool. Claude Code takes these aliases for its latest
/// models, and GitHub Copilot CLI lets Copilot pick with `auto`; for the others the app's
/// own default or a typed name is used.
pub fn suggested_models(command: &str) -> &'static [&'static str] {
    match tool(command).as_deref() {
        Some("claude") => &["opus", "sonnet", "haiku"],
        Some("copilot") => &["auto"],
        _ => &[],
    }
}

/// The name of the tool a command runs, such as `claude`, `codex` or `agy`.
pub fn tool(command: &str) -> Option<String> {
    let words = split(command);
    Some(
        Path::new(words.first()?)
            .file_stem()?
            .to_string_lossy()
            .to_lowercase(),
    )
}

/// The words that choose `model` for a known tool, added after its command.
pub fn model_words(command: &str, model: &str) -> Vec<String> {
    let model = model.trim();
    if model.is_empty() {
        return vec![];
    }
    match tool(command).as_deref() {
        Some("claude") | Some("agy") | Some("copilot") => vec!["--model".into(), model.into()],
        Some("codex") | Some("gemini") => vec!["-m".into(), model.into()],
        _ => vec![],
    }
}

/// Whether an AI tool's error says it is not signed in.
pub fn looks_signed_out(error: &str) -> bool {
    let lower = error.to_lowercase();
    [
        "not logged in",
        "log in",
        "login",
        "sign in",
        "signed in",
        "authenticat",
        "unauthorized",
        "401",
        "credential",
        "oauth",
        "api key",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

/// Whether the error is Google turning away Gemini CLI's personal Google sign-in, which it
/// stopped serving in June 2026 (Antigravity CLI replaced it). Its message names an
/// authentication page, so it would otherwise read as "not signed in", and signing in again
/// can't fix it.
pub fn google_sign_in_retired(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("no longer supported for gemini code assist")
        || lower.contains("unsupported_client")
}

/// Opens a terminal window that runs the tool's sign-in, so the person can finish it
/// there (it may open their browser). The window stays open until they press Enter.
pub fn open_sign_in(command: &str) -> Result<()> {
    let words = sign_in_words(command).context(
        "ThermalPrint doesn't know how this AI tool signs in. Open a terminal and sign in there",
    )?;
    let program = resolve(&words[0]);
    let args = &words[1..];
    #[cfg(windows)]
    {
        let mut process = Command::new("cmd.exe");
        process
            .env("PATH", search_path())
            .args(["/D", "/C", "start", "", "cmd.exe", "/K"])
            .arg(&program)
            .args(args);
        process
            .spawn()
            .map(drop)
            .map_err(|e| anyhow!("Cannot open a terminal: {e}"))
    }
    #[cfg(not(windows))]
    {
        let (line, script) = sign_in_script(&program, args, search_path());
        #[cfg(target_os = "macos")]
        {
            // Only the message for a missing terminal, elsewhere, shows the command line.
            let _ = line;
            let apple = script.replace('\\', "\\\\").replace('"', "\\\"");
            Command::new("osascript")
                .arg("-e")
                .arg(format!(
                    "tell application \"Terminal\" to do script \"{apple}\""
                ))
                .arg("-e")
                .arg("tell application \"Terminal\" to activate")
                .spawn()
                .map(drop)
                .map_err(|e| anyhow!("Cannot open Terminal: {e}"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let terminals: [(&str, &[&str]); 9] = [
                ("x-terminal-emulator", &["-e"]),
                ("gnome-terminal", &["--"]),
                ("konsole", &["-e"]),
                ("xfce4-terminal", &["-x"]),
                ("kgx", &["--"]),
                ("kitty", &[]),
                ("alacritty", &["-e"]),
                ("foot", &[]),
                ("xterm", &["-e"]),
            ];
            for (terminal, flags) in terminals {
                let started = Command::new(terminal)
                    .args(flags)
                    .args(["sh", "-c", &script])
                    .stdin(Stdio::null())
                    .spawn();
                if started.is_ok() {
                    return Ok(());
                }
            }
            bail!("ThermalPrint couldn't find a terminal app. Open a terminal and run: {line}")
        }
    }
}

/// The command line a terminal runs to sign in, and the whole script around it. The script
/// sets PATH first: a terminal opened by an app started from the Dock or a desktop launcher
/// has only the system folders, and tools such as Gemini CLI are scripts that need `node`
/// from the same folders the tool was found in.
#[cfg(not(windows))]
fn sign_in_script(program: &Path, args: &[String], path: &OsString) -> (String, String) {
    fn quote(word: &str) -> String {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
    let line = std::iter::once(program.to_string_lossy().into_owned())
        .chain(args.iter().cloned())
        .map(|w| quote(&w))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!(
        "PATH={}; export PATH; {line}; echo; printf 'Press Enter to close this window. '; read _",
        quote(&path.to_string_lossy())
    );
    (line, script)
}

/// Test connection for a command line tool: run it with `--version` to show it is installed
/// and, for Claude Code, ask whether someone is signed in.
pub fn check(command: &str) -> Result<String> {
    let words = split(command);
    ensure!(
        !words.is_empty(),
        "Enter the command that runs the AI tool in AI settings"
    );
    let program = resolve(&words[0]);
    if let Some(snap) = confined_snap(&program, Path::new("/")) {
        return Err(ConfinedSnap(snap).into());
    }
    let limit = Duration::from_secs(30);
    let (status, out) = output(&program, &["--version"], limit)?;
    ensure!(
        status.success(),
        "{} --version stopped with {status}",
        program.display()
    );
    // Versions without `auth status` answer with something other than this JSON.
    if tool(command).as_deref() == Some("claude")
        && let Ok((_, answer)) = output(&program, &["auth", "status"], limit)
        && serde_json::from_str::<serde_json::Value>(&answer)
            .ok()
            .and_then(|status| status["loggedIn"].as_bool())
            == Some(false)
    {
        return Err(SignedOut.into());
    }
    // `agy login --status` exits 1 when nobody is signed in.
    if tool(command).as_deref() == Some("agy")
        && let Ok((status, _)) = output(&program, &["login", "--status"], limit)
        && status.code() == Some(1)
    {
        return Err(SignedOut.into());
    }
    Ok(out.lines().next().unwrap_or("").trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copilot_preset() -> &'static str {
        PRESETS
            .iter()
            .find(|(name, _)| *name == "GitHub Copilot")
            .unwrap()
            .1
    }

    #[test]
    fn a_chosen_model_goes_to_each_tool_in_its_own_words() {
        assert_eq!(model_words(PRESETS[0].1, "opus"), vec!["--model", "opus"]);
        assert_eq!(model_words(PRESETS[1].1, "gpt-x"), vec!["-m", "gpt-x"]);
        assert_eq!(model_words(PRESETS[2].1, " g "), vec!["--model", "g"]);
        assert_eq!(model_words("gemini --yolo", "g"), vec!["-m", "g"]);
        assert_eq!(
            model_words(copilot_preset(), "auto"),
            vec!["--model", "auto"]
        );
        assert!(model_words(PRESETS[0].1, "").is_empty());
        assert!(model_words("my-ai", "x").is_empty());
    }

    #[test]
    fn known_tools_have_a_sign_in_and_errors_that_need_one_are_recognised() {
        assert_eq!(sign_in_words(PRESETS[1].1).unwrap()[1], "login");
        assert_eq!(
            sign_in_words(PRESETS[0].1).unwrap(),
            vec!["claude", "auth", "login"]
        );
        assert_eq!(sign_in_words("/usr/local/bin/gemini -y").unwrap().len(), 1);
        assert_eq!(sign_in_words(PRESETS[2].1).unwrap(), vec!["agy", "login"]);
        let agy = split(PRESETS[2].1);
        assert_eq!(agy[3], "-p");
        assert_eq!(agy[4], "Read the file {request_file} and do what it asks.");
        assert_eq!(
            sign_in_words(copilot_preset()).unwrap(),
            vec!["copilot", "login"]
        );
        // GitHub Copilot CLI's answer when nobody is signed in.
        assert!(looks_signed_out(
            "Error: No authentication information found."
        ));
        assert!(sign_in_words("my-ai --flag").is_none());
        assert!(looks_signed_out("Error: Not logged in. Please run /login"));
        assert!(looks_signed_out("401 Unauthorized"));
        let retired = "An unexpected critical error occurred: This client is no longer supported for Gemini Code Assist for individuals. To continue using Gemini, please migrate to the Antigravity suite of products: https://antigravity.google";
        assert!(google_sign_in_retired(retired));
        assert!(google_sign_in_retired("error: UNSUPPORTED_CLIENT"));
        assert!(!google_sign_in_retired(
            "Error: Not logged in. Please run /login"
        ));
        assert!(!looks_signed_out(
            "The AI tool took longer than 15 minutes and was stopped"
        ));
    }

    #[test]
    fn commands_split_into_words_and_keep_single_quotes() {
        assert_eq!(
            split(r#"claude -p "a b"  c"#),
            vec!["claude", "-p", "a b", "c"]
        );
        let codex = split(PRESETS[1].1);
        assert!(codex.contains(&"mcp_servers.thermalprint.args=['mcp','--services']".to_owned()));
        // Codex commands saved by older versions get the connected services too.
        let old = PRESETS[1].1.replace("['mcp','--services']", "['mcp']");
        assert_eq!(with_services(&old), PRESETS[1].1);
        assert_eq!(with_services(PRESETS[1].1), PRESETS[1].1);
        assert_eq!(split(r#""""#), vec![""]);
    }

    #[cfg(unix)]
    #[test]
    fn a_tool_reads_the_request_and_its_changes_come_back() {
        let dir = tempfile::tempdir().unwrap();
        // A stand-in "AI tool": it echoes a line and renames the label in the file.
        let script = dir.path().join("fake-ai");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat > /dev/null\necho 'Renamed the label.'\nsed -i.bak 's/\"title\": *\"[^\"]*\"/\"title\": \"Renamed\"/' label.thermalprint\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let doc = LabelDocument::blank(50., 25.);
        let mut streamed = String::new();
        let (answer, changed) = run(
            &format!("{} {{label}}", script.display()),
            "",
            &doc,
            "rename it",
            &[],
            "",
            &mut |t| streamed.push_str(t),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(answer, "Renamed the label.");
        assert_eq!(streamed, "Renamed the label.\n");
        assert_eq!(changed.unwrap().title, "Renamed");
    }

    /// Runs the real Antigravity CLI preset on a blank label. Needs `agy` installed and
    /// signed in: `cargo test --lib antigravity_end_to_end -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn antigravity_end_to_end() {
        let doc = LabelDocument::blank(50., 25.);
        let mut streamed = String::new();
        let result = run(
            PRESETS[2].1,
            "",
            &doc,
            "Add a text object that says HELLO in the middle of the label.",
            &[],
            "",
            &mut |t| streamed.push_str(t),
            &AtomicBool::new(false),
        );
        println!("output:\n{streamed}\nresult: {result:?}");
        let (_, changed) = result.unwrap();
        let changed = changed.expect("the label did not change");
        assert!(serde_json::to_string(&changed).unwrap().contains("HELLO"));
    }

    #[cfg(unix)]
    #[test]
    fn the_sign_in_window_finds_node_next_to_the_tool() {
        let dir = tempfile::tempdir().unwrap();
        // A stand-in `gemini` that, like the real one, starts with `#!/usr/bin/env node`;
        // the `node` here is only in the tool's own folder, not on the system PATH.
        let node = dir.path().join("node");
        std::fs::write(&node, "#!/bin/sh\necho signed in with node\n").unwrap();
        let gemini = dir.path().join("gemini");
        std::fs::write(&gemini, "#!/usr/bin/env node\n").unwrap();
        for file in [&node, &gemini] {
            std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        }
        let path =
            std::env::join_paths([dir.path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let (line, script) = sign_in_script(&gemini, &[], &path);
        assert_eq!(line, format!("'{}'", gemini.display()));
        let out = Command::new("/bin/sh")
            .args(["-c", &script])
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert!(out.contains("signed in with node"), "{out}");
        assert!(out.contains("Press Enter to close this window."), "{out}");
    }

    #[cfg(unix)]
    #[test]
    fn a_request_to_antigravity_signed_out_stops_at_once() {
        let dir = tempfile::tempdir().unwrap();
        // A stand-in `agy` that is signed out, and would hang like the real one otherwise.
        let agy = dir.path().join("agy");
        std::fs::write(
            &agy,
            "#!/bin/sh\nif [ \"$1 $2\" = 'login --status' ]; then exit 1; fi\nsleep 600\n",
        )
        .unwrap();
        std::fs::set_permissions(&agy, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let command = PRESETS[2].1.replacen("agy", &agy.display().to_string(), 1);
        let started = Instant::now();
        let error = run(
            &command,
            "",
            &LabelDocument::blank(50., 25.),
            "x",
            &[],
            "",
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(error.is::<SignedOut>(), "{error}");
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[cfg(unix)]
    #[test]
    fn gemini_cli_is_told_the_label_folder_is_trusted() {
        // A stand-in that fails like Gemini CLI does in a folder nobody trusted.
        let command = "sh -c \"cat > /dev/null; [ x$GEMINI_CLI_TRUST_WORKSPACE = xtrue ] && echo trusted || exit 55\"";
        let doc = LabelDocument::blank(50., 25.);
        let (answer, changed) = run(
            command,
            "",
            &doc,
            "x",
            &[],
            "",
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(answer, "trusted");
        assert!(changed.is_none());
    }

    #[test]
    fn terminal_colors_are_removed_from_errors() {
        assert_eq!(
            strip_colors("\u{1b}[31mGemini CLI is not running\u{1b}[0m here"),
            "Gemini CLI is not running here"
        );
        assert_eq!(strip_colors("plain [31m"), "plain [31m");
    }

    #[cfg(unix)]
    #[test]
    fn github_copilot_gets_the_mcp_server_file_and_the_model() {
        let dir = tempfile::tempdir().unwrap();
        // A stand-in `copilot`: it prints its words and the MCP server file it was given.
        let copilot = dir.path().join("copilot");
        std::fs::write(
            &copilot,
            "#!/bin/sh\ncat > /dev/null\necho \"$@\"\nfor w in \"$@\"; do case \"$w\" in @*) cat \"${w#@}\";; esac; done\n",
        )
        .unwrap();
        std::fs::set_permissions(
            &copilot,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let command = copilot_preset().replacen("copilot", &copilot.display().to_string(), 1);
        let (answer, changed) = run(
            &command,
            "auto",
            &LabelDocument::blank(50., 25.),
            "x",
            &[],
            "",
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(changed.is_none());
        let words = answer.lines().next().unwrap();
        assert!(words.contains("--allow-tool=thermalprint"), "{words}");
        assert!(words.ends_with("--model auto"), "{words}");
        assert!(!words.contains("{mcp_config}"), "{words}");
        let config: serde_json::Value =
            serde_json::from_str(answer.split_once('\n').unwrap().1).unwrap();
        let server = &config["mcpServers"]["thermalprint"];
        assert_eq!(server["type"], "stdio");
        assert_eq!(server["args"], json!(["mcp", "--services"]));
    }

    #[cfg(unix)]
    #[test]
    fn confined_snap_tools_are_recognised() {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("snap/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let meta = |snap: &str, confinement: &str| {
            let dir = root.path().join("snap").join(snap).join("current/meta");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("snap.yaml"),
                format!("name: {snap}\n{confinement}"),
            )
            .unwrap();
        };
        let link = |from: &str, to: &str| std::os::unix::fs::symlink(to, bin.join(from)).unwrap();
        // An alias, as the unofficial copilot-cli Snap sets up.
        meta("copilot-cli", "confinement: strict\n");
        link("copilot", "copilot-cli.copilot");
        // A Snap's own command, with the default (strict) confinement.
        meta("gemini", "");
        link("gemini", "/usr/bin/snap");
        // A classic Snap, which sees the whole system.
        meta("codex", "confinement: classic\n");
        link("codex", "/usr/bin/snap");
        let found = |name: &str| confined_snap(&bin.join(name), root.path());
        assert_eq!(found("copilot").as_deref(), Some("copilot-cli"));
        assert_eq!(found("gemini").as_deref(), Some("gemini"));
        assert_eq!(found("codex"), None);
        assert_eq!(
            confined_snap(Path::new("/usr/local/bin/copilot"), root.path()),
            None
        );
    }

    #[test]
    fn classic_github_tokens_are_kept_from_copilot() {
        let mut process = Command::new("copilot");
        drop_classic_tokens(&mut process, |name| {
            Some(
                if name == "GH_TOKEN" {
                    "ghp_abc"
                } else {
                    "github_pat_x"
                }
                .into(),
            )
        });
        let envs: Vec<_> = process.get_envs().collect();
        assert_eq!(envs, vec![(std::ffi::OsStr::new("GH_TOKEN"), None)]);
    }

    #[cfg(unix)]
    #[test]
    fn copilot_blocked_from_mcp_servers_by_its_organization_says_so() {
        let doc = LabelDocument::blank(50., 25.);
        let blocked = run(
            "sh -c \"cat > /dev/null; echo 'Third-party MCP servers are disabled by your organization''s Copilot policy.' >&2; echo 'I could not reach the tool.'\"",
            "",
            &doc,
            "x",
            &[],
            "",
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(blocked.is::<McpBlocked>(), "{blocked:#}");
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_tool_name_is_found_outside_the_apps_own_path() {
        let found = resolve("sh");
        assert!(found.is_absolute(), "{}", found.display());
        assert_eq!(
            resolve("no-such-ai-tool-here"),
            PathBuf::from("no-such-ai-tool-here")
        );
        assert_eq!(resolve("/opt/x/claude"), PathBuf::from("/opt/x/claude"));
    }

    #[cfg(unix)]
    #[test]
    fn connect_reports_claude_code_signed_out_only_when_it_says_so() {
        let dir = tempfile::tempdir().unwrap();
        // A stand-in `claude` whose `auth status` answer is the second argument's file.
        let claude = dir.path().join("claude");
        let answer = dir.path().join("answer");
        std::fs::write(
            &claude,
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '9.9.9 (Claude Code)'; else cat '{}'; fi\n",
                answer.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let command = format!("{} -p", claude.display());
        for (status, signed_out) in [
            (r#"{"loggedIn": false}"#, true),
            (r#"{"loggedIn": true}"#, false),
            ("error: unknown command 'auth'", false),
        ] {
            std::fs::write(&answer, status).unwrap();
            let result = check(&command);
            assert_eq!(
                result.as_ref().err().is_some_and(|e| e.is::<SignedOut>()),
                signed_out,
                "{status}: {result:?}"
            );
            if !signed_out {
                assert_eq!(result.unwrap(), "9.9.9 (Claude Code)");
            }
        }
        // Only Claude Code is asked; another tool with the same answer is not.
        std::fs::write(&answer, r#"{"loggedIn": false}"#).unwrap();
        let other = dir.path().join("other-ai");
        std::fs::copy(&claude, &other).unwrap();
        assert!(check(&other.display().to_string()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_or_failing_tool_explains_itself() {
        let doc = LabelDocument::blank(50., 25.);
        let stop = AtomicBool::new(false);
        let missing = run(
            "no-such-ai-tool-here",
            "",
            &doc,
            "x",
            &[],
            "",
            &mut |_| {},
            &stop,
        )
        .unwrap_err();
        assert!(missing.is::<NotFound>(), "{missing}");
        assert!(!looks_signed_out(&format!("{missing:#}")), "{missing:#}");
        let failing = run(
            "sh -c \"echo nope >&2; exit 3\"",
            "",
            &doc,
            "x",
            &[],
            "",
            &mut |_| {},
            &stop,
        )
        .unwrap_err();
        assert!(failing.to_string().contains("nope"), "{failing}");
        let colored = run(
            "sh -c \"printf '\\033[31mnot trusted\\033[0m' >&2; exit 55\"",
            "",
            &doc,
            "x",
            &[],
            "",
            &mut |_| {},
            &stop,
        )
        .unwrap_err()
        .to_string();
        assert!(colored.ends_with(" not trusted"), "{colored:?}");
        assert!(check("no-such-ai-tool-here").unwrap_err().is::<NotFound>());
    }
}
