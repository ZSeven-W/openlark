// Release builds are started from Explorer: don't open a console next to the window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cloud;
mod draft;
mod cloud_api;
mod language;
mod login;
mod protocol;
mod project_continuity;
mod project_formats;
mod project_delivery;
mod project_vault;
mod project_host;
mod project_notebooks;
mod project_codegraph;
mod project_experiment;
mod project_agents;
mod project_teams;
mod project_studio;
mod project_media;

mod screenshot;
mod transfer;
mod updater;

use std::path::PathBuf;
use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    ElementState, Ime, MouseButton as WinitMouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
#[cfg(target_os = "macos")]
use winit::platform::macos::WindowAttributesExtMacOS;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{
    CursorIcon, Fullscreen, Icon, Window as WinitWindow, WindowAttributes, WindowId,
};

use jian_gpu::{GpuConfig, PhysicalSize};
use jian_kit::ThemeMode;
use jian_ui::{Color, CursorStyle, Entity, Modifiers, MouseButton, Point2D, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_server::{build_router, AppState};
use openlark_ui::{app_view::WikiTab, OpenLarkAppView};

struct CliArgs {
    server: Option<String>,
    login_screen: bool,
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
        login_screen: false,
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
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("--open-link") {
        let mut args = args.skip(1);
        let Some(server) = args.next().as_deref().and_then(protocol::region) else {
            std::process::exit(2)
        };
        if args.next().is_some() {
            std::process::exit(2)
        }
        out.server = Some(server.to_owned());
        return out;
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--login-screen" => out.login_screen = true,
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

fn main() {
    let mut cli = parse_args();
    if cli.embedded_server && cli.server.is_none() {
        let db_path = resolve_desktop_db_path(&cli);
        cli.data_dir=db_path.clone();
        let url = spawn_embedded_server(db_path);
        println!("Embedded pure-Rust openlark-server listening at {url}");
        cli.server = Some(url);
    } else {
        cli.embedded_server=false;
    }

    if let Some(out_path) = &cli.screenshot {
        screenshot::render(&cli, out_path);
        return;
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    if !cfg!(debug_assertions) && cloud_api::Region::hosted(cli.server.as_deref()).is_some() {
        std::thread::spawn(protocol::register);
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
        cloud: None,
        projects: Default::default(),
        language: Default::default(),
        updater: updater::Updater::default(),
        last_presenter_mode: false,
        last_caret_blink: true,
        last_cursor: CursorStyle::Default,
        last_ime_cursor_rect: None,
        redraw_pending: false,
        cursor: Point2D::ZERO,
        modifiers: Modifiers::empty(),
    };
    event_loop
        .run_app(&mut app)
        .expect("run desktop event loop");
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
    cloud: Option<cloud::Cloud>,
    projects: project_host::Bridge,
    language: language::Preference,
    updater: updater::Updater,
    last_presenter_mode: bool,
    last_caret_blink: bool,
    last_cursor: CursorStyle,
    last_ime_cursor_rect: Option<jian_ui::Rect>,
    redraw_pending: bool,
    cursor: Point2D,
    modifiers: Modifiers,
}

mod cursor;
use cursor::map_cursor_icon;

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
        let mut host =
            WgpuWindowHost::new_native(cfg, phys.width.max(1), phys.height.max(1), scale)
                .expect("init native wgpu host");
        host.set_clear_color(Color::WHITE);
        host.bind_keys(OpenLarkAppView::default_keybindings());

        if let Some(region) = cloud_api::Region::hosted(self.cli.server.as_deref()) {
            self.cloud = Some(cloud::Cloud::start(&mut host, region));
        } else {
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

            self.view = Some(view);
        }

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
                WindowEvent::DroppedFile(path) => {
                    if let Some(view)=&self.view {
                        host.update_entity(view,|v,c|{
                            if v.workbench.open && v.workbench.section=="formats" && !v.workbench.busy {
                                v.workbench.request("formats","drop",serde_json::json!({"path":path}));
                                c.notify();
                            }
                        });
                        want_redraw=true;
                    }
                }
                WindowEvent::CloseRequested => {
                    if self
                        .cloud
                        .as_mut()
                        .is_some_and(|cloud| !cloud.can_close(host, self.view.as_ref()))
                    {
                        win.request_redraw();
                        return;
                    }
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
                    self.cursor =
                        Point2D::new(position.x as f32 / scale, position.y as f32 / scale);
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
                    if event.state == ElementState::Pressed =>
                {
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
                        let paste = if cfg!(target_os = "macos") {
                            Modifiers::META
                        } else {
                            Modifiers::CONTROL
                        };
                        if project_host::shortcut(host,self.view.as_ref(),&k,self.modifiers,event.repeat){
                            win.request_redraw();
                            return;
                        }
                        if k.eq_ignore_ascii_case("v")
                            && self.modifiers == paste
                            && !event.repeat
                            && cloud::paste_field(host, self.view.as_ref())
                        {
                            // Handled by the active settings input.
                        } else {
                            host.key_down(&k, self.modifiers, event.repeat);
                        }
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
        if let Some(host) = self.host.as_mut() {
            if self.language.poll(host, self.view.as_ref()) {
                if let Some(w) = self.window.as_ref() {
                    w.request_redraw()
                }
            }
            let manual = self.view.as_ref().is_some_and(|view| {
                host.update_entity(view, |v, _| match v.web_action {
                    Some("check-update") => {
                        v.web_action = None;
                        true
                    }
                    Some("feedback-issues") => {
                        v.web_action = None;
                        cloud_api::open_issues();
                        false
                    }
                    _ => false,
                })
            });
            let clean = !self.updater.ready()
                || self
                    .cloud
                    .as_ref()
                    .is_none_or(|c| c.safe_to_restart(host, self.view.as_ref()));
            if self.updater.poll(manual, clean) {
                host.detach_surface();
                event_loop.exit();
                return;
            }
        }
        if let (Some(cloud), Some(host)) = (self.cloud.as_mut(), self.host.as_mut()) {
            let (redraw, quit) = cloud.poll(host, &mut self.view);
            if quit {
                host.detach_surface();
                event_loop.exit();
                return;
            }
            if redraw {
                self.schedule_redraw();
            }
        }
        let mut sync_changed = false;
        if let (Some(host), Some(view)) = (self.host.as_mut(), self.view.as_ref()) {
            host.update_entity(view, |v, vcx| {
                sync_changed = v.poll_remote_sync(vcx);
                sync_changed |= v.project_tick(vcx);
            });
        }
        if let Some(host)=self.host.as_mut(){
            let db=if self.cli.embedded_server{self.cli.server.as_deref().zip(self.cli.data_dir.as_deref())}else{None};
            sync_changed |= self.projects.poll(host,self.view.as_ref(),self.cloud.as_ref(),db);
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
mod tests;
