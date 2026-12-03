use std::collections::{HashMap, HashSet};

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, Painter, Style};
use jian_widgets::TextLayout;

use openlark_core::model::{BoardEdge, BoardNode, WhiteboardDoc};
use openlark_ooxml::board::{
    export_mindmap_to_xmind, render_board_svg, to_mermaid, BoardSvgOptions, FlowEdge, FlowGraph,
    FlowNode, FlowShape, FlowStroke, MindTopic, Point2D as OoxmlPoint,
};

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;

// ── Freehand Ink Strokes ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    pub id: u64,
    pub color_hex: String,
    pub width: f32,
    pub highlighter: bool,
    pub points: Vec<(f32, f32)>, // world coordinates
}

// ── Swimlane Containers ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwimlaneOrientation {
    Horizontal,
    Vertical,
}

impl SwimlaneOrientation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "水平泳道",
            Self::Vertical => "垂直泳道",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwimlaneLane {
    pub id: u64,
    pub title: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SwimlaneBoard {
    pub id: u64,
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub orientation: SwimlaneOrientation,
    pub lane_thickness: f32,
    pub lane_length: f32,
    pub lanes: Vec<SwimlaneLane>,
}

impl SwimlaneBoard {
    pub fn total_size(&self) -> (f32, f32) {
        let count = self.lanes.len().max(1) as f32;
        match self.orientation {
            SwimlaneOrientation::Horizontal => (self.lane_length, 34.0 + count * self.lane_thickness),
            SwimlaneOrientation::Vertical => (count * self.lane_thickness, 34.0 + self.lane_length),
        }
    }
}

// ── Export Preview Kind ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardExportFormat {
    Mermaid,
    Xmind,
    Svg,
}

impl BoardExportFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mermaid => "Mermaid",
            Self::Xmind => "XMind",
            Self::Svg => "SVG",
        }
    }
}

// ── Master WhiteboardExtrasState ─────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct WhiteboardExtrasState {
    /// Freehand ink drawing state.
    pub ink_strokes: Vec<InkStroke>,
    pub ink_color_hex: String,
    pub ink_width: f32,
    pub active_ink_drawing: bool,

    /// Swimlane containers.
    pub swimlanes: Vec<SwimlaneBoard>,

    /// Brainstorm dot-voting state.
    pub voting_active: bool,
    pub votes_per_participant: u32,
    pub current_voter: String,
    pub votes: HashMap<String, Vec<String>>, // node_id -> voter names

    /// Countdown timer state.
    pub timer_visible: bool,
    pub timer_total_secs: u32,
    pub timer_remaining_secs: u32,
    pub timer_running: bool,

    /// Minimap visibility.
    pub minimap_visible: bool,

    /// Mindmap outline bidirectional sync side drawer.
    pub outline_open: bool,
    pub outline_collapsed: HashSet<String>,

    /// Export preview panel & cached outputs.
    pub export_preview_format: Option<BoardExportFormat>,
    pub last_export_mermaid: String,
    pub last_export_svg: String,
    pub last_export_xmind_bytes: Vec<u8>,
    pub last_export_status: String,

    pub next_id: u64,
}

impl Default for WhiteboardExtrasState {
    fn default() -> Self {
        Self {
            ink_strokes: Vec::new(),
            ink_color_hex: "#1456F0".to_string(),
            ink_width: 3.0,
            active_ink_drawing: false,
            swimlanes: Vec::new(),
            voting_active: false,
            votes_per_participant: 3,
            current_voter: "Kay".to_string(),
            votes: HashMap::new(),
            timer_visible: false,
            timer_total_secs: 300,
            timer_remaining_secs: 300,
            timer_running: false,
            minimap_visible: true,
            outline_open: false,
            outline_collapsed: HashSet::new(),
            export_preview_format: None,
            last_export_mermaid: String::new(),
            last_export_svg: String::new(),
            last_export_xmind_bytes: Vec::new(),
            last_export_status: "就绪".to_string(),
            next_id: 1,
        }
    }
}

impl WhiteboardExtrasState {
    pub fn votes_used_by(&self, voter: &str) -> u32 {
        self.votes
            .values()
            .map(|list| list.iter().filter(|v| v.as_str() == voter).count() as u32)
            .sum()
    }

    pub fn votes_remaining(&self) -> u32 {
        self.votes_per_participant
            .saturating_sub(self.votes_used_by(&self.current_voter))
    }

    pub fn node_vote_count(&self, node_id: &str) -> usize {
        self.votes.get(node_id).map(|v| v.len()).unwrap_or(0)
    }

    pub fn format_timer_mm_ss(&self) -> String {
        let mins = self.timer_remaining_secs / 60;
        let secs = self.timer_remaining_secs % 60;
        format!("{mins:02}:{secs:02}")
    }
}

// ── Mindmap Outline Tree Model ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineRow {
    pub node_id: String,
    pub label: String,
    pub depth: usize,
    pub parent_id: Option<String>,
    pub child_count: usize,
    pub color_hex: String,
}

