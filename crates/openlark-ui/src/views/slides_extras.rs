use std::collections::{BTreeMap, HashMap};
use std::f32::consts::TAU;

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, Painter, Style};

use openlark_core::model::{SlideDeck, SlideElement, SlidePage};
use openlark_ooxml::pptx::{
    export_slides_to_pptx_with_options, parse_pptx_to_slides, ExportPptxOptions, PptxSlide,
    SlideChartData, SlideChartSeries, SlideChartType, SlideLayout, SlideShape, SlideShapeKind,
    SlideTableData, SlideTheme,
};

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;

// ── Studio Side Panel Tab ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlidesSidePanel {
    None,
    BrandKit,
    DataEditor,
    Animations,
    CommentsVersions,
}

// ── Master Brand Kit ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterLayoutPreset {
    LeftLogoRightPage,
    CenterBrand,
    Minimal,
}

impl FooterLayoutPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftLogoRightPage => "左Logo · 右页码",
            Self::CenterBrand => "居中品牌栏",
            Self::Minimal => "极简页码",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::LeftLogoRightPage => Self::CenterBrand,
            Self::CenterBrand => Self::Minimal,
            Self::Minimal => Self::LeftLogoRightPage,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MasterBrandKit {
    pub preset_name: String,
    pub primary_hex: String,
    pub secondary_hex: String,
    pub accent_hex: String,
    pub background_hex: String,
    pub heading_scale: f32,
    pub body_scale: f32,
    pub logo_text: String,
    pub footer_text: String,
    pub show_footer: bool,
    pub show_page_number: bool,
    pub footer_layout: FooterLayoutPreset,
}

impl Default for MasterBrandKit {
    fn default() -> Self {
        Self {
            preset_name: "OpenLark 科技蓝".to_string(),
            primary_hex: "#1456F0".to_string(),
            secondary_hex: "#00B42A".to_string(),
            accent_hex: "#FF8800".to_string(),
            background_hex: "#FFFFFF".to_string(),
            heading_scale: 1.0,
            body_scale: 1.0,
            logo_text: "OpenLark".to_string(),
            footer_text: "OpenLark Presentation · 2026".to_string(),
            show_footer: true,
            show_page_number: true,
            footer_layout: FooterLayoutPreset::LeftLogoRightPage,
        }
    }
}

pub struct BrandKitPresetSpec {
    pub name: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
    pub accent: &'static str,
    pub background: &'static str,
}

pub const BRAND_PRESETS: [BrandKitPresetSpec; 4] = [
    BrandKitPresetSpec {
        name: "OpenLark 科技蓝",
        primary: "#1456F0",
        secondary: "#00B42A",
        accent: "#FF8800",
        background: "#FFFFFF",
    },
    BrandKitPresetSpec {
        name: "森氧可持续绿",
        primary: "#00B42A",
        secondary: "#0099A8",
        accent: "#ED6D0C",
        background: "#F9FDF9",
    },
    BrandKitPresetSpec {
        name: "极光创投紫",
        primary: "#7C3AED",
        secondary: "#1456F0",
        accent: "#F54A45",
        background: "#FAF8FF",
    },
    BrandKitPresetSpec {
        name: "极简商务墨",
        primary: "#1F2329",
        secondary: "#4E5969",
        accent: "#1456F0",
        background: "#FFFFFF",
    },
];

// ── Embedded Chart Kind ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlideChartKind {
    Bar,
    Line,
    Pie,
}

impl SlideChartKind {
    pub const ALL: [SlideChartKind; 3] = [
        SlideChartKind::Bar,
        SlideChartKind::Line,
        SlideChartKind::Pie,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bar => "柱状图",
            Self::Line => "折线图",
            Self::Pie => "饼图",
        }
    }

    pub fn to_ooxml(self) -> SlideChartType {
        match self {
            Self::Bar => SlideChartType::Column,
            Self::Line => SlideChartType::Line,
            Self::Pie => SlideChartType::Pie,
        }
    }
}

// ── Step-by-step Animation Orchestrator ──────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationCategory {
    Entrance,
    Emphasis,
    Exit,
}

impl AnimationCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Entrance => "进入",
            Self::Emphasis => "强调",
            Self::Exit => "退出",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Entrance => Self::Emphasis,
            Self::Emphasis => Self::Exit,
            Self::Exit => Self::Entrance,
        }
    }

    pub fn default_effect(self) -> &'static str {
        match self {
            Self::Entrance => "淡入浮现",
            Self::Emphasis => "脉冲放大",
            Self::Exit => "淡出隐藏",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationTrigger {
    OnClick,
    WithPrevious,
    AfterPrevious,
}

impl AnimationTrigger {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnClick => "单击时",
            Self::WithPrevious => "与上一项同时",
            Self::AfterPrevious => "上一项之后",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::OnClick => Self::WithPrevious,
            Self::WithPrevious => Self::AfterPrevious,
            Self::AfterPrevious => Self::OnClick,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideAnimationItem {
    pub id: u64,
    pub page_id: u64,
    pub target_elem_id: Option<u64>,
    pub target_label: String,
    pub category: AnimationCategory,
    pub effect: String,
    pub trigger: AnimationTrigger,
    pub duration_ms: u32,
}

// ── Presenter Laser & Live Ink Annotation ────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenterTool {
    Pointer,
    Laser,
    Pen,
}

impl PresenterTool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pointer => "指针",
            Self::Laser => "激光笔",
            Self::Pen => "画笔批注",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenterInkStroke {
    pub page_id: u64,
    pub color_hex: String,
    pub width: f32,
    pub points: Vec<(f32, f32)>, // normalized 0.0..=1.0 on slide stage
}

// ── Comments & Version History ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideComment {
    pub id: u64,
    pub page_id: u64,
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub resolved: bool,
    pub replies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideVersionSnapshot {
    pub id: u64,
    pub label: String,
    pub timestamp: String,
    pub revision: u64,
    pub pages: Vec<SlidePage>,
}

// ── Master SlidesExtrasState ─────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct SlidesExtrasState {
    pub active_panel: SlidesSidePanel,
    pub brand_kit: MasterBrandKit,
    pub chart_types: HashMap<u64, SlideChartKind>,

    /// Step-by-step animation timeline across slides.
    pub animations: Vec<SlideAnimationItem>,
    pub presenter_anim_step: usize,

    /// Presenter laser pointer & live ink annotation state.
    pub presenter_tool: PresenterTool,
    pub laser_trail: Vec<(f32, f32)>,
    pub ink_color_hex: String,
    pub ink_width: f32,
    pub ink_strokes: Vec<PresenterInkStroke>,
    pub active_ink_drawing: bool,
    pub last_sync_payload: Option<String>,
    pub sync_broadcast_count: usize,

    /// PPTX import/export telemetry.
    pub last_exported_pptx: Option<Vec<u8>>,
    pub last_pptx_status: String,

    /// Comments & version history.
    pub comments: Vec<SlideComment>,
    pub versions: Vec<SlideVersionSnapshot>,
    pub next_id: u64,
}

impl Default for SlidesExtrasState {
    fn default() -> Self {
        Self {
            active_panel: SlidesSidePanel::None,
            brand_kit: MasterBrandKit::default(),
            chart_types: HashMap::new(),
            animations: vec![SlideAnimationItem {
                id: 1,
                page_id: 1,
                target_elem_id: None,
                target_label: "要点卡片组".to_string(),
                category: AnimationCategory::Entrance,
                effect: "淡入浮现".to_string(),
                trigger: AnimationTrigger::OnClick,
                duration_ms: 450,
            }],
            presenter_anim_step: 0,
            presenter_tool: PresenterTool::Pointer,
            laser_trail: Vec::new(),
            ink_color_hex: "#F54A45".to_string(),
            ink_width: 3.0,
            ink_strokes: Vec::new(),
            active_ink_drawing: false,
            last_sync_payload: None,
            sync_broadcast_count: 0,
            last_exported_pptx: None,
            last_pptx_status: "就绪".to_string(),
            comments: vec![SlideComment {
                id: 1,
                page_id: 1,
                author: "Alice".to_string(),
                body: "封面主题配色很清晰，建议补充 Q4 核心指标图表。".to_string(),
                created_at: "10:24".to_string(),
                resolved: false,
                replies: vec!["Kay: 已在图表编辑器中补齐柱状/折线/饼图切换。".to_string()],
            }],
            versions: Vec::new(),
            next_id: 20,
        }
    }
}

