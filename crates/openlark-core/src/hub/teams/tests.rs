use super::*;
use crate::{hosted, project};
use serde_json::json;

fn sample() -> (WorkspaceSnapshot, Membership, u64, u64) {
    let mut s = hosted::workspace(None, "User".into(), "2026".into());
    let root = project::add_item(&mut s, None, "Project", "folder");
    let nested = project::add_item(&mut s, Some(root), "Nested", "folder");
    let doc = project::add_note(&mut s, Some(nested), "A", "Private test body");
    project::add_note(&mut s, None, "Sibling", "Private test body");
    let m = Membership::invite(
        "grant".into(),
        "1".into(),
        "2".into(),
        1,
        &Share {
            folder: root,
            role: Role::Read,
            days: 1,
            offline: false,
        },
        &s,
        100,
    )
    .unwrap();
    (s, m, root, doc)
}

#[test]
fn rename_does_not_grant_or_remove_access_but_move_and_trash_do() {
    let (mut s, mut m, root, doc) = sample();
    let accept = Operation::Accept {
        id: m.id.clone(),
        generation: 1,
    };
    assert_eq!(m.update("3", &accept, None, 100), Err(Error::Forbidden));
    assert_eq!(m.preview("2", &s, 100, doc).unwrap_err(), Error::Forbidden);
    assert!(!m.update("2", &accept, None, 100).unwrap());
    assert_eq!(m.browse("2", &s, 101, "private").unwrap().len(), 1);
    let index = s.docs.iter().position(|d| d.id == root).unwrap();
    s.docs[index].title = "Renamed".into();
    s.docs[index].creator_name = "Another".into();
    assert_eq!(m.preview("2", &s, 101, doc).unwrap().offline_until, 0);
    assert!(m.preview("2", &s, 86500, doc).is_err());
    s.docs[index].trashed = true;
    assert!(m.preview("2", &s, 101, doc).is_err());
    s.docs[index].trashed = false;
    s.docs[index].parent_id = Some(root);
    assert!(m.preview("2", &s, 101, doc).is_err());
    s.docs[index].parent_id = None;
    s.docs.iter_mut().find(|d| d.id == doc).unwrap().parent_id = None;
    assert!(m.preview("2", &s, 101, doc).is_err());
}

#[test]
fn writes_require_live_role_and_matching_revision() {
    let (mut s, mut m, root, doc) = sample();
    m.update(
        "2",
        &Operation::Accept {
            id: m.id.clone(),
            generation: 1,
        },
        None,
        102,
    )
    .unwrap();
    for (role, generation) in [(Role::Read, 2), (Role::Comment, 3), (Role::Edit, 4)] {
        let p = m.preview("2", &s, 103, doc).unwrap();
        let change = Operation::Edit {
            id: m.id.clone(),
            generation,
            doc,
            revision: p.revision,
            body: "Revised".into(),
        };
        let comment = Operation::Comment {
            id: m.id.clone(),
            generation,
            doc,
            revision: p.revision,
            body: "Noted".into(),
            review: String::new(),
        };
        if role == Role::Edit {
            assert_eq!(m.apply_change("2", &mut s, 103, &change, 0), Ok(doc));
            assert_eq!(
                m.apply_change("2", &mut s, 103, &change, 0),
                Err(Error::Conflict)
            );
            assert_eq!(m.preview("2", &s, 103, doc).unwrap().text, "Revised");
            assert_eq!(p.offline_until, 104 + 86400);
            break;
        }
        assert_eq!(
            m.apply_change("2", &mut s, 103, &change, 0),
            Err(Error::Forbidden)
        );
        assert_eq!(
            m.apply_change("2", &mut s, 103, &comment, 99).is_ok(),
            role == Role::Comment
        );
        let share = Operation::Share {
            id: m.id.clone(),
            generation,
            share: Share {
                folder: root,
                role: if role == Role::Read {
                    Role::Comment
                } else {
                    Role::Edit
                },
                days: 30,
                offline: true,
            },
        };
        assert_eq!(m.update("2", &share, Some(&s), 104), Err(Error::Forbidden));
        m.update("1", &share, Some(&s), 104).unwrap();
        assert_eq!(
            m.apply_change("2", &mut s, 105, &change, 0),
            Err(Error::Conflict)
        );
    }
}

