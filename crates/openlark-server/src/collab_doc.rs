//! Document rooms: loading from the operation log, committing operations, and
//! merging edits that arrive as Markdown over HTTP, MCP or imports.
//!
//! Lock order is room first, then [`ServerStore`]. Never await a room while
//! holding the store.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use openlark_collab::{
    decode_ops, encode_ops, encode_server_msg, Doc, Op, ServerMessage, SyncMode,
};
use openlark_core::doc_merge::{apply_markdown_edit, doc_to_markdown, with_callout};
use openlark_core::model::DocContent;
use openlark_ooxml::markdown::parse_markdown;
use serde_json::json;
use tokio::sync::{Mutex, RwLock};

use crate::collab_hub::{
    build_projection_state, CollabHub, DocPeer, DocRoom, SNAPSHOT_INTERVAL_OPS,
};
use crate::db::Db;
use crate::state::ServerStore;

/// Client ID of operations the server creates itself. Only used under the room
/// lock, on top of everything the room has seen, so the clocks never repeat.
const SERVER_CLIENT: u64 = 1;

type Store = Arc<RwLock<ServerStore>>;
type Room = Arc<Mutex<DocRoom>>;

/// Why a batch of operations was not accepted. Nothing of it was kept.
#[derive(Debug)]
pub enum CommitError {
    /// The batch builds on operations this server has never received.
    MissingDependency,
    /// An operation is invalid.
    Invalid(String),
    Storage(String),
}

impl CommitError {
    pub fn code(&self) -> &'static str {
        match self {
            CommitError::MissingDependency => "not_ready",
            CommitError::Invalid(_) => "apply_failed",
            CommitError::Storage(_) => "persist_failed",
        }
    }
}

impl std::fmt::Display for CommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommitError::MissingDependency => {
                f.write_str("operations depend on content the server does not have")
            }
            CommitError::Invalid(e) | CommitError::Storage(e) => f.write_str(e),
        }
    }
}

/// Outcome of a Markdown edit that did not go through.
#[derive(Debug)]
pub enum EditError<E> {
    NotFound,
    Rejected(E),
    Failed(String),
}

/// What a committed batch looks like in the server's history.
pub struct Committed {
    pub first_seq: u64,
    /// Operations that were new. Resent ones are acknowledged but not stored twice.
    pub count: u64,
    /// The server had to recover characters that the author's replica may lack too,
    /// so the author should reload as well.
    pub repaired: bool,
}

/// Tells the connection behind `peer` to close, so the client starts over with a
/// fresh snapshot.
fn disconnect(peer: &DocPeer) {
    let _ = peer.tx.send(Vec::new());
}

fn replay(mut doc: Doc, db: &Db, doc_id: u64, after_seq: u64) -> Result<(Doc, u64), String> {
    let mut head = after_seq;
    for stored in db.load_doc_ops_after(doc_id, after_seq)? {
        for op in decode_ops(&stored.op_bytes).map_err(|e| e.to_string())? {
            doc.apply(op).map_err(|e| e.to_string())?;
        }
        head = head.max(stored.seq);
    }
    Ok((doc, head))
}

/// Rebuilds the document from the oldest history available.
///
/// Snapshots written before garbage collection became lossless lack characters
/// that offline clients may still refer to. The log has them.
fn rebuild_from_log(db: &Db, doc_id: u64) -> Result<Doc, String> {
    let ops = db.load_doc_ops_after(doc_id, 0)?;
    let doc = if ops.first().is_some_and(|op| op.seq == 1) {
        Doc::new_server()
    } else {
        match db.load_oldest_doc_snapshot(doc_id)? {
            Some((_, bytes)) => Doc::decode_state(&bytes).map_err(|e| e.to_string())?,
            None => Doc::new_server(),
        }
    };
    // Replaying operations the snapshot already contains is harmless.
    let (mut doc, _) = replay(doc, db, doc_id, 0)?;
    doc.client = SERVER_CLIENT;
    Ok(doc)
}