impl SlidesExtrasState {
    pub fn chart_kind(&self, elem_id: u64) -> SlideChartKind {
        self.chart_types
            .get(&elem_id)
            .copied()
            .unwrap_or(SlideChartKind::Bar)
    }

    pub fn page_animations(&self, page_id: u64) -> Vec<&SlideAnimationItem> {
        self.animations
            .iter()
            .filter(|a| a.page_id == page_id)
            .collect()
    }

    /// Count how many interactive click steps exist on this slide page.
    pub fn total_click_steps(&self, page_id: u64) -> usize {
        let anims = self.page_animations(page_id);
        if anims.is_empty() {
            return 0;
        }
        let mut steps = 0usize;
        for (i, anim) in anims.iter().enumerate() {
            if i == 0 || anim.trigger == AnimationTrigger::OnClick {
                steps += 1;
            }
        }
        steps
    }

    /// Map each animation item on `page_id` to its 1-based click step index.
    pub fn animation_step_index(&self, page_id: u64, anim_id: u64) -> Option<usize> {
        let mut step = 0usize;
        for (i, anim) in self.page_animations(page_id).into_iter().enumerate() {
            if i == 0 || anim.trigger == AnimationTrigger::OnClick {
                step += 1;
            }
            if anim.id == anim_id {
                return Some(step);
            }
        }
        None
    }

    /// Determine visibility and emphasis highlight for an element at `presenter_anim_step`.
    pub fn element_presenter_state(
        &self,
        page_id: u64,
        elem_id: u64,
    ) -> (bool /* visible */, bool /* emphasized */) {
        let step = self.presenter_anim_step;
        let mut visible = true;
        let mut emphasized = false;
        let mut has_entrance = false;
        let mut entrance_reached = false;

        for anim in self.page_animations(page_id) {
            if anim.target_elem_id != Some(elem_id) {
                continue;
            }
            let anim_step = self.animation_step_index(page_id, anim.id).unwrap_or(1);
            match anim.category {
                AnimationCategory::Entrance => {
                    has_entrance = true;
                    if step >= anim_step {
                        entrance_reached = true;
                    }
                }
                AnimationCategory::Emphasis => {
                    if step == anim_step {
                        emphasized = true;
                    }
                }
                AnimationCategory::Exit => {
                    if step >= anim_step {
                        visible = false;
                    }
                }
            }
        }
        if has_entrance && !entrance_reached {
            visible = false;
        }
        (visible, emphasized)
    }

    pub fn build_presenter_sync_payload(&self, page_id: u64, slide_idx: usize) -> serde_json::Value {
        let page_strokes: Vec<serde_json::Value> = self
            .ink_strokes
            .iter()
            .filter(|s| s.page_id == page_id)
            .map(|s| {
                serde_json::json!({
                    "color": s.color_hex,
                    "width": s.width,
                    "points": s.points,
                })
            })
            .collect();
        serde_json::json!({
            "type": "presenter_annotation_sync",
            "slideIndex": slide_idx,
            "pageId": page_id,
            "tool": self.presenter_tool.label(),
            "animStep": self.presenter_anim_step,
            "laser": self.laser_trail.last().copied(),
            "laserTrailLen": self.laser_trail.len(),
            "strokes": page_strokes,
        })
    }

    pub fn apply_remote_presenter_sync(&mut self, payload: &serde_json::Value) -> bool {
        if payload.get("type").and_then(|v| v.as_str()) != Some("presenter_annotation_sync") {
            return false;
        }
        if let Some(laser) = payload.get("laser").and_then(|v| v.as_array()) {
            if laser.len() == 2 {
                if let (Some(nx), Some(ny)) = (laser[0].as_f64(), laser[1].as_f64()) {
                    self.laser_trail.push((nx as f32, ny as f32));
                    if self.laser_trail.len() > 16 {
                        let drop_n = self.laser_trail.len() - 16;
                        self.laser_trail.drain(0..drop_n);
                    }
                }
            }
        }
        if let (Some(pid), Some(strokes)) = (
            payload.get("pageId").and_then(|v| v.as_u64()),
            payload.get("strokes").and_then(|v| v.as_array()),
        ) {
            self.ink_strokes.retain(|s| s.page_id != pid);
            for st in strokes {
                let color = st
                    .get("color")
                    .and_then(|v| v.as_str())
                    .unwrap_or("#F54A45")
                    .to_string();
                let width = st.get("width").and_then(|v| v.as_f64()).unwrap_or(3.0) as f32;
                let pts: Vec<(f32, f32)> = st
                    .get("points")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|p| {
                                let pair = p.as_array()?;
                                Some((pair.first()?.as_f64()? as f32, pair.get(1)?.as_f64()? as f32))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !pts.is_empty() {
                    self.ink_strokes.push(PresenterInkStroke {
                        page_id: pid,
                        color_hex: color,
                        width,
                        points: pts,
                    });
                }
            }
        }
        true
    }
}

// ── State Mutation Methods on `OpenLarkAppView` ──────────────────────────────────────

impl OpenLarkAppView {
    pub fn active_slide_deck(&self) -> Option<&SlideDeck> {
        self.snapshot
            .slides
            .iter()
            .find(|s| s.doc_id == self.active_slides_doc_id)
            .or_else(|| self.snapshot.slides.first())
    }

    pub fn active_slide_deck_mut(&mut self) -> Option<&mut SlideDeck> {
        let doc_id = self.active_slides_doc_id;
        if let Some(pos) = self.snapshot.slides.iter().position(|s| s.doc_id == doc_id) {
            self.snapshot.slides.get_mut(pos)
        } else {
            self.snapshot.slides.first_mut()
        }
    }

    /// Apply Master Brand Kit palette & typography across all pages of the active deck.
    pub fn apply_brand_kit_to_deck(&mut self, cx: &mut Context<Self>) {
        self.push_slides_undo();
        let primary = self.slides_extras.brand_kit.primary_hex.clone();
        let preset_name = self.slides_extras.brand_kit.preset_name.clone();
        if let Some(deck) = self.active_slide_deck_mut() {
            for pg in &mut deck.pages {
                pg.accent_hex = primary.clone();
                for el in &mut pg.elements {
                    el.accent_hex = primary.clone();
                }
            }
            deck.revision += 1;
        }
        self.push_toast(
            &format!("已将品牌母版「{preset_name}」应用到全部幻灯片"),
            ToastKind::Success,
            cx,
        );
    }

    pub fn select_brand_kit_preset(&mut self, preset_idx: usize, cx: &mut Context<Self>) {
        if let Some(spec) = BRAND_PRESETS.get(preset_idx) {
            self.slides_extras.brand_kit.preset_name = spec.name.to_string();
            self.slides_extras.brand_kit.primary_hex = spec.primary.to_string();
            self.slides_extras.brand_kit.secondary_hex = spec.secondary.to_string();
            self.slides_extras.brand_kit.accent_hex = spec.accent.to_string();
            self.slides_extras.brand_kit.background_hex = spec.background.to_string();
            self.apply_brand_kit_to_deck(cx);
        }
    }

    /// Native Table editor operations on a slide table element.
    pub fn slide_table_add_row(&mut self, elem_id: u64) -> bool {
        self.push_slides_undo();
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "table") else {
            return false;
        };
        let cols = el.rows.first().map(|r| r.len()).unwrap_or(3).max(1);
        let row_num = el.rows.len();
        el.rows.push(
            (0..cols)
                .map(|c| {
                    if c == 0 {
                        format!("行 {row_num}")
                    } else {
                        format!("{}", (row_num * 10 + c * 5))
                    }
                })
                .collect(),
        );
        deck.revision += 1;
        true
    }

