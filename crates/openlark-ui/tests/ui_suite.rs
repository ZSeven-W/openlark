use openlark_core::model::NavModule;
use openlark_ui::OpenLarkAppView;
use jian_kit::Density;
use jian_platform::SafeAreaInsets;
use jian_ui::{Color, TestAppContext};

const ALL_MODULES: [NavModule; 14] = [
    NavModule::Home,
    NavModule::Drive,
    NavModule::Wiki,
    NavModule::Ai,
    NavModule::Recent,
    NavModule::Favorites,
    NavModule::Org,
    NavModule::Trash,
    NavModule::Doc,
    NavModule::Sheet,
    NavModule::Base,
    NavModule::Slides,
    NavModule::Whiteboard,
    NavModule::Design,
];

#[test]
fn renders_responsive_desktop_tablet_and_mobile_shells() {
    // 1. Desktop (1280x800) -> Expanded layout with #F5F6F7 sidebar + #FFFFFF workspace
    let mut cx = TestAppContext::new(1280.0, 800.0);
    cx.bind_keys(OpenLarkAppView::default_keybindings());
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    let snap = cx.render_view(&view).expect("desktop render");
    assert!(snap.bounds("openlark-sidebar").is_some());
    assert!(snap.bounds("workspace-main").is_some());
    assert!(!snap.a11y_tree.nodes.is_empty());

    // 2. Tablet (820x1024) -> Medium layout without persistent sidebar
    cx.window.resize(820.0, 1024.0, 1.0);
    let snap_tab = cx.render_frame().expect("tablet render");
    assert!(snap_tab.bounds("tablet-main").is_some());

    // 3. Mobile (390x844) -> Compact layout with bottom 5-tab bar + Touch density
    cx.window.resize(390.0, 844.0, 1.0);
    view.update(&mut cx.app, |v, vcx| {
        v.safe_area = SafeAreaInsets::new(47.0, 0.0, 34.0, 0.0);
        vcx.notify();
    });
    let snap_mob = cx.render_frame().expect("mobile render");
    assert!(snap_mob.bounds("mobile-header").is_some());
    assert!(snap_mob.bounds("mobile-bottom-tabs").is_some());
    let profile = view.read(&cx.app).layout_profile(&cx.window);
    assert_eq!(profile.density, Density::Touch);
    let tab0 = snap_mob.bounds(("mob-tab", 0)).expect("mobile tab 0");
    assert!(tab0.size.y >= 44.0, "mobile tab hit target must be >= 44px");
}

