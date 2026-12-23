//! One collaboratively edited document: the CRDT replica, its sync state machine
//! and the translation between Markdown edits and CRDT operations.
//!
//! Transport-free, so the native and the browser engine share every merge rule.

use std::collections::{HashMap, HashSet};

use openlark_collab::{
    decode_ops, decode_server_msg, Doc, Op, OpId, Peer, ServerMessage, SyncClient,
    SyncClientOptions, SyncEvent, SyncMode, SyncStatus,
};
use serde_json::Value;

use crate::doc_merge::{doc_to_markdown, log_markdown_edit, merge_tables, EditLog, TableWrite};
use crate::model::{RemotePeer, RemoteSyncEvent};

struct PendingEdit {
    base: Option<String>,
    markdown: String,
}

/// See the module documentation.
pub struct DocSession {
    doc_id: u64,
    client: SyncClient,
    announced: bool,
    /// Revision of the last local edit contained in the replica.
    edit_rev: u64,
    /// Edit made before the first version of the document arrived.
    waiting: Option<PendingEdit>,
    /// Table writes the server has not confirmed yet, by block.
    table_writes: HashMap<OpId, TableWrite>,
    /// The UI is owed the current text even if the last edit changed nothing.
    report: bool,
    events: Vec<RemoteSyncEvent>,
}

impl DocSession {
    pub fn new(doc_id: u64) -> Self {
        Self {
            doc_id,
            client: SyncClient::new(doc_id, SyncClientOptions::default()),
            announced: false,
            edit_rev: 0,
            waiting: None,
            table_writes: HashMap::new(),
            report: false,
            events: Vec::new(),
        }
    }

    /// The transport is open: start the handshake.
    pub fn open(&mut self) {
        let result = self.client.open();
        self.check(result, "protocol_error");
    }

    /// The transport is gone. Unconfirmed work stays queued for the next one.
    pub fn close(&mut self) {
        self.client.close();
    }

    /// `true` while local work exists that the server has not confirmed.
    pub fn has_unsynced_work(&self) -> bool {
        self.waiting.is_some() || (self.client.unacked() > 0 && self.client.blocked().is_none())
    }

    pub fn edit_rev(&self) -> u64 {
        self.edit_rev
    }

