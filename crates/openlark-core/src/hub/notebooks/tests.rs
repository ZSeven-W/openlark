use super::*;
use crate::{formats::SourceFile, hosted, Workspace};
use serde_json::json;

fn fixture() -> (WorkspaceSnapshot, String) {
    let mut s = hosted::workspace(None, "Jin".into(), "2026-01-01".into());
    let mut lib = Library::default();
    let key = lib.create("Roadmap", "team").unwrap();
    lib.create("External", "external").unwrap();
    lib.write(&mut s, 1).unwrap();
    (s, key)
}

#[test]
fn explicit_sources_filter_before_search_and_pin_without_bypassing_removal() {
    let (mut s, key) = fixture();
    let folder = project::add_item(&mut s, None, "Archive", "folder");
    let note = project::add_note(&mut s, Some(folder), "Approval", "owner: Mei\nBudget: 90");
    let other = project::add_note(&mut s, None, "Not selected", "Budget: 200");
    assert_eq!(list(&s, 1).len(), 2);
    assert!(recall(&s, 1, &key, "Budget", 5).is_empty());
    let mut lib = Library::read(&s, 1);
    let book = lib.get_mut(&key).unwrap();
    book.attach(&s, 1, note).unwrap();
    assert!(book.attach(&s, 1, note).is_err());
    let row = inspect(&s, 1, book).pop().unwrap();
    book.pin(&s, 1, &row.source, Some(&row.revision)).unwrap();
    lib.write(&mut s, 1).unwrap();
    let orig = recall(&s, 1, &key, "Budget", 10);
    assert_eq!(orig.len(), 1);
    assert_eq!(orig[0].audience, "team");
    assert_ne!(orig[0].doc_id, other);
    assert_eq!(orig[0].locator, "line:1");
    assert!(verify(&s, 1, &key, &orig[0]));
    assert!(current_refs(&s, 1, &key).contains(&(orig[0].id.clone(), orig[0].revision.clone())));
    s.doc_contents[0].markdown = "owner: Mei\nBudget: 110".into();
    assert!(recall(&s, 1, &key, "Budget", 10).is_empty());
    assert!(!verify(&s, 1, &key, &orig[0]));
    let fixed = &ask(&s, 1, &key, "Budget", 10).hits[0];
    assert!(fixed.stale && fixed.snippet.contains("90"));
    assert!(verify(&s, 1, &key, fixed));
    assert!(current_refs(&s, 1, &key).is_empty());
    assert!(latest(&s, 1, &key, &fixed.id).is_none());
    lib.get_mut(&key)
        .unwrap()
        .pin(&s, 1, &row.source, None)
        .unwrap();
    lib.write(&mut s, 1).unwrap();
    assert_eq!(
        latest(&s, 1, &key, &fixed.id).unwrap().snippet,
        "Budget: 110"
    );
    for _ in 0..2 {
        lib.get_mut(&key).unwrap().toggle_folder("Archive").unwrap();
        lib.write(&mut s, 1).unwrap();
        assert_eq!(
            recall(&s, 1, &key, "Budget", 10).is_empty(),
            !lib.books[0].excluded.is_empty()
        );
    }
    s.docs[0].trashed = true;
    assert!(recall(&s, 1, &key, "Budget", 5).is_empty());
    assert!(!verify(&s, 1, &key, fixed));
    s.workspaces.push(Workspace {
        id: 2,
        name: "Second".into(),
        owner_id: 1,
    });
    assert!(recall(&s, 2, "", "Budget", 5).is_empty());
    assert!(list(&s, 2).is_empty());
}

fn file(path: &str, raw: &str) -> SourceFile {
    SourceFile {
        path: path.into(),
        data: raw.as_bytes().to_vec(),
    }
}

#[test]
fn captions_web_and_code_keep_exact_locators_and_original_bytes() {
    let (mut s, key) = fixture();
    let inputs=[
        file("Planning/meeting.mp4","local media bytes"),
        file("Planning/meeting.srt","1\n00:01:16,295 --> 00:01:20,833\nCapacity is 50 seats\n\n2\n00:01:21,100 --> 00:01:23,200\nNext release\n"),
        file("research.html","<html><body><p>Transformer target value</p></body></html>"),
        file("gate.rs","// example\npub fn check_scope() {}"),
        file("Permit.md","Internal policy\napproval: pending")
    ];
    let r = add_files(&mut s, 1, &key, &inputs).unwrap();
    assert_eq!(r.added, 5);
    assert!(r.warnings.is_empty());
    assert_eq!(add_files(&mut s, 1, &key, &inputs).unwrap().duplicates, 5);
    let ev = recall(&s, 1, &key, "Capacity", 4)
        .into_iter()
        .find(|r| r.kind == "transcript")
        .unwrap();
    assert_eq!(ev.locator, "time:76295:80833:0");
    let (edition, at) = paragraph(&s, 1, &key, &ev).unwrap();
    assert_eq!(at, 0);
    assert!(source_data(&s, 1, &edition).is_some());
    assert_eq!(recall(&s, 1, &key, "Transformer", 3)[0].kind, "web");
    let code = &recall(&s, 1, &key, "check_scope", 5)[0];
    assert_eq!(code.kind, "code");
    assert_eq!(code.locator, "line:1");
    assert_eq!(recall(&s, 1, &key, "approval", 5)[0].kind, "markdown");
    assert!(add_files(&mut s, 1, &key, &[file("../secrets.md", "bad")]).is_err());
    let mut changed = ev.clone();
    changed.snippet = "Invented content".into();
    assert!(!verify(&s, 1, &key, &changed));
}

