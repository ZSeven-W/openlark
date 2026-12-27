//! The owner uses the existing authenticated desktop session. Neither the
//! bearer nor the customer capability is placed in a document or a query.
use crate::cloud_api::Session;
use serde_json::{json, Value};

pub fn handle(op: &str, mut data: Value, session: Option<&Session>) -> Result<Value, String> {
    let s = session.ok_or("请先登录云空间 · Sign in to a hosted workspace")?;
    if op == "copy" {
        let token = data["token"]
            .as_str()
            .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("Invalid delivery URL")?;
        let link = format!("{}/#share=delivery.{token}", s.delivery_origin());
        arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(link))
            .map_err(|_| "无法复制交付链接 · Clipboard unavailable".to_string())?;
        return Ok(json!({"copied":true}));
    }
    if !matches!(
        op,
        "list" | "inspect" | "publish" | "revoke" | "clear" | "resolve" | "files"
    ) {
        return Err("Unknown delivery request".into());
    }
    data.as_object_mut()
        .ok_or("Invalid delivery request")?
        .insert("op".into(), json!(op));
    let response = s
        .links(json!({"action":"delivery","request":data}))
        .map_err(|e| e.message().to_string())?;
    serde_json::from_str(&response).map_err(|_| "交付服务响应异常 · Invalid response".into())
}
