//! The manual pages describe every command and every MCP tool, and carry the version.
const MAIN: &str = include_str!("../data/man/thermalprint.1");
const MCP: &str = include_str!("../data/man/thermalprint-mcp.1");

/// Roff writes a hyphen as `\-`.
fn plain(page: &str) -> String {
    page.replace("\\-", "-")
}

#[test]
fn the_main_page_names_every_command() {
    let page = plain(MAIN);
    for command in thermalprint::cli::command_names() {
        assert!(
            page.contains(&format!(".B {command}"))
                || page.contains(&format!(".BI {command} "))
                || page.contains(&format!(".BR {command} "))
                || page.contains(&format!("\\fB{command}\\fR")),
            "data/man/thermalprint.1 should describe `thermalprint {command}`"
        );
    }
}

#[test]
fn the_mcp_page_names_every_tool() {
    let page = plain(MCP);
    for tool in thermalprint::mcp::tools() {
        let name = tool["name"].as_str().unwrap();
        assert!(
            page.contains(&format!(".B {name}")),
            "data/man/thermalprint-mcp.1 should describe the {name} tool"
        );
    }
}

#[test]
fn both_pages_carry_the_version() {
    for (name, page) in [("thermalprint.1", MAIN), ("thermalprint-mcp.1", MCP)] {
        let header = page.lines().next().unwrap();
        assert!(
            header.contains(&format!("\"ThermalPrint {}\"", env!("CARGO_PKG_VERSION"))),
            "update the .TH line of data/man/{name} for version {}",
            env!("CARGO_PKG_VERSION")
        );
    }
}