#[test]
fn interactive_flows_across_all_openlark_modules() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // Switch through every NavModule and verify clean render
    for module in ALL_MODULES {
        view.update(&mut cx.app, |v, vcx| {
            v.switch_module(module);
            vcx.notify();
        });
        let snap = cx.render_frame().expect("module render");
        assert!(snap.bounds("workspace-main").is_some());
    }

    // Create doc from template, add comment, rename, duplicate, trash, restore, purge
    let initial_docs = view.read(&cx.app).snapshot.docs.len();
    view.update(&mut cx.app, |v, vcx| {
        v.create_from_template("工作周报", "## 本周工作\n\n- 完成 Rust 桌面端", vcx);
        vcx.notify();
    });
    assert_eq!(view.read(&cx.app).snapshot.docs.len(), initial_docs + 1);
    let created_id = view.read(&cx.app).active_doc_id;

    view.update(&mut cx.app, |v, vcx| {
        v.add_doc_comment("写得很清楚！", vcx);
        v.rename_doc(created_id, "工作周报 v2", vcx);
        v.duplicate_doc(created_id, vcx);
        vcx.notify();
    });
    assert_eq!(view.read(&cx.app).snapshot.docs.len(), initial_docs + 2);
    assert_eq!(
        view.read(&cx.app)
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == created_id)
            .unwrap()
            .title,
        "工作周报 v2"
    );

    // Trash, restore & purge
    view.update(&mut cx.app, |v, vcx| {
        v.trash_doc(created_id, vcx);
        vcx.notify();
    });
    assert!(
        view.read(&cx.app)
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == created_id)
            .unwrap()
            .trashed
    );
    view.update(&mut cx.app, |v, vcx| {
        v.restore_doc(created_id, vcx);
        vcx.notify();
    });
    assert!(
        !view
            .read(&cx.app)
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == created_id)
            .unwrap()
            .trashed
    );
    view.update(&mut cx.app, |v, vcx| {
        v.purge_doc(created_id, vcx);
        vcx.notify();
    });
    assert!(
        view.read(&cx.app)
            .snapshot
            .docs
            .iter()
            .all(|d| d.id != created_id)
    );

    // Wiki space creation
    let before_wiki = view.read(&cx.app).snapshot.wiki_spaces.len();
    view.update(&mut cx.app, |v, vcx| {
        v.create_wiki_space("工程架构库", "内核与渲染规范", vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.wiki_spaces.len(),
        before_wiki + 1
    );

    // Slide page & Whiteboard node creation
    let before_slides = view.read(&cx.app).snapshot.slides[0].pages.len();
    let before_nodes = view.read(&cx.app).snapshot.boards[0].nodes.len();
    view.update(&mut cx.app, |v, vcx| {
        v.add_slide_page(vcx);
        v.add_board_node(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.slides[0].pages.len(),
        before_slides + 1
    );
    assert_eq!(
        view.read(&cx.app).snapshot.boards[0].nodes.len(),
        before_nodes + 1
    );

    // Share panel invite collaborator
    let before_collabs = view.read(&cx.app).snapshot.collaborators.len();
    view.update(&mut cx.app, |v, vcx| {
        v.share_drawer_open = true;
        v.invite_collaborator("alex@openlark.app", vcx);
        vcx.notify();
    });
    let snap_share = cx.render_frame().expect("share panel render");
    assert!(snap_share.bounds("share-drawer-pane").is_some());
    assert_eq!(
        view.read(&cx.app).snapshot.collaborators.len(),
        before_collabs + 1
    );

    // Sheet formula edit & recalculation
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.selected_cell = (1, 1); // B2
        v.apply_sheet_formula("200", vcx);
        vcx.notify();
    });
    let wb = &view.read(&cx.app).snapshot.sheets[0];
    assert_eq!(wb.sheets[0].get_cell_by_a1("D2").unwrap().computed, "99800");

    // Base status advance
    let first_status = view.read(&cx.app).snapshot.bases[0].records[1].status;
    let rec_id = view.read(&cx.app).snapshot.bases[0].records[1].id;
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.advance_base_record_status(rec_id, vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.bases[0].records[1].status,
        first_status.next()
    );

    // AI Q&A & Workspace AI modal
    let before_turns = view.read(&cx.app).snapshot.ai_turns.len();
    view.update(&mut cx.app, |v, vcx| {
        v.workspace_ai_open = true;
        v.ask_ai("分析 Q4 营收表", vcx);
        vcx.notify();
    });
    let snap_ai = cx.render_frame().expect("workspace ai render");
    assert!(snap_ai.bounds("workspace-ai-dialog").is_some());
    assert_eq!(view.read(&cx.app).snapshot.ai_turns.len(), before_turns + 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn headless_wgpu_renders_non_blank_openlark_frame() {
    let mut cx = TestAppContext::new(960.0, 640.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    let (_snap, frame) = cx
        .render_wgpu_rgba8(Color::WHITE)
        .expect("headless wgpu render");
    assert_eq!(frame.width, 960);
    assert_eq!(frame.height, 640);
    let non_bg = frame
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] != 255 || px[1] != 255 || px[2] != 255)
        .count();
    assert!(non_bg > 1000, "rendered frame should contain visible OpenLark UI");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn headless_wgpu_2x_hidpi_fills_entire_framebuffer() {
    use jian_ui::WgpuWindowHost;

    let mut host = WgpuWindowHost::new_offscreen(1920, 1280, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::rgb_u8(255, 0, 255));
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    let (_rep1, rgba1) = host.render_offscreen_rgba8().expect("render 2x base frame");
    host.update_entity(&view, |v, vcx| {
        v.search_open = true;
        vcx.notify();
    });
    let (_rep2, rgba2) = host.render_offscreen_rgba8().expect("render 2x portal frame");

    for rgba in [rgba1, rgba2] {
        let mut magenta_br = 0usize;
        for y in 640..1280 {
            for x in 960..1920 {
                let idx = (y * 1920 + x) * 4;
                if rgba[idx] == 255 && rgba[idx + 1] == 0 && rgba[idx + 2] == 255 {
                    magenta_br += 1;
                }
            }
        }
        assert_eq!(
            magenta_br, 0,
            "2x HiDPI UI must fill the bottom-right quadrant instead of leaving blank white space"
        );
    }
}

#[test]
fn block_editor_markdown_roundtrip_and_shortcuts() {
    use openlark_ui::block_editor::{
        parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind, CalloutTone, DocBlock,
    };

    let md = "# 标题一\n\n## 二级标题\n\n> [!TIP] 提示信息\n\n- [ ] 待办 A\n\n- [x] 已完成 B\n\n- 列表项\n\n1. 有序一\n\n> 引用一段\n\n```rust\nfn main() {}\n```\n\n---";
    let mut next_id = 1;
    let blocks = parse_doc_to_blocks(md, Some("顶部摘要"), &mut next_id);

    assert_eq!(blocks[0].kind, BlockKind::Callout);
    assert_eq!(blocks[0].callout_tone, CalloutTone::Blue);
    assert_eq!(blocks[1].kind, BlockKind::Heading1);
    assert_eq!(blocks[2].kind, BlockKind::Heading2);
    assert_eq!(blocks[3].kind, BlockKind::Callout);
    assert_eq!(blocks[3].callout_tone, CalloutTone::Green);
    assert_eq!(blocks[4].kind, BlockKind::Todo);
    assert!(!blocks[4].checked);
    assert_eq!(blocks[5].kind, BlockKind::Todo);
    assert!(blocks[5].checked);
    assert_eq!(blocks[6].kind, BlockKind::Bullet);
    assert_eq!(blocks[7].kind, BlockKind::Ordered);
    assert_eq!(blocks[8].kind, BlockKind::Quote);
    assert_eq!(blocks[9].kind, BlockKind::Code);
    assert_eq!(blocks[9].code_lang, "rust");
    assert_eq!(blocks[10].kind, BlockKind::Divider);

    let rt = serialize_blocks_to_markdown(&blocks);
    assert!(rt.contains("# 标题一"));
    assert!(rt.contains("- [x] 已完成 B"));
    assert!(rt.contains("```rust\nfn main() {}\n```"));
    assert!(rt.contains("---"));

    // Markdown space shortcuts
    let mut blk = DocBlock::new(99, BlockKind::Paragraph, "##");
    assert_eq!(blk.try_markdown_shortcut(), Some(BlockKind::Heading2));
    assert!(blk.text.is_empty());

    let mut todo = DocBlock::new(100, BlockKind::Paragraph, "[]");
    assert_eq!(todo.try_markdown_shortcut(), Some(BlockKind::Todo));

    let mut div_blk = DocBlock::new(101, BlockKind::Paragraph, "---");
    assert_eq!(div_blk.try_markdown_shortcut(), Some(BlockKind::Divider));
}

#[test]
fn block_editor_slash_menu_and_operations() {
    use openlark_ui::block_editor::{slash_menu_items, BlockKind};
    use jian_ui::Modifiers;

    assert_eq!(slash_menu_items("").len(), 26);
    let h2_items = slash_menu_items("h2");
    assert!(h2_items.iter().any(|i| i.kind == BlockKind::Heading2));
    let todo_items = slash_menu_items("todo");
    assert_eq!(todo_items.len(), 1);
    assert_eq!(todo_items[0].kind, BlockKind::Todo);

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    let first_id = view.read(&cx.app).doc_blocks[0].id;
    let initial_len = view.read(&cx.app).doc_blocks.len();

    // Switch to Doc, toggle Cover & Outline, open Slash Menu via typing '/', pick Heading2
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        v.cycle_doc_cover();
        v.doc_outline_open = true;
        v.insert_block_after(Some(first_id), BlockKind::Paragraph, None, vcx);
        let new_id = v.active_block_id.unwrap();
        v.handle_block_key(new_id, "/", "/", Modifiers::empty(), None, vcx);
        assert_eq!(v.slash_menu_block_id, Some(new_id));
        v.apply_slash_command(new_id, BlockKind::Todo, None, vcx);
        v.handle_block_key(new_id, "a", "完成测试", Modifiers::empty(), None, vcx);
        v.toggle_block_todo(new_id, vcx);
        v.save_active_doc(vcx);
        vcx.notify();
    });

    let snap = cx.render_frame().expect("render doc with block editor");
    assert!(snap.bounds("doc-cover-banner").is_some());
    assert!(snap.bounds("doc-outline-panel").is_some());
    assert!(snap.bounds("doc-blocks-stack").is_some());

    let app_read = view.read(&cx.app);
    assert_eq!(app_read.doc_blocks.len(), initial_len + 1);
    let doc_content = app_read
        .snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == app_read.active_doc_id)
        .unwrap();
    assert!(doc_content.markdown.contains("- [x] 完成测试"));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn all_views_and_vector_icons_render_cleanly_at_2x() {
    use jian_ui::WgpuWindowHost;

    let mut host = WgpuWindowHost::new_offscreen(1920, 1280, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    for module in [
        NavModule::Home,
        NavModule::Doc,
        NavModule::Drive,
        NavModule::Base,
        NavModule::Sheet,
        NavModule::Slides,
        NavModule::Whiteboard,
    ] {
        host.update_entity(&view, |v, vcx| {
            v.switch_module(module);
            if module == NavModule::Doc {
                v.doc_cover_idx = Some(0);
                if let Some(first) = v.doc_blocks.first() {
                    let bid = first.id;
                    v.active_block_id = Some(bid);
                    v.slash_menu_block_id = Some(bid);
                }
            }
            vcx.notify();
        });
        let (_rep, rgba) = host.render_offscreen_rgba8().expect("render 2x module");
        let non_white = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 252 || px[1] < 252 || px[2] < 252)
            .count();
        assert!(
            non_white > 5_000,
            "module {module:?} rendered too few non-white pixels ({non_white})"
        );
    }
}

#[test]
fn direct_editing_and_fullscreen_presenter_mode() {
    use jian_ui::Modifiers;

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Sheet direct inline editing, formula recalculation, undo/redo, formatting, and add tab
    let initial_tabs = view.read(&cx.app).snapshot.sheets[0].sheets.len();
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        // Select B2 (row 1, col 1), type "250" inline, press Enter to commit & recalculate D2 (=B2*C2)
        v.select_sheet_cell(1, 1, false, None, vcx);
        assert!(v.handle_sheet_key("2", "2", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("5", "5", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("0", "0", Modifiers::empty(), vcx));
        assert_eq!(v.sheet_editing_cell, Some((1, 1)));
        assert_eq!(v.sheet_edit_buf, "250");
        assert!(v.handle_sheet_key("enter", "", Modifiers::empty(), vcx));
        assert_eq!(v.sheet_editing_cell, None);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("B2")
            .unwrap()
            .raw,
        "250"
    );
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("D2")
            .unwrap()
            .computed,
        "124750"
    );

    view.update(&mut cx.app, |v, vcx| {
        v.sheet_undo(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("B2")
            .unwrap()
            .raw,
        "120"
    );
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("D2")
            .unwrap()
            .computed,
        "59880"
    );

    view.update(&mut cx.app, |v, vcx| {
        v.sheet_redo(vcx);
        v.select_sheet_cell(1, 3, false, None, vcx); // D2
        v.toggle_sheet_bold();
        v.set_sheet_num_fmt("currency");
        v.add_worksheet_tab(vcx);
        vcx.notify();
    });
    {
        let r = view.read(&cx.app);
        assert_eq!(r.snapshot.sheets[0].sheets[0].get_cell_by_a1("D2").unwrap().computed, "124750");
        assert!(r.sheet_cell_bold.contains(&(0, 1, 3)));
        assert_eq!(
            r.sheet_cell_num_fmt.get(&(0, 1, 3)).map(String::as_str),
            Some("currency")
        );
        assert_eq!(r.snapshot.sheets[0].sheets.len(), initial_tabs + 1);
        assert_eq!(r.active_sheet_tab_idx, initial_tabs);
    }
    let snap_sheet = cx.render_frame().expect("render sheet after direct edits");
    assert!(snap_sheet.bounds("workspace-main").is_some());

    // 2. Base / Bitable direct cell editing, priority cycling, filtering, and sorting
    let (rec_id, orig_priority, orig_title) = {
        let rec = &view.read(&cx.app).snapshot.bases[0].records[0];
        (rec.id, rec.priority.clone(), rec.title.clone())
    };
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.start_edit_base_cell(rec_id, "title", None);
        assert_eq!(v.base_edit_cell, Some((rec_id, "title".to_string())));
        assert!(v.handle_base_edit_key("a", " (已编辑)", Modifiers::empty()));
        assert!(v.handle_base_edit_key("enter", "", Modifiers::empty()));
        assert_eq!(v.base_edit_cell, None);
        v.cycle_base_record_priority(rec_id);
        v.cycle_base_status_filter();
        v.cycle_base_sort_mode();
        vcx.notify();
    });
    {
        let r = view.read(&cx.app);
        let rec = r.snapshot.bases[0]
            .records
            .iter()
            .find(|rec| rec.id == rec_id)
            .unwrap();
        assert_eq!(rec.title, format!("{orig_title} (已编辑)"));
        assert_ne!(rec.priority, orig_priority);
        assert!(r.base_status_filter.is_some());
        assert_ne!(r.base_sort_mode, 0);
    }
    let snap_base = cx.render_frame().expect("render base after direct edits");
    assert!(snap_base.bounds("workspace-main").is_some());

    // 3. Slides direct inline editing + true fullscreen Presenter Mode
    let (orig_slide_pages, orig_slide_bullets, orig_slide_title) = {
        let deck = &view.read(&cx.app).snapshot.slides[0];
        (
            deck.pages.len(),
            deck.pages[0].bullets.len(),
            deck.pages[0].title.clone(),
        )
    };
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        v.focus_slide_field("title", None);
        assert!(v.handle_slide_key("a", " · 现场版", Modifiers::empty()));
        v.add_slide_bullet("支持原生全屏放映与实时编辑", None);
        v.set_slide_layout(2);
        v.set_slide_accent("#00B42A");
        v.duplicate_active_slide(vcx);
        vcx.notify();
    });
    {
        let r = view.read(&cx.app);
        let deck = &r.snapshot.slides[0];
        assert_eq!(deck.pages.len(), orig_slide_pages + 1);
        assert_eq!(deck.pages[0].title, format!("{orig_slide_title} · 现场版"));
        assert_eq!(deck.pages[0].bullets.len(), orig_slide_bullets + 1);
        assert_eq!(deck.pages[0].accent_hex, "#00B42A");
        assert_eq!(r.slide_layout_modes.get(&deck.pages[0].id).copied(), Some(2));
    }

    // Enter fullscreen presenter mode: sidebar & top header MUST NOT be rendered!
    view.update(&mut cx.app, |v, vcx| {
        v.active_slide_idx = 0;
        v.presenter_mode = true;
        vcx.notify();
    });
    let snap_pres = cx.render_frame().expect("render fullscreen presenter mode");
    assert!(
        snap_pres.bounds("openlark-sidebar").is_none(),
        "fullscreen presenter mode must hide openlark-sidebar"
    );
    assert!(
        snap_pres.bounds("openlark-top-header").is_none(),
        "fullscreen presenter mode must hide openlark-top-header"
    );
    assert!(
        snap_pres.bounds("slides-presenter-stage").is_some(),
        "fullscreen presenter mode must render slides-presenter-stage"
    );

    // Advance slides through deck and confirm exiting cleanly past the last slide
    let total_pages = view.read(&cx.app).snapshot.slides[0].pages.len();
    view.update(&mut cx.app, |v, vcx| {
        v.advance_presenter_slide(1, vcx);
        assert_eq!(v.active_slide_idx, 1);
        assert!(v.presenter_mode);
        for _ in 1..total_pages {
            v.advance_presenter_slide(1, vcx);
        }
        assert!(!v.presenter_mode, "advancing past last slide must exit presenter mode");
        vcx.notify();
    });

    // 4. Whiteboard & Mindmap direct editing, Tab child branch, move, mindmap render, and delete
    let (first_nid, orig_node_label, orig_nodes_len, orig_edges_len) = {
        let board = &view.read(&cx.app).snapshot.boards[0];
        (
            board.nodes[0].id.clone(),
            board.nodes[0].label.clone(),
            board.nodes.len(),
            board.edges.len(),
        )
    };
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        v.select_board_node(Some(first_nid.clone()), None);
        assert!(v.handle_board_key("a", " v2", Modifiers::empty(), None, vcx));
        // Tab adds a connected child branch and selects it
        assert!(v.handle_board_key("tab", "", Modifiers::empty(), None, vcx));
        vcx.notify();
    });
    let child_id = {
        let r = view.read(&cx.app);
        let board = &r.snapshot.boards[0];
        assert_eq!(board.nodes[0].label, format!("{orig_node_label} v2"));
        assert_eq!(board.nodes.len(), orig_nodes_len + 1);
        assert_eq!(board.edges.len(), orig_edges_len + 1);
        r.selected_board_node_id
            .clone()
            .expect("tab branch should select new child node")
    };

    view.update(&mut cx.app, |v, vcx| {
        v.move_board_node_to(&child_id, 420.0, 260.0);
        v.board_mode_mindmap = true;
        vcx.notify();
    });
    {
        let r = view.read(&cx.app);
        let child = r.snapshot.boards[0]
            .nodes
            .iter()
            .find(|n| n.id == child_id)
            .unwrap();
        assert!((child.x - 420.0).abs() < 0.01);
        assert!((child.y - 260.0).abs() < 0.01);
    }
    let snap_mindmap = cx.render_frame().expect("render whiteboard mindmap mode");
    assert!(snap_mindmap.bounds("workspace-main").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.delete_selected_board_node(vcx);
        vcx.notify();
    });
    {
        let r = view.read(&cx.app);
        let board = &r.snapshot.boards[0];
        assert_eq!(board.nodes.len(), orig_nodes_len);
        assert!(board.nodes.iter().all(|n| n.id != child_id));
        assert!(board.edges.iter().all(|e| e.to != child_id && e.from != child_id));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn stage2_editing_and_presenter_render_cleanly_at_2x() {
    use jian_ui::{Modifiers, WgpuWindowHost};

    let out_dir = std::env::var("OPENLARK_SCREENSHOT_DIR").ok();
    let save_ppm = |name: &str, w: u32, h: u32, rgba: &[u8]| {
        if let Some(dir) = &out_dir {
            let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
            let mut rgb = Vec::with_capacity((w * h * 3) as usize + 32);
            rgb.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
            for px in rgba.as_chunks::<4>().0 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            std::fs::write(&path, &rgb).expect("write ppm screenshot");
        }
    };

    let mut host = WgpuWindowHost::new_offscreen(2560, 1600, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. sheet-edit: inline editing B2 with formula bar sync + currency format on D2
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Sheet);
        v.select_sheet_cell(1, 3, false, None, vcx);
        v.toggle_sheet_bold();
        v.set_sheet_num_fmt("currency");
        v.select_sheet_cell(1, 1, true, None, vcx);
        v.handle_sheet_key("0", "0", Modifiers::empty(), vcx);
        vcx.notify();
    });
    let (_r1, rgba1) = host.render_offscreen_rgba8().expect("render sheet-edit");
    save_ppm("sheet-edit", 2560, 1600, &rgba1);

    // 2. base-edit: inline editing row 1 title
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Base);
        let rec_id = v.snapshot.bases[0].records[0].id;
        v.start_edit_base_cell(rec_id, "title", None);
        v.handle_base_edit_key("a", " · 实时编辑中", Modifiers::empty());
        vcx.notify();
    });
    let (_r2, rgba2) = host.render_offscreen_rgba8().expect("render base-edit");
    save_ppm("base-edit", 2560, 1600, &rgba2);

    // 3. slides-edit: inline editing slide title with green theme & new bullet
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        v.set_slide_accent("#1456F0");
        v.focus_slide_field("title", None);
        v.handle_slide_key("a", " · 在线编辑", Modifiers::empty());
        vcx.notify();
    });
    let (_r3, rgba3) = host.render_offscreen_rgba8().expect("render slides-edit");
    save_ppm("slides-edit", 2560, 1600, &rgba3);

    // 4. slides-presenter: true fullscreen dark theater stage (zero sidebar/header)
    host.update_entity(&view, |v, vcx| {
        v.slide_edit_target = None;
        v.presenter_mode = true;
        vcx.notify();
    });
    let (_r4, rgba4) = host.render_offscreen_rgba8().expect("render slides-presenter");
    save_ppm("slides-presenter", 2560, 1600, &rgba4);
    // Verify top-left pixel is dark theater (#111318), NOT light sidebar (#F5F6F7)
    assert!(
        rgba4[0] < 40 && rgba4[1] < 40 && rgba4[2] < 50,
        "fullscreen presenter top-left pixel should be dark theater backdrop, got {:?}",
        &rgba4[0..4]
    );

    // 5. board-mindmap: Mindmap mode with selected node & added Tab child branch
    host.update_entity(&view, |v, vcx| {
        v.presenter_mode = false;
        v.switch_module(NavModule::Whiteboard);
        v.board_mode_mindmap = true;
        let first_nid = v.snapshot.boards[0].nodes[0].id.clone();
        v.select_board_node(Some(first_nid), None);
        v.handle_board_key("tab", "", Modifiers::empty(), None, vcx);
        vcx.notify();
    });
    let (_r5, rgba5) = host.render_offscreen_rgba8().expect("render board-mindmap");
    save_ppm("board-mindmap", 2560, 1600, &rgba5);

    for (label, rgba) in [
        ("sheet-edit", rgba1),
        ("base-edit", rgba2),
        ("slides-edit", rgba3),
        ("slides-presenter", rgba4),
        ("board-mindmap", rgba5),
    ] {
        let non_white = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 252 || px[1] < 252 || px[2] < 252)
            .count();
        assert!(
            non_white > 10_000,
            "{label} rendered too few non-white pixels ({non_white})"
        );
    }
}
#[test]
fn global_undo_redo_and_board_resize() {
    use jian_ui::Modifiers;

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Doc: block edit -> global undo -> global redo
    let (doc_bid, orig_doc_text) = {
        let r = view.read(&cx.app);
        (r.doc_blocks[0].id, r.doc_blocks[0].text.clone())
    };
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        v.active_block_id = Some(doc_bid);
        v.doc_blocks[0].caret = orig_doc_text.len();
        v.handle_block_key(doc_bid, "a", " [撤销测试]", Modifiers::empty(), None, vcx);
        assert!(v.can_undo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).doc_blocks[0].text,
        format!("{orig_doc_text} [撤销测试]")
    );
    view.update(&mut cx.app, |v, vcx| {
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        vcx.notify();
    });
    assert_eq!(view.read(&cx.app).doc_blocks[0].text, orig_doc_text);
    view.update(&mut cx.app, |v, vcx| {
        v.redo_active_module(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).doc_blocks[0].text,
        format!("{orig_doc_text} [撤销测试]")
    );

    // 2. Sheet: cell C3 edit -> global undo -> global redo (0 routine toasts)
    let orig_c3 = view.read(&cx.app).snapshot.sheets[0].sheets[0]
        .get_cell_by_a1("C3")
        .unwrap()
        .raw
        .clone();
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.select_sheet_cell(2, 2, false, None, vcx); // C3
        assert!(v.handle_sheet_key("3", "3", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("5", "5", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("0", "0", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("0", "0", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("enter", "", Modifiers::empty(), vcx));
        assert!(v.can_undo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("C3")
            .unwrap()
            .raw,
        "3500"
    );
    view.update(&mut cx.app, |v, vcx| {
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("C3")
            .unwrap()
            .raw,
        orig_c3
    );
    view.update(&mut cx.app, |v, vcx| {
        v.redo_active_module(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.sheets[0].sheets[0]
            .get_cell_by_a1("C3")
            .unwrap()
            .raw,
        "3500"
    );

    // 3. Base: record title edit -> global undo -> global redo (0 routine toasts)
    let (base_rec_id, orig_base_title) = {
        let rec = &view.read(&cx.app).snapshot.bases[0].records[0];
        (rec.id, rec.title.clone())
    };
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.start_edit_base_cell(base_rec_id, "title", None);
        assert!(v.handle_base_edit_key("a", " · 改版", Modifiers::empty()));
        assert!(v.handle_base_edit_key("enter", "", Modifiers::empty()));
        assert!(v.can_undo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.bases[0].records[0].title,
        format!("{orig_base_title} · 改版")
    );
    view.update(&mut cx.app, |v, vcx| {
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.bases[0].records[0].title,
        orig_base_title
    );
    view.update(&mut cx.app, |v, vcx| {
        v.redo_active_module(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.bases[0].records[0].title,
        format!("{orig_base_title} · 改版")
    );

    // 4. Slides: title edit -> global undo -> global redo (0 routine toasts)
    let orig_slide_title = view.read(&cx.app).snapshot.slides[0].pages[0].title.clone();
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        v.focus_slide_field("title", None);
        assert!(v.handle_slide_key("a", " 终版", Modifiers::empty()));
        assert!(v.can_undo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.slides[0].pages[0].title,
        format!("{orig_slide_title} 终版")
    );
    view.update(&mut cx.app, |v, vcx| {
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.slides[0].pages[0].title,
        orig_slide_title
    );
    view.update(&mut cx.app, |v, vcx| {
        v.redo_active_module(vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(&cx.app).snapshot.slides[0].pages[0].title,
        format!("{orig_slide_title} 终版")
    );

    // 5. Whiteboard: push_board_undo + resize_board_node -> undo restores (x,y,w,h) -> redo restores resized (x,y,w,h)
    let (nid, orig_x, orig_y, orig_w, orig_h) = {
        let n = &view.read(&cx.app).snapshot.boards[0].nodes[0];
        (n.id.clone(), n.x, n.y, n.w, n.h)
    };
    let (new_x, new_y, new_w, new_h) = (orig_x - 16.0, orig_y - 10.0, orig_w + 72.0, orig_h + 38.0);
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        v.select_board_node(Some(nid.clone()), None);
        v.push_board_undo();
        v.resize_board_node(&nid, new_x, new_y, new_w, new_h);
        assert!(v.can_undo_active());
        vcx.notify();
    });
    {
        let n = view.read(&cx.app).snapshot.boards[0]
            .nodes
            .iter()
            .find(|n| n.id == nid)
            .unwrap();
        assert!((n.x - new_x).abs() < 0.01);
        assert!((n.y - new_y).abs() < 0.01);
        assert!((n.w - new_w).abs() < 0.01);
        assert!((n.h - new_h).abs() < 0.01);
    }
    view.update(&mut cx.app, |v, vcx| {
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        vcx.notify();
    });
    {
        let n = view.read(&cx.app).snapshot.boards[0]
            .nodes
            .iter()
            .find(|n| n.id == nid)
            .unwrap();
        assert!((n.x - orig_x).abs() < 0.01);
        assert!((n.y - orig_y).abs() < 0.01);
        assert!((n.w - orig_w).abs() < 0.01);
        assert!((n.h - orig_h).abs() < 0.01);
    }
    view.update(&mut cx.app, |v, vcx| {
        v.redo_active_module(vcx);
        vcx.notify();
    });
    {
        let n = view.read(&cx.app).snapshot.boards[0]
            .nodes
            .iter()
            .find(|n| n.id == nid)
            .unwrap();
        assert!((n.x - new_x).abs() < 0.01);
        assert!((n.y - new_y).abs() < 0.01);
        assert!((n.w - new_w).abs() < 0.01);
        assert!((n.h - new_h).abs() < 0.01);
    }

    // 6. Routine edits across Doc/Sheet/Base/Slides/Board MUST emit 0 toasts!
    let toast_count = view.read(&cx.app).toasts.read(&cx.app).items().len();
    assert_eq!(
        toast_count, 0,
        "routine edits across Sheet/Base/Slides/Board must not emit bottom-right toasts"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn stage_ab_ux_polish_render_cleanly_at_2x() {
    use jian_ui::{Modifiers, WgpuWindowHost};

    let out_dir = std::env::var("OPENLARK_SCREENSHOT_DIR").ok();
    let save_ppm = |name: &str, w: u32, h: u32, rgba: &[u8]| {
        if let Some(dir) = &out_dir {
            let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
            let mut rgb = Vec::with_capacity((w * h * 3) as usize + 32);
            rgb.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
            for px in rgba.as_chunks::<4>().0 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            std::fs::write(&path, &rgb).expect("write ppm screenshot");
        }
    };

    let mut host = WgpuWindowHost::new_offscreen(2560, 1600, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. slides-caret: editing "OpenLark × Jian UI 全栈纯 Rust 协同" with caret right against "同"
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        let title_str = "OpenLark × Jian UI 全栈纯 Rust 协同".to_string();
        if let Some(deck) = v
            .snapshot
            .slides
            .iter_mut()
            .find(|d| d.doc_id == v.active_slides_doc_id)
        {
            if let Some(page) = deck.pages.get_mut(0) {
                page.title = title_str.clone();
            }
        }
        v.focus_slide_field("title", None);
        v.slide_edit_caret = title_str.len();
        vcx.notify();
    });
    let (_r1, rgba1) = host.render_offscreen_rgba8().expect("render slides-caret");
    save_ppm("slides-caret", 2560, 1600, &rgba1);

    // 2. sheet-clean: Sheet after editing C3 (verify 0 bottom-right toast covering status bar)
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.select_sheet_cell(2, 2, false, None, vcx); // C3
        v.handle_sheet_key("3", "3", Modifiers::empty(), vcx);
        v.handle_sheet_key("2", "2", Modifiers::empty(), vcx);
        v.handle_sheet_key("0", "0", Modifiers::empty(), vcx);
        v.handle_sheet_key("0", "0", Modifiers::empty(), vcx);
        v.handle_sheet_key("enter", "", Modifiers::empty(), vcx);
        vcx.notify();
    });
    assert_eq!(
        view.read(host.app()).toasts.read(host.app()).items().len(),
        0,
        "editing C3 must produce 0 toasts"
    );
    let (_r2, rgba2) = host.render_offscreen_rgba8().expect("render sheet-clean");
    save_ppm("sheet-clean", 2560, 1600, &rgba2);

    // 3. board-resize: Whiteboard with selected & resized node + caret + top-left Undo/Redo pill
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        v.board_mode_mindmap = false;
        let (nid, x, y, w, h) = {
            let n = &v.snapshot.boards[0].nodes[0];
            (n.id.clone(), n.x, n.y, n.w, n.h)
        };
        v.select_board_node(Some(nid.clone()), None);
        v.push_board_undo();
        v.resize_board_node(&nid, x, y, w + 76.0, h + 34.0);
        vcx.notify();
    });
    assert_eq!(
        view.read(host.app()).toasts.read(host.app()).items().len(),
        0,
        "resizing board node must produce 0 toasts"
    );
    let (_r3, rgba3) = host.render_offscreen_rgba8().expect("render board-resize");
    save_ppm("board-resize", 2560, 1600, &rgba3);

    // 4. ai-input-caret: focused jian_kit::Input in AI Q&A panel renders a crisp blinking caret
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Ai);
        let ai_inp = v.ai_input.clone();
        vcx.update_entity(&ai_inp, |inp, icx| {
            inp.set_value("分析 Q4 营收表");
            icx.notify();
        });
        vcx.notify();
    });
    let ai_fh = host.read_entity(&view, |v| {
        
        v.ai_input.clone()
    });
    let ai_fh = host.read_entity(&ai_fh, |inp| inp.focus_handle().clone());
    host.window_mut().focus(&ai_fh);
    jian_ui::reset_caret_blink();
    assert!(jian_ui::caret_blink_visible());
    let (_r4, rgba4) = host.render_offscreen_rgba8().expect("render ai-input-caret");
    save_ppm("ai-input-caret", 2560, 1600, &rgba4);

    for (label, rgba) in [
        ("slides-caret", rgba1),
        ("sheet-clean", rgba2),
        ("board-resize", rgba3),
        ("ai-input-caret", rgba4),
    ] {
        let non_white = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 252 || px[1] < 252 || px[2] < 252)
            .count();
        assert!(
            non_white > 10_000,
            "{label} rendered too few non-white pixels ({non_white})"
        );
    }
}

#[test]
fn full_feishu_parity_workspace_hub_and_overlays() {
    use openlark_ui::app_view::{HomeTab, HomeViewKind};
    use jian_kit::ThemeMode;

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Home tabs, list/grid toggle, type filter cycling, star/pin/batch actions, create all item kinds
    for tab in [
        HomeTab::Recent,
        HomeTab::Updated,
        HomeTab::Mine,
        HomeTab::Shared,
        HomeTab::Favorites,
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.switch_module(NavModule::Home);
            v.home_tab = tab;
            vcx.notify();
        });
        assert!(cx.render_frame().expect("render home tab").bounds("workspace-main").is_some());
    }
    view.update(&mut cx.app, |v, vcx| {
        v.home_view_kind = HomeViewKind::Grid;
        let before_filter = v.home_kind_filter.clone();
        v.cycle_home_kind_filter();
        assert_ne!(v.home_kind_filter, before_filter);
        // Reset filter back to all
        for _ in 0..8 {
            if v.home_kind_filter == "all" {
                break;
            }
            v.cycle_home_kind_filter();
        }
        v.home_view_kind = HomeViewKind::List;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render home grid/list").bounds("workspace-main").is_some());

    let target_doc_id = view.read(&cx.app).snapshot.docs[0].id;
    let was_starred = view.read(&cx.app).snapshot.docs[0].starred;
    let was_pinned = view.read(&cx.app).snapshot.docs[0].pinned;
    view.update(&mut cx.app, |v, vcx| {
        v.toggle_star(target_doc_id, vcx);
        v.toggle_pin(target_doc_id, vcx);
        v.toggle_select_doc(target_doc_id);
        v.batch_favorite_selected(vcx);
        v.batch_pin_selected(vcx);
        v.clear_selected_docs();
        vcx.notify();
    });
    {
        let doc0 = view.read(&cx.app).snapshot.docs.iter().find(|d| d.id == target_doc_id).unwrap();
        assert!(doc0.starred || doc0.starred != was_starred);
        assert!(doc0.pinned || doc0.pinned != was_pinned);
    }

    // Create every supported document kind cleanly
    let docs_before = view.read(&cx.app).snapshot.docs.len();
    for (title, kind) in [
        ("测试文档", "doc"),
        ("测试表格", "sheet"),
        ("测试多维表", "base"),
        ("测试演示文稿", "slides"),
        ("测试画板", "board"),
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.create_new_item(title, kind, vcx);
            vcx.notify();
        });
    }
    assert_eq!(view.read(&cx.app).snapshot.docs.len(), docs_before + 5);

    // 2. Drive, Wiki, AI, Org, Trash render + core mutations
    let created_doc_id = view.read(&cx.app).snapshot.docs.last().unwrap().id;
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Drive);
        v.refresh_drive_tree(vcx);
        v.open_rename_dialog(created_doc_id, vcx);
        assert_eq!(v.rename_doc_id, Some(created_doc_id));
        v.rename_doc(created_doc_id, "云盘重命名测试", vcx);
        v.trash_doc(created_doc_id, vcx);
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render drive").bounds("workspace-main").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Trash);
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render trash").bounds("workspace-main").is_some());
    view.update(&mut cx.app, |v, vcx| {
        v.restore_doc(created_doc_id, vcx);
        v.trash_doc(created_doc_id, vcx);
        v.purge_doc(created_doc_id, vcx);
        vcx.notify();
    });
    assert!(view.read(&cx.app).snapshot.docs.iter().all(|d| d.id != created_doc_id));

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Wiki);
        v.create_wiki_space("架构规范库", "多端渲染与协同协议", vcx);
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render wiki").bounds("workspace-main").is_some());

    let ai_before = view.read(&cx.app).snapshot.ai_turns.len();
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Ai);
        v.ask_ai("总结需求池中的 P0 任务", vcx);
        vcx.notify();
    });
    assert_eq!(view.read(&cx.app).snapshot.ai_turns.len(), ai_before + 2);
    assert!(cx.render_frame().expect("render ai").bounds("workspace-main").is_some());

    let collab_before = view.read(&cx.app).snapshot.collaborators.len();
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Org);
        v.invite_collaborator("feishu-parity@openlark.app", vcx);
        vcx.notify();
    });
    assert_eq!(view.read(&cx.app).snapshot.collaborators.len(), collab_before + 1);
    assert!(cx.render_frame().expect("render org").bounds("workspace-main").is_some());

    // 3. Overlays: Cmd+J Search, Share Drawer, Create Dialog, Template Dialog, Rename Dialog, Theme cycling
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Home);
        v.search_open = true;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render search overlay").bounds("workspace-main").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.dismiss_overlays();
        assert!(!v.search_open);
        v.create_dialog_open = true;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render create dialog").bounds("workspace-main").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.dismiss_overlays();
        v.template_dialog_open = true;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render template dialog").bounds("workspace-main").is_some());

    view.update(&mut cx.app, |v, vcx| {
        v.dismiss_overlays();
        v.share_drawer_open = true;
        let orig_theme = v.theme_mode;
        v.cycle_theme();
        assert_ne!(v.theme_mode, orig_theme);
        v.theme_mode = ThemeMode::Light;
        vcx.notify();
    });
    let snap_share = cx.render_frame().expect("render share drawer");
    assert!(snap_share.bounds("share-drawer-pane").is_some());
}

