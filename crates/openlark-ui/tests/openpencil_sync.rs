//! Regression tests for Cloud Doc <-> OpenPencil Studio synchronization:
//! - Studio edits reach the *linked* block even after the user switched docs.
//! - Continuous drags only publish the snapshot once, and are not lost on doc switch.

use jian_ui::TestAppContext;
use openlark_core::model::NavModule;
use openlark_core::openpencil::OpTemplateKind;
use openlark_ui::block_editor::{parse_doc_to_blocks, BlockKind};
use openlark_ui::views::openpencil_embed::parse_block_op_doc;
use openlark_ui::OpenLarkAppView;

fn doc_markdown(v: &OpenLarkAppView, doc_id: u64) -> String {
    v.snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == doc_id)
        .map(|c| c.markdown.clone())
        .unwrap_or_default()
}

fn op_block_texts(markdown: &str) -> Vec<String> {
    let mut next = 1;
    parse_doc_to_blocks(markdown, None, &mut next)
        .into_iter()
        .filter(|b| b.kind == BlockKind::OpenPencil)
        .map(|b| b.text)
        .collect()
}

fn other_doc_id(v: &OpenLarkAppView) -> u64 {
    v.snapshot
        .doc_contents
        .iter()
        .map(|c| c.doc_id)
        .find(|id| *id != v.active_doc_id)
        .expect("seed has more than one doc")
}

#[test]
fn studio_syncs_into_linked_block_of_inactive_doc() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let home_doc = v.active_doc_id;
        v.insert_openpencil_block(Some(OpTemplateKind::ArchitectureDiagram), false, vcx);
        let second = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, vcx);

        v.open_doc_block_in_openpencil_studio(second, vcx);
        let other = other_doc_id(v);
        v.open_doc(other, vcx);
        assert_ne!(v.active_doc_id, home_doc);

        assert!(v.studio_update_text("card-title", "Linked block title", vcx));
        let blocks = op_block_texts(&doc_markdown(v, home_doc));
        assert_eq!(blocks.len(), 2);
        assert!(
            !blocks[0].contains("Linked block title"),
            "the first design block must stay untouched"
        );
        assert!(blocks[1].contains("Linked block title"));
    });
}

#[test]
fn embed_drag_defers_snapshot_and_flushes_on_doc_switch() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let home_doc = v.active_doc_id;
        let bid = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, vcx);
        let x_of = |raw: &str| {
            parse_block_op_doc(raw)
                .find_node(0, "card-root")
                .and_then(|n| n.x)
                .unwrap_or_default()
        };
        let before = x_of(&op_block_texts(&doc_markdown(v, home_doc))[0]);

        // First move of a gesture records undo and publishes immediately.
        assert!(v.openpencil_block_move_node(bid, "card-root", 10.0, 0.0, true, vcx));
        let published = x_of(&op_block_texts(&doc_markdown(v, home_doc))[0]);
        assert_eq!(published, before + 10.0);

        // Intermediate moves update only the live block.
        assert!(v.openpencil_block_move_node(bid, "card-root", 5.0, 0.0, false, vcx));
        let live = v
            .doc_blocks
            .iter()
            .find(|b| b.id == bid)
            .unwrap()
            .text
            .clone();
        assert_eq!(x_of(&live), before + 15.0);
        assert_eq!(
            x_of(&op_block_texts(&doc_markdown(v, home_doc))[0]),
            published,
            "intermediate drag steps must not rewrite the snapshot"
        );

        // Leaving the doc mid-gesture still persists the latest position.
        let other = other_doc_id(v);
        v.open_doc(other, vcx);
        assert_eq!(
            x_of(&op_block_texts(&doc_markdown(v, home_doc))[0]),
            before + 15.0
        );
    });
}
