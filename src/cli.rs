//! `thermalprint COMMAND …`: the app's features from a terminal or a script, and the MCP
//! server for AI apps. Running `thermalprint` with no command, or with a file to open, still
//! starts the app as before.
use crate::commands::{self, FolderOptions, JobOptions, NewDesign, NewObject};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
};

/// A command: its name, other names, what it takes, and its help.
struct Command {
    name: &'static str,
    aliases: &'static [&'static str],
    usage: &'static str,
    summary: &'static str,
    details: &'static str,
}

const JOB_FLAGS: &str = "\
Printer and paper:
  -p, --printer NAME      Printer name, or a unique part of it. Default: the printer
                          chosen in the app, then the system default printer.
  -m, --media CODE        Printer media, as `thermalprint printers` lists it, or Custom.
                          Default: the media that matches the label size.
  -n, --copies N          Copies of each label, 1 to 999. Default 1.
      --dpi N             Resolution: 203, 300 or 600. Default: the printer's saved value.
      --size WxH          Label size for PDFs and images, such as 4x6in or 100x150mm.
      --stock PRODUCT     Label stock by product number, such as DK-1201 or \"Avery 5160\".
                          Sheet stock prints designs several to a page.
      --profile NAME      A stock profile saved in the app for this printer.
      --no-footer         Leave out the footer message and QR code set in the app.
      --dry-run           Check everything and report what would print; send nothing.
PDF, image and ZPL files:
      --pages LIST        Pages to print: all (default), 2, 1-3, 1,4.
      --crop MODE         auto (default), full, or x,y,w,h as fractions of the page.
      --straighten MODE   Level a crooked page before cropping: auto (default with an
                          automatic crop), off, or degrees clockwise such as -3.5 or 90.
                          With x,y,w,h, the fractions are of the straightened page.
      --rotate DEGREES    0, 90, 180 or 270.
      --scale MODE        fit (default), actual, or a percentage such as 85.
      --force             Print even when the automatic crop is unsure.
Designs (.thermalprint files):
      --set NAME=VALUE    Fill a ${NAME} placeholder. Repeat for each one.
      --data FILE         CSV, TSV, Excel or LibreOffice file: one label per row.
      --sheet NAME        The worksheet to read. Default: the first one.
      --rows LIST         Rows of the data file to print, such as 1-20. Default: all.
      --count N           Print N labels, counting ${serial} up.
      --serial-start N    The first serial number. Default: the one saved in the design.
      --keep-serial       Do not save the next serial number into the design file.
      --raw LANGUAGE      Send zpl or tspl printer commands instead of a picture.";