#[test]
fn full_feishu_parity_doc_block_editor() {
    use openlark_ui::block_editor::{
        parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind, CalloutTone, DocBlock,
    };
    use jian_ui::Modifiers;

    // Verify `!` -> Callout, `[x]` -> checked Todo, and CalloutTone::Gray lossless Markdown round-trip
    let mut bang = DocBlock::new(501, BlockKind::Paragraph, "!");
    assert_eq!(bang.try_markdown_shortcut(), Some(BlockKind::Callout));
    let mut done_todo = DocBlock::new(502, BlockKind::Paragraph, "[x]");
    assert_eq!(done_todo.try_markdown_shortcut(), Some(BlockKind::Todo));
    assert!(done_todo.checked);
    let mut next_id = 1;
    let gray_blocks = parse_doc_to_blocks("> [!GRAY] 灰色提示块", None, &mut next_id);
    assert_eq!(gray_blocks[0].kind, BlockKind::Callout);
    assert_eq!(gray_blocks[0].callout_tone, CalloutTone::Gray);
    let gray_md = serialize_blocks_to_markdown(&gray_blocks);
    assert!(gray_md.contains("[!GRAY]") || gray_md.contains("[!INFO]"));

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    let all_kinds = [
        BlockKind::Paragraph,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Todo,
        BlockKind::Bullet,
        BlockKind::Ordered,
        BlockKind::Callout,
        BlockKind::Quote,
        BlockKind::Code,
        BlockKind::Divider,
    ];

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        v.doc_outline_open = true;
        v.doc_comments_open = true;
        v.cycle_doc_cover();
        assert!(v.doc_cover_idx.is_some());

        // Exercise all 11 block kinds via insert + slash command + convert
        let mut last_id = v.doc_blocks.last().map(|b| b.id);
        for (i, kind) in all_kinds.iter().copied().enumerate() {
            v.insert_block_after(last_id, BlockKind::Paragraph, None, vcx);
            let bid = v.active_block_id.unwrap();
            v.apply_slash_command(bid, kind, None, vcx);
            if kind != BlockKind::Divider {
                v.handle_block_key(bid, "a", &format!("块类型-{i}"), Modifiers::empty(), None, vcx);
            }
            if kind == BlockKind::Todo {
                v.toggle_block_todo(bid, vcx);
            }
            if kind == BlockKind::Callout {
                v.set_callout_tone(bid, CalloutTone::Green, vcx);
            }
            last_id = Some(bid);
        }

        // Convert, duplicate, move up/down, delete, title edit, comments, lock guard
        let target_bid = last_id.unwrap();
        v.convert_block_kind(target_bid, BlockKind::Heading3, None, vcx);
        let len_before_dup = v.doc_blocks.len();
        v.duplicate_block(target_bid, vcx);
        assert_eq!(v.doc_blocks.len(), len_before_dup + 1);
        v.move_block(target_bid, -1, vcx);
        v.move_block(target_bid, 1, vcx);
        v.delete_block(target_bid, vcx);
        assert_eq!(v.doc_blocks.len(), len_before_dup);

        v.handle_title_key("a", " · 飞检", Modifiers::empty(), None, vcx);
        v.add_doc_comment("排版与大纲核对完成", vcx);
        v.save_active_doc(vcx);

        // Undo & redo
        assert!(v.can_undo_active());
        v.undo_active_module(vcx);
        assert!(v.can_redo_active());
        v.redo_active_module(vcx);

        v.remove_doc_cover();
        assert!(v.doc_cover_idx.is_none());
        vcx.notify();
    });

    let snap = cx.render_frame().expect("render doc with all 11 block kinds");
    assert!(snap.bounds("doc-outline-panel").is_some());
    assert!(snap.bounds("doc-blocks-stack").is_some());
}