/// Whether the history contains characters that `doc` no longer has.
fn lacks_characters(doc: &Doc, db: &Db, doc_id: u64) -> Result<bool, String> {
    let count = |doc: &Doc| {
        let stats = doc.tombstone_stats();
        stats.live_chars + stats.tombstones
    };
    let ops = db.load_doc_ops_after(doc_id, 0)?;
    let (mut expected, start) = match db.load_oldest_doc_snapshot(doc_id)? {
        Some((seq, bytes)) if ops.first().is_some_and(|op| op.seq > 1) => {
            let oldest = Doc::decode_state(&bytes).map_err(|e| e.to_string())?;
            (count(&oldest), seq)
        }
        _ => (0, 0),
    };
    let mut seen = HashSet::new();
    for stored in ops.iter().filter(|op| op.seq > start) {
        for op in decode_ops(&stored.op_bytes).map_err(|e| e.to_string())? {
            if let Op::TIns { id, text, .. } = op {
                if seen.insert(id) {
                    expected += text.chars().count();
                }
            }
        }
    }
    Ok(count(doc) < expected)
}

/// Loads the replica the way the room last had it. Also returns the sequence
/// number of the snapshot it is based on and of the last operation in it.
fn load_doc(db: &Db, doc_id: u64) -> Result<(Doc, u64, u64), String> {
    let (base, snap_seq) = match db.load_latest_doc_snapshot(doc_id)? {
        Some((seq, bytes)) => (Doc::decode_state(&bytes).map_err(|e| e.to_string())?, seq),
        None => (Doc::new_server(), 0),
    };
    let (mut doc, head) = replay(base, db, doc_id, snap_seq)?;
    if doc.pending_count() > 0 || lacks_characters(&doc, db, doc_id)? {
        let full = rebuild_from_log(db, doc_id)?;
        if full.pending_count() <= doc.pending_count() {
            if let Ok(state) = full.clone().encode_state() {
                let _ = db.save_doc_snapshot(doc_id, head, &state);
            }
            doc = full;
        }
    }
    doc.client = SERVER_CLIENT;
    Ok((doc, snap_seq, head))
}

/// Applies `ops` and returns the ones that were new, or an error if any of them
/// could not be integrated. After an error `doc` must be reloaded.
fn integrate(doc: &mut Doc, ops: &[Op]) -> Result<Vec<Op>, CommitError> {
    let waiting = doc.pending_count();
    let mut fresh = Vec::with_capacity(ops.len());
    for op in ops {
        match doc.apply(op.clone()) {
            Ok(true) => fresh.push(op.clone()),
            Ok(false) => {}
            Err(e) => return Err(CommitError::Invalid(e.to_string())),
        }
    }
    if doc.pending_count() > waiting {
        return Err(CommitError::MissingDependency);
    }
    Ok(fresh)
}

fn find_content(store: &ServerStore, doc_id: u64) -> Option<DocContent> {
    let contents = &store.snapshot.doc_contents;
    contents.iter().find(|c| c.doc_id == doc_id).cloned()
}

