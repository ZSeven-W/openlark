//! Changes from other people arriving while this user edits.

use jian_ui::prelude::*;
use jian_ui::TestAppContext;
use openlark_core::model::NavModule;
use openlark_ooxml::markdown::{parse_markdown, to_markdown};
use openlark_ui::block_editor::{serialize_blocks_to_markdown, BlockKind, DocBlock};
use openlark_ui::OpenLarkAppView;

struct Editor {
    cx: TestAppContext,
    view: Entity<OpenLarkAppView>,
}

impl Editor {
    /// Opens a document with the given content, as the server would send it.
    fn open(markdown: &str) -> Self {
        let mut cx = TestAppContext::new(1280.0, 800.0);
        let view = OpenLarkAppView::spawn(&mut cx.app, None);
        let mut editor = Editor { cx, view };
        editor.update(|v, _| {
            v.switch_module(NavModule::Doc);
            let id = v.active_doc_id;
            let content = v
                .snapshot
                .doc_contents
                .iter_mut()
                .find(|c| c.doc_id == id)
                .unwrap();
            content.markdown = markdown.to_string();
            content.callout = None;
            v.load_active_doc_blocks();
        });
        editor.receive(markdown);
        editor
    }

    fn update<R>(
        &mut self,
        f: impl FnOnce(&mut OpenLarkAppView, &mut Context<OpenLarkAppView>) -> R,
    ) -> R {
        self.view.update(&mut self.cx.app, f)
    }

    /// The shared document now reads `markdown`. Returns whether the screen changed.
    fn receive(&mut self, markdown: &str) -> bool {
        let shared = to_markdown(&parse_markdown(markdown));
        self.update(|v, cx| v.apply_shared_doc(&shared, cx))
    }

    fn texts(&mut self) -> Vec<String> {
        self.update(|v, _| v.doc_blocks.iter().map(|b| b.text.clone()).collect())
    }

    /// Replaces the text of a block, as one undoable step.
    fn write(&mut self, index: usize, text: &str) {
        self.update(|v, cx| {
            v.push_doc_undo();
            v.doc_blocks[index].text = text.into();
            v.sync_doc_blocks_to_snapshot(cx);
        });
        self.sent();
    }

    /// The server has everything on screen.
    fn sent(&mut self) {
        self.update(|v, _| v.mark_doc_shared(&serialize_blocks_to_markdown(&v.doc_blocks)));
    }

    fn undo(&mut self) -> Vec<String> {
        self.update(|v, cx| v.doc_undo(cx));
        self.texts()
    }

    fn redo(&mut self) -> Vec<String> {
        self.update(|v, cx| v.doc_redo(cx));
        self.texts()
    }
}

#[test]
fn remote_changes_leave_caret_focus_and_empty_blocks_alone() {
    let mut e = Editor::open("alpha\n\nbravo charlie\n\ndelta");
    let id = e.update(|v, _| {
        let blank = DocBlock::new(9_000, BlockKind::Paragraph, "");
        v.doc_blocks.insert(2, blank);
        v.doc_blocks[1].caret = "bravo".len();
        v.active_block_id = Some(v.doc_blocks[1].id);
        v.doc_blocks[1].id
    });
    assert!(e.receive("new first line\n\nalpha\n\nwell, bravo charlie!\n\ndelta"));
    assert_eq!(
        e.texts(),
        [
            "new first line",
            "alpha",
            "well, bravo charlie!",
            "",
            "delta"
        ]
    );
    e.update(|v, _| {
        assert_eq!(v.active_block_id, Some(id));
        assert_eq!(v.doc_blocks[2].id, id);
        assert_eq!(v.doc_blocks[2].caret, "well, bravo".len());
        assert_eq!(v.doc_blocks[3].id, 9_000);
    });
}

#[test]
fn edits_that_were_not_sent_yet_survive_a_remote_change() {
    let mut e = Editor::open("one two three\n\nsecond");
    e.update(|v, _| v.doc_blocks[0].text = "one TWO three".into());
    e.receive("one two three four\n\nsecond\n\nthird");
    assert_eq!(e.texts(), ["one TWO three four", "second", "third"]);
}

#[test]
fn deleting_the_focused_block_does_not_move_the_caret_into_another_one() {
    let mut e = Editor::open("first\n\nsecond\n\nthird");
    e.update(|v, _| v.active_block_id = Some(v.doc_blocks[1].id));
    e.receive("first\n\nthird");
    assert_eq!(e.texts(), ["first", "third"]);
    assert_eq!(e.update(|v, _| v.active_block_id), None);
}

