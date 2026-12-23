use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use openlark_collab::Op;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, COOKIE};
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

use crate::doc_session::DocSession;
use crate::model::{RemotePeer, RemoteSyncEvent};
use crate::sync_channel::{
    desired_channels, map_json_event, to_ws_url, ChannelKind, EventQueue, JsonOutbox,
};
pub use crate::sync_channel::{
    SyncHandleConfig, SyncHandleStatus, SyncSubscription, WakeCallback,
};

enum EngineCommand {
    SendDocOps {
        doc_id: u64,
        ops: Vec<Op>,
    },
    SendDocEdit {
        doc_id: u64,
        base: Option<String>,
        markdown: String,
        rev: u64,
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
    events: EventQueue,
    connected_channels: HashMap<String, bool>,
    active_doc_id: Option<u64>,
    doc_status: String,
    caught_up: bool,
    on_wake: Option<WakeCallback>,
}

impl SharedState {
    fn push_event(&mut self, ev: RemoteSyncEvent) {
        self.push_doc_event(None, ev);
    }

    fn push_doc_event(&mut self, edit_rev: Option<u64>, ev: RemoteSyncEvent) {
        self.events.push(edit_rev, ev);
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
            events: EventQueue::default(),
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
            guard.events.drain()
        } else {
            Vec::new()
        }
    }

    pub fn send_doc_ops(&self, doc_id: u64, ops: Vec<Op>) -> Result<(), String> {
        self.cmd_tx
            .send(EngineCommand::SendDocOps { doc_id, ops })
            .map_err(|e| e.to_string())
    }

    /// Makes the live document read like `markdown`. Prefer [`Self::send_doc_edit`],
    /// which cannot undo remote changes the author has not seen yet.
    pub fn send_doc_markdown(&self, doc_id: u64, markdown: &str) -> Result<(), String> {
        self.send_edit(doc_id, None, markdown)
    }

    /// Replays the edit `base` → `markdown` on the live document. `base` is the
    /// Markdown the editor showed before the edit. Works offline: the edit is merged
    /// locally and sent once the connection is back.
    pub fn send_doc_edit(&self, doc_id: u64, base: &str, markdown: &str) -> Result<(), String> {
        self.send_edit(doc_id, Some(base.to_string()), markdown)
    }

