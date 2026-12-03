//! Cloud Doc embedded OpenPencil (`.op`) live vector block:
//! - Slash menu (`/op`, `/openpencil`, `/design`, `/设计`) & toolbar "插入设计稿"
//! - Template picker (Blank + 5 starter templates)
//! - Live interactive `OpSceneCanvas` (click select via `hit_test`, drag move, corner resize,
//!   inline text edit, color swatch fill, duplicate, delete, undo/redo)
//! - Block toolbar: page switcher, Canvas / Code / Lint views, Import `.op` (JSON or native file path),
//!   Export SVG, Built-in Harness prompt-to-design, and "在 OpenPencil 中编辑" (syncs live with Studio).

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::MouseButton;
use openlark_core::model::NavModule;
use openlark_core::openpencil::{
    compute_scene_rects, create_starter_op_doc, export_op_code, lint_op_document,
    render_op_to_svg, OpCodeTarget, OpCornerRadius, OpDocument, OpFill, OpLayout, OpLintIssue,
    OpLintSeverity, OpNode, OpPadding, OpSize, OpStroke, OpTemplateKind, OpVariable,
};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{BlockKind, DocBlock};
use crate::i18n::t;
use crate::icons;
use crate::theme::OpenLarkTheme;
use crate::views::op_canvas::{
    get_canvas_geometry, hit_test_resize_handle, parse_op_color, window_to_doc_point,
    OpSceneCanvas,
};

pub const OP_COLOR_SWATCHES: [(&str, &str); 8] = [
    ("#3370FF", "主色"),
    ("#1F2329", "墨黑"),
    ("#FFFFFF", "纯白"),
    ("#F5F6F7", "浅灰"),
    ("#00B42A", "成功绿"),
    ("#FF7D00", "活力橙"),
    ("#F54A45", "警示红"),
    ("#7C3AED", "创意紫"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenPencilEmbedViewMode {
    #[default]
    Canvas,
    Code,
    Lint,
}

#[derive(Debug, Clone)]
pub enum EmbedNodeDrag {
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
}

#[derive(Debug, Clone)]
pub struct OpenPencilEmbedBlockState {
    pub page_idx: usize,
    pub view_mode: OpenPencilEmbedViewMode,
    pub code_target: OpCodeTarget,
    pub selected_node_id: Option<String>,
    pub hovered_node_id: Option<String>,
    pub zoom_scale: f32,
    pub template_picker_open: bool,
    pub import_panel_open: bool,
    pub harness_bar_open: bool,
    pub drag: Option<EmbedNodeDrag>,
    pub local_undo: Vec<String>,
    pub local_redo: Vec<String>,
    pub last_svg_export: Option<String>,
}

impl Default for OpenPencilEmbedBlockState {
    fn default() -> Self {
        Self {
            page_idx: 0,
            view_mode: OpenPencilEmbedViewMode::Canvas,
            code_target: OpCodeTarget::HtmlTailwind,
            selected_node_id: None,
            hovered_node_id: None,
            zoom_scale: 1.0,
            template_picker_open: false,
            import_panel_open: false,
            harness_bar_open: false,
            drag: None,
            local_undo: Vec::new(),
            local_redo: Vec::new(),
            last_svg_export: None,
        }
    }
}

/// Built-in OpenLark AI Harness configuration (strictly built-in — no external CLI/MCP bridges).
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltinHarnessConfig {
    pub api_base_url: String,
    pub model: String,
    pub api_key: String,
    pub temperature: f32,
    pub system_prompt: String,
    pub last_status: String,
}

impl Default for BuiltinHarnessConfig {
    fn default() -> Self {
        Self {
            api_base_url: "http://127.0.0.1:8080/api/ai/harness".to_string(),
            model: "openlark-design-v1".to_string(),
            api_key: String::new(),
            temperature: 0.3,
            system_prompt: "使用 OpenLark 设计变量生成结构清晰、无障碍合规的 OpenPencil (.op) 设计稿。"
                .to_string(),
            last_status: "内置 Harness 就绪（本地确定性引擎 + 可配置 API）".to_string(),
        }
    }
}

/// Creates a clean blank `.op` document containing a single white artboard frame.
pub fn create_blank_op_doc(name: &str) -> OpDocument {
    let mut doc = OpDocument::new(name);
    doc.set_variable("primary", OpVariable::color("#3370FF"));
    doc.set_variable("canvas", OpVariable::color("#FFFFFF"));
    doc.set_variable("surface", OpVariable::color("#F5F6F7"));
    doc.set_variable("border", OpVariable::color("#DEE0E3"));
    doc.set_variable("text", OpVariable::color("#1F2329"));

    let mut frame = OpNode::frame("artboard-1", "Artboard 1", 480.0, 280.0);
    frame.x = Some(24.0);
    frame.y = Some(24.0);
    frame.corner_radius = Some(OpCornerRadius::Uniform(12.0));
    frame.fill = vec![OpFill::solid("$canvas")];
    frame.stroke = Some(OpStroke::solid("$border", 1.0));
    let mut heading = OpNode::text("blank-title", "Heading", "Untitled Design", 18.0, "$text");
    heading.x = Some(24.0);
    heading.y = Some(24.0);
    heading.font_weight = Some(600);
    frame.children.push(heading);
    let _ = doc.add_node(0, None, frame);
    doc
}

/// Parses a Cloud Doc `BlockKind::OpenPencil` payload into an `OpDocument`.
/// Accepts canonical `.op` JSON directly, or an optional wrapper `{"doc": ...}`.
pub fn parse_block_op_doc(raw: &str) -> OpDocument {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return create_starter_op_doc(OpTemplateKind::UiCard);
    }
    if let Ok(doc) = OpDocument::from_op_json(trimmed) {
        return doc;
    }
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(inner) = val.get("doc") {
            if let Ok(doc) = serde_json::from_value::<OpDocument>(inner.clone()) {
                return doc;
            }
        }
    }
    create_starter_op_doc(OpTemplateKind::UiCard)
}

