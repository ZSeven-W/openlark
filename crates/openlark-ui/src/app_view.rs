use std::collections::{HashMap, HashSet};

use jian_kit::prelude::*;
use jian_platform::SafeAreaInsets;
use jian_ui::actions;
use jian_ui::prelude::*;

use openlark_core::formula::recalculate_worksheet;
use openlark_core::model::*;
use openlark_core::noema::{
    self, NoemaMemoryKind, NoemaMemoryPack, NoemaRememberRequest, NoemaReviewAction,
    NoemaReviewOutcome, NoemaScope, NoemaSensitivity, NoemaSubmitOutcome, NoemaWritePolicy,
};
use openlark_core::rag::ask_workspace_local;
use openlark_core::responsive::{compute_layout_profile, LayoutMode, LayoutProfile};
use openlark_core::seed::default_snapshot;

use crate::block_editor::{
    parse_doc_to_blocks, serialize_blocks_to_markdown, slash_menu_items, BlockKind, CalloutTone,
    DocBlock,
};
use crate::shell;
use crate::theme::OpenLarkTheme;
use crate::views::editor_menu::EditorMenu;

actions!(
    openlark,
    [
        OpenSearch,
        ToggleAiDrawer,
        ToggleShareDrawer,
        ToggleTheme,
        SaveDoc,
        DismissOverlays,
        SwitchHome,
        SwitchDrive,
        SwitchWiki,
        SwitchAi,
        SwitchRecent,
        SwitchFavorites,
        SwitchOrg,
        SwitchTrash,
        Undo,
        Redo
    ]
);

