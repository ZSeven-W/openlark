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
