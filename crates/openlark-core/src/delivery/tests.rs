use super::*;

fn setup() -> (WorkspaceSnapshot, Publication) {
    let mut s = crate::seed::default_snapshot();
    let id = s.doc_contents[0].doc_id;
    s.doc_contents[0].markdown="---\nowner: internal-only\n---\n# Welcome\n<!-- secret\ninternal-note\n-->\n[private](/api/files/no)\n![[private]]\n```openpencil\ninternal-design\n```\nSecond paragraph".into();
    let m = candidates(&s, id).unwrap();
    let page = Publication {
        title: "Review".into(),
        note: "Revised".into(),
        materials: vec![m],
        files: Vec::new(),
    };
    (s, page)
}
fn record(p: Publication) -> Record {
    let mut r = Record::new("private recipient".into()).unwrap();
    r.publish(0, p, 10, false, false).unwrap();
    r
}
fn feedback(version: u32) -> Feedback {
    Feedback {
        id: "event".into(),
        version,
        anchor: Anchor {
            page: 0,
            field: 0,
            point: None,
        },
        decision: Decision::Return,
        text: "private message".into(),
        created: 100,
        resolved: false,
    }
}
#[test]
fn only_reviewed_material_is_public() {
    let (mut s, mut p) = setup();
    assert_eq!(p.materials[0].fields.len(), 2);
    p.materials[0].fields.truncate(1);
    p.validate(&s, &[]).unwrap();
    let mut r = record(p.clone());
    r.add_feedback(feedback(1)).unwrap();
    let raw = r.guest(1).unwrap().to_string();
    for secret in [
        "private recipient",
        "internal-",
        "/api/files",
        "Second paragraph",
        "private message",
        "\"doc\":",
        "\"owner\"",
        "\"comments\"",
    ] {
        assert!(!raw.contains(secret), "{secret}");
    }
    assert!(raw.contains("Welcome"));
    s.doc_contents[0].markdown = "new text".into();
    assert!(r.guest(1).unwrap().to_string().contains("Welcome"));
    assert_eq!(p.validate(&s, &[]), Err(Fault::Changed));
    let id = p.materials[0].doc;
    s.docs.iter_mut().find(|d| d.id == id).unwrap().trashed = true;
    assert_eq!(p.validate(&s, &[]), Err(Fault::Missing));
}
#[test]
fn cannot_add_unscreened_fields_or_files() {
    let (s, mut p) = setup();
    p.files.push(File {
        id: "not-mine".into(),
        name: "hidden".into(),
        size: 4,
    });
    assert_eq!(p.validate(&s, &[]), Err(Fault::Missing));
    p.files.clear();
    let dup = p.materials[0].fields[0].clone();
    p.materials[0].fields.push(dup);
    assert_eq!(p.validate(&s, &[]), Err(Fault::Changed));
    p.materials[0].fields.clear();
    assert_eq!(p.validate(&s, &[]), Err(Fault::Invalid));
}
#[test]
fn downloads_and_history_fail_closed_after_revocation() {
    let (_, mut p) = setup();
    let mut r = record(p.clone());
    p.files.push(File {
        id: "private-file-key".into(),
        name: "public-file".into(),
        size: 32,
    });
    assert_eq!(r.publish(1, p.clone(), 20, true, false), Err(Fault::Denied));
    r.publish(1, p.clone(), 20, true, true).unwrap();
    assert!(r.public(1).is_ok());
    assert_eq!(r.file(2, 0).unwrap().size, 32);
    assert!(!r.guest(2).unwrap().to_string().contains("private-file-key"));
    assert_eq!(r.publish(1, p.clone(), 20, true, true), Err(Fault::Changed));
    r.publish(2, p.clone(), 30, false, true).unwrap();
    r.publish(3, p.clone(), 40, true, true).unwrap();
    assert!(r.file(2, 0).is_err());
    assert!(r.guest(2).is_err());
    assert_eq!(r.guest(4).unwrap()["versions"].as_array().unwrap().len(), 2);
    r.revoke(50);
    for i in 1..5 {
        assert!(r.guest(i).is_err());
        assert!(r.file(i, 0).is_err());
        assert!(r.add_feedback(feedback(i)).is_err());
    }
    assert!(r.publish(4, p, 60, true, true).is_err());
}
#[test]
fn reviews_are_anchored_and_idempotent_in_the_inbox() {
    let (mut s, p) = setup();
    let mut r = record(p);
    let mut bad = feedback(1);
    bad.anchor.field = 999;
    assert_eq!(r.add_feedback(bad), Err(Fault::Invalid));
    let mut bad = feedback(1);
    bad.anchor.point = Some([101, 0]);
    assert_eq!(r.add_feedback(bad), Err(Fault::Invalid));
    r.add_feedback(feedback(1)).unwrap();
    assert!(update_inbox(&mut s, "id", Some(&r)));
    assert!(!update_inbox(&mut s, "id", Some(&r)));
    assert_eq!(inbox(&s).len(), 1);
    assert!(!s.projects["delivery"]
        .to_string()
        .contains("private message"));
    r.feedback[0].resolved = true;
    assert!(update_inbox(&mut s, "id", Some(&r)));
    assert!(inbox(&s).is_empty());
}
#[test]
fn slides_sheets_and_boards_do_not_copy_notes_or_raw_sources() {
    let mut s = crate::seed::default_snapshot();
    let slide_id = s.slides[0].doc_id;
    s.slides[0].pages[0].notes = "private-speaker-notes".into();
    let slide = candidates(&s, slide_id).unwrap();
    assert!(slide
        .fields
        .iter()
        .all(|f| !f.text.contains("private-speaker-notes")));
    let sheet_id = s.sheets[0].doc_id;
    s.sheets[0].sheets[0].cells[0].raw = "=private-formula".into();
    let sheet = candidates(&s, sheet_id).unwrap();
    assert!(sheet
        .fields
        .iter()
        .all(|f| !f.text.contains("private-formula")));
    let board = candidates(&s, s.boards[0].doc_id).unwrap();
    assert!(board.fields.iter().any(|f| f.bounds.is_some()));
}

#[test]
fn embedded_design_projection_excludes_private_layers_and_metadata() {
    let mut s = crate::hosted::workspace(None, "Owner".into(), "2026".into());
    let markdown = "\x60\x60\x60openpencil\n".to_string()
        + r##"{"version":"1.0","name":"private design title","children":[
      {"id":"box","type":"rectangle","name":"internal-layer","x":10,"y":20,"width":100,"height":50,"fill":"#0066FF"},
      {"id":"title","type":"text","content":"Visible heading"},
      {"id":"secret","type":"group","visible":false,"children":[{"id":"note","type":"text","content":"invisible text"}]}
    ]}"##
        + "\n\x60\x60\x60";
    let id = crate::project::add_note(&mut s, None, "Cover", &markdown);
    let visible = candidates(&s, id).unwrap();
    assert_eq!(visible.fields.len(), 2);
    assert_eq!(visible.fields[0].bounds, Some([10, 20, 100, 50]));
    assert_eq!(visible.fields[1].text, "Visible heading");
    let json = serde_json::to_string(&visible).unwrap();
    for item in ["internal-layer", "invisible text", "private design title"] {
        assert!(!json.contains(item));
    }
}
