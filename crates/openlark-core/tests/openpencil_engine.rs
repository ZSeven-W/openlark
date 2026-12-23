use std::path::PathBuf;

use openlark_core::openpencil::{
    analyze_op_dsl, answer_op_dsl_question, compute_scene_rects, create_starter_op_doc,
    export_op_code, lint_op_document, render_op_to_svg, wcag_contrast_ratio, OpCodeTarget,
    OpCornerRadius, OpDocument, OpFill, OpLayout, OpLintSeverity, OpNode, OpNodeKind, OpPadding,
    OpSize, OpStroke, OpTemplateKind, OpVariable,
};
use serde_json::json;

fn design_file(name: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push("../../design");
    path.push(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

#[test]
fn parse_and_roundtrip_real_find_replace_op() {
    let raw = design_file("find-replace.op");
    let doc = OpDocument::from_op_json(&raw).expect("find-replace.op should parse");

    assert_eq!(doc.version, "0.8.5");
    assert_eq!(doc.name, "OpenPencil CLI Session");
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(doc.total_node_count(), 34);
    assert!(doc.extra.contains_key("editorMeta"));

    // Verify forward-compatible unknown node kind (`text_input`) and extra fields (`role`, `value`).
    let search_bar = doc.find_node(0, "n8").expect("n8 should exist");
    assert_eq!(search_bar.node_type, OpNodeKind::Frame);
    assert_eq!(
        search_bar.extra.get("role").and_then(|v| v.as_str()),
        Some("search-bar")
    );

    let has_text_input = doc
        .compute_scene_rects(0)
        .iter()
        .any(|r| r.kind == OpNodeKind::Other("text_input".to_string()));
    assert!(has_text_input, "find-replace.op contains text_input nodes");

    // Round-trip pretty and compact JSON without losing nodes or extra fields.
    let serialized = doc.to_op_json().expect("pretty serialize");
    let compact = doc.to_op_json_compact().expect("compact serialize");
    assert!(compact.len() < serialized.len());
    assert!(serialized.contains("\"editorMeta\""));
    assert!(serialized.contains("\"text_input\""));
    assert!(serialized.contains("\"children\""));

    let reparsed = OpDocument::from_op_json(&serialized).expect("reparse find-replace.op");
    assert_eq!(reparsed.total_node_count(), 34);
    assert_eq!(reparsed.extra.get("editorMeta"), doc.extra.get("editorMeta"));
    assert_eq!(
        reparsed.find_node(0, "n8").and_then(|n| n.extra.get("role")),
        doc.find_node(0, "n8").and_then(|n| n.extra.get("role"))
    );

    // Check resolved absolute coordinates for nested absolute layout.
    let rects = compute_scene_rects(&doc, 0);
    assert_eq!(rects.len(), 34);
    let n1 = rects.iter().find(|r| r.id == "n1").unwrap();
    let n2 = rects.iter().find(|r| r.id == "n2").unwrap();
    let n3 = rects.iter().find(|r| r.id == "n3").unwrap();
    assert_eq!((n1.x, n1.y, n1.width, n1.height), (0.0, 0.0, 1280.0, 600.0));
    assert_eq!((n2.x, n2.y, n2.width, n2.height), (100.0, 100.0, 405.0, 185.0));
    assert_eq!((n3.x, n3.y), (124.0, 116.0));
    assert!(n3.width > 20.0 && n3.height > 14.0);
    assert_eq!(n3.fill_hex.as_deref(), Some("#1456F0"));

    // SVG export validity.
    let svg = render_op_to_svg(&doc, 0);
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains("在文档内查找"));
    assert!(svg.contains("#1456F0"));
}

#[test]
fn parse_and_roundtrip_real_jiange_op_with_variables_and_flex() {
    let raw = design_file("jiange.op");
    let doc = OpDocument::from_op_json(&raw).expect("jiange.op should parse");

    assert_eq!(doc.version, "0.8.5");
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(doc.total_node_count(), 498);

    // Design variables check ($primary, $canvas, $text, $radius, var(--primary)).
    assert_eq!(doc.resolve_color("$primary"), "#3370FF");
    assert_eq!(doc.resolve_color("var(--primary)"), "#3370FF");
    assert_eq!(doc.resolve_color("$canvas"), "#FFFFFF");
    assert_eq!(doc.resolve_color("$text-secondary"), "#646A73");
    assert_eq!(doc.resolve_color("#123456"), "#123456");
    assert_eq!(doc.resolve_number(&json!("$radius")), Some(8.0));
    assert_eq!(doc.resolve_number(&json!("var(--radius)")), Some(8.0));
    assert_eq!(doc.resolve_number(&json!(16.5)), Some(16.5));

    // Preserve unknown extra fields like `animations` and `screen` across round-trip.
    let n506 = doc.find_node(0, "n506").expect("n506 should exist");
    assert!(n506.extra.contains_key("animations"));
    let serialized = doc.to_op_json().expect("serialize jiange.op");
    let reparsed = OpDocument::from_op_json(&serialized).expect("reparse jiange.op");
    assert_eq!(reparsed.total_node_count(), 498);
    assert_eq!(reparsed.variables.len(), doc.variables.len());
    assert!(
        reparsed
            .find_node(0, "n506")
            .unwrap()
            .extra
            .contains_key("animations")
    );

    // Verify horizontal flex layout with fill_container on Login screen (n499 -> n500 + n519).
    let rects = compute_scene_rects(&doc, 0);
    assert_eq!(rects.len(), 498);
    let login = rects.iter().find(|r| r.id == "n499").unwrap();
    let hero = rects.iter().find(|r| r.id == "n500").unwrap();
    let right_pane = rects.iter().find(|r| r.id == "n519").unwrap();
    let badge = rects.iter().find(|r| r.id == "n502").unwrap();
    let badge_text = rects.iter().find(|r| r.id == "n503").unwrap();

    assert_eq!(login.width, 1280.0);
    assert_eq!(login.height, 800.0);
    assert_eq!(hero.width, 560.0);
    assert_eq!(hero.height, 800.0);
    assert_eq!(right_pane.x, 560.0);
    assert_eq!(right_pane.width, 720.0);
    assert_eq!(right_pane.height, 800.0);
    assert_eq!(badge.fill_hex.as_deref(), Some("#3370FF"));
    assert_eq!(badge_text.fill_hex.as_deref(), Some("#FFFFFF"));

    // Exporters on real 498-node document.
    let svg = render_op_to_svg(&doc, 0);
    assert!(svg.contains("<svg"));
    assert!(svg.contains("<ellipse"));
    assert!(svg.contains("一起写，一起想"));

    let html = export_op_code(&doc, 0, OpCodeTarget::HtmlTailwind);
    assert!(html.contains("flex flex-row"));
    assert!(html.contains("#3370FF"));

    let jsx = export_op_code(&doc, 0, OpCodeTarget::ReactJsx);
    assert!(jsx.contains("export function "));
    assert!(jsx.contains("className="));

    let css = export_op_code(&doc, 0, OpCodeTarget::CssVariables);
    assert!(css.contains(":root {"));
    assert!(css.contains("--op-primary: #3370FF;"));
    assert!(css.contains("--op-radius: 8px;"));

    let arkts = export_op_code(&doc, 0, OpCodeTarget::ArkTs);
    assert!(arkts.contains("@Component"));
    assert!(arkts.contains("Row(") || arkts.contains("Row()"));
    assert!(arkts.contains("Column(") || arkts.contains("Column()"));
    assert!(arkts.contains("Text('一起写，一起想')"));
}

#[test]
fn multipage_document_and_mutations_and_hit_testing() {
    let mut doc = OpDocument::new("Interactive Studio Doc");
    doc.set_variable("brand", OpVariable::color("#1456F0"));

    // Add container + two overlapping rects + text node.
    let mut frame = OpNode::frame("root", "Canvas", 600.0, 400.0);
    frame.x = Some(0.0);
    frame.y = Some(0.0);
    frame.fill = vec![OpFill::solid("#FFFFFF")];
    doc.add_node(0, None, frame).unwrap();

    let mut front = OpNode::rect("rect-front", "Front Layer", 120.0, 80.0, "#00B42A");
    front.x = Some(100.0);
    front.y = Some(70.0);
    doc.add_node(0, Some("root"), front).unwrap();

    let mut back = OpNode::rect("rect-back", "Back Layer", 200.0, 120.0, "$brand");
    back.x = Some(50.0);
    back.y = Some(50.0);
    doc.add_node(0, Some("root"), back).unwrap();

    let mut label = OpNode::text("lbl-1", "Label", "Hello", 16.0, "#1F2329");
    label.x = Some(300.0);
    label.y = Some(50.0);
    doc.add_node(0, Some("root"), label).unwrap();

    // Hit-test returns top-most visible unlocked node: the first child is in front.
    assert_eq!(doc.hit_test(0, 120.0, 90.0).as_deref(), Some("rect-front"));
    assert_eq!(doc.hit_test(0, 60.0, 60.0).as_deref(), Some("rect-back"));
    assert_eq!(doc.hit_test(0, 10.0, 10.0).as_deref(), Some("root"));
    assert_eq!(doc.hit_test(0, 999.0, 999.0), None);

    // Locking top node lets hit_test fall through to node underneath.
    assert_eq!(doc.toggle_locked(0, "rect-front"), Some(true));
    assert_eq!(doc.hit_test(0, 120.0, 90.0).as_deref(), Some("rect-back"));
    assert_eq!(doc.toggle_locked(0, "rect-front"), Some(false));
    assert_eq!(doc.hit_test(0, 120.0, 90.0).as_deref(), Some("rect-front"));

    // Hiding top node also skips it in hit_test.
    assert_eq!(doc.toggle_visible(0, "rect-front"), Some(false));
    assert_eq!(doc.hit_test(0, 120.0, 90.0).as_deref(), Some("rect-back"));
    assert_eq!(doc.toggle_visible(0, "rect-front"), Some(true));

    // Move, resize, fill, text updates.
    assert!(doc.move_node(0, "rect-front", 20.0, 30.0));
    assert!(doc.resize_node(0, "rect-front", 150.0, 95.0));
    assert!(doc.update_node_fill(0, "rect-front", "#FF8800"));
    assert!(doc.update_node_text(0, "lbl-1", "Updated Title"));

    let updated_front = doc.find_node(0, "rect-front").unwrap();
    assert_eq!(updated_front.x, Some(120.0));
    assert_eq!(updated_front.y, Some(100.0));
    assert_eq!(updated_front.width, Some(OpSize::Fixed(150.0)));
    assert_eq!(updated_front.height, Some(OpSize::Fixed(95.0)));
    assert_eq!(
        updated_front.fill.first().and_then(OpFill::primary_color),
        Some("#FF8800")
    );
    assert_eq!(
        doc.find_node(0, "lbl-1").unwrap().content.as_deref(),
        Some("Updated Title")
    );

    // Duplicate & delete.
    let dup_id = doc
        .duplicate_node(0, "rect-front")
        .expect("duplicate should succeed");
    assert_ne!(dup_id, "rect-front");
    assert!(doc.find_node(0, &dup_id).is_some());
    let order: Vec<&str> = doc.pages[0].children[0].children.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(order[..2], [dup_id.as_str(), "rect-front"], "a copy lands in front");
    assert!(doc.delete_node(0, &dup_id));
    assert!(doc.find_node(0, &dup_id).is_none());

    // Multi-page operations & serialization using `"pages"`.
    let page2 = doc.add_page("Components");
    assert_eq!(page2, 1);
    assert_eq!(doc.pages.len(), 2);
    doc.add_node(page2, None, OpNode::rect("p2-r", "Swatch", 48.0, 48.0, "$brand"))
        .unwrap();

    let multi_json = doc.to_op_json().unwrap();
    assert!(multi_json.contains("\"pages\""));
    let parsed_multi = OpDocument::from_op_json(&multi_json).unwrap();
    assert_eq!(parsed_multi.pages.len(), 2);
    assert_eq!(parsed_multi.pages[1].name, "Components");
    assert_eq!(parsed_multi.page_node_count(1), 1);

    assert!(doc.remove_page(1));
    assert_eq!(doc.pages.len(), 1);
    assert!(!doc.remove_page(0), "cannot remove the last remaining page");
}

#[test]
fn design_lint_detects_all_quality_and_accessibility_rules() {
    let mut doc = OpDocument::new("Lint Showcase");
    doc.set_variable("primary", OpVariable::color("#3370FF"));

    let mut root = OpNode::frame("canvas", "Root Canvas", 800.0, 600.0);
    root.x = Some(0.0);
    root.y = Some(0.0);
    root.fill = vec![OpFill::solid("#FFFFFF")];

    // 1. Low-contrast text on white background (#CCCCCC on #FFFFFF ~ 1.61:1 < 4.5:1)
    let low_contrast = OpNode::text("low-c", "Muted Caption", "Hard to read", 12.0, "#CCCCCC");

    // 2. Empty text node
    let empty_text = OpNode::text("empty-t", "Empty Label", "   ", 14.0, "#1F2329");

    // 3. Tiny touch target (< 24px button)
    let mut tiny_btn = OpNode::frame("tiny-btn", "Close Button", 16.0, 16.0);
    tiny_btn.x = Some(10.0);
    tiny_btn.y = Some(10.0);
    tiny_btn.fill = vec![OpFill::solid("#3370FF")]; // Also triggers hardcoded-color-token!
    tiny_btn.extra.insert("role".into(), json!("button"));

    // 4. Unnamed node with off-canvas negative coords
    let mut off_canvas = OpNode::new("neg-node", OpNodeKind::Rectangle);
    off_canvas.x = Some(-20.0);
    off_canvas.y = Some(40.0);
    off_canvas.width = Some(OpSize::Fixed(50.0));
    off_canvas.height = Some(OpSize::Fixed(50.0));
    off_canvas.fill = vec![OpFill::solid("#1F2329")];

    // 5. Duplicate ID node
    let mut dup = OpNode::rect("tiny-btn", "Duplicate Node", 40.0, 40.0, "#00B42A");
    dup.x = Some(100.0);
    dup.y = Some(100.0);

    root.children = vec![low_contrast, empty_text, tiny_btn, off_canvas, dup];
    doc.add_node(0, None, root).unwrap();

    let issues = lint_op_document(&doc, 0);
    let rules: Vec<&str> = issues.iter().map(|i| i.rule.as_str()).collect();

    assert!(rules.contains(&"contrast-aa"), "expected contrast-aa in {rules:?}");
    assert!(rules.contains(&"empty-text"), "expected empty-text in {rules:?}");
    assert!(
        rules.contains(&"touch-target-size"),
        "expected touch-target-size in {rules:?}"
    );
    assert!(
        rules.contains(&"hardcoded-color-token"),
        "expected hardcoded-color-token in {rules:?}"
    );
    assert!(
        rules.contains(&"off-canvas-coords"),
        "expected off-canvas-coords in {rules:?}"
    );
    assert!(rules.contains(&"unnamed-node"), "expected unnamed-node in {rules:?}");
    assert!(
        rules.contains(&"duplicate-node-id"),
        "expected duplicate-node-id in {rules:?}"
    );
    assert!(issues
        .iter()
        .any(|i| i.rule == "duplicate-node-id" && i.severity == OpLintSeverity::Error));

    // Sanity check WCAG contrast helper directly.
    let bw = wcag_contrast_ratio("#000000", "#FFFFFF").unwrap();
    assert!((bw - 21.0).abs() < 0.05);
}

#[test]
fn all_five_starter_templates_roundtrip_layout_svg_and_codegen() {
    let templates = [
        OpTemplateKind::UiCard,
        OpTemplateKind::MobileScreen,
        OpTemplateKind::LandingHero,
        OpTemplateKind::ArchitectureDiagram,
        OpTemplateKind::ComponentKit,
    ];

    for kind in templates {
        let doc = create_starter_op_doc(kind);
        assert!(!doc.name.is_empty());
        assert!(!doc.variables.is_empty());
        assert!(doc.total_node_count() >= 6, "template {kind:?} should be rich");

        let json = doc.to_op_json().expect("template serialize");
        let reparsed = OpDocument::from_op_json(&json).expect("template reparse");
        assert_eq!(reparsed.total_node_count(), doc.total_node_count());

        let rects = compute_scene_rects(&doc, 0);
        assert_eq!(rects.len(), doc.total_node_count());
        assert!(rects.iter().all(|r| r.width >= 0.0 && r.height >= 0.0));

        // Ensure zero Error-level lint issues on built-in templates.
        let lint = lint_op_document(&doc, 0);
        let errors: Vec<_> = lint
            .iter()
            .filter(|i| i.severity == OpLintSeverity::Error)
            .collect();
        assert!(errors.is_empty(), "template {kind:?} had lint errors: {errors:?}");

        let svg = render_op_to_svg(&doc, 0);
        assert!(svg.starts_with("<svg"));
        assert!(svg.trim_end().ends_with("</svg>"));

        for target in [
            OpCodeTarget::HtmlTailwind,
            OpCodeTarget::ReactJsx,
            OpCodeTarget::CssVariables,
            OpCodeTarget::ArkTs,
        ] {
            let code = export_op_code(&doc, 0, target);
            assert!(
                !code.trim().is_empty(),
                "codegen {target:?} for {kind:?} should be non-empty"
            );
        }
    }
}

#[test]
fn svg_xml_escaping_and_gradient_and_corner_radius_variants() {
    let mut doc = OpDocument::new("SVG Escape & Shapes");
    let mut container = OpNode::frame("c1", "Container", 300.0, 200.0);
    container.layout = Some(OpLayout::Vertical);
    container.padding = Some(OpPadding::Sides([12.0, 16.0, 12.0, 16.0]));
    container.corner_radius = Some(OpCornerRadius::Corners([8.0, 12.0, 8.0, 12.0]));
    container.fill = vec![OpFill::LinearGradient {
        angle: Some(90.0),
        stops: vec![
            openlark_core::openpencil::OpGradientStop {
                offset: 0.0,
                color: "#3370FF".to_string(),
            },
            openlark_core::openpencil::OpGradientStop {
                offset: 1.0,
                color: "#1456F0".to_string(),
            },
        ],
        opacity: None,
        enabled: None,
        extra: Default::default(),
    }];
    container.stroke = Some(OpStroke::solid("#DEE0E3", 2.0));

    let txt = OpNode::text("t1", "Escaped", "A < B & \"C\" > 'D'", 14.0, "#FFFFFF");
    let mut poly = OpNode::new("p1", OpNodeKind::Polygon);
    poly.fill = vec![OpFill::solid("#FFD666")];
    container.children = vec![txt, poly];
    doc.add_node(0, None, container).unwrap();

    let svg = render_op_to_svg(&doc, 0);
    assert!(svg.contains("A &lt; B &amp; &quot;C&quot; &gt; &apos;D&apos;"));
    assert!(svg.contains("<polygon"));
    // Every corner keeps its own radius.
    assert!(svg.contains("A8 8") && svg.contains("A12 12"));
}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
#[test]
fn live_mcp_client_json_rpc_bridge_over_loopback() {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    use openlark_core::openpencil::OpenPencilMcpClient;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().unwrap();

    // Serve 5 sequential JSON-RPC 2.0 requests (ping, batch_get, get_variables, export_code, push_document).
    let handle = thread::spawn(move || {
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = vec![0u8; 65536];
            let n = stream.read(&mut buf).expect("read");
            let req_text = String::from_utf8_lossy(&buf[..n]);
            let body = req_text.split("\r\n\r\n").nth(1).unwrap_or("{}");
            let req_json: serde_json::Value = serde_json::from_str(body).unwrap_or(json!({}));
            let id = req_json.get("id").cloned().unwrap_or(json!(1));
            let method = req_json.get("method").and_then(|v| v.as_str()).unwrap_or("");
            let tool = req_json
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let result = match (method, tool) {
                ("ping", _) => json!({ "ok": true }),
                ("tools/call", "batch_get") => json!({ "nodes": [{ "id": "n1", "type": "frame" }] }),
                ("tools/call", "get_variables") => json!({
                    "variables": {
                        "primary": { "type": "color", "value": "#3370FF" }
                    }
                }),
                ("tools/call", "export_code") => json!({ "code": "<div class=\"p-4\" />" }),
                ("tools/call", "push_document") => json!({ "accepted": true }),
                _ => json!({ "unknown": true }),
            };

            let resp_body = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result,
            })
            .to_string();
            let http = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                resp_body.len(),
                resp_body
            );
            stream.write_all(http.as_bytes()).expect("write");
        }
    });

    let client = OpenPencilMcpClient::with_timeout(
        format!("http://{addr}/mcp"),
        Duration::from_secs(3),
    )
    .expect("create mcp client");

    assert!(client.ping().expect("ping"));
    let batch = client.batch_get("design/jiange.op").expect("batch_get");
    assert_eq!(batch["nodes"][0]["id"], "n1");

    let vars = client.get_variables().expect("get_variables");
    assert_eq!(vars.get("primary").unwrap().value, json!("#3370FF"));

    let code = client.export_code("html").expect("export_code");
    assert!(code.contains("p-4"));

    let starter = create_starter_op_doc(OpTemplateKind::UiCard);
    let pushed = client.push_op_document(&starter).expect("push_op_document");
    assert_eq!(pushed["accepted"], json!(true));

    handle.join().expect("server thread finished");
}

