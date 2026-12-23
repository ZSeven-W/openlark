// Release builds are started from Explorer: don't open a console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
#[cfg(target_os = "macos")]
use winit::platform::macos::WindowAttributesExtMacOS;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{CursorIcon, Fullscreen, Icon, Window as WinitWindow, WindowAttributes, WindowId};

use jian_gpu::{GpuConfig, PhysicalSize};
use jian_kit::ThemeMode;
use jian_ui::{Color, CursorStyle, Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_server::{build_router, AppState};
use openlark_ui::{app_view::WikiTab, OpenLarkAppView};

struct CliArgs {
    server: Option<String>,
    embedded_server: bool,
    data_dir: Option<PathBuf>,
    viewport: Option<(u32, u32)>,
    scale: f32,
    module: NavModule,
    theme: ThemeMode,
    share_open: bool,
    immersive: bool,
    doc_cover: bool,
    doc_slash: bool,
    /// Screenshot aid: insert an OpenPencil block (`blank`, `card`, `mobile`, ...) into the doc.
    op_block: Option<String>,
    /// Screenshot aid: prefill (and optionally execute) an OpenPencil AI prompt.
    op_prompt: Option<String>,
    op_prompt_run: bool,
    /// Screenshot aid: load a local .op file into OpenPencil Studio.
    op_file: Option<PathBuf>,
    /// Screenshot aid: ask OpenLark AI Q&A a question (e.g. .op DSL query).
    ai_ask: Option<String>,
    wiki_tab: Option<WikiTab>,
    graph_file: Option<PathBuf>,
    graph_node: Option<String>,
    wiki_space: Option<u64>,
    doc_id: Option<u64>,
    screenshot: Option<PathBuf>,
}

fn parse_args() -> CliArgs {
    let mut out = CliArgs {
        server: None,
        embedded_server: false,
        data_dir: None,
        viewport: None,
        scale: 1.0,
        module: NavModule::Home,
        theme: ThemeMode::Light,
        share_open: false,
        immersive: false,
        doc_cover: false,
        doc_slash: false,
        op_block: None,
        op_prompt: None,
        op_prompt_run: false,
        op_file: None,
        ai_ask: None,
        wiki_tab: None,
        graph_file: None,
        graph_node: None,
        wiki_space: None,
        doc_id: None,
        screenshot: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => {
                out.server = args.next();
            }
            "--embedded-server" => {
                out.embedded_server = true;
            }
            "--share" => {
                out.share_open = true;
            }
            "--immersive" => {
                out.immersive = true;
            }
            "--cover" => {
                out.doc_cover = true;
            }
            "--slash" => {
                out.doc_slash = true;
            }
            "--op-block" => {
                out.op_block = args.next();
            }
            "--op-prompt" => {
                out.op_prompt = args.next();
            }
            "--op-prompt-run" => {
                out.op_prompt_run = true;
            }
            "--op-file" => {
                out.op_file = args.next().map(PathBuf::from);
            }
            "--ai-ask" => {
                out.ai_ask = args.next();
            }
            "--graph-file" => {
                out.graph_file = args.next().map(PathBuf::from);
            }
            "--graph-node" => {
                out.graph_node = args.next();
            }
            "--wiki-tab" => {
                if let Some(t) = args.next() {
                    out.wiki_tab = match t.trim().to_ascii_lowercase().as_str() {
                        "spaces" => Some(WikiTab::Spaces),
                        "cortex" => Some(WikiTab::Cortex),
                        "hippocampus" => Some(WikiTab::Hippocampus),
                        "pageindex" | "page_index" | "page-index" => Some(WikiTab::PageIndex),
                        "graph" => Some(WikiTab::Graph),
                        "recall" | "audit" | "recall_audit" | "recall-audit" => {
                            Some(WikiTab::RecallAudit)
                        }
                        _ => None,
                    };
                }
            }
            "--wiki-space" => {
                if let Some(s) = args.next() {
                    out.wiki_space = s.parse::<u64>().ok();
                }
            }
            "--doc-id" => {
                if let Some(s) = args.next() {
                    out.doc_id = s.parse::<u64>().ok();
                }
            }
            "--scale" => {
                if let Some(s) = args.next() {
                    if let Ok(parsed) = s.parse::<f32>() {
                        if parsed.is_finite() && parsed >= 0.5 {
                            out.scale = parsed.clamp(0.5, 4.0);
                        }
                    }
                }
            }
            "--viewport" => {
                if let Some(v) = args.next() {
                    if let Some((w, h)) = v.split_once('x').or_else(|| v.split_once('X')) {
                        if let (Ok(pw), Ok(ph)) = (w.parse::<u32>(), h.parse::<u32>()) {
                            out.viewport = Some((pw.max(240), ph.max(320)));
                        }
                    }
                }
            }
            "--module" => {
                if let Some(m) = args.next().and_then(|s| NavModule::from_slug(&s)) {
                    out.module = m;
                }
            }
            "--theme" => {
                if let Some(t) = args.next() {
                    out.theme = match t.to_ascii_lowercase().as_str() {
                        "dark" => ThemeMode::Dark,
                        "hc-light" => ThemeMode::HighContrastLight,
                        "hc-dark" => ThemeMode::HighContrastDark,
                        _ => ThemeMode::Light,
                    };
                }
            }
            "--screenshot" => {
                out.screenshot = args.next().map(PathBuf::from);
            }
            "--data-dir" => {
                out.data_dir = args.next().map(PathBuf::from);
            }
            _ => {}
        }
    }
    out
}

