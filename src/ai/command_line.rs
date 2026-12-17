//! Using an AI command line tool that is already installed and signed in on this computer
//! (Claude Code, Codex, Gemini CLI, or another) instead of an API key. ThermalPrint saves
//! the open label to a private temporary folder, starts the tool there with ThermalPrint's
//! own MCP server (`thermalprint mcp`) connected, sends the request on standard input, and
//! reads the label back when the tool finishes. The tool runs as an ordinary program the
//! person installed; ThermalPrint adds no helper program of its own.
use crate::design::LabelDocument;
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Ready-made commands for the common tools. `{mcp_config}` is a file that connects
/// ThermalPrint's MCP server, `{thermalprint}` is the ThermalPrint command and `{label}` is
/// the label file. Gemini CLI reads the server from `.gemini/settings.json` in the folder it
/// runs in, which ThermalPrint writes too.
pub const PRESETS: [(&str, &str); 3] = [
    (
        "Claude Code",
        "claude -p --mcp-config {mcp_config} --strict-mcp-config --allowedTools mcp__thermalprint",
    ),
    (
        "Codex CLI",
        "codex exec --skip-git-repo-check -c mcp_servers.thermalprint.command='{thermalprint}' -c mcp_servers.thermalprint.args=['mcp'] -",
    ),
    (
        "Gemini CLI",
        "gemini --allowed-mcp-server-names thermalprint",
    ),
];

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

