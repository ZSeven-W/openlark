//! Golden cross-language test vectors (`spec/vectors/{encoding,messages,state,scenarios,restore}.json`)
//! plus end-to-end integration tests for `SyncClient`, `Tx`, `UndoManager`, `CollabTable`,
//! `read_only_projection`, and `restore_from_snapshot`.

use std::path::PathBuf;

use openlark_collab::{
    decode_client_msg, decode_ops, decode_server_msg, decode_table_ops, encode_client_msg,
    encode_ops, encode_server_msg, encode_table_ops, from_hex, restore_from_snapshot, to_hex,
    ClientMessage, CollabTable, Doc, DocView, ExportUndoOptions, OfflineHydrateOptions, Op, OpId,
    ServerMessage, SnapshotPayload, SyncClient, SyncClientOptions, SyncEvent, SyncMode,
    SyncStatus, TableAxis, TableIdAllocator, TableOp, Tx, UndoManager, ROOT,
};
use serde::Deserialize;
use serde_json::{json, Value};

fn vector_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("spec")
        .join("vectors")
        .join(name)
}

fn load_json<T: for<'de> Deserialize<'de>>(name: &str) -> T {
    let path = vector_path(name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()))
}

fn decode_base64(input: &str) -> Vec<u8> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    assert_eq!(clean.len() % 4, 0, "invalid base64 length");
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0]).expect("invalid base64 char");
        let b = val(chunk[1]).expect("invalid base64 char");
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).expect("invalid base64 char");
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).expect("invalid base64 char");
                out.push((c << 6) | d);
            }
        }
    }
    out
}