    pub fn slide_table_remove_row(&mut self, elem_id: u64) -> bool {
        self.push_slides_undo();
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "table") else {
            return false;
        };
        if el.rows.len() > 2 {
            el.rows.pop();
            deck.revision += 1;
            true
        } else {
            false
        }
    }

    pub fn slide_table_add_col(&mut self, elem_id: u64) -> bool {
        self.push_slides_undo();
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "table") else {
            return false;
        };
        let col_idx = el.rows.first().map(|r| r.len()).unwrap_or(0) + 1;
        for (ri, row) in el.rows.iter_mut().enumerate() {
            if ri == 0 {
                row.push(format!("列 {col_idx}"));
            } else {
                row.push("0".to_string());
            }
        }
        deck.revision += 1;
        true
    }

    pub fn slide_table_set_cell(&mut self, elem_id: u64, r: usize, c: usize, val: &str) -> bool {
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "table") else {
            return false;
        };
        if let Some(row) = el.rows.get_mut(r) {
            if let Some(cell) = row.get_mut(c) {
                *cell = val.to_string();
                deck.revision += 1;
                return true;
            }
        }
        false
    }

    /// Native Chart editor operations (Bar / Line / Pie + live data point editing).
    pub fn slide_chart_set_kind(&mut self, elem_id: u64, kind: SlideChartKind) {
        self.slides_extras.chart_types.insert(elem_id, kind);
    }

    pub fn slide_chart_add_point(&mut self, elem_id: u64, label: &str, value: u32) -> bool {
        self.push_slides_undo();
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "chart") else {
            return false;
        };
        el.bars.push((label.to_string(), value));
        deck.revision += 1;
        true
    }

    pub fn slide_chart_adjust_point(&mut self, elem_id: u64, idx: usize, delta: i32) -> bool {
        let slide_idx = self.active_slide_idx;
        let Some(deck) = self.active_slide_deck_mut() else {
            return false;
        };
        let Some(page) = deck.pages.get_mut(slide_idx) else {
            return false;
        };
        let Some(el) = page.elements.iter_mut().find(|e| e.id == elem_id && e.kind == "chart") else {
            return false;
        };
        if let Some((_, val)) = el.bars.get_mut(idx) {
            *val = (*val as i32 + delta).clamp(5, 500) as u32;
            deck.revision += 1;
            return true;
        }
        false
    }

    /// Add an animation item for the selected element (or active slide page).
    pub fn add_slide_animation(
        &mut self,
        category: AnimationCategory,
        trigger: AnimationTrigger,
    ) -> Option<u64> {
        let slide_idx = self.active_slide_idx;
        let deck = self.active_slide_deck()?;
        let page = deck.pages.get(slide_idx).or_else(|| deck.pages.first())?;
        let page_id = page.id;
        let target_elem_id = self.selected_slide_elem_id;
        let target_label = target_elem_id
            .and_then(|eid| page.elements.iter().find(|e| e.id == eid))
            .map(|el| {
                if el.title.trim().is_empty() {
                    format!("{} #{}", el.kind, el.id)
                } else {
                    el.title.clone()
                }
            })
            .unwrap_or_else(|| format!("幻灯片 #{}", slide_idx + 1));

        let id = self.slides_extras.next_id;
        self.slides_extras.next_id += 1;
        self.slides_extras.animations.push(SlideAnimationItem {
            id,
            page_id,
            target_elem_id,
            target_label,
            category,
            effect: category.default_effect().to_string(),
            trigger,
            duration_ms: 400,
        });
        Some(id)
    }

    pub fn reorder_slide_animation(&mut self, anim_id: u64, up: bool) {
        if let Some(pos) = self.slides_extras.animations.iter().position(|a| a.id == anim_id) {
            if up && pos > 0 {
                self.slides_extras.animations.swap(pos, pos - 1);
            } else if !up && pos + 1 < self.slides_extras.animations.len() {
                self.slides_extras.animations.swap(pos, pos + 1);
            }
        }
    }

    /// Step animation playback in presenter mode (advances animations first, then advances slide).
    pub fn presenter_step_forward(&mut self, cx: &mut Context<Self>) {
        let Some(page_id) = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)
        else {
            return;
        };
        let total_steps = self.slides_extras.total_click_steps(page_id);
        if self.slides_extras.presenter_anim_step < total_steps {
            self.slides_extras.presenter_anim_step += 1;
            self.broadcast_presenter_annotation_sync(page_id);
        } else {
            self.slides_extras.presenter_anim_step = 0;
            self.advance_presenter_slide(1, cx);
        }
    }

    pub fn broadcast_presenter_annotation_sync(&mut self, page_id: u64) -> serde_json::Value {
        let payload = self
            .slides_extras
            .build_presenter_sync_payload(page_id, self.active_slide_idx);
        self.slides_extras.last_sync_payload = Some(payload.to_string());
        self.slides_extras.sync_broadcast_count += 1;
        payload
    }

    pub fn record_presenter_laser_point(&mut self, nx: f32, ny: f32) {
        let nx = nx.clamp(0.0, 1.0);
        let ny = ny.clamp(0.0, 1.0);
        self.slides_extras.laser_trail.push((nx, ny));
        if self.slides_extras.laser_trail.len() > 14 {
            let extra = self.slides_extras.laser_trail.len() - 14;
            self.slides_extras.laser_trail.drain(0..extra);
        }
        if let Some(pid) = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)
        {
            self.broadcast_presenter_annotation_sync(pid);
        }
    }

    pub fn begin_presenter_ink_stroke(&mut self, nx: f32, ny: f32) {
        let Some(page_id) = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)
        else {
            return;
        };
        let stroke = PresenterInkStroke {
            page_id,
            color_hex: self.slides_extras.ink_color_hex.clone(),
            width: self.slides_extras.ink_width,
            points: vec![(nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0))],
        };
        self.slides_extras.ink_strokes.push(stroke);
        self.slides_extras.active_ink_drawing = true;
    }

    pub fn extend_presenter_ink_stroke(&mut self, nx: f32, ny: f32) {
        if !self.slides_extras.active_ink_drawing {
            return;
        }
        if let Some(last) = self.slides_extras.ink_strokes.last_mut() {
            last.points.push((nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0)));
        }
    }

    pub fn finish_presenter_ink_stroke(&mut self) {
        self.slides_extras.active_ink_drawing = false;
        if let Some(pid) = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)
        {
            self.broadcast_presenter_annotation_sync(pid);
        }
    }

    pub fn clear_presenter_annotations(&mut self) {
        if let Some(pid) = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)
        {
            self.slides_extras.ink_strokes.retain(|s| s.page_id != pid);
            self.slides_extras.laser_trail.clear();
            self.broadcast_presenter_annotation_sync(pid);
        }
    }

    /// Export active SlideDeck to real `.pptx` bytes via `openlark-ooxml::pptx`.
    pub fn export_active_deck_to_pptx(&mut self, cx: &mut Context<Self>) -> Result<Vec<u8>, String> {
        let deck = self
            .active_slide_deck()
            .cloned()
            .ok_or_else(|| "无活动演示文稿".to_string())?;
        if deck.pages.iter().flat_map(|p| &p.elements).any(|e| e.kind == "image") {
            let mut warnings = Vec::new();
            let bytes = openlark_core::formats::presentation_bytes(&self.snapshot, &deck, &mut warnings)?;
            let status = warnings.first().cloned().unwrap_or_else(|| format!("PPTX · {} KB", bytes.len().div_ceil(1024)));
            self.slides_extras.last_exported_pptx = Some(bytes.clone());
            self.slides_extras.last_pptx_status = status.clone();
            self.push_toast(&status, ToastKind::Success, cx);
            return Ok(bytes);
        }
        let kit = &self.slides_extras.brand_kit;
        let mut pptx_pages = Vec::with_capacity(deck.pages.len());

        for (idx, pg) in deck.pages.iter().enumerate() {
            let mut shapes = Vec::new();
            for el in &pg.elements {
                let x = (el.x as f64) / 10.0;
                let y = (el.y as f64) / 10.0;
                let w = Some((el.w.max(80) as f64) / 10.0);
                let h = Some((el.h.max(48) as f64) / 10.0);
                let mut sh = SlideShape {
                    id: format!("el-{}", el.id),
                    kind: SlideShapeKind::Rectangle,
                    x,
                    y,
                    color: el.accent_hex.clone(),
                    width: w,
                    height: h,
                    text: if el.body.is_empty() {
                        Some(el.title.clone())
                    } else {
                        Some(el.body.clone())
                    },
                    ..Default::default()
                };
                if el.kind == "table" {
                    sh.kind = SlideShapeKind::Table;
                    sh.table = Some(SlideTableData {
                        rows: el.rows.clone(),
                        header_row: true,
                        header_fill: Some(el.accent_hex.clone()),
                        border_color: Some("#DEE0E3".to_string()),
                    });
                } else if el.kind == "chart" {
                    sh.kind = SlideShapeKind::Chart;
                    let ctype = self.slides_extras.chart_kind(el.id).to_ooxml();
                    sh.chart = Some(SlideChartData {
                        chart_type: ctype,
                        title: Some(el.title.clone()),
                        categories: el.bars.iter().map(|(l, _)| l.clone()).collect(),
                        series: vec![SlideChartSeries {
                            name: el.title.clone(),
                            values: el.bars.iter().map(|(_, v)| *v as f64).collect(),
                            color: Some(el.accent_hex.clone()),
                        }],
                    });
                } else if el.kind == "textbox" {
                    sh.kind = SlideShapeKind::Text;
                }
                shapes.push(sh);
            }

            pptx_pages.push(PptxSlide {
                title: pg.title.clone(),
                body: pg.bullets.join("\n"),
                background: kit.background_hex.clone(),
                layout: if idx == 0 {
                    SlideLayout::Title
                } else {
                    SlideLayout::Default
                },
                notes: pg.notes.clone(),
                hidden: false,
                shapes,
            });
        }

        let opts = ExportPptxOptions {
            title: Some(deck.title.clone()),
            timestamp: Some("2026-06-01T00:00:00Z".to_string()),
            theme: SlideTheme {
                name: kit.preset_name.clone(),
                background: kit.background_hex.clone(),
                primary: kit.primary_hex.clone(),
                secondary: kit.secondary_hex.clone(),
                accent: kit.accent_hex.clone(),
                ..Default::default()
            },
            media: BTreeMap::new(),
            ..Default::default()
        };

        let bytes = export_slides_to_pptx_with_options(&pptx_pages, &opts)
            .map_err(|e| e.to_string())?;
        let kb = (bytes.len() as f32 / 1024.0).max(0.1);
        let status = format!("已导出 PPTX（{} 页 · {:.1} KB）", pptx_pages.len(), kb);
        self.slides_extras.last_exported_pptx = Some(bytes.clone());
        self.slides_extras.last_pptx_status = status.clone();
        self.push_toast(&status, ToastKind::Success, cx);
        Ok(bytes)
    }

    /// Import `.pptx` bytes via `openlark-ooxml::pptx::parse_pptx_to_slides` into active SlideDeck.
    pub fn import_pptx_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) -> Result<usize, String> {
        let parsed = parse_pptx_to_slides(bytes).map_err(|e| e.to_string())?;
        let count = parsed.pages.len();
        self.push_slides_undo();
        let accent = self.slides_extras.brand_kit.primary_hex.clone();
        if let Some(deck) = self.active_slide_deck_mut() {
            let first_pid = deck.pages.iter().map(|p| p.id).max().unwrap_or(0) + 1;
            let mut next_eid = 500u64;
            for (next_pid, p) in (first_pid..).zip(parsed.pages) {
                let bullets: Vec<String> = p
                    .body
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(ToString::to_string)
                    .collect();
                let mut elements = Vec::new();
                for sh in p.shapes {
                    let kind = if sh.table.is_some() {
                        "table".to_string()
                    } else if sh.chart.is_some() {
                        "chart".to_string()
                    } else if sh.kind == SlideShapeKind::Text {
                        "textbox".to_string()
                    } else {
                        "shape:rounded-rectangle".to_string()
                    };
                    let rows = sh.table.map(|t| t.rows).unwrap_or_default();
                    let bars = sh
                        .chart
                        .map(|c| {
                            let vals = c.series.first().map(|s| &s.values[..]).unwrap_or(&[]);
                            c.categories
                                .into_iter()
                                .enumerate()
                                .map(|(i, cat)| (cat, vals.get(i).copied().unwrap_or(10.0) as u32))
                                .collect()
                        })
                        .unwrap_or_default();
                    elements.push(SlideElement {
                        id: next_eid,
                        kind,
                        title: sh.text.clone().unwrap_or_else(|| "导入元素".to_string()),
                        body: sh.text.unwrap_or_default(),
                        accent_hex: if sh.color.is_empty() {
                            accent.clone()
                        } else {
                            sh.color
                        },
                        x: (sh.x * 10.0).round() as i32,
                        y: (sh.y * 10.0).round() as i32,
                        w: (sh.width.unwrap_or(28.0) * 10.0).round() as i32,
                        h: (sh.height.unwrap_or(16.0) * 10.0).round() as i32,
                        rows,
                        bars,
                    });
                    next_eid += 1;
                }
                deck.pages.push(SlidePage {
                    id: next_pid,
                    title: if p.title.trim().is_empty() {
                        format!("导入页 #{next_pid}")
                    } else {
                        p.title
                    },
                    subtitle: "来自 PPTX 导入".to_string(),
                    bullets,
                    accent_hex: accent.clone(),
                    notes: p.notes,
                    elements,
                });
            }
            deck.revision += 1;
        }
        let status = format!("已导入 PPTX（新增 {count} 页）");
        self.slides_extras.last_pptx_status = status.clone();
        self.push_toast(&status, ToastKind::Success, cx);
        Ok(count)
    }

    /// Add a slide-scoped comment to the current page.
    pub fn add_slide_comment(&mut self, body: &str, cx: &mut Context<Self>) -> Option<u64> {
        let page_id = self
            .active_slide_deck()
            .and_then(|d| d.pages.get(self.active_slide_idx))
            .map(|p| p.id)?;
        let id = self.slides_extras.next_id;
        self.slides_extras.next_id += 1;
        self.slides_extras.comments.push(SlideComment {
            id,
            page_id,
            author: "Kay".to_string(),
            body: body.to_string(),
            created_at: "刚刚".to_string(),
            resolved: false,
            replies: Vec::new(),
        });
        self.push_toast("已添加幻灯片批注评论", ToastKind::Success, cx);
        Some(id)
    }

    pub fn toggle_slide_comment_resolved(&mut self, comment_id: u64) {
        if let Some(c) = self
            .slides_extras
            .comments
            .iter_mut()
            .find(|c| c.id == comment_id)
        {
            c.resolved = !c.resolved;
        }
    }

    pub fn save_slide_version_snapshot(&mut self, label: Option<&str>, cx: &mut Context<Self>) -> Option<u64> {
        let deck = self.active_slide_deck()?.clone();
        let id = self.slides_extras.next_id;
        self.slides_extras.next_id += 1;
        let ver_label = label
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("版本快照 v{}", deck.revision));
        self.slides_extras.versions.insert(
            0,
            SlideVersionSnapshot {
                id,
                label: ver_label.clone(),
                timestamp: "刚刚保存".to_string(),
                revision: deck.revision,
                pages: deck.pages,
            },
        );
        self.push_toast(&format!("已保存「{ver_label}」"), ToastKind::Success, cx);
        Some(id)
    }

    pub fn restore_slide_version(&mut self, version_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(snap) = self
            .slides_extras
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .cloned()
        else {
            return false;
        };
        self.push_slides_undo();
        let mut new_len = None;
        if let Some(deck) = self.active_slide_deck_mut() {
            deck.pages = snap.pages;
            deck.revision += 1;
            new_len = Some(deck.pages.len());
        }
        if let Some(len) = new_len {
            if self.active_slide_idx >= len {
                self.active_slide_idx = len.saturating_sub(1);
            }
        }
        self.push_toast(&format!("已恢复至「{}」", snap.label), ToastKind::Success, cx);
        true
    }
}