impl CollabHub {
    pub(crate) async fn get_or_load_doc_room(
        &self,
        doc_id: u64,
        db: &Db,
        store: &Store,
    ) -> Result<Room, String> {
        if let Some(room) = self.doc_rooms.read().await.get(&doc_id) {
            return Ok(Arc::clone(room));
        }
        // Load outside the map lock, one at a time.
        let _loading = self.doc_loading.lock().await;
        if let Some(room) = self.doc_rooms.read().await.get(&doc_id) {
            return Ok(Arc::clone(room));
        }
        let (stored_head, stored_epoch) = db.get_doc_head(doc_id)?;
        let history_epoch = stored_epoch.max(1);
        let (mut doc, snap_seq, head) = load_doc(db, doc_id)?;
        let mut head_seq = stored_head.max(head);

        let stored = find_content(&*store.read().await, doc_id);
        let (markdown, callout) = stored.map(|c| (c.markdown, c.callout)).unwrap_or_default();
        // First contact with the CRDT: start from the stored Markdown.
        let fresh = head_seq == 0;
        if fresh || callout.is_some() {
            let current = if fresh {
                markdown
            } else {
                doc_to_markdown(&mut doc)
            };
            let whole = with_callout(&current, callout.as_deref());
            let base = (!fresh).then_some(current.as_str());
            let ops = apply_markdown_edit(&mut doc, base, &whole).map_err(|e| e.to_string())?;
            if !ops.is_empty() {
                let encoded = encode_each(&ops)?;
                head_seq = db.append_doc_ops(doc_id, SERVER_CLIENT, 1, &encoded, history_epoch)?;
            } else if fresh {
                db.set_doc_head(doc_id, 0, history_epoch)?;
            }
            if callout.is_some() {
                let mut guard = store.write().await;
                let contents = &mut guard.snapshot.doc_contents;
                if let Some(content) = contents.iter_mut().find(|c| c.doc_id == doc_id) {
                    content.markdown = whole;
                    content.callout = None;
                    db.save_doc_content(content)?;
                }
            }
        }

        let mut seq_to_clock = BTreeMap::new();
        if head_seq > 0 {
            seq_to_clock.insert(head_seq, doc.lamport());
        }
        let room = Arc::new(Mutex::new(DocRoom {
            doc_id,
            doc,
            head_seq,
            history_epoch,
            last_snapshot_seq: snap_seq,
            peers: HashMap::new(),
            seq_to_clock,
            ops_since_gc: 0,
            total_compactions: 0,
            total_tombstones_pruned: 0,
            last_barrier_clock: 0,
        }));
        self.doc_rooms
            .write()
            .await
            .insert(doc_id, Arc::clone(&room));
        Ok(room)
    }

    /// Stores a batch, all of it or nothing, and forwards it to the other editors
    /// and viewers. `origin` is the connection it came from.
    pub(crate) async fn commit_doc_ops(
        &self,
        room: &mut DocRoom,
        ops: &[Op],
        author_id: u64,
        origin: Option<u64>,
        db: &Db,
        store: &Store,
    ) -> Result<Committed, CommitError> {
        let mut repaired = false;
        let mut result = integrate(&mut room.doc, ops);
        if matches!(result, Err(CommitError::MissingDependency)) {
            let mut full = rebuild_from_log(db, room.doc_id).map_err(CommitError::Storage)?;
            result = integrate(&mut full, ops);
            repaired = result.is_ok();
            if repaired {
                room.doc = full;
            }
        }
        let stored = result.and_then(|fresh| {
            let first_seq = room.head_seq + 1;
            if !fresh.is_empty() {
                let encoded = encode_each(&fresh).map_err(CommitError::Invalid)?;
                room.head_seq = db
                    .append_doc_ops(
                        room.doc_id,
                        author_id,
                        first_seq,
                        &encoded,
                        room.history_epoch,
                    )
                    .map_err(CommitError::Storage)?;
            }
            Ok((first_seq, fresh))
        });
        let (first_seq, fresh) = match stored {
            Ok(ok) => ok,
            Err(e) => {
                // The replica holds part of the batch; go back to what is on disk.
                room.doc = load_doc(db, room.doc_id).map_err(CommitError::Storage)?.0;
                return Err(e);
            }
        };
        let count = fresh.len() as u64;
        if count == 0 {
            return Ok(Committed {
                first_seq,
                count,
                repaired,
            });
        }

        let head = room.head_seq;
        room.seq_to_clock.insert(head, room.doc.lamport());
        if room.seq_to_clock.len() > 2048 {
            room.seq_to_clock.pop_first();
        }
        room.ops_since_gc += count;
        if let Some(peer) = origin.and_then(|id| room.peers.get_mut(&id)) {
            peer.acked_seq = peer.acked_seq.max(head);
        }
        self.maybe_compact_locked_room(room, db, false);
        if repaired || head.saturating_sub(room.last_snapshot_seq) >= SNAPSHOT_INTERVAL_OPS {
            if let Ok(state) = room.doc.encode_state() {
                if db.save_doc_snapshot(room.doc_id, head, &state).is_ok() {
                    room.last_snapshot_seq = head;
                }
            }
        }
        self.cluster_bus.publish(
            &format!("doc:{}", room.doc_id),
            json!({
                "event": "doc_ops",
                "docId": room.doc_id,
                "firstSeq": first_seq,
                "headSeq": head,
                "count": count,
                "actorId": author_id,
            }),
        );
        relay(room, first_seq, &fresh, origin, repaired);

        let markdown = doc_to_markdown(&mut room.doc);
        store_markdown(room.doc_id, markdown, db, store).await;
        Ok(Committed {
            first_seq,
            count,
            repaired,
        })
    }

