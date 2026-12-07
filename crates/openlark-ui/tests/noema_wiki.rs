use jian_ui::{ElementId, Entity, Rect, TestAppContext};
use openlark_core::model::NavModule;
use openlark_ui::app_view::WikiTab;
use openlark_ui::OpenLarkAppView;

fn mount(w: f32, h: f32) -> (TestAppContext, Entity<OpenLarkAppView>) {
    let mut cx = TestAppContext::new(w, h);
    cx.bind_keys(OpenLarkAppView::default_keybindings());
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    cx.render_frame().unwrap();
    (cx, view)
}

fn click(cx: &mut TestAppContext, id: impl Into<ElementId>) {
    let id = id.into();
    let r = cx
        .window
        .element_bounds(&id)
        .unwrap_or_else(|| panic!("missing {id:?}"));
    assert!(
        cx.click(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0),
        "click {id:?} at {r:?}"
    );
    cx.render_frame().unwrap();
}

fn inside(inner: Rect, outer: Rect) {
    assert!(
        inner.origin.x >= outer.origin.x - 1.0
            && inner.origin.y >= outer.origin.y - 1.0
            && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + 1.0
            && inner.origin.y + inner.size.y <= outer.origin.y + outer.size.y + 1.0,
        "{inner:?} outside {outer:?}"
    );
}

fn fits_horizontally(inner: Rect, outer: Rect) {
    assert!(
        inner.origin.x >= outer.origin.x - 1.0
            && inner.origin.x + inner.size.x <= outer.origin.x + outer.size.x + 1.0,
        "{inner:?} horizontally outside {outer:?}"
    );
}

#[test]
fn home_and_drive_tables_never_clip_actions_across_viewports() {
    for (w, h) in [(1280.0, 820.0), (1024.0, 760.0), (390.0, 844.0)] {
        let (mut cx, view) = mount(w, h);
        let vp = Rect::xywh(0.0, 0.0, w, h);
        let home_frame = cx.render_frame().unwrap();
        let table = home_frame.bounds("home-doc-table").unwrap();
        fits_horizontally(table, vp);
        inside(home_frame.bounds(("home-star", 0usize)).unwrap(), table);
        inside(home_frame.bounds(("home-share-row", 0usize)).unwrap(), table);
        inside(home_frame.bounds(("home-trash", 0usize)).unwrap(), table);
        if w >= 600.0 {
            inside(home_frame.bounds(("home-pin", 0usize)).unwrap(), table);
            inside(home_frame.bounds(("home-ren", 0usize)).unwrap(), table);
            inside(home_frame.bounds(("home-dup", 0usize)).unwrap(), table);
        }

        view.update(&mut cx.app, |v, c| {
            v.switch_module(NavModule::Drive);
            c.notify();
        });
        let drive_frame = cx.render_frame().unwrap();
        let dr_table = drive_frame.bounds("dr-file-table").unwrap();
        fits_horizontally(dr_table, vp);
        inside(drive_frame.bounds(("dr-star", 0usize)).unwrap(), dr_table);
        inside(drive_frame.bounds(("dr-prev", 0usize)).unwrap(), dr_table);
        inside(drive_frame.bounds(("dr-del", 0usize)).unwrap(), dr_table);
    }
}

#[test]
fn wiki_noema_memory_hub_full_interactive_flow() {
    let (mut cx, view) = mount(1280.0, 820.0);

    // Navigate from Home quick card to Wiki Noema hub
    click(&mut cx, "qa-noema");
    assert_eq!(view.read(&cx.app).active_module, NavModule::Wiki);

    // Distill doc from Spaces tab
    click(&mut cx, "wiki-tab-spaces");
    let pending_before = view.read(&cx.app).snapshot.noema.pending_candidate_count();
    click(&mut cx, ("wiki-doc-distill", 0usize));
    assert!(
        view.read(&cx.app).snapshot.noema.pending_candidate_count() >= pending_before,
        "distilling doc should enqueue or deduplicate candidates"
    );
    assert!(cx.render_frame().unwrap().bounds("wiki-noema-banner").is_some());

    // Switch to Cortex tab and test secret-gate rejection + normal submission
    click(&mut cx, "wiki-tab-cortex");
    assert_eq!(view.read(&cx.app).wiki_tab, WikiTab::Cortex);

    let mem_inp = view.read(&cx.app).noema_memory_input.clone();
    mem_inp.update(&mut cx.app, |inp, icx| {
        inp.set_value("API key is sk-proj-supersecret1234567890abcdef".to_string());
        icx.notify();
    });
    cx.render_frame().unwrap();
    click(&mut cx, "wiki-noema-submit");
    let banner = view.read(&cx.app).noema_status_banner.clone().unwrap();
    assert!(!banner.0, "secret content should produce warning banner");

    // Submit valid memory
    mem_inp.update(&mut cx.app, |inp, icx| {
        inp.set_value("OpenLark 知识库默认采用 PageIndex 实体目录与 RRF 融合召回。".to_string());
        icx.notify();
    });
    cx.render_frame().unwrap();
    let pending_mid = view.read(&cx.app).snapshot.noema.pending_candidate_count();
    click(&mut cx, "wiki-noema-submit");
    assert_eq!(
        view.read(&cx.app).snapshot.noema.pending_candidate_count(),
        pending_mid + 1
    );

    // Switch to Hippocampus tab and accept the newest candidate
    click(&mut cx, "wiki-tab-hippocampus");
    assert_eq!(view.read(&cx.app).wiki_tab, WikiTab::Hippocampus);
    let active_before = view.read(&cx.app).snapshot.noema.active_memory_count();
    click(&mut cx, ("noema-cand-accept", 0usize));
    assert_eq!(
        view.read(&cx.app).snapshot.noema.active_memory_count(),
        active_before + 1
    );

    // Switch to PageIndex tab and toggle index.md
    click(&mut cx, "wiki-tab-pageindex");
    assert_eq!(view.read(&cx.app).wiki_tab, WikiTab::PageIndex);
    assert!(cx.render_frame().unwrap().bounds("noema-page-detail").is_some());
    click(&mut cx, "wiki-toggle-index-md");
    assert!(cx.render_frame().unwrap().bounds("noema-index-md-box").is_some());

    // Switch to Recall & Audit tab and run fusion recall
    click(&mut cx, "wiki-tab-recall");
    assert_eq!(view.read(&cx.app).wiki_tab, WikiTab::RecallAudit);
    click(&mut cx, ("wiki-recall-preset", 0usize));
    let pack = view.read(&cx.app).noema_last_recall.clone().unwrap();
    assert!(!pack.hits.is_empty());
}
