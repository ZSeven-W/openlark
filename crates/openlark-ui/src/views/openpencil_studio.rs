//! OpenPencil Studio (`NavModule::Design`) — Pro Mode vector design editor.
//!
//! Strictly Pro Mode ONLY (no beginner/lobby/mode-switcher) and Built-in Harness ONLY
//! (no external CLI agents or external desktop MCP bridges).

use std::collections::HashMap;

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::MouseButton;
use openlark_core::model::NavModule;
use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, export_op_code, lint_op_document,
    render_op_to_svg, OpCodeTarget, OpCornerRadius, OpDocument, OpFill, OpLintIssue,
    OpLintSeverity, OpNode, OpNodeKind, OpSize, OpStroke, OpTemplateKind, OpVariable,
};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{
    parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind,
};
use crate::i18n::t;
use crate::icons;
use crate::theme::OpenLarkTheme;
use crate::views::collapsed_sidebar_button;
use crate::views::op_canvas::{
    get_canvas_geometry, hit_test_resize_handle, parse_op_color, window_to_doc_point,
    OpCanvasTransform, OpSceneCanvas,
};
use crate::views::openpencil_embed::{
    create_blank_op_doc, generate_op_doc_with_builtin_harness, serialize_block_op_doc,
    template_label, BuiltinHarnessConfig, OpenPencilEmbedBlockState, ALL_TEMPLATE_CHOICES,
    OP_COLOR_SWATCHES,
};

const STUDIO_CANVAS_KEY: &str = "studio-main";
const MAX_STUDIO_UNDO: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpStudioTool {
    #[default]
    Select,
    Frame,
    Rect,
    Ellipse,
    Line,
    Text,
    Hand,
}