    /// Edits a document through its Markdown.
    ///
    /// `edit` receives the current content and returns the new Markdown. Only the
    /// difference between the two is applied, as ordinary operations, so open
    /// editors keep their connection, their history and their unsent changes.
    pub async fn edit_doc_markdown<E>(
        &self,
        doc_id: u64,
        author_id: u64,
        db: &Db,
        store: &Store,
        edit: impl FnOnce(&DocContent) -> Result<String, E>,
    ) -> Result<DocContent, EditError<E>> {
        let Some(before) = find_content(&*store.read().await, doc_id) else {
            return Err(EditError::NotFound);
        };
        let was_open = self.doc_rooms.read().await.contains_key(&doc_id);
        let room_arc = self
            .get_or_load_doc_room(doc_id, db, store)
            .await
            .map_err(EditError::Failed)?;
        let result = {
            let mut room = room_arc.lock().await;
            let current = find_content(&*store.read().await, doc_id).ok_or(EditError::NotFound)?;
            let mut next = edit(&current).map_err(EditError::Rejected)?;
            // Loading the room just moved the banner into the text. The author did not
            // know it there and cannot have meant to delete it.
            let has_banner = |md: &str| {
                parse_markdown(md)
                    .first()
                    .is_some_and(|b| b.kind == "callout")
            };
            if current.callout.is_none() && !has_banner(&next) {
                next = with_callout(&next, before.callout.as_deref());
            }

            // Work on a copy: the operations only count once they are stored.
            let mut draft = room.doc.clone();
            draft.client = SERVER_CLIENT;
            let ops = apply_markdown_edit(&mut draft, Some(&current.markdown), &next)
                .map_err(|e| EditError::Failed(e.to_string()))?;
            self.commit_doc_ops(&mut room, &ops, author_id, None, db, store)
                .await
                .map_err(|e| EditError::Failed(e.to_string()))?;

            // Keep the author's formatting when nobody else's changes are mixed in.
            let merged = doc_to_markdown(&mut room.doc);
            let text = if parse_markdown(&next) == parse_markdown(&merged) {
                next
            } else {
                merged
            };
            let mut guard = store.write().await;
            let entry = guard
                .snapshot
                .doc_contents
                .iter_mut()
                .find(|c| c.doc_id == doc_id)
                .ok_or(EditError::NotFound)?;
            entry.markdown = text;
            entry.revision = current.revision + 1;
            db.save_doc_content(entry).map_err(EditError::Failed)?;
            entry.clone()
        };
        if !was_open {
            self.release_idle_doc_room(doc_id, room_arc).await;
        }
        Ok(result)
    }

    /// Drops a room that was only loaded for one HTTP edit.
    async fn release_idle_doc_room(&self, doc_id: u64, room: Room) {
        let mut rooms = self.doc_rooms.write().await;
        let idle = room.try_lock().is_ok_and(|r| r.peers.is_empty());
        // The map and this function hold the only references, and nobody can take
        // another one while the map is locked.
        if idle && Arc::strong_count(&room) == 2 {
            rooms.remove(&doc_id);
        }
    }