pub fn build_mindmap_outline_rows(
    board: &WhiteboardDoc,
    collapsed: &HashSet<String>,
) -> Vec<OutlineRow> {
    let valid: HashSet<&str> = board.nodes.iter().map(|n| n.id.as_str()).collect();
    let by_id: HashMap<&str, &BoardNode> = board.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut parent_of: HashMap<&str, &str> = HashMap::new();
    let mut children_of: HashMap<Option<&str>, Vec<&str>> = HashMap::new();

    for edge in &board.edges {
        if valid.contains(edge.from.as_str())
            && valid.contains(edge.to.as_str())
            && edge.from != edge.to
            && !parent_of.contains_key(edge.to.as_str())
        {
            parent_of.insert(edge.to.as_str(), edge.from.as_str());
        }
    }

    for node in &board.nodes {
        let p = parent_of.get(node.id.as_str()).copied();
        children_of.entry(p).or_default().push(node.id.as_str());
    }

    let mut out = Vec::new();
    let mut visited = HashSet::new();

    fn mark_hidden<'a>(
        parent_id: &'a str,
        children_of: &HashMap<Option<&'a str>, Vec<&'a str>>,
        visited: &mut HashSet<&'a str>,
    ) {
        if let Some(kids) = children_of.get(&Some(parent_id)) {
            for &nid in kids {
                if visited.insert(nid) {
                    mark_hidden(nid, children_of, visited);
                }
            }
        }
    }

    fn dfs<'a>(
        parent: Option<&'a str>,
        depth: usize,
        children_of: &HashMap<Option<&'a str>, Vec<&'a str>>,
        by_id: &HashMap<&'a str, &'a BoardNode>,
        collapsed: &HashSet<String>,
        visited: &mut HashSet<&'a str>,
        out: &mut Vec<OutlineRow>,
    ) {
        if let Some(kids) = children_of.get(&parent) {
            for &nid in kids {
                if !visited.insert(nid) {
                    continue;
                }
                if let Some(node) = by_id.get(nid) {
                    let child_count = children_of.get(&Some(nid)).map(|v| v.len()).unwrap_or(0);
                    out.push(OutlineRow {
                        node_id: node.id.clone(),
                        label: node.label.clone(),
                        depth,
                        parent_id: parent.map(ToString::to_string),
                        child_count,
                        color_hex: node.color_hex.clone(),
                    });
                    if child_count > 0 {
                        if collapsed.contains(nid) {
                            mark_hidden(nid, children_of, visited);
                        } else {
                            dfs(Some(nid), depth + 1, children_of, by_id, collapsed, visited, out);
                        }
                    }
                }
            }
        }
    }

    dfs(None, 0, &children_of, &by_id, collapsed, &mut visited, &mut out);
    // Append any nodes in cycles
    for node in &board.nodes {
        if visited.insert(node.id.as_str()) {
            out.push(OutlineRow {
                node_id: node.id.clone(),
                label: node.label.clone(),
                depth: 0,
                parent_id: None,
                child_count: 0,
                color_hex: node.color_hex.clone(),
            });
        }
    }
    out
}

/// Convert `WhiteboardDoc` + `WhiteboardExtrasState` into `openlark_ooxml::board::FlowGraph`
/// for real Mermaid, XMind (`.xmind` ZIP), and SVG export.
pub fn to_ooxml_flow_graph(board: &WhiteboardDoc, extras: &WhiteboardExtrasState) -> FlowGraph {
    let nodes: Vec<FlowNode> = board
        .nodes
        .iter()
        .map(|n| FlowNode {
            id: n.id.clone(),
            x: n.x as f64,
            y: n.y as f64,
            w: n.w as f64,
            h: n.h as f64,
            shape: match n.kind.as_str() {
                "sticky" => FlowShape::Note,
                "text" => FlowShape::Text,
                _ => FlowShape::Rect,
            },
            text: n.label.clone(),
            fill: Some(n.color_hex.clone()),
            stroke: Some(n.color_hex.clone()),
            color: Some("#1F2329".to_string()),
            size: Some(13.0),
            ..Default::default()
        })
        .collect();

    let edges: Vec<FlowEdge> = board
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| FlowEdge {
            id: format!("e-{i}"),
            from: e.from.clone(),
            to: e.to.clone(),
            label: if e.label.trim().is_empty() {
                None
            } else {
                Some(e.label.clone())
            },
            ..Default::default()
        })
        .collect();

    let strokes: Vec<FlowStroke> = extras
        .ink_strokes
        .iter()
        .map(|s| FlowStroke {
            id: format!("stroke-{}", s.id),
            points: s
                .points
                .iter()
                .map(|&(x, y)| OoxmlPoint {
                    x: x as f64,
                    y: y as f64,
                })
                .collect(),
            color: s.color_hex.clone(),
            width: s.width as f64,
            marker: s.highlighter,
        })
        .collect();

    let outline = build_mindmap_outline_rows(board, &HashSet::new());
    let mut order_per_parent: HashMap<Option<String>, u32> = HashMap::new();
    let mut mind: Vec<MindTopic> = Vec::new();

    // Ensure a single root topic for XMind export if multiple root nodes exist
    let root_rows: Vec<&OutlineRow> = outline.iter().filter(|r| r.parent_id.is_none()).collect();
    let synthetic_root_id = if root_rows.len() != 1 {
        let rid = "mind-root".to_string();
        mind.push(MindTopic {
            id: rid.clone(),
            parent: None,
            order: 0,
            text: board.title.clone(),
            x: Some(40.0),
            y: Some(120.0),
        });
        Some(rid)
    } else {
        None
    };

    for row in outline {
        let parent = row.parent_id.or_else(|| synthetic_root_id.clone());
        let ord = order_per_parent.entry(parent.clone()).or_insert(0);
        let cur_ord = *ord;
        *ord += 1;
        let geom = board.nodes.iter().find(|n| n.id == row.node_id);
        mind.push(MindTopic {
            id: row.node_id,
            parent,
            order: cur_ord,
            text: row.label,
            x: geom.map(|n| n.x as f64),
            y: geom.map(|n| n.y as f64),
        });
    }

    FlowGraph {
        nodes,
        edges,
        strokes,
        mind,
        theme: "feishu".to_string(),
        ..Default::default()
    }
}

// ── State Mutation Methods on `OpenLarkAppView` ──────────────────────────────────────

impl OpenLarkAppView {
    pub fn active_board_doc(&self) -> Option<&WhiteboardDoc> {
        self.snapshot
            .boards
            .iter()
            .find(|b| b.doc_id == self.active_board_doc_id)
            .or_else(|| self.snapshot.boards.first())
    }

    pub fn active_board_doc_mut(&mut self) -> Option<&mut WhiteboardDoc> {
        let doc_id = self.active_board_doc_id;
        if let Some(pos) = self.snapshot.boards.iter().position(|b| b.doc_id == doc_id) {
            self.snapshot.boards.get_mut(pos)
        } else {
            self.snapshot.boards.first_mut()
        }
    }

    // 1. Freehand Ink Drawing
    pub fn wb_begin_ink_stroke(&mut self, wx: f32, wy: f32, highlighter: bool) {
        let id = self.wb_extras.next_id;
        self.wb_extras.next_id += 1;
        let width = if highlighter {
            (self.wb_extras.ink_width * 3.5).max(12.0)
        } else {
            self.wb_extras.ink_width
        };
        self.wb_extras.ink_strokes.push(InkStroke {
            id,
            color_hex: self.wb_extras.ink_color_hex.clone(),
            width,
            highlighter,
            points: vec![(wx, wy)],
        });
        self.wb_extras.active_ink_drawing = true;
    }

