//! Separate capability sets. Stdio is bound once, before reading input.
//! Never mix a directory, an Agent grant and the general office tool catalog.
use crate::error::CliResult;
use clap::Subcommand;
use openlark_core::hub::quality::benchmark;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::Path;

pub mod book;
pub mod code;
pub mod remote;
pub mod study;

#[derive(Debug, Subcommand)]
pub enum HubCommand {
    /// Search an explicitly selected local collection and verify citations
    Book {
        #[command(subcommand)]
        action: book::BookCommand,
    },
    /// Inspect source symbols, dependencies, impact and differences locally
    Code {
        #[command(subcommand)]
        action: code::CodeCommand,
    },
    /// Produce evidence-linked study materials locally
    Study {
        #[command(subcommand)]
        action: study::StudyCommand,
    },
    /// Run 100 synthetic evidence checks without sending any data
    Benchmark,
    #[command(flatten)]
    Remote(remote::RemoteCommand),
}
pub fn run(cmd: HubCommand) -> CliResult<Value> {
    run_in_region(cmd, None)
}
pub fn run_in_region(cmd: HubCommand, region: Option<crate::hosted::Region>) -> CliResult<Value> {
    if region.is_some() && !matches!(cmd, HubCommand::Remote(_)) {
        return Err("--region only applies to remote Agent operations".into());
    }
    match cmd {
        HubCommand::Book { action } => book::run(action),
        HubCommand::Code { action } => code::run(action),
        HubCommand::Study { action } => study::run(action),
        HubCommand::Benchmark => Ok(serde_json::to_value(benchmark::run())?),
        HubCommand::Remote(action) => remote::run(action, region),
    }
}
fn tools() -> Vec<Value> {
    let mut tools = book::tools();
    tools.extend(code::tools());
    tools.extend(study::tools());
    tools.push(json!({"name":"knowledge_benchmark","description":"Evaluate the retrieval engine on 100 synthetic cases without accessing the project or a model.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}}));
    tools
}
fn call(root: &Path, name: &str, args: Value) -> CliResult<Value> {
    let Some(fields) = args.as_object() else {
        return Err("Expected a JSON object".into());
    };
    let definition = tools()
        .into_iter()
        .find(|t| t["name"] == name)
        .ok_or("Unknown knowledge tool")?;
    let allowed = &definition["inputSchema"]["properties"];
    if fields.keys().any(|key| allowed.get(key).is_none()) {
        return Err("Unknown argument for this tool".into());
    }
    if name == "knowledge_benchmark" {
        return run(HubCommand::Benchmark);
    }
    // Do not silently follow a renamed root now pointing to another tree.
    if !root.is_dir() || root.canonicalize().ok().as_deref() != Some(root) {
        return Err("Selected folder is no longer available".into());
    }
    let value = if name.starts_with("knowledge_book_") {
        book::call(root, name, args)?
    } else if name.starts_with("knowledge_code_") {
        code::call(root, name, args)?
    } else if name.starts_with("knowledge_study_") {
        study::call(root, name, args)?
    } else {
        return Err("Unknown knowledge tool".into());
    };
    if serde_json::to_vec(&value)?.len() > 256 * 1024 {
        return Err("Narrow your query and try again".into());
    }
    Ok(value)
}
fn dispatch(root: &Path, req: Value) -> Option<Value> {
    let id = &req["id"];
    let err = |code, message: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
    };
    let Some(method) = req["method"].as_str() else {
        return err(-32600, "Invalid Request");
    };
    if req["jsonrpc"] != "2.0" || !(id.is_null() || id.is_string() || id.is_number()) {
        return err(-32600, "Invalid Request");
    }
    if id.is_null() {
        return None;
    }
    let result = match method {
        "initialize" => {
            json!({"protocolVersion":"2025-03-26","serverInfo":{"name":"OpenLark Local Knowledge","version":crate::VERSION},"capabilities":{"tools":{}}})
        }
        "tools/list" => json!({"tools":tools()}),
        "ping" => json!({}),
        "tools/call" => {
            let Some(name) = req["params"]["name"].as_str() else {
                return err(-32602, "Missing tool name");
            };
            let args = req["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call(root, name, args) {
                Ok(data) => {
                    let object = if data.is_object() {
                        data
                    } else {
                        json!({"items":data})
                    };
                    json!({"content":[{"type":"text","text":object.to_string()}],"structuredContent":object})
                }
                Err(_) => {
                    json!({"isError":true,"content":[{"type":"text","text":"Unable to complete this knowledge request. Check the tool parameters, selected sources and limits."}]})
                }
            }
        }
        _ => return err(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve(root: &Path) -> CliResult<()> {
    if root.as_os_str().is_empty()
        || !root.is_dir()
        || root.symlink_metadata()?.file_type().is_symlink()
    {
        return Err("Choose an existing project folder, not a link".into());
    }
    let root = book::checked_root(root)?;
    if root.parent().is_none() {
        return Err("Select a project folder".into());
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    loop {
        let mut buf = Vec::new();
        let n = input.by_ref().take(65537).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n > 65536 {
            return Err("MCP request exceeds 64 KiB".into());
        }
        if buf.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let resp = match serde_json::from_slice(&buf) {
            Ok(req) => dispatch(&root, req),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(resp) = resp {
            serde_json::to_writer(&mut output, &resp)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;
    #[test]
    fn modes_are_separate() {
        for mode in [&["--hub-root", "project"][..], &["--agent"][..]] {
            let cli =
                Cli::try_parse_from(["openlark", "mcp"].into_iter().chain(mode.iter().copied()))
                    .unwrap();
            assert!(matches!(cli.command, crate::cli::Command::Mcp { .. }));
        }
        assert!(Cli::try_parse_from(["openlark", "mcp", "--hub-root", "dir", "--agent"]).is_err());
        let http =
            Cli::try_parse_from(["openlark", "mcp", "--transport", "http", "--agent"]).unwrap();
        assert!(crate::execute(http).is_err());
    }
    #[test]
    fn only_scoped_tools_can_be_called() {
        let root = Path::new(".");
        let mut seen = std::collections::BTreeSet::new();
        for tool in tools() {
            let name = tool["name"].as_str().unwrap();
            assert!(name.starts_with("knowledge_"));
            assert!(seen.insert(name.to_owned()));
            assert!(call(root, name, json!({"root":"/"})).is_err());
        }
        assert!(seen.len() > 10);
        for tool in [
            "knowledge_propose",
            "knowledge_recall",
            "grant",
            "doc_apply_ops",
        ] {
            assert!(call(root, tool, json!({})).is_err());
        }
        assert!(dispatch(
            root,
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .is_none());
    }
}