/// Find a program on PATH the way a terminal would, including `.cmd` scripts on Windows.
fn resolve(program: &str) -> PathBuf {
    let path = Path::new(program);
    if path.components().count() > 1 || !cfg!(windows) {
        return path.to_path_buf();
    }
    if path.extension().is_some() {
        return path.to_path_buf();
    }
    let dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    for dir in dirs {
        for ext in ["exe", "cmd", "bat"] {
            let candidate = dir.join(format!("{program}.{ext}"));
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    path.to_path_buf()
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
    let words = split(command);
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
    let server = json!({"command": thermalprint, "args": ["mcp"]});
    let mcp_config = dir.path().join("mcp.json");
    std::fs::write(
        &mcp_config,
        serde_json::to_vec_pretty(&json!({"mcpServers": {"thermalprint": server}}))?,
    )?;
    let gemini = dir.path().join(".gemini");
    std::fs::create_dir_all(&gemini)?;
    let mut trusted = server.clone();
    trusted["trust"] = json!(true);
    std::fs::write(
        gemini.join("settings.json"),
        serde_json::to_vec_pretty(&json!({"mcpServers": {"thermalprint": trusted}}))?,
    )?;
    let values = [
        ("thermalprint", thermalprint.as_path()),
        ("label", label.as_path()),
        ("mcp_config", mcp_config.as_path()),
    ];
    let program = resolve(&fill(&words[0], &values));
    let mut args: Vec<String> = words[1..].iter().map(|w| fill(w, &values)).collect();
    // Codex reads the request from "-" at the end, so the model goes before that.
    let at = if args.last().is_some_and(|a| a == "-") {
        args.len() - 1
    } else {
        args.len()
    };
    args.splice(at..at, model_words(command, model));
    let script = program
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut process = if script {
        let mut c = Command::new("cmd.exe");
        c.arg("/D").arg("/C").arg(&program).args(&args);
        c
    } else {
        let mut c = Command::new(&program);
        c.args(&args);
        c
    };
    process
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        process.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = process.spawn().map_err(|e| {
        anyhow!(
            "Cannot start {}: {e}. Install the tool and sign in to it in a terminal first, or give its full path in AI settings",
            program.display()
        )
    })?;
    // Attached files are copied next to the label, where the tool may read them.
    let folder = dir.path().join("attachments");
    let mut files = Vec::new();
    for (index, file) in attachments.iter().enumerate() {
        std::fs::create_dir_all(&folder)?;
        let copy = folder.join(format!("{}-{}", index + 1, file.name));
        if std::fs::copy(&file.path, &copy).is_ok() {
            files.push(copy);
        }
    }
    let text = prompt(&label, request, &files, transcript, doc);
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
    if !status.success() {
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
    let changed = LabelDocument::load(&label).ok().filter(|new| new != doc);
    Ok((answer.trim().to_owned(), changed))
}

/// The command that signs in to a known AI tool, for a terminal window. Codex has a
/// login command; Claude Code and Gemini CLI ask to sign in when they first start
/// (and Claude Code takes `/login` later).
pub fn sign_in_words(command: &str) -> Option<Vec<String>> {
    let words = split(command);
    let program = words.first()?.clone();
    let name = Path::new(&program)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    match name.as_str() {
        "codex" => Some(vec![program, "login".into()]),
        "claude" | "gemini" => Some(vec![program]),
        _ => None,
    }
}

/// Models to offer for a known AI tool. Claude Code takes these aliases for its latest
/// models; for the others the app's own default or a typed name is used.
pub fn suggested_models(command: &str) -> &'static [&'static str] {
    match tool(command).as_deref() {
        Some("claude") => &["opus", "sonnet", "haiku"],
        _ => &[],
    }
}

/// The name of the tool a command runs, such as `claude`, `codex` or `gemini`.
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
        Some("claude") => vec!["--model".into(), model.into()],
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
        fn quote(word: &str) -> String {
            format!("'{}'", word.replace('\'', "'\\''"))
        }
        let line = std::iter::once(program.to_string_lossy().into_owned())
            .chain(args.iter().cloned())
            .map(|w| quote(&w))
            .collect::<Vec<_>>()
            .join(" ");
        let script = format!("{line}; echo; printf 'Press Enter to close this window. '; read _");
        #[cfg(target_os = "macos")]
        {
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

/// Test connection for a command line tool: run it with `--version` to show it is installed.
pub fn check(command: &str) -> Result<String> {
    let words = split(command);
    ensure!(
        !words.is_empty(),
        "Enter the command that runs the AI tool in AI settings"
    );
    let program = resolve(&words[0]);
    let script = program
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut process = if script {
        let mut c = Command::new("cmd.exe");
        c.arg("/D").arg("/C").arg(&program);
        c
    } else {
        Command::new(&program)
    };
    process
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x0800_0000);
    }
    let mut child = process.spawn().map_err(|e| {
        anyhow!(
            "Cannot start {}: {e}. Install the tool and sign in to it in a terminal first, or give its full path",
            program.display()
        )
    })?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut out = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
            }
            ensure!(
                status.success(),
                "{} --version stopped with {status}",
                program.display()
            );
            return Ok(out.lines().next().unwrap_or("").trim().to_owned());
        }
        if started.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            bail!("{} did not answer within 30 seconds", program.display());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_model_goes_to_each_tool_in_its_own_words() {
        assert_eq!(model_words(PRESETS[0].1, "opus"), vec!["--model", "opus"]);
        assert_eq!(model_words(PRESETS[1].1, "gpt-x"), vec!["-m", "gpt-x"]);
        assert_eq!(model_words(PRESETS[2].1, " g "), vec!["-m", "g"]);
        assert!(model_words(PRESETS[0].1, "").is_empty());
        assert!(model_words("my-ai", "x").is_empty());
    }

    #[test]
    fn known_tools_have_a_sign_in_and_errors_that_need_one_are_recognised() {
        assert_eq!(sign_in_words(PRESETS[1].1).unwrap()[1], "login");
        assert_eq!(sign_in_words(PRESETS[0].1).unwrap(), vec!["claude"]);
        assert_eq!(sign_in_words("/usr/local/bin/gemini -y").unwrap().len(), 1);
        assert!(sign_in_words("my-ai --flag").is_none());
        assert!(looks_signed_out("Error: Not logged in. Please run /login"));
        assert!(looks_signed_out("401 Unauthorized"));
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
        assert!(codex.contains(&"mcp_servers.thermalprint.args=['mcp']".to_owned()));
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
        assert!(
            missing.to_string().contains("Install the tool"),
            "{missing}"
        );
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
        assert!(check("no-such-ai-tool-here").is_err());
    }
}