// ── Custom Canvas Elements: Live Line/Pie Charts & Presenter Laser/Ink Overlay ───────

pub struct SlideChartPlot {
    pub kind: SlideChartKind,
    pub bars: Vec<(String, u32)>,
    pub accent: Color,
    pub muted: Color,
}

impl Element for SlideChartPlot {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Percent(1.0),
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&ElementId>,
        _bounds: Rect,
        _state: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        _state: &mut (),
        _pre: &mut (),
        _window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        let w = bounds.size.x.max(20.0);
        let h = bounds.size.y.max(20.0);
        let max_v = self.bars.iter().map(|(_, v)| *v).max().unwrap_or(100).max(1) as f32;
        let palette = [
            self.accent,
            Color::rgb_u8(0, 180, 42),
            Color::rgb_u8(255, 136, 0),
            Color::rgb_u8(124, 58, 237),
            Color::rgb_u8(245, 74, 69),
        ];

        match self.kind {
            SlideChartKind::Line => {
                let pad = 12.0;
                let plot_w = (w - pad * 2.0).max(10.0);
                let plot_h = (h - pad * 2.0).max(10.0);
                // Baseline
                painter.stroke_line(
                    Point2D::new(bounds.origin.x + pad, bounds.origin.y + h - pad),
                    Point2D::new(bounds.origin.x + w - pad, bounds.origin.y + h - pad),
                    self.muted,
                    1.0,
                );
                let n = self.bars.len().max(1);
                let mut pts = Vec::with_capacity(n);
                for (i, (_, v)) in self.bars.iter().enumerate() {
                    let t = if n <= 1 { 0.5 } else { i as f32 / (n - 1) as f32 };
                    let ratio = (*v as f32 / max_v).clamp(0.05, 1.0);
                    let px = bounds.origin.x + pad + t * plot_w;
                    let py = bounds.origin.y + h - pad - ratio * plot_h;
                    pts.push(Point2D::new(px, py));
                }
                for seg in pts.windows(2) {
                    painter.stroke_line(seg[0], seg[1], self.accent, 2.4);
                }
                for pt in pts {
                    painter.fill_oval(Rect::xywh(pt.x - 4.0, pt.y - 4.0, 8.0, 8.0), self.accent);
                    painter.stroke_oval(Rect::xywh(pt.x - 4.0, pt.y - 4.0, 8.0, 8.0), Color::WHITE, 1.5);
                }
            }
            SlideChartKind::Pie => {
                let cx = bounds.origin.x + w * 0.5;
                let cy = bounds.origin.y + h * 0.5;
                let r = (w.min(h) * 0.42).max(12.0);
                let total: f32 = self.bars.iter().map(|(_, v)| *v as f32).sum::<f32>().max(1.0);
                let mut angle = -TAU * 0.25;
                for (i, (_, v)) in self.bars.iter().enumerate() {
                    let sweep = ((*v as f32) / total) * TAU;
                    let steps = ((sweep / 0.25).ceil() as usize).clamp(3, 24);
                    let mut poly = Vec::with_capacity(steps + 2);
                    poly.push(Point2D::new(cx, cy));
                    for s in 0..=steps {
                        let a = angle + sweep * (s as f32 / steps as f32);
                        poly.push(Point2D::new(cx + r * a.cos(), cy + r * a.sin()));
                    }
                    painter.fill_polygon(&poly, palette[i % palette.len()]);
                    angle += sweep;
                }
                // Donut center cutout
                let ir = r * 0.44;
                painter.fill_oval(
                    Rect::xywh(cx - ir, cy - ir, ir * 2.0, ir * 2.0),
                    Color::WHITE,
                );
            }
            SlideChartKind::Bar => {
                let pad = 10.0;
                let n = self.bars.len().max(1);
                let slot_w = (w - pad * 2.0) / n as f32;
                let bar_w = (slot_w * 0.58).clamp(8.0, 28.0);
                let plot_h = (h - pad * 2.0).max(10.0);
                for (i, (_, v)) in self.bars.iter().enumerate() {
                    let ratio = (*v as f32 / max_v).clamp(0.1, 1.0);
                    let bh = ratio * plot_h;
                    let bx = bounds.origin.x + pad + i as f32 * slot_w + (slot_w - bar_w) * 0.5;
                    let by = bounds.origin.y + h - pad - bh;
                    painter.fill_round_rect(
                        Rect::xywh(bx, by, bar_w, bh),
                        3.0,
                        palette[i % palette.len()],
                    );
                }
            }
        }
    }
}