#[test]
fn op_dsl_analysis_decomposes_jiange_and_find_replace_modules_and_layouts() {
    let jiange_raw = design_file("jiange.op");
    let jiange = OpDocument::from_op_json(&jiange_raw).expect("parse jiange.op");
    let analysis = analyze_op_dsl(&jiange, "jiange.op");

    assert_eq!(analysis.module_count, 7);
    assert_eq!(analysis.variable_count, 14);
    let names: Vec<&str> = analysis.modules.iter().map(|m| m.name.as_str()).collect();
    for expected in [
        "Login",
        "App · Doc",
        "App · Presence",
        "Editor · Rich",
        "Trash",
        "Share",
        "Bitable",
    ] {
        assert!(names.contains(&expected), "missing module {expected} in {names:?}");
    }
    assert!(analysis.dsl_tree.contains("Sidebar"));
    assert!(analysis.dsl_tree.contains("TopBar"));
    assert!(analysis.dsl_tree.contains("ShareDialog"));

    let answer = answer_op_dsl_question(&jiange, "jiange.op", "这个设计稿有哪些模块和布局？");
    assert!(answer.contains("7 个页面模块"));
    assert!(answer.contains("App · Doc"));
    assert!(answer.contains("```dsl"));
    assert!(answer.contains("horizontal"));
    assert!(answer.contains("vertical"));

    let find_raw = design_file("find-replace.op");
    let find_doc = OpDocument::from_op_json(&find_raw).expect("parse find-replace.op");
    let find_analysis = analyze_op_dsl(&find_doc, "find-replace.op");
    assert_eq!(find_analysis.module_count, 1);
    assert_eq!(find_analysis.modules[0].name, "Find and replace reference");
}
