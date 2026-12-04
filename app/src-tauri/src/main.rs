// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // FR-MCP-05: `pocket-forge --mcp-stdio` is the MCP bridge, not the app.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--mcp-stdio")
    {
        std::process::exit(pocket_forge_app::mcp_stdio());
    }
    pocket_forge_app::run()
}
