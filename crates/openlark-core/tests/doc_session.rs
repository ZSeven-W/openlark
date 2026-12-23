//! Several editors on one document, over a simulated and unreliable network.

use std::collections::VecDeque;

use openlark_collab::{
    decode_client_msg, decode_ops, encode_ops, encode_server_msg, ClientMessage, Doc,
    ServerMessage, SnapshotPayload, SyncMode,
};
use openlark_core::doc_merge::{apply_markdown_edit, doc_to_markdown};
use openlark_core::doc_session::DocSession;
use openlark_core::RemoteSyncEvent;

struct Server {
    doc: Doc,
    seq: u64,
    next_client: u64,
}

struct Editor {
    session: DocSession,
    online: bool,
    /// The server has answered the handshake.
    joined: bool,
    inbox: VecDeque<Vec<u8>>,
    /// What the editor shows, and the revision of its last edit.
    shown: String,
    rev: u64,
}

impl Editor {
    fn new(shown: &str) -> Self {
        Self {
            session: DocSession::new(7),
            online: false,
            joined: false,
            inbox: VecDeque::new(),
            shown: shown.into(),
            rev: 0,
        }
    }

    fn type_text(&mut self, next: String) {
        self.rev += 1;
        let base = std::mem::replace(&mut self.shown, next.clone());
        self.session.edit(Some(base), next, self.rev);
    }

    fn refresh(&mut self) {
        for ev in self.session.take_events() {
            match ev {
                RemoteSyncEvent::DocSnapshot { markdown, .. }
                | RemoteSyncEvent::DocUpdated { markdown, .. }
                    if self.session.edit_rev() == self.rev =>
                {
                    self.shown = markdown;
                }
                RemoteSyncEvent::DocError { code, message, .. } => panic!("{code}: {message}"),
                _ => {}
            }
        }
    }
}

struct World {
    server: Server,
    editors: Vec<Editor>,
}

impl World {
    fn new(md: &str, editors: usize) -> Self {
        let mut doc = Doc::new(1).unwrap();
        let ops = apply_markdown_edit(&mut doc, None, md).unwrap();
        Self {
            server: Server {
                doc,
                seq: ops.len() as u64,
                next_client: 10,
            },
            editors: (0..editors).map(|_| Editor::new(md)).collect(),
        }
    }

    fn connect(&mut self, who: usize) {
        let e = &mut self.editors[who];
        if !e.online {
            e.online = true;
            e.session.open();
        }
    }

    fn disconnect(&mut self, who: usize) {
        let e = &mut self.editors[who];
        e.online = false;
        e.joined = false;
        e.inbox.clear();
        e.session.close();
    }

    /// Delivers the editor's frames to the server, which answers and relays them.
    fn upload(&mut self, who: usize) {
        let frames = self.editors[who].session.take_frames();
        if !self.editors[who].online {
            return;
        }
        for frame in frames {
            let reply = match decode_client_msg(&frame).unwrap() {
                ClientMessage::Hello { .. } => {
                    self.server.next_client += 1;
                    self.editors[who].joined = true;
                    let state = self.server.doc.encode_state().unwrap();
                    ServerMessage::Welcome {
                        client_id: self.server.next_client,
                        head_seq: self.server.seq,
                        snapshot: Some(SnapshotPayload {
                            seq: self.server.seq,
                            state,
                        }),
                        history_epoch: Some(1),
                        mode: Some(SyncMode::Edit),
                    }
                }
                ClientMessage::Ops { batch } => {
                    let mut fresh = Vec::new();
                    for op in decode_ops(&batch).unwrap() {
                        if self.server.doc.apply(op.clone()).unwrap() {
                            fresh.push(op);
                        }
                    }
                    assert_eq!(self.server.doc.pending_count(), 0);
                    let first_seq = self.server.seq + 1;
                    self.server.seq += fresh.len() as u64;
                    if !fresh.is_empty() {
                        let relay = encode_server_msg(&ServerMessage::SOps {
                            first_seq,
                            batch: encode_ops(&fresh).unwrap(),
                        })
                        .unwrap();
                        for (i, e) in self.editors.iter_mut().enumerate() {
                            if i != who && e.joined {
                                e.inbox.push_back(relay.clone());
                            }
                        }
                    }
                    ServerMessage::SAck {
                        first_seq,
                        count: fresh.len() as u64,
                    }
                }
                _ => continue,
            };
            self.editors[who]
                .inbox
                .push_back(encode_server_msg(&reply).unwrap());
        }
    }