/// Not based on `HOME`, which Windows doesn't set: without a path nothing would be saved.
fn default_data_dir() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".openlark"))
}

fn resolve_desktop_db_path(cli: &CliArgs) -> Option<PathBuf> {
    if cli.screenshot.is_some() {
        return None;
    }
    if let Some(p) = &cli.data_dir {
        if p.is_dir() || p.extension().is_none() {
            let _ = std::fs::create_dir_all(p);
            return Some(p.join("openlark.db"));
        }
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        return Some(p.clone());
    }
    default_data_dir().map(|dir| {
        let _ = std::fs::create_dir_all(&dir);
        dir.join("openlark.db")
    })
}

fn spawn_embedded_server(data_file: Option<PathBuf>) -> String {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("build embedded tokio runtime");
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind embedded openlark-server");
            let addr = listener.local_addr().unwrap();
            let _ = tx.send(format!("http://{addr}"));
            let app = build_router(AppState::new_with_persistence(data_file, true));
            let _ = axum::serve(listener, app).await;
        });
    });
    rx.recv().expect("embedded server address")
}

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

fn main() {
    let mut cli = parse_args();
    if cli.embedded_server && cli.server.is_none() {
        let db_path = resolve_desktop_db_path(&cli);
        let url = spawn_embedded_server(db_path);
        println!("Embedded pure-Rust openlark-server listening at {url}");
        cli.server = Some(url);
    }

    if let Some(out_path) = &cli.screenshot {
        let (logical_w, logical_h) = cli.viewport.unwrap_or((1280, 800));
        let scale = cli.scale.max(0.5);
        let phys_w = ((logical_w as f32) * scale).round().max(1.0) as u32;
        let phys_h = ((logical_h as f32) * scale).round().max(1.0) as u32;
        let mut host =
            WgpuWindowHost::new_offscreen(phys_w, phys_h, scale).expect("init offscreen wgpu host");
        host.set_clear_color(Color::WHITE);
        host.bind_keys(OpenLarkAppView::default_keybindings());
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
                v.openpencil.loaded_file_name = op_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string());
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
        return;
    }

    let event_loop = EventLoop::<()>::with_user_event()
        .build()
        .expect("create winit event loop");
    let wake_proxy = event_loop.create_proxy();
    let mut app = DesktopApp {
        cli,
        wake_proxy,
        window: None,
        host: None,
        view: None,
        last_presenter_mode: false,
        last_caret_blink: true,
        last_cursor: CursorStyle::Default,
        last_ime_cursor_rect: None,
        redraw_pending: false,
        cursor: Point2D::ZERO,
        modifiers: Modifiers::empty(),
    };
    event_loop.run_app(&mut app).expect("run desktop event loop");
}

fn auto_window_logical_size(event_loop: &ActiveEventLoop) -> (f64, f64) {
    let monitor = event_loop
        .primary_monitor()
        .or_else(|| event_loop.available_monitors().next());
    if let Some(m) = monitor {
        let scale = m.scale_factor().max(1.0);
        let size = m.size();
        let mon_w = size.width as f64 / scale;
        let mon_h = size.height as f64 / scale;
        let w = (mon_w * 0.84).clamp(960.0, 1440.0).min(mon_w);
        let h = (mon_h * 0.84).clamp(680.0, 920.0).min(mon_h);
        (w, h)
    } else {
        (1280.0, 800.0)
    }
}