/// Serializes an `OpDocument` into canonical compact `.op` JSON for lossless block & Markdown persistence.
pub fn serialize_block_op_doc(doc: &OpDocument) -> String {
    doc.to_op_json_compact()
        .unwrap_or_else(|_| BlockKind::OpenPencil.default_payload().to_string())
}

/// Generates or refines an `OpDocument` using OpenLark's Built-in Harness
/// (deterministic offline synthesis with full design-token hygiene, compatible with wasm32 & OHOS).
pub fn generate_op_doc_with_builtin_harness(
    prompt: &str,
    current: &OpDocument,
    page_idx: usize,
    cfg: &BuiltinHarnessConfig,
) -> (OpDocument, String) {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return (
            current.clone(),
            "请输入设计描述提示词（例如：登录卡片 / 仪表盘 / 系统架构图）".to_string(),
        );
    }
    let low = trimmed.to_ascii_lowercase();

    // Incremental refinement mode when prompt asks to add a node/button/card
    if low.contains("add ")
        || trimmed.contains("添加")
        || trimmed.contains("新增")
        || trimmed.contains("加一个")
    {
        let mut updated = current.clone();
        let next_idx = updated.total_node_count() + 1;
        let label: String = trimmed.chars().take(28).collect();
        let mut badge = OpNode::frame(
            format!("harness-node-{next_idx}"),
            format!("AI Element {next_idx}"),
            220.0,
            44.0,
        );
        badge.x = Some(40.0 + ((next_idx % 4) as f32) * 28.0);
        badge.y = Some(40.0 + ((next_idx % 4) as f32) * 24.0);
        badge.corner_radius = Some(OpCornerRadius::Uniform(10.0));
        badge.padding = Some(OpPadding::Pair(10.0, 14.0));
        badge.layout = Some(OpLayout::Horizontal);
        badge.fill = vec![OpFill::solid("#3370FF")];
        let mut txt = OpNode::text(
            format!("harness-text-{next_idx}"),
            "Generated Label",
            label,
            13.0,
            "#FFFFFF",
        );
        txt.font_weight = Some(600);
        badge.children.push(txt);
        let p = page_idx.min(updated.pages.len().saturating_sub(1));
        let _ = updated.add_node(p, None, badge);
        return (
            updated,
            format!("内置 Harness ({}) 已追加新节点", cfg.model),
        );
    }

    // Template-guided synthesis for rich, clean scenes
    let mut doc = if low.contains("login")
        || low.contains("auth")
        || trimmed.contains("登录")
        || trimmed.contains("注册")
    {
        let mut d = create_blank_op_doc("Login Form");
        if let Some(p) = d.pages.first_mut() {
            p.children.clear();
        }
        let mut card = OpNode::frame("auth-card", "Login Card", 360.0, 290.0);
        card.x = Some(32.0);
        card.y = Some(24.0);
        card.layout = Some(OpLayout::Vertical);
        card.gap = Some(14.0);
        card.padding = Some(OpPadding::Uniform(24.0));
        card.corner_radius = Some(OpCornerRadius::Uniform(14.0));
        card.fill = vec![OpFill::solid("$canvas")];
        card.stroke = Some(OpStroke::solid("$border", 1.0));

        let mut title = OpNode::text("auth-title", "Title", "OpenLark 账号登录", 20.0, "$text");
        title.font_weight = Some(700);
        let mut email = OpNode::frame("auth-email", "Email Input", 312.0, 38.0);
        email.width = Some(OpSize::FillContainer(None));
        email.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        email.padding = Some(OpPadding::Pair(9.0, 12.0));
        email.fill = vec![OpFill::solid("$surface")];
        email.stroke = Some(OpStroke::solid("$border", 1.0));
        email
            .children
            .push(OpNode::text("auth-email-ph", "Email Text", "name@company.com", 13.0, "$text"));

        let mut pass = OpNode::frame("auth-pass", "Password Input", 312.0, 38.0);
        pass.width = Some(OpSize::FillContainer(None));
        pass.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        pass.padding = Some(OpPadding::Pair(9.0, 12.0));
        pass.fill = vec![OpFill::solid("$surface")];
        pass.stroke = Some(OpStroke::solid("$border", 1.0));
        pass
            .children
            .push(OpNode::text("auth-pass-ph", "Password Text", "••••••••••••", 13.0, "$text"));

        let mut cta = OpNode::frame("auth-cta", "Submit Button", 312.0, 40.0);
        cta.width = Some(OpSize::FillContainer(None));
        cta.corner_radius = Some(OpCornerRadius::Uniform(8.0));
        cta.padding = Some(OpPadding::Pair(10.0, 16.0));
        cta.fill = vec![OpFill::solid("$primary")];
        let mut cta_txt = OpNode::text("auth-cta-lbl", "Submit Label", "立即登录", 14.0, "#FFFFFF");
        cta_txt.font_weight = Some(600);
        cta.children.push(cta_txt);

        card.children = vec![title, email, pass, cta];
        let _ = d.add_node(0, None, card);
        d
    } else if low.contains("mobile")
        || low.contains("app")
        || trimmed.contains("移动")
        || trimmed.contains("手机")
        || trimmed.contains("鸿蒙")
    {
        create_starter_op_doc(OpTemplateKind::MobileScreen)
    } else if low.contains("hero")
        || low.contains("landing")
        || trimmed.contains("官网")
        || trimmed.contains("首页")
    {
        create_starter_op_doc(OpTemplateKind::LandingHero)
    } else if low.contains("arch")
        || low.contains("diagram")
        || trimmed.contains("架构")
        || trimmed.contains("系统")
        || trimmed.contains("流程")
    {
        create_starter_op_doc(OpTemplateKind::ArchitectureDiagram)
    } else if low.contains("kit")
        || low.contains("component")
        || trimmed.contains("组件")
        || trimmed.contains("按钮")
    {
        create_starter_op_doc(OpTemplateKind::ComponentKit)
    } else {
        let mut d = create_starter_op_doc(OpTemplateKind::UiCard);
        let short_title: String = trimmed.chars().take(26).collect();
        d.name = short_title.clone();
        d.update_node_text(0, "card-title", &short_title);
        d
    };

    if doc.name.trim().is_empty() {
        doc.name = trimmed.chars().take(26).collect();
    }
    let count = doc.total_node_count();
    (
        doc,
        format!("内置 Harness ({}) 已生成 {count} 个矢量节点", cfg.model),
    )
}