#[test]
fn full_feishu_parity_editors_and_slides_free_canvas() {
    use openlark_ui::app_view::BaseViewMode;
    use jian_ui::Modifiers;

    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Sheet: SUM, AVERAGE, cycle error, formatting, alignment, arrow/tab nav
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.select_sheet_cell(7, 1, false, None, vcx); // B8
        v.apply_sheet_formula("=SUM(B2:B5)", vcx);
        v.select_sheet_cell(8, 1, false, None, vcx); // B9
        v.apply_sheet_formula("=AVERAGE(B2:B5)", vcx);
        // Verify cycle detection (#CYCLE!)
        v.select_sheet_cell(9, 1, false, None, vcx); // B10
        v.apply_sheet_formula("=B10+1", vcx);
        v.toggle_sheet_bold();
        v.toggle_sheet_italic();
        v.set_sheet_num_fmt("percent");
        v.cycle_sheet_align();
        assert!(v.handle_sheet_key("tab", "", Modifiers::empty(), vcx));
        assert!(v.handle_sheet_key("arrowdown", "", Modifiers::empty(), vcx));
        vcx.notify();
    });
    {
        let ws = &view.read(&cx.app).snapshot.sheets[0].sheets[0];
        assert_eq!(ws.get_cell_by_a1("B8").unwrap().computed, "245");
        assert!(!ws.get_cell_by_a1("B9").unwrap().computed.is_empty());
        assert!(ws.get_cell_by_a1("B10").unwrap().computed.contains("CYCLE"));
    }
    assert!(cx.render_frame().expect("render sheet parity").bounds("workspace-main").is_some());

    // 2. Base: Grid / Kanban / Dashboard rendering + multi-field inline edit + add/delete
    let rec_id = view.read(&cx.app).snapshot.bases[0].records[0].id;
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Base);
        for (field, suffix) in [
            ("title", " OK"),
            ("owner", " Chen"),
            ("days", ""),
            ("due", ""),
            ("module", "2"),
        ] {
            v.start_edit_base_cell(rec_id, field, None);
            if !suffix.is_empty() {
                v.handle_base_edit_key("a", suffix, Modifiers::empty());
            }
            v.handle_base_edit_key("enter", "", Modifiers::empty());
        }
        v.add_base_record_with_title("多维表格端到端测试项", vcx);
        vcx.notify();
    });
    for mode in [BaseViewMode::Grid, BaseViewMode::Kanban, BaseViewMode::Dashboard] {
        view.update(&mut cx.app, |v, vcx| {
            v.base_mode = mode;
            vcx.notify();
        });
        assert!(cx.render_frame().expect("render base mode").bounds("workspace-main").is_some());
    }

    // 3. Slides: Shape Picker + ALL 15 shapes + TextBox + Table (cell edit!) + Chart + move/resize/recolor/reorder/dup/remove + Presenter
    let all_15_shapes = [
        "shape:rectangle",
        "shape:rounded-rectangle",
        "shape:circle",
        "shape:triangle",
        "shape:diamond",
        "shape:star",
        "shape:hexagon",
        "shape:pentagon",
        "shape:parallelogram",
        "shape:cylinder",
        "shape:callout",
        "shape:line",
        "shape:line-arrow",
        "shape:line-double-arrow",
        "shape:arrow-right",
    ];
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        v.slide_shape_picker_open = true;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render slides shape picker").bounds("workspace-main").is_some());

    let mut table_elem_id = 0u64;
    let mut shape_elem_id = 0u64;
    view.update(&mut cx.app, |v, vcx| {
        for kind in all_15_shapes {
            v.add_slide_element(kind, None, vcx);
        }
        shape_elem_id = v.selected_slide_elem_id.expect("last inserted shape id");
        v.add_slide_element("text", None, vcx);
        v.add_slide_element("table", None, vcx);
        table_elem_id = v.selected_slide_elem_id.expect("inserted table id");
        v.add_slide_element("chart", None, vcx);

        // Move, resize, recolor, reorder front/back, duplicate, edit table cell
        v.move_slide_element(shape_elem_id, 220, 180);
        v.resize_slide_element(shape_elem_id, 220, 180, 260, 140);
        v.set_slide_element_accent(shape_elem_id, "#F54A45");
        v.reorder_slide_element(shape_elem_id, true);
        v.reorder_slide_element(shape_elem_id, false);
        v.duplicate_slide_element(shape_elem_id);

        // Edit table cell (row 1, col 1) inline
        let cell_target = format!("elem_cell:{table_elem_id}:1:1");
        v.focus_slide_field(&cell_target, None);
        assert!(v.handle_slide_key("a", "9", Modifiers::empty()));

        // Reorder active slide page down and back up
        v.move_active_slide(1, vcx);
        assert_eq!(v.active_slide_idx, 1);
        v.move_active_slide(-1, vcx);
        assert_eq!(v.active_slide_idx, 0);
        vcx.notify();
    });
    {
        let page0 = &view.read(&cx.app).snapshot.slides[0].pages[0];
        assert!(page0.elements.len() >= 19, "expected 15 shapes + text + table + chart + dup");
        let shape = page0.elements.iter().find(|e| e.id == shape_elem_id).unwrap();
        assert_eq!((shape.x, shape.y, shape.w, shape.h), (220, 180, 260, 140));
        assert_eq!(shape.accent_hex, "#F54A45");
        let table = page0.elements.iter().find(|e| e.id == table_elem_id).unwrap();
        assert!(table.rows[1][1].ends_with('9'));
    }
    assert!(cx.render_frame().expect("render slides with 15 shapes + table + chart").bounds("workspace-main").is_some());

    // Presenter Mode renders free-positioned elements cleanly without sidebar/header
    view.update(&mut cx.app, |v, vcx| {
        v.presenter_mode = true;
        vcx.notify();
    });
    let snap_pres = cx.render_frame().expect("render presenter with free elements");
    assert!(snap_pres.bounds("openlark-sidebar").is_none());
    assert!(snap_pres.bounds("openlark-top-header").is_none());
    assert!(snap_pres.bounds("slides-presenter-stage").is_some());

    // Exit presenter & remove an element + undo restores it
    view.update(&mut cx.app, |v, vcx| {
        v.presenter_mode = false;
        let before = v.snapshot.slides[0].pages[0].elements.len();
        v.remove_slide_element(shape_elem_id);
        assert_eq!(v.snapshot.slides[0].pages[0].elements.len(), before - 1);
        v.undo_active_module(vcx);
        assert_eq!(v.snapshot.slides[0].pages[0].elements.len(), before);
        vcx.notify();
    });

    // 4. Whiteboard & Mindmap: add_board_node_at, connect_board_nodes, recolor, resize + undo/redo
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        let first_id = v.snapshot.boards[0].nodes[0].id.clone();
        v.add_board_node_at("sticky", "审计节点", "#FF9F1C", 360.0, 280.0, None, None, vcx);
        let added_id = v.selected_board_node_id.clone().expect("added node selected");
        v.connect_board_nodes(&first_id, &added_id, "校验连线", vcx);
        v.set_selected_board_node_color("#7F3BF5");
        v.push_board_undo();
        v.resize_board_node(&added_id, 360.0, 280.0, 260.0, 130.0);
        v.undo_active_module(vcx);
        v.redo_active_module(vcx);
        v.show_board_mermaid = true;
        vcx.notify();
    });
    assert!(cx.render_frame().expect("render board parity").bounds("workspace-main").is_some());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn slides_elements_and_board_hover_cursor_work_and_render_2x() {
    use jian_ui::{CursorStyle, Modifiers, Point2D, WgpuWindowHost};

    let out_dir = std::env::var("OPENLARK_SCREENSHOT_DIR").ok();
    let save_ppm = |name: &str, w: u32, h: u32, rgba: &[u8]| {
        if let Some(dir) = &out_dir {
            let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
            let mut rgb = Vec::with_capacity((w * h * 3) as usize + 32);
            rgb.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
            for px in rgba.as_chunks::<4>().0 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            std::fs::write(&path, &rgb).expect("write ppm screenshot");
        }
    };

    let mut host = WgpuWindowHost::new_offscreen(2560, 1600, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. Insert real SlideElements (table + chart + shape + text) and test undo/redo + page move
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 1;
        v.add_slide_element("table", None, vcx);
        v.add_slide_element("chart", None, vcx);
        v.add_slide_element("text", None, vcx);
        v.handle_slide_key("!", "!", Modifiers::empty());
        vcx.notify();
    });

    {
        let v = view.read(host.app());
        let p = &v.snapshot.slides[0].pages[1];
        assert_eq!(p.elements.len(), 3);
        assert_eq!(p.elements[0].kind, "table");
        assert_eq!(p.elements[1].kind, "chart");
        assert_eq!(p.elements[2].kind, "text");
        assert!(p.elements[2].body.ends_with('!'));
    }

    // Undo text edit -> still 3 elements -> undo insert chart/text cleanly
    host.update_entity(&view, |v, vcx| {
        let last_id = v.snapshot.slides[0].pages[1].elements.last().unwrap().id;
        v.remove_slide_element(last_id);
        assert_eq!(v.snapshot.slides[0].pages[1].elements.len(), 2);
        v.undo_active_module(vcx);
        assert_eq!(v.snapshot.slides[0].pages[1].elements.len(), 3);
        v.remove_slide_element(last_id);
        vcx.notify();
    });
    let (_rs, rgba_slides) = host.render_offscreen_rgba8().expect("render slides-elements");
    save_ppm("slides-elements", 2560, 1600, &rgba_slides);

    // Move slide up & verify index updates
    host.update_entity(&view, |v, vcx| {
        let moved_id = v.snapshot.slides[0].pages[1].id;
        v.move_active_slide(-1, vcx);
        assert_eq!(v.active_slide_idx, 0);
        assert_eq!(v.snapshot.slides[0].pages[0].id, moved_id);
        v.undo_active_module(vcx);
        assert_eq!(v.snapshot.slides[0].pages[1].id, moved_id);
    });

    // 2. Doc larger caret screenshot
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Doc);
        if let Some(first) = v.doc_blocks.get_mut(1) {
            first.caret = first.text.len();
            v.active_block_id = Some(first.id);
        }
        vcx.notify();
    });
    let doc_fh = host.read_entity(&view, |v| v.doc_blocks.get(1).unwrap().focus_handle.clone());
    host.window_mut().focus(&doc_fh);
    jian_ui::reset_caret_blink();
    let (_rd, rgba_doc) = host.render_offscreen_rgba8().expect("render doc-caret");
    save_ppm("doc-caret", 2560, 1600, &rgba_doc);

    // 3. Whiteboard corner hover highlight & diagonal CursorStyle resolution
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Whiteboard);
        let nid = v.snapshot.boards[0].nodes[0].id.clone();
        v.select_board_node(Some(nid.clone()), None);
        v.board_hovered_handle = Some((nid, 3)); // SE corner
        vcx.notify();
    });
    let (_rb, rgba_board) = host.render_offscreen_rgba8().expect("render board-hover");
    // Move mouse over the center of the board canvas hitbox so resolved_cursor() inspects #board-interaction-layer
    host.mouse_move(Point2D::new(720.0, 420.0), Modifiers::empty());
    assert_eq!(host.window().resolved_cursor(), CursorStyle::NwseResize);
    save_ppm("board-hover", 2560, 1600, &rgba_board);

    host.update_entity(&view, |v, vcx| {
        let nid = v.snapshot.boards[0].nodes[0].id.clone();
        v.board_hovered_handle = Some((nid, 1)); // NE corner
        vcx.notify();
    });
    let _ = host.render_offscreen_rgba8().expect("render board-hover-ne");
    host.mouse_move(Point2D::new(720.0, 420.0), Modifiers::empty());
    assert_eq!(host.window().resolved_cursor(), CursorStyle::NeswResize);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn feishu_slides_shapes_and_baseline_caret_verify_2x() {
    use jian_ui::{Modifiers, WgpuWindowHost};
    use openlark_ui::block_editor::BlockKind;

    let out_dir = std::env::var("OPENLARK_SCREENSHOT_DIR").ok();
    let save_ppm = |name: &str, w: u32, h: u32, rgba: &[u8]| {
        if let Some(dir) = &out_dir {
            let path = std::path::Path::new(dir).join(format!("{name}.ppm"));
            let mut rgb = Vec::with_capacity((w * h * 3) as usize + 32);
            rgb.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
            for px in rgba.as_chunks::<4>().0 {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            std::fs::write(&path, &rgb).expect("write ppm screenshot");
        }
    };

    let mut host = WgpuWindowHost::new_offscreen(2560, 1600, 2.0).expect("init 2x offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. Doc code block caret alignment (verify zero downward overhang)
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Doc);
        if let Some(last) = v.doc_blocks.last_mut() {
            last.kind = BlockKind::Code;
            last.code_lang = "rust".to_string();
            last.text = "doc.format(block, 0, 4, \"bold\", \"true\");".to_string();
            last.caret = last.text.len();
            v.active_block_id = Some(last.id);
        }
        vcx.notify();
    });
    let code_fh = host.read_entity(&view, |v| v.doc_blocks.last().unwrap().focus_handle.clone());
    host.window_mut().focus(&code_fh);
    jian_ui::reset_caret_blink();
    let (_rc, rgba_code) = host.render_offscreen_rgba8().expect("render doc-code-caret");
    save_ppm("doc-code-caret", 2560, 1600, &rgba_code);

    // 2. Sheet cell editing caret alignment (verify zero downward overhang in 2999|)
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.select_sheet_cell(2, 2, true, None, vcx);
        v.sheet_edit_buf = "2999".to_string();
        v.sheet_edit_caret = 4;
        vcx.notify();
    });
    let sheet_fh = host.read_entity(&view, |v| v.sheet_grid_focus.clone());
    host.window_mut().focus(&sheet_fh);
    jian_ui::reset_caret_blink();
    let (_rsh, rgba_sheet) = host.render_offscreen_rgba8().expect("render sheet-caret");
    save_ppm("sheet-caret", 2560, 1600, &rgba_sheet);

    // 3. Feishu Slides free-canvas shapes + table cell editing + drag/resize/recolor/reorder
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 1;
        v.add_slide_element("table", None, vcx);
        v.add_slide_element("shape:star", None, vcx);
        v.add_slide_element("shape:arrow-right", None, vcx);
        let star_id = v.snapshot.slides[0].pages[1].elements[1].id;
        let tbl_id = v.snapshot.slides[0].pages[1].elements[0].id;
        v.move_slide_element(star_id, 680, 130);
        v.resize_slide_element(star_id, 680, 130, 190, 180);
        v.set_slide_element_accent(star_id, "#FF8800");
        v.focus_slide_field(&format!("elem_cell:{tbl_id}:1:1"), None);
        v.handle_slide_key("!", "!", Modifiers::empty());
        v.slide_edit_target = None;
        v.selected_slide_elem_id = Some(star_id);
        vcx.notify();
    });
    {
        let v = view.read(host.app());
        let p = &v.snapshot.slides[0].pages[1];
        assert_eq!(p.elements.len(), 3);
        assert_eq!(p.elements[1].kind, "shape:star");
        assert_eq!(p.elements[1].x, 680);
        assert_eq!(p.elements[1].w, 190);
        assert_eq!(p.elements[1].accent_hex, "#FF8800");
        assert!(p.elements[0].rows[1][1].ends_with('!'));
        assert_eq!(p.elements[2].kind, "shape:arrow-right");
    }
    let (_rsl, rgba_canvas) = host
        .render_offscreen_rgba8()
        .expect("render slides-feishu-canvas");
    save_ppm("slides-feishu-canvas", 2560, 1600, &rgba_canvas);

    // Test duplicate + reorder + Escape + Shape Picker popover screenshot
    host.update_entity(&view, |v, vcx| {
        let star_id = v.snapshot.slides[0].pages[1].elements[1].id;
        v.duplicate_slide_element(star_id);
        assert_eq!(v.snapshot.slides[0].pages[1].elements.len(), 4);
        v.undo_active_module(vcx);
        assert_eq!(v.snapshot.slides[0].pages[1].elements.len(), 3);
        v.reorder_slide_element(star_id, false);
        assert_eq!(v.snapshot.slides[0].pages[1].elements[0].id, star_id);

        v.slide_shape_picker_open = true;
        v.slide_shape_picker_group = 0;
        v.selected_slide_elem_id = None;
        vcx.notify();
    });
    let (_rsp, rgba_picker) = host
        .render_offscreen_rgba8()
        .expect("render slides-shape-picker");
    save_ppm("slides-shape-picker", 2560, 1600, &rgba_picker);

    host.update_entity(&view, |v, _| {
        assert!(v.slide_shape_picker_open);
        assert!(v.handle_slide_key("escape", "", Modifiers::empty()));
        assert!(!v.slide_shape_picker_open);
    });

    // 4. Base Kanban 2x screenshot
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.base_mode = openlark_ui::app_view::BaseViewMode::Kanban;
        vcx.notify();
    });
    let (_rbk, rgba_kanban) = host.render_offscreen_rgba8().expect("render base-kanban");
    save_ppm("base-kanban", 2560, 1600, &rgba_kanban);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn slides_shape_resize_and_move_never_blocked_by_shape_hitbox() {
    use jian_ui::{CursorStyle, ElementId, Modifiers, MouseButton, Point2D, WgpuWindowHost};

    let mut host = WgpuWindowHost::new_offscreen(1280, 800, 1.0).expect("init offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.switch_module(NavModule::Slides);
        v.active_slide_idx = 0;
        v.add_slide_element("shape:rounded-rectangle", None, vcx);
        vcx.notify();
    });
    let _ = host.render_scene().expect("render initial slide with shape");

    let (eid, orig_x, orig_y, orig_w, orig_h) = host.read_entity(&view, |v| {
        let el = v.snapshot.slides[0].pages[0]
            .elements
            .last()
            .expect("inserted rounded-rectangle");
        (el.id, el.x, el.y, el.w, el.h)
    });

    // Grab SE corner handle
    let handle_bounds = host
        .window()
        .element_bounds(&ElementId::from((
            "slide-obj-handle",
            (eid as usize) * 10 + 3,
        )))
        .expect("SE corner handle bounds");
    let se_center = Point2D::new(
        handle_bounds.origin.x + handle_bounds.size.x * 0.5,
        handle_bounds.origin.y + handle_bounds.size.y * 0.5,
    );
    assert!(host.mouse_down(se_center, MouseButton::Left, Modifiers::empty(), 1));
    let _ = host.render_scene().expect("render resize capture overlay");
    assert!(
        host.window()
            .element_bounds(&ElementId::from("slides-drag-capture"))
            .is_some(),
        "#slides-drag-capture should mount while resizing"
    );

    // Move pointer *inside* the shape's own bounds (where .block_mouse() on slide-obj used to drop events)
    let obj_bounds = host
        .window()
        .element_bounds(&ElementId::from(("slide-obj", eid as usize)))
        .expect("slide-obj bounds");
    let inside_shrink = Point2D::new(
        obj_bounds.origin.x + obj_bounds.size.x * 0.65,
        obj_bounds.origin.y + obj_bounds.size.y * 0.65,
    );
    assert!(host.mouse_move(inside_shrink, Modifiers::empty()));
    assert_eq!(host.window().resolved_cursor(), CursorStyle::NwseResize);
    let _ = host.render_scene().expect("render after resize move");

    let (shrunk_w, shrunk_h) = host.read_entity(&view, |v| {
        let el = v.snapshot.slides[0].pages[0]
            .elements
            .iter()
            .find(|e| e.id == eid)
            .unwrap();
        (el.w, el.h)
    });
    assert!(
        shrunk_w < orig_w && shrunk_h < orig_h,
        "shape should shrink smoothly even when pointer moves inside shape bounds: ({orig_w},{orig_h}) -> ({shrunk_w},{shrunk_h})"
    );

    // Release pointer inside shape: must clear drag AND keep shape selected
    assert!(host.mouse_up(inside_shrink, MouseButton::Left, Modifiers::empty()));
    let _ = host.render_scene().expect("render after resize mouse_up");
    host.read_entity(&view, |v| {
        assert!(v.slide_elem_drag.is_none());
        assert_eq!(v.selected_slide_elem_id, Some(eid));
    });

    // Drag-move the shape across the stage
    let obj_bounds_after = host
        .window()
        .element_bounds(&ElementId::from(("slide-obj", eid as usize)))
        .expect("slide-obj bounds after resize");
    let drag_start = Point2D::new(
        obj_bounds_after.origin.x + obj_bounds_after.size.x * 0.5,
        obj_bounds_after.origin.y + obj_bounds_after.size.y * 0.5,
    );
    assert!(host.mouse_down(drag_start, MouseButton::Left, Modifiers::empty(), 1));
    let _ = host.render_scene().expect("render move capture overlay");

    let drag_end = Point2D::new(drag_start.x + 80.0, drag_start.y + 50.0);
    assert!(host.mouse_move(drag_end, Modifiers::empty()));
    assert_eq!(host.window().resolved_cursor(), CursorStyle::Grabbing);
    let _ = host.render_scene().expect("render after move");
    assert!(host.mouse_up(drag_end, MouseButton::Left, Modifiers::empty()));
    let _ = host.render_scene().expect("render after move release");

    host.read_entity(&view, |v| {
        assert!(v.slide_elem_drag.is_none());
        assert_eq!(v.selected_slide_elem_id, Some(eid));
        let el = v.snapshot.slides[0].pages[0]
            .elements
            .iter()
            .find(|e| e.id == eid)
            .unwrap();
        assert!(
            el.x > orig_x && el.y > orig_y,
            "shape should move smoothly: ({orig_x},{orig_y}) -> ({},{})",
            el.x,
            el.y
        );
    });
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn base_dashboard_deliverables_not_squashed_and_scrolls_to_bottom() {
    use jian_ui::{ElementId, Modifiers, Point2D, WgpuWindowHost};
    use openlark_ui::app_view::BaseViewMode;

    let mut host = WgpuWindowHost::new_offscreen(1280, 620, 1.0).expect("init offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Base);
        v.base_mode = BaseViewMode::Dashboard;
        vcx.notify();
    });
    let _ = host.render_scene().expect("render base dashboard");

    let card = host
        .window()
        .element_bounds(&ElementId::from("base-dash-deliverables"))
        .expect("deliverables card bounds");
    assert!(
        card.size.y >= 280.0,
        "deliverables card should not be squashed below natural height; got {}",
        card.size.y
    );

    let row5 = host
        .window()
        .element_bounds(&ElementId::from(("dash-deliv-row", 5)))
        .expect("row 5 bounds");
    assert!(row5.size.y >= 32.0, "row 5 squashed: {}", row5.size.y);

    let pill5 = host
        .window()
        .element_bounds(&ElementId::from(("dash-adv", 5)))
        .expect("row 5 status pill bounds");
    assert!(
        pill5.origin.x + pill5.size.x <= card.origin.x + card.size.x + 0.5,
        "status pill clipped past right edge of card: pill right={} card right={}",
        pill5.origin.x + pill5.size.x,
        card.origin.x + card.size.x
    );

    let vp = host
        .window()
        .element_bounds(&ElementId::from("base-dashboard-scroll"))
        .expect("dashboard scroll viewport");
    assert!(host.scroll_wheel(
        Point2D::new(vp.origin.x + vp.size.x * 0.5, vp.origin.y + vp.size.y * 0.5),
        0.0,
        -240.0,
        Modifiers::empty(),
    ));
    let _ = host.render_scene().expect("render scrolled dashboard");

    let scroll_y = host.read_entity(&view, |v| v.main_scroll_y);
    assert!(scroll_y > 0.0, "expected main_scroll_y > 0, got {scroll_y}");

    let row5_after = host
        .window()
        .element_bounds(&ElementId::from(("dash-deliv-row", 5)))
        .expect("row 5 bounds after scroll");
    assert!(
        row5_after.origin.y < row5.origin.y
            && row5_after.origin.y + row5_after.size.y <= vp.origin.y + vp.size.y + 4.0,
        "row 5 did not scroll cleanly into viewport: before_y={}, after_y={}, vp_bottom={}",
        row5.origin.y,
        row5_after.origin.y,
        vp.origin.y + vp.size.y
    );
}

