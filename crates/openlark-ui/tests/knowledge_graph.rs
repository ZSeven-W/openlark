use jian_ui::{
    ElementId, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Point2D,
    TestAppContext,
};
use openlark_core::llm_wiki::{CodeKnowledgeGraph, KgNodeKind, KgRelation, KnowledgeGraphNode};
use openlark_core::model::NavModule;
use openlark_ui::app_view::WikiTab;
use openlark_ui::OpenLarkAppView;

fn code_graph() -> CodeKnowledgeGraph {
    let mut g = CodeKnowledgeGraph::new("demo", None);
    for (id, label, kind) in [
        ("mod:api", "api", KgNodeKind::Module),
        ("mod:auth", "auth", KgNodeKind::Module),
        ("route:/login", "/login", KgNodeKind::Route),
        ("sym:auth:verify", "verify", KgNodeKind::Symbol),
    ] {
        g.upsert_node(KnowledgeGraphNode {
            id: id.into(),
            label: label.into(),
            kind,
            module: None,
            path: Some("src/lib.rs".into()),
            wiki_slug: None,
            metadata: Default::default(),
        });
    }
    g.add_weighted_edge(
        "mod:api",
        "mod:auth",
        KgRelation::DependsOn,
        "depends_on",
        3,
    );
    g.add_edge(
        "mod:api",
        "route:/login",
        KgRelation::ExposesRoute,
        "exposes_route",
    );
    g.add_edge(
        "mod:auth",
        "sym:auth:verify",
        KgRelation::Contains,
        "exports",
    );
    g
}

fn mount(w: f32, h: f32, code: bool) -> (TestAppContext, Entity<OpenLarkAppView>) {
    let mut cx = TestAppContext::new(w, h);
    cx.bind_keys(OpenLarkAppView::default_keybindings());
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    cx.update_entity(&view, |v, vcx| {
        v.active_module = NavModule::Wiki;
        v.wiki_tab = WikiTab::Graph;
        if code {
            v.knowledge_graph.load_code_graph(code_graph());
        }
        vcx.notify();
    });
    cx.render_frame().unwrap();
    (cx, view)
}

fn click(cx: &mut TestAppContext, id: impl Into<ElementId>) {
    let id = id.into();
    let r = cx
        .window
        .element_bounds(&id)
        .unwrap_or_else(|| panic!("missing {id:?}"));
    assert!(cx.click(r.origin.x + r.size.x / 2.0, r.origin.y + r.size.y / 2.0));
    cx.render_frame().unwrap();
}

fn selected(cx: &TestAppContext, view: &Entity<OpenLarkAppView>) -> Option<String> {
    view.read(&cx.app)
        .knowledge_graph
        .selected_id()
        .map(str::to_string)
}

