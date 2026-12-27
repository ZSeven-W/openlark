use super::*;
use crate::Worksheet;

fn fixture() -> (WorkspaceSnapshot, Scope, Vec<Source>) {
    let mut s = crate::hosted::workspace(None, "Test".into(), "2026-01-02".into());
    let sc = Scope::root(1);
    let id = note(
        &mut s,
        sc,
        "Plan",
        "人数：800人\n活动日期：2026-01-10\n- [ ] 确认报价 @林 2026-01-09\nPrivate detail",
    );
    let selected = sources(&s, sc, id, "", 0, 3);
    (s, sc, selected)
}

#[test]
fn review_is_scoped_stale_safe_and_undo_preserves_edits() {
    let (mut s, sc, selected) = fixture();
    let original = s.clone();
    let mut p = Proposal::prepare(&s, sc, selected.clone(), "把人数改为 1200 人", false).unwrap();
    assert!(p.edits.iter().any(|e| e.after.contains("1200人")));
    assert_eq!(s, original);
    p.cards.retain(|c| c.kind != Kind::Risk || c.source != 0);
    let receipt = p.apply(&mut s).unwrap();
    assert_eq!(receipt.created.len(), 4);
    assert_eq!(s.slides.len(), 1);
    assert_eq!(s.slides[0].pages.last().unwrap().elements[0].kind, "chart");
    assert_eq!(s.bases[0].records[0].owner, "");
    assert_eq!(s.bases[0].records[0].due_date, "");
    assert_eq!(s.bases[0].records[2].owner, "林");
    assert!(s.doc_contents[0].markdown.contains("1200人"));
    assert!(!s.doc_contents[1].markdown.contains("Private detail"));
    s.doc_contents[1].markdown = "Another user's edit".into();
    let before = s.clone();
    assert!(p.apply(&mut s).is_err());
    assert_eq!(before, s);
    let (_, skipped) = receipt.undo(&mut s).unwrap();
    assert_eq!(skipped, 1);
    assert!(s.doc_contents[0].markdown.contains("800人"));
    assert_eq!(s.doc_contents[1].markdown, "Another user's edit");
    s.docs[0].trashed = true;
    assert!(!selected[0].current(&s, sc));
}

#[test]
fn numerical_discrepancies_require_user_choice_and_formulas_recalculate() {
    let (mut s, sc, mut selected) = fixture();
    let id = item(&mut s, sc, "Budget", "sheet");
    let mut w = Worksheet {
        id: 1,
        title: "Cost".into(),
        rows: 10,
        cols: 4,
        cells: vec![],
    };
    w.set_cell_raw(0, 0, "人数");
    w.set_cell_raw(0, 1, "700");
    w.set_cell_raw(0, 2, "=B1*2");
    crate::formula::recalculate_worksheet(&mut w);
    s.sheets.push(crate::SheetWorkbook {
        doc_id: id,
        title: "Budget".into(),
        revision: 1,
        sheets: vec![w],
    });
    selected.push(
        source_at(
            &s,
            sc,
            &Anchor {
                doc: id,
                location: Location::Cell {
                    sheet: 1,
                    a1: "B1".into(),
                },
            },
        )
        .unwrap(),
    );
    let mut p = Proposal::prepare(&s, sc, selected, "", true).unwrap();
    assert!(p.apply(&mut s).is_err());
    for group in p.conflicts.clone().into_values() {
        p.choose(&group[0]).unwrap()
    }
    let effects = formula_preview(&s, &p).unwrap();
    assert_eq!(effects.len(), 1);
    assert!(effects[0].contains("1600"));
    p.apply(&mut s).unwrap();
    assert_eq!(
        s.sheets[0].sheets[0].get_cell_by_a1("C1").unwrap().computed,
        "1600"
    );
}