#[test]
fn the_servers_notation_is_neither_shown_nor_an_edit() {
    let text = "# snake_case #1\n\n- a_b [x] $5!\n\nx < y > z | w";
    let mut e = Editor::open(text);
    let before = e.texts();
    assert_eq!(before, ["snake_case #1", "a_b [x] $5!", "x < y > z | w"]);
    assert!(!e.receive(text));
    e.receive(&format!("{text}\n\nmore_text"));
    assert_eq!(e.texts()[..3], before);
    assert_eq!(e.texts()[3], "more_text");
}

#[test]
fn every_kind_of_block_survives_a_remote_change_elsewhere() {
    let mut e = Editor::open("start");
    let before = e.update(|v, cx| {
        for (i, kind) in BlockKind::ALL.into_iter().enumerate() {
            let text = if kind.is_rich() { "" } else { "some text" };
            v.doc_blocks.push(DocBlock::new(100 + i as u64, kind, text));
        }
        v.sync_doc_blocks_to_snapshot(cx);
        serialize_blocks_to_markdown(&v.doc_blocks)
    });
    e.sent();
    e.receive(&format!("{before}\n\nthe end"));
    let after = e.update(|v, _| serialize_blocks_to_markdown(&v.doc_blocks));
    assert_eq!(after, format!("{before}\n\nthe end"));
}

#[test]
fn undo_takes_back_only_the_own_edits() {
    let mut e = Editor::open("one\n\ntwo\n\nthree");
    e.write(0, "one mine");
    e.write(2, "three mine");
    e.receive("one mine\n\ntwo, theirs\n\nthree mine, theirs\n\nfour, theirs");
    assert_eq!(
        e.undo(),
        ["one mine", "two, theirs", "three, theirs", "four, theirs"]
    );
    assert_eq!(
        e.undo(),
        ["one", "two, theirs", "three, theirs", "four, theirs"]
    );
    assert_eq!(
        e.redo(),
        ["one mine", "two, theirs", "three, theirs", "four, theirs"]
    );
    assert_eq!(
        e.redo(),
        [
            "one mine",
            "two, theirs",
            "three mine, theirs",
            "four, theirs"
        ]
    );
}

#[test]
fn undo_never_crosses_documents() {
    let mut e = Editor::open("the first document");
    e.write(0, "the first document, edited");
    let other = e.update(|v, _| {
        let active = v.active_doc_id;
        let docs = &v.snapshot.docs;
        let other = docs
            .iter()
            .find(|d| d.kind == "doc" && d.id != active && !d.trashed);
        other.unwrap().id
    });
    e.update(|v, cx| v.open_doc(other, cx));
    let before = e.texts();
    assert_eq!(e.undo(), before);
}

#[test]
fn undo_in_a_sheet_spares_cells_others_changed() {
    let mut e = Editor::open("");
    e.update(|v, cx| {
        v.switch_module(NavModule::Sheet);
        let cell = |v: &OpenLarkAppView| {
            let book = v
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == v.active_sheet_doc_id);
            book.unwrap().sheets[0].get_cell(1, 1).unwrap().raw.clone()
        };
        let original = cell(v);
        let type_value =
            |v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>, text: &str| {
                v.select_sheet_cell(1, 1, true, None, cx);
                v.sheet_edit_buf = text.into();
                v.commit_sheet_inline_edit(cx);
            };
        type_value(v, cx, "250");
        v.sheet_undo(cx);
        assert_eq!(cell(v), original);
        v.sheet_redo(cx);
        assert_eq!(cell(v), "250");

        let id = v.active_sheet_doc_id;
        let overwrite = |v: &mut OpenLarkAppView, text: &str| {
            let book = v
                .snapshot
                .sheets
                .iter_mut()
                .find(|s| s.doc_id == id)
                .unwrap();
            book.sheets[0].set_cell_raw(1, 1, text);
        };
        overwrite(v, "theirs");
        v.sheet_undo(cx);
        assert_eq!(cell(v), "theirs");

        // Leaving a cell without typing does not bring back what it contained before.
        v.select_sheet_cell(1, 1, true, None, cx);
        overwrite(v, "newer");
        v.commit_sheet_inline_edit(cx);
        assert_eq!(cell(v), "newer");
    });
}

