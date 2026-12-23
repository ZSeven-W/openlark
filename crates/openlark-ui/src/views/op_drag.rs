//! Shared pointer gestures for standalone and embedded OpenPencil canvases.
use std::rc::Rc;

use jian_ui::prelude::*;
use jian_ui::{HitboxBehavior, MouseButton};
use openlark_core::model::NavModule;
use openlark_core::openpencil::{OpDocument, OpLayout, OpNode, OpNodeKind, ResolvedOpNode};

use super::op_scene::resolved_scene;
use super::op_canvas::{get_canvas_geometry, hit_test_resize_handle, OpCanvasTransform};
use super::openpencil_embed::parse_block_op_doc;
use super::openpencil_studio::{OpStudioTool, STUDIO_CANVAS_KEY};
use crate::app_view::OpenLarkAppView;

const DRAG_THRESHOLD: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Surface {
    Studio,
    Embed(u64),
}

#[derive(Clone, Debug)]
enum Gesture {
    Move {
        target: String,
        click: String,
    },
    Resize {
        id: String,
        corner: u8,
        size: Point2D,
    },
    Pan {
        deselect: bool,
    },
}

#[derive(Clone, Debug)]
pub struct CanvasDrag {
    gesture: Gesture,
    start: Point2D,
    last: Point2D,
    camera: OpCanvasTransform,
    viewport: Point2D,
    started: bool,
}

impl CanvasDrag {
    fn cursor(&self) -> CursorStyle {
        match self.gesture {
            Gesture::Pan { .. } => CursorStyle::Grabbing,
            Gesture::Move { .. } => CursorStyle::Move,
            Gesture::Resize { corner: 0 | 3, .. } => CursorStyle::NwseResize,
            Gesture::Resize { .. } => CursorStyle::NeswResize,
        }
    }
}

// An auto-layout child has no independent position. Move the closest freely
// positioned ancestor, or an already selected frame containing the press.
// A click still selects the exact leaf, without changing any layout fields.
fn movable_ancestor<'a>(nodes: &'a [OpNode], hit: &str, selected: Option<&str>) -> Option<&'a str> {
    for node in nodes {
        if node.id == hit {
            return Some(&node.id);
        }
        if let Some(child) = movable_ancestor(&node.children, hit, selected) {
            let in_flow = node.layout.unwrap_or_default() != OpLayout::None
                && node.children.iter().any(|n| n.id == child);
            return Some(if in_flow || selected == Some(&node.id) {
                &node.id
            } else {
                child
            });
        }
    }
    None
}

fn hit_node<'a>(
    nodes: &'a [ResolvedOpNode],
    p: Point2D,
    zoom: f32,
    selected: Option<&str>,
    guides: bool,
) -> Option<&'a ResolvedOpNode> {
    let eligible = |node: &&ResolvedOpNode| node.visible && !node.locked;
    if guides && zoom >= 0.32 {
        // The name above a frame is painted in fixed logical pixels.
        if let Some(frame) = nodes.iter().rev().filter(eligible).find(|n| {
            if n.depth != 0 || n.kind != OpNodeKind::Frame || n.name.is_empty() {
                return false;
            }
            let dx = (p.x - n.x) * zoom;
            let dy = (p.y - n.y) * zoom;
            let width: f32 = n
                .name
                .chars()
                .map(|c| if c.is_ascii() { 6.5 } else { 11.0 })
                .sum();
            (-3.0..=width + 3.0).contains(&dx) && (-18.0..0.0).contains(&dy)
        }) {
            return Some(frame);
        }
    }
    nodes.iter().rev().filter(eligible).find(|n| {
        let pad = if selected == Some(&n.id) {
            3.0 / zoom
        } else {
            0.0
        };
        p.x >= n.x - pad
            && p.x <= n.x + n.width + pad
            && p.y >= n.y - pad
            && p.y <= n.y + n.height + pad
    })
}