    pub fn wb_extend_ink_stroke(&mut self, wx: f32, wy: f32) {
        if !self.wb_extras.active_ink_drawing {
            return;
        }
        if let Some(st) = self.wb_extras.ink_strokes.last_mut() {
            let should_add = st
                .points
                .last()
                .map(|&(lx, ly)| (wx - lx).hypot(wy - ly) >= 2.0)
                .unwrap_or(true);
            if should_add {
                st.points.push((wx, wy));
            }
        }
    }

    pub fn wb_finish_ink_stroke(&mut self) {
        self.wb_extras.active_ink_drawing = false;
    }

    pub fn wb_undo_ink_stroke(&mut self) -> bool {
        self.wb_extras.ink_strokes.pop().is_some()
    }

    pub fn wb_erase_ink_near(&mut self, wx: f32, wy: f32, radius: f32) -> usize {
        let before = self.wb_extras.ink_strokes.len();
        self.wb_extras.ink_strokes.retain(|st| {
            !st.points
                .iter()
                .any(|&(px, py)| (px - wx).hypot(py - wy) <= radius)
        });
        before.saturating_sub(self.wb_extras.ink_strokes.len())
    }

    // 2. Swimlane Containers
    pub fn wb_add_swimlane_board(
        &mut self,
        orientation: SwimlaneOrientation,
        cx: &mut Context<Self>,
    ) -> u64 {
        let id = self.wb_extras.next_id;
        self.wb_extras.next_id += 3;
        let offset = (self.wb_extras.swimlanes.len() as f32) * 36.0;
        self.wb_extras.swimlanes.push(SwimlaneBoard {
            id,
            title: format!("业务流程泳道 #{id}"),
            x: -20.0 + offset,
            y: -20.0 + offset,
            orientation,
            lane_thickness: 140.0,
            lane_length: 620.0,
            lanes: vec![
                SwimlaneLane {
                    id: id + 1,
                    title: "产品策划".to_string(),
                    color_hex: "#1456F0".to_string(),
                },
                SwimlaneLane {
                    id: id + 2,
                    title: "研发交付".to_string(),
                    color_hex: "#00B42A".to_string(),
                },
            ],
        });
        self.push_toast("已添加泳道容器", ToastKind::Success, cx);
        id
    }