#[test]
fn migrate_knowledge_without_grants_or_credentials() {
    use crate::continuity::{apply, Inspection, RestoreMode, MAX_TOTAL};
    let (mut s, _, _, _) = sample();
    let target = hosted::workspace(None, "new".into(), "2026".into());
    for area in [
        "notebooks",
        "notebookfiles",
        "studio",
        "evolution",
        "quality",
        "media",
        "codegraph",
        "teams",
        "teamreviews",
        "teamdrafts",
        "agents",
    ] {
        s.projects.insert(
            format!("hub:1:{area}"),
            json!({"note":"text","grant":"old","nested":[{"apiKey":"old","receipt":"passed"}]}),
        );
    }
    let packed = Inspection {
        snapshot: s,
        files: vec![],
        fingerprint: "test".into(),
        used: 0,
        limit: MAX_TOTAL,
        revision: 0,
    };
    let restored = apply(
        &target,
        &packed,
        None,
        RestoreMode::Migrate,
        &BTreeMap::new(),
    )
    .unwrap();
    assert!(!restored.projects.contains_key("hub:1:agents"));
    assert!(!restored.projects.contains_key("hub:1:teams"));
    assert!(!restored.projects.contains_key("hub:1:teamreviews"));
    assert!(!restored.projects.contains_key("hub:1:teamdrafts"));
    for area in [
        "notebooks",
        "notebookfiles",
        "studio",
        "evolution",
        "quality",
        "media",
        "codegraph",
    ] {
        let value = &restored.projects[&format!("hub:1:{area}")];
        assert_eq!(value["note"], "text");
        assert_eq!(value["nested"][0]["receipt"], "passed");
        assert!(!value.to_string().contains("old"));
    }
}

#[test]
fn untrusted_restore_keeps_provenance_without_authority_or_local_cache() {
    use crate::hub::evolution::{read, Rollout, Stage};
    let (mut s, _, _, _) = sample();
    s.projects.insert("hub:1:evolution".into(),json!({
        "lessons":[{"stage":"Enabled","verifiedBy":1,"goal":"retained","refs":[["id","revision"]]}],
        "patches":[{"state":"Canary","approved_by":1,"approved_at":10,"percent":70},{"state":"Live","approved_by":1,"percent":100}]
    }));
    s.projects
        .insert("hub:1:media".into(), json!({"known":{"private":true}}));
    s.projects.insert(
        "hub:1:notebooks".into(),
        json!({"books":[{"scope":"external","name":"test"}]}),
    );
    s.projects
        .insert("hub:1:studio".into(), json!([{"audience":"Client"}]));
    s.projects.insert(
        "hub:1:experience".into(),
        json!({"receipts":[{"decision":"approved","approval":"private","percent":100}]}),
    );
    s.projects.insert(
        "hub:1:quality".into(),
        json!({"events":[{"accepted":true}],"cache":"private"}),
    );
    crate::continuity::reset_grants(&mut s).unwrap();
    let ledger = read(&s, 1);
    assert_eq!(ledger.lessons[0].goal, "retained");
    assert_eq!(ledger.lessons[0].stage, Stage::Candidate);
    assert!(ledger.lessons[0].verified_by.is_none());
    assert_eq!(ledger.lessons[0].refs.len(), 1);
    assert_eq!(ledger.patches.len(), 2);
    for p in ledger.patches {
        assert!(p.state == Rollout::Draft && p.approved_by.is_none() && p.percent == 0);
    }
    assert_eq!(s.projects["hub:1:media"], json!({}));
    assert_eq!(s.projects["hub:1:quality"], json!({}));
    assert_eq!(s.projects["hub:1:studio"][0]["audience"], "Research");
    assert_eq!(
        s.projects["hub:1:notebooks"]["books"][0]["scope"],
        "private"
    );
    assert_eq!(
        s.projects["hub:1:experience"]["receipts"][0]["decision"],
        "historical"
    );
    let before = s.projects.clone();
    sanitize_hub(&mut s);
    assert_eq!(s.projects, before);
}