impl OpStudioTool {
    pub const ALL: [OpStudioTool; 7] = [
        Self::Select,
        Self::Frame,
        Self::Rect,
        Self::Ellipse,
        Self::Line,
        Self::Text,
        Self::Hand,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "选择 (V)",
            Self::Frame => "画框 (F)",
            Self::Rect => "矩形 (R)",
            Self::Ellipse => "椭圆 (O)",
            Self::Line => "直线 (L)",
            Self::Text => "文本 (T)",
            Self::Hand => "抓手 (H)",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Select => "↖",
            Self::Frame => "#",
            Self::Rect => "□",
            Self::Ellipse => "○",
            Self::Line => "╱",
            Self::Text => "T",
            Self::Hand => "✋",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpInspectorTab {
    #[default]
    Design,
    Code,
    Lint,
}

#[derive(Debug, Clone)]
pub enum StudioCanvasDrag {
    Move {
        node_id: String,
        last_doc_pt: Point2D,
        undo_pushed: bool,
    },
    Resize {
        node_id: String,
        corner: u8,
        start_doc_pt: Point2D,
        orig_w: f32,
        orig_h: f32,
        undo_pushed: bool,
    },
    Pan {
        last_win_pt: Point2D,
    },
}

/// Complete state for OpenPencil Studio (`NavModule::Design`) and embedded Cloud Doc blocks.
pub struct OpenPencilState {
    pub doc: OpDocument,
    pub active_page_idx: usize,
    pub selected_node_id: Option<String>,
    pub hovered_node_id: Option<String>,
    pub active_tool: OpStudioTool,
    pub right_tab: OpInspectorTab,
    pub code_target: OpCodeTarget,
    pub zoom: f32,
    pub pan: Point2D,
    pub drag: Option<StudioCanvasDrag>,
    pub undo_stack: Vec<OpDocument>,
    pub redo_stack: Vec<OpDocument>,
    /// `(doc_id, block_id)` when opened from a Cloud Doc `BlockKind::OpenPencil` block.
    pub linked_doc_block: Option<(u64, u64)>,
    pub harness: BuiltinHarnessConfig,
    pub harness_modal_open: bool,
    pub harness_drawer_open: bool,
    pub template_menu_open: bool,
    pub import_modal_open: bool,
    pub compact_left_drawer_open: bool,
    pub compact_right_drawer_open: bool,
    pub last_svg_export: Option<String>,
    pub last_op_export: Option<String>,
    pub embed_blocks: HashMap<u64, OpenPencilEmbedBlockState>,
    // Interactive text inputs
    pub embed_text_input: Entity<InputState>,
    pub import_input: Entity<InputState>,
    pub harness_prompt_input: Entity<InputState>,
    pub harness_base_url_input: Entity<InputState>,
    pub harness_model_input: Entity<InputState>,
    pub harness_api_key_input: Entity<InputState>,
    pub harness_system_prompt_input: Entity<InputState>,
    pub prop_text_input: Entity<InputState>,
    pub prop_fill_input: Entity<InputState>,
    pub new_var_name_input: Entity<InputState>,
    pub new_var_value_input: Entity<InputState>,
}

impl OpenPencilState {
    pub fn new(app: &mut App) -> Self {
        let harness = BuiltinHarnessConfig::default();
        let embed_text_input =
            app.new_entity(|_| InputState::new("").with_placeholder("编辑节点文本…"));
        let import_input = app.new_entity(|_| {
            InputState::new("").with_placeholder("粘贴 .op JSON 或本地 .op 文件路径…")
        });
        let harness_prompt_input = app.new_entity(|_| {
            InputState::new("")
                .with_placeholder("用自然语言描述设计稿（如：登录卡片 / 仪表盘 / 添加操作按钮）…")
        });
        let harness_base_url_input = app.new_entity(|_| {
            InputState::new(harness.api_base_url.clone())
                .with_placeholder("http://127.0.0.1:8080/api/ai/harness")
        });
        let harness_model_input = app.new_entity(|_| {
            InputState::new(harness.model.clone()).with_placeholder("openlark-design-v1")
        });
        let harness_api_key_input = app.new_entity(|_| {
            InputState::new("")
                .with_placeholder("输入内置 Harness API Key（可选，留空走本地引擎）")
        });
        let harness_system_prompt_input = app.new_entity(|_| {
            InputState::new(harness.system_prompt.clone())
                .with_placeholder("系统提示词…")
        });
        let prop_text_input =
            app.new_entity(|_| InputState::new("").with_placeholder("文本内容 / 节点名…"));
        let prop_fill_input =
            app.new_entity(|_| InputState::new("#3370FF").with_placeholder("#3370FF 或 $primary"));
        let new_var_name_input =
            app.new_entity(|_| InputState::new("").with_placeholder("token-name"));
        let new_var_value_input =
            app.new_entity(|_| InputState::new("#3370FF").with_placeholder("#3370FF"));

        Self {
            doc: create_starter_op_doc(OpTemplateKind::UiCard),
            active_page_idx: 0,
            selected_node_id: None,
            hovered_node_id: None,
            active_tool: OpStudioTool::Select,
            right_tab: OpInspectorTab::Design,
            code_target: OpCodeTarget::HtmlTailwind,
            zoom: 1.0,
            pan: Point2D::new(48.0, 48.0),
            drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            linked_doc_block: None,
            harness,
            harness_modal_open: false,
            harness_drawer_open: false,
            template_menu_open: false,
            import_modal_open: false,
            compact_left_drawer_open: false,
            compact_right_drawer_open: false,
            last_svg_export: None,
            last_op_export: None,
            embed_blocks: HashMap::new(),
            embed_text_input,
            import_input,
            harness_prompt_input,
            harness_base_url_input,
            harness_model_input,
            harness_api_key_input,
            harness_system_prompt_input,
            prop_text_input,
            prop_fill_input,
            new_var_name_input,
            new_var_value_input,
        }
    }

    pub fn active_page(&self) -> usize {
        self.active_page_idx
            .min(self.doc.pages.len().saturating_sub(1))
    }

    pub fn transform(&self) -> OpCanvasTransform {
        OpCanvasTransform {
            zoom: self.zoom,
            pan: self.pan,
        }
    }
}

// ---------------------------------------------------------------------------
// OpenPencil Studio Mutations & Doc Sync on `OpenLarkAppView`
// ---------------------------------------------------------------------------

impl OpenLarkAppView {
    fn studio_push_undo(&mut self) {
        let snap = self.openpencil.doc.clone();
        self.openpencil.undo_stack.push(snap);
        if self.openpencil.undo_stack.len() > MAX_STUDIO_UNDO {
            self.openpencil.undo_stack.remove(0);
        }
        self.openpencil.redo_stack.clear();
    }

    /// Syncs the current Studio `OpDocument` back into its linked Cloud Doc block (if any).
    pub fn sync_studio_to_linked_doc_block(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((doc_id, block_id)) = self.openpencil.linked_doc_block else {
            return false;
        };
        let serialized = serialize_block_op_doc(&self.openpencil.doc);
        if self.active_doc_id == doc_id {
            if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
                b.text = serialized;
                b.caret = b.text.len();
                let active_page = self.openpencil.active_page();
                if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                    st.page_idx = active_page;
                }
                self.sync_doc_blocks_to_snapshot(cx);
                return true;
            }
        } else if let Some(content) = self
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            let mut next_id = 1u64;
            let mut blocks =
                parse_doc_to_blocks(&content.markdown, content.callout.as_deref(), &mut next_id);
            if let Some(b) = blocks.iter_mut().find(|b| b.kind == BlockKind::OpenPencil) {
                b.text = serialized;
                content.markdown = serialize_blocks_to_markdown(&blocks);
                content.revision += 1;
                return true;
            }
        }
        false
    }

    /// Syncs Studio edits back to the linked Cloud Doc block and navigates back to `NavModule::Doc`.
    pub fn studio_sync_and_return_to_doc(&mut self, cx: &mut Context<Self>) {
        let synced = self.sync_studio_to_linked_doc_block(cx);
        self.switch_module(NavModule::Doc);
        if synced {
            self.push_toast("设计稿修改已同步回云文档", ToastKind::Success, cx);
        }
    }

    pub fn studio_select_node(&mut self, node_id: Option<String>, cx: &mut Context<Self>) {
        self.openpencil.selected_node_id = node_id.clone();
        let page = self.openpencil.active_page();
        if let Some(nid) = node_id.as_deref() {
            if let Some(node) = self.openpencil.doc.find_node(page, nid) {
                let txt = node
                    .content
                    .clone()
                    .or_else(|| node.name.clone())
                    .unwrap_or_default();
                let fill = node
                    .fill
                    .iter()
                    .find_map(OpFill::primary_color)
                    .map(|raw| self.openpencil.doc.resolve_color(raw))
                    .unwrap_or_else(|| "#3370FF".to_string());
                let txt_handle = self.openpencil.prop_text_input.clone();
                cx.update_entity(&txt_handle, |inp, icx| {
                    inp.set_value(txt);
                    icx.notify();
                });
                let fill_handle = self.openpencil.prop_fill_input.clone();
                cx.update_entity(&fill_handle, |inp, icx| {
                    inp.set_value(fill);
                    icx.notify();
                });
            }
        }
    }

    pub fn studio_new_from_template(
        &mut self,
        template: Option<OpTemplateKind>,
        cx: &mut Context<Self>,
    ) {
        self.studio_push_undo();
        self.openpencil.doc = match template {
            Some(k) => create_starter_op_doc(k),
            None => create_blank_op_doc("Untitled Design"),
        };
        self.openpencil.active_page_idx = 0;
        self.openpencil.selected_node_id = None;
        self.openpencil.template_menu_open = false;
        self.studio_fit_canvas();
        self.sync_studio_to_linked_doc_block(cx);
        self.push_toast(
            &format!("已新建设计稿：{}", template_label(template)),
            ToastKind::Success,
            cx,
        );
    }

    pub fn studio_fit_canvas(&mut self) {
        let page = self.openpencil.active_page();
        let rects = compute_scene_rects(&self.openpencil.doc, page);
        let (vw, vh) = get_canvas_geometry(STUDIO_CANVAS_KEY)
            .map(|(r, _)| (r.size.x, r.size.y))
            .unwrap_or((720.0, 520.0));
        let fit = OpCanvasTransform::fit_rects(&rects, vw, vh, 40.0);
        self.openpencil.zoom = fit.zoom;
        self.openpencil.pan = fit.pan;
    }

    pub fn studio_add_shape_at(
        &mut self,
        tool: OpStudioTool,
        doc_pt: Point2D,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let page = self.openpencil.active_page();
        let seq = self.openpencil.doc.total_node_count() + 1;
        let mut node = match tool {
            OpStudioTool::Frame => {
                let mut f = OpNode::frame(
                    format!("frame-{seq}"),
                    format!("Frame {seq}"),
                    320.0,
                    200.0,
                );
                f.corner_radius = Some(OpCornerRadius::Uniform(12.0));
                f.fill = vec![OpFill::solid("#FFFFFF")];
                f.stroke = Some(OpStroke::solid("#DEE0E3", 1.0));
                f
            }
            OpStudioTool::Rect => {
                let mut r = OpNode::rect(
                    format!("rect-{seq}"),
                    format!("Rectangle {seq}"),
                    140.0,
                    88.0,
                    "#3370FF",
                );
                r.corner_radius = Some(OpCornerRadius::Uniform(8.0));
                r
            }
            OpStudioTool::Ellipse => OpNode::ellipse(
                format!("ellipse-{seq}"),
                format!("Ellipse {seq}"),
                96.0,
                96.0,
                "#00B42A",
            ),
            OpStudioTool::Line => {
                let mut l = OpNode::new(format!("line-{seq}"), OpNodeKind::Line);
                l.name = Some(format!("Line {seq}"));
                l.width = Some(OpSize::Fixed(160.0));
                l.height = Some(OpSize::Fixed(2.0));
                l.stroke = Some(OpStroke::solid("#646A73", 2.0));
                l
            }
            OpStudioTool::Text => OpNode::text(
                format!("text-{seq}"),
                format!("Text {seq}"),
                "双击或右侧编辑文本",
                16.0,
                "#1F2329",
            ),
            _ => return None,
        };
        node.x = Some(doc_pt.x.round());
        node.y = Some(doc_pt.y.round());
        let id = node.id.clone();

        self.studio_push_undo();
        let _ = self.openpencil.doc.add_node(page, None, node);
        self.openpencil.active_tool = OpStudioTool::Select;
        self.studio_select_node(Some(id.clone()), cx);
        self.sync_studio_to_linked_doc_block(cx);
        Some(id)
    }

    pub fn studio_move_node(
        &mut self,
        node_id: &str,
        dx: f32,
        dy: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        if record_undo {
            self.studio_push_undo();
        }
        let ok = self.openpencil.doc.move_node(page, node_id, dx, dy);
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_resize_node(
        &mut self,
        node_id: &str,
        w: f32,
        h: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        if record_undo {
            self.studio_push_undo();
        }
        let ok = self
            .openpencil
            .doc
            .resize_node(page, node_id, w.max(8.0), h.max(8.0));
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_update_fill(
        &mut self,
        node_id: &str,
        hex: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = self.openpencil.doc.update_node_fill(page, node_id, hex);
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_update_text(
        &mut self,
        node_id: &str,
        content: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = if self.openpencil.doc.update_node_text(page, node_id, content) {
            true
        } else if let Some(n) = self.openpencil.doc.find_node_mut(page, node_id) {
            n.name = Some(content.to_string());
            true
        } else {
            false
        };
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_adjust_corner_radius(
        &mut self,
        node_id: &str,
        delta: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = if let Some(n) = self.openpencil.doc.find_node_mut(page, node_id) {
            let cur = n.corner_radius.map(|r| r.primary()).unwrap_or(0.0);
            n.corner_radius = Some(OpCornerRadius::Uniform((cur + delta).clamp(0.0, 120.0)));
            true
        } else {
            false
        };
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_adjust_font_size(
        &mut self,
        node_id: &str,
        delta: f32,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = if let Some(n) = self.openpencil.doc.find_node_mut(page, node_id) {
            let cur = n.font_size.unwrap_or(14.0);
            n.font_size = Some((cur + delta).clamp(8.0, 96.0));
            true
        } else {
            false
        };
        if ok {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_toggle_visible(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        self.openpencil.doc.toggle_visible(page, node_id);
        self.sync_studio_to_linked_doc_block(cx);
    }

    pub fn studio_toggle_locked(&mut self, node_id: &str, cx: &mut Context<Self>) {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        self.openpencil.doc.toggle_locked(page, node_id);
        self.sync_studio_to_linked_doc_block(cx);
    }

    pub fn studio_duplicate_selected(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let nid = self.openpencil.selected_node_id.clone()?;
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let dup = self.openpencil.doc.duplicate_node(page, &nid)?;
        self.studio_select_node(Some(dup.clone()), cx);
        self.sync_studio_to_linked_doc_block(cx);
        Some(dup)
    }

    pub fn studio_delete_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(nid) = self.openpencil.selected_node_id.clone() else {
            return false;
        };
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = self.openpencil.doc.delete_node(page, &nid);
        if ok {
            self.openpencil.selected_node_id = None;
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_undo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(prev) = self.openpencil.undo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.openpencil.doc, prev);
        self.openpencil.redo_stack.push(cur);
        self.sync_studio_to_linked_doc_block(cx);
        true
    }

    pub fn studio_redo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(next) = self.openpencil.redo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.openpencil.doc, next);
        self.openpencil.undo_stack.push(cur);
        self.sync_studio_to_linked_doc_block(cx);
        true
    }

    pub fn studio_import_op(&mut self, raw_input: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return Err("请输入 .op JSON 或本地文件路径".to_string());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let json_src = if !trimmed.starts_with('{') && std::path::Path::new(trimmed).is_file() {
            std::fs::read_to_string(trimmed)
                .map_err(|e| format!("无法读取 .op 文件 `{trimmed}`: {e}"))?
        } else {
            trimmed.to_string()
        };
        #[cfg(target_arch = "wasm32")]
        let json_src = trimmed.to_string();

        let imported = OpDocument::from_op_json(&json_src)?;
        let count = imported.total_node_count();
        self.studio_push_undo();
        self.openpencil.doc = imported;
        self.openpencil.active_page_idx = 0;
        self.openpencil.selected_node_id = None;
        self.openpencil.import_modal_open = false;
        self.studio_fit_canvas();
        self.sync_studio_to_linked_doc_block(cx);
        self.push_toast(
            &format!("已导入 .op 设计稿（{count} 个节点）"),
            ToastKind::Success,
            cx,
        );
        Ok(())
    }

    pub fn studio_export_op(&mut self, cx: &mut Context<Self>) -> String {
        let json = self
            .openpencil
            .doc
            .to_op_json_pretty()
            .unwrap_or_else(|_| "{}".to_string());
        self.openpencil.last_op_export = Some(json.clone());
        self.push_toast(
            &format!("已导出 .op 设计稿（{} 字节）", json.len()),
            ToastKind::Success,
            cx,
        );
        json
    }

    pub fn studio_export_svg(&mut self, cx: &mut Context<Self>) -> String {
        let page = self.openpencil.active_page();
        let svg = render_op_to_svg(&self.openpencil.doc, page);
        self.openpencil.last_svg_export = Some(svg.clone());
        self.push_toast(
            &format!("已导出 SVG（{} 字节）", svg.len()),
            ToastKind::Success,
            cx,
        );
        svg
    }

    pub fn studio_save_harness_config(
        &mut self,
        base_url: String,
        model: String,
        api_key: String,
        system_prompt: String,
        cx: &mut Context<Self>,
    ) {
        self.openpencil.harness.api_base_url = base_url.trim().to_string();
        if !model.trim().is_empty() {
            self.openpencil.harness.model = model.trim().to_string();
        }
        self.openpencil.harness.api_key = api_key.trim().to_string();
        self.openpencil.harness.system_prompt = system_prompt.trim().to_string();
        self.openpencil.harness.last_status = format!(
            "已保存内置 Harness 配置（模型：{}）",
            self.openpencil.harness.model
        );
        self.openpencil.harness_modal_open = false;
        self.push_toast(&self.openpencil.harness.last_status.clone(), ToastKind::Success, cx);
    }

    pub fn studio_generate_with_builtin_harness(
        &mut self,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let page = self.openpencil.active_page();
        let (generated, status) = generate_op_doc_with_builtin_harness(
            prompt,
            &self.openpencil.doc,
            page,
            &self.openpencil.harness,
        );
        self.studio_push_undo();
        self.openpencil.doc = generated;
        self.openpencil.selected_node_id = None;
        self.openpencil.harness.last_status = status.clone();
        self.studio_fit_canvas();
        self.sync_studio_to_linked_doc_block(cx);
        self.push_toast(&status, ToastKind::Success, cx);
    }

    pub fn studio_lint_issues(&self) -> Vec<OpLintIssue> {
        lint_op_document(&self.openpencil.doc, self.openpencil.active_page())
    }
}

// ---------------------------------------------------------------------------
// Pro Mode Studio Renderer
// ---------------------------------------------------------------------------

pub fn render_openpencil_studio_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    _window: &mut Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let dark = matches!(
        view.theme_mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let compact = profile.mode == LayoutMode::Compact;
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();
    let resolved_nodes = compute_scene_rects(&st.doc, page_idx);

    let mut root = v_flex()
        .id("openpencil-studio-root")
        .size_full()
        .overflow_hidden()
        .bg(theme.canvas_bg)
        .child(render_studio_top_bar(view, profile, theme, entity.clone()))
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    // Optional Template Menu Strip
    if st.template_menu_open {
        let mut tpl_bar = h_flex()
            .id("op-studio-tpl-bar")
            .w_full()
            .px(12.0)
            .py(7.0)
            .gap(6.0)
            .flex_wrap()
            .items_center()
            .bg(theme.sidebar_bg)
            .child(
                text("从模板新建:")
                    .size(11.5)
                    .weight(600)
                    .color(theme.kit.text_secondary),
            );
        for (ti, choice) in ALL_TEMPLATE_CHOICES.iter().copied().enumerate() {
            let e_new = entity.clone();
            tpl_bar = tpl_bar.child(studio_chip(
                ("op-studio-tpl", ti),
                template_label(choice),
                false,
                compact,
                theme,
                move |app| {
                    e_new.update(app, |this, tcx| {
                        this.studio_new_from_template(choice, tcx);
                        tcx.notify();
                    });
                },
            ));
        }
        root = root
            .child(tpl_bar)
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // Optional Import .op Bar
    if st.import_modal_open {
        let e_imp = entity.clone();
        let e_cancel = entity.clone();
        let imp_in = st.import_input.clone();
        root = root
            .child(
                h_flex()
                    .id("op-studio-import-bar")
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .gap(8.0)
                    .items_center()
                    .bg(theme.sidebar_bg)
                    .child(
                        text(t(locale, "op.import_op"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        div().flex_1().child(
                            Input::new("op-studio-imp-in", imp_in.clone()).theme(theme.kit),
                        ),
                    )
                    .child(
                        Button::new("op-studio-imp-ok", "导入")
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                let raw = imp_in.read(app).value().to_string();
                                e_imp.update(app, |this, tcx| {
                                    if let Err(err) = this.studio_import_op(&raw, tcx) {
                                        this.push_toast(&err, ToastKind::Error, tcx);
                                    }
                                    tcx.notify();
                                });
                            }),
                    )
                    .child(studio_chip(
                        "op-studio-imp-close",
                        t(locale, "common.cancel"),
                        false,
                        compact,
                        theme,
                        move |app| {
                            e_cancel.update(app, |this, tcx| {
                                this.openpencil.import_modal_open = false;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // Optional Built-in Harness Config Panel (Built-in Harness ONLY per #39)
    if st.harness_modal_open {
        root = root
            .child(render_builtin_harness_config_panel(
                view,
                theme,
                entity.clone(),
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // ── Main Pro Mode 3-Column Workspace ─────────────────────────────────────
    let center = render_studio_center_canvas(
        view,
        &resolved_nodes,
        dark,
        compact,
        theme,
        entity.clone(),
    );

    if compact {
        let e_l_dismiss = entity.clone();
        let e_r_dismiss = entity.clone();
        let left_sheet = Sheet::new(
            "op-compact-left-sheet",
            st.compact_left_drawer_open,
            "页面 / 图层 / 变量",
        )
        .side(SheetSide::Left)
        .extent(260.0)
        .theme(theme.kit)
        .content(render_studio_left_rail(view, theme, entity.clone()))
        .on_dismiss(move |_, app| {
            e_l_dismiss.update(app, |this, tcx| {
                this.openpencil.compact_left_drawer_open = false;
                tcx.notify();
            });
        });

        let right_sheet = Sheet::new(
            "op-compact-right-sheet",
            st.compact_right_drawer_open,
            "属性 / 代码 / 检查",
        )
        .side(SheetSide::Right)
        .extent(296.0)
        .theme(theme.kit)
        .content(render_studio_right_rail(
            view,
            &resolved_nodes,
            dark,
            theme,
            entity.clone(),
        ))
        .on_dismiss(move |_, app| {
            e_r_dismiss.update(app, |this, tcx| {
                this.openpencil.compact_right_drawer_open = false;
                tcx.notify();
            });
        });

        root = root.child(
            div()
                .id("op-studio-compact-body")
                .relative()
                .w_full()
                .flex_1()
                .overflow_hidden()
                .child(center)
                .child(left_sheet)
                .child(right_sheet),
        );
    } else {
        let body = h_flex()
            .id("op-studio-body")
            .w_full()
            .flex_1()
            .overflow_hidden()
            .child(render_studio_left_rail(view, theme, entity.clone()))
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(center)
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(render_studio_right_rail(
                view,
                &resolved_nodes,
                dark,
                theme,
                entity,
            ));
        root = root.child(body);
    }

    root
}

fn render_studio_top_bar(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;

    let e_tpl = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();
    let e_imp = entity.clone();
    let e_exp_op = entity.clone();
    let e_exp_svg = entity.clone();
    let e_harness = entity.clone();
    let e_sync = entity.clone();
    let e_left_drawer = entity.clone();
    let e_right_drawer = entity.clone();

    let title = if st.doc.name.trim().is_empty() {
        "OpenPencil Studio".to_string()
    } else {
        st.doc.name.clone()
    };

    let mut left = h_flex().gap(6.0).items_center();
    if let Some(sb_btn) = collapsed_sidebar_button(view, profile, theme, entity) {
        left = left.child(sb_btn);
    }
    if compact {
        left = left.child(studio_chip(
            "op-compact-left-btn",
            "图层",
            st.compact_left_drawer_open,
            true,
            theme,
            move |app| {
                e_left_drawer.update(app, |this, tcx| {
                    this.openpencil.compact_left_drawer_open =
                        !this.openpencil.compact_left_drawer_open;
                    this.openpencil.compact_right_drawer_open = false;
                    tcx.notify();
                });
            },
        ));
    }
    left = left
        .child(icons::design_color(18.0))
        .child(
            text(title)
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(studio_chip(
            "op-top-tpl",
            t(locale, "op.templates"),
            st.template_menu_open,
            compact,
            theme,
            move |app| {
                e_tpl.update(app, |this, tcx| {
                    this.openpencil.template_menu_open = !this.openpencil.template_menu_open;
                    tcx.notify();
                });
            },
        ))
        .child(studio_chip(
            "op-top-undo",
            "撤销",
            false,
            compact,
            theme,
            move |app| {
                e_undo.update(app, |this, tcx| {
                    this.studio_undo(tcx);
                    tcx.notify();
                });
            },
        ))
        .child(studio_chip(
            "op-top-redo",
            "重做",
            false,
            compact,
            theme,
            move |app| {
                e_redo.update(app, |this, tcx| {
                    this.studio_redo(tcx);
                    tcx.notify();
                });
            },
        ));

    let mut right = h_flex().gap(5.0).flex_wrap().items_center();
    if !compact {
        right = right
            .child(studio_chip(
                "op-top-import",
                t(locale, "op.import_op"),
                st.import_modal_open,
                false,
                theme,
                move |app| {
                    e_imp.update(app, |this, tcx| {
                        this.openpencil.import_modal_open = !this.openpencil.import_modal_open;
                        tcx.notify();
                    });
                },
            ))
            .child(studio_chip(
                "op-top-export-op",
                t(locale, "op.export_op"),
                false,
                false,
                theme,
                move |app| {
                    e_exp_op.update(app, |this, tcx| {
                        this.studio_export_op(tcx);
                        tcx.notify();
                    });
                },
            ))
            .child(studio_chip(
                "op-top-export-svg",
                t(locale, "op.export_svg"),
                false,
                false,
                theme,
                move |app| {
                    e_exp_svg.update(app, |this, tcx| {
                        this.studio_export_svg(tcx);
                        tcx.notify();
                    });
                },
            ));
    }

    right = right.child(studio_chip(
        "op-top-harness",
        t(locale, "op.harness_short"),
        st.harness_modal_open,
        compact,
        theme,
        move |app| {
            e_harness.update(app, |this, tcx| {
                this.openpencil.harness_modal_open = !this.openpencil.harness_modal_open;
                tcx.notify();
            });
        },
    ));

    if st.linked_doc_block.is_some() {
        right = right.child(
            Button::new("op-top-sync-doc", t(locale, "op.sync_to_doc"))
                .primary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_sync.update(app, |this, tcx| {
                        this.studio_sync_and_return_to_doc(tcx);
                        tcx.notify();
                    });
                }),
        );
    }

    if compact {
        right = right.child(studio_chip(
            "op-compact-right-btn",
            "属性",
            st.compact_right_drawer_open,
            true,
            theme,
            move |app| {
                e_right_drawer.update(app, |this, tcx| {
                    this.openpencil.compact_right_drawer_open =
                        !this.openpencil.compact_right_drawer_open;
                    this.openpencil.compact_left_drawer_open = false;
                    tcx.notify();
                });
            },
        ));
    }

    h_flex()
        .id("op-studio-topbar")
        .w_full()
        .min_h(if compact { 52.0 } else { 44.0 })
        .px(12.0)
        .py(6.0)
        .gap(8.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(left)
        .child(right)
}

fn render_builtin_harness_config_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let base_in = st.harness_base_url_input.clone();
    let model_in = st.harness_model_input.clone();
    let key_in = st.harness_api_key_input.clone();
    let sys_in = st.harness_system_prompt_input.clone();
    let e_save = entity.clone();
    let e_t_dn = entity.clone();
    let e_t_up = entity.clone();
    let e_close = entity;

    v_flex()
        .id("op-builtin-harness-modal")
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(icons::sparkles(15.0, theme.kit.accent))
                        .child(
                            text(t(locale, "op.harness_title"))
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(st.harness.last_status.clone())
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(studio_chip(
                    "op-harness-close",
                    t(locale, "common.close"),
                    false,
                    false,
                    theme,
                    move |app| {
                        e_close.update(app, |this, tcx| {
                            this.openpencil.harness_modal_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .items_center()
                .child(
                    v_flex().w(240.0).gap(3.0).child(
                        text(t(locale, "op.harness_base_url"))
                            .size(10.5)
                            .color(theme.kit.text_secondary),
                    ).child(
                        Input::new("op-harness-url", base_in.clone()).theme(theme.kit),
                    ),
                )
                .child(
                    v_flex().w(160.0).gap(3.0).child(
                        text(t(locale, "op.harness_model"))
                            .size(10.5)
                            .color(theme.kit.text_secondary),
                    ).child(
                        Input::new("op-harness-model", model_in.clone()).theme(theme.kit),
                    ),
                )
                .child(
                    v_flex().w(180.0).gap(3.0).child(
                        text(t(locale, "op.harness_api_key"))
                            .size(10.5)
                            .color(theme.kit.text_secondary),
                    ).child(
                        Input::new("op-harness-key", key_in.clone()).theme(theme.kit),
                    ),
                )
                .child(
                    v_flex().gap(3.0).child(
                        text("Temperature")
                            .size(10.5)
                            .color(theme.kit.text_secondary),
                    ).child(
                        h_flex()
                            .gap(4.0)
                            .items_center()
                            .child(studio_chip(
                                "op-harness-t-dn",
                                "-",
                                false,
                                false,
                                theme,
                                move |app| {
                                    e_t_dn.update(app, |this, tcx| {
                                        this.openpencil.harness.temperature =
                                            (this.openpencil.harness.temperature - 0.1)
                                                .clamp(0.0, 1.5);
                                        tcx.notify();
                                    });
                                },
                            ))
                            .child(
                                text(format!("{:.1}", st.harness.temperature))
                                    .size(11.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(studio_chip(
                                "op-harness-t-up",
                                "+",
                                false,
                                false,
                                theme,
                                move |app| {
                                    e_t_up.update(app, |this, tcx| {
                                        this.openpencil.harness.temperature =
                                            (this.openpencil.harness.temperature + 0.1)
                                                .clamp(0.0, 1.5);
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    div().flex_1().child(
                        Input::new("op-harness-sys", sys_in.clone()).theme(theme.kit),
                    ),
                )
                .child(
                    Button::new("op-harness-save", "保存 Harness 配置")
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let u = base_in.read(app).value().to_string();
                            let m = model_in.read(app).value().to_string();
                            let k = key_in.read(app).value().to_string();
                            let s = sys_in.read(app).value().to_string();
                            e_save.update(app, |this, tcx| {
                                this.studio_save_harness_config(u, m, k, s, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
}

fn render_studio_left_rail(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();
    let e_add_page = entity.clone();

    let mut pages_col = v_flex().w_full().gap(3.0).child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text(t(locale, "op.pages"))
                    .size(11.5)
                    .weight(600)
                    .color(theme.kit.text_secondary),
            )
            .child(studio_chip(
                "op-add-page",
                "+ 页面",
                false,
                false,
                theme,
                move |app| {
                    e_add_page.update(app, |this, tcx| {
                        let next_n = this.openpencil.doc.pages.len() + 1;
                        let idx = this.openpencil.doc.add_page(format!("Page {next_n}"));
                        this.openpencil.active_page_idx = idx;
                        this.openpencil.selected_node_id = None;
                        this.sync_studio_to_linked_doc_block(tcx);
                        tcx.notify();
                    });
                },
            )),
    );

    for (pi, page) in st.doc.pages.iter().enumerate() {
        let active = pi == page_idx;
        let e_sel = entity.clone();
        let e_rm = entity.clone();
        let can_remove = st.doc.pages.len() > 1;
        pages_col = pages_col.child(
            h_flex()
                .id(("op-page-row", pi))
                .w_full()
                .px(8.0)
                .py(5.0)
                .rounded(5.0)
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.openpencil.active_page_idx = pi;
                        this.openpencil.selected_node_id = None;
                        tcx.notify();
                    });
                })
                .child(
                    text(page.name.clone())
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )
                .when(can_remove, |d| {
                    d.child(
                        div()
                            .id(("op-page-rm", pi))
                            .px(4.0)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_rm.update(app, |this, tcx| {
                                    if this.openpencil.doc.remove_page(pi) {
                                        this.openpencil.active_page_idx =
                                            this.openpencil.active_page();
                                        this.sync_studio_to_linked_doc_block(tcx);
                                        tcx.notify();
                                    }
                                });
                            })
                            .child(text("×").size(12.0).color(theme.kit.text_muted)),
                    )
                }),
        );
    }

    // Layers tree
    let mut flat_layers: Vec<(usize, String, String, String, bool, bool)> = Vec::new();
    if let Some(page) = st.doc.pages.get(page_idx) {
        collect_layers(&page.children, 0, &mut flat_layers);
    }
    let mut layers_col = v_flex().w_full().gap(2.0).child(
        text(format!("{} ({})", t(locale, "op.layers"), flat_layers.len()))
            .size(11.5)
            .weight(600)
            .color(theme.kit.text_secondary),
    );

    for (li, (depth, id, name, kind_str, visible, locked)) in
        flat_layers.into_iter().take(48).enumerate()
    {
        let selected = st.selected_node_id.as_deref() == Some(id.as_str());
        let id_sel = id.clone();
        let id_vis = id.clone();
        let id_lck = id.clone();
        let e_sel = entity.clone();
        let e_vis = entity.clone();
        let e_lck = entity.clone();

        layers_col = layers_col.child(
            h_flex()
                .id(("op-layer-row", li))
                .w_full()
                .pl(6.0 + (depth.min(5) as f32) * 12.0)
                .pr(6.0)
                .py(4.0)
                .gap(4.0)
                .rounded(5.0)
                .items_center()
                .justify_between()
                .cursor_pointer()
                .when(selected, |d| d.bg(theme.active_bg))
                .when(!selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.studio_select_node(Some(id_sel.clone()), tcx);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(5.0)
                        .items_center()
                        .child(
                            text(kind_badge(&kind_str))
                                .size(10.0)
                                .color(theme.kit.text_muted),
                        )
                        .child(
                            text(name.chars().take(18).collect::<String>())
                                .size(11.5)
                                .weight(if selected { 600 } else { 400 })
                                .color(if !visible {
                                    theme.kit.text_muted
                                } else if selected {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_primary
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(
                            div()
                                .id(("op-layer-vis", li))
                                .px(3.0)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_vis.update(app, |this, tcx| {
                                        this.studio_toggle_visible(&id_vis, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if visible { "◉" } else { "○" })
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(
                            div()
                                .id(("op-layer-lck", li))
                                .px(3.0)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_lck.update(app, |this, tcx| {
                                        this.studio_toggle_locked(&id_lck, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if locked { "🔒" } else { "·" })
                                        .size(10.0)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                ),
        );
    }

    // Design Variables tokens
    let mut vars_col = v_flex().w_full().gap(4.0).child(
        text(format!(
            "{} ({})",
            t(locale, "op.variables"),
            st.doc.variables.len()
        ))
        .size(11.5)
        .weight(600)
        .color(theme.kit.text_secondary),
    );
    for (vi, (key, var)) in st.doc.variables.iter().take(12).enumerate() {
        let val_str = var
            .value
            .as_str()
            .map(ToString::to_string)
            .unwrap_or_else(|| var.value.to_string());
        let swatch = parse_op_color(&val_str, 1.0);
        vars_col = vars_col.child(
            h_flex()
                .id(("op-var-row", vi))
                .w_full()
                .px(6.0)
                .py(3.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(5.0)
                        .items_center()
                        .when_some(swatch, |d, c| {
                            d.child(
                                div()
                                    .w(11.0)
                                    .h(11.0)
                                    .rounded(3.0)
                                    .bg(c)
                                    .border_1()
                                    .border_color(theme.kit.border),
                            )
                        })
                        .child(
                            text(format!("${key}"))
                                .size(11.0)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(text(val_str).size(10.5).color(theme.kit.text_muted)),
        );
    }

    let name_in = st.new_var_name_input.clone();
    let val_in = st.new_var_value_input.clone();
    let e_add_var = entity;
    vars_col = vars_col.child(
        h_flex()
            .w_full()
            .gap(4.0)
            .pt(4.0)
            .items_center()
            .child(
                div().flex_1().child(
                    Input::new("op-new-var-name", name_in.clone()).theme(theme.kit),
                ),
            )
            .child(
                div().w(72.0).child(
                    Input::new("op-new-var-val", val_in.clone()).theme(theme.kit),
                ),
            )
            .child(studio_chip(
                "op-add-var-btn",
                "+",
                false,
                false,
                theme,
                move |app| {
                    let k = name_in.read(app).value().trim().to_string();
                    let v = val_in.read(app).value().trim().to_string();
                    if k.is_empty() || v.is_empty() {
                        return;
                    }
                    e_add_var.update(app, |this, tcx| {
                        this.studio_push_undo();
                        let var = if v.starts_with('#') {
                            OpVariable::color(v)
                        } else if let Ok(num) = v.parse::<f32>() {
                            OpVariable::number(num)
                        } else {
                            OpVariable::string(v)
                        };
                        this.openpencil.doc.set_variable(k, var);
                        this.sync_studio_to_linked_doc_block(tcx);
                        tcx.notify();
                    });
                },
            )),
    );

    v_flex()
        .id("op-studio-left-rail")
        .w(232.0)
        .h_full()
        .p(10.0)
        .gap(12.0)
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(pages_col)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(layers_col)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(vars_col)
}

fn render_studio_center_canvas(
    view: &OpenLarkAppView,
    resolved_nodes: &[openlark_core::openpencil::ResolvedOpNode],
    dark: bool,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let st = &view.openpencil;
    let e_down = entity.clone();
    let e_move = entity.clone();
    let e_up = entity.clone();
    let e_zout = entity.clone();
    let e_zin = entity.clone();
    let e_zfit = entity.clone();

    let canvas = OpSceneCanvas::new("op-studio-gpu-canvas", STUDIO_CANVAS_KEY, resolved_nodes.to_vec())
        .transform(st.transform())
        .selected(st.selected_node_id.clone())
        .hovered(st.hovered_node_id.clone())
        .dark(dark);

    // Floating vertical tool dock
    let mut tool_dock = v_flex()
        .id("op-studio-tool-dock")
        .absolute()
        .left(12.0)
        .top(12.0)
        .p(4.0)
        .gap(4.0)
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border);
    let btn_sz = if compact { 44.0 } else { 32.0 };
    for (ti, tool) in OpStudioTool::ALL.iter().copied().enumerate() {
        let active = st.active_tool == tool;
        let e_t = entity.clone();
        tool_dock = tool_dock.child(
            h_flex()
                .id(("op-tool-btn", ti))
                .w(btn_sz)
                .h(btn_sz)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_t.update(app, |this, tcx| {
                        this.openpencil.active_tool = tool;
                        tcx.notify();
                    });
                })
                .child(
                    text(tool.glyph())
                        .size(14.0)
                        .weight(if active { 700 } else { 500 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    // Bottom zoom & status bar
    let status_bar = h_flex()
        .id("op-studio-status-bar")
        .w_full()
        .h(34.0)
        .px(12.0)
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .gap(10.0)
                .items_center()
                .child(
                    text(format!("工具: {}", st.active_tool.label()))
                        .size(11.0)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(format!("节点: {}", resolved_nodes.len()))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(studio_chip("op-zoom-out", "-", false, false, theme, move |app| {
                    e_zout.update(app, |this, tcx| {
                        this.openpencil.zoom = (this.openpencil.zoom * 0.85).clamp(0.2, 4.0);
                        tcx.notify();
                    });
                }))
                .child(
                    text(format!("{}%", (st.zoom * 100.0).round() as i32))
                        .size(11.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(studio_chip("op-zoom-in", "+", false, false, theme, move |app| {
                    e_zin.update(app, |this, tcx| {
                        this.openpencil.zoom = (this.openpencil.zoom * 1.15).clamp(0.2, 4.0);
                        tcx.notify();
                    });
                }))
                .child(studio_chip("op-zoom-fit", "适应", false, false, theme, move |app| {
                    e_zfit.update(app, |this, tcx| {
                        this.studio_fit_canvas();
                        tcx.notify();
                    });
                })),
        );

    let canvas_area = div()
        .id("op-studio-canvas-area")
        .relative()
        .w_full()
        .flex_1()
        .overflow_hidden()
        .cursor(if st.active_tool == OpStudioTool::Hand {
            CursorStyle::Grab
        } else {
            CursorStyle::Default
        })
        .on_mouse_down(move |ev, _, app| {
            if ev.button != MouseButton::Left {
                return false;
            }
            let Some(doc_pt) = window_to_doc_point(STUDIO_CANVAS_KEY, ev.position) else {
                return false;
            };
            e_down.update(app, |this, tcx| {
                let tool = this.openpencil.active_tool;
                if tool == OpStudioTool::Hand {
                    this.openpencil.drag = Some(StudioCanvasDrag::Pan {
                        last_win_pt: ev.position,
                    });
                    tcx.notify();
                    return;
                }
                if tool != OpStudioTool::Select {
                    this.studio_add_shape_at(tool, doc_pt, tcx);
                    tcx.notify();
                    return;
                }

                let page = this.openpencil.active_page();
                let rects = compute_scene_rects(&this.openpencil.doc, page);
                let zoom = this.openpencil.zoom;

                if let Some(ref sid) = this.openpencil.selected_node_id.clone() {
                    if let Some(rn) = rects.iter().find(|r| &r.id == sid && !r.locked) {
                        if let Some(corner) = hit_test_resize_handle(rn, doc_pt, zoom) {
                            this.openpencil.drag = Some(StudioCanvasDrag::Resize {
                                node_id: sid.clone(),
                                corner,
                                start_doc_pt: doc_pt,
                                orig_w: rn.width,
                                orig_h: rn.height,
                                undo_pushed: false,
                            });
                            tcx.notify();
                            return;
                        }
                    }
                }

                let hit = this.openpencil.doc.hit_test(page, doc_pt.x, doc_pt.y);
                this.studio_select_node(hit.clone(), tcx);
                if let Some(nid) = hit {
                    this.openpencil.drag = Some(StudioCanvasDrag::Move {
                        node_id: nid,
                        last_doc_pt: doc_pt,
                        undo_pushed: false,
                    });
                } else {
                    this.openpencil.drag = Some(StudioCanvasDrag::Pan {
                        last_win_pt: ev.position,
                    });
                }
                tcx.notify();
            });
            true
        })
        .on_mouse_move(move |ev, _, app| {
            let doc_pt = window_to_doc_point(STUDIO_CANVAS_KEY, ev.position);
            let mut handled = false;
            e_move.update(app, |this, tcx| {
                let Some(drag) = this.openpencil.drag.clone() else {
                    return;
                };
                handled = true;
                match drag {
                    StudioCanvasDrag::Pan { last_win_pt } => {
                        let dx = ev.position.x - last_win_pt.x;
                        let dy = ev.position.y - last_win_pt.y;
                        this.openpencil.pan.x += dx;
                        this.openpencil.pan.y += dy;
                        this.openpencil.drag = Some(StudioCanvasDrag::Pan {
                            last_win_pt: ev.position,
                        });
                        tcx.notify();
                    }
                    StudioCanvasDrag::Move {
                        node_id,
                        last_doc_pt,
                        undo_pushed,
                    } => {
                        if let Some(pt) = doc_pt {
                            let dx = pt.x - last_doc_pt.x;
                            let dy = pt.y - last_doc_pt.y;
                            if dx.abs() > 0.5 || dy.abs() > 0.5 {
                                this.studio_move_node(&node_id, dx, dy, !undo_pushed, tcx);
                                this.openpencil.drag = Some(StudioCanvasDrag::Move {
                                    node_id,
                                    last_doc_pt: pt,
                                    undo_pushed: true,
                                });
                                tcx.notify();
                            }
                        }
                    }
                    StudioCanvasDrag::Resize {
                        node_id,
                        corner,
                        start_doc_pt,
                        orig_w,
                        orig_h,
                        undo_pushed,
                    } => {
                        if let Some(pt) = doc_pt {
                            let dx = pt.x - start_doc_pt.x;
                            let dy = pt.y - start_doc_pt.y;
                            let new_w = if corner == 0 || corner == 2 {
                                (orig_w - dx).max(16.0)
                            } else {
                                (orig_w + dx).max(16.0)
                            };
                            let new_h = if corner == 0 || corner == 1 {
                                (orig_h - dy).max(16.0)
                            } else {
                                (orig_h + dy).max(16.0)
                            };
                            this.studio_resize_node(&node_id, new_w, new_h, !undo_pushed, tcx);
                            this.openpencil.drag = Some(StudioCanvasDrag::Resize {
                                node_id,
                                corner,
                                start_doc_pt,
                                orig_w,
                                orig_h,
                                undo_pushed: true,
                            });
                            tcx.notify();
                        }
                    }
                }
            });
            handled
        })
        .on_mouse_up(move |_, _, app| {
            let mut handled = false;
            e_up.update(app, |this, tcx| {
                if this.openpencil.drag.take().is_some() {
                    handled = true;
                    tcx.notify();
                }
            });
            handled
        })
        .child(canvas)
        .child(tool_dock);

    v_flex()
        .id("op-studio-center")
        .flex_1()
        .h_full()
        .overflow_hidden()
        .child(canvas_area)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(status_bar)
}

fn render_studio_right_rail(
    view: &OpenLarkAppView,
    resolved_nodes: &[openlark_core::openpencil::ResolvedOpNode],
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let st = &view.openpencil;
    let page_idx = st.active_page();

    let mut tabs = h_flex().w_full().gap(4.0).items_center();
    for (ti, (tab, key)) in [
        (OpInspectorTab::Design, "op.design_tab"),
        (OpInspectorTab::Code, "op.code"),
        (OpInspectorTab::Lint, "op.lint"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = st.right_tab == tab;
        let e_tab = entity.clone();
        tabs = tabs.child(studio_chip(
            ("op-right-tab", ti),
            t(locale, key),
            active,
            false,
            theme,
            move |app| {
                e_tab.update(app, |this, tcx| {
                    this.openpencil.right_tab = tab;
                    tcx.notify();
                });
            },
        ));
    }

    let mut rail = v_flex()
        .id("op-studio-right-rail")
        .w(280.0)
        .h_full()
        .p(10.0)
        .gap(10.0)
        .bg(theme.sidebar_bg)
        .overflow_hidden()
        .child(tabs)
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    match st.right_tab {
        OpInspectorTab::Design => {
            if let Some(ref sel_id) = st.selected_node_id {
                if let Some(rn) = resolved_nodes.iter().find(|n| &n.id == sel_id) {
                    let nid = sel_id.clone();
                    let e_dup = entity.clone();
                    let e_del = entity.clone();
                    let e_vis = entity.clone();
                    let e_lck = entity.clone();
                    let nid_vis = nid.clone();
                    let nid_lck = nid.clone();

                    let mut prop_col = v_flex()
                        .id("op-prop-inspector")
                        .w_full()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .child(
                                    text(format!("{} ({})", rn.name, rn.kind.as_str()))
                                        .size(12.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    h_flex()
                                        .gap(4.0)
                                        .child(studio_chip("op-prop-dup", "复制", false, false, theme, move |app| {
                                            e_dup.update(app, |this, tcx| {
                                                this.studio_duplicate_selected(tcx);
                                                tcx.notify();
                                            });
                                        }))
                                        .child(studio_chip("op-prop-del", "删除", false, false, theme, move |app| {
                                            e_del.update(app, |this, tcx| {
                                                this.studio_delete_selected(tcx);
                                                tcx.notify();
                                            });
                                        })),
                                ),
                        )
                        // Position & Size steppers
                        .child(render_prop_stepper(
                            "X",
                            rn.x.round() as i32,
                            "op-prop-x",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            |this, id, d, cx| {
                                this.studio_move_node(id, d, 0.0, true, cx);
                            },
                        ))
                        .child(render_prop_stepper(
                            "Y",
                            rn.y.round() as i32,
                            "op-prop-y",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            |this, id, d, cx| {
                                this.studio_move_node(id, 0.0, d, true, cx);
                            },
                        ))
                        .child(render_prop_stepper(
                            "W",
                            rn.width.round() as i32,
                            "op-prop-w",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            {
                                let h = rn.height;
                                let w = rn.width;
                                move |this, id, d, cx| {
                                    this.studio_resize_node(id, w + d, h, true, cx);
                                }
                            },
                        ))
                        .child(render_prop_stepper(
                            "H",
                            rn.height.round() as i32,
                            "op-prop-h",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            {
                                let w = rn.width;
                                let h = rn.height;
                                move |this, id, d, cx| {
                                    this.studio_resize_node(id, w, h + d, true, cx);
                                }
                            },
                        ))
                        .child(render_prop_stepper(
                            "圆角 R",
                            rn.corner_radius.round() as i32,
                            "op-prop-r",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            |this, id, d, cx| {
                                this.studio_adjust_corner_radius(id, d * 0.4, cx);
                            },
                        ));

                    // Fill swatches + hex input
                    let mut sw_row = h_flex().gap(5.0).flex_wrap().items_center();
                    for (si, (hex, _)) in OP_COLOR_SWATCHES.iter().enumerate() {
                        let e_sw = entity.clone();
                        let nid_sw = nid.clone();
                        let hex_s = *hex;
                        let col = parse_op_color(hex, 1.0).unwrap_or(theme.kit.accent);
                        sw_row = sw_row.child(
                            div()
                                .id(("op-prop-swatch", si))
                                .w(18.0)
                                .h(18.0)
                                .rounded(999.0)
                                .bg(col)
                                .border_1()
                                .border_color(theme.kit.border)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_sw.update(app, |this, tcx| {
                                        this.studio_update_fill(&nid_sw, hex_s, tcx);
                                        tcx.notify();
                                    });
                                }),
                        );
                    }
                    let fill_in = st.prop_fill_input.clone();
                    let e_fill = entity.clone();
                    let nid_fill = nid.clone();
                    prop_col = prop_col
                        .child(
                            text("填充颜色")
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(sw_row)
                        .child(
                            h_flex()
                                .gap(4.0)
                                .items_center()
                                .child(
                                    div().flex_1().child(
                                        Input::new("op-prop-fill-in", fill_in.clone())
                                            .theme(theme.kit),
                                    ),
                                )
                                .child(studio_chip("op-prop-fill-ok", "应用", false, false, theme, move |app| {
                                    let hex = fill_in.read(app).value().trim().to_string();
                                    if !hex.is_empty() {
                                        e_fill.update(app, |this, tcx| {
                                            this.studio_update_fill(&nid_fill, &hex, tcx);
                                            tcx.notify();
                                        });
                                    }
                                })),
                        );

                    // Text content + font size
                    let txt_in = st.prop_text_input.clone();
                    let e_txt = entity.clone();
                    let nid_txt = nid.clone();
                    prop_col = prop_col
                        .child(
                            text("文本 / 名称")
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            h_flex()
                                .gap(4.0)
                                .items_center()
                                .child(
                                    div().flex_1().child(
                                        Input::new("op-prop-txt-in", txt_in.clone())
                                            .theme(theme.kit),
                                    ),
                                )
                                .child(studio_chip("op-prop-txt-ok", "应用", false, false, theme, move |app| {
                                    let val = txt_in.read(app).value().to_string();
                                    e_txt.update(app, |this, tcx| {
                                        this.studio_update_text(&nid_txt, &val, tcx);
                                        tcx.notify();
                                    });
                                })),
                        )
                        .child(render_prop_stepper(
                            "字号",
                            rn.font_size.round() as i32,
                            "op-prop-fs",
                            theme,
                            entity.clone(),
                            nid.clone(),
                            |this, id, d, cx| {
                                this.studio_adjust_font_size(id, d * 0.2, cx);
                            },
                        ))
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(studio_chip(
                                    "op-prop-vis",
                                    if rn.visible { "隐藏图层" } else { "显示图层" },
                                    !rn.visible,
                                    false,
                                    theme,
                                    move |app| {
                                        e_vis.update(app, |this, tcx| {
                                            this.studio_toggle_visible(&nid_vis, tcx);
                                            tcx.notify();
                                        });
                                    },
                                ))
                                .child(studio_chip(
                                    "op-prop-lck",
                                    if rn.locked { "解锁" } else { "锁定" },
                                    rn.locked,
                                    false,
                                    theme,
                                    move |app| {
                                        e_lck.update(app, |this, tcx| {
                                            this.studio_toggle_locked(&nid_lck, tcx);
                                            tcx.notify();
                                        });
                                    },
                                )),
                        );

                    rail = rail.child(prop_col);
                }
            } else {
                rail = rail.child(
                    text("点击画布或左侧图层选中节点以编辑位置、尺寸、填充、圆角与文本。")
                        .size(11.5)
                        .color(theme.kit.text_muted),
                );
            }
        }
        OpInspectorTab::Code => {
            let code = export_op_code(&st.doc, page_idx, st.code_target);
            let mut tgt_row = h_flex().gap(4.0).flex_wrap().items_center();
            for (ti, (tgt, lbl)) in [
                (OpCodeTarget::HtmlTailwind, "HTML"),
                (OpCodeTarget::ReactJsx, "React"),
                (OpCodeTarget::CssVariables, "CSS"),
                (OpCodeTarget::ArkTs, "ArkTS"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = st.code_target == tgt;
                let e_t = entity.clone();
                tgt_row = tgt_row.child(studio_chip(
                    ("op-studio-code-tgt", ti),
                    lbl,
                    active,
                    false,
                    theme,
                    move |app| {
                        e_t.update(app, |this, tcx| {
                            this.openpencil.code_target = tgt;
                            tcx.notify();
                        });
                    },
                ));
            }
            let snippet: String = code.lines().take(28).collect::<Vec<_>>().join("\n");
            rail = rail.child(tgt_row).child(
                div()
                    .id("op-studio-code-pre")
                    .w_full()
                    .flex_1()
                    .p(8.0)
                    .rounded(6.0)
                    .bg(if dark {
                        Color::rgb_u8(0x14, 0x16, 0x1B)
                    } else {
                        theme.canvas_bg
                    })
                    .border_1()
                    .border_color(theme.kit.border)
                    .child(text(snippet).size(10.5).color(theme.kit.text_primary)),
            );
        }
        OpInspectorTab::Lint => {
            let issues = lint_op_document(&st.doc, page_idx);
            let mut list = v_flex().id("op-studio-lint-list").w_full().gap(6.0);
            if issues.is_empty() {
                list = list.child(
                    text("✓ 当前页面无设计规范告警")
                        .size(12.0)
                        .weight(500)
                        .color(Color::rgb_u8(0x00, 0xB4, 0x2A)),
                );
            } else {
                for (li, issue) in issues.iter().take(16).enumerate() {
                    let sev_col = match issue.severity {
                        OpLintSeverity::Error => Color::rgb_u8(0xF5, 0x4A, 0x45),
                        OpLintSeverity::Warning => Color::rgb_u8(0xFF, 0x7D, 0x00),
                        OpLintSeverity::Info => theme.kit.accent,
                    };
                    let nid = issue.node_id.clone();
                    let e_sel = entity.clone();
                    list = list.child(
                        v_flex()
                            .id(("op-studio-lint-item", li))
                            .w_full()
                            .p(7.0)
                            .gap(2.0)
                            .rounded(6.0)
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_sel.update(app, |this, tcx| {
                                    this.studio_select_node(Some(nid.clone()), tcx);
                                    this.openpencil.right_tab = OpInspectorTab::Design;
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(format!("[{}]", issue.rule))
                                    .size(10.5)
                                    .weight(700)
                                    .color(sev_col),
                            )
                            .child(
                                text(issue.message.clone())
                                    .size(11.0)
                                    .color(theme.kit.text_primary),
                            ),
                    );
                }
            }
            rail = rail.child(list);
        }
    }

    // Bottom Built-in Harness Prompt Box (Built-in Harness ONLY per #39)
    let prompt_in = st.harness_prompt_input.clone();
    let e_gen = entity.clone();
    let e_cfg = entity;
    rail = rail
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .id("op-studio-harness-box")
                .w_full()
                .gap(6.0)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .gap(4.0)
                                .items_center()
                                .child(icons::sparkles(13.0, theme.kit.accent))
                                .child(
                                    text(t(locale, "op.harness_short"))
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(studio_chip("op-studio-harness-cfg-link", "配置", false, false, theme, move |app| {
                            e_cfg.update(app, |this, tcx| {
                                this.openpencil.harness_modal_open =
                                    !this.openpencil.harness_modal_open;
                                tcx.notify();
                            });
                        })),
                )
                .child(
                    Input::new("op-studio-harness-prompt", prompt_in.clone()).theme(theme.kit),
                )
                .child(
                    Button::new("op-studio-harness-run", t(locale, "op.harness_generate"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let p = prompt_in.read(app).value().to_string();
                            e_gen.update(app, |this, tcx| {
                                this.studio_generate_with_builtin_harness(&p, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        );

    rail
}

fn collect_layers(
    nodes: &[OpNode],
    depth: usize,
    out: &mut Vec<(usize, String, String, String, bool, bool)>,
) {
    for n in nodes {
        out.push((
            depth,
            n.id.clone(),
            n.display_name().to_string(),
            n.node_type.as_str().to_string(),
            n.visible,
            n.locked,
        ));
        collect_layers(&n.children, depth + 1, out);
    }
}

fn kind_badge(kind: &str) -> &'static str {
    match kind {
        "frame" => "▣",
        "text" => "T",
        "ellipse" => "○",
        "line" => "╱",
        "path" => "✎",
        _ => "□",
    }
}

fn render_prop_stepper(
    label: &str,
    value: i32,
    id_prefix: &'static str,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    node_id: String,
    apply: impl Fn(&mut OpenLarkAppView, &str, f32, &mut Context<OpenLarkAppView>) + Clone + 'static,
) -> Div {
    let e_dn = entity.clone();
    let e_up = entity;
    let id_dn = node_id.clone();
    let id_up = node_id;
    let apply_dn = apply.clone();
    let apply_up = apply;

    h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            text(label.to_string())
                .size(11.0)
                .color(theme.kit.text_secondary),
        )
        .child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(studio_chip(
                    (id_prefix, 0usize),
                    "-10",
                    false,
                    false,
                    theme,
                    move |app| {
                        e_dn.update(app, |this, tcx| {
                            apply_dn(this, &id_dn, -10.0, tcx);
                            tcx.notify();
                        });
                    },
                ))
                .child(
                    text(format!("{value}"))
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(studio_chip(
                    (id_prefix, 1usize),
                    "+10",
                    false,
                    false,
                    theme,
                    move |app| {
                        e_up.update(app, |this, tcx| {
                            apply_up(this, &id_up, 10.0, tcx);
                            tcx.notify();
                        });
                    },
                )),
        )
}

fn studio_chip(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    touch: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .min_h(if touch { 44.0 } else { 26.0 })
        .px(if touch { 12.0 } else { 8.0 })
        .items_center()
        .justify_center()
        .rounded(5.0)
        .border_1()
        .border_color(if active {
            theme.kit.accent
        } else {
            theme.kit.border
        })
        .bg(if active {
            theme.active_bg
        } else {
            theme.canvas_bg
        })
        .cursor_pointer()
        .hover(|s| s.bg(theme.hover_bg))
        .on_click(move |_, _, app| on_click(app))
        .child(
            text(label.to_string())
                .size(if touch { 12.5 } else { 11.5 })
                .weight(if active { 600 } else { 400 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_primary
                }),
        )
}