pub fn template_label(kind: Option<OpTemplateKind>) -> &'static str {
    match kind {
        None => "空白画布",
        Some(OpTemplateKind::UiCard) => "指标卡片",
        Some(OpTemplateKind::MobileScreen) => "移动端页面",
        Some(OpTemplateKind::LandingHero) => "产品首屏",
        Some(OpTemplateKind::ArchitectureDiagram) => "架构图",
        Some(OpTemplateKind::ComponentKit) => "组件库",
    }
}

pub const ALL_TEMPLATE_CHOICES: [Option<OpTemplateKind>; 6] = [
    None,
    Some(OpTemplateKind::UiCard),
    Some(OpTemplateKind::MobileScreen),
    Some(OpTemplateKind::LandingHero),
    Some(OpTemplateKind::ArchitectureDiagram),
    Some(OpTemplateKind::ComponentKit),
];

// ---------------------------------------------------------------------------
// Extension methods on `OpenLarkAppView` for Cloud Doc OpenPencil Blocks
// ---------------------------------------------------------------------------

impl OpenLarkAppView {
    /// Ensures embed state exists for `block_id`.
    pub fn openpencil_embed_state(&self, block_id: u64) -> OpenPencilEmbedBlockState {
        self.openpencil
            .embed_blocks
            .get(&block_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Inserts a new `BlockKind::OpenPencil` block into the active Cloud Doc.
    pub fn insert_openpencil_block(
        &mut self,
        template: Option<OpTemplateKind>,
        open_picker: bool,
        cx: &mut Context<Self>,
    ) -> u64 {
        let after_id = self
            .active_block_id
            .or_else(|| self.doc_blocks.last().map(|b| b.id));
        self.insert_block_after(after_id, BlockKind::OpenPencil, None, cx);
        let bid = self
            .active_block_id
            .or_else(|| self.doc_blocks.last().map(|b| b.id))
            .unwrap_or(1);
        let doc = match template {
            Some(k) => create_starter_op_doc(k),
            None => create_blank_op_doc("Untitled Design"),
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == bid) {
            b.text = serialize_block_op_doc(&doc);
            b.code_lang = "openpencil".to_string();
            b.caret = b.text.len();
        }
        let st = self.openpencil.embed_blocks.entry(bid).or_default();
        st.page_idx = 0;
        st.selected_node_id = None;
        st.template_picker_open = open_picker;
        self.sync_doc_blocks_to_snapshot(cx);
        self.push_toast(
            &format!("已插入 OpenPencil 设计稿（{}）", template_label(template)),
            ToastKind::Success,
            cx,
        );
        bid
    }

    fn mutate_openpencil_block<F>(
        &mut self,
        block_id: u64,
        record_undo: bool,
        cx: &mut Context<Self>,
        f: F,
    ) -> bool
    where
        F: FnOnce(&mut OpDocument, usize) -> bool,
    {
        let Some(pos) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return false;
        };
        let old_raw = self.doc_blocks[pos].text.clone();
        let mut op_doc = parse_block_op_doc(&old_raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(op_doc.pages.len().saturating_sub(1));

        if !f(&mut op_doc, page_idx) {
            return false;
        }

        if record_undo {
            self.push_doc_undo();
            let st = self.openpencil.embed_blocks.entry(block_id).or_default();
            st.local_undo.push(old_raw);
            if st.local_undo.len() > 40 {
                st.local_undo.remove(0);
            }
            st.local_redo.clear();
        }

        let new_raw = serialize_block_op_doc(&op_doc);
        if let Some(b) = self.doc_blocks.get_mut(pos) {
            b.text = new_raw;
            b.caret = b.text.len();
        }
        self.sync_doc_blocks_to_snapshot(cx);
        true
    }

    pub fn openpencil_block_apply_template(
        &mut self,
        block_id: u64,
        template: Option<OpTemplateKind>,
        cx: &mut Context<Self>,
    ) {
        let new_doc = match template {
            Some(k) => create_starter_op_doc(k),
            None => create_blank_op_doc("Untitled Design"),
        };
        let changed = self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = new_doc;
            true
        });
        if changed {
            let st = self.openpencil.embed_blocks.entry(block_id).or_default();
            st.page_idx = 0;
            st.selected_node_id = None;
            st.template_picker_open = false;
            self.push_toast(
                &format!("已应用设计模板：{}", template_label(template)),
                ToastKind::Success,
                cx,
            );
        }
    }