const COMMANDS: &[Command] = &[
    Command {
        name: "print",
        aliases: &[],
        usage: "thermalprint print FILE... [OPTIONS]",
        summary: "Print shipping labels, images, ZPL files or label designs",
        details: "PDFs, images (PNG, JPEG, TIFF, BMP, WebP) and ZPL files are cropped to the label\n\
and fitted to the media, as in Import & Convert. Designs print as in the Label\n\
Designer, with placeholders, data files, serial numbers and the footer. Every label is\n\
checked before the first one is sent. Prints are added to the app's print history.\n\n\
Examples:\n\
  thermalprint print label.pdf\n\
  thermalprint print *.pdf --printer Zebra --copies 2\n\
  thermalprint print order.pdf --pages 2 --crop full --size 4x6in\n\
  thermalprint print badge.thermalprint --set name=\"Ana Rivera\"\n\
  thermalprint print product.thermalprint --data products.xlsx --sheet Labels\n\
  thermalprint print asset.thermalprint --count 50 --serial-start 1001\n\
  thermalprint print address.thermalprint --stock \"Avery 5160\" --count 30",
    },
    Command {
        name: "preview",
        aliases: &[],
        usage: "thermalprint preview FILE [-o IMAGE.png] [OPTIONS]",
        summary: "Save a picture of a label as it will print, without printing",
        details: "Takes the same options as print (only the first label is shown). Without -o the\n\
picture is saved in the temporary folder and its path is shown.",
    },
    Command {
        name: "export",
        aliases: &["save"],
        usage: "thermalprint export FILE -o OUTPUT [OPTIONS]",
        summary: "Save labels as PNG, PDF, SVG, ZPL or TSPL files",
        details: "The output's extension chooses the format. Several labels (pages, rows or a\n\
count) are saved as OUTPUT-1.png, OUTPUT-2.png and so on. Takes the same options as print.\n\n\
Examples:\n\
  thermalprint export label.pdf -o label-4x6.pdf --size 4x6in\n\
  thermalprint export badge.thermalprint -o badge.zpl --set name=Ana",
    },
    Command {
        name: "printers",
        aliases: &["list-printers"],
        usage: "thermalprint printers",
        summary: "List printers with their media, resolutions and saved settings",
        details: "",
    },
    Command {
        name: "status",
        aliases: &["jobs"],
        usage: "thermalprint status [--printer NAME]",
        summary: "Show a printer's state and the jobs waiting in its queue",
        details: "",
    },
    Command {
        name: "info",
        aliases: &["inspect"],
        usage: "thermalprint info FILE",
        summary: "Describe a label file: pages, size, crop, recipient, placeholders",
        details: "",
    },
    Command {
        name: "ship-to",
        aliases: &[],
        usage: "thermalprint ship-to FILE",
        summary: "Read the recipient's name from a shipping label",
        details: "Shows the name and the file name that \"Name processed labels by date and\n\
recipient\" would give the label.",
    },
    Command {
        name: "stock",
        aliases: &[],
        usage: "thermalprint stock [QUERY]",
        summary: "Find label stock by product number, brand, use or size",
        details: "Examples:\n  thermalprint stock dk1201\n  thermalprint stock avery address\n  thermalprint stock 4x6",
    },
    Command {
        name: "templates",
        aliases: &[],
        usage: "thermalprint templates",
        summary: "List the built-in templates and your saved templates",
        details: "",
    },
    Command {
        name: "new",
        aliases: &["create"],
        usage: "thermalprint new OUTPUT.thermalprint [OPTIONS]",
        summary: "Create a label design you can print or open in the Label Designer",
        details: "Options:\n\
      --template NAME     A built-in template by name or number, or a saved template.\n\
      --stock PRODUCT     Size, shape and rotation from label stock.\n\
      --size WxH          A label size such as 2x1in or 50x25mm.\n\
      --title TEXT        The label's name.\n\
      --text TEXT         Add text. Repeat to add more lines.\n\
      --barcode [TYPE:]DATA  Add a barcode: code128 (default), code39, code93, ean13,\n\
                          ean8, upca, itf, codabar, datamatrix, gs1-128, gs1-datamatrix.\n\
      --qr DATA           Add a QR code.\n\
      --overwrite         Replace an existing file.\n\
Objects are stacked down the label in the order given; text shrinks to fit. Use\n\
${name} in text or codes for a value given when printing, and ${serial} or ${date}.\n\n\
Example:\n\
  thermalprint new shelf.thermalprint --stock DK-1201 --text \"Shelf ${row}\" --barcode SHELF-${row}",
    },
    Command {
        name: "quick",
        aliases: &[],
        usage: "thermalprint quick [--text T] [--barcode D] [--qr D] [OPTIONS]",
        summary: "Print a simple text, barcode or QR label in one step",
        details: "Takes --template, --stock, --size and --title as for new, and the print options.\n\
Add --save-as FILE.thermalprint to keep the design.\n\n\
Example:\n\
  thermalprint quick --text \"FRAGILE\" --size 4x2in --copies 10",
    },
    Command {
        name: "history",
        aliases: &[],
        usage: "thermalprint history [--limit N]",
        summary: "List recent prints, newest first, numbered for reprint",
        details: "",
    },
    Command {
        name: "reprint",
        aliases: &[],
        usage: "thermalprint reprint NUMBER [--dry-run]",
        summary: "Print a label from the history again with the same settings",
        details: "NUMBER is the number `thermalprint history` shows; 1 is the newest. A label whose\n\
file changed since it printed is refused.",
    },
    Command {
        name: "process",
        aliases: &[],
        usage: "thermalprint process FOLDER [OPTIONS]",
        summary: "Print every label in a folder once, then stop",
        details: "Follows the app's rules for automatic printing: only one-page labels whose crop\n\
needs no review, never a label already printed automatically, and at most the app's\n\
labels-per-minute limit. Options:\n\
      --move / --no-move      Move printed labels into FOLDER/Processed. Default: the\n\
                              app's setting.\n\
      --rename / --no-rename  Name moved labels <date>_<ship-to name>. Default: the\n\
                              app's setting.\n\
      --pattern GLOBS         Only files whose names match, such as \"label*.pdf, *.zpl\".\n\
      --allow-duplicates      Print labels that printed automatically before.\n\
      --per-minute N          Most labels per minute, 1 to 60.\n\
and the printer options of print (--printer, --media, --size, --copies, --dry-run, ...).",
    },
    Command {
        name: "watch",
        aliases: &[],
        usage: "thermalprint watch FOLDER [OPTIONS]",
        summary: "Keep printing labels as they arrive in a folder, until stopped",
        details: "Takes the options of process, and --include-existing to print the labels already in\n\
the folder first. Stop with Ctrl+C. Do not run it on the folder the app itself prints\n\
from automatically.",
    },
    Command {
        name: "align-test",
        aliases: &["alignment-test", "calibrate"],
        usage: "thermalprint align-test [--printer NAME] [--media CODE] [--dry-run]",
        summary: "Print the alignment test page",
        details: "",
    },
    Command {
        name: "settings",
        aliases: &["config"],
        usage: "thermalprint settings",
        summary: "Show the settings the commands start from",
        details: "Commands read the app's settings but never change them.",
    },
    Command {
        name: "mcp",
        aliases: &["mcp-server"],
        usage: "thermalprint mcp [--services]",
        summary: "Run the MCP server so AI apps can use ThermalPrint",
        details: "Speaks the Model Context Protocol over standard input and output. AI apps such as\n\
Claude Desktop and Claude Code start it themselves; see the manual's \"Command line and\n\
AI apps\" chapter for their settings. It works only on this computer and opens no\n\
network port. --services also offers the tools of the services connected in the\n\
Label Designer's AI settings, such as Canva (the assistant uses this).",
    },
    Command {
        name: "help",
        aliases: &[],
        usage: "thermalprint help [COMMAND]",
        summary: "Show help for all commands or one command",
        details: "",
    },
    Command {
        name: "version",
        aliases: &[],
        usage: "thermalprint version",
        summary: "Show the version",
        details: "",
    },
];

