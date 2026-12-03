use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    parse_key, Doc, Op, SyncClient, SyncClientOptions, SyncEvent, SyncStatus, ROOT,
};
use openlark_ooxml::markdown::{parse_markdown, to_markdown, MdBlock, MdSpan};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, COOKIE};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::model::{CellDelta, RemotePeer, RemoteSyncEvent};

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSubscription {
    #[serde(default)]
    pub doc_id: Option<u64>,
    #[serde(default)]
    pub sheet_id: Option<u64>,
    #[serde(default)]
    pub slides_id: Option<u64>,
    #[serde(default)]
    pub base_id: Option<u64>,
    #[serde(default)]
    pub rooms: Vec<String>,
}

#[derive(Clone, Default)]
pub struct SyncHandleConfig {
    pub base_url: String,
    pub bearer_token: Option<String>,
    pub session_cookie: Option<String>,
    pub subscription: SyncSubscription,
    pub on_wake: Option<WakeCallback>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHandleStatus {
    pub connected_channels: Vec<String>,
    pub doc_id: Option<u64>,
    pub doc_status: String,
    pub caught_up: bool,
    pub queued_events: usize,
}

enum EngineCommand {
    SendDocOps {
        doc_id: u64,
        ops: Vec<Op>,
    },
    SendDocMarkdown {
        doc_id: u64,
        markdown: String,
    },
    SendDocAwareness {
        doc_id: u64,
        state: Value,
    },
    SendJson {
        channel: String,
        payload: String,
    },
    SwitchSubscription(SyncSubscription),
    Shutdown,
}

struct SharedState {
    events: Vec<RemoteSyncEvent>,
    connected_channels: HashMap<String, bool>,
    active_doc_id: Option<u64>,
    doc_status: String,
    caught_up: bool,
    on_wake: Option<WakeCallback>,
}

impl SharedState {
    fn push_event(&mut self, ev: RemoteSyncEvent) {
        self.events.push(ev);
        if let Some(cb) = &self.on_wake {
            cb();
        }
    }
}

/// Thread-safe, non-blocking handle driving binary CRDT (`/api/sync?protocol=3`)
/// and JSON WebSocket collaboration channels on a background `tokio` runtime.
pub struct OpenLarkSyncHandle {
    shared: Arc<Mutex<SharedState>>,
    cmd_tx: mpsc::UnboundedSender<EngineCommand>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl OpenLarkSyncHandle {
    pub fn connect(config: SyncHandleConfig) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("openlark-sync")
            .build()
            .map_err(|e| format!("failed to build tokio runtime: {e}"))?;

        let shared = Arc::new(Mutex::new(SharedState {
            events: Vec::new(),
            connected_channels: HashMap::new(),
            active_doc_id: config.subscription.doc_id,
            doc_status: "connecting".to_string(),
            caught_up: false,
            on_wake: config.on_wake.clone(),
        }));

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let shared_bg = Arc::clone(&shared);
        let cfg_bg = config.clone();

        runtime.spawn(async move {
            run_supervisor(cfg_bg, shared_bg, cmd_rx).await;
        });

        Ok(Self {
            shared,
            cmd_tx,
            runtime: Some(runtime),
        })
    }

