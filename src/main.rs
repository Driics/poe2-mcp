mod api;
mod audit;
mod campaign;
mod clipboard;
mod craft;
mod dashboard;
mod history;
mod item;
mod log;
mod meta;
mod pob;
mod server;
mod sim;
mod trade;
mod tree;
mod waystone;

use rmcp::ServiceExt;
use rmcp::transport::stdio;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::ExitCode;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(cmd) = args.first().map(String::as_str) {
        match cmd {
            "--version" | "-V" => {
                println!("poe2-mcp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "doctor" => {
                run_doctor();
                return ExitCode::SUCCESS;
            }
            "init" | "setup" => {
                return run_init(&args[1..]);
            }
            other => {
                eprintln!("Unknown argument '{}'. Run `poe2-mcp --help`.", other);
                return ExitCode::FAILURE;
            }
        }
    }

    init_logging();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "starting poe2-mcp server over stdio"
    );

    let service = match server::Poe2Server::new().serve(stdio()).await {
        Ok(svc) => svc,
        Err(e) => {
            tracing::error!(error = %e, "failed to start MCP server");
            return ExitCode::FAILURE;
        }
    };

    if let Err(e) = service.waiting().await {
        tracing::error!(error = %e, "MCP server terminated with error");
        return ExitCode::FAILURE;
    }

    tracing::info!("poe2-mcp server stopped cleanly");
    ExitCode::SUCCESS
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

