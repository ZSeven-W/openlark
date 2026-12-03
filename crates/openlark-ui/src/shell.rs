use std::cell::RefCell;
use std::collections::HashSet;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::NavModule;
use openlark_core::responsive::LayoutProfile;

use crate::app_view::OpenLarkAppView;
use crate::i18n::{nav_label, nav_short_label, t, Locale};
use crate::icons;
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;
use crate::views;

thread_local! {
    /// Tracks collapsed state for additional folders beyond the default root folder
    /// (which stays synced with `OpenLarkAppView::folder_expanded`).
    static COLLAPSED_EXTRA_FOLDERS: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
}

fn is_folder_expanded(view: &OpenLarkAppView, folder_id: u64, is_first_folder: bool) -> bool {
    if is_first_folder {
        view.folder_expanded
    } else {
        COLLAPSED_EXTRA_FOLDERS.with(|set| !set.borrow().contains(&folder_id))
    }
}

fn toggle_folder_expanded(view: &mut OpenLarkAppView, folder_id: u64, is_first_folder: bool) {
    if is_first_folder {
        view.folder_expanded = !view.folder_expanded;
    } else {
        COLLAPSED_EXTRA_FOLDERS.with(|set| {
            let mut s = set.borrow_mut();
            if !s.remove(&folder_id) {
                s.insert(folder_id);
            }
        });
    }
}