    fn send_edit(&self, doc_id: u64, base: Option<String>, markdown: &str) -> Result<(), String> {
        let rev = {
            let mut shared = self.shared.lock().map_err(|e| e.to_string())?;
            if shared.active_doc_id != Some(doc_id) {
                return Err(format!("doc channel doc:{doc_id} not subscribed"));
            }
            shared.events.begin_edit(doc_id)
        };
        self.cmd_tx
            .send(EngineCommand::SendDocEdit {
                doc_id,
                base,
                markdown: markdown.to_string(),
                rev,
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
    DocEdit {
        base: Option<String>,
        markdown: String,
        rev: u64,
    },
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
            EngineCommand::SendDocEdit {
                doc_id,
                base,
                markdown,
                rev,
            } => {
                let key = format!("doc:{doc_id}");
                if let Some(w) = workers.get(&key) {
                    let _ = w.tx.send(WorkerCmd::DocEdit {
                        base,
                        markdown,
                        rev,
                    });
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
                ChannelKind::BinaryDoc(doc_id) => {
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

/// How long a closed document keeps trying to deliver its last edits.
const DRAIN_ATTEMPTS: u32 = 20;

struct DocWorker {
    session: DocSession,
    shared: Arc<Mutex<SharedState>>,
    /// The document was closed; only unsent edits keep the worker alive.
    draining: bool,
}

impl DocWorker {
    fn handle(&mut self, cmd: Option<WorkerCmd>) {
        match cmd {
            Some(WorkerCmd::DocOps(ops)) => self.session.apply_ops(ops),
            Some(WorkerCmd::DocEdit {
                base,
                markdown,
                rev,
            }) => self.session.edit(base, markdown, rev),
            Some(WorkerCmd::DocAware(state)) => self.session.set_awareness(&state),
            Some(WorkerCmd::JsonText(_)) => {}
            Some(WorkerCmd::Stop) | None => self.draining = true,
        }
        self.publish();
    }

    fn finished(&self) -> bool {
        self.draining && !self.session.has_unsynced_work()
    }

    fn publish(&mut self) {
        let events = self.session.take_events();
        if self.draining || events.is_empty() {
            return;
        }
        if let Ok(mut g) = self.shared.lock() {
            g.doc_status = self.session.status().to_string();
            g.caught_up = self.session.caught_up();
            for ev in events {
                g.push_doc_event(Some(self.session.edit_rev()), ev);
            }
        }
    }

    fn announce(&self, channel: &str, connected: bool, event: Option<RemoteSyncEvent>) {
        if !self.draining {
            announce(&self.shared, channel, connected, event);
        }
    }

    /// Pumps one connection until it breaks. Returns the reason.
    async fn run<S>(&mut self, ws: S, rx: &mut mpsc::UnboundedReceiver<WorkerCmd>) -> String
    where
        S: SinkExt<Message>
            + StreamExt<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
            + Unpin,
    {
        let (mut sink, mut stream) = ws.split();
        self.session.open();
        loop {
            for frame in self.session.take_frames() {
                if sink.send(Message::Binary(frame.into())).await.is_err() {
                    return "send_failed".into();
                }
            }
            self.publish();
            if self.finished() {
                return "closed".into();
            }
            tokio::select! {
                cmd = rx.recv(), if !self.draining => self.handle(cmd),
                inbound = stream.next() => match inbound {
                    Some(Ok(Message::Binary(bytes))) => self.session.receive(&bytes),
                    Some(Ok(Message::Ping(p))) => {
                        let _ = sink.send(Message::Pong(p)).await;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        return frame.map_or_else(|| "closed".into(), |f| f.reason.to_string());
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return e.to_string(),
                    None => return "eof".into(),
                }
            }
        }
    }
}

fn announce(
    shared: &Arc<Mutex<SharedState>>,
    channel: &str,
    connected: bool,
    event: Option<RemoteSyncEvent>,
) {
    if let Ok(mut g) = shared.lock() {
        g.connected_channels.insert(channel.to_string(), connected);
        if let Some(ev) = event {
            g.push_event(ev);
        }
    }
}

fn next_backoff(backoff_ms: u64) -> u64 {
    (backoff_ms * 2).min(30_000)
}

async fn run_binary_doc_worker(
    config: SyncHandleConfig,
    shared: Arc<Mutex<SharedState>>,
    channel: String,
    doc_id: u64,
    mut rx: mpsc::UnboundedReceiver<WorkerCmd>,
) {
    let url = to_ws_url(&config.base_url, &ChannelKind::BinaryDoc(doc_id).path());
    let mut worker = DocWorker {
        session: DocSession::new(doc_id),
        shared,
        draining: false,
    };
    let mut backoff_ms = 500u64;
    let mut attempt = 0u32;

    loop {
        let req = match build_ws_request(
            &url,
            config.bearer_token.as_deref(),
            config.session_cookie.as_deref(),
        ) {
            Ok(r) => r,
            Err(message) => {
                let error = RemoteSyncEvent::DocError {
                    doc_id,
                    code: "invalid_url".into(),
                    message,
                };
                worker.announce(&channel, false, Some(error));
                return;
            }
        };

        let reason = match connect_async(req).await {
            Ok((ws, _)) => {
                backoff_ms = 500;
                attempt = 0;
                let live = Some(RemoteSyncEvent::ChannelLive {
                    channel: channel.clone(),
                });
                worker.announce(&channel, true, live);
                let reason = worker.run(ws, &mut rx).await;
                worker.session.close();
                worker.publish();
                reason
            }
            Err(e) => e.to_string(),
        };
        attempt += 1;
        if worker.finished() || (worker.draining && attempt > DRAIN_ATTEMPTS) {
            return;
        }
        let lost = RemoteSyncEvent::Disconnected {
            channel: channel.clone(),
            reason,
        };
        worker.announce(&channel, false, Some(lost));
        let retry = RemoteSyncEvent::Reconnecting {
            channel: channel.clone(),
            attempt,
            backoff_ms,
        };
        worker.announce(&channel, false, Some(retry));

        // Edits made while waiting are merged into the local replica right away.
        let wake = tokio::time::sleep(Duration::from_millis(backoff_ms));
        tokio::pin!(wake);
        loop {
            tokio::select! {
                _ = &mut wake => break,
                cmd = rx.recv(), if !worker.draining => {
                    worker.handle(cmd);
                    if worker.finished() {
                        return;
                    }
                }
            }
        }
        backoff_ms = next_backoff(backoff_ms);
    }
}

async fn run_json_worker(
    config: SyncHandleConfig,
    shared: Arc<Mutex<SharedState>>,
    channel: String,
    kind: ChannelKind,
    mut rx: mpsc::UnboundedReceiver<WorkerCmd>,
) {
    let url = to_ws_url(&config.base_url, &kind.path());
    let mut backoff_ms = 500u64;
    let mut attempt = 0u32;
    let mut outbox = JsonOutbox::default();

    loop {
        let Ok(req) = build_ws_request(
            &url,
            config.bearer_token.as_deref(),
            config.session_cookie.as_deref(),
        ) else {
            return;
        };

        let reason: String = match connect_async(req).await {
            Ok((ws_stream, _)) => {
                backoff_ms = 500;
                attempt = 0;
                let live = Some(RemoteSyncEvent::ChannelLive {
                    channel: channel.clone(),
                });
                announce(&shared, &channel, true, live);
                let (mut sink, mut stream) = ws_stream.split();
                let queued: Vec<String> = outbox.drain().collect();
                for txt in queued {
                    if sink.send(Message::Text(txt.clone().into())).await.is_err() {
                        outbox.push(txt);
                    }
                }

                loop {
                    tokio::select! {
                        cmd = rx.recv() => match cmd {
                            Some(WorkerCmd::JsonText(txt)) => {
                                if sink.send(Message::Text(txt.clone().into())).await.is_err() {
                                    outbox.push(txt);
                                    break "send_failed".into();
                                }
                            }
                            Some(WorkerCmd::Stop) | None => {
                                announce(&shared, &channel, false, None);
                                return;
                            }
                            Some(_) => {}
                        },
                        inbound = stream.next() => match inbound {
                            Some(Ok(Message::Text(txt))) => {
                                if let Some(ev) = serde_json::from_str::<Value>(&txt)
                                    .ok()
                                    .and_then(|val| map_json_event(&kind, val))
                                {
                                    if let Ok(mut g) = shared.lock() {
                                        g.push_event(ev);
                                    }
                                }
                            }
                            Some(Ok(Message::Ping(p))) => {
                                let _ = sink.send(Message::Pong(p)).await;
                            }
                            Some(Ok(Message::Close(_))) => break "closed".into(),
                            Some(Ok(_)) => {}
                            Some(Err(e)) => break e.to_string(),
                            None => break "eof".into(),
                        }
                    }
                }
            }
            Err(e) => e.to_string(),
        };
        attempt += 1;
        let lost = RemoteSyncEvent::Disconnected {
            channel: channel.clone(),
            reason,
        };
        announce(&shared, &channel, false, Some(lost));
        let retry = RemoteSyncEvent::Reconnecting {
            channel: channel.clone(),
            attempt,
            backoff_ms,
        };
        announce(&shared, &channel, false, Some(retry));

        let wake = tokio::time::sleep(Duration::from_millis(backoff_ms));
        tokio::pin!(wake);
        loop {
            tokio::select! {
                _ = &mut wake => break,
                cmd = rx.recv() => match cmd {
                    Some(WorkerCmd::JsonText(txt)) => outbox.push(txt),
                    Some(WorkerCmd::Stop) | None => return,
                    Some(_) => {}
                }
            }
        }
        backoff_ms = next_backoff(backoff_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlark_collab::{
        decode_client_msg, encode_ops, encode_server_msg, ClientMessage, ServerMessage,
        Doc, SnapshotPayload, SyncMode,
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
