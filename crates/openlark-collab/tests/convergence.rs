//! Randomized convergence tests: replicas that receive the same edits in
//! different orders, with duplicates and offline periods, must end up identical
//! and must keep every character nobody deleted.
//!
//! Seeds are fixed so a failure is reproducible; the seed is part of every
//! assertion message.

use std::collections::{BTreeMap, HashSet};

use openlark_collab::{decode_ops, encode_ops, index_after, Doc, Op, OpId, Tx, UndoManager, ROOT};

/// Small deterministic PRNG (splitmix64).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

/// Every character typed during a run is unique, so the test can tell exactly
/// which ones survived.
struct Alphabet(u32);

impl Alphabet {
    fn text(&mut self, n: usize) -> String {
        (0..n)
            .map(|_| {
                self.0 += 1;
                char::from_u32(0x4e00 + self.0).expect("CJK range")
            })
            .collect()
    }
}

struct Replica {
    doc: Doc,
    undo: UndoManager<()>,
    outbox: Vec<Op>,
}

fn random_edit(r: &mut Replica, rng: &mut Rng, abc: &mut Alphabet, now: u64) {
    let blocks = r.doc.block_ids();
    let roll = rng.below(100);
    if roll < 8 {
        let step = if rng.chance(70) {
            r.undo.undo(&mut r.doc)
        } else {
            r.undo.redo(&mut r.doc)
        }
        .expect("undo step");
        if let Some(step) = step {
            r.outbox.extend(step.ops);
        }
        return;
    }
    let mut tx = Tx::new(&mut r.doc);
    let pick = |rng: &mut Rng| blocks[rng.below(blocks.len())];
    if blocks.is_empty() || roll < 20 {
        let parent = if blocks.is_empty() || rng.chance(70) {
            ROOT
        } else {
            pick(rng)
        };
        let kids = tx.doc.children_of(parent);
        let after = if kids.is_empty() || rng.chance(20) {
            None
        } else {
            Some(kids[rng.below(kids.len())])
        };
        let id = tx
            .create("paragraph", after, parent, &BTreeMap::new())
            .expect("create");
        tx.insert(id, 0, &abc.text(1 + rng.below(4)), None)
            .expect("insert");
    } else if roll < 28 {
        let block = pick(rng);
        let parent = if rng.chance(50) { ROOT } else { pick(rng) };
        let kids = tx.doc.children_of(parent);
        let after = if kids.is_empty() {
            None
        } else {
            Some(kids[rng.below(kids.len())])
        };
        tx.move_block(block, after, parent).expect("move");
    } else if roll < 31 {
        tx.delete_block(pick(rng)).expect("delete block");
    } else if roll < 40 {
        let keys = ["type", "color", "checked"];
        let key = keys[rng.below(keys.len())];
        let value = ["a", "b", "c"][rng.below(3)];
        tx.set_prop(pick(rng), key, value, "").expect("set prop");
    } else {
        let block = pick(rng);
        let len = tx.doc.text(block).expect("text").chars().count();
        if len == 0 || roll < 72 {
            let at = rng.below(len + 1);
            tx.insert(block, at, &abc.text(1 + rng.below(5)), None)
                .expect("insert");
        } else if roll < 86 {
            let from = rng.below(len);
            let to = (from + 1 + rng.below(4)).min(len);
            tx.delete(block, from, to).expect("delete");
        } else {
            let from = rng.below(len);
            let to = (from + 1 + rng.below(6)).min(len);
            let key = ["bold", "link", "color"][rng.below(3)];
            let value = [None, Some("x"), Some("y")][rng.below(3)];
            tx.format(block, from, to, key, value).expect("format");
        }
    }
    let (ops, items) = (tx.ops, tx.items);
    r.undo.record(&items, None, None, None, now);
    r.outbox.extend(ops);
}

