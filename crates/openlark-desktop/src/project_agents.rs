//! Credentials remain in the authenticated host. No writes to documents,
//! user preferences, model configuration, diagnostic logs or backup files.
use crate::cloud_api::Session;
use serde_json::{json, Value};
use std::io::Read;

pub fn handle(op: &str, mut data: Value, session: Option<&Session>) -> Result<Value, String> {
    if op == "copy" {
        let token = data["token"]
            .as_str()
            .filter(|s| {
                s.starts_with("ola_")
                    && s.len() == 68
                    && s[4..].bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or("无效凭据 · Invalid credential")?;
        arboard::Clipboard::new()
            .and_then(|mut clip| clip.set_text(token.to_owned()))
            .map_err(|_| "无法复制 · Clipboard unavailable".to_string())?;
        return Ok(json!({"copied":true}));
    }
    if !matches!(
        op,
        "list" | "grant" | "inspect" | "approve" | "deny" | "revoke" | "dismiss"
    ) {
        return Err("Unknown grant action".into());
    }
    let request = data.as_object_mut().ok_or("Invalid request")?;
    request.insert("op".into(), json!(op));
    let local_origin = request.remove("origin");
    let user_session = request.remove("session");
    let (mut value, origin): (Value, String) = if let Some(s) = session {
        if local_origin.is_some() || user_session.is_some() {
            return Err("Account changed".into());
        }
        let answer = s
            .links(json!({"action":"agent","request":data}))
            .map_err(|e| e.message().to_string())?;
        (
            serde_json::from_str(&answer).map_err(|_| "Invalid response")?,
            s.delivery_origin().to_owned(),
        )
    } else {
        let target = local_origin
            .as_ref()
            .and_then(Value::as_str)
            .ok_or("请先登录云空间 · Sign in first")?;
        let token = user_session
            .as_ref()
            .and_then(Value::as_str)
            .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or("请输入当前自建服务的登录凭据 · Provide a self-hosted session")?;
        let mut url = reqwest::Url::parse(target).map_err(|_| "Invalid service address")?;
        let loopback = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
        if !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
        {
            return Err("Require a secure server origin".into());
        }
        let origin = url.origin().ascii_serialization();
        url.set_path("/api/agents/manage");
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|_| "Client unavailable")?;
        let response = client
            .post(url)
            .bearer_auth(token)
            .json(&data)
            .send()
            .map_err(|_| "Network unavailable")?;
        if !response.status().is_success() {
            return Err(format!(
                "请检查授权或刷新 · HTTP {}",
                response.status().as_u16()
            ));
        }
        let mut bytes = Vec::new();
        response
            .take(2_097_153)
            .read_to_end(&mut bytes)
            .map_err(|_| "Read failed")?;
        if bytes.len() > 2_097_152 {
            return Err("Response too large".into());
        }
        (
            serde_json::from_slice(&bytes).map_err(|_| "Invalid response")?,
            origin,
        )
    };
    let obj = value.as_object_mut().ok_or("Invalid response")?;
    obj.insert("endpoint".into(), json!(format!("{origin}/api/agents")));
    Ok(value)
}
