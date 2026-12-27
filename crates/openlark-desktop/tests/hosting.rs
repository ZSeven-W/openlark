use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
use openlark_ui::OpenLarkAppView;
use serde_json::Value;

fn click(host: &mut WgpuWindowHost, id: &'static str) {
    host.render_offscreen_rgba8().unwrap();
    let rect = host.window().element_bounds(&id.into()).expect(id);
    let pt = rect.origin + rect.size * 0.5;
    host.mouse_move(pt, Modifiers::empty());
    host.mouse_down(pt, MouseButton::Left, Modifiers::empty(), 1);
    host.mouse_up(pt, MouseButton::Left, Modifiers::empty());
    host.render_offscreen_rgba8().unwrap();
}

#[test]
#[ignore = "uses an offscreen GPU and a temporary account"]
fn cloud_share_focus_and_conflict() {
    let mut host = WgpuWindowHost::new_offscreen(1380, 880, 1.).unwrap();
    let seed = openlark_core::seed::default_snapshot();
    let id = seed.doc_contents[0].doc_id;
    let v = OpenLarkAppView::spawn_initial(
        host.app_mut(),
        Some("https://ol.zseven.tech".into()),
        Some(seed.clone()),
    );
    host.mount_root_view(&v);
    host.update_entity(&v, |view, cx| view.visit_evidence(id, "line:1", cx));
    click(&mut host, "hdr-writing");
    assert!(host.read_entity(&v, |v| v.sidebar_collapsed));
    click(&mut host, "hdr-writing");
    host.render_offscreen_rgba8().unwrap();
    let bounds = |host: &WgpuWindowHost, id: &'static str| {
        host.window().element_bounds(&id.into()).expect(id)
    };
    let plus = bounds(&host, "reaction-picker-toggle");
    let glyph = bounds(&host, "reaction-picker-glyph");
    let center = |r: jian_ui::Rect| r.origin + r.size * 0.5;
    assert!((center(plus).x - center(glyph).x).abs() <= 1.);
    assert!((center(plus).y - center(glyph).y).abs() <= 1.);
    click(&mut host, "reaction-picker-toggle");
    assert!(host
        .window()
        .element_bounds(&"reaction-options".into())
        .is_some());
    click(&mut host, "reaction-picker-toggle");
    let first = bounds(&host, "doc-scroll-viewport");
    click(&mut host, "hdr-share-btn");
    host.render_offscreen_rgba8().unwrap();
    let anchor = bounds(&host, "hdr-share-btn");
    let panel = bounds(&host, "cloud-share-panel");
    let tip = bounds(&host, "share-anchor-tip");
    assert!((center(tip).x - center(anchor).x).abs() <= 1.);
    assert!(panel.origin.y >= anchor.origin.y + anchor.size.y);
    assert!(panel.size.x < 380. && panel.size.y < 380.);
    assert_eq!(first, bounds(&host, "doc-scroll-viewport"));

    let status = host.update_entity(&v, |v, _| v.take_link_action()).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&status).unwrap()["action"],
        "status"
    );
    host.update_entity(&v, |v, cx| v.finish_link(id, r#"{"active":false}"#, cx));
    click(&mut host, "link-edit");
    click(&mut host, "link-day");
    click(&mut host, "link-password");
    click(&mut host, "link-create");
    let msg = host.update_entity(&v, |v, _| v.take_link_action()).unwrap();
    let body: Value = serde_json::from_str(&msg).unwrap();
    assert_eq!(body["editable"], true);
    assert_eq!(body["days"], 1);
    assert!(body["password"].as_str().unwrap().len() >= 8);
    let response = serde_json::json!({"token":"a".repeat(64)}).to_string();
    host.update_entity(&v, |v, cx| v.finish_link(id, &response, cx));
    click(&mut host, "link-copy");
    let msg = host.update_entity(&v, |v, _| v.take_link_action()).unwrap();
    assert!(msg.contains("https://ol.zseven.tech/#share="));
    assert!(!msg.contains(body["password"].as_str().unwrap()));
    host.update_entity(&v, |v, cx| {
        let mut remote = seed.clone();
        remote.doc_contents[0].markdown = "remote".into();
        v.snapshot.doc_contents[0].markdown = "mine".into();
        assert_eq!(v.integrate_cloud(&seed, &remote, cx), Some(1));
        assert_ne!(v.active_doc_id, id);
        assert!(v
            .snapshot
            .doc_contents
            .iter()
            .any(|d| d.doc_id == id && d.markdown == "remote"));
        assert!(v
            .snapshot
            .doc_contents
            .iter()
            .any(|d| d.doc_id == v.active_doc_id && d.markdown == "mine"));
    });
}