/// Checks the invariants that hold for any set of ops, whatever the order.
fn assert_nothing_lost(doc: &mut Doc, log: &[Op], seed: u64) {
    let mut inserted: BTreeMap<OpId, OpId> = BTreeMap::new();
    let mut deleted_chars: HashSet<OpId> = HashSet::new();
    let mut deleted_blocks: HashSet<OpId> = HashSet::new();
    for op in log {
        match op {
            Op::TIns {
                id, block, text, ..
            } => {
                for i in 0..text.chars().count() as u64 {
                    let cid = OpId {
                        client: id.client,
                        clock: id.clock + i,
                    };
                    inserted.insert(cid, *block);
                }
            }
            Op::TDel { target, len, .. } => {
                for i in 0..*len {
                    deleted_chars.insert(OpId {
                        client: target.client,
                        clock: target.clock + i,
                    });
                }
            }
            Op::BDel { block, .. } => {
                deleted_blocks.insert(*block);
            }
            _ => {}
        }
    }
    let mut visible: HashSet<OpId> = HashSet::new();
    for block in inserted.values().filter(|b| !deleted_blocks.contains(b)) {
        visible.extend(doc.visible_ids(*block).expect("live block"));
    }
    for (id, block) in inserted {
        if !deleted_blocks.contains(&block) {
            assert_eq!(
                visible.contains(&id),
                !deleted_chars.contains(&id),
                "seed {seed}: char {id} in block {block}"
            );
        }
    }
    // No block may show up twice, whatever moves raced.
    let ids = doc.block_ids();
    let unique: HashSet<OpId> = ids.iter().copied().collect();
    assert_eq!(ids.len(), unique.len(), "seed {seed}: duplicated block");
}

fn run(seed: u64, clients: usize, rounds: usize, edits: usize) {
    let mut rng = Rng(seed);
    let mut abc = Alphabet(0);
    let mut replicas: Vec<Replica> = (0..clients)
        .map(|i| Replica {
            doc: Doc::new(10 + i as u64).unwrap(),
            undo: UndoManager::new(),
            outbox: Vec::new(),
        })
        .collect();
    let mut log: Vec<Op> = Vec::new();
    // Per replica: ops produced elsewhere that it has not received yet.
    let mut inbox: Vec<Vec<Op>> = vec![Vec::new(); clients];

    for round in 0..rounds {
        for r in replicas.iter_mut() {
            for _ in 0..rng.below(edits + 1) {
                random_edit(r, &mut rng, &mut abc, round as u64 * 10_000);
            }
        }
        for (i, r) in replicas.iter_mut().enumerate() {
            // Everything goes over the wire format, like in production.
            let sent = std::mem::take(&mut r.outbox);
            let sent = decode_ops(&encode_ops(&sent).unwrap()).unwrap();
            for (j, q) in inbox.iter_mut().enumerate() {
                if j != i {
                    q.extend(sent.iter().cloned());
                }
            }
            log.extend(sent);
        }
        for (i, r) in replicas.iter_mut().enumerate() {
            if rng.chance(35) {
                continue; // offline this round
            }
            let mut batch = std::mem::take(&mut inbox[i]);
            rng.shuffle(&mut batch);
            for op in batch {
                if rng.chance(10) {
                    r.doc.apply(op.clone()).unwrap();
                }
                r.doc.apply(op).unwrap();
            }
        }
    }
    for (i, r) in replicas.iter_mut().enumerate() {
        let mut batch = std::mem::take(&mut inbox[i]);
        rng.shuffle(&mut batch);
        for op in batch {
            r.doc.apply(op).unwrap();
        }
        assert_eq!(r.doc.pending_count(), 0, "seed {seed}: unresolved ops");
    }

    // A late joiner replays the log backwards; a server loads snapshot + tail.
    let mut late = Doc::new(99).unwrap();
    for op in log.iter().rev() {
        late.apply(op.clone()).unwrap();
    }
    assert_eq!(late.pending_count(), 0, "seed {seed}: late joiner stuck");
    let half = log.len() / 2;
    let mut server = Doc::new_server();
    for op in &log[..half] {
        server.apply(op.clone()).unwrap();
    }
    if server.pending_count() == 0 {
        server.compact();
        server = Doc::decode_state(&server.encode_state().unwrap()).unwrap();
    }
    for op in &log[half..] {
        server.apply(op.clone()).unwrap();
    }

    let want = late.view();
    let want_state = late.encode_state().unwrap();
    for r in replicas.iter_mut() {
        assert_eq!(r.doc.view(), want, "seed {seed}: replica diverged");
        assert_eq!(
            r.doc.encode_state().unwrap(),
            want_state,
            "seed {seed}: state bytes"
        );
    }
    assert_eq!(server.view(), want, "seed {seed}: snapshot + tail diverged");
    assert_nothing_lost(&mut late, &log, seed);
}

