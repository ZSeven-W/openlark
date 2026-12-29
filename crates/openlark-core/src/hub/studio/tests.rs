use super::*;
use crate::{hosted, hub::notebooks as nb, project};

fn sources(scope: &str) -> (WorkspaceSnapshot, String, Vec<Evidence>) {
    let mut s = hosted::workspace(None, "Author".into(), "2026-01-01".into());
    let a = project::add_note(
        &mut s,
        None,
        "Charter",
        "Budget: 700\nOwner: Lin\nDecision: 2026-02-02",
    );
    let b = project::add_note(
        &mut s,
        None,
        "Minutes",
        "Budget: 800\nOwner: Lin\nRisk: pending renewal",
    );
    let mut library = nb::Library::default();
    let key = library.create("Project", scope).unwrap();
    library.get_mut(&key).unwrap().attach(&s, 1, a).unwrap();
    library.get_mut(&key).unwrap().attach(&s, 1, b).unwrap();
    library.write(&mut s, 1).unwrap();
    let found = nb::recall(&s, 1, &key, "Budget Owner Decision Risk", 24);
    assert_eq!(found.len(), 6);
    (s, key, found)
}

#[test]
fn comparison_separates_consensus_conflict_gap_and_hypothesis() {
    let (s, key, items) = sources("private");
    let draft = Draft::build(
        &s,
        1,
        &key,
        &items,
        Kind::Comparison,
        Audience::Research,
        true,
    );
    let results = compare(&draft.parts, true);
    for (name, class) in [
        ("budget", Comparison::Conflict),
        ("owner", Comparison::Agreement),
        ("decision", Comparison::Missing),
        ("risk", Comparison::Hypothesis),
    ] {
        let finding = results.iter().find(|f| f.field == name).unwrap();
        assert_eq!(finding.class, class);
        assert!(!finding.values.is_empty());
    }
    let events = Draft::build(
        &s,
        1,
        &key,
        &items,
        Kind::Timeline,
        Audience::Research,
        true,
    );
    assert_eq!(events.parts[0].date.as_deref(), Some("2026-02-02"));
    assert!(events.parts[0].decision);
    let glossary = Draft::build(
        &s,
        1,
        &key,
        &items,
        Kind::Glossary,
        Audience::Research,
        true,
    );
    assert!(glossary
        .parts
        .iter()
        .any(|p| p.heading == "Owner" && p.text() == "Lin"));
}

#[test]
fn client_copy_has_no_private_content_hidden_cells_or_original_media() {
    let (mut s, key, mut items) = sources("external");
    let public = items[0].clone();
    for (audience, kind, snippet) in [
        ("team", "doc", "do-not-export"),
        ("private", "doc", "test-private"),
        ("external", "attachment", "raw photo"),
        ("external", "sheet", "Hidden!B2"),
        ("external", "slides", "notes"),
        ("external", "web", "![file](blob:private)"),
    ] {
        items.push(Evidence {
            id: format!("x-{snippet}"),
            snippet: snippet.into(),
            kind: kind.into(),
            audience: audience.into(),
            ..public.clone()
        })
    }
    let d = Draft::build(&s, 1, &key, &items, Kind::Brief, Audience::Client, true);
    assert_eq!(d.omitted.opaque, 4);
    assert_eq!(d.omitted.restricted, 2);
    assert_eq!(d.parts.len(), 6);
    let p = d.project(&s, |e| nb::verify(&s, 1, &key, e)).unwrap();
    assert!(!p.markdown().contains("private"));
    let id = d
        .commit(&mut s, &p.fingerprint(), Target::Delivery, |s, e| {
            nb::verify(s, 1, &key, e)
        })
        .unwrap();
    assert!(can_share(&s, 1, id));
    let reviewed = delivery::candidates(&s, id).unwrap();
    let published = delivery::Publication {
        title: "Review".into(),
        materials: vec![reviewed],
        ..Default::default()
    };
    published.validate(&s, &[]).unwrap();
    let mut record = delivery::Record::new("Recipient".into()).unwrap();
    record
        .publish(0, published.clone(), 1, false, false)
        .unwrap();
    let old = record.public(1).unwrap().content.clone();
    s.doc_contents[0].markdown = "Changed".into();
    assert!(published.validate(&s, &[]).is_err());
    assert_eq!(record.public(1).unwrap().content, old);
    let edition = history(&s, 1).pop().unwrap();
    assert!(edition.frozen);
    assert_eq!(edition.sources.len(), 6);
    assert!(!serde_json::to_string(&edition).unwrap().contains("Budget"));
}

