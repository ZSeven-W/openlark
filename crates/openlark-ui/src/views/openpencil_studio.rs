//! OpenPencil Studio (`NavModule::Design`) — Pro Mode vector design editor.
//!
//! Strictly Pro Mode ONLY (no beginner/lobby/mode-switcher) and Built-in Harness ONLY
//! (no external CLI agents or external desktop MCP bridges).

use std::collections::HashMap;

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::model::NavModule;
use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, export_op_code, lint_op_document, render_op_to_svg,
    OpCodeTarget, OpCornerRadius, OpDocument, OpFill, OpLintIssue, OpLintSeverity, OpNode,
    OpNodeKind, OpSize, OpStroke, OpTemplateKind, OpVariable,
};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind};
use crate::i18n::t;
use crate::icons;
use crate::theme::OpenLarkTheme;
mod assistant;
mod canvas;
mod chrome;
mod inspector;
mod layers;
mod workspace;

use crate::views::editor_menu::EditorMenu;
use crate::views::op_canvas::{
    get_canvas_geometry, parse_op_color, OpCanvasTransform, OpSceneCanvas,
};
pub use crate::views::op_drag::CanvasDrag as StudioCanvasDrag;
use crate::views::openpencil_embed::{
    create_blank_op_doc, generate_op_doc_with_builtin_harness, serialize_block_op_doc,
    template_label, BuiltinHarnessConfig, OpenPencilEmbedBlockState, ALL_TEMPLATE_CHOICES,
    OP_COLOR_SWATCHES,
};
use chrome::studio_chip;
pub(crate) use chrome::tool_icon;
pub use workspace::render_openpencil_studio_view;
pub(crate) use layers::layer_icon;