const MAX_UNDO_HISTORY: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocBlockSnapshot {
    pub kind: BlockKind,
    pub checked: bool,
    pub callout_tone: CalloutTone,
    pub code_lang: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct BoardResizeDrag {
    pub node_id: String,
    pub corner: u8,
    pub start_wx: f32,
    pub start_wy: f32,
    pub orig_x: f32,
    pub orig_y: f32,
    pub orig_w: f32,
    pub orig_h: f32,
}

type SlidesUndoEntry = (
    Vec<SlidePage>,
    usize,
    HashMap<u64, String>,
    HashMap<u64, u8>,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeTab {
    Recent,
    Updated,
    Mine,
    Shared,
    Favorites,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeViewKind {
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocEditMode {
    Preview,
    Split,
    Edit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseViewMode {
    Grid,
    Kanban,
    Dashboard,
    Gallery,
    Calendar,
    Gantt,
    Hierarchy,
    Form,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveFilter {
    All,
    Doc,
    Sheet,
    Base,
    Starred,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WikiTab {
    #[default]
    Spaces,
    Cortex,
    Hippocampus,
    PageIndex,
    Graph,
    RecallAudit,
}

#[derive(Debug, Clone)]
pub enum SlideElemDrag {
    Move {
        elem_id: u64,
        start_nx: f32,
        start_ny: f32,
        orig_x: i32,
        orig_y: i32,
        moved: bool,
        was_selected: bool,
    },
    Resize {
        elem_id: u64,
        corner: u8, // 0=NW, 1=NE, 2=SW, 3=SE
        start_nx: f32,
        start_ny: f32,
        orig_x: i32,
        orig_y: i32,
        orig_w: i32,
        orig_h: i32,
        undo_pushed: bool,
    },
}

fn parse_slide_elem_cell_target(target: &str) -> Option<(u64, usize, usize)> {
    let rest = target.strip_prefix("elem_cell:")?;
    let mut parts = rest.split(':');
    let eid = parts.next()?.parse::<u64>().ok()?;
    let r = parts.next()?.parse::<usize>().ok()?;
    let c = parts.next()?.parse::<usize>().ok()?;
    Some((eid, r, c))
}

fn slide_shape_display_name(shape_key: &str) -> &'static str {
    match shape_key {
        "rectangle" => "矩形",
        "rounded-rectangle" => "圆角矩形",
        "parallelogram" => "平行四边形",
        "ellipse" => "椭圆",
        "triangle" => "三角形",
        "right-triangle" => "直角三角形",
        "diamond" => "菱形",
        "pentagon" => "五边形",
        "hexagon" => "六边形",
        "star" => "五角星",
        "trapezoid" => "梯形",
        "line" => "直线",
        "line-arrow" => "箭头线",
        "line-double-arrow" => "双向箭头",
        "arrow-right" => "向右箭头",
        _ => "图形",
    }
}

pub struct OpenLarkAppView {
    pub snapshot: WorkspaceSnapshot,
    pub active_module: NavModule,
    pub active_workspace_id: u64,
    pub home_tab: HomeTab,
    pub home_view_kind: HomeViewKind,
    pub home_kind_filter: String,
    pub home_new_menu_open: bool,
    pub home_pins_collapsed: bool,
    pub selected_doc_ids: Vec<u64>,

    pub active_doc_id: u64,
    pub active_sheet_doc_id: u64,
    pub active_sheet_tab_idx: usize,
    pub selected_cell: (usize, usize),
    pub sheet_grid_focus: FocusHandle,
    pub sheet_editing_cell: Option<(usize, usize)>,
    pub sheet_edit_buf: String,
    pub sheet_edit_caret: usize,
    pub sheet_cell_bold: HashSet<(usize, usize, usize)>,
    pub sheet_cell_italic: HashSet<(usize, usize, usize)>,
    pub sheet_cell_num_fmt: HashMap<(usize, usize, usize), String>,
    pub sheet_cell_align: HashMap<(usize, usize, usize), u8>,
    pub sheet_undo_stack: Vec<(usize, usize, usize, String)>,
    pub sheet_redo_stack: Vec<(usize, usize, usize, String)>,
    pub active_base_doc_id: u64,
    pub selected_base_row: usize,
    pub base_edit_cell: Option<(u64, String)>,
    pub base_edit_buf: String,
    pub base_edit_caret: usize,
    pub base_edit_focus: FocusHandle,
    pub base_status_filter: Option<BaseStatus>,
    pub base_sort_mode: u8,
    pub active_slides_doc_id: u64,
    pub active_slide_idx: usize,
    pub presenter_mode: bool,
    pub slide_edit_target: Option<String>,
    pub slide_edit_caret: usize,
    pub slide_edit_focus: FocusHandle,
    pub selected_slide_elem_id: Option<u64>,
    pub slide_elem_drag: Option<SlideElemDrag>,
    pub slide_shape_picker_open: bool,
    pub slide_shape_picker_group: u8,
    pub slide_layout_modes: HashMap<u64, u8>,
    pub slide_notes: HashMap<u64, String>,
    pub slide_transitions: HashMap<u64, String>,
    pub active_board_doc_id: u64,
    pub show_board_mermaid: bool,
    pub board_mode_mindmap: bool,
    pub board_active_tool: String,
    pub selected_board_node_id: Option<String>,
    pub board_connect_from_id: Option<String>,
    pub board_dragging_node: Option<(String, f32, f32)>,
    pub board_resizing_node: Option<BoardResizeDrag>,
    pub board_hovered_handle: Option<(String, u8)>,
    pub board_hovered_node: Option<String>,
    pub board_edit_focus: FocusHandle,
    pub board_edit_caret: usize,
    pub doc_undo_stack: Vec<(String, Vec<DocBlockSnapshot>)>,
    pub doc_redo_stack: Vec<(String, Vec<DocBlockSnapshot>)>,
    pub base_undo_stack: Vec<Vec<BaseRecord>>,
    pub base_redo_stack: Vec<Vec<BaseRecord>>,
    pub slides_undo_stack: Vec<SlidesUndoEntry>,
    pub slides_redo_stack: Vec<SlidesUndoEntry>,
    pub board_undo_stack: Vec<(Vec<BoardNode>, Vec<BoardEdge>)>,
    pub board_redo_stack: Vec<(Vec<BoardNode>, Vec<BoardEdge>)>,
    pub active_drive_folder_id: Option<u64>,
    pub drive_shared_scope: bool,
    pub drive_grid_mode: bool,
    pub active_wiki_space_id: Option<u64>,
    pub wiki_tab: WikiTab,
    pub knowledge_graph: crate::views::knowledge_graph::KnowledgeGraphState,
    pub noema_kind_filter: Option<NoemaMemoryKind>,
    pub noema_new_kind: NoemaMemoryKind,
    pub noema_new_scope: NoemaScope,
    pub noema_new_sensitivity: NoemaSensitivity,
    pub noema_selected_page: Option<String>,
    pub noema_show_index_md: bool,
    pub noema_editing_candidate_id: Option<String>,
    pub noema_last_recall: Option<NoemaMemoryPack>,
    pub noema_status_banner: Option<(bool, String)>,

    pub titlebar_inset: f32,
    pub main_scroll_y: f32,
    pub sidebar_scroll_y: f32,

    pub theme_mode: ThemeMode,
    pub density_override: Option<Density>,
    pub safe_area: SafeAreaInsets,
    pub sidebar_collapsed: bool,
    pub pinned_open: bool,
    pub docs_tree_open: bool,
    pub folder_expanded: bool,
    pub ai_drawer_open: bool,
    pub share_drawer_open: bool,
    pub share_link_role: String,
    pub mobile_drawer_open: bool,
    pub mobile_more_sheet_open: bool,
    pub search_open: bool,
    pub create_dialog_open: bool,
    pub create_kind: String,
    pub template_dialog_open: bool,
    pub workspace_ai_open: bool,
    pub account_menu_open: bool,
    pub rename_doc_id: Option<u64>,
    pub wiki_create_open: bool,
    pub doc_comments_open: bool,
    pub(crate) editor_menu: Option<EditorMenu>,
    pub(crate) editor_menu_scroll_y: f32,
    pub doc_locked: bool,
    pub doc_mode: DocEditMode,
    pub doc_blocks: Vec<DocBlock>,
    pub next_block_id: u64,
    pub active_block_id: Option<u64>,
    pub doc_title_focus: FocusHandle,
    pub doc_title_caret: usize,
    pub slash_menu_block_id: Option<u64>,
    pub slash_menu_index: usize,
    pub(crate) slash_menu_scroll_y: Option<f32>,
    pub block_menu_id: Option<u64>,
    pub doc_cover_idx: Option<usize>,
    pub doc_outline_open: bool,
    pub base_mode: BaseViewMode,
    pub drive_filter: DriveFilter,

    pub server_connected: bool,
    pub server_url: String,
    pub remote_peers: Vec<RemotePeer>,
    pub live_sync_status: String,
    pub remote_presenter_slide: Option<(usize, String)>,
    pub share_link_url: Option<String>,
    collab_markdown_shadow: String,
    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    sync_handle: Option<openlark_core::sync_client::OpenLarkSyncHandle>,
    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    on_sync_wake: Option<openlark_core::sync_client::WakeCallback>,
    #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
    wasm_http: Option<openlark_core::wasm_client::WasmHttpBridge>,

    pub focus_handle: FocusHandle,
    pub search_input: Entity<InputState>,
    pub formula_input: Entity<InputState>,
    pub ai_input: Entity<InputState>,
    pub new_title_input: Entity<InputState>,
    pub server_url_input: Entity<InputState>,
    pub invite_email_input: Entity<InputState>,
    pub rename_input: Entity<InputState>,
    pub wiki_name_input: Entity<InputState>,
    pub kg_search_input: Entity<InputState>,
    pub wiki_desc_input: Entity<InputState>,
    pub drive_filter_input: Entity<InputState>,
    pub doc_title_input: Entity<InputState>,
    pub doc_comment_input: Entity<InputState>,
    pub base_new_title_input: Entity<InputState>,
    pub new_workspace_input: Entity<InputState>,
    pub noema_memory_input: Entity<InputState>,
    pub noema_tags_input: Entity<InputState>,
    pub noema_recall_input: Entity<InputState>,
    pub noema_edit_input: Entity<InputState>,
    pub doc_editor: Entity<TextAreaState>,
    pub drive_tree: Entity<VirtualTreeState>,
    pub board_canvas: Entity<CanvasSurfaceState>,
    pub slides_canvas: Entity<CanvasSurfaceState>,
    pub toasts: Entity<ToastStackState>,
    pub doc_extras: crate::views::doc_extras::DocExtrasState,
    pub sheet_extras: crate::views::sheet_extras::SheetExtrasState,
    pub base_extras: crate::views::base_views::BaseExtrasState,
    pub slides_extras: crate::views::slides_extras::SlidesExtrasState,
    pub wb_extras: crate::views::wb_extras::WhiteboardExtrasState,
    pub admin_extras: crate::views::overlays::AdminAndI18nState,
    pub openpencil: crate::views::openpencil_studio::OpenPencilState,
}

impl OpenLarkAppView {
    /// Allocate and initialize `OpenLarkAppView` inside a `jian-ui` `App`.
    pub fn spawn(app: &mut App, server_url: Option<String>) -> Entity<Self> {
        #[allow(unused_mut)]
        let mut snapshot = default_snapshot();
        #[allow(unused_mut)]
        let mut connected = false;
        let resolved_url = server_url
            .clone()
            .unwrap_or_else(|| "http://127.0.0.1:8080".to_string());

        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if let Some(url) = &server_url {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(url) {
                if let Ok(remote) = client.snapshot() {
                    snapshot = remote;
                    connected = true;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        let initial_wasm_http = server_url.as_deref().and_then(|url| {
            let bridge = openlark_core::wasm_client::WasmHttpBridge::new(url).ok()?;
            bridge.request_bootstrap();
            Some(bridge)
        });

        let initial_doc_title = snapshot
            .docs
            .iter()
            .find(|d| d.id == 10)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "未命名文档".to_string());
        let initial_doc_content = snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == 10);
        let initial_doc_md = initial_doc_content
            .map(|c| c.markdown.clone())
            .unwrap_or_default();
        let initial_doc_callout = initial_doc_content.and_then(|c| c.callout.clone());
        let mut next_block_id = 1u64;
        let doc_blocks = parse_doc_to_blocks(
            &initial_doc_md,
            initial_doc_callout.as_deref(),
            &mut next_block_id,
        );
        let initial_title_caret = initial_doc_title.len();
        let initial_formula = snapshot
            .sheets
            .first()
            .and_then(|w| w.sheets.first())
            .and_then(|ws| ws.get_cell(1, 3))
            .map(|c| c.raw.clone())
            .unwrap_or_else(|| "=B2*C2".to_string());
        let first_wiki_id = snapshot.wiki_spaces.first().map(|s| s.id);
        let tree_roots = build_drive_tree_nodes(&snapshot.docs);

        let search_input =
            app.new_entity(|_| InputState::new("").with_placeholder("搜索标题和正文…"));
        let formula_input = app
            .new_entity(|_| InputState::new(initial_formula).with_placeholder("输入值或公式，如 =B2*C2"));
        let ai_input = app.new_entity(|_| {
            InputState::new("").with_placeholder("向知识库 AI 提问（如：分析 Q4 营收表）…")
        });
        let new_title_input =
            app.new_entity(|_| InputState::new("").with_placeholder("输入新文档/表格/看板标题…"));
        let server_url_input = app.new_entity(|_| {
            InputState::new(resolved_url.clone()).with_placeholder("http://127.0.0.1:8080")
        });
        let invite_email_input =
            app.new_entity(|_| InputState::new("").with_placeholder("输入邮箱邀请协作者"));
        let rename_input = app.new_entity(|_| InputState::new("").with_placeholder("输入新名称…"));
        let kg_search_input = app.new_entity(|_| {
            InputState::new("").with_placeholder(crate::i18n::t(Default::default(), "kg.search"))
        });
        let wiki_name_input =
            app.new_entity(|_| InputState::new("").with_placeholder("输入知识库名称…"));
        let wiki_desc_input =
            app.new_entity(|_| InputState::new("").with_placeholder("知识库简介（可选）…"));
        let drive_filter_input =
            app.new_entity(|_| InputState::new("").with_placeholder("过滤当前目录文件名…"));
        let doc_title_input =
            app.new_entity(|_| InputState::new(initial_doc_title).with_placeholder("输入文档标题…"));
        let doc_comment_input =
            app.new_entity(|_| InputState::new("").with_placeholder("添加评论并按 Enter 提交…"));
        let base_new_title_input =
            app.new_entity(|_| InputState::new("").with_placeholder("输入新需求/任务标题…"));
        let new_workspace_input =
            app.new_entity(|_| InputState::new("").with_placeholder("输入新工作空间名称…"));
        let noema_memory_input = app.new_entity(|_| {
            InputState::new("")
                .with_placeholder("记录一条团队决策、规范约束或架构事实（支持 #标签，自动拦截密钥）…")
        });
        let noema_tags_input =
            app.new_entity(|_| InputState::new("").with_placeholder("标签（逗号分隔，如 CRDT, 同步）"));
        let noema_recall_input = app.new_entity(|_| {
            InputState::new("").with_placeholder("输入语义或关键词进行 3 路 RRF 召回测试…")
        });
        let noema_edit_input =
            app.new_entity(|_| InputState::new("").with_placeholder("编辑待审核记忆内容…"));
        let doc_editor =
            app.new_entity(|_| TextAreaState::new(initial_doc_md.clone()).with_wrap_columns(64));
        let drive_tree = app.new_entity(|_| {
            let mut st = VirtualTreeState::new(tree_roots, 32.0);
            st.expand("folder-1");
            st
        });
        let board_canvas = app.new_entity(|_| CanvasSurfaceState::new(Density::Default));
        let slides_canvas = app.new_entity(|_| CanvasSurfaceState::new(Density::Default));
        let toasts = app.new_entity(|_| ToastStackState::new());
        let openpencil = crate::views::openpencil_studio::OpenPencilState::new(app);
        let initial_sync_status = if connected {
            "同步中...".to_string()
        } else {
            #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
            if initial_wasm_http.is_some() {
                "连接中...".to_string()
            } else {
                "离线模式".to_string()
            }
            #[cfg(not(all(target_arch = "wasm32", feature = "wasm-http")))]
            {
                "离线模式".to_string()
            }
        };

        app.new_entity(|cx| {
            let mut view = Self {
                snapshot,
                active_module: NavModule::Home,
                active_workspace_id: 1,
                home_tab: HomeTab::Recent,
                home_view_kind: HomeViewKind::List,
                home_kind_filter: "all".to_string(),
                home_new_menu_open: false,
                home_pins_collapsed: false,
                selected_doc_ids: Vec::new(),
                active_doc_id: 10,
                active_sheet_doc_id: 20,
                active_sheet_tab_idx: 0,
                selected_cell: (1, 3),
                sheet_grid_focus: FocusHandle::new(),
                sheet_editing_cell: None,
                sheet_edit_buf: String::new(),
                sheet_edit_caret: 0,
                sheet_cell_bold: HashSet::new(),
                sheet_cell_italic: HashSet::new(),
                sheet_cell_num_fmt: HashMap::new(),
                sheet_cell_align: HashMap::new(),
                sheet_undo_stack: Vec::new(),
                sheet_redo_stack: Vec::new(),
                active_base_doc_id: 30,
                selected_base_row: 0,
                base_edit_cell: None,
                base_edit_buf: String::new(),
                base_edit_caret: 0,
                base_edit_focus: FocusHandle::new(),
                base_status_filter: None,
                base_sort_mode: 0,
                active_slides_doc_id: 40,
                active_slide_idx: 0,
                presenter_mode: false,
                slide_edit_target: None,
                slide_edit_caret: 0,
                slide_edit_focus: FocusHandle::new(),
                selected_slide_elem_id: None,
                slide_elem_drag: None,
                slide_shape_picker_open: false,
                slide_shape_picker_group: 0,
                slide_layout_modes: HashMap::new(),
                slide_notes: HashMap::new(),
                slide_transitions: HashMap::new(),
                active_board_doc_id: 50,
                show_board_mermaid: false,
                board_mode_mindmap: false,
                board_active_tool: "select".to_string(),
                selected_board_node_id: None,
                board_connect_from_id: None,
                board_dragging_node: None,
                board_resizing_node: None,
                board_hovered_handle: None,
                board_hovered_node: None,
                board_edit_focus: FocusHandle::new(),
                board_edit_caret: 0,
                doc_undo_stack: Vec::new(),
                doc_redo_stack: Vec::new(),
                base_undo_stack: Vec::new(),
                base_redo_stack: Vec::new(),
                slides_undo_stack: Vec::new(),
                slides_redo_stack: Vec::new(),
                board_undo_stack: Vec::new(),
                board_redo_stack: Vec::new(),
                active_drive_folder_id: None,
                drive_shared_scope: false,
                drive_grid_mode: false,
                active_wiki_space_id: first_wiki_id,
                wiki_tab: WikiTab::Spaces,
                knowledge_graph: Default::default(),
                noema_kind_filter: None,
                noema_new_kind: NoemaMemoryKind::Decision,
                noema_new_scope: NoemaScope::Project,
                noema_new_sensitivity: NoemaSensitivity::Internal,
                noema_selected_page: None,
                noema_show_index_md: false,
                noema_editing_candidate_id: None,
                noema_last_recall: None,
                noema_status_banner: None,
                titlebar_inset: 0.0,
                main_scroll_y: 0.0,
                sidebar_scroll_y: 0.0,
                theme_mode: ThemeMode::Light,
                density_override: None,
                safe_area: SafeAreaInsets::default(),
                sidebar_collapsed: false,
                pinned_open: true,
                docs_tree_open: true,
                folder_expanded: true,
                ai_drawer_open: false,
                share_drawer_open: false,
                share_link_role: "可阅读".to_string(),
                mobile_drawer_open: false,
                mobile_more_sheet_open: false,
                search_open: false,
                create_dialog_open: false,
                create_kind: "doc".to_string(),
                template_dialog_open: false,
                workspace_ai_open: false,
                account_menu_open: false,
                rename_doc_id: None,
                wiki_create_open: false,
                doc_comments_open: false,
                editor_menu: None,
                editor_menu_scroll_y: 0.0,
                doc_locked: false,
                doc_mode: DocEditMode::Edit,
                doc_blocks,
                next_block_id,
                active_block_id: None,
                doc_title_focus: FocusHandle::new(),
                doc_title_caret: initial_title_caret,
                slash_menu_block_id: None,
                slash_menu_index: 0,
                slash_menu_scroll_y: None,
                block_menu_id: None,
                doc_cover_idx: None,
                doc_outline_open: false,
                base_mode: BaseViewMode::Grid,
                drive_filter: DriveFilter::All,
                server_connected: connected,
                server_url: resolved_url,
                remote_peers: Vec::new(),
                live_sync_status: initial_sync_status,
                remote_presenter_slide: None,
                share_link_url: None,
                collab_markdown_shadow: initial_doc_md,
                #[cfg(any(
                    all(not(target_arch = "wasm32"), feature = "native-http"),
                    all(target_arch = "wasm32", feature = "wasm-http")
                ))]
                sync_handle: None,
                #[cfg(any(
                    all(not(target_arch = "wasm32"), feature = "native-http"),
                    all(target_arch = "wasm32", feature = "wasm-http")
                ))]
                on_sync_wake: None,
                #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
                wasm_http: initial_wasm_http,
                focus_handle: cx.focus_handle(),
                search_input,
                formula_input,
                ai_input,
                new_title_input,
                server_url_input,
                invite_email_input,
                rename_input,
                wiki_name_input,
                kg_search_input,
                wiki_desc_input,
                drive_filter_input,
                doc_title_input,
                doc_comment_input,
                base_new_title_input,
                new_workspace_input,
                noema_memory_input,
                noema_tags_input,
                noema_recall_input,
                noema_edit_input,
                doc_editor,
                drive_tree,
                board_canvas,
                slides_canvas,
                toasts,
                doc_extras: Default::default(),
                sheet_extras: Default::default(),
                base_extras: Default::default(),
                slides_extras: Default::default(),
                wb_extras: Default::default(),
                admin_extras: Default::default(),
                openpencil,
            };
            if view.server_connected {
                view.start_or_switch_sync();
            }
            view
        })
    }

    pub fn default_keybindings() -> Vec<KeyBinding> {
        vec![
            KeyBinding::new("cmd-j", OpenSearch, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-j", OpenSearch, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-k", OpenSearch, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-k", OpenSearch, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-s", SaveDoc, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-s", SaveDoc, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-z", Undo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-z", Undo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-shift-z", Redo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-shift-z", Redo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-y", Redo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-y", Redo, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("escape", DismissOverlays, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-t", ToggleTheme, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("ctrl-t", ToggleTheme, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-1", SwitchHome, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-2", SwitchDrive, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-3", SwitchWiki, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-4", SwitchAi, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-5", SwitchRecent, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-6", SwitchFavorites, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-7", SwitchOrg, Some("OpenLarkRoot")).unwrap(),
            KeyBinding::new("cmd-8", SwitchTrash, Some("OpenLarkRoot")).unwrap(),
        ]
    }

    pub fn layout_profile(&self, window: &Window) -> LayoutProfile {
        let (vw, vh) = window.viewport_size();
        compute_layout_profile(vw, vh, self.safe_area, self.density_override)
    }

    pub fn theme(&self, profile: LayoutProfile) -> OpenLarkTheme {
        OpenLarkTheme::resolve(self.theme_mode, profile.density)
    }

    pub fn active_workspace_name(&self) -> &str {
        self.snapshot
            .workspaces
            .iter()
            .find(|w| w.id == self.active_workspace_id)
            .or_else(|| self.snapshot.workspaces.first())
            .map(|w| w.name.as_str())
            .unwrap_or("Kay 的空间")
    }

    pub fn active_doc_meta(&self) -> Option<&DocMeta> {
        let id = match self.active_module {
            NavModule::Doc => self.active_doc_id,
            NavModule::Sheet => self.active_sheet_doc_id,
            NavModule::Base => self.active_base_doc_id,
            NavModule::Slides => self.active_slides_doc_id,
            NavModule::Whiteboard => self.active_board_doc_id,
            _ => return None,
        };
        self.snapshot.docs.iter().find(|d| d.id == id)
    }

    pub fn current_breadcrumb(&self) -> String {
        match self.active_module {
            NavModule::Doc => {
                if let Some(d) = self.snapshot.docs.iter().find(|d| d.id == self.active_doc_id) {
                    if d.location.is_empty() || d.location == self.active_workspace_name() {
                        d.title.clone()
                    } else {
                        format!("{} / {}", d.location, d.title)
                    }
                } else {
                    "云文档".to_string()
                }
            }
            NavModule::Sheet => self
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == self.active_sheet_doc_id)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "电子表格".to_string()),
            NavModule::Base => self
                .snapshot
                .bases
                .iter()
                .find(|b| b.doc_id == self.active_base_doc_id)
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "多维表格".to_string()),
            NavModule::Slides => self
                .snapshot
                .slides
                .iter()
                .find(|s| s.doc_id == self.active_slides_doc_id)
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "幻灯片".to_string()),
            NavModule::Whiteboard => self
                .snapshot
                .boards
                .iter()
                .find(|b| b.doc_id == self.active_board_doc_id)
                .map(|b| b.title.clone())
                .unwrap_or_else(|| "画板".to_string()),
            other => other.label().to_string(),
        }
    }

    pub fn scroll_main(&mut self, dy: f32) {
        self.main_scroll_y = (self.main_scroll_y - dy).clamp(0.0, 2400.0);
    }

    pub fn scroll_main_clamped(&mut self, dy: f32, max_scroll: f32) {
        self.main_scroll_y = (self.main_scroll_y - dy).clamp(0.0, max_scroll.max(0.0));
    }

    pub fn scroll_sidebar(&mut self, dy: f32) {
        self.sidebar_scroll_y = (self.sidebar_scroll_y - dy).clamp(0.0, 1400.0);
    }

    pub fn scroll_sidebar_clamped(&mut self, dy: f32, max_scroll: f32) {
        self.sidebar_scroll_y = (self.sidebar_scroll_y - dy).clamp(0.0, max_scroll.max(0.0));
    }

    pub fn dismiss_overlays(&mut self) {
        self.cancel_design_drag();
        if self.admin_extras.settings.take().is_some() {
            return;
        }
        if self.editor_menu.take().is_some() {
            return;
        }
        self.home_new_menu_open = false;
        self.account_menu_open = false;
        self.search_open = false;
        self.create_dialog_open = false;
        self.template_dialog_open = false;
        self.workspace_ai_open = false;
        self.rename_doc_id = None;
        self.wiki_create_open = false;
        self.share_drawer_open = false;
        self.ai_drawer_open = false;
        self.mobile_drawer_open = false;
        self.mobile_more_sheet_open = false;
        self.slash_menu_block_id = None;
        self.block_menu_id = None;
        self.presenter_mode = false;
        self.sheet_editing_cell = None;
        self.base_edit_cell = None;
        self.slide_edit_target = None;
        self.selected_slide_elem_id = None;
        self.slide_elem_drag = None;
        self.slide_shape_picker_open = false;
        self.board_connect_from_id = None;
        self.board_dragging_node = None;
        self.board_resizing_node = None;
    }

    pub fn switch_module(&mut self, module: NavModule) {
        self.cancel_design_drag();
        self.editor_menu = None;
        self.active_module = module;
        self.main_scroll_y = 0.0;
        self.home_new_menu_open = false;
        self.account_menu_open = false;
        if module != NavModule::Slides {
            self.presenter_mode = false;
        }
        self.sheet_editing_cell = None;
        self.base_edit_cell = None;
        self.slide_edit_target = None;
        self.selected_slide_elem_id = None;
        self.slide_elem_drag = None;
        self.slide_shape_picker_open = false;
        self.board_connect_from_id = None;
        self.board_dragging_node = None;
        self.board_resizing_node = None;
        if module == NavModule::Recent {
            self.home_tab = HomeTab::Recent;
        } else if module == NavModule::Favorites {
            self.home_tab = HomeTab::Favorites;
        } else if module == NavModule::Home {
            self.home_tab = HomeTab::Recent;
        }
        self.mobile_more_sheet_open = false;
        self.mobile_drawer_open = false;
    }

    pub fn cycle_theme(&mut self) {
        self.theme_mode = match self.theme_mode {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::HighContrastLight,
            ThemeMode::HighContrastLight => ThemeMode::HighContrastDark,
            ThemeMode::HighContrastDark => ThemeMode::Light,
        };
    }

    pub fn cycle_density(&mut self) {
        self.density_override = match self.density_override {
            None => Some(Density::Compact),
            Some(Density::Compact) => Some(Density::Default),
            Some(Density::Default) => Some(Density::Touch),
            Some(Density::Touch) => None,
        };
    }

    pub fn cycle_home_kind_filter(&mut self) {
        self.home_kind_filter = match self.home_kind_filter.as_str() {
            "all" => "doc",
            "doc" => "sheet",
            "sheet" => "base",
            "base" => "board",
            "board" => "slides",
            _ => "all",
        }
        .to_string();
    }

    pub fn home_kind_filter_label(&self) -> &'static str {
        match self.home_kind_filter.as_str() {
            "doc" => "文档",
            "sheet" => "表格",
            "base" => "多维表格",
            "board" => "画板",
            "slides" => "幻灯片",
            _ => "所有类型",
        }
    }

    pub fn refresh_drive_tree(&self, cx: &mut Context<Self>) {
        let tree_roots = build_drive_tree_nodes(&self.snapshot.docs);
        let tree_handle = self.drive_tree.clone();
        cx.update_entity(&tree_handle, |st, tcx| {
            *st = VirtualTreeState::new(tree_roots, 32.0);
            st.expand("folder-1");
            tcx.notify();
        });
    }

    pub fn open_doc(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        self.cancel_design_drag();
        if self.openpencil.embed_sync_pending {
            // Don't drop an interrupted design drag when leaving the doc.
            self.sync_doc_blocks_to_snapshot(cx);
        }
        self.editor_menu = None;
        let Some((kind, title)) = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id && !d.trashed)
            .map(|d| (d.kind.clone(), d.title.clone()))
        else {
            return;
        };
        if kind == "folder" {
            self.active_drive_folder_id = Some(doc_id);
            self.active_module = NavModule::Drive;
            self.main_scroll_y = 0.0;
            return;
        }
        match kind.as_str() {
            "doc" => {
                self.active_doc_id = doc_id;
                let md = self
                    .snapshot
                    .doc_contents
                    .iter()
                    .find(|c| c.doc_id == doc_id)
                    .map(|c| c.markdown.clone())
                    .unwrap_or_default();
                let ed_handle = self.doc_editor.clone();
                cx.update_entity(&ed_handle, |ed, ecx| {
                    *ed = TextAreaState::new(md).with_wrap_columns(64);
                    ecx.notify();
                });
                let title_len = title.len();
                let title_handle = self.doc_title_input.clone();
                cx.update_entity(&title_handle, |inp, icx| {
                    inp.set_value(title);
                    icx.notify();
                });
                self.doc_title_caret = title_len;
                self.load_active_doc_blocks();
                self.active_module = NavModule::Doc;
            }
            "sheet" => {
                self.active_sheet_doc_id = doc_id;
                self.active_sheet_tab_idx = 0;
                self.active_module = NavModule::Sheet;
            }
            "base" => {
                self.active_base_doc_id = doc_id;
                self.active_module = NavModule::Base;
            }
            "slides" => {
                self.active_slides_doc_id = doc_id;
                self.active_slide_idx = 0;
                self.active_module = NavModule::Slides;
            }
            "board" => {
                self.active_board_doc_id = doc_id;
                self.active_module = NavModule::Whiteboard;
            }
            _ => {}
        }
        self.main_scroll_y = 0.0;
        self.search_open = false;
        self.workspace_ai_open = false;
        self.home_new_menu_open = false;
        self.account_menu_open = false;
        self.mobile_drawer_open = false;
        if self.server_connected {
            self.start_or_switch_sync();
        }
    }

    pub fn save_active_doc(&mut self, cx: &mut Context<Self>) {
        if self.doc_locked {
            self.push_toast("文档已锁定，请先解锁再保存", ToastKind::Info, cx);
            return;
        }
        self.sync_doc_blocks_to_snapshot(cx);
        let md = self
            .snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == self.active_doc_id)
            .map(|c| c.markdown.clone())
            .unwrap_or_default();
        let doc_id = self.active_doc_id;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if self.sync_handle.is_some() {
                if let Some(handle) = &self.sync_handle {
                    let _ = handle.send_doc_markdown(doc_id, &md);
                }
                self.live_sync_status = "已同步".to_string();
                return;
            }
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(updated) = client.save_doc_content(doc_id, &md) {
                    if let Some(c) = self.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == doc_id) {
                        *c = updated;
                    }
                    self.live_sync_status = "已同步".to_string();
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(handle) = &self.sync_handle {
                let _ = handle.send_doc_markdown(doc_id, &md);
            }
            if let Some(bridge) = &self.wasm_http {
                bridge.save_doc_content(doc_id, md.clone());
            }
            self.live_sync_status = "同步中...".to_string();
        }
        if let Some(c) = self.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == doc_id) {
            c.markdown = md;
            c.revision += 1;
        }
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.updated_at = "刚刚".to_string();
        }
    }

    fn capture_doc_snapshot(&self) -> (String, Vec<DocBlockSnapshot>) {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_default();
        let blocks = self
            .doc_blocks
            .iter()
            .map(|b| DocBlockSnapshot {
                kind: b.kind,
                checked: b.checked,
                callout_tone: b.callout_tone,
                code_lang: b.code_lang.clone(),
                text: b.text.clone(),
            })
            .collect();
        (title, blocks)
    }

    fn apply_doc_snapshot(
        &mut self,
        snap: (String, Vec<DocBlockSnapshot>),
        cx: &mut Context<Self>,
    ) {
        let (title, blocks) = snap;
        let doc_id = self.active_doc_id;
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.title = title.clone();
            d.updated_at = "刚刚".to_string();
        }
        self.doc_title_caret = title.len();
        let title_inp = self.doc_title_input.clone();
        cx.update_entity(&title_inp, |inp, icx| {
            inp.set_value(title);
            icx.notify();
        });
        self.doc_blocks = blocks
            .into_iter()
            .map(|s| {
                let id = self.next_block_id.max(1);
                self.next_block_id = id + 1;
                let mut b = DocBlock::new(id, s.kind, s.text);
                b.checked = s.checked;
                b.callout_tone = s.callout_tone;
                b.code_lang = s.code_lang;
                b
            })
            .collect();
        if self.doc_blocks.is_empty() {
            let id = self.next_block_id.max(1);
            self.next_block_id = id + 1;
            self.doc_blocks.push(DocBlock::new(id, BlockKind::Paragraph, ""));
        }
        self.active_block_id = self.doc_blocks.first().map(|b| b.id);
        self.slash_menu_block_id = None;
        self.block_menu_id = None;
        self.sync_doc_blocks_to_snapshot(cx);
        self.refresh_drive_tree(cx);
    }

    pub fn push_doc_undo(&mut self) {
        let snap = self.capture_doc_snapshot();
        push_capped(&mut self.doc_undo_stack, snap);
        self.doc_redo_stack.clear();
    }

    pub fn doc_undo(&mut self, cx: &mut Context<Self>) {
        let Some(prev) = self.doc_undo_stack.pop() else {
            return;
        };
        let cur = self.capture_doc_snapshot();
        push_capped(&mut self.doc_redo_stack, cur);
        self.apply_doc_snapshot(prev, cx);
    }

    pub fn doc_redo(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.doc_redo_stack.pop() else {
            return;
        };
        let cur = self.capture_doc_snapshot();
        push_capped(&mut self.doc_undo_stack, cur);
        self.apply_doc_snapshot(next, cx);
    }

    fn capture_base_records(&self) -> Option<Vec<BaseRecord>> {
        self.snapshot
            .bases
            .iter()
            .find(|b| b.doc_id == self.active_base_doc_id)
            .map(|t| t.records.clone())
    }

    pub fn push_base_undo(&mut self) {
        if let Some(records) = self.capture_base_records() {
            if self.base_undo_stack.last() != Some(&records) {
                push_capped(&mut self.base_undo_stack, records);
                self.base_redo_stack.clear();
            }
        }
    }

    pub fn base_undo(&mut self) {
        let Some(prev) = self.base_undo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_base_records() {
            push_capped(&mut self.base_redo_stack, cur);
        }
        let doc_id = self.active_base_doc_id;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            table.records = prev;
            table.revision += 1;
        }
        self.base_edit_cell = None;
    }

    pub fn base_redo(&mut self) {
        let Some(next) = self.base_redo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_base_records() {
            push_capped(&mut self.base_undo_stack, cur);
        }
        let doc_id = self.active_base_doc_id;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            table.records = next;
            table.revision += 1;
        }
        self.base_edit_cell = None;
    }

    fn capture_slides_snapshot(&self) -> Option<SlidesUndoEntry> {
        self.snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == self.active_slides_doc_id)
            .map(|d| {
                (
                    d.pages.clone(),
                    self.active_slide_idx,
                    self.slide_notes.clone(),
                    self.slide_layout_modes.clone(),
                )
            })
    }

    pub fn push_slides_undo(&mut self) {
        if let Some(snap) = self.capture_slides_snapshot() {
            push_capped(&mut self.slides_undo_stack, snap);
            self.slides_redo_stack.clear();
        }
    }

    pub fn slides_undo(&mut self) {
        let Some((pages, active_idx, notes, layouts)) = self.slides_undo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_slides_snapshot() {
            push_capped(&mut self.slides_redo_stack, cur);
        }
        let doc_id = self.active_slides_doc_id;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            deck.pages = pages;
            deck.revision += 1;
            self.active_slide_idx = active_idx.min(deck.pages.len().saturating_sub(1));
        }
        self.slide_notes = notes;
        self.slide_layout_modes = layouts;
        self.slide_edit_target = None;
    }

    pub fn slides_redo(&mut self) {
        let Some((pages, active_idx, notes, layouts)) = self.slides_redo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_slides_snapshot() {
            push_capped(&mut self.slides_undo_stack, cur);
        }
        let doc_id = self.active_slides_doc_id;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            deck.pages = pages;
            deck.revision += 1;
            self.active_slide_idx = active_idx.min(deck.pages.len().saturating_sub(1));
        }
        self.slide_notes = notes;
        self.slide_layout_modes = layouts;
        self.slide_edit_target = None;
    }

    fn capture_board_snapshot(&self) -> Option<(Vec<BoardNode>, Vec<BoardEdge>)> {
        self.snapshot
            .boards
            .iter()
            .find(|b| b.doc_id == self.active_board_doc_id)
            .map(|b| (b.nodes.clone(), b.edges.clone()))
    }

    pub fn push_board_undo(&mut self) {
        if let Some(snap) = self.capture_board_snapshot() {
            push_capped(&mut self.board_undo_stack, snap);
            self.board_redo_stack.clear();
        }
    }

    pub fn board_undo(&mut self) {
        let Some((nodes, edges)) = self.board_undo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_board_snapshot() {
            push_capped(&mut self.board_redo_stack, cur);
        }
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            board.nodes = nodes;
            board.edges = edges;
            board.revision += 1;
        }
        if let Some(ref sel) = self.selected_board_node_id {
            let still_exists = self
                .snapshot
                .boards
                .iter()
                .find(|b| b.doc_id == doc_id)
                .map(|b| b.nodes.iter().any(|n| &n.id == sel))
                .unwrap_or(false);
            if !still_exists {
                self.selected_board_node_id = None;
                self.board_edit_caret = 0;
            }
        }
        self.board_dragging_node = None;
        self.board_resizing_node = None;
    }

    pub fn board_redo(&mut self) {
        let Some((nodes, edges)) = self.board_redo_stack.pop() else {
            return;
        };
        if let Some(cur) = self.capture_board_snapshot() {
            push_capped(&mut self.board_undo_stack, cur);
        }
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            board.nodes = nodes;
            board.edges = edges;
            board.revision += 1;
        }
        self.board_dragging_node = None;
        self.board_resizing_node = None;
    }

    pub fn undo_active_module(&mut self, cx: &mut Context<Self>) {
        match self.active_module {
            NavModule::Design => {
                self.studio_undo(cx);
            }
            NavModule::Doc => self.doc_undo(cx),
            NavModule::Sheet => self.sheet_undo(cx),
            NavModule::Base => self.base_undo(),
            NavModule::Slides => self.slides_undo(),
            NavModule::Whiteboard => self.board_undo(),
            _ => {}
        }
    }

    pub fn redo_active_module(&mut self, cx: &mut Context<Self>) {
        match self.active_module {
            NavModule::Design => {
                self.studio_redo(cx);
            }
            NavModule::Doc => self.doc_redo(cx),
            NavModule::Sheet => self.sheet_redo(cx),
            NavModule::Base => self.base_redo(),
            NavModule::Slides => self.slides_redo(),
            NavModule::Whiteboard => self.board_redo(),
            _ => {}
        }
    }

    pub fn can_undo_active(&self) -> bool {
        match self.active_module {
            NavModule::Design => !self.openpencil.undo_stack.is_empty(),
            NavModule::Doc => !self.doc_undo_stack.is_empty(),
            NavModule::Sheet => !self.sheet_undo_stack.is_empty(),
            NavModule::Base => !self.base_undo_stack.is_empty(),
            NavModule::Slides => !self.slides_undo_stack.is_empty(),
            NavModule::Whiteboard => !self.board_undo_stack.is_empty(),
            _ => false,
        }
    }

    pub fn can_redo_active(&self) -> bool {
        match self.active_module {
            NavModule::Design => !self.openpencil.redo_stack.is_empty(),
            NavModule::Doc => !self.doc_redo_stack.is_empty(),
            NavModule::Sheet => !self.sheet_redo_stack.is_empty(),
            NavModule::Base => !self.base_redo_stack.is_empty(),
            NavModule::Slides => !self.slides_redo_stack.is_empty(),
            NavModule::Whiteboard => !self.board_redo_stack.is_empty(),
            _ => false,
        }
    }

    pub fn load_active_doc_blocks(&mut self) {
        let doc_id = self.active_doc_id;
        let content = self
            .snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == doc_id);
        let md = content.map(|c| c.markdown.clone()).unwrap_or_default();
        let callout = content.and_then(|c| c.callout.clone());
        self.collab_markdown_shadow = md.clone();
        self.doc_blocks = parse_doc_to_blocks(&md, callout.as_deref(), &mut self.next_block_id);
        self.active_block_id = None;
        self.slash_menu_block_id = None;
        self.slash_menu_index = 0;
        self.block_menu_id = None;
    }

    pub fn sync_doc_blocks_to_snapshot(&mut self, cx: &mut Context<Self>) {
        self.openpencil.embed_sync_pending = false;
        let md = serialize_blocks_to_markdown(&self.doc_blocks);
        let doc_id = self.active_doc_id;
        self.collab_markdown_shadow = md.clone();
        if let Some(c) = self
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            c.markdown = md.clone();
            c.callout = None;
        }
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.updated_at = "刚刚".to_string();
        }
        #[cfg(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        ))]
        if let Some(handle) = &self.sync_handle {
            let _ = handle.send_doc_markdown(doc_id, &md);
            let _ = handle.send_doc_awareness(doc_id, self.local_awareness_json());
        }
        let ed_handle = self.doc_editor.clone();
        cx.update_entity(&ed_handle, |ed, ecx| {
            *ed = TextAreaState::new(md).with_wrap_columns(64);
            ecx.notify();
        });
    }

    pub fn focus_title(&mut self, win: &mut Window) {
        self.active_block_id = None;
        self.slash_menu_block_id = None;
        self.block_menu_id = None;
        let len = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.len())
            .unwrap_or(0);
        self.doc_title_caret = self.doc_title_caret.min(len);
        win.focus(&self.doc_title_focus);
    }

    pub fn focus_block(&mut self, block_id: u64, win: Option<&mut Window>) {
        self.active_block_id = Some(block_id);
        if self.slash_menu_block_id != Some(block_id) {
            self.slash_menu_block_id = None;
        }
        self.block_menu_id = None;
        if let Some(b) = self.doc_blocks.iter().find(|b| b.id == block_id) {
            if let Some(w) = win {
                w.focus(&b.focus_handle);
            }
        }
    }

    pub fn handle_title_key(
        &mut self,
        key: &str,
        raw_key: &str,
        mods: Modifiers,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.editor_menu.is_some() {
            if key == "escape" {
                self.editor_menu = None;
            }
            return true;
        }
        if self.doc_locked {
            return false;
        }
        if is_undo_shortcut(key, mods) {
            self.doc_undo(cx);
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.doc_redo(cx);
            return true;
        }
        let doc_id = self.active_doc_id;
        let title_len = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.title.len());
        let Some(title_len) = title_len else {
            return false;
        };
        let mut caret = self.doc_title_caret.min(title_len);
        if let Some(doc) = self.snapshot.docs.iter().find(|d| d.id == doc_id) {
            while caret > 0 && !doc.title.is_char_boundary(caret) {
                caret -= 1;
            }
        }
        match key {
            "enter" | "arrowdown" => {
                if let Some(first) = self.doc_blocks.first() {
                    let first_id = first.id;
                    let first_handle = first.focus_handle.clone();
                    self.active_block_id = Some(first_id);
                    if let Some(w) = win {
                        w.focus(&first_handle);
                    }
                }
                true
            }
            "backspace" => {
                if caret > 0 {
                    self.push_doc_undo();
                    if let Some(doc) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                        if let Some((prev, _)) = doc.title[..caret].char_indices().next_back() {
                            doc.title.replace_range(prev..caret, "");
                            caret = prev;
                            self.doc_title_caret = caret;
                            let title_copy = doc.title.clone();
                            let title_inp = self.doc_title_input.clone();
                            cx.update_entity(&title_inp, |inp, icx| {
                                inp.set_value(title_copy);
                                icx.notify();
                            });
                            self.refresh_drive_tree(cx);
                        }
                    }
                }
                true
            }
            "delete" => {
                if caret < title_len {
                    self.push_doc_undo();
                    if let Some(doc) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                        if let Some(ch) = doc.title[caret..].chars().next() {
                            doc.title.replace_range(caret..caret + ch.len_utf8(), "");
                            let title_copy = doc.title.clone();
                            let title_inp = self.doc_title_input.clone();
                            cx.update_entity(&title_inp, |inp, icx| {
                                inp.set_value(title_copy);
                                icx.notify();
                            });
                            self.refresh_drive_tree(cx);
                        }
                    }
                }
                true
            }
            "arrowleft" => {
                if caret > 0 {
                    if let Some(doc) = self.snapshot.docs.iter().find(|d| d.id == doc_id) {
                        if let Some((prev, _)) = doc.title[..caret].char_indices().next_back() {
                            self.doc_title_caret = prev;
                        }
                    }
                }
                true
            }
            "arrowright" => {
                if caret < title_len {
                    if let Some(doc) = self.snapshot.docs.iter().find(|d| d.id == doc_id) {
                        if let Some(ch) = doc.title[caret..].chars().next() {
                            self.doc_title_caret = caret + ch.len_utf8();
                        }
                    }
                }
                true
            }
            "home" => {
                self.doc_title_caret = 0;
                true
            }
            "end" => {
                self.doc_title_caret = title_len;
                true
            }
            _ if !mods.intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
                && !raw_key.is_empty()
                && !raw_key.chars().all(|c| c.is_control())
                && !matches!(key, "escape" | "tab" | "arrowup") =>
            {
                self.push_doc_undo();
                if let Some(doc) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                    doc.title.insert_str(caret, raw_key);
                    self.doc_title_caret = caret + raw_key.len();
                    doc.updated_at = "刚刚".to_string();
                    let title_copy = doc.title.clone();
                    let title_inp = self.doc_title_input.clone();
                    cx.update_entity(&title_inp, |inp, icx| {
                        inp.set_value(title_copy);
                        icx.notify();
                    });
                    self.refresh_drive_tree(cx);
                }
                true
            }
            _ => false,
        }
    }

    pub fn handle_block_key(
        &mut self,
        block_id: u64,
        key: &str,
        raw_key: &str,
        mods: Modifiers,
        mut win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.editor_menu.is_some() {
            if key == "escape" {
                self.editor_menu = None;
            }
            return true;
        }
        if self.doc_locked {
            return false;
        }
        if is_undo_shortcut(key, mods) {
            self.doc_undo(cx);
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.doc_redo(cx);
            return true;
        }
        let Some(idx) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return false;
        };

        // Slash menu keyboard navigation & pick
        if self.slash_menu_block_id == Some(block_id) {
            let query = self.doc_blocks[idx]
                .slash_query()
                .unwrap_or("")
                .to_string();
            let items = slash_menu_items(&query);
            self.slash_menu_scroll_y = None;
            match key {
                "arrowdown" => {
                    if !items.is_empty() {
                        self.slash_menu_index = (self.slash_menu_index + 1) % items.len();
                    }
                    return true;
                }
                "arrowup" => {
                    if !items.is_empty() {
                        self.slash_menu_index =
                            (self.slash_menu_index + items.len() - 1) % items.len();
                    }
                    return true;
                }
                "enter" => {
                    if let Some(item) = items.get(self.slash_menu_index).or_else(|| items.first()) {
                        self.apply_rich_slash_command(block_id, item.kind, win, cx);
                    } else {
                        self.slash_menu_block_id = None;
                    }
                    return true;
                }
                "escape" => {
                    self.slash_menu_block_id = None;
                    return true;
                }
                _ => {}
            }
        }

        // The design payload is serialized JSON. Text keystrokes belong in its
        // inspector, and Enter starts a paragraph below the embedded object.
        if self.doc_blocks[idx].kind == BlockKind::OpenPencil {
            match key {
                "enter" => {
                    self.insert_block_after(Some(block_id), BlockKind::Paragraph, win, cx);
                    return true;
                }
                "arrowup" | "arrowdown" | "escape" => {}
                _ => return false,
            }
        }

        match key {
            "escape" => {
                self.slash_menu_block_id = None;
                self.block_menu_id = None;
                return true;
            }
            "enter" => {
                self.push_doc_undo();
                let kind = self.doc_blocks[idx].kind;
                if kind == BlockKind::Code && !mods.intersects(Modifiers::SHIFT | Modifiers::META) {
                    self.doc_blocks[idx].insert_str("\n");
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
                if kind.is_list() && self.doc_blocks[idx].text.is_empty() {
                    self.doc_blocks[idx].kind = BlockKind::Paragraph;
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
                let next_kind = if kind.is_list() {
                    kind
                } else {
                    BlockKind::Paragraph
                };
                let tail = self.doc_blocks[idx].split_at_caret();
                let new_id = self.next_block_id.max(1);
                self.next_block_id = new_id + 1;
                let mut nb = DocBlock::new(new_id, next_kind, tail);
                nb.caret = 0;
                let nb_handle = nb.focus_handle.clone();
                self.doc_blocks.insert(idx + 1, nb);
                self.active_block_id = Some(new_id);
                self.slash_menu_block_id = None;
                self.block_menu_id = None;
                if let Some(w) = win.as_deref_mut() {
                    w.focus(&nb_handle);
                }
                self.sync_doc_blocks_to_snapshot(cx);
                return true;
            }
            "backspace" => {
                if self.doc_blocks[idx].caret > 0 {
                    self.push_doc_undo();
                    if mods.contains(Modifiers::META) {
                        self.doc_blocks[idx].delete_to_line_start();
                    } else if mods.contains(Modifiers::ALT) {
                        self.doc_blocks[idx].backspace_word();
                    } else {
                        self.doc_blocks[idx].backspace();
                    }
                    if self.slash_menu_block_id == Some(block_id)
                        && !self.doc_blocks[idx].text.starts_with('/')
                    {
                        self.slash_menu_block_id = None;
                    }
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
                if self.doc_blocks[idx].kind != BlockKind::Paragraph {
                    self.push_doc_undo();
                    self.doc_blocks[idx].kind = BlockKind::Paragraph;
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
                if idx > 0 {
                    if self.doc_blocks[idx - 1].kind == BlockKind::OpenPencil
                        && !self.doc_blocks[idx].text.is_empty()
                    {
                        self.focus_block(self.doc_blocks[idx - 1].id, win);
                        return true;
                    }
                    self.push_doc_undo();
                    let removed = self.doc_blocks.remove(idx);
                    let prev = &mut self.doc_blocks[idx - 1];
                    let join_caret = prev.text.len();
                    if prev.kind != BlockKind::Divider && !removed.text.is_empty() {
                        prev.text.push_str(&removed.text);
                    }
                    prev.caret = join_caret;
                    let prev_id = prev.id;
                    let prev_handle = prev.focus_handle.clone();
                    self.active_block_id = Some(prev_id);
                    self.slash_menu_block_id = None;
                    if let Some(w) = win.as_deref_mut() {
                        w.focus(&prev_handle);
                    }
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
                return true;
            }
            "delete" => {
                if self.doc_blocks[idx].caret < self.doc_blocks[idx].text.len() {
                    self.push_doc_undo();
                    self.doc_blocks[idx].delete_forward();
                    self.sync_doc_blocks_to_snapshot(cx);
                }
                return true;
            }
            "arrowleft" => {
                self.doc_blocks[idx].move_left();
                return true;
            }
            "arrowright" => {
                self.doc_blocks[idx].move_right();
                return true;
            }
            "home" => {
                self.doc_blocks[idx].move_home();
                return true;
            }
            "end" => {
                self.doc_blocks[idx].move_end();
                return true;
            }
            "arrowup" => {
                if idx > 0 {
                    let target_id = self.doc_blocks[idx - 1].id;
                    let handle = self.doc_blocks[idx - 1].focus_handle.clone();
                    self.active_block_id = Some(target_id);
                    if let Some(w) = win.as_deref_mut() {
                        w.focus(&handle);
                    }
                } else {
                    self.active_block_id = None;
                    if let Some(w) = win.as_deref_mut() {
                        w.focus(&self.doc_title_focus);
                    }
                }
                return true;
            }
            "arrowdown" => {
                if idx + 1 < self.doc_blocks.len() {
                    let target_id = self.doc_blocks[idx + 1].id;
                    let handle = self.doc_blocks[idx + 1].focus_handle.clone();
                    self.active_block_id = Some(target_id);
                    if let Some(w) = win.as_deref_mut() {
                        w.focus(&handle);
                    }
                }
                return true;
            }
            _ => {}
        }

        if !mods.intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
            && !raw_key.is_empty()
            && !raw_key.chars().all(|c| c.is_control())
            && !matches!(key, "tab")
        {
            self.push_doc_undo();
            if raw_key == " "
                && self.doc_blocks[idx].kind == BlockKind::Paragraph
                && self.doc_blocks[idx].caret == self.doc_blocks[idx].text.len()
            {
                if let Some(matched) = self.doc_blocks[idx].try_markdown_shortcut() {
                    if matched == BlockKind::Divider {
                        let new_id = self.next_block_id.max(1);
                        self.next_block_id = new_id + 1;
                        let nb = DocBlock::new(new_id, BlockKind::Paragraph, "");
                        let nb_handle = nb.focus_handle.clone();
                        self.doc_blocks.insert(idx + 1, nb);
                        self.active_block_id = Some(new_id);
                        if let Some(w) = win {
                            w.focus(&nb_handle);
                        }
                    }
                    self.slash_menu_block_id = None;
                    self.sync_doc_blocks_to_snapshot(cx);
                    return true;
                }
            }

            if self.doc_blocks[idx].kind == BlockKind::Divider {
                self.doc_blocks[idx].kind = BlockKind::Paragraph;
            }
            self.doc_blocks[idx].insert_str(raw_key);
            if self.doc_blocks[idx].kind == BlockKind::Paragraph
                && self.doc_blocks[idx].text.starts_with('/')
            {
                self.slash_menu_block_id = Some(block_id);
                self.slash_menu_scroll_y = None;
                self.slash_menu_index = 0;
            } else if self.slash_menu_block_id == Some(block_id) {
                self.slash_menu_block_id = None;
            }
            self.sync_doc_blocks_to_snapshot(cx);
            return true;
        }

        false
    }

    pub fn apply_slash_command(
        &mut self,
        block_id: u64,
        kind: BlockKind,
        mut win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(idx) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return;
        };
        self.push_doc_undo();
        let is_slash_trigger = self.doc_blocks[idx].text.starts_with('/');
        let is_empty = self.doc_blocks[idx].text.trim().is_empty();

        let target_idx = if is_slash_trigger || is_empty {
            self.doc_blocks[idx].text.clear();
            self.doc_blocks[idx].caret = 0;
            self.doc_blocks[idx].kind = kind;
            if kind == BlockKind::Code && self.doc_blocks[idx].code_lang.is_empty() {
                self.doc_blocks[idx].code_lang = "rust".to_string();
            }
            idx
        } else {
            let new_id = self.next_block_id.max(1);
            self.next_block_id = new_id + 1;
            let nb = DocBlock::new(new_id, kind, "");
            self.doc_blocks.insert(idx + 1, nb);
            idx + 1
        };

        self.slash_menu_block_id = None;
        self.slash_menu_index = 0;

        if kind == BlockKind::Divider {
            let after_id = self.next_block_id.max(1);
            self.next_block_id = after_id + 1;
            let nb = DocBlock::new(after_id, BlockKind::Paragraph, "");
            let nb_handle = nb.focus_handle.clone();
            self.doc_blocks.insert(target_idx + 1, nb);
            self.active_block_id = Some(after_id);
            if let Some(w) = win.as_deref_mut() {
                w.focus(&nb_handle);
            }
        } else {
            let target_id = self.doc_blocks[target_idx].id;
            let handle = self.doc_blocks[target_idx].focus_handle.clone();
            self.active_block_id = Some(target_id);
            if let Some(w) = win {
                w.focus(&handle);
            }
        }
        self.sync_doc_blocks_to_snapshot(cx);
    }

    pub fn convert_block_kind(
        &mut self,
        block_id: u64,
        kind: BlockKind,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if self.doc_blocks.iter().any(|b| b.id == block_id) {
            self.push_doc_undo();
        }
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            b.kind = kind;
            if kind == BlockKind::Divider {
                b.text.clear();
                b.caret = 0;
            } else if kind == BlockKind::Code && b.code_lang.is_empty() {
                b.code_lang = "rust".to_string();
            }
            let handle = b.focus_handle.clone();
            self.active_block_id = Some(block_id);
            self.block_menu_id = None;
            if let Some(w) = win {
                w.focus(&handle);
            }
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn toggle_block_todo(&mut self, block_id: u64, cx: &mut Context<Self>) {
        if self.doc_blocks.iter().any(|b| b.id == block_id) {
            self.push_doc_undo();
        }
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            b.checked = !b.checked;
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn set_callout_tone(&mut self, block_id: u64, tone: CalloutTone, cx: &mut Context<Self>) {
        if self.doc_blocks.iter().any(|b| b.id == block_id) {
            self.push_doc_undo();
        }
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            b.callout_tone = tone;
            self.sync_doc_blocks_to_snapshot(cx);
        }
    }

    pub fn insert_block_after(
        &mut self,
        after_id: Option<u64>,
        kind: BlockKind,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.push_doc_undo();
        let new_id = self.next_block_id.max(1);
        self.next_block_id = new_id + 1;
        let nb = DocBlock::new(new_id, kind, "");
        let handle = nb.focus_handle.clone();
        let insert_idx = after_id
            .and_then(|aid| self.doc_blocks.iter().position(|b| b.id == aid))
            .map(|i| i + 1)
            .unwrap_or(self.doc_blocks.len());
        self.doc_blocks.insert(insert_idx, nb);
        self.active_block_id = Some(new_id);
        self.slash_menu_block_id = None;
        self.block_menu_id = None;
        if let Some(w) = win {
            w.focus(&handle);
        }
        self.sync_doc_blocks_to_snapshot(cx);
    }

    pub fn move_block(&mut self, block_id: u64, delta: isize, cx: &mut Context<Self>) {
        let Some(idx) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return;
        };
        let target = idx as isize + delta;
        if target < 0 || (target as usize) >= self.doc_blocks.len() {
            return;
        }
        self.push_doc_undo();
        self.doc_blocks.swap(idx, target as usize);
        self.block_menu_id = None;
        self.sync_doc_blocks_to_snapshot(cx);
    }

    pub fn duplicate_block(&mut self, block_id: u64, cx: &mut Context<Self>) {
        let Some(idx) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return;
        };
        self.push_doc_undo();
        let new_id = self.next_block_id.max(1);
        self.next_block_id = new_id + 1;
        let mut copy = self.doc_blocks[idx].clone();
        copy.id = new_id;
        copy.focus_handle = FocusHandle::new();
        self.doc_blocks.insert(idx + 1, copy);
        self.active_block_id = Some(new_id);
        self.block_menu_id = None;
        self.sync_doc_blocks_to_snapshot(cx);
    }

    pub fn delete_block(&mut self, block_id: u64, cx: &mut Context<Self>) {
        let Some(idx) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return;
        };
        self.push_doc_undo();
        if self.doc_blocks.len() <= 1 {
            self.doc_blocks[0].kind = BlockKind::Paragraph;
            self.doc_blocks[0].text.clear();
            self.doc_blocks[0].caret = 0;
        } else {
            self.doc_blocks.remove(idx);
            let next_idx = idx.min(self.doc_blocks.len() - 1);
            self.active_block_id = Some(self.doc_blocks[next_idx].id);
        }
        self.block_menu_id = None;
        self.slash_menu_block_id = None;
        self.sync_doc_blocks_to_snapshot(cx);
    }

    pub fn focus_or_append_end_block(&mut self, win: Option<&mut Window>, cx: &mut Context<Self>) {
        if let Some(last) = self.doc_blocks.last() {
            if last.kind == BlockKind::Paragraph && last.text.is_empty() {
                let id = last.id;
                let handle = last.focus_handle.clone();
                self.active_block_id = Some(id);
                if let Some(w) = win {
                    w.focus(&handle);
                }
                return;
            }
        }
        let last_id = self.doc_blocks.last().map(|b| b.id);
        self.insert_block_after(last_id, BlockKind::Paragraph, win, cx);
    }

    pub fn cycle_doc_cover(&mut self) {
        self.doc_cover_idx = Some(match self.doc_cover_idx {
            None => 0,
            Some(i) => (i + 1) % 4,
        });
    }

    pub fn remove_doc_cover(&mut self) {
        self.doc_cover_idx = None;
    }

    pub fn update_active_doc_title(&mut self, new_title: &str, cx: &mut Context<Self>) {
        let clean = new_title.trim();
        if clean.is_empty() {
            return;
        }
        let id = self.active_doc_id;
        self.rename_doc(id, clean, cx);
    }

    pub fn add_doc_comment(&mut self, body: &str, cx: &mut Context<Self>) {
        let clean = body.trim();
        if clean.is_empty() {
            return;
        }
        let doc_id = self.active_doc_id;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        let mut server_comment: Option<DocComment> = None;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(cm) = client.add_comment(doc_id, clean) {
                    server_comment = Some(cm);
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.add_comment(doc_id, clean.to_string());
            }
        }
        let author = self.snapshot.user.name.clone();
        if let Some(c) = self
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
            if let Some(cm) = server_comment {
                c.comments.push(cm);
            } else {
                let next_id = c.comments.iter().map(|cm| cm.id).max().unwrap_or(0) + 1;
                c.comments.push(DocComment {
                    id: next_id,
                    author_name: author,
                    body: clean.to_string(),
                    created_at: "刚刚".to_string(),
                });
            }
            #[cfg(not(all(not(target_arch = "wasm32"), feature = "native-http")))]
            {
                let next_id = c.comments.iter().map(|cm| cm.id).max().unwrap_or(0) + 1;
                c.comments.push(DocComment {
                    id: next_id,
                    author_name: author,
                    body: clean.to_string(),
                    created_at: "刚刚".to_string(),
                });
            }
        }
        let h = self.doc_comment_input.clone();
        cx.update_entity(&h, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn toggle_star(&mut self, doc_id: u64, _cx: &mut Context<Self>) {
        let mut new_val = None;
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.starred = !d.starred;
            new_val = Some(d.starred);
        }
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Some(v) = new_val {
                if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                    if let Ok(updated) = client.star_doc(doc_id, v) {
                        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                            *d = updated;
                        }
                    }
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(v) = new_val {
                if let Some(bridge) = &self.wasm_http {
                    bridge.star_doc(doc_id, v);
                }
            }
        }
        let _ = new_val;
    }

    pub fn toggle_pin(&mut self, doc_id: u64, _cx: &mut Context<Self>) {
        let mut new_val = None;
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.pinned = !d.pinned;
            new_val = Some(d.pinned);
        }
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Some(v) = new_val {
                if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                    if let Ok(updated) = client.pin_doc(doc_id, v) {
                        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                            *d = updated;
                        }
                    }
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(v) = new_val {
                if let Some(bridge) = &self.wasm_http {
                    bridge.pin_doc(doc_id, v);
                }
            }
        }
        let _ = new_val;
    }

    pub fn toggle_select_doc(&mut self, doc_id: u64) {
        if let Some(pos) = self.selected_doc_ids.iter().position(|id| *id == doc_id) {
            self.selected_doc_ids.remove(pos);
        } else {
            self.selected_doc_ids.push(doc_id);
        }
    }

    pub fn select_all_docs(&mut self, ids: Vec<u64>) {
        self.selected_doc_ids = ids;
    }

    pub fn clear_selected_docs(&mut self) {
        self.selected_doc_ids.clear();
    }

    pub fn batch_favorite_selected(&mut self, _cx: &mut Context<Self>) {
        let ids = self.selected_doc_ids.clone();
        for id in &ids {
            if let Some(d) = self.snapshot.docs.iter_mut().find(|x| x.id == *id) {
                d.starred = true;
            }
        }
        self.selected_doc_ids.clear();
    }

    pub fn batch_pin_selected(&mut self, _cx: &mut Context<Self>) {
        let ids = self.selected_doc_ids.clone();
        for id in &ids {
            if let Some(d) = self.snapshot.docs.iter_mut().find(|x| x.id == *id) {
                d.pinned = true;
            }
        }
        self.selected_doc_ids.clear();
    }

    pub fn batch_trash_selected(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_doc_ids.clone();
        for id in &ids {
            self.trash_doc(*id, cx);
        }
        self.selected_doc_ids.clear();
    }

    pub fn open_rename_dialog(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        if let Some(title) = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.title.clone())
        {
            let h = self.rename_input.clone();
            cx.update_entity(&h, |inp, icx| {
                inp.set_value(title);
                icx.notify();
            });
            self.rename_doc_id = Some(doc_id);
        }
    }

    pub fn rename_doc(&mut self, doc_id: u64, new_title: &str, cx: &mut Context<Self>) {
        let clean = new_title.trim();
        if clean.is_empty() {
            return;
        }
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.title = clean.to_string();
            d.updated_at = "刚刚".to_string();
        }
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.patch_doc(doc_id, &serde_json::json!({ "title": clean }));
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.patch_doc(doc_id, serde_json::json!({ "title": clean }));
            }
        }
        if let Some(s) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) {
            s.title = clean.to_string();
        }
        if let Some(b) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            b.name = clean.to_string();
        }
        if let Some(sl) = self.snapshot.slides.iter_mut().find(|s| s.doc_id == doc_id) {
            sl.title = clean.to_string();
        }
        if let Some(bd) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            bd.title = clean.to_string();
        }
        if doc_id == self.active_doc_id {
            let h = self.doc_title_input.clone();
            cx.update_entity(&h, |inp, icx| {
                inp.set_value(clean.to_string());
                icx.notify();
            });
        }
        self.rename_doc_id = None;
        self.refresh_drive_tree(cx);
    }

    pub fn duplicate_doc(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(_dup) = client.duplicate_doc(doc_id) {
                    if let Ok(remote) = client.snapshot() {
                        self.snapshot = remote;
                        self.refresh_drive_tree(cx);
                        return;
                    }
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.duplicate_doc_and_refresh(doc_id);
            }
        }
        let Some(src) = self.snapshot.docs.iter().find(|d| d.id == doc_id).cloned() else {
            return;
        };
        let next_id = self.snapshot.docs.iter().map(|d| d.id).max().unwrap_or(100) + 1;
        let copy_title = format!("{} 副本", src.title);
        let mut copy_meta = src.clone();
        copy_meta.id = next_id;
        copy_meta.title = copy_title.clone();
        copy_meta.pinned = false;
        copy_meta.updated_at = "刚刚".to_string();
        copy_meta.created_at = "2026-12-01".to_string();
        self.snapshot.docs.push(copy_meta);

        match src.kind.as_str() {
            "doc" => {
                if let Some(c) = self
                    .snapshot
                    .doc_contents
                    .iter()
                    .find(|x| x.doc_id == doc_id)
                    .cloned()
                {
                    let mut nc = c;
                    nc.doc_id = next_id;
                    nc.revision = 1;
                    self.snapshot.doc_contents.push(nc);
                }
            }
            "sheet" => {
                if let Some(s) = self.snapshot.sheets.iter().find(|x| x.doc_id == doc_id).cloned() {
                    let mut ns = s;
                    ns.doc_id = next_id;
                    ns.title = copy_title.clone();
                    self.snapshot.sheets.push(ns);
                }
            }
            "base" => {
                if let Some(b) = self.snapshot.bases.iter().find(|x| x.doc_id == doc_id).cloned() {
                    let mut nb = b;
                    nb.doc_id = next_id;
                    nb.name = copy_title.clone();
                    self.snapshot.bases.push(nb);
                }
            }
            "slides" => {
                if let Some(sl) = self.snapshot.slides.iter().find(|x| x.doc_id == doc_id).cloned() {
                    let mut nsl = sl;
                    nsl.doc_id = next_id;
                    nsl.title = copy_title.clone();
                    self.snapshot.slides.push(nsl);
                }
            }
            "board" => {
                if let Some(bd) = self.snapshot.boards.iter().find(|x| x.doc_id == doc_id).cloned() {
                    let mut nbd = bd;
                    nbd.doc_id = next_id;
                    nbd.title = copy_title.clone();
                    self.snapshot.boards.push(nbd);
                }
            }
            _ => {}
        }

        self.refresh_drive_tree(cx);
    }

    pub fn trash_doc(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(updated) = client.trash_doc(doc_id) {
                    if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                        *d = updated;
                    }
                    self.refresh_drive_tree(cx);
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.trash_doc(doc_id);
            }
        }
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.trashed = true;
            d.pinned = false;
            d.deleted_at = Some("删除于 刚刚".to_string());
        }
        self.refresh_drive_tree(cx);
    }

    pub fn restore_doc(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(updated) = client.restore_doc(doc_id) {
                    if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                        *d = updated;
                    }
                    self.refresh_drive_tree(cx);
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.restore_doc(doc_id);
            }
        }
        if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
            d.trashed = false;
            d.deleted_at = None;
        }
        self.refresh_drive_tree(cx);
    }

    pub fn purge_doc(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.delete_doc(doc_id);
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.delete_doc(doc_id);
            }
        }
        self.snapshot.docs.retain(|d| d.id != doc_id);
        self.snapshot.doc_contents.retain(|c| c.doc_id != doc_id);
        self.snapshot.sheets.retain(|s| s.doc_id != doc_id);
        self.snapshot.bases.retain(|b| b.doc_id != doc_id);
        self.snapshot.slides.retain(|s| s.doc_id != doc_id);
        self.snapshot.boards.retain(|b| b.doc_id != doc_id);
        self.refresh_drive_tree(cx);
    }

    pub fn apply_sheet_formula(&mut self, raw: &str, _cx: &mut Context<Self>) {
        let (r, c) = self.selected_cell;
        let doc_id = self.active_sheet_doc_id;
        let tab_idx = self.active_sheet_tab_idx;
        let _a1 = format!("{}{}", col_index_to_letters(c), r + 1);

        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let sheet_id = self
                    .snapshot
                    .sheets
                    .iter()
                    .find(|s| s.doc_id == doc_id)
                    .and_then(|s| s.sheets.get(tab_idx))
                    .map(|w| w.id)
                    .unwrap_or(1);
                if let Ok(updated_wb) = client.patch_sheet_cells(
                    doc_id,
                    &SheetCellsPatchRequest {
                        sheet_id,
                        cells: vec![SheetCellPatch {
                            a1: _a1.clone(),
                            raw: raw.to_string(),
                        }],
                    },
                ) {
                    if let Some(wb) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) {
                        *wb = updated_wb;
                    }
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                let sheet_id = self
                    .snapshot
                    .sheets
                    .iter()
                    .find(|s| s.doc_id == doc_id)
                    .and_then(|s| s.sheets.get(tab_idx))
                    .map(|w| w.id)
                    .unwrap_or(1);
                bridge.patch_sheet_cells(
                    doc_id,
                    SheetCellsPatchRequest {
                        sheet_id,
                        cells: vec![SheetCellPatch {
                            a1: _a1.clone(),
                            raw: raw.to_string(),
                        }],
                    },
                );
            }
        }

        if let Some(wb) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) {
            if let Some(ws) = wb.sheets.get_mut(tab_idx) {
                ws.rows = ws.rows.max(r + 1);
                ws.cols = ws.cols.max(c + 1);
                ws.set_cell_raw(r, c, raw);
                recalculate_worksheet(ws);
            }
            wb.revision += 1;
        }
    }

    fn current_sheet_cell_raw(&self, tab_idx: usize, r: usize, c: usize) -> String {
        self.snapshot
            .sheets
            .iter()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
            .and_then(|wb| wb.sheets.get(tab_idx))
            .and_then(|ws| ws.get_cell(r, c))
            .map(|cell| cell.raw.clone())
            .unwrap_or_default()
    }

    fn set_formula_input_text(&self, val: String, cx: &mut Context<Self>) {
        let h = self.formula_input.clone();
        cx.update_entity(&h, |inp, icx| {
            inp.set_value(val);
            icx.notify();
        });
    }

    fn sync_formula_input_from_selected(&self, cx: &mut Context<Self>) {
        let (r, c) = self.selected_cell;
        let raw = self.current_sheet_cell_raw(self.active_sheet_tab_idx, r, c);
        self.set_formula_input_text(raw, cx);
    }

    pub fn select_sheet_cell(
        &mut self,
        r: usize,
        c: usize,
        start_editing: bool,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some((er, ec)) = self.sheet_editing_cell {
            if (er, ec) != (r, c) {
                self.commit_sheet_inline_edit(cx);
            }
        }
        self.selected_cell = (r, c);
        let raw = self.current_sheet_cell_raw(self.active_sheet_tab_idx, r, c);
        self.set_formula_input_text(raw.clone(), cx);
        if start_editing {
            self.sheet_editing_cell = Some((r, c));
            self.sheet_edit_buf = raw;
            self.sheet_edit_caret = self.sheet_edit_buf.len();
        } else if self.sheet_editing_cell != Some((r, c)) {
            self.sheet_editing_cell = None;
        }
        if let Some(w) = win {
            w.focus(&self.sheet_grid_focus);
        }
        #[cfg(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        ))]
        if let Some(handle) = &self.sync_handle {
            let doc_id = self.active_sheet_doc_id;
            let sheet_id = self
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == doc_id)
                .and_then(|s| s.sheets.get(self.active_sheet_tab_idx))
                .map(|w| w.id)
                .unwrap_or(1);
            let a1 = format!("{}{}", col_index_to_letters(c), r + 1);
            let _ = handle.send_sheet_cursor(doc_id, sheet_id, &a1, Some(self.local_peer_summary()));
        }
    }

    pub fn commit_sheet_inline_edit(&mut self, cx: &mut Context<Self>) {
        let Some((er, ec)) = self.sheet_editing_cell.take() else {
            return;
        };
        let tab_idx = self.active_sheet_tab_idx;
        let old_raw = self.current_sheet_cell_raw(tab_idx, er, ec);
        let new_val = self.sheet_edit_buf.clone();
        if old_raw != new_val {
            push_capped(&mut self.sheet_undo_stack, (tab_idx, er, ec, old_raw));
            self.sheet_redo_stack.clear();
        }
        let prev_sel = self.selected_cell;
        self.selected_cell = (er, ec);
        self.apply_sheet_formula(&new_val, cx);
        self.selected_cell = prev_sel;
        if prev_sel == (er, ec) {
            self.set_formula_input_text(new_val, cx);
        }
    }

    pub fn handle_sheet_key(
        &mut self,
        key: &str,
        raw_key: &str,
        mods: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        if is_undo_shortcut(key, mods) {
            self.sheet_undo(cx);
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.sheet_redo(cx);
            return true;
        }

        match key {
            "escape" => {
                if self.sheet_editing_cell.is_some() {
                    self.sheet_editing_cell = None;
                    self.sync_formula_input_from_selected(cx);
                    return true;
                }
                false
            }
            "enter" => {
                if self.sheet_editing_cell.is_some() {
                    self.commit_sheet_inline_edit(cx);
                    self.selected_cell.0 = (self.selected_cell.0 + 1).min(25);
                    self.sync_formula_input_from_selected(cx);
                } else {
                    let (r, c) = self.selected_cell;
                    self.select_sheet_cell(r, c, true, None, cx);
                }
                true
            }
            "tab" => {
                if self.sheet_editing_cell.is_some() {
                    self.commit_sheet_inline_edit(cx);
                }
                let (r, c) = self.selected_cell;
                let next_c = if mods.contains(Modifiers::SHIFT) {
                    if c == 0 {
                        13
                    } else {
                        c - 1
                    }
                } else {
                    (c + 1) % 14
                };
                self.selected_cell = (r, next_c);
                self.sync_formula_input_from_selected(cx);
                true
            }
            "arrowleft" => {
                if self.sheet_editing_cell.is_some() {
                    buf_move_left(&self.sheet_edit_buf, &mut self.sheet_edit_caret);
                } else {
                    self.selected_cell.1 = self.selected_cell.1.saturating_sub(1);
                    self.sync_formula_input_from_selected(cx);
                }
                true
            }
            "arrowright" => {
                if self.sheet_editing_cell.is_some() {
                    buf_move_right(&self.sheet_edit_buf, &mut self.sheet_edit_caret);
                } else {
                    self.selected_cell.1 = (self.selected_cell.1 + 1).min(13);
                    self.sync_formula_input_from_selected(cx);
                }
                true
            }
            "arrowup" => {
                if self.sheet_editing_cell.is_some() {
                    self.commit_sheet_inline_edit(cx);
                }
                self.selected_cell.0 = self.selected_cell.0.saturating_sub(1);
                self.sync_formula_input_from_selected(cx);
                true
            }
            "arrowdown" => {
                if self.sheet_editing_cell.is_some() {
                    self.commit_sheet_inline_edit(cx);
                }
                self.selected_cell.0 = (self.selected_cell.0 + 1).min(25);
                self.sync_formula_input_from_selected(cx);
                true
            }
            "backspace" => {
                if self.sheet_editing_cell.is_some() {
                    buf_backspace(&mut self.sheet_edit_buf, &mut self.sheet_edit_caret);
                    self.set_formula_input_text(self.sheet_edit_buf.clone(), cx);
                } else {
                    let (r, c) = self.selected_cell;
                    let tab_idx = self.active_sheet_tab_idx;
                    let old_raw = self.current_sheet_cell_raw(tab_idx, r, c);
                    if !old_raw.is_empty() {
                        self.sheet_undo_stack.push((tab_idx, r, c, old_raw));
                        self.sheet_redo_stack.clear();
                    }
                    self.apply_sheet_formula("", cx);
                    self.set_formula_input_text(String::new(), cx);
                }
                true
            }
            "delete" => {
                if self.sheet_editing_cell.is_some() {
                    buf_delete(&mut self.sheet_edit_buf, &mut self.sheet_edit_caret);
                    self.set_formula_input_text(self.sheet_edit_buf.clone(), cx);
                } else {
                    let (r, c) = self.selected_cell;
                    let tab_idx = self.active_sheet_tab_idx;
                    let old_raw = self.current_sheet_cell_raw(tab_idx, r, c);
                    if !old_raw.is_empty() {
                        self.sheet_undo_stack.push((tab_idx, r, c, old_raw));
                        self.sheet_redo_stack.clear();
                    }
                    self.apply_sheet_formula("", cx);
                    self.set_formula_input_text(String::new(), cx);
                }
                true
            }
            "home" if self.sheet_editing_cell.is_some() => {
                self.sheet_edit_caret = 0;
                true
            }
            "end" if self.sheet_editing_cell.is_some() => {
                self.sheet_edit_caret = self.sheet_edit_buf.len();
                true
            }
            _ if is_printable_text_key(key, raw_key, mods) => {
                if self.sheet_editing_cell.is_none() {
                    self.sheet_editing_cell = Some(self.selected_cell);
                    self.sheet_edit_buf = raw_key.to_string();
                    self.sheet_edit_caret = self.sheet_edit_buf.len();
                } else {
                    buf_insert(&mut self.sheet_edit_buf, &mut self.sheet_edit_caret, raw_key);
                }
                self.set_formula_input_text(self.sheet_edit_buf.clone(), cx);
                true
            }
            _ => false,
        }
    }

    pub fn add_worksheet_tab(&mut self, cx: &mut Context<Self>) {
        let doc_id = self.active_sheet_doc_id;
        if let Some(wb) = self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id) {
            let next_id = wb.sheets.iter().map(|w| w.id).max().unwrap_or(0) + 1;
            let num = wb.sheets.len() + 1;
            let new_name = format!("工作表 {num}");
            wb.sheets.push(Worksheet {
                id: next_id,
                title: new_name,
                rows: 26,
                cols: 14,
                cells: Vec::new(),
            });
            wb.revision += 1;
            self.active_sheet_tab_idx = wb.sheets.len().saturating_sub(1);
            self.selected_cell = (0, 0);
            self.sheet_editing_cell = None;
        }
        self.sync_formula_input_from_selected(cx);
    }

    pub fn toggle_sheet_bold(&mut self) {
        let key = (
            self.active_sheet_tab_idx,
            self.selected_cell.0,
            self.selected_cell.1,
        );
        if !self.sheet_cell_bold.remove(&key) {
            self.sheet_cell_bold.insert(key);
        }
    }

    pub fn toggle_sheet_italic(&mut self) {
        let key = (
            self.active_sheet_tab_idx,
            self.selected_cell.0,
            self.selected_cell.1,
        );
        if !self.sheet_cell_italic.remove(&key) {
            self.sheet_cell_italic.insert(key);
        }
    }

    pub fn set_sheet_num_fmt(&mut self, fmt: &str) {
        let key = (
            self.active_sheet_tab_idx,
            self.selected_cell.0,
            self.selected_cell.1,
        );
        if fmt.is_empty() || self.sheet_cell_num_fmt.get(&key).map(|s| s.as_str()) == Some(fmt) {
            self.sheet_cell_num_fmt.remove(&key);
        } else {
            self.sheet_cell_num_fmt.insert(key, fmt.to_string());
        }
    }

    pub fn cycle_sheet_align(&mut self) {
        let key = (
            self.active_sheet_tab_idx,
            self.selected_cell.0,
            self.selected_cell.1,
        );
        let next = (self.sheet_cell_align.get(&key).copied().unwrap_or(0) + 1) % 3;
        self.sheet_cell_align.insert(key, next);
    }

    pub fn sheet_undo(&mut self, cx: &mut Context<Self>) {
        let Some((tab_idx, r, c, prev_raw)) = self.sheet_undo_stack.pop() else {
            return;
        };
        let cur_raw = self.current_sheet_cell_raw(tab_idx, r, c);
        self.sheet_redo_stack.push((tab_idx, r, c, cur_raw));
        self.active_sheet_tab_idx = tab_idx;
        self.selected_cell = (r, c);
        self.sheet_editing_cell = None;
        if let Some(wb) = self
            .snapshot
            .sheets
            .iter_mut()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
        {
            if let Some(ws) = wb.sheets.get_mut(tab_idx) {
                ws.set_cell_raw(r, c, &prev_raw);
                recalculate_worksheet(ws);
            }
            wb.revision += 1;
        }
        self.set_formula_input_text(prev_raw, cx);
    }

    pub fn sheet_redo(&mut self, cx: &mut Context<Self>) {
        let Some((tab_idx, r, c, next_raw)) = self.sheet_redo_stack.pop() else {
            return;
        };
        let cur_raw = self.current_sheet_cell_raw(tab_idx, r, c);
        self.sheet_undo_stack.push((tab_idx, r, c, cur_raw));
        self.active_sheet_tab_idx = tab_idx;
        self.selected_cell = (r, c);
        self.sheet_editing_cell = None;
        if let Some(wb) = self
            .snapshot
            .sheets
            .iter_mut()
            .find(|s| s.doc_id == self.active_sheet_doc_id)
        {
            if let Some(ws) = wb.sheets.get_mut(tab_idx) {
                ws.set_cell_raw(r, c, &next_raw);
                recalculate_worksheet(ws);
            }
            wb.revision += 1;
        }
        self.set_formula_input_text(next_raw, cx);
    }

    pub fn advance_base_record_status(&mut self, record_id: u64, _cx: &mut Context<Self>) {
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        let mut next_status = None;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(rec) = table.records.iter_mut().find(|r| r.id == record_id) {
                let ns = rec.status.next();
                rec.status = ns;
                rec.done = ns == BaseStatus::Done;
                rec.progress = match ns {
                    BaseStatus::Todo => 15,
                    BaseStatus::InProgress => 60,
                    BaseStatus::Review => 90,
                    BaseStatus::Done => 100,
                };
                next_status = Some((ns, rec.progress, rec.done));
            }
            table.revision += 1;
        }
        if let Some((_ns, _prog, _done)) = next_status {
            #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
            if self.server_connected {
                if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                    let _ = client.patch_base_record(
                        doc_id,
                        record_id,
                        &PatchBaseRecordRequest {
                            status: Some(_ns),
                            progress: Some(_prog),
                            done: Some(_done),
                            title: None,
                        },
                    );
                }
            }
            #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
            if self.server_connected {
                if let Some(bridge) = &self.wasm_http {
                    bridge.patch_base_record(
                        doc_id,
                        record_id,
                        PatchBaseRecordRequest {
                            status: Some(_ns),
                            progress: Some(_prog),
                            done: Some(_done),
                            title: None,
                        },
                    );
                }
            }
        }
    }

    pub fn toggle_base_record_done(&mut self, record_id: u64, _cx: &mut Context<Self>) {
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(rec) = table.records.iter_mut().find(|r| r.id == record_id) {
                rec.done = !rec.done;
                rec.status = if rec.done {
                    BaseStatus::Done
                } else {
                    BaseStatus::Todo
                };
                rec.progress = if rec.done { 100 } else { 15 };
            }
            table.revision += 1;
        }
    }

    pub fn add_quick_base_record(&mut self, cx: &mut Context<Self>) {
        self.add_base_record_with_title("", cx);
    }

    pub fn add_base_record_with_title(&mut self, title: &str, cx: &mut Context<Self>) {
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        let next_id = self
            .snapshot
            .bases
            .iter()
            .flat_map(|b| b.records.iter())
            .map(|r| r.id)
            .max()
            .unwrap_or(10)
            + 1;
        let clean = if title.trim().is_empty() {
            format!("新增需求项 #{next_id}")
        } else {
            title.trim().to_string()
        };
        let req = CreateBaseRecordRequest {
            title: clean,
            owner: self.snapshot.user.name.clone(),
            status: BaseStatus::Todo,
            priority: "P1".to_string(),
            progress: 10,
            due_date: "2026-12-12".to_string(),
            module_tag: "套件".to_string(),
        };
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(updated) = client.create_base_record(doc_id, &req) {
                    if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
                        *table = updated;
                    }
                    let h = self.base_new_title_input.clone();
                    cx.update_entity(&h, |inp, icx| {
                        inp.set_value("");
                        icx.notify();
                    });
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.create_base_record(doc_id, req.clone());
            }
        }
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            table.records.push(BaseRecord {
                id: next_id,
                title: req.title,
                owner: req.owner,
                status: req.status,
                priority: req.priority,
                estimate_days: 2,
                progress: req.progress,
                due_date: req.due_date,
                done: false,
                module_tag: req.module_tag,
            });
            table.revision += 1;
        }
        let h = self.base_new_title_input.clone();
        cx.update_entity(&h, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn delete_base_record(&mut self, record_id: u64, _cx: &mut Context<Self>) {
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(updated) = client.delete_base_record(doc_id, record_id) {
                    if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id)
                    {
                        *table = updated;
                    }
                    if self.base_edit_cell.as_ref().map(|(id, _)| *id) == Some(record_id) {
                        self.base_edit_cell = None;
                    }
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.delete_base_record(doc_id, record_id);
            }
        }
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            table.records.retain(|r| r.id != record_id);
            table.revision += 1;
        }
        if self.base_edit_cell.as_ref().map(|(id, _)| *id) == Some(record_id) {
            self.base_edit_cell = None;
        }
    }

    fn write_base_field(&mut self, record_id: u64, field: &str, value: &str) {
        let doc_id = self.active_base_doc_id;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(rec) = table.records.iter_mut().find(|r| r.id == record_id) {
                match field {
                    "title" => rec.title = value.to_string(),
                    "owner" => rec.owner = value.to_string(),
                    "days" => {
                        if let Ok(v) = value.trim().parse::<f32>() {
                            rec.estimate_days = v.round().clamp(0.0, 255.0) as u8;
                        }
                    }
                    "due" => rec.due_date = value.to_string(),
                    "module" => rec.module_tag = value.to_string(),
                    _ => {}
                }
            }
            table.revision += 1;
        }
    }

    pub fn start_edit_base_cell(
        &mut self,
        record_id: u64,
        field: &str,
        win: Option<&mut Window>,
    ) {
        if let Some((cur_id, ref cur_field)) = self.base_edit_cell {
            if cur_id != record_id || cur_field != field {
                self.commit_base_inline_edit();
            }
        }
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        let current = self
            .snapshot
            .bases
            .iter()
            .find(|b| b.doc_id == doc_id)
            .and_then(|t| t.records.iter().find(|r| r.id == record_id))
            .map(|rec| match field {
                "title" => rec.title.clone(),
                "owner" => rec.owner.clone(),
                "days" => rec.estimate_days.to_string(),
                "due" => rec.due_date.clone(),
                "module" => rec.module_tag.clone(),
                _ => String::new(),
            })
            .unwrap_or_default();
        self.base_edit_buf = current;
        self.base_edit_caret = self.base_edit_buf.len();
        self.base_edit_cell = Some((record_id, field.to_string()));
        if let Some(w) = win {
            w.focus(&self.base_edit_focus);
        }
    }

    pub fn commit_base_inline_edit(&mut self) {
        let Some((record_id, field)) = self.base_edit_cell.take() else {
            return;
        };
        let buf = self.base_edit_buf.clone();
        self.write_base_field(record_id, &field, &buf);
    }

    pub fn handle_base_edit_key(&mut self, key: &str, raw_key: &str, mods: Modifiers) -> bool {
        if is_undo_shortcut(key, mods) {
            self.base_undo();
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.base_redo();
            return true;
        }
        let Some((record_id, field)) = self.base_edit_cell.clone() else {
            return false;
        };
        match key {
            "enter" => {
                self.commit_base_inline_edit();
                true
            }
            "escape" => {
                self.base_edit_cell = None;
                true
            }
            "backspace" => {
                buf_backspace(&mut self.base_edit_buf, &mut self.base_edit_caret);
                let val = self.base_edit_buf.clone();
                self.write_base_field(record_id, &field, &val);
                true
            }
            "delete" => {
                buf_delete(&mut self.base_edit_buf, &mut self.base_edit_caret);
                let val = self.base_edit_buf.clone();
                self.write_base_field(record_id, &field, &val);
                true
            }
            "arrowleft" => {
                buf_move_left(&self.base_edit_buf, &mut self.base_edit_caret);
                true
            }
            "arrowright" => {
                buf_move_right(&self.base_edit_buf, &mut self.base_edit_caret);
                true
            }
            "home" => {
                self.base_edit_caret = 0;
                true
            }
            "end" => {
                self.base_edit_caret = self.base_edit_buf.len();
                true
            }
            _ if is_printable_text_key(key, raw_key, mods) => {
                buf_insert(&mut self.base_edit_buf, &mut self.base_edit_caret, raw_key);
                let val = self.base_edit_buf.clone();
                self.write_base_field(record_id, &field, &val);
                true
            }
            _ => false,
        }
    }

    pub fn cycle_base_record_priority(&mut self, record_id: u64) {
        self.push_base_undo();
        let doc_id = self.active_base_doc_id;
        if let Some(table) = self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(rec) = table.records.iter_mut().find(|r| r.id == record_id) {
                rec.priority = match rec.priority.as_str() {
                    "P0" => "P1",
                    "P1" => "P2",
                    _ => "P0",
                }
                .to_string();
            }
            table.revision += 1;
        }
    }

    pub fn cycle_base_status_filter(&mut self) {
        self.base_status_filter = match self.base_status_filter {
            None => Some(BaseStatus::Todo),
            Some(BaseStatus::Todo) => Some(BaseStatus::InProgress),
            Some(BaseStatus::InProgress) => Some(BaseStatus::Review),
            Some(BaseStatus::Review) => Some(BaseStatus::Done),
            Some(BaseStatus::Done) => None,
        };
    }

    pub fn cycle_base_sort_mode(&mut self) {
        self.base_sort_mode = (self.base_sort_mode + 1) % 4;
    }

    pub fn add_slide_page(&mut self, _cx: &mut Context<Self>) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let next_id = deck.pages.iter().map(|p| p.id).max().unwrap_or(1) + 1;
            let num = deck.pages.len() + 1;
            deck.pages.push(SlidePage {
                id: next_id,
                title: format!("第 {num} 页 · 新增方案页"),
                subtitle: "OpenLark Slides 纯 Rust GPU 渲染".to_string(),
                bullets: vec![
                    "实时编辑、多端同步与演示播放".to_string(),
                    "点击上方工具栏可切换页面或进入放映模式".to_string(),
                ],
                accent_hex: "#1456F0".to_string(),
                notes: String::new(),
                elements: Vec::new(),
            });
            deck.revision += 1;
            self.active_slide_idx = deck.pages.len().saturating_sub(1);
            self.slide_edit_target = None;
        }
    }

    fn active_slide_page_id(&self) -> Option<u64> {
        self.snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == self.active_slides_doc_id)
            .and_then(|d| {
                d.pages
                    .get(self.active_slide_idx)
                    .or_else(|| d.pages.first())
            })
            .map(|p| p.id)
    }

    pub fn focus_slide_field(&mut self, target: &str, win: Option<&mut Window>) {
        let doc_id = self.active_slides_doc_id;
        let idx = self.active_slide_idx;
        let len = self
            .snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == doc_id)
            .and_then(|d| d.pages.get(idx).or_else(|| d.pages.first()))
            .map(|p| match target {
                "title" => p.title.len(),
                "subtitle" => p.subtitle.len(),
                "notes" => self
                    .slide_notes
                    .get(&p.id)
                    .map(|s| s.len())
                    .unwrap_or_else(|| p.notes.len()),
                t => {
                    if let Some((eid, r, c)) = parse_slide_elem_cell_target(t) {
                        p.elements
                            .iter()
                            .find(|el| el.id == eid)
                            .and_then(|el| el.rows.get(r))
                            .and_then(|row| row.get(c))
                            .map(|s| s.len())
                            .unwrap_or(0)
                    } else if let Some(eid) = t.strip_prefix("elem:").and_then(|n| n.parse::<u64>().ok()) {
                        p.elements
                            .iter()
                            .find(|el| el.id == eid)
                            .map(|el| {
                                if el.kind.starts_with("shape") || el.kind == "chart" {
                                    el.title.len()
                                } else {
                                    el.body.len()
                                }
                            })
                            .unwrap_or(0)
                    } else {
                        t.strip_prefix("bullet:")
                            .and_then(|n| n.parse::<usize>().ok())
                            .and_then(|bi| p.bullets.get(bi))
                            .map(|s| s.len())
                            .unwrap_or(0)
                    }
                }
            })
            .unwrap_or(0);
        self.slide_edit_target = Some(target.to_string());
        self.slide_edit_caret = len;
        if let Some(w) = win {
            w.focus(&self.slide_edit_focus);
        }
    }

    pub fn handle_slide_key(&mut self, key: &str, raw_key: &str, mods: Modifiers) -> bool {
        if is_undo_shortcut(key, mods) {
            self.slides_undo();
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.slides_redo();
            return true;
        }
        if key == "escape" {
            if self.slide_edit_target.is_some() {
                self.slide_edit_target = None;
                return true;
            }
            if self.slide_shape_picker_open {
                self.slide_shape_picker_open = false;
                return true;
            }
            if self.selected_slide_elem_id.is_some() {
                self.selected_slide_elem_id = None;
                return true;
            }
            return false;
        }
        let Some(target) = self.slide_edit_target.clone() else {
            if let Some(eid) = self.selected_slide_elem_id {
                if (mods.contains(Modifiers::META) || mods.contains(Modifiers::CONTROL))
                    && key.eq_ignore_ascii_case("d")
                {
                    self.duplicate_slide_element(eid);
                    return true;
                }
                if matches!(key, "backspace" | "delete") {
                    self.remove_slide_element(eid);
                    return true;
                }
                let (dx, dy) = match key {
                    "arrowleft" => (-10, 0),
                    "arrowright" => (10, 0),
                    "arrowup" => (0, -10),
                    "arrowdown" => (0, 10),
                    _ => (0, 0),
                };
                if dx != 0 || dy != 0 {
                    let cur_xy = self
                        .snapshot
                        .slides
                        .iter()
                        .find(|d| d.doc_id == self.active_slides_doc_id)
                        .and_then(|d| {
                            d.pages
                                .get(self.active_slide_idx.min(d.pages.len().saturating_sub(1)))
                        })
                        .and_then(|p| p.elements.iter().find(|e| e.id == eid))
                        .map(|e| (e.x, e.y));
                    if let Some((cx, cy)) = cur_xy {
                        self.push_slides_undo();
                        self.move_slide_element(eid, cx + dx, cy + dy);
                        return true;
                    }
                }
            }
            return false;
        };

        let is_mutating_key = matches!(key, "backspace" | "delete" | "enter")
            || is_printable_text_key(key, raw_key, mods);
        if is_mutating_key {
            self.push_slides_undo();
        }

        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) else {
            return false;
        };
        let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
        let Some(page) = deck.pages.get_mut(page_idx) else {
            return false;
        };
        let page_id = page.id;

        if target == "notes" {
            let note_str = self
                .slide_notes
                .entry(page_id)
                .or_insert_with(|| page.notes.clone());
            let handled = match key {
                "enter" => {
                    self.slide_edit_target = None;
                    true
                }
                "backspace" => {
                    buf_backspace(note_str, &mut self.slide_edit_caret);
                    true
                }
                "delete" => {
                    buf_delete(note_str, &mut self.slide_edit_caret);
                    true
                }
                "arrowleft" => {
                    buf_move_left(note_str, &mut self.slide_edit_caret);
                    true
                }
                "arrowright" => {
                    buf_move_right(note_str, &mut self.slide_edit_caret);
                    true
                }
                "home" => {
                    self.slide_edit_caret = 0;
                    true
                }
                "end" => {
                    self.slide_edit_caret = note_str.len();
                    true
                }
                _ if is_printable_text_key(key, raw_key, mods) => {
                    buf_insert(note_str, &mut self.slide_edit_caret, raw_key);
                    true
                }
                _ => false,
            };
            if handled {
                page.notes = note_str.clone();
                deck.revision += 1;
            }
            return handled;
        }

        if let Some((eid, r, c)) = parse_slide_elem_cell_target(&target) {
            let Some(el) = page.elements.iter_mut().find(|e| e.id == eid) else {
                return false;
            };
            if key == "enter" {
                self.slide_edit_target = None;
                return true;
            }
            if let Some(cell) = el.rows.get_mut(r).and_then(|row| row.get_mut(c)) {
                let handled =
                    apply_buffer_key(cell, &mut self.slide_edit_caret, key, raw_key, mods);
                if handled {
                    deck.revision += 1;
                }
                return handled;
            }
            return false;
        }

        if let Some(eid) = target
            .strip_prefix("elem:")
            .and_then(|s| s.parse::<u64>().ok())
        {
            let Some(el) = page.elements.iter_mut().find(|e| e.id == eid) else {
                return false;
            };
            if key == "enter" {
                self.slide_edit_target = None;
                return true;
            }
            let buf = if el.kind.starts_with("shape") || el.kind == "chart" {
                &mut el.title
            } else {
                &mut el.body
            };
            let handled = apply_buffer_key(buf, &mut self.slide_edit_caret, key, raw_key, mods);
            if handled {
                deck.revision += 1;
            }
            return handled;
        }

        if let Some(bi) = target
            .strip_prefix("bullet:")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if bi >= page.bullets.len() {
                return false;
            }
            if key == "enter" {
                let insert_at = (bi + 1).min(page.bullets.len());
                page.bullets.insert(insert_at, String::new());
                self.slide_edit_target = Some(format!("bullet:{insert_at}"));
                self.slide_edit_caret = 0;
                deck.revision += 1;
                return true;
            }
            if key == "backspace" && self.slide_edit_caret == 0 && page.bullets[bi].is_empty() {
                page.bullets.remove(bi);
                if bi > 0 {
                    let prev = bi - 1;
                    self.slide_edit_target = Some(format!("bullet:{prev}"));
                    self.slide_edit_caret = page.bullets[prev].len();
                } else {
                    self.slide_edit_target = Some("subtitle".to_string());
                    self.slide_edit_caret = page.subtitle.len();
                }
                deck.revision += 1;
                return true;
            }
            let buf = &mut page.bullets[bi];
            let handled = apply_buffer_key(buf, &mut self.slide_edit_caret, key, raw_key, mods);
            if handled {
                deck.revision += 1;
            }
            return handled;
        }

        match target.as_str() {
            "title" => {
                if key == "enter" {
                    self.slide_edit_target = Some("subtitle".to_string());
                    self.slide_edit_caret = page.subtitle.len();
                    return true;
                }
                let handled =
                    apply_buffer_key(&mut page.title, &mut self.slide_edit_caret, key, raw_key, mods);
                if handled {
                    deck.revision += 1;
                }
                handled
            }
            "subtitle" => {
                if key == "enter" {
                    if page.bullets.is_empty() {
                        page.bullets.push(String::new());
                    }
                    self.slide_edit_target = Some("bullet:0".to_string());
                    self.slide_edit_caret = page.bullets[0].len();
                    deck.revision += 1;
                    return true;
                }
                let handled = apply_buffer_key(
                    &mut page.subtitle,
                    &mut self.slide_edit_caret,
                    key,
                    raw_key,
                    mods,
                );
                if handled {
                    deck.revision += 1;
                }
                handled
            }
            _ => false,
        }
    }

    pub fn add_slide_element(&mut self, kind: &str, win: Option<&mut Window>, _cx: &mut Context<Self>) {
        self.push_slides_undo();
        self.slide_shape_picker_open = false;
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        let mut focus_target: Option<(String, usize)> = None;
        let mut created_id: Option<u64> = None;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                let next_id = page.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                let stagger = ((page.elements.len() as i32) % 5) * 28;
                let accent = page.accent_hex.clone();
                let elem = if kind == "text" {
                    let body = "双击或直接键入文本内容".to_string();
                    focus_target = Some((format!("elem:{next_id}"), body.len()));
                    SlideElement {
                        id: next_id,
                        kind: "text".to_string(),
                        title: "文本框".to_string(),
                        body,
                        accent_hex: accent,
                        x: (110 + stagger).min(600),
                        y: (260 + stagger).min(760),
                        w: 340,
                        h: 115,
                        rows: Vec::new(),
                        bars: Vec::new(),
                    }
                } else if kind == "shape" || kind.starts_with("shape:") {
                    let shape_key = kind.strip_prefix("shape:").unwrap_or("rounded-rectangle");
                    let title = slide_shape_display_name(shape_key).to_string();
                    let (w, h) = match shape_key {
                        "line" | "line-arrow" | "line-double-arrow" => (280, 68),
                        "arrow-right" => (240, 108),
                        _ => (210, 165),
                    };
                    focus_target = Some((format!("elem:{next_id}"), title.len()));
                    SlideElement {
                        id: next_id,
                        kind: format!("shape:{shape_key}"),
                        title,
                        body: "点击编辑图形标题".to_string(),
                        accent_hex: accent,
                        x: (560 - stagger).clamp(60, 960 - w),
                        y: (190 + stagger).clamp(60, 920 - h),
                        w,
                        h,
                        rows: Vec::new(),
                        bars: Vec::new(),
                    }
                } else if kind == "table" {
                    SlideElement {
                        id: next_id,
                        kind: "table".to_string(),
                        title: "关键指标对比表".to_string(),
                        body: String::new(),
                        accent_hex: accent,
                        x: (90 + stagger).min(520),
                        y: (390 + stagger).min(660),
                        w: 440,
                        h: 270,
                        rows: vec![
                            vec!["指标项".into(), "Q1".into(), "Q2".into(), "同比".into()],
                            vec!["活跃团队".into(), "1,240".into(), "1,890".into(), "+52%".into()],
                            vec!["协作文档".into(), "8,420".into(), "12,650".into(), "+50%".into()],
                            vec!["准时交付".into(), "94%".into(), "98%".into(), "+4%".into()],
                        ],
                        bars: Vec::new(),
                    }
                } else {
                    SlideElement {
                        id: next_id,
                        kind: "chart".to_string(),
                        title: "季度增长趋势图".to_string(),
                        body: String::new(),
                        accent_hex: accent,
                        x: (510 - stagger).clamp(60, 560),
                        y: (390 + stagger).min(660),
                        w: 410,
                        h: 270,
                        rows: Vec::new(),
                        bars: vec![
                            ("Q1".into(), 48),
                            ("Q2".into(), 68),
                            ("Q3".into(), 84),
                            ("Q4".into(), 96),
                        ],
                    }
                };
                created_id = Some(next_id);
                page.elements.push(elem);
                deck.revision += 1;
            }
        }
        self.selected_slide_elem_id = created_id;
        if let Some((target, caret)) = focus_target {
            self.slide_edit_target = Some(target);
            self.slide_edit_caret = caret;
        } else {
            self.slide_edit_target = None;
        }
        if let Some(w) = win {
            w.focus(&self.slide_edit_focus);
        }
    }

    pub fn move_slide_element(&mut self, elem_id: u64, x: i32, y: i32) -> bool {
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id) {
                    let max_x = (1000 - el.w.max(80)).max(0);
                    let max_y = (1000 - el.h.max(48)).max(0);
                    let nx = x.clamp(0, max_x);
                    let ny = y.clamp(0, max_y);
                    if (el.x, el.y) == (nx, ny) {
                        return false;
                    }
                    el.x = nx;
                    el.y = ny;
                    deck.revision += 1;
                    return true;
                }
            }
        }
        false
    }

    pub fn resize_slide_element(&mut self, elem_id: u64, x: i32, y: i32, w: i32, h: i32) -> bool {
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id) {
                    let nw = w.clamp(80, 960);
                    let nh = h.clamp(48, 920);
                    let nx = x.clamp(0, (1000 - nw).max(0));
                    let ny = y.clamp(0, (1000 - nh).max(0));
                    if (el.x, el.y, el.w, el.h) == (nx, ny, nw, nh) {
                        return false;
                    }
                    el.x = nx;
                    el.y = ny;
                    el.w = nw;
                    el.h = nh;
                    deck.revision += 1;
                    return true;
                }
            }
        }
        false
    }

    pub fn set_slide_element_accent(&mut self, elem_id: u64, hex: &str) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id) {
                    el.accent_hex = hex.to_string();
                    deck.revision += 1;
                }
            }
        }
    }

    pub fn reorder_slide_element(&mut self, elem_id: u64, to_front: bool) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if let Some(pos) = page.elements.iter().position(|e| e.id == elem_id) {
                    let el = page.elements.remove(pos);
                    if to_front {
                        page.elements.push(el);
                    } else {
                        page.elements.insert(0, el);
                    }
                    deck.revision += 1;
                }
            }
        }
    }

    pub fn duplicate_slide_element(&mut self, elem_id: u64) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        let mut new_id = None;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if let Some(src) = page.elements.iter().find(|e| e.id == elem_id).cloned() {
                    let next_id = page.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                    let mut dup = src;
                    dup.id = next_id;
                    let max_x = (1000 - dup.w.max(80)).max(0);
                    let max_y = (1000 - dup.h.max(48)).max(0);
                    dup.x = (dup.x + 28).clamp(0, max_x);
                    dup.y = (dup.y + 28).clamp(0, max_y);
                    page.elements.push(dup);
                    deck.revision += 1;
                    new_id = Some(next_id);
                }
            }
        }
        if let Some(nid) = new_id {
            self.selected_slide_elem_id = Some(nid);
            self.slide_edit_target = None;
        }
    }

    pub fn remove_slide_element(&mut self, elem_id: u64) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                page.elements.retain(|e| e.id != elem_id);
                deck.revision += 1;
                if self.selected_slide_elem_id == Some(elem_id) {
                    self.selected_slide_elem_id = None;
                }
                if self
                    .slide_edit_target
                    .as_deref()
                    .map(|t| {
                        t == format!("elem:{elem_id}")
                            || t.starts_with(&format!("elem_cell:{elem_id}:"))
                    })
                    .unwrap_or(false)
                {
                    self.slide_edit_target = None;
                }
            }
        }
    }

    pub fn move_active_slide(&mut self, delta: isize, _cx: &mut Context<Self>) {
        let doc_id = self.active_slides_doc_id;
        let cur = self.active_slide_idx;
        let can_move = self
            .snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == doc_id)
            .map(|d| {
                let target = (cur as isize) + delta;
                target >= 0 && (target as usize) < d.pages.len() && cur < d.pages.len()
            })
            .unwrap_or(false);
        if !can_move {
            return;
        }
        self.push_slides_undo();
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let target = ((cur as isize) + delta) as usize;
            if cur < deck.pages.len() && target < deck.pages.len() {
                deck.pages.swap(cur, target);
                deck.revision += 1;
                self.active_slide_idx = target;
                self.slide_edit_target = None;
            }
        }
    }

    pub fn add_slide_bullet(&mut self, default_text: &str, win: Option<&mut Window>) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        let mut new_bi = None;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                page.bullets.push(default_text.to_string());
                new_bi = Some(page.bullets.len() - 1);
                deck.revision += 1;
            }
        }
        if let Some(bi) = new_bi {
            self.slide_edit_target = Some(format!("bullet:{bi}"));
            self.slide_edit_caret = default_text.len();
            if let Some(w) = win {
                w.focus(&self.slide_edit_focus);
            }
        }
    }

    pub fn delete_slide_bullet(&mut self, bullet_idx: usize) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                if bullet_idx < page.bullets.len() {
                    page.bullets.remove(bullet_idx);
                    deck.revision += 1;
                    if self.slide_edit_target.as_deref() == Some(&format!("bullet:{bullet_idx}")) {
                        self.slide_edit_target = None;
                    }
                }
            }
        }
    }

    pub fn set_slide_accent(&mut self, hex: &str) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(page) = deck.pages.get_mut(page_idx) {
                page.accent_hex = hex.to_string();
                deck.revision += 1;
            }
        }
    }

    pub fn set_slide_layout(&mut self, layout_idx: u8) {
        if let Some(pid) = self.active_slide_page_id() {
            self.push_slides_undo();
            self.slide_layout_modes.insert(pid, layout_idx % 4);
        }
    }

    pub fn cycle_slide_transition(&mut self) {
        if let Some(pid) = self.active_slide_page_id() {
            let next = match self
                .slide_transitions
                .get(&pid)
                .map(|s| s.as_str())
                .unwrap_or("淡入")
            {
                "淡入" => "推入",
                "推入" => "缩放",
                "缩放" => "无",
                _ => "淡入",
            };
            self.slide_transitions.insert(pid, next.to_string());
        }
    }

    pub fn duplicate_active_slide(&mut self, _cx: &mut Context<Self>) {
        self.push_slides_undo();
        let doc_id = self.active_slides_doc_id;
        let slide_idx = self.active_slide_idx;
        let mut copied_meta: Option<(u64, u64)> = None;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            let page_idx = slide_idx.min(deck.pages.len().saturating_sub(1));
            if let Some(src) = deck.pages.get(page_idx).cloned() {
                let next_id = deck.pages.iter().map(|p| p.id).max().unwrap_or(1) + 1;
                let old_id = src.id;
                let mut dup = src;
                dup.id = next_id;
                dup.title = format!("{} (副本)", dup.title);
                let insert_at = page_idx + 1;
                deck.pages.insert(insert_at, dup);
                deck.revision += 1;
                self.active_slide_idx = insert_at;
                self.slide_edit_target = None;
                copied_meta = Some((old_id, next_id));
            }
        }
        if let Some((old_id, new_id)) = copied_meta {
            if let Some(&lm) = self.slide_layout_modes.get(&old_id) {
                self.slide_layout_modes.insert(new_id, lm);
            }
            if let Some(note) = self.slide_notes.get(&old_id).cloned() {
                self.slide_notes.insert(new_id, note);
            }
            if let Some(tr) = self.slide_transitions.get(&old_id).cloned() {
                self.slide_transitions.insert(new_id, tr);
            }
        }
    }

    pub fn delete_active_slide(&mut self, _cx: &mut Context<Self>) {
        let doc_id = self.active_slides_doc_id;
        let can_delete = self
            .snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == doc_id)
            .map(|d| d.pages.len() > 1)
            .unwrap_or(false);
        if !can_delete {
            return;
        }
        self.push_slides_undo();
        let slide_idx = self.active_slide_idx;
        if let Some(deck) = self.snapshot.slides.iter_mut().find(|d| d.doc_id == doc_id) {
            if deck.pages.len() <= 1 {
                return;
            }
            let page_idx = slide_idx.min(deck.pages.len() - 1);
            deck.pages.remove(page_idx);
            deck.revision += 1;
            self.active_slide_idx = page_idx.min(deck.pages.len() - 1);
            self.slide_edit_target = None;
        }
    }

    pub fn advance_presenter_slide(&mut self, delta: isize, _cx: &mut Context<Self>) {
        let len = self
            .snapshot
            .slides
            .iter()
            .find(|d| d.doc_id == self.active_slides_doc_id)
            .map(|d| d.pages.len())
            .unwrap_or(0);
        if len == 0 {
            self.presenter_mode = false;
            return;
        }
        if delta > 0 {
            let next = self.active_slide_idx + (delta as usize);
            if next < len {
                self.active_slide_idx = next;
            } else {
                self.presenter_mode = false;
            }
        } else if delta < 0 {
            self.active_slide_idx = self.active_slide_idx.saturating_sub((-delta) as usize);
        }
        #[cfg(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        ))]
        if let Some(handle) = &self.sync_handle {
            let _ = handle.send_slides_presenter(
                self.active_slides_doc_id,
                self.active_slide_idx,
                self.presenter_mode,
                &self.snapshot.user.name,
            );
            let _ = handle.send_slides_cursor(
                self.active_slides_doc_id,
                self.active_slide_idx,
                Some(self.local_peer_summary()),
            );
        }
    }

    pub fn add_board_node(&mut self, _cx: &mut Context<Self>) {
        self.push_board_undo();
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            let n = board.nodes.len();
            let id = format!("n{}", n + 1);
            let x = 80.0 + ((n % 3) as f32) * 230.0;
            let y = 70.0 + ((n / 3) as f32) * 140.0;
            if let Some(prev) = board.nodes.last().map(|p| p.id.clone()) {
                board.edges.push(BoardEdge {
                    from: prev,
                    to: id.clone(),
                    label: "关联".to_string(),
                });
            }
            board.nodes.push(BoardNode {
                id: id.clone(),
                label: format!("新节点 #{}", n + 1),
                x,
                y,
                w: 170.0,
                h: 64.0,
                color_hex: "#1456F0".to_string(),
                kind: "box".to_string(),
            });
            board.revision += 1;
            self.selected_board_node_id = Some(id);
            self.board_edit_caret = board.nodes.last().map(|nd| nd.label.len()).unwrap_or(0);
        }
    }

    pub fn select_board_node(&mut self, node_id: Option<String>, win: Option<&mut Window>) {
        self.selected_board_node_id = node_id.clone();
        self.board_hovered_handle = None;
        if let Some(ref nid) = node_id {
            let len = self
                .snapshot
                .boards
                .iter()
                .find(|b| b.doc_id == self.active_board_doc_id)
                .and_then(|b| b.nodes.iter().find(|n| &n.id == nid))
                .map(|n| n.label.len())
                .unwrap_or(0);
            self.board_edit_caret = len;
            if let Some(w) = win {
                w.focus(&self.board_edit_focus);
            }
        } else {
            self.board_edit_caret = 0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_board_node_at(
        &mut self,
        kind: &str,
        label: &str,
        color_hex: &str,
        x: f32,
        y: f32,
        connect_from: Option<&str>,
        win: Option<&mut Window>,
        _cx: &mut Context<Self>,
    ) {
        self.push_board_undo();
        let doc_id = self.active_board_doc_id;
        let mut created_id: Option<String> = None;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            let mut next_num = board.nodes.len() + 1;
            let mut id = format!("n{next_num}");
            while board.nodes.iter().any(|n| n.id == id) {
                next_num += 1;
                id = format!("n{next_num}");
            }
            let (w, h) = match kind {
                "sticky" => (168.0, 108.0),
                "text" => (160.0, 44.0),
                _ => (170.0, 64.0),
            };
            board.nodes.push(BoardNode {
                id: id.clone(),
                label: label.to_string(),
                x,
                y,
                w,
                h,
                color_hex: color_hex.to_string(),
                kind: kind.to_string(),
            });
            if let Some(from_id) = connect_from {
                if !from_id.is_empty() && from_id != id {
                    board.edges.push(BoardEdge {
                        from: from_id.to_string(),
                        to: id.clone(),
                        label: String::new(),
                    });
                }
            }
            board.revision += 1;
            created_id = Some(id);
        }
        if let Some(nid) = created_id {
            self.select_board_node(Some(nid), win);
        }
    }

    pub fn move_board_node_to(&mut self, node_id: &str, x: f32, y: f32) {
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == node_id) {
                node.x = x;
                node.y = y;
            }
        }
    }

    pub fn resize_board_node(&mut self, node_id: &str, x: f32, y: f32, w: f32, h: f32) {
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == node_id) {
                node.x = x;
                node.y = y;
                node.w = w.max(110.0);
                node.h = h.max(54.0);
            }
        }
    }

    pub fn connect_board_nodes(
        &mut self,
        from_id: &str,
        to_id: &str,
        label: &str,
        _cx: &mut Context<Self>,
    ) {
        if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
            return;
        }
        let doc_id = self.active_board_doc_id;
        let already_exists = self
            .snapshot
            .boards
            .iter()
            .find(|b| b.doc_id == doc_id)
            .map(|b| b.edges.iter().any(|e| e.from == from_id && e.to == to_id))
            .unwrap_or(true);
        if !already_exists {
            self.push_board_undo();
        }
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            let exists = board
                .edges
                .iter()
                .any(|e| e.from == from_id && e.to == to_id);
            if !exists {
                board.edges.push(BoardEdge {
                    from: from_id.to_string(),
                    to: to_id.to_string(),
                    label: label.to_string(),
                });
                board.revision += 1;
            }
        }
        self.board_connect_from_id = None;
    }

    pub fn delete_selected_board_node(&mut self, _cx: &mut Context<Self>) {
        let Some(nid) = self.selected_board_node_id.take() else {
            return;
        };
        self.push_board_undo();
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            board.nodes.retain(|n| n.id != nid);
            board.edges.retain(|e| e.from != nid && e.to != nid);
            board.revision += 1;
        }
        if self.board_connect_from_id.as_deref() == Some(nid.as_str()) {
            self.board_connect_from_id = None;
        }
        if self.board_dragging_node.as_ref().map(|(id, _, _)| id.as_str()) == Some(nid.as_str()) {
            self.board_dragging_node = None;
        }
        if self.board_resizing_node.as_ref().map(|r| r.node_id.as_str()) == Some(nid.as_str()) {
            self.board_resizing_node = None;
        }
        self.board_edit_caret = 0;
    }

    pub fn set_selected_board_node_color(&mut self, hex: &str) {
        let Some(nid) = self.selected_board_node_id.clone() else {
            return;
        };
        self.push_board_undo();
        let doc_id = self.active_board_doc_id;
        if let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) {
            if let Some(node) = board.nodes.iter_mut().find(|n| n.id == nid) {
                node.color_hex = hex.to_string();
                board.revision += 1;
            }
        }
    }

    pub fn handle_board_key(
        &mut self,
        key: &str,
        raw_key: &str,
        mods: Modifiers,
        win: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) -> bool {
        if is_undo_shortcut(key, mods) {
            self.board_undo();
            return true;
        }
        if is_redo_shortcut(key, mods) {
            self.board_redo();
            return true;
        }
        let Some(nid) = self.selected_board_node_id.clone() else {
            return false;
        };
        if key == "escape" {
            self.selected_board_node_id = None;
            self.board_connect_from_id = None;
            self.board_dragging_node = None;
            self.board_resizing_node = None;
            return true;
        }
        if key == "tab" {
            let parent_info = self
                .snapshot
                .boards
                .iter()
                .find(|b| b.doc_id == self.active_board_doc_id)
                .and_then(|board| {
                    let parent = board.nodes.iter().find(|n| n.id == nid)?;
                    let sibling_count = board.edges.iter().filter(|e| e.from == nid).count();
                    Some((
                        parent.x + parent.w + 80.0,
                        parent.y + (sibling_count as f32) * 88.0,
                        parent.color_hex.clone(),
                    ))
                });
            if let Some((cx_pos, cy_pos, color)) = parent_info {
                self.add_board_node_at(
                    "box",
                    "新分支主题",
                    &color,
                    cx_pos,
                    cy_pos,
                    Some(&nid),
                    win,
                    cx,
                );
            }
            return true;
        }

        let is_mutating_key =
            matches!(key, "backspace" | "delete") || is_printable_text_key(key, raw_key, mods);
        if is_mutating_key {
            self.push_board_undo();
        }

        let doc_id = self.active_board_doc_id;
        let Some(board) = self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id) else {
            return false;
        };
        let Some(node) = board.nodes.iter_mut().find(|n| n.id == nid) else {
            return false;
        };
        let handled = apply_buffer_key(
            &mut node.label,
            &mut self.board_edit_caret,
            key,
            raw_key,
            mods,
        );
        if handled {
            board.revision += 1;
        }
        handled
    }

    pub fn ask_ai(&mut self, question: &str, cx: &mut Context<Self>) {
        let q = question.trim();
        if q.is_empty() {
            return;
        }
        let next_id = self.snapshot.ai_turns.iter().map(|t| t.id).max().unwrap_or(1) + 1;
        self.snapshot.ai_turns.push(AiTurn {
            id: next_id,
            role: "user".to_string(),
            content: q.to_string(),
            citations: vec![],
            created_at: "刚刚".to_string(),
        });

        #[allow(unused_mut)]
        let mut resp: Option<WorkspaceAskResponse> = None;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(remote_resp) = client.ask_workspace(q) {
                    resp = Some(remote_resp);
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.ask_workspace(q.to_string());
                let ai_handle = self.ai_input.clone();
                cx.update_entity(&ai_handle, |inp, icx| {
                    inp.set_value("");
                    icx.notify();
                });
                return;
            }
        }
        let final_resp = resp.unwrap_or_else(|| {
            let q_low = q.to_ascii_lowercase();
            let is_op_dsl_query = q_low.contains(".op")
                || q_low.contains("openpencil")
                || q_low.contains("dsl")
                || q_low.contains("jiange")
                || ((q.contains("设计稿") || q.contains("设计"))
                    && (q.contains("模块")
                        || q.contains("布局")
                        || q.contains("结构")
                        || q.contains("图层")));
            if is_op_dsl_query {
                let source_label = self
                    .openpencil
                    .loaded_file_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| self.openpencil.doc.name.clone());
                let answer = openlark_core::openpencil::answer_op_dsl_question(
                    &self.openpencil.doc,
                    &source_label,
                    q,
                );
                WorkspaceAskResponse {
                    answer,
                    citations: vec![AiCitation {
                        source_type: "design".to_string(),
                        source_id: 0,
                        title: format!("{source_label} (.op DSL)"),
                        snippet: "OpenPencil .op 结构化布局与模块解析".to_string(),
                        score: Some(1.0),
                        memory_id: None,
                        explain: vec!["DSL AST".to_string()],
                    }],
                    engine: "openpencil-dsl".to_string(),
                }
            } else {
                ask_workspace_local(&self.snapshot, q)
            }
        });
        self.snapshot.ai_turns.push(AiTurn {
            id: next_id + 1,
            role: "assistant".to_string(),
            content: final_resp.answer,
            citations: final_resp.citations,
            created_at: "刚刚".to_string(),
        });
        let ai_handle = self.ai_input.clone();
        cx.update_entity(&ai_handle, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn invite_collaborator(&mut self, email: &str, cx: &mut Context<Self>) {
        let trimmed = email.trim();
        if trimmed.is_empty() {
            return;
        }
        let name = trimmed.split('@').next().unwrap_or("成员").to_string();
        let initials: String = name.chars().take(1).collect();
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(member) = client.invite_org_member(trimmed, &name, "可编辑", "产品研发") {
                    self.snapshot.org_members.push(member);
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.invite_org_member(
                    trimmed.to_string(),
                    name.clone(),
                    "可编辑".to_string(),
                    "产品研发".to_string(),
                );
            }
        }
        self.snapshot.collaborators.push(Collaborator {
            name,
            email: trimmed.to_string(),
            initials: initials.to_ascii_uppercase(),
            role: "可编辑".to_string(),
            color_hex: "#FF8800".to_string(),
        });
        let inv_handle = self.invite_email_input.clone();
        cx.update_entity(&inv_handle, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn create_wiki_space(&mut self, name: &str, desc: &str, cx: &mut Context<Self>) {
        let clean = name.trim();
        if clean.is_empty() {
            return;
        }
        let next_id = self
            .snapshot
            .wiki_spaces
            .iter()
            .map(|w| w.id)
            .max()
            .unwrap_or(0)
            + 1;
        let final_desc = if desc.trim().is_empty() {
            "团队共享知识空间".to_string()
        } else {
            desc.trim().to_string()
        };
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(ws) = client.create_wiki_space(clean, &final_desc) {
                    let wid = ws.id;
                    self.snapshot.wiki_spaces.push(ws);
                    self.active_wiki_space_id = Some(wid);
                    self.wiki_create_open = false;
                    let n_h = self.wiki_name_input.clone();
                    let d_h = self.wiki_desc_input.clone();
                    cx.update_entity(&n_h, |inp, icx| {
                        inp.set_value("");
                        icx.notify();
                    });
                    cx.update_entity(&d_h, |inp, icx| {
                        inp.set_value("");
                        icx.notify();
                    });
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.create_wiki_space(clean.to_string(), final_desc.clone());
            }
        }
        self.snapshot.wiki_spaces.push(WikiSpace {
            id: next_id,
            name: clean.to_string(),
            description: final_desc,
            doc_count: 0,
            member_count: 1,
            updated_at: "刚刚".to_string(),
        });
        self.active_wiki_space_id = Some(next_id);
        self.wiki_create_open = false;
        let n_h = self.wiki_name_input.clone();
        let d_h = self.wiki_desc_input.clone();
        cx.update_entity(&n_h, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
        cx.update_entity(&d_h, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn create_workspace(&mut self, name: &str, cx: &mut Context<Self>) {
        let clean = name.trim();
        if clean.is_empty() {
            return;
        }
        let next_id = self
            .snapshot
            .workspaces
            .iter()
            .map(|w| w.id)
            .max()
            .unwrap_or(1)
            + 1;
        self.snapshot.workspaces.push(Workspace {
            id: next_id,
            name: clean.to_string(),
            owner_id: self.snapshot.user.id,
        });
        self.active_workspace_id = next_id;
        self.account_menu_open = false;
        let h = self.new_workspace_input.clone();
        cx.update_entity(&h, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
    }

    pub fn switch_workspace(&mut self, ws_id: u64, _cx: &mut Context<Self>) {
        self.active_workspace_id = ws_id;
        self.account_menu_open = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit_noema_memory(
        &mut self,
        text: &str,
        kind: NoemaMemoryKind,
        scope: NoemaScope,
        sensitivity: NoemaSensitivity,
        tags_raw: &str,
        source_doc_id: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let tags: Vec<String> = tags_raw
            .split([',', '，', ' '])
            .map(|s| s.trim().trim_start_matches('#').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let source_doc_title = source_doc_id.and_then(|did| {
            self.snapshot
                .docs
                .iter()
                .find(|d| d.id == did)
                .map(|d| d.title.clone())
        });
        let req = NoemaRememberRequest {
            text: text.to_string(),
            scope,
            kind,
            sensitivity,
            tags,
            entities: Vec::new(),
            source_doc_id,
            source_doc_title,
            wiki_space_id: self.active_wiki_space_id,
            confidence: 0.94,
            importance: 0.78,
        };
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.noema_remember(&req);
            }
        }
        let actor = self.snapshot.user.name.clone();
        let outcome = noema::submit_candidate(&mut self.snapshot.noema, req, &actor, "刚刚");
        match &outcome {
            NoemaSubmitOutcome::Queued { .. } => {
                self.noema_status_banner = Some((
                    true,
                    "已提交至 Noema 海马体审核队列（Hippocampus），审核通过后进入持久皮层库。".to_string(),
                ));
                self.push_toast("已进入海马体待审核队列", ToastKind::Info, cx);
            }
            NoemaSubmitOutcome::AutoAccepted { .. } => {
                self.noema_status_banner = Some((
                    true,
                    "低敏记忆已按当前策略自动入库至 Noema 皮层（Cortex）。".to_string(),
                ));
                self.push_toast("已自动写入 Noema 皮层记忆", ToastKind::Success, cx);
            }
            NoemaSubmitOutcome::DuplicatePending { .. } => {
                self.noema_status_banner = Some((
                    false,
                    "海马体队列中已存在高度相似的待审核记忆，已自动去重。".to_string(),
                ));
                self.push_toast("海马体队列已有相似记忆", ToastKind::Warning, cx);
            }
            NoemaSubmitOutcome::RejectedSecret => {
                self.noema_status_banner = Some((
                    false,
                    "安全网关拦截：检测到密钥/凭据特征（Secret Gate），禁止写入记忆库。".to_string(),
                ));
                self.push_toast("安全网关拦截了疑似密钥内容", ToastKind::Error, cx);
            }
            NoemaSubmitOutcome::PolicyDenied { reason } => {
                self.noema_status_banner = Some((false, reason.clone()));
                self.push_toast(reason, ToastKind::Warning, cx);
            }
        }
        if !matches!(outcome, NoemaSubmitOutcome::PolicyDenied { .. }) {
            let mem_inp = self.noema_memory_input.clone();
            let tag_inp = self.noema_tags_input.clone();
            cx.update_entity(&mem_inp, |inp, icx| {
                inp.set_value("");
                icx.notify();
            });
            cx.update_entity(&tag_inp, |inp, icx| {
                inp.set_value("");
                icx.notify();
            });
        }
    }

    pub fn review_noema_candidate(
        &mut self,
        candidate_id: &str,
        action: NoemaReviewAction,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.noema_review(candidate_id, &action);
            }
        }
        let actor = self.snapshot.user.name.clone();
        match noema::review_decide(
            &mut self.snapshot.noema,
            candidate_id,
            action,
            &actor,
            "刚刚",
        ) {
            Ok(NoemaReviewOutcome::Accepted { memory_id }) => {
                self.noema_editing_candidate_id = None;
                self.noema_status_banner = Some((
                    true,
                    format!("已通过审核并写入皮层记忆（{memory_id}），冲突旧记忆已自动归档。"),
                ));
                self.push_toast("记忆已入库至 Cortex", ToastKind::Success, cx);
            }
            Ok(NoemaReviewOutcome::Rejected) => {
                self.noema_editing_candidate_id = None;
                self.noema_status_banner =
                    Some((true, "已拒绝该候选记忆并记录至无载荷审计日志。".to_string()));
                self.push_toast("已拒绝候选记忆", ToastKind::Info, cx);
            }
            Ok(NoemaReviewOutcome::Edited) => {
                self.noema_editing_candidate_id = None;
                self.noema_status_banner =
                    Some((true, "已更新候选记忆内容并重新提取实体索引。".to_string()));
                self.push_toast("已保存候选记忆修改", ToastKind::Success, cx);
            }
            Ok(NoemaReviewOutcome::Merged { target_memory_id }) => {
                self.noema_editing_candidate_id = None;
                self.noema_status_banner = Some((
                    true,
                    format!("已将候选记忆合并至 {target_memory_id} 并更新关联实体。"),
                ));
                self.push_toast("已合并至既有记忆", ToastKind::Success, cx);
            }
            Err(err) => {
                self.noema_status_banner = Some((false, err.clone()));
                self.push_toast(&err, ToastKind::Error, cx);
            }
        }
    }

    pub fn forget_noema_memory(&mut self, memory_id: &str, hard: bool, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.noema_forget(memory_id, hard);
            }
        }
        let actor = self.snapshot.user.name.clone();
        match noema::forget_memory(&mut self.snapshot.noema, memory_id, hard, &actor, "刚刚") {
            Ok(_) => {
                self.noema_status_banner = Some((
                    true,
                    format!("已将记忆 {memory_id} 移出活跃召回范围（Tombstoned）。"),
                ));
                self.push_toast("记忆已遗忘/归档", ToastKind::Info, cx);
            }
            Err(err) => {
                self.noema_status_banner = Some((false, err.clone()));
                self.push_toast(&err, ToastKind::Error, cx);
            }
        }
    }

    pub fn set_noema_write_policy(&mut self, policy: NoemaWritePolicy, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.noema_set_policy(policy);
            }
        }
        let actor = self.snapshot.user.name.clone();
        noema::set_write_policy(&mut self.snapshot.noema, policy, &actor, "刚刚");
        self.noema_status_banner = Some((
            true,
            format!("Noema 写入策略已切换为「{}」。", policy.label_zh()),
        ));
        self.push_toast("写入策略已更新", ToastKind::Success, cx);
    }

    pub fn distill_doc_to_noema(&mut self, doc_id: u64, cx: &mut Context<Self>) {
        let Some(doc_title) = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.title.clone())
        else {
            return;
        };
        let markdown = if self.active_module == NavModule::Doc && self.active_doc_id == doc_id {
            serialize_blocks_to_markdown(&self.doc_blocks)
        } else {
            self.snapshot
                .doc_contents
                .iter()
                .find(|c| c.doc_id == doc_id)
                .map(|c| c.markdown.clone())
                .unwrap_or_default()
        };
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let _ = client.noema_distill_doc(doc_id);
            }
        }
        let actor = self.snapshot.user.name.clone();
        let outcome = noema::distill_doc_to_candidates(
            &mut self.snapshot.noema,
            doc_id,
            &doc_title,
            &markdown,
            self.active_wiki_space_id,
            &actor,
            "刚刚",
        );
        let msg = format!(
            "《{}》沉淀完成：{} 条待审核，{} 条自动入库，跳过重复 {} 条。",
            outcome.doc_title, outcome.queued, outcome.auto_accepted, outcome.duplicates_skipped
        );
        self.noema_status_banner = Some((true, msg.clone()));
        self.push_toast(&msg, ToastKind::Success, cx);
    }

    pub fn distill_active_doc_to_noema(&mut self, cx: &mut Context<Self>) {
        let doc_id = self.active_doc_id;
        self.distill_doc_to_noema(doc_id, cx);
    }

    pub fn run_noema_recall(&mut self, query: &str, cx: &mut Context<Self>) {
        let q = query.trim();
        if q.is_empty() {
            return;
        }
        let recall_inp = self.noema_recall_input.clone();
        cx.update_entity(&recall_inp, |inp, icx| {
            inp.set_value(q.to_string());
            icx.notify();
        });
        let pack = noema::fusion_recall(&self.snapshot.noema, q, 1200, 8);
        self.noema_last_recall = Some(pack);
    }

    pub fn create_from_template(&mut self, name: &str, markdown: &str, cx: &mut Context<Self>) {
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(meta) = client.create_doc(&CreateDocRequest {
                    title: name.to_string(),
                    kind: "doc".to_string(),
                    parent_id: None,
                }) {
                    let doc_id = meta.id;
                    let _ = client.save_doc_content(doc_id, markdown);
                    if let Ok(remote) = client.snapshot() {
                        self.snapshot = remote;
                        self.template_dialog_open = false;
                        self.doc_mode = DocEditMode::Edit;
                        self.refresh_drive_tree(cx);
                        self.open_doc(doc_id, cx);
                        return;
                    }
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.create_doc_and_refresh(
                    CreateDocRequest {
                        title: name.to_string(),
                        kind: "doc".to_string(),
                        parent_id: None,
                    },
                    Some(markdown.to_string()),
                );
            }
        }
        let next_id = self.snapshot.docs.iter().map(|d| d.id).max().unwrap_or(100) + 1;
        self.snapshot.docs.push(DocMeta {
            id: next_id,
            workspace_id: self.active_workspace_id,
            parent_id: None,
            title: name.to_string(),
            icon: "doc".to_string(),
            kind: "doc".to_string(),
            creator_name: self.snapshot.user.name.clone(),
            location: self.active_workspace_name().to_string(),
            starred: false,
            pinned: false,
            trashed: false,
            deleted_at: None,
            created_at: "2026-12-01".to_string(),
            updated_at: "刚刚".to_string(),
        });
        self.snapshot.doc_contents.push(DocContent {
            doc_id: next_id,
            markdown: markdown.to_string(),
            callout: Some(format!("基于模板「{name}」创建，点击任意段落即可直接编辑，输入 / 插入块。")),
            revision: 1,
            comments: vec![],
        });
        self.template_dialog_open = false;
        self.doc_mode = DocEditMode::Edit;
        self.refresh_drive_tree(cx);
        self.open_doc(next_id, cx);
    }

    pub fn create_new_item(&mut self, title: &str, kind: &str, cx: &mut Context<Self>) {
        let clean = if title.trim().is_empty() {
            match kind {
                "sheet" => "未命名表格",
                "base" => "未命名多维表格",
                "slides" => "未命名幻灯片",
                "board" => "未命名画板",
                "folder" => "未命名文件夹",
                _ => "未命名文档",
            }
        } else {
            title.trim()
        };
        let parent_id = if self.active_module == NavModule::Drive {
            self.active_drive_folder_id
        } else {
            None
        };
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                if let Ok(meta) = client.create_doc(&CreateDocRequest {
                    title: clean.to_string(),
                    kind: kind.to_string(),
                    parent_id,
                }) {
                    let created_id = meta.id;
                    if let Ok(remote) = client.snapshot() {
                        self.snapshot = remote;
                        self.refresh_drive_tree(cx);
                        let title_handle = self.new_title_input.clone();
                        cx.update_entity(&title_handle, |inp, icx| {
                            inp.set_value("");
                            icx.notify();
                        });
                        self.create_dialog_open = false;
                        self.home_new_menu_open = false;
                        if kind != "folder" {
                            self.open_doc(created_id, cx);
                        }
                        return;
                    }
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                bridge.create_doc_and_refresh(
                    CreateDocRequest {
                        title: clean.to_string(),
                        kind: kind.to_string(),
                        parent_id,
                    },
                    None,
                );
            }
        }
        let next_id = self.snapshot.docs.iter().map(|d| d.id).max().unwrap_or(100) + 1;
        let icon = kind;
        let location = parent_id
            .and_then(|pid| self.snapshot.docs.iter().find(|d| d.id == pid))
            .map(|p| p.title.clone())
            .unwrap_or_else(|| self.active_workspace_name().to_string());

        let meta = DocMeta {
            id: next_id,
            workspace_id: self.active_workspace_id,
            parent_id,
            title: clean.to_string(),
            icon: icon.to_string(),
            kind: kind.to_string(),
            creator_name: self.snapshot.user.name.clone(),
            location,
            starred: false,
            pinned: false,
            trashed: false,
            deleted_at: None,
            created_at: "2026-12-01".to_string(),
            updated_at: "刚刚".to_string(),
        };
        self.snapshot.docs.push(meta);

        match kind {
            "doc" => {
                self.snapshot.doc_contents.push(DocContent {
                    doc_id: next_id,
                    markdown: format!("## 目标\n\n开始编写「{clean}」…\n\n- [ ] 待办事项"),
                    callout: Some("所有操作在客户端先本地生效，支持分栏实时编辑。".to_string()),
                    revision: 1,
                    comments: vec![],
                });
            }
            "sheet" => {
                let mut ws = Worksheet {
                    id: next_id * 10 + 1,
                    title: "Sheet1".to_string(),
                    rows: 6,
                    cols: 5,
                    cells: vec![
                        SheetCell { a1: "A1".into(), row: 0, col: 0, raw: "项目".into(), computed: "项目".into() },
                        SheetCell { a1: "B1".into(), row: 0, col: 1, raw: "单价".into(), computed: "单价".into() },
                        SheetCell { a1: "C1".into(), row: 0, col: 2, raw: "数量".into(), computed: "数量".into() },
                        SheetCell { a1: "D1".into(), row: 0, col: 3, raw: "小计".into(), computed: "小计".into() },
                        SheetCell { a1: "A2".into(), row: 1, col: 0, raw: "企业版".into(), computed: "企业版".into() },
                        SheetCell { a1: "B2".into(), row: 1, col: 1, raw: "1200".into(), computed: "1200".into() },
                        SheetCell { a1: "C2".into(), row: 1, col: 2, raw: "10".into(), computed: "10".into() },
                        SheetCell { a1: "D2".into(), row: 1, col: 3, raw: "=B2*C2".into(), computed: "12000".into() },
                    ],
                };
                recalculate_worksheet(&mut ws);
                self.snapshot.sheets.push(SheetWorkbook {
                    doc_id: next_id,
                    title: clean.to_string(),
                    revision: 1,
                    sheets: vec![ws],
                });
            }
            "base" => {
                self.snapshot.bases.push(BaseTable {
                    doc_id: next_id,
                    name: clean.to_string(),
                    revision: 1,
                    records: vec![BaseRecord {
                        id: next_id * 10 + 1,
                        title: "初始化多维表字段".to_string(),
                        owner: self.snapshot.user.name.clone(),
                        status: BaseStatus::InProgress,
                        priority: "P0".to_string(),
                        estimate_days: 2,
                        progress: 50,
                        due_date: "2026-12-10".to_string(),
                        done: false,
                        module_tag: "套件".to_string(),
                    }],
                });
            }
            "slides" => {
                self.snapshot.slides.push(SlideDeck {
                    doc_id: next_id,
                    title: clean.to_string(),
                    revision: 1,
                    pages: vec![SlidePage {
                        id: 1,
                        title: clean.to_string(),
                        subtitle: "OpenLark Slides 演示文稿".to_string(),
                        bullets: vec![
                            "纯 Rust WebGPU/wgpu 高清渲染".to_string(),
                            "点击工具栏「+ 新建页」可扩展更多幻灯片".to_string(),
                        ],
                        accent_hex: "#1456F0".to_string(),
                        notes: String::new(),
                        elements: Vec::new(),
                    }],
                });
            }
            "board" => {
                self.snapshot.boards.push(WhiteboardDoc {
                    doc_id: next_id,
                    title: clean.to_string(),
                    revision: 1,
                    nodes: vec![
                        BoardNode {
                            id: "n1".into(),
                            label: "中心主题".into(),
                            x: 90.0,
                            y: 120.0,
                            w: 170.0,
                            h: 64.0,
                            color_hex: "#1456F0".into(),
                            kind: "box".into(),
                        },
                        BoardNode {
                            id: "n2".into(),
                            label: "核心方案".into(),
                            x: 340.0,
                            y: 120.0,
                            w: 170.0,
                            h: 64.0,
                            color_hex: "#00B42A".into(),
                            kind: "box".into(),
                        },
                    ],
                    edges: vec![BoardEdge {
                        from: "n1".into(),
                        to: "n2".into(),
                        label: "推导".into(),
                    }],
                });
            }
            _ => {}
        }

        self.refresh_drive_tree(cx);
        let title_handle = self.new_title_input.clone();
        cx.update_entity(&title_handle, |inp, icx| {
            inp.set_value("");
            icx.notify();
        });
        self.create_dialog_open = false;
        self.home_new_menu_open = false;
        if kind != "folder" {
            self.open_doc(next_id, cx);
        }
    }

    pub fn connect_server(&mut self, url: &str, cx: &mut Context<Self>) {
        self.server_url = url.trim().to_string();
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        {
            match openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                Ok(client) => match client.snapshot() {
                    Ok(remote) => {
                        self.snapshot = remote;
                        self.server_connected = true;
                        self.close_connection_settings();
                        self.live_sync_status = "同步中...".to_string();
                        self.load_active_doc_blocks();
                        let md = self.collab_markdown_shadow.clone();
                        let ed_h = self.doc_editor.clone();
                        cx.update_entity(&ed_h, |ed, ecx| {
                            *ed = TextAreaState::new(md).with_wrap_columns(64);
                            ecx.notify();
                        });
                        self.refresh_drive_tree(cx);
                        self.start_or_switch_sync();
                    }
                    Err(e) => {
                        self.server_connected = false;
                        self.live_sync_status = "离线模式".to_string();
                        self.push_toast(&format!("连接失败: {e}"), ToastKind::Error, cx);
                    }
                },
                Err(e) => {
                    self.server_connected = false;
                    self.live_sync_status = "离线模式".to_string();
                    self.push_toast(&format!("客户端初始化失败: {e}"), ToastKind::Error, cx);
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        {
            if let Some(prev) = self.sync_handle.take() {
                prev.shutdown();
            }
            match openlark_core::wasm_client::WasmHttpBridge::new(&self.server_url) {
                Ok(bridge) => {
                    bridge.request_bootstrap();
                    self.wasm_http = Some(bridge);
                    self.close_connection_settings();
                    self.live_sync_status = "连接中...".to_string();
                }
                Err(e) => {
                    self.server_connected = false;
                    self.live_sync_status = "离线模式".to_string();
                    self.push_toast(&format!("客户端初始化失败: {e}"), ToastKind::Error, cx);
                }
            }
            return;
        }
        #[cfg(not(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        )))]
        {
            let _ = cx;
            self.close_connection_settings();
        }
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    fn local_peer_summary(&self) -> RemotePeer {
        let initials: String = self.snapshot.user.name.chars().take(1).collect();
        RemotePeer {
            client_id: 0,
            user_id: Some(self.snapshot.user.id),
            name: self.snapshot.user.name.clone(),
            initials,
            color_hex: "#1456F0".to_string(),
            cursor: None,
            selection: None,
            state: serde_json::Value::Null,
        }
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    fn local_awareness_json(&self) -> serde_json::Value {
        let initials: String = self.snapshot.user.name.chars().take(1).collect();
        serde_json::json!({
            "userId": self.snapshot.user.id,
            "name": self.snapshot.user.name,
            "initials": initials,
            "colorHex": "#1456F0",
            "blockId": self.active_block_id,
        })
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    pub fn set_sync_wake_callback(
        &mut self,
        cb: Option<openlark_core::sync_client::WakeCallback>,
    ) {
        self.on_sync_wake = cb.clone();
        if let Some(handle) = &self.sync_handle {
            handle.set_on_wake(cb);
        }
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    fn sync_subscription_for_active(&self) -> openlark_core::sync_client::SyncSubscription {
        openlark_core::sync_client::SyncSubscription {
            doc_id: Some(self.active_doc_id),
            sheet_id: Some(self.active_sheet_doc_id),
            slides_id: Some(self.active_slides_doc_id),
            base_id: Some(self.active_base_doc_id),
            rooms: vec![format!("board-{}", self.active_board_doc_id)],
        }
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    pub fn start_or_switch_sync(&mut self) {
        if !self.server_connected {
            return;
        }
        let sub = self.sync_subscription_for_active();
        if let Some(handle) = &self.sync_handle {
            let _ = handle.switch_subscription(sub);
            let _ = handle.send_doc_awareness(self.active_doc_id, self.local_awareness_json());
            return;
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        let bearer_token = self
            .wasm_http
            .as_ref()
            .and_then(|b| b.client().bearer_token().map(str::to_string));
        #[cfg(not(all(target_arch = "wasm32", feature = "wasm-http")))]
        let bearer_token = None;
        let cfg = openlark_core::sync_client::SyncHandleConfig {
            base_url: self.server_url.clone(),
            bearer_token,
            session_cookie: None,
            subscription: sub,
            on_wake: self.on_sync_wake.clone(),
        };
        if let Ok(handle) = openlark_core::sync_client::OpenLarkSyncHandle::connect(cfg) {
            let _ = handle.send_doc_awareness(self.active_doc_id, self.local_awareness_json());
            self.sync_handle = Some(handle);
        }
    }

    #[cfg(not(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    )))]
    pub fn start_or_switch_sync(&mut self) {}

    /// Drain background CRDT/WebSocket events and apply them to UI state.
    pub fn poll_remote_sync(&mut self, cx: &mut Context<Self>) -> bool {
        self.poll_remote_sync_count(cx) > 0
    }

    /// Drain background CRDT/WebSocket (and WASM async fetch) events, returning the count processed.
    pub fn poll_remote_sync_count(&mut self, cx: &mut Context<Self>) -> u32 {
        #[cfg(not(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        )))]
        {
            let _ = cx;
            0
        }
        #[cfg(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        ))]
        {
            let mut processed: u32 = u32::from(self.poll_design_request(cx));
            let mut changed = processed > 0;

            #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
            if let Some(http_events) = self.wasm_http.as_ref().map(|b| b.poll_events()) {
                use openlark_core::wasm_client::WasmHttpEvent;
                for hev in http_events {
                    processed = processed.saturating_add(1);
                    match hev {
                        WasmHttpEvent::BootstrapLoaded { url, snapshot } => {
                            if url == self.server_url.trim_end_matches('/') || self.server_url.trim().is_empty() {
                                self.snapshot = snapshot;
                                self.server_connected = true;
                                self.close_connection_settings();
                                self.live_sync_status = "同步中...".to_string();
                                self.load_active_doc_blocks();
                                let md = self.collab_markdown_shadow.clone();
                                let ed_h = self.doc_editor.clone();
                                cx.update_entity(&ed_h, |ed, ecx| {
                                    *ed = TextAreaState::new(md).with_wrap_columns(64);
                                    ecx.notify();
                                });
                                self.refresh_drive_tree(cx);
                                self.start_or_switch_sync();
                                changed = true;
                            }
                        }
                        WasmHttpEvent::BootstrapFailed { error, .. } => {
                            self.server_connected = false;
                            self.live_sync_status = "离线模式".to_string();
                            self.push_toast(&format!("连接失败: {error}"), ToastKind::Error, cx);
                            changed = true;
                        }
                        WasmHttpEvent::SnapshotRefreshed(remote) => {
                            self.snapshot = remote;
                            self.refresh_drive_tree(cx);
                            changed = true;
                        }
                        WasmHttpEvent::DocCreatedAndRefreshed {
                            doc_id,
                            kind,
                            snapshot,
                        } => {
                            self.snapshot = snapshot;
                            self.refresh_drive_tree(cx);
                            self.template_dialog_open = false;
                            self.create_dialog_open = false;
                            self.home_new_menu_open = false;
                            if kind != "folder" {
                                self.open_doc(doc_id, cx);
                            }
                            changed = true;
                        }
                        WasmHttpEvent::DocSaved(updated) => {
                            if let Some(c) = self
                                .snapshot
                                .doc_contents
                                .iter_mut()
                                .find(|c| c.doc_id == updated.doc_id)
                            {
                                *c = updated;
                            }
                            self.live_sync_status = "已同步".to_string();
                            changed = true;
                        }
                        WasmHttpEvent::DocMetaUpdated(updated) => {
                            if let Some(d) = self
                                .snapshot
                                .docs
                                .iter_mut()
                                .find(|d| d.id == updated.id)
                            {
                                *d = updated;
                                self.refresh_drive_tree(cx);
                                changed = true;
                            }
                        }
                        WasmHttpEvent::CommentAdded { doc_id, comment } => {
                            if let Some(c) = self
                                .snapshot
                                .doc_contents
                                .iter_mut()
                                .find(|c| c.doc_id == doc_id)
                            {
                                if let Some(last) = c.comments.last_mut() {
                                    if last.body == comment.body && last.created_at == "刚刚" {
                                        *last = comment;
                                    } else {
                                        c.comments.push(comment);
                                    }
                                } else {
                                    c.comments.push(comment);
                                }
                                changed = true;
                            }
                        }
                        WasmHttpEvent::SheetUpdated(updated_wb) => {
                            let doc_id = updated_wb.doc_id;
                            if let Some(wb) =
                                self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id)
                            {
                                *wb = updated_wb;
                                if doc_id == self.active_sheet_doc_id {
                                    self.sync_formula_input_from_selected(cx);
                                }
                                changed = true;
                            }
                        }
                        WasmHttpEvent::BaseUpdated(updated_table) => {
                            let doc_id = updated_table.doc_id;
                            if let Some(table) =
                                self.snapshot.bases.iter_mut().find(|b| b.doc_id == doc_id)
                            {
                                *table = updated_table;
                                changed = true;
                            }
                        }
                        WasmHttpEvent::SlidesUpdated(updated_deck) => {
                            let doc_id = updated_deck.doc_id;
                            if let Some(deck) =
                                self.snapshot.slides.iter_mut().find(|s| s.doc_id == doc_id)
                            {
                                *deck = updated_deck;
                                changed = true;
                            }
                        }
                        WasmHttpEvent::BoardUpdated(updated_board) => {
                            let doc_id = updated_board.doc_id;
                            if let Some(board) =
                                self.snapshot.boards.iter_mut().find(|b| b.doc_id == doc_id)
                            {
                                *board = updated_board;
                                changed = true;
                            }
                        }
                        WasmHttpEvent::AiAnswer { response, .. } => {
                            let next_id =
                                self.snapshot.ai_turns.iter().map(|t| t.id).max().unwrap_or(1) + 1;
                            self.snapshot.ai_turns.push(AiTurn {
                                id: next_id,
                                role: "assistant".to_string(),
                                content: response.answer,
                                citations: response.citations,
                                created_at: "刚刚".to_string(),
                            });
                            changed = true;
                        }
                        WasmHttpEvent::AiFailed { question, .. } => {
                            let fallback = ask_workspace_local(&self.snapshot, &question);
                            let next_id =
                                self.snapshot.ai_turns.iter().map(|t| t.id).max().unwrap_or(1) + 1;
                            self.snapshot.ai_turns.push(AiTurn {
                                id: next_id,
                                role: "assistant".to_string(),
                                content: fallback.answer,
                                citations: fallback.citations,
                                created_at: "刚刚".to_string(),
                            });
                            changed = true;
                        }
                        WasmHttpEvent::OrgMemberInvited(member) => {
                            self.snapshot.org_members.push(member);
                            changed = true;
                        }
                        WasmHttpEvent::WikiSpaceCreated(ws) => {
                            let wid = ws.id;
                            if let Some(existing) = self
                                .snapshot
                                .wiki_spaces
                                .iter_mut()
                                .find(|w| w.name == ws.name)
                            {
                                *existing = ws;
                            } else {
                                self.snapshot.wiki_spaces.push(ws);
                            }
                            self.active_wiki_space_id = Some(wid);
                            changed = true;
                        }
                        WasmHttpEvent::ShareLinkUpdated { doc_id, info } => {
                            let base = self.server_url.trim_end_matches('/');
                            let url = if !info.token.is_empty() {
                                format!("{base}/s/{}", info.token)
                            } else {
                                format!("{base}/docs/{doc_id}")
                            };
                            self.share_link_url = Some(url.clone());
                            self.share_drawer_open = false;
                            self.push_toast(&format!("已生成分享链接: {url}"), ToastKind::Success, cx);
                            changed = true;
                        }
                        WasmHttpEvent::AuthLoggedIn(me) => {
                            self.snapshot.user = me.user;
                            if let Some(tok) = me.token {
                                if let Some(b) = self.wasm_http.as_mut() {
                                    b.set_bearer_token(Some(tok));
                                }
                            }
                            changed = true;
                        }
                        WasmHttpEvent::RequestFailed { op, error } => {
                            self.push_toast(&format!("同步请求失败({op}): {error}"), ToastKind::Error, cx);
                            changed = true;
                        }
                    }
                }
            }

            if let Some(events) = self.sync_handle.as_ref().map(|h| h.poll_events()) {
                for ev in events {
                    processed = processed.saturating_add(1);
                    match ev {
                        RemoteSyncEvent::DocConnected { doc_id, .. } => {
                            if doc_id == self.active_doc_id {
                                self.live_sync_status = "已同步".to_string();
                                if let Some(handle) = &self.sync_handle {
                                    let _ = handle
                                        .send_doc_awareness(doc_id, self.local_awareness_json());
                                }
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::DocStatus { doc_id, status, .. } => {
                            if doc_id == self.active_doc_id {
                                self.live_sync_status = match status.as_str() {
                                    "synced" => "已同步",
                                    "offline" => "重连中...",
                                    _ => "同步中...",
                                }
                                .to_string();
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::DocSnapshot {
                            doc_id, markdown, ..
                        }
                        | RemoteSyncEvent::DocUpdated {
                            doc_id,
                            remote: true,
                            markdown,
                            ..
                        } => {
                            if doc_id == self.active_doc_id && markdown != self.collab_markdown_shadow
                            {
                                self.apply_remote_doc_markdown(&markdown, cx);
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::DocUpdated {
                            doc_id,
                            remote: false,
                            markdown,
                            ..
                        } => {
                            if doc_id == self.active_doc_id {
                                self.collab_markdown_shadow = markdown;
                                self.live_sync_status = "已同步".to_string();
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::DocPeers { doc_id, peers } => {
                            if doc_id == self.active_doc_id {
                                self.remote_peers = peers;
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::SheetCellsPatched {
                            doc_id,
                            sheet_id,
                            cells,
                        } => {
                            if let Some(wb) =
                                self.snapshot.sheets.iter_mut().find(|s| s.doc_id == doc_id)
                            {
                                let ws_idx = wb
                                    .sheets
                                    .iter()
                                    .position(|ws| ws.id == sheet_id)
                                    .unwrap_or(0);
                                if let Some(ws) = wb.sheets.get_mut(ws_idx) {
                                    for delta in &cells {
                                        let (r, c) = parse_a1(&delta.a1)
                                            .unwrap_or((delta.row, delta.col));
                                        ws.rows = ws.rows.max(r + 1);
                                        ws.cols = ws.cols.max(c + 1);
                                        ws.set_cell_raw(r, c, &delta.raw);
                                    }
                                    recalculate_worksheet(ws);
                                }
                                wb.revision += 1;
                                if doc_id == self.active_sheet_doc_id {
                                    self.sync_formula_input_from_selected(cx);
                                }
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::SlidesPresenter {
                            doc_id,
                            slide_index,
                            presenting,
                            presenter,
                        } => {
                            if doc_id == self.active_slides_doc_id {
                                self.remote_presenter_slide = if presenting {
                                    self.active_slide_idx = slide_index;
                                    Some((slide_index, presenter))
                                } else {
                                    None
                                };
                                changed = true;
                            }
                        }
                        RemoteSyncEvent::BaseChanged { doc_id, .. } => {
                            if doc_id == self.active_base_doc_id && self.server_connected {
                                #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
                                if let Ok(client) =
                                    openlark_core::client::OpenLarkHttpClient::new(&self.server_url)
                                {
                                    if let Ok(remote) = client.snapshot() {
                                        if let Some(remote_base) =
                                            remote.bases.into_iter().find(|b| b.doc_id == doc_id)
                                        {
                                            if let Some(local_base) = self
                                                .snapshot
                                                .bases
                                                .iter_mut()
                                                .find(|b| b.doc_id == doc_id)
                                            {
                                                *local_base = remote_base;
                                                changed = true;
                                            }
                                        }
                                    }
                                }
                                #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
                                if let Some(bridge) = &self.wasm_http {
                                    bridge.refresh_base(doc_id);
                                }
                            }
                        }
                        RemoteSyncEvent::RoomMessage { room, payload } => {
                            if let Some(id_str) = room.strip_prefix("board-") {
                                if let Ok(board_id) = id_str.parse::<u64>() {
                                    if let Ok(node) = serde_json::from_value::<BoardNode>(
                                        payload.get("node").cloned().unwrap_or_default(),
                                    ) {
                                        if let Some(board) = self
                                            .snapshot
                                            .boards
                                            .iter_mut()
                                            .find(|b| b.doc_id == board_id)
                                        {
                                            if let Some(existing) =
                                                board.nodes.iter_mut().find(|n| n.id == node.id)
                                            {
                                                *existing = node;
                                            } else {
                                                board.nodes.push(node);
                                            }
                                            changed = true;
                                        }
                                    }
                                }
                            }
                        }
                        RemoteSyncEvent::Disconnected { .. }
                        | RemoteSyncEvent::Reconnecting { .. } => {
                            self.live_sync_status = "重连中...".to_string();
                            changed = true;
                        }
                        RemoteSyncEvent::SheetCursor { .. }
                        | RemoteSyncEvent::SlidesCursor { .. }
                        | RemoteSyncEvent::DocBlocked { .. }
                        | RemoteSyncEvent::DocError { .. } => {}
                    }
                }
            }

            if changed {
                cx.notify();
            }
            if changed {
                processed.max(1)
            } else {
                0
            }
        }
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    fn apply_remote_doc_markdown(&mut self, markdown: &str, cx: &mut Context<Self>) {
        let doc_id = self.active_doc_id;
        let prev_block_idx = self
            .active_block_id
            .and_then(|aid| self.doc_blocks.iter().position(|b| b.id == aid));
        let prev_caret = prev_block_idx
            .and_then(|idx| self.doc_blocks.get(idx))
            .map(|b| b.caret)
            .unwrap_or(0);

        self.collab_markdown_shadow = markdown.to_string();
        if let Some(c) = self
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            c.markdown = markdown.to_string();
            c.callout = None;
        }
        self.doc_blocks = parse_doc_to_blocks(markdown, None, &mut self.next_block_id);
        if let Some(idx) = prev_block_idx {
            if let Some(blk) = self.doc_blocks.get_mut(idx) {
                blk.caret = clamp_caret_boundary(&blk.text, prev_caret);
                self.active_block_id = Some(blk.id);
            } else {
                self.active_block_id = None;
            }
        }
        let ed_handle = self.doc_editor.clone();
        let md_owned = markdown.to_string();
        cx.update_entity(&ed_handle, |ed, ecx| {
            *ed = TextAreaState::new(md_owned).with_wrap_columns(64);
            ecx.notify();
        });
    }

    pub fn copy_share_link(&mut self, cx: &mut Context<Self>) {
        let doc_id = self.active_doc_id;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if self.server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(&self.server_url) {
                let role = match self.share_link_role.as_str() {
                    "可编辑" => "edit",
                    "仅受邀成员" => "none",
                    _ => "view",
                };
                let access = if role == "none" { "restricted" } else { "anyone" };
                let req = ShareLinkInfo {
                    enabled: role != "none",
                    token: String::new(),
                    access: access.to_string(),
                    role: role.to_string(),
                    has_password: false,
                    expires_at: None,
                };
                if let Ok(res) = client.update_share_link(doc_id, &req) {
                    let base = self.server_url.trim_end_matches('/');
                    let url = if !res.token.is_empty() {
                        format!("{base}/s/{}", res.token)
                    } else {
                        format!("{base}/docs/{doc_id}")
                    };
                    self.share_link_url = Some(url.clone());
                    self.share_drawer_open = false;
                    self.push_toast(&format!("已生成分享链接: {url}"), ToastKind::Success, cx);
                    return;
                }
            }
        }
        #[cfg(all(target_arch = "wasm32", feature = "wasm-http"))]
        if self.server_connected {
            if let Some(bridge) = &self.wasm_http {
                let role = match self.share_link_role.as_str() {
                    "可编辑" => "edit",
                    "仅受邀成员" => "none",
                    _ => "view",
                };
                let access = if role == "none" { "restricted" } else { "anyone" };
                let req = ShareLinkInfo {
                    enabled: role != "none",
                    token: String::new(),
                    access: access.to_string(),
                    role: role.to_string(),
                    has_password: false,
                    expires_at: None,
                };
                bridge.update_share_link(doc_id, req);
            }
        }
        let base = self.server_url.trim_end_matches('/');
        let url = format!("{base}/docs/{doc_id}");
        self.share_link_url = Some(url.clone());
        self.share_drawer_open = false;
        self.push_toast(&format!("已复制分享链接: {url}"), ToastKind::Success, cx);
    }

    pub fn push_toast(&self, msg: &str, kind: ToastKind, cx: &mut Context<Self>) {
        let toasts_handle = self.toasts.clone();
        cx.update_entity(&toasts_handle, |st, tcx| {
            st.push(msg, kind);
            tcx.notify();
        });
    }
}

fn push_capped<T>(stack: &mut Vec<T>, item: T) {
    if stack.len() >= MAX_UNDO_HISTORY {
        stack.remove(0);
    }
    stack.push(item);
}

fn is_undo_shortcut(key: &str, mods: Modifiers) -> bool {
    mods.intersects(Modifiers::CONTROL | Modifiers::META)
        && !mods.contains(Modifiers::SHIFT)
        && key.eq_ignore_ascii_case("z")
}

fn is_redo_shortcut(key: &str, mods: Modifiers) -> bool {
    mods.intersects(Modifiers::CONTROL | Modifiers::META)
        && ((mods.contains(Modifiers::SHIFT) && key.eq_ignore_ascii_case("z"))
            || key.eq_ignore_ascii_case("y"))
}

fn clamp_caret_boundary(s: &str, caret: usize) -> usize {
    let mut idx = caret.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn buf_insert(s: &mut String, caret: &mut usize, text: &str) {
    let idx = clamp_caret_boundary(s, *caret);
    s.insert_str(idx, text);
    *caret = idx + text.len();
}

fn buf_backspace(s: &mut String, caret: &mut usize) -> bool {
    let idx = clamp_caret_boundary(s, *caret);
    if idx == 0 {
        *caret = 0;
        return false;
    }
    if let Some((prev, _)) = s[..idx].char_indices().next_back() {
        s.replace_range(prev..idx, "");
        *caret = prev;
        return true;
    }
    false
}

fn buf_delete(s: &mut String, caret: &mut usize) -> bool {
    let idx = clamp_caret_boundary(s, *caret);
    if idx >= s.len() {
        *caret = s.len();
        return false;
    }
    if let Some(ch) = s[idx..].chars().next() {
        s.replace_range(idx..idx + ch.len_utf8(), "");
        *caret = idx;
        return true;
    }
    false
}

fn buf_move_left(s: &str, caret: &mut usize) {
    let idx = clamp_caret_boundary(s, *caret);
    if idx > 0 {
        if let Some((prev, _)) = s[..idx].char_indices().next_back() {
            *caret = prev;
        }
    } else {
        *caret = 0;
    }
}

fn buf_move_right(s: &str, caret: &mut usize) {
    let idx = clamp_caret_boundary(s, *caret);
    if idx < s.len() {
        if let Some(ch) = s[idx..].chars().next() {
            *caret = idx + ch.len_utf8();
        }
    } else {
        *caret = s.len();
    }
}

fn is_printable_text_key(key: &str, raw_key: &str, mods: Modifiers) -> bool {
    !mods.intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
        && !raw_key.is_empty()
        && !raw_key.chars().all(|c| c.is_control())
        && !matches!(
            key,
            "enter"
                | "backspace"
                | "delete"
                | "escape"
                | "tab"
                | "home"
                | "end"
                | "arrowleft"
                | "arrowright"
                | "arrowup"
                | "arrowdown"
        )
}

fn apply_buffer_key(
    buf: &mut String,
    caret: &mut usize,
    key: &str,
    raw_key: &str,
    mods: Modifiers,
) -> bool {
    match key {
        "backspace" => {
            buf_backspace(buf, caret);
            true
        }
        "delete" => {
            buf_delete(buf, caret);
            true
        }
        "arrowleft" => {
            buf_move_left(buf, caret);
            true
        }
        "arrowright" => {
            buf_move_right(buf, caret);
            true
        }
        "home" => {
            *caret = 0;
            true
        }
        "end" => {
            *caret = buf.len();
            true
        }
        _ if is_printable_text_key(key, raw_key, mods) => {
            buf_insert(buf, caret, raw_key);
            true
        }
        _ => false,
    }
}

pub fn build_drive_tree_nodes(docs: &[DocMeta]) -> Vec<TreeNode> {
    let mut roots = Vec::new();
    for doc in docs.iter().filter(|d| !d.trashed && d.parent_id.is_none()) {
        if doc.kind == "folder" {
            let children = docs
                .iter()
                .filter(|c| !c.trashed && c.parent_id == Some(doc.id))
                .map(|c| TreeNode::leaf(format!("doc-{}", c.id), c.title.clone()))
                .collect();
            roots.push(TreeNode::branch(
                format!("folder-{}", doc.id),
                doc.title.clone(),
                children,
            ));
        } else {
            roots.push(TreeNode::leaf(format!("doc-{}", doc.id), doc.title.clone()));
        }
    }
    roots
}

impl Render for OpenLarkAppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let profile = self.layout_profile(window);
        let theme = self.theme(profile);
        let entity = cx.entity();

        let e_search = entity.clone();
        let e_ai = entity.clone();
        let e_share = entity.clone();
        let e_theme = entity.clone();
        let e_save = entity.clone();
        let e_undo = entity.clone();
        let e_redo = entity.clone();
        let e_dismiss = entity.clone();
        let e_m1 = entity.clone();
        let e_m2 = entity.clone();
        let e_m3 = entity.clone();
        let e_m4 = entity.clone();
        let e_m5 = entity.clone();
        let e_m6 = entity.clone();
        let e_m7 = entity.clone();
        let e_m8 = entity.clone();

        let root_content = if self.active_module == NavModule::Design {
            shell::render_studio(self, profile, theme, entity.clone(), window, cx)
        } else if self.active_module == NavModule::Slides && self.presenter_mode {
            crate::views::slides::render_slides_view(
                self,
                profile,
                theme,
                entity.clone(),
                window,
                cx,
            )
        } else {
            match profile.mode {
                LayoutMode::Expanded => {
                    shell::render_expanded(self, profile, theme, entity.clone(), window, cx)
                }
                LayoutMode::Medium => {
                    shell::render_medium(self, profile, theme, entity.clone(), window, cx)
                }
                LayoutMode::Compact => {
                    shell::render_compact(self, profile, theme, entity.clone(), window, cx)
                }
            }
        };

        

        div()
            .id("openlark-root")
            .size_full()
            .bg(theme.canvas_bg)
            .track_focus(&self.focus_handle)
            .key_context("OpenLarkRoot")
            .on_action(move |_: &OpenSearch, _, app| {
                e_search.update(app, |this, tcx| {
                    this.search_open = !this.search_open;
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &ToggleAiDrawer, _, app| {
                e_ai.update(app, |this, tcx| {
                    this.ai_drawer_open = !this.ai_drawer_open;
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &ToggleShareDrawer, _, app| {
                e_share.update(app, |this, tcx| {
                    this.share_drawer_open = !this.share_drawer_open;
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &ToggleTheme, _, app| {
                e_theme.update(app, |this, tcx| {
                    this.cycle_theme();
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SaveDoc, _, app| {
                e_save.update(app, |this, tcx| {
                    if this.active_module == NavModule::Doc {
                        this.save_active_doc(tcx);
                        tcx.notify();
                    }
                });
                true
            })
            .on_action(move |_: &Undo, _, app| {
                e_undo.update(app, |this, tcx| {
                    this.undo_active_module(tcx);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &Redo, _, app| {
                e_redo.update(app, |this, tcx| {
                    this.redo_active_module(tcx);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &DismissOverlays, _, app| {
                e_dismiss.update(app, |this, tcx| {
                    this.dismiss_overlays();
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchHome, _, app| {
                e_m1.update(app, |this, tcx| {
                    this.switch_module(NavModule::Home);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchDrive, _, app| {
                e_m2.update(app, |this, tcx| {
                    this.switch_module(NavModule::Drive);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchWiki, _, app| {
                e_m3.update(app, |this, tcx| {
                    this.switch_module(NavModule::Wiki);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchAi, _, app| {
                e_m4.update(app, |this, tcx| {
                    this.workspace_ai_open = true;
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchRecent, _, app| {
                e_m5.update(app, |this, tcx| {
                    this.switch_module(NavModule::Recent);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchFavorites, _, app| {
                e_m6.update(app, |this, tcx| {
                    this.switch_module(NavModule::Favorites);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchOrg, _, app| {
                e_m7.update(app, |this, tcx| {
                    this.switch_module(NavModule::Org);
                    tcx.notify();
                });
                true
            })
            .on_action(move |_: &SwitchTrash, _, app| {
                e_m8.update(app, |this, tcx| {
                    this.switch_module(NavModule::Trash);
                    tcx.notify();
                });
                true
            })
            .child(root_content)
            .when_some(
                self.design_drag_overlay(window, entity.clone()),
                |d, overlay| d.child(overlay),
            )
            .when_some(self.editor_menu, |d, menu| {
                d.child(crate::views::editor_menu::render(
                    self,
                    menu,
                    theme,
                    entity.clone(),
                    window,
                ))
            })
            .child(crate::views::overlays::render_overlays(
                self,
                profile,
                theme,
                entity,
                window,
                cx,
            ))
            .child(ToastStack::new(self.toasts.clone()).theme(theme.kit))
    }
}