impl IntoElement for SlideChartPlot {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

/// Presenter overlay painting live laser dot trail + live pen ink strokes over the slide stage.
pub struct PresenterAnnotationCanvas {
    pub laser_trail: Vec<(f32, f32)>,
    pub strokes: Vec<PresenterInkStroke>,
}

impl Element for PresenterAnnotationCanvas {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("slides-presenter-annotation-canvas"))
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Percent(1.0),
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&ElementId>,
        _bounds: Rect,
        _state: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        _state: &mut (),
        _pre: &mut (),
        _window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        let w = bounds.size.x.max(1.0);
        let h = bounds.size.y.max(1.0);

        // 1. Live pen ink strokes
        for stroke in &self.strokes {
            let col = hex_color(&stroke.color_hex, Color::rgb_u8(245, 74, 69));
            let pts: Vec<Point2D> = stroke
                .points
                .iter()
                .map(|&(nx, ny)| Point2D::new(bounds.origin.x + nx * w, bounds.origin.y + ny * h))
                .collect();
            for seg in pts.windows(2) {
                painter.stroke_line(seg[0], seg[1], col, stroke.width.max(1.5));
            }
            if pts.len() == 1 {
                let p = pts[0];
                let r = stroke.width.max(2.0);
                painter.fill_oval(Rect::xywh(p.x - r, p.y - r, r * 2.0, r * 2.0), col);
            }
        }

        // 2. Laser pointer glowing dot + fading trail
        let n = self.laser_trail.len();
        for (idx, &(nx, ny)) in self.laser_trail.iter().enumerate() {
            let t = (idx + 1) as f32 / (n.max(1) as f32);
            let px = bounds.origin.x + nx * w;
            let py = bounds.origin.y + ny * h;
            let r = 2.5 + 5.5 * t;
            let glow = Color::rgba_u8(245, 74, 69, 0.25 * t);
            painter.fill_oval(Rect::xywh(px - r * 1.8, py - r * 1.8, r * 3.6, r * 3.6), glow);
            let core = Color::rgba_u8(255, 56, 56, 0.35 + 0.65 * t);
            painter.fill_oval(Rect::xywh(px - r * 0.7, py - r * 0.7, r * 1.4, r * 1.4), core);
        }
    }
}