fn find_command(name: &str) -> Option<&'static Command> {
    COMMANDS
        .iter()
        .find(|c| c.name == name || c.aliases.contains(&name))
}

/// Whether the arguments ask for a command rather than the app. A file that exists with a
/// command's name still opens in the app.
pub fn is_command(args: &[OsString]) -> bool {
    let Some(first) = args.get(1).and_then(|a| a.to_str()) else {
        return false;
    };
    match first {
        "--help" | "-h" | "-?" | "/?" | "--version" | "-V" => true,
        _ => find_command(first).is_some() && !Path::new(first).exists(),
    }
}

/// Run a command when the arguments ask for one. Returns the exit code, or `None` to start
/// the app.
pub fn run_from_args(args: &[OsString]) -> Option<i32> {
    if !is_command(args) {
        return None;
    }
    #[cfg(windows)]
    attach_console();
    #[cfg(target_os = "macos")]
    crate::macos::add_homebrew_to_path();
    if std::env::var_os("RUST_LOG").is_some() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .try_init();
    }
    crate::i18n::init();
    let args: Vec<String> = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    Some(run(&args))
}

/// The app is built as a window program on Windows, so it has no console of its own. When
/// it is started from a terminal without redirected output, write to that terminal.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Run a command with the arguments after the program name. Returns the exit code: 0 for
/// success, 1 when the command failed, 2 when it was used wrongly.
pub fn run(args: &[String]) -> i32 {
    let (name, rest) = match args.first().map(String::as_str) {
        Some("--help" | "-h" | "-?" | "/?") => ("help", &args[1..]),
        Some("--version" | "-V") => ("version", &args[1..]),
        Some(name) => (name, &args[1..]),
        None => ("help", &args[0..0]),
    };
    let Some(command) = find_command(name) else {
        eprintln!("thermalprint: unknown command \"{name}\". See `thermalprint help`.");
        return 2;
    };
    let parsed = match Args::parse(rest) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("thermalprint {}: {error:#}", command.name);
            eprintln!("Usage: {}", command.usage);
            return 2;
        }
    };
    if parsed.flag("help") {
        print_command_help(command);
        return 0;
    }
    let json = parsed.flag("json");
    match execute(command, &parsed, json) {
        Ok(code) => code,
        Err(Problem::Usage(error)) => {
            eprintln!("thermalprint {}: {error:#}", command.name);
            eprintln!("Usage: {}", command.usage);
            eprintln!("See `thermalprint help {}`.", command.name);
            2
        }
        Err(Problem::Failed(error)) => {
            if json {
                let value = serde_json::json!({"error": format!("{error:#}")});
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                );
            } else {
                eprintln!("thermalprint {}: {error:#}", command.name);
            }
            1
        }
    }
}

#[derive(Debug)]
enum Problem {
    Usage(anyhow::Error),
    Failed(anyhow::Error),
}
impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Problem::Failed(error)
    }
}
fn usage(message: impl std::fmt::Display) -> Problem {
    Problem::Usage(anyhow!("{message}"))
}

/// Flags that take no value. Every other `--flag` takes one.
const SWITCHES: &[&str] = &[
    "help",
    "json",
    "force",
    "keep-serial",
    "no-footer",
    "dry-run",
    "overwrite",
    "move",
    "no-move",
    "rename",
    "no-rename",
    "allow-duplicates",
    "include-existing",
    "services",
];

/// Arguments after the command: words, and flags with their values in order.
#[derive(Debug, Default)]
struct Args {
    words: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Self> {
        let mut parsed = Args::default();
        let mut iter = args.iter();
        let mut only_words = false;
        while let Some(arg) = iter.next() {
            if only_words || arg == "-" || !arg.starts_with('-') {
                parsed.words.push(arg.clone());
                continue;
            }
            if arg == "--" {
                only_words = true;
                continue;
            }
            let (name, inline) = match arg.strip_prefix("--") {
                Some(long) => match long.split_once('=') {
                    Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
                    None => (long.to_owned(), None),
                },
                None => {
                    let short = match arg.as_str() {
                        "-p" => "printer",
                        "-m" => "media",
                        "-n" => "copies",
                        "-o" => "output",
                        "-h" => "help",
                        "-j" => "json",
                        _ => bail!("unknown option {arg}"),
                    };
                    (short.to_owned(), None)
                }
            };
            if SWITCHES.contains(&name.as_str()) {
                if inline.is_some() {
                    bail!("--{name} takes no value");
                }
                parsed.flags.push((name, None));
            } else {
                let value = match inline {
                    Some(value) => value,
                    None => iter
                        .next()
                        .cloned()
                        .ok_or_else(|| anyhow!("--{name} needs a value"))?,
                };
                parsed.flags.push((name, Some(value)));
            }
        }
        Ok(parsed)
    }
    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }
    fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }
    fn values(&self, name: &str) -> Vec<&str> {
        self.flags
            .iter()
            .filter(|(n, _)| n == name)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }
    /// Refuse flags the command does not take, so a typo never prints with the wrong settings.
    fn only(&self, allowed: &[&str]) -> Result<(), Problem> {
        for (name, _) in &self.flags {
            if !allowed.contains(&name.as_str()) && name != "json" && name != "help" {
                return Err(usage(format!("this command does not take --{name}")));
            }
        }
        Ok(())
    }
    fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, Problem> {
        self.value(name)
            .map(|v| {
                v.trim()
                    .parse::<T>()
                    .map_err(|_| usage(format!("--{name} needs a whole number (got \"{v}\")")))
            })
            .transpose()
    }
}

