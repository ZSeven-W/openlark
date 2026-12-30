//! Remote knowledge access is deliberately separate from the account client.
//! The environment supplies one scoped credential. A region may select one
//! official origin when no server is pinned. Stdio cannot change this choice.
use crate::error::{CliError, CliResult};
use crate::hosted::Region;
use clap::{Args, Subcommand};
use openlark_core::hub::agents;
use reqwest::{
    blocking::Client,
    header::{ACCEPT, AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE},
    redirect::Policy,
    StatusCode, Url,
};
use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, Read, Write},
    net::IpAddr,
    time::Duration,
};

const MAX_INPUT: usize = 64 * 1024;
const MAX_OUTPUT: u64 = 2 * 1024 * 1024;
const TRANSPORT_ERROR: &str = "Agent request failed. Check the configured origin and connection";
const INVALID_REPLY: &str = "Invalid or sensitive Agent response";

#[derive(Debug, Subcommand)]
pub enum RemoteCommand {
    /// Retrieve authorized evidence or a pending preview ID.
    Recall(DocumentQuery),
    /// Follow relationships between authorized sources on the remote server.
    Graph(DocumentQuery),
    /// Request verified project lessons under a separate notebook grant.
    Experience(Search),
    /// Redeem an approved preview once under the same Agent grant.
    Read {
        #[arg(long)]
        preview: String,
    },
    /// Show the current grant's evidence receipts without document text.
    Receipts,
    /// Submit a sanitized lesson for review using a receipt from this grant.
    Propose {
        #[arg(long)]
        receipt: String,
        #[arg(long)]
        goal: String,
        #[arg(long)]
        summary: String,
        #[arg(long)]
        result: String,
    },
}

#[derive(Debug, Args)]
pub struct DocumentQuery {
    #[command(flatten)]
    search: Search,
    /// Narrow this request to a document ID. Repeat to select several.
    #[arg(long)]
    doc: Vec<u64>,
}

#[derive(Debug, Args)]
pub struct Search {
    /// A short task to search for. Avoid including sensitive data.
    #[arg(long)]
    task: String,
    /// Exact recipient configured when the grant was issued.
    #[arg(long)]
    model: String,
    #[arg(long)]
    branch: Option<String>,
    /// Relative path for ranking. Repeat for additional files.
    #[arg(long)]
    file: Vec<String>,
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    max_bytes: Option<u64>,
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    max_tokens: Option<u64>,
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=12))]
    limit: Option<u8>,
}

impl Search {
    fn request(self, op: &str, docs: Vec<u64>) -> Value {
        let mut q = json!({
            "task": self.task, "model": self.model, "branch": self.branch,
            "maxBytes": self.max_bytes, "maxTokens": self.max_tokens, "limit": self.limit,
        });
        if !self.file.is_empty() {
            q["files"] = json!(self.file);
        }
        if !docs.is_empty() {
            q["docs"] = json!(docs);
        }
        q.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        json!({"op":op, "query":q})
    }
}

impl RemoteCommand {
    fn request(self) -> Value {
        match self {
            Self::Recall(q) => q.search.request("recall", q.doc),
            Self::Graph(q) => q.search.request("query_graph", q.doc),
            Self::Experience(q) => q.request("experience", vec![]),
            Self::Read { preview } => json!({"op":"read","preview":preview}),
            Self::Receipts => json!({"op":"receipts"}),
            Self::Propose {
                receipt,
                goal,
                summary,
                result,
            } => json!({
                "op":"propose","proposal":{"receipt":receipt,"goal":goal,"summary":summary,"result":result}
            }),
        }
    }
}

fn origin(raw: &str) -> CliResult<Url> {
    const INVALID: &str = "OPENLARK_SERVER must be an HTTPS origin or an HTTP loopback origin";
    let mut url = Url::parse(raw).map_err(|_| INVALID)?;
    let host = url.host_str().ok_or(INVALID)?;
    let local = host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || raw.contains(['@', '\\'])
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "/" | "/api" | "/api/")
    {
        return Err(INVALID.into());
    }
    // Avoid resolving the cleartext localhost exception through DNS.
    if host == "localhost" && url.scheme() == "http" {
        url.set_host(Some("127.0.0.1")).map_err(|_| INVALID)?;
    }
    Ok(url)
}