#[test]
fn undo_in_a_base_keeps_the_work_of_others() {
    let mut e = Editor::open("");
    e.update(|v, _| {
        v.switch_module(NavModule::Base);
        let id = v.active_base_doc_id;
        let title = |v: &OpenLarkAppView, i: usize| {
            let table = v.snapshot.bases.iter().find(|b| b.doc_id == id).unwrap();
            table.records[i].title.clone()
        };
        let rename = |v: &mut OpenLarkAppView, i: usize, text: &str| {
            let table = v
                .snapshot
                .bases
                .iter_mut()
                .find(|b| b.doc_id == id)
                .unwrap();
            table.records[i].title = text.into();
        };
        let (first, second) = (title(v, 0), title(v, 1));
        v.push_base_undo();
        rename(v, 0, "mine 1");
        v.push_base_undo();
        rename(v, 1, "mine 2");
        v.push_base_undo();
        rename(v, 2, "mine 3");
        v.base_undo();
        v.base_undo();
        assert_eq!(
            (title(v, 0), title(v, 1)),
            ("mine 1".into(), second.clone())
        );
        rename(v, 1, "theirs");
        v.base_undo();
        assert_eq!((title(v, 0), title(v, 1)), (first, "theirs".into()));
    });
}

#[test]
fn a_banner_two_people_added_independently_appears_once() {
    let mut e = Editor::open("text");
    e.update(|v, _| {
        let id = v.active_doc_id;
        let content = v
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == id)
            .unwrap();
        content.callout = Some("banner".into());
        v.load_active_doc_blocks();
    });
    assert_eq!(e.texts(), ["banner", "text"]);
    e.receive("> [!NOTE] banner\n\ntext, edited");
    assert_eq!(e.texts(), ["banner", "text, edited"]);
}

#[cfg(feature = "native-http")]
mod live {
    use std::time::{Duration, Instant};

    use openlark_core::client::OpenLarkHttpClient;
    use openlark_core::model::{BaseStatus, PatchBaseRecordRequest};

    use super::*;