#[test]
fn model_only_sees_allowed_fragments_and_cannot_select_mutations() {
    let (s, sc, items) = fixture();
    let mut p = Proposal::prepare(&s, sc, items, "Summarize", true).unwrap();
    let snippets = vec!["人数：800人".into(), "Secret omitted".into(), "".into()];
    let ctx = context("Summarize", &snippets);
    assert!(!ctx.contains("Private") && !ctx.contains("Test") && !ctx.contains("确认报价"));
    for raw in [
        r#"[{"kind":"task","source":4,"text":"Injected"}]"#,
        r#"[{"kind":"task","source":2,"text":"Injected","apply":true}]"#,
        r#"[{"kind":"task","source":3,"text":"Uncited"}]"#,
        r#"[{"kind":"slide","source":1,"text":"[url](https://example.test/)"}]"#,
    ] {
        assert!(p.add_answer(raw, &snippets).is_err());
    }
    p.add_answer(r#"[{"kind":"task","source":1,"text":"Review count","owner":"Invented","due":"2030-01-01"}]"#,&snippets).unwrap();
    assert!(!p.cards[0].accepted && p.cards[0].generated);
    assert!(p.cards[0].owner.is_empty() && p.cards[0].due.is_empty());
}

#[test]
fn task_reconnect_schedule_weekly_template_and_inbox() {
    let (mut s, sc, sources) = fixture();
    let input = Assignment {
        owner: "Lin".into(),
        due: "2026-01-09".into(),
        ..Default::default()
    };
    let a = task_from_note(&mut s, sc, &sources[2], input).unwrap();
    let board = parse_task(&a).unwrap().0;
    let task = tasks(&s, sc, &Ledger::read(&s).unwrap()).pop().unwrap();
    set_done(&mut s, sc, &task, true, "2026-01-09").unwrap();
    assert!(s.doc_contents[0].markdown.contains("- [x] 确认报价"));
    let new_source = source_at(&s, sc, &sources[0].anchor).unwrap();
    let b = task_from_note(
        &mut s,
        sc,
        &new_source,
        Assignment {
            board: Some(board),
            due: "2026-01-10".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let new_source = source_at(&s, sc, &sources[1].anchor).unwrap();
    let c = task_from_note(
        &mut s,
        sc,
        &new_source,
        Assignment {
            board: Some(board),
            due: "2026-01-11".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(dependency(&mut s, sc, &c, &b).unwrap());
    assert!(dependency(&mut s, sc, &b, &c).is_err());
    let change = simulate(&s, sc, &b, "2026-01-15").unwrap();
    assert_eq!(change.shifts.len(), 2);
    change.apply(&mut s).unwrap();
    assert_eq!(s.bases[0].records[2].due_date, "2026-01-16");
    assert!(change.apply(&mut s).is_err());
    let (_, report) = weekly_preview(&s, sc, "2026-01-11").unwrap();
    assert!(report.contains("确认报价") && report.contains('←'));
    let report_id = weekly(&mut s, sc, "2026-01-11", &report).unwrap();
    assert_eq!(
        report_id,
        weekly(&mut s, sc, "2026-01-11", &report).unwrap()
    );
    reminder(&mut s, sc, &b, 5).unwrap();
    assert!(inbox(&s, Some(sc), "2026-01-11")
        .unwrap()
        .iter()
        .any(|i| i.category == Category::Due));
    let selected = [sources[0].anchor.doc, board];
    save_template(&mut s, sc, &selected, "My project", "2026-01-11").unwrap();
    let template = serde_json::to_string(&Ledger::read(&s).unwrap().templates[0]).unwrap();
    assert!(!template.contains("Lin") && !template.contains("Private"));
    let new = use_template(&mut s, sc, "My project", "New workspace", "2026-03-10").unwrap();
    let new_tasks = tasks(&s, new, &Ledger::read(&s).unwrap());
    assert_eq!(new_tasks.len(), 3);
    assert_ne!(new_tasks[2].board, board);
    assert_eq!(new_tasks[1].track.reminder, 5);
    assert!(new_tasks[2].track.depends_on.contains(&new_tasks[1].key));
    assert!(new_tasks[1].row.owner.is_empty());
}

#[test]
fn feedback_to_task_idempotent_per_visible_source() {
    let (mut s, sc, sources) = fixture();
    let id = sources[0].anchor.doc;
    for _ in 0..2 {
        task_from_feedback(
            &mut s,
            sc.workspace,
            id,
            "c42",
            "Review requested",
            "2026-02-10",
        )
        .unwrap();
    }
    assert_eq!(s.bases[0].records.len(), 1);
    assert!(task_from_feedback(&mut s, 2, id, "c42", "Review requested", "2026-02-10").is_err());
}

#[test]
fn editor_checkbox_and_table_completion_reconcile_without_rewriting_unrelated_lines() {
    let (mut s, sc, sources) = fixture();
    task_from_note(&mut s, sc, &sources[2], Assignment::default()).unwrap();
    let today = "2026-01-10";
    s.bases[0].records[0].done = true;
    assert_eq!(sync_checks(&mut s, today).unwrap(), 1);
    assert!(s.doc_contents[0].markdown.contains("[x] 确认报价"));
    s.doc_contents[0].markdown = s.doc_contents[0].markdown.replace("[x]", "[ ]");
    assert_eq!(sync_checks(&mut s, today).unwrap(), 1);
    assert!(!s.bases[0].records[0].done);
    assert_eq!(sync_checks(&mut s, today).unwrap(), 0);
    assert!(s.doc_contents[0].markdown.ends_with("Private detail"));
}

#[test]
fn weekly_recurrence_catches_up_only_once_and_keeps_prior_content() {
    let (mut s, sc, sources) = fixture();
    task_from_note(&mut s, sc, &sources[2], Assignment::default()).unwrap();
    schedule_reports(&mut s, sc, true, "2026-01-06").unwrap();
    assert_eq!(archive_due(&mut s, "2026-01-08").unwrap(), 0);
    assert_eq!(archive_due(&mut s, "2026-01-13").unwrap(), 1);
    let old = s.doc_contents.last().unwrap().clone();
    assert!(old.markdown.contains("确认报价"));
    s.bases[0].records[0].title = "Changed later".into();
    assert_eq!(archive_due(&mut s, "2026-01-13").unwrap(), 0);
    assert_eq!(archive_due(&mut s, "2026-01-19").unwrap(), 1);
    assert!(s.doc_contents.contains(&old));
    schedule_reports(&mut s, sc, false, "2026-01-20").unwrap();
    assert_eq!(archive_due(&mut s, "2026-01-26").unwrap(), 0);
}

#[test]
fn vault_spacing_and_thousands_are_recognised_without_turning_a_summary_into_an_edit() {
    let (mut s, sc, _) = fixture();
    let id = note(
        &mut s,
        sc,
        "Daily",
        "项目预计有 1,200 人参加，现场需准备 12 组物料。",
    );
    let source = sources(&s, sc, id, "参加", 0, 1);
    let summary = Proposal::prepare(&s, sc, source.clone(), "总结 1600 人方案", false).unwrap();
    assert!(summary.edits.is_empty());
    let p = Proposal::prepare(&s, sc, source, "把人数改成 1600 人", false).unwrap();
    assert_eq!(
        p.edited(0),
        "项目预计有 1600 人参加，现场需准备 12 组物料。"
    );
}