const JOB_OPTIONS: &[&str] = &[
    "printer",
    "media",
    "copies",
    "dpi",
    "size",
    "stock",
    "profile",
    "pages",
    "crop",
    "straighten",
    "rotate",
    "scale",
    "force",
    "set",
    "data",
    "sheet",
    "rows",
    "count",
    "serial-start",
    "keep-serial",
    "raw",
    "no-footer",
    "dry-run",
];
const PRINTER_OPTIONS: &[&str] = &[
    "printer",
    "media",
    "copies",
    "dpi",
    "size",
    "stock",
    "profile",
    "rotate",
    "scale",
    "force",
    "no-footer",
    "dry-run",
];
const FOLDER_OPTIONS: &[&str] = &[
    "move",
    "no-move",
    "rename",
    "no-rename",
    "pattern",
    "allow-duplicates",
    "per-minute",
    "include-existing",
];
const DESIGN_OPTIONS: &[&str] = &[
    "template",
    "stock",
    "size",
    "title",
    "text",
    "barcode",
    "qr",
    "overwrite",
];

fn job_options(args: &Args) -> Result<JobOptions, Problem> {
    let mut values = std::collections::BTreeMap::new();
    for pair in args.values("set") {
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| usage(format!("--set needs NAME=VALUE (got \"{pair}\")")))?;
        let name = name.trim().trim_start_matches("${").trim_end_matches('}');
        if name.is_empty() {
            return Err(usage("--set needs a placeholder name before ="));
        }
        values.insert(name.to_owned(), value.to_owned());
    }
    Ok(JobOptions {
        printer: args.value("printer").map(Into::into),
        media: args.value("media").map(Into::into),
        copies: args.number("copies")?,
        dpi: args.number("dpi")?,
        size: args.value("size").map(Into::into),
        stock: args.value("stock").map(Into::into),
        profile: args.value("profile").map(Into::into),
        pages: args.value("pages").map(Into::into),
        crop: args.value("crop").map(Into::into),
        straighten: args.value("straighten").map(Into::into),
        rotation: args.number("rotate")?,
        scale: args.value("scale").map(Into::into),
        force: args.flag("force"),
        values,
        data: args.value("data").map(PathBuf::from),
        sheet: args.value("sheet").map(Into::into),
        rows: args.value("rows").map(Into::into),
        count: args.number("count")?,
        serial_start: args.number("serial-start")?,
        keep_serial: args.flag("keep-serial"),
        raw: args.value("raw").map(Into::into),
        no_footer: args.flag("no-footer"),
        dry_run: args.flag("dry-run"),
        temporary_design: false,
    })
}

fn design_spec(args: &Args) -> Result<NewDesign, Problem> {
    // Objects keep the order they were given in, whatever their kind.
    let mut objects = Vec::new();
    for (name, value) in &args.flags {
        let Some(value) = value else { continue };
        let object = match name.as_str() {
            "text" => NewObject {
                kind: "text".into(),
                content: value.clone(),
                ..Default::default()
            },
            "qr" => NewObject {
                kind: "qr".into(),
                content: value.clone(),
                ..Default::default()
            },
            "barcode" => {
                let (kind, data) = match value.split_once(':') {
                    Some((kind, data)) if commands::barcode_kind(Some(kind)).is_ok() => {
                        (Some(kind.to_owned()), data.to_owned())
                    }
                    _ => (None, value.clone()),
                };
                NewObject {
                    kind: "barcode".into(),
                    content: data,
                    barcode: kind,
                    ..Default::default()
                }
            }
            _ => continue,
        };
        objects.push(object);
    }
    Ok(NewDesign {
        template: args.value("template").map(Into::into),
        stock: args.value("stock").map(Into::into),
        size: args.value("size").map(Into::into),
        title: args.value("title").map(Into::into),
        objects,
        overwrite: args.flag("overwrite"),
    })
}

