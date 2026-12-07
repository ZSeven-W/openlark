//! Exercise the same pointer events and intermediate frames as the desktop host.
use jian_ui::{Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_core::openpencil::{OpDocument, OpTemplateKind};
use openlark_ui::views::op_canvas::get_canvas_geometry;
use openlark_ui::views::openpencil_embed::parse_block_op_doc;
use openlark_ui::OpenLarkAppView;

const STUDIO: &str = "studio-main";
const FRAME: &str = "card-root";
fn scene(studio: bool) -> (WgpuWindowHost, Entity<OpenLarkAppView>, u64) {
    let mut host = WgpuWindowHost::new_scene_only(2504, 1630, 2.0);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.bind_keys(OpenLarkAppView::default_keybindings());
    host.mount_root_view(&view);
    let mut bid = 0;
    host.update_entity(&view, |v, c| {
        v.switch_module(NavModule::Doc);
        v.doc_blocks.clear();
        v.active_block_id = None;
        bid = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c);
        if studio {
            v.open_doc_block_in_openpencil_studio(bid, c);
        }
        c.notify();
    });
    host.render_scene().unwrap();
    (host, view, bid)
}

fn point(doc: &OpDocument, key: &str, id: &str, x: f32, y: f32) -> Point2D {
    let node = doc
        .compute_scene_rects(0)
        .into_iter()
        .find(|n| n.id == id)
        .unwrap();
    let (bounds, tr) = get_canvas_geometry(key).unwrap();
    tr.doc_to_screen(bounds.origin, Point2D::new(node.x + x, node.y + y))
}
fn press(host: &mut WgpuWindowHost, at: Point2D) {
    host.mouse_move(at, Modifiers::empty());
    host.render_scene().unwrap();
    assert!(host.mouse_down(at, MouseButton::Left, Modifiers::empty(), 1));
    host.render_scene().unwrap();
}
fn drag(host: &mut WgpuWindowHost, from: Point2D, delta: Point2D) {
    press(host, from);
    for factor in [0.2, 0.6, 1.0] {
        host.mouse_move(from + delta * factor, Modifiers::empty());
        host.render_scene().unwrap();
    }
    host.mouse_up(from + delta, MouseButton::Left, Modifiers::empty());
    host.render_scene().unwrap();
}
fn close(actual: Point2D, expected: Point2D) {
    assert!(
        (actual - expected).length() < 0.6,
        "actual {actual:?}, expected {expected:?}"
    );
}

#[test]
fn selected_card_drags_from_contents_border_and_caption() {
    for (id, x, y) in [
        (FRAME, 346., 185.),
        ("card-title", 16., 10.),
        ("card-cta-label", 32., 8.),
        ("card-sparkline", 100., 10.),
        (FRAME, 30., -9.),
        (FRAME, 380., 100.),
    ] {
        let (mut host, view, _) = scene(true);
        let at = |host: &WgpuWindowHost, id: &str, x, y| {
            host.read_entity(&view, |v| point(&v.openpencil.doc, STUDIO, id, x, y))
        };
        let blank = at(&host, FRAME, 344., 175.);
        assert!(host.click(blank));
        host.render_scene().unwrap();
        let before = at(&host, FRAME, 0., 0.);
        let start = at(&host, id, x, y);
        let delta = Point2D::new(-73., 46.);
        drag(&mut host, start, delta);
        close(at(&host, FRAME, 0., 0.), before + delta);
        host.read_entity(&view, |v| {
            assert_eq!(v.openpencil.selected_node_id.as_deref(), Some(FRAME));
            assert_eq!(v.openpencil.undo_stack.len(), 1);
            assert!(v.openpencil.drag.is_none());
            let stored = parse_block_op_doc(&v.doc_blocks[0].text);
            assert_eq!(stored.find_node(0, FRAME).unwrap().x, Some(-49.0));
        });
        host.update_entity(&view, |v, c| {
            assert!(v.studio_undo(c));
            c.notify();
        });
        host.render_scene().unwrap();
        close(at(&host, FRAME, 0., 0.), before);
    }
}

#[test]
fn embedded_card_follows_pointer_instead_of_refitting_on_each_frame() {
    let (mut host, view, bid) = scene(false);
    let key = format!("embed-{bid}");
    let at = |host: &WgpuWindowHost| {
        host.read_entity(&view, |v| {
            point(
                &parse_block_op_doc(&v.doc_blocks[0].text),
                &key,
                FRAME,
                305.,
                104.,
            )
        })
    };
    let start = at(&host);
    let delta = Point2D::new(47., 10.);
    drag(&mut host, start, delta);
    close(at(&host), start + delta);
    host.read_entity(&view, |v| {
        let st = v.openpencil_embed_state(bid);
        assert!(st.drag.is_none());
        assert_eq!(st.local_undo.len(), 1);
    });
}