fn truncate_sidebar_title(title: &str, max_chars: usize) -> String {
    let mut chars = title.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn is_editor_module(m: NavModule) -> bool {
    matches!(
        m,
        NavModule::Doc | NavModule::Sheet | NavModule::Base | NavModule::Slides | NavModule::Whiteboard
    )
}

/// Desktop (>= 1024px): Authentic `apps/web` 268px `#F5F6F7` left sidebar + `#FFFFFF` main canvas.
/// Non-editor pages (Home / Drive / Wiki / Org / Trash) have NO top chrome bar, matching `apps/web/src/app.tsx`.
pub fn render_expanded(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let dm = window.display_metrics().clone();
    let sa = dm.effective_safe_area();
    let (vw, _) = window.viewport_size();
    let (lead_occ, trail_occ) = dm.top_occlusion_insets(vw, 56.0);
    let extra_pl = (lead_occ - sa.left).max(0.0);
    let extra_pr = (trail_occ - sa.right).max(0.0);

    let mut row = h_flex().size_full().overflow_hidden().bg(theme.canvas_bg);

    if !view.sidebar_collapsed {
        row = row
            .child(
                v_flex()
                    .id("openlark-sidebar")
                    .w(268.0 + sa.left)
                    .h_full()
                    .pt(sa.top)
                    .pb(sa.bottom)
                    .pl(sa.left)
                    .bg(theme.sidebar_bg)
                    .overflow_hidden()
                    .child(render_openlark_sidebar(view, theme, entity.clone())),
            )
            .child(div().w(1.0).h_full().bg(theme.kit.border));
    }

    let show_doc_header = is_editor_module(view.active_module);

    let mut main_col = v_flex()
        .id("workspace-main")
        .flex_1()
        .h_full()
        .pt(sa.top)
        .pb(sa.bottom)
        .pr(sa.right)
        .when(view.sidebar_collapsed, |d| d.pl(sa.left))
        .bg(theme.canvas_bg)
        .overflow_hidden();

    if show_doc_header {
        main_col = main_col
            .child(render_doc_top_header(
                view,
                profile,
                theme,
                entity.clone(),
                false,
                extra_pl,
                extra_pr,
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    let body = div()
        .id("workspace-body")
        .w_full()
        .flex_1()
        .overflow_hidden()
        .child(views::render_active_module(
            view,
            profile,
            theme,
            entity.clone(),
            window,
            cx,
        ));

    main_col = main_col.child(body);
    row = row.child(main_col);

    if view.share_drawer_open {
        row = row
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(views::overlays::render_share_panel(view, theme, entity.clone()));
    } else if view.ai_drawer_open && view.active_module != NavModule::Ai {
        row = row
            .child(div().w(1.0).h_full().bg(theme.kit.border))
            .child(
                v_flex()
                    .id("ai-copilot-pane")
                    .w(340.0)
                    .h_full()
                    .pt(sa.top)
                    .pb(sa.bottom)
                    .pr(sa.right)
                    .bg(theme.canvas_bg)
                    .child(views::ai::render_ai_panel(
                        view,
                        profile,
                        theme,
                        entity.clone(),
                        true,
                        window,
                        cx,
                    )),
            );
    }

    row
}

/// Tablet (600..1024px): Full-width `#FFFFFF` workspace + slide-over left OpenLark sidebar Sheet.
pub fn render_medium(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let dm = window.display_metrics().clone();
    let sa = dm.effective_safe_area();
    let (vw, _) = window.viewport_size();
    let (lead_occ, trail_occ) = dm.top_occlusion_insets(vw, 56.0);
    let extra_pl = (lead_occ - sa.left).max(0.0);
    let extra_pr = (trail_occ - sa.right).max(0.0);

    let e_dismiss = entity.clone();
    let show_doc_header = is_editor_module(view.active_module);

    let mut main_col = v_flex()
        .id("tablet-main")
        .size_full()
        .pt(sa.top)
        .pb(sa.bottom)
        .pl(sa.left)
        .pr(sa.right)
        .bg(theme.canvas_bg)
        .overflow_hidden();

    if show_doc_header {
        main_col = main_col
            .child(render_doc_top_header(
                view,
                profile,
                theme,
                entity.clone(),
                true,
                extra_pl,
                extra_pr,
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    } else {
        main_col = main_col
            .child(render_mobile_header(
                view,
                theme,
                entity.clone(),
                window,
                "tablet-open-sb",
            ))
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    let body = div()
        .id("tablet-body")
        .w_full()
        .flex_1()
        .overflow_hidden()
        .child(views::render_active_module(
            view,
            profile,
            theme,
            entity.clone(),
            window,
            cx,
        ));

    main_col = main_col.child(body);

    let e_share_dismiss = entity.clone();
    let e_ai_dismiss = entity.clone();

    let drawer_sheet = Sheet::new("tablet-sidebar-sheet", view.mobile_drawer_open, "")
        .side(SheetSide::Left)
        .extent(268.0)
        .theme(theme.kit)
        .content(render_openlark_sidebar(view, theme, entity.clone()))
        .on_dismiss(move |_, app| {
            e_dismiss.update(app, |this, tcx| {
                this.mobile_drawer_open = false;
                tcx.notify();
            });
        });

    let share_sheet = Sheet::new("tablet-share-sheet", view.share_drawer_open, "")
        .side(SheetSide::Right)
        .extent(320.0)
        .theme(theme.kit)
        .content(views::overlays::render_share_panel(
            view,
            theme,
            entity.clone(),
        ))
        .on_dismiss(move |_, app| {
            e_share_dismiss.update(app, |this, tcx| {
                this.share_drawer_open = false;
                tcx.notify();
            });
        });

    let ai_sheet = Sheet::new(
        "tablet-ai-sheet",
        view.ai_drawer_open && view.active_module != NavModule::Ai,
        "",
    )
    .side(SheetSide::Right)
    .extent(340.0)
    .theme(theme.kit)
    .content(views::ai::render_ai_panel(
        view,
        profile,
        theme,
        entity,
        true,
        window,
        cx,
    ))
    .on_dismiss(move |_, app| {
        e_ai_dismiss.update(app, |this, tcx| {
            this.ai_drawer_open = false;
            tcx.notify();
        });
    });

    div()
        .size_full()
        .child(main_col)
        .child(drawer_sheet)
        .child(share_sheet)
        .child(ai_sheet)
}

/// Mobile (< 600px): SafeArea insets + Touch 44px targets + adaptive bottom-bar or Duo side-rail tabs + drawer/more sheets.
pub fn render_compact(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let e_more_dismiss = entity.clone();
    let e_drawer_dismiss = entity.clone();

    let top_bar = render_mobile_header(view, theme, entity.clone(), window, "mob-menu-btn");

    let locale = view.admin_extras.locale;
    let more_sheet = Sheet::new(
        "mobile-more-sheet",
        view.mobile_more_sheet_open,
        t(locale, "shell.collab_suite"),
    )
        .side(SheetSide::Bottom)
        .extent(220.0)
        .theme(theme.kit)
        .content(render_mobile_more_menu(view, theme, entity.clone()))
        .on_dismiss(move |_, app| {
            e_more_dismiss.update(app, |this, tcx| {
                this.mobile_more_sheet_open = false;
                tcx.notify();
            });
        });

    let drawer_sheet = Sheet::new("mobile-drawer-sheet", view.mobile_drawer_open, "")
        .side(SheetSide::Left)
        .extent(268.0)
        .theme(theme.kit)
        .content(render_openlark_sidebar_for_mobile_drawer(
            view,
            theme,
            entity.clone(),
        ))
        .on_dismiss(move |_, app| {
            e_drawer_dismiss.update(app, |this, tcx| {
                this.mobile_drawer_open = false;
                tcx.notify();
            });
        });

    let main_content = v_flex()
        .size_full()
        .child(top_bar)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            div()
                .id("mobile-body")
                .w_full()
                .flex_1()
                .overflow_hidden()
                .child(views::render_active_module(
                    view,
                    profile,
                    theme,
                    entity.clone(),
                    window,
                    cx,
                )),
        );

    let active_module = view.active_module;
    let tab_locale = view.admin_extras.locale;
    let e_tabs = entity;

    div().size_full().child(
        AdaptiveAccessoryShell::new(
            "mobile-adaptive-shell",
            main_content,
            move |placement, _slot| {
                render_mobile_tabs(active_module, tab_locale, theme, e_tabs, placement)
                    .into_any_element()
            },
        )
        .bg(theme.canvas_bg)
        .rail_bg(theme.canvas_bg)
        .border_color(theme.kit.border)
        .fallback_safe_area(DisplaySafeArea::new(
            profile.safe_area.top,
            profile.safe_area.right,
            profile.safe_area.bottom,
            profile.safe_area.left,
        ))
        .theme(theme.kit)
        .overlay(more_sheet)
        .overlay(drawer_sheet),
    )
}

/// Left `#F5F6F7` OpenLark sidebar matching `apps/web/src/components/sidebar.tsx`.
pub fn render_openlark_sidebar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    render_openlark_sidebar_inner(view, theme, entity, false)
}

fn render_openlark_sidebar_for_mobile_drawer(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    render_openlark_sidebar_inner(view, theme, entity, true)
}

fn render_openlark_sidebar_inner(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    is_mobile_drawer: bool,
) -> Div {
    let locale = view.admin_extras.locale;
    let active_uploads = view.admin_extras.upload_queue.active_count();
    let e_brand_home = entity.clone();
    let e_fold = entity.clone();
    let e_search = entity.clone();
    let e_pin_toggle = entity.clone();
    let e_tree_toggle = entity.clone();
    let e_folder_toggle = entity.clone();
    let e_new_doc = entity.clone();
    let e_new_sheet = entity.clone();
    let e_new_base = entity.clone();
    let e_theme = entity.clone();
    let e_lang = entity.clone();
    let e_sec = entity.clone();
    let e_survey = entity.clone();
    let e_upload = entity.clone();
    let e_srv = entity.clone();
    let e_acc = entity.clone();
    let e_scroll = entity.clone();
    let search_focus = view.search_input.clone();

    let brand_row = h_flex()
        .w_full()
        .h(36.0)
        .px(6.0)
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .id("sb-brand-home")
                .gap(8.0)
                .px(4.0)
                .py(3.0)
                .rounded(6.0)
                .items_center()
                .hover(|s| s.bg(theme.hover_bg))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_brand_home.update(app, |this, tcx| {
                        this.workspace_ai_open = false;
                        this.mobile_drawer_open = false;
                        this.switch_module(NavModule::Home);
                        tcx.notify();
                    });
                })
                .child(
                    div()
                        .id("openlark-brand-mark")
                        .child(icons::openlark_logo(24.0)),
                )
                .child(
                    text("OpenLark")
                        .size(14.5)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(t(locale, "shell.brand_sub"))
                        .size(13.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(icons::icon_button(
            "sb-fold-btn",
            icons::sidebar_fold(false, 16.0, theme.kit.text_secondary),
            28.0,
            theme.hover_bg,
            move |_, _, app| {
                e_fold.update(app, |this, tcx| {
                    if !is_mobile_drawer {
                        this.sidebar_collapsed = true;
                    }
                    this.mobile_drawer_open = false;
                    tcx.notify();
                });
            },
        ));

    let search_box = h_flex()
        .id("sb-search-bar")
        .w_full()
        .h(36.0)
        .px(10.0)
        .items_center()
        .justify_between()
        .rounded(6.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .hover(|s| s.border_color(theme.kit.accent))
        .cursor_pointer()
        .on_click(move |_, win, app| {
            let fh = search_focus.read(app).focus_handle().clone();
            e_search.update(app, |this, tcx| {
                this.search_open = true;
                tcx.notify();
            });
            win.focus(&fh);
        })
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(icons::search(14.0, theme.kit.text_muted))
                .child(
                    text(t(locale, "shell.search_placeholder"))
                        .size(13.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(text("Cmd+J").size(11.0).color(theme.kit.text_muted));

    let mut nav_col = v_flex().w_full().gap(2.0);
    let nav_items: &[NavModule] = if is_mobile_drawer {
        &NavModule::MOBILE_DRAWER_SECONDARY
    } else {
        &NavModule::SIDEBAR_PRIMARY
    };
    if is_mobile_drawer {
        nav_col = nav_col.child(
            div().w_full().px(8.0).py(4.0).child(
                text(t(locale, "shell.quick_views"))
                    .size(12.0)
                    .weight(500)
                    .color(theme.kit.text_muted),
            ),
        );
    }
    for (idx, m) in nav_items.iter().copied().enumerate() {
        let active = match m {
            NavModule::Ai => view.workspace_ai_open || view.active_module == NavModule::Ai,
            other => view.active_module == other,
        };
        let e_nav = entity.clone();
        let label_color = if active {
            theme.kit.accent
        } else {
            theme.kit.text_primary
        };
        let icon_color = if active {
            theme.kit.accent
        } else {
            theme.kit.text_secondary
        };
        nav_col = nav_col.child(
            h_flex()
                .id(("sb-nav", idx))
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(9.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_nav.update(app, |this, tcx| {
                        this.mobile_drawer_open = false;
                        if m == NavModule::Ai {
                            this.workspace_ai_open = true;
                        } else {
                            this.workspace_ai_open = false;
                            this.switch_module(m);
                        }
                        tcx.notify();
                    });
                })
                .child(icons::nav_icon(m, 16.0, icon_color))
                .child(
                    text(nav_label(locale, m))
                        .size(13.5)
                        .weight(if active { 600 } else { 400 })
                        .color(label_color),
                ),
        );
    }

    // Pinned documents section matching `apps/web/src/components/sidebar.tsx`
    let pinned_docs: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.pinned)
        .take(8)
        .collect();

    let pinned_count = pinned_docs.len();
    let mut pinned_col = v_flex().w_full().gap(2.0).pt(14.0).child(
        h_flex()
            .id("sb-pinned-hdr")
            .w_full()
            .px(8.0)
            .py(4.0)
            .gap(5.0)
            .items_center()
            .rounded(6.0)
            .hover(|s| s.bg(theme.hover_bg))
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_pin_toggle.update(app, |this, tcx| {
                    this.pinned_open = !this.pinned_open;
                    tcx.notify();
                });
            })
            .child(if view.pinned_open {
                icons::chevron_down(12.0, theme.kit.text_muted)
            } else {
                icons::chevron_right(12.0, theme.kit.text_muted)
            })
            .child(
                text(t(locale, "shell.pinned_docs"))
                    .size(12.0)
                    .weight(500)
                    .color(theme.kit.text_muted),
            )
            .when(pinned_count > 0, |d| {
                d.child(
                    text(format!("{pinned_count}"))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                )
            }),
    );
    if view.pinned_open {
        if pinned_docs.is_empty() {
            pinned_col = pinned_col.child(
                div().px(22.0).py(4.0).child(
                    text(t(locale, "shell.no_pinned_docs"))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                ),
            );
        }
        for (i, doc) in pinned_docs.into_iter().enumerate() {
            let did = doc.id;
            let active = is_doc_active(view, did);
            let e_open = entity.clone();
            pinned_col = pinned_col.child(
                h_flex()
                    .id(("sb-pin", i))
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .items_center()
                    .rounded(6.0)
                    .cursor_pointer()
                    .when(active, |d| d.bg(theme.active_bg))
                    .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .on_click(move |_, _, app| {
                        e_open.update(app, |this, tcx| {
                            this.mobile_drawer_open = false;
                            this.open_doc(did, tcx);
                            tcx.notify();
                        });
                    })
                    .child(icons::file_kind(&doc.kind, 15.0))
                    .child(
                        text(truncate_sidebar_title(&doc.title, 14))
                            .size(13.0)
                            .weight(if active { 600 } else { 400 })
                            .color(if active {
                                theme.kit.accent
                            } else {
                                theme.kit.text_primary
                            }),
                    ),
            );
        }
    }

    // My Document Library tree matching `apps/web/src/components/sidebar.tsx` lines 433-467
    let mut docs_col = v_flex()
        .w_full()
        .gap(2.0)
        .pt(12.0)
        .child(
            h_flex()
                .w_full()
                .px(8.0)
                .py(4.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .id("sb-docs-hdr")
                        .px(4.0)
                        .py(2.0)
                        .gap(5.0)
                        .items_center()
                        .rounded(4.0)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_tree_toggle.update(app, |this, tcx| {
                                this.docs_tree_open = !this.docs_tree_open;
                                tcx.notify();
                            });
                        })
                        .child(if view.docs_tree_open {
                            icons::chevron_down(12.0, theme.kit.text_muted)
                        } else {
                            icons::chevron_right(12.0, theme.kit.text_muted)
                        })
                        .child(
                            text(t(locale, "shell.my_library"))
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    h_flex()
                        .gap(2.0)
                        .items_center()
                        .child(icons::icon_button(
                            "sb-new-sheet",
                            icons::sheet_color(14.0),
                            24.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_new_sheet.update(app, |this, tcx| {
                                    this.mobile_drawer_open = false;
                                    this.create_new_item("未命名表格", "sheet", tcx);
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(icons::icon_button(
                            "sb-new-base",
                            icons::base_color(14.0),
                            24.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_new_base.update(app, |this, tcx| {
                                    this.mobile_drawer_open = false;
                                    this.create_new_item("未命名多维表格", "base", tcx);
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(icons::icon_button(
                            "sb-new-doc",
                            icons::add(14.0, theme.kit.text_secondary),
                            24.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_new_doc.update(app, |this, tcx| {
                                    this.mobile_drawer_open = false;
                                    this.create_new_item("未命名文档", "doc", tcx);
                                    tcx.notify();
                                });
                            },
                        )),
                ),
        );

    if view.docs_tree_open {
        let mut seen_folder_count = 0usize;
        for (i, doc) in view
            .snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed && d.parent_id.is_none())
            .enumerate()
        {
            if doc.kind == "folder" {
                let fid = doc.id;
                let is_first_folder = seen_folder_count == 0;
                seen_folder_count += 1;
                let expanded = is_folder_expanded(view, fid, is_first_folder);
                let e_ft = e_folder_toggle.clone();
                docs_col = docs_col.child(
                    h_flex()
                        .id(("sb-folder", i))
                        .w_full()
                        .h(32.0)
                        .px(8.0)
                        .gap(6.0)
                        .items_center()
                        .rounded(6.0)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_ft.update(app, |this, tcx| {
                                toggle_folder_expanded(this, fid, is_first_folder);
                                tcx.notify();
                            });
                        })
                        .child(if expanded {
                            icons::chevron_down(11.0, theme.kit.text_muted)
                        } else {
                            icons::chevron_right(11.0, theme.kit.text_muted)
                        })
                        .child(icons::folder_color(15.0))
                        .child(
                            text(truncate_sidebar_title(&doc.title, 13))
                                .size(13.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        ),
                );
                if expanded {
                    for (ci, child) in view
                        .snapshot
                        .docs
                        .iter()
                        .filter(|c| !c.trashed && c.parent_id == Some(doc.id))
                        .enumerate()
                    {
                        let cid = child.id;
                        let active = is_doc_active(view, cid);
                        let e_open = entity.clone();
                        docs_col = docs_col.child(
                            h_flex()
                                .id(("sb-child", i * 50 + ci))
                                .w_full()
                                .h(32.0)
                                .pl(28.0)
                                .pr(8.0)
                                .gap(7.0)
                                .items_center()
                                .rounded(6.0)
                                .cursor_pointer()
                                .when(active, |d| d.bg(theme.active_bg))
                                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                                .on_click(move |_, _, app| {
                                    e_open.update(app, |this, tcx| {
                                        this.open_doc(cid, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::file_kind(&child.kind, 14.0))
                                .child(
                                    text(truncate_sidebar_title(&child.title, 13))
                                        .size(13.0)
                                        .weight(if active { 600 } else { 400 })
                                        .color(if active {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.text_primary
                                        }),
                                ),
                        );
                    }
                }
            } else {
                let did = doc.id;
                let active = is_doc_active(view, did);
                let e_open = entity.clone();
                docs_col = docs_col.child(
                    h_flex()
                        .id(("sb-doc", i))
                        .w_full()
                        .h(32.0)
                        .px(10.0)
                        .gap(7.0)
                        .items_center()
                        .rounded(6.0)
                        .cursor_pointer()
                        .when(active, |d| d.bg(theme.active_bg))
                        .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                        .on_click(move |_, _, app| {
                            e_open.update(app, |this, tcx| {
                                this.open_doc(did, tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::file_kind(&doc.kind, 14.0))
                        .child(
                            text(truncate_sidebar_title(&doc.title, 14))
                                .size(13.0)
                                .weight(if active { 600 } else { 400 })
                                .color(if active {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_primary
                                }),
                        ),
                );
            }
        }
    }

    // Quick-access Enterprise / Survey / Security / Upload Queue section
    let tools_col = v_flex()
        .w_full()
        .gap(2.0)
        .pt(12.0)
        .child(
            div().w_full().px(8.0).py(4.0).child(
                text(t(locale, "shell.suite_tools"))
                    .size(12.0)
                    .weight(500)
                    .color(theme.kit.text_muted),
            ),
        )
        .child(
            h_flex()
                .id("sb-survey-btn")
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(view.admin_extras.survey_modal_open, |d| d.bg(theme.active_bg))
                .when(!view.admin_extras.survey_modal_open, |d| {
                    d.hover(|s| s.bg(theme.hover_bg))
                })
                .on_click(move |_, _, app| {
                    e_survey.update(app, |this, tcx| {
                        this.mobile_drawer_open = false;
                        this.admin_extras.survey_modal_open = true;
                        tcx.notify();
                    });
                })
                .child(icons::bullet_list(14.0, theme.kit.accent))
                .child(
                    text(t(locale, "shell.survey_entry"))
                        .size(13.0)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .id("sb-security-btn")
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(view.admin_extras.security_modal_open, |d| {
                    d.bg(theme.active_bg)
                })
                .when(!view.admin_extras.security_modal_open, |d| {
                    d.hover(|s| s.bg(theme.hover_bg))
                })
                .on_click(move |_, _, app| {
                    e_sec.update(app, |this, tcx| {
                        this.mobile_drawer_open = false;
                        this.admin_extras.security_modal_open = true;
                        tcx.notify();
                    });
                })
                .child(icons::lock(true, 14.0, theme.kit.text_secondary))
                .child(
                    text(t(locale, "shell.security_entry"))
                        .size(13.0)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .id("sb-upload-btn")
                .w_full()
                .h(32.0)
                .px(10.0)
                .justify_between()
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(view.admin_extras.upload_drawer_open, |d| {
                    d.bg(theme.active_bg)
                })
                .when(!view.admin_extras.upload_drawer_open, |d| {
                    d.hover(|s| s.bg(theme.hover_bg))
                })
                .on_click(move |_, _, app| {
                    e_upload.update(app, |this, tcx| {
                        this.mobile_drawer_open = false;
                        this.admin_extras.upload_drawer_open =
                            !this.admin_extras.upload_drawer_open;
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(icons::upload_glyph(14.0))
                        .child(
                            text(t(locale, "shell.uploads_entry"))
                                .size(13.0)
                                .color(theme.kit.text_primary),
                        ),
                )
                .when(active_uploads > 0, |d| {
                    d.child(
                        Badge::new("sb-upload-cnt", format!("{active_uploads}"))
                            .variant(BadgeVariant::Accent)
                            .theme(theme.kit),
                    )
                }),
        );

    let scroll_body = div().w_full().flex_1().min_h(0.0).child(
        VScroll::new(
            "sb-scroll-viewport",
            view.sidebar_scroll_y,
            v_flex()
                .w_full()
                .px(10.0)
                .pt(12.0)
                .pb(12.0)
                .child(nav_col)
                .child(tools_col)
                .child(pinned_col)
                .child(docs_col),
        )
        .theme(theme.kit)
        .on_scroll(move |dy, max_s, _, app| {
            e_scroll.update(app, |this, tcx| {
                this.scroll_sidebar_clamped(dy, max_s);
                tcx.notify();
            });
        }),
    );

    let footer = v_flex().w_full().child(div().w_full().h(1.0).bg(theme.kit.border)).child(
        h_flex()
            .w_full()
            .h(50.0)
            .px(10.0)
            .items_center()
            .justify_between()
            .child(
                h_flex()
                    .id("sb-account-btn")
                    .flex_1()
                    .px(6.0)
                    .py(4.0)
                    .gap(8.0)
                    .items_center()
                    .rounded(6.0)
                    .hover(|s| s.bg(theme.hover_bg))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_acc.update(app, |this, tcx| {
                            this.account_menu_open = !this.account_menu_open;
                            tcx.notify();
                        });
                    })
                    .child(
                        Avatar::new(
                            "sb-user-av",
                            view.snapshot.user.initials.clone(),
                            view.snapshot.user.name.clone(),
                        )
                        .size(26.0)
                        .background(theme.kit.accent)
                        .theme(theme.kit),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .child(
                                text(view.snapshot.user.name.clone())
                                    .size(13.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                text(view.active_workspace_name().to_string())
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            ),
                    )
                    .child(icons::chevron_down(12.0, theme.kit.text_muted)),
            )
            .child(
                h_flex()
                    .gap(3.0)
                    .items_center()
                    .child(
                        h_flex()
                            .id("sb-lang-btn")
                            .px(6.0)
                            .h(26.0)
                            .items_center()
                            .rounded(6.0)
                            .cursor_pointer()
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                            .on_click(move |_, _, app| {
                                e_lang.update(app, |this, tcx| {
                                    this.admin_extras.toggle_locale();
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(locale.switch_label())
                                    .size(10.5)
                                    .weight(600)
                                    .color(theme.kit.accent),
                            ),
                    )
                    .child(icons::icon_button(
                        "sb-theme-btn",
                        if matches!(
                            view.theme_mode,
                            ThemeMode::Dark | ThemeMode::HighContrastDark
                        ) {
                            icons::sun(15.0, theme.kit.text_secondary)
                        } else {
                            icons::moon(15.0, theme.kit.text_secondary)
                        },
                        28.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_theme.update(app, |this, tcx| {
                                this.cycle_theme();
                                tcx.notify();
                            });
                        },
                    ))
                    .child(
                        h_flex()
                            .id("sb-srv-btn")
                            .px(6.0)
                            .h(26.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(6.0)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.hover_bg))
                            .on_click(move |_, _, app| {
                                e_srv.update(app, |this, tcx| {
                                    this.server_dialog_open = true;
                                    tcx.notify();
                                });
                            })
                            .child(
                                div()
                                    .w(6.0)
                                    .h(6.0)
                                    .rounded(999.0)
                                    .bg(if view.server_connected {
                                        theme.peer_2
                                    } else {
                                        theme.kit.text_muted
                                    }),
                            )
                            .child(
                                text("API")
                                    .size(11.5)
                                    .weight(500)
                                    .color(theme.kit.text_secondary),
                            ),
                    ),
            ),
    );

    v_flex()
        .size_full()
        .when(view.titlebar_inset > 0.0, |d| {
            d.child(div().w_full().h(view.titlebar_inset))
        })
        .child(
            v_flex()
                .w_full()
                .px(12.0)
                .pt(10.0)
                .pb(8.0)
                .gap(10.0)
                .child(brand_row)
                .when(!is_mobile_drawer, |d| d.child(search_box)),
        )
        .child(scroll_body)
        .child(footer)
}

fn is_doc_active(view: &OpenLarkAppView, doc_id: u64) -> bool {
    match view.active_module {
        NavModule::Doc => view.active_doc_id == doc_id,
        NavModule::Sheet => view.active_sheet_doc_id == doc_id,
        NavModule::Base => view.active_base_doc_id == doc_id,
        NavModule::Slides => view.active_slides_doc_id == doc_id,
        NavModule::Whiteboard => view.active_board_doc_id == doc_id,
        _ => false,
    }
}

/// Top 56px Document/Editor header bar matching `apps/web/src/pages/doc-page.tsx` lines 2434-2519.
fn render_doc_top_header(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    always_show_drawer_btn: bool,
    extra_pl: f32,
    extra_pr: f32,
) -> Div {
    let locale = view.admin_extras.locale;
    let active_uploads = view.admin_extras.upload_queue.active_count();
    let e_drawer = entity.clone();
    let e_home = entity.clone();
    let e_star = entity.clone();
    let e_share = entity.clone();
    let e_search = entity.clone();
    let e_new = entity.clone();
    let e_ai = entity.clone();
    let e_comments = entity.clone();
    let e_lang = entity.clone();
    let e_sec = entity.clone();
    let e_upload = entity.clone();
    let search_focus = view.search_input.clone();
    let new_title_focus = view.new_title_input.clone();
    let show_expand_btn = always_show_drawer_btn || view.sidebar_collapsed;

    let active_meta = view.active_doc_meta();
    let active_id = active_meta.map(|d| d.id).unwrap_or(view.active_doc_id);
    let is_starred = active_meta.is_some_and(|d| d.starred);

    let mut peers = h_flex().gap(4.0).items_center();
    if !view.remote_peers.is_empty() {
        for (idx, rp) in view.remote_peers.iter().take(4).enumerate() {
            let bg = hex_color(&rp.color_hex, theme.kit.accent);
            let initials = if rp.initials.is_empty() {
                rp.name.chars().take(1).collect::<String>()
            } else {
                rp.initials.clone()
            };
            peers = peers.child(
                Avatar::new(("hdr-live-peer", idx), initials, rp.name.clone())
                    .size(26.0)
                    .background(bg)
                    .theme(theme.kit),
            );
        }
        peers = peers.child(
            div()
                .id("hdr-live-peer-count")
                .px(6.0)
                .h(20.0)
                .flex()
                .items_center()
                .rounded(10.0)
                .bg(theme.hover_bg)
                .child(
                    text(format!(
                        "{} {}",
                        view.remote_peers.len() + 1,
                        t(locale, "shell.peers_online")
                    ))
                    .size(11.0)
                    .color(theme.kit.text_secondary),
                ),
        );
    } else {
        for (idx, col) in view.snapshot.collaborators.iter().take(3).enumerate() {
            let bg = hex_color(&col.color_hex, theme.kit.accent);
            peers = peers.child(
                Avatar::new(("hdr-peer", idx), col.initials.clone(), col.name.clone())
                    .size(26.0)
                    .background(bg)
                    .theme(theme.kit),
            );
        }
    }

    h_flex()
        .id("openlark-top-header")
        .w_full()
        .h(56.0 + view.titlebar_inset)
        .pt(view.titlebar_inset)
        .pl(18.0 + extra_pl)
        .pr(18.0 + extra_pr)
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .when(show_expand_btn, |d| {
                    d.child(icons::icon_button(
                        "hdr-expand-sb",
                        icons::sidebar_fold(true, 16.0, theme.kit.text_secondary),
                        28.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_drawer.update(app, |this, tcx| {
                                if always_show_drawer_btn {
                                    this.mobile_drawer_open = !this.mobile_drawer_open;
                                } else {
                                    this.sidebar_collapsed = false;
                                }
                                tcx.notify();
                            });
                        },
                    ))
                })
                .child(
                    v_flex()
                        .gap(1.0)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    div()
                                        .id("hdr-ws-link")
                                        .px(4.0)
                                        .py(2.0)
                                        .rounded(4.0)
                                        .hover(|s| s.bg(theme.hover_bg))
                                        .cursor_pointer()
                                        .on_click(move |_, _, app| {
                                            e_home.update(app, |this, tcx| {
                                                this.switch_module(NavModule::Home);
                                                tcx.notify();
                                            });
                                        })
                                        .child(
                                            text(view.active_workspace_name().to_string())
                                                .size(13.0)
                                                .color(theme.kit.text_muted),
                                        ),
                                )
                                .child(icons::chevron_right(12.0, theme.kit.text_muted))
                                .child(icons::file_kind(
                                    active_meta.map(|d| d.kind.as_str()).unwrap_or("doc"),
                                    16.0,
                                ))
                                .child(
                                    text(view.current_breadcrumb())
                                        .size(13.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(icons::icon_button(
                                    "hdr-doc-star",
                                    icons::star(is_starred, 15.0, theme.kit.text_muted),
                                    26.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_star.update(app, |this, tcx| {
                                            this.toggle_star(active_id, tcx);
                                            tcx.notify();
                                        });
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .gap(5.0)
                                .items_center()
                                .child(
                                    div()
                                        .w(6.0)
                                        .h(6.0)
                                        .rounded(3.0)
                                        .bg(if view.live_sync_status == "同步中..." || view.live_sync_status == "重连中..." {
                                            theme.kit.warning
                                        } else if view.server_connected {
                                            theme.peer_2
                                        } else {
                                            theme.kit.text_muted
                                        }),
                                )
                                .child(
                                    text(if view.doc_locked {
                                        t(locale, "common.locked").to_string()
                                    } else if view.server_connected {
                                        view.live_sync_status.clone()
                                    } else {
                                        t(locale, "common.saved").to_string()
                                    })
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                                ),
                        ),
                ),
        )
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(
                    h_flex()
                        .id("hdr-lang-btn")
                        .h(28.0)
                        .px(8.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_lang.update(app, |this, tcx| {
                                this.admin_extras.toggle_locale();
                                tcx.notify();
                            });
                        })
                        .child(
                            text(locale.switch_label())
                                .size(11.5)
                                .weight(600)
                                .color(theme.kit.accent),
                        ),
                )
                .child(
                    h_flex()
                        .id("hdr-upload-btn")
                        .h(28.0)
                        .px(8.0)
                        .gap(4.0)
                        .items_center()
                        .rounded(6.0)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_upload.update(app, |this, tcx| {
                                this.admin_extras.upload_drawer_open =
                                    !this.admin_extras.upload_drawer_open;
                                tcx.notify();
                            });
                        })
                        .child(icons::upload_glyph(13.0))
                        .child(
                            text(format!("{active_uploads}"))
                                .size(11.5)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(icons::icon_button(
                    "hdr-security-btn",
                    icons::lock(true, 14.0, theme.kit.text_secondary),
                    28.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_sec.update(app, |this, tcx| {
                            this.admin_extras.security_modal_open = true;
                            tcx.notify();
                        });
                    },
                ))
                .child(
                    Button::new("hdr-share-btn", t(locale, "common.share"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_share.update(app, |this, tcx| {
                                this.share_drawer_open = !this.share_drawer_open;
                                this.ai_drawer_open = false;
                                tcx.notify();
                            });
                        }),
                )
                .child(icons::icon_button(
                    "hdr-search-btn",
                    icons::search(15.0, theme.kit.text_secondary),
                    28.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        let fh = search_focus.read(app).focus_handle().clone();
                        e_search.update(app, |this, tcx| {
                            this.search_open = true;
                            tcx.notify();
                        });
                        win.focus(&fh);
                    },
                ))
                .child(icons::icon_button(
                    "hdr-new-btn",
                    icons::add(15.0, theme.kit.text_secondary),
                    28.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        let fh = new_title_focus.read(app).focus_handle().clone();
                        e_new.update(app, |this, tcx| {
                            this.create_dialog_open = true;
                            tcx.notify();
                        });
                        win.focus(&fh);
                    },
                ))
                .child(
                    h_flex()
                        .id("hdr-ai-btn")
                        .h(28.0)
                        .px(9.0)
                        .gap(5.0)
                        .items_center()
                        .rounded(6.0)
                        .cursor_pointer()
                        .when(view.ai_drawer_open, |d| d.bg(theme.active_bg))
                        .when(!view.ai_drawer_open, |d| d.hover(|s| s.bg(theme.hover_bg)))
                        .on_click(move |_, _, app| {
                            e_ai.update(app, |this, tcx| {
                                this.ai_drawer_open = !this.ai_drawer_open;
                                this.share_drawer_open = false;
                                tcx.notify();
                            });
                        })
                        .child(icons::sparkles(14.0, theme.kit.accent))
                        .child(
                            text("AI")
                                .size(12.5)
                                .weight(500)
                                .color(if view.ai_drawer_open {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_primary
                                }),
                        ),
                )
                .when(view.active_module == NavModule::Doc, |d| {
                    d.child(
                        h_flex()
                            .id("hdr-comments-btn")
                            .h(28.0)
                            .px(9.0)
                            .gap(5.0)
                            .items_center()
                            .rounded(6.0)
                            .cursor_pointer()
                            .when(view.doc_comments_open, |d| d.bg(theme.active_bg))
                            .when(!view.doc_comments_open, |d| {
                                d.hover(|s| s.bg(theme.hover_bg))
                            })
                            .on_click(move |_, _, app| {
                                e_comments.update(app, |this, tcx| {
                                    this.doc_comments_open = !this.doc_comments_open;
                                    tcx.notify();
                                });
                            })
                            .child(icons::comment(
                                13.0,
                                if view.doc_comments_open {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                },
                            ))
                            .child(
                                text(t(locale, "shell.comments"))
                                    .size(12.5)
                                    .weight(500)
                                    .color(if view.doc_comments_open {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_primary
                                    }),
                            ),
                    )
                })
                .when(profile.viewport_width >= 820.0, |d| d.child(peers)),
        )
}

fn render_mobile_header(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    drawer_btn_id: &'static str,
) -> Div {
    let dm = window.display_metrics();
    let sa = dm.effective_safe_area();
    let (vw, _) = window.viewport_size();
    let (lead_occ, trail_occ) = dm.top_occlusion_insets(vw, 52.0);
    let extra_pl = (lead_occ - sa.left).max(0.0);
    let extra_pr = (trail_occ - sa.right).max(0.0);

    let locale = view.admin_extras.locale;
    let e_drawer = entity.clone();
    let e_search = entity.clone();
    let e_create = entity.clone();
    let e_lang = entity;
    let search_focus = view.search_input.clone();
    let new_title_focus = view.new_title_input.clone();

    let hdr_title = if is_editor_module(view.active_module) {
        view.current_breadcrumb()
    } else {
        nav_label(locale, view.active_module).to_string()
    };

    h_flex()
        .id("mobile-header")
        .w_full()
        .h(52.0)
        .pl(12.0 + extra_pl)
        .pr(12.0 + extra_pr)
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .gap(10.0)
                .items_center()
                .child(icons::icon_button(
                    drawer_btn_id,
                    icons::sidebar_fold(true, 18.0, theme.kit.text_secondary),
                    32.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_drawer.update(app, |this, tcx| {
                            this.mobile_drawer_open = !this.mobile_drawer_open;
                            tcx.notify();
                        });
                    },
                ))
                .child(
                    text(hdr_title)
                        .size(16.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                ),
        )
        .child(
            h_flex()
                .gap(6.0)
                .items_center()
                .child(
                    h_flex()
                        .id("mob-lang-btn")
                        .h(28.0)
                        .px(7.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_lang.update(app, |this, tcx| {
                                this.admin_extras.toggle_locale();
                                tcx.notify();
                            });
                        })
                        .child(
                            text(locale.switch_label())
                                .size(11.0)
                                .weight(600)
                                .color(theme.kit.accent),
                        ),
                )
                .child(icons::icon_button(
                    "mob-search",
                    icons::search(17.0, theme.kit.text_secondary),
                    32.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        let fh = search_focus.read(app).focus_handle().clone();
                        e_search.update(app, |this, tcx| {
                            this.search_open = true;
                            tcx.notify();
                        });
                        win.focus(&fh);
                    },
                ))
                .child(icons::icon_button(
                    "mob-add",
                    icons::add(17.0, theme.kit.text_secondary),
                    32.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        let fh = new_title_focus.read(app).focus_handle().clone();
                        e_create.update(app, |this, tcx| {
                            this.create_dialog_open = true;
                            tcx.notify();
                        });
                        win.focus(&fh);
                    },
                )),
        )
}

fn render_mobile_tabs(
    active_module: NavModule,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    placement: AccessoryPlacement,
) -> Div {
    let is_rail = matches!(
        placement,
        AccessoryPlacement::LeadingRail | AccessoryPlacement::TrailingRail
    );

    let mut bar = if is_rail {
        v_flex()
            .id("mobile-side-tabs")
            .size_full()
            .py(8.0)
            .px(4.0)
            .items_center()
            .justify_around()
            .gap(6.0)
            .bg(theme.canvas_bg)
    } else {
        h_flex()
            .id("mobile-bottom-tabs")
            .w_full()
            .h(60.0)
            .px(6.0)
            .items_center()
            .justify_around()
            .bg(theme.canvas_bg)
    };

    for (idx, m) in NavModule::MOBILE_TABS.iter().copied().enumerate() {
        let active = active_module == m;
        let e_tab = entity.clone();
        bar = bar.child(
            v_flex()
                .id(("mob-tab", idx))
                .when(is_rail, |d| d.w_full().h(60.0).rounded(10.0))
                .when(!is_rail, |d| d.flex_1().h(48.0).rounded(8.0))
                .items_center()
                .justify_center()
                .gap(2.0)
                .cursor_pointer()
                .when(active, |d| d.bg(theme.active_bg))
                .on_click(move |_, _, app| {
                    e_tab.update(app, |this, tcx| {
                        if m == NavModule::Ai {
                            this.workspace_ai_open = true;
                        } else {
                            this.switch_module(m);
                        }
                        tcx.notify();
                    });
                })
                .child(icons::nav_icon(
                    m,
                    18.0,
                    if active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    },
                ))
                .child(
                    text(nav_short_label(locale, m))
                        .size(if is_rail { 10.5 } else { 11.0 })
                        .weight(if active { 700 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    let e_more = entity;
    bar.child(
        v_flex()
            .id("mob-tab-more")
            .when(is_rail, |d| d.w_full().h(60.0).rounded(10.0))
            .when(!is_rail, |d| d.flex_1().h(48.0).rounded(8.0))
            .items_center()
            .justify_center()
            .gap(2.0)
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_more.update(app, |this, tcx| {
                    this.mobile_more_sheet_open = true;
                    tcx.notify();
                });
            })
            .child(icons::more(18.0, theme.kit.text_secondary))
            .child(
                text(t(locale, "common.more"))
                    .size(if is_rail { 10.5 } else { 11.0 })
                    .color(theme.kit.text_secondary),
            ),
    )
}

fn render_mobile_more_menu(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let e_doc = entity.clone();
    let e_sheet = entity.clone();
    let e_base = entity.clone();
    let e_slides = entity.clone();
    let e_board = entity.clone();
    let e_design = entity.clone();
    let e_survey = entity.clone();
    let e_sec = entity;

    v_flex().w_full().gap(10.0).child(
        h_flex()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .child(
                Button::new("mob-go-doc", nav_label(locale, NavModule::Doc))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_doc.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Doc);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-sheet", nav_label(locale, NavModule::Sheet))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_sheet.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Sheet);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-base", nav_label(locale, NavModule::Base))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_base.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Base);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-slides", nav_label(locale, NavModule::Slides))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_slides.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Slides);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-board", nav_label(locale, NavModule::Whiteboard))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_board.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Whiteboard);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-design", nav_label(locale, NavModule::Design))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_design.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.switch_module(NavModule::Design);
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-survey", t(locale, "shell.survey_entry"))
                    .outline()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_survey.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.admin_extras.survey_modal_open = true;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("mob-go-security", t(locale, "shell.security_entry"))
                    .outline()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_sec.update(app, |this, tcx| {
                            this.mobile_more_sheet_open = false;
                            this.admin_extras.security_modal_open = true;
                            tcx.notify();
                        });
                    }),
            ),
    )
}