struct Agent {
    client: Client,
    origin: Url,
    token: String,
}

impl Agent {
    fn connect(region: Option<Region>) -> CliResult<Self> {
        let server = match env::var("OPENLARK_SERVER") {
            Ok(value) => Some(value),
            Err(env::VarError::NotPresent) => None,
            Err(_) => return Err("Invalid OPENLARK_SERVER".into()),
        };
        let target = Region::resolve(region, server.as_deref())?
            .ok_or("Select --region cn or global, or set OPENLARK_SERVER")?;
        let origin = origin(target)?;
        let token = env::var("OPENLARK_AGENT_TOKEN").map_err(|_| "Set OPENLARK_AGENT_TOKEN")?;
        if !token.starts_with("ola_")
            || token.len() != 68
            || !token[4..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Expected an independent OPENLARK_AGENT_TOKEN".into());
        }
        let client = Client::builder()
            .redirect(Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .referer(false)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| TRANSPORT_ERROR)?;
        Ok(Self {
            client,
            origin,
            token,
        })
    }

    fn send(&self, body: &Value, rpc: bool) -> CliResult<Value> {
        let mut url = self.origin.clone();
        url.set_path(if rpc { "/api/mcp" } else { "/api/agents" });
        let data = serde_json::to_string(body)?;
        if data.len() > MAX_INPUT || data.contains(&self.token) {
            return Err("Oversized or sensitive request".into());
        }
        let mut auth = reqwest::header::HeaderValue::from_str(&format!("Bearer {}", self.token))
            .map_err(|_| "Invalid Agent credential")?;
        auth.set_sensitive(true);
        let response = self
            .client
            .post(url)
            .header(AUTHORIZATION, auth)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CACHE_CONTROL, "no-store")
            .body(data)
            .send()
            .map_err(|_| TRANSPORT_ERROR)?;
        match response.status() {
            StatusCode::ACCEPTED if rpc && body["method"] == "notifications/initialized" => {
                return Ok(Value::Null);
            }
            StatusCode::OK => {}
            status => {
                let hint = match status.as_u16() {
                    400 => "check request parameters",
                    401 | 403 => "check the grant, expiry and recipient",
                    404 => "check the endpoint, resource or preview ID",
                    409 => "request a new preview after a change",
                    429 => "wait for review or retry later",
                    300..=399 => "redirects are disabled",
                    _ => "request unsuccessful",
                };
                return Err(CliError::Message(format!(
                    "Agent HTTP {}: {hint}",
                    status.as_u16()
                )));
            }
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| TRANSPORT_ERROR)?;
        if bytes.len() as u64 > MAX_OUTPUT {
            return Err(INVALID_REPLY.into());
        }
        // Parse before checking for an echoed credential, including JSON escapes.
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID_REPLY)?;
        if !reply.is_object() || reply.to_string().contains(&self.token) {
            return Err(INVALID_REPLY.into());
        }
        Ok(reply)
    }
}

