use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    decode_client_msg, decode_ops, encode_ops, encode_server_msg, read_only_projection,
    read_only_projection_view, ClientMessage, Doc, Op, ServerMessage, SnapshotPayload, SyncMode,
};
use openlark_core::doc_merge::apply_markdown_edit;
use openlark_core::model::CellDelta;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex, RwLock};

use crate::collab_doc::Committed;
use crate::db::Db;
use crate::security::MetricsRegistry;
use crate::state::ServerStore;
use crate::storage::{ClusterBusBackend, ClusterConfig};

pub(crate) const SNAPSHOT_INTERVAL_OPS: u64 = 200;
/// How long a closing document connection may take to hang up.
const CLOSE_GRACE: Duration = Duration::from_secs(2);
const DEFAULT_GC_TOMBSTONE_THRESHOLD: u64 = 50;
const MAX_AWARENESS_BYTES: usize = 4096;
const PEER_COLORS: [&str; 6] = [
    "#1456F0", "#059669", "#D97706", "#DC2626", "#7C3AED", "#0284C7",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubMetricsSnapshot {
    pub active_doc_rooms: usize,
    pub active_sheet_rooms: usize,
    pub active_slides_rooms: usize,
    pub active_base_rooms: usize,
    pub total_compactions: u64,
    pub total_tombstones_pruned: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocRoomGcStats {
    pub doc_id: u64,
    pub head_seq: u64,
    pub lamport: u64,
    pub live_chars: usize,
    pub tombstones: usize,
    pub connected_edit_peers: usize,
    pub min_acked_seq: u64,
    pub barrier_clock: u64,
    pub last_barrier_clock: u64,
    pub ops_since_gc: u64,
    pub total_compactions: u64,
    pub total_tombstones_pruned: u64,
}

#[derive(Debug, Clone)]
pub struct DocPeer {
    pub conn_id: u64,
    pub client_id: u64,
    pub user_id: u64,
    pub name: String,
    pub color: String,
    pub mode: SyncMode,
    pub acked_seq: u64,
    pub awareness: Option<String>,
    pub tx: mpsc::UnboundedSender<Vec<u8>>,
}

pub struct DocRoom {
    pub doc_id: u64,
    pub doc: Doc,
    pub head_seq: u64,
    pub history_epoch: u64,
    pub last_snapshot_seq: u64,
    pub peers: HashMap<u64, DocPeer>,
    pub seq_to_clock: BTreeMap<u64, u64>,
    pub ops_since_gc: u64,
    pub total_compactions: u64,
    pub total_tombstones_pruned: u64,
    pub last_barrier_clock: u64,
}

impl DocRoom {
    /// Computes the safe minimum acknowledged version barrier (Lamport clock)
    /// across all connected Edit peers. If no Edit peers are connected, returns
    /// the document's current Lamport clock.
    pub fn compute_barrier(&self) -> (u64, u64, usize) {
        let edit_peers: Vec<&DocPeer> = self
            .peers
            .values()
            .filter(|p| p.mode == SyncMode::Edit)
            .collect();
        let edit_count = edit_peers.len();
        if edit_count == 0 {
            return (self.head_seq, self.doc.lamport(), 0);
        }
        let min_acked_seq = edit_peers.iter().map(|p| p.acked_seq).min().unwrap_or(0);
        if min_acked_seq == 0 {
            return (0, 0, edit_count);
        }
        let barrier_clock = if min_acked_seq >= self.head_seq {
            self.doc.lamport()
        } else {
            self.seq_to_clock
                .range(..=min_acked_seq)
                .next_back()
                .map(|(_, &clk)| clk)
                .unwrap_or(0)
        };
        (min_acked_seq, barrier_clock, edit_count)
    }

    pub fn gc_stats(&self) -> DocRoomGcStats {
        let ts = self.doc.tombstone_stats();
        let (min_acked_seq, barrier_clock, connected_edit_peers) = self.compute_barrier();
        DocRoomGcStats {
            doc_id: self.doc_id,
            head_seq: self.head_seq,
            lamport: self.doc.lamport(),
            live_chars: ts.live_chars,
            tombstones: ts.tombstones,
            connected_edit_peers,
            min_acked_seq,
            barrier_clock,
            last_barrier_clock: self.last_barrier_clock,
            ops_since_gc: self.ops_since_gc,
            total_compactions: self.total_compactions,
            total_tombstones_pruned: self.total_tombstones_pruned,
        }
    }
}

#[derive(Debug, Clone)]
pub struct JsonPeer {
    pub conn_id: u64,
    pub user_id: u64,
    pub name: String,
    pub tx: mpsc::UnboundedSender<String>,
}

#[derive(Debug, Default)]
pub struct BaseRoomState {
    pub head_seq: u64,
    pub events: Vec<(u64, Value)>,
    pub peers: HashMap<u64, JsonPeer>,
}

pub struct CollabHub {
    next_conn_id: AtomicU64,
    gc_tombstone_threshold: AtomicU64,
    total_compactions: AtomicU64,
    total_tombstones_pruned: AtomicU64,
    pub(crate) cluster_bus: Arc<ClusterBusBackend>,
    pub(crate) doc_rooms: RwLock<HashMap<u64, Arc<Mutex<DocRoom>>>>,
    /// Held while a document room is being loaded, because loading may write.
    pub(crate) doc_loading: Mutex<()>,
    sheet_rooms: RwLock<HashMap<u64, HashMap<u64, JsonPeer>>>,
    slides_rooms: RwLock<HashMap<u64, HashMap<u64, JsonPeer>>>,
    base_rooms: RwLock<HashMap<u64, Arc<Mutex<BaseRoomState>>>>,
}

impl Default for CollabHub {
    fn default() -> Self {
        Self::new()
    }
}

impl CollabHub {
    pub fn new() -> Self {
        let cfg = ClusterConfig::from_env();
        Self::new_with_cluster_bus(Arc::new(ClusterBusBackend::from_config(&cfg)))
    }

    pub fn new_with_cluster_bus(cluster_bus: Arc<ClusterBusBackend>) -> Self {
        let threshold = std::env::var("OPENLARK_GC_TOMBSTONE_THRESHOLD")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_GC_TOMBSTONE_THRESHOLD);
        Self {
            next_conn_id: AtomicU64::new(1),
            gc_tombstone_threshold: AtomicU64::new(threshold),
            total_compactions: AtomicU64::new(0),
            total_tombstones_pruned: AtomicU64::new(0),
            cluster_bus,
            doc_rooms: RwLock::new(HashMap::new()),
            doc_loading: Mutex::new(()),
            sheet_rooms: RwLock::new(HashMap::new()),
            slides_rooms: RwLock::new(HashMap::new()),
            base_rooms: RwLock::new(HashMap::new()),
        }
    }

    pub fn set_gc_tombstone_threshold(&self, threshold: u64) {
        self.gc_tombstone_threshold
            .store(threshold.max(1), Ordering::Relaxed);
    }

    pub fn gc_tombstone_threshold(&self) -> u64 {
        self.gc_tombstone_threshold.load(Ordering::Relaxed)
    }

    pub fn alloc_conn_id(&self) -> u64 {
        self.next_conn_id.fetch_add(1, Ordering::Relaxed)
    }

    pub async fn active_doc_room_count(&self) -> usize {
        self.doc_rooms.read().await.len()
    }

    pub async fn hub_metrics_snapshot(&self) -> HubMetricsSnapshot {
        HubMetricsSnapshot {
            active_doc_rooms: self.doc_rooms.read().await.len(),
            active_sheet_rooms: self.sheet_rooms.read().await.len(),
            active_slides_rooms: self.slides_rooms.read().await.len(),
            active_base_rooms: self.base_rooms.read().await.len(),
            total_compactions: self.total_compactions.load(Ordering::Relaxed),
            total_tombstones_pruned: self.total_tombstones_pruned.load(Ordering::Relaxed),
        }
    }

    /// Drops the attributes of deleted blocks and stores a fresh snapshot, if `force`
    /// is set or enough changed since the last run. Returns the reclaimed tombstones,
    /// which is always 0: an offline client may still refer to any deleted character,
    /// and removing one would strand that client's edits (`spec/protocol.md` §11).
    pub(crate) fn maybe_compact_locked_room(&self, room: &mut DocRoom, db: &Db, force: bool) -> usize {
        let threshold = self.gc_tombstone_threshold.load(Ordering::Relaxed);
        if room.ops_since_gc == 0 || (!force && room.ops_since_gc < threshold) {
            return 0;
        }
        let tombstones = room.doc.tombstone_stats().tombstones;
        if tombstones == 0 || (!force && (tombstones as u64) < threshold) {
            return 0;
        }
        let (_, barrier_clock, _) = room.compute_barrier();
        let pruned = room.doc.compact();
        if let Ok(state) = room.doc.encode_state() {
            if db.save_doc_snapshot(room.doc_id, room.head_seq, &state).is_ok() {
                room.last_snapshot_seq = room.head_seq;
            }
        }
        room.ops_since_gc = 0;
        room.total_compactions += 1;
        room.total_tombstones_pruned += pruned as u64;
        room.last_barrier_clock = barrier_clock;
        self.total_compactions.fetch_add(1, Ordering::Relaxed);
        self.total_tombstones_pruned
            .fetch_add(pruned as u64, Ordering::Relaxed);
        self.cluster_bus.publish(
            &format!("doc:{}", room.doc_id),
            json!({
                "event": "tombstone_gc",
                "docId": room.doc_id,
                "pruned": pruned,
                "barrierClock": barrier_clock,
                "headSeq": room.head_seq,
            }),
        );
        pruned
    }

    /// Compacts a single active doc room on demand (used by maintenance tick & tests).
    pub async fn compact_doc_room(&self, doc_id: u64, db: &Db, force: bool) -> Option<usize> {
        let room_arc = {
            let rooms = self.doc_rooms.read().await;
            rooms.get(&doc_id).cloned()
        }?;
        let mut room = room_arc.lock().await;
        Some(self.maybe_compact_locked_room(&mut room, db, force))
    }

    /// Sweeps all active doc rooms and compacts the ones with enough changes.
    pub async fn compact_all_rooms(&self, db: &Db, force: bool) -> (usize, usize) {
        let arcs: Vec<Arc<Mutex<DocRoom>>> = {
            let rooms = self.doc_rooms.read().await;
            rooms.values().cloned().collect()
        };
        let mut rooms_compacted = 0usize;
        let mut total_pruned = 0usize;
        for arc in arcs {
            let mut room = arc.lock().await;
            let runs = room.total_compactions;
            total_pruned += self.maybe_compact_locked_room(&mut room, db, force);
            rooms_compacted += usize::from(room.total_compactions > runs);
        }
        (rooms_compacted, total_pruned)
    }

    pub async fn doc_room_gc_stats(&self, doc_id: u64) -> Option<DocRoomGcStats> {
        let room_arc = {
            let rooms = self.doc_rooms.read().await;
            rooms.get(&doc_id).cloned()
        }?;
        let room = room_arc.lock().await;
        Some(room.gc_stats())
    }

    pub async fn all_doc_room_gc_stats(&self) -> Vec<DocRoomGcStats> {
        let arcs: Vec<Arc<Mutex<DocRoom>>> = {
            let rooms = self.doc_rooms.read().await;
            rooms.values().cloned().collect()
        };
        let mut out = Vec::with_capacity(arcs.len());
        for arc in arcs {
            let room = arc.lock().await;
            out.push(room.gc_stats());
        }
        out
    }

    /// Serves a binary CRDT WebSocket connection at `GET /api/sync`.
    #[allow(clippy::too_many_arguments)]
    pub async fn serve_doc_ws(
        &self,
        mut socket: WebSocket,
        user_id: u64,
        user_name: String,
        protocol_param: Option<String>,
        allow_anon_demo: bool,
        db: Db,
        store: Arc<RwLock<ServerStore>>,
        metrics: Arc<MetricsRegistry>,
    ) {
        metrics.ws_active_connections.fetch_add(1, Ordering::Relaxed);
        let conn_id = self.alloc_conn_id();
        let wants_v2 = matches!(protocol_param.as_deref(), Some("2") | Some("3"));
        let is_v3 = protocol_param.as_deref() == Some("3");

        // First frame MUST be ClientMessage::Hello
        let hello = match socket.recv().await {
            Some(Ok(Message::Binary(bytes))) => match decode_client_msg(&bytes) {
                Ok(m) => m,
                Err(e) => {
                    send_ws_err(&mut socket, "bad_hello", &e.to_string()).await;
                    metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                    return;
                }
            },
            _ => {
                send_ws_err(&mut socket, "bad_hello", "first frame must be binary HELLO").await;
                metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        };

        let ClientMessage::Hello {
            doc_id,
            client_id: req_client_id,
            last_seq,
            history_epoch: client_epoch,
        } = hello
        else {
            send_ws_err(&mut socket, "bad_hello", "expected HELLO").await;
            metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
            return;
        };

        let role = resolve_doc_sync_role(&db, &store, doc_id, user_id, allow_anon_demo).await;
        let mode = match role {
            Some(SyncMode::Edit) => SyncMode::Edit,
            Some(SyncMode::View) => SyncMode::View,
            None => {
                send_ws_err(&mut socket, "not_found", "document not found or forbidden").await;
                metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        };

        let room_arc = match self.get_or_load_doc_room(doc_id, &db, &store).await {
            Ok(r) => r,
            Err(e) => {
                send_ws_err(&mut socket, "internal", &e).await;
                metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        };

        let assigned_client_id = if mode == SyncMode::View || req_client_id == 0 {
            db.alloc_id().unwrap_or(conn_id + 20_000)
        } else {
            req_client_id
        };

        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let color = PEER_COLORS[(user_id as usize) % PEER_COLORS.len()].to_string();

        // Join room & send Welcome + Catch-up / Projection + Peer Awareness
        let (initial_frames, epoch) = {
            let mut room = room_arc.lock().await;
            let epoch = room.history_epoch;
            let v2 = wants_v2 || client_epoch.is_some();
            let effective_last_seq = if client_epoch.is_some_and(|ep| ep != room.history_epoch) {
                0
            } else {
                last_seq.min(room.head_seq)
            };

            let mut frames = Vec::new();
            match mode {
                SyncMode::View => {
                    let proj_state = match build_projection_state(&mut room.doc) {
                        Ok(s) => s,
                        Err(e) => {
                            send_ws_err(&mut socket, "projection_unavailable", &e).await;
                            metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                            return;
                        }
                    };
                    let welcome = ServerMessage::Welcome {
                        client_id: assigned_client_id,
                        head_seq: room.head_seq,
                        snapshot: if is_v3 {
                            Some(SnapshotPayload {
                                seq: room.head_seq,
                                state: proj_state.clone(),
                            })
                        } else {
                            None
                        },
                        history_epoch: Some(room.history_epoch),
                        mode: Some(SyncMode::View),
                    };
                    if let Ok(b) = encode_server_msg(&welcome) {
                        frames.push(b);
                    }
                    if !is_v3 {
                        if let Ok(b) = encode_server_msg(&ServerMessage::Projection {
                            head_seq: room.head_seq,
                            history_epoch: room.history_epoch,
                            state: proj_state,
                        }) {
                            frames.push(b);
                        }
                    }
                }
                SyncMode::Edit => {
                    let send_full_snapshot = is_v3 || effective_last_seq == 0;
                    let snapshot = if send_full_snapshot && (is_v3 || room.head_seq > 0) {
                        match room.doc.encode_state() {
                            Ok(state) => Some(SnapshotPayload {
                                seq: room.head_seq,
                                state,
                            }),
                            Err(e) => {
                                send_ws_err(&mut socket, "internal", &e.to_string()).await;
                                metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                                return;
                            }
                        }
                    } else {
                        None
                    };
                    let welcome = ServerMessage::Welcome {
                        client_id: assigned_client_id,
                        head_seq: room.head_seq,
                        snapshot: snapshot.clone(),
                        history_epoch: if v2 { Some(room.history_epoch) } else { None },
                        mode: if is_v3 { Some(SyncMode::Edit) } else { None },
                    };
                    if let Ok(b) = encode_server_msg(&welcome) {
                        frames.push(b);
                    }

                    // Send catch-up ops when client already had state at effective_last_seq < head_seq
                    if snapshot.is_none() && effective_last_seq < room.head_seq {
                        if let Ok(missed) = db.load_doc_ops_after(doc_id, effective_last_seq) {
                            if !missed.is_empty() {
                                let mut all_ops = Vec::new();
                                let first_seq = missed[0].seq;
                                for row in missed {
                                    if let Ok(decoded) = decode_ops(&row.op_bytes) {
                                        all_ops.extend(decoded);
                                    }
                                }
                                if !all_ops.is_empty() {
                                    if let Ok(batch) = encode_ops(&all_ops) {
                                        if let Ok(b) = encode_server_msg(&ServerMessage::SOps {
                                            first_seq,
                                            batch,
                                        }) {
                                            frames.push(b);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Send existing peers' awareness
            for other in room.peers.values() {
                if let Some(ref st) = other.awareness {
                    if let Ok(b) = encode_server_msg(&ServerMessage::SAware {
                        client_id: other.client_id,
                        state: st.clone(),
                    }) {
                        frames.push(b);
                    }
                }
            }

            let initial_acked_seq = if is_v3 || effective_last_seq == 0 {
                room.head_seq
            } else {
                effective_last_seq
            };
            room.peers.insert(
                conn_id,
                DocPeer {
                    conn_id,
                    client_id: assigned_client_id,
                    user_id,
                    name: user_name,
                    color,
                    mode,
                    acked_seq: initial_acked_seq,
                    awareness: None,
                    tx: tx.clone(),
                },
            );
            (frames, epoch)
        };

        let (mut sink, mut stream) = socket.split();
        for f in initial_frames {
            if sink.send(Message::Binary(f.into())).await.is_err() {
                cleanup_doc_peer(&room_arc, conn_id, assigned_client_id).await;
                metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
                return;
            }
        }

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        // An empty frame asks this connection to close.
                        Some(frame) if frame.is_empty() => break,
                        Some(frame) => {
                            if sink.send(Message::Binary(frame.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                inbound = stream.next() => {
                    match inbound {
                        Some(Ok(Message::Binary(bytes))) => {
                            let Ok(msg) = decode_client_msg(&bytes) else {
                                if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                    code: "bad_message".into(),
                                    message: "invalid binary client frame".into(),
                                }) {
                                    let _ = tx.send(err);
                                }
                                continue;
                            };
                            match msg {
                                ClientMessage::Ops { batch } => {
                                    if mode == SyncMode::View {
                                        if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                            code: "read_only".into(),
                                            message: "you can only view this document".into(),
                                        }) {
                                            let _ = sink.send(Message::Binary(err.into())).await;
                                        }
                                        break;
                                    }
                                    let ops = match decode_ops(&batch) {
                                        Ok(o) => o,
                                        Err(e) => {
                                            if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                                code: "bad_ops".into(),
                                                message: e.to_string(),
                                            }) {
                                                let _ = sink.send(Message::Binary(err.into())).await;
                                            }
                                            break;
                                        }
                                    };
                                    if ops.is_empty() {
                                        // Sync fence from SyncClient
                                        let head = room_arc.lock().await.head_seq;
                                        if let Ok(ack) = encode_server_msg(&ServerMessage::SAck {
                                            first_seq: head,
                                            count: 0,
                                        }) {
                                            let _ = tx.send(ack);
                                        }
                                        continue;
                                    }

                                    let mut room = room_arc.lock().await;
                                    if room.history_epoch != epoch {
                                        // Restored while this batch was on its way. The client was
                                        // told already; its operations belong to the old history.
                                        break;
                                    }
                                    let committed = self
                                        .commit_doc_ops(&mut room, &ops, user_id, Some(conn_id), &db, &store)
                                        .await;
                                    drop(room);
                                    match committed {
                                        Ok(Committed { first_seq, count, repaired }) => {
                                            if let Ok(ack) = encode_server_msg(&ServerMessage::SAck {
                                                first_seq,
                                                count,
                                            }) {
                                                let _ = tx.send(ack);
                                            }
                                            if repaired {
                                                let _ = tx.send(Vec::new());
                                            }
                                        }
                                        Err(e) => {
                                            // Nothing was kept. The client still has the batch and
                                            // resends it after reconnecting.
                                            if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                                code: e.code().into(),
                                                message: e.to_string(),
                                            }) {
                                                let _ = sink.send(Message::Binary(err.into())).await;
                                            }
                                            break;
                                        }
                                    }
                                }
                                ClientMessage::Ack { seq } => {
                                    let mut room = room_arc.lock().await;
                                    if let Some(peer) = room.peers.get_mut(&conn_id) {
                                        peer.acked_seq = peer.acked_seq.max(seq);
                                    }
                                }
                                ClientMessage::Aware { state } => {
                                    if state.len() > MAX_AWARENESS_BYTES {
                                        if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                            code: "too_large".into(),
                                            message: "awareness state too large".into(),
                                        }) {
                                            let _ = tx.send(err);
                                        }
                                        continue;
                                    }
                                    let mut room = room_arc.lock().await;
                                    if let Some(peer) = room.peers.get_mut(&conn_id) {
                                        peer.awareness = Some(state.clone());
                                    }
                                    if let Ok(saware) = encode_server_msg(&ServerMessage::SAware {
                                        client_id: assigned_client_id,
                                        state,
                                    }) {
                                        for peer in room.peers.values() {
                                            if peer.conn_id != conn_id {
                                                let _ = peer.tx.send(saware.clone());
                                            }
                                        }
                                    }
                                }
                                ClientMessage::Hello { .. } => {}
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = sink.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }

        cleanup_doc_peer(&room_arc, conn_id, assigned_client_id).await;
        metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);

        // Say goodbye and let the client finish. Dropping the socket while it is still
        // sending resets the connection, which can discard an error it hasn't read yet.
        let _ = tokio::time::timeout(CLOSE_GRACE, async {
            if sink.send(Message::Close(None)).await.is_ok() {
                while let Some(Ok(_)) = stream.next().await {}
            }
        })
        .await;
    }

    // -----------------------------------------------------------------------
    // Sheet WS Hub (`/api/sheets/{id}/ws`)
    // -----------------------------------------------------------------------

    pub async fn serve_sheet_ws(
        &self,
        socket: WebSocket,
        sheet_id: u64,
        user_id: u64,
        user_name: String,
        metrics: Arc<MetricsRegistry>,
    ) {
        let (peer, rx) = self.subscribe_sheet(sheet_id, user_id, user_name).await;
        self.serve_subscribed_sheet(socket, sheet_id, peer, rx, metrics).await;
    }

    pub(crate) async fn subscribe_sheet(
        &self,
        sheet_id: u64,
        user_id: u64,
        name: String,
    ) -> (JsonPeer, mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let peer = JsonPeer { conn_id: self.alloc_conn_id(), user_id, name, tx };
        let mut rooms = self.sheet_rooms.write().await;
        rooms.entry(sheet_id).or_default().insert(peer.conn_id, peer.clone());
        (peer, rx)
    }

    pub(crate) async fn leave_sheet(&self, sheet_id: u64, conn_id: u64) {
        let mut rooms = self.sheet_rooms.write().await;
        if let Some(room) = rooms.get_mut(&sheet_id) {
            room.remove(&conn_id);
            if room.is_empty() {
                rooms.remove(&sheet_id);
            }
        }
    }

    pub(crate) async fn serve_subscribed_sheet(
        &self,
        socket: WebSocket,
        sheet_id: u64,
        peer: JsonPeer,
        mut rx: mpsc::UnboundedReceiver<String>,
        metrics: Arc<MetricsRegistry>,
    ) {
        let JsonPeer { conn_id, user_id, name: user_name, tx } = peer;
        metrics.ws_active_connections.fetch_add(1, Ordering::Relaxed);
        let (mut sink, mut stream) = socket.split();
        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        Some(txt) => {
                            if sink.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                inbound = stream.next() => {
                    match inbound {
                        Some(Ok(Message::Text(txt))) => {
                            if let Ok(mut val) = serde_json::from_str::<Value>(&txt) {
                                let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
                                if msg_type == "cursor" {
                                    if let Some(obj) = val.as_object_mut() {
                                        obj.entry("userId").or_insert_with(|| json!(user_id));
                                        obj.entry("name").or_insert_with(|| json!(user_name));
                                    }
                                    let frame = val.to_string();
                                    let rooms = self.sheet_rooms.read().await;
                                    if let Some(room) = rooms.get(&sheet_id) {
                                        for peer in room.values() {
                                            if peer.conn_id != conn_id {
                                                let _ = peer.tx.send(frame.clone());
                                            }
                                        }
                                    }
                                } else if msg_type == "ping" {
                                    let _ = tx.send(json!({ "type": "pong" }).to_string());
                                }
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = sink.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }

        self.leave_sheet(sheet_id, conn_id).await;
        metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    pub async fn notify_sheet_cells(
        &self,
        doc_id: u64,
        workbook_revision: u64,
        actor_id: u64,
        worksheet_id: u64,
        cell_delta: &[CellDelta],
    ) {
        let payload_val = json!({
            "type": "revision",
            "workbookRevision": workbook_revision,
            "actorId": actor_id,
            "worksheetId": worksheet_id,
            "sheetId": worksheet_id,
            "cellDelta": cell_delta,
            "cells": cell_delta,
        });
        self.cluster_bus
            .publish(&format!("sheet:{doc_id}"), payload_val.clone());
        let rooms = self.sheet_rooms.read().await;
        let Some(room) = rooms.get(&doc_id) else {
            return;
        };
        let payload = payload_val.to_string();
        for peer in room.values() {
            let _ = peer.tx.send(payload.clone());
        }
    }

    // -----------------------------------------------------------------------
    // Slides WS Hub (`/api/slides/{id}/ws`)
    // -----------------------------------------------------------------------

    pub async fn serve_slides_ws(
        &self,
        socket: WebSocket,
        deck_id: u64,
        user_id: u64,
        user_name: String,
        metrics: Arc<MetricsRegistry>,
    ) {
        metrics.ws_active_connections.fetch_add(1, Ordering::Relaxed);
        let conn_id = self.alloc_conn_id();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();

        {
            let mut rooms = self.slides_rooms.write().await;
            let room = rooms.entry(deck_id).or_default();
            room.insert(
                conn_id,
                JsonPeer {
                    conn_id,
                    user_id,
                    name: user_name.clone(),
                    tx: tx.clone(),
                },
            );
        }

        let (mut sink, mut stream) = socket.split();
        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        Some(txt) => {
                            if sink.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                inbound = stream.next() => {
                    match inbound {
                        Some(Ok(Message::Text(txt))) => {
                            if let Ok(mut val) = serde_json::from_str::<Value>(&txt) {
                                let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
                                match msg_type {
                                    "cursor" => {
                                        if let Some(obj) = val.as_object_mut() {
                                            obj.entry("userId").or_insert_with(|| json!(user_id));
                                            obj.entry("name").or_insert_with(|| json!(user_name));
                                        }
                                        let frame = val.to_string();
                                        let rooms = self.slides_rooms.read().await;
                                        if let Some(room) = rooms.get(&deck_id) {
                                            for peer in room.values() {
                                                if peer.conn_id != conn_id {
                                                    let _ = peer.tx.send(frame.clone());
                                                }
                                            }
                                        }
                                    }
                                    "presenter_sync" | "presenter" => {
                                        let active = val
                                            .get("active")
                                            .or_else(|| val.get("presenting"))
                                            .and_then(Value::as_bool)
                                            .unwrap_or(true);
                                        let page_id = val
                                            .get("pageId")
                                            .or_else(|| val.get("slideIndex"))
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0);
                                        let anim_step = val
                                            .get("animStep")
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0)
                                            .min(200);
                                        let mut payload = json!({
                                            "type": "presenter_sync",
                                            "presenterId": user_id,
                                            "presenterName": user_name,
                                            "active": active,
                                            "pageId": page_id,
                                            "animStep": anim_step,
                                        });
                                        if let (Some(lx), Some(ly)) = (
                                            val.get("laserX").and_then(Value::as_f64),
                                            val.get("laserY").and_then(Value::as_f64),
                                        ) {
                                            if lx.is_finite() && ly.is_finite() {
                                                payload["laserX"] = json!(lx.clamp(0.0, 1.0));
                                                payload["laserY"] = json!(ly.clamp(0.0, 1.0));
                                            }
                                        }
                                        let frame = payload.to_string();
                                        let rooms = self.slides_rooms.read().await;
                                        if let Some(room) = rooms.get(&deck_id) {
                                            for peer in room.values() {
                                                if peer.conn_id != conn_id {
                                                    let _ = peer.tx.send(frame.clone());
                                                }
                                            }
                                        }
                                    }
                                    "ping" => {
                                        let _ = tx.send(json!({ "type": "pong" }).to_string());
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = sink.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }

        {
            let mut rooms = self.slides_rooms.write().await;
            if let Some(room) = rooms.get_mut(&deck_id) {
                room.remove(&conn_id);
                if room.is_empty() {
                    rooms.remove(&deck_id);
                }
            }
        }
        metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    pub async fn notify_slides_revision(&self, deck_id: u64, seq: u64, actor_id: u64) {
        let payload_val = json!({
            "type": "revision",
            "seq": seq,
            "revision": seq,
            "actorId": actor_id,
        });
        self.cluster_bus
            .publish(&format!("slides:{deck_id}"), payload_val.clone());
        let rooms = self.slides_rooms.read().await;
        let Some(room) = rooms.get(&deck_id) else {
            return;
        };
        let payload = payload_val.to_string();
        for peer in room.values() {
            let _ = peer.tx.send(payload.clone());
        }
    }

    // -----------------------------------------------------------------------
    // Base WS Hub (`/api/bases/{id}/sync`)
    // -----------------------------------------------------------------------

    async fn get_or_create_base_room(&self, base_id: u64) -> Arc<Mutex<BaseRoomState>> {
        {
            let rooms = self.base_rooms.read().await;
            if let Some(r) = rooms.get(&base_id) {
                return Arc::clone(r);
            }
        }
        let mut rooms = self.base_rooms.write().await;
        Arc::clone(
            rooms
                .entry(base_id)
                .or_insert_with(|| Arc::new(Mutex::new(BaseRoomState::default()))),
        )
    }

    pub async fn serve_base_ws(
        &self,
        socket: WebSocket,
        base_id: u64,
        user_id: u64,
        user_name: String,
        metrics: Arc<MetricsRegistry>,
    ) {
        metrics.ws_active_connections.fetch_add(1, Ordering::Relaxed);
        let conn_id = self.alloc_conn_id();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let room_arc = self.get_or_create_base_room(base_id).await;

        let hello_msg = {
            let mut room = room_arc.lock().await;
            room.peers.insert(
                conn_id,
                JsonPeer {
                    conn_id,
                    user_id,
                    name: user_name,
                    tx: tx.clone(),
                },
            );
            json!({ "t": "hello", "head": room.head_seq }).to_string()
        };

        let (mut sink, mut stream) = socket.split();
        if sink.send(Message::Text(hello_msg.into())).await.is_err() {
            let mut room = room_arc.lock().await;
            room.peers.remove(&conn_id);
            metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
            return;
        }

        loop {
            tokio::select! {
                outbound = rx.recv() => {
                    match outbound {
                        Some(txt) => {
                            if sink.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                inbound = stream.next() => {
                    match inbound {
                        Some(Ok(Message::Text(txt))) => {
                            if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                                let t = val.get("t").and_then(Value::as_str).unwrap_or("");
                                if t == "hello" {
                                    let last_seq = val.get("lastSeq").and_then(Value::as_u64).unwrap_or(0);
                                    let room = room_arc.lock().await;
                                    let missed: Vec<Value> = room
                                        .events
                                        .iter()
                                        .filter(|(seq, _)| *seq > last_seq)
                                        .map(|(_, ev)| ev.clone())
                                        .collect();
                                    if !missed.is_empty() {
                                        let replay = json!({
                                            "t": "events",
                                            "events": missed,
                                            "tableId": base_id,
                                        })
                                        .to_string();
                                        let _ = tx.send(replay);
                                    }
                                }
                            }
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = sink.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                        _ => {}
                    }
                }
            }
        }

        {
            let mut room = room_arc.lock().await;
            room.peers.remove(&conn_id);
        }
        metrics.ws_active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    pub async fn notify_base_changed(&self, base_id: u64, table_id: Option<u64>) {
        let room_arc = self.get_or_create_base_room(base_id).await;
        let mut room = room_arc.lock().await;
        room.head_seq += 1;
        let seq = room.head_seq;
        let ev = json!({
            "seq": seq,
            "body": { "kind": "reload" }
        });
        room.events.push((seq, ev.clone()));
        if room.events.len() > 1000 {
            let excess = room.events.len() - 1000;
            room.events.drain(..excess);
        }
        let payload_val = json!({
            "t": "events",
            "events": [ev],
            "tableId": table_id.unwrap_or(base_id),
        });
        self.cluster_bus
            .publish(&format!("base:{base_id}"), payload_val.clone());
        let payload = payload_val.to_string();
        for peer in room.peers.values() {
            let _ = peer.tx.send(payload.clone());
        }
    }
}

async fn cleanup_doc_peer(room_arc: &Arc<Mutex<DocRoom>>, conn_id: u64, client_id: u64) {
    let mut room = room_arc.lock().await;
    let removed = room.peers.remove(&conn_id);
    if removed.is_some() {
        if let Ok(saware) = encode_server_msg(&ServerMessage::SAware {
            client_id,
            state: "{}".to_string(),
        }) {
            for peer in room.peers.values() {
                let _ = peer.tx.send(saware.clone());
            }
        }
    }
}

async fn send_ws_err(socket: &mut WebSocket, code: &str, message: &str) {
    if let Ok(bytes) = encode_server_msg(&ServerMessage::Error {
        code: code.to_string(),
        message: message.to_string(),
    }) {
        let _ = socket.send(Message::Binary(bytes.into())).await;
    }
}

pub(crate) fn build_projection_state(doc: &mut Doc) -> Result<Vec<u8>, String> {
    let view = read_only_projection_view(doc).map_err(|e| e.to_string())?;
    let mut proj = read_only_projection(doc, &view).map_err(|e| e.to_string())?;
    proj.encode_state().map_err(|e| e.to_string())
}

/// Builds a fresh replica whose content is `markdown`.
pub fn markdown_to_doc_and_ops(markdown: &str, client_id: u64) -> Result<(Doc, Vec<Op>), String> {
    let mut doc = Doc::new(client_id).map_err(|e| e.to_string())?;
    let ops = apply_markdown_edit(&mut doc, None, markdown).map_err(|e| e.to_string())?;
    Ok((doc, ops))
}

async fn resolve_doc_sync_role(
    db: &Db,
    store: &Arc<RwLock<ServerStore>>,
    doc_id: u64,
    user_id: u64,
    allow_anon_demo: bool,
) -> Option<SyncMode> {
    let (doc_exists, user_email, is_ws_owner) = {
        let guard = store.read().await;
        let doc = guard.snapshot.docs.iter().find(|d| d.id == doc_id && !d.trashed && d.kind == "doc")?;
        let ws_owner = guard
            .snapshot
            .workspaces
            .iter()
            .any(|w| w.id == doc.workspace_id && w.owner_id == user_id);
        let email = if user_id == guard.snapshot.user.id {
            guard.snapshot.user.email.clone()
        } else {
            db.user_by_id(user_id)
                .ok()
                .flatten()
                .map(|u| u.user.email)
                .unwrap_or_default()
        };
        (true, email, ws_owner)
    };
    if !doc_exists {
        return None;
    }

    if let Ok(shares) = db.get_doc_shares(doc_id) {
        if let Some(entry) = shares.iter().find(|s| {
            (s.subject_type == "user" && s.subject_id == user_id)
                || (!user_email.is_empty() && s.email.eq_ignore_ascii_case(&user_email))
        }) {
            return match entry.role.to_ascii_lowercase().as_str() {
                "view" | "viewer" | "read" | "comment" => Some(SyncMode::View),
                "edit" | "editor" | "admin" | "owner" | "write" => Some(SyncMode::Edit),
                _ => None,
            };
        }
    }

    if is_ws_owner || allow_anon_demo {
        return Some(SyncMode::Edit);
    }

    // Check if user is a member of the doc's workspace
    if let Ok(workspaces) = db.user_workspaces(user_id) {
        if !workspaces.is_empty() {
            return Some(SyncMode::Edit);
        }
    }

    None
}