    /// Called when restoring a version: replaces the content, starts a new history
    /// epoch, and disconnects everybody so that they reload.
    pub async fn restore_doc_epoch(
        &self,
        doc_id: u64,
        markdown: &str,
        snapshot_bytes: Option<&[u8]>,
        db: &Db,
        store: &Store,
    ) -> Result<(u64, u64, DocContent), EditError<()>> {
        let mut doc = match snapshot_bytes {
            Some(bytes) => Doc::decode_state(bytes),
            None => Doc::new(SERVER_CLIENT)
                .and_then(|mut d| apply_markdown_edit(&mut d, None, markdown).map(|_| d)),
        }
        .map_err(|e| EditError::Failed(e.to_string()))?;
        doc.client = SERVER_CLIENT;
        let state = doc
            .encode_state()
            .map_err(|e| EditError::Failed(e.to_string()))?;

        // Loading the room first keeps edits from slipping in between.
        let room_arc = self
            .get_or_load_doc_room(doc_id, db, store)
            .await
            .map_err(EditError::Failed)?;
        let mut room = room_arc.lock().await;
        let epoch = room.history_epoch + 1;
        let seq = room.head_seq.max(1);
        let content = {
            let mut guard = store.write().await;
            let entry = guard
                .snapshot
                .doc_contents
                .iter_mut()
                .find(|c| c.doc_id == doc_id)
                .ok_or(EditError::NotFound)?;
            db.reset_doc_history_with_snapshot(doc_id, seq, epoch, &state)
                .map_err(EditError::Failed)?;
            entry.markdown = markdown.to_string();
            entry.revision += 1;
            db.save_doc_content(entry).map_err(EditError::Failed)?;
            entry.clone()
        };
        room.doc = doc;
        room.head_seq = seq;
        room.history_epoch = epoch;
        room.last_snapshot_seq = seq;
        room.ops_since_gc = 0;
        room.seq_to_clock = BTreeMap::from([(seq, room.doc.lamport())]);
        if let Ok(frame) = encode_server_msg(&ServerMessage::Error {
            code: "history_changed".into(),
            message: "document restored to a saved version".into(),
        }) {
            for peer in room.peers.values() {
                let _ = peer.tx.send(frame.clone());
                disconnect(peer);
            }
        }
        Ok((seq, epoch, content))
    }
}

/// Sends new operations to everybody but their author.
fn relay(room: &mut DocRoom, first_seq: u64, ops: &[Op], origin: Option<u64>, repaired: bool) {
    let others = |p: &&DocPeer| Some(p.conn_id) != origin;
    let sops = encode_ops(ops)
        .and_then(|batch| encode_server_msg(&ServerMessage::SOps { first_seq, batch }))
        .ok();
    let projection = if room.peers.values().any(|p| p.mode == SyncMode::View) {
        build_projection_state(&mut room.doc)
            .ok()
            .and_then(|state| {
                encode_server_msg(&ServerMessage::Projection {
                    head_seq: room.head_seq,
                    history_epoch: room.history_epoch,
                    state,
                })
                .ok()
            })
    } else {
        None
    };
    for peer in room.peers.values().filter(others) {
        let frame = match peer.mode {
            // These replicas lack the same characters the server just recovered.
            SyncMode::Edit if repaired => {
                disconnect(peer);
                continue;
            }
            SyncMode::Edit => &sops,
            SyncMode::View => &projection,
        };
        if let Some(frame) = frame {
            let _ = peer.tx.send(frame.clone());
        }
    }
}

fn encode_each(ops: &[Op]) -> Result<Vec<Vec<u8>>, String> {
    ops.iter()
        .map(|op| encode_ops(std::slice::from_ref(op)).map_err(|e| e.to_string()))
        .collect()
}

/// Publishes the Markdown projection. Must run under the room lock: otherwise the
/// projections of two batches could be stored in the wrong order.
async fn store_markdown(doc_id: u64, markdown: String, db: &Db, store: &Store) {
    let mut guard = store.write().await;
    if let Some(content) = guard
        .snapshot
        .doc_contents
        .iter_mut()
        .find(|c| c.doc_id == doc_id)
    {
        content.markdown = markdown;
        content.revision += 1;
        let _ = db.save_doc_content(content);
    }
}