#[test]
fn indexed_pdf_uses_page_tree_order_and_recognition_requires_matching_version() {
    let (mut s, key) = fixture();
    let pdf=file("brief.pdf","%PDF-1.7\n1 0 obj <</Type/Catalog/Pages 2 0 R>> endobj\n2 0 obj <</Type/Pages/Kids [5 0 R 3 0 R]/Count 2>> endobj\n3 0 obj <</Type/Page/Contents 4 0 R>> endobj\n4 0 obj <<>>stream\nBT (budget amount) Tj ET\nendstream\nendobj\n5 0 obj <</Type/Page /Contents 6 0 R>> endobj\n6 0 obj <<>>stream\nBT (first passage) Tj ET\nendstream\nendobj\n%%EOF");
    add_files(&mut s, 1, &key, &[pdf, file("scan.png", "scan")]).unwrap();
    let hits = recall(&s, 1, &key, "budget", 5);
    assert_eq!(hits[0].locator, "page:2:0");
    let book = Library::read(&s, 1);
    let scan = &book.books[0].sources[1];
    let result = json!({"pages":["Recognized text"]});
    assert!(recognize(&mut s, 1, &key, &scan.id, "invalid", &result).is_err());
    recognize(
        &mut s,
        1,
        &key,
        &scan.id,
        &scan.revisions[0].revision,
        &result,
    )
    .unwrap();
    assert_eq!(recall(&s, 1, &key, "Recognized", 5)[0].locator, "page:1:0");
    let mut lib = Library::read(&s, 1);
    let src = lib.get_mut(&key).unwrap().source(&scan.id).unwrap();
    src.included = false;
    let revision = src.revisions.last().unwrap().revision.clone();
    lib.write(&mut s, 1).unwrap();
    assert!(recognize(&mut s, 1, &key, &scan.id, &revision, &result).is_err());
    assert!(recall(&s, 1, &key, "Recognized", 5).is_empty());
}

#[test]
fn disagreement_absence_and_refresh_preserve_manual_edits() {
    let (mut s, _) = fixture();
    project::add_note(&mut s, None, "Plan", "Budget: 900");
    project::add_note(&mut s, None, "Review", "Budget: 700");
    let mut a = ask(&s, 1, "", "Budget? Which telescope?", 5);
    assert_eq!(a.conflicts.len(), 1);
    assert_eq!(a.unknown.len(), 1);
    assert!(ask(&s, 1, "", "How is the telescope?", 5).hits.is_empty());
    let saved = save_note(&mut s, 1, "", &a, None).unwrap();
    s.doc_contents
        .last_mut()
        .unwrap()
        .markdown
        .push_str("\nPersonal annotation");
    s.doc_contents[0].markdown = "Budget: 500".into();
    assert!(save_note(&mut s, 1, "", &a, Some(saved)).is_err());
    a = ask(&s, 1, "", "Budget? Which telescope?", 5);
    assert_eq!(a.hits.len(), 2);
    save_note(&mut s, 1, "", &a, Some(saved)).unwrap();
    assert!(s
        .doc_contents
        .last()
        .unwrap()
        .markdown
        .ends_with("Personal annotation"));
    s.doc_contents.last_mut().unwrap().markdown = "Edited manually".into();
    assert!(save_note(&mut s, 1, "", &a, Some(saved)).is_err());
    let id = assign_gap(&mut s, 1, "Telescope schedule", "Mei").unwrap();
    assert!(s
        .doc_contents
        .iter()
        .find(|v| v.doc_id == id)
        .unwrap()
        .markdown
        .contains("[ ] @Mei"));
}

#[test]
fn import_is_staged_accounted_and_cancellable_without_partial_writes() {
    let (mut s, key) = fixture();
    let files = (0..6)
        .map(|i| file(&format!("notes/n{i}.md"), &format!("Code branch {i}")))
        .collect::<Vec<_>>();
    let mut partial = ImportTask::begin(&s, 1, &key, files.clone()).unwrap();
    assert!(!partial.advance());
    assert_eq!(partial.progress(), (4, 6));
    let before = s.clone();
    assert!(partial.commit(&mut s, None).is_err());
    assert_eq!(s, before);
    let mut limited = ImportTask::begin(&s, 1, &key, files.clone()).unwrap();
    while !limited.advance() {}
    assert!(limited.commit(&mut s, Some(0)).is_err());
    assert_eq!(s, before);
    let report = add_files(&mut s, 1, &key, &files).unwrap();
    assert_eq!(report.added, 6);
    let mut lib = Library::read(&s, 1);
    let edition = lib.books[0].sources[0].revisions[0].clone();
    assert!(source_data(&s, 1, &edition).is_some());
    lib.books[0].sources.clear();
    lib.write(&mut s, 1).unwrap();
    assert!(source_data(&s, 1, &edition).is_none());
}

