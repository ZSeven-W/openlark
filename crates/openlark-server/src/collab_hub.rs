use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    decode_client_msg, decode_ops, encode_ops, encode_server_msg, read_only_projection,
    read_only_projection_view, ClientMessage, Doc, Op, ServerMessage, SnapshotPayload, SyncMode,
    ROOT,
};
use openlark_core::model::CellDelta;
use openlark_ooxml::markdown::{parse_markdown, to_markdown, MdBlock, MdSpan};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex, RwLock};

use crate::db::Db;
use crate::security::MetricsRegistry;
use crate::state::ServerStore;
use crate::storage::{ClusterBusBackend, ClusterConfig};

const SNAPSHOT_INTERVAL_OPS: u64 = 200;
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
    cluster_bus: Arc<ClusterBusBackend>,
    doc_rooms: RwLock<HashMap<u64, Arc<Mutex<DocRoom>>>>,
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

    /// Runs `compact_at_barrier` on a locked `DocRoom` if `force` is true or
    /// tombstone count >= configured threshold, persisting the compacted snapshot.
    fn maybe_compact_locked_room(&self, room: &mut DocRoom, db: &Db, force: bool) -> usize {
        let stats = room.doc.tombstone_stats();
        let threshold = self.gc_tombstone_threshold.load(Ordering::Relaxed) as usize;
        if !force && stats.tombstones < threshold {
            return 0;
        }
        if stats.tombstones == 0 {
            return 0;
        }
        let (_min_acked_seq, barrier_clock, _peers) = room.compute_barrier();
        if barrier_clock == 0 {
            return 0;
        }
        let pruned = room.doc.compact_at_barrier(barrier_clock);
        if pruned > 0 {
            if let Ok(state_bytes) = room.doc.encode_state() {
                if db
                    .save_doc_snapshot(room.doc_id, room.head_seq, &state_bytes)
                    .is_ok()
                {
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
        }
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

    /// Sweeps all active doc rooms for safe `compact_at_barrier` tombstone GC.
    pub async fn compact_all_rooms(&self, db: &Db, force: bool) -> (usize, usize) {
        let arcs: Vec<Arc<Mutex<DocRoom>>> = {
            let rooms = self.doc_rooms.read().await;
            rooms.values().cloned().collect()
        };
        let mut rooms_compacted = 0usize;
        let mut total_pruned = 0usize;
        for arc in arcs {
            let mut room = arc.lock().await;
            let pruned = self.maybe_compact_locked_room(&mut room, db, force);
            if pruned > 0 {
                rooms_compacted += 1;
                total_pruned += pruned;
            }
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

    async fn get_or_load_doc_room(
        &self,
        doc_id: u64,
        db: &Db,
        store: &Arc<RwLock<ServerStore>>,
    ) -> Result<Arc<Mutex<DocRoom>>, String> {
        {
            let rooms = self.doc_rooms.read().await;
            if let Some(r) = rooms.get(&doc_id) {
                return Ok(Arc::clone(r));
            }
        }

        // Load or hydrate outside global map lock, then insert atomically
        let (mut head_seq, mut history_epoch) = db.get_doc_head(doc_id)?;
        if history_epoch == 0 {
            history_epoch = 1;
        }
        let snap = db.load_latest_doc_snapshot(doc_id)?;
        let (mut doc, snap_seq) = match snap {
            Some((s_seq, bytes)) => {
                let d = Doc::decode_state(&bytes).map_err(|e| e.to_string())?;
                (d, s_seq)
            }
            None => (Doc::new_server(), 0),
        };
        let trailing_ops = db.load_doc_ops_after(doc_id, snap_seq)?;
        for stored in &trailing_ops {
            let ops = decode_ops(&stored.op_bytes).map_err(|e| e.to_string())?;
            for op in ops {
                doc.apply(op).map_err(|e| e.to_string())?;
            }
            head_seq = head_seq.max(stored.seq);
        }

        // If doc has never been materialized into CRDT ops yet, hydrate from doc_contents markdown
        if head_seq == 0 && snap_seq == 0 && trailing_ops.is_empty() {
            let md = {
                let g = store.read().await;
                g.snapshot
                    .doc_contents
                    .iter()
                    .find(|c| c.doc_id == doc_id)
                    .map(|c| c.markdown.clone())
                    .unwrap_or_default()
            };
            if !md.trim().is_empty() {
                let (hydrated, ops) = markdown_to_doc_and_ops(&md, 1)?;
                if !ops.is_empty() {
                    let encoded: Vec<Vec<u8>> = ops
                        .iter()
                        .map(|op| encode_ops(std::slice::from_ref(op)).map_err(|e| e.to_string()))
                        .collect::<Result<_, _>>()?;
                    head_seq = db.append_doc_ops(doc_id, 1, 1, &encoded, history_epoch)?;
                    doc = hydrated;
                }
            } else {
                db.set_doc_head(doc_id, 0, history_epoch)?;
            }
        }

        let mut rooms = self.doc_rooms.write().await;
        if let Some(existing) = rooms.get(&doc_id) {
            return Ok(Arc::clone(existing));
        }
        let initial_lamport = doc.lamport();
        let mut seq_to_clock = BTreeMap::new();
        if head_seq > 0 {
            seq_to_clock.insert(head_seq, initial_lamport);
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
        rooms.insert(doc_id, Arc::clone(&room));
        Ok(room)
    }

    pub async fn sync_doc_from_markdown(&self, doc_id: u64, markdown: &str, db: &Db) -> Result<(), String> {
        let (_, epoch) = db.get_doc_head(doc_id)?;
        let (mut new_doc, _ops) = markdown_to_doc_and_ops(markdown, 1)?;
        let state_bytes = new_doc.encode_state().map_err(|e| e.to_string())?;
        let new_seq = 1u64;
        let new_epoch = epoch.max(1) + 1;
        db.reset_doc_history_with_snapshot(doc_id, new_seq, new_epoch, &state_bytes)?;

        let rooms = self.doc_rooms.read().await;
        if let Some(room_arc) = rooms.get(&doc_id) {
            let mut room = room_arc.lock().await;
            room.doc = new_doc;
            room.head_seq = new_seq;
            room.history_epoch = new_epoch;
            room.last_snapshot_seq = new_seq;
        }
        Ok(())
    }

    /// Called when restoring a version: bumps `history_epoch`, updates SQLite & active room,
    /// and notifies connected clients so stale replicas cleanly detect epoch change.
    pub async fn restore_doc_epoch(
        &self,
        doc_id: u64,
        markdown: &str,
        snapshot_bytes: Option<&[u8]>,
        db: &Db,
    ) -> Result<(u64, u64), String> {
        let (cur_seq, cur_epoch) = db.get_doc_head(doc_id)?;
        let new_epoch = cur_epoch.max(1) + 1;
        let (mut new_doc, state_bytes) = if let Some(bytes) = snapshot_bytes {
            let mut d = Doc::decode_state(bytes).map_err(|e| e.to_string())?;
            let encoded = d.encode_state().map_err(|e| e.to_string())?;
            (d, encoded)
        } else {
            let (mut d, _) = markdown_to_doc_and_ops(markdown, 1)?;
            let encoded = d.encode_state().map_err(|e| e.to_string())?;
            (d, encoded)
        };
        let new_seq = cur_seq.max(1);
        let _ = new_doc.view();
        db.reset_doc_history_with_snapshot(doc_id, new_seq, new_epoch, &state_bytes)?;

        let rooms = self.doc_rooms.read().await;
        if let Some(room_arc) = rooms.get(&doc_id) {
            let mut room = room_arc.lock().await;
            room.doc = new_doc;
            room.head_seq = new_seq;
            room.history_epoch = new_epoch;
            room.last_snapshot_seq = new_seq;
            if let Ok(err_frame) = encode_server_msg(&ServerMessage::Error {
                code: "history_changed".into(),
                message: "document restored to a saved version".into(),
            }) {
                for peer in room.peers.values() {
                    let _ = peer.tx.send(err_frame.clone());
                }
            }
        }
        Ok((new_seq, new_epoch))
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
        let initial_frames = {
            let mut room = room_arc.lock().await;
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
            frames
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
                                    let first_seq = room.head_seq + 1;
                                    let count = ops.len() as u64;
                                    let mut encoded_each = Vec::with_capacity(ops.len());
                                    let mut apply_err = None;
                                    for op in &ops {
                                        match encode_ops(std::slice::from_ref(op)) {
                                            Ok(b) => encoded_each.push(b),
                                            Err(e) => {
                                                apply_err = Some(e.to_string());
                                                break;
                                            }
                                        }
                                        if let Err(e) = room.doc.apply(op.clone()) {
                                            apply_err = Some(e.to_string());
                                            break;
                                        }
                                    }
                                    if let Some(e) = apply_err {
                                        if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                            code: "apply_failed".into(),
                                            message: e,
                                        }) {
                                            let _ = tx.send(err);
                                        }
                                        continue;
                                    }

                                    let new_head = match db.append_doc_ops(
                                        doc_id,
                                        user_id,
                                        first_seq,
                                        &encoded_each,
                                        room.history_epoch,
                                    ) {
                                        Ok(h) => h,
                                        Err(e) => {
                                            if let Ok(err) = encode_server_msg(&ServerMessage::Error {
                                                code: "persist_failed".into(),
                                                message: e,
                                            }) {
                                                let _ = tx.send(err);
                                            }
                                            continue;
                                        }
                                    };
                                    room.head_seq = new_head;
                                    let current_lamport = room.doc.lamport();
                                    room.seq_to_clock.insert(new_head, current_lamport);
                                    if room.seq_to_clock.len() > 2048 {
                                        if let Some(&oldest_key) = room.seq_to_clock.keys().next() {
                                            room.seq_to_clock.remove(&oldest_key);
                                        }
                                    }
                                    room.ops_since_gc += count;
                                    if let Some(peer) = room.peers.get_mut(&conn_id) {
                                        peer.acked_seq = peer.acked_seq.max(new_head);
                                    }

                                    // Automatic server-side compact_at_barrier tombstone GC
                                    let _pruned = self.maybe_compact_locked_room(&mut room, &db, false);

                                    if new_head.saturating_sub(room.last_snapshot_seq) >= SNAPSHOT_INTERVAL_OPS {
                                        if let Ok(state_bytes) = room.doc.encode_state() {
                                            if db.save_doc_snapshot(doc_id, new_head, &state_bytes).is_ok() {
                                                room.last_snapshot_seq = new_head;
                                            }
                                        }
                                    }

                                    // Publish cross-node cluster bus notification
                                    self.cluster_bus.publish(
                                        &format!("doc:{doc_id}"),
                                        json!({
                                            "event": "doc_ops",
                                            "docId": doc_id,
                                            "firstSeq": first_seq,
                                            "headSeq": new_head,
                                            "count": count,
                                            "actorId": user_id,
                                        }),
                                    );

                                    // Materialize markdown projection into doc_contents
                                    let md = doc_to_markdown(&mut room.doc);
                                    let has_viewers = room.peers.values().any(|p| p.mode == SyncMode::View);
                                    let proj_frame = if has_viewers {
                                        build_projection_state(&mut room.doc).ok().and_then(|state| {
                                            encode_server_msg(&ServerMessage::Projection {
                                                head_seq: new_head,
                                                history_epoch: room.history_epoch,
                                                state,
                                            })
                                            .ok()
                                        })
                                    } else {
                                        None
                                    };

                                    // Send SAck ONLY to sender
                                    if let Ok(ack) = encode_server_msg(&ServerMessage::SAck {
                                        first_seq,
                                        count,
                                    }) {
                                        let _ = tx.send(ack);
                                    }

                                    // Broadcast SOps ONLY to OTHER Edit peers (no echo!)
                                    if let Ok(sops) = encode_server_msg(&ServerMessage::SOps {
                                        first_seq,
                                        batch,
                                    }) {
                                        for peer in room.peers.values() {
                                            if peer.conn_id == conn_id {
                                                continue;
                                            }
                                            if peer.mode == SyncMode::Edit {
                                                let _ = peer.tx.send(sops.clone());
                                            } else if let Some(ref pf) = proj_frame {
                                                let _ = peer.tx.send(pf.clone());
                                            }
                                        }
                                    }
                                    drop(room);

                                    // Update ServerStore & SQLite doc_contents asynchronously
                                    update_materialized_markdown(doc_id, md, &db, &store).await;
                                }
                                ClientMessage::Ack { seq } => {
                                    let mut room = room_arc.lock().await;
                                    if let Some(peer) = room.peers.get_mut(&conn_id) {
                                        peer.acked_seq = peer.acked_seq.max(seq);
                                    }
                                    let _pruned = self.maybe_compact_locked_room(&mut room, &db, false);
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
        metrics.ws_active_connections.fetch_add(1, Ordering::Relaxed);
        let conn_id = self.alloc_conn_id();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();

        {
            let mut rooms = self.sheet_rooms.write().await;
            let room = rooms.entry(sheet_id).or_default();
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

        {
            let mut rooms = self.sheet_rooms.write().await;
            if let Some(room) = rooms.get_mut(&sheet_id) {
                room.remove(&conn_id);
                if room.is_empty() {
                    rooms.remove(&sheet_id);
                }
            }
        }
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

fn build_projection_state(doc: &mut Doc) -> Result<Vec<u8>, String> {
    let view = read_only_projection_view(doc).map_err(|e| e.to_string())?;
    let mut proj = read_only_projection(doc, &view).map_err(|e| e.to_string())?;
    proj.encode_state().map_err(|e| e.to_string())
}

pub fn doc_to_markdown(doc: &mut Doc) -> String {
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

pub fn markdown_to_doc_and_ops(markdown: &str, client_id: u64) -> Result<(Doc, Vec<Op>), String> {
    let mut doc = Doc::new(client_id).map_err(|e| e.to_string())?;
    let mut ops = Vec::new();
    let blocks = parse_markdown(markdown);
    for blk in blocks {
        let op = doc
            .create_block(&blk.kind, ROOT, usize::MAX)
            .map_err(|e| e.to_string())?;
        let Op::BCreate { id: block_id, .. } = op else {
            continue;
        };
        ops.push(op);
        for (k, v) in &blk.props {
            let prop_op = doc.set_prop(block_id, k, v).map_err(|e| e.to_string())?;
            ops.push(prop_op);
        }
        let text = if !blk.spans.is_empty() {
            blk.spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
        } else {
            blk.text.clone()
        };
        if !text.is_empty() {
            if let Some(ins_op) = doc
                .insert_text(block_id, 0, &text)
                .map_err(|e| e.to_string())?
            {
                ops.push(ins_op);
            }
        }
    }
    Ok((doc, ops))
}

async fn update_materialized_markdown(
    doc_id: u64,
    markdown: String,
    db: &Db,
    store: &Arc<RwLock<ServerStore>>,
) {
    let snapshot_clone = {
        let mut guard = store.write().await;
        if let Some(dc) = guard
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            dc.markdown = markdown;
            dc.revision += 1;
        }
        guard.snapshot.clone()
    };
    let _ = db.persist_full_snapshot_internal(&snapshot_clone, None);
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
