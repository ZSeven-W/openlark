//! Transport-agnostic CRDT synchronization state machine.
//!
//! Implements the 1-inflight-batch + empty-batch fence ACK protocol,
//! `history_epoch` PITR quarantine, offline snapshot hydration, read-only
//! projection replacement, and peer awareness tracking.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use crate::doc::Doc;
use crate::encoding::{decode_ops, encode_ops};
use crate::error::CollabError;
use crate::id::{OpId, MAX_SAFE_INT};
use crate::ops::Op;
use crate::protocol::{
    decode_server_msg, encode_client_msg, ClientMessage, ServerMessage, SyncMode,
};

/// Connection/synchronization lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStatus {
    Connecting,
    Synced,
    Syncing,
    Offline,
}

/// Options for hydrating a `SyncClient` from a locally persisted snapshot while offline.
#[derive(Debug, Clone, Default)]
pub struct OfflineHydrateOptions {
    pub seq: Option<u64>,
    pub history_epoch: Option<u64>,
    pub mode: Option<SyncMode>,
    pub client_id: Option<u64>,
}

/// Options for constructing a `SyncClient`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncClientOptions {
    pub require_mode: bool,
}

/// Connected peer presence entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Peer {
    pub client_id: u64,
    pub state: Value,
}

/// Events emitted by `SyncClient` transitions (consumed via `take_events`).
#[derive(Debug, Clone, PartialEq)]
pub enum SyncEvent {
    BeforeRemote,
    Change { remote: bool },
    Peers(Vec<Peer>),
    Status(SyncStatus),
    CaughtUp(bool),
    Error { code: String, message: String },
    Blocked(Option<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CausalIssue {
    MissingDependency,
    InvalidHistory,
}

impl CausalIssue {
    fn as_str(self) -> &'static str {
        match self {
            CausalIssue::MissingDependency => "missing_dependency",
            CausalIssue::InvalidHistory => "invalid_history",
        }
    }
}

/// Transport-agnostic sync client owning the local `Doc` replica and outgoing queue.
#[derive(Debug)]
pub struct SyncClient {
    pub doc_id: u64,
    pub doc: Option<Doc>,
    pub client_id: u64,
    pub last_seq: u64,
    safe_seq: u64,
    inflight: Vec<Vec<Op>>,
    queued: Vec<Op>,
    connected: bool,
    peers: BTreeMap<u64, Value>,
    awareness: Option<String>,
    status: SyncStatus,
    pub dropped_on_resync: usize,
    history_epoch: Option<u64>,
    draft_epoch: Option<u64>,
    welcome_head: Option<u64>,
    sequence_gap: bool,
    caught_up: bool,
    blocked: Option<String>,
    causal_issue: Option<CausalIssue>,
    awaiting_fence: bool,
    deferred_acks: Vec<(u64, u64)>,
    rejected_transport: bool,
    mode: Option<SyncMode>,
    offline_hydrated: bool,
    options: SyncClientOptions,
    outgoing: Vec<Vec<u8>>,
    events: Vec<SyncEvent>,
}

impl SyncClient {
    pub fn new(doc_id: u64, options: SyncClientOptions) -> Self {
        Self {
            doc_id,
            doc: None,
            client_id: 0,
            last_seq: 0,
            safe_seq: 0,
            inflight: Vec::new(),
            queued: Vec::new(),
            connected: false,
            peers: BTreeMap::new(),
            awareness: None,
            status: SyncStatus::Connecting,
            dropped_on_resync: 0,
            history_epoch: None,
            draft_epoch: None,
            welcome_head: None,
            sequence_gap: false,
            caught_up: false,
            blocked: None,
            causal_issue: None,
            awaiting_fence: false,
            deferred_acks: Vec::new(),
            rejected_transport: false,
            mode: None,
            offline_hydrated: false,
            options,
            outgoing: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn status(&self) -> SyncStatus {
        self.status
    }

    pub fn projection_only(&self) -> bool {
        self.mode == Some(SyncMode::View)
    }

    pub fn sync_mode(&self) -> Option<SyncMode> {
        self.mode
    }

    pub fn offline_hydrated(&self) -> bool {
        self.offline_hydrated
    }

    pub fn unacked(&self) -> usize {
        self.inflight.iter().map(Vec::len).sum::<usize>() + self.queued.len()
    }

    pub fn caught_up(&self) -> bool {
        self.caught_up
    }

    pub fn blocked(&self) -> Option<&str> {
        if self.blocked.as_deref() == Some("table_unsupported") {
            return Some("table_unsupported");
        }
        if let Some(issue) = self.causal_issue {
            return Some(issue.as_str());
        }
        self.blocked.as_deref()
    }

    pub fn rejection(&self) -> Option<&str> {
        self.blocked.as_deref()
    }

    pub fn epoch(&self) -> Option<u64> {
        self.history_epoch
    }

    pub fn pending_history_epoch(&self) -> Option<u64> {
        self.draft_epoch
    }

    pub fn peers(&self) -> Vec<Peer> {
        self.peers
            .iter()
            .map(|(&client_id, state)| Peer {
                client_id,
                state: state.clone(),
            })
            .collect()
    }

    /// Drains encoded binary frames queued for transmission over the WebSocket.
    pub fn take_outgoing(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.outgoing)
    }

    /// Drains lifecycle and document events emitted since the last call.
    pub fn take_events(&mut self) -> Vec<SyncEvent> {
        std::mem::take(&mut self.events)
    }

    /// Returns a snapshot of all unacknowledged local operations (inflight + queued).
    pub fn pending_ops(&self) -> Vec<Op> {
        let mut out: Vec<Op> = self.inflight.iter().flatten().cloned().collect();
        out.extend(self.queued.iter().cloned());
        out
    }

    /// Local operations the server has not placed in its history yet. Remote
    /// operations arriving now were ordered before every one of these.
    pub fn unsequenced_ops(&self) -> impl Iterator<Item = &Op> {
        let sent = if self.awaiting_fence { 0 } else { self.inflight.len() };
        self.inflight[..sent].iter().flatten().chain(&self.queued)
    }

    fn send_msg(&mut self, msg: &ClientMessage) -> Result<(), CollabError> {
        if self.connected {
            self.outgoing.push(encode_client_msg(msg)?);
        }
        Ok(())
    }

    fn set_blocked(&mut self, code: Option<String>) {
        let before = self.blocked().map(str::to_owned);
        let changed = self.blocked != code;
        self.blocked = code;
        let after = self.blocked().map(str::to_owned);
        if changed || before != after {
            self.events.push(SyncEvent::Blocked(after));
        }
    }

    fn set_status(&mut self, next: SyncStatus) {
        if next != self.status {
            self.status = next;
            self.events.push(SyncEvent::Status(next));
        }
    }

    fn refresh_caught_up(&mut self) {
        let next = self.connected
            && self.doc.as_ref().is_some_and(|d| d.pending_count() == 0)
            && self.welcome_head.is_some_and(|head| self.last_seq >= head)
            && !self.sequence_gap;
        if next != self.caught_up {
            self.caught_up = next;
            self.events.push(SyncEvent::CaughtUp(next));
        }
    }

    fn block_unsupported_table(&mut self) {
        self.deferred_acks.clear();
        self.set_blocked(Some("table_unsupported".into()));
        self.connected = false;
        self.rejected_transport = true;
        self.refresh_caught_up();
        self.set_status(SyncStatus::Offline);
        self.events.push(SyncEvent::Error {
            code: "table_unsupported".into(),
            message: "当前版本无法安全显示此文档中的表格内容。".into(),
        });
    }

    fn block_unavailable(&mut self, code: &str, message: &str) {
        let mut combined: Vec<Op> = self.inflight.drain(..).flatten().collect();
        combined.append(&mut self.queued);
        self.queued = combined;
        self.deferred_acks.clear();
        self.set_blocked(Some(code.to_owned()));
        self.doc = None;
        self.offline_hydrated = false;
        self.connected = false;
        self.rejected_transport = true;
        self.refresh_caught_up();
        self.set_status(SyncStatus::Offline);
        self.events.push(SyncEvent::Change { remote: true });
        self.events.push(SyncEvent::Error {
            code: code.to_owned(),
            message: message.to_owned(),
        });
    }

    fn inspect_causality(&mut self) {
        let Some(doc) = self.doc.as_ref() else {
            return;
        };
        let Some(head) = self.welcome_head else {
            return;
        };
        if self.sequence_gap || self.last_seq < head {
            return;
        }
        let pending = doc.pending_ids();
        let next = if pending.is_empty() {
            None
        } else {
            let local: HashSet<OpId> = if self.blocked.as_deref() == Some("history_changed") {
                HashSet::new()
            } else {
                self.pending_ops().into_iter().map(|op| op.id()).collect()
            };
            if pending.iter().any(|id| !local.contains(id)) {
                Some(CausalIssue::InvalidHistory)
            } else {
                Some(CausalIssue::MissingDependency)
            }
        };
        let before = self.blocked().map(str::to_owned);
        let prev_issue = self.causal_issue;
        self.causal_issue = next;
        if next.is_some() {
            self.set_status(SyncStatus::Syncing);
        }
        let after = self.blocked().map(str::to_owned);
        if before != after {
            self.events.push(SyncEvent::Blocked(after));
        }
        if let Some(issue) = next {
            if Some(issue) != prev_issue {
                let msg = match issue {
                    CausalIssue::MissingDependency => {
                        "本地草稿依赖的内容尚不可用，草稿已保留。"
                    }
                    CausalIssue::InvalidHistory => {
                        "服务器历史包含无法解析的操作，已暂停同步。"
                    }
                };
                self.events.push(SyncEvent::Error {
                    code: issue.as_str().into(),
                    message: msg.into(),
                });
            }
        }
    }

    fn gap(&mut self, message: String) {
        self.sequence_gap = true;
        self.refresh_caught_up();
        self.set_status(SyncStatus::Syncing);
        self.events.push(SyncEvent::Error {
            code: "gap".into(),
            message,
        });
    }

    fn acknowledge_if_safe(&mut self) -> Result<(), CollabError> {
        if !self.connected
            || !self.caught_up
            || self.blocked().is_some()
            || self.awaiting_fence
            || !self.inflight.is_empty()
            || !self.queued.is_empty()
            || self.last_seq <= self.safe_seq
        {
            return Ok(());
        }
        self.safe_seq = self.last_seq;
        self.send_msg(&ClientMessage::Ack { seq: self.safe_seq })
    }

    /// Attaches a freshly opened transport and queues the initial `Hello` frame.
    pub fn open(&mut self) -> Result<(), CollabError> {
        if self.blocked.as_deref() == Some("table_unsupported") {
            self.set_status(SyncStatus::Offline);
            return Ok(());
        }
        if self.doc.as_ref().is_some_and(Doc::has_tables)
            || self
                .pending_ops()
                .iter()
                .any(|op| matches!(op, Op::TTable { .. }))
        {
            self.block_unsupported_table();
            return Ok(());
        }
        self.connected = true;
        self.welcome_head = None;
        self.sequence_gap = false;
        self.refresh_caught_up();
        self.set_status(SyncStatus::Connecting);
        self.send_msg(&ClientMessage::Hello {
            doc_id: self.doc_id,
            client_id: self.client_id,
            last_seq: self.safe_seq,
            history_epoch: self.history_epoch,
        })
    }

    /// Marks the transport closed while retaining unacknowledged ops for reconnection.
    pub fn close(&mut self) {
        self.connected = false;
        // Frames for the old transport; their operations go back to the queue below.
        self.outgoing.clear();
        self.welcome_head = None;
        self.refresh_caught_up();
        let mut combined: Vec<Op> = self.inflight.drain(..).flatten().collect();
        combined.append(&mut self.queued);
        self.queued = combined;
        self.awaiting_fence = false;
        self.deferred_acks.clear();
        self.rejected_transport = false;
        self.peers.clear();
        self.events.push(SyncEvent::Peers(Vec::new()));
        self.set_status(SyncStatus::Offline);
    }

    /// Records locally generated ops (already applied to `doc`) and flushes when ready.
    pub fn push(&mut self, ops: impl IntoIterator<Item = Op>) -> Result<(), CollabError> {
        let new_ops: Vec<Op> = ops.into_iter().collect();
        if self.unacked() == 0 && !new_ops.is_empty() {
            self.draft_epoch = self.history_epoch;
        }
        let has_table = new_ops.iter().any(|op| matches!(op, Op::TTable { .. }));
        let has_any = !new_ops.is_empty();
        self.queued.extend(new_ops);
        self.events.push(SyncEvent::Change { remote: false });
        if has_table {
            self.block_unsupported_table();
            return Ok(());
        }
        if self.projection_only() && has_any {
            self.set_blocked(Some("read_only".into()));
        }
        self.flush()
    }

    fn flush(&mut self) -> Result<(), CollabError> {
        if !self.connected
            || self.projection_only()
            || self.status == SyncStatus::Connecting
            || !self.caught_up
            || self.blocked().is_some()
            || !self.inflight.is_empty()
            || self.queued.is_empty()
        {
            return Ok(());
        }
        let batch = std::mem::take(&mut self.queued);
        let encoded = encode_ops(&batch)?;
        self.inflight.push(batch);
        self.send_msg(&ClientMessage::Ops { batch: encoded })?;
        self.set_status(SyncStatus::Syncing);
        Ok(())
    }

    /// Encodes the current local CRDT replica state for offline persistence.
    pub fn export_snapshot(&mut self) -> Result<Option<Vec<u8>>, CollabError> {
        match self.doc.as_mut() {
            Some(d) => Ok(Some(d.encode_state()?)),
            None => Ok(None),
        }
    }

    /// Hydrates `doc` from a locally persisted CRDT snapshot while disconnected.
    pub fn hydrate_offline(
        &mut self,
        snapshot: &[u8],
        options: OfflineHydrateOptions,
    ) -> Result<bool, CollabError> {
        if self.doc.is_some() || self.blocked.as_deref() == Some("table_unsupported") {
            return Ok(false);
        }
        if let Some(seq) = options.seq {
            if seq > MAX_SAFE_INT {
                return Err(CollabError::SyncProtocol("invalid offline sequence".into()));
            }
        }
        if let Some(ep) = options.history_epoch {
            if ep == 0 || ep > MAX_SAFE_INT {
                return Err(CollabError::SyncProtocol(
                    "invalid offline history epoch".into(),
                ));
            }
        }
        let cid = options.client_id.unwrap_or(if self.client_id > 0 {
            self.client_id
        } else {
            1
        });
        let mut hydrated = Doc::from_state(cid, snapshot)?;
        let pending = self.pending_ops();
        if hydrated.has_tables() || pending.iter().any(|op| matches!(op, Op::TTable { .. })) {
            self.block_unsupported_table();
            return Ok(false);
        }
        let mode = options.mode.unwrap_or(SyncMode::Edit);
        let epoch_mismatch = options
            .history_epoch
            .is_some_and(|ep| self.draft_epoch.is_some_and(|de| de != ep));
        if mode == SyncMode::Edit
            && self.blocked.as_deref() != Some("history_changed")
            && !epoch_mismatch
        {
            for op in pending {
                hydrated.apply(op)?;
            }
        }
        self.doc = Some(hydrated);
        self.client_id = cid;
        self.last_seq = options.seq.unwrap_or(0);
        if let Some(ep) = options.history_epoch {
            self.history_epoch = Some(ep);
        }
        self.mode = Some(mode);
        self.offline_hydrated = true;
        if !self.connected {
            self.set_status(SyncStatus::Offline);
        }
        self.events.push(SyncEvent::Change { remote: true });
        Ok(true)
    }

    /// Retries retained writes after access/connection recovery.
    pub fn retry_pending(&mut self) -> Result<(), CollabError> {
        if self.projection_only()
            || self.blocked.is_none()
            || matches!(
                self.blocked.as_deref(),
                Some("table_unsupported" | "history_changed")
            )
            || self.causal_issue.is_some()
            || self.rejected_transport
        {
            return Ok(());
        }
        let mut combined: Vec<Op> = self.inflight.drain(..).flatten().collect();
        combined.append(&mut self.queued);
        self.queued = combined;
        self.awaiting_fence = false;
        self.set_blocked(None);
        self.flush()
    }

    /// Restores ops saved by a previous session before the first connection.
    pub fn restore(
        &mut self,
        client_id: u64,
        ops: Vec<Op>,
        blocked: Option<String>,
        history_epoch: Option<u64>,
    ) -> Result<(), CollabError> {
        if self.doc.is_some() {
            return Err(CollabError::SyncProtocol(
                "restore before the first connection".into(),
            ));
        }
        if let Some(ep) = history_epoch {
            if ep == 0 || ep > MAX_SAFE_INT {
                return Err(CollabError::SyncProtocol(
                    "invalid draft history epoch".into(),
                ));
            }
        }
        self.client_id = client_id;
        self.draft_epoch = history_epoch;
        if let Some(ep) = history_epoch {
            self.history_epoch = Some(ep);
        }
        let has_ops = !ops.is_empty() || !self.queued.is_empty();
        let mut combined = ops;
        combined.append(&mut self.queued);
        self.queued = combined;
        if let Some(code) = blocked {
            if has_ops && code != "missing_dependency" && code != "invalid_history" {
                self.set_blocked(Some(code));
            }
        }
        Ok(())
    }

    /// Explicitly discards a quarantined draft after the caller has backed it up.
    pub fn discard_quarantined(&mut self) -> Result<bool, CollabError> {
        if self.blocked.as_deref() != Some("history_changed")
            || self.causal_issue.is_some()
            || !self.caught_up
            || !self.inflight.is_empty()
            || self.queued.is_empty()
        {
            return Ok(false);
        }
        self.queued.clear();
        self.draft_epoch = None;
        self.set_blocked(None);
        self.events.push(SyncEvent::Change { remote: false });
        self.set_status(SyncStatus::Synced);
        self.acknowledge_if_safe()?;
        Ok(true)
    }

    /// Updates local awareness/presence state and sends it if connected.
    pub fn set_awareness(&mut self, state: &Value) -> Result<(), CollabError> {
        let json = serde_json::to_string(state)
            .map_err(|e| CollabError::SyncProtocol(e.to_string()))?;
        self.awareness = Some(json.clone());
        self.send_msg(&ClientMessage::Aware { state: json })
    }

    fn emit_peers(&mut self) {
        self.events.push(SyncEvent::Peers(self.peers()));
    }

    fn handle_ack(&mut self, first_seq: u64, count: u64) -> Result<(), CollabError> {
        if self.sequence_gap {
            return Ok(());
        }
        if self.causal_issue.is_some() && self.blocked.is_none() && !self.inflight.is_empty() {
            if let Some(&(prev_first, prev_count)) = self.deferred_acks.first() {
                if prev_first != first_seq || prev_count != count {
                    self.gap("conflicting deferred ACK".into());
                }
                return Ok(());
            }
            if self.awaiting_fence && count != 0 {
                self.gap("non-empty ACK for sync fence".into());
                return Ok(());
            }
            if count > 0 && first_seq > self.last_seq + 1 {
                self.gap(format!(
                    "ack out of order: expected seq {}, got {}",
                    self.last_seq + 1,
                    first_seq
                ));
                return Ok(());
            }
            if count > 0 {
                self.last_seq = self.last_seq.max(first_seq + count - 1);
            }
            self.deferred_acks.push((first_seq, count));
            self.refresh_caught_up();
            return Ok(());
        }
        if self.blocked().is_some() || self.inflight.is_empty() {
            return Ok(());
        }
        if self.awaiting_fence {
            if count != 0 {
                self.gap("non-empty ACK for sync fence".into());
                return Ok(());
            }
            self.awaiting_fence = false;
            self.inflight.remove(0);
            if self.inflight.is_empty() && self.queued.is_empty() {
                self.draft_epoch = None;
            }
            self.flush()?;
            self.acknowledge_if_safe()?;
            if self.caught_up
                && self.blocked().is_none()
                && self.inflight.is_empty()
                && self.queued.is_empty()
            {
                self.set_status(SyncStatus::Synced);
            }
            return Ok(());
        }
        if count > 0 && first_seq > self.last_seq + 1 {
            self.gap(format!(
                "ack out of order: expected seq {}, got {}",
                self.last_seq + 1,
                first_seq
            ));
            return Ok(());
        }
        if count > 0 {
            self.last_seq = self.last_seq.max(first_seq + count - 1);
            self.refresh_caught_up();
        }
        self.awaiting_fence = true;
        let fence = encode_ops(&[])?;
        self.send_msg(&ClientMessage::Ops { batch: fence })?;
        Ok(())
    }

    fn drain_deferred_acks(&mut self) -> Result<(), CollabError> {
        while self.blocked().is_none() && !self.deferred_acks.is_empty() {
            let (first_seq, count) = self.deferred_acks.remove(0);
            self.handle_ack(first_seq, count)?;
        }
        Ok(())
    }

    /// Processes a raw binary WebSocket frame from the server.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<(), CollabError> {
        if self.blocked.as_deref() == Some("table_unsupported") {
            return Ok(());
        }
        let msg = decode_server_msg(bytes)?;
        match msg {
            ServerMessage::Welcome {
                client_id,
                head_seq,
                snapshot,
                history_epoch,
                mode: incoming_mode,
            } => {
                if (self.options.require_mode
                    || (self.mode.is_some() && !self.offline_hydrated))
                    && incoming_mode.is_none()
                {
                    self.block_unavailable(
                        "protocol_incompatible",
                        "服务器未确认只读同步模式，已停止同步并保留本地草稿。",
                    );
                    return Err(CollabError::SyncProtocol(
                        "sync mode negotiation required".into(),
                    ));
                }
                if incoming_mode.is_some()
                    && (!(1..=MAX_SAFE_INT).contains(&client_id)
                        || head_seq > MAX_SAFE_INT
                        || snapshot.as_ref().is_none_or(|s| s.seq != head_seq))
                {
                    return Err(CollabError::SyncProtocol(
                        "sync mode requires a complete snapshot".into(),
                    ));
                }
                let snap_doc = match snapshot.as_ref() {
                    Some(s) => Some(Doc::from_state(client_id, &s.state)?),
                    None => None,
                };
                if snap_doc.as_ref().is_some_and(Doc::has_tables)
                    || self.doc.as_ref().is_some_and(Doc::has_tables)
                    || self
                        .pending_ops()
                        .iter()
                        .any(|op| matches!(op, Op::TTable { .. }))
                {
                    self.block_unsupported_table();
                    return Ok(());
                }
                if let Some(ep) = history_epoch {
                    if ep == 0 || ep > MAX_SAFE_INT {
                        self.events.push(SyncEvent::Error {
                            code: "invalid_epoch".into(),
                            message: "服务器返回了无效的历史代际，已停止同步并保留本地草稿。".into(),
                        });
                        return Err(CollabError::SyncProtocol(
                            "invalid sync history epoch".into(),
                        ));
                    }
                }
                if history_epoch.is_none() && self.history_epoch.is_some() {
                    self.events.push(SyncEvent::Error {
                        code: "protocol_downgrade".into(),
                        message: "服务器未确认历史代际，已停止同步并保留本地草稿。".into(),
                    });
                    return Err(CollabError::SyncProtocol(
                        "sync protocol downgrade after epoch negotiation".into(),
                    ));
                }

                let mut pending: Vec<Op> = self.inflight.drain(..).flatten().collect();
                pending.append(&mut self.queued);
                if matches!(
                    self.blocked.as_deref(),
                    Some("projection_unavailable" | "protocol_incompatible")
                ) {
                    let next_block = if pending.is_empty() {
                        None
                    } else if incoming_mode == Some(SyncMode::View) {
                        Some("read_only".into())
                    } else {
                        Some("not_ready".into())
                    };
                    self.set_blocked(next_block);
                }

                let epoch_changed = history_epoch.is_some_and(|ep| {
                    Some(ep) != self.history_epoch && self.doc.is_some()
                });
                let stale_draft = !pending.is_empty()
                    && (self.blocked.as_deref() == Some("history_changed")
                        || history_epoch.is_some_and(|ep| self.draft_epoch != Some(ep)));
                let readonly_draft =
                    !pending.is_empty() && incoming_mode == Some(SyncMode::View);
                let quarantine = stale_draft || readonly_draft;
                let newly_quarantined =
                    stale_draft && self.blocked.as_deref() != Some("history_changed");

                if epoch_changed {
                    self.last_seq = 0;
                    self.safe_seq = 0;
                    self.dropped_on_resync += 1;
                }
                if let Some(ep) = history_epoch {
                    self.history_epoch = Some(ep);
                }
                self.mode = incoming_mode;
                self.offline_hydrated = false;
                self.awaiting_fence = false;
                self.deferred_acks.clear();
                self.queued = pending;

                let mut rebuilt = false;
                if snapshot.is_some()
                    || self.doc.is_none()
                    || client_id != self.client_id
                    || epoch_changed
                    || newly_quarantined
                {
                    self.events.push(SyncEvent::BeforeRemote);
                    if snapshot.is_none()
                        && self.doc.is_some()
                        && client_id != self.client_id
                        && !epoch_changed
                        && !newly_quarantined
                    {
                        if let Some(doc) = self.doc.as_mut() {
                            doc.client = client_id;
                        }
                    } else {
                        let mut fresh = match snap_doc {
                            Some(d) => d,
                            None => Doc::new(client_id)?,
                        };
                        if !quarantine {
                            for op in &self.queued {
                                fresh.apply(op.clone())?;
                            }
                        }
                        self.doc = Some(fresh);
                        rebuilt = true;
                    }
                    self.last_seq = match snapshot.as_ref() {
                        Some(s) => s.seq,
                        None => {
                            if self.doc.is_some() && !rebuilt {
                                self.last_seq
                            } else {
                                0
                            }
                        }
                    };
                }

                self.client_id = client_id;
                self.safe_seq = self.safe_seq.min(head_seq);
                if newly_quarantined {
                    self.set_blocked(Some("history_changed".into()));
                    self.events.push(SyncEvent::Error {
                        code: "history_changed".into(),
                        message: "文档历史已变化或草稿版本无法确认，本地草稿未自动合并。".into(),
                    });
                }
                if readonly_draft && !stale_draft {
                    self.set_blocked(Some("read_only".into()));
                }
                self.welcome_head = Some(head_seq);
                self.sequence_gap = self.last_seq > head_seq;
                self.inspect_causality();
                self.refresh_caught_up();
                let next_status = if !self.queued.is_empty() || !self.caught_up {
                    SyncStatus::Syncing
                } else {
                    SyncStatus::Synced
                };
                self.set_status(next_status);
                if self.sequence_gap {
                    self.events.push(SyncEvent::Error {
                        code: "gap".into(),
                        message: format!(
                            "welcome head {} is behind replica seq {}",
                            head_seq, self.last_seq
                        ),
                    });
                    if rebuilt {
                        self.events.push(SyncEvent::Change { remote: true });
                    }
                    return Ok(());
                }
                self.flush()?;
                if let Some(aware) = self.awareness.clone() {
                    self.send_msg(&ClientMessage::Aware { state: aware })?;
                }
                if rebuilt {
                    self.events.push(SyncEvent::Change { remote: true });
                }
                self.acknowledge_if_safe()?;
            }
            ServerMessage::Projection {
                head_seq,
                history_epoch,
                state,
            } => {
                if !self.projection_only()
                    || self.history_epoch != Some(history_epoch)
                    || head_seq > MAX_SAFE_INT
                    || head_seq < self.last_seq
                    || history_epoch == 0
                    || history_epoch > MAX_SAFE_INT
                {
                    return Err(CollabError::SyncProtocol(
                        "invalid read-only projection".into(),
                    ));
                }
                let fresh = Doc::from_state(self.client_id, &state)?;
                if fresh.has_tables() {
                    self.block_unsupported_table();
                    return Ok(());
                }
                self.events.push(SyncEvent::BeforeRemote);
                self.doc = Some(fresh);
                self.last_seq = head_seq;
                self.welcome_head = Some(head_seq);
                self.sequence_gap = false;
                self.inspect_causality();
                self.refresh_caught_up();
                self.events.push(SyncEvent::Change { remote: true });
                self.acknowledge_if_safe()?;
                if self.caught_up && self.blocked().is_none() && self.unacked() == 0 {
                    self.set_status(SyncStatus::Synced);
                }
            }
            ServerMessage::SOps { first_seq, batch } => {
                if self.projection_only() {
                    return Err(CollabError::SyncProtocol(
                        "raw operations in read-only projection mode".into(),
                    ));
                }
                if self.doc.is_none() {
                    return Err(CollabError::SyncProtocol("ops before welcome".into()));
                }
                if first_seq > self.last_seq + 1 {
                    self.gap(format!(
                        "expected seq {}, got {}",
                        self.last_seq + 1,
                        first_seq
                    ));
                    return Ok(());
                }
                let ops = decode_ops(&batch)?;
                if ops.iter().any(|op| matches!(op, Op::TTable { .. })) {
                    self.block_unsupported_table();
                    return Ok(());
                }
                let skip = ops
                    .len()
                    .min((self.last_seq + 1).saturating_sub(first_seq) as usize);
                if skip < ops.len() {
                    self.events.push(SyncEvent::BeforeRemote);
                    let doc = self.doc.as_mut().unwrap();
                    for op in &ops[skip..] {
                        doc.apply(op.clone())?;
                    }
                    self.last_seq = first_seq + ops.len() as u64 - 1;
                }
                self.inspect_causality();
                self.refresh_caught_up();
                self.drain_deferred_acks()?;
                if skip < ops.len() {
                    self.events.push(SyncEvent::Change { remote: true });
                }
                self.flush()?;
                self.acknowledge_if_safe()?;
                if self.caught_up
                    && self.blocked().is_none()
                    && self.inflight.is_empty()
                    && self.queued.is_empty()
                {
                    self.set_status(SyncStatus::Synced);
                }
            }
            ServerMessage::SAck { first_seq, count } => {
                self.handle_ack(first_seq, count)?;
            }
            ServerMessage::SAware { client_id, state } => {
                if client_id == self.client_id {
                    return Ok(());
                }
                if state.is_empty() {
                    self.peers.remove(&client_id);
                } else if let Ok(parsed) = serde_json::from_str::<Value>(&state) {
                    self.peers.insert(client_id, parsed);
                }
                self.emit_peers();
            }
            ServerMessage::Error { code, message } => {
                if code == "table_unsupported" {
                    self.block_unsupported_table();
                    return Ok(());
                }
                if code == "projection_unavailable" {
                    self.block_unavailable("projection_unavailable", &message);
                    return Ok(());
                }
                if !self.inflight.is_empty()
                    && matches!(
                        code.as_str(),
                        "read_only" | "not_ready" | "forbidden" | "bad_ops"
                    )
                {
                    self.deferred_acks.clear();
                    self.set_blocked(Some(code.clone()));
                    self.connected = false;
                    self.rejected_transport = true;
                    self.refresh_caught_up();
                    self.set_status(SyncStatus::Offline);
                }
                self.events.push(SyncEvent::Error { code, message });
            }
        }
        Ok(())
    }
}