    fn download(&mut self, who: usize, n: usize) {
        let e = &mut self.editors[who];
        for _ in 0..n {
            let Some(frame) = e.inbox.pop_front() else {
                break;
            };
            e.session.receive(&frame);
        }
    }

    fn settle(&mut self) -> String {
        for who in 0..self.editors.len() {
            self.connect(who);
        }
        for _ in 0..200 {
            for who in 0..self.editors.len() {
                self.upload(who);
                self.download(who, usize::MAX);
            }
        }
        let text = doc_to_markdown(&mut self.server.doc);
        for e in &mut self.editors {
            assert!(!e.session.has_unsynced_work());
            assert!(e.session.caught_up());
            e.refresh();
            assert_eq!(e.shown, text);
        }
        text
    }
}

#[test]
fn edits_made_before_connecting_and_while_offline_arrive() {
    let mut w = World::new("one\ntwo\n", 2);
    w.editors[0].type_text("zero\none\ntwo\n".into());
    w.editors[0].type_text("zero!\none\ntwo\n".replace('!', "s"));
    w.settle();
    w.disconnect(0);
    w.editors[0].type_text("zeros\none\ntwo offline\n".into());
    w.editors[1].type_text("zeros\none online\ntwo\n".into());
    assert_eq!(w.settle(), "zeros\none online\ntwo offline\n");
}

#[test]
fn simultaneous_edits_of_different_table_cells_both_stay() {
    let table = "\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n";
    for reconnect in [false, true] {
        let mut w = World::new(table, 2);
        w.settle();
        w.editors[0].type_text(table.replace("| 1 |", "| 10 |"));
        w.editors[1].type_text(table.replace("| 2 |", "| 20 |"));
        w.upload(0);
        if reconnect {
            w.disconnect(1);
        }
        assert_eq!(
            w.settle(),
            "\n| a | b |\n| --- | --- |\n| 10 | 20 |\n\n",
            "reconnect: {reconnect}"
        );
    }
}

#[test]
fn reverting_a_seen_table_edit_is_respected() {
    let table = "\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n";
    let mut w = World::new(table, 2);
    w.settle();
    w.editors[0].type_text(table.replace("| 1 |", "| 10 |"));
    w.settle();
    w.editors[1].type_text(table.into());
    assert_eq!(w.settle(), table);
}

#[test]
fn random_sessions_with_dropped_connections_keep_every_word() {
    let mut seed = 0xc0ffee_u64;
    let mut rnd = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for round in 0..60 {
        let start: String = (0..3)
            .map(|i| format!("alpha{i} beta{i} gamma{i}\n"))
            .collect();
        let mut w = World::new(&start, 3);
        let mut typed = Vec::new();
        for _ in 0..120 {
            let who = rnd(3);
            match rnd(12) {
                0 => w.connect(who),
                1 if rnd(3) == 0 => w.disconnect(who),
                2..=4 => w.upload(who),
                5..=7 => {
                    let n = 1 + rnd(3);
                    w.download(who, n);
                }
                8 => w.editors[who].refresh(),
                _ => {
                    let word = format!("w{round}x{}", typed.len());
                    let mut lines: Vec<String> =
                        w.editors[who].shown.lines().map(str::to_owned).collect();
                    let at = rnd(lines.len());
                    match rnd(3) {
                        0 => lines.insert(at, word.clone()),
                        1 => lines[at] = format!("{} {word}", lines[at]),
                        _ => lines[at] = format!("{word} {}", lines[at]),
                    }
                    typed.push(word);
                    let next = lines.iter().map(|l| format!("{l}\n")).collect();
                    w.editors[who].type_text(next);
                }
            }
        }
        let text = w.settle();
        for word in &typed {
            let n = text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|t| t == word)
                .count();
            assert_eq!(n, 1, "round {round}: {word}\n{text}");
        }
    }
}