pub(super) fn studio_cursor(
    nodes: &[ResolvedOpNode],
    selected: Option<&str>,
    position: Point2D,
) -> CursorStyle {
    let Some((bounds, tr)) = get_canvas_geometry(STUDIO_CANVAS_KEY) else {
        return CursorStyle::Default;
    };
    let point = tr.screen_to_doc(bounds.origin, position);
    if let Some(corner) = resize_corner(nodes, selected, point, tr.zoom) {
        return match corner.1 {
            0 | 3 => CursorStyle::NwseResize,
            _ => CursorStyle::NeswResize,
        };
    }
    if hit_node(nodes, point, tr.zoom, selected, true).is_some() {
        CursorStyle::Move
    } else {
        CursorStyle::Default
    }
}

fn resize_corner<'a>(
    nodes: &'a [ResolvedOpNode],
    selected: Option<&str>,
    point: Point2D,
    zoom: f32,
) -> Option<(&'a ResolvedOpNode, u8)> {
    let id = selected?;
    let node = nodes
        .iter()
        .find(|n| n.visible && !n.locked && n.id == id)?;
    hit_test_resize_handle(node, point, zoom).map(|corner| (node, corner))
}

fn pick(
    doc: &OpDocument,
    page: usize,
    selected: Option<&str>,
    p: Point2D,
    zoom: f32,
    guides: bool,
) -> Gesture {
    let nodes = resolved_scene(doc, page);
    if let Some((sel, corner)) = resize_corner(&nodes, selected, p, zoom) {
        return Gesture::Resize {
            id: sel.id.clone(),
            corner,
            size: Point2D::new(sel.width, sel.height),
        };
    }
    if let Some(hit) = hit_node(&nodes, p, zoom, selected, guides) {
        let target = doc
            .page(page)
            .and_then(|p| movable_ancestor(&p.children, &hit.id, selected))
            .unwrap_or(&hit.id);
        return Gesture::Move {
            target: target.to_owned(),
            click: hit.id.clone(),
        };
    }
    Gesture::Pan { deselect: true }
}

impl Surface {
    fn state(self, view: &mut OpenLarkAppView) -> &mut Option<CanvasDrag> {
        match self {
            Self::Studio => &mut view.openpencil.drag,
            Self::Embed(id) => &mut view.openpencil.embed_blocks.entry(id).or_default().drag,
        }
    }

    fn begin(
        self,
        v: &mut OpenLarkAppView,
        at: Point2D,
        geom: (Rect, OpCanvasTransform),
        cx: &mut Context<OpenLarkAppView>,
    ) -> bool {
        let (bounds, camera) = geom;
        let p = camera.screen_to_doc(bounds.origin, at);
        let gesture = match self {
            Self::Studio => {
                let st = &v.openpencil;
                match st.active_tool {
                    OpStudioTool::Hand => Gesture::Pan { deselect: false },
                    OpStudioTool::Select => pick(
                        &st.doc,
                        st.active_page(),
                        st.selected_node_id.as_deref(),
                        p,
                        camera.zoom,
                        true,
                    ),
                    tool => {
                        v.studio_add_shape_at(tool, p, cx);
                        cx.notify();
                        return false;
                    }
                }
            }
            Self::Embed(id) => {
                if v.doc_locked {
                    return false;
                }
                let Some(block) = v.doc_blocks.iter().find(|b| b.id == id) else {
                    return false;
                };
                let doc = parse_block_op_doc(&block.text);
                let st = v.openpencil.embed_blocks.entry(id).or_default();
                let page = st.page_idx.min(doc.pages.len().saturating_sub(1));
                let selected = st
                    .selected_node_id
                    .as_deref()
                    .filter(|_| v.active_block_id == Some(id));
                v.active_block_id = Some(id);
                pick(&doc, page, selected, p, camera.zoom, selected.is_some())
            }
        };
        *self.state(v) = Some(CanvasDrag {
            gesture,
            start: at,
            last: at,
            camera,
            viewport: bounds.size,
            started: false,
        });
        cx.notify();
        true
    }