#[test]
fn stale_source_blocks_egress_until_individual_revision_is_reviewed() {
    let (mut s, key, items) = sources("team");
    let mut d = Draft::build(&s, 1, &key, &items, Kind::Brief, Audience::Product, true);
    let first = d
        .parts
        .iter()
        .position(|p| p.source.snippet == "Budget: 700")
        .unwrap();
    d.parts[first].edit("Manual review").unwrap();
    let before = d
        .project(&s, |e| nb::verify(&s, 1, &key, e))
        .unwrap()
        .fingerprint();
    let untouched = d
        .parts
        .iter()
        .filter(|p| p.source.doc_id != d.parts[first].source.doc_id)
        .cloned()
        .collect::<Vec<_>>();
    let at = d.parts[first].source.doc_id;
    let doc = s.doc_contents.iter_mut().find(|c| c.doc_id == at).unwrap();
    doc.markdown = doc.markdown.replace("700", "710");
    doc.revision += 1;
    assert!(d.project(&s, |e| nb::verify(&s, 1, &key, e)).is_err());
    let new = nb::latest(&s, 1, &key, &d.parts[first].source.id).unwrap();
    d.revise(&s, first, &new, true).unwrap();
    assert_eq!(d.parts[first].text(), "Manual review");
    assert!(untouched.iter().all(|p| d.parts.contains(p)));
    for i in 0..d.parts.len() {
        let next = nb::latest(&s, 1, &key, &d.parts[i].source.id).unwrap();
        d.revise(&s, i, &next, true).unwrap();
    }
    assert!(d
        .commit(&mut s, &before, Target::Document, |s, e| nb::verify(
            s, 1, &key, e
        ))
        .is_err());
    let p = d.project(&s, |e| nb::verify(&s, 1, &key, e)).unwrap();
    let id = d
        .commit(&mut s, &p.fingerprint(), Target::Document, |s, e| {
            nb::verify(s, 1, &key, e)
        })
        .unwrap();
    assert!(!can_share(&s, 1, id));
    assert!(s
        .doc_contents
        .last()
        .unwrap()
        .markdown
        .contains("Manual review"));
}

#[test]
fn native_outputs_and_downloads_are_real_portable_artifacts() {
    let (mut s, key, items) = sources("private");
    let d = Draft::build(&s, 1, &key, &items, Kind::Brief, Audience::Research, true);
    let p = d.project(&s, |e| nb::verify(&s, 1, &key, e)).unwrap();
    for target in [
        Target::Document,
        Target::Sheet,
        Target::Board,
        Target::Tasks,
        Target::Slides,
    ] {
        let id = d
            .commit(&mut s, &p.fingerprint(), target, |s, e| {
                nb::verify(s, 1, &key, e)
            })
            .unwrap();
        assert!(s
            .docs
            .iter()
            .any(|doc| doc.id == id && doc.kind == target.kind()));
        assert!(!can_share(&s, 1, id));
    }
    assert_eq!(s.sheets[0].sheets[0].rows, p.rows.len() + 1);
    assert_eq!(s.boards[0].edges.len(), p.rows.len());
    assert_eq!(s.bases[0].records.len(), p.rows.len());
    assert_eq!(s.slides[0].pages.len(), p.rows.len());
    assert!(p.markdown().contains("Owner: Lin"));
    let pptx = p.export(FileFormat::Pptx).unwrap();
    let deck = openlark_ooxml::parse_pptx_to_slides(&pptx.bytes).unwrap();
    assert_eq!(deck.pages.len(), p.rows.len());
    let pdf = p.export(FileFormat::Pdf).unwrap();
    let pdf = std::str::from_utf8(&pdf.bytes).unwrap();
    assert!(pdf.starts_with("%PDF-1.7") && pdf.ends_with("%%EOF\n"));
    let offset: usize = pdf
        .rsplit("startxref\n")
        .next()
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(pdf[offset..].starts_with("xref\n"));
    for (i, entry) in pdf[offset..]
        .lines()
        .skip(3)
        .take_while(|s| s.ends_with(" n "))
        .enumerate()
    {
        let pos: usize = entry[..10].parse().unwrap();
        assert!(pdf[pos..].starts_with(&format!("{} 0 obj", i + 1)));
    }
}

#[test]
fn timeline_links_decisions_and_explicit_people_to_reordered_sources() {
    let (s, key, items) = sources("private");
    let mut entries = items[..3].to_vec();
    entries[0].snippet = "2026-03-02 Approved. Owner: Lin, reviewer: Yao".into();
    entries[1].snippet = "2026-01-05 决定上线，负责人：Lin".into();
    entries[2].snippet = "Owner: TBD, contact demo@example.test".into();
    let mut d = Draft::build(
        &s,
        1,
        &key,
        &entries,
        Kind::Timeline,
        Audience::Research,
        true,
    );
    let timeline = d.project(&s, |_| true).unwrap();
    let index = |p: &Projection, label: &str| {
        p.rows
            .iter()
            .find(|r| r.heading == label)
            .unwrap()
            .citation
            .clone()
    };
    assert_eq!(index(&timeline, "Decision index"), "[1] [2]");
    assert_eq!(index(&timeline, "Mentioned · Lin"), "[1] [2]");
    assert_eq!(index(&timeline, "Mentioned · Yao"), "[2]");
    assert_eq!(
        timeline
            .rows
            .iter()
            .filter(|r| r.heading.starts_with("Mentioned"))
            .count(),
        2
    );
    d.parts[1].edit("Reviewed wording").unwrap();
    let mut revised = entries[0].clone();
    revised.snippet = "2025-09-03 Approved. Owner: Lin, reviewer: Yao".into();
    revised.revision = "next".into();
    d.revise(&s, 1, &revised, true).unwrap();
    let refreshed = d.project(&s, |_| true).unwrap();
    assert_eq!(d.parts[0].text(), "Reviewed wording");
    assert_eq!(index(&refreshed, "Mentioned · Yao"), "[1]");
    assert_eq!(d.parts[2].date, None);
}
