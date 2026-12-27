use super::*;
fn blank() -> WorkspaceSnapshot {
    crate::hosted::workspace(None, "Receiver".to_string(), "2026".to_string())
}
fn sample() -> Inspection {
    let mut snapshot = blank();
    snapshot.user.name = "Sender".into();
    let id = crate::project::add_note(&mut snapshot, None, "Guide", "see /doc/1");
    assert!(id > 0);
    Inspection {
        snapshot,
        files: vec![],
        fingerprint: "fixture".into(),
        used: 0,
        limit: MAX_TOTAL,
        revision: 0,
    }
}

#[test]
fn owner_is_bound_to_live_account_and_target_must_be_empty() {
    let mut packed = sample();
    packed
        .snapshot
        .projects
        .insert("delivery".into(), serde_json::json!({"oldToken":"secret"}));
    let target = blank();
    let output = apply(
        &target,
        &packed,
        None,
        RestoreMode::Migrate,
        &BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(output.user, target.user);
    assert!(!output.projects.contains_key("delivery"));
    assert!(preview(&output, &packed, None, RestoreMode::Migrate).is_err());
    packed.snapshot.workspaces[0].owner_id = 12;
    assert!(preview(&target, &packed, None, RestoreMode::Migrate).is_err());
}
#[test]
fn restore_always_preserves_current_edits() {
    let packed = sample();
    let mut target = packed.snapshot.clone();
    target.doc_contents[0].markdown = "Current edits".into();
    let id = target.docs[0].id;
    for mode in [RestoreMode::Copy, RestoreMode::Replace] {
        let output = apply(&target, &packed, Some(id), mode, &BTreeMap::new()).unwrap();
        assert_eq!(output.docs.len(), 2);
        assert!(output
            .doc_contents
            .iter()
            .any(|c| c.markdown == "Current edits"));
        assert_eq!(
            output
                .doc_contents
                .iter()
                .find(|d| d.doc_id == id)
                .unwrap()
                .markdown,
            "Current edits"
        );
        assert!(output
            .doc_contents
            .iter()
            .any(|d| d.doc_id != id && d.markdown.starts_with("see ")));
        assert_ne!(output.docs[0].id, output.docs[1].id);
    }
}
#[test]
fn no_unsafe_file_or_unreviewed_blob() {
    let mut pack = sample();
    pack.files.push(FileItem {
        name: "../untitled".into(),
        size: 1,
        sha256: "0".repeat(64),
    });
    assert!(preview(&blank(), &pack, None, RestoreMode::Migrate).is_err());
    pack.files[0].name = "a.txt".into();
    pack.files[0].size = MAX_ATTACHMENT + 1;
    assert!(preview(&blank(), &pack, None, RestoreMode::Migrate).is_err());
    pack.files[0].size = 88;
    pack.used = MAX_TOTAL - 1;
    assert!(preview(&blank(), &pack, None, RestoreMode::Migrate).is_err());
    pack.used = 0;
    source_index(&mut pack.snapshot, vec!["/api/files/11".into()]);
    pack.snapshot.doc_contents[0].markdown = "file /api/files/11 next /api/files/110".into();
    assert!(apply(
        &blank(),
        &pack,
        None,
        RestoreMode::Migrate,
        &BTreeMap::new()
    )
    .is_err());
    let map = BTreeMap::from([(0, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into())]);
    let out = apply(&blank(), &pack, None, RestoreMode::Migrate, &map).unwrap();
    assert_eq!(
        out.doc_contents[0].markdown,
        "file /api/cloud/files/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee next /api/files/110"
    );
}
#[test]
fn selected_tree_does_not_carry_other_notes_or_project_metadata() {
    let mut s = sample().snapshot;
    let root = s.docs[0].id;
    crate::project::add_note(&mut s, None, "other", "PRIVATE");
    s.projects
        .insert("private".into(), serde_json::json!({"session":"PRIVATE"}));
    let selected = project(&s, root).unwrap();
    assert!(!serde_json::to_string(&selected)
        .unwrap()
        .contains("PRIVATE"));
    let unrelated = s.docs.last().unwrap().id;
    s.docs[0].parent_id = Some(unrelated);
    s.docs[1].parent_id = Some(root);
    assert!(selection(&s, Some(root)).is_err())
}
#[test]
fn conflict_report_distinguishes_lines_cells_and_attachments() {
    let mut base = sample().snapshot;
    let id = base.docs[0].id;
    let mut sheet = crate::Worksheet {
        id: 1,
        title: "Budget".into(),
        rows: 1,
        cols: 1,
        cells: vec![],
    };
    sheet.set_cell_raw(0, 0, "3");
    base.sheets.push(crate::SheetWorkbook {
        doc_id: 2,
        title: "Budget".into(),
        revision: 1,
        sheets: vec![sheet],
    });
    base.attachments.push(AttachmentMeta {
        id: 9,
        doc_id: id,
        name: "a.pdf".into(),
        ..Default::default()
    });
    let (mut l, mut r) = (base.clone(), base.clone());
    l.doc_contents[0].markdown = "B".into();
    r.doc_contents[0].markdown = "C".into();
    l.sheets[0].sheets[0].set_cell_raw(0, 0, "5");
    r.sheets[0].sheets[0].set_cell_raw(0, 0, "6");
    l.attachments[0].size = 6;
    r.attachments.clear();
    let rows = compare(&base, &l, &r);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].field, "L1");
    assert_eq!(rows[1].field, "Budget!A1");
    assert!(rows[2].field.contains("a.pdf"));
}

