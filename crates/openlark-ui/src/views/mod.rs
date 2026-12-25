pub mod ai;
pub mod base;
pub mod base_views;
pub mod doc;
pub mod doc_extras;
pub mod drive;
pub(crate) mod editor_header;
pub(crate) mod editor_menu;
pub mod home;
pub mod knowledge_graph;
pub(crate) mod knowledge_model;
pub mod op_canvas;
mod op_drag;
pub mod op_scene;
pub mod op_harness;
pub mod openpencil_embed;
pub mod openpencil_studio;
pub mod org;
pub mod overlays;
pub mod settings;
pub mod sheet;
pub mod sheet_extras;
pub mod slides;
pub mod slides_extras;
pub mod survey;
pub mod trash;
pub mod wb_extras;
pub mod whiteboard;
pub mod wiki;

use jian_ui::prelude::*;

use openlark_core::model::NavModule;
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::theme::OpenLarkTheme;

pub(crate) fn collapsed_sidebar_button(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Option<Div> {
    if profile.mode == LayoutMode::Expanded && view.sidebar_collapsed {
        Some(
            crate::icons::icon_button(
                "floating-open-sb",
                crate::icons::sidebar_fold(true, 16.0, theme.kit.text_secondary),
                30.0,
                theme.hover_bg,
                move |_, _, app| {
                    entity.update(app, |this, tcx| {
                        this.sidebar_collapsed = false;
                        tcx.notify();
                    });
                },
            )
            .flex_shrink_0(),
        )
    } else {
        None
    }
}

pub(crate) fn top_band_extra_insets(
    window: &Window,
    has_top_bar: bool,
    band_height: f32,
) -> (f32, f32) {
    let dm = window.display_metrics();
    let sa = dm.effective_safe_area();
    let (vw, _) = window.viewport_size();
    let top_y = sa.top + if has_top_bar { 52.0 } else { 0.0 };
    let (lead_occ, trail_occ) = dm.band_occlusion_insets(vw, top_y, top_y + band_height.max(0.0));
    ((lead_occ - sa.left).max(0.0), (trail_occ - sa.right).max(0.0))
}

pub fn render_active_module(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    match view.active_module {
        NavModule::Home | NavModule::Recent | NavModule::Favorites => {
            home::render_home_view(view, profile, theme, entity, window, cx)
        }
        NavModule::Drive => drive::render_drive_view(view, profile, theme, entity, window, cx),
        NavModule::Wiki => wiki::render_wiki_view(view, profile, theme, entity, window, cx),
        NavModule::Org => org::render_org_view(view, profile, theme, entity, window, cx),
        NavModule::Trash => trash::render_trash_view(view, profile, theme, entity, window, cx),
        NavModule::Doc => doc::render_doc_view(view, profile, theme, entity, window, cx),
        NavModule::Sheet => sheet::render_sheet_view(view, profile, theme, entity, cx),
        NavModule::Base => base::render_base_view(view, profile, theme, entity, cx),
        NavModule::Slides => slides::render_slides_view(view, profile, theme, entity, window, cx),
        NavModule::Whiteboard => {
            whiteboard::render_whiteboard_view(view, profile, theme, entity, cx)
        }
        NavModule::Design => {
            openpencil_studio::render_openpencil_studio_view(view, profile, theme, entity, window, cx)
        }
        NavModule::Ai => ai::render_ai_panel(view, profile, theme, entity, false, window, cx),
    }
}
