//! Merging on the server, over real HTTP and WebSocket connections: edits that
//! meet in one document, spreadsheet or deck must all survive.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use openlark_collab::{
    decode_server_msg, encode_client_msg, encode_ops, ClientMessage, Doc, Op, OpId, ServerMessage,
    SyncClient, SyncClientOptions, ROOT,
};
use openlark_core::model::{CreateDocRequest, DocContent, DocMeta, SlideDeck};
use openlark_server::{build_router, AppState};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Server {
    state: AppState,
    http: String,
    ws: String,
    client: reqwest::Client,
}

impl Server {
    async fn start(state: AppState) -> Self {
        let app = build_router(state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Server {
            state,
            http: format!("http://{addr}"),
            ws: format!("ws://{addr}"),
            client: reqwest::Client::new(),
        }
    }

    async fn new() -> Self {
        Self::start(AppState::new_memory()).await
    }

    async fn post(&self, path: &str, body: Value) -> reqwest::Response {
        let url = format!("{}{path}", self.http);
        self.client.post(url).json(&body).send().await.unwrap()
    }

    async fn create(&self, kind: &str) -> u64 {
        let body = serde_json::to_value(CreateDocRequest {
            title: "Merge".into(),
            kind: kind.into(),
            parent_id: None,
        })
        .unwrap();
        let meta: DocMeta = self.post("/api/docs", body).await.json().await.unwrap();
        meta.id
    }

    async fn put(&self, doc_id: u64, markdown: &str) -> DocContent {
        self.client
            .put(format!("{}/api/docs/{doc_id}/content", self.http))
            .json(&json!({ "markdown": markdown }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn content(&self, doc_id: u64) -> DocContent {
        let url = format!("{}/api/docs/{doc_id}/content", self.http);
        self.client
            .get(url)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn page_ids(&self, deck_id: u64) -> Vec<u64> {
        let url = format!("{}/api/slides/{deck_id}", self.http);
        let deck: SlideDeck = self
            .client
            .get(url)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        deck.pages.iter().map(|p| p.id).collect()
    }

    async fn doc_with(&self, markdown: &str) -> u64 {
        let id = self.create("doc").await;
        self.put(id, markdown).await;
        id
    }
}

/// An open editor with its own replica.
struct Editor {
    sync: SyncClient,
    socket: Socket,
    errors: Vec<String>,
    closed: bool,
    /// The server said goodbye instead of just dropping the connection.
    closed_cleanly: bool,
}

impl Editor {
    async fn open(server: &Server, doc_id: u64) -> Self {
        let mut editor = Editor {
            sync: SyncClient::new(doc_id, SyncClientOptions::default()),
            socket: Self::connect(server).await,
            errors: Vec::new(),
            closed: false,
            closed_cleanly: false,
        };
        editor.greet().await;
        editor
    }

    async fn connect(server: &Server) -> Socket {
        let url = format!("{}/api/sync?protocol=3", server.ws);
        connect_async(url).await.unwrap().0
    }

    async fn greet(&mut self) {
        self.sync.open().unwrap();
        self.settle().await;
        assert!(self.sync.doc.is_some(), "no welcome: {:?}", self.errors);
    }

    async fn go_offline(&mut self) {
        self.sync.close();
        let _ = self.socket.close(None).await;
        self.closed = true;
    }

    async fn reconnect(&mut self, server: &Server) {
        self.sync.close();
        self.socket = Self::connect(server).await;
        self.closed = false;
        self.greet().await;
    }

    /// Exchanges messages until nothing arrives for a while.
    async fn settle(&mut self) {
        while !self.closed {
            for frame in self.sync.take_outgoing() {
                let _ = self.socket.send(Message::Binary(frame.into())).await;
            }
            let next = tokio::time::timeout(Duration::from_millis(250), self.socket.next()).await;
            match next {
                Err(_) => return,
                Ok(Some(Ok(Message::Binary(bytes)))) => {
                    if let Ok(ServerMessage::Error { code, .. }) = decode_server_msg(&bytes) {
                        self.errors.push(code);
                    }
                    self.sync.receive(&bytes).unwrap();
                }
                Ok(Some(Ok(Message::Close(_)))) => {
                    self.closed = true;
                    self.closed_cleanly = true;
                }
                Ok(Some(Err(_)) | None) => self.closed = true,
                Ok(Some(Ok(_))) => {}
            }
        }
    }

    fn doc(&mut self) -> &mut Doc {
        self.sync.doc.as_mut().unwrap()
    }

    fn texts(&mut self) -> Vec<String> {
        let view = self.doc().view();
        view.blocks
            .iter()
            .map(|b| b.spans.iter().map(|s| s.text.as_str()).collect())
            .collect()
    }

    fn block(&mut self, text: &str) -> OpId {
        let view = self.doc().view();
        view.blocks
            .iter()
            .find(|b| b.spans.iter().map(|s| s.text.as_str()).collect::<String>() == text)
            .unwrap_or_else(|| panic!("no block {text:?}"))
            .id
            .parse()
            .unwrap()
    }

    fn insert(&mut self, block: OpId, at: usize, text: &str) {
        let op = self.doc().insert_text(block, at, text).unwrap().unwrap();
        self.sync.push(vec![op]).unwrap();
    }

    fn delete(&mut self, block: OpId, at: usize, count: usize) {
        let ops = self.doc().delete_text(block, at, count).unwrap();
        self.sync.push(ops).unwrap();
    }
}

#[tokio::test]
async fn saving_over_http_merges_into_open_editors() {
    let server = Server::new().await;
    let id = server.doc_with("first\n\nsecond").await;
    let mut alice = Editor::open(&server, id).await;

    server.put(id, "first\n\nsecond\n\nfrom the api").await;
    alice.settle().await;
    assert_eq!(alice.texts(), ["first", "second", "from the api"]);

    // The connection is still good, and Alice's own edit reaches everybody.
    let first = alice.block("first");
    alice.insert(first, 5, " by alice");
    alice.settle().await;
    assert!(alice.errors.is_empty(), "{:?}", alice.errors);
    assert_eq!(
        server.content(id).await.markdown.trim(),
        "first by alice\nsecond\nfrom the api"
    );
}

#[tokio::test]
async fn offline_edits_survive_a_save_over_http() {
    let server = Server::new().await;
    let id = server.doc_with("alpha\n\nbeta").await;
    let mut alice = Editor::open(&server, id).await;
    alice.go_offline().await;
    let alpha = alice.block("alpha");
    alice.insert(alpha, 5, " offline");

    server.put(id, "alpha\n\nbeta\n\ngamma").await;
    alice.reconnect(&server).await;
    alice.settle().await;
    assert!(alice.errors.is_empty(), "{:?}", alice.errors);
    assert_eq!(alice.texts(), ["alpha offline", "beta", "gamma"]);
}

#[tokio::test]
async fn every_way_to_change_the_markdown_reaches_open_editors() {
    let server = Server::new().await;
    let id = server.doc_with("the original text").await;
    let mut alice = Editor::open(&server, id).await;

    let revision = server.content(id).await.revision;
    let res = server
        .post(
            &format!("/api/docs/{id}/conditional-ops"),
            json!({ "expectedRevision": revision, "markdown": "the original text\n\nconditional" }),
        )
        .await;
    assert!(res.status().is_success());
    let conflict = server
        .post(
            &format!("/api/docs/{id}/conditional-ops"),
            json!({ "expectedRevision": revision, "markdown": "too late" }),
        )
        .await;
    assert_eq!(conflict.status(), reqwest::StatusCode::CONFLICT);
    alice.settle().await;
    assert_eq!(alice.texts(), ["the original text", "conditional"]);

    let suggestion: Value = server
        .post(
            &format!("/api/docs/{id}/suggestions"),
            json!({ "originalText": "original", "suggestedText": "improved" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let sid = suggestion["id"].as_u64().unwrap();
    let res = server
        .post(
            &format!("/api/docs/{id}/suggestions/{sid}/accept"),
            json!({}),
        )
        .await;
    assert!(res.status().is_success());
    alice.settle().await;
    assert_eq!(alice.texts(), ["the improved text", "conditional"]);

    // A later edit must not bring the old text back.
    let block = alice.block("conditional");
    alice.insert(block, 11, "!");
    alice.settle().await;
    let markdown = server.content(id).await.markdown;
    assert!(markdown.contains("the improved text"), "{markdown}");
}

#[tokio::test]
async fn compaction_keeps_what_offline_editors_refer_to() {
    let server = Server::new().await;
    server.state.collab_hub.set_gc_tombstone_threshold(3);
    let id = server.doc_with("hello world wonderful").await;
    let mut alice = Editor::open(&server, id).await;
    let mut bob = Editor::open(&server, id).await;

    // Bob types inside a word that Alice deletes meanwhile.
    bob.go_offline().await;
    let block = bob.block("hello world wonderful");
    bob.insert(block, 15, "BOB");
    alice.delete(block, 12, 9);
    alice.settle().await;
    let head = server
        .state
        .collab_hub
        .doc_room_gc_stats(id)
        .await
        .unwrap()
        .head_seq;
    let ack = encode_client_msg(&ClientMessage::Ack { seq: head }).unwrap();
    alice
        .socket
        .send(Message::Binary(ack.into()))
        .await
        .unwrap();
    alice.settle().await;
    server
        .state
        .collab_hub
        .compact_doc_room(id, &server.state.db, true)
        .await;

    bob.reconnect(&server).await;
    bob.settle().await;
    alice.settle().await;
    assert_eq!(bob.texts(), ["hello world BOB"]);
    assert_eq!(alice.texts(), ["hello world BOB"]);
    assert_eq!(server.content(id).await.markdown.trim(), "hello world BOB");
}

#[tokio::test]
async fn a_lossy_snapshot_is_repaired_from_the_log() {
    let server = Server::new().await;
    let id = server.doc_with("keep remove").await;
    let mut alice = Editor::open(&server, id).await;
    let mut bob = Editor::open(&server, id).await;
    bob.go_offline().await;
    let block = bob.block("keep remove");
    bob.insert(block, 8, "BOB");
    alice.delete(block, 5, 6);
    alice.settle().await;
    alice.go_offline().await;

    // What an older server stored: the snapshot no longer has the deleted word.
    let mut lossy = alice.doc().clone();
    assert!(lossy.compact_at_barrier(u64::MAX) > 0);
    let head = server
        .state
        .collab_hub
        .doc_room_gc_stats(id)
        .await
        .unwrap()
        .head_seq;
    let bytes = lossy.encode_state().unwrap();
    server.state.db.save_doc_snapshot(id, head, &bytes).unwrap();
    let restarted = AppState {
        collab_hub: AppState::new_memory().collab_hub,
        ..server.state.clone()
    };
    let server = Server::start(restarted).await;

    bob.reconnect(&server).await;
    bob.settle().await;
    assert!(bob.errors.is_empty(), "{:?}", bob.errors);
    assert_eq!(bob.texts(), ["keep BOB"]);
    assert_eq!(server.content(id).await.markdown.trim(), "keep BOB");
}

#[tokio::test]
async fn operations_without_their_dependencies_are_refused_as_a_whole() {
    let server = Server::new().await;
    let id = server.doc_with("base").await;
    let mut alice = Editor::open(&server, id).await;

    let mut stranger = Doc::new(777).unwrap();
    let Op::BCreate { id: unknown, .. } = stranger.create_block("paragraph", ROOT, 0).unwrap()
    else {
        panic!("not a block");
    };
    let known = stranger.create_block("paragraph", ROOT, 1).unwrap();
    let orphan = stranger.insert_text(unknown, 0, "lost").unwrap().unwrap();
    let batch = encode_ops(&[known, orphan]).unwrap();
    let frame = encode_client_msg(&ClientMessage::Ops { batch }).unwrap();
    alice
        .socket
        .send(Message::Binary(frame.into()))
        .await
        .unwrap();
    alice.settle().await;
    assert_eq!(alice.errors, ["not_ready"]);

    // Nothing of the batch was kept, and the document still works.
    let mut bob = Editor::open(&server, id).await;
    assert_eq!(bob.texts(), ["base"]);
    let block = bob.block("base");
    bob.insert(block, 4, "ment");
    bob.settle().await;
    assert_eq!(server.content(id).await.markdown.trim(), "basement");
}

#[tokio::test]
async fn resent_operations_are_acknowledged_but_not_stored_twice() {
    let server = Server::new().await;
    let id = server.doc_with("text").await;
    let mut alice = Editor::open(&server, id).await;
    let block = alice.block("text");
    let op = alice.doc().insert_text(block, 4, "!").unwrap().unwrap();
    let batch = encode_ops(&[op]).unwrap();
    let frame = encode_client_msg(&ClientMessage::Ops { batch }).unwrap();
    for _ in 0..2 {
        let frame = Message::Binary(frame.clone().into());
        alice.socket.send(frame).await.unwrap();
    }
    let mut acks = Vec::new();
    while let Ok(Some(Ok(Message::Binary(bytes)))) =
        tokio::time::timeout(Duration::from_millis(250), alice.socket.next()).await
    {
        if let Ok(ServerMessage::SAck { count, .. }) = decode_server_msg(&bytes) {
            acks.push(count);
        }
    }
    assert_eq!(acks, [1, 0]);
}

#[tokio::test]
async fn restoring_a_version_closes_old_connections() {
    let server = Server::new().await;
    let id = server.doc_with("version one").await;
    let version: Value = server
        .post(
            &format!("/api/docs/{id}/versions"),
            json!({ "label": "v1" }),
        )
        .await
        .json()
        .await
        .unwrap();
    let seq = version["seq"].as_u64().unwrap();
    server.put(id, "version two").await;
    let mut alice = Editor::open(&server, id).await;

    let restored = server
        .post(&format!("/api/docs/{id}/versions/{seq}/restore"), json!({}))
        .await;
    assert!(restored.status().is_success());

    // Edits based on the replaced history must not leak into the restored text.
    let block = alice.block("version two");
    alice.insert(block, 0, "stale ");
    alice.settle().await;
    assert!(alice.errors.contains(&"history_changed".to_string()));
    assert!(alice.closed_cleanly);
    assert_eq!(server.content(id).await.markdown.trim(), "version one");
    let mut bob = Editor::open(&server, id).await;
    assert_eq!(bob.texts(), ["version one"]);
}

#[tokio::test]
async fn simultaneous_saves_and_typing_keep_every_edit() {
    let server = Server::new().await;
    let id = server.doc_with("title").await;
    let mut alice = Editor::open(&server, id).await;
    let title = alice.block("title");
    let saves = async {
        for n in 0..10 {
            let revision_free = server.content(id).await.markdown;
            server
                .put(id, &format!("{}\n\nsaved{n}", revision_free.trim()))
                .await;
        }
    };
    let typing = async {
        for n in 0..10 {
            alice.insert(title, 5, &format!(" typed{n}"));
            for frame in alice.sync.take_outgoing() {
                alice
                    .socket
                    .send(Message::Binary(frame.into()))
                    .await
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    };
    tokio::join!(saves, typing);
    alice.settle().await;
    let markdown = server.content(id).await.markdown;
    for n in 0..10 {
        assert_eq!(
            markdown.matches(&format!("saved{n}")).count(),
            1,
            "{markdown}"
        );
        assert_eq!(
            alice
                .texts()
                .join("\n")
                .matches(&format!("saved{n}"))
                .count(),
            1
        );
    }
    // Typing that a save had not seen yet may be merged, never dropped.
    assert_eq!(
        alice.texts()[0],
        server.content(id).await.markdown.lines().next().unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sheet_notifications_arrive_in_the_order_of_the_writes() {
    let server = Server::new().await;
    let id = server.create("sheet").await;
    let url = format!("{}/api/sheets/{id}/ws", server.ws);
    let (mut socket, _) = connect_async(url).await.unwrap();
    let path = format!("/api/sheets/{id}/cells");
    let writes = (0..40).map(|n| {
        server.post(
            &path,
            json!({ "sheetId": 1, "cells": [{ "a1": "A1", "raw": n.to_string() }] }),
        )
    });
    futures_util::future::join_all(writes).await;

    let mut revisions = Vec::new();
    while let Ok(Some(Ok(Message::Text(text)))) =
        tokio::time::timeout(Duration::from_millis(250), socket.next()).await
    {
        let event: Value = serde_json::from_str(&text).unwrap();
        revisions.push(event["workbookRevision"].as_u64().unwrap());
    }
    assert_eq!(revisions.len(), 40);
    assert!(revisions.is_sorted(), "{revisions:?}");
}

#[tokio::test]
async fn reordering_slides_keeps_pages_the_author_had_not_seen() {
    let server = Server::new().await;
    let id = server.create("slides").await;
    let mut deck = server.page_ids(id).await;
    while deck.len() < 6 {
        let res = server
            .post(
                &format!("/api/slides/{id}/pages"),
                json!({ "title": "new" }),
            )
            .await;
        assert!(res.status().is_success());
        deck = server.page_ids(id).await;
    }
    // The author swaps the first two and does not know about the rest.
    let order = [deck[1], deck[0]];
    let res = server
        .post(
            &format!("/api/slides/{id}/pages/reorder"),
            json!({ "pageIds": order }),
        )
        .await;
    assert!(res.status().is_success());
    let now = server.page_ids(id).await;
    assert_eq!(now, [deck[1], deck[2], deck[3], deck[4], deck[5], deck[0]]);
}

#[tokio::test]
async fn writes_to_an_unknown_worksheet_do_not_land_in_the_first_one() {
    let server = Server::new().await;
    let id = server.create("sheet").await;
    let path = format!("/api/sheets/{id}/cells");
    let write = |sheet_id: u64, cells: Value| {
        server.post(&path, json!({ "sheetId": sheet_id, "cells": cells }))
    };
    let good = write(1, json!([{ "a1": "A1", "raw": "mine" }])).await;
    assert!(good.status().is_success());
    let lost = write(77, json!([{ "a1": "A1", "raw": "other" }])).await;
    assert_eq!(lost.status(), reqwest::StatusCode::NOT_FOUND);
    // A patch is applied completely or not at all.
    let bad = write(
        1,
        json!([{ "a1": "A1", "raw": "half" }, { "a1": "?", "raw": "" }]),
    )
    .await;
    assert_eq!(bad.status(), reqwest::StatusCode::BAD_REQUEST);

    let url = format!("{}/api/sheets/{id}", server.http);
    let book: Value = server
        .client
        .get(url)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cells = book["sheets"][0]["cells"].as_array().unwrap();
    let a1 = cells.iter().find(|c| c["a1"] == "A1").unwrap();
    assert_eq!(a1["raw"], "mine");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_banner_from_older_versions_becomes_part_of_the_shared_text() {
    let server = Server::new().await;
    let banner = |content: &DocContent| content.markdown.matches("Read me first").count();
    let text = "First.\n\nSecond.";
    // The first and the last document already have a history, the second has none.
    let docs = [
        server.doc_with(text).await,
        server.create("doc").await,
        server.doc_with(text).await,
    ];
    for content in &mut server.state.inner.write().await.snapshot.doc_contents {
        if docs.contains(&content.doc_id) {
            content.markdown = text.into();
            content.callout = Some("Read me first".into());
        }
    }

    for doc_id in [docs[0], docs[1]] {
        let mut editor = Editor::open(&server, doc_id).await;
        editor.settle().await;
        let content = server.content(doc_id).await;
        assert_eq!((banner(&content), &content.callout), (1, &None));
        assert!(content.markdown.starts_with("> [!NOTE] Read me first"));
        assert!(
            content.markdown.ends_with("Second."),
            "{}",
            content.markdown
        );
    }
    // Somebody who still knows it as a separate field saves the text only.
    let saved = server.put(docs[2], "First, edited.\n\nSecond.").await;
    assert_eq!((banner(&saved), &saved.callout), (1, &None));
    assert!(saved.markdown.contains("First, edited."));
}
