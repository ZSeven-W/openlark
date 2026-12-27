//! Shared desktop/WASM workbench integration. All data and capability values
//! are synthetic. This never contacts an account, network or clipboard.
use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
use openlark_core::{
    delivery::{Anchor, Decision, Feedback, Record},
    hosted, project,
};
use openlark_ui::OpenLarkAppView;
use serde_json::json;

fn click(host: &mut WgpuWindowHost, id: &str) {
    host.render_offscreen_rgba8().unwrap();
    let rect = host
        .window()
        .element_bounds(&id.to_owned().into())
        .unwrap_or_else(|| panic!("{id} missing"));
    let at = rect.origin + rect.size * 0.5;
    assert!(
        at.x > 0. && at.y > 0. && at.x < 1300. && at.y < 1520.,
        "{id} clipped {at:?}"
    );
    host.mouse_move(at, Modifiers::empty());
    host.mouse_down(at, MouseButton::Left, Modifiers::empty(), 1);
    host.mouse_up(at, MouseButton::Left, Modifiers::empty());
}

#[test]
#[ignore = "requires offscreen GPU"]
fn delivery_review_actions_and_confirmation() {
    let mut s = hosted::workspace(None, "Fixture".into(), "2026".into());
    let primary = project::add_note(&mut s, None, "Agenda", "Room A\nPrivate material");
    let other = project::add_note(&mut s, None, "Scope", "Registration");
    let mut host = WgpuWindowHost::new_offscreen(1300, 1520, 1.).unwrap();
    let view = OpenLarkAppView::spawn_initial(
        host.app_mut(),
        Some("https://ol.zseven.tech".into()),
        Some(s),
    );
    host.mount_root_view(&view);
    host.update_entity(&view, |v, c| v.go_project("delivery", c));
    for (key, text) in [
        ("client", "Fixture"),
        ("title", "Delivery"),
        ("note", "Edition"),
    ] {
        click(&mut host, &format!("delivery-{key}"));
        host.text_input(text);
    }
    for doc in [primary, other] {
        click(&mut host, &format!("delivery-pick-{doc}"));
        click(&mut host, "delivery-field-0");
        click(&mut host, "delivery-pick-done");
    }
    click(&mut host, "delivery-preview");
    assert!(!host.read_entity(&view, |v| v.workbench.busy));
    click(&mut host, "delivery-publish");
    let token = "b".repeat(64);
    host.update_entity(&view, |v, cx| {
        let job = v.workbench.take().expect("reviewed delivery request");
        assert_eq!(job.op, "publish");
        assert_eq!(
            job.data["content"]["materials"].as_array().unwrap().len(),
            2
        );
        assert!(!job.data.to_string().contains("Private material"));
        assert_eq!(job.data["downloads"], false);
        assert_eq!(job.data["history"], false);
        let mut r = Record::new("Fixture".into()).unwrap();
        r.publish(
            0,
            serde_json::from_value(job.data["content"].clone()).unwrap(),
            1,
            false,
            false,
        )
        .unwrap();
        r.add_feedback(Feedback {
            id: "synthetic".into(),
            version: 1,
            anchor: Anchor {
                page: 0,
                field: 0,
                point: None,
            },
            text: "Change location".into(),
            created: 1,
            resolved: false,
            decision: Decision::Return,
        })
        .unwrap();
        v.finish_project(job.id,Ok(json!({
            "record":r,"token":token,
            "entry":{"id":"sample","client":"Fixture","title":"Delivery","expires":10,"visits":1,
            "version":1,"pending":1,"revoked":null,"downloads":false}
        })),cx);
        let saved = serde_json::to_string(&v.snapshot).unwrap();
        assert!(!saved.contains(&token) && !saved.contains("Change location"));
    });
    click(&mut host, "delivery-feedback");
    click(&mut host, "delivery-task-0");
    click(&mut host, "delivery-task-0");
    assert_eq!(
        host.read_entity(&view, |v| v
            .snapshot
            .bases
            .iter()
            .flat_map(|b| &b.records)
            .filter(|r| r.title.contains("Change location"))
            .count()),
        1
    );
    click(&mut host, "delivery-jump-0");
    click(&mut host, "delivery-revoke");
    assert!(!host.read_entity(&view, |v| v.workbench.busy));
    click(&mut host, "delivery-confirm");
    let job = host.update_entity(&view, |v, _| v.workbench.take().expect("confirmed revoke"));
    assert_eq!(job.op, "revoke");
    assert_eq!(job.data["id"], "sample");
}
