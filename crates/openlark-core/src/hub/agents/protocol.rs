//! The same tools and argument validation back hosted and self-hosted HTTP
//! and MCP. Owner approval is deliberately not an agent-callable tool.
use super::{Fault, Grant, Mode, Proposal, Query, Result, Scope};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn week() -> i64 {
    7
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum OwnerOp {
    Grant {
        name: String,
        #[serde(default)]
        notebook: String,
        model: String,
        #[serde(default)]
        mode: Mode,
        #[serde(default = "week")]
        days: i64,
        #[serde(default)]
        propose: bool,
        #[serde(default)]
        lessons: bool,
    },
    List,
    Inspect,
    Approve {
        preview: String,
        #[serde(default)]
        selected: BTreeSet<String>,
    },
    Deny {
        preview: String,
    },
    Revoke,
    Dismiss {
        receipt: String,
    },
}

pub struct OwnerRequest {
    pub workspace: u64,
    pub id: String,
    pub op: OwnerOp,
}
impl OwnerRequest {
    pub fn parse(mut body: Value) -> Result<Self> {
        let map = body.as_object_mut().ok_or(Fault::BadRequest)?;
        let workspace = map
            .remove("workspace")
            .and_then(|v| v.as_u64())
            .filter(|w| *w > 0)
            .ok_or(Fault::BadRequest)?;
        let id = match map.remove("id") {
            Some(Value::String(id))
                if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                id
            }
            Some(_) => return Err(Fault::BadRequest),
            None => String::new(),
        };
        let op = serde_json::from_value(body).map_err(|_| Fault::BadRequest)?;
        if id.is_empty() != matches!(op, OwnerOp::List | OwnerOp::Grant { .. }) {
            return Err(Fault::BadRequest);
        }
        Ok(Self { workspace, id, op })
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum ClientOp {
    Recall {
        query: Query,
    },
    Experience {
        query: Query,
    },
    #[serde(rename = "query_graph", alias = "queryGraph")]
    QueryGraph {
        query: Query,
    },
    Read {
        preview: String,
    },
    Receipts,
    Propose {
        proposal: Proposal,
    },
}

pub fn tools() -> Vec<Value> {
    let descriptor = |name: &str, description: &str, properties: Value, required: Value| {
        json!({
            "name":name,
            "description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        })
    };
    vec![
        descriptor("knowledge_recall","Request scoped evidence. A pending review returns no source text. Pass the configured model name exactly.",json!({
            "task":{"type":"string","maxLength":1024},"model":{"type":"string","maxLength":128},
            "branch":{"type":"string"},"files":{"type":"array","items":{"type":"string"},"maxItems":24},
            "docs":{"type":"array","items":{"type":"integer"},"maxItems":64},
            "maxBytes":{"type":"integer","minimum":1},"maxTokens":{"type":"integer","minimum":1},
            "limit":{"type":"integer","minimum":1,"maximum":12}
        }),json!(["task","model"])),
        descriptor("knowledge_graph","Query bounded relationships within permission-filtered notebook evidence. Review policy still applies.",json!({
            "task":{"type":"string","maxLength":1024},"model":{"type":"string","maxLength":128},
            "branch":{"type":"string"},"files":{"type":"array","items":{"type":"string"},"maxItems":24},
            "docs":{"type":"array","items":{"type":"integer"},"maxItems":64},
            "maxBytes":{"type":"integer","minimum":1},"maxTokens":{"type":"integer","minimum":1},
            "limit":{"type":"integer","minimum":1,"maximum":12}
        }),json!(["task","model"])),
        descriptor("knowledge_experience","Retrieve verified, current project lessons only when explicitly granted. Source IDs remain attached to each lesson.",json!({
            "task":{"type":"string","maxLength":1024},"model":{"type":"string","maxLength":128},
            "branch":{"type":"string"},"files":{"type":"array","items":{"type":"string"},"maxItems":24},
            "maxBytes":{"type":"integer","minimum":1},"maxTokens":{"type":"integer","minimum":1},
            "limit":{"type":"integer","minimum":1,"maximum":12}
        }),json!(["task","model"])),
        descriptor("knowledge_read","Redeem an approved evidence preview once, after revalidating its sources.",json!({"preview":{"type":"string"}}),json!(["preview"])),
        descriptor("knowledge_receipts","Read your grant's evidence receipts, without message text or credentials.",json!({}),json!([])),
        descriptor("knowledge_propose","Submit a plain-text candidate for human review using your own receipt. This does not execute or publish anything.",json!({
            "receipt":{"type":"string"},"goal":{"type":"string","maxLength":240},
            "summary":{"type":"string","maxLength":800},"result":{"type":"string","maxLength":400}
        }),json!(["receipt","goal","summary","result"])),
    ]
}

fn tool(name: &str, args: Value) -> Result<ClientOp> {
    let op = match name {
        "knowledge_experience" => json!({"op":"experience","query":args}),
        "knowledge_graph" => json!({"op":"query_graph","query":args}),
        "knowledge_recall" => json!({"op":"recall","query":args}),
        "knowledge_read" | "knowledge_receipts" => {
            let mut args = args;
            let fields = args.as_object_mut().ok_or(Fault::BadRequest)?;
            if fields.contains_key("op") {
                return Err(Fault::BadRequest);
            }
            fields.insert(
                "op".into(),
                json!(if name == "knowledge_read" {
                    "read"
                } else {
                    "receipts"
                }),
            );
            args
        }
        "knowledge_propose" => json!({"op":"propose","proposal":args}),
        _ => return Err(Fault::Missing),
    };
    serde_json::from_value(op).map_err(|_| Fault::BadRequest)
}

pub enum Wire {
    Http(ClientOp),
    Rpc(Value),
}
impl Wire {
    pub fn parse(body: Value) -> Result<Self> {
        if body.get("jsonrpc").is_some() {
            if body["jsonrpc"] != "2.0" {
                return Err(Fault::BadRequest);
            }
            return Ok(Self::Rpc(body));
        }
        Ok(Self::Http(
            serde_json::from_value(body).map_err(|_| Fault::BadRequest)?,
        ))
    }
    pub fn run(self, grant: &mut Grant, scope: &Scope<'_>) -> Result<Value> {
        grant.active(scope)?;
        match self {
            Self::Http(op) => grant.client(scope, op),
            Self::Rpc(body) => Ok(rpc(grant, scope, body)),
        }
    }
}

pub fn rpc(grant: &mut Grant, scope: &Scope<'_>, body: Value) -> Value {
    let id = body["id"].clone();
    let result = match body["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion":"2025-03-26",
            "serverInfo":{"name":"OpenLark Knowledge","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"tools":{}}
        }),
        Some("notifications/initialized") => return Value::Null,
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":tools()}),
        Some("tools/call") => {
            let args = body["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let name = body["params"]["name"].as_str().unwrap_or_default();
            match tool(name, args).and_then(|op| grant.client(scope, op)) {
                Ok(data) => {
                    json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data})
                }
                Err(err) => {
                    json!({"isError":true,"content":[{"type":"text","text":err.message()}]})
                }
            }
        }
        _ => {
            return json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}})
        }
    };
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