pub fn run(cmd: RemoteCommand, region: Option<Region>) -> CliResult<Value> {
    let request = cmd.request();
    // Only the six client operations have constructors here. Never send owner
    // commands or pass caller-controlled paths through the generic client.
    let reply = Agent::connect(region)?.send(&request, false)?;
    if !matches!(
        reply["status"].as_str(),
        Some("empty" | "pending" | "ready" | "submitted")
    ) && !reply["receipts"].is_array()
    {
        return Err(INVALID_REPLY.into());
    }
    Ok(reply)
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn tool_arguments(params: &Value) -> Option<Value> {
    let name = params["name"].as_str()?;
    let tool = agents::tools().into_iter().find(|t| t["name"] == name)?;
    let schema = &tool["inputSchema"];
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let fields = args.as_object()?;
    if fields
        .keys()
        .any(|key| schema["properties"].get(key).is_none())
        || schema["required"]
            .as_array()?
            .iter()
            .any(|key| !fields.contains_key(key.as_str().unwrap_or("")))
    {
        return None;
    }
    Some(json!({"name":name,"arguments":args}))
}

impl Agent {
    fn bridge(&self, incoming: Value) -> Option<Value> {
        let id = incoming["id"].clone();
        let method = incoming["method"].as_str().unwrap_or_default();
        if incoming.to_string().contains(&self.token) {
            return Some(error(Value::Null, -32600, "Sensitive request refused"));
        }
        if incoming["jsonrpc"] != "2.0" || method.is_empty() {
            return Some(error(Value::Null, -32600, "Invalid JSON-RPC request"));
        }
        if incoming.get("id").is_none() {
            if method == "notifications/initialized" {
                let _ = self.send(&json!({"jsonrpc":"2.0","method":method}), true);
            }
            return None;
        }
        if !(id.is_string() || id.is_i64() || id.is_u64()) {
            return Some(error(Value::Null, -32600, "Invalid request ID"));
        }
        // Build a fresh envelope. Do not forward metadata, client-provided
        // credentials, arbitrary methods, filesystem or administration tools.
        let params = match method {
            "initialize" => json!({
                "protocolVersion":"2025-03-26",
                "clientInfo":{"name":"openlark-agent","version":env!("CARGO_PKG_VERSION")},
                "capabilities":{}
            }),
            "ping" | "tools/list" => json!({}),
            "tools/call" => match tool_arguments(&incoming["params"]) {
                Some(params) => params,
                None => {
                    return Some(error(
                        id,
                        -32602,
                        "Unknown knowledge tool or invalid arguments",
                    ))
                }
            },
            _ => return Some(error(id, -32601, "Unsupported method")),
        };
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let response = match self.send(&request, true) {
            Ok(r) if r["jsonrpc"] == "2.0" && r["id"] == id && r["result"].is_object() => r,
            Ok(_) => return Some(error(id, -32000, INVALID_REPLY)),
            Err(e) => return Some(error(id, -32000, &e.to_string())),
        };
        let result = &response["result"];
        let safe = match method {
            "initialize" if result["serverInfo"]["name"] == "OpenLark Knowledge" => json!({
                "protocolVersion":result["protocolVersion"],"serverInfo":result["serverInfo"],"capabilities":{"tools":{}}
            }),
            "ping" => json!({}),
            "tools/list" if result["tools"].is_array() => {
                // Prefer our trusted schemas over server-supplied descriptions.
                let mut known = agents::tools();
                known.retain(|tool| {
                    result["tools"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v["name"] == tool["name"])
                });
                json!({"tools":known})
            }
            "tools/call" if result["isError"] == true => json!({
                "isError":true, "content":[{"type":"text","text":"Knowledge tool request rejected. Check the grant, arguments and preview."}]
            }),
            "tools/call" if result["structuredContent"].is_object() => {
                let data = &result["structuredContent"];
                json!({"structuredContent":data,"content":[{"type":"text","text":data.to_string()}]})
            }
            _ => return Some(error(id, -32000, INVALID_REPLY)),
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":safe}))
    }
}

/// One newline-delimited JSON-RPC stream. No listener and no local tool server.
pub fn serve_stdio(region: Option<Region>) -> CliResult<()> {
    let agent = Agent::connect(region)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input
            .by_ref()
            .take((MAX_INPUT + 1) as u64)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let reply = if line.len() > MAX_INPUT {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Some(error(Value::Null, -32600, "Request exceeds 64 KiB"))
        } else if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        } else {
            match serde_json::from_slice(&line) {
                Ok(request) => agent.bridge(request),
                Err(_) => Some(error(Value::Null, -32700, "Invalid JSON")),
            }
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}