fn lcg_shuffle<T>(slice: &mut [T], mut seed: u64) {
    for i in (1..slice.len()).rev() {
        seed = seed.wrapping_mul(48271) % 2_147_483_647;
        let j = (seed as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/* ------------------------------------------------------------------ 1. encoding.json */

#[derive(Deserialize)]
struct EncVector {
    name: String,
    ops: Vec<Op>,
    hex: String,
}

#[test]
fn vector_encoding_bit_exact() {
    let vectors: Vec<EncVector> = load_json("encoding.json");
    assert!(!vectors.is_empty());
    for v in vectors {
        let encoded = encode_ops(&v.ops)
            .unwrap_or_else(|e| panic!("encode_ops failed for {}: {e}", v.name));
        assert_eq!(
            to_hex(&encoded),
            v.hex,
            "encoded hex mismatch for {}",
            v.name
        );

        let raw = from_hex(&v.hex).unwrap();
        let decoded = decode_ops(&raw)
            .unwrap_or_else(|e| panic!("decode_ops failed for {}: {e}", v.name));
        assert_eq!(decoded, v.ops, "decoded ops mismatch for {}", v.name);

        let re_encoded = encode_ops(&decoded).unwrap();
        assert_eq!(re_encoded, raw, "re-encode mismatch for {}", v.name);
    }
}

/* ------------------------------------------------------------------ 2. messages.json */

#[derive(Deserialize)]
struct MsgVector {
    dir: String,
    msg: Value,
    hex: String,
}

#[test]
fn vector_messages_bit_exact() {
    let vectors: Vec<MsgVector> = load_json("messages.json");
    assert!(!vectors.is_empty());
    for (idx, v) in vectors.iter().enumerate() {
        let raw = from_hex(&v.hex).unwrap();
        match v.dir.as_str() {
            "c2s" => {
                let msg_type = v.msg["type"].as_str().unwrap();
                let expected = match msg_type {
                    "hello" => ClientMessage::Hello {
                        doc_id: v.msg["docId"].as_u64().unwrap(),
                        client_id: v.msg["clientId"].as_u64().unwrap(),
                        last_seq: v.msg["lastSeq"].as_u64().unwrap(),
                        history_epoch: v.msg.get("historyEpoch").and_then(Value::as_u64),
                    },
                    "ops" => ClientMessage::Ops {
                        batch: from_hex(v.msg["batchHex"].as_str().unwrap()).unwrap(),
                    },
                    "ack" => ClientMessage::Ack {
                        seq: v.msg["seq"].as_u64().unwrap(),
                    },
                    "aware" => ClientMessage::Aware {
                        state: v.msg["state"].as_str().unwrap().to_owned(),
                    },
                    other => panic!("unknown c2s type {other}"),
                };
                let encoded = encode_client_msg(&expected).unwrap();
                assert_eq!(
                    to_hex(&encoded),
                    v.hex,
                    "c2s encode mismatch at index {idx} ({msg_type})"
                );
                let decoded = decode_client_msg(&raw).unwrap();
                assert_eq!(decoded, expected, "c2s decode mismatch at index {idx}");
            }
            "s2c" => {
                let msg_type = v.msg["type"].as_str().unwrap();
                let expected = match msg_type {
                    "welcome" => {
                        let snapshot = v.msg.get("stateHex").and_then(Value::as_str).map(|hex| {
                            SnapshotPayload {
                                seq: v.msg["snapSeq"].as_u64().unwrap(),
                                state: from_hex(hex).unwrap(),
                            }
                        });
                        let mode = v.msg.get("mode").and_then(Value::as_str).map(|m| match m {
                            "view" => SyncMode::View,
                            "edit" => SyncMode::Edit,
                            other => panic!("unknown mode {other}"),
                        });
                        ServerMessage::Welcome {
                            client_id: v.msg["clientId"].as_u64().unwrap(),
                            head_seq: v.msg["headSeq"].as_u64().unwrap(),
                            snapshot,
                            history_epoch: v.msg.get("historyEpoch").and_then(Value::as_u64),
                            mode,
                        }
                    }
                    "projection" => ServerMessage::Projection {
                        head_seq: v.msg["headSeq"].as_u64().unwrap(),
                        history_epoch: v.msg["historyEpoch"].as_u64().unwrap(),
                        state: from_hex(v.msg["stateHex"].as_str().unwrap()).unwrap(),
                    },
                    "ops" => ServerMessage::SOps {
                        first_seq: v.msg["firstSeq"].as_u64().unwrap(),
                        batch: from_hex(v.msg["batchHex"].as_str().unwrap()).unwrap(),
                    },
                    "ack" => ServerMessage::SAck {
                        first_seq: v.msg["firstSeq"].as_u64().unwrap(),
                        count: v.msg["count"].as_u64().unwrap(),
                    },
                    "aware" => ServerMessage::SAware {
                        client_id: v.msg["clientId"].as_u64().unwrap(),
                        state: v.msg["state"].as_str().unwrap().to_owned(),
                    },
                    "error" => ServerMessage::Error {
                        code: v.msg["code"].as_str().unwrap().to_owned(),
                        message: v.msg["message"].as_str().unwrap().to_owned(),
                    },
                    other => panic!("unknown s2c type {other}"),
                };
                let encoded = encode_server_msg(&expected).unwrap();
                assert_eq!(
                    to_hex(&encoded),
                    v.hex,
                    "s2c encode mismatch at index {idx} ({msg_type})"
                );
                let decoded = decode_server_msg(&raw).unwrap();
                assert_eq!(decoded, expected, "s2c decode mismatch at index {idx}");
            }
            other => panic!("unknown dir {other}"),
        }
    }
}

/* ------------------------------------------------------------------ 3 & 4. scenarios.json & state.json */

#[derive(Deserialize)]
struct ScenarioVector {
    name: String,
    ops: Vec<Op>,
    expected: DocView,
}

#[derive(Deserialize)]
struct StateVector {
    name: String,
    hex: String,
}

#[test]
fn vector_scenarios_and_state_bit_exact() {
    let scenarios: Vec<ScenarioVector> = load_json("scenarios.json");
    let states: Vec<StateVector> = load_json("state.json");
    assert!(!scenarios.is_empty());
    assert_eq!(scenarios.len(), states.len());

    for (s, st) in scenarios.iter().zip(states.iter()) {
        assert_eq!(s.name, st.name);

        // 1) Forward replay + state binary equality
        let mut doc = Doc::new(1).unwrap();
        for op in &s.ops {
            doc.apply(op.clone()).unwrap();
        }
        assert_eq!(doc.pending_count(), 0, "pending ops in {}", s.name);
        assert_eq!(doc.view(), s.expected, "view mismatch in {}", s.name);

        let encoded_state = doc.encode_state().unwrap();
        assert_eq!(
            to_hex(&encoded_state),
            st.hex,
            "state hex mismatch in {}",
            s.name
        );

        // 2) Decode state + verify view + deterministic re-encode
        let raw_state = from_hex(&st.hex).unwrap();
        let mut from_state = Doc::from_state(99, &raw_state).unwrap();
        assert_eq!(
            from_state.view(),
            s.expected,
            "decoded state view mismatch in {}",
            s.name
        );
        assert_eq!(
            from_state.encode_state().unwrap(),
            raw_state,
            "state re-encode mismatch in {}",
            s.name
        );

        // 3) Out-of-order + duplicate replay convergence
        for perm in 1..=10u64 {
            let mut ops = s.ops.clone();
            lcg_shuffle(&mut ops, perm * 131 + s.ops.len() as u64);
            let dup_count = ops.len() / 5;
            let dups: Vec<Op> = ops[..dup_count].to_vec();
            ops.extend(dups);

            let mut replica = Doc::new(77).unwrap();
            for op in ops {
                replica.apply(op).unwrap();
            }
            assert_eq!(replica.pending_count(), 0, "perm {perm} pending in {}", s.name);
            assert_eq!(replica.view(), s.expected, "perm {perm} view in {}", s.name);
        }
    }
}

/* ------------------------------------------------------------------ 5. restore.json */

#[derive(Deserialize)]
struct RestoreVector {
    state: String,
    ops: Vec<Op>,
    expected: DocView,
}

#[test]
fn vector_restore_replays_and_preserves_anchors() {
    let fixture: RestoreVector = load_json("restore.json");
    let state_bytes = decode_base64(&fixture.state);

    for seed in 1..=12u64 {
        let mut doc = Doc::from_state(19, &state_bytes).unwrap();
        let mut ops = fixture.ops.clone();
        lcg_shuffle(&mut ops, seed);
        for op in ops {
            doc.apply(op).unwrap();
        }
        assert_eq!(doc.pending_count(), 0);
        assert_eq!(doc.view(), fixture.expected, "restore seed {seed} mismatch");
    }

    // Can insert between formerly tied siblings ("FIRST" and "SECOND").
    let mut doc = Doc::from_state(19, &state_bytes).unwrap();
    for op in &fixture.ops {
        doc.apply(op.clone()).unwrap();
    }
    let siblings = doc.children_of(ROOT);
    let first = siblings
        .iter()
        .position(|&id| doc.text(id).unwrap() == "FIRST")
        .unwrap();
    assert_eq!(doc.text(siblings[first + 1]).unwrap(), "SECOND");
    let inserted = doc.create_block("paragraph", ROOT, first + 1).unwrap().id();
    doc.insert_text(inserted, 0, "BETWEEN").unwrap();
    let texts: Vec<String> = doc.children_of(ROOT)[first..first + 3]
        .iter()
        .map(|&id| doc.text(id).unwrap())
        .collect();
    assert_eq!(texts, vec!["FIRST", "BETWEEN", "SECOND"]);

    // Preserves non-expanding marks and deleted mark anchors on later input.
    let mut doc2 = Doc::from_state(19, &state_bytes).unwrap();
    for op in &fixture.ops {
        doc2.apply(op.clone()).unwrap();
    }
    let blocks = doc2.block_ids();
    let text_id = *blocks
        .iter()
        .find(|&&id| doc2.text(id).unwrap() == "中文😀AB")
        .unwrap();
    doc2.insert_text(text_id, 3, "X").unwrap();
    assert!(doc2.rich_chars(text_id).unwrap()[3].marks.is_empty());

    let hidden_id = *blocks
        .iter()
        .find(|&&id| doc2.text(id).unwrap() == "AC")
        .unwrap();
    doc2.insert_text(hidden_id, 1, "X").unwrap();
    let rich = doc2.rich_chars(hidden_id).unwrap();
    assert_eq!(rich.len(), 3);
    assert!(rich.iter().all(|c| c.marks.is_empty()));
    assert_eq!(doc2.text(hidden_id).unwrap(), "AXC");
}

/* ------------------------------------------------------------------ 6. Server helpers + Sync + Tx/Undo + Table */

#[test]
fn restore_from_snapshot_roundtrip_and_projection() {
    let mut target = Doc::new(7).unwrap();
    let parent = target.create_block("columns", ROOT, usize::MAX).unwrap().id();
    let child = target.create_block("paragraph", parent, usize::MAX).unwrap().id();
    target.insert_text(child, 0, "中文😀AB").unwrap();
    target
        .format(child, 0, 3, "bold", Some("true"), None)
        .unwrap();
    target
        .format(child, 3, 5, "link", Some("https://example.com"), Some(false))
        .unwrap();
    target.set_prop(child, "secret", "internal").unwrap();

    let mut cur = Doc::new(19).unwrap();
    let ops = restore_from_snapshot(&mut cur, &mut target, 19).unwrap();
    assert!(!ops.is_empty());
    assert_eq!(cur.pending_count(), 0);

    // Views match structurally (modulo newly assigned block IDs).
    let tv = target.view();
    let cv = cur.view();
    assert_eq!(tv.blocks.len(), cv.blocks.len());
    for (tb, cb) in tv.blocks.iter().zip(cv.blocks.iter()) {
        assert_eq!(tb.block_type, cb.block_type);
        assert_eq!(tb.props, cb.props);
        assert_eq!(tb.spans, cb.spans);
    }

    // Read-only projection strips secret prop while preserving spans & IDs.
    let mut sanitized = target.read_only_projection_view().unwrap();
    sanitized.blocks[1].props.remove("secret");
    let mut proj = target.read_only_projection(&sanitized).unwrap();
    assert_eq!(proj.view(), sanitized);
}

#[test]
fn sync_client_handshake_fence_and_epoch_quarantine() {
    let mut client = SyncClient::new(42, SyncClientOptions::default());
    client.open().unwrap();
    let out = client.take_outgoing();
    assert_eq!(out.len(), 1);
    assert!(matches!(
        decode_client_msg(&out[0]).unwrap(),
        ClientMessage::Hello {
            doc_id: 42,
            client_id: 0,
            last_seq: 0,
            history_epoch: None
        }
    ));

    // Receive v2 welcome (epoch = 1, head = 0)
    let welcome = encode_server_msg(&ServerMessage::Welcome {
        client_id: 7,
        head_seq: 0,
        snapshot: None,
        history_epoch: Some(1),
        mode: None,
    })
    .unwrap();
    client.receive(&welcome).unwrap();
    assert_eq!(client.status(), SyncStatus::Synced);
    assert!(client.caught_up());
    assert_eq!(client.epoch(), Some(1));

    // Local edit -> push -> sends batch, waits for ACK + empty fence ACK.
    let op = client
        .doc
        .as_mut()
        .unwrap()
        .create_block("paragraph", ROOT, usize::MAX)
        .unwrap();
    client.push([op]).unwrap();
    let frames = client.take_outgoing();
    assert_eq!(frames.len(), 1);
    assert!(matches!(
        decode_client_msg(&frames[0]).unwrap(),
        ClientMessage::Ops { .. }
    ));

    // Server ACKs batch (seq 1, count 1) -> client sends empty fence batch.
    client
        .receive(&encode_server_msg(&ServerMessage::SAck { first_seq: 1, count: 1 }).unwrap())
        .unwrap();
    let fence_frames = client.take_outgoing();
    assert_eq!(fence_frames.len(), 1);
    let ClientMessage::Ops { batch } = decode_client_msg(&fence_frames[0]).unwrap() else {
        panic!("expected fence ops");
    };
    assert!(decode_ops(&batch).unwrap().is_empty());
    assert_eq!(client.unacked(), 1);

    // Server ACKs fence (count 0) -> cleared, client ACKs seq 1.
    client
        .receive(&encode_server_msg(&ServerMessage::SAck { first_seq: 2, count: 0 }).unwrap())
        .unwrap();
    assert_eq!(client.unacked(), 0);
    assert_eq!(client.status(), SyncStatus::Synced);

    // Disconnect, create an offline draft in epoch 1, then reconnect with epoch = 2 -> quarantined!
    client.close();
    let draft_op = client
        .doc
        .as_mut()
        .unwrap()
        .create_block("paragraph", ROOT, usize::MAX)
        .unwrap();
    client.push([draft_op]).unwrap();
    assert_eq!(client.pending_history_epoch(), Some(1));

    client.open().unwrap();
    client.take_outgoing();
    let rewind_welcome = encode_server_msg(&ServerMessage::Welcome {
        client_id: 7,
        head_seq: 0,
        snapshot: None,
        history_epoch: Some(2),
        mode: None,
    })
    .unwrap();
    client.receive(&rewind_welcome).unwrap();
    assert_eq!(client.blocked(), Some("history_changed"));
    assert_eq!(client.dropped_on_resync, 1);
    assert_eq!(client.unacked(), 1);
    assert!(client.discard_quarantined().unwrap());
    assert_eq!(client.blocked(), None);
    assert_eq!(client.unacked(), 0);

    // Offline hydration test
    let snap = client.export_snapshot().unwrap().unwrap();
    let mut offline_client = SyncClient::new(42, SyncClientOptions::default());
    assert!(offline_client
        .hydrate_offline(
            &snap,
            OfflineHydrateOptions {
                seq: Some(1),
                history_epoch: Some(2),
                mode: Some(SyncMode::Edit),
                client_id: Some(7),
            }
        )
        .unwrap());
    assert!(offline_client.offline_hydrated());
    let _ = SyncEvent::BeforeRemote;
}

#[test]
fn tx_and_undo_manager_collaborative_inversion() {
    let mut doc_a = Doc::new(1).unwrap();
    let mut doc_b = Doc::new(2).unwrap();
    let mut undo = UndoManager::<usize>::new();

    let block = {
        let mut tx = Tx::new(&mut doc_a);
        let b = tx.create_root("paragraph", None).unwrap();
        tx.insert(b, 0, "hello", None).unwrap();
        for op in &tx.ops {
            doc_b.apply(op.clone()).unwrap();
        }
        undo.record(&tx.items, Some(0), Some(5), Some("type"), 100);
        b
    };

    // Typing within 800ms merges; after 800ms does not.
    {
        let mut tx = Tx::new(&mut doc_a);
        tx.insert(block, 5, "!", None).unwrap();
        doc_b.apply(tx.ops[0].clone()).unwrap();
        undo.record(&tx.items, Some(5), Some(6), Some("type"), 500);
    }
    assert_eq!(doc_a.text(block).unwrap(), "hello!");

    // Remote user B prepends "hi " at index 0.
    let remote_op = doc_b.insert_text(block, 0, "hi ").unwrap().unwrap();
    doc_a.apply(remote_op).unwrap();
    assert_eq!(doc_a.text(block).unwrap(), "hi hello!");

    // Undo deletes only A's "hello!" + block, leaving or preserving remote ops cleanly.
    // Wait: first entry created the block AND inserted "hello!"; let's seal and test a separate text edit first.
    let step = undo.undo(&mut doc_a).unwrap().unwrap();
    assert_eq!(step.selection, Some(0));
    assert!(!doc_a.has_block(block));

    // Redo recreates the block with a remapped ID (merged `after` selection is 6)!
    let redo_step = undo.redo(&mut doc_a).unwrap().unwrap();
    assert_eq!(redo_step.selection, Some(6));
    let remapped = undo.map_id(block);
    assert_ne!(remapped, block);
    assert!(doc_a.has_block(remapped));
    assert_eq!(doc_a.text(remapped).unwrap(), "hi hello!");

    // Seal, apply a separate local edit, then concurrent prefix edit, then undo local only.
    undo.seal();
    {
        let mut tx = Tx::new(&mut doc_a);
        tx.insert(remapped, 9, " world", None).unwrap();
        undo.record(&tx.items, Some(9), Some(15), Some("type"), 2000);
    }
    {
        let mut tx = Tx::new(&mut doc_a);
        tx.insert(remapped, 0, "PRE ", None).unwrap();
        // Do NOT record this remote-like edit in `undo`
        let _ = tx.ops;
    }
    assert_eq!(doc_a.text(remapped).unwrap(), "PRE hi hello! world");
    let step2 = undo.undo(&mut doc_a).unwrap().unwrap();
    assert_eq!(step2.selection, Some(9));
    assert_eq!(doc_a.text(remapped).unwrap(), "PRE hi hello!");
    let _ = undo.redo(&mut doc_a).unwrap().unwrap();
    assert_eq!(doc_a.text(remapped).unwrap(), "PRE hi hello! world");

    // Snapshot export / import roundtrip
    let exported = undo.export_state(ExportUndoOptions::default());
    let json_val = serde_json::to_value(&exported).unwrap();
    let mut restored_undo = UndoManager::<usize>::new();
    assert!(restored_undo.import_state_json(&json_val, None));
    assert_eq!(restored_undo.map_id(block), remapped);

    // Suppress unused json! warning
    let _ = json!({});
}

#[test]
fn collab_table_out_of_order_and_cycle_rejection() {
    let mut alloc = TableIdAllocator::new(1).unwrap();
    let mut t = CollabTable::default();
    let r1 = alloc.next_id().unwrap();
    let c1 = alloc.next_id().unwrap();
    let ch1 = alloc.next_id().unwrap();

    // Deliver text op before row/column ops -> buffered in pending!
    let op_text = TableOp::TextInsert {
        id: ch1,
        row: r1,
        column: c1,
        after: None,
        ch: "X".into(),
    };
    assert!(t.apply(op_text.clone()).unwrap());
    assert_eq!(t.pending_count(), 1);

    t.apply(TableOp::AxisInsert {
        id: r1,
        axis: TableAxis::Row,
        after: None,
    })
    .unwrap();
    assert_eq!(t.pending_count(), 1);

    t.apply(TableOp::AxisInsert {
        id: c1,
        axis: TableAxis::Column,
        after: None,
    })
    .unwrap();
    assert_eq!(t.pending_count(), 0);
    assert_eq!(t.view(), vec![vec!["X".to_string()]]);

    // Cyclic dependency between two pending rows is rejected.
    let cyc_a = OpId {
        client: 2,
        clock: 10,
    };
    let cyc_b = OpId {
        client: 2,
        clock: 11,
    };
    t.apply(TableOp::AxisInsert {
        id: cyc_a,
        axis: TableAxis::Row,
        after: Some(cyc_b),
    })
    .unwrap();
    t.apply(TableOp::AxisInsert {
        id: cyc_b,
        axis: TableAxis::Row,
        after: Some(cyc_a),
    })
    .unwrap();
    assert_eq!(t.pending_count(), 0);
    assert_eq!(t.rejected().len(), 2);

    // Binary ttable codec roundtrip
    let bin = encode_table_ops(&[op_text]).unwrap();
    assert_eq!(decode_table_ops(&bin, None).unwrap().len(), 1);
}

#[test]
fn ttable_state_v2_compatibility() {
    let mut d = Doc::new(7).unwrap();
    let b = d.create_block("table", ROOT, usize::MAX).unwrap().id();
    let op = Op::TTable {
        id: OpId { client: 7, clock: 9 },
        block: b,
        payload: vec![1, 2, 3, 250, 0],
    };
    d.apply(op).unwrap();
    assert!(d.has_tables());
    let state = d.encode_state().unwrap();
    assert_eq!(state[0], 0x4a);
    assert_eq!(state[1], 0x53);
    assert_eq!(state[2], 2); // v2 state
    let d2 = Doc::from_state(8, &state).unwrap();
    assert!(d2.has_tables());
}