    pub fn openpencil_block_select_node(
        &mut self,
        block_id: u64,
        node_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let selected_text = node_id.as_deref().and_then(|nid| {
            let b = self.doc_blocks.iter().find(|b| b.id == block_id)?;
            let doc = parse_block_op_doc(&b.text);
            let p = self
                .openpencil
                .embed_blocks
                .get(&block_id)
                .map(|s| s.page_idx)
                .unwrap_or(0)
                .min(doc.pages.len().saturating_sub(1));
            let node = doc.find_node(p, nid)?;
            Some(
                node.content
                    .clone()
                    .or_else(|| node.name.clone())
                    .unwrap_or_default(),
            )
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.selected_node_id = node_id;
        if let Some(txt) = selected_text {
            let inp_handle = self.openpencil.embed_text_input.clone();
            cx.update_entity(&inp_handle, |inp, icx| {
                inp.set_value(txt);
                icx.notify();
            });
        }
    }

    pub fn openpencil_block_hit_test_click(
        &mut self,
        block_id: u64,
        doc_x: f32,
        doc_y: f32,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())?;
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        let hit = doc.hit_test(page_idx, doc_x, doc_y);
        self.openpencil_block_select_node(block_id, hit.clone(), cx);
        hit
    }

    pub fn openpencil_block_move_node(
        &mut self,
        block_id: u64,
        node_id: &str,
        dx: f32,
        dy: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        self.mutate_openpencil_block(block_id, record_undo, cx, |doc, p| {
            doc.move_node(p, &nid, dx, dy)
        })
    }

    pub fn openpencil_block_resize_node(
        &mut self,
        block_id: u64,
        node_id: &str,
        w: f32,
        h: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        self.mutate_openpencil_block(block_id, record_undo, cx, |doc, p| {
            doc.resize_node(p, &nid, w.max(12.0), h.max(12.0))
        })
    }

    pub fn openpencil_block_update_text(
        &mut self,
        block_id: u64,
        node_id: &str,
        content: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        let text_val = content.to_string();
        self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            if doc.update_node_text(p, &nid, &text_val) {
                true
            } else if let Some(n) = doc.find_node_mut(p, &nid) {
                n.name = Some(text_val);
                true
            } else {
                false
            }
        })
    }

    pub fn openpencil_block_update_fill(
        &mut self,
        block_id: u64,
        node_id: &str,
        hex: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        let color = hex.to_string();
        self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            doc.update_node_fill(p, &nid, &color)
        })
    }

    pub fn openpencil_block_delete_selected(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(nid) = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .and_then(|s| s.selected_node_id.clone())
        else {
            return false;
        };
        let deleted = self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            doc.delete_node(p, &nid)
        });
        if deleted {
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.selected_node_id = None;
            }
        }
        deleted
    }

    pub fn openpencil_block_duplicate_selected(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let nid = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .and_then(|s| s.selected_node_id.clone())?;
        let mut new_id = None;
        let ok = self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            if let Some(dup) = doc.duplicate_node(p, &nid) {
                new_id = Some(dup);
                true
            } else {
                false
            }
        });
        if ok {
            if let Some(ref dup_id) = new_id {
                self.openpencil_block_select_node(block_id, Some(dup_id.clone()), cx);
            }
        }
        new_id
    }

    pub fn openpencil_block_undo(&mut self, block_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(prev) = self
            .openpencil
            .embed_blocks
            .get_mut(&block_id)
            .and_then(|s| s.local_undo.pop())
        else {
            return false;
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let cur = std::mem::replace(&mut b.text, prev);
            b.caret = b.text.len();
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.local_redo.push(cur);
            }
            self.sync_doc_blocks_to_snapshot(cx);
            return true;
        }
        false
    }

    pub fn openpencil_block_redo(&mut self, block_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(next) = self
            .openpencil
            .embed_blocks
            .get_mut(&block_id)
            .and_then(|s| s.local_redo.pop())
        else {
            return false;
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let cur = std::mem::replace(&mut b.text, next);
            b.caret = b.text.len();
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.local_undo.push(cur);
            }
            self.sync_doc_blocks_to_snapshot(cx);
            return true;
        }
        false
    }

    pub fn openpencil_block_import_json(
        &mut self,
        block_id: u64,
        raw_input: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return Err("请输入 .op JSON 内容或文件路径".to_string());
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
        let nodes = imported.total_node_count();
        self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = imported;
            true
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.page_idx = 0;
        st.selected_node_id = None;
        st.import_panel_open = false;
        self.push_toast(
            &format!("已导入 .op 设计稿（{nodes} 个节点）"),
            ToastKind::Success,
            cx,
        );
        Ok(())
    }

    pub fn openpencil_block_export_svg(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) -> String {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
            .unwrap_or_default();
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        let svg = render_op_to_svg(&doc, page_idx);
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.last_svg_export = Some(svg.clone());
        self.push_toast(
            &format!("已导出设计稿 SVG（{} 字节）", svg.len()),
            ToastKind::Success,
            cx,
        );
        svg
    }

    pub fn openpencil_block_generate_with_harness(
        &mut self,
        block_id: u64,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
            .unwrap_or_default();
        let cur = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0);
        let (generated, status) = generate_op_doc_with_builtin_harness(
            prompt,
            &cur,
            page_idx,
            &self.openpencil.harness,
        );
        self.openpencil.harness.last_status = status.clone();
        self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = generated;
            true
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.selected_node_id = None;
        self.push_toast(&status, ToastKind::Success, cx);
    }

    /// Opens an embedded Cloud Doc OpenPencil block directly inside OpenPencil Studio (Pro Mode),
    /// linking it so Studio edits automatically sync back to the block.
    pub fn open_doc_block_in_openpencil_studio(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) {
        let Some(raw) = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
        else {
            return;
        };
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        self.openpencil.doc = doc;
        self.openpencil.active_page_idx = page_idx;
        self.openpencil.selected_node_id = None;
        self.openpencil.undo_stack.clear();
        self.openpencil.redo_stack.clear();
        self.openpencil.linked_doc_block = Some((self.active_doc_id, block_id));
        self.switch_module(NavModule::Design);
        self.push_toast(
            "已在 OpenPencil 专业模式打开，修改将自动同步回云文档",
            ToastKind::Info,
            cx,
        );
    }

    pub fn openpencil_block_code(&self, block_id: u64) -> String {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.as_str())
            .unwrap_or("");
        let doc = parse_block_op_doc(raw);
        let st = self.openpencil_embed_state(block_id);
        let p = st.page_idx.min(doc.pages.len().saturating_sub(1));
        export_op_code(&doc, p, st.code_target)
    }

    pub fn openpencil_block_lint(&self, block_id: u64) -> Vec<OpLintIssue> {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.as_str())
            .unwrap_or("");
        let doc = parse_block_op_doc(raw);
        let st = self.openpencil_embed_state(block_id);
        let p = st.page_idx.min(doc.pages.len().saturating_sub(1));
        lint_op_document(&doc, p)
    }
}

