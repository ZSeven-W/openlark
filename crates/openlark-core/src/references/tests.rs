use super::*;
use crate::{
    hosted,
    project::{add_item, add_note},
    BaseRecord, BaseTable, SheetWorkbook, SlideDeck, SlidePage, WhiteboardDoc, Worksheet,
};

fn fixture() -> WorkspaceSnapshot {
    let mut ws = hosted::workspace(None, "Owner".into(), "2027-05-08".into());
    let doc = add_item(&mut ws, None, "Internal sales", "sheet");
    assert_eq!(doc, 1);
    let mut tab = Worksheet {
        id: 87,
        title: "Data".into(),
        cells: vec![],
        rows: 16,
        cols: 5,
    };
    tab.set_cell_raw(0, 0, "People");
    tab.set_cell_raw(0, 1, "800");
    tab.set_cell_raw(1, 0, "Budget");
    tab.set_cell_raw(1, 1, "=60000+B1*150+IF(B1>1000,20000,0)");
    tab.set_cell_raw(2, 0, "Hall");
    tab.set_cell_raw(2, 1, r#"=IF(B1>1000,"Main + annex","Main")"#);
    crate::formula::recalculate_worksheet(&mut tab);
    ws.sheets.push(SheetWorkbook {
        doc_id: doc,
        title: "Sheet".into(),
        revision: 1,
        sheets: vec![tab],
    });
    assert_eq!(add_note(&mut ws, None, "Brief", "Keep this."), 2);
    let doc = add_item(&mut ws, None, "Review", "slides");
    ws.slides.push(SlideDeck {
        doc_id: doc,
        title: "Review".into(),
        revision: 1,
        pages: vec![SlidePage {
            id: 8,
            title: "Review".into(),
            subtitle: String::new(),
            bullets: vec![],
            accent_hex: String::new(),
            notes: "private".into(),
            elements: vec![],
        }],
    });
    let doc = add_item(&mut ws, None, "Execution", "board");
    ws.boards.push(WhiteboardDoc {
        doc_id: doc,
        title: "Board".into(),
        revision: 1,
        nodes: vec![],
        edges: vec![],
    });
    let doc = add_item(&mut ws, None, "Tasks", "base");
    ws.bases.push(BaseTable {
        doc_id: doc,
        name: "Tasks".into(),
        revision: 1,
        records: vec![BaseRecord {
            id: 91,
            title: "Invite".into(),
            owner: "Team".into(),
            status: BaseStatus::Todo,
            progress: 10,
            done: false,
            priority: "P1".into(),
            module_tag: String::new(),
            due_date: "2027-05-08".into(),
            estimate_days: 1,
        }],
    });
    ws
}

fn cells(range: &str) -> Source {
    Source::Cells {
        doc: 1,
        tab: 87,
        range: Range::parse(range).unwrap(),
    }
}
fn insert(ws: &mut WorkspaceSnapshot, source: Source, target: Target, display: Display) -> u64 {
    bind(
        ws,
        LinkRequest {
            expected: table(ws, &source).unwrap(),
            caption: "Estimate".into(),
            display,
            source,
            target,
            mode: Mode::Review,
        },
        33,
    )
    .unwrap()
}

fn change(ws: &mut WorkspaceSnapshot, people: &str) {
    ws.sheets[0].revision += 1;
    let tab = &mut ws.sheets[0].sheets[0];
    tab.set_cell_raw(0, 1, people);
    crate::formula::recalculate_worksheet(tab)
}

fn doc() -> Target {
    Target::Doc { doc: 2 }
}
fn slide() -> Target {
    Target::Slide {
        doc: 3,
        page: 8,
        element: 0,
    }
}
fn board() -> Target {
    Target::Board {
        doc: 4,
        node: String::new(),
    }
}

#[test]
fn grouped_review_projection_and_independent_edits_survive_undo() {
    let mut ws = fixture();
    insert(&mut ws, cells("A1:B2"), doc(), Display::Table);
    insert(&mut ws, cells("A1:B2"), slide(), Display::Chart);
    insert(&mut ws, cells("B3"), board(), Display::Value);
    assert!(ws.doc_contents[0].markdown.contains("180000"));
    assert_eq!(ws.slides[0].pages[0].elements[0].bars[1].1, 180000);
    let frozen = ws.doc_contents[0].markdown.clone();
    change(&mut ws, "1200");
    let changes = preview(&ws).unwrap();
    assert_eq!(changes.len(), 3);
    assert_eq!(inbox(&ws).len(), 3);
    assert_eq!(impacts(&ws, &[1], None).unwrap().len(), 3);
    assert_eq!(ws.doc_contents[0].markdown, frozen);
    apply(&mut ws, &changes, 64).unwrap();
    assert!(ws.doc_contents[0].markdown.contains("260000"));
    assert_eq!(ws.slides[0].pages[0].elements[0].bars[1].1, 260000);
    assert!(ws.boards[0].nodes[0].label.contains("annex"));
    ws.doc_contents[0].markdown.insert_str(0, "Other edit.\n");
    ws.slides[0].pages[0].elements[0].x = 72;
    ws.boards[0].nodes[0].label = "User overwrite".into();
    assert_eq!(
        undo(&mut ws, 90).unwrap(),
        Undo {
            reverted: 2,
            kept: 1
        }
    );
    assert_eq!(
        ws.doc_contents[0].markdown,
        format!("Other edit.\n{frozen}")
    );
    assert_eq!(ws.slides[0].pages[0].elements[0].bars[1].1, 180000);
    assert_eq!(ws.slides[0].pages[0].elements[0].x, 72);
    assert_eq!(ws.boards[0].nodes[0].label, "User overwrite");
    assert!(!can_undo(&ws));
}

#[test]
fn sheet_insertion_keeps_anchor_and_formula_references() {
    let mut ws = fixture();
    let id = insert(&mut ws, cells("B2"), doc(), Display::Value);
    insert_row(&mut ws, 1, 87, 0).unwrap();
    let b = &bindings(&ws).unwrap()[0];
    assert_eq!(b.source, cells("B3"));
    assert_eq!(b.id, id);
    assert_eq!(b.current(&ws).unwrap().locator, "cell:0:2:1");
    assert!(preview(&ws).unwrap().is_empty());
    assert!(ws.sheets[0].sheets[0]
        .get_cell_by_a1("B3")
        .unwrap()
        .raw
        .contains("B2"));
    let tab = &mut ws.sheets[0].sheets[0];
    tab.set_cell_raw(1, 1, "1200");
    crate::formula::recalculate_worksheet(tab);
    let changes = preview(&ws).unwrap();
    apply(&mut ws, &changes, 2).unwrap();
    assert!(ws.doc_contents[0].markdown.contains("260000"));
}

#[test]
fn per_file_review_prevents_stale_overwrite_and_repeated_paragraphs() {
    let mut ws = fixture();
    insert(&mut ws, cells("B1"), doc(), Display::Value);
    insert(&mut ws, cells("B1"), slide(), Display::Value);
    change(&mut ws, "1200");
    let p = preview(&ws).unwrap();
    apply(&mut ws, &p[..1], 1).unwrap();
    assert_eq!(preview(&ws).unwrap().len(), 1);
    assert!(ws.slides[0].pages[0].elements[0].body.contains("800"));
    change(&mut ws, "1300");
    let snap = ws.clone();
    assert_eq!(apply(&mut ws, &p[1..], 2), Err(Error::Stale));
    assert_eq!(ws, snap);
    ws.doc_contents[0].markdown.push_str("\nEstimate · 1200");
    let mut next = preview(&ws).unwrap();
    next.reverse();
    let before = ws.clone();
    assert_eq!(apply(&mut ws, &next, 3), Err(Error::Ambiguous));
    assert_eq!(ws, before);
}

#[test]
fn follow_freeze_revision_and_revocation() {
    let mut ws = fixture();
    let id = insert(&mut ws, cells("B1"), doc(), Display::Value);
    let first = bindings(&ws).unwrap()[0].history[0].clone();
    set_mode(&mut ws, id, Mode::Follow).unwrap();
    change(&mut ws, "900");
    assert_eq!(follow(&mut ws, 34).unwrap(), 1);
    assert!(ws.doc_contents[0].markdown.contains("900"));
    freeze_at(&mut ws, id, &first, 35).unwrap();
    assert!(ws.doc_contents[0].markdown.contains("800"));
    change(&mut ws, "1200");
    assert_eq!(follow(&mut ws, 36).unwrap(), 0);
    grant(&mut ws, id, false).unwrap();
    assert!(preview(&ws).unwrap().is_empty());
    assert!(bindings(&ws).unwrap()[0].history.is_empty());
    assert_eq!(bindings(&ws).unwrap()[0].current(&ws), Err(Error::Revoked));
    assert_eq!(set_mode(&mut ws, id, Mode::Follow), Err(Error::Revoked));
    grant(&mut ws, id, true).unwrap();
    ws.docs[0].workspace_id = 2;
    assert!(preview(&ws).unwrap().is_empty());
    assert_eq!(bindings(&ws).unwrap()[0].current(&ws), Err(Error::Access));
    ws.docs[0].workspace_id = 1;
    ws.docs[0].trashed = true;
    assert_eq!(
        bindings(&ws).unwrap()[0].current(&ws),
        Err(Error::Unavailable)
    );
}

#[test]
fn records_resolve_by_id_and_filters_are_live() {
    let mut ws = fixture();
    let source = Source::Record {
        doc: 5,
        record: 91,
        field: Field::Progress,
    };
    insert(&mut ws, source.clone(), doc(), Display::Value);
    let filter = Source::Filter {
        doc: 5,
        status: Some(BaseStatus::Todo),
        field: Field::Owner,
    };
    insert(&mut ws, filter, board(), Display::Table);
    let mut new = ws.bases[0].records[0].clone();
    new.id = 5;
    new.progress = 32;
    ws.bases[0].records.insert(0, new);
    assert_eq!(table(&ws, &source).unwrap().summary(), "10%");
    assert_eq!(preview(&ws).unwrap().len(), 1);
    assert_eq!(impacts(&ws, &[5], Some(91)).unwrap().len(), 2);
    ws.bases[0].records.remove(1);
    assert_eq!(table(&ws, &source), Err(Error::Unavailable));
}

#[test]
fn templates_and_project_subset_do_not_leak_foreign_data() {
    let mut ws = fixture();
    insert(&mut ws, cells("B1"), doc(), Display::Value);
    let temp = template(&ws, &[1, 2]);
    for private in ["Estimate", "800", "Internal sales", "Owner"] {
        assert!(!temp.to_string().contains(private))
    }
    let mut copy = fixture();
    change(&mut copy, "1000");
    instantiate(&mut copy, &temp, &[1, 2]).unwrap();
    assert!(copy.doc_contents[0].markdown.contains("1000"));
    assert!(subset(&ws, &[(1, 101)].into()).is_none());
    let part = subset(&ws, &[(1, 101), (2, 102)].into()).unwrap();
    let mapped: Registry = serde_json::from_value(part).unwrap();
    assert!(mapped.links[0].revoked());
    assert_eq!(mapped.links[0].source.id(), 101);
    assert_eq!(mapped.links[0].target.id(), 102);
}

#[test]
fn input_sizes_checked_before_allocating() {
    for a in [
        "A0",
        "A1:Z100",
        "ZZZZZZZZZZZZZZZZZZZ22",
        "A1:Z10000000",
        "XFE1",
    ] {
        assert!(Range::parse(a).is_err(), "{a}");
    }
    let ws = fixture();
    let invalid = Source::Cells {
        doc: 1,
        tab: 87,
        range: Range::cell(usize::MAX, usize::MAX),
    };
    assert_eq!(table(&ws, &invalid), Err(Error::Range));
}

#[test]
fn customer_projection_is_frozen_and_detach_keeps_values_only() {
    let mut ws = fixture();
    let link = insert(&mut ws, cells("B1"), doc(), Display::Value);
    let frozen = crate::delivery::candidates(&ws, 2).unwrap();
    let payload = serde_json::to_string(&frozen).unwrap();
    assert!(payload.contains("800"));
    for private in [
        "Internal sales",
        "cell:0:0:1",
        "principal",
        "history",
        "Owner",
    ] {
        assert!(!payload.contains(private), "{private}");
    }
    set_mode(&mut ws, link, Mode::Follow).unwrap();
    change(&mut ws, "1200");
    assert_eq!(follow(&mut ws, 44).unwrap(), 1);
    assert_eq!(payload, serde_json::to_string(&frozen).unwrap());
    assert!(ws.doc_contents[0].markdown.contains("1200"));
    unlink(&mut ws, link).unwrap();
    assert!(!has_dependents(&ws, 1));
    assert!(!can_undo(&ws));
    change(&mut ws, "1600");
    assert_eq!(follow(&mut ws, 45).unwrap(), 0);
    assert!(ws.doc_contents[0].markdown.contains("1200"));
}

#[test]
fn purge_cannot_transfer_a_grant_to_a_recycled_numeric_id() {
    let mut ws = fixture();
    let link = insert(&mut ws, cells("B1"), doc(), Display::Value);
    set_mode(&mut ws, link, Mode::Follow).unwrap();
    forget_document(&mut ws, 1).unwrap();
    change(&mut ws, "999");
    assert!(bindings(&ws).unwrap().is_empty());
    assert_eq!(follow(&mut ws, 45).unwrap(), 0);
    assert!(ws.doc_contents[0].markdown.contains("800"));
}

#[test]
fn moves_follow_ids_but_lost_source_access_blocks_preview_and_apply() {
    let mut ws = fixture();
    let id = insert(&mut ws, cells("B1"), doc(), Display::Value);
    let mut additional = ws.sheets[0].sheets[0].clone();
    additional.id = 38;
    additional.get_cell(0, 1).unwrap();
    additional.cells.clear();
    additional.set_cell_raw(0, 1, "DECOY");
    ws.sheets[0].sheets.insert(0, additional);
    ws.docs[0].title = "Renamed".into();
    ws.docs[0].parent_id = Some(17);
    let same = bindings(&ws).unwrap()[0].current(&ws).unwrap();
    assert_eq!(same.locator, "cell:1:0:1");
    assert_eq!(same.summary(), "800");
    ws.sheets[0].sheets[1].set_cell_raw(0, 1, "900");
    crate::formula::recalculate_worksheet(&mut ws.sheets[0].sheets[1]);
    let p = preview(&ws).unwrap();
    assert_eq!(p.len(), 1);
    let mut other = ws.workspaces[0].clone();
    other.id = 2;
    other.owner_id = 2;
    ws.workspaces.push(other);
    ws.docs[0].workspace_id = 2;
    assert!(preview(&ws).unwrap().is_empty());
    assert!(impacts(&ws, &[1], None).unwrap().is_empty());
    assert_eq!(apply(&mut ws, &p, 77), Err(Error::Access));
    assert_eq!(grant(&mut ws, id, true), Err(Error::Access));
    assert!(ws.doc_contents[0].markdown.ends_with("800"));
}

#[test]
fn record_deletion_does_not_revive_old_grants() {
    let mut ws = fixture();
    let src = Source::Record {
        doc: 5,
        record: 91,
        field: Field::Owner,
    };
    let filter = Source::Filter {
        doc: 5,
        status: None,
        field: Field::Owner,
    };
    let id = insert(&mut ws, src, doc(), Display::Value);
    insert(&mut ws, filter, board(), Display::Value);
    set_mode(&mut ws, id, Mode::Follow).unwrap();
    forget_record(&mut ws, 5, 91).unwrap();
    ws.bases[0].records[0].owner = "Somebody else".into();
    assert_eq!(follow(&mut ws, 88).unwrap(), 0);
    assert!(ws.doc_contents[0].markdown.ends_with("Team"));
    assert_eq!(preview(&ws).unwrap().len(), 1);
}

#[test]
fn imported_subset_appends_without_resurrecting_access_or_replacing_links() {
    let mut ws = fixture();
    insert(&mut ws, cells("B1"), doc(), Display::Value);
    let existing = ws.clone();
    let map = BTreeMap::from([(1, 1), (2, 2)]);
    let mut imported = fixture();
    insert(&mut imported, cells("B2"), doc(), Display::Value);
    ws.doc_contents[0].markdown.push_str("\nEstimate · 180000");
    let payload = subset(&imported, &map).unwrap();
    merge(&mut ws, payload.clone()).unwrap();
    let links = bindings(&ws).unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0], bindings(&existing).unwrap()[0]);
    assert_ne!(links[0].id, links[1].id);
    assert!(links[1].revoked());
    assert!(links[1].history.is_empty());
    assert_eq!(links[1].mode, Mode::Frozen);
    let before = ws.clone();
    assert!(merge(&mut ws, payload).is_err());
    assert_eq!(ws, before);
}