    pub fn status(&self) -> &'static str {
        status_name(self.client.status())
    }

    pub fn caught_up(&self) -> bool {
        self.client.caught_up()
    }

    /// Frames to write to the transport.
    pub fn take_frames(&mut self) -> Vec<Vec<u8>> {
        self.client.take_outgoing()
    }

    /// Reports the current document as if it had just been opened.
    pub fn announce_again(&mut self) {
        self.announced = false;
        self.report = self.client.doc.is_some();
    }

    pub fn set_awareness(&mut self, state: &Value) {
        let result = self.client.set_awareness(state);
        self.check(result, "push_error");
    }

    /// Applies operations created elsewhere on this device.
    pub fn apply_ops(&mut self, ops: Vec<Op>) {
        if let Some(doc) = self.client.doc.as_mut() {
            for op in &ops {
                if let Err(e) = doc.apply(op.clone()) {
                    self.events.push(self.error("push_error", e.to_string()));
                    return;
                }
            }
        }
        let result = self.client.push(ops);
        self.check(result, "push_error");
    }

    /// Records that the user turned `base` (what the editor last showed, if known)
    /// into `markdown`. `rev` identifies the edit in later reports.
    pub fn edit(&mut self, base: Option<String>, markdown: String, rev: u64) {
        self.edit_rev = rev;
        if self.client.projection_only() && self.client.doc.is_some() {
            return;
        }
        if self.client.doc.is_none() {
            // Fold consecutive edits into one: first base, last text.
            let base = match self.waiting.take() {
                Some(first) => first.base,
                None => base,
            };
            self.waiting = Some(PendingEdit { base, markdown });
            return;
        }
        self.apply_edit(base.as_deref(), &markdown);
        self.report = true;
    }

    fn apply_edit(&mut self, base: Option<&str>, markdown: &str) {
        let Some(doc) = self.client.doc.as_mut() else {
            return;
        };
        let mut log = EditLog::default();
        let result = log_markdown_edit(doc, base, markdown, &mut log);
        self.check(result, "merge_error");
        for write in log.tables {
            self.track_table(write);
        }
        // Even after an error: these operations are part of the replica already.
        if !log.ops.is_empty() {
            let result = self.client.push(log.ops);
            self.check(result, "push_error");
        }
    }

    fn track_table(&mut self, mut write: TableWrite) {
        if let Some(earlier) = self.table_writes.get(&write.block) {
            // Still unconfirmed: the pair spans both edits.
            write.base.clone_from(&earlier.base);
        }
        self.table_writes.insert(write.block, write);
    }

    /// Handles one binary frame from the server.
    pub fn receive(&mut self, bytes: &[u8]) {
        let overtaken = self.overtaken_tables(bytes);
        if let Err(e) = self.client.receive(bytes) {
            self.events
                .push(self.error("protocol_error", e.to_string()));
            return;
        }
        if self.client.blocked().is_none() {
            for (block, theirs) in overtaken {
                self.merge_table(block, theirs);
            }
        }
        if self.client.doc.is_some() {
            if let Some(edit) = self.waiting.take() {
                if !self.client.projection_only() {
                    self.apply_edit(edit.base.as_deref(), &edit.markdown);
                    self.report = true;
                }
            }
        }
    }

    /// Tables that somebody else wrote before the server saw our own write.
    ///
    /// The server's order makes this unambiguous: only the author whose write is
    /// still unconfirmed sees the other one arrive, so exactly one side merges.
    fn overtaken_tables(&mut self, bytes: &[u8]) -> Vec<(OpId, String)> {
        if self.table_writes.is_empty() {
            return Vec::new();
        }
        let pending: HashSet<OpId> = self.client.unsequenced_ops().map(Op::id).collect();
        self.table_writes.retain(|_, w| pending.contains(&w.op));
        let mut found: HashMap<OpId, String> = HashMap::new();
        match decode_server_msg(bytes) {
            Ok(ServerMessage::SOps { batch, .. }) => {
                for op in decode_ops(&batch).unwrap_or_default() {
                    if let Op::BSet {
                        block, key, value, ..
                    } = op
                    {
                        if key == "tableData" && self.table_writes.contains_key(&block) {
                            found.insert(block, value);
                        }
                    }
                }
            }
            Ok(ServerMessage::Welcome {
                client_id,
                snapshot: Some(snap),
                ..
            }) if !self.table_writes.is_empty() => {
                if let Ok(doc) = Doc::from_state(client_id, &snap.state) {
                    for block in self.table_writes.keys() {
                        if let Ok(mut info) = doc.block_info(*block) {
                            if let Some(value) = info.props.remove("tableData") {
                                found.insert(*block, value);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        found
            .into_iter()
            .filter(|(block, theirs)| {
                let own = &self.table_writes[block];
                *theirs != own.base && *theirs != own.value
            })
            .collect()
    }

    fn merge_table(&mut self, block: OpId, theirs: String) {
        let (Some(own), Some(doc)) = (self.table_writes.get(&block), self.client.doc.as_mut())
        else {
            return;
        };
        let Some(value) = merge_tables(&own.base, &own.value, &theirs) else {
            return;
        };
        let Ok(op) = doc.set_prop(block, "tableData", &value) else {
            return;
        };
        self.table_writes.insert(
            block,
            TableWrite {
                block,
                op: op.id(),
                base: theirs,
                value,
            },
        );
        let result = self.client.push([op]);
        self.check(result, "push_error");
    }

    fn check(&mut self, result: Result<(), openlark_collab::CollabError>, code: &str) {
        if let Err(e) = result {
            self.events.push(self.error(code, e.to_string()));
        }
    }

    fn error(&self, code: &str, message: String) -> RemoteSyncEvent {
        RemoteSyncEvent::DocError {
            doc_id: self.doc_id,
            code: code.into(),
            message,
        }
    }

    /// Drains what happened since the last call. Document text appears at most once.
    pub fn take_events(&mut self) -> Vec<RemoteSyncEvent> {
        let doc_id = self.doc_id;
        let mut out = std::mem::take(&mut self.events);
        let mut changed = std::mem::take(&mut self.report);
        let mut remote = false;
        let mut after = Vec::new();
        for ev in self.client.take_events() {
            match ev {
                SyncEvent::BeforeRemote => {}
                SyncEvent::Change { remote: r } => {
                    changed = true;
                    remote |= r;
                }
                SyncEvent::Peers(peers) => after.push(RemoteSyncEvent::DocPeers {
                    doc_id,
                    peers: peers.into_iter().map(remote_peer).collect(),
                }),
                SyncEvent::Status(st) => after.push(RemoteSyncEvent::DocStatus {
                    doc_id,
                    status: status_name(st).into(),
                    caught_up: self.client.caught_up(),
                }),
                SyncEvent::CaughtUp(caught_up) => after.push(RemoteSyncEvent::DocStatus {
                    doc_id,
                    status: self.status().into(),
                    caught_up,
                }),
                SyncEvent::Blocked(reason) => {
                    after.push(RemoteSyncEvent::DocBlocked { doc_id, reason });
                }
                SyncEvent::Error { code, message } => after.push(RemoteSyncEvent::DocError {
                    doc_id,
                    code,
                    message,
                }),
            }
        }
        // Without a replica there is nothing to show; never report an empty document.
        if let Some(doc) = self.client.doc.as_mut().filter(|_| changed) {
            let markdown = doc_to_markdown(doc);
            let seq = self.client.last_seq;
            if self.announced {
                out.push(RemoteSyncEvent::DocUpdated {
                    doc_id,
                    remote,
                    markdown,
                    seq,
                });
            } else {
                self.announced = true;
                let mode = match self.client.sync_mode() {
                    Some(SyncMode::View) => "view",
                    _ => "edit",
                };
                out.push(RemoteSyncEvent::DocConnected {
                    doc_id,
                    client_id: self.client.client_id,
                    head_seq: seq,
                    mode: mode.into(),
                });
                out.push(RemoteSyncEvent::DocSnapshot {
                    doc_id,
                    markdown,
                    revision: seq,
                    seq,
                });
            }
        }
        out.append(&mut after);
        out
    }
}

fn status_name(status: SyncStatus) -> &'static str {
    match status {
        SyncStatus::Connecting => "connecting",
        SyncStatus::Synced => "synced",
        SyncStatus::Syncing => "syncing",
        SyncStatus::Offline => "offline",
    }
}

fn remote_peer(p: Peer) -> RemotePeer {
    let text = |key: &str| p.state.get(key).and_then(Value::as_str);
    let name = text("name").unwrap_or("Peer").to_string();
    RemotePeer {
        client_id: p.client_id,
        user_id: p.state.get("userId").and_then(Value::as_u64),
        initials: text("initials")
            .map(str::to_string)
            .unwrap_or_else(|| name.chars().take(1).collect()),
        color_hex: text("colorHex")
            .or_else(|| text("color"))
            .unwrap_or("#1456F0")
            .to_string(),
        name,
        cursor: p.state.get("cursor").cloned(),
        selection: p.state.get("selection").cloned(),
        state: p.state,
    }
}