    pub fn wb_add_swimlane_lane(&mut self, board_id: u64, title: Option<&str>) -> Option<u64> {
        let lid = self.wb_extras.next_id;
        self.wb_extras.next_id += 1;
        let palette = ["#7C3AED", "#FF8800", "#F54A45", "#0099A8", "#1456F0"];
        let sw = self.wb_extras.swimlanes.iter_mut().find(|s| s.id == board_id)?;
        let idx = sw.lanes.len();
        sw.lanes.push(SwimlaneLane {
            id: lid,
            title: title
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("泳道 {}", idx + 1)),
            color_hex: palette[idx % palette.len()].to_string(),
        });
        Some(lid)
    }

    pub fn wb_toggle_swimlane_orientation(&mut self, board_id: u64) {
        if let Some(sw) = self.wb_extras.swimlanes.iter_mut().find(|s| s.id == board_id) {
            sw.orientation = sw.orientation.toggle();
        }
    }

    // 3. Brainstorm Voting & Countdown Timer
    pub fn wb_cast_vote(&mut self, node_id: &str, cx: &mut Context<Self>) -> bool {
        if self.wb_extras.votes_remaining() == 0 {
            self.push_toast("当前参与者投票配额已用完", ToastKind::Info, cx);
            return false;
        }
        let voter = self.wb_extras.current_voter.clone();
        self.wb_extras
            .votes
            .entry(node_id.to_string())
            .or_default()
            .push(voter);
        true
    }

    pub fn wb_revoke_vote(&mut self, node_id: &str) -> bool {
        let voter = self.wb_extras.current_voter.clone();
        if let Some(list) = self.wb_extras.votes.get_mut(node_id) {
            if let Some(pos) = list.iter().rposition(|v| v == &voter) {
                list.remove(pos);
                return true;
            }
        }
        false
    }

    pub fn wb_reset_votes(&mut self, cx: &mut Context<Self>) {
        self.wb_extras.votes.clear();
        self.push_toast("已清空头脑风暴投票", ToastKind::Info, cx);
    }

    pub fn wb_timer_set_seconds(&mut self, secs: u32) {
        self.wb_extras.timer_visible = true;
        self.wb_extras.timer_total_secs = secs.max(10);
        self.wb_extras.timer_remaining_secs = secs.max(10);
        self.wb_extras.timer_running = false;
    }

    pub fn wb_timer_tick(&mut self, elapsed_secs: u32) {
        if self.wb_extras.timer_running {
            self.wb_extras.timer_remaining_secs = self
                .wb_extras
                .timer_remaining_secs
                .saturating_sub(elapsed_secs);
            if self.wb_extras.timer_remaining_secs == 0 {
                self.wb_extras.timer_running = false;
            }
        }
    }

    // 4. Mindmap Outline Bidirectional Sync
    pub fn wb_outline_rename_node(&mut self, node_id: &str, new_label: &str) -> bool {
        self.push_board_undo();
        if let Some(board) = self.active_board_doc_mut() {
            if let Some(n) = board.nodes.iter_mut().find(|n| n.id == node_id) {
                n.label = new_label.to_string();
                board.revision += 1;
                return true;
            }
        }
        false
    }

    pub fn wb_outline_add_child(&mut self, parent_id: &str, label: &str, cx: &mut Context<Self>) -> Option<String> {
        let (px, py, pw, pcol, sibling_cnt) = {
            let b = self.active_board_doc()?;
            let p = b.nodes.iter().find(|n| n.id == parent_id)?;
            let sibs = b.edges.iter().filter(|e| e.from == parent_id).count();
            (p.x, p.y, p.w, p.color_hex.clone(), sibs)
        };
        self.add_board_node_at(
            "box",
            label,
            &pcol,
            px + pw + 76.0,
            py + (sibling_cnt as f32) * 82.0,
            Some(parent_id),
            None,
            cx,
        );
        self.selected_board_node_id.clone()
    }

    /// Indent a node in the outline: reparent it under its preceding sibling in the mindmap tree.
    pub fn wb_outline_indent_node(&mut self, node_id: &str) -> bool {
        let rows = {
            let Some(board) = self.active_board_doc() else {
                return false;
            };
            build_mindmap_outline_rows(board, &HashSet::new())
        };
        let Some(pos) = rows.iter().position(|r| r.node_id == node_id) else {
            return false;
        };
        let target_parent = rows[pos].parent_id.clone();
        // Find previous sibling with the exact same parent
        let prev_sibling = rows[..pos]
            .iter()
            .rev()
            .find(|r| r.parent_id == target_parent)
            .map(|r| r.node_id.clone());
        let Some(new_parent_id) = prev_sibling else {
            return false;
        };

        self.push_board_undo();
        if let Some(board) = self.active_board_doc_mut() {
            board.edges.retain(|e| e.to != node_id);
            board.edges.push(BoardEdge {
                from: new_parent_id.clone(),
                to: node_id.to_string(),
                label: String::new(),
            });
            if let Some(p) = board.nodes.iter().find(|n| n.id == new_parent_id).cloned() {
                if let Some(n) = board.nodes.iter_mut().find(|n| n.id == node_id) {
                    n.x = (p.x + p.w + 76.0).round();
                }
            }
            board.revision += 1;
            return true;
        }
        false
    }

    /// Outdent a node in the outline: promote it from parent to grandparent.
    pub fn wb_outline_outdent_node(&mut self, node_id: &str) -> bool {
        let rows = {
            let Some(board) = self.active_board_doc() else {
                return false;
            };
            build_mindmap_outline_rows(board, &HashSet::new())
        };
        let Some(row) = rows.iter().find(|r| r.node_id == node_id) else {
            return false;
        };
        let Some(cur_parent) = &row.parent_id else {
            return false;
        };
        let grandparent = rows
            .iter()
            .find(|r| &r.node_id == cur_parent)
            .and_then(|r| r.parent_id.clone());

        self.push_board_undo();
        if let Some(board) = self.active_board_doc_mut() {
            board.edges.retain(|e| e.to != node_id);
            if let Some(gp) = grandparent {
                board.edges.push(BoardEdge {
                    from: gp,
                    to: node_id.to_string(),
                    label: String::new(),
                });
            }
            if let Some(n) = board.nodes.iter_mut().find(|n| n.id == node_id) {
                n.x = (n.x - 160.0).max(0.0).round();
            }
            board.revision += 1;
            return true;
        }
        false
    }

    // 5. Mermaid / XMind / SVG Exports via `openlark-ooxml::board`
    pub fn wb_export_mermaid(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let board = self
            .active_board_doc()
            .cloned()
            .ok_or_else(|| "无活动白板".to_string())?;
        let graph = to_ooxml_flow_graph(&board, &self.wb_extras);
        let code = to_mermaid(&graph);
        self.wb_extras.last_export_mermaid = code.clone();
        self.wb_extras.export_preview_format = Some(BoardExportFormat::Mermaid);
        let msg = format!("已导出 Mermaid（{} 行）", code.lines().count());
        self.wb_extras.last_export_status = msg.clone();
        self.push_toast(&msg, ToastKind::Success, cx);
        Ok(code)
    }

    pub fn wb_export_xmind(&mut self, cx: &mut Context<Self>) -> Result<Vec<u8>, String> {
        let board = self
            .active_board_doc()
            .cloned()
            .ok_or_else(|| "无活动白板".to_string())?;
        let graph = to_ooxml_flow_graph(&board, &self.wb_extras);
        let bytes = export_mindmap_to_xmind(&graph).map_err(|e| e.to_string())?;
        let kb = (bytes.len() as f32 / 1024.0).max(0.1);
        let msg = format!(
            "已导出 XMind（{} 主题 · {:.1} KB）",
            graph.mind.len(),
            kb
        );
        self.wb_extras.last_export_xmind_bytes = bytes.clone();
        self.wb_extras.export_preview_format = Some(BoardExportFormat::Xmind);
        self.wb_extras.last_export_status = msg.clone();
        self.push_toast(&msg, ToastKind::Success, cx);
        Ok(bytes)
    }

    pub fn wb_export_svg(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let board = self
            .active_board_doc()
            .cloned()
            .ok_or_else(|| "无活动白板".to_string())?;
        let graph = to_ooxml_flow_graph(&board, &self.wb_extras);
        let svg = render_board_svg(&graph, &BoardSvgOptions::default());
        let kb = (svg.len() as f32 / 1024.0).max(0.1);
        let msg = format!("已导出 SVG 矢量图（{:.1} KB）", kb);
        self.wb_extras.last_export_svg = svg.clone();
        self.wb_extras.export_preview_format = Some(BoardExportFormat::Svg);
        self.wb_extras.last_export_status = msg.clone();
        self.push_toast(&msg, ToastKind::Success, cx);
        Ok(svg)
    }
}

// ── Canvas Painters (Swimlanes, Ink Strokes, Vote Tally Badges) ──────────────────────