impl IntoElement for PresenterAnnotationCanvas {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

// ── Toolbar Extras Strip (Brand Kit / Table&Chart / Animations / Comments&Ver / PPTX)

pub fn render_slides_extras_toolbar_strip(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let active = view.slides_extras.active_panel;
    let make_btn = |id: &'static str,
                    label: &'static str,
                    panel: SlidesSidePanel,
                    ent: Entity<OpenLarkAppView>| {
        let on = active == panel;
        h_flex()
            .id(id)
            .h(26.0)
            .px(8.0)
            .items_center()
            .rounded(5.0)
            .cursor_pointer()
            .bg(if on { theme.active_bg } else { Color::TRANSPARENT })
            .hover(move |s| s.bg(if on { theme.active_bg } else { theme.hover_bg }))
            .on_click(move |_, _, app| {
                ent.update(app, |this, tcx| {
                    this.slides_extras.active_panel = if this.slides_extras.active_panel == panel {
                        SlidesSidePanel::None
                    } else {
                        panel
                    };
                    tcx.notify();
                });
            })
            .child(
                text(label)
                    .size(11.5)
                    .weight(if on { 600 } else { 500 })
                    .color(if on {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            )
    };

    let e_exp = entity.clone();
    let e_imp = entity.clone();

    h_flex()
        .id("slides-extras-bar")
        .w_full()
        .h(34.0)
        .flex_shrink_0()
        .px(12.0)
        .gap(6.0)
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .gap(4.0)
                .items_center()
                .child(make_btn(
                    "slides-panel-brand",
                    "母版与品牌套件",
                    SlidesSidePanel::BrandKit,
                    entity.clone(),
                ))
                .child(make_btn(
                    "slides-panel-data",
                    "表格/图表数据",
                    SlidesSidePanel::DataEditor,
                    entity.clone(),
                ))
                .child(make_btn(
                    "slides-panel-anim",
                    "动画时间线",
                    SlidesSidePanel::Animations,
                    entity.clone(),
                ))
                .child(make_btn(
                    "slides-panel-comments",
                    "评论与版本",
                    SlidesSidePanel::CommentsVersions,
                    entity,
                )),
        )
        .child(
            h_flex()
                .gap(6.0)
                .items_center()
                .child(
                    text(view.slides_extras.last_pptx_status.clone())
                        .size(11.0)
                        .color(theme.kit.text_muted),
                )
                .child(
                    h_flex()
                        .id("slides-pptx-import")
                        .h(24.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_imp.update(app, |this, tcx| {
                                let bytes = match this.slides_extras.last_exported_pptx.clone() {
                                    Some(b) => Ok(b),
                                    None => this.export_active_deck_to_pptx(tcx),
                                };
                                if let Ok(b) = bytes {
                                    let _ = this.import_pptx_bytes(&b, tcx);
                                }
                                tcx.notify();
                            });
                        })
                        .child(text("导入 PPTX").size(11.0).weight(500).color(theme.kit.text_primary)),
                )
                .child(
                    h_flex()
                        .id("slides-pptx-export")
                        .h(24.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.kit.accent_hover))
                        .on_click(move |_, _, app| {
                            e_exp.update(app, |this, tcx| {
                                let _ = this.export_active_deck_to_pptx(tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("导出 PPTX").size(11.0).weight(600).color(Color::WHITE)),
                ),
        )
}

// ── Studio Extras Side Panel Renderer ────────────────────────────────────────────────

pub fn render_slides_extras_side_panel(
    view: &OpenLarkAppView,
    active_page: &SlidePage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    let panel = view.slides_extras.active_panel;
    if panel == SlidesSidePanel::None {
        return None;
    }

    let e_close = entity.clone();
    let title = match panel {
        SlidesSidePanel::BrandKit => "母版与品牌套件",
        SlidesSidePanel::DataEditor => "嵌入式表格与图表",
        SlidesSidePanel::Animations => "分步动画编排器",
        SlidesSidePanel::CommentsVersions => "幻灯片评论与版本历史",
        SlidesSidePanel::None => "",
    };

    let body = match panel {
        SlidesSidePanel::BrandKit => render_brand_kit_panel_body(view, theme, entity.clone()),
        SlidesSidePanel::DataEditor => {
            render_data_editor_panel_body(view, active_page, theme, entity.clone())
        }
        SlidesSidePanel::Animations => {
            render_animations_panel_body(view, active_page, theme, entity.clone())
        }
        SlidesSidePanel::CommentsVersions => {
            render_comments_versions_panel_body(view, active_page, theme, entity.clone())
        }
        SlidesSidePanel::None => div(),
    };

    Some(
        v_flex()
            .id("slides-extras-drawer")
            .w(276.0)
            .h_full()
            .flex_shrink_0()
            .bg(theme.canvas_bg)
            .border_1()
            .border_color(theme.kit.border)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .h(38.0)
                    .px(12.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text(title)
                            .size(13.0)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    )
                    .child(icons::icon_button(
                        "slides-extras-close",
                        icons::close(12.5, theme.kit.text_muted),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_close.update(app, |this, tcx| {
                                this.slides_extras.active_panel = SlidesSidePanel::None;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .p(12.0)
                    .gap(12.0)
                    .overflow_scroll()
                    .child(body),
            ),
    )
}

fn render_brand_kit_panel_body(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let kit = &view.slides_extras.brand_kit;
    let mut presets_col = v_flex().w_full().gap(6.0);
    for (idx, p) in BRAND_PRESETS.iter().enumerate() {
        let active = kit.preset_name == p.name;
        let e_p = entity.clone();
        presets_col = presets_col.child(
            h_flex()
                .id(("slides-brand-preset", idx))
                .w_full()
                .h(34.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .rounded(6.0)
                .bg(if active { theme.active_bg } else { theme.sidebar_bg })
                .border_1()
                .border_color(if active { theme.kit.accent } else { theme.kit.border })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_p.update(app, |this, tcx| {
                        this.select_brand_kit_preset(idx, tcx);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(div().size(12.0).rounded_full().bg(hex_color(p.primary, theme.kit.accent)))
                        .child(div().size(12.0).rounded_full().bg(hex_color(p.secondary, theme.kit.accent)))
                        .child(div().size(12.0).rounded_full().bg(hex_color(p.accent, theme.kit.accent))),
                )
                .child(
                    text(p.name)
                        .size(12.0)
                        .weight(if active { 600 } else { 500 })
                        .color(theme.kit.text_primary),
                ),
        );
    }

    let e_scale_dec = entity.clone();
    let e_scale_inc = entity.clone();
    let e_footer_lay = entity.clone();
    let e_footer_tog = entity.clone();
    let e_apply_all = entity;

    v_flex()
        .id("slides-brand-kit-editor")
        .w_full()
        .gap(10.0)
        .child(text("品牌母版预设").size(12.0).weight(600).color(theme.kit.text_secondary))
        .child(presets_col)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(format!("标题字号比例: {:.0}%", kit.heading_scale * 100.0))
                        .size(11.5)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .child(
                            h_flex()
                                .id("slides-brand-scale-dec")
                                .size(24.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_scale_dec.update(app, |this, tcx| {
                                        this.slides_extras.brand_kit.heading_scale =
                                            (this.slides_extras.brand_kit.heading_scale - 0.1).clamp(0.8, 1.4);
                                        tcx.notify();
                                    });
                                })
                                .child(text("-").size(12.0).color(theme.kit.text_primary)),
                        )
                        .child(
                            h_flex()
                                .id("slides-brand-scale-inc")
                                .size(24.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_scale_inc.update(app, |this, tcx| {
                                        this.slides_extras.brand_kit.heading_scale =
                                            (this.slides_extras.brand_kit.heading_scale + 0.1).clamp(0.8, 1.4);
                                        tcx.notify();
                                    });
                                })
                                .child(text("+").size(12.0).color(theme.kit.text_primary)),
                        ),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(text("页脚与 Logo 布局").size(11.5).color(theme.kit.text_secondary))
                .child(
                    h_flex()
                        .id("slides-brand-footer-layout")
                        .px(8.0)
                        .h(24.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_footer_lay.update(app, |this, tcx| {
                                this.slides_extras.brand_kit.footer_layout =
                                    this.slides_extras.brand_kit.footer_layout.cycle();
                                tcx.notify();
                            });
                        })
                        .child(
                            text(kit.footer_layout.label())
                                .size(11.0)
                                .color(theme.kit.accent),
                        ),
                ),
        )
        .child(
            h_flex()
                .id("slides-brand-footer-toggle")
                .w_full()
                .h(28.0)
                .px(8.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .bg(theme.sidebar_bg)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_footer_tog.update(app, |this, tcx| {
                        this.slides_extras.brand_kit.show_footer =
                            !this.slides_extras.brand_kit.show_footer;
                        tcx.notify();
                    });
                })
                .child(text("显示母版页脚与 Logo").size(11.5).color(theme.kit.text_primary))
                .child(
                    text(if kit.show_footer { "开启" } else { "关闭" })
                        .size(11.0)
                        .weight(600)
                        .color(theme.kit.accent),
                ),
        )
        .child(
            h_flex()
                .id("slides-brand-apply-all")
                .w_full()
                .h(30.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .bg(theme.kit.accent)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_apply_all.update(app, |this, tcx| {
                        this.apply_brand_kit_to_deck(tcx);
                        tcx.notify();
                    });
                })
                .child(text("应用到全部幻灯片").size(12.0).weight(600).color(Color::WHITE)),
        )
}

fn render_data_editor_panel_body(
    view: &OpenLarkAppView,
    active_page: &SlidePage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let selected = view
        .selected_slide_elem_id
        .and_then(|eid| active_page.elements.iter().find(|e| e.id == eid));
    let e_ins_tbl = entity.clone();
    let e_ins_bar = entity.clone();
    let e_ins_line = entity.clone();
    let e_ins_pie = entity.clone();

    let mut col = v_flex()
        .id("slides-data-editor-panel")
        .w_full()
        .gap(10.0)
        .child(
            h_flex()
                .w_full()
                .gap(4.0)
                .flex_wrap()
                .child(
                    h_flex()
                        .id("slides-quick-table")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            e_ins_tbl.update(app, |this, tcx| {
                                this.add_slide_element("table", Some(win), tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("+ 数据表").size(11.0).weight(600).color(theme.kit.accent)),
                )
                .child(
                    h_flex()
                        .id("slides-quick-chart-bar")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            e_ins_bar.update(app, |this, tcx| {
                                this.add_slide_element("chart", Some(win), tcx);
                                if let Some(eid) = this.selected_slide_elem_id {
                                    this.slide_chart_set_kind(eid, SlideChartKind::Bar);
                                }
                                tcx.notify();
                            });
                        })
                        .child(text("+ 柱状图").size(11.0).color(theme.kit.text_primary)),
                )
                .child(
                    h_flex()
                        .id("slides-quick-chart-line")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            e_ins_line.update(app, |this, tcx| {
                                this.add_slide_element("chart", Some(win), tcx);
                                if let Some(eid) = this.selected_slide_elem_id {
                                    this.slide_chart_set_kind(eid, SlideChartKind::Line);
                                }
                                tcx.notify();
                            });
                        })
                        .child(text("+ 折线图").size(11.0).color(theme.kit.text_primary)),
                )
                .child(
                    h_flex()
                        .id("slides-quick-chart-pie")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            e_ins_pie.update(app, |this, tcx| {
                                this.add_slide_element("chart", Some(win), tcx);
                                if let Some(eid) = this.selected_slide_elem_id {
                                    this.slide_chart_set_kind(eid, SlideChartKind::Pie);
                                }
                                tcx.notify();
                            });
                        })
                        .child(text("+ 饼图").size(11.0).color(theme.kit.text_primary)),
                ),
        );

    match selected {
        Some(el) if el.kind == "table" => {
            let eid = el.id;
            let e_ar = entity.clone();
            let e_rr = entity.clone();
            let e_ac = entity.clone();
            col = col.child(
                v_flex()
                    .w_full()
                    .p(8.0)
                    .gap(8.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .child(
                        text(format!(
                            "当前表格 ({} 行 × {} 列)",
                            el.rows.len(),
                            el.rows.first().map(|r| r.len()).unwrap_or(0)
                        ))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                    )
                    .child(
                        h_flex()
                            .gap(4.0)
                            .child(
                                h_flex()
                                    .id("slides-tbl-add-row")
                                    .px(7.0)
                                    .h(24.0)
                                    .items_center()
                                    .rounded(4.0)
                                    .bg(theme.canvas_bg)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_ar.update(app, |this, tcx| {
                                            this.slide_table_add_row(eid);
                                            tcx.notify();
                                        });
                                    })
                                    .child(text("+行").size(11.0).color(theme.kit.accent)),
                            )
                            .child(
                                h_flex()
                                    .id("slides-tbl-del-row")
                                    .px(7.0)
                                    .h(24.0)
                                    .items_center()
                                    .rounded(4.0)
                                    .bg(theme.canvas_bg)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_rr.update(app, |this, tcx| {
                                            this.slide_table_remove_row(eid);
                                            tcx.notify();
                                        });
                                    })
                                    .child(text("-行").size(11.0).color(theme.kit.text_secondary)),
                            )
                            .child(
                                h_flex()
                                    .id("slides-tbl-add-col")
                                    .px(7.0)
                                    .h(24.0)
                                    .items_center()
                                    .rounded(4.0)
                                    .bg(theme.canvas_bg)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_ac.update(app, |this, tcx| {
                                            this.slide_table_add_col(eid);
                                            tcx.notify();
                                        });
                                    })
                                    .child(text("+列").size(11.0).color(theme.kit.accent)),
                            ),
                    ),
            );
        }
        Some(el) if el.kind == "chart" => {
            let eid = el.id;
            let cur_kind = view.slides_extras.chart_kind(eid);
            let mut kind_row = h_flex().gap(4.0);
            for k in SlideChartKind::ALL {
                let on = k == cur_kind;
                let e_k = entity.clone();
                kind_row = kind_row.child(
                    h_flex()
                        .id(("slides-chart-kind", k as usize))
                        .px(8.0)
                        .h(24.0)
                        .items_center()
                        .rounded(4.0)
                        .bg(if on { theme.kit.accent } else { theme.canvas_bg })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_k.update(app, |this, tcx| {
                                this.slide_chart_set_kind(eid, k);
                                tcx.notify();
                            });
                        })
                        .child(
                            text(k.label())
                                .size(11.0)
                                .color(if on { Color::WHITE } else { theme.kit.text_primary }),
                        ),
                );
            }
            let mut series_col = v_flex().w_full().gap(4.0);
            for (bi, (lbl, val)) in el.bars.iter().enumerate() {
                let e_dec = entity.clone();
                let e_inc = entity.clone();
                series_col = series_col.child(
                    h_flex()
                        .w_full()
                        .h(26.0)
                        .px(6.0)
                        .items_center()
                        .justify_between()
                        .rounded(4.0)
                        .bg(theme.canvas_bg)
                        .child(text(format!("{lbl}: {val}")).size(11.5).color(theme.kit.text_primary))
                        .child(
                            h_flex()
                                .gap(4.0)
                                .child(
                                    h_flex()
                                        .id(("slides-chart-dec", bi))
                                        .size(20.0)
                                        .items_center()
                                        .justify_center()
                                        .rounded(3.0)
                                        .bg(theme.sidebar_bg)
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_dec.update(app, |this, tcx| {
                                                this.slide_chart_adjust_point(eid, bi, -10);
                                                tcx.notify();
                                            });
                                        })
                                        .child(text("-").size(11.0).color(theme.kit.text_primary)),
                                )
                                .child(
                                    h_flex()
                                        .id(("slides-chart-inc", bi))
                                        .size(20.0)
                                        .items_center()
                                        .justify_center()
                                        .rounded(3.0)
                                        .bg(theme.sidebar_bg)
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_inc.update(app, |this, tcx| {
                                                this.slide_chart_adjust_point(eid, bi, 10);
                                                tcx.notify();
                                            });
                                        })
                                        .child(text("+").size(11.0).color(theme.kit.text_primary)),
                                ),
                        ),
                );
            }
            let e_add_pt = entity;
            let next_n = el.bars.len() + 1;
            col = col.child(
                v_flex()
                    .w_full()
                    .p(8.0)
                    .gap(8.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .child(text("图表类型").size(11.5).weight(600).color(theme.kit.text_secondary))
                    .child(kind_row)
                    .child(series_col)
                    .child(
                        h_flex()
                            .id("slides-chart-add-pt")
                            .h(26.0)
                            .items_center()
                            .justify_center()
                            .rounded(5.0)
                            .bg(theme.active_bg)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_add_pt.update(app, |this, tcx| {
                                    this.slide_chart_add_point(eid, &format!("Q{next_n}"), 75);
                                    tcx.notify();
                                });
                            })
                            .child(text("+ 新增数据项").size(11.0).weight(600).color(theme.kit.accent)),
                    ),
            );
        }
        _ => {
            col = col.child(
                text("点击上方按钮插入数据表/柱状图/折线图/饼图，或选中画布上的表格与图表进行实时数据编辑。")
                    .size(11.5)
                    .color(theme.kit.text_muted),
            );
        }
    }

    col
}

