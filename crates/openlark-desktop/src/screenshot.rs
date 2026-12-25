use super::*;
fn write_rgba8_png(path: &PathBuf, width: u32, height: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::File::create(path).expect("create screenshot file");
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("write png header");
    writer.write_image_data(rgba).expect("write png data");
}

pub(super) fn render(cli: &CliArgs, out_path: &PathBuf) {
    let (logical_w, logical_h) = cli.viewport.unwrap_or((1280, 800));
    let scale = cli.scale.max(0.5);
    let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
    let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;
    let mut host =
        WgpuWindowHost::new_offscreen(phys_w, phys_h, scale).expect("init offscreen wgpu host");
    host.set_clear_color(Color::WHITE);
    host.bind_keys(OpenLarkAppView::default_keybindings());
    if cli.login_screen {
        let region =
            cloud_api::Region::hosted(cli.server.as_deref()).unwrap_or(cloud_api::Region::Cn);
        let login = host.app_mut().new_entity(|_| login::Login::new(region));
        host.mount_root_view(&login);
        let (_, pixels) = host.render_offscreen_rgba8().expect("render login");
        write_rgba8_png(out_path, phys_w, phys_h, &pixels);
        return;
    }
    let view = OpenLarkAppView::spawn(host.app_mut(), cli.server.clone());
    host.update_entity(&view, |v, vcx| {
        v.titlebar_inset = if cli.immersive { 34.0 } else { 0.0 };
        v.switch_module(cli.module);
        if let Some(did) = cli.doc_id {
            v.open_doc(did, vcx);
            v.switch_module(cli.module);
        }
        if let Some(tab) = cli.wiki_tab {
            v.wiki_tab = tab;
        }
        if let Some(sid) = cli.wiki_space {
            v.active_wiki_space_id = Some(sid);
        }
        v.theme_mode = cli.theme;
        v.share_drawer_open = cli.share_open;
        if cli.doc_cover {
            v.doc_cover_idx = Some(0);
        }
        if let Some(arg) = cli.op_block.as_deref() {
            use openlark_core::openpencil::OpTemplateKind as K;
            // `<template>[:<node-id>[:code|lint]]`
            let mut parts = arg.split(':');
            let kind = parts.next().unwrap_or_default();
            let select = parts.next().filter(|s| !s.is_empty());
            let mode = parts.next();
            let template = match kind {
                "card" => Some(K::UiCard),
                "mobile" => Some(K::MobileScreen),
                "hero" => Some(K::LandingHero),
                "arch" => Some(K::ArchitectureDiagram),
                "kit" => Some(K::ComponentKit),
                _ => None,
            };
            v.active_block_id = v.doc_blocks.get(1).map(|b| b.id);
            let bid = v.insert_openpencil_block(template, false, vcx);
            if let Some(node) = select {
                v.openpencil_block_select_node(bid, Some(node.to_owned()), vcx);
            }
            let st = v.openpencil.embed_blocks.entry(bid).or_default();
            st.view_mode = match mode {
                Some("code") => openlark_ui::views::openpencil_embed::OpenPencilEmbedViewMode::Code,
                Some("lint") => openlark_ui::views::openpencil_embed::OpenPencilEmbedViewMode::Lint,
                _ => st.view_mode,
            };
        }
        if cli.doc_slash {
            if let Some(first) = v.doc_blocks.get(1).or_else(|| v.doc_blocks.first()) {
                let bid = first.id;
                v.active_block_id = Some(bid);
                v.slash_menu_block_id = Some(bid);
            }
        }
        if let Some(path) = &cli.graph_file {
            let raw = std::fs::read_to_string(path)
                .unwrap_or_else(|e| panic!("failed to read --graph-file {}: {e}", path.display()));
            let graph = openlark_core::llm_wiki::CodeKnowledgeGraph::from_json(&raw)
                .unwrap_or_else(|e| panic!("failed to parse --graph-file {}: {e}", path.display()));
            v.knowledge_graph.load_code_graph(graph);
            v.active_module = NavModule::Wiki;
            v.wiki_tab = WikiTab::Graph;
        }
        if cli.graph_node.is_some() {
            v.knowledge_graph.select(cli.graph_node.clone());
        }
        if let Some(op_path) = &cli.op_file {
            let raw = std::fs::read_to_string(op_path)
                .unwrap_or_else(|e| panic!("failed to read --op-file {}: {e}", op_path.display()));
            let doc = openlark_core::openpencil::OpDocument::from_op_json(&raw)
                .unwrap_or_else(|e| panic!("failed to parse --op-file {}: {e}", op_path.display()));
            v.openpencil.doc = doc;
            v.openpencil.active_page_idx = 0;
            v.openpencil.selected_node_id = None;
            v.openpencil.collapsed_layers.clear();
            if let Some(page) = v.openpencil.doc.pages.first() {
                if page.children.len() > 2 {
                    for top in &page.children {
                        if top.name.as_deref() == Some("App · Doc") {
                            for child in &top.children {
                                v.openpencil.collapsed_layers.insert((0, child.id.clone()));
                            }
                        } else {
                            v.openpencil.collapsed_layers.insert((0, top.id.clone()));
                        }
                    }
                }
            }
            v.openpencil.loaded_file_name =
                op_path.file_name().map(|s| s.to_string_lossy().to_string());
            if cli.op_prompt.is_none() {
                v.openpencil.assistant_open = Some(false);
            }
            v.studio_fit_canvas();
        }
        if let Some(prompt) = cli.op_prompt.as_deref() {
            v.openpencil.assistant_open = Some(true);
            let inp = v.openpencil.harness_prompt_input.clone();
            vcx.update_entity(&inp, |st, icx| {
                st.set_value(prompt);
                icx.notify();
            });
            if cli.op_prompt_run {
                v.studio_generate_with_builtin_harness(prompt, vcx);
            }
        }
        if let Some(question) = cli.ai_ask.as_deref() {
            v.snapshot.ai_turns.clear();
            v.ask_ai(question, vcx);
        }
        vcx.notify();
    });
    host.mount_root_view(&view);
    let (_report, rgba8) = host.render_offscreen_rgba8().expect("offscreen render");
    write_rgba8_png(out_path, phys_w, phys_h, &rgba8);
    println!(
        "Saved screenshot ({phys_w}x{phys_h} @ {scale}x) -> {}",
        out_path.display()
    );
}