#[test]
fn random_edits_converge_and_keep_every_character() {
    for seed in 0..400 {
        run(seed, 2 + (seed % 3) as usize, 6, 5);
    }
}

#[test]
fn long_offline_sessions_converge() {
    for seed in 1000..1030 {
        run(seed, 3, 3, 60);
    }
}

fn sync(a: &mut Doc, b: &mut Doc, from_a: &[Op], from_b: &[Op]) {
    for op in from_a {
        b.apply(op.clone()).unwrap();
    }
    for op in from_b {
        a.apply(op.clone()).unwrap();
    }
    assert_eq!(a.view(), b.view());
}

fn paragraph(doc: &mut Doc, after: Option<OpId>, text: &str, ops: &mut Vec<Op>) -> OpId {
    let at = index_after(doc, ROOT, after);
    let op = doc.create_block("paragraph", ROOT, at).unwrap();
    let id = op.id();
    ops.push(op);
    ops.extend(doc.insert_text(id, 0, text).unwrap());
    id
}

fn texts(doc: &mut Doc) -> Vec<String> {
    doc.block_ids()
        .into_iter()
        .map(|id| doc.text(id).unwrap())
        .collect()
}

/// Shared start: two replicas holding "head" and "tail" paragraphs.
fn two_replicas() -> (Doc, Doc, OpId, OpId) {
    let mut a = Doc::new(11).unwrap();
    let mut ops = Vec::new();
    let head = paragraph(&mut a, None, "head", &mut ops);
    let tail = paragraph(&mut a, Some(head), "tail", &mut ops);
    let mut b = Doc::new(22).unwrap();
    for op in ops {
        b.apply(op).unwrap();
    }
    (a, b, head, tail)
}

#[test]
fn concurrent_text_at_the_same_spot_is_not_interleaved() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut from_a = Vec::new();
    let mut from_b = Vec::new();
    // Typed one key at a time, forwards on one side and backwards on the other.
    for (i, ch) in "ABCDE".chars().enumerate() {
        from_a.extend(a.insert_text(head, 4 + i, &ch.to_string()).unwrap());
    }
    for ch in "12345".chars() {
        from_b.extend(b.insert_text(head, 4, &ch.to_string()).unwrap());
    }
    sync(&mut a, &mut b, &from_a, &from_b);
    let text = a.text(head).unwrap();
    assert!(text.contains("ABCDE"), "{text}");
    assert!(text.contains("54321"), "{text}");
}

#[test]
fn concurrent_paragraph_runs_are_not_interleaved() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut from_a = Vec::new();
    let mut from_b = Vec::new();
    let (mut pa, mut pb) = (head, head);
    for i in 0..80 {
        pa = paragraph(&mut a, Some(pa), &format!("a{i}"), &mut from_a);
        pb = paragraph(&mut b, Some(pb), &format!("b{i}"), &mut from_b);
    }
    sync(&mut a, &mut b, &from_a, &from_b);
    let all = texts(&mut a);
    assert_eq!(all.first().map(String::as_str), Some("head"));
    assert_eq!(all.last().map(String::as_str), Some("tail"));
    let owners: Vec<char> = all[1..all.len() - 1]
        .iter()
        .map(|t| t.chars().next().unwrap())
        .collect();
    let switches = owners.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(switches, 1, "paragraph runs interleaved: {all:?}");
}