fn print_help() {
    println!(
        "\
poe2-mcp {} — Local Rust MCP server for Path of Exile 2

USAGE:
    poe2-mcp                                   Start the MCP server over stdio (default)
    poe2-mcp doctor                            Check detected local PoB2 / tree.json / Client.txt paths & env vars
    poe2-mcp init [--client NAME] [--write]    Generate (or write) MCP client config for antigravity|claude|cursor
    poe2-mcp --version                         Print version
    poe2-mcp --help                            Print this help

ENVIRONMENT VARIABLES:
    POB2_BUILDS_DIR       Directory with Path of Building 2 .xml builds
    POB2_TREE_JSON        Explicit path to PoB2 tree.json
    POE2_CLIENT_LOG       Explicit path to Path of Exile 2 Client.txt
    POE2_LEAGUE           Default league for poe.ninja & Trade2 queries (default: Standard)
    POE2_CHARACTER        Default character name for GGG OAuth API
    POE_OAUTH_TOKEN       GGG OAuth 2.1 Bearer token (scope: account:characters)
    POE_SESSION_ID        Optional POESESSID cookie for official Trade2 API
    RUST_LOG              Tracing filter for stderr logs (default: info)",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_doctor() {
    println!("poe2-mcp {} diagnostics", env!("CARGO_PKG_VERSION"));
    println!("-----------------------");

    let builds_env = std::env::var("POB2_BUILDS_DIR").ok();
    match pob::find_latest_pob_xml(builds_env.as_deref()) {
        Ok(p) => println!("[OK]   PoB2 latest build : {}", p.display()),
        Err(e) => println!("[WARN] PoB2 latest build : {}", e),
    }

    match tree::find_tree_json(None) {
        Ok(p) => println!("[OK]   PoB2 tree.json    : {}", p.display()),
        Err(e) => println!("[WARN] PoB2 tree.json    : {}", e),
    }

    match log::resolve_client_log(None) {
        Ok(p) => println!("[OK]   PoE2 Client.txt   : {}", p.display()),
        Err(e) => println!("[WARN] PoE2 Client.txt   : {}", e),
    }

    match arboard::Clipboard::new() {
        Ok(_) => println!("[OK]   OS Clipboard      : available"),
        Err(e) => println!("[WARN] OS Clipboard      : {}", e),
    }

    let league = match std::env::var("POE2_LEAGUE") {
        Ok(l) if !l.trim().is_empty() => format!("{} (from POE2_LEAGUE)", l),
        _ => format!("{} (auto-detected)", api::resolve_active_league(None)),
    };
    println!("[INFO] Active League     : {}", league);

    match std::env::var("POE2_CHARACTER") {
        Ok(c) if !c.trim().is_empty() => println!("[INFO] POE2_CHARACTER    : {}", c),
        _ => println!("[INFO] POE2_CHARACTER    : (not set)"),
    }

    match std::env::var("POE_OAUTH_TOKEN") {
        Ok(t) if !t.trim().is_empty() => {
            println!("[INFO] POE_OAUTH_TOKEN   : set ({} chars)", t.len())
        }
        _ => println!("[INFO] POE_OAUTH_TOKEN   : (not set)"),
    }

    match std::env::var("POE_SESSION_ID") {
        Ok(t) if !t.trim().is_empty() => {
            println!("[INFO] POE_SESSION_ID    : set ({} chars)", t.len())
        }
        _ => println!("[INFO] POE_SESSION_ID    : (not set, optional for Trade2)"),
    }

    println!(
        "[INFO] History SQLite DB : {}",
        history::default_db_path().display()
    );
}

fn run_init(args: &[String]) -> ExitCode {
    let mut client = "antigravity".to_string();
    let mut write_file = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--client" | "-c" => {
                if let Some(val) = args.get(i + 1) {
                    client = val.to_lowercase();
                    i += 2;
                    continue;
                }
                eprintln!("Missing value for --client (expected: antigravity | claude | cursor)");
                return ExitCode::FAILURE;
            }
            "--write" => {
                write_file = true;
                i += 1;
            }
            other => {
                eprintln!(
                    "Unknown init option '{}'. Use --client <name> [--write].",
                    other
                );
                return ExitCode::FAILURE;
            }
        }
    }

    let exe_path = std::env::current_exe()
        .map(|p| p.display().to_string().replace('\\', "/"))
        .unwrap_or_else(|_| "poe2-mcp".to_string());

    let league = std::env::var("POE2_LEAGUE").unwrap_or_else(|_| "Standard".into());
    let server_entry = json!({
        "command": exe_path,
        "env": {
            "POE2_LEAGUE": league
        }
    });

    let config_path = resolve_client_config_path(&client);
    if !write_file {
        let snippet = json!({ "mcpServers": { "poe2": server_entry } });
        println!(
            "# MCP config snippet for '{}' ({})",
            client,
            config_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "config path unknown".into())
        );
        println!(
            "{}",
            serde_json::to_string_pretty(&snippet).unwrap_or_default()
        );
        println!("\nPass `--write` to merge this entry automatically.");
        return ExitCode::SUCCESS;
    }

    let Some(path) = config_path else {
        eprintln!("Could not determine config path for client '{}'.", client);
        return ExitCode::FAILURE;
    };

    let mut root: Value = if path.exists() {
        match std::fs::read_to_string(&path).and_then(|s| {
            serde_json::from_str(&s)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
        }) {
            Ok(v) => v,
            Err(e) => {
                eprintln!(
                    "Failed to parse existing config '{}': {}",
                    path.display(),
                    e
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        json!({})
    };

    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        eprintln!("Failed to create directory '{}': {}", parent.display(), e);
        return ExitCode::FAILURE;
    }

    let Some(root_obj) = root.as_object_mut() else {
        eprintln!("Existing config '{}' is not a JSON object.", path.display());
        return ExitCode::FAILURE;
    };
    let servers = root_obj
        .entry("mcpServers".to_string())
        .or_insert_with(|| json!({}));
    let Some(servers_obj) = servers.as_object_mut() else {
        eprintln!("'mcpServers' in '{}' is not a JSON object.", path.display());
        return ExitCode::FAILURE;
    };
    servers_obj.insert("poe2".to_string(), server_entry);

    match serde_json::to_string_pretty(&root)
        .map_err(std::io::Error::other)
        .and_then(|s| std::fs::write(&path, s))
    {
        Ok(()) => {
            println!("Updated '{}' with poe2 MCP server entry.", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Failed to write '{}': {}", path.display(), e);
            ExitCode::FAILURE
        }
    }
}

fn resolve_client_config_path(client: &str) -> Option<PathBuf> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from)?;
    match client {
        "antigravity" => Some(home.join(".gemini").join("config").join("mcp_config.json")),
        "cursor" => Some(home.join(".cursor").join("mcp.json")),
        "claude" => {
            if let Ok(appdata) = std::env::var("APPDATA") {
                Some(
                    PathBuf::from(appdata)
                        .join("Claude")
                        .join("claude_desktop_config.json"),
                )
            } else {
                Some(
                    home.join("Library")
                        .join("Application Support")
                        .join("Claude")
                        .join("claude_desktop_config.json"),
                )
            }
        }
        _ => None,
    }
}