fn folder_options(args: &Args, watch: bool) -> Result<FolderOptions, Problem> {
    let choice = |on: &str, off: &str| match (args.flag(on), args.flag(off)) {
        (true, true) => Err(usage(format!("choose either --{on} or --{off}"))),
        (true, false) => Ok(Some(true)),
        (false, true) => Ok(Some(false)),
        (false, false) => Ok(None),
    };
    Ok(FolderOptions {
        job: job_options(args)?,
        move_printed: choice("move", "no-move")?,
        rename: choice("rename", "no-rename")?,
        pattern: args.value("pattern").map(Into::into),
        allow_duplicates: args.flag("allow-duplicates"),
        watch,
        include_existing: args.flag("include-existing"),
        per_minute: args.number("per-minute")?,
    })
}

fn one_word<'a>(args: &'a Args, what: &str) -> Result<&'a str, Problem> {
    match args.words.as_slice() {
        [one] => Ok(one),
        [] => Err(usage(format!("name the {what}"))),
        _ => Err(usage(format!("give one {what} only"))),
    }
}

fn execute(command: &Command, args: &Args, json: bool) -> Result<i32, Problem> {
    let out = |value: &Value, human: fn(&Value) -> String| {
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(value).unwrap_or_default()
            );
        } else {
            let text = human(value);
            if !text.is_empty() {
                println!("{}", text.trim_end());
            }
        }
    };
    match command.name {
        "help" => {
            args.only(&[])?;
            match args.words.first() {
                Some(name) => match find_command(name) {
                    Some(c) => print_command_help(c),
                    None => return Err(usage(format!("there is no command \"{name}\""))),
                },
                None => print_help(),
            }
        }
        "version" => {
            args.only(&[])?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({"version": env!("CARGO_PKG_VERSION")})
                );
            } else {
                println!("ThermalPrint {}", env!("CARGO_PKG_VERSION"));
            }
        }
        "printers" => {
            args.only(&[])?;
            out(&commands::printers()?, human_printers);
        }
        "status" => {
            args.only(&["printer"])?;
            let value = commands::status(args.value("printer"))?;
            out(&value, |v| {
                format!(
                    "{}\n{}",
                    v["printer"].as_str().unwrap_or_default(),
                    v["status"].as_str().unwrap_or_default()
                )
            });
        }
        "settings" => {
            args.only(&[])?;
            out(&commands::show_settings()?, pretty);
        }
        "print" => {
            args.only(JOB_OPTIONS)?;
            if args.words.is_empty() {
                return Err(usage("name the label files to print"));
            }
            let paths: Vec<PathBuf> = args.words.iter().map(PathBuf::from).collect();
            out(&commands::print(&paths, &job_options(args)?)?, human_print);
        }
        "preview" => {
            let mut allowed = JOB_OPTIONS.to_vec();
            allowed.push("output");
            args.only(&allowed)?;
            let file = PathBuf::from(one_word(args, "label file")?);
            let output = match args.value("output") {
                Some(path) => PathBuf::from(path),
                None => std::env::temp_dir().join(format!(
                    "thermalprint-preview-{}.png",
                    file.file_stem()
                        .map(|s| crate::user_templates::file_stem(&s.to_string_lossy()))
                        .unwrap_or_else(|| "label".into())
                )),
            };
            if !output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
            {
                return Err(usage(
                    "a preview is a .png picture; use export for other formats",
                ));
            }
            let mut options = job_options(args)?;
            options.count = None;
            options.rows = Some(options.rows.clone().unwrap_or_else(|| "1".into()));
            if options.data.is_none() {
                options.rows = None;
            }
            options.pages = Some(options.pages.clone().unwrap_or_else(|| "1".into()));
            let value = commands::export(&file, &output, &options)?;
            out(&value, |v| {
                let mut text = format!(
                    "Saved a preview of {} at {}",
                    v["file"].as_str().unwrap_or_default(),
                    v["written"][0].as_str().unwrap_or_default()
                );
                append_notes(&mut text, v);
                text
            });
        }
        "export" => {
            let mut allowed = JOB_OPTIONS.to_vec();
            allowed.push("output");
            args.only(&allowed)?;
            let file = PathBuf::from(one_word(args, "label file")?);
            let output = args
                .value("output")
                .map(PathBuf::from)
                .ok_or_else(|| usage("name the output file with -o"))?;
            let value = commands::export(&file, &output, &job_options(args)?)?;
            out(&value, |v| {
                let files = v["written"].as_array().cloned().unwrap_or_default();
                let mut text = format!("Saved {} file(s):", files.len());
                for f in files {
                    text.push_str(&format!("\n  {}", f.as_str().unwrap_or_default()));
                }
                append_notes(&mut text, v);
                text
            });
        }
        "info" => {
            args.only(&[])?;
            out(
                &commands::inspect(Path::new(one_word(args, "label file")?))?,
                pretty,
            );
        }
        "ship-to" => {
            args.only(&[])?;
            let value = commands::ship_to(Path::new(one_word(args, "label file")?))?;
            out(&value, |v| match v["ship_to_name"].as_str() {
                Some(name) => format!(
                    "{name}\nProcessed name: {}",
                    v["processed_name"].as_str().unwrap_or("-")
                ),
                None => "No recipient name found".into(),
            });
            if value["ship_to_name"].is_null() {
                return Ok(1);
            }
        }
        "stock" => {
            args.only(&[])?;
            let query = args.words.join(" ");
            out(&commands::stock_search(&query), human_stock);
        }
        "templates" => {
            args.only(&[])?;
            out(&commands::templates(), human_templates);
        }
        "new" => {
            args.only(DESIGN_OPTIONS)?;
            let output = PathBuf::from(one_word(args, "new design file")?);
            let value = commands::new_design(&output, &design_spec(args)?)?;
            out(&value, |v| {
                format!(
                    "Created {} ({} × {} mm). Open it in the Label Designer or print it with `thermalprint print`.",
                    v["file"].as_str().unwrap_or_default(),
                    v["size_mm"][0],
                    v["size_mm"][1]
                )
            });
        }
        "quick" => {
            let mut allowed = JOB_OPTIONS.to_vec();
            allowed.extend(DESIGN_OPTIONS);
            allowed.push("save-as");
            args.only(&allowed)?;
            if !args.words.is_empty() {
                return Err(usage("quick takes no file; use --text, --barcode or --qr"));
            }
            let mut spec = design_spec(args)?;
            if spec.objects.is_empty() && spec.template.is_none() {
                return Err(usage("add --text, --barcode or --qr"));
            }
            let dir = tempfile::tempdir().map_err(anyhow::Error::from)?;
            let path = match args.value("save-as") {
                Some(path) => PathBuf::from(path),
                None => dir.path().join("quick.thermalprint"),
            };
            spec.title.get_or_insert_with(|| "Quick label".into());
            commands::new_design(&path, &spec)?;
            let mut options = job_options(args)?;
            options.temporary_design = args.value("save-as").is_none();
            // Stock was used for the design's size; sheets still print several per page.
            if options
                .stock
                .as_deref()
                .and_then(|s| commands::find_stock(s).ok())
                .is_some_and(|s| s.sheet_spec().is_none())
            {
                options.stock = None;
            }
            out(&commands::print(&[path], &options)?, human_print);
        }
        "history" => {
            args.only(&["limit"])?;
            let limit = args.number::<usize>("limit")?.unwrap_or(20);
            out(&commands::history(limit), human_history);
        }
        "reprint" => {
            args.only(&["dry-run"])?;
            let number = one_word(args, "history number")?
                .parse::<usize>()
                .map_err(|_| usage("the history number is a whole number, such as 1"))?;
            let value = commands::reprint(number, args.flag("dry-run"))?;
            out(&value, |v| {
                if v["dry_run"] == true {
                    format!(
                        "Would reprint {} on {}",
                        v["title"].as_str().unwrap_or_default(),
                        v["printer"].as_str().unwrap_or_default()
                    )
                } else {
                    format!(
                        "Reprinted {}: {}",
                        v["title"].as_str().unwrap_or_default(),
                        v["submitted"].as_str().unwrap_or_default()
                    )
                }
            });
        }
        "process" | "watch" => {
            let watch = command.name == "watch";
            let mut allowed = PRINTER_OPTIONS.to_vec();
            allowed.extend(FOLDER_OPTIONS);
            if !watch {
                allowed.retain(|f| *f != "include-existing");
            }
            args.only(&allowed)?;
            let folder = PathBuf::from(one_word(args, "folder")?);
            let options = folder_options(args, watch)?;
            if watch && !json {
                eprintln!(
                    "Watching {} for new labels. Press Ctrl+C to stop.",
                    folder.display()
                );
            }
            let value = commands::process_folder(
                &folder,
                &options,
                |file| {
                    if json {
                        if watch {
                            println!("{}", serde_json::to_string(file).unwrap_or_default());
                        }
                    } else {
                        println!("{}", human_file(file));
                    }
                    let _ = std::io::stdout().flush();
                },
                &|| true,
            )?;
            if json && !watch {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                );
            } else if !json {
                println!(
                    "{} printed, {} skipped, {} failed",
                    value["printed"], value["skipped"], value["failed"]
                );
            }
            if value["failed"].as_u64().unwrap_or(0) > 0 {
                return Ok(1);
            }
        }
        "align-test" => {
            args.only(&["printer", "media", "dpi", "dry-run"])?;
            let value = commands::alignment_test(&job_options(args)?)?;
            out(&value, |v| {
                let mut text = if v["dry_run"] == true {
                    format!(
                        "Would print the alignment test on {}",
                        v["printer"].as_str().unwrap_or_default()
                    )
                } else {
                    format!(
                        "Alignment test sent to {}: {}",
                        v["printer"].as_str().unwrap_or_default(),
                        v["submitted"].as_str().unwrap_or_default()
                    )
                };
                append_notes(&mut text, v);
                text
            });
        }
        "mcp" => {
            args.only(&["services"])?;
            crate::mcp::serve(
                std::io::stdin().lock(),
                std::io::stdout(),
                args.flag("services"),
            )?;
        }
        other => return Err(usage(format!("unknown command {other}"))),
    }
    Ok(0)
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn append_notes(text: &mut String, value: &Value) {
    for note in value["notes"].as_array().into_iter().flatten() {
        text.push_str(&format!("\nNote: {}", note.as_str().unwrap_or_default()));
    }
}

