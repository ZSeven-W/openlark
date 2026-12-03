use std::time::Duration;

use reqwest::blocking::Client;
use thiserror::Error;

use crate::model::*;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Server returned status {status}: {body}")]
    Api { status: u16, body: String },
}

pub type ClientResult<T> = Result<T, ClientError>;

/// Blocking HTTP client talking to the pure-Rust `jiange-server` API.
#[derive(Debug, Clone)]
pub struct JiangeHttpClient {
    base_url: String,
    client: Client,
    bearer_token: Option<String>,
}

impl JiangeHttpClient {
    pub fn new(base_url: impl Into<String>) -> ClientResult<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let client = Client::builder()
            .cookie_store(true)
            .timeout(Duration::from_secs(5))
            .build()?;
        Ok(Self {
            base_url,
            client,
            bearer_token: None,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn set_bearer_token(&mut self, token: Option<String>) {
        self.bearer_token = token;
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> ClientResult<T> {
        let mut req = self.client.get(self.url(path));
        if let Some(tok) = &self.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req.send()?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body,
            });
        }
        Ok(resp.json::<T>()?)
    }

    fn post_json<B: serde::Serialize, T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> ClientResult<T> {
        let mut req = self.client.post(self.url(path)).json(body);
        if let Some(tok) = &self.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req.send()?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body: text,
            });
        }
        Ok(resp.json::<T>()?)
    }

    fn put_json<B: serde::Serialize, T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> ClientResult<T> {
        let mut req = self.client.put(self.url(path)).json(body);
        if let Some(tok) = &self.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req.send()?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body: text,
            });
        }
        Ok(resp.json::<T>()?)
    }

    fn patch_json<B: serde::Serialize, T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> ClientResult<T> {
        let mut req = self.client.patch(self.url(path)).json(body);
        if let Some(tok) = &self.bearer_token {
            req = req.bearer_auth(tok);
        }
        let resp = req.send()?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().unwrap_or_default();
            return Err(ClientError::Api {
                status: status.as_u16(),
                body: text,
            });
        }
        Ok(resp.json::<T>()?)
    }

    pub fn health(&self) -> ClientResult<serde_json::Value> {
        self.get_json("/healthz")
    }

    pub fn login(&mut self, email: &str, password: &str) -> ClientResult<MeResponse> {
        let me: MeResponse = self.post_json(
            "/api/auth/login",
            &AuthCredentials {
                email: email.to_string(),
                password: password.to_string(),
                name: None,
            },
        )?;
        if let Some(tok) = &me.token {
            self.bearer_token = Some(tok.clone());
        }
        Ok(me)
    }

    pub fn snapshot(&self) -> ClientResult<WorkspaceSnapshot> {
        self.get_json("/api/snapshot")
    }

    pub fn create_doc(&self, req: &CreateDocRequest) -> ClientResult<DocMeta> {
        self.post_json("/api/docs", req)
    }

    pub fn save_doc_content(&self, doc_id: u64, markdown: &str) -> ClientResult<DocContent> {
        #[derive(serde::Serialize)]
        struct Body<'a> {
            markdown: &'a str,
        }
        self.put_json(&format!("/api/docs/{doc_id}/content"), &Body { markdown })
    }

    pub fn trash_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/trash"), &serde_json::json!({}))
    }

    pub fn restore_doc(&self, doc_id: u64) -> ClientResult<DocMeta> {
        self.post_json(&format!("/api/docs/{doc_id}/restore"), &serde_json::json!({}))
    }

    pub fn send_message(&self, channel_id: u64, content: &str) -> ClientResult<ChatMessage> {
        self.post_json(
            &format!("/api/channels/{channel_id}/messages"),
            &SendMessageRequest {
                content: content.to_string(),
                linked_doc_id: None,
            },
        )
    }

    pub fn patch_sheet_cells(
        &self,
        doc_id: u64,
        req: &SheetCellsPatchRequest,
    ) -> ClientResult<SheetWorkbook> {
        self.post_json(&format!("/api/sheets/{doc_id}/cells"), req)
    }

    pub fn create_base_record(
        &self,
        doc_id: u64,
        req: &CreateBaseRecordRequest,
    ) -> ClientResult<BaseTable> {
        self.post_json(&format!("/api/bases/{doc_id}/records"), req)
    }

    pub fn patch_base_record(
        &self,
        doc_id: u64,
        record_id: u64,
        req: &PatchBaseRecordRequest,
    ) -> ClientResult<BaseTable> {
        self.patch_json(&format!("/api/bases/{doc_id}/records/{record_id}"), req)
    }

    pub fn ask_workspace(&self, question: &str) -> ClientResult<WorkspaceAskResponse> {
        self.post_json(
            "/api/ai/ask-workspace",
            &WorkspaceAskRequest {
                question: question.to_string(),
            },
        )
    }
}