#[test]
fn sheet_and_board_citations_resolve_to_the_original_cells_and_nodes() {
    let mut s = crate::seed::default_snapshot();
    let sheet = s.sheets.first_mut().unwrap();
    let cell = sheet.sheets[0].cells.first_mut().unwrap();
    cell.raw = "zebra-107".into();
    cell.computed = cell.raw.clone();
    let locator = format!("cell:0:{}:{}", cell.row, cell.col);
    let node = &mut s.boards[0].nodes[0];
    node.label = "otter-431".into();
    let node_loc = format!("node:{}", node.id);
    let workspace = s.workspaces[0].id;
    for (word, loc) in [("zebra", locator), ("otter", node_loc)] {
        let hit = recall(&s, workspace, "", word, 1).pop().unwrap();
        assert_eq!(hit.locator, loc);
        assert!(verify(&s, workspace, "", &hit));
    }
}

#[test]
fn followup_task_links_the_question_and_syncs_back_to_its_source() {
    let (mut s, key) = fixture();
    let answer = ask(&s, 1, &key, "Deployment manager?", 4);
    let before = s.clone();
    assert!(assign(&mut s, 1, &key, &answer, "Jin", "bad date").is_err());
    assert_eq!(s, before);
    let gap = assign(&mut s, 1, &key, &answer, "Jin", "2030-05-03").unwrap();
    assert_eq!(
        assign(&mut s, 1, &key, &answer, "Jin", "2030-05-03")
            .unwrap()
            .task,
        gap.task
    );
    let task = gap.current(&s, 1).unwrap();
    assert_eq!(task.row.owner, "Jin");
    assert_eq!(task.row.due_date, "2030-05-03");
    assert_eq!(task.track.origin.as_ref().unwrap().doc, gap.doc);
    assert!(recall(&s, 1, "", "Deployment manager", 5).is_empty());
    crate::automation::set_done(
        &mut s,
        crate::automation::Scope::root(1),
        &task,
        true,
        "2030-05-03",
    )
    .unwrap();
    assert!(s
        .doc_contents
        .iter()
        .find(|d| d.doc_id == gap.doc)
        .unwrap()
        .markdown
        .starts_with("- [x] @Jin "));
    assert!(gap.current(&s, 1).unwrap().row.done);
}

#[test]
fn sentences_retain_their_source_locator_and_report_version_drift() {
    let (mut s, key) = fixture();
    let id = project::add_note(&mut s, None, "计划", "会议时间未定。项目预算为三万元。");
    let mut lib = Library::read(&s, 1);
    lib.get_mut(&key).unwrap().attach(&s, 1, id).unwrap();
    lib.write(&mut s, 1).unwrap();
    let hit = &recall(&s, 1, &key, "预算", 2)[0];
    assert_eq!(hit.snippet, "项目预算为三万元。");
    assert!(hit.locator.starts_with("line:0@"));
    assert!(!inspect(&s, 1, lib.get(&key).unwrap())[0].needs_review());
    s.doc_contents[0].markdown = "预算待核对".into();
    assert!(inspect(&s, 1, lib.get(&key).unwrap())[0].needs_review());
    assert!(!verify(&s, 1, &key, hit));
}

#[test]
fn policy_differences_preserve_each_source_and_disappear_after_exclusion() {
    let (mut s, key) = fixture();
    add_files(
        &mut s,
        1,
        &key,
        &[
            file("plan.md", "访客可以下载报表。"),
            file("review.md", "访客不得下载报表。"),
        ],
    )
    .unwrap();
    let answer = ask(&s, 1, &key, "访客下载报表", 8);
    assert_eq!(answer.conflicts.len(), 1);
    let c = &answer.conflicts[0];
    for i in [c.left, c.right] {
        let e = &answer.hits[i];
        let (edition, slot) = paragraph(&s, 1, &key, e).unwrap();
        assert_eq!(edition.path, e.title);
        assert_eq!(edition.rows[slot].text, e.snippet);
    }
    assert_ne!(answer.hits[c.left].title, answer.hits[c.right].title);
    let mut lib = Library::read(&s, 1);
    lib.get_mut(&key).unwrap().sources[0].included = false;
    lib.write(&mut s, 1).unwrap();
    let narrower = ask(&s, 1, &key, "访客下载报表", 8);
    assert_eq!(narrower.hits.len(), 1);
    assert!(narrower.conflicts.is_empty());
}