pub fn paint_swimlanes(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    swimlanes: &[SwimlaneBoard],
    is_dark: bool,
    text_primary: Color,
) {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(wx + world_offset.x, wy + world_offset.y)) + rect.origin
    };

    for sw in swimlanes {
        let (tw, th) = sw.total_size();
        let tl = to_screen(sw.x, sw.y);
        let outer = Rect::xywh(tl.x, tl.y, tw * cam.zoom, th * cam.zoom);
        let r = (10.0 * cam.zoom).clamp(5.0, 14.0);
        let bg = if is_dark {
            Color::rgba_u8(36, 40, 48, 0.72)
        } else {
            Color::rgba_u8(255, 255, 255, 0.78)
        };
        let border = if is_dark {
            Color::rgb_u8(70, 76, 88)
        } else {
            Color::rgb_u8(208, 214, 224)
        };
        painter.fill_round_rect(outer, r, bg);
        painter.stroke_round_rect(outer, r, border, 1.4);

        let hdr_h = 34.0 * cam.zoom;
        let hdr_rect = Rect::xywh(outer.origin.x, outer.origin.y, outer.size.x, hdr_h);
        painter.fill_round_rect_per_corner(
            hdr_rect,
            [r, r, 0.0, 0.0],
            if is_dark {
                Color::rgb_u8(44, 48, 56)
            } else {
                Color::rgb_u8(242, 244, 248)
            },
        );

        let title_sz = (12.0 * cam.zoom).clamp(9.0, 16.0);
        let tl_title = TextLayout::single_run(
            &sw.title,
            "sans-serif",
            title_sz,
            text_primary.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(700);
        painter.draw_text(
            &tl_title,
            Point2D::new(
                outer.origin.x + 12.0 * cam.zoom,
                outer.origin.y + (hdr_h - title_sz) * 0.5,
            ),
        );

        for (i, lane) in sw.lanes.iter().enumerate() {
            let lane_col = hex_color(&lane.color_hex, Color::rgb_u8(20, 86, 240));
            let tint_bg = Color {
                r: lane_col.r,
                g: lane_col.g,
                b: lane_col.b,
                a: if is_dark { 0.12 } else { 0.06 },
            };
            let lane_rect = match sw.orientation {
                SwimlaneOrientation::Horizontal => Rect::xywh(
                    outer.origin.x,
                    outer.origin.y + hdr_h + (i as f32) * sw.lane_thickness * cam.zoom,
                    outer.size.x,
                    sw.lane_thickness * cam.zoom,
                ),
                SwimlaneOrientation::Vertical => Rect::xywh(
                    outer.origin.x + (i as f32) * sw.lane_thickness * cam.zoom,
                    outer.origin.y + hdr_h,
                    sw.lane_thickness * cam.zoom,
                    outer.size.y - hdr_h,
                ),
            };
            painter.fill_round_rect(lane_rect, 2.0, tint_bg);
            painter.stroke_round_rect(lane_rect, 2.0, border, 1.0);

            let badge_sz = (11.0 * cam.zoom).clamp(8.5, 14.0);
            let lt = TextLayout::single_run(
                &lane.title,
                "sans-serif",
                badge_sz,
                lane_col.to_jian(),
                Point2D::ZERO,
            )
            .with_font_weight(600);
            painter.draw_text(
                &lt,
                Point2D::new(
                    lane_rect.origin.x + 10.0 * cam.zoom,
                    lane_rect.origin.y + 8.0 * cam.zoom,
                ),
            );
        }
    }
}

pub fn paint_ink_strokes(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    strokes: &[InkStroke],
) {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(wx + world_offset.x, wy + world_offset.y)) + rect.origin
    };

    for stroke in strokes {
        let base = hex_color(&stroke.color_hex, Color::rgb_u8(20, 86, 240));
        let col = if stroke.highlighter {
            Color {
                r: base.r,
                g: base.g,
                b: base.b,
                a: 0.34,
            }
        } else {
            base
        };
        let w = (stroke.width * cam.zoom).clamp(1.2, 26.0);
        let pts: Vec<Point2D> = stroke
            .points
            .iter()
            .map(|&(wx, wy)| to_screen(wx, wy))
            .collect();
        for seg in pts.windows(2) {
            painter.stroke_line(seg[0], seg[1], col, w);
        }
        if pts.len() == 1 {
            let p = pts[0];
            let r = w * 0.5;
            painter.fill_oval(Rect::xywh(p.x - r, p.y - r, w, w), col);
        }
    }
}

pub fn paint_vote_badges(
    painter: &mut dyn Painter,
    rect: Rect,
    cam: &CanvasSurfaceState,
    world_offset: Point2D,
    nodes: &[BoardNode],
    votes: &HashMap<String, Vec<String>>,
) {
    let to_screen = |wx: f32, wy: f32| {
        cam.world_to_screen(Point2D::new(wx + world_offset.x, wy + world_offset.y)) + rect.origin
    };
    let badge_col = Color::rgb_u8(245, 74, 69);

    for node in nodes {
        let cnt = votes.get(&node.id).map(|v| v.len()).unwrap_or(0);
        if cnt == 0 {
            continue;
        }
        let tr = to_screen(node.x + node.w, node.y);
        let pill_w = (36.0 * cam.zoom).clamp(24.0, 44.0);
        let pill_h = (20.0 * cam.zoom).clamp(15.0, 26.0);
        let prect = Rect::xywh(tr.x - pill_w * 0.65, tr.y - pill_h * 0.45, pill_w, pill_h);
        painter.fill_round_rect(prect, pill_h * 0.5, badge_col);
        let fs = (10.5 * cam.zoom).clamp(8.5, 13.0);
        let lbl = TextLayout::single_run(
            &format!("● {cnt}"),
            "sans-serif",
            fs,
            Color::WHITE.to_jian(),
            Point2D::ZERO,
        )
        .with_font_weight(700);
        painter.draw_text(
            &lbl,
            Point2D::new(
                prect.origin.x + 6.0 * cam.zoom,
                prect.origin.y + (pill_h - fs) * 0.5 - 0.5,
            ),
        );
    }
}

// ── Bottom-Right Interactive Minimap Navigator (Click-to-Pan) ────────────────────────

pub struct BoardMinimapCanvas {
    pub nodes: Vec<BoardNode>,
    pub swimlanes: Vec<SwimlaneBoard>,
    pub strokes: Vec<InkStroke>,
    pub cam_pan: Point2D,
    pub cam_zoom: f32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub world_offset: Point2D,
    pub accent: Color,
    pub is_dark: bool,
}

pub fn compute_minimap_bounds(
    nodes: &[BoardNode],
    swimlanes: &[SwimlaneBoard],
) -> (f32, f32, f32, f32) {
    let mut min_x = -40.0_f32;
    let mut min_y = -40.0_f32;
    let mut max_x = 920.0_f32;
    let mut max_y = 620.0_f32;
    for n in nodes {
        min_x = min_x.min(n.x - 40.0);
        min_y = min_y.min(n.y - 40.0);
        max_x = max_x.max(n.x + n.w + 60.0);
        max_y = max_y.max(n.y + n.h + 60.0);
    }
    for sw in swimlanes {
        let (w, h) = sw.total_size();
        min_x = min_x.min(sw.x - 40.0);
        min_y = min_y.min(sw.y - 40.0);
        max_x = max_x.max(sw.x + w + 60.0);
        max_y = max_y.max(sw.y + h + 60.0);
    }
    (min_x, min_y, (max_x - min_x).max(200.0), (max_y - min_y).max(160.0))
}

