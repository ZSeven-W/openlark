//! OpenPencil scenes: engine layout, caching, and export.

use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, OpDocument, OpNode, OpNodeKind, OpSize,
    OpTemplateKind, ResolvedOpNode,
};
use openlark_ui::views::op_scene::{resolved_scene, scene_svg};
use serde_json::json;
use std::rc::Rc;

fn doc() -> OpDocument {
    let source = json!({ "version": "0.8.5", "name": "T", "children": [
        { "id": "card", "type": "frame", "x": 40, "y": 20, "width": 300, "height": "fit_content",
          "layout": "vertical", "gap": 10, "padding": 20, "children": [
            { "id": "title", "type": "text", "fontSize": 20, "fontWeight": 700, "lineHeight": 1.5,
              "width": "fill_container", "textGrowth": "fixed-width",
              "content": "A headline long enough to wrap onto a second line" },
            { "id": "row", "type": "frame", "width": "fill_container", "height": 40,
              "layout": "horizontal", "justifyContent": "end", "children": [
                { "id": "button", "type": "rectangle", "width": 80, "height": 40 } ] }
        ] }
    ] });
    OpDocument::from_op_json(&source.to_string()).unwrap()
}

#[test]
fn text_height_flows_into_the_layout() {
    let nodes = resolved_scene(&doc(), 0);
    let node = |id: &str| nodes.iter().find(|node| node.id == id).unwrap();
    let title = node("title");
    let lines = title.style.text.as_ref().unwrap().lines.len();
    assert!(lines >= 2);
    assert!(
        (title.height - 30.0 * lines as f32).abs() < 1.0,
        "{}",
        title.height
    );
    let row = node("row");
    assert!((row.y - (title.y + title.height + 10.0)).abs() < 1.0);
    assert_eq!(node("button").x, 40.0 + 300.0 - 20.0 - 80.0);
    assert!((node("card").height - (title.height + 90.0)).abs() < 1.0);
}

#[test]
fn unchanged_pages_are_reused_and_moves_shift_everything() {
    let mut doc = doc();
    let before = resolved_scene(&doc, 0);
    assert!(Rc::ptr_eq(&before, &resolved_scene(&doc.clone(), 0)));
    doc.move_node(0, "card", 15.0, -5.0);
    let after = resolved_scene(&doc, 0);
    for (old, new) in before.iter().zip(after.iter()) {
        assert_eq!((new.x, new.y), (old.x + 15.0, old.y - 5.0), "{}", old.id);
        assert_eq!((new.width, new.height), (old.width, old.height));
    }
    doc.resize_node(0, "button", 120.0, 40.0);
    let resized = resolved_scene(&doc, 0);
    assert_eq!(
        resized
            .iter()
            .find(|node| node.id == "button")
            .unwrap()
            .width,
        120.0
    );
}

/// Gives every text the size it has in `rects`, so the installed fonts don't matter.
fn fix_text_sizes(nodes: &mut [OpNode], rects: &[ResolvedOpNode]) {
    for node in nodes {
        if node.node_type == OpNodeKind::Text {
            let rect = rects.iter().find(|rect| rect.id == node.id).unwrap();
            node.width = Some(OpSize::Fixed(rect.width));
            node.height = Some(OpSize::Fixed(rect.height));
        }
        fix_text_sizes(&mut node.children, rects);
    }
}

#[test]
fn starter_templates_keep_their_layout() {
    use OpTemplateKind::*;
    for kind in [
        UiCard,
        MobileScreen,
        LandingHero,
        ArchitectureDiagram,
        ComponentKit,
    ] {
        let mut doc = create_starter_op_doc(kind);
        let rects = compute_scene_rects(&doc, 0);
        fix_text_sizes(&mut doc.pages[0].children, &rects);
        let nodes = resolved_scene(&doc, 0);
        assert_eq!(rects.len(), nodes.len());
        for (built_in, engine) in rects.iter().zip(nodes.iter()) {
            assert_eq!(built_in.id, engine.id);
            let moved = (built_in.x - engine.x)
                .abs()
                .max((built_in.y - engine.y).abs());
            assert!(moved < 1.0, "{kind:?} {} moved {moved}", engine.name);
            assert!(engine.width > 0.0, "{kind:?} {} has no width", engine.name);
        }
        assert!(scene_svg(&doc, 0).ends_with("</svg>\n"));
    }
}

#[test]
fn repeated_ids_do_not_collapse_onto_one_box() {
    let source = json!({ "version": "0.8.5", "name": "T", "children": [
        { "id": "a", "type": "rectangle", "x": 0, "y": 0, "width": 10, "height": 10 },
        { "id": "a", "type": "rectangle", "x": 50, "y": 0, "width": 10, "height": 10 },
        { "id": "a", "type": "rectangle", "x": 90, "y": 0, "width": 10, "height": 10 }
    ] });
    let doc = OpDocument::from_op_json(&source.to_string()).unwrap();
    let mut xs: Vec<f32> = resolved_scene(&doc, 0).iter().map(|node| node.x).collect();
    xs.sort_by(f32::total_cmp);
    assert_eq!(xs, [0.0, 50.0, 90.0]);
}
