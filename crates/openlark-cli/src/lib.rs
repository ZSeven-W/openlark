pub mod bench;
pub mod cli;
pub mod codebase_scan;
pub mod design;
pub mod error;
pub mod hosted;
pub mod hub;
pub mod llm_wiki_cmd;
pub mod local;
pub mod mcp;
pub mod noema_cmd;
pub mod remote;
pub mod server_cmd;
pub mod workspace_cmd;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

use crate::cli::{Cli, Command, McpTransport};
use crate::error::{CliError, CliResult};
use crate::local::CommandOutput;
use crate::mcp::McpServer;

pub fn version_banner() -> String {
    format!("openlark {VERSION} (Pure-Rust AI-Native Office CLI & MCP Server)")
}

/// Execute a parsed CLI command, returning stdout text (`Ok(Some(text))`) or empty (`Ok(None)`).
pub fn execute(cli: Cli) -> CliResult<Option<String>> {
    match cli.command {
        Command::Version => Ok(Some(version_banner())),
        Command::Hub { action, region } => {
            render_output(CommandOutput::Json(hub::run_in_region(action, region)?))
        }
        Command::Mcp {
            region,
            transport,
            addr,
            agent,
            hub_root,
        } => {
            if agent || hub_root.is_some() {
                if transport != McpTransport::Stdio || (agent && hub_root.is_some()) {
                    return Err(CliError::Message(
                        "Choose either --agent or --hub-root with stdio transport only".into(),
                    ));
                }
                if let Some(root) = hub_root {
                    hub::serve(&root)?;
                } else {
                    hub::remote::serve_stdio(region)?;
                }
                return Ok(None);
            }
            let srv = McpServer::new(VERSION);
            match transport {
                McpTransport::Stdio => {
                    let stdin = std::io::stdin();
                    let stdout = std::io::stdout();
                    srv.serve_stdio(stdin.lock(), stdout.lock())?;
                    Ok(None)
                }
                McpTransport::Http => {
                    let rt = tokio::runtime::Builder::new_multi_thread()
                        .enable_all()
                        .build()?;
                    rt.block_on(srv.serve_http(&addr))?;
                    Ok(None)
                }
            }
        }
        Command::Sheet {
            action,
            file,
            detail,
            sheet,
            search,
            formulas,
            errors,
            ops,
            dry_run,
            out,
        } => render_output(local::run_sheet(
            action,
            &file,
            detail,
            &sheet,
            &search,
            formulas,
            errors,
            &ops,
            dry_run,
            out.as_deref(),
        )?),
        Command::Doc {
            action,
            file,
            detail,
            search,
            block_type,
            ops,
            dry_run,
            out,
        } => render_output(local::run_doc(
            action,
            &file,
            detail,
            &search,
            &block_type,
            &ops,
            dry_run,
            out.as_deref(),
        )?),
        Command::Slides {
            action,
            file,
            slide,
            ops,
            dry_run,
            out,
        } => render_output(local::run_slides(
            action,
            &file,
            slide,
            &ops,
            dry_run,
            out.as_deref(),
        )?),
        Command::Board { action, file, out } => {
            render_output(local::run_board(action, &file, out.as_deref())?)
        }
        Command::Design { action } => render_output(design::run_design(action)?),
        Command::Base {
            action,
            file,
            table,
            search,
            ops,
            dry_run,
            out,
        } => render_output(local::run_base(
            action,
            &file,
            table,
            &search,
            &ops,
            dry_run,
            out.as_deref(),
        )?),
        Command::Remote {
            region,
            action,
            server,
            token,
            prefix,
            path,
            tool,
            args,
            body,
        } => {
            let server = hosted::Region::resolve(region, server.as_deref())?;
            let val = remote::run_remote(
                action,
                server,
                token.as_deref(),
                &prefix,
                &path,
                &tool,
                &args,
                &body,
            )?;
            Ok(Some(serde_json::to_string_pretty(&val)?))
        }
        Command::Server { addr, data_file } => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(server_cmd::run_server(&addr, data_file))?;
            Ok(None)
        }
        Command::Backup { data_file, out } => {
            let val = server_cmd::run_backup(data_file, out)?;
            Ok(Some(serde_json::to_string_pretty(&val)?))
        }
        Command::Restore { data_file, archive } => {
            let val = server_cmd::run_restore(data_file, archive)?;
            Ok(Some(serde_json::to_string_pretty(&val)?))
        }
        Command::Bench => {
            let report = bench::run_benchmarks()?;
            let pretty = serde_json::to_string_pretty(&report.json)?;
            if !report.passed {
                println!("{pretty}");
                return Err(CliError::Message(
                    "one or more benchmarks exceeded SLA".to_string(),
                ));
            }
            Ok(Some(pretty))
        }
        Command::Auth { action } => render_output(workspace_cmd::run_auth(action)?),
        Command::Workspace { action } => render_output(workspace_cmd::run_workspace(action)?),
        Command::Drive { action } => render_output(workspace_cmd::run_drive(action)?),
        Command::Wiki { action } => render_output(workspace_cmd::run_wiki(action)?),
        Command::Noema { action } => render_output(noema_cmd::run_noema(action)?),
        Command::Ai { action } => render_output(workspace_cmd::run_ai(action)?),
        Command::Chat { action } => render_output(workspace_cmd::run_chat(action)?),
        Command::Collab { action } => render_output(workspace_cmd::run_collab(action)?),
        Command::Admin { action } => render_output(workspace_cmd::run_admin(action)?),
    }
}

fn render_output(out: CommandOutput) -> CliResult<Option<String>> {
    match out {
        CommandOutput::Json(val) => Ok(Some(serde_json::to_string_pretty(&val)?)),
        CommandOutput::Raw(raw) => Ok(Some(raw)),
    }
}