fn render_animations_panel_body(
    view: &OpenLarkAppView,
    active_page: &SlidePage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let anims = view.slides_extras.page_animations(active_page.id);
    let e_add_ent = entity.clone();
    let e_add_emp = entity.clone();
    let e_add_ext = entity.clone();

    let mut list = v_flex().w_full().gap(6.0);
    for (idx, anim) in anims.iter().enumerate() {
        let aid = anim.id;
        let e_trig = entity.clone();
        let e_up = entity.clone();
        let e_del = entity.clone();
        list = list.child(
            v_flex()
                .id(("slides-anim-item", idx))
                .w_full()
                .p(8.0)
                .gap(5.0)
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!(
                                "{}. [{}] {}",
                                idx + 1,
                                anim.category.label(),
                                anim.target_label
                            ))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .gap(4.0)
                                .child(
                                    h_flex()
                                        .id(("slides-anim-up", idx))
                                        .px(4.0)
                                        .h(20.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(theme.canvas_bg)
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_up.update(app, |this, tcx| {
                                                this.reorder_slide_animation(aid, true);
                                                tcx.notify();
                                            });
                                        })
                                        .child(text("↑").size(10.5).color(theme.kit.text_secondary)),
                                )
                                .child(
                                    h_flex()
                                        .id(("slides-anim-del", idx))
                                        .px(4.0)
                                        .h(20.0)
                                        .items_center()
                                        .rounded(4.0)
                                        .bg(theme.canvas_bg)
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_del.update(app, |this, tcx| {
                                                this.slides_extras.animations.retain(|a| a.id != aid);
                                                tcx.notify();
                                            });
                                        })
                                        .child(icons::close(10.0, theme.kit.text_muted)),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .id(("slides-anim-trig", idx))
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_trig.update(app, |this, tcx| {
                                        if let Some(a) = this
                                            .slides_extras
                                            .animations
                                            .iter_mut()
                                            .find(|a| a.id == aid)
                                        {
                                            a.trigger = a.trigger.cycle();
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(anim.trigger.label())
                                        .size(10.5)
                                        .color(theme.kit.accent),
                                ),
                        )
                        .child(
                            text(format!("{} · {}ms", anim.effect, anim.duration_ms))
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        ),
                ),
        );
    }

    v_flex()
        .id("slides-animation-timeline")
        .w_full()
        .gap(10.0)
        .child(
            h_flex()
                .w_full()
                .gap(4.0)
                .child(
                    h_flex()
                        .id("slides-anim-add-entrance")
                        .flex_1()
                        .h(26.0)
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_add_ent.update(app, |this, tcx| {
                                this.add_slide_animation(
                                    AnimationCategory::Entrance,
                                    AnimationTrigger::OnClick,
                                );
                                tcx.notify();
                            });
                        })
                        .child(text("+ 进入").size(11.0).weight(600).color(theme.kit.accent)),
                )
                .child(
                    h_flex()
                        .id("slides-anim-add-emphasis")
                        .flex_1()
                        .h(26.0)
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_add_emp.update(app, |this, tcx| {
                                this.add_slide_animation(
                                    AnimationCategory::Emphasis,
                                    AnimationTrigger::AfterPrevious,
                                );
                                tcx.notify();
                            });
                        })
                        .child(text("+ 强调").size(11.0).color(theme.kit.text_primary)),
                )
                .child(
                    h_flex()
                        .id("slides-anim-add-exit")
                        .flex_1()
                        .h(26.0)
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_add_ext.update(app, |this, tcx| {
                                this.add_slide_animation(
                                    AnimationCategory::Exit,
                                    AnimationTrigger::OnClick,
                                );
                                tcx.notify();
                            });
                        })
                        .child(text("+ 退出").size(11.0).color(theme.kit.text_primary)),
                ),
        )
        .child(
            text(format!(
                "本页动画序列 ({} 项 · 放映步数 {})",
                anims.len(),
                view.slides_extras.total_click_steps(active_page.id)
            ))
            .size(11.5)
            .color(theme.kit.text_secondary),
        )
        .child(list)
}