fn human_printers(value: &Value) -> String {
    let printers = value["printers"].as_array().cloned().unwrap_or_default();
    if printers.is_empty() {
        return "No printers found.".into();
    }
    let mut text = String::new();
    for p in printers {
        let mut marks = Vec::new();
        if p["default"] == true {
            marks.push("system default");
        }
        if p["chosen_in_app"] == true {
            marks.push("chosen in the app");
        }
        text.push_str(&format!(
            "{}{}\n  {}\n",
            p["name"].as_str().unwrap_or_default(),
            if marks.is_empty() {
                String::new()
            } else {
                format!(" ({})", marks.join(", "))
            },
            p["kind"].as_str().unwrap_or_default()
        ));
        if let Some(problem) = p["problem"].as_str() {
            text.push_str(&format!("  Problem: {problem}\n"));
        }
        let media: Vec<String> = p["media"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| m["code"].as_str().unwrap_or_default().to_owned())
            .collect();
        if !media.is_empty() {
            text.push_str(&format!("  Media: {}\n", media.join(", ")));
        }
        if let Some(saved) = p["saved"].as_object() {
            text.push_str(&format!(
                "  Saved: media {}, {} dpi\n",
                saved["media"]
                    .as_str()
                    .filter(|m| !m.is_empty())
                    .unwrap_or("-"),
                saved["dpi"]
            ));
        }
    }
    text
}