#[test]
fn inserting_between_concurrent_siblings_lands_between_them() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut from_a = Vec::new();
    let mut from_b = Vec::new();
    paragraph(&mut a, Some(head), "one", &mut from_a);
    paragraph(&mut b, Some(head), "two", &mut from_b);
    sync(&mut a, &mut b, &from_a, &from_b);
    let order = a.block_ids();
    let mut ops = Vec::new();
    paragraph(&mut a, Some(order[1]), "middle", &mut ops);
    for op in ops {
        b.apply(op).unwrap();
    }
    let got = texts(&mut b);
    assert_eq!(got[2], "middle", "{got:?}");
    assert_eq!(got[4], "tail", "{got:?}");
}

/// Old documents can hold siblings with identical positions.
#[test]
fn inserting_next_to_tied_positions_stays_close() {
    let mut d = Doc::new(5).unwrap();
    for (clock, pos) in [(1, "V"), (2, "V"), (3, "l"), (4, "t")] {
        d.apply(Op::BCreate {
            id: OpId {
                client: clock,
                clock,
            },
            parent: ROOT,
            pos: pos.into(),
            block_type: format!("b{clock}"),
        })
        .unwrap();
    }
    let new = d.create_block("new", ROOT, 1).unwrap().id();
    let at = d.block_ids().iter().position(|&id| id == new).unwrap();
    assert!(at <= 2, "landed at {at}");
}

#[test]
fn appended_block_positions_stay_short() {
    let mut d = Doc::new(77).unwrap();
    let mut longest = 0;
    let mut prev = None;
    for _ in 0..5000 {
        let id = d.create_block("paragraph", ROOT, usize::MAX).unwrap().id();
        let pos = d.block_location(id).unwrap().pos;
        if let Some(p) = prev.replace(pos.clone()) {
            assert!(p < pos, "{p} !< {pos}");
        }
        longest = longest.max(pos.len());
    }
    assert!(longest <= 16, "position grew to {longest} bytes");
}

#[test]
fn concurrent_moves_of_one_block_keep_a_single_copy() {
    let (mut a, mut b, head, tail) = two_replicas();
    let x = a.move_block(head, tail, 0).unwrap();
    let y = b.move_block(tail, head, 0).unwrap();
    sync(&mut a, &mut b, &[x], &[y]);
    let mut got = texts(&mut a);
    got.sort();
    assert_eq!(got, ["head", "tail"]);
}

#[test]
fn overlapping_formats_merge_per_key() {
    let (mut a, mut b, head, _) = two_replicas();
    let bold = a
        .format(head, 0, 3, "bold", Some("true"), None)
        .unwrap()
        .unwrap();
    let link = b
        .format(head, 1, 4, "link", Some("u"), None)
        .unwrap()
        .unwrap();
    sync(&mut a, &mut b, &[bold], &[link]);
    let marks: Vec<Vec<String>> = a
        .rich_chars(head)
        .unwrap()
        .into_iter()
        .map(|c| c.marks.into_keys().collect())
        .collect();
    assert_eq!(
        marks,
        [
            vec!["bold"],
            vec!["bold", "link"],
            vec!["bold", "link"],
            vec!["link"]
        ]
    );
}

/// Undoing a deletion must put text back around what others typed there.
#[test]
fn undoing_a_delete_restores_text_around_remote_typing() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut undo: UndoManager<()> = UndoManager::new();
    let mut tx = Tx::new(&mut a);
    tx.delete(head, 0, 4).unwrap();
    let (del, items) = (tx.ops, tx.items);
    undo.record(&items, None, None, None, 0);
    let typed: Vec<Op> = b.insert_text(head, 2, "XY").unwrap().into_iter().collect();
    sync(&mut a, &mut b, &del, &typed);
    assert_eq!(a.text(head).unwrap(), "XY");
    let ops = undo.undo(&mut a).unwrap().unwrap().ops;
    sync(&mut a, &mut b, &ops, &[]);
    assert_eq!(a.text(head).unwrap(), "heXYad");
    let ops = undo.redo(&mut a).unwrap().unwrap().ops;
    sync(&mut a, &mut b, &ops, &[]);
    assert_eq!(a.text(head).unwrap(), "XY");
}