    fn select(
        self,
        v: &mut OpenLarkAppView,
        id: Option<String>,
        cx: &mut Context<OpenLarkAppView>,
    ) {
        match self {
            Self::Studio => v.studio_select_node(id, cx),
            Self::Embed(bid) => v.openpencil_block_select_node(bid, id, cx),
        }
    }

    fn update(
        self,
        v: &mut OpenLarkAppView,
        at: Point2D,
        release: bool,
        cx: &mut Context<OpenLarkAppView>,
    ) -> bool {
        let Some(mut drag) = self.state(v).take() else {
            return false;
        };
        if matches!(self, Self::Embed(_)) && v.doc_locked {
            cx.notify();
            return true;
        }
        let travel = at - drag.start;
        let first = !drag.started;
        if first && travel.length() < DRAG_THRESHOLD {
            if release {
                match drag.gesture {
                    Gesture::Move { click, .. } => self.select(v, Some(click), cx),
                    Gesture::Pan { deselect: true } => self.select(v, None, cx),
                    _ => {}
                }
                cx.notify();
            } else {
                *self.state(v) = Some(drag);
            }
            return true;
        }

        // Use the camera from pointer-down for the entire gesture. In particular,
        // never fit the *new* object bounds between individual movement events.
        if first {
            match self {
                Self::Studio => {
                    v.openpencil.auto_fit = false;
                    v.openpencil.zoom = drag.camera.zoom;
                    v.openpencil.pan = drag.camera.pan;
                }
                Self::Embed(id) => {
                    v.openpencil.embed_blocks.entry(id).or_default().manual_view =
                        Some((drag.viewport, drag.camera));
                }
            }
            if let Gesture::Move { target, .. } = &drag.gesture {
                let was_open = v.openpencil.inspector_open;
                self.select(v, Some(target.clone()), cx);
                v.openpencil.inspector_open = was_open;
            }
        }
        let delta = (at - drag.last) / drag.camera.zoom;
        if at != drag.last {
            match &drag.gesture {
                Gesture::Move { target, .. } => match self {
                    Self::Studio => {
                        v.studio_move_node(target, delta.x, delta.y, first, cx);
                    }
                    Self::Embed(id) => {
                        v.openpencil_block_move_node(id, target, delta.x, delta.y, first, cx);
                    }
                },
                Gesture::Resize { id, corner, size } => {
                    let change = travel / drag.camera.zoom;
                    let w = (size.x + if corner & 1 == 0 { -change.x } else { change.x }).max(16.0);
                    let h = (size.y + if corner & 2 == 0 { -change.y } else { change.y }).max(16.0);
                    match self {
                        Self::Studio => {
                            v.studio_resize_node(id, w, h, first, cx);
                        }
                        Self::Embed(bid) => {
                            v.openpencil_block_resize_node(bid, id, w, h, first, cx);
                        }
                    }
                }
                Gesture::Pan { .. } => {
                    let mut tr = drag.camera;
                    tr.pan += travel;
                    match self {
                        Self::Studio => v.openpencil.pan = tr.pan,
                        Self::Embed(id) => {
                            v.openpencil.embed_blocks.entry(id).or_default().manual_view =
                                Some((drag.viewport, tr))
                        }
                    }
                }
            }
            drag.last = at;
            drag.started = true;
        }
        if !release {
            *self.state(v) = Some(drag);
        } else {
            if drag.started && !matches!(drag.gesture, Gesture::Pan { .. }) {
                self.commit(v, cx);
            }
            if self == Self::Studio && matches!(drag.gesture, Gesture::Move { .. }) {
                v.openpencil.inspector_open = true;
            }
        }
        cx.notify();
        true
    }