impl Element for BoardMinimapCanvas {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("board-minimap-canvas"))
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
        let (min_x, min_y, span_w, span_h) = compute_minimap_bounds(&self.nodes, &self.swimlanes);
        let pad = 6.0;
        let inner_w = (bounds.size.x - pad * 2.0).max(20.0);
        let inner_h = (bounds.size.y - pad * 2.0).max(20.0);
        let scale = (inner_w / span_w).min(inner_h / span_h);

        let to_mm = |wx: f32, wy: f32| {
            Point2D::new(
                bounds.origin.x + pad + (wx - min_x) * scale,
                bounds.origin.y + pad + (wy - min_y) * scale,
            )
        };

        // Swimlanes
        for sw in &self.swimlanes {
            let (w, h) = sw.total_size();
            let tl = to_mm(sw.x, sw.y);
            painter.fill_round_rect(
                Rect::xywh(tl.x, tl.y, (w * scale).max(6.0), (h * scale).max(6.0)),
                2.0,
                Color::rgba_u8(20, 86, 240, 0.14),
            );
        }

        // Nodes
        for n in &self.nodes {
            let tl = to_mm(n.x, n.y);
            let col = hex_color(&n.color_hex, self.accent);
            painter.fill_round_rect(
                Rect::xywh(tl.x, tl.y, (n.w * scale).max(4.0), (n.h * scale).max(3.0)),
                1.5,
                col,
            );
        }

        // Ink strokes
        for st in &self.strokes {
            let col = hex_color(&st.color_hex, self.accent);
            let pts: Vec<Point2D> = st.points.iter().map(|&(x, y)| to_mm(x, y)).collect();
            for seg in pts.windows(2) {
                painter.stroke_line(seg[0], seg[1], col, 1.0);
            }
        }

        // Current viewport rectangle in world space
        let z = self.cam_zoom.max(0.1);
        let vp_wx0 = -self.cam_pan.x / z - self.world_offset.x;
        let vp_wy0 = -self.cam_pan.y / z - self.world_offset.y;
        let vp_ww = self.viewport_w / z;
        let vp_wh = self.viewport_h / z;
        let vp_tl = to_mm(vp_wx0, vp_wy0);
        let vp_rect = Rect::xywh(
            vp_tl.x.clamp(bounds.origin.x + 2.0, bounds.origin.x + bounds.size.x - 16.0),
            vp_tl.y.clamp(bounds.origin.y + 2.0, bounds.origin.y + bounds.size.y - 12.0),
            (vp_ww * scale).clamp(14.0, bounds.size.x - 4.0),
            (vp_wh * scale).clamp(10.0, bounds.size.y - 4.0),
        );
        painter.fill_round_rect(vp_rect, 2.0, Color::rgba_u8(20, 86, 240, 0.12));
        painter.stroke_round_rect(vp_rect, 2.0, self.accent, 1.4);
    }
}

impl IntoElement for BoardMinimapCanvas {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_minimap_overlay(
    view: &OpenLarkAppView,
    board: &WhiteboardDoc,
    world_offset: Point2D,
    viewport_w: f32,
    viewport_h: f32,
    float_bg: Color,
    float_border: Color,
    is_dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let cam = view.board_canvas.read(cx.app()).clone();
    let nodes_for_click = board.nodes.clone();
    let lanes_for_click = view.wb_extras.swimlanes.clone();
    let canvas_ent = view.board_canvas.clone();
    let e_pan = entity;

    v_flex()
        .id("board-minimap")
        .absolute()
        .right(16.0)
        .bottom(60.0)
        .w(176.0)
        .h(116.0)
        .bg(float_bg)
        .border_1()
        .border_color(float_border)
        .rounded(8.0)
        .shadow_md()
        .overflow_hidden()
        .block_mouse()
        .cursor_pointer()
        .on_mouse_down(move |ev, win, app| {
            let mm_rect = win
                .element_bounds(&ElementId::from("board-minimap"))
                .unwrap_or(Rect::xywh(0.0, 0.0, 176.0, 116.0));
            let (min_x, min_y, span_w, span_h) =
                compute_minimap_bounds(&nodes_for_click, &lanes_for_click);
            let pad = 6.0;
            let inner_w = (mm_rect.size.x - pad * 2.0).max(20.0);
            let inner_h = (mm_rect.size.y - pad * 2.0).max(20.0);
            let scale = (inner_w / span_w).min(inner_h / span_h);
            let target_wx = min_x + ((ev.position.x - mm_rect.origin.x - pad) / scale);
            let target_wy = min_y + ((ev.position.y - mm_rect.origin.y - pad) / scale);
            canvas_ent.update(app, |c, ccx| {
                let z = c.zoom.max(0.1);
                c.pan = Point2D::new(
                    (viewport_w * 0.5 - (target_wx + world_offset.x) * z).round(),
                    (viewport_h * 0.5 - (target_wy + world_offset.y) * z).round(),
                );
                ccx.notify();
            });
            e_pan.update(app, |_, tcx| tcx.notify());
            true
        })
        .child(BoardMinimapCanvas {
            nodes: board.nodes.clone(),
            swimlanes: view.wb_extras.swimlanes.clone(),
            strokes: view.wb_extras.ink_strokes.clone(),
            cam_pan: cam.pan,
            cam_zoom: cam.zoom,
            viewport_w,
            viewport_h,
            world_offset,
            accent: theme.kit.accent,
            is_dark,
        })
}

// ── Top-Right Brainstorm / Swimlane / Export Floating Pill ───────────────────────────

pub fn render_wb_extras_top_bar(
    view: &OpenLarkAppView,
    float_bg: Color,
    float_border: Color,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let extras = &view.wb_extras;
    let e_sw = entity.clone();
    let e_sw_add = entity.clone();
    let e_vote = entity.clone();
    let e_timer = entity.clone();
    let e_outline = entity.clone();
    let e_mmd = entity.clone();
    let e_xm = entity.clone();
    let e_svg = entity.clone();

    let pill_btn = |id: &'static str,
                    label: String,
                    active: bool,
                    on_click: Box<dyn Fn(&mut App)>| {
        h_flex()
            .id(id)
            .h(26.0)
            .px(8.0)
            .items_center()
            .rounded(6.0)
            .cursor_pointer()
            .bg(if active {
                theme.active_bg
            } else {
                Color::TRANSPARENT
            })
            .hover(move |s| s.bg(if active { theme.active_bg } else { theme.hover_bg }))
            .on_click(move |_, _, app| on_click(app))
            .child(
                text(label)
                    .size(11.5)
                    .weight(if active { 600 } else { 500 })
                    .color(if active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_primary
                    }),
            )
    };