#[test]
fn release_over_a_panel_ends_drag_without_a_stuck_pointer() {
    let (mut host, view, _) = scene(true);
    let start = host.read_entity(&view, |v| point(&v.openpencil.doc, STUDIO, FRAME, 16., 75.));
    let end = Point2D::new(230., 320.);
    drag(&mut host, start, end - start);
    let after = host.read_entity(&view, |v| {
        assert!(
            v.openpencil.drag.is_none(),
            "release outside canvas left an active drag"
        );
        v.openpencil.doc.clone()
    });
    host.mouse_move(start, Modifiers::empty());
    host.render_scene().unwrap();
    host.read_entity(&view, |v| assert_eq!(v.openpencil.doc, after));
}

#[test]
fn two_finger_pan_preserves_zoom_selection_and_document_and_routes_by_pointer() {
    let (mut host, view, _) = scene(true);
    let from = host.read_entity(&view, |v| {
        point(&v.openpencil.doc, STUDIO, FRAME, 345., 175.)
    });
    assert!(host.click(from));
    host.render_scene().unwrap();
    let (bounds, before) = get_canvas_geometry(STUDIO).unwrap();
    let saved = host.read_entity(&view, |v| v.openpencil.doc.clone());
    let mut total = Point2D::ZERO;
    let at = bounds.origin + Point2D::new(212., 209.);
    for delta in [
        Point2D::new(-37.5, 0.),
        Point2D::new(0., 52.75),
        Point2D::new(-18.25, 6.75),
    ] {
        assert!(
            host.scroll_wheel(at, delta.x, delta.y, Modifiers::empty()),
            "studio canvas must consume two-finger scroll"
        );
        total += delta;
    }
    host.render_scene().unwrap();
    let (_, after) = get_canvas_geometry(STUDIO).unwrap();
    close(after.pan, before.pan + total);
    assert_eq!(after.zoom, before.zoom);
    host.read_entity(&view, |v| {
        assert_eq!(v.openpencil.doc, saved);
        assert_eq!(v.openpencil.selected_node_id.as_deref(), Some(FRAME));
        assert!(v.openpencil.undo_stack.is_empty());
    });
    for panel in [
        "op-studio-left-rail",
        "op-studio-right-rail",
        "op-studio-tool-dock",
    ] {
        let rect = host
            .window()
            .element_bounds(&jian_ui::ElementId::from(panel))
            .unwrap();
        host.scroll_wheel(
            rect.origin + Point2D::new(10., 15.),
            42.,
            -32.,
            Modifiers::empty(),
        );
        host.render_scene().unwrap();
        assert_eq!(get_canvas_geometry(STUDIO).unwrap().1, after);
    }
    // Hit-testing must use the new transform immediately after panning.
    let text = host.read_entity(&view, |v| {
        point(&v.openpencil.doc, STUDIO, "card-title", 26., 8.)
    });
    assert!(host.click(text));
    host.read_entity(&view, |v| {
        assert_eq!(v.openpencil.selected_node_id.as_deref(), Some("card-title"))
    });
}

#[test]
fn zoomed_drag_is_in_screen_pixels_and_tiny_motion_still_selects_the_leaf() {
    let (mut host, view, _) = scene(true);
    let zoom = host
        .window()
        .element_bounds(&jian_ui::ElementId::from("op-zoom-in"))
        .unwrap();
    host.click(zoom.origin + Point2D::new(8., 8.));
    host.render_scene().unwrap();
    let pt = |host: &WgpuWindowHost| {
        host.read_entity(&view, |v| {
            point(&v.openpencil.doc, STUDIO, "card-title", 26., 8.)
        })
    };
    let start = pt(&host);
    drag(&mut host, start, Point2D::new(1., -1.));
    host.read_entity(&view, |v| {
        assert_eq!(v.openpencil.selected_node_id.as_deref(), Some("card-title"));
        assert!(v.openpencil.undo_stack.is_empty());
    });
    let start = pt(&host);
    let delta = Point2D::new(-49., -73.);
    drag(&mut host, start, delta);
    close(pt(&host), start + delta);
    host.read_entity(&view, |v| {
        assert_eq!(v.openpencil.selected_node_id.as_deref(), Some(FRAME));
        assert_eq!(v.openpencil.doc.find_node(0, "card-title").unwrap().x, None);
        assert_eq!(v.openpencil.undo_stack.len(), 1);
    });
}
