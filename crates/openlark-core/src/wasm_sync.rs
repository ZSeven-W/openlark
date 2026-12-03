#![cfg(all(target_arch = "wasm32", feature = "wasm-http"))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use js_sys::{ArrayBuffer, Uint8Array};
use openlark_collab::{
    parse_key, Doc, Op, SyncClient, SyncClientOptions, SyncEvent, SyncStatus, ROOT,
};
use openlark_ooxml::markdown::{parse_markdown, to_markdown, MdBlock, MdSpan};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{BinaryType, Blob, CloseEvent, ErrorEvent, MessageEvent, WebSocket};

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

#[derive(Clone)]
enum ChannelKind {
    BinaryDoc(u64),
    JsonSheet(u64),
    JsonSlides(u64),
    JsonBase(u64),
    JsonRoom(String),
}

struct ActiveSocket {
    ws: WebSocket,
    _on_open: Closure<dyn FnMut()>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_error: Closure<dyn FnMut(ErrorEvent)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
}

impl Drop for ActiveSocket {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onerror(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

struct ReconnectTimer {
    id: i32,
    _cb: Closure<dyn FnMut()>,
}

impl Drop for ReconnectTimer {
    fn drop(&mut self) {
        if let Some(win) = web_sys::window() {
            win.clear_timeout_with_handle(self.id);
        }
    }
}

struct ChannelSlot {
    kind: ChannelKind,
    generation: u64,
    connected: bool,
    attempt: u32,
    backoff_ms: u64,
    socket: Option<ActiveSocket>,
    reconnect_timer: Option<ReconnectTimer>,
    // Binary doc CRDT state (present when `kind` is `ChannelKind::BinaryDoc`)
    doc_client: Option<SyncClient>,
    sent_snapshot: bool,
    pending_markdown: Option<String>,
    pending_awareness: Option<Value>,
    // Buffered JSON payloads waiting for socket OPEN
    pending_json: Vec<String>,
}

impl ChannelSlot {
    fn new(kind: ChannelKind, generation: u64) -> Self {
        let doc_client = match kind {
            ChannelKind::BinaryDoc(doc_id) => Some(SyncClient::new(doc_id, SyncClientOptions::default())),
            _ => None,
        };
        Self {
            kind,
            generation,
            connected: false,
            attempt: 0,
            backoff_ms: 500,
            socket: None,
            reconnect_timer: None,
            doc_client,
            sent_snapshot: false,
            pending_markdown: None,
            pending_awareness: None,
            pending_json: Vec::new(),
        }
    }
}

struct WasmSyncState {
    config: SyncHandleConfig,
    events: Vec<RemoteSyncEvent>,
    channels: HashMap<String, ChannelSlot>,
    active_doc_id: Option<u64>,
    doc_status: String,
    caught_up: bool,
    on_wake: Option<WakeCallback>,
    next_generation: u64,
    stopped: bool,
}

impl WasmSyncState {
    fn push_event(&mut self, ev: RemoteSyncEvent) {
        self.events.push(ev);
        if let Some(cb) = &self.on_wake {
            cb();
        }
    }

    fn alloc_generation(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }
}

/// Browser `web_sys::WebSocket`-backed non-blocking collaboration handle driving
/// binary CRDT (`/api/sync?protocol=3`) and JSON WebSocket channels (Sheet, Slides,
/// Base, Board/Room).
pub struct OpenLarkSyncHandle {
    state: Rc<RefCell<WasmSyncState>>,
}

impl OpenLarkSyncHandle {
    pub fn connect(config: SyncHandleConfig) -> Result<Self, String> {
        if config.base_url.trim().is_empty() {
            return Err("empty server base_url".to_string());
        }
        let initial_sub = config.subscription.clone();
        let state = Rc::new(RefCell::new(WasmSyncState {
            active_doc_id: config.subscription.doc_id,
            doc_status: "connecting".to_string(),
            caught_up: false,
            on_wake: config.on_wake.clone(),
            config,
            events: Vec::new(),
            channels: HashMap::new(),
            next_generation: 1,
            stopped: false,
        }));

        apply_subscription(&state, &initial_sub);

        Ok(Self { state })
    }

    pub fn set_on_wake(&self, cb: Option<WakeCallback>) {
        self.state.borrow_mut().on_wake = cb;
    }

    pub fn poll_events(&self) -> Vec<RemoteSyncEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    pub fn send_doc_ops(&self, doc_id: u64, ops: Vec<Op>) -> Result<(), String> {
        let key = format!("doc:{doc_id}");
        let mut st = self.state.borrow_mut();
        let Some(slot) = st.channels.get_mut(&key) else {
            return Err(format!("doc channel {key} not subscribed"));
        };
        let Some(client) = slot.doc_client.as_mut() else {
            return Err(format!("doc channel {key} missing CRDT client"));
        };
        if let Some(doc) = client.doc.as_mut() {
            for op in &ops {
                let _ = doc.apply(op.clone());
            }
        }
        let push_err = client.push(ops).err().map(|e| e.to_string());
        if let Some(sock) = slot.socket.as_ref() {
            flush_binary_client(client, &sock.ws);
        }
        let (out_events, doc_status_upd, caught_up_upd) =
            collect_sync_events(client, doc_id, &mut slot.sent_snapshot);
        if let Some(s) = doc_status_upd {
            st.doc_status = s;
        }
        if let Some(cu) = caught_up_upd {
            st.caught_up = cu;
        }
        if let Some(msg) = push_err {
            st.push_event(RemoteSyncEvent::DocError {
                doc_id,
                code: "push_error".to_string(),
                message: msg,
            });
        }
        for ev in out_events {
            st.push_event(ev);
        }
        Ok(())
    }

    /// Diff the local markdown snapshot against the live CRDT `Doc` and push minimal
    /// Fugue/LWW CRDT ops over `/api/sync?protocol=3`.
    pub fn send_doc_markdown(&self, doc_id: u64, markdown: &str) -> Result<(), String> {
        let key = format!("doc:{doc_id}");
        let mut st = self.state.borrow_mut();
        let Some(slot) = st.channels.get_mut(&key) else {
            return Err(format!("doc channel {key} not subscribed"));
        };
        let Some(client) = slot.doc_client.as_mut() else {
            return Err(format!("doc channel {key} missing CRDT client"));
        };

        let mut out_events = Vec::new();
        let mut doc_status_upd = None;
        let mut caught_up_upd = None;

        if !client.projection_only() {
            if let Some(doc) = client.doc.as_mut() {
                let ops = apply_markdown_diff_to_doc(doc, markdown);
                if !ops.is_empty() {
                    let _ = client.push(ops);
                    if let Some(sock) = slot.socket.as_ref() {
                        flush_binary_client(client, &sock.ws);
                    }
                    let (evs, ds, cu) =
                        collect_sync_events(client, doc_id, &mut slot.sent_snapshot);
                    out_events = evs;
                    doc_status_upd = ds;
                    caught_up_upd = cu;
                }
            } else {
                slot.pending_markdown = Some(markdown.to_string());
            }
        } else if client.doc.is_none() {
            slot.pending_markdown = Some(markdown.to_string());
        }

        if let Some(s) = doc_status_upd {
            st.doc_status = s;
        }
        if let Some(cu) = caught_up_upd {
            st.caught_up = cu;
        }
        for ev in out_events {
            st.push_event(ev);
        }
        Ok(())
    }

    pub fn send_doc_awareness(&self, doc_id: u64, state_val: Value) -> Result<(), String> {
        let key = format!("doc:{doc_id}");
        let mut st = self.state.borrow_mut();
        let Some(slot) = st.channels.get_mut(&key) else {
            return Err(format!("doc channel {key} not subscribed"));
        };
        let Some(client) = slot.doc_client.as_mut() else {
            return Err(format!("doc channel {key} missing CRDT client"));
        };
        slot.pending_awareness = Some(state_val.clone());
        let _ = client.set_awareness(&state_val);
        if let Some(sock) = slot.socket.as_ref() {
            flush_binary_client(client, &sock.ws);
        }
        Ok(())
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
        self.send_json_on_channel(&format!("sheet:{doc_id}"), payload.to_string())
    }

    pub fn send_sheet_cells(
        &self,
        doc_id: u64,
        sheet_id: u64,
        cells: &[CellDelta],
    ) -> Result<(), String> {
        let payload = json!({
            "type": "cells",
            "docId": doc_id,
            "sheetId": sheet_id,
            "cells": cells,
        });
        self.send_json_on_channel(&format!("sheet:{doc_id}"), payload.to_string())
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
        self.send_json_on_channel(&format!("slides:{doc_id}"), payload.to_string())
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
        self.send_json_on_channel(&format!("slides:{doc_id}"), payload.to_string())
    }

    pub fn send_slides_op(&self, doc_id: u64, payload: Value) -> Result<(), String> {
        self.send_json_on_channel(&format!("slides:{doc_id}"), payload.to_string())
    }

    pub fn send_board_op(&self, board_id: u64, payload: Value) -> Result<(), String> {
        self.send_room_json(&format!("board-{board_id}"), payload)
    }

    pub fn send_room_json(&self, room: &str, payload: Value) -> Result<(), String> {
        self.send_json_on_channel(&format!("room:{room}"), payload.to_string())
    }

    fn send_json_on_channel(&self, channel: &str, payload: String) -> Result<(), String> {
        let mut st = self.state.borrow_mut();
        let Some(slot) = st.channels.get_mut(channel) else {
            return Err(format!("channel {channel} not subscribed"));
        };
        if let Some(sock) = slot.socket.as_ref() {
            if sock.ws.ready_state() == WebSocket::OPEN {
                let _ = sock.ws.send_with_str(&payload);
                return Ok(());
            }
        }
        if slot.pending_json.len() < 64 {
            slot.pending_json.push(payload);
        }
        Ok(())
    }

    pub fn switch_subscription(&self, sub: SyncSubscription) -> Result<(), String> {
        {
            let mut st = self.state.borrow_mut();
            if st.stopped {
                return Err("sync handle already shut down".to_string());
            }
            st.active_doc_id = sub.doc_id;
            st.config.subscription = sub.clone();
        }
        apply_subscription(&self.state, &sub);
        Ok(())
    }

    pub fn status(&self) -> SyncHandleStatus {
        let st = self.state.borrow();
        let connected_channels = st
            .channels
            .iter()
            .filter_map(|(k, slot)| if slot.connected { Some(k.clone()) } else { None })
            .collect();
        SyncHandleStatus {
            connected_channels,
            doc_id: st.active_doc_id,
            doc_status: st.doc_status.clone(),
            caught_up: st.caught_up,
            queued_events: st.events.len(),
        }
    }

    pub fn shutdown(&self) {
        let mut st = self.state.borrow_mut();
        st.stopped = true;
        st.channels.clear();
    }
}

impl Drop for OpenLarkSyncHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Subscription management & browser WebSocket lifecycle
// ---------------------------------------------------------------------------

fn desired_channels(sub: &SyncSubscription) -> Vec<(String, ChannelKind)> {
    let mut out = Vec::new();
    if let Some(id) = sub.doc_id {
        out.push((format!("doc:{id}"), ChannelKind::BinaryDoc(id)));
    }
    if let Some(id) = sub.sheet_id {
        out.push((format!("sheet:{id}"), ChannelKind::JsonSheet(id)));
    }
    if let Some(id) = sub.slides_id {
        out.push((format!("slides:{id}"), ChannelKind::JsonSlides(id)));
    }
    if let Some(id) = sub.base_id {
        out.push((format!("base:{id}"), ChannelKind::JsonBase(id)));
    }
    for r in &sub.rooms {
        out.push((format!("room:{r}"), ChannelKind::JsonRoom(r.clone())));
    }
    out
}

fn apply_subscription(state: &Rc<RefCell<WasmSyncState>>, sub: &SyncSubscription) {
    let desired = desired_channels(sub);
    let desired_keys: Vec<String> = desired.iter().map(|(k, _)| k.clone()).collect();
    let mut to_connect = Vec::new();

    {
        let mut st = state.borrow_mut();
        if st.stopped {
            return;
        }
        let to_remove: Vec<String> = st
            .channels
            .keys()
            .filter(|k| !desired_keys.contains(k))
            .cloned()
            .collect();
        for k in to_remove {
            st.channels.remove(&k);
        }

        for (key, kind) in desired {
            if st.channels.contains_key(&key) {
                continue;
            }
            let gen = st.alloc_generation();
            st.channels.insert(key.clone(), ChannelSlot::new(kind, gen));
            to_connect.push((key, gen));
        }
    }

    for (key, gen) in to_connect {
        open_channel_socket(state, key, gen);
    }
}

fn channel_ws_url(base_url: &str, kind: &ChannelKind, bearer_token: Option<&str>) -> String {
    let path = match kind {
        ChannelKind::BinaryDoc(id) => format!("/api/sync?protocol=3&docId={id}"),
        ChannelKind::JsonSheet(id) => format!("/api/sheets/{id}/ws"),
        ChannelKind::JsonSlides(id) => format!("/api/slides/{id}/ws"),
        ChannelKind::JsonBase(id) => format!("/api/bases/{id}/sync"),
        ChannelKind::JsonRoom(room) => format!("/api/sync/{room}"),
    };
    let mut url = to_ws_url(base_url, &path);
    if let Some(tok) = bearer_token {
        let sep = if url.contains('?') { '&' } else { '?' };
        url.push(sep);
        url.push_str("token=");
        url.push_str(&percent_encode_query(tok));
    }
    url
}

fn to_ws_url(base_url: &str, path: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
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

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn open_channel_socket(state: &Rc<RefCell<WasmSyncState>>, channel: String, gen: u64) {
    let (url, is_binary_doc) = {
        let st = state.borrow();
        if st.stopped {
            return;
        }
        let Some(slot) = st.channels.get(&channel) else {
            return;
        };
        if slot.generation != gen {
            return;
        }
        let url = channel_ws_url(
            &st.config.base_url,
            &slot.kind,
            st.config.bearer_token.as_deref(),
        );
        let is_binary_doc = matches!(slot.kind, ChannelKind::BinaryDoc(_));
        (url, is_binary_doc)
    };

    let ws = match WebSocket::new(&url) {
        Ok(ws) => ws,
        Err(err) => {
            let reason = err.as_string().unwrap_or_else(|| format!("{err:?}"));
            handle_disconnect(state, &channel, gen, reason);
            return;
        }
    };

    if is_binary_doc {
        ws.set_binary_type(BinaryType::Arraybuffer);
    }

    // onopen
    let on_open = {
        let state = Rc::clone(state);
        let channel = channel.clone();
        Closure::<dyn FnMut()>::new(move || {
            let mut st = state.borrow_mut();
            if st.stopped {
                return;
            }
            let Some(slot) = st.channels.get_mut(&channel) else {
                return;
            };
            if slot.generation != gen {
                return;
            }
            slot.connected = true;
            slot.attempt = 0;
            slot.backoff_ms = 500;
            slot.reconnect_timer = None;

            let mut out_events = Vec::new();
            let mut doc_status_upd = None;
            let mut caught_up_upd = None;

            match &slot.kind {
                ChannelKind::BinaryDoc(doc_id) => {
                    let doc_id = *doc_id;
                    if let Some(client) = slot.doc_client.as_mut() {
                        let _ = client.open();
                        if let Some(aware) = slot.pending_awareness.clone() {
                            let _ = client.set_awareness(&aware);
                        }
                        if let Some(sock) = slot.socket.as_ref() {
                            flush_binary_client(client, &sock.ws);
                        }
                        let (evs, ds, cu) =
                            collect_sync_events(client, doc_id, &mut slot.sent_snapshot);
                        out_events = evs;
                        doc_status_upd = ds;
                        caught_up_upd = cu;
                    }
                }
                _ => {
                    let queued = std::mem::take(&mut slot.pending_json);
                    if let Some(sock) = slot.socket.as_ref() {
                        for msg in queued {
                            let _ = sock.ws.send_with_str(&msg);
                        }
                    }
                }
            }

            if let Some(s) = doc_status_upd {
                st.doc_status = s;
            }
            if let Some(cu) = caught_up_upd {
                st.caught_up = cu;
            }
            for ev in out_events {
                st.push_event(ev);
            }
        })
    };

    // onmessage
    let on_message = {
        let state = Rc::clone(state);
        let channel = channel.clone();
        Closure::<dyn FnMut(MessageEvent)>::new(move |ev: MessageEvent| {
            let data = ev.data();
            if let Ok(abuf) = data.clone().dyn_into::<ArrayBuffer>() {
                let bytes = Uint8Array::new(&abuf).to_vec();
                handle_binary_message(&state, &channel, gen, &bytes);
                return;
            }
            if let Ok(blob) = data.clone().dyn_into::<Blob>() {
                let state = Rc::clone(&state);
                let channel = channel.clone();
                spawn_local(async move {
                    if let Ok(abuf_val) = JsFuture::from(blob.array_buffer()).await {
                        if let Ok(abuf) = abuf_val.dyn_into::<ArrayBuffer>() {
                            let bytes = Uint8Array::new(&abuf).to_vec();
                            handle_binary_message(&state, &channel, gen, &bytes);
                        }
                    }
                });
                return;
            }
            if let Some(txt) = data.as_string() {
                handle_text_message(&state, &channel, gen, &txt);
            }
        })
    };

    // onerror
    let on_error = {
        let state = Rc::clone(state);
        let channel = channel.clone();
        Closure::<dyn FnMut(ErrorEvent)>::new(move |ev: ErrorEvent| {
            let msg = ev.message();
            let reason = if msg.is_empty() {
                "websocket_error".to_string()
            } else {
                msg
            };
            let mut st = state.borrow_mut();
            if st.stopped {
                return;
            }
            let Some(slot) = st.channels.get(&channel) else {
                return;
            };
            if slot.generation != gen {
                return;
            }
            if let ChannelKind::BinaryDoc(doc_id) = slot.kind {
                st.push_event(RemoteSyncEvent::DocError {
                    doc_id,
                    code: "ws_error".to_string(),
                    message: reason,
                });
            }
        })
    };

    // onclose
    let on_close = {
        let state = Rc::clone(state);
        let channel = channel.clone();
        Closure::<dyn FnMut(CloseEvent)>::new(move |ev: CloseEvent| {
            let reason = ev.reason();
            let reason = if reason.is_empty() {
                format!("closed({})", ev.code())
            } else {
                reason
            };
            handle_disconnect(&state, &channel, gen, reason);
        })
    };

    ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));

    let mut st = state.borrow_mut();
    if st.stopped {
        ws.set_onopen(None);
        ws.set_onmessage(None);
        ws.set_onerror(None);
        ws.set_onclose(None);
        let _ = ws.close();
        return;
    }
    if let Some(slot) = st.channels.get_mut(&channel) {
        if slot.generation == gen {
            slot.socket = Some(ActiveSocket {
                ws,
                _on_open: on_open,
                _on_message: on_message,
                _on_error: on_error,
                _on_close: on_close,
            });
            return;
        }
    }
    ws.set_onopen(None);
    ws.set_onmessage(None);
    ws.set_onerror(None);
    ws.set_onclose(None);
    let _ = ws.close();
}

fn handle_binary_message(
    state: &Rc<RefCell<WasmSyncState>>,
    channel: &str,
    gen: u64,
    bytes: &[u8],
) {
    let mut st = state.borrow_mut();
    if st.stopped {
        return;
    }
    let Some(slot) = st.channels.get_mut(channel) else {
        return;
    };
    if slot.generation != gen {
        return;
    }
    let ChannelKind::BinaryDoc(doc_id) = slot.kind else {
        return;
    };
    let Some(client) = slot.doc_client.as_mut() else {
        return;
    };

    if let Err(e) = client.receive(bytes) {
        st.push_event(RemoteSyncEvent::DocError {
            doc_id,
            code: "protocol_error".to_string(),
            message: e.to_string(),
        });
        return;
    }

    if let Some(md) = slot.pending_markdown.take() {
        if !client.projection_only() {
            if let Some(doc) = client.doc.as_mut() {
                let ops = apply_markdown_diff_to_doc(doc, &md);
                if !ops.is_empty() {
                    let _ = client.push(ops);
                }
            }
        }
    }

    if let Some(sock) = slot.socket.as_ref() {
        flush_binary_client(client, &sock.ws);
    }

    let (out_events, doc_status_upd, caught_up_upd) =
        collect_sync_events(client, doc_id, &mut slot.sent_snapshot);
    if let Some(s) = doc_status_upd {
        st.doc_status = s;
    }
    if let Some(cu) = caught_up_upd {
        st.caught_up = cu;
    }
    for ev in out_events {
        st.push_event(ev);
    }
}

fn handle_text_message(
    state: &Rc<RefCell<WasmSyncState>>,
    channel: &str,
    gen: u64,
    txt: &str,
) {
    let Ok(val) = serde_json::from_str::<Value>(txt) else {
        return;
    };
    let mut st = state.borrow_mut();
    if st.stopped {
        return;
    }
    let Some(slot) = st.channels.get(channel) else {
        return;
    };
    if slot.generation != gen {
        return;
    }
    if let Some(ev) = map_json_event(&slot.kind, val) {
        st.push_event(ev);
    }
}

fn handle_disconnect(
    state: &Rc<RefCell<WasmSyncState>>,
    channel: &str,
    gen: u64,
    reason: String,
) {
    let (backoff_ms, next_gen) = {
        let mut st = state.borrow_mut();
        if st.stopped {
            return;
        }
        let next_gen = st.alloc_generation();
        let Some(slot) = st.channels.get_mut(channel) else {
            return;
        };
        if slot.generation != gen {
            return;
        }

        slot.connected = false;
        slot.socket = None;
        slot.generation = next_gen;

        let mut doc_events = Vec::new();
        let mut doc_status_upd = None;
        let mut caught_up_upd = None;
        if let ChannelKind::BinaryDoc(doc_id) = slot.kind {
            if let Some(client) = slot.doc_client.as_mut() {
                client.close();
                let (evs, ds, cu) = collect_sync_events(client, doc_id, &mut slot.sent_snapshot);
                doc_events = evs;
                doc_status_upd = ds;
                caught_up_upd = cu;
            }
        }

        slot.attempt = slot.attempt.saturating_add(1);
        let attempt = slot.attempt;
        let delay = slot.backoff_ms;
        slot.backoff_ms = (slot.backoff_ms * 2).min(30_000);

        if let Some(s) = doc_status_upd {
            st.doc_status = s;
        }
        if let Some(cu) = caught_up_upd {
            st.caught_up = cu;
        }
        for ev in doc_events {
            st.push_event(ev);
        }
        st.push_event(RemoteSyncEvent::Disconnected {
            channel: channel.to_string(),
            reason,
        });
        st.push_event(RemoteSyncEvent::Reconnecting {
            channel: channel.to_string(),
            attempt,
            backoff_ms: delay,
        });
        (delay, next_gen)
    };

    let Some(win) = web_sys::window() else {
        return;
    };
    let state_cb = Rc::clone(state);
    let ch_cb = channel.to_string();
    let cb = Closure::<dyn FnMut()>::new(move || {
        open_channel_socket(&state_cb, ch_cb.clone(), next_gen);
    });
    if let Ok(timer_id) = win.set_timeout_with_callback_and_timeout_and_arguments_0(
        cb.as_ref().unchecked_ref(),
        backoff_ms as i32,
    ) {
        let mut st = state.borrow_mut();
        if !st.stopped {
            if let Some(slot) = st.channels.get_mut(channel) {
                if slot.generation == next_gen {
                    slot.reconnect_timer = Some(ReconnectTimer {
                        id: timer_id,
                        _cb: cb,
                    });
                    return;
                }
            }
        }
        win.clear_timeout_with_handle(timer_id);
    }
}

fn flush_binary_client(client: &mut SyncClient, ws: &WebSocket) {
    if ws.ready_state() != WebSocket::OPEN {
        return;
    }
    for frame in client.take_outgoing() {
        if ws.send_with_u8_array(&frame).is_err() {
            break;
        }
    }
}

// ---------------------------------------------------------------------------
// CRDT <-> Markdown diffing & event mapping (parity with sync_client.rs)
// ---------------------------------------------------------------------------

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
            new_blk
                .spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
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
                let ins: String = new_chars[prefix..new_chars.len() - suffix]
                    .iter()
                    .collect();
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
                new_blk
                    .spans
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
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

fn collect_sync_events(
    client: &mut SyncClient,
    doc_id: u64,
    sent_snapshot: &mut bool,
) -> (Vec<RemoteSyncEvent>, Option<String>, Option<bool>) {
    let evs = client.take_events();
    if evs.is_empty() {
        return (Vec::new(), None, None);
    }
    let mut out = Vec::new();
    let mut doc_status_upd = None;
    let mut caught_up_upd = None;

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
                doc_status_upd = Some(s.clone());
                out.push(RemoteSyncEvent::DocStatus {
                    doc_id,
                    status: s,
                    caught_up: client.caught_up(),
                });
            }
            SyncEvent::CaughtUp(cu) => {
                caught_up_upd = Some(cu);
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

    (out, doc_status_upd, caught_up_upd)
}

fn map_json_event(kind: &ChannelKind, val: Value) -> Option<RemoteSyncEvent> {
    let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    if msg_type == "pong" {
        return None;
    }
    let ev = match kind {
        ChannelKind::JsonSheet(doc_id) => match msg_type {
            "cursor" => {
                let sheet_id = val
                    .get("sheetId")
                    .or_else(|| val.get("worksheetId"))
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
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
                let sheet_id = val
                    .get("sheetId")
                    .or_else(|| val.get("worksheetId"))
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                let cells: Vec<CellDelta> = val
                    .get("cells")
                    .or_else(|| val.get("cellDelta"))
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
        ChannelKind::JsonSlides(doc_id) => match msg_type {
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
            "cursor" => RemoteSyncEvent::SlidesCursor {
                doc_id: *doc_id,
                slide_index: val.get("slideIndex").and_then(Value::as_u64).unwrap_or(0) as usize,
                peer: val
                    .get("peer")
                    .cloned()
                    .and_then(|p| serde_json::from_value(p).ok())
                    .unwrap_or_default(),
            },
            _ => RemoteSyncEvent::RoomMessage {
                room: format!("slides:{doc_id}"),
                payload: val,
            },
        },
        ChannelKind::JsonBase(doc_id) => RemoteSyncEvent::BaseChanged {
            doc_id: *doc_id,
            table_id: val.get("tableId").and_then(Value::as_u64),
            payload: val,
        },
        ChannelKind::JsonRoom(room) => RemoteSyncEvent::RoomMessage {
            room: room.clone(),
            payload: val,
        },
        ChannelKind::BinaryDoc(doc_id) => RemoteSyncEvent::RoomMessage {
            room: format!("doc:{doc_id}"),
            payload: val,
        },
    };
    Some(ev)
}