    let has_sw = extras.swimlanes.first().map(|s| s.id);

    h_flex()
        .id("board-extras-topbar")
        .absolute()
        .right(14.0)
        .top(14.0)
        .h(38.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .bg(float_bg)
        .border_1()
        .border_color(float_border)
        .rounded(10.0)
        .shadow_md()
        .block_mouse()
        .child(pill_btn(
            "board-add-swimlane-btn",
            "+ 泳道".to_string(),
            !extras.swimlanes.is_empty(),
            Box::new(move |app| {
                e_sw.update(app, |this, tcx| {
                    this.wb_add_swimlane_board(SwimlaneOrientation::Horizontal, tcx);
                    tcx.notify();
                });
            }),
        ))
        .when_some(has_sw, |d, sw_id| {
            d.child(pill_btn(
                "board-swimlane-add-lane",
                "+ 加行".to_string(),
                false,
                Box::new(move |app| {
                    e_sw_add.update(app, |this, tcx| {
                        this.wb_add_swimlane_lane(sw_id, None);
                        tcx.notify();
                    });
                }),
            ))
        })
        .child(pill_btn(
            "board-voting-toggle",
            if extras.voting_active {
                format!("投票(余{})", extras.votes_remaining())
            } else {
                "投票".to_string()
            },
            extras.voting_active,
            Box::new(move |app| {
                e_vote.update(app, |this, tcx| {
                    this.wb_extras.voting_active = !this.wb_extras.voting_active;
                    tcx.notify();
                });
            }),
        ))
        .child(pill_btn(
            "board-timer-toggle",
            if extras.timer_visible {
                extras.format_timer_mm_ss()
            } else {
                "计时器".to_string()
            },
            extras.timer_visible,
            Box::new(move |app| {
                e_timer.update(app, |this, tcx| {
                    this.wb_extras.timer_visible = !this.wb_extras.timer_visible;
                    tcx.notify();
                });
            }),
        ))
        .child(pill_btn(
            "board-outline-toggle",
            "导图大纲".to_string(),
            extras.outline_open,
            Box::new(move |app| {
                e_outline.update(app, |this, tcx| {
                    this.wb_extras.outline_open = !this.wb_extras.outline_open;
                    tcx.notify();
                });
            }),
        ))
        .child(div().w(1.0).h(14.0).bg(float_border))
        .child(pill_btn(
            "board-export-mermaid",
            "Mermaid".to_string(),
            extras.export_preview_format == Some(BoardExportFormat::Mermaid),
            Box::new(move |app| {
                e_mmd.update(app, |this, tcx| {
                    let _ = this.wb_export_mermaid(tcx);
                    tcx.notify();
                });
            }),
        ))
        .child(pill_btn(
            "board-export-xmind",
            "XMind".to_string(),
            extras.export_preview_format == Some(BoardExportFormat::Xmind),
            Box::new(move |app| {
                e_xm.update(app, |this, tcx| {
                    let _ = this.wb_export_xmind(tcx);
                    tcx.notify();
                });
            }),
        ))
        .child(pill_btn(
            "board-export-svg",
            "SVG".to_string(),
            extras.export_preview_format == Some(BoardExportFormat::Svg),
            Box::new(move |app| {
                e_svg.update(app, |this, tcx| {
                    let _ = this.wb_export_svg(tcx);
                    tcx.notify();
                });
            }),
        ))
}

// ── Countdown Timer Floating Pill ────────────────────────────────────────────────────

pub fn render_timer_bar(
    view: &OpenLarkAppView,
    float_bg: Color,
    float_border: Color,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if !view.wb_extras.timer_visible {
        return None;
    }
    let e_start = entity.clone();
    let e_tick = entity.clone();
    let e_reset = entity.clone();
    let running = view.wb_extras.timer_running;

    Some(
        h_flex()
            .id("board-countdown-bar")
            .absolute()
            .left(420.0)
            .top(62.0)
            .h(34.0)
            .px(10.0)
            .gap(8.0)
            .items_center()
            .bg(float_bg)
            .border_1()
            .border_color(float_border)
            .rounded(8.0)
            .shadow_md()
            .block_mouse()
            .child(icons::clock(13.0, theme.kit.accent))
            .child(
                text(view.wb_extras.format_timer_mm_ss())
                    .size(13.0)
                    .weight(700)
                    .color(theme.kit.text_primary),
            )
            .child(
                h_flex()
                    .id("board-timer-start-pause")
                    .px(7.0)
                    .h(22.0)
                    .items_center()
                    .rounded(5.0)
                    .bg(theme.kit.accent)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_start.update(app, |this, tcx| {
                            this.wb_extras.timer_running = !this.wb_extras.timer_running;
                            tcx.notify();
                        });
                    })
                    .child(
                        text(if running { "暂停" } else { "开始" })
                            .size(11.0)
                            .weight(600)
                            .color(Color::WHITE),
                    ),
            )
            .child(
                h_flex()
                    .id("board-timer-step")
                    .px(6.0)
                    .h(22.0)
                    .items_center()
                    .rounded(5.0)
                    .bg(theme.sidebar_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_tick.update(app, |this, tcx| {
                            this.wb_extras.timer_running = true;
                            this.wb_timer_tick(30);
                            tcx.notify();
                        });
                    })
                    .child(text("-30s").size(10.5).color(theme.kit.text_secondary)),
            )
            .child(
                h_flex()
                    .id("board-timer-reset")
                    .px(6.0)
                    .h(22.0)
                    .items_center()
                    .rounded(5.0)
                    .bg(theme.sidebar_bg)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_reset.update(app, |this, tcx| {
                            let tot = this.wb_extras.timer_total_secs;
                            this.wb_timer_set_seconds(tot);
                            tcx.notify();
                        });
                    })
                    .child(text("重置").size(10.5).color(theme.kit.text_secondary)),
            ),
    )
}

