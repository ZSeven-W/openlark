//! Cloud Doc embedded OpenPencil (`.op`) live vector block:
//! - Slash menu (`/op`, `/openpencil`, `/design`, `/设计`) & toolbar "插入设计稿"
//! - Template picker (Blank + 5 starter templates)
//! - Live interactive `OpSceneCanvas` (click select via `hit_test`, drag move, corner resize,
//!   inline text edit, color swatch fill, duplicate, delete, undo/redo)
//! - Block toolbar: page switcher, Canvas / Code / Lint views, Import `.op` (JSON or native file path),
//!   Export SVG, Built-in Harness prompt-to-design, and "在 OpenPencil 中编辑" (syncs live with Studio).

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::model::NavModule;
use openlark_core::openpencil::{
    create_starter_op_doc, export_op_code, lint_op_document,
    OpCodeTarget, OpCornerRadius, OpDocument, OpFill, OpLayout, OpLintIssue,
    OpLintSeverity, OpNode, OpPadding, OpSize, OpStroke, OpTemplateKind, OpVariable,
};

use crate::app_view::OpenLarkAppView;
use crate::block_editor::{BlockKind, DocBlock};
use crate::i18n::{t, Locale};
use crate::icons;
use crate::theme::OpenLarkTheme;
use crate::views::editor_menu::EditorMenu;
use crate::views::op_canvas::{parse_op_color, OpCanvasTransform, OpSceneCanvas};
use crate::views::op_scene::{resolved_scene, scene_svg};
pub use crate::views::op_drag::CanvasDrag as EmbedNodeDrag;
use crate::views::op_drag::Surface;

mod actions;
mod block;
mod builtin;
mod panels;

pub use block::render_openpencil_block;
pub use builtin::generate_op_doc_with_builtin_harness;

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
    pub(super) manual_view: Option<(Point2D, OpCanvasTransform)>,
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
            manual_view: None,
            local_undo: Vec::new(),
            local_redo: Vec::new(),
            last_svg_export: None,
        }
    }
}

impl OpenPencilEmbedBlockState {
    pub(super) fn close_panels(&mut self) {
        self.template_picker_open = false;
        self.import_panel_open = false;
        self.harness_bar_open = false;
    }
}

pub use super::op_harness::BuiltinHarnessConfig;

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
    if let Ok(mut doc) = OpDocument::from_op_json(trimmed) {
        // Early slash-command cards stored padding but no layout on their CTA.
        // Preserve explicit positions and other imported designs.
        if let Some(cta) = doc.find_node_mut(0, "card-cta") {
            if cta.layout.is_none()
                && matches!(&cta.children[..], [label]
                if label.id == "card-cta-label" && label.x.is_none() && label.y.is_none())
            {
                cta.layout = Some(OpLayout::Horizontal);
                cta.justify_content.get_or_insert_with(|| "center".into());
                cta.align_items.get_or_insert_with(|| "center".into());
            }
        }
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

/// Localized display name of a starter template (`None` = blank canvas).
pub fn template_label(kind: Option<OpTemplateKind>, locale: Locale) -> &'static str {
    t(
        locale,
        match kind {
            None => "op.tpl_blank",
            Some(OpTemplateKind::UiCard) => "op.tpl_card",
            Some(OpTemplateKind::MobileScreen) => "op.tpl_mobile",
            Some(OpTemplateKind::LandingHero) => "op.tpl_hero",
            Some(OpTemplateKind::ArchitectureDiagram) => "op.tpl_arch",
            Some(OpTemplateKind::ComponentKit) => "op.tpl_kit",
        },
    )
}

pub const ALL_TEMPLATE_CHOICES: [Option<OpTemplateKind>; 6] = [
    None,
    Some(OpTemplateKind::UiCard),
    Some(OpTemplateKind::MobileScreen),
    Some(OpTemplateKind::LandingHero),
    Some(OpTemplateKind::ArchitectureDiagram),
    Some(OpTemplateKind::ComponentKit),
];