    pub fn set_on_wake(&self, cb: Option<WakeCallback>) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.on_wake = cb;
        }
    }

    pub fn poll_events(&self) -> Vec<RemoteSyncEvent> {
        if let Ok(mut guard) = self.shared.lock() {
            std::mem::take(&mut guard.events)
        } else {
            Vec::new()
        }
    }

    pub fn send_doc_ops(&self, doc_id: u64, ops: Vec<Op>) -> Result<(), String> {
        self.cmd_tx
            .send(EngineCommand::SendDocOps { doc_id, ops })
            .map_err(|e| e.to_string())
    }

    /// Diff the local markdown snapshot against the live CRDT `Doc` inside the worker
    /// and push minimal Fugue/LWW CRDT ops over `/api/sync`.
    pub fn send_doc_markdown(&self, doc_id: u64, markdown: &str) -> Result<(), String> {
        self.cmd_tx
            .send(EngineCommand::SendDocMarkdown {
                doc_id,
                markdown: markdown.to_string(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn send_doc_awareness(&self, doc_id: u64, state: Value) -> Result<(), String> {
        self.cmd_tx
            .send(EngineCommand::SendDocAwareness { doc_id, state })
            .map_err(|e| e.to_string())
    }

    pub fn send_sheet_cursor(
        &self,
        doc_id: u64,
        sheet_id: u64,
        a1: &str,
        peer: Option<RemotePeer>,
    ) -> Result<(), String> {
        let payload = json!({
            "type": "cursor",
            "docId": doc_id,
            "sheetId": sheet_id,
            "a1": a1,
            "peer": peer,
        });
        self.cmd_tx
            .send(EngineCommand::SendJson {
                channel: format!("sheet:{doc_id}"),
                payload: payload.to_string(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn send_slides_cursor(
        &self,
        doc_id: u64,
        slide_index: usize,
        peer: Option<RemotePeer>,
    ) -> Result<(), String> {
        let payload = json!({
            "type": "cursor",
            "docId": doc_id,
            "slideIndex": slide_index,
            "peer": peer,
        });
        self.cmd_tx
            .send(EngineCommand::SendJson {
                channel: format!("slides:{doc_id}"),
                payload: payload.to_string(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn send_slides_presenter(
        &self,
        doc_id: u64,
        slide_index: usize,
        presenting: bool,
        presenter: &str,
    ) -> Result<(), String> {
        let payload = json!({
            "type": "presenter",
            "docId": doc_id,
            "slideIndex": slide_index,
            "presenting": presenting,
            "presenter": presenter,
        });
        self.cmd_tx
            .send(EngineCommand::SendJson {
                channel: format!("slides:{doc_id}"),
                payload: payload.to_string(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn send_room_json(&self, room: &str, payload: Value) -> Result<(), String> {
        self.cmd_tx
            .send(EngineCommand::SendJson {
                channel: format!("room:{room}"),
                payload: payload.to_string(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn switch_subscription(&self, sub: SyncSubscription) -> Result<(), String> {
        if let Ok(mut guard) = self.shared.lock() {
            guard.active_doc_id = sub.doc_id;
        }
        self.cmd_tx
            .send(EngineCommand::SwitchSubscription(sub))
            .map_err(|e| e.to_string())
    }

    pub fn status(&self) -> SyncHandleStatus {
        if let Ok(guard) = self.shared.lock() {
            let connected_channels = guard
                .connected_channels
                .iter()
                .filter_map(|(k, &v)| if v { Some(k.clone()) } else { None })
                .collect();
            SyncHandleStatus {
                connected_channels,
                doc_id: guard.active_doc_id,
                doc_status: guard.doc_status.clone(),
                caught_up: guard.caught_up,
                queued_events: guard.events.len(),
            }
        } else {
            SyncHandleStatus::default()
        }
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(EngineCommand::Shutdown);
    }
}

impl Drop for OpenLarkSyncHandle {
    fn drop(&mut self) {
        self.shutdown();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
    }
}

// ---------------------------------------------------------------------------
// Background Supervisor & Workers
// ---------------------------------------------------------------------------

enum WorkerCmd {
    DocOps(Vec<Op>),
    DocMarkdown(String),
    DocAware(Value),
    JsonText(String),
    Stop,
}

struct ActiveWorker {
    tx: mpsc::UnboundedSender<WorkerCmd>,
}

async fn run_supervisor(
    config: SyncHandleConfig,
    shared: Arc<Mutex<SharedState>>,
    mut cmd_rx: mpsc::UnboundedReceiver<EngineCommand>,
) {
    let mut workers: HashMap<String, ActiveWorker> = HashMap::new();
    apply_subscription(&config, &shared, &config.subscription, &mut workers);

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            EngineCommand::SendDocOps { doc_id, ops } => {
                let key = format!("doc:{doc_id}");
                if let Some(w) = workers.get(&key) {
                    let _ = w.tx.send(WorkerCmd::DocOps(ops));
                }
            }
            EngineCommand::SendDocMarkdown { doc_id, markdown } => {
                let key = format!("doc:{doc_id}");
                if let Some(w) = workers.get(&key) {
                    let _ = w.tx.send(WorkerCmd::DocMarkdown(markdown));
                }
            }
            EngineCommand::SendDocAwareness { doc_id, state } => {
                let key = format!("doc:{doc_id}");
                if let Some(w) = workers.get(&key) {
                    let _ = w.tx.send(WorkerCmd::DocAware(state));
                }
            }
            EngineCommand::SendJson { channel, payload } => {
                if let Some(w) = workers.get(&channel) {
                    let _ = w.tx.send(WorkerCmd::JsonText(payload));
                }
            }
            EngineCommand::SwitchSubscription(next_sub) => {
                apply_subscription(&config, &shared, &next_sub, &mut workers);
            }
            EngineCommand::Shutdown => {
                for (_, w) in workers.drain() {
                    let _ = w.tx.send(WorkerCmd::Stop);
                }
                break;
            }
        }
    }
}

fn desired_channels(sub: &SyncSubscription) -> Vec<(String, WorkerKind)> {
    let mut out = Vec::new();
    if let Some(id) = sub.doc_id {
        out.push((format!("doc:{id}"), WorkerKind::BinaryDoc(id)));
    }
    if let Some(id) = sub.sheet_id {
        out.push((format!("sheet:{id}"), WorkerKind::JsonSheet(id)));
    }
    if let Some(id) = sub.slides_id {
        out.push((format!("slides:{id}"), WorkerKind::JsonSlides(id)));
    }
    if let Some(id) = sub.base_id {
        out.push((format!("base:{id}"), WorkerKind::JsonBase(id)));
    }
    for r in &sub.rooms {
        out.push((format!("room:{r}"), WorkerKind::JsonRoom(r.clone())));
    }
    out
}

#[derive(Clone)]
enum WorkerKind {
    BinaryDoc(u64),
    JsonSheet(u64),
    JsonSlides(u64),
    JsonBase(u64),
    JsonRoom(String),
}

fn apply_subscription(
    config: &SyncHandleConfig,
    shared: &Arc<Mutex<SharedState>>,
    sub: &SyncSubscription,
    workers: &mut HashMap<String, ActiveWorker>,
) {
    let desired = desired_channels(sub);
    let desired_keys: Vec<String> = desired.iter().map(|(k, _)| k.clone()).collect();

    let to_remove: Vec<String> = workers
        .keys()
        .filter(|k| !desired_keys.contains(k))
        .cloned()
        .collect();
    for k in to_remove {
        if let Some(w) = workers.remove(&k) {
            let _ = w.tx.send(WorkerCmd::Stop);
        }
        if let Ok(mut g) = shared.lock() {
            g.connected_channels.remove(&k);
        }
    }

    for (key, kind) in desired {
        if workers.contains_key(&key) {
            continue;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let cfg = config.clone();
        let sh = Arc::clone(shared);
        let ch_name = key.clone();
        tokio::spawn(async move {
            match kind {
                WorkerKind::BinaryDoc(doc_id) => {
                    run_binary_doc_worker(cfg, sh, ch_name, doc_id, rx).await;
                }
                other => {
                    run_json_worker(cfg, sh, ch_name, other, rx).await;
                }
            }
        });
        workers.insert(key, ActiveWorker { tx });
    }
}

fn to_ws_url(base_url: &str, path: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let ws_base = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        trimmed.to_string()
    } else {
        format!("ws://{trimmed}")
    };
    format!("{ws_base}{path}")
}

fn build_ws_request(
    url: &str,
    bearer_token: Option<&str>,
    session_cookie: Option<&str>,
) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, String> {
    let mut req = url
        .into_client_request()
        .map_err(|e| format!("invalid ws url '{url}': {e}"))?;
    if let Some(tok) = bearer_token {
        let hv = HeaderValue::from_str(&format!("Bearer {tok}"))
            .map_err(|e| format!("invalid bearer token: {e}"))?;
        req.headers_mut().insert(AUTHORIZATION, hv);
    }
    if let Some(cookie) = session_cookie {
        let hv = HeaderValue::from_str(cookie).map_err(|e| format!("invalid cookie: {e}"))?;
        req.headers_mut().insert(COOKIE, hv);
    }
    Ok(req)
}

fn doc_to_markdown(doc: &mut Doc) -> String {
    let view = doc.view();
    let blocks: Vec<MdBlock> = view
        .blocks
        .into_iter()
        .map(|bv| {
            let text: String = bv.spans.iter().map(|s| s.text.as_str()).collect();
            let spans: Vec<MdSpan> = bv
                .spans
                .into_iter()
                .map(|s| MdSpan::with_marks(s.text, s.marks))
                .collect();
            MdBlock {
                kind: bv.block_type,
                text,
                props: bv.props,
                spans,
            }
        })
        .collect();
    to_markdown(&blocks)
}

fn apply_markdown_diff_to_doc(doc: &mut Doc, markdown: &str) -> Vec<Op> {
    if doc_to_markdown(doc) == markdown {
        return Vec::new();
    }
    let target = parse_markdown(markdown);
    let existing = doc.view().blocks;
    let common = existing.len().min(target.len());
    let mut ops = Vec::new();

    for i in 0..common {
        let old_blk = &existing[i];
        let Some(old_id) = parse_key(&old_blk.id) else {
            continue;
        };
        let new_blk = &target[i];
        let new_text = if !new_blk.spans.is_empty() {
            new_blk.spans.iter().map(|s| s.text.as_str()).collect::<String>()
        } else {
            new_blk.text.clone()
        };

        if old_blk.block_type == new_blk.kind {
            for (k, v) in &new_blk.props {
                if old_blk.props.get(k) != Some(v) {
                    if let Ok(op) = doc.set_prop(old_id, k, v) {
                        ops.push(op);
                    }
                }
            }
            let old_text: String = old_blk.spans.iter().map(|s| s.text.as_str()).collect();
            if old_text != new_text {
                let old_chars: Vec<char> = old_text.chars().collect();
                let new_chars: Vec<char> = new_text.chars().collect();
                let mut prefix = 0usize;
                let max_p = old_chars.len().min(new_chars.len());
                while prefix < max_p && old_chars[prefix] == new_chars[prefix] {
                    prefix += 1;
                }
                let mut suffix = 0usize;
                let max_s = (old_chars.len() - prefix).min(new_chars.len() - prefix);
                while suffix < max_s
                    && old_chars[old_chars.len() - 1 - suffix]
                        == new_chars[new_chars.len() - 1 - suffix]
                {
                    suffix += 1;
                }
                let del_len = old_chars.len() - prefix - suffix;
                if del_len > 0 {
                    if let Ok(del_ops) = doc.delete_text(old_id, prefix, del_len) {
                        ops.extend(del_ops);
                    }
                }
                let ins: String = new_chars[prefix..new_chars.len() - suffix].iter().collect();
                if !ins.is_empty() {
                    if let Ok(Some(ins_op)) = doc.insert_text(old_id, prefix, &ins) {
                        ops.push(ins_op);
                    }
                }
            }
        } else {
            if let Ok(del_op) = doc.delete_block(old_id) {
                ops.push(del_op);
            }
            if let Ok(create_op) = doc.create_block(&new_blk.kind, ROOT, i) {
                let bid = match create_op {
                    Op::BCreate { id, .. } => id,
                    _ => continue,
                };
                ops.push(create_op);
                for (k, v) in &new_blk.props {
                    if let Ok(pop) = doc.set_prop(bid, k, v) {
                        ops.push(pop);
                    }
                }
                if !new_text.is_empty() {
                    if let Ok(Some(ins_op)) = doc.insert_text(bid, 0, &new_text) {
                        ops.push(ins_op);
                    }
                }
            }
        }
    }

    for new_blk in target.iter().skip(common) {
        if let Ok(create_op) = doc.create_block(&new_blk.kind, ROOT, usize::MAX) {
            let bid = match create_op {
                Op::BCreate { id, .. } => id,
                _ => continue,
            };
            ops.push(create_op);
            for (k, v) in &new_blk.props {
                if let Ok(pop) = doc.set_prop(bid, k, v) {
                    ops.push(pop);
                }
            }
            let new_text = if !new_blk.spans.is_empty() {
                new_blk.spans.iter().map(|s| s.text.as_str()).collect::<String>()
            } else {
                new_blk.text.clone()
            };
            if !new_text.is_empty() {
                if let Ok(Some(ins_op)) = doc.insert_text(bid, 0, &new_text) {
                    ops.push(ins_op);
                }
            }
        }
    }

    for old_blk in existing.iter().skip(common).rev() {
        if let Some(old_id) = parse_key(&old_blk.id) {
            if let Ok(del_op) = doc.delete_block(old_id) {
                ops.push(del_op);
            }
        }
    }

    ops
}

async fn run_binary_doc_worker(
    config: SyncHandleConfig,
    shared: Arc<Mutex<SharedState>>,
    channel: String,
    doc_id: u64,
    mut rx: mpsc::UnboundedReceiver<WorkerCmd>,
) {
    let url = to_ws_url(&config.base_url, &format!("/api/sync?protocol=3&docId={doc_id}"));
    let mut client = SyncClient::new(doc_id, SyncClientOptions::default());
    let mut backoff_ms = 500u64;
    let mut attempt = 0u32;
    let mut sent_snapshot = false;
    let mut pending_markdown: Option<String> = None;

    loop {
        let req = match build_ws_request(
            &url,
            config.bearer_token.as_deref(),
            config.session_cookie.as_deref(),
        ) {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut g) = shared.lock() {
                    g.push_event(RemoteSyncEvent::DocError {
                        doc_id,
                        code: "invalid_url".into(),
                        message: e,
                    });
                }
                return;
            }
        };

        match connect_async(req).await {
            Ok((ws_stream, _)) => {
                backoff_ms = 500;
                attempt = 0;
                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), true);
                }
                let (mut sink, mut stream) = ws_stream.split();
                let _ = client.open();
                flush_binary_client(&mut client, &mut sink).await;
                emit_sync_events(&mut client, &shared, doc_id, &mut sent_snapshot);

                let mut disconnected_reason: Option<String> = None;
                let mut stop_requested = false;

                loop {
                    tokio::select! {
                        cmd = rx.recv() => {
                            match cmd {
                                Some(WorkerCmd::DocOps(ops)) => {
                                    if let Some(doc) = client.doc.as_mut() {
                                        for op in &ops {
                                            let _ = doc.apply(op.clone());
                                        }
                                    }
                                    if let Err(e) = client.push(ops) {
                                        if let Ok(mut g) = shared.lock() {
                                            g.push_event(RemoteSyncEvent::DocError {
                                                doc_id,
                                                code: "push_error".into(),
                                                message: e.to_string(),
                                            });
                                        }
                                    }
                                    flush_binary_client(&mut client, &mut sink).await;
                                    emit_sync_events(&mut client, &shared, doc_id, &mut sent_snapshot);
                                }
                                Some(WorkerCmd::DocMarkdown(md)) => {
                                    if !client.projection_only() {
                                        if let Some(doc) = client.doc.as_mut() {
                                            let ops = apply_markdown_diff_to_doc(doc, &md);
                                            if !ops.is_empty() {
                                                let _ = client.push(ops);
                                                flush_binary_client(&mut client, &mut sink).await;
                                                emit_sync_events(&mut client, &shared, doc_id, &mut sent_snapshot);
                                            }
                                        } else {
                                            pending_markdown = Some(md);
                                        }
                                    } else if client.doc.is_none() {
                                        pending_markdown = Some(md);
                                    }
                                }
                                Some(WorkerCmd::DocAware(state)) => {
                                    let _ = client.set_awareness(&state);
                                    flush_binary_client(&mut client, &mut sink).await;
                                }
                                Some(WorkerCmd::Stop) | None => {
                                    stop_requested = true;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        inbound = stream.next() => {
                            match inbound {
                                Some(Ok(Message::Binary(bytes))) => {
                                    if let Err(e) = client.receive(&bytes) {
                                        if let Ok(mut g) = shared.lock() {
                                            g.push_event(RemoteSyncEvent::DocError {
                                                doc_id,
                                                code: "protocol_error".into(),
                                                message: e.to_string(),
                                            });
                                        }
                                    } else {
                                        if let Some(md) = pending_markdown.take() {
                                            if !client.projection_only() {
                                                if let Some(doc) = client.doc.as_mut() {
                                                    let ops = apply_markdown_diff_to_doc(doc, &md);
                                                    if !ops.is_empty() {
                                                        let _ = client.push(ops);
                                                    }
                                                }
                                            }
                                        }
                                        flush_binary_client(&mut client, &mut sink).await;
                                        emit_sync_events(&mut client, &shared, doc_id, &mut sent_snapshot);
                                    }
                                }
                                Some(Ok(Message::Ping(p))) => {
                                    let _ = sink.send(Message::Pong(p)).await;
                                }
                                Some(Ok(Message::Close(cf))) => {
                                    disconnected_reason = Some(
                                        cf.map(|f| f.reason.to_string()).unwrap_or_else(|| "closed".into())
                                    );
                                    break;
                                }
                                Some(Err(e)) => {
                                    disconnected_reason = Some(e.to_string());
                                    break;
                                }
                                None => {
                                    disconnected_reason = Some("eof".into());
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                client.close();
                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), false);
                }
                emit_sync_events(&mut client, &shared, doc_id, &mut sent_snapshot);

                if stop_requested {
                    return;
                }
                if let Some(reason) = disconnected_reason {
                    if let Ok(mut g) = shared.lock() {
                        g.push_event(RemoteSyncEvent::Disconnected {
                            channel: channel.clone(),
                            reason,
                        });
                    }
                }
            }
            Err(e) => {
                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), false);
                    g.push_event(RemoteSyncEvent::Disconnected {
                        channel: channel.clone(),
                        reason: e.to_string(),
                    });
                }
            }
        }

        attempt += 1;
        if let Ok(mut g) = shared.lock() {
            g.push_event(RemoteSyncEvent::Reconnecting {
                channel: channel.clone(),
                attempt,
                backoff_ms,
            });
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
            cmd = rx.recv() => {
                if matches!(cmd, Some(WorkerCmd::Stop) | None) {
                    return;
                }
            }
        }
        backoff_ms = (backoff_ms * 2).min(30_000);
    }
}

async fn flush_binary_client<S>(client: &mut SyncClient, sink: &mut S)
where
    S: SinkExt<Message> + Unpin,
{
    for frame in client.take_outgoing() {
        if sink.send(Message::Binary(frame.into())).await.is_err() {
            break;
        }
    }
}

fn emit_sync_events(
    client: &mut SyncClient,
    shared: &Arc<Mutex<SharedState>>,
    doc_id: u64,
    sent_snapshot: &mut bool,
) {
    let evs = client.take_events();
    if evs.is_empty() {
        return;
    }
    let mut out = Vec::new();
    for ev in evs {
        match ev {
            SyncEvent::BeforeRemote => {}
            SyncEvent::Change { remote } => {
                let md = client
                    .doc
                    .as_mut()
                    .map(doc_to_markdown)
                    .unwrap_or_default();
                let seq = client.last_seq;
                if !*sent_snapshot && remote {
                    *sent_snapshot = true;
                    let mode_str = match client.sync_mode() {
                        Some(openlark_collab::SyncMode::View) => "view",
                        _ => "edit",
                    }
                    .to_string();
                    out.push(RemoteSyncEvent::DocConnected {
                        doc_id,
                        client_id: client.client_id,
                        head_seq: seq,
                        mode: mode_str,
                    });
                    out.push(RemoteSyncEvent::DocSnapshot {
                        doc_id,
                        markdown: md,
                        revision: seq,
                        seq,
                    });
                } else {
                    out.push(RemoteSyncEvent::DocUpdated {
                        doc_id,
                        remote,
                        markdown: md,
                        seq,
                    });
                }
            }
            SyncEvent::Peers(peers) => {
                let mapped: Vec<RemotePeer> = peers
                    .into_iter()
                    .map(|p| {
                        let name = p
                            .state
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Peer")
                            .to_string();
                        let initials = p
                            .state
                            .get("initials")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| name.chars().take(1).collect());
                        let color_hex = p
                            .state
                            .get("colorHex")
                            .or_else(|| p.state.get("color"))
                            .and_then(Value::as_str)
                            .unwrap_or("#1456F0")
                            .to_string();
                        RemotePeer {
                            client_id: p.client_id,
                            user_id: p.state.get("userId").and_then(Value::as_u64),
                            name,
                            initials,
                            color_hex,
                            cursor: p.state.get("cursor").cloned(),
                            selection: p.state.get("selection").cloned(),
                            state: p.state,
                        }
                    })
                    .collect();
                out.push(RemoteSyncEvent::DocPeers {
                    doc_id,
                    peers: mapped,
                });
            }
            SyncEvent::Status(st) => {
                let s = match st {
                    SyncStatus::Connecting => "connecting",
                    SyncStatus::Synced => "synced",
                    SyncStatus::Syncing => "syncing",
                    SyncStatus::Offline => "offline",
                }
                .to_string();
                if let Ok(mut g) = shared.lock() {
                    g.doc_status = s.clone();
                }
                out.push(RemoteSyncEvent::DocStatus {
                    doc_id,
                    status: s,
                    caught_up: client.caught_up(),
                });
            }
            SyncEvent::CaughtUp(cu) => {
                if let Ok(mut g) = shared.lock() {
                    g.caught_up = cu;
                }
                let s = match client.status() {
                    SyncStatus::Connecting => "connecting",
                    SyncStatus::Synced => "synced",
                    SyncStatus::Syncing => "syncing",
                    SyncStatus::Offline => "offline",
                }
                .to_string();
                out.push(RemoteSyncEvent::DocStatus {
                    doc_id,
                    status: s,
                    caught_up: cu,
                });
            }
            SyncEvent::Blocked(reason) => {
                out.push(RemoteSyncEvent::DocBlocked { doc_id, reason });
            }
            SyncEvent::Error { code, message } => {
                out.push(RemoteSyncEvent::DocError {
                    doc_id,
                    code,
                    message,
                });
            }
        }
    }
    if let Ok(mut g) = shared.lock() {
        for e in out {
            g.push_event(e);
        }
    }
}

async fn run_json_worker(
    config: SyncHandleConfig,
    shared: Arc<Mutex<SharedState>>,
    channel: String,
    kind: WorkerKind,
    mut rx: mpsc::UnboundedReceiver<WorkerCmd>,
) {
    let path = match &kind {
        WorkerKind::JsonSheet(id) => format!("/api/sheets/{id}/ws"),
        WorkerKind::JsonSlides(id) => format!("/api/slides/{id}/ws"),
        WorkerKind::JsonBase(id) => format!("/api/bases/{id}/sync"),
        WorkerKind::JsonRoom(room) => format!("/api/sync/{room}"),
        WorkerKind::BinaryDoc(_) => return,
    };
    let url = to_ws_url(&config.base_url, &path);
    let mut backoff_ms = 500u64;
    let mut attempt = 0u32;

    loop {
        let req = match build_ws_request(
            &url,
            config.bearer_token.as_deref(),
            config.session_cookie.as_deref(),
        ) {
            Ok(r) => r,
            Err(_) => return,
        };

        match connect_async(req).await {
            Ok((ws_stream, _)) => {
                backoff_ms = 500;
                attempt = 0;
                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), true);
                }
                let (mut sink, mut stream) = ws_stream.split();
                let mut stop_requested = false;
                let mut reason = None;

                loop {
                    tokio::select! {
                        cmd = rx.recv() => {
                            match cmd {
                                #[allow(clippy::collapsible_match)]
                                Some(WorkerCmd::JsonText(txt)) => {
                                    if sink.send(Message::Text(txt.into())).await.is_err() {
                                        reason = Some("send_failed".into());
                                        break;
                                    }
                                }
                                Some(WorkerCmd::Stop) | None => {
                                    stop_requested = true;
                                    break;
                                }
                                _ => {}
                            }
                        }
                        inbound = stream.next() => {
                            match inbound {
                                Some(Ok(Message::Text(txt))) => {
                                    if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                                        let ev = map_json_event(&kind, val);
                                        if let Ok(mut g) = shared.lock() {
                                            g.push_event(ev);
                                        }
                                    }
                                }
                                Some(Ok(Message::Ping(p))) => {
                                    let _ = sink.send(Message::Pong(p)).await;
                                }
                                Some(Ok(Message::Close(_))) => {
                                    reason = Some("closed".into());
                                    break;
                                }
                                Some(Err(e)) => {
                                    reason = Some(e.to_string());
                                    break;
                                }
                                None => {
                                    reason = Some("eof".into());
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), false);
                }
                if stop_requested {
                    return;
                }
                if let Some(r) = reason {
                    if let Ok(mut g) = shared.lock() {
                        g.push_event(RemoteSyncEvent::Disconnected {
                            channel: channel.clone(),
                            reason: r,
                        });
                    }
                }
            }
            Err(e) => {
                if let Ok(mut g) = shared.lock() {
                    g.connected_channels.insert(channel.clone(), false);
                    g.push_event(RemoteSyncEvent::Disconnected {
                        channel: channel.clone(),
                        reason: e.to_string(),
                    });
                }
            }
        }

        attempt += 1;
        if let Ok(mut g) = shared.lock() {
            g.push_event(RemoteSyncEvent::Reconnecting {
                channel: channel.clone(),
                attempt,
                backoff_ms,
            });
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
            cmd = rx.recv() => {
                if matches!(cmd, Some(WorkerCmd::Stop) | None) {
                    return;
                }
            }
        }
        backoff_ms = (backoff_ms * 2).min(30_000);
    }
}

fn map_json_event(kind: &WorkerKind, val: Value) -> RemoteSyncEvent {
    let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        WorkerKind::JsonSheet(doc_id) => match msg_type {
            "cursor" => {
                let sheet_id = val.get("sheetId").and_then(Value::as_u64).unwrap_or(1);
                let a1 = val
                    .get("a1")
                    .and_then(Value::as_str)
                    .unwrap_or("A1")
                    .to_string();
                let peer = val
                    .get("peer")
                    .cloned()
                    .and_then(|p| serde_json::from_value(p).ok())
                    .unwrap_or_default();
                RemoteSyncEvent::SheetCursor {
                    doc_id: *doc_id,
                    sheet_id,
                    peer,
                    a1,
                }
            }
            _ => {
                let sheet_id = val.get("sheetId").and_then(Value::as_u64).unwrap_or(1);
                let cells: Vec<CellDelta> = val
                    .get("cells")
                    .cloned()
                    .and_then(|c| serde_json::from_value(c).ok())
                    .unwrap_or_default();
                RemoteSyncEvent::SheetCellsPatched {
                    doc_id: *doc_id,
                    sheet_id,
                    cells,
                }
            }
        },
        WorkerKind::JsonSlides(doc_id) => match msg_type {
            "presenter" => RemoteSyncEvent::SlidesPresenter {
                doc_id: *doc_id,
                slide_index: val.get("slideIndex").and_then(Value::as_u64).unwrap_or(0) as usize,
                presenting: val
                    .get("presenting")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                presenter: val
                    .get("presenter")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            },
            _ => RemoteSyncEvent::SlidesCursor {
                doc_id: *doc_id,
                slide_index: val.get("slideIndex").and_then(Value::as_u64).unwrap_or(0) as usize,
                peer: val
                    .get("peer")
                    .cloned()
                    .and_then(|p| serde_json::from_value(p).ok())
                    .unwrap_or_default(),
            },
        },
        WorkerKind::JsonBase(doc_id) => RemoteSyncEvent::BaseChanged {
            doc_id: *doc_id,
            table_id: val.get("tableId").and_then(Value::as_u64),
            payload: val,
        },
        WorkerKind::JsonRoom(room) => RemoteSyncEvent::RoomMessage {
            room: room.clone(),
            payload: val,
        },
        WorkerKind::BinaryDoc(doc_id) => RemoteSyncEvent::RoomMessage {
            room: format!("doc:{doc_id}"),
            payload: val,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlark_collab::{
        decode_client_msg, encode_ops, encode_server_msg, ClientMessage, ServerMessage,
        SnapshotPayload, SyncMode,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_hdr_async;
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

    #[test]
    fn sync_handle_binary_crdt_and_json_ws_roundtrip() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (addr, auth_seen) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let auth_seen = Arc::new(AtomicUsize::new(0));
            let auth_clone = Arc::clone(&auth_seen);

            tokio::spawn(async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        break;
                    };
                    let auth_c = Arc::clone(&auth_clone);
                    tokio::spawn(async move {
                        let mut path = String::new();
                        #[allow(clippy::result_large_err)]
                    let ws = accept_hdr_async(stream, |req: &Request, resp: Response| {
                            path = req.uri().path().to_string();
                            if req
                                .headers()
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                == Some("Bearer test-tok")
                            {
                                auth_c.fetch_add(1, Ordering::Relaxed);
                            }
                            Ok(resp)
                        })
                        .await
                        .unwrap();
                        let (mut sink, mut stream) = ws.split();
                        if path == "/api/sync" {
                            let mut server_doc = Doc::new(1).unwrap();
                            let op = server_doc.create_block("paragraph", openlark_collab::ROOT, 0).unwrap();
                            let openlark_collab::Op::BCreate { id, .. } = op else {
                                unreachable!();
                            };
                            server_doc.insert_text(id, 0, "Live Doc").unwrap();
                            let snap = server_doc.encode_state().unwrap();

                            while let Some(Ok(msg)) = stream.next().await {
                                if let Message::Binary(b) = msg {
                                    match decode_client_msg(&b).unwrap() {
                                        ClientMessage::Hello { .. } => {
                                            let w = encode_server_msg(&ServerMessage::Welcome {
                                                client_id: 42,
                                                head_seq: 1,
                                                snapshot: Some(SnapshotPayload {
                                                    seq: 1,
                                                    state: snap.clone(),
                                                }),
                                                history_epoch: Some(1),
                                                mode: Some(SyncMode::Edit),
                                            })
                                            .unwrap();
                                            let _ = sink.send(Message::Binary(w.into())).await;
                                        }
                                        ClientMessage::Aware { state } => {
                                            let sa = encode_server_msg(&ServerMessage::SAware {
                                                client_id: 99,
                                                state,
                                            })
                                            .unwrap();
                                            let _ = sink.send(Message::Binary(sa.into())).await;
                                        }
                                        ClientMessage::Ops { .. } => {
                                            let ack = encode_server_msg(&ServerMessage::SAck {
                                                first_seq: 2,
                                                count: 1,
                                            })
                                            .unwrap();
                                            let _ = sink.send(Message::Binary(ack.into())).await;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        } else {
                            // Echo JSON WS messages
                            while let Some(Ok(Message::Text(t))) = stream.next().await {
                                let _ = sink.send(Message::Text(t)).await;
                            }
                        }
                    });
                }
            });
            (addr, auth_seen)
        });

        let wake_count = Arc::new(AtomicUsize::new(0));
        let wake_clone = Arc::clone(&wake_count);

        let handle = OpenLarkSyncHandle::connect(SyncHandleConfig {
            base_url: format!("http://{addr}"),
            bearer_token: Some("test-tok".into()),
            session_cookie: None,
            subscription: SyncSubscription {
                doc_id: Some(10),
                sheet_id: Some(20),
                slides_id: Some(40),
                base_id: None,
                rooms: vec!["general".into()],
            },
            on_wake: Some(Arc::new(move || {
                wake_clone.fetch_add(1, Ordering::Relaxed);
            })),
        })
        .unwrap();

        let mut got_snapshot = false;
        let mut got_peer = false;
        let mut got_sheet_cursor = false;
        let mut got_slides_presenter = false;

        let mut awareness_sent = false;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(50));
            for ev in handle.poll_events() {
                match ev {
                    RemoteSyncEvent::DocSnapshot { markdown, .. } => {
                        if markdown.contains("Live Doc") {
                            got_snapshot = true;
                        }
                        if !awareness_sent {
                            awareness_sent = true;
                            handle
                                .send_doc_awareness(10, json!({ "name": "Kay", "colorHex": "#1456F0" }))
                                .unwrap();
                            handle
                                .send_sheet_cursor(20, 1, "B3", None)
                                .unwrap();
                            handle
                                .send_slides_presenter(40, 2, true, "Kay")
                                .unwrap();
                        }
                    }
                    RemoteSyncEvent::DocPeers { peers, .. }
                        if peers.iter().any(|p| p.client_id == 99 && p.name == "Kay") =>
                    {
                        got_peer = true;
                    }
                    RemoteSyncEvent::SheetCursor { a1, .. } if a1 == "B3" => {
                        got_sheet_cursor = true;
                    }
                    RemoteSyncEvent::SlidesPresenter {
                        slide_index: 2,
                        presenting: true,
                        ..
                    } => {
                        got_slides_presenter = true;
                    }
                    _ => {}
                }
            }
            if got_snapshot && got_peer && got_sheet_cursor && got_slides_presenter {
                break;
            }
        }

        assert!(got_snapshot, "expected DocSnapshot with 'Live Doc'");
        assert!(got_peer, "expected DocPeers from SAware");
        assert!(got_sheet_cursor, "expected SheetCursor echo");
        assert!(got_slides_presenter, "expected SlidesPresenter echo");
        assert!(auth_seen.load(Ordering::Relaxed) >= 4);
        assert!(wake_count.load(Ordering::Relaxed) >= 4);
        assert!(!encode_ops(&[]).unwrap().is_empty());

        handle.shutdown();
        drop(rt);
    }
}