    /// A server in this process. It stops together with the test.
    fn serve() -> String {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async move {
                let app = openlark_server::build_router(openlark_server::AppState::new_memory());
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                tx.send(listener.local_addr().unwrap()).unwrap();
                axum::serve(listener, app).await.unwrap();
            });
        });
        format!(
            "http://{}",
            rx.recv_timeout(Duration::from_secs(10)).unwrap()
        )
    }

    fn connect(url: &str) -> Editor {
        let mut cx = TestAppContext::new(1280.0, 800.0);
        let view = OpenLarkAppView::spawn(&mut cx.app, Some(url.to_string()));
        let mut editor = Editor { cx, view };
        editor.wait("connection", |v| v.is_live());
        editor
    }

    impl Editor {
        fn wait(&mut self, what: &str, done: impl Fn(&OpenLarkAppView) -> bool) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !self.update(|v, cx| {
                v.poll_remote_sync(cx);
                done(v)
            }) {
                if Instant::now() > deadline {
                    let texts = self.texts();
                    let (titles, sheets) =
                        self.update(|v, _| (titles(v), v.snapshot.sheets.clone()));
                    panic!("timeout: {what}\n{texts:#?}\n{titles:?}\n{sheets:?}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    fn cell(v: &OpenLarkAppView, row: usize, col: usize) -> String {
        let book = v
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == v.active_sheet_doc_id);
        let cell = book.unwrap().sheets[0].get_cell(row, col);
        cell.map(|c| c.raw.clone()).unwrap_or_default()
    }

    fn titles(v: &OpenLarkAppView) -> Vec<String> {
        let table = v
            .snapshot
            .bases
            .iter()
            .find(|b| b.doc_id == v.active_base_doc_id);
        table
            .unwrap()
            .records
            .iter()
            .map(|r| r.title.clone())
            .collect()
    }

    #[test]
    fn two_people_typing_into_one_paragraph_keep_every_key() {
        let url = serve();
        let (mut a, mut b) = (connect(&url), connect(&url));
        let text = |v: &OpenLarkAppView| serialize_blocks_to_markdown(&v.doc_blocks);
        let original = a.update(|v, _| v.doc_blocks[0].text.clone());
        for i in 0..20 {
            // Neither waits for the other.
            a.update(|v, cx| {
                v.poll_remote_sync(cx);
                v.doc_blocks[0].text.insert(i, (b'a' + i as u8) as char);
                v.sync_doc_blocks_to_snapshot(cx);
            });
            b.update(|v, cx| {
                v.poll_remote_sync(cx);
                v.doc_blocks[0].text.push((b'A' + i as u8) as char);
                v.sync_doc_blocks_to_snapshot(cx);
            });
        }
        let expected = format!("abcdefghijklmnopqrst{original}ABCDEFGHIJKLMNOPQRST");
        a.wait("text of a", |v| v.doc_blocks[0].text == expected);
        b.wait("text of b", |v| v.doc_blocks[0].text == expected);
        let (left, right) = (a.update(|v, _| text(v)), b.update(|v, _| text(v)));
        assert_eq!(left, right);
    }

    #[test]
    fn sheet_undo_reaches_everybody() {
        let url = serve();
        let (mut a, mut b) = (connect(&url), connect(&url));
        let original = a.update(|v, _| cell(v, 1, 1));
        a.update(|v, cx| {
            v.switch_module(NavModule::Sheet);
            v.select_sheet_cell(1, 1, true, None, cx);
            v.sheet_edit_buf = "777".into();
            v.commit_sheet_inline_edit(cx);
        });
        b.wait("edit", |v| cell(v, 1, 1) == "777");
        a.update(|v, cx| v.sheet_undo(cx));
        b.wait("undo", |v| cell(v, 1, 1) == original);
        a.update(|v, cx| v.sheet_redo(cx));
        b.wait("redo", |v| cell(v, 1, 1) == "777");
    }

    /// Passes connections on to `target` until it is told to stop doing so.
    struct Cable {
        url: String,
        plugged: tokio::sync::watch::Sender<bool>,
        _rt: tokio::runtime::Runtime,
    }

    impl Cable {
        fn new(target: &str) -> Self {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let listener = rt
                .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
                .unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let target = target.trim_start_matches("http://").to_string();
            let (plugged, on) = tokio::sync::watch::channel(true);
            rt.spawn(async move {
                while let Ok((mut near, _)) = listener.accept().await {
                    let (mut on, target) = (on.clone(), target.clone());
                    tokio::spawn(async move {
                        if !*on.borrow_and_update() {
                            return;
                        }
                        let Ok(mut far) = tokio::net::TcpStream::connect(target).await else {
                            return;
                        };
                        tokio::select! {
                            _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                            _ = on.changed() => {}
                        }
                    });
                }
            });
            Cable {
                url,
                plugged,
                _rt: rt,
            }
        }
    }

    #[test]
    fn work_done_offline_arrives_after_the_connection_returns() {
        let url = serve();
        let cable = Cable::new(&url);
        let (mut a, mut b) = (connect(&cable.url), connect(&url));
        cable.plugged.send(false).unwrap();
        a.wait("interruption", |v| !v.is_live());

        let sheets = |v: &OpenLarkAppView| {
            let book = v
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == v.active_sheet_doc_id);
            book.unwrap().sheets.clone()
        };
        let count = a.update(|v, _| sheets(v).len());
        a.update(|v, cx| {
            v.doc_blocks[0].text.insert_str(0, "offline ");
            v.sync_doc_blocks_to_snapshot(cx);
            v.switch_module(NavModule::Sheet);
            v.select_sheet_cell(1, 1, false, None, cx);
            v.apply_sheet_formula("111", cx);
            // A new worksheet with content, and a new record that changes again.
            v.add_worksheet_tab(cx);
            v.select_sheet_cell(0, 0, true, None, cx);
            v.sheet_edit_buf = "in new sheet".into();
            v.commit_sheet_inline_edit(cx);
            v.switch_module(NavModule::Base);
            v.add_base_record_with_title("made offline", cx);
            let table = v
                .snapshot
                .bases
                .iter()
                .find(|t| t.doc_id == v.active_base_doc_id);
            let id = table.unwrap().records.last().unwrap().id;
            v.start_edit_base_cell(id, "title", None);
            v.base_edit_buf = "made offline, renamed".into();
            v.commit_base_inline_edit();
        });
        // Meanwhile somebody else works on.
        b.update(|v, cx| {
            v.switch_module(NavModule::Sheet);
            v.select_sheet_cell(2, 1, false, None, cx);
            v.apply_sheet_formula("222", cx);
            v.add_worksheet_tab(cx);
            v.add_base_record_with_title("theirs", cx);
        });

        cable.plugged.send(true).unwrap();
        let complete = |v: &OpenLarkAppView| {
            let titles = titles(v);
            let sheets = sheets(v);
            let new_cell = |i: usize| sheets.get(i)?.get_cell(0, 0).map(|c| c.raw.clone());
            v.doc_blocks[0].text.starts_with("offline ")
                && (cell(v, 1, 1), cell(v, 2, 1)) == ("111".into(), "222".into())
                && sheets.len() == count + 2
                && new_cell(count + 1).as_deref() == Some("in new sheet")
                && titles.ends_with(&["theirs".into(), "made offline, renamed".into()])
        };
        a.wait("everything at a", complete);
        b.wait("everything at b", complete);
        assert_eq!(a.update(|v, _| sheets(v)), b.update(|v, _| sheets(v)));

        // The new worksheet has moved behind theirs, and undo still finds it.
        assert_eq!(a.update(|v, _| v.active_sheet_tab_idx), count + 1);
        a.update(|v, cx| {
            v.active_sheet_tab_idx = 0;
            v.sheet_undo(cx);
        });
        b.wait("undo", |v| {
            sheets(v)[count + 1]
                .get_cell(0, 0)
                .is_none_or(|c| c.raw.is_empty())
        });
    }

    #[test]
    fn worksheets_two_people_add_stay_apart() {
        let url = serve();
        let (mut a, mut b) = (connect(&url), connect(&url));
        let count = |v: &OpenLarkAppView| {
            let book = v
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == v.active_sheet_doc_id);
            book.unwrap().sheets.len()
        };
        let before = a.update(|v, _| count(v));
        for e in [&mut a, &mut b] {
            e.update(|v, cx| {
                v.switch_module(NavModule::Sheet);
                v.add_worksheet_tab(cx);
            });
        }
        let ids = |v: &OpenLarkAppView| {
            let book = v
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == v.active_sheet_doc_id);
            book.unwrap()
                .sheets
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>()
        };
        a.wait("both worksheets", |v| count(v) == before + 2);
        b.wait("both worksheets", |v| count(v) == before + 2);
        assert_eq!(a.update(|v, _| ids(v)), b.update(|v, _| ids(v)));
    }

    #[test]
    fn base_edits_and_undo_reach_everybody() {
        let url = serve();
        let (mut a, mut b) = (connect(&url), connect(&url));
        let original = a.update(|v, _| titles(v));
        let first = a.update(|v, _| {
            let table = v
                .snapshot
                .bases
                .iter()
                .find(|t| t.doc_id == v.active_base_doc_id);
            table.unwrap().records[0].id
        });
        a.update(|v, cx| {
            v.switch_module(NavModule::Base);
            // This field cannot be sent yet and must not be lost.
            v.start_edit_base_cell(first, "owner", None);
            v.base_edit_buf = "Nobody".into();
            v.commit_base_inline_edit();
            v.start_edit_base_cell(first, "title", None);
            v.base_edit_buf = "renamed".into();
            v.commit_base_inline_edit();
            v.add_base_record_with_title("added", cx);
        });
        let mut expected = original.clone();
        expected[0] = "renamed".into();
        expected.push("added".into());
        b.wait("edits", |v| titles(v) == expected);

        // Somebody else works on the same record.
        let base_id = b.update(|v, _| v.active_base_doc_id);
        let req = PatchBaseRecordRequest {
            status: Some(BaseStatus::Review),
            progress: Some(77),
            done: None,
            title: None,
        };
        let client = OpenLarkHttpClient::new(&url).unwrap();
        client.patch_base_record(base_id, first, &req).unwrap();
        a.wait("status", |v| {
            let table = v
                .snapshot
                .bases
                .iter()
                .find(|t| t.doc_id == base_id)
                .unwrap();
            table.records[0].progress == 77
        });

        a.update(|v, _| v.base_undo());
        expected.pop();
        assert_eq!(a.update(|v, _| titles(v)), expected);
        a.update(|v, _| v.base_undo());
        assert_eq!(a.update(|v, _| titles(v)), original);
        b.wait("undo", |v| titles(v) == original);
        a.update(|v, _| {
            let table = v
                .snapshot
                .bases
                .iter()
                .find(|t| t.doc_id == base_id)
                .unwrap();
            let rec = &table.records[0];
            assert_eq!((rec.owner.as_str(), rec.progress), ("Nobody", 77));
        });
    }
}
