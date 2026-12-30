use openlark_core::client::OpenLarkHttpClient;
use serde_json::{json, Value};

use crate::cli::RemoteAction;
use crate::error::{CliError, CliResult};

fn normalize_prefix(prefix: &str) -> String {
    let trimmed = prefix.trim().trim_matches('/');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("/{trimmed}")
    }
}

pub fn resolve_remote_path(base_url: &str, prefix: &str, path: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let norm_prefix = normalize_prefix(prefix);
    let trimmed_path = path.trim();
    let p = if trimmed_path.is_empty() {
        "/".to_string()
    } else if trimmed_path.starts_with('/') {
        trimmed_path.to_string()
    } else {
        format!("/{trimmed_path}")
    };

    if norm_prefix.is_empty()
        || base.ends_with(&norm_prefix)
        || p == norm_prefix
        || p.starts_with(&format!("{norm_prefix}/"))
    {
        p
    } else {
        format!("{norm_prefix}{p}")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_remote(
    action: RemoteAction,
    server: Option<&str>,
    token: Option<&str>,
    prefix: &str,
    path: &str,
    tool: &str,
    args_json: &str,
    body_json: &str,
) -> CliResult<Value> {
    let server_url = server
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            CliError::Message("remote requires --server <url> or OPENLARK_SERVER".to_string())
        })?;

    if let Some(region) = crate::hosted::Region::parse_host(server_url) {
        if action != RemoteAction::Health || !matches!(prefix, "/api" | "") {
            return Err("Hosted workspaces use openlark hub or mcp --agent. Generic remote operations require a self-hosted server.".into());
        }
        return region.health();
    }
    let mut client = OpenLarkHttpClient::new(server_url)?;
    if let Some(tok) = token.map(str::trim).filter(|s| !s.is_empty()) {
        client.set_bearer_token(Some(tok.to_string()));
    }

    let norm_prefix = normalize_prefix(prefix);
    let is_default_prefix = norm_prefix == "/api" || norm_prefix.is_empty();

    match action {
        RemoteAction::Health => {
            if is_default_prefix {
                Ok(client.health()?)
            } else {
                let p = resolve_remote_path(server_url, &norm_prefix, "/health");
                Ok(client.get_raw(&p)?)
            }
        }
        RemoteAction::Tools => {
            if norm_prefix == "/api" {
                let tools = client.list_tools()?;
                Ok(json!({ "tools": tools }))
            } else {
                let p = resolve_remote_path(server_url, &norm_prefix, "/ai/tools");
                Ok(client.get_raw(&p)?)
            }
        }
        RemoteAction::Call => {
            let name = tool.trim();
            if name.is_empty() {
                return Err(CliError::Message(
                    "remote call requires --tool <name>".to_string(),
                ));
            }
            let args_val: Value = serde_json::from_str(args_json)
                .map_err(|e| CliError::Message(format!("invalid --args JSON: {e}")))?;
            if !args_val.is_object() {
                return Err(CliError::Message(
                    "--args must be a JSON object".to_string(),
                ));
            }
            if norm_prefix == "/api" {
                Ok(client.call_tool(name, args_val)?)
            } else {
                let encoded = urlencoding::encode(name);
                let p = resolve_remote_path(
                    server_url,
                    &norm_prefix,
                    &format!("/ai/tools/{encoded}"),
                );
                Ok(client.post_raw(&p, &args_val)?)
            }
        }
        RemoteAction::Get | RemoteAction::Post | RemoteAction::Patch | RemoteAction::Delete => {
            if path.trim().is_empty() {
                return Err(CliError::Message(format!(
                    "remote {action:?} requires --path <path>"
                )));
            }
            let resolved = resolve_remote_path(server_url, &norm_prefix, path);
            let body_val = if body_json.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(body_json)
                    .map_err(|e| CliError::Message(format!("invalid --body JSON: {e}")))?
            };
            match action {
                RemoteAction::Get => Ok(client.get_raw(&resolved)?),
                RemoteAction::Post => Ok(client.post_raw(&resolved, &body_val)?),
                RemoteAction::Patch => Ok(client.patch_raw(&resolved, &body_val)?),
                RemoteAction::Delete => Ok(client.delete_raw(&resolved)?),
                _ => unreachable!(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_remote_path_handles_prefixes_cleanly() {
        assert_eq!(
            resolve_remote_path("http://127.0.0.1:8080", "/api", "/docs"),
            "/api/docs"
        );
        assert_eq!(
            resolve_remote_path("http://127.0.0.1:8080", "/api", "/api/docs"),
            "/api/docs"
        );
        assert_eq!(
            resolve_remote_path("http://127.0.0.1:8080/api", "/api", "docs"),
            "/docs"
        );
        assert_eq!(
            resolve_remote_path("http://127.0.0.1:8080", "", "healthz"),
            "/healthz"
        );
        assert_eq!(
            resolve_remote_path("http://127.0.0.1:8080", "api/v1/", "ai/tools"),
            "/api/v1/ai/tools"
        );
    }
}
