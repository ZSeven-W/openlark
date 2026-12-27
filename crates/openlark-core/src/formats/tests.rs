use super::*;
use crate::{hosted, project};
use openlark_ooxml::{docx, markdown, pptx, xlsx, zip};
use std::collections::BTreeMap;

fn workspace() -> WorkspaceSnapshot {
    hosted::workspace(None, "Owner".into(), "2026-01-01".into())
}
fn source(name: &str, data: impl AsRef<[u8]>) -> SourceFile {
    SourceFile {
        path: name.into(),
        data: data.as_ref().to_vec(),
    }
}
fn import(s: &mut WorkspaceSnapshot, f: Vec<SourceFile>) -> Receipt {
    let plan = preview(s, f, &ImportOptions::default()).unwrap();
    assert_eq!(plan.selected(), plan.rows.len(), "{plan:?}");
    plan.apply(s, 1, "2026-01-02").unwrap()
}
fn contents(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    unpack_zip(bytes)
        .unwrap()
        .into_iter()
        .map(|file| (file.path, file.data))
        .collect()
}
fn zipfiles(items: &[(&str, &[u8])]) -> Vec<u8> {
    zip::create_zip(
        &items
            .iter()
            .map(|(name, body)| zip::ZipEntryInput::new(*name, *body))
            .collect::<Vec<_>>(),
    )
    .unwrap()
}
#[test]
fn rejects_ambiguous_archive_names_traversal_and_hidden_settings() {
    for path in [
        "../private.md",
        "/note.md",
        "C:/note.md",
        "notes/../secret.md",
        "a\\b.md",
        "aux.md",
        "html:\u{00}abc",
    ] {
        assert!(!files::safe(path), "{path}");
    }
    let data = zipfiles(&[("A/report.md", b"one"), ("a/Report.md", b"two")]);
    assert!(unpack_zip(&data).is_err());
    let data = zipfiles(&[
        (".obsidian/workspace.json", b"hidden"),
        ("personal/.session/data", b"private"),
        ("book.md", b"hello"),
    ]);
    assert_eq!(unpack_zip(&data).unwrap(), vec![source("book.md", "hello")]);
    assert_eq!(
        resolve_path("abc/my.md", "../dir/%E4%B8%AD%20%E6%96%87.png").unwrap(),
        "dir/中 文.png"
    );
    for path in [
        "../../overflow",
        "..%2F../outside",
        "https://external/image",
        "data:text/html,test",
        "file:///etc/passwd",
        "/.hidden",
    ] {
        assert_eq!(resolve_path("dir/a.md", path), None);
    }
}
#[test]
fn selected_zip_preserves_relative_links_deduplicates_assets_and_does_not_leak_history() {
    let mut s = workspace();
    let a = "图片 ![x](../资源/品牌%20A.png)\n\n[其它](../乙/周报.md)\n";
    let z = zipfiles(&[
        ("甲/周报.md", a.as_bytes()),
        ("乙/周报.md", b"secret"),
        ("资源/品牌 A.png", b"same"),
        ("another.png", b"same"),
    ]);
    let plan = preview(&s, vec![source("docs.zip", &z)], &Default::default()).unwrap();
    assert_eq!(
        plan.rows.iter().filter(|r| r.duplicate.is_some()).count(),
        1
    );
    assert!(s.docs.is_empty());
    let receipt = plan.apply(&mut s, 1, "today").unwrap();
    assert_eq!(receipt.count, 4);
    assert_eq!(Catalog::read(&s).unwrap().blobs.len(), 1);
    let id = s
        .docs
        .iter()
        .find(|d| project::path(&s, d.id) == "甲/周报")
        .unwrap()
        .id;
    assert_eq!(resource(&s, id, "../资源/品牌%20A.png").unwrap(), b"same");
    let out = contents(&export_zip(&s, &[id], &Default::default()).unwrap());
    assert_eq!(out.len(), 2);
    assert_eq!(out["甲/周报.md"], a.as_bytes());
    assert_eq!(out["资源/品牌 A.png"], b"same");
    s.doc_contents
        .iter_mut()
        .find(|d| d.doc_id == id)
        .unwrap()
        .markdown = "edited".into();
    let out = contents(&export_zip(&s, &[id], &Default::default()).unwrap());
    assert_eq!(out.len(), 1);
    assert_eq!(out["甲/周报.md"], b"edited");
    let count = s.docs.len();
    assert_eq!(
        preview(&s, vec![source("docs.zip", z)], &Default::default())
            .unwrap()
            .selected(),
        0
    );
    assert_eq!(plan.apply(&mut s, 1, "today").unwrap().count, 0);
    assert_eq!(s.docs.len(), count);
    assert!(receipt.undo(&mut s).unwrap() > 0);
    assert_eq!(s.doc_contents.len(), 1);
    assert_eq!(s.doc_contents[0].markdown, "edited");
    assert_eq!(project::path(&s, id), "甲/周报");
    assert!(receipt.undo(&mut s).is_err());
}
#[test]
fn no_implicit_overwrite_and_quota_is_atomic() {
    let mut s = workspace();
    let original = project::add_note(&mut s, None, "Budget", "old");
    let mut plan = preview(
        &s,
        vec![source("Budget.md", "incoming")],
        &Default::default(),
    )
    .unwrap();
    assert_eq!(plan.selected(), 0);
    assert_eq!(plan.rows[0].match_id, Some(original));
    plan.toggle(0);
    let before = s.clone();
    plan.remaining_bytes = Some(1);
    assert!(plan.apply(&mut s, 1, "today").is_err());
    assert_eq!(s, before);
    plan.remaining_bytes = None;
    plan.apply(&mut s, 1, "today").unwrap();
    assert_eq!(s.doc_contents[0].markdown, "old");
    assert_eq!(s.doc_contents[1].markdown, "incoming");
    assert_ne!(s.docs[0].title, s.docs[1].title);
}
#[test]
fn csv_keeps_lexical_identifiers_quotes_multiline_fields_and_csv_dialect() {
    let csv = "\u{feff}编号;备注\r\n00123;\"a;b\"\r\n12345678901234567;\"hello\nworld\"\r\n";
    let mut s = workspace();
    let p = preview(&s, vec![source("表.csv", csv)], &Default::default()).unwrap();
    assert_eq!(p.rows[0].columns()[0].sample, "00123");
    p.apply(&mut s, 1, "today").unwrap();
    assert_eq!(s.sheets[0].sheets[0].cells[2].computed, "00123");
    let files = contents(
        &export_zip(
            &s,
            &[s.docs[0].id],
            &ExportOptions {
                office: true,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    assert_eq!(files["表.csv"], csv.as_bytes());
    let cells = xlsx::read_xlsx(&files["表.xlsx"]).unwrap();
    assert_eq!(
        cells.workbook.sheets[0].cells[2].value,
        Some(xlsx::XlsxScalar::String("00123".into()))
    );
}
#[test]
fn gbk_csv_import_and_formula_like_strings_remain_data() {
    let (d, _, _) = encoding_rs::GBK.encode("城市,内容\n上海,=1+1");
    let mut s = workspace();
    let p = preview(
        &s,
        vec![source("城市.csv", &d)],
        &ImportOptions {
            encoding: Some("GBK".into()),
            ..Default::default()
        },
    )
    .unwrap();
    p.apply(&mut s, 1, "today").unwrap();
    let cells = &s.sheets[0].sheets[0].cells;
    assert_eq!(cells[2].computed, "上海");
    assert!(!cells[3].raw.starts_with('='));
    let saved = contents(&export_zip(&s, &[s.docs[0].id], &Default::default()).unwrap());
    assert!(encoding_rs::GBK
        .decode(&saved["城市.csv"])
        .0
        .contains("'=1+1"));
}
#[test]
fn office_objects_survive_as_editable_contents() {
    let doc = docx::build_docx(&markdown::parse_markdown(
        "# Agenda\n\n| Name | Role |\n| --- | --- |\n| A | B |\n",
    ))
    .unwrap();
    let book = xlsx::write_xlsx(&xlsx::XlsxWorkbook {
        sheets: vec![
            xlsx::XlsxSheet {
                name: "One".into(),
                cells: vec![
                    xlsx::XlsxCell::number(0, 0, 2.0),
                    xlsx::XlsxCell::formula(0, 1, "=A1*3", None),
                ],
                ..Default::default()
            },
            xlsx::XlsxSheet {
                name: "Two".into(),
                cells: vec![xlsx::XlsxCell::string(0, 0, "Second")],
                ..Default::default()
            },
        ],
        ..Default::default()
    })
    .unwrap();
    let mut s = workspace();
    let deck = pptx::export_slides_to_pptx(&[pptx::PptxSlide {
        title: "Review".into(),
        body: "Next steps".into(),
        notes: "PRIVATE".into(),
        ..Default::default()
    }])
    .unwrap();
    import(
        &mut s,
        vec![
            source("Agenda.docx", doc),
            source("Table.xlsx", book),
            source("Review.pptx", deck),
        ],
    );
    assert!(s.doc_contents[0].markdown.contains("Agenda"));
    assert!(s.doc_contents[0].markdown.contains("Role"));
    assert_eq!(s.sheets[0].sheets.len(), 2);
    assert_eq!(s.sheets[0].sheets[0].get_cell(0, 1).unwrap().computed, "6");
    assert!(!s.slides[0].pages.is_empty());
    assert!(s.slides[0].pages[0].notes.is_empty());
    s.doc_contents[0].markdown = "# Updated".into();
    let data = contents(
        &export_zip(
            &s,
            &s.docs.iter().map(|d| d.id).collect::<Vec<_>>(),
            &ExportOptions {
                office: true,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    assert!(docx::parse_docx(&data["Agenda.docx"])
        .unwrap()
        .blocks
        .iter()
        .any(|b| b.text == "Updated"));
    assert_eq!(
        xlsx::read_xlsx(&data["Table.xlsx"])
            .unwrap()
            .workbook
            .sheets
            .len(),
        2
    );
    assert!(pptx::parse_pptx_to_slides(&data["Review.pptx"])
        .unwrap()
        .pages[0]
        .notes
        .is_empty());
}
#[test]
fn canvas_and_bases_keep_live_objects_without_reintroducing_deleted_text() {
    let mut s = workspace();
    let raw = r#"{"nodes":[{"id":"a","type":"text","text":"old-private","x":2,"y":3,"width":200,"height":100}],"edges":[]}"#;
    let base = "views:\n  - type: table\n    name: Tasks\n    order:\n      - file.name\n";
    import(
        &mut s,
        vec![source("board.canvas", raw), source("todo.base", base)],
    );
    s.boards[0].nodes[0].label = "edited".into();
    assert!(!serde_json::to_string(&s.projects)
        .unwrap()
        .contains("old-private"));
    let export = contents(
        &export_zip(
            &s,
            &s.docs.iter().map(|d| d.id).collect::<Vec<_>>(),
            &Default::default(),
        )
        .unwrap(),
    );
    assert!(!String::from_utf8_lossy(&export["board.canvas"]).contains("old-private"));
    assert_eq!(export["todo.base"], base.as_bytes());
}

#[test]
fn word_and_powerpoint_keep_only_live_embedded_images() {
    let png=STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
    let mut s = workspace();
    let mut block = markdown::MdBlock::plain("image", "");
    block.props.insert("fileId".into(), "sample".into());
    block.props.insert("name".into(), "embedded".into());
    let mut word_options = docx::DocxExportOptions::default();
    word_options.images.insert(
        "sample".into(),
        docx::DocxImage {
            data: png.clone(),
            content_type: "image/png",
            width: 1,
            height: 1,
        },
    );
    let word = docx::build_docx_with_options(&[block], &word_options).unwrap();
    let mut deck_options = pptx::ExportPptxOptions::default();
    deck_options.media.insert(
        "sample".into(),
        pptx::SlideMediaAsset {
            id: "sample".into(),
            mime_type: "image/png".into(),
            data: png.clone(),
            name: Some("sample.png".into()),
        },
    );
    let shape = pptx::SlideShape {
        kind: pptx::SlideShapeKind::Image,
        id: "1".into(),
        media_id: Some("sample".into()),
        width: Some(20.),
        height: Some(14.),
        ..Default::default()
    };
    let deck = pptx::export_slides_to_pptx_with_options(
        &[pptx::PptxSlide {
            title: "Cover".into(),
            shapes: vec![shape],
            ..Default::default()
        }],
        &deck_options,
    )
    .unwrap();
    import(
        &mut s,
        vec![source("slides.pptx", &deck), source("story.docx", &word)],
    );
    let e = s.slides[0].pages[0]
        .elements
        .iter()
        .find(|e| e.kind == "image")
        .expect("missing image element");
    assert_eq!(resource(&s, s.slides[0].doc_id, &e.body).unwrap(), png);
    assert_eq!(Catalog::read(&s).unwrap().blobs.len(), 1);
    assert!(s.doc_contents[0].markdown.contains("media/"));
    let ids = s.docs.iter().map(|d| d.id).collect::<Vec<_>>();
    let options = ExportOptions {
        office: true,
        ..Default::default()
    };
    let files = contents(&export_zip(&s, &ids, &options).unwrap());
    assert!(!pptx::parse_pptx_to_slides(&files["slides.pptx"])
        .unwrap()
        .media
        .is_empty());
    let exported = docx::parse_docx_with_options(
        &files["story.docx"],
        docx::DocxImportOptions { load_images: true },
    )
    .unwrap();
    assert!(!exported.images.is_empty());
    s.doc_contents[0].markdown.clear();
    s.slides[0].pages[0].elements.clear();
    let clean = contents(&export_zip(&s, &ids, &options).unwrap());
    assert!(!clean.keys().any(|p| p.ends_with(".png")));
    assert!(pptx::parse_pptx_to_slides(&clean["slides.pptx"])
        .unwrap()
        .media
        .is_empty());
}

#[test]
fn partial_batch_retries_do_not_duplicate_or_overwrite_previous_success() {
    let mut s = workspace();
    let mut zip = zipfiles(&[("good.md", b"live"), ("broken.csv", b"first,second\n1,2\n")]);
    // A corrupted central CRC should fail only the affected entry during preview.
    let last = zip.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    zip[last + 16] ^= 1;
    assert!(unpack_zip(&zip).is_err());
    let p = preview(
        &s,
        vec![source("items.zip", &zip)],
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(p.rows.len(), 2);
    assert_eq!(p.selected(), 1);
    let receipt = p.apply(&mut s, 1, "today").unwrap();
    assert_eq!(receipt.count, 1);
    let fixed = zipfiles(&[("good.md", b"live"), ("broken.csv", b"first,second\n1,2\n")]);
    let p = preview(
        &s,
        vec![source("items.zip", &fixed)],
        &ImportOptions::default(),
    )
    .unwrap();
    assert_eq!(p.selected(), 1);
    p.apply(&mut s, 1, "today").unwrap();
    assert_eq!(s.doc_contents.len(), 1);
    assert_eq!(s.sheets.len(), 1);
    let undo = last_receipt(&s).unwrap();
    assert_eq!(undo.count, 2);
    undo.undo(&mut s).unwrap();
    assert!(s.docs.is_empty());
}

#[test]
fn import_preserves_text_override_after_grid_recalculation() {
    let mut s = workspace();
    let opts = ImportOptions {
        text_columns: BTreeSet::from([0]),
        ..Default::default()
    };
    preview(
        &s,
        vec![source("values.csv", "phone,count\n123456,7")],
        &opts,
    )
    .unwrap()
    .apply(&mut s, 1, "today")
    .unwrap();
    let book = &mut s.sheets[0];
    book.sheets[0].cells[2].computed = "bad".into();
    let cell = &s.sheets[0].sheets[0].cells[2];
    assert_eq!(display_value(&s, s.sheets[0].doc_id, cell), "123456");
}

#[test]
fn grouped_revisions_need_an_explicit_choice_and_display_the_difference() {
    let mut s = workspace();
    let mut p = preview(
        &s,
        vec![
            source("Work/Plan-v1.md", "# Plan\nA"),
            source("Work/Plan-v2.md", "# Plan\nB"),
            source("Archive/Plan-v1.md", "older"),
        ],
        &Default::default(),
    )
    .unwrap();
    assert_eq!(p.selected(), 1);
    let first = p
        .rows
        .iter()
        .position(|r| r.path == "Work/Plan-v1.md")
        .unwrap();
    let second = p
        .rows
        .iter()
        .position(|r| r.path == "Work/Plan-v2.md")
        .unwrap();
    assert_eq!(p.rows[second].comparison, Some(("A".into(), "B".into())));
    p.toggle(first);
    p.toggle(second);
    assert!(!p.rows[first].selected);
    assert_eq!(p.selected(), 2);
    p.apply(&mut s, 1, "today").unwrap();
    assert!(s.doc_contents.iter().any(|d| d.markdown == "# Plan\nB"));
    assert!(!s.doc_contents.iter().any(|d| d.markdown == "# Plan\nA"));
}

#[test]
fn selected_restore_maps_only_authorized_attachments_and_checks_their_bytes() {
    let mut source_ws = workspace();
    import(
        &mut source_ws,
        vec![
            source("note.md", "![a](card.png)"),
            source("card.png", b"card"),
            source("hidden-note.md", "![b](secret.png)"),
            source("secret.png", b"private"),
        ],
    );
    let chosen = source_ws
        .docs
        .iter()
        .find(|d| d.title == "note")
        .unwrap()
        .id;
    let mut dest = workspace();
    let new_id = project::add_note(&mut dest, None, "copy", "![a](card.png)");
    let scoped = subset(&source_ws, &BTreeMap::from([(chosen, new_id)])).unwrap();
    assert!(!scoped.to_string().contains("secret.png"));
    let mut tampered = scoped.clone();
    tampered["blobs"][hash(b"card")] = serde_json::Value::String(STANDARD.encode(b"altered"));
    assert!(merge(&mut dest, tampered).is_err());
    assert!(dest.projects.is_empty());
    merge(&mut dest, scoped).unwrap();
    assert_eq!(resource(&dest, new_id, "card.png").unwrap(), b"card");
    assert!(resource(&dest, new_id, "secret.png").is_none());
}

#[test]
fn incremental_preflight_reports_progress_and_rechecks_the_workspace() {
    let files = (0..49)
        .map(|i| source(&format!("{i}.md"), "sample"))
        .collect();
    let mut task = PreviewTask::new(files, &Default::default()).unwrap();
    assert_eq!(task.progress(), (0, 49, "0.md"));
    assert!(!task.advance());
    assert_eq!(task.progress().0, 24);
    assert!(!task.advance());
    assert_eq!(task.progress().0, 48);
    let mut s = workspace();
    project::add_note(&mut s, None, "0", "newer");
    assert!(task.advance());
    assert_eq!(task.progress().0, 49);
    let p = task.finish(&s).unwrap();
    assert_eq!(p.selected(), 48);
    assert!(p.rows[0].conflict.is_some());
    assert_eq!(s.docs.len(), 1);
}
