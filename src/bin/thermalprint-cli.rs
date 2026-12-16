//! The command line program for Windows. The app itself is a window program there, which a
//! terminal does not wait for, so the Store package also carries this console program under
//! the `thermalprint` command. It runs commands and the MCP server; with no command, or with
//! a file to open, it starts the app beside it. Linux and Mac use `thermalprint` directly.
use std::{ffi::OsString, process::Command};

fn main() {
    let args: Vec<OsString> = std::env::args_os().collect();
    if let Some(code) = thermalprint::cli::run_from_args(&args) {
        std::process::exit(code);
    }
    let app = std::env::current_exe().ok().and_then(|exe| {
        let name = if cfg!(windows) {
            "thermalprint.exe"
        } else {
            "thermalprint"
        };
        let app = exe.with_file_name(name);
        app.is_file().then_some(app)
    });
    let Some(app) = app else {
        eprintln!("Cannot find the ThermalPrint app next to this program.");
        std::process::exit(1);
    };
    if let Err(error) = Command::new(app).args(&args[1..]).spawn() {
        eprintln!("Cannot start ThermalPrint: {error}");
        std::process::exit(1);
    }
}