    /// Publishes the result of a finished move / resize gesture. Intermediate
    /// pointer moves only touch the live document (see `record_undo == false`).
    fn commit(self, v: &mut OpenLarkAppView, cx: &mut Context<OpenLarkAppView>) {
        match self {
            Self::Studio => {
                v.sync_studio_to_linked_doc_block(cx);
            }
            Self::Embed(_) => {
                if v.openpencil.embed_sync_pending {
                    v.sync_doc_blocks_to_snapshot(cx);
                }
            }
        }
    }

    pub(super) fn bind(self, element: Div, entity: Entity<OpenLarkAppView>) -> Div {
        let key = match self {
            Self::Studio => STUDIO_CANVAS_KEY.to_owned(),
            Self::Embed(id) => format!("embed-{id}"),
        };
        element.on_mouse_down(move |ev, win, app| {
            if ev.button != MouseButton::Left {
                return false;
            }
            let Some(geom) = get_canvas_geometry(&key) else {
                return false;
            };
            win.blur();
            let capture = entity.update(app, |v, cx| self.begin(v, ev.position, geom, cx));
            if capture {
                // A quick down/move/up can all precede the first redraw.
                self.capture(win, entity.clone(), CursorStyle::Grabbing);
            }
            true
        })
    }

    // Jian normally routes move/up to the current pointer hitbox. Retain the
    // original canvas through toolbars, drawers and the edge of the window.
    fn capture(self, win: &mut Window, entity: Entity<OpenLarkAppView>, cursor: CursorStyle) {
        let (w, h) = win.viewport_size();
        let hb = win.insert_hitbox(
            Rect::xywh(-w, -h, 3.0 * w, 3.0 * h),
            HitboxBehavior::BlockMouse,
            Some(cursor),
            None,
        );
        let moving = entity.clone();
        win.on_hitbox_mouse_move(
            &hb,
            Rc::new(move |ev, _, app| {
                moving.update(app, |v, cx| self.update(v, ev.position, false, cx))
            }),
        );
        win.on_hitbox_mouse_up(
            &hb,
            Rc::new(move |ev, _, app| {
                ev.button == MouseButton::Left
                    && entity.update(app, |v, cx| self.update(v, ev.position, true, cx))
            }),
        );
    }
}

impl OpenLarkAppView {
    // Render resets all hitboxes. Re-register capture after the rest of the UI.
    pub(crate) fn design_drag_overlay(
        &self,
        win: &Window,
        entity: Entity<Self>,
    ) -> Option<Deferred> {
        let current = match self.active_module {
            NavModule::Design => self
                .openpencil
                .drag
                .as_ref()
                .map(|drag| (Surface::Studio, drag)),
            NavModule::Doc => self.active_block_id.and_then(|id| {
                self.openpencil
                    .embed_blocks
                    .get(&id)?
                    .drag
                    .as_ref()
                    .map(|drag| (Surface::Embed(id), drag))
            }),
            _ => None,
        };
        let (target, drag) = current?;
        let (w, h) = win.viewport_size();
        let moving = entity.clone();
        let surface = div()
            .id("op-drag-capture")
            .w(w * 3.0)
            .h(h * 3.0)
            .cursor(drag.cursor())
            .block_mouse()
            .on_mouse_move(move |ev, _, app| {
                moving.update(app, |v, cx| target.update(v, ev.position, false, cx))
            })
            .on_mouse_up(move |ev, _, app| {
                ev.button == MouseButton::Left
                    && entity.update(app, |v, cx| target.update(v, ev.position, true, cx))
            });
        Some(
            deferred(surface)
                .with_priority(100)
                .with_bounds(Rect::xywh(-w, -h, 3.0 * w, 3.0 * h)),
        )
    }

    pub fn cancel_design_drag(&mut self) {
        self.openpencil.drag = None;
        if let Some(st) = self
            .active_block_id
            .and_then(|id| self.openpencil.embed_blocks.get_mut(&id))
        {
            st.drag = None;
        }
    }
}
