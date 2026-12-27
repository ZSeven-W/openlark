//! Exercise real Jian hitboxes, drag-to-bind and the same snapshot path as WASM.
use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
use openlark_core::{
    formula::recalculate_worksheet,
    references::{self, Range, Source},
};
use openlark_ui::OpenLarkAppView;

fn point(host: &WgpuWindowHost, id: &str) -> jian_ui::Point2D {
    let r = host
        .window()
        .element_bounds(&id.to_owned().into())
        .unwrap_or_else(|| panic!("Missing hitbox {id}"));
    r.origin + r.size * 0.5
}
fn gesture(host: &mut WgpuWindowHost, from: &str, to: &str) {
    host.render_offscreen_rgba8().unwrap();
    let a = point(host, from);
    let b = point(host, to);
    host.mouse_move(a, Modifiers::empty());
    host.mouse_down(a, MouseButton::Left, Modifiers::empty(), 1);
    host.mouse_move(b, Modifiers::empty());
    host.mouse_up(b, MouseButton::Left, Modifiers::empty());
    host.render_offscreen_rgba8().unwrap();
}
fn click(host: &mut WgpuWindowHost, id: &str) {
    gesture(host, id, id)
}

#[test]
#[ignore = "requires an offscreen graphics device"]
fn link_from_sheet_to_doc_review_and_undo() {
    let mut host = WgpuWindowHost::new_offscreen(1480, 1430, 1.).unwrap();
    let mut ws = openlark_core::seed::default_snapshot();
    let doc = ws.sheets[0].doc_id;
    let tab = ws.sheets[0].sheets[0].id;
    let target = ws.doc_contents[0].doc_id;
    ws.docs
        .retain(|d| d.id == doc || d.id == target || d.kind == "folder");
    let view = OpenLarkAppView::spawn_initial(host.app_mut(), None, Some(ws));
    host.mount_root_view(&view);
    host.update_entity(&view, |v, c| v.go_project("references", c));
    gesture(&mut host, "ref-cell-1-1", &format!("ref-target-{target}"));
    click(&mut host, "ref-confirm");
    host.read_entity(&view, |v| {
        let links = references::bindings(&v.snapshot).unwrap();
        assert_eq!(links.len(), 1, "{}", v.workbench.status);
        assert_eq!(
            links[0].source,
            Source::Cells {
                doc,
                tab,
                range: Range::cell(1, 1)
            }
        );
        assert_eq!(links[0].accepted.summary(), "120");
    });
    host.update_entity(&view, |v, c| {
        references::insert_row(&mut v.snapshot, doc, tab, 1).unwrap();
        let wb = &mut v.snapshot.sheets[0];
        wb.revision += 1;
        let sheet = &mut wb.sheets[0];
        sheet.set_cell_raw(2, 1, "900");
        recalculate_worksheet(sheet);
        v.project_changed(c);
    });
    click(&mut host, "ref-review");
    click(&mut host, "ref-apply");
    host.read_entity(&view, |v| {
        assert_eq!(
            references::bindings(&v.snapshot).unwrap()[0]
                .accepted
                .summary(),
            "900",
            "{}",
            v.workbench.status
        );
    });
    click(&mut host, "ref-undo");
    host.read_entity(&view, |v| {
        assert_eq!(
            references::bindings(&v.snapshot).unwrap()[0]
                .accepted
                .summary(),
            "120"
        );
    });
    host.update_entity(&view, |v, c| v.trash_doc(doc, c));
    host.read_entity(&view, |v| {
        assert!(
            !v.snapshot
                .docs
                .iter()
                .find(|d| d.id == doc)
                .unwrap()
                .trashed
        )
    });
    click(&mut host, "ref-cancel-delete");
    host.read_entity(&view, |v| assert!(!v.workbench.open));
    host.update_entity(&view, |v, c| v.trash_doc(doc, c));
    click(&mut host, "ref-confirm-delete");
    host.read_entity(&view, |v| {
        assert!(
            v.snapshot
                .docs
                .iter()
                .find(|d| d.id == doc)
                .unwrap()
                .trashed
        )
    });
}