/// Icon for the title bar and the taskbar; macOS takes it from the app bundle instead.
fn window_icon() -> Option<Icon> {
    let mut reader = png::Decoder::new(&include_bytes!("../assets/icon.png")[..])
        .read_info()
        .ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(info.buffer_size());
    Icon::from_rgba(rgba, info.width, info.height).ok()
}

struct DesktopApp {
    cli: CliArgs,
    wake_proxy: EventLoopProxy<()>,
    window: Option<Arc<WinitWindow>>,
    host: Option<WgpuWindowHost>,
    view: Option<Entity<OpenLarkAppView>>,
    last_presenter_mode: bool,
    last_caret_blink: bool,
    last_cursor: CursorStyle,
    last_ime_cursor_rect: Option<jian_ui::Rect>,
    redraw_pending: bool,
    cursor: Point2D,
    modifiers: Modifiers,
}

fn map_cursor_icon(style: CursorStyle) -> CursorIcon {
    match style {
        CursorStyle::Default => CursorIcon::Default,
        CursorStyle::Pointer => CursorIcon::Pointer,
        CursorStyle::Text => CursorIcon::Text,
        CursorStyle::Grab => CursorIcon::Grab,
        CursorStyle::Grabbing => CursorIcon::Grabbing,
        CursorStyle::NotAllowed => CursorIcon::NotAllowed,
        CursorStyle::EwResize => CursorIcon::EwResize,
        CursorStyle::NsResize => CursorIcon::NsResize,
        CursorStyle::NwseResize => CursorIcon::NwseResize,
        CursorStyle::NeswResize => CursorIcon::NeswResize,
        CursorStyle::Move => CursorIcon::Move,
        CursorStyle::Crosshair => CursorIcon::Crosshair,
    }
}

impl DesktopApp {
    fn schedule_redraw(&mut self) {
        if !self.redraw_pending {
            if let Some(win) = &self.window {
                self.redraw_pending = true;
                win.request_redraw();
            }
        }
    }

    fn sync_os_cursor(&mut self) {
        let (Some(win), Some(host)) = (self.window.as_ref(), self.host.as_ref()) else {
            return;
        };
        let next = host.window().resolved_cursor();
        if next != self.last_cursor {
            self.last_cursor = next;
            win.set_cursor(map_cursor_icon(next));
        }
    }

    fn sync_ime_cursor_area(&mut self) {
        let (Some(win), Some(host)) = (self.window.as_ref(), self.host.as_ref()) else {
            return;
        };
        let next = host.ime_cursor_rect();
        let changed = match (self.last_ime_cursor_rect, next) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                (a.origin.x - b.origin.x).abs() > 0.5
                    || (a.origin.y - b.origin.y).abs() > 0.5
                    || (a.size.x - b.size.x).abs() > 0.5
                    || (a.size.y - b.size.y).abs() > 0.5
            }
            _ => true,
        };
        if changed {
            self.last_ime_cursor_rect = next;
            if let Some(r) = next {
                win.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(r.origin.x as f64, r.origin.y as f64),
                    winit::dpi::LogicalSize::new(
                        r.size.x.max(2.0) as f64,
                        r.size.y.max(18.0) as f64,
                    ),
                );
            }
        }
    }

    fn sync_presenter_fullscreen(&mut self) {
        let (Some(win), Some(host), Some(view)) =
            (self.window.as_ref(), self.host.as_ref(), self.view.as_ref())
        else {
            return;
        };
        let v = view.read(host.app());
        let next = v.presenter_mode && v.active_module == NavModule::Slides;
        if next != self.last_presenter_mode {
            self.last_presenter_mode = next;
            win.set_fullscreen(if next {
                Some(Fullscreen::Borderless(None))
            } else {
                None
            });
        }
    }
}