fn human_print(value: &Value) -> String {
    let dry = value["dry_run"] == true;
    let mut text = String::new();
    for file in value["files"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "{} {} label(s) from {} on {} ({}, {} dpi, {} cop{})\n",
            if dry { "Would print" } else { "Printed" },
            file["labels"],
            file["file"].as_str().unwrap_or_default(),
            file["printer"].as_str().unwrap_or_default(),
            file["media"].as_str().unwrap_or_default(),
            file["dpi"],
            file["copies"],
            if file["copies"] == 1 { "y" } else { "ies" }
        ));
        if let Some(next) = file["next_serial"].as_u64() {
            text.push_str(&format!("  The next serial number is {next}\n"));
        }
        for note in file["notes"].as_array().into_iter().flatten() {
            text.push_str(&format!("  Note: {}\n", note.as_str().unwrap_or_default()));
        }
    }
    if !dry {
        text.push_str("Use `thermalprint status` to check the print queue.");
    }
    text
}

fn human_file(file: &Value) -> String {
    let name = file["file"].as_str().unwrap_or_default();
    match file["result"].as_str().unwrap_or_default() {
        "printed" => match file["moved_to"].as_str() {
            Some(moved) => format!("Printed {name}, moved to {moved}"),
            None => format!("Printed {name}"),
        },
        "would print" => format!("Would print {name}"),
        result => format!(
            "{} {name}: {}",
            if result == "failed" {
                "Failed"
            } else {
                "Skipped"
            },
            file["reason"].as_str().unwrap_or_default()
        ),
    }
}

fn human_stock(value: &Value) -> String {
    let stock = value["stock"].as_array().cloned().unwrap_or_default();
    if stock.is_empty() {
        return "No label stock matches.".into();
    }
    let mut text = String::new();
    for s in &stock {
        text.push_str(&format!(
            "{:<32} {:<18} {} ({})\n",
            s["name"].as_str().unwrap_or_default(),
            s["size"].as_str().unwrap_or_default(),
            s["use"].as_str().unwrap_or_default(),
            s["form"].as_str().unwrap_or_default()
        ));
    }
    if value["matches"].as_u64().unwrap_or(0) as usize > stock.len() {
        text.push_str(&format!(
            "… {} matches in all; add words to narrow the search\n",
            value["matches"]
        ));
    }
    text
}

fn human_templates(value: &Value) -> String {
    let mut text = String::from("Built-in templates:\n");
    for t in value["built_in"].as_array().into_iter().flatten() {
        text.push_str(&format!(
            "  {:>2}. {:<20} {} × {} mm  {}\n",
            t["number"],
            t["name"].as_str().unwrap_or_default(),
            t["size_mm"][0],
            t["size_mm"][1],
            t["description"].as_str().unwrap_or_default()
        ));
    }
    let saved = value["saved"].as_array().cloned().unwrap_or_default();
    if saved.is_empty() {
        text.push_str("No saved templates yet.\n");
    } else {
        text.push_str("Saved templates:\n");
        for t in saved {
            text.push_str(&format!("  {}\n", t["name"].as_str().unwrap_or_default()));
        }
    }
    text
}

fn human_history(value: &Value) -> String {
    let entries = value["entries"].as_array().cloned().unwrap_or_default();
    if entries.is_empty() {
        return "No prints yet.".into();
    }
    let mut text = String::new();
    for e in entries {
        text.push_str(&format!(
            "{:>3}. {}  {}  on {} × {}\n",
            e["number"],
            e["time"].as_str().unwrap_or_default(),
            e["title"].as_str().unwrap_or_default(),
            e["printer"].as_str().unwrap_or_default(),
            e["copies"]
        ));
    }
    text
}