fn render_comments_versions_panel_body(
    view: &OpenLarkAppView,
    active_page: &SlidePage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add_c = entity.clone();
    let e_save_v = entity.clone();
    let page_comments: Vec<&SlideComment> = view
        .slides_extras
        .comments
        .iter()
        .filter(|c| c.page_id == active_page.id)
        .collect();

    let mut comments_col = v_flex().w_full().gap(6.0);
    for c in &page_comments {
        let cid = c.id;
        let e_res = entity.clone();
        comments_col = comments_col.child(
            v_flex()
                .id(("slides-comment", cid as usize))
                .w_full()
                .p(8.0)
                .gap(4.0)
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!("{} · {}", c.author, c.created_at))
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .id(("slides-comment-resolve", cid as usize))
                                .px(6.0)
                                .py(1.5)
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_res.update(app, |this, tcx| {
                                        this.toggle_slide_comment_resolved(cid);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if c.resolved { "已解决" } else { "标记解决" })
                                        .size(10.0)
                                        .color(if c.resolved {
                                            Color::rgb_u8(0, 148, 36)
                                        } else {
                                            theme.kit.accent
                                        }),
                                ),
                        ),
                )
                .child(text(c.body.clone()).size(11.5).color(theme.kit.text_secondary)),
        );
    }

    let mut versions_col = v_flex().w_full().gap(6.0);
    for v in &view.slides_extras.versions {
        let vid = v.id;
        let e_rest = entity.clone();
        versions_col = versions_col.child(
            h_flex()
                .id(("slides-version", vid as usize))
                .w_full()
                .p(8.0)
                .items_center()
                .justify_between()
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(text(v.label.clone()).size(11.5).weight(600).color(theme.kit.text_primary))
                        .child(
                            text(format!("{} · {} 页", v.timestamp, v.pages.len()))
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    h_flex()
                        .id(("slides-version-restore", vid as usize))
                        .px(7.0)
                        .h(24.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_rest.update(app, |this, tcx| {
                                this.restore_slide_version(vid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("恢复").size(11.0).weight(600).color(theme.kit.accent)),
                ),
        );
    }

    v_flex()
        .id("slides-comments-versions-panel")
        .w_full()
        .gap(10.0)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(format!("本页评论 ({})", page_comments.len()))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .id("slides-comment-add")
                        .px(8.0)
                        .h(24.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_add_c.update(app, |this, tcx| {
                                this.add_slide_comment("请确认本页数据与配色细节。", tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("+ 评论").size(11.0).weight(600).color(theme.kit.accent)),
                ),
        )
        .child(comments_col)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(format!("版本快照 ({})", view.slides_extras.versions.len()))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .id("slides-version-save")
                        .px(8.0)
                        .h(24.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_save_v.update(app, |this, tcx| {
                                this.save_slide_version_snapshot(None, tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("保存快照").size(11.0).weight(600).color(Color::WHITE)),
                ),
        )
        .child(versions_col)
}