#[test]
fn copies_use_selected_owned_space_and_never_repurpose_an_existing_share_id() {
    let mut target = blank();
    let id = crate::project::add_note(&mut target, None, "Guide", "Previously shared");
    target.workspaces.push(crate::Workspace {
        id: 2,
        name: "Second".into(),
        owner_id: 1,
    });
    let mut packed = sample();
    packed.snapshot.doc_contents[0].markdown = "Unpublished source".into();
    assert!(preview(&target, &packed, None, RestoreMode::Copy).is_err());
    assert!(preview_in(&target, &packed, None, RestoreMode::Copy, 999).is_err());
    assert!(preview_in(&target, &packed, Some(id), RestoreMode::Replace, 2).is_err());
    for (mode, dest) in [(RestoreMode::Copy, 2), (RestoreMode::Replace, 1)] {
        let output = apply_in(&target, &packed, Some(id), mode, &BTreeMap::new(), dest).unwrap();
        let restored = output.docs.iter().find(|d| d.id != id).unwrap();
        assert_eq!(restored.workspace_id, dest);
        assert_eq!(output.docs.iter().find(|d| d.id == id), target.docs.first());
        assert_eq!(
            output
                .doc_contents
                .iter()
                .find(|d| d.doc_id == id)
                .unwrap()
                .markdown,
            "Previously shared"
        );
        assert_eq!(
            output
                .doc_contents
                .iter()
                .find(|d| d.doc_id == restored.id)
                .unwrap()
                .markdown,
            "Unpublished source"
        );
    }
    target.workspaces[1].owner_id = 42;
    assert!(preview_in(&target, &packed, None, RestoreMode::Copy, 2).is_err());
}
#[test]
fn offline_workspace_retains_origin_identity_and_excludes_unrelated_records() {
    let mut source = blank();
    source.workspaces.push(crate::Workspace {
        id: 2,
        name: "Two".into(),
        owner_id: 1,
    });
    let id = crate::project::add_note(&mut source, None, "Target", "note");
    source.docs[0].workspace_id = 2;
    source.docs[0].location = "Two".into();
    let watermark = crate::project::add_note(&mut source, None, "Other", "DO NOT INCLUDE");
    let mut result = project(&source, id).unwrap();
    source_index(&mut result, vec![]);
    assert_eq!(result.docs[0].workspace_id, 2);
    assert_eq!(result.workspaces[0].id, 2);
    assert_eq!(result.projects["continuity"]["pinMaxId"], watermark);
    assert!(!serde_json::to_string(&result)
        .unwrap()
        .contains("DO NOT INCLUDE"));
}

#[test]
fn metadata_only_files_are_verified_and_rekeyed_with_the_selected_document() {
    let mut packed = sample();
    let source_doc = packed.snapshot.docs[0].id;
    let other = crate::project::add_note(&mut packed.snapshot, None, "Not selected", "Private");
    for (id, doc_id) in [(211, source_doc), (212, other)] {
        let name = format!("{id}.pdf");
        packed.snapshot.attachments.push(AttachmentMeta {
            id,
            doc_id,
            name: name.clone(),
            url: format!("/api/files/{id}"),
            size: 18,
            extracted_text: Some("Indexed content".into()),
            ..Default::default()
        });
        packed.files.push(FileItem {
            name,
            size: 18,
            sha256: "1".repeat(64),
        });
    }
    source_index(
        &mut packed.snapshot,
        vec!["/api/files/211".into(), "/api/files/212".into()],
    );
    let mut dest = blank();
    let old = crate::project::add_note(&mut dest, None, "Other", "Original");
    dest.attachments.push(AttachmentMeta {
        id: 211,
        doc_id: old,
        name: "Before".into(),
        ..Default::default()
    });
    let plan = preview(&dest, &packed, Some(source_doc), RestoreMode::Copy).unwrap();
    assert_eq!(plan.files, vec![0]);
    let id = "ea0d49ee-8759-41c7-ae53-3ea1006b26f0";
    let out = apply(
        &dest,
        &packed,
        Some(source_doc),
        RestoreMode::Copy,
        &BTreeMap::from([(0, id.into())]),
    )
    .unwrap();
    assert_eq!(out.attachments.len(), 2);
    assert_eq!(out.attachments[0], dest.attachments[0]);
    let file = &out.attachments[1];
    assert!(file.id > 211);
    assert_eq!(file.doc_id, out.docs[1].id);
    assert_eq!(file.name, "211.pdf");
    assert_eq!(file.url, format!("/api/cloud/files/{id}"));
    assert_eq!(file.extracted_text.as_deref(), Some("Indexed content"));
}