pub(super) const STUDIO_CANVAS_KEY: &str = "studio-main";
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpInspectorTab {
    #[default]
    Design,
    Code,
    Lint,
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
    pub(crate) auto_fit: bool,
    pub(crate) linked_scroll_y: f32,
    pub(crate) layer_scroll_y: f32,
    pub pan: Point2D,
    pub drag: Option<StudioCanvasDrag>,
    pub undo_stack: Vec<OpDocument>,
    pub redo_stack: Vec<OpDocument>,
    /// `(doc_id, block_id)` when opened from a Cloud Doc `BlockKind::OpenPencil` block.
    pub linked_doc_block: Option<(u64, u64)>,
    /// Index of the linked block among the doc's OpenPencil blocks. Block ids are
    /// re-assigned whenever a doc is re-parsed, so this locates the block when the
    /// linked doc is no longer the active one.
    pub(crate) linked_block_ordinal: usize,
    /// An embed drag updated a block without refreshing the snapshot yet.
    pub(crate) embed_sync_pending: bool,
    pub harness: BuiltinHarnessConfig,
    pub(super) design_request: Option<super::op_harness::PendingDesign>,
    pub layers_hidden: bool,
    pub inspector_open: bool,
    pub variables_open: bool,
    pub assistant_open: Option<bool>,
    pub shape_tool: OpStudioTool,
    pub collapsed_layers: std::collections::HashSet<(usize, String)>,
    inspector_scroll_y: f32,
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
        let harness_prompt_input =
            app.new_entity(|_| InputState::new("").with_placeholder("描述要生成或修改的设计…"));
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
            auto_fit: true,
            linked_scroll_y: 0.0,
            layer_scroll_y: 0.0,
            pan: Point2D::new(48.0, 48.0),
            drag: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            linked_doc_block: None,
            linked_block_ordinal: 0,
            embed_sync_pending: false,
            harness,
            design_request: None,
            layers_hidden: false,
            inspector_open: false,
            variables_open: false,
            assistant_open: None,
            shape_tool: OpStudioTool::Rect,
            collapsed_layers: Default::default(),
            inspector_scroll_y: 0.0,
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

    // Freeze the transform that was actually painted before dragging or zooming.
    fn begin_manual_view(&mut self) {
        if self.auto_fit {
            if let Some((_, tr)) = get_canvas_geometry(STUDIO_CANVAS_KEY) {
                self.zoom = tr.zoom;
                self.pan = tr.pan;
            }
            self.auto_fit = false;
        }
    }

    fn zoom_by(&mut self, factor: f32) {
        self.begin_manual_view();
        let next = (self.zoom * factor).clamp(0.001, 4.0);
        if let Some((viewport, _)) = get_canvas_geometry(STUDIO_CANVAS_KEY) {
            let center = viewport.size * 0.5;
            self.pan = center - (center - self.pan) * (next / self.zoom);
        }
        self.zoom = next;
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
        let ordinal = self.openpencil.linked_block_ordinal;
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
            if let Some(b) = blocks
                .iter_mut()
                .filter(|b| b.kind == BlockKind::OpenPencil)
                .nth(ordinal)
            {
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
            self.main_scroll_y = self.openpencil.linked_scroll_y;
            let msg = t(self.admin_extras.locale, "op.toast_synced");
            self.push_toast(msg, ToastKind::Success, cx);
        }
    }

    pub fn studio_select_node(&mut self, node_id: Option<String>, cx: &mut Context<Self>) {
        self.openpencil.inspector_open = node_id.is_some();
        self.openpencil.inspector_scroll_y = 0.0;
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
        self.openpencil.collapsed_layers.clear();
        self.openpencil.active_page_idx = 0;
        self.openpencil.inspector_open = false;
        self.openpencil.selected_node_id = None;
        self.openpencil.template_menu_open = false;
        self.studio_fit_canvas();
        self.sync_studio_to_linked_doc_block(cx);
        let locale = self.admin_extras.locale;
        self.push_toast(
            &t(locale, "op.toast_new").replace("{name}", template_label(template, locale)),
            ToastKind::Success,
            cx,
        );
    }

    pub fn studio_fit_canvas(&mut self) {
        self.openpencil.auto_fit = true;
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
                let mut f =
                    OpNode::frame(format!("frame-{seq}"), format!("Frame {seq}"), 320.0, 200.0);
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
                t(self.admin_extras.locale, "op.text_hint"),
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
        // Continuous drags sync the linked doc block once, on release.
        if ok && record_undo {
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
        // Continuous drags sync the linked doc block once, on release.
        if ok && record_undo {
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    pub fn studio_update_fill(&mut self, node_id: &str, hex: &str, cx: &mut Context<Self>) -> bool {
        let page = self.openpencil.active_page();
        self.studio_push_undo();
        let ok = self.openpencil.doc.update_node_fill(page, node_id, hex);
        if ok {
            let fill = self.openpencil.prop_fill_input.clone();
            cx.update_entity(&fill, |input, cx| {
                input.set_value(hex);
                cx.notify();
            });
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
        let ok = if let Some(n) = self.openpencil.doc.find_node_mut(page, node_id) {
            if n.node_type == OpNodeKind::Text {
                n.content = Some(content.to_owned());
            } else {
                n.name = Some(content.to_owned());
            }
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
            self.openpencil.inspector_open = false;
            self.openpencil.selected_node_id = None;
            self.sync_studio_to_linked_doc_block(cx);
        }
        ok
    }

    fn refresh_selection(&mut self, cx: &mut Context<Self>) {
        let st = &self.openpencil;
        let id = st
            .selected_node_id
            .clone()
            .filter(|id| st.doc.find_node(st.active_page(), id).is_some());
        self.studio_select_node(id, cx);
    }

    pub fn studio_undo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(prev) = self.openpencil.undo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.openpencil.doc, prev);
        self.openpencil.redo_stack.push(cur);
        self.refresh_selection(cx);
        self.sync_studio_to_linked_doc_block(cx);
        true
    }

    pub fn studio_redo(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(next) = self.openpencil.redo_stack.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut self.openpencil.doc, next);
        self.openpencil.undo_stack.push(cur);
        self.refresh_selection(cx);
        self.sync_studio_to_linked_doc_block(cx);
        true
    }

    pub fn studio_import_op(
        &mut self,
        raw_input: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let locale = self.admin_extras.locale;
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return Err(t(locale, "op.err_import_empty").to_owned());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let json_src = if !trimmed.starts_with('{') && std::path::Path::new(trimmed).is_file() {
            std::fs::read_to_string(trimmed)
                .map_err(|e| format!("{} `{trimmed}`: {e}", t(locale, "op.err_import_read")))?
        } else {
            trimmed.to_string()
        };
        #[cfg(target_arch = "wasm32")]
        let json_src = trimmed.to_string();

        let imported = OpDocument::from_op_json(&json_src)?;
        let count = imported.total_node_count();
        self.studio_push_undo();
        self.openpencil.doc = imported;
        self.openpencil.collapsed_layers.clear();
        self.openpencil.active_page_idx = 0;
        self.openpencil.inspector_open = false;
        self.openpencil.selected_node_id = None;
        self.openpencil.import_modal_open = false;
        self.studio_fit_canvas();
        self.sync_studio_to_linked_doc_block(cx);
        self.push_toast(
            &t(locale, "op.toast_imported").replace("{n}", &count.to_string()),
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
        let msg = t(self.admin_extras.locale, "op.toast_op").replace("{n}", &json.len().to_string());
        self.push_toast(
            &msg,
            ToastKind::Success,
            cx,
        );
        json
    }

    pub fn studio_export_svg(&mut self, cx: &mut Context<Self>) -> String {
        let page = self.openpencil.active_page();
        let svg = render_op_to_svg(&self.openpencil.doc, page);
        self.openpencil.last_svg_export = Some(svg.clone());
        let msg = t(self.admin_extras.locale, "op.toast_svg").replace("{n}", &svg.len().to_string());
        self.push_toast(
            &msg,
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
        let saved = t(self.admin_extras.locale, "settings.saved").to_owned();
        self.openpencil.harness.last_status = saved.clone();
        self.push_toast(&saved, ToastKind::Success, cx);
    }

    pub fn studio_generate_with_builtin_harness(&mut self, prompt: &str, cx: &mut Context<Self>) {
        let page = self.openpencil.active_page();
        if prompt.trim().is_empty() {
            return;
        }
        if self.openpencil.harness.ready() {
            let current = self.openpencil.doc.clone();
            if self.start_design_request(None, prompt, &current, page, cx) {
                return;
            }
        }
        let (generated, status) = generate_op_doc_with_builtin_harness(
            prompt,
            &self.openpencil.doc,
            page,
            &self.openpencil.harness,
            self.admin_extras.locale,
        );
        self.apply_studio_design(generated, status, cx);
    }

    pub(super) fn apply_studio_design(
        &mut self,
        generated: OpDocument,
        status: String,
        cx: &mut Context<Self>,
    ) {
        self.studio_push_undo();
        self.openpencil.doc = generated;
        self.openpencil.collapsed_layers.clear();
        self.openpencil.inspector_open = false;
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
