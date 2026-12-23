use serde_json::{json, Value};

use crate::openpencil::{OpDocument, OpFill, OpThickness};

fn round_trip(source: &Value) -> (OpDocument, Value) {
    let doc = OpDocument::from_op_json(&source.to_string()).expect("opens");
    let saved = serde_json::from_str(&doc.to_op_json().unwrap()).unwrap();
    (doc, saved)
}

#[test]
fn rich_values_open_and_survive_a_save() {
    let source = json!({
        "version": "0.8.5", "name": "Rich",
        "variables": { "--space": { "type": "number", "value": 24 } },
        "children": [{
            "id": "root", "type": "frame", "gap": "$--space",
            "stroke": { "thickness": { "bottom": 1.0 }, "fill": [{ "type": "solid", "color": "#000000" }] },
            "fill": [
                { "type": "radial_gradient", "cx": 0.25, "cy": 0.5, "radius": 0.75,
                  "stops": [{ "offset": 0.0, "color": "#ffffff" }, { "offset": 1.0, "color": "#000000" }] },
                { "type": "mesh_gradient", "rows": 1, "cols": 1, "stops": [{ "row": 0, "col": 0, "color": "#123456" }] },
                { "type": "shader", "preset": "spark_burst", "uniforms": { "origin": [0.5, 0.5] } }
            ],
            "children": [
                { "id": "t", "type": "text", "content": [{ "text": "Hello " }, { "text": "world", "fontWeight": 700 }] },
                { "id": "s", "type": "rectangle", "stroke": { "thickness": [1.0, 0.0, 0.0, 0.0] } }
            ]
        }]
    });
    let (doc, saved) = round_trip(&source);
    let root = &doc.pages[0].children[0];
    assert_eq!(root.gap, Some(24.0));
    assert_eq!(root.children[0].content.as_deref(), Some("Hello world"));
    assert_eq!(
        root.stroke.as_ref().unwrap().thickness.sides(),
        [0.0, 0.0, 1.0, 0.0]
    );
    assert!(matches!(root.fill[1], OpFill::Other(_)));
    assert_eq!(saved, source);
}

#[test]
fn an_edited_value_replaces_the_token() {
    let source = json!({
        "version": "0.8.5", "name": "Edit",
        "children": [{ "id": "root", "type": "frame", "gap": "$missing", "children": [] }]
    });
    let mut doc = OpDocument::from_op_json(&source.to_string()).unwrap();
    assert_eq!(doc.pages[0].children[0].gap, Some(0.0));
    doc.pages[0].children[0].gap = Some(12.0);
    let saved: Value = serde_json::from_str(&doc.to_op_json().unwrap()).unwrap();
    assert_eq!(saved["children"][0]["gap"], json!(12.0));
    assert!(saved["children"][0].get("$lifted").is_none());
}

#[test]
fn thickness_reads_every_authored_form() {
    let read = |value: Value| {
        serde_json::from_value::<OpThickness>(value)
            .unwrap()
            .sides()
    };
    assert_eq!(read(json!(2)), [2.0; 4]);
    assert_eq!(read(json!([1, 2])), [1.0, 2.0, 1.0, 2.0]);
    assert_eq!(read(json!({ "top": 3 })), [3.0, 0.0, 0.0, 0.0]);
    assert_eq!(OpThickness::default().max(), 1.0);
}