impl ApplicationHandler for DesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (w, h) = self
            .cli
            .viewport
            .map(|(pw, ph)| (pw as f64, ph as f64))
            .unwrap_or_else(|| auto_window_logical_size(event_loop));
        #[allow(unused_mut)]
        let mut attrs = WindowAttributes::default()
            .with_title("OpenLark")
            .with_window_icon(window_icon())
            .with_inner_size(LogicalSize::new(w, h));
        #[cfg(target_os = "macos")]
        {
            attrs = attrs
                .with_titlebar_transparent(true)
                .with_fullsize_content_view(true)
                .with_title_hidden(true);
        }
        let win = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create desktop window"),
        );
        win.set_ime_allowed(true);
        let scale = win.scale_factor() as f32;
        let phys = win.inner_size();
        let cfg = GpuConfig {
            label: "openlark-desktop".to_string(),
            ..GpuConfig::default()
        };
        let mut host = WgpuWindowHost::new_native(cfg, phys.width.max(1), phys.height.max(1), scale)
            .expect("init native wgpu host");
        host.set_clear_color(Color::WHITE);
        host.bind_keys(OpenLarkAppView::default_keybindings());

        let view = OpenLarkAppView::spawn(host.app_mut(), self.cli.server.clone());
        let wake_proxy = self.wake_proxy.clone();
        let titlebar_inset = if cfg!(target_os = "macos") { 34.0 } else { 0.0 };
        host.update_entity(&view, |v, vcx| {
            v.titlebar_inset = titlebar_inset;
            v.switch_module(self.cli.module);
            v.theme_mode = self.cli.theme;
            v.share_drawer_open = self.cli.share_open;
            v.set_sync_wake_callback(Some(Arc::new(move || {
                let _ = wake_proxy.send_event(());
            })));
            v.poll_remote_sync(vcx);
            vcx.notify();
        });
        host.mount_root_view(&view);

        let wh = win.window_handle().expect("window handle").as_raw();
        let dh = win.display_handle().expect("display handle").as_raw();
        unsafe {
            host.attach_surface(
                wh,
                dh,
                PhysicalSize::new(phys.width.max(1), phys.height.max(1)),
                scale,
            )
            .expect("attach swapchain surface");
        }
        self.window = Some(win);
        self.host = Some(host);
        self.view = Some(view);
        self.schedule_redraw();
        self.sync_presenter_fullscreen();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let is_presenter = self.last_presenter_mode;
        let mut want_redraw = false;
        let mut clear_pending = false;
        {
            let (Some(win), Some(host)) = (self.window.as_ref(), self.host.as_mut()) else {
                return;
            };
            match event {
                WindowEvent::CloseRequested => {
                    host.detach_surface();
                    event_loop.exit();
                    return;
                }
                WindowEvent::Resized(new_size) => {
                    let scale = win.scale_factor() as f32;
                    let _ = host.resize(new_size.width.max(1), new_size.height.max(1), scale);
                    want_redraw = true;
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    let sz = win.inner_size();
                    let _ = host.resize(sz.width.max(1), sz.height.max(1), scale_factor as f32);
                    want_redraw = true;
                }
                WindowEvent::Focused(false) => {
                    if let Some(view) = &self.view {
                        host.update_entity(view, |v, cx| {
                            v.cancel_design_drag();
                            cx.notify();
                        });
                        want_redraw = true;
                    }
                }
                WindowEvent::ModifiersChanged(mods) => {
                    let s = mods.state();
                    let mut m = Modifiers::empty();
                    if s.shift_key() {
                        m |= Modifiers::SHIFT;
                    }
                    if s.control_key() {
                        m |= Modifiers::CONTROL;
                    }
                    if s.alt_key() {
                        m |= Modifiers::ALT;
                    }
                    if s.super_key() {
                        m |= Modifiers::META;
                    }
                    self.modifiers = m;
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = win.scale_factor() as f32;
                    self.cursor = Point2D::new(position.x as f32 / scale, position.y as f32 / scale);
                    host.mouse_move(self.cursor, self.modifiers);
                    want_redraw = true;
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    let btn = match button {
                        WinitMouseButton::Left => MouseButton::Left,
                        WinitMouseButton::Right => MouseButton::Right,
                        _ => MouseButton::Middle,
                    };
                    match state {
                        ElementState::Pressed => {
                            let handled = host.mouse_down(self.cursor, btn, self.modifiers, 1);
                            if !handled
                                && btn == MouseButton::Left
                                && self.cursor.y < 36.0
                                && host.window().resolved_cursor() == CursorStyle::Default
                                && !is_presenter
                            {
                                let _ = win.drag_window();
                            }
                        }
                        ElementState::Released => {
                            host.mouse_up(self.cursor, btn, self.modifiers);
                        }
                    }
                    want_redraw = true;
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => (x * 24.0, y * 24.0),
                        MouseScrollDelta::PixelDelta(p) => {
                            // winit delivers physical pixels. Jian uses logical points, like CursorMoved.
                            let delta = p.to_logical::<f32>(win.scale_factor());
                            (delta.x, delta.y)
                        }
                    };
                    host.scroll_wheel(self.cursor, dx, dy, self.modifiers);
                    want_redraw = true;
                }
                WindowEvent::Ime(Ime::Preedit(text, _)) => {
                    host.set_ime_preedit((!text.is_empty()).then_some(text));
                    want_redraw = true;
                }
                WindowEvent::Ime(Ime::Commit(text)) => {
                    host.set_ime_preedit(None);
                    host.text_input(&text);
                    want_redraw = true;
                }
                WindowEvent::Ime(Ime::Disabled) => {
                    host.set_ime_preedit(None);
                    want_redraw = true;
                }
                WindowEvent::KeyboardInput { event, .. }
                    if event.state == ElementState::Pressed => {
                        let key_name = match &event.logical_key {
                            Key::Named(NamedKey::Enter) => Some("enter".to_string()),
                            Key::Named(NamedKey::Backspace) => Some("backspace".to_string()),
                            Key::Named(NamedKey::Delete) => Some("delete".to_string()),
                            Key::Named(NamedKey::Escape) => Some("escape".to_string()),
                            Key::Named(NamedKey::Tab) => Some("tab".to_string()),
                            Key::Named(NamedKey::Space) => Some(" ".to_string()),
                            Key::Named(NamedKey::Home) => Some("home".to_string()),
                            Key::Named(NamedKey::End) => Some("end".to_string()),
                            Key::Named(NamedKey::ArrowLeft) => Some("arrowleft".to_string()),
                            Key::Named(NamedKey::ArrowRight) => Some("arrowright".to_string()),
                            Key::Named(NamedKey::ArrowUp) => Some("arrowup".to_string()),
                            Key::Named(NamedKey::ArrowDown) => Some("arrowdown".to_string()),
                            Key::Character(s) => Some(s.to_string()),
                            _ => None,
                        };
                        if let Some(k) = key_name {
                            host.key_down(&k, self.modifiers, event.repeat);
                            want_redraw = true;
                        } else if !self
                            .modifiers
                            .intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
                        {
                            if let Some(txt) = &event.text {
                                for ch in txt.chars() {
                                    host.key_down(&ch.to_string(), Modifiers::empty(), event.repeat);
                                }
                                want_redraw = true;
                            }
                        }
                    }
                WindowEvent::RedrawRequested => {
                    clear_pending = true;
                    if let Some(view) = self.view.as_ref() {
                        host.update_entity(view, |v, vcx| {
                            v.poll_remote_sync(vcx);
                        });
                    }
                    let _ = host.present_surface_frame(|| {
                        win.pre_present_notify();
                    });
                }
                _ => {}
            }
        }
        if clear_pending {
            self.redraw_pending = false;
        }
        self.sync_os_cursor();
        self.sync_ime_cursor_area();
        self.sync_presenter_fullscreen();
        if want_redraw {
            self.schedule_redraw();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _: ()) {
        let mut sync_changed = false;
        if let (Some(host), Some(view)) = (self.host.as_mut(), self.view.as_ref()) {
            host.update_entity(view, |v, vcx| {
                sync_changed = v.poll_remote_sync(vcx);
            });
        }
        if sync_changed {
            self.schedule_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let mut sync_changed = false;
        if let (Some(host), Some(view)) = (self.host.as_mut(), self.view.as_ref()) {
            host.update_entity(view, |v, vcx| {
                sync_changed = v.poll_remote_sync(vcx);
            });
        }
        if sync_changed {
            self.schedule_redraw();
        }
        let vis = jian_ui::caret_blink_visible();
        if vis != self.last_caret_blink {
            self.last_caret_blink = vis;
            self.schedule_redraw();
        }
        let sleep_ms = jian_ui::caret_blink_next_toggle_ms().min(265);
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            std::time::Instant::now() + std::time::Duration::from_millis(sleep_ms),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_icon_can_be_decoded() {
        assert!(window_icon().is_some());
    }

    #[test]
    fn data_is_kept_in_the_home_directory_by_default() {
        let home = std::env::home_dir().expect("a home directory");
        assert_eq!(default_data_dir(), Some(home.join(".openlark")));
    }
}
