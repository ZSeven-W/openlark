//! Native offscreen check of the same Jian controls and event handlers used by WASM.
use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
use openlark_ui::OpenLarkAppView;

fn click(host: &mut WgpuWindowHost, id: &str) {
    host.render_offscreen_rgba8().unwrap();
    let rect = host
        .window()
        .element_bounds(&id.to_owned().into())
        .unwrap_or_else(|| panic!("missing {id}"));
    let pos = rect.origin + rect.size * 0.5;
    assert!(
        pos.x >= 0. && pos.y >= 0. && pos.x < 1280. && pos.y < 850.,
        "{id} out of view {pos:?}"
    );
    host.mouse_move(pos, Modifiers::empty());
    host.mouse_down(pos, MouseButton::Left, Modifiers::empty(), 1);
    host.mouse_up(pos, MouseButton::Left, Modifiers::empty());
}

#[test]
#[ignore = "needs an offscreen GPU"]
fn project_workbench_navigation_and_private_note() {
    let mut host = WgpuWindowHost::new_offscreen(1280, 850, 1.).unwrap();
    let snapshot = openlark_core::seed::default_snapshot();
    let view = OpenLarkAppView::spawn_initial(host.app_mut(), None, Some(snapshot));
    host.mount_root_view(&view);
    click(&mut host, "home-workbench");
    assert!(host.read_entity(&view, |v| v.workbench.open));
    for name in [
        "palette",
        "vault",
        "knowledge",
        "references",
        "automation",
        "delivery",
        "formats",
        "continuity",
    ] {
        click(&mut host, &format!("project-section-{name}"));
        let (_, pixels) = host.render_offscreen_rgba8().unwrap();
        assert_eq!(host.read_entity(&view, |v| v.workbench.section), name);
        if let Some(path) = std::env::var_os("OPENLARK_SHOTS") {
            image::save_buffer(
                std::path::Path::new(&path).join(format!("workbench-{name}.png")),
                &pixels,
                1280,
                850,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    click(&mut host, "project-section-vault");
    click(&mut host, "journal-date");
    host.text_input("2027-01-02");
    click(&mut host, "journal-body");
    host.text_input("中文 & test");
    assert_eq!(
        host.read_entity(&view, |v| v.workbench.value("journal-body").to_owned()),
        "中文 & test"
    );
    click(&mut host, "journal-add");
    assert!(host.read_entity(&view, |v| v
        .snapshot
        .doc_contents
        .iter()
        .any(|d| d.markdown.contains("中文 & test"))));
    click(&mut host, "vault-tab");
    click(&mut host, "vault-open");
    host.update_entity(&view,|v,c|{
        let job=v.workbench.take().unwrap();
        assert_eq!((job.area.as_str(),job.op.as_str()),("vault","open"));
        v.finish_project(job.id,Ok(serde_json::json!([{"path":"personal/A.md","body":"internal only here\nchosen excerpt"}])),c)
    });
    click(&mut host, "vault-path-0");
    click(&mut host, "note-selection");
    host.text_input("chosen excerpt");
    click(&mut host, "note-title");
    host.text_input("Decision");
    click(&mut host, "vault-excerpt");
    click(&mut host, "vault-confirm");
    let saved = host.read_entity(&view, |v| serde_json::to_string(&v.snapshot).unwrap());
    assert!(saved.contains("chosen excerpt"));
    assert!(!saved.contains("personal/A.md") && !saved.contains("internal only here"));
    click(&mut host, "close-project");
    assert!(!host.read_entity(&view, |v| v.workbench.open));
}
