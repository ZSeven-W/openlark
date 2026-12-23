use serde_json::{json, Value};

use super::*;

fn page(children: Value) -> OpDocument {
    let source = json!({ "version": "0.8.5", "name": "T", "children": children });
    OpDocument::from_op_json(&source.to_string()).unwrap()
}

fn text_node(props: Value) -> ResolvedOpNode {
    let mut node = json!({ "id": "t", "type": "text", "fontSize": 20, "content": "x" });
    node.as_object_mut()
        .unwrap()
        .extend(props.as_object().unwrap().clone());
    compute_scene_rects(&page(json!([node])), 0).remove(0)
}

fn lines(node: &ResolvedOpNode) -> Vec<&str> {
    let text = node.style.text.as_ref().unwrap();
    text.lines
        .iter()
        .map(|line| &text.text[line.start..line.end])
        .collect()
}

#[test]
fn colors_accept_css_forms() {
    assert_eq!(OpColor::parse("#fff"), Some(OpColor::rgb(255, 255, 255)));
    let glow = OpColor::parse("rgba(124, 92, 255, 0.45)").unwrap();
    assert_eq!((glow.r, glow.g, glow.b, glow.a), (124, 92, 255, 0.45));
    assert_eq!(OpColor::parse("#11223380").unwrap().a, 128.0 / 255.0);
    assert_eq!(OpColor::parse("$missing"), None);
    assert_eq!(OpColor::parse("#ééé"), None);
}

#[test]
fn text_wraps_only_when_its_width_is_fixed() {
    let words = "The quick brown fox jumps over the lazy dog";
    let wrapped = text_node(json!({ "content": words, "width": 160, "textGrowth": "fixed-width" }));
    assert!(lines(&wrapped).len() > 2, "{:?}", lines(&wrapped));
    assert_eq!(lines(&wrapped).join(" "), words);
    assert!(wrapped.height > 60.0);
    let single = text_node(json!({ "content": words, "width": 900 }));
    assert_eq!(lines(&single), [words]);
}

#[test]
fn chinese_wraps_without_stranding_punctuation() {
    let node = text_node(json!({
        "content": "知识图谱，展示模块。", "width": 80, "textGrowth": "fixed-width"
    }));
    let lines = lines(&node);
    assert!(lines.len() >= 2);
    assert!(
        lines.iter().all(|line| !line.starts_with(['，', '。'])),
        "{lines:?}"
    );
}

#[test]
fn one_long_word_breaks_between_characters() {
    let node =
        text_node(json!({ "content": "a".repeat(60), "width": 120, "textGrowth": "fixed-width" }));
    assert!(lines(&node).len() > 3);
    assert_eq!(lines(&node).concat().len(), 60);
}

#[test]
fn alignment_offsets_lines_inside_the_box() {
    let node =
        |align: &str| text_node(json!({ "content": "Hi", "width": 200, "textAlign": align }));
    let x = |node: ResolvedOpNode| node.style.text.unwrap().lines[0].x;
    assert_eq!(x(node("left")), 0.0);
    let (center, right) = (x(node("center")), x(node("right")));
    assert!(center > 80.0 && (right - center * 2.0).abs() < 0.01);
}

#[test]
fn icons_resolve_by_current_and_former_names() {
    let house = op_icon_path("lucide", "house").unwrap();
    assert_eq!(op_icon_path("", "home"), Some(house));
    assert!(op_icon_path("lucide", "check-circle").is_some());
    assert!(op_icon_path("lucide", "not-an-icon").is_none());
    assert!(op_icon_path("Material Symbols Rounded", "home").is_none());
}

#[test]
fn path_bounds_follow_curves_and_arcs() {
    let close = |d: &str, want: [f32; 4]| {
        let got = path::bounds(d).unwrap();
        assert!(
            got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.1),
            "{d}: {got:?}"
        );
    };
    close("M2 3h10v5H2z", [2.0, 3.0, 10.0, 5.0]);
    close("M0 0C0 10 10 10 10 0", [0.0, 0.0, 10.0, 7.5]);
    close("M0 5a5 5 0 0110 0", [0.0, 0.0, 10.0, 5.0]);
    assert_eq!(path::bounds("M0 0 L nope"), None);
}