#[test]
fn structured_discussion_is_bound_to_live_projection_folder_and_role() {
    let (mut s, mut m, root, note) = sample();
    let nested = s
        .docs
        .iter()
        .find(|d| d.id == note)
        .unwrap()
        .parent_id
        .unwrap();
    let doc = project::add_item(&mut s, Some(nested), "Campaign", "sheet");
    let mut ws = crate::Worksheet {
        id: 7,
        title: "private tab".into(),
        rows: 3,
        cols: 5,
        cells: Vec::new(),
    };
    ws.set_cell_raw(1, 2, "private formula");
    ws.cells[0].computed = "private computed value".into();
    s.sheets.push(crate::SheetWorkbook {
        doc_id: doc,
        title: "private workbook".into(),
        revision: 7,
        sheets: vec![ws],
    });
    m.accepted = true;
    m.folders[0].role = Role::Edit;
    m.folders[0].offline_until = 1000;
    let p = m.preview("2", &s, 101, doc).unwrap();
    assert!(!serde_json::to_string(&p).unwrap().contains("private"));
    assert_eq!(p.offline_until, 0);
    assert_eq!(p.role, Role::Comment);
    assert!(!p.review.is_empty());
    let post = |member: &Membership| Operation::Comment {
        id: member.id.clone(),
        generation: member.generation,
        doc,
        revision: p.revision,
        review: p.review.clone(),
        body: "Check the summary".into(),
    };
    let edit = Operation::Edit {
        id: m.id.clone(),
        generation: m.generation,
        doc,
        revision: p.revision,
        body: "write".into(),
    };
    assert_eq!(
        m.apply_change("2", &mut s, 101, &edit, 5),
        Err(Error::Forbidden)
    );
    let initial = s.sheets.clone();
    assert_eq!(m.apply_change("2", &mut s, 101, &post(&m), 5), Ok(doc));
    let mut peer = m.clone();
    peer.id = "peer".into();
    peer.member = "3".into();
    peer.folders[0].role = Role::Comment;
    assert_eq!(peer.preview("3", &s, 102, doc).unwrap().comments.len(), 1);
    assert_eq!(
        peer.apply_change("3", &mut s, 102, &post(&peer), 5),
        Ok(doc)
    );
    let comments = m.preview("2", &s, 103, doc).unwrap().comments;
    assert_eq!(comments.len(), 2);
    assert_ne!(comments[0].author_name, comments[1].author_name);
    assert_ne!(comments[0].id, comments[1].id);
    assert_eq!(initial, s.sheets);
    peer.folders[0].folder = nested;
    assert!(peer.preview("3", &s, 103, doc).unwrap().comments.is_empty());
    assert_eq!(
        peer.apply_change("3", &mut s, 103, &post(&peer), 5),
        Err(Error::Conflict)
    );
    peer.folders[0].folder = root;
    peer.folders[0].role = Role::Read;
    assert!(peer.preview("3", &s, 104, doc).unwrap().comments.is_empty());
    assert_eq!(
        peer.apply_change("3", &mut s, 104, &post(&peer), 5),
        Err(Error::Forbidden)
    );
    assert_eq!(
        m.apply_change("2", &mut s, 86501, &post(&m), 5),
        Err(Error::Forbidden)
    );
    s.sheets.last_mut().unwrap().revision += 1;
    assert!(m.preview("2", &s, 105, doc).unwrap().comments.is_empty());
    assert_eq!(
        m.apply_change("2", &mut s, 105, &post(&m), 5),
        Err(Error::Conflict)
    );
    let stale = post(&m);
    m.generation += 1;
    assert_eq!(
        m.apply_change("2", &mut s, 106, &stale, 5),
        Err(Error::Conflict)
    );
}

#[test]
fn whiteboards_and_presentations_expose_only_reviewable_counts() {
    let (mut s, mut m, root, _) = sample();
    let board = project::add_item(&mut s, Some(root), "Board", "board");
    let slides = project::add_item(&mut s, Some(root), "Deck", "slides");
    s.boards.push(crate::WhiteboardDoc {
        doc_id: board,
        title: "private".into(),
        revision: 2,
        nodes: vec![],
        edges: vec![],
    });
    s.slides.push(crate::SlideDeck {
        doc_id: slides,
        title: "private".into(),
        revision: 2,
        pages: vec![],
    });
    m.accepted = true;
    m.folders[0].role = Role::Comment;
    for doc in [board, slides] {
        let view = m.preview("2", &s, 105, doc).unwrap();
        assert!(!view.text.contains("private"));
        let op = Operation::Comment {
            id: m.id.clone(),
            generation: m.generation,
            doc,
            revision: view.revision,
            review: view.review,
            body: "Reviewed".into(),
        };
        assert_eq!(m.apply_change("2", &mut s, 106, &op, 1), Ok(doc));
        assert_eq!(m.preview("2", &s, 107, doc).unwrap().comments.len(), 1);
    }
    s.projects
        .insert("hub:1:studio".into(), json!({"unexpected":true}));
    assert!(m.browse("2", &s, 108, "").unwrap().is_empty());
}

