#![cfg(all(target_arch = "wasm32", feature = "wasm-http"))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use js_sys::{ArrayBuffer, Uint8Array};
use openlark_collab::Op;
use serde_json::{json, Value};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{BinaryType, Blob, CloseEvent, ErrorEvent, MessageEvent, WebSocket};

use crate::doc_session::DocSession;
use crate::model::{CellDelta, RemotePeer, RemoteSyncEvent};
use crate::sync_channel::{
    desired_channels, map_json_event, to_ws_url, ChannelKind, EventQueue, JsonOutbox,
};
pub use crate::sync_channel::{
    SyncHandleConfig, SyncHandleStatus, SyncSubscription, WakeCallback,
};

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
    /// Present when `kind` is `ChannelKind::BinaryDoc`.
    session: Option<DocSession>,
    /// The document was closed; only unsent edits keep the channel alive.
    draining: bool,
    outbox: JsonOutbox,
}

impl ChannelSlot {
    fn new(kind: ChannelKind, generation: u64) -> Self {
        let session = match kind {
            ChannelKind::BinaryDoc(doc_id) => Some(DocSession::new(doc_id)),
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
            session,
            draining: false,
            outbox: JsonOutbox::default(),
        }
    }
}

struct WasmSyncState {
    config: SyncHandleConfig,
    events: EventQueue,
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
        self.events.push(None, ev);
        if let Some(cb) = &self.on_wake {
            cb();
        }
    }

    /// Sends what a document session produced and queues its events for the UI.
    fn pump_doc(&mut self, channel: &str) {
        let Some(slot) = self.channels.get_mut(channel) else {
            return;
        };
        let Some(session) = slot.session.as_mut() else {
            return;
        };
        if let Some(sock) = slot.socket.as_ref() {
            if sock.ws.ready_state() == WebSocket::OPEN {
                for frame in session.take_frames() {
                    if sock.ws.send_with_u8_array(&frame).is_err() {
                        break;
                    }
                }
            }
        }
        let events = session.take_events();
        if slot.draining {
            if !session.has_unsynced_work() {
                self.channels.remove(channel);
            }
            return;
        }
        if events.is_empty() {
            return;
        }
        let rev = session.edit_rev();
        self.doc_status = session.status().to_string();
        self.caught_up = session.caught_up();
        for ev in events {
            self.events.push(Some(rev), ev);
        }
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
            events: EventQueue::default(),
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
        self.state.borrow_mut().events.drain()
    }

    fn with_session(
        &self,
        doc_id: u64,
        f: impl FnOnce(&mut DocSession, u64),
        is_edit: bool,
    ) -> Result<(), String> {
        let key = format!("doc:{doc_id}");
        let mut st = self.state.borrow_mut();
        let st = &mut *st;
        let session = st
            .channels
            .get_mut(&key)
            .filter(|slot| !slot.draining)
            .and_then(|slot| slot.session.as_mut())
            .ok_or_else(|| format!("doc channel {key} not subscribed"))?;
        let rev = if is_edit {
            st.events.begin_edit(doc_id)
        } else {
            st.events.latest_edit(doc_id)
        };
        f(session, rev);
        st.pump_doc(&key);
        Ok(())
    }

    pub fn send_doc_ops(&self, doc_id: u64, ops: Vec<Op>) -> Result<(), String> {
        self.with_session(doc_id, |s, _| s.apply_ops(ops), false)
    }

    /// Makes the live document read like `markdown`. Prefer [`Self::send_doc_edit`],
    /// which cannot undo remote changes the author has not seen yet.
    pub fn send_doc_markdown(&self, doc_id: u64, markdown: &str) -> Result<(), String> {
        self.with_session(doc_id, |s, rev| s.edit(None, markdown.to_string(), rev), true)
    }

    /// Replays the edit `base` → `markdown` on the live document. `base` is the
    /// Markdown the editor showed before the edit. Works offline: the edit is merged
    /// locally and sent once the connection is back.
    pub fn send_doc_edit(&self, doc_id: u64, base: &str, markdown: &str) -> Result<(), String> {
        let (base, markdown) = (base.to_string(), markdown.to_string());
        self.with_session(doc_id, |s, rev| s.edit(Some(base), markdown, rev), true)
    }

    pub fn send_doc_awareness(&self, doc_id: u64, state_val: Value) -> Result<(), String> {
        self.with_session(doc_id, |s, _| s.set_awareness(&state_val), false)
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
        slot.outbox.push(payload);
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
            // Closing a document must not throw away edits still on their way.
            let unsent = st.channels.get_mut(&k).filter(|slot| {
                slot.session
                    .as_ref()
                    .is_some_and(DocSession::has_unsynced_work)
            });
            match unsent {
                Some(slot) => slot.draining = true,
                None => {
                    st.channels.remove(&k);
                }
            }
        }

        for (key, kind) in desired {
            if let Some(slot) = st.channels.get_mut(&key) {
                if std::mem::take(&mut slot.draining) {
                    if let Some(session) = slot.session.as_mut() {
                        session.announce_again();
                    }
                    st.pump_doc(&key);
                }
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
    let mut url = to_ws_url(base_url, &kind.path());
    if let Some(tok) = bearer_token {
        let sep = if url.contains('?') { '&' } else { '?' };
        url.push(sep);
        url.push_str("token=");
        url.push_str(&percent_encode_query(tok));
    }
    url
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

            let live = !slot.draining;
            if let Some(session) = slot.session.as_mut() {
                session.open();
            } else if let Some(sock) = slot.socket.as_ref() {
                for msg in slot.outbox.drain() {
                    let _ = sock.ws.send_with_str(&msg);
                }
            }
            if live {
                st.push_event(RemoteSyncEvent::ChannelLive {
                    channel: channel.clone(),
                });
            }
            st.pump_doc(&channel);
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
    let Some(session) = slot.session.as_mut() else {
        return;
    };
    session.receive(bytes);
    st.pump_doc(channel);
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

        if let Some(session) = slot.session.as_mut() {
            session.close();
        }
        let draining = slot.draining;

        slot.attempt = slot.attempt.saturating_add(1);
        let attempt = slot.attempt;
        let delay = slot.backoff_ms;
        slot.backoff_ms = (slot.backoff_ms * 2).min(30_000);

        st.pump_doc(channel);
        if !draining {
            st.push_event(RemoteSyncEvent::Disconnected {
                channel: channel.to_string(),
                reason,
            });
            st.push_event(RemoteSyncEvent::Reconnecting {
                channel: channel.to_string(),
                attempt,
                backoff_ms: delay,
            });
        }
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
