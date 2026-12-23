use std::rc::Rc;

use super::*;
use crate::views::op_drag::{self, Surface};

pub(super) fn render(
    view: &OpenLarkAppView,
    resolved_nodes: &Rc<Vec<openlark_core::openpencil::ResolvedOpNode>>,
    dark: bool,
    layout: chrome::StudioLayout,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let st = &view.openpencil;
    let pan = entity.clone();

    let canvas = OpSceneCanvas::new(
        "op-studio-gpu-canvas",
        STUDIO_CANVAS_KEY,
        Rc::clone(resolved_nodes),
    )
    .selected(st.selected_node_id.clone())
    .hovered(st.hovered_node_id.clone())
    .dark(dark);

    let canvas = canvas.studio(layout.fit_left, layout.inspector_width, theme);
    let canvas = if st.auto_fit {
        canvas
    } else {
        canvas.transform(st.transform())
    };
    let tool_dock = chrome::tool_dock(view, layout, theme, entity.clone(), window);
    let status_bar = chrome::zoom_bar(view, theme, entity.clone());
    let assistant = assistant::render(view, layout, theme, entity.clone());

    let canvas_area = div()
        .id("op-studio-canvas-area")
        .relative()
        .w_full()
        .flex_1()
        .overflow_hidden()
        .cursor(match st.active_tool {
            OpStudioTool::Hand => CursorStyle::Grab,
            OpStudioTool::Select => op_drag::studio_cursor(
                resolved_nodes,
                st.selected_node_id.as_deref(),
                window.mouse_position(),
            ),
            _ => CursorStyle::Crosshair,
        })
        .on_scroll_wheel(move |ev, _, app| {
            let delta = Point2D::new(ev.delta_x, ev.delta_y);
            if !delta.is_finite() || delta == Point2D::ZERO {
                return false;
            }
            pan.update(app, |view, cx| {
                let state = &mut view.openpencil;
                if state.drag.is_some() {
                    return false;
                }
                // Trackpad deltas are already in viewport units. Multiple events can arrive
                // between paints, so accumulate on live state after leaving fit mode once.
                state.begin_manual_view();
                state.pan += delta;
                cx.notify();
                true
            })
        });
    let canvas_area = Surface::Studio
        .bind(canvas_area, entity)
        .child(canvas)
        .child(tool_dock)
        .child(assistant)
        .when(!layout.assistant || !layout.phone, |d| d.child(status_bar));

    v_flex()
        .id("op-studio-center")
        .flex_1()
        .h_full()
        .overflow_hidden()
        .min_w(0.0)
        .child(canvas_area)
}
