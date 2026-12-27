use super::*;
use jian_ui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext};
use openlark_core::{hosted, project};

fn click(cx: &mut TestAppContext, id: &str) {
    let scene = cx.render_frame().unwrap();
    let rect = scene
        .bounds(id.to_owned())
        .unwrap_or_else(|| panic!("missing {id}"));
    let p = rect.origin + rect.size * 0.5;
    assert!(cx.click(p.x, p.y), "click {id} {p:?}");
    cx.render_frame().unwrap();
}
fn drag(cx: &mut TestAppContext, from: &str, to: &str) {
    let scene = cx.render_frame().unwrap();
    let center = |name: &str| {
        let r = scene
            .bounds(name.to_owned())
            .unwrap_or_else(|| panic!("missing {name}"));
        r.origin + r.size * 0.5
    };
    let a = center(from);
    let b = center(to);
    cx.window.dispatch_mouse_down(
        MouseDownEvent {
            position: a,
            button: MouseButton::Left,
            modifiers: Modifiers::empty(),
            click_count: 1,
        },
        &mut cx.app,
    );
    cx.mouse_move(b.x, b.y);
    cx.render_frame().unwrap();
    cx.window.dispatch_mouse_up(
        MouseUpEvent {
            position: b,
            button: MouseButton::Left,
            modifiers: Modifiers::empty(),
        },
        &mut cx.app,
    );
    cx.render_frame().unwrap();
}
fn setup() -> (TestAppContext, Action, u64, u64) {
    let mut cx = TestAppContext::new(1440., 1560.);
    let mut seed = hosted::workspace(None, "Alex".into(), "2026-01-01".into());
    let id = project::add_note(&mut seed, None, "Inbox", "[[Proj");
    let entry = project::add_note(
        &mut seed,
        None,
        "Project",
        "---\naliases: [Plan]\nstatus: todo\n---\n# Group\nItem ^count",
    );
    let view = OpenLarkAppView::spawn_initial(&mut cx.app, None, Some(seed));
    cx.mount_root_view(&view);
    view.update(&mut cx.app, |v, c| v.open_doc(id, c));
    (cx, view, id, entry)
}

#[test]
fn completion_side_by_side_and_navigate() {
    let (mut cx, view, id, target) = setup();
    let bid = view.update(&mut cx.app, |v, c| {
        let bid = v.doc_blocks[0].id;
        v.focus_block(bid, None);
        c.notify();
        bid
    });
    click(&mut cx, &format!("wiki-complete-{bid}-0"));
    assert_eq!(view.read(&cx.app).doc_blocks[0].text, "[[Project]]");
    click(&mut cx, &format!("wiki-target-{bid}-0"));
    let v = view.read(&cx.app);
    assert_eq!(v.workbench.knowledge.active, Some(id));
    assert_eq!(v.workbench.knowledge.pane, Some((target, String::new())));
    click(&mut cx, "knowledge-split-1");
    assert_eq!(view.read(&cx.app).active_doc_id, target);
    assert!(!view.read(&cx.app).workbench.open);
}

#[test]
fn properties_and_views_share_one_document() {
    let (mut cx, view, _, target) = setup();
    view.update(&mut cx.app, |v, c| {
        select(v, target, c);
        v.workbench.set("knowledge-prop-name", "owner");
        v.workbench.set("knowledge-prop-value", "乙");
    });
    click(&mut cx, "knowledge-tab-3");
    click(&mut cx, "knowledge-field-type-3");
    click(&mut cx, "knowledge-field-write");
    assert!(view.read(&cx.app).snapshot.doc_contents[1]
        .markdown
        .contains("owner: \"乙\""));
    click(&mut cx, "knowledge-tab-4");
    click(&mut cx, "knowledge-mode-2");
    drag(
        &mut cx,
        &format!("knowledge-drag-{target}"),
        "knowledge-drop-2",
    );
    let after = &view.read(&cx.app).snapshot.doc_contents[1].markdown;
    assert!(
        after.contains("已完成") || after.contains("Done"),
        "{after:?}"
    );
    click(&mut cx, "knowledge-undo");
    assert!(view.read(&cx.app).snapshot.doc_contents[1]
        .markdown
        .contains("status: todo"));
    click(&mut cx, "knowledge-mode-3");
    assert!(cx
        .render_frame()
        .unwrap()
        .bounds(format!("knowledge-item-cal-{target}"))
        .is_some());
}

#[test]
fn board_drop_and_note_rename_keep_the_binding() {
    let (mut cx, view, _, target) = setup();
    view.update(&mut cx.app, |v, c| {
        select(v, target, c);
        v.workbench.set("knowledge-canvas-title", "Sketch");
    });
    click(&mut cx, "knowledge-tab-5");
    click(&mut cx, "knowledge-add-board");
    drag(
        &mut cx,
        &format!("knowledge-canvas-note-{target}"),
        "knowledge-canvas-drop",
    );
    let board = &view.read(&cx.app).snapshot.boards[0];
    assert_eq!(board.nodes[0].label, "[[Project.md]]");
    click(&mut cx, "knowledge-tab-2");
    view.update(&mut cx.app, |v, c| {
        v.workbench.set("knowledge-title", "New");
        c.notify();
    });
    click(&mut cx, "knowledge-preview-move");
    assert_eq!(view.read(&cx.app).snapshot.docs[1].title, "Project");
    click(&mut cx, "knowledge-apply-plan");
    let after = &view.read(&cx.app).snapshot;
    assert_eq!(after.docs[1].title, "New");
    let index = Index::new(after, 1);
    assert_eq!(
        index
            .graph()
            .edges
            .iter()
            .find(|r| r.from == board_id(after))
            .map(|r| r.to),
        Some(target)
    );
}
fn board_id(s: &openlark_core::WorkspaceSnapshot) -> u64 {
    s.boards[0].doc_id
}

#[test]
fn body_edits_preserve_unknown_header_indentation() {
    use crate::block_editor::{parse_doc_to_blocks, serialize_blocks_to_markdown};
    let raw = "---\nid: 00123\r\ncustom:\n  extra: not-a-date # note\n  list:\n    - value\n---";
    let mut blocks = parse_doc_to_blocks(&format!("{raw}\n\nBody"), None, &mut 1);
    assert_eq!(blocks.len(), 2);
    blocks[1].text = "Updated".to_owned();
    assert_eq!(
        serialize_blocks_to_markdown(&blocks),
        format!("{raw}\n\nUpdated")
    );
}