#[test]
fn workspace_graph_opens_from_its_tab_and_lists_hubs() {
    let mut cx = TestAppContext::new(1280.0, 820.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    cx.update_entity(&view, |v, vcx| {
        v.active_module = NavModule::Wiki;
        vcx.notify();
    });
    cx.render_frame().unwrap();
    click(&mut cx, "wiki-tab-graph");
    assert_eq!(view.read(&cx.app).wiki_tab, WikiTab::Graph);
    let frame = cx.render_frame().unwrap();
    let map = frame.bounds("kg-map").expect("map");
    let panel = frame.bounds("kg-panel").expect("panel");
    assert!(map.size.x > 400.0 && map.size.y > 400.0, "{map:?}");
    assert!(map.origin.x + map.size.x <= panel.origin.x + 1.0);
    assert!(
        frame.bounds("kg-source-code").is_none(),
        "no codebase loaded"
    );
}

#[test]
fn panel_rows_select_nodes_and_follow_relations() {
    let (mut cx, view) = mount(1280.0, 820.0, true);
    click(&mut cx, ("kg-hub", 0usize));
    assert_eq!(selected(&cx, &view).as_deref(), Some("mod:api"));
    assert!(
        !view.read(&cx.app).knowledge_graph.is_fitted(),
        "moves to the node"
    );
    click(&mut cx, ("kg-rel-out", 1usize));
    assert_eq!(selected(&cx, &view).as_deref(), Some("mod:auth"));
    click(&mut cx, "kg-clear");
    assert_eq!(selected(&cx, &view), None);
    click(&mut cx, "kg-fit");
    assert!(view.read(&cx.app).knowledge_graph.is_fitted());
}

#[test]
fn a_focused_node_sits_in_the_middle_where_a_click_finds_it() {
    let (mut cx, view) = mount(1280.0, 820.0, true);
    click(&mut cx, ("kg-hub", 1usize));
    let id = selected(&cx, &view);
    click(&mut cx, "kg-clear");
    click(&mut cx, "kg-map");
    assert_eq!(selected(&cx, &view), id);
    // Empty canvas clears the selection.
    let r = cx.window.element_bounds(&"kg-map".into()).unwrap();
    cx.click(r.origin.x + r.size.x - 6.0, r.origin.y + 6.0);
    assert_eq!(selected(&cx, &view), None);
}

#[test]
fn legend_hides_kinds_and_source_switch_resets() {
    let (mut cx, view) = mount(1280.0, 820.0, true);
    let route = KgNodeKind::Route;
    click(&mut cx, ("kg-kind", route.rank()));
    assert!(view.read(&cx.app).knowledge_graph.is_hidden(route));
    click(&mut cx, ("kg-kind", route.rank()));
    assert!(!view.read(&cx.app).knowledge_graph.is_hidden(route));
    click(&mut cx, "kg-zoom-in");
    assert!(!view.read(&cx.app).knowledge_graph.is_fitted());
    click(&mut cx, "kg-source-workspace");
    assert!(view.read(&cx.app).knowledge_graph.is_fitted());
    assert!(cx
        .window
        .element_bounds(&("kg-kind", route.rank()).into())
        .is_none());
}

#[test]
fn dragging_pans_without_selecting() {
    let (mut cx, view) = mount(1280.0, 820.0, true);
    let r = cx.window.element_bounds(&"kg-map".into()).unwrap();
    let from = Point2D::new(r.origin.x + 20.0, r.origin.y + 20.0);
    let (button, modifiers) = (MouseButton::Left, Modifiers::empty());
    let down = MouseDownEvent {
        position: from,
        button,
        modifiers,
        click_count: 1,
    };
    cx.window.dispatch_mouse_down(down, &mut cx.app);
    cx.mouse_move(from.x + 40.0, from.y + 30.0);
    cx.render_frame().unwrap();
    // Outside the map, over the sidebar.
    cx.mouse_move(5.0, 300.0);
    let up = MouseUpEvent {
        position: Point2D::new(5.0, 300.0),
        button,
        modifiers,
    };
    cx.window.dispatch_mouse_up(up, &mut cx.app);
    cx.render_frame().unwrap();
    let v = view.read(&cx.app);
    assert!(!v.knowledge_graph.is_fitted());
    assert_eq!(v.knowledge_graph.selected_id(), None);
    assert_eq!(v.active_module, NavModule::Wiki);
}

#[test]
fn search_lists_matches() {
    let (mut cx, view) = mount(1280.0, 820.0, true);
    let input = view.read(&cx.app).kg_search_input.clone();
    cx.update_entity(&input, |s, icx| {
        s.set_value("LOGIN");
        icx.notify();
    });
    cx.render_frame().unwrap();
    click(&mut cx, ("kg-hit", 2usize));
    assert_eq!(selected(&cx, &view).as_deref(), Some("route:/login"));
}

#[test]
fn phone_layout_gives_the_map_the_space() {
    let (mut cx, _) = mount(390.0, 844.0, true);
    let map = cx.window.element_bounds(&"kg-map".into()).unwrap();
    assert!(map.size.y > 300.0, "{map:?}");
    assert!(cx.window.element_bounds(&"kg-panel".into()).is_none());
    click(&mut cx, "kg-zoom-in");
}