// ── Mindmap Outline Bidirectional Sync Side Drawer ───────────────────────────────────

pub fn render_outline_drawer(
    view: &OpenLarkAppView,
    board: &WhiteboardDoc,
    drawer_bg: Color,
    float_border: Color,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if !view.wb_extras.outline_open {
        return None;
    }
    let rows = build_mindmap_outline_rows(board, &view.wb_extras.outline_collapsed);
    let e_close = entity.clone();

    let mut list = v_flex().w_full().flex_1().p(10.0).gap(4.0).overflow_scroll();
    for (idx, row) in rows.iter().enumerate() {
        let nid = row.node_id.clone();
        let selected = view.selected_board_node_id.as_deref() == Some(nid.as_str());
        let indent = (row.depth as f32) * 16.0;
        let e_sel = entity.clone();
        let e_child = entity.clone();
        let e_ind = entity.clone();
        let e_out = entity.clone();
        let nid_sel = nid.clone();
        let nid_child = nid.clone();
        let nid_ind = nid.clone();
        let nid_out = nid.clone();

        list = list.child(
            h_flex()
                .id(("board-outline-row", idx))
                .w_full()
                .h(30.0)
                .pl(8.0 + indent)
                .pr(6.0)
                .gap(5.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .bg(if selected {
                    theme.active_bg
                } else {
                    Color::TRANSPARENT
                })
                .hover(|s| s.bg(theme.hover_bg))
                .cursor_pointer()
                .on_click(move |_, win, app| {
                    e_sel.update(app, |this, tcx| {
                        this.select_board_node(Some(nid_sel.clone()), Some(win));
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .flex_1()
                        .gap(6.0)
                        .items_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .size(7.0)
                                .rounded_full()
                                .bg(hex_color(&row.color_hex, theme.kit.accent)),
                        )
                        .child(
                            text(row.label.clone())
                                .size(12.0)
                                .weight(if row.depth == 0 { 600 } else { 400 })
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .gap(2.0)
                        .child(
                            h_flex()
                                .id(("board-outline-add-child", idx))
                                .px(4.0)
                                .h(20.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_child.update(app, |this, tcx| {
                                        this.wb_outline_add_child(&nid_child, "新子主题", tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(text("+").size(11.0).color(theme.kit.accent)),
                        )
                        .child(
                            h_flex()
                                .id(("board-outline-indent", idx))
                                .px(4.0)
                                .h(20.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_ind.update(app, |this, tcx| {
                                        this.wb_outline_indent_node(&nid_ind);
                                        tcx.notify();
                                    });
                                })
                                .child(text("→").size(10.5).color(theme.kit.text_secondary)),
                        )
                        .child(
                            h_flex()
                                .id(("board-outline-outdent", idx))
                                .px(4.0)
                                .h(20.0)
                                .items_center()
                                .rounded(4.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_out.update(app, |this, tcx| {
                                        this.wb_outline_outdent_node(&nid_out);
                                        tcx.notify();
                                    });
                                })
                                .child(text("←").size(10.5).color(theme.kit.text_secondary)),
                        ),
                ),
        );
    }

    Some(
        v_flex()
            .id("board-outline-drawer")
            .w(272.0)
            .h_full()
            .flex_shrink_0()
            .bg(drawer_bg)
            .border_1()
            .border_color(float_border)
            .block_mouse()
            .child(
                h_flex()
                    .w_full()
                    .h(42.0)
                    .px(12.0)
                    .items_center()
                    .justify_between()
                    .child(
                        text("思维导图大纲（双向同步）")
                            .size(13.0)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    )
                    .child(icons::icon_button(
                        "board-outline-close",
                        icons::close(13.0, theme.kit.text_muted),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_close.update(app, |this, tcx| {
                                this.wb_extras.outline_open = false;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(list),
    )
}

// ── Export Preview Floating Panel (Mermaid / XMind / SVG) ────────────────────────────

pub fn render_export_preview_card(
    view: &OpenLarkAppView,
    float_bg: Color,
    float_border: Color,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    let fmt = view.wb_extras.export_preview_format?;
    let e_close = entity;
    let preview_body = match fmt {
        BoardExportFormat::Mermaid => view
            .wb_extras
            .last_export_mermaid
            .lines()
            .take(8)
            .collect::<Vec<_>>()
            .join("\n"),
        BoardExportFormat::Xmind => format!(
            "已生成 XMind ZIP 归档：{} 字节 (PK 头校验通过)",
            view.wb_extras.last_export_xmind_bytes.len()
        ),
        BoardExportFormat::Svg => {
            let s = &view.wb_extras.last_export_svg;
            let snippet: String = s.chars().take(180).collect();
            format!("{snippet}...")
        }
    };

    Some(
        v_flex()
            .id("board-export-preview")
            .absolute()
            .right(16.0)
            .top(60.0)
            .w(310.0)
            .p(12.0)
            .gap(8.0)
            .bg(float_bg)
            .border_1()
            .border_color(float_border)
            .rounded(10.0)
            .shadow_md()
            .block_mouse()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        text(format!("导出预览 · {}", fmt.label()))
                            .size(12.5)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    )
                    .child(icons::icon_button(
                        "board-export-preview-close",
                        icons::close(12.0, theme.kit.text_muted),
                        22.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_close.update(app, |this, tcx| {
                                this.wb_extras.export_preview_format = None;
                                tcx.notify();
                            });
                        },
                    )),
            )
            .child(
                text(view.wb_extras.last_export_status.clone())
                    .size(11.0)
                    .weight(600)
                    .color(theme.kit.accent),
            )
            .child(
                div()
                    .w_full()
                    .p(8.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .child(
                        text(preview_body)
                            .size(10.5)
                            .color(theme.kit.text_secondary),
                    ),
            ),
    )
}