#[test]
fn studio_native_review_and_return_require_the_exact_approved_projection() {
    use crate::hub::{
        notebooks as nb,
        studio::{Audience, Draft, Kind, Target},
    };
    let (mut s, mut member, root, _) = sample();
    member.accepted = true;
    member.folders[0].role = Role::Edit;
    let input = project::add_note(&mut s, None, "Private source title", "Budget: 700");
    let mut library = nb::Library::default();
    let key = library.create("Deliverables", "external").unwrap();
    library.get_mut(&key).unwrap().attach(&s, 1, input).unwrap();
    library.write(&mut s, 1).unwrap();
    let evidence = nb::recall(&s, 1, &key, "Budget", 4);
    assert_eq!(evidence.len(), 1);
    let d = Draft::build(&s, 1, &key, &evidence, Kind::Brief, Audience::Client, true);
    let p = d.project(&s, |e| nb::verify(&s, 1, &key, e)).unwrap();
    for target in [Target::Sheet, Target::Board, Target::Slides] {
        let doc = d
            .commit(&mut s, &p.fingerprint(), target, |s, e| {
                nb::verify(s, 1, &key, e)
            })
            .unwrap();
        s.docs.last_mut().unwrap().parent_id = Some(root);
        let visible = member.preview("2", &s, 105, doc).unwrap();
        assert!(visible.text.contains("700"), "{target:?}");
        assert!(!serde_json::to_string(&visible)
            .unwrap()
            .contains("Private source title"));
        let op = Operation::Propose {
            id: member.id.clone(),
            generation: member.generation,
            doc,
            revision: visible.revision,
            review: visible.review.clone(),
            body: "Budget revised to 720".into(),
        };
        let initial = (s.sheets.clone(), s.boards.clone(), s.slides.clone());
        member.folders[0].role = Role::Comment;
        assert_eq!(
            member.apply_change("2", &mut s, 106, &op, 1),
            Err(Error::Forbidden)
        );
        member.folders[0].role = Role::Read;
        assert!(member.preview("2", &s, 107, doc).unwrap().draft.is_none());
        member.folders[0].role = Role::Edit;
        assert_eq!(member.apply_change("2", &mut s, 108, &op, 1), Ok(doc));
        assert_eq!(
            member.apply_change("2", &mut s, 109, &op, 1),
            Err(Error::Conflict)
        );
        assert_eq!(
            initial,
            (s.sheets.clone(), s.boards.clone(), s.slides.clone())
        );
        let returned = member.returned("1", &s, 109);
        let changed = returned.iter().find(|v| v.doc == doc).unwrap();
        assert_eq!(
            changed.draft.as_ref().unwrap().text,
            "Budget revised to 720"
        );
        assert!(member.returned("3", &s, 109).is_empty());
        let mut peer = member.clone();
        peer.member = "3".into();
        peer.folders[0].role = Role::Comment;
        let peer_view = peer.preview("3", &s, 110, doc).unwrap();
        assert!(!peer_view.draft.unwrap().writable);
        let reply = Operation::Comment {
            id: peer.id.clone(),
            generation: peer.generation,
            doc,
            revision: peer_view.revision,
            review: peer_view.review,
            body: "Confirmed".into(),
        };
        assert_eq!(peer.apply_change("3", &mut s, 111, &reply, 1), Ok(doc));
        assert_eq!(member.preview("2", &s, 112, doc).unwrap().comments.len(), 1);
        match target {
            Target::Sheet => {
                s.sheets.last_mut().unwrap().sheets[0].cells[0].computed = "Secret".into()
            }
            Target::Board => s.boards.last_mut().unwrap().nodes[0].label = "Secret".into(),
            Target::Slides => s.slides.last_mut().unwrap().pages[0].notes = "Secret".into(),
            _ => unreachable!(),
        }
        let fallback = member.preview("2", &s, 113, doc).unwrap();
        assert!(fallback.draft.is_none() && fallback.comments.is_empty());
        assert!(!fallback.text.contains("Secret"));
        assert_eq!(
            member.apply_change("2", &mut s, 114, &op, 1),
            Err(Error::Forbidden)
        );
        assert!(member.returned("1", &s, 115).is_empty());
    }
    s.doc_contents
        .iter_mut()
        .find(|e| e.doc_id == input)
        .unwrap()
        .markdown = "Private replacement".into();
    let doc = s.docs.last().unwrap().id;
    assert_eq!(
        member.preview("2", &s, 117, doc).unwrap_err(),
        Error::Forbidden
    );
}