fn print_help() {
    let mut text = format!(
        "ThermalPrint {} — print shipping labels and label designs\n\n\
Usage: thermalprint                 Open the app\n\
       thermalprint FILE            Open a label or design in the app\n\
       thermalprint COMMAND [OPTIONS]\n\nCommands:\n",
        env!("CARGO_PKG_VERSION")
    );
    for c in COMMANDS {
        text.push_str(&format!("  {:<12} {}\n", c.name, c.summary));
    }
    text.push_str(
        "\nEvery command takes --json for output that scripts can read.\n\
Run `thermalprint help COMMAND` for a command's options. The manual's \"Command line and\n\
AI apps\" chapter has examples for every command.\n",
    );
    print!("{text}");
}

fn print_command_help(command: &Command) {
    let mut text = format!("{}\n\nUsage: {}\n", command.summary, command.usage);
    if !command.aliases.is_empty() {
        text.push_str(&format!("Also: {}\n", command.aliases.join(", ")));
    }
    if !command.details.is_empty() {
        text.push_str(&format!("\n{}\n", command.details));
    }
    if matches!(command.name, "print" | "preview" | "export" | "quick") {
        text.push_str(&format!("\n{JOB_FLAGS}\n"));
    }
    text.push_str("\n  --json   Print the result as JSON.\n");
    print!("{text}");
}

/// Every command name, for the manual and man page tests.
pub fn command_names() -> Vec<&'static str> {
    COMMANDS.iter().map(|c| c.name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_app_still_opens_with_no_command_or_a_file() {
        assert!(!is_command(&os(&["thermalprint"])));
        assert!(!is_command(&os(&["thermalprint", "label.pdf"])));
        assert!(!is_command(&os(&["thermalprint", "--background"])));
        assert!(!is_command(&os(&[
            "thermalprint",
            "--thumbnail",
            "a",
            "b",
            "128"
        ])));
        assert!(is_command(&os(&["thermalprint", "print", "label.pdf"])));
        assert!(is_command(&os(&["thermalprint", "--help"])));
        assert!(is_command(&os(&["thermalprint", "mcp"])));
        assert!(is_command(&os(&["thermalprint", "-V"])));
    }

    #[test]
    fn flags_take_values_in_both_spellings_and_switches_take_none() {
        let args: Vec<String> = [
            "a.pdf",
            "-p",
            "Zebra",
            "--copies=3",
            "--dry-run",
            "--set",
            "name=Ana",
            "--",
            "--odd.pdf",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let parsed = Args::parse(&args).unwrap();
        assert_eq!(parsed.words, vec!["a.pdf", "--odd.pdf"]);
        assert_eq!(parsed.value("printer"), Some("Zebra"));
        assert_eq!(parsed.value("copies"), Some("3"));
        assert!(parsed.flag("dry-run"));
        let options = job_options(&parsed).unwrap();
        assert_eq!(options.copies, Some(3));
        assert_eq!(options.values.get("name").map(String::as_str), Some("Ana"));
        assert!(Args::parse(&["--printer".to_string()]).is_err());
        assert!(Args::parse(&["--dry-run=yes".to_string()]).is_err());
        assert!(Args::parse(&["-x".to_string()]).is_err());
    }

    #[test]
    fn unknown_or_misplaced_options_are_usage_errors() {
        assert_eq!(run(&["frobnicate".into()]), 2);
        assert_eq!(run(&["stock".into(), "--printer".into(), "x".into()]), 2);
        assert_eq!(run(&["print".into()]), 2);
        assert_eq!(run(&["help".into()]), 0);
        assert_eq!(run(&["help".into(), "print".into()]), 0);
        assert_eq!(run(&["version".into()]), 0);
        assert_eq!(run(&["print".into(), "--help".into()]), 0);
    }

    #[test]
    fn objects_keep_their_order_and_barcode_types() {
        let args: Vec<String> = [
            "--qr",
            "https://x.test",
            "--text",
            "Hi",
            "--barcode",
            "ean13:4006381333931",
            "--barcode",
            "A:B",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let spec = design_spec(&Args::parse(&args).unwrap()).unwrap();
        let kinds: Vec<&str> = spec.objects.iter().map(|o| o.kind.as_str()).collect();
        assert_eq!(kinds, vec!["qr", "text", "barcode", "barcode"]);
        assert_eq!(spec.objects[2].barcode.as_deref(), Some("ean13"));
        assert_eq!(spec.objects[2].content, "4006381333931");
        assert_eq!(spec.objects[3].barcode, None);
        assert_eq!(spec.objects[3].content, "A:B");
    }

    #[test]
    fn every_command_has_help() {
        for c in COMMANDS {
            assert!(
                !c.summary.is_empty() && c.usage.starts_with("thermalprint"),
                "{}",
                c.name
            );
        }
    }
}