/// Redoing an insertion that a remote edit split must keep the split.
#[test]
fn redoing_an_insert_keeps_remote_text_in_place() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut undo: UndoManager<()> = UndoManager::new();
    let mut tx = Tx::new(&mut a);
    tx.insert(head, 4, "1234", None).unwrap();
    let (ins, items) = (tx.ops, tx.items);
    undo.record(&items, None, None, None, 0);
    sync(&mut a, &mut b, &ins, &[]);
    let typed: Vec<Op> = b.insert_text(head, 6, "--").unwrap().into_iter().collect();
    sync(&mut a, &mut b, &[], &typed);
    assert_eq!(a.text(head).unwrap(), "head12--34");
    undo.undo(&mut a).unwrap();
    assert_eq!(a.text(head).unwrap(), "head--");
    undo.redo(&mut a).unwrap();
    assert_eq!(a.text(head).unwrap(), "head12--34");
}

/// Undo reverts my own change, not a newer one somebody else made.
#[test]
fn undoing_a_property_keeps_a_newer_remote_value() {
    let (mut a, mut b, head, _) = two_replicas();
    let mut undo: UndoManager<()> = UndoManager::new();
    let mut tx = Tx::new(&mut a);
    tx.set_prop(head, "color", "red", "").unwrap();
    let (set, items) = (tx.ops, tx.items);
    undo.record(&items, None, None, None, 0);
    sync(&mut a, &mut b, &set, &[]);
    let theirs = b.set_prop(head, "color", "blue").unwrap();
    sync(&mut a, &mut b, &[], &[theirs]);
    let ops = undo
        .undo(&mut a)
        .unwrap()
        .map(|s| s.ops)
        .unwrap_or_default();
    sync(&mut a, &mut b, &ops, &[]);
    let color = a.block_info(head).unwrap().props["color"].clone();
    assert_eq!(color, "blue");
}

#[test]
fn replayed_table_payloads_are_stored_once() {
    let mut d = Doc::new(3).unwrap();
    let table = d.create_block("table", ROOT, usize::MAX).unwrap().id();
    let op = Op::TTable {
        id: OpId {
            client: 4,
            clock: 9,
        },
        block: table,
        payload: vec![1, 2, 3],
    };
    d.apply(op.clone()).unwrap();
    let state = d.encode_state().unwrap();
    // A reload forgets which ops were seen; a resend must still be a no-op.
    let mut reloaded = Doc::from_state(3, &state).unwrap();
    reloaded.apply(op).unwrap();
    assert_eq!(reloaded.encode_state().unwrap(), state);
}

/// Reading after every operation keeps the character order up to date step by step;
/// reading once at the end builds it from scratch. Both must agree.
#[test]
fn reading_between_operations_does_not_change_the_order() {
    for seed in 0..60u64 {
        let mut rng = Rng(seed);
        let mut abc = Alphabet(0);
        let mut docs: Vec<Doc> = (1..=4).map(|c| Doc::new(c).unwrap()).collect();
        let create = docs[0].create_block("paragraph", ROOT, 0).unwrap();
        let block = create.id();
        let mut log = vec![create.clone()];
        for doc in &mut docs[1..] {
            doc.apply(create.clone()).unwrap();
        }
        for _ in 0..25 {
            // Everybody edits the same version, so that many characters are siblings.
            let mut round = Vec::new();
            for doc in &mut docs {
                for _ in 0..rng.below(4) {
                    let len = doc.text(block).unwrap().chars().count();
                    let at = rng.below(len + 1);
                    if rng.chance(30) {
                        round.extend(doc.delete_text(block, at, 1 + rng.below(3)).unwrap());
                    } else {
                        let text = abc.text(1 + rng.below(3));
                        round.extend(doc.insert_text(block, at, &text).unwrap());
                    }
                }
            }
            for doc in &mut docs {
                for op in &round {
                    doc.apply(op.clone()).unwrap();
                    if rng.chance(70) {
                        doc.text(block).unwrap();
                    }
                }
            }
            log.extend(round);
        }
        let mut fresh = Doc::new_server();
        for op in &log {
            fresh.apply(op.clone()).unwrap();
        }
        let expected = fresh.visible_ids(block).unwrap();
        for doc in &mut docs {
            assert_eq!(doc.visible_ids(block).unwrap(), expected, "seed {seed}");
        }
    }
}