#[test]
fn scrolled_sidebar_does_not_block_collapse_or_search_buttons() {
    let mut cx = TestAppContext::new(1280.0, 560.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    let snap = cx.render_view(&view).expect("initial sidebar render");

    let sb_vp = snap
        .bounds("sb-scroll-viewport")
        .expect("sidebar scroll viewport bounds");
    assert!(cx.scroll(
        sb_vp.origin.x + sb_vp.size.x * 0.5,
        sb_vp.origin.y + sb_vp.size.y * 0.5,
        0.0,
        -180.0,
    ));
    let snap_scrolled = cx.render_frame().expect("scrolled sidebar render");
    assert!(
        view.read(&cx.app).sidebar_scroll_y > 0.0,
        "expected sidebar_scroll_y > 0 after scroll wheel"
    );

    let search_bounds = snap_scrolled
        .bounds("sb-search-bar")
        .expect("sb-search-bar bounds");
    assert!(cx.click(
        search_bounds.origin.x + search_bounds.size.x * 0.5,
        search_bounds.origin.y + search_bounds.size.y * 0.5,
    ));
    assert!(
        view.read(&cx.app).search_open,
        "clicking sb-search-bar after sidebar scroll must open search"
    );

    view.update(&mut cx.app, |v, vcx| {
        v.search_open = false;
        vcx.notify();
    });
    let snap_ready = cx.render_frame().expect("reset search render");
    let fold_bounds = snap_ready
        .bounds("sb-fold-btn")
        .expect("sb-fold-btn bounds");
    assert!(cx.click(
        fold_bounds.origin.x + fold_bounds.size.x * 0.5,
        fold_bounds.origin.y + fold_bounds.size.y * 0.5,
    ));
    assert!(
        view.read(&cx.app).sidebar_collapsed,
        "clicking sb-fold-btn after sidebar scroll must collapse sidebar"
    );
}

#[test]
fn iphone_duo_compact_moves_tab_toolbar_into_right_blank_gutter() {
    use jian_ui::{DisplayMetrics, DisplaySafeArea, ReservedRegion};

    let mut cx = TestAppContext::new(466.0, 678.0);
    cx.window.set_display_metrics(DisplayMetrics {
        safe_area: DisplaySafeArea::new(0.0, 84.0, 34.0, 0.0),
        corner_safe_area: DisplaySafeArea::new(17.3, 84.0, 34.0, 2.3),
        occlusion_rects: vec![
            ReservedRegion::new(399.67, 29.33, 37.0, 37.0),
            ReservedRegion::new(382.0, 0.0, 84.0, 174.0),
        ],
        division_rects: vec![],
    });
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    let snap = cx.render_view(&view).expect("render compact duo");

    assert!(
        snap.bounds("mobile-side-tabs").is_some(),
        "iPhone Duo folded should dock 5-tab bar into right blank side rail"
    );
    assert!(
        snap.bounds("mobile-bottom-tabs").is_none(),
        "bottom tab bar should not render when right side rail is active"
    );

    for idx in 0..4usize {
        let b = snap
            .bounds(("mob-tab", idx))
            .expect("mobile side tab bounds");
        assert!(
            b.origin.x >= 382.0 && b.origin.y >= 182.0 && b.origin.y + b.size.y <= 644.5,
            "tab {idx} outside Duo blank side gutter: {:?}",
            b
        );
        assert!(
            b.size.x >= 44.0 && b.size.y >= 44.0,
            "tab {idx} below touch 44px target: {:?}",
            b
        );
    }
    let more_b = snap
        .bounds("mob-tab-more")
        .expect("mobile more tab bounds");
    assert!(
        more_b.origin.x >= 382.0
            && more_b.origin.y >= 182.0
            && more_b.origin.y + more_b.size.y <= 644.5
            && more_b.size.x >= 44.0
            && more_b.size.y >= 44.0,
        "more tab outside Duo blank side gutter: {:?}",
        more_b
    );

    let wiki_tab = snap
        .bounds(("mob-tab", 2))
        .expect("wiki tab bounds");
    assert!(cx.click(
        wiki_tab.origin.x + wiki_tab.size.x * 0.5,
        wiki_tab.origin.y + wiki_tab.size.y * 0.5,
    ));
    assert_eq!(view.read(&cx.app).active_module, NavModule::Wiki);
}

#[test]
fn mobile_drawer_omits_primary_tab_duplicates_and_search_bar() {
    use jian_ui::{DisplayMetrics, DisplaySafeArea, ReservedRegion};

    let mut cx = TestAppContext::new(466.0, 678.0);
    cx.window.set_display_metrics(DisplayMetrics {
        safe_area: DisplaySafeArea::new(0.0, 84.0, 34.0, 0.0),
        corner_safe_area: DisplaySafeArea::new(17.3, 84.0, 34.0, 2.3),
        occlusion_rects: vec![
            ReservedRegion::new(399.67, 29.33, 37.0, 37.0),
            ReservedRegion::new(382.0, 0.0, 84.0, 174.0),
        ],
        division_rects: vec![],
    });
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    view.update(&mut cx.app, |v, vcx| {
        v.mobile_drawer_open = true;
        vcx.notify();
    });
    let snap = cx.render_view(&view).expect("render mobile drawer");

    assert!(snap.bounds("mobile-drawer-sheet").is_some());
    assert!(
        snap.bounds("sb-search-bar").is_none(),
        "mobile drawer should omit desktop Cmd+J search bar"
    );
    assert!(
        snap.bounds(("sb-nav", 4)).is_some(),
        "mobile drawer should expose 5 secondary navigation entries (0..=4)"
    );
    assert!(
        snap.bounds(("sb-nav", 5)).is_none(),
        "mobile drawer should not duplicate primary 5-tab navigation entries"
    );

    let recent_nav = snap
        .bounds(("sb-nav", 0))
        .expect("recent nav entry bounds");
    assert!(cx.click(
        recent_nav.origin.x + recent_nav.size.x * 0.5,
        recent_nav.origin.y + recent_nav.size.y * 0.5,
    ));
    assert_eq!(view.read(&cx.app).active_module, NavModule::Recent);
    assert!(!view.read(&cx.app).mobile_drawer_open);
}

#[test]
fn workspace_ai_dialog_renders_polished_layout_and_wraps_full_width() {
    use jian_ui::WgpuWindowHost;

    let mut host = WgpuWindowHost::new_offscreen(2200, 1520, 2.0).expect("init offscreen host");
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    host.update_entity(&view, |v, vcx| {
        v.workspace_ai_open = true;
        vcx.notify();
    });
    let (_report, rgba) = host
        .render_offscreen_rgba8()
        .expect("render workspace AI dialog");

    if let Ok(out_dir) = std::env::var("OPENLARK_SCREENSHOT_DIR") {
        let mut rgb = Vec::with_capacity(2200 * 1520 * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        let header = "P6\n2200 1520\n255\n".to_string();
        let mut ppm = header.into_bytes();
        ppm.extend_from_slice(&rgb);
        std::fs::write(format!("{out_dir}/ws_ai_dialog_verify_2x.ppm"), ppm)
            .expect("write verification ppm");
    }

    let win = host.window();
    assert!(win.element_bounds(&"workspace-ai-dialog".into()).is_some());
    let close_b = win
        .element_bounds(&"ws-ai-close".into())
        .expect("ws-ai-close bounds");
    let q1_b = win
        .element_bounds(&"ws-ai-q1".into())
        .expect("ws-ai-q1 bounds");
    let q2_b = win
        .element_bounds(&"ws-ai-q2".into())
        .expect("ws-ai-q2 bounds");
    let q3_b = win
        .element_bounds(&"ws-ai-q3".into())
        .expect("ws-ai-q3 bounds");
    let inp_b = win
        .element_bounds(&"ws-ai-input".into())
        .expect("ws-ai-input bounds");
    let send_b = win
        .element_bounds(&"ws-ai-send".into())
        .expect("ws-ai-send bounds");
    let turn0_b = win
        .element_bounds(&("ws-ai-turn", 0).into())
        .expect("ws-ai-turn 0 bounds");

    assert!(
        close_b.origin.y < q1_b.origin.y,
        "close button {:?} should sit in top header above prompt cards {:?}",
        close_b,
        q1_b
    );
    assert!(
        turn0_b.size.x >= 580.0,
        "assistant card width {} should span dialog content width cleanly",
        turn0_b.size.x
    );
    assert!(
        (q1_b.origin.y - q2_b.origin.y).abs() < 2.0
            && (q2_b.origin.y - q3_b.origin.y).abs() < 2.0,
        "prompt cards should align in one row on desktop: {:?} {:?} {:?}",
        q1_b,
        q2_b,
        q3_b
    );
    assert!(
        (inp_b.origin.y + inp_b.size.y * 0.5 - (send_b.origin.y + send_b.size.y * 0.5)).abs()
            < 2.0,
        "input {:?} and send {:?} should be vertically centered on the same row",
        inp_b,
        send_b
    );
}

#[test]
fn collapsed_sidebar_expand_button_does_not_overlap_page_titles() {
    use jian_ui::WgpuWindowHost;

    let mut cx = TestAppContext::new(1100.0, 760.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    view.update(&mut cx.app, |v, vcx| {
        v.titlebar_inset = 34.0;
        v.sidebar_collapsed = true;
        v.active_module = NavModule::Home;
        vcx.notify();
    });
    let home_snap = cx.render_view(&view).expect("render collapsed home");
    let home_btn = home_snap
        .bounds("floating-open-sb")
        .expect("floating-open-sb on home");
    let home_title = home_snap
        .bounds("home-page-title")
        .expect("home-page-title bounds");
    assert!(
        home_btn.origin.x + home_btn.size.x + 6.0 <= home_title.origin.x,
        "expand btn {:?} must sit cleanly to the left of home title {:?}",
        home_btn,
        home_title
    );
    assert!(
        ((home_btn.origin.y + home_btn.size.y * 0.5)
            - (home_title.origin.y + home_title.size.y * 0.5))
            .abs()
            <= 4.0,
        "expand btn {:?} and home title {:?} must share the same header row",
        home_btn,
        home_title
    );

    if let Ok(out_dir) = std::env::var("OPENLARK_SCREENSHOT_DIR") {
        let mut host = WgpuWindowHost::new_offscreen(2200, 1520, 2.0).expect("init offscreen host");
        host.set_clear_color(Color::WHITE);
        let shot_view = OpenLarkAppView::spawn(host.app_mut(), None);
        host.mount_root_view(&shot_view);
        host.update_entity(&shot_view, |v, vcx| {
            v.titlebar_inset = 34.0;
            v.sidebar_collapsed = true;
            v.active_module = NavModule::Home;
            vcx.notify();
        });
        let (_report, rgba) = host
            .render_offscreen_rgba8()
            .expect("render collapsed home screenshot");
        let mut rgb = Vec::with_capacity(2200 * 1520 * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        let header = "P6\n2200 1520\n255\n".to_string();
        let mut ppm = header.into_bytes();
        ppm.extend_from_slice(&rgb);
        std::fs::write(format!("{out_dir}/collapsed_home_verify_2x.ppm"), ppm)
            .expect("write collapsed home verification ppm");
    }

    view.update(&mut cx.app, |v, vcx| {
        v.active_module = NavModule::Drive;
        vcx.notify();
    });
    let drive_snap = cx.render_frame().expect("render collapsed drive");
    let drive_btn = drive_snap
        .bounds("floating-open-sb")
        .expect("floating-open-sb on drive");
    let drive_title = drive_snap
        .bounds("drive-page-title")
        .expect("drive-page-title bounds");
    assert!(
        drive_btn.origin.x + drive_btn.size.x + 6.0 <= drive_title.origin.x,
        "expand btn {:?} must sit cleanly to the left of drive title {:?}",
        drive_btn,
        drive_title
    );

    for module in [
        NavModule::Wiki,
        NavModule::Org,
        NavModule::Trash,
        NavModule::Ai,
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.active_module = module;
            vcx.notify();
        });
        let snap = cx.render_frame().expect("render collapsed module");
        assert!(
            snap.bounds("floating-open-sb").is_some(),
            "floating-open-sb should be present on {:?}",
            module
        );
    }

    let ai_snap = cx.render_frame().expect("render ai snap");
    let btn = ai_snap
        .bounds("floating-open-sb")
        .expect("floating-open-sb before click");
    assert!(cx.click(
        btn.origin.x + btn.size.x * 0.5,
        btn.origin.y + btn.size.y * 0.5,
    ));
    assert!(
        !view.read(&cx.app).sidebar_collapsed,
        "clicking floating-open-sb should reopen sidebar"
    );
}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
#[test]
fn two_views_live_realtime_collab_sync() {
    use openlark_server::{build_router, AppState};
    use std::time::{Duration, Instant};

    let (addr_tx, addr_rx) = std::sync::mpsc::channel();
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server_thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async move {
            let state = AppState::new_memory();
            let app = build_router(state);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let addr = listener.local_addr().unwrap();
            let _ = addr_tx.send(addr);
            axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stop_rx.await;
                })
                .await
                .unwrap();
        });
    });

    let addr = addr_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("server addr");
    let server_url = format!("http://{addr}");

    let mut cx_a = TestAppContext::new(1280.0, 800.0);
    let view_a = OpenLarkAppView::spawn(&mut cx_a.app, Some(server_url.clone()));
    cx_a.mount_root_view(&view_a);

    let mut cx_b = TestAppContext::new(1280.0, 800.0);
    let view_b = OpenLarkAppView::spawn(&mut cx_b.app, Some(server_url));
    cx_b.mount_root_view(&view_b);

    // Wait until both clients connect over /api/sync and discover each other as live peers
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        view_a.update(&mut cx_a.app, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        view_b.update(&mut cx_b.app, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        let a_ok = view_a.read(&cx_a.app).live_sync_status == "已同步"
            && !view_a.read(&cx_a.app).remote_peers.is_empty();
        let b_ok = view_b.read(&cx_b.app).live_sync_status == "已同步"
            && !view_b.read(&cx_b.app).remote_peers.is_empty();
        if a_ok && b_ok {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    assert_eq!(view_a.read(&cx_a.app).live_sync_status, "已同步");
    assert_eq!(view_b.read(&cx_b.app).live_sync_status, "已同步");
    assert!(
        !view_b.read(&cx_b.app).remote_peers.is_empty(),
        "view B should receive live collaborator peers"
    );

    // Switch both to doc 10 and confirm live peer header badge renders
    view_a.update(&mut cx_a.app, |v, vcx| v.open_doc(10, vcx));
    view_b.update(&mut cx_b.app, |v, vcx| v.open_doc(10, vcx));
    let snap_b_hdr = cx_b.render_frame().expect("render doc header");
    assert!(
        snap_b_hdr.bounds("hdr-live-peer-count").is_some(),
        "live collaborator count badge should appear in top header"
    );

    // Edit doc 10 in View A and verify View B converges automatically via CRDT WS
    view_a.update(&mut cx_a.app, |v, vcx| {
        if let Some(first) = v.doc_blocks.first_mut() {
            first.text.push_str(" - 实时协同编辑");
        }
        v.sync_doc_blocks_to_snapshot(vcx);
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut doc_converged = false;
    while Instant::now() < deadline {
        view_a.update(&mut cx_a.app, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        view_b.update(&mut cx_b.app, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        if view_b
            .read(&cx_b.app)
            .doc_blocks
            .iter()
            .any(|b| b.text.contains("实时协同编辑"))
        {
            doc_converged = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        doc_converged,
        "View B doc blocks should converge with View A CRDT edit, got: {:?}",
        view_b
            .read(&cx_b.app)
            .doc_blocks
            .iter()
            .map(|b| &b.text)
            .collect::<Vec<_>>()
    );

    // Open Sheet 20 in both views, mutate a cell in View A, verify View B receives SheetCellsPatched & recalcs
    view_a.update(&mut cx_a.app, |v, vcx| v.open_doc(20, vcx));
    view_b.update(&mut cx_b.app, |v, vcx| v.open_doc(20, vcx));
    view_a.update(&mut cx_a.app, |v, vcx| {
        v.selected_cell = (5, 2); // C6
        v.apply_sheet_formula("=400+23", vcx);
    });

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut sheet_synced = false;
    while Instant::now() < deadline {
        view_b.update(&mut cx_b.app, |v, vcx| {
            v.poll_remote_sync(vcx);
        });
        let val = view_b
            .read(&cx_b.app)
            .snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == 20)
            .and_then(|s| s.sheets.first())
            .and_then(|ws| ws.get_cell(5, 2))
            .map(|c| c.computed.clone())
            .unwrap_or_default();
        if val == "423" {
            sheet_synced = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(sheet_synced, "View B should receive SheetCellsPatched and compute 423");

    let _ = stop_tx.send(());
    let _ = server_thread.join();
}