#[test]
fn svg_draws_every_kind_of_layer() {
    let doc = page(json!([{
        "id": "root", "type": "frame", "width": 400, "height": 300, "cornerRadius": 16,
        "fill": [{ "type": "linear_gradient", "angle": 90, "stops": [
            { "offset": 0, "color": "#7C5CFF" }, { "offset": 1, "color": "#22D3EE" }] }],
        "effects": [{ "type": "shadow", "offsetX": 0, "offsetY": 8, "blur": 24, "spread": 0, "color": "#00000033" }],
        "children": [
            { "id": "icon", "type": "icon_font", "iconFontName": "search", "x": 8, "y": 8, "width": 24, "height": 24,
              "fill": [{ "type": "solid", "color": "#FF0000" }] },
            { "id": "tilt", "type": "rectangle", "x": 40, "y": 40, "width": 40, "height": 40, "rotation": 45,
              "stroke": { "thickness": { "bottom": 2 }, "fill": [{ "type": "solid", "color": "#00FF00" }] } },
            { "id": "on", "type": "switch", "x": 0, "y": 200, "width": 44, "height": 24, "checked": true },
            { "id": "photo", "type": "image", "x": 100, "y": 100, "width": 50, "height": 50, "src": "https://example.com/a.png" }
        ]
    }]));
    let svg = render_op_to_svg(&doc, 0);
    // The gradient runs left to right for the `.op` angle of 90 degrees.
    assert!(svg.contains("<linearGradient id=\"paint2\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"150\" x2=\"400\" y2=\"150\">"), "{svg}");
    for expected in [
        "id=\"icon\"",
        "rotate(45 60 60)",
        "stroke=\"#00FF00\"",
        "feGaussianBlur",
        "clip-path",
        "on::1",
    ] {
        assert!(svg.contains(expected), "missing {expected}\n{svg}");
    }
    assert!(
        !svg.contains("example.com"),
        "an exported file must not load remote pictures"
    );
    assert_eq!(svg.matches("<g").count(), svg.matches("</g>").count());
}

#[test]
fn host_boxes_replace_the_built_in_layout() {
    let doc = page(json!([{ "id": "a", "type": "rectangle", "width": 10, "height": 10 }]));
    let rects = OpRects::from([("a".to_string(), [5.0, 6.0, 70.0, 80.0])]);
    let node = resolve_scene(&doc, 0, &rects, &mut estimate_width).remove(0);
    assert_eq!(
        (node.x, node.y, node.width, node.height),
        (5.0, 6.0, 70.0, 80.0)
    );
}

#[test]
fn the_first_sibling_is_in_front() {
    let doc = page(json!([{
        "id": "root", "type": "frame", "width": 100, "height": 100, "layout": "none",
        "stroke": { "thickness": 2, "fill": [{ "type": "solid", "color": "#0000FF" }] },
        "children": [
            { "id": "icon", "type": "rectangle", "width": 20, "height": 20 },
            { "id": "group", "type": "frame", "width": 50, "height": 50, "layout": "none", "children": [
                { "id": "inner", "type": "rectangle", "width": 10, "height": 10 }
            ] },
            { "id": "back", "type": "rectangle", "width": 100, "height": 100,
              "fill": [{ "type": "solid", "color": "#FFFFFF" }] }
        ]
    }]));
    let ids: Vec<String> = compute_scene_rects(&doc, 0)
        .into_iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, ["root", "back", "group", "inner", "icon"]);
    assert_eq!(doc.hit_test(0, 5.0, 5.0).as_deref(), Some("icon"));
    // The frame's border is not hidden by a child that fills it.
    let svg = render_op_to_svg(&doc, 0);
    assert!(svg.find("#0000FF").unwrap() > svg.find("id=\"back\"").unwrap());
}

#[test]
fn lines_run_between_their_end_points() {
    let mut doc = page(json!([
        { "id": "up", "type": "line", "x": 10, "y": 100, "x2": 40, "y2": -30 }
    ]));
    // A layout engine reports no size for a line.
    let rects = OpRects::from([("up".to_string(), [10.0, 100.0, 0.0, 0.0])]);
    let node = resolve_scene(&doc, 0, &rects, &mut estimate_width).remove(0);
    assert_eq!(
        (node.x, node.y, node.width, node.height),
        (10.0, 70.0, 40.0, 30.0)
    );
    assert!(node.style.flip_x, "it rises to the right");
    assert!(doc.resize_node(0, "up", 80.0, 60.0));
    let node = compute_scene_rects(&doc, 0).remove(0);
    assert_eq!((node.y, node.width, node.height), (40.0, 80.0, 60.0));
}

#[test]
fn containers_grow_with_the_text_they_wrap() {
    let words = "Connect tools and trigger complex pipelines with no manual work";
    let card = |id: &str| {
        json!({ "id": id, "type": "frame", "width": "fill_container",
        "layout": "vertical", "gap": 8, "padding": 10, "children": [
            { "id": format!("{id}-text"), "type": "text", "fontSize": 16, "content": words,
              "width": "fill_container", "textGrowth": "fixed-width" },
            { "id": format!("{id}-more"), "type": "rectangle", "width": 20, "height": 20 }
        ] })
    };
    let nodes = compute_scene_rects(
        &page(json!([{
            "id": "root", "type": "frame", "width": 400, "layout": "vertical", "gap": 10, "children": [
                { "id": "row", "type": "frame", "width": "fill_container", "layout": "horizontal",
                  "gap": 20, "children": [card("a"), card("b")] },
                { "id": "after", "type": "rectangle", "width": 10, "height": 10 }
            ]
        }])),
        0,
    );
    let node = |id: &str| nodes.iter().find(|node| node.id == id).unwrap();
    let (text, more, row) = (node("a-text"), node("a-more"), node("row"));
    assert!(text.height > 60.0, "wraps in half the row: {}", text.height);
    assert!(more.y >= text.y + text.height + 7.9);
    assert!((row.height - (text.height + 48.0)).abs() < 0.1);
    assert!(node("after").y >= row.y + row.height + 9.9);
}
