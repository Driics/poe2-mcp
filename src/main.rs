mod api;
mod audit;
mod clipboard;
mod item;
mod log;
mod pob;
mod server;
mod tree;

use rmcp::ServiceExt;
use rmcp::transport::stdio;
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
    poe2-mcp              Start the MCP server over stdio (default)
    poe2-mcp doctor       Check detected local PoB2 / tree.json / Client.txt paths & env vars
    poe2-mcp --version    Print version
    poe2-mcp --help       Print this help

ENVIRONMENT VARIABLES:
    POB2_BUILDS_DIR       Directory with Path of Building 2 .xml builds
    POB2_TREE_JSON        Explicit path to PoB2 tree.json
    POE2_CLIENT_LOG       Explicit path to Path of Exile 2 Client.txt
    POE2_LEAGUE           Default league for poe.ninja economy queries (default: Standard)
    POE2_CHARACTER        Default character name for GGG OAuth API
    POE_OAUTH_TOKEN       GGG OAuth 2.1 Bearer token (scope: account:characters)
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

    let league = std::env::var("POE2_LEAGUE").unwrap_or_else(|_| "Standard (default)".into());
    println!("[INFO] POE2_LEAGUE       : {}", league);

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
}