// ---------------------------------------------------------------------------
// Cloud Doc Block Renderer
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn render_openpencil_block(
    view: &OpenLarkAppView,
    block: &DocBlock,
    idx: usize,
    is_active: bool,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let bid = block.id;
    let locale = view.admin_extras.locale;
    let locked = view.doc_locked;
    let st = view.openpencil_embed_state(bid);
    let op_doc = parse_block_op_doc(&block.text);
    let page_idx = st.page_idx.min(op_doc.pages.len().saturating_sub(1));
    let resolved_nodes = compute_scene_rects(&op_doc, page_idx);
    let border_col = if is_active {
        theme.kit.accent
    } else {
        theme.kit.border
    };
    let canvas_key = format!("embed-{bid}");

    let design_title = if op_doc.name.trim().is_empty() {
        t(locale, "op.title").to_string()
    } else {
        op_doc.name.clone()
    };

    // ── Header / Toolbar ─────────────────────────────────────────────────────
    let e_tpl_toggle = entity.clone();
    let e_imp_toggle = entity.clone();
    let e_svg = entity.clone();
    let e_harness_toggle = entity.clone();
    let e_open_studio = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();

    let mut mode_tabs = h_flex()
        .gap(2.0)
        .p(2.0)
        .rounded(6.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border);
    for (mi, (mode, label_key)) in [
        (OpenPencilEmbedViewMode::Canvas, "op.canvas"),
        (OpenPencilEmbedViewMode::Code, "op.code"),
        (OpenPencilEmbedViewMode::Lint, "op.lint"),
    ]
    .into_iter()
    .enumerate()
    {
        let active = st.view_mode == mode;
        let e_m = entity.clone();
        mode_tabs = mode_tabs.child(
            h_flex()
                .id(("op-blk-mode", idx * 8 + mi))
                .h(22.0)
                .px(8.0)
                .items_center()
                .rounded(4.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_m.update(app, |this, tcx| {
                        this.openpencil
                            .embed_blocks
                            .entry(bid)
                            .or_default()
                            .view_mode = mode;
                        tcx.notify();
                    });
                })
                .child(
                    text(t(locale, label_key))
                        .size(11.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    let header = h_flex()
        .w_full()
        .px(10.0)
        .py(7.0)
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .gap(6.0)
                .items_center()
                .child(icons::design_color(15.0))
                .child(
                    text(design_title)
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(format!("{} 节点", op_doc.page_node_count(page_idx)))
                        .size(10.5)
                        .color(theme.kit.text_muted),
                )
                .child(mode_tabs),
        )
        .child(
            h_flex()
                .gap(4.0)
                .flex_wrap()
                .items_center()
                .child(toolbar_chip(
                    ("op-blk-tpl", idx),
                    t(locale, "op.templates"),
                    st.template_picker_open,
                    theme,
                    move |_, app| {
                        e_tpl_toggle.update(app, |this, tcx| {
                            let s = this.openpencil.embed_blocks.entry(bid).or_default();
                            s.template_picker_open = !s.template_picker_open;
                            tcx.notify();
                        });
                    },
                ))
                .child(toolbar_chip(
                    ("op-blk-imp", idx),
                    t(locale, "op.import_op"),
                    st.import_panel_open,
                    theme,
                    move |_, app| {
                        e_imp_toggle.update(app, |this, tcx| {
                            let s = this.openpencil.embed_blocks.entry(bid).or_default();
                            s.import_panel_open = !s.import_panel_open;
                            tcx.notify();
                        });
                    },
                ))
                .child(toolbar_chip(
                    ("op-blk-svg", idx),
                    t(locale, "op.export_svg"),
                    false,
                    theme,
                    move |_, app| {
                        e_svg.update(app, |this, tcx| {
                            this.openpencil_block_export_svg(bid, tcx);
                            tcx.notify();
                        });
                    },
                ))
                .child(toolbar_chip(
                    ("op-blk-harness", idx),
                    t(locale, "op.harness_short"),
                    st.harness_bar_open,
                    theme,
                    move |_, app| {
                        e_harness_toggle.update(app, |this, tcx| {
                            let s = this.openpencil.embed_blocks.entry(bid).or_default();
                            s.harness_bar_open = !s.harness_bar_open;
                            tcx.notify();
                        });
                    },
                ))
                .when(!st.local_undo.is_empty(), |d| {
                    d.child(toolbar_chip(
                        ("op-blk-undo", idx),
                        "撤销",
                        false,
                        theme,
                        move |_, app| {
                            e_undo.update(app, |this, tcx| {
                                if !this.doc_locked {
                                    this.openpencil_block_undo(bid, tcx);
                                    tcx.notify();
                                }
                            });
                        },
                    ))
                })
                .when(!st.local_redo.is_empty(), |d| {
                    d.child(toolbar_chip(
                        ("op-blk-redo", idx),
                        "重做",
                        false,
                        theme,
                        move |_, app| {
                            e_redo.update(app, |this, tcx| {
                                if !this.doc_locked {
                                    this.openpencil_block_redo(bid, tcx);
                                    tcx.notify();
                                }
                            });
                        },
                    ))
                })
                .child(
                    h_flex()
                        .id(("op-blk-studio", idx))
                        .h(24.0)
                        .px(9.0)
                        .gap(4.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_open_studio.update(app, |this, tcx| {
                                this.open_doc_block_in_openpencil_studio(bid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(
                            text(t(locale, "op.open_studio"))
                                .size(11.0)
                                .weight(600)
                                .color(Color::WHITE),
                        ),
                ),
        );

    let mut card = v_flex()
        .id(("doc-rich-openpencil", idx))
        .w_full()
        .my(8.0)
        .rounded(10.0)
        .border_1()
        .border_color(border_col)
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(header)
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    // ── Page Switcher + Zoom Bar ─────────────────────────────────────────────
    let mut page_bar = h_flex()
        .w_full()
        .px(10.0)
        .py(5.0)
        .gap(6.0)
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg);
    let mut page_pills = h_flex().gap(4.0).flex_wrap().items_center();
    for (pi, p) in op_doc.pages.iter().enumerate() {
        let active = pi == page_idx;
        let e_p = entity.clone();
        page_pills = page_pills.child(
            h_flex()
                .id(("op-blk-page", idx * 16 + pi))
                .h(22.0)
                .px(8.0)
                .items_center()
                .rounded(4.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_p.update(app, |this, tcx| {
                        let s = this.openpencil.embed_blocks.entry(bid).or_default();
                        s.page_idx = pi;
                        s.selected_node_id = None;
                        tcx.notify();
                    });
                })
                .child(
                    text(p.name.clone())
                        .size(11.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }
    let e_zout = entity.clone();
    let e_zfit = entity.clone();
    let e_zin = entity.clone();
    let zoom_controls = h_flex()
        .gap(3.0)
        .items_center()
        .child(toolbar_chip(
            ("op-blk-zout", idx),
            "-",
            false,
            theme,
            move |_, app| {
                e_zout.update(app, |this, tcx| {
                    let s = this.openpencil.embed_blocks.entry(bid).or_default();
                    s.zoom_scale = (s.zoom_scale - 0.15).clamp(0.4, 2.5);
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_chip(
            ("op-blk-zfit", idx),
            &format!("{}%", (st.zoom_scale * 100.0).round() as i32),
            false,
            theme,
            move |_, app| {
                e_zfit.update(app, |this, tcx| {
                    this.openpencil
                        .embed_blocks
                        .entry(bid)
                        .or_default()
                        .zoom_scale = 1.0;
                    tcx.notify();
                });
            },
        ))
        .child(toolbar_chip(
            ("op-blk-zin", idx),
            "+",
            false,
            theme,
            move |_, app| {
                e_zin.update(app, |this, tcx| {
                    let s = this.openpencil.embed_blocks.entry(bid).or_default();
                    s.zoom_scale = (s.zoom_scale + 0.15).clamp(0.4, 2.5);
                    tcx.notify();
                });
            },
        ));
    page_bar = page_bar.child(page_pills).child(zoom_controls);
    card = card
        .child(page_bar)
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    // ── Optional Template Picker Strip ───────────────────────────────────────
    if st.template_picker_open && !locked {
        let mut strip = h_flex()
            .id(("op-blk-tpl-strip", idx))
            .w_full()
            .px(10.0)
            .py(7.0)
            .gap(6.0)
            .flex_wrap()
            .items_center()
            .bg(theme.sidebar_bg)
            .child(
                text("选择设计模板:")
                    .size(11.0)
                    .weight(600)
                    .color(theme.kit.text_secondary),
            );
        for (ti, choice) in ALL_TEMPLATE_CHOICES.iter().copied().enumerate() {
            let e_pick = entity.clone();
            strip = strip.child(toolbar_chip(
                ("op-blk-tpl-opt", idx * 8 + ti),
                template_label(choice),
                false,
                theme,
                move |_, app| {
                    e_pick.update(app, |this, tcx| {
                        this.openpencil_block_apply_template(bid, choice, tcx);
                        tcx.notify();
                    });
                },
            ));
        }
        card = card
            .child(strip)
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // ── Optional Import `.op` Panel ──────────────────────────────────────────
    if st.import_panel_open && !locked {
        let e_apply_imp = entity.clone();
        let imp_input = view.openpencil.import_input.clone();
        card = card
            .child(
                h_flex()
                    .id(("op-blk-imp-panel", idx))
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .gap(6.0)
                    .items_center()
                    .bg(theme.sidebar_bg)
                    .child(
                        div().flex_1().child(
                            Input::new(("op-blk-imp-in", idx), imp_input.clone()).theme(theme.kit),
                        ),
                    )
                    .child(
                        Button::new(("op-blk-imp-go", idx), "导入")
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                let raw = imp_input.read(app).value().to_string();
                                e_apply_imp.update(app, |this, tcx| {
                                    if let Err(err) =
                                        this.openpencil_block_import_json(bid, &raw, tcx)
                                    {
                                        this.push_toast(&err, ToastKind::Error, tcx);
                                    }
                                    tcx.notify();
                                });
                            }),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // ── Optional Built-in Harness Prompt Bar (Built-in Harness ONLY per #39) ─
    if st.harness_bar_open && !locked {
        let e_gen = entity.clone();
        let e_cfg = entity.clone();
        let prompt_inp = view.openpencil.harness_prompt_input.clone();
        card = card
            .child(
                h_flex()
                    .id(("op-blk-harness-bar", idx))
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .gap(6.0)
                    .items_center()
                    .bg(theme.sidebar_bg)
                    .child(icons::sparkles(14.0, theme.kit.accent))
                    .child(
                        div().flex_1().child(
                            Input::new(("op-blk-harness-in", idx), prompt_inp.clone())
                                .theme(theme.kit),
                        ),
                    )
                    .child(
                        Button::new(("op-blk-harness-go", idx), t(locale, "op.harness_generate"))
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                let p = prompt_inp.read(app).value().to_string();
                                e_gen.update(app, |this, tcx| {
                                    this.openpencil_block_generate_with_harness(bid, &p, tcx);
                                    tcx.notify();
                                });
                            }),
                    )
                    .child(toolbar_chip(
                        ("op-blk-harness-cfg", idx),
                        "配置",
                        false,
                        theme,
                        move |_, app| {
                            e_cfg.update(app, |this, tcx| {
                                this.openpencil.harness_modal_open = true;
                                this.open_doc_block_in_openpencil_studio(bid, tcx);
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // ── Main Content: Canvas / Code / Lint ───────────────────────────────────
    match st.view_mode {
        OpenPencilEmbedViewMode::Canvas => {
            let e_down = entity.clone();
            let e_move = entity.clone();
            let e_up = entity.clone();
            let key_down = canvas_key.clone();
            let key_move = canvas_key.clone();

            let canvas = OpSceneCanvas::new(
                ("op-blk-canvas-el", idx),
                canvas_key,
                resolved_nodes.clone(),
            )
            .height(300.0)
            .fit_with_scale(st.zoom_scale, 20.0)
            .selected(st.selected_node_id.clone())
            .hovered(st.hovered_node_id.clone())
            .dark(dark);

            let canvas_wrap = div()
                .id(("op-blk-canvas-wrap", idx))
                .w_full()
                .h(300.0)
                .cursor(if locked {
                    CursorStyle::Default
                } else {
                    CursorStyle::Pointer
                })
                .on_mouse_down(move |ev, _, app| {
                    if ev.button != MouseButton::Left {
                        return false;
                    }
                    let Some(doc_pt) = window_to_doc_point(&key_down, ev.position) else {
                        return false;
                    };
                    let zoom = get_canvas_geometry(&key_down)
                        .map(|(_, tr)| tr.zoom)
                        .unwrap_or(1.0);
                    e_down.update(app, |this, tcx| {
                        this.active_block_id = Some(bid);
                        if this.doc_locked {
                            tcx.notify();
                            return;
                        }
                        let cur_sel = this
                            .openpencil
                            .embed_blocks
                            .get(&bid)
                            .and_then(|s| s.selected_node_id.clone());
                        let raw = this
                            .doc_blocks
                            .iter()
                            .find(|b| b.id == bid)
                            .map(|b| b.text.clone())
                            .unwrap_or_default();
                        let doc = parse_block_op_doc(&raw);
                        let p = this
                            .openpencil
                            .embed_blocks
                            .get(&bid)
                            .map(|s| s.page_idx)
                            .unwrap_or(0)
                            .min(doc.pages.len().saturating_sub(1));
                        let rects = compute_scene_rects(&doc, p);

                        // Check corner resize handle on currently selected node
                        if let Some(ref sid) = cur_sel {
                            if let Some(rn) = rects.iter().find(|r| &r.id == sid && !r.locked) {
                                if let Some(corner) = hit_test_resize_handle(rn, doc_pt, zoom) {
                                    this.openpencil.embed_blocks.entry(bid).or_default().drag =
                                        Some(EmbedNodeDrag::Resize {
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

                        if let Some(hit_id) =
                            this.openpencil_block_hit_test_click(bid, doc_pt.x, doc_pt.y, tcx)
                        {
                            this.openpencil.embed_blocks.entry(bid).or_default().drag =
                                Some(EmbedNodeDrag::Move {
                                    node_id: hit_id,
                                    last_doc_pt: doc_pt,
                                    undo_pushed: false,
                                });
                        }
                        tcx.notify();
                    });
                    true
                })
                .on_mouse_move(move |ev, _, app| {
                    let Some(doc_pt) = window_to_doc_point(&key_move, ev.position) else {
                        return false;
                    };
                    let mut handled = false;
                    e_move.update(app, |this, tcx| {
                        let Some(drag) = this
                            .openpencil
                            .embed_blocks
                            .get(&bid)
                            .and_then(|s| s.drag.clone())
                        else {
                            return;
                        };
                        handled = true;
                        match drag {
                            EmbedNodeDrag::Move {
                                node_id,
                                last_doc_pt,
                                undo_pushed,
                            } => {
                                let dx = doc_pt.x - last_doc_pt.x;
                                let dy = doc_pt.y - last_doc_pt.y;
                                if dx.abs() > 0.5 || dy.abs() > 0.5 {
                                    this.openpencil_block_move_node(
                                        bid,
                                        &node_id,
                                        dx,
                                        dy,
                                        !undo_pushed,
                                        tcx,
                                    );
                                    if let Some(st) = this.openpencil.embed_blocks.get_mut(&bid) {
                                        st.drag = Some(EmbedNodeDrag::Move {
                                            node_id,
                                            last_doc_pt: doc_pt,
                                            undo_pushed: true,
                                        });
                                    }
                                    tcx.notify();
                                }
                            }
                            EmbedNodeDrag::Resize {
                                node_id,
                                corner,
                                start_doc_pt,
                                orig_w,
                                orig_h,
                                undo_pushed,
                            } => {
                                let dx = doc_pt.x - start_doc_pt.x;
                                let dy = doc_pt.y - start_doc_pt.y;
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
                                this.openpencil_block_resize_node(
                                    bid,
                                    &node_id,
                                    new_w,
                                    new_h,
                                    !undo_pushed,
                                    tcx,
                                );
                                if let Some(st) = this.openpencil.embed_blocks.get_mut(&bid) {
                                    st.drag = Some(EmbedNodeDrag::Resize {
                                        node_id,
                                        corner,
                                        start_doc_pt,
                                        orig_w,
                                        orig_h,
                                        undo_pushed: true,
                                    });
                                }
                                tcx.notify();
                            }
                        }
                    });
                    handled
                })
                .on_mouse_up(move |_, _, app| {
                    let mut handled = false;
                    e_up.update(app, |this, tcx| {
                        if let Some(st) = this.openpencil.embed_blocks.get_mut(&bid) {
                            if st.drag.take().is_some() {
                                handled = true;
                                tcx.notify();
                            }
                        }
                    });
                    handled
                })
                .child(canvas);

            card = card.child(canvas_wrap);

            // ── Selected Node Inline Quick-Edit Bar ──────────────────────────
            if let Some(ref sel_id) = st.selected_node_id {
                if let Some(sel_node) = resolved_nodes.iter().find(|n| &n.id == sel_id) {
                    let sel_id_txt = sel_id.clone();
                    let sel_id_dup = sel_id.clone();
                    let e_apply_txt = entity.clone();
                    let e_dup = entity.clone();
                    let e_del = entity.clone();
                    let text_inp = view.openpencil.embed_text_input.clone();

                    let mut swatches = h_flex().gap(4.0).items_center();
                    for (si, (hex, _)) in OP_COLOR_SWATCHES.iter().enumerate() {
                        let e_sw = entity.clone();
                        let nid_sw = sel_id.clone();
                        let hex_str = *hex;
                        let col = parse_op_color(hex, 1.0).unwrap_or(theme.kit.accent);
                        swatches = swatches.child(
                            div()
                                .id(("op-blk-swatch", idx * 16 + si))
                                .w(16.0)
                                .h(16.0)
                                .rounded(999.0)
                                .bg(col)
                                .border_1()
                                .border_color(theme.kit.border)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_sw.update(app, |this, tcx| {
                                        if !this.doc_locked {
                                            this.openpencil_block_update_fill(
                                                bid, &nid_sw, hex_str, tcx,
                                            );
                                            tcx.notify();
                                        }
                                    });
                                }),
                        );
                    }

                    let quick_bar = h_flex()
                        .id(("op-blk-sel-bar", idx))
                        .w_full()
                        .px(10.0)
                        .py(6.0)
                        .gap(8.0)
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .bg(theme.sidebar_bg)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    text(format!(
                                        "选中: {} ({})",
                                        sel_node.name,
                                        sel_node.kind.as_str()
                                    ))
                                    .size(11.0)
                                    .weight(600)
                                    .color(theme.kit.accent),
                                )
                                .child(
                                    div().w(160.0).child(
                                        Input::new(("op-blk-txt-in", idx), text_inp.clone())
                                            .theme(theme.kit),
                                    ),
                                )
                                .child(toolbar_chip(
                                    ("op-blk-txt-ok", idx),
                                    "更新文本",
                                    false,
                                    theme,
                                    move |_, app| {
                                        let v = text_inp.read(app).value().to_string();
                                        e_apply_txt.update(app, |this, tcx| {
                                            if !this.doc_locked {
                                                this.openpencil_block_update_text(
                                                    bid,
                                                    &sel_id_txt,
                                                    &v,
                                                    tcx,
                                                );
                                                tcx.notify();
                                            }
                                        });
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(swatches)
                                .child(toolbar_chip(
                                    ("op-blk-dup", idx),
                                    "复制",
                                    false,
                                    theme,
                                    move |_, app| {
                                        let _ = &sel_id_dup;
                                        e_dup.update(app, |this, tcx| {
                                            if !this.doc_locked {
                                                this.openpencil_block_duplicate_selected(bid, tcx);
                                                tcx.notify();
                                            }
                                        });
                                    },
                                ))
                                .child(toolbar_chip(
                                    ("op-blk-del", idx),
                                    "删除",
                                    false,
                                    theme,
                                    move |_, app| {
                                        e_del.update(app, |this, tcx| {
                                            if !this.doc_locked {
                                                this.openpencil_block_delete_selected(bid, tcx);
                                                tcx.notify();
                                            }
                                        });
                                    },
                                )),
                        );

                    card = card
                        .child(div().w_full().h(1.0).bg(theme.kit.border))
                        .child(quick_bar);
                }
            }
        }
        OpenPencilEmbedViewMode::Code => {
            let code = export_op_code(&op_doc, page_idx, st.code_target);
            let mut target_bar = h_flex()
                .w_full()
                .px(10.0)
                .py(6.0)
                .gap(4.0)
                .items_center()
                .bg(theme.sidebar_bg);
            for (ti, (tgt, lbl)) in [
                (OpCodeTarget::HtmlTailwind, "HTML + Tailwind"),
                (OpCodeTarget::ReactJsx, "React JSX"),
                (OpCodeTarget::CssVariables, "CSS Vars"),
                (OpCodeTarget::ArkTs, "ArkTS"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = st.code_target == tgt;
                let e_t = entity.clone();
                target_bar = target_bar.child(toolbar_chip(
                    ("op-blk-code-tgt", idx * 8 + ti),
                    lbl,
                    active,
                    theme,
                    move |_, app| {
                        e_t.update(app, |this, tcx| {
                            this.openpencil
                                .embed_blocks
                                .entry(bid)
                                .or_default()
                                .code_target = tgt;
                            tcx.notify();
                        });
                    },
                ));
            }
            let preview_lines: String = code.lines().take(24).collect::<Vec<_>>().join("\n");
            card = card
                .child(target_bar)
                .child(div().w_full().h(1.0).bg(theme.kit.border))
                .child(
                    div()
                        .id(("op-blk-code-body", idx))
                        .w_full()
                        .p(12.0)
                        .bg(if dark {
                            Color::rgb_u8(0x14, 0x16, 0x1B)
                        } else {
                            Color::rgb_u8(0xFA, 0xFB, 0xFC)
                        })
                        .child(
                            text(preview_lines)
                                .size(11.0)
                                .color(theme.kit.text_primary),
                        ),
                );
        }
        OpenPencilEmbedViewMode::Lint => {
            let issues = lint_op_document(&op_doc, page_idx);
            let mut list = v_flex()
                .id(("op-blk-lint-body", idx))
                .w_full()
                .p(10.0)
                .gap(6.0);
            if issues.is_empty() {
                list = list.child(
                    text("✓ 未发现设计规范或无障碍问题")
                        .size(12.0)
                        .weight(500)
                        .color(Color::rgb_u8(0x00, 0xB4, 0x2A)),
                );
            } else {
                for (li, issue) in issues.iter().take(12).enumerate() {
                    let sev_col = match issue.severity {
                        OpLintSeverity::Error => Color::rgb_u8(0xF5, 0x4A, 0x45),
                        OpLintSeverity::Warning => Color::rgb_u8(0xFF, 0x7D, 0x00),
                        OpLintSeverity::Info => theme.kit.accent,
                    };
                    let sev_lbl = match issue.severity {
                        OpLintSeverity::Error => "ERR",
                        OpLintSeverity::Warning => "WARN",
                        OpLintSeverity::Info => "INFO",
                    };
                    let nid = issue.node_id.clone();
                    let e_sel = entity.clone();
                    list = list.child(
                        h_flex()
                            .id(("op-blk-lint-item", idx * 16 + li))
                            .w_full()
                            .px(8.0)
                            .py(5.0)
                            .gap(8.0)
                            .items_center()
                            .rounded(6.0)
                            .bg(theme.sidebar_bg)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover_bg))
                            .on_click(move |_, _, app| {
                                e_sel.update(app, |this, tcx| {
                                    this.openpencil_block_select_node(
                                        bid,
                                        Some(nid.clone()),
                                        tcx,
                                    );
                                    this.openpencil
                                        .embed_blocks
                                        .entry(bid)
                                        .or_default()
                                        .view_mode = OpenPencilEmbedViewMode::Canvas;
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(sev_lbl)
                                    .size(10.0)
                                    .weight(700)
                                    .color(sev_col),
                            )
                            .child(
                                text(format!("[{}] {}", issue.rule, issue.message))
                                    .size(11.5)
                                    .color(theme.kit.text_primary),
                            ),
                    );
                }
            }
            card = card.child(list);
        }
    }

    card
}

fn toolbar_chip(
    id: impl Into<ElementId>,
    label: &str,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .h(24.0)
        .px(7.0)
        .items_center()
        .rounded(4.0)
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
        .on_click(move |_, win, app| on_click(win, app))
        .child(
            text(label.to_string())
                .size(11.0)
                .weight(if active { 600 } else { 400 })
                .color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.text_primary
                }),
        )
}
