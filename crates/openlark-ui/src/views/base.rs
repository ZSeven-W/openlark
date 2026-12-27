use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{CursorStyle, Length};

use openlark_core::model::{BaseRecord, BaseStatus, BaseTable};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{BaseViewMode, OpenLarkAppView};
use crate::caret_text::CaretTextLine;
use crate::icons;
use crate::text_wrap::wrapped_text;
use crate::theme::OpenLarkTheme;
use crate::views::base_views::{self, BaseGroupField};

/// Edge-to-edge Bitable (多维表格) view matching `apps/web/src/pages/base-page.tsx`
/// and `apps/web/src/pages/base/{view-tabs,grid,kanban,dashboard}.tsx`, with live
/// inline cell editing, priority cycling, status filtering, and sorting.
pub fn render_base_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let table = view
        .snapshot
        .bases
        .iter()
        .find(|b| b.doc_id == view.active_base_doc_id)
        .or_else(|| view.snapshot.bases.first());

    let Some(table) = table else {
        return v_flex()
            .id("base-view")
            .size_full()
            .items_center()
            .justify_center()
            .bg(theme.canvas_bg)
            .gap(8.0)
            .child(icons::base_color(28.0))
            .child(
                text("暂无多维表格")
                    .size(14.0)
                    .weight(500)
                    .color(theme.kit.text_muted),
            );
    };

    let dark = is_dark(theme);
    let compact = profile.mode == LayoutMode::Compact;

    let visible = compute_visible_records(table, view.base_status_filter, view.base_sort_mode);

    let total_count = table.records.len();
    let visible_count = visible.len();
    let done_count = table
        .records
        .iter()
        .filter(|r| r.done || r.status == BaseStatus::Done)
        .count();
    let visible_days: usize = visible.iter().map(|r| r.estimate_days as usize).sum();
    let completion_pct: usize = (done_count * 100).checked_div(total_count).unwrap_or(0);

    let table_tabs_bar = base_views::render_table_tabs_bar(view, theme, entity.clone());
    let view_bar = render_view_switcher_bar(view, table, compact, dark, theme, entity.clone());
    let sub_toolbar = render_action_sub_toolbar(
        view,
        done_count,
        total_count,
        visible_count,
        completion_pct,
        compact,
        dark,
        theme,
        entity.clone(),
    );

    let e_key = entity.clone();
    let e_scroll = entity.clone();

    let mut root = v_flex()
        .id("base-view")
        .relative()
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .track_focus(&view.base_edit_focus)
        .when(view.base_edit_cell.is_some(), |d| {
            d.a11y_role(jian_ui::accesskit::Role::TextInput)
        })
        .on_key_down(move |ev, _, app| {
            let mut handled = false;
            e_key.update(app, |this, tcx| {
                if this.handle_base_edit_key(
                    &ev.keystroke.key,
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                ) {
                    handled = true;
                    tcx.notify();
                }
            });
            handled
        })
        .child(table_tabs_bar)
        .child(div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border))
        .child(view_bar)
        .child(div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border))
        .child(sub_toolbar)
        .child(div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border));

    let main_pane: Div = match view.base_mode {
        BaseViewMode::Grid => {
            let show_medium = profile.mode != LayoutMode::Compact;
            let show_expanded = profile.mode == LayoutMode::Expanded;
            let row_h = match theme.kit.density {
                Density::Compact => 32.0,
                Density::Default => 38.0,
                Density::Touch => 44.0,
            };

            let sticky_header = render_grid_header(
                view,
                show_medium,
                show_expanded,
                theme,
                entity.clone(),
            );
            let grid_rows = if view.base_extras.group_primary.is_some() {
                base_views::render_multilevel_grouped_grid(
                    view,
                    table,
                    &visible,
                    dark,
                    theme,
                    entity.clone(),
                )
            } else {
                render_grid_body(
                    view,
                    &visible,
                    show_medium,
                    show_expanded,
                    row_h,
                    dark,
                    theme,
                    entity.clone(),
                )
            };
            let summary_bar = render_grid_summary_bar(
                visible_count,
                total_count,
                done_count,
                visible_days,
                completion_pct,
                table.revision,
                view.base_status_filter.is_some(),
                compact,
                theme,
            );

            let e_scroll_grid = e_scroll.clone();
            v_flex()
                .flex_1()
                .h_full()
                .min_w(0.0)
                .overflow_hidden()
                .when(view.base_extras.group_primary.is_none(), |d| {
                    d.child(sticky_header)
                        .child(div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border))
                })
                .child(
                    div().w_full().flex_1().min_h(0.0).child(
                        VScroll::new("base-grid-scroll", view.main_scroll_y, grid_rows)
                            .bg(theme.canvas_bg)
                            .theme(theme.kit)
                            .on_scroll(move |dy, max_s, _, app| {
                                e_scroll_grid.update(app, |this, tcx| {
                                    this.scroll_main_clamped(dy, max_s);
                                    tcx.notify();
                                });
                            }),
                    ),
                )
                .child(div().w_full().h(1.0).flex_shrink_0().bg(theme.kit.border))
                .child(summary_bar)
        }
        BaseViewMode::Kanban => {
            let kanban_body = render_kanban(view, &visible, profile, dark, theme, entity.clone());
            let e_scroll_kb = e_scroll.clone();
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-kanban-scroll", view.main_scroll_y, kanban_body)
                    .bg(theme.canvas_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll_kb.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Dashboard => {
            let dash_body = render_dashboard(table, profile, dark, theme, entity.clone());
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-dashboard-scroll", view.main_scroll_y, dash_body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Gallery => {
            let body = base_views::render_gallery_view(
                view,
                &visible,
                profile,
                dark,
                theme,
                entity.clone(),
            );
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-gallery-scroll", view.main_scroll_y, body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Calendar => {
            let body =
                base_views::render_calendar_view(view, &visible, dark, theme, entity.clone());
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-calendar-scroll", view.main_scroll_y, body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Gantt => {
            let body = base_views::render_gantt_view(view, &visible, dark, theme, entity.clone());
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-gantt-scroll", view.main_scroll_y, body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Hierarchy => {
            let body =
                base_views::render_hierarchy_view(view, &visible, dark, theme, entity.clone());
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-hierarchy-scroll", view.main_scroll_y, body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
        BaseViewMode::Form => {
            let body = base_views::render_form_view(view, table, dark, theme, entity.clone());
            div().flex_1().h_full().min_w(0.0).min_h(0.0).child(
                VScroll::new("base-form-scroll", view.main_scroll_y, body)
                    .bg(theme.sidebar_bg)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.scroll_main_clamped(dy, max_s);
                            tcx.notify();
                        });
                    }),
            )
        }
    };

    let mut content_row = h_flex()
        .w_full()
        .flex_1()
        .min_h(0.0)
        .overflow_hidden()
        .child(main_pane);

    if view.base_extras.automation_panel_open {
        content_row = content_row.child(base_views::render_automation_panel(
            view,
            theme,
            entity.clone(),
        ));
    }
    if view.base_extras.rbac_panel_open {
        content_row = content_row.child(base_views::render_rbac_panel(view, theme, entity.clone()));
    }

    root = root.child(content_row);

    if view.base_extras.field_config_open {
        root = root.child(base_views::render_field_config_modal(
            view,
            table,
            theme,
            entity.clone(),
        ));
    }

    root
}

fn compute_visible_records(
    table: &BaseTable,
    status_filter: Option<BaseStatus>,
    sort_mode: u8,
) -> Vec<&BaseRecord> {
    let mut rows: Vec<&BaseRecord> = table
        .records
        .iter()
        .filter(|r| match status_filter {
            Some(st) => r.status == st,
            None => true,
        })
        .collect();

    match sort_mode {
        1 => rows.sort_by(|a, b| {
            priority_rank(&a.priority)
                .cmp(&priority_rank(&b.priority))
                .then_with(|| a.id.cmp(&b.id))
        }),
        2 => rows.sort_by(|a, b| {
            a.due_date
                .cmp(&b.due_date)
                .then_with(|| a.id.cmp(&b.id))
        }),
        3 => rows.sort_by(|a, b| {
            a.estimate_days
                .cmp(&b.estimate_days)
                .then_with(|| a.id.cmp(&b.id))
        }),
        _ => {}
    }

    rows
}

fn sort_mode_label(sort_mode: u8) -> &'static str {
    match sort_mode {
        1 => "优先级",
        2 => "截止日期",
        3 => "估时",
        _ => "默认",
    }
}

fn is_editing_cell(view: &OpenLarkAppView, record_id: u64, field: &str) -> bool {
    matches!(&view.base_edit_cell, Some((id, f)) if *id == record_id && f == field)
}

fn last_added_visible_index(view: &OpenLarkAppView) -> Option<(usize, u64)> {
    let table = view
        .snapshot
        .bases
        .iter()
        .find(|b| b.doc_id == view.active_base_doc_id)
        .or_else(|| view.snapshot.bases.first())?;
    let new_id = table.records.last()?.id;
    let visible = compute_visible_records(table, view.base_status_filter, view.base_sort_mode);
    let vis_idx = visible
        .iter()
        .position(|r| r.id == new_id)
        .unwrap_or_else(|| visible.len().saturating_sub(1));
    Some((vis_idx, new_id))
}

// ── Top View Switcher Bar (40px, #F5F6F7) ────────────────────────────────────────────

fn render_view_switcher_bar(
    view: &OpenLarkAppView,
    table: &BaseTable,
    compact: bool,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add_enter = entity.clone();
    let e_add_btn = entity.clone();
    let new_title_inp_enter = view.base_new_title_input.clone();
    let new_title_inp_btn = view.base_new_title_input.clone();

    let count_pill_bg = if dark {
        Color::rgb_u8(42, 46, 52)
    } else {
        Color::rgb_u8(232, 234, 238)
    };

    let mut compact_kit = theme.kit;
    compact_kit.density = Density::Compact;

    let tabs_spec: [(BaseViewMode, &str, usize); 8] = [
        (BaseViewMode::Grid, "表格", 0),
        (BaseViewMode::Kanban, "看板", 1),
        (BaseViewMode::Dashboard, "仪表盘", 2),
        (BaseViewMode::Gallery, "画册", 3),
        (BaseViewMode::Calendar, "日历", 4),
        (BaseViewMode::Gantt, "甘特", 5),
        (BaseViewMode::Hierarchy, "层级", 6),
        (BaseViewMode::Form, "表单", 7),
    ];

    let mut tab_strip = h_flex().h_full().items_end().gap(2.0);
    for (mode, label, idx) in tabs_spec {
        let active = view.base_mode == mode;
        let e_tab = entity.clone();
        let icon_color = if active {
            theme.kit.accent
        } else {
            theme.kit.text_secondary
        };
        let tab_icon = match mode {
            BaseViewMode::Grid => icons::list_view(13.0, icon_color),
            BaseViewMode::Kanban => icons::grid_view(13.0, icon_color),
            BaseViewMode::Dashboard => icons::outline(13.0, icon_color),
            BaseViewMode::Gallery => icons::grid_view(13.0, icon_color),
            BaseViewMode::Calendar => icons::clock(13.0, icon_color),
            BaseViewMode::Gantt => icons::bullet_list(13.0, icon_color),
            BaseViewMode::Hierarchy => icons::outline(13.0, icon_color),
            BaseViewMode::Form => icons::edit(13.0, icon_color),
        };

        let tab_el = v_flex()
            .id(("base-view-tab", idx))
            .h(33.0)
            .flex_shrink_0()
            .rounded_corners([6.0, 6.0, 0.0, 0.0])
            .overflow_hidden()
            .cursor_pointer()
            .bg(if active {
                theme.canvas_bg
            } else {
                Color::TRANSPARENT
            })
            .hover(move |s| {
                if active {
                    s.bg(theme.canvas_bg)
                } else {
                    s.bg(theme.hover_bg)
                }
            })
            .on_click(move |_, _, app| {
                e_tab.update(app, |this, tcx| {
                    this.commit_base_inline_edit();
                    this.base_mode = mode;
                    this.main_scroll_y = 0.0;
                    tcx.notify();
                });
            })
            .child(div().w_full().h(2.0).bg(if active {
                theme.kit.accent
            } else {
                Color::TRANSPARENT
            }))
            .child(
                h_flex()
                    .flex_1()
                    .items_center()
                    .when(active, |d| d.child(div().w(1.0).h_full().bg(theme.kit.border)))
                    .child(
                        h_flex()
                            .h_full()
                            .px(if compact { 8.0 } else { 11.0 })
                            .gap(5.0)
                            .items_center()
                            .child(tab_icon)
                            .child(
                                text(label)
                                    .size(12.5)
                                    .weight(if active { 600 } else { 500 })
                                    .color(if active {
                                        theme.kit.text_primary
                                    } else {
                                        theme.kit.text_secondary
                                    }),
                            ),
                    )
                    .when(active, |d| d.child(div().w(1.0).h_full().bg(theme.kit.border))),
            );

        tab_strip = tab_strip.child(tab_el);
    }

    h_flex()
        .id("base-view-bar")
        .w_full()
        .h(36.0)
        .flex_shrink_0()
        .px(12.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .h_full()
                .items_center()
                .gap(8.0)
                .child(
                    h_flex()
                        .h_full()
                        .items_center()
                        .gap(6.0)
                        .flex_shrink_0()
                        .child(icons::base_color(16.0))
                        .child(
                            text(table.name.clone())
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .when(!compact, |d| {
                            d.child(
                                h_flex()
                                    .px(6.0)
                                    .py(1.5)
                                    .rounded_full()
                                    .bg(count_pill_bg)
                                    .items_center()
                                    .child(
                                        text(format!("{} 条", table.records.len()))
                                            .size(11.0)
                                            .weight(500)
                                            .color(theme.kit.text_secondary),
                                    ),
                            )
                        }),
                )
                .child(div().w(1.0).h(16.0).flex_shrink_0().bg(theme.kit.border))
                .child(tab_strip),
        )
        .child(
            h_flex()
                .h_full()
                .items_center()
                .gap(6.0)
                .flex_shrink_0()
                .when(!compact, |d| {
                    d.child(
                        div()
                            .w(184.0)
                            .on_key_down(move |ev, _, app| {
                                if ev.keystroke.key == "enter" {
                                    let t = new_title_inp_enter.read(app).value().to_string();
                                    e_add_enter.update(app, |this, tcx| {
                                        this.commit_base_inline_edit();
                                        if let Some(st) = this.base_status_filter {
                                            if st != BaseStatus::Todo {
                                                this.base_status_filter = None;
                                            }
                                        }
                                        this.add_base_record_with_title(&t, tcx);
                                        if let Some((vis_idx, _)) =
                                            last_added_visible_index(this)
                                        {
                                            this.selected_base_row = vis_idx;
                                        }
                                        tcx.notify();
                                    });
                                    true
                                } else {
                                    false
                                }
                            })
                            .child(
                                Input::new("base-new-title-input", view.base_new_title_input.clone())
                                    .theme(compact_kit),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .id("base-add-btn")
                        .h(28.0)
                        .px(10.0)
                        .gap(5.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .bg(theme.kit.accent)
                        .hover(|s| s.bg(theme.kit.accent_hover))
                        .cursor_pointer()
                        .on_click(move |_, win, app| {
                            let t = new_title_inp_btn.read(app).value().to_string();
                            let was_empty = t.trim().is_empty();
                            e_add_btn.update(app, |this, tcx| {
                                this.commit_base_inline_edit();
                                if let Some(st) = this.base_status_filter {
                                    if st != BaseStatus::Todo {
                                        this.base_status_filter = None;
                                    }
                                }
                                this.add_base_record_with_title(&t, tcx);
                                if let Some((vis_idx, new_id)) = last_added_visible_index(this) {
                                    this.selected_base_row = vis_idx;
                                    if was_empty && this.base_mode != BaseViewMode::Dashboard {
                                        this.start_edit_base_cell(new_id, "title", Some(win));
                                    }
                                }
                                tcx.notify();
                            });
                        })
                        .child(icons::add(12.0, Color::WHITE))
                        .child(
                            text(if compact { "新增" } else { "新增记录" })
                                .size(12.0)
                                .weight(600)
                                .color(Color::WHITE),
                        ),
                ),
        )
}

// ── Action Sub-Toolbar (36px, #FFFFFF) ───────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
fn render_action_sub_toolbar(
    view: &OpenLarkAppView,
    done_count: usize,
    total_count: usize,
    visible_count: usize,
    completion_pct: usize,
    compact: bool,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_filter = entity.clone();
    let e_group = entity.clone();
    let e_group2 = entity.clone();
    let e_sort = entity.clone();
    let e_fields = entity.clone();
    let e_auto = entity.clone();
    let e_rbac = entity.clone();
    let e_height = entity.clone();
    let e_undo = entity.clone();
    let e_redo = entity.clone();

    let can_undo = view.can_undo_active();
    let can_redo = view.can_redo_active();

    let filter_active = view.base_status_filter.is_some();
    let filter_label = match view.base_status_filter {
        Some(st) => format!("筛选·{}", st.label()),
        None => "筛选".to_string(),
    };
    let sort_active = view.base_sort_mode != 0;
    let sort_label = if sort_active {
        format!("排序·{}", sort_mode_label(view.base_sort_mode))
    } else {
        "排序·默认".to_string()
    };

    let group_active = view.base_extras.group_primary.is_some();
    let group_label = match (
        view.base_extras.group_primary,
        view.base_extras.group_secondary,
    ) {
        (Some(p), Some(s)) => format!("分组·{}/{}", p.label(), s.label()),
        (Some(p), None) => format!("分组·{}", p.label()),
        _ => "分组".to_string(),
    };
    let fields_open = view.base_extras.field_config_open;
    let auto_open = view.base_extras.automation_panel_open;
    let rbac_open = view.base_extras.rbac_panel_open;
    let density_label = match theme.kit.density {
        Density::Compact => "紧凑",
        Density::Default => "标准",
        Density::Touch => "宽松",
    };

    let pct_bg = if dark {
        Color::rgb_u8(22, 68, 36)
    } else {
        Color::rgb_u8(227, 249, 229)
    };
    let pct_fg = if dark {
        Color::rgb_u8(118, 232, 146)
    } else {
        Color::rgb_u8(0, 148, 36)
    };

    let stats_text = if filter_active {
        format!("筛选 {visible_count} / 共 {total_count} · 已完成 {done_count}")
    } else {
        format!("已完成 {done_count} / 共 {total_count}")
    };

    h_flex()
        .id("base-sub-toolbar")
        .w_full()
        .h(32.0)
        .flex_shrink_0()
        .px(12.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .items_center()
                .gap(2.0)
                .child(crate::workbench::references::shortcuts::from_base(view,theme,entity))
                .child(toolbar_pill(
                    "base-tb-filter",
                    icons::search(
                        13.0,
                        if filter_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        },
                    ),
                    &filter_label,
                    filter_active,
                    theme,
                    move |_, _, app| {
                        e_filter.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.cycle_base_status_filter();
                            tcx.notify();
                        });
                    },
                ))
                .child(toolbar_pill(
                    "base-tb-group",
                    icons::grid_view(
                        13.0,
                        if group_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        },
                    ),
                    &group_label,
                    group_active,
                    theme,
                    move |_, _, app| {
                        e_group.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.base_extras.group_primary =
                                BaseGroupField::next_opt(this.base_extras.group_primary);
                            if this.base_extras.group_primary.is_none() {
                                this.base_extras.group_secondary = None;
                            }
                            this.base_mode = BaseViewMode::Grid;
                            this.main_scroll_y = 0.0;
                            tcx.notify();
                        });
                    },
                ))
                .when(group_active && !compact, |d| {
                    let sec_active = view.base_extras.group_secondary.is_some();
                    d.child(toolbar_pill(
                        "base-tb-group2",
                        icons::add(
                            12.0,
                            if sec_active {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            },
                        ),
                        if sec_active { "二级分组" } else { "+二级" },
                        sec_active,
                        theme,
                        move |_, _, app| {
                            e_group2.update(app, |this, tcx| {
                                let next = BaseGroupField::next_opt(this.base_extras.group_secondary);
                                this.base_extras.group_secondary = if next == this.base_extras.group_primary {
                                    BaseGroupField::next_opt(next)
                                } else {
                                    next
                                };
                                tcx.notify();
                            });
                        },
                    ))
                })
                .child(toolbar_pill(
                    "base-tb-sort",
                    icons::arrow_down(
                        13.0,
                        if sort_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        },
                    ),
                    &sort_label,
                    sort_active,
                    theme,
                    move |_, _, app| {
                        e_sort.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.cycle_base_sort_mode();
                            tcx.notify();
                        });
                    },
                ))
                .when(!compact, |d| {
                    d.child(div().w(1.0).h(14.0).mx(3.0).bg(theme.kit.border))
                        .child(toolbar_pill(
                            "base-tb-fields",
                            icons::settings(
                                13.0,
                                if fields_open {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                },
                            ),
                            "字段配置",
                            fields_open,
                            theme,
                            move |_, _, app| {
                                e_fields.update(app, |this, tcx| {
                                    this.commit_base_inline_edit();
                                    this.base_extras.field_config_open =
                                        !this.base_extras.field_config_open;
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(toolbar_pill(
                            "base-tb-auto",
                            icons::sparkles(
                                13.0,
                                if auto_open {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                },
                            ),
                            "自动化",
                            auto_open,
                            theme,
                            move |_, _, app| {
                                e_auto.update(app, |this, tcx| {
                                    this.base_extras.automation_panel_open =
                                        !this.base_extras.automation_panel_open;
                                    if this.base_extras.automation_panel_open {
                                        this.base_extras.rbac_panel_open = false;
                                    }
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(toolbar_pill(
                            "base-tb-rbac",
                            icons::lock(
                                rbac_open,
                                13.0,
                                if rbac_open {
                                    theme.kit.accent
                                } else {
                                    theme.kit.text_secondary
                                },
                            ),
                            "视图权限",
                            rbac_open,
                            theme,
                            move |_, _, app| {
                                e_rbac.update(app, |this, tcx| {
                                    this.base_extras.rbac_panel_open =
                                        !this.base_extras.rbac_panel_open;
                                    if this.base_extras.rbac_panel_open {
                                        this.base_extras.automation_panel_open = false;
                                    }
                                    tcx.notify();
                                });
                            },
                        ))
                        .child(toolbar_pill(
                            "base-tb-height",
                            icons::bullet_list(13.0, theme.kit.text_secondary),
                            &format!("行高·{density_label}"),
                            false,
                            theme,
                            move |_, _, app| {
                                e_height.update(app, |this, tcx| {
                                    this.cycle_density();
                                    tcx.notify();
                                });
                            },
                        ))
                })
                .child(div().w(1.0).h(14.0).mx(3.0).bg(theme.kit.border))
                .child(
                    h_flex()
                        .id("base-undo-btn")
                        .h(26.0)
                        .px(7.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .cursor(if can_undo {
                            CursorStyle::Pointer
                        } else {
                            CursorStyle::NotAllowed
                        })
                        .opacity(if can_undo { 1.0 } else { 0.4 })
                        .hover(move |s| {
                            if can_undo {
                                s.bg(theme.hover_bg)
                            } else {
                                s
                            }
                        })
                        .on_click(move |_, _, app| {
                            e_undo.update(app, |this, tcx| {
                                this.undo_active_module(tcx);
                                tcx.notify();
                            });
                        })
                        .child(
                            text("撤销")
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(
                    h_flex()
                        .id("base-redo-btn")
                        .h(26.0)
                        .px(7.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .cursor(if can_redo {
                            CursorStyle::Pointer
                        } else {
                            CursorStyle::NotAllowed
                        })
                        .opacity(if can_redo { 1.0 } else { 0.4 })
                        .hover(move |s| {
                            if can_redo {
                                s.bg(theme.hover_bg)
                            } else {
                                s
                            }
                        })
                        .on_click(move |_, _, app| {
                            e_redo.update(app, |this, tcx| {
                                this.redo_active_module(tcx);
                                tcx.notify();
                            });
                        })
                        .child(
                            text("重做")
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap(8.0)
                .flex_shrink_0()
                .child(
                    h_flex()
                        .items_center()
                        .gap(5.0)
                        .child(
                            div()
                                .w(7.0)
                                .h(7.0)
                                .rounded_full()
                                .bg(Color::rgb_u8(0, 180, 42)),
                        )
                        .child(
                            text(stats_text)
                                .size(12.0)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .when(!compact, |d| {
                    d.child(
                        h_flex()
                            .px(7.0)
                            .py(2.0)
                            .rounded_full()
                            .bg(pct_bg)
                            .items_center()
                            .child(
                                text(format!("{completion_pct}%"))
                                    .size(11.0)
                                    .weight(600)
                                    .color(pct_fg),
                            ),
                    )
                }),
        )
}

fn toolbar_pill(
    id: &'static str,
    icon: icons::SvgIcon,
    label: &str,
    active: bool,
    theme: OpenLarkTheme,
    on_click: impl Fn(&jian_ui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let fg = if active {
        theme.kit.accent
    } else {
        theme.kit.text_secondary
    };
    let bg = if active {
        theme.active_bg
    } else {
        Color::TRANSPARENT
    };
    h_flex()
        .id(id)
        .h(26.0)
        .px(8.0)
        .gap(5.0)
        .flex_shrink_0()
        .items_center()
        .rounded(5.0)
        .bg(bg)
        .hover(move |s| {
            if active {
                s.bg(theme.active_bg)
            } else {
                s.bg(theme.hover_bg)
            }
        })
        .cursor_pointer()
        .on_click(on_click)
        .child(icon)
        .child(
            text(label.to_string())
                .size(12.0)
                .weight(if active { 600 } else { 500 })
                .color(fg),
        )
}

// ── Inline Cell Editor (CaretTextLine + #EEF4FF Highlight + 1px #1456F0 Border) ──────

#[allow(clippy::too_many_arguments)]
fn render_inline_cell_editor(
    buf: &str,
    caret: usize,
    placeholder: &str,
    font_size: f32,
    weight: u16,
    align_right: bool,
    dark: bool,
    theme: OpenLarkTheme,
) -> Div {
    let edit_bg = if dark {
        Color::rgb_u8(26, 44, 78)
    } else {
        Color::rgb_u8(238, 244, 255) // #EEF4FF
    };
    let line_h = (font_size * 1.35).ceil().max(16.0);

    h_flex()
        .w_full()
        .h((line_h + 6.0).max(24.0))
        .px(6.0)
        .rounded(4.0)
        .bg(edit_bg)
        .border_1()
        .border_color(theme.kit.accent)
        .items_center()
        .cursor(CursorStyle::Text)
        .overflow_hidden()
        .child(
            CaretTextLine::new(buf)
                .caret(Some(caret))
                .placeholder(placeholder)
                .size(font_size)
                .weight(weight)
                .color(theme.kit.text_primary)
                .placeholder_color(theme.kit.text_muted)
                .caret_color(theme.kit.accent)
                .align_right(align_right),
        )
}

// ── Grid View (Edge-to-Edge Bitable Table) ───────────────────────────────────────────

fn render_grid_header(
    view: &OpenLarkAppView,
    show_medium: bool,
    show_expanded: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let border = theme.kit.border;
    let sort_pri = view.base_sort_mode == 1;
    let sort_due = view.base_sort_mode == 2;
    let sort_days = view.base_sort_mode == 3;
    let filter_st = view.base_status_filter.is_some();

    let e_pri = entity.clone();
    let e_st = entity.clone();
    let e_days = entity.clone();
    let e_due = entity;

    let mut row = h_flex()
        .id("base-grid-header")
        .w_full()
        .h(34.0)
        .flex_shrink_0()
        .items_center()
        .bg(theme.sidebar_bg)
        // Index # column
        .child(
            h_flex()
                .w(42.0)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(
                    text("#")
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(v_line(border))
        // Title column
        .child(
            h_flex()
                .flex_1()
                .min_w(160.0)
                .h_full()
                .px(10.0)
                .gap(6.0)
                .items_center()
                .child(
                    text("Aa")
                        .size(11.0)
                        .weight(700)
                        .color(theme.kit.text_muted),
                )
                .child(
                    text("标题")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        );

    if show_medium {
        row = row.child(v_line(border)).child(
            h_flex()
                .id("base-hdr-priority")
                .w(78.0)
                .h_full()
                .flex_shrink_0()
                .px(10.0)
                .gap(5.0)
                .items_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme.hover_bg))
                .on_click(move |_, _, app| {
                    e_pri.update(app, |this, tcx| {
                        this.commit_base_inline_edit();
                        this.base_sort_mode = if this.base_sort_mode == 1 { 0 } else { 1 };
                        tcx.notify();
                    });
                })
                .child(icons::star(
                    false,
                    11.5,
                    if sort_pri {
                        theme.kit.accent
                    } else {
                        theme.kit.text_muted
                    },
                ))
                .child(
                    text("优先级")
                        .size(12.0)
                        .weight(600)
                        .color(if sort_pri {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    row = row.child(v_line(border)).child(
        h_flex()
            .id("base-hdr-status")
            .w(104.0)
            .h_full()
            .flex_shrink_0()
            .px(10.0)
            .gap(5.0)
            .items_center()
            .cursor_pointer()
            .hover(|s| s.bg(theme.hover_bg))
            .on_click(move |_, _, app| {
                e_st.update(app, |this, tcx| {
                    this.commit_base_inline_edit();
                    this.cycle_base_status_filter();
                    tcx.notify();
                });
            })
            .child(icons::chevron_down(
                11.5,
                if filter_st {
                    theme.kit.accent
                } else {
                    theme.kit.text_muted
                },
            ))
            .child(
                text("状态")
                    .size(12.0)
                    .weight(600)
                    .color(if filter_st {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            ),
    );

    if show_medium {
        row = row
            .child(v_line(border))
            .child(
                h_flex()
                    .w(108.0)
                    .h_full()
                    .flex_shrink_0()
                    .px(10.0)
                    .gap(5.0)
                    .items_center()
                    .child(
                        div()
                            .w(8.0)
                            .h(8.0)
                            .rounded_full()
                            .border_1()
                            .border_color(theme.kit.text_muted),
                    )
                    .child(
                        text("负责人")
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.text_secondary),
                    ),
            );
    }

    if show_expanded {
        row = row
            .child(v_line(border))
            .child(
                h_flex()
                    .id("base-hdr-days")
                    .w(86.0)
                    .h_full()
                    .flex_shrink_0()
                    .px(10.0)
                    .gap(4.0)
                    .items_center()
                    .justify_end()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_days.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.base_sort_mode = if this.base_sort_mode == 3 { 0 } else { 3 };
                            tcx.notify();
                        });
                    })
                    .child(
                        text("#")
                            .size(11.0)
                            .weight(700)
                            .color(if sort_days {
                                theme.kit.accent
                            } else {
                                theme.kit.text_muted
                            }),
                    )
                    .child(
                        text("估时(天)")
                            .size(12.0)
                            .weight(600)
                            .color(if sort_days {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    ),
            )
            .child(v_line(border))
            .child(
                h_flex()
                    .id("base-hdr-due")
                    .w(112.0)
                    .h_full()
                    .flex_shrink_0()
                    .px(10.0)
                    .gap(5.0)
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e_due.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.base_sort_mode = if this.base_sort_mode == 2 { 0 } else { 2 };
                            tcx.notify();
                        });
                    })
                    .child(icons::clock(
                        11.5,
                        if sort_due {
                            theme.kit.accent
                        } else {
                            theme.kit.text_muted
                        },
                    ))
                    .child(
                        text("截止日期")
                            .size(12.0)
                            .weight(600)
                            .color(if sort_due {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    ),
            );
    }

    row.child(v_line(border))
        .child(
            h_flex()
                .w(60.0)
                .h_full()
                .flex_shrink_0()
                .gap(4.0)
                .items_center()
                .justify_center()
                .child(icons::check(11.5, theme.kit.text_muted))
                .child(
                    text("完成")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(v_line(border))
        .child(
            h_flex()
                .w(44.0)
                .h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .child(
                    text("操作")
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_muted),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_grid_body(
    view: &OpenLarkAppView,
    records: &[&BaseRecord],
    show_medium: bool,
    show_expanded: bool,
    row_h: f32,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let border = theme.kit.border;
    let row_sel_bg = if dark {
        Color::rgb_u8(26, 40, 68)
    } else {
        Color::rgb_u8(240, 245, 255)
    };
    let row_hover_bg = if dark {
        Color::rgb_u8(30, 34, 40)
    } else {
        Color::rgb_u8(247, 248, 250)
    };
    let tag_bg = if dark {
        Color::rgb_u8(40, 44, 50)
    } else {
        Color::rgb_u8(242, 243, 245)
    };

    let mut container = v_flex().id("base-grid").w_full().bg(theme.canvas_bg);

    if records.is_empty() {
        let e_clear = entity.clone();
        container = container
            .child(
                h_flex()
                    .id("base-grid-empty")
                    .w_full()
                    .h(64.0)
                    .gap(10.0)
                    .items_center()
                    .justify_center()
                    .child(
                        text(if let Some(st) = view.base_status_filter {
                            format!("当前筛选「{}」下暂无匹配记录", st.label())
                        } else {
                            "暂无记录，点击下方新增一行".to_string()
                        })
                        .size(12.5)
                        .color(theme.kit.text_muted),
                    )
                    .when(view.base_status_filter.is_some(), |d| {
                        d.child(
                            h_flex()
                                .id("base-empty-clear-filter")
                                .px(8.0)
                                .py(3.0)
                                .rounded(5.0)
                                .bg(theme.active_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_clear.update(app, |this, tcx| {
                                        this.base_status_filter = None;
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text("清除筛选")
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                ),
                        )
                    }),
            )
            .child(div().w_full().h(1.0).bg(border));
    }

    for (idx, rec) in records.iter().enumerate() {
        let rid = rec.id;
        let row_is_editing = view
            .base_edit_cell
            .as_ref()
            .is_some_and(|(eid, _)| *eid == rid);
        let is_selected = idx == view.selected_base_row || row_is_editing;

        let e_sel = entity.clone();
        let e_title = entity.clone();
        let e_module = entity.clone();
        let e_pri = entity.clone();
        let e_adv = entity.clone();
        let e_owner = entity.clone();
        let e_days = entity.clone();
        let e_due = entity.clone();
        let e_done = entity.clone();
        let e_del = entity.clone();

        let (pill_bg, pill_fg) = status_colors(rec.status, theme);
        let dot_color = status_dot_color(rec.status, theme);

        let editing_title = is_editing_cell(view, rid, "title");
        let editing_module = is_editing_cell(view, rid, "module");
        let editing_owner = is_editing_cell(view, rid, "owner");
        let editing_days = is_editing_cell(view, rid, "days");
        let editing_due = is_editing_cell(view, rid, "due");

        let mut row = h_flex()
            .id(("base-grid-row", idx))
            .w_full()
            .h(row_h)
            .items_center()
            .bg(if is_selected {
                row_sel_bg
            } else {
                theme.canvas_bg
            })
            .hover(move |s| {
                if is_selected {
                    s.bg(row_sel_bg)
                } else {
                    s.bg(row_hover_bg)
                }
            })
            // Index cell (clicking selects row & commits any active cell edit)
            .child(
                h_flex()
                    .id(("rec-idx", idx))
                    .w(42.0)
                    .h_full()
                    .flex_shrink_0()
                    .items_center()
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_sel.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            this.selected_base_row = idx;
                            tcx.notify();
                        });
                    })
                    .child(div().w(2.5).h_full().bg(if is_selected {
                        theme.kit.accent
                    } else {
                        Color::TRANSPARENT
                    }))
                    .child(
                        h_flex()
                            .flex_1()
                            .h_full()
                            .items_center()
                            .justify_center()
                            .child(
                                text(format!("{}", idx + 1))
                                    .size(11.5)
                                    .weight(if is_selected { 600 } else { 400 })
                                    .color(if is_selected {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    }),
                            ),
                    ),
            )
            .child(v_line(border))
            // Title + Module tag cell
            .child(
                h_flex()
                    .flex_1()
                    .min_w(160.0)
                    .h_full()
                    .px(if editing_title { 4.0 } else { 10.0 })
                    .gap(8.0)
                    .items_center()
                    .overflow_hidden()
                    .child(if editing_title {
                        div().flex_1().child(render_inline_cell_editor(
                            &view.base_edit_buf,
                            view.base_edit_caret,
                            "输入需求标题…",
                            13.0,
                            500,
                            false,
                            dark,
                            theme,
                        ))
                    } else {
                        h_flex()
                            .id(("rec-edit-title", idx))
                            .flex_1()
                            .h_full()
                            .items_center()
                            .overflow_hidden()
                            .cursor(CursorStyle::Text)
                            .on_click(move |_, win, app| {
                                e_title.update(app, |this, tcx| {
                                    this.selected_base_row = idx;
                                    this.start_edit_base_cell(rid, "title", Some(win));
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(if rec.title.is_empty() {
                                    "未命名记录".to_string()
                                } else {
                                    rec.title.clone()
                                })
                                .size(13.0)
                                .weight(500)
                                .color(if rec.done || rec.title.is_empty() {
                                    theme.kit.text_muted
                                } else {
                                    theme.kit.text_primary
                                }),
                            )
                    })
                    .when(show_expanded, |d| {
                        d.child(if editing_module {
                            div().w(84.0).flex_shrink_0().child(render_inline_cell_editor(
                                &view.base_edit_buf,
                                view.base_edit_caret,
                                "模块",
                                11.0,
                                500,
                                false,
                                dark,
                                theme,
                            ))
                        } else {
                            h_flex()
                                .id(("rec-edit-module", idx))
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(tag_bg)
                                .flex_shrink_0()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover_bg))
                                .on_click(move |_, win, app| {
                                    e_module.update(app, |this, tcx| {
                                        this.selected_base_row = idx;
                                        this.start_edit_base_cell(rid, "module", Some(win));
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if rec.module_tag.is_empty() {
                                        "模块".to_string()
                                    } else {
                                        rec.module_tag.clone()
                                    })
                                    .size(10.5)
                                    .weight(500)
                                    .color(theme.kit.text_muted),
                                )
                        })
                    }),
            );

        if show_medium {
            row = row
                .child(v_line(border))
                .child(
                    h_flex()
                        .w(78.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(10.0)
                        .items_center()
                        .child(
                            render_priority_pill(&rec.priority, dark)
                                .id(("rec-pri", idx))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_pri.update(app, |this, tcx| {
                                        this.commit_base_inline_edit();
                                        this.selected_base_row = idx;
                                        this.cycle_base_record_priority(rid);
                                        tcx.notify();
                                    });
                                }),
                        ),
                );
        }

        // Status column (clickable to advance status)
        row = row
            .child(v_line(border))
            .child(
                h_flex()
                    .w(104.0)
                    .h_full()
                    .flex_shrink_0()
                    .px(10.0)
                    .items_center()
                    .child(
                        h_flex()
                            .id(("rec-adv", idx))
                            .px(8.0)
                            .py(3.0)
                            .gap(5.0)
                            .rounded(12.0)
                            .bg(pill_bg)
                            .cursor_pointer()
                            .items_center()
                            .on_click(move |_, _, app| {
                                e_adv.update(app, |this, tcx| {
                                    this.commit_base_inline_edit();
                                    this.selected_base_row = idx;
                                    this.advance_base_record_status(rid, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(div().w(6.0).h(6.0).rounded_full().bg(dot_color))
                            .child(
                                text(rec.status.label())
                                    .size(11.5)
                                    .weight(600)
                                    .color(pill_fg),
                            ),
                    ),
            );

        if show_medium {
            row = row
                .child(v_line(border))
                .child(if editing_owner {
                    h_flex()
                        .w(108.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(4.0)
                        .items_center()
                        .child(render_inline_cell_editor(
                            &view.base_edit_buf,
                            view.base_edit_caret,
                            "负责人",
                            12.0,
                            500,
                            false,
                            dark,
                            theme,
                        ))
                } else {
                    h_flex()
                        .id(("rec-edit-owner", idx))
                        .w(108.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(10.0)
                        .gap(6.0)
                        .items_center()
                        .overflow_hidden()
                        .cursor(CursorStyle::Text)
                        .on_click(move |_, win, app| {
                            e_owner.update(app, |this, tcx| {
                                this.selected_base_row = idx;
                                this.start_edit_base_cell(rid, "owner", Some(win));
                                tcx.notify();
                            });
                        })
                        .child(render_avatar_dot(&rec.owner, 19.0))
                        .child(
                            text(if rec.owner.is_empty() {
                                "未指派".to_string()
                            } else {
                                rec.owner.clone()
                            })
                            .size(12.5)
                            .color(if rec.owner.is_empty() {
                                theme.kit.text_muted
                            } else {
                                theme.kit.text_primary
                            }),
                        )
                });
        }

        if show_expanded {
            row = row
                .child(v_line(border))
                .child(if editing_days {
                    h_flex()
                        .w(86.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(4.0)
                        .items_center()
                        .child(render_inline_cell_editor(
                            &view.base_edit_buf,
                            view.base_edit_caret,
                            "天数",
                            12.0,
                            500,
                            true,
                            dark,
                            theme,
                        ))
                } else {
                    h_flex()
                        .id(("rec-edit-days", idx))
                        .w(86.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(10.0)
                        .items_center()
                        .justify_end()
                        .cursor(CursorStyle::Text)
                        .on_click(move |_, win, app| {
                            e_days.update(app, |this, tcx| {
                                this.selected_base_row = idx;
                                this.start_edit_base_cell(rid, "days", Some(win));
                                tcx.notify();
                            });
                        })
                        .child(
                            text(format!("{} 天", rec.estimate_days))
                                .size(12.5)
                                .color(theme.kit.text_secondary),
                        )
                })
                .child(v_line(border))
                .child(if editing_due {
                    h_flex()
                        .w(112.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(4.0)
                        .items_center()
                        .child(render_inline_cell_editor(
                            &view.base_edit_buf,
                            view.base_edit_caret,
                            "YYYY-MM-DD",
                            11.5,
                            500,
                            false,
                            dark,
                            theme,
                        ))
                } else {
                    h_flex()
                        .id(("rec-edit-due", idx))
                        .w(112.0)
                        .h_full()
                        .flex_shrink_0()
                        .px(10.0)
                        .items_center()
                        .cursor(CursorStyle::Text)
                        .on_click(move |_, win, app| {
                            e_due.update(app, |this, tcx| {
                                this.selected_base_row = idx;
                                this.start_edit_base_cell(rid, "due", Some(win));
                                tcx.notify();
                            });
                        })
                        .child(
                            text(if rec.due_date.is_empty() {
                                "设置日期".to_string()
                            } else {
                                rec.due_date.clone()
                            })
                            .size(12.0)
                            .color(if rec.due_date.is_empty() {
                                theme.kit.text_muted
                            } else {
                                theme.kit.text_secondary
                            }),
                        )
                });
        }

        // Done vector checkbox
        row = row
            .child(v_line(border))
            .child(
                h_flex()
                    .w(60.0)
                    .h_full()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .child(
                        h_flex()
                            .id(("rec-done", idx))
                            .w(24.0)
                            .h(24.0)
                            .rounded(5.0)
                            .cursor_pointer()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(theme.hover_bg))
                            .on_click(move |_, _, app| {
                                e_done.update(app, |this, tcx| {
                                    this.commit_base_inline_edit();
                                    this.selected_base_row = idx;
                                    this.toggle_base_record_done(rid, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(icons::todo_box(
                                rec.done,
                                16.0,
                                theme.kit.accent,
                                theme.kit.border_strong,
                            )),
                    ),
            )
            .child(v_line(border))
            .child(
                h_flex()
                    .w(44.0)
                    .h_full()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .child(icons::icon_button(
                        ("rec-del", idx),
                        icons::trash(13.0, theme.kit.text_muted),
                        24.0,
                        theme.hover_bg,
                        move |_, _, app| {
                            e_del.update(app, |this, tcx| {
                                this.delete_base_record(rid, tcx);
                                tcx.notify();
                            });
                        },
                    )),
            );

        container = container
            .child(row)
            .child(div().w_full().h(1.0).bg(border));
    }

    // "+ 新增一行" footer row: adds a record and enters inline title editing right away
    let e_footer_add = entity.clone();
    let e_outside = entity;
    container
        .child(
            h_flex()
                .id("base-add-row-footer")
                .w_full()
                .h(34.0)
                .items_center()
                .bg(theme.canvas_bg)
                .hover(move |s| s.bg(row_hover_bg))
                .cursor_pointer()
                .on_click(move |_, win, app| {
                    e_footer_add.update(app, |this, tcx| {
                        this.commit_base_inline_edit();
                        if let Some(st) = this.base_status_filter {
                            if st != BaseStatus::Todo {
                                this.base_status_filter = None;
                            }
                        }
                        this.add_quick_base_record(tcx);
                        if let Some((vis_idx, new_id)) = last_added_visible_index(this) {
                            this.selected_base_row = vis_idx;
                            this.start_edit_base_cell(new_id, "title", Some(win));
                        }
                        tcx.notify();
                    });
                })
                .child(div().w(42.0).h_full().flex_shrink_0())
                .child(v_line(border))
                .child(
                    h_flex()
                        .flex_1()
                        .h_full()
                        .px(10.0)
                        .gap(5.0)
                        .items_center()
                        .child(icons::add(12.0, theme.kit.accent))
                        .child(
                            text("新增一行")
                                .size(12.5)
                                .weight(500)
                                .color(theme.kit.accent),
                        ),
                ),
        )
        .child(div().w_full().h(1.0).bg(border))
        .when(view.base_edit_cell.is_some(), |d| {
            d.child(
                div()
                    .id("base-grid-outside-commit")
                    .w_full()
                    .min_h(160.0)
                    .on_click(move |_, _, app| {
                        e_outside.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            tcx.notify();
                        });
                    }),
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn render_grid_summary_bar(
    visible_count: usize,
    total_count: usize,
    done_count: usize,
    visible_days: usize,
    completion_pct: usize,
    revision: u64,
    filtered: bool,
    compact: bool,
    theme: OpenLarkTheme,
) -> Div {
    let summary = if filtered {
        format!(
            "显示 {visible_count} / 共 {total_count} 条记录 · 合计估时 {visible_days} 天 · 完成率 {completion_pct}%"
        )
    } else {
        format!("共 {total_count} 条记录 · 合计估时 {visible_days} 天 · 完成率 {completion_pct}%")
    };

    h_flex()
        .id("base-summary-bar")
        .w_full()
        .h(32.0)
        .flex_shrink_0()
        .px(14.0)
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .items_center()
                .gap(10.0)
                .child(
                    text(summary)
                        .size(11.5)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                )
                .when(!compact, |d| {
                    d.child(div().w(1.0).h(12.0).bg(theme.kit.border)).child(
                        text(format!("已完成 {done_count} 项"))
                            .size(11.5)
                            .color(theme.kit.text_muted),
                    )
                }),
        )
        .when(!compact, |d| {
            d.child(
                text(format!("OpenLark多维表 · rev {revision}"))
                    .size(11.0)
                    .color(theme.kit.text_muted),
            )
        })
}

// ── Kanban View (Horizontal Status Columns with Inline Editing) ──────────────────────

fn render_kanban(
    view: &OpenLarkAppView,
    records: &[&BaseRecord],
    profile: LayoutProfile,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let mut board = if compact {
        v_flex().id("base-kanban").w_full().p(12.0).gap(12.0)
    } else {
        h_flex()
            .id("base-kanban")
            .w_full()
            .p(16.0)
            .gap(12.0)
            .items_start()
    };

    let card_divider = if dark {
        Color::rgb_u8(46, 50, 56)
    } else {
        Color::rgb_u8(240, 241, 244)
    };
    let tag_bg = if dark {
        Color::rgb_u8(40, 44, 50)
    } else {
        Color::rgb_u8(242, 243, 245)
    };
    let track_bg = if dark {
        Color::rgb_u8(45, 48, 54)
    } else {
        Color::rgb_u8(236, 238, 242)
    };

    for (col_idx, status) in BaseStatus::ALL.iter().copied().enumerate() {
        let items: Vec<&BaseRecord> = records
            .iter()
            .copied()
            .filter(|r| r.status == status)
            .collect();
        let (pill_bg, pill_fg) = status_colors(status, theme);
        let dot_color = status_dot_color(status, theme);
        let col_days: usize = items.iter().map(|r| r.estimate_days as usize).sum();

        let mut col = v_flex()
            .id(("kanban-col", col_idx))
            .p(10.0)
            .gap(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .rounded(8.0);
        if compact {
            col = col.w_full();
        } else {
            col = col.flex_1().min_w(180.0);
        }

        // Column header: colored status dot + label + count pill
        col = col.child(
            h_flex()
                .w_full()
                .h(26.0)
                .px(2.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap(6.0)
                        .child(div().w(8.0).h(8.0).rounded_full().bg(dot_color))
                        .child(
                            text(status.label())
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .px(7.0)
                                .py(1.0)
                                .rounded_full()
                                .bg(pill_bg)
                                .items_center()
                                .child(
                                    text(items.len().to_string())
                                        .size(11.0)
                                        .weight(600)
                                        .color(pill_fg),
                                ),
                        ),
                )
                .child(
                    text(format!("{col_days} 天"))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        );

        if items.is_empty() {
            let empty_msg = match view.base_status_filter {
                Some(f) if f != status => format!("已按「{}」筛选", f.label()),
                _ => "暂无记录".to_string(),
            };
            col = col.child(
                h_flex()
                    .w_full()
                    .h(56.0)
                    .rounded(6.0)
                    .border_1()
                    .border_color(theme.kit.border)
                    .items_center()
                    .justify_center()
                    .child(
                        text(empty_msg)
                            .size(12.0)
                            .color(theme.kit.text_muted),
                    ),
            );
        }

        for (i, rec) in items.into_iter().enumerate() {
            let rid = rec.id;
            let card_key = col_idx * 100 + i;
            let e_done = entity.clone();
            let e_title = entity.clone();
            let e_pri = entity.clone();
            let e_mod = entity.clone();
            let e_owner = entity.clone();
            let e_days = entity.clone();
            let e_due = entity.clone();
            let e_next = entity.clone();
            let e_del = entity.clone();
            let next_status = rec.status.next();
            let prog_ratio = (rec.progress as f32 / 100.0).clamp(0.0, 1.0);

            let editing_title = is_editing_cell(view, rid, "title");
            let editing_module = is_editing_cell(view, rid, "module");
            let editing_owner = is_editing_cell(view, rid, "owner");
            let editing_days = is_editing_cell(view, rid, "days");
            let editing_due = is_editing_cell(view, rid, "due");

            col = col.child(
                v_flex()
                    .id(("kb-card", card_key))
                    .w_full()
                    .p(11.0)
                    .gap(8.0)
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(7.0)
                    .hover(|s| s.border_color(theme.kit.accent))
                    // Title row with clickable vector checkbox & inline edit
                    .child(
                        h_flex()
                            .w_full()
                            .gap(7.0)
                            .items_start()
                            .child(
                                h_flex()
                                    .id(("kb-done", card_key))
                                    .w(18.0)
                                    .h(18.0)
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_done.update(app, |this, tcx| {
                                            this.commit_base_inline_edit();
                                            this.toggle_base_record_done(rid, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::todo_box(
                                        rec.done,
                                        15.0,
                                        theme.kit.accent,
                                        theme.kit.border_strong,
                                    )),
                            )
                            .child(if editing_title {
                                div().flex_1().child(render_inline_cell_editor(
                                    &view.base_edit_buf,
                                    view.base_edit_caret,
                                    "输入标题…",
                                    13.0,
                                    600,
                                    false,
                                    dark,
                                    theme,
                                ))
                            } else {
                                div()
                                    .id(("kb-edit-title", card_key))
                                    .flex_1()
                                    .cursor(CursorStyle::Text)
                                    .on_click(move |_, win, app| {
                                        e_title.update(app, |this, tcx| {
                                            this.start_edit_base_cell(rid, "title", Some(win));
                                            tcx.notify();
                                        });
                                    })
                                    .child(wrapped_text(
                                        if rec.title.is_empty() {
                                            "未命名记录"
                                        } else {
                                            &rec.title
                                        },
                                        18,
                                        13.0,
                                        if rec.done || rec.title.is_empty() {
                                            theme.kit.text_muted
                                        } else {
                                            theme.kit.text_primary
                                        },
                                        600,
                                    ))
                            })
                            .child(icons::icon_button(
                                ("kb-del", card_key),
                                icons::trash(11.5, theme.kit.text_muted),
                                20.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_del.update(app, |this, tcx| {
                                        this.delete_base_record(rid, tcx);
                                        tcx.notify();
                                    });
                                },
                            )),
                    )
                    // Priority + module tag row (both interactive)
                    .child(
                        h_flex()
                            .w_full()
                            .gap(6.0)
                            .flex_wrap()
                            .items_center()
                            .child(
                                render_priority_pill(&rec.priority, dark)
                                    .id(("kb-pri", card_key))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_pri.update(app, |this, tcx| {
                                            this.commit_base_inline_edit();
                                            this.cycle_base_record_priority(rid);
                                            tcx.notify();
                                        });
                                    }),
                            )
                            .child(if editing_module {
                                div().w(84.0).child(render_inline_cell_editor(
                                    &view.base_edit_buf,
                                    view.base_edit_caret,
                                    "模块",
                                    11.0,
                                    500,
                                    false,
                                    dark,
                                    theme,
                                ))
                            } else {
                                h_flex()
                                    .id(("kb-edit-module", card_key))
                                    .px(6.0)
                                    .py(2.0)
                                    .rounded(4.0)
                                    .bg(tag_bg)
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.hover_bg))
                                    .on_click(move |_, win, app| {
                                        e_mod.update(app, |this, tcx| {
                                            this.start_edit_base_cell(rid, "module", Some(win));
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(if rec.module_tag.is_empty() {
                                            "模块".to_string()
                                        } else {
                                            rec.module_tag.clone()
                                        })
                                        .size(11.0)
                                        .weight(500)
                                        .color(theme.kit.text_secondary),
                                    )
                            }),
                    )
                    // Progress bar strip
                    .child(
                        h_flex()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .h(4.0)
                                    .rounded_full()
                                    .bg(track_bg)
                                    .overflow_hidden()
                                    .child(bar_fill(prog_ratio, 4.0, dot_color)),
                            )
                            .child(
                                text(format!("{}%", rec.progress))
                                    .size(10.5)
                                    .weight(500)
                                    .color(theme.kit.text_muted),
                            ),
                    )
                    .child(div().w_full().h(1.0).bg(card_divider))
                    // Owner + estimate + due date (all inline-editable)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(6.0)
                            .child(if editing_owner {
                                div().w(84.0).child(render_inline_cell_editor(
                                    &view.base_edit_buf,
                                    view.base_edit_caret,
                                    "负责人",
                                    11.5,
                                    500,
                                    false,
                                    dark,
                                    theme,
                                ))
                            } else {
                                h_flex()
                                    .id(("kb-edit-owner", card_key))
                                    .items_center()
                                    .gap(5.0)
                                    .cursor(CursorStyle::Text)
                                    .on_click(move |_, win, app| {
                                        e_owner.update(app, |this, tcx| {
                                            this.start_edit_base_cell(rid, "owner", Some(win));
                                            tcx.notify();
                                        });
                                    })
                                    .child(render_avatar_dot(&rec.owner, 18.0))
                                    .child(
                                        text(if rec.owner.is_empty() {
                                            "未指派".to_string()
                                        } else {
                                            rec.owner.clone()
                                        })
                                        .size(11.5)
                                        .weight(500)
                                        .color(theme.kit.text_secondary),
                                    )
                            })
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(4.0)
                                    .child(if editing_days {
                                        div().w(44.0).child(render_inline_cell_editor(
                                            &view.base_edit_buf,
                                            view.base_edit_caret,
                                            "天",
                                            11.0,
                                            500,
                                            true,
                                            dark,
                                            theme,
                                        ))
                                    } else {
                                        h_flex()
                                            .id(("kb-edit-days", card_key))
                                            .px(4.0)
                                            .py(1.5)
                                            .rounded(4.0)
                                            .cursor(CursorStyle::Text)
                                            .hover(|s| s.bg(theme.hover_bg))
                                            .on_click(move |_, win, app| {
                                                e_days.update(app, |this, tcx| {
                                                    this.start_edit_base_cell(
                                                        rid,
                                                        "days",
                                                        Some(win),
                                                    );
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text(format!("{}天", rec.estimate_days))
                                                    .size(11.0)
                                                    .color(theme.kit.text_muted),
                                            )
                                    })
                                    .child(if editing_due {
                                        div().w(84.0).child(render_inline_cell_editor(
                                            &view.base_edit_buf,
                                            view.base_edit_caret,
                                            "YYYY-MM-DD",
                                            10.5,
                                            500,
                                            false,
                                            dark,
                                            theme,
                                        ))
                                    } else {
                                        h_flex()
                                            .id(("kb-edit-due", card_key))
                                            .px(4.0)
                                            .py(1.5)
                                            .gap(3.0)
                                            .rounded(4.0)
                                            .items_center()
                                            .cursor(CursorStyle::Text)
                                            .hover(|s| s.bg(theme.hover_bg))
                                            .on_click(move |_, win, app| {
                                                e_due.update(app, |this, tcx| {
                                                    this.start_edit_base_cell(
                                                        rid,
                                                        "due",
                                                        Some(win),
                                                    );
                                                    tcx.notify();
                                                });
                                            })
                                            .child(icons::clock(10.5, theme.kit.text_muted))
                                            .child(
                                                text(short_due_date(&rec.due_date).to_string())
                                                    .size(11.0)
                                                    .color(theme.kit.text_muted),
                                            )
                                    }),
                            ),
                    )
                    // Clickable status advance button
                    .child(
                        h_flex()
                            .id(("kb-move", card_key))
                            .w_full()
                            .h(26.0)
                            .px(8.0)
                            .gap(4.0)
                            .rounded(5.0)
                            .bg(theme.sidebar_bg)
                            .hover(|s| s.bg(theme.active_bg))
                            .cursor_pointer()
                            .items_center()
                            .justify_center()
                            .on_click(move |_, _, app| {
                                e_next.update(app, |this, tcx| {
                                    this.commit_base_inline_edit();
                                    this.advance_base_record_status(rid, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(format!("流转至「{}」", next_status.label()))
                                    .size(11.5)
                                    .weight(500)
                                    .color(theme.kit.accent),
                            )
                            .child(icons::chevron_right(11.5, theme.kit.accent)),
                    ),
            );
        }

        // Quick-add record button at bottom of first column -> starts inline title editing
        if status == BaseStatus::Todo {
            let e_col_add = entity.clone();
            col = col.child(
                h_flex()
                    .id("kb-col-add-btn")
                    .w_full()
                    .h(30.0)
                    .gap(5.0)
                    .rounded(6.0)
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, win, app| {
                        e_col_add.update(app, |this, tcx| {
                            this.commit_base_inline_edit();
                            if let Some(st) = this.base_status_filter {
                                if st != BaseStatus::Todo {
                                    this.base_status_filter = None;
                                }
                            }
                            this.add_quick_base_record(tcx);
                            let doc_id = this.active_base_doc_id;
                            if let Some(new_id) = this
                                .snapshot
                                .bases
                                .iter()
                                .find(|b| b.doc_id == doc_id)
                                .and_then(|t| t.records.last())
                                .map(|r| r.id)
                            {
                                this.start_edit_base_cell(new_id, "title", Some(win));
                            }
                            tcx.notify();
                        });
                    })
                    .child(icons::add(12.0, theme.kit.text_secondary))
                    .child(
                        text("新增记录")
                            .size(12.0)
                            .weight(500)
                            .color(theme.kit.text_secondary),
                    ),
            );
        }

        board = board.child(col);
    }

    board
}

// ── Dashboard View (KPI Strip + Status Chart + Priority/Owner + Deliverables) ────────

fn render_dashboard(
    table: &BaseTable,
    profile: LayoutProfile,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let total = table.records.len();
    let denom = total.max(1);
    let done = table
        .records
        .iter()
        .filter(|r| r.done || r.status == BaseStatus::Done)
        .count();
    let in_prog = table
        .records
        .iter()
        .filter(|r| r.status == BaseStatus::InProgress)
        .count();
    let review = table
        .records
        .iter()
        .filter(|r| r.status == BaseStatus::Review)
        .count();
    let total_days: usize = table.records.iter().map(|r| r.estimate_days as usize).sum();
    let completion_pct: usize = (done * 100).checked_div(total).unwrap_or(0);
    let avg_prog: usize = table.records.iter().map(|r| r.progress as usize).sum::<usize>() / denom;

    let track_bg = if dark {
        Color::rgb_u8(42, 46, 52)
    } else {
        Color::rgb_u8(238, 240, 243)
    };
    let green = Color::rgb_u8(0, 180, 42);
    let amber = Color::rgb_u8(255, 136, 0);

    // 1. 4-KPI Summary Strip
    let kpi_strip = h_flex()
        .id("base-dash-kpis")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .child(kpi_card(
            "总需求数",
            &format!("{total}"),
            &format!("合计估时 {total_days} 人天"),
            theme.kit.text_primary,
            None,
            track_bg,
            theme,
        ))
        .child(kpi_card(
            "已完成",
            &format!("{done}"),
            &format!("已交付占全部 {completion_pct}%"),
            green,
            None,
            track_bg,
            theme,
        ))
        .child(kpi_card(
            "进行中",
            &format!("{in_prog}"),
            &format!("另有 {review} 项评审中"),
            theme.kit.accent,
            None,
            track_bg,
            theme,
        ))
        .child(kpi_card(
            "完成率",
            &format!("{completion_pct}%"),
            &format!("平均执行进度 {avg_prog}%"),
            theme.kit.accent,
            Some((completion_pct as f32 / 100.0, green)),
            track_bg,
            theme,
        ));

    // 2A. Horizontal Status Distribution Bar Chart Card
    let max_status_cnt = BaseStatus::ALL
        .iter()
        .map(|st| table.records.iter().filter(|r| r.status == *st).count())
        .max()
        .unwrap_or(1)
        .max(1);

    let mut status_card = v_flex()
        .id("base-dash-status")
        .p(16.0)
        .gap(12.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(
                            text("状态分布")
                                .size(14.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text("按工作流阶段统计记录数与占比")
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    text(format!("共 {total} 项"))
                        .size(11.5)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        );

    for (i, st) in BaseStatus::ALL.iter().copied().enumerate() {
        let cnt = table.records.iter().filter(|r| r.status == st).count();
        let bar_ratio = cnt as f32 / max_status_cnt as f32;
        let share_pct = (cnt * 100).checked_div(total).unwrap_or(0);
        let color = status_dot_color(st, theme);

        status_card = status_card.child(
            h_flex()
                .id(("dash-status-row", i))
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    h_flex()
                        .w(64.0)
                        .flex_shrink_0()
                        .gap(6.0)
                        .items_center()
                        .child(div().w(7.0).h(7.0).rounded_full().bg(color))
                        .child(
                            text(st.label())
                                .size(12.5)
                                .weight(500)
                                .color(theme.kit.text_secondary),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .h(16.0)
                        .rounded(4.0)
                        .bg(track_bg)
                        .overflow_hidden()
                        .child(bar_fill_rect(bar_ratio, 16.0, 4.0, color)),
                )
                .child(
                    h_flex()
                        .w(68.0)
                        .flex_shrink_0()
                        .justify_end()
                        .child(
                            text(format!("{cnt} ({share_pct}%)"))
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                ),
        );
    }

    // Stacked distribution strip
    let mut stacked = h_flex()
        .w_full()
        .h(8.0)
        .rounded_full()
        .bg(track_bg)
        .overflow_hidden();
    for st in BaseStatus::ALL {
        let cnt = table.records.iter().filter(|r| r.status == st).count();
        if cnt > 0 && total > 0 {
            let mut seg = div().h_full().bg(status_dot_color(st, theme));
            seg.style().width = Length::Percent(cnt as f32 / total as f32);
            stacked = stacked.child(seg);
        }
    }
    status_card = status_card.child(stacked);

    // 2B. Priority Breakdown & Owner Workload Card
    let priority_buckets: [(&str, &str, Color); 3] = [
        ("P0", "高优先级", Color::rgb_u8(245, 74, 69)),
        ("P1", "中优先级", amber),
        ("P2", "常规", Color::rgb_u8(143, 149, 158)),
    ];
    let max_pri_cnt = priority_buckets
        .iter()
        .map(|(code, _, _)| {
            table
                .records
                .iter()
                .filter(|r| r.priority.eq_ignore_ascii_case(code))
                .count()
        })
        .max()
        .unwrap_or(1)
        .max(1);

    let mut pri_card = v_flex()
        .id("base-dash-priority")
        .p(16.0)
        .gap(12.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text("优先级与成员分布")
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text("核心优先级投入与负责人任务负载")
                        .size(11.5)
                        .color(theme.kit.text_muted),
                ),
        );

    for (code, desc, bar_color) in priority_buckets {
        let matched: Vec<&BaseRecord> = table
            .records
            .iter()
            .filter(|r| r.priority.eq_ignore_ascii_case(code))
            .collect();
        let cnt = matched.len();
        let days: usize = matched.iter().map(|r| r.estimate_days as usize).sum();
        let ratio = cnt as f32 / max_pri_cnt as f32;

        pri_card = pri_card.child(
            h_flex()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(render_priority_pill(code, dark))
                .child(
                    text(desc)
                        .size(12.0)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    div()
                        .flex_1()
                        .h(12.0)
                        .rounded(4.0)
                        .bg(track_bg)
                        .overflow_hidden()
                        .child(bar_fill_rect(ratio, 12.0, 4.0, bar_color)),
                )
                .child(
                    text(format!("{cnt} 项 · {days}天"))
                        .size(11.5)
                        .weight(500)
                        .color(theme.kit.text_primary),
                ),
        );
    }

    // Dynamic owner workload chips
    let mut owners: Vec<(String, usize, usize)> = Vec::new();
    for rec in &table.records {
        if let Some(entry) = owners.iter_mut().find(|(o, _, _)| o == &rec.owner) {
            entry.1 += 1;
            entry.2 += rec.estimate_days as usize;
        } else {
            owners.push((rec.owner.clone(), 1, rec.estimate_days as usize));
        }
    }

    let mut owner_row = h_flex().w_full().gap(8.0).flex_wrap().items_center();
    for (owner_name, cnt, days) in owners {
        owner_row = owner_row.child(
            h_flex()
                .px(8.0)
                .py(5.0)
                .gap(6.0)
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .items_center()
                .child(render_avatar_dot(&owner_name, 18.0))
                .child(
                    text(owner_name)
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(format!("{cnt} 项 · {days}天"))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        );
    }

    pri_card = pri_card
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(owner_row);

    let charts_row = if compact {
        v_flex()
            .w_full()
            .gap(12.0)
            .child(status_card.w_full())
            .child(pri_card.w_full())
    } else {
        h_flex()
            .w_full()
            .gap(12.0)
            .items_stretch()
            .child(status_card.flex_1())
            .child(pri_card.flex_1())
    };

    // 3. Recent Deliverables Card
    let mut deliverables_card = v_flex()
        .id("base-dash-deliverables")
        .w_full()
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .px(16.0)
                .py(12.0)
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(
                            text("近期交付与关键需求")
                                .size(14.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text("点击优先级、状态标签或复选框可实时更新进度")
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    text(format!("已交付 {done} / {total}"))
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut sorted_refs: Vec<&BaseRecord> = table.records.iter().collect();
    sorted_refs.sort_by_key(|r| match r.status {
        BaseStatus::Done => 0,
        BaseStatus::Review => 1,
        BaseStatus::InProgress => 2,
        BaseStatus::Todo => 3,
    });

    for (i, rec) in sorted_refs.into_iter().take(6).enumerate() {
        let rid = rec.id;
        let e_done = entity.clone();
        let e_pri = entity.clone();
        let e_adv = entity.clone();
        let (pill_bg, pill_fg) = status_colors(rec.status, theme);
        let dot_color = status_dot_color(rec.status, theme);

        deliverables_card = deliverables_card.child(
            h_flex()
                .id(("dash-deliv-row", i))
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(10.0)
                .items_center()
                .hover(|s| s.bg(theme.hover_bg))
                .child(
                    h_flex()
                        .id(("dash-done", i))
                        .w(20.0)
                        .h(20.0)
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_done.update(app, |this, tcx| {
                                this.toggle_base_record_done(rid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::todo_box(
                            rec.done,
                            15.5,
                            theme.kit.accent,
                            theme.kit.border_strong,
                        )),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(8.0)
                        .items_center()
                        .overflow_hidden()
                        .child(
                            text(rec.title.clone())
                                .size(13.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            render_priority_pill(&rec.priority, dark)
                                .id(("dash-pri", i))
                                .flex_shrink_0()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_pri.update(app, |this, tcx| {
                                        this.cycle_base_record_priority(rid);
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .when(!compact, |d| {
                    d.child(
                        h_flex()
                            .w(88.0)
                            .flex_shrink_0()
                            .gap(6.0)
                            .items_center()
                            .overflow_hidden()
                            .child(render_avatar_dot(&rec.owner, 18.0))
                            .child(
                                text(rec.owner.clone())
                                    .size(12.0)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                    .child(
                        div().flex_shrink_0().child(
                            text(rec.due_date.clone())
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                    )
                })
                .child(
                    h_flex()
                        .id(("dash-adv", i))
                        .px(8.0)
                        .py(3.0)
                        .gap(5.0)
                        .rounded(12.0)
                        .bg(pill_bg)
                        .cursor_pointer()
                        .items_center()
                        .flex_shrink_0()
                        .on_click(move |_, _, app| {
                            e_adv.update(app, |this, tcx| {
                                this.advance_base_record_status(rid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(div().w(6.0).h(6.0).rounded_full().bg(dot_color))
                        .child(
                            text(rec.status.label())
                                .size(11.5)
                                .weight(600)
                                .color(pill_fg),
                        ),
                ),
        );
        if i + 1 < table.records.len().min(6) {
            deliverables_card = deliverables_card.child(div().w_full().h(1.0).bg(theme.kit.border));
        }
    }

    v_flex()
        .id("base-dashboard")
        .w_full()
        .p(12.0)
        .pb(24.0)
        .gap(10.0)
        .child(kpi_strip)
        .child(charts_row)
        .child(deliverables_card)
}

fn kpi_card(
    label: &str,
    value: &str,
    subtext: &str,
    value_color: Color,
    progress_bar: Option<(f32, Color)>,
    track_bg: Color,
    theme: OpenLarkTheme,
) -> Div {
    let mut card = v_flex()
        .flex_1()
        .min_w(150.0)
        .p(14.0)
        .gap(6.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .child(
            text(label.to_string())
                .size(12.0)
                .weight(500)
                .color(theme.kit.text_secondary),
        )
        .child(
            text(value.to_string())
                .size(26.0)
                .weight(700)
                .color(value_color),
        );

    if let Some((ratio, bar_color)) = progress_bar {
        card = card.child(
            div()
                .w_full()
                .h(6.0)
                .rounded_full()
                .bg(track_bg)
                .overflow_hidden()
                .child(bar_fill(ratio, 6.0, bar_color)),
        );
    }

    card.child(
        text(subtext.to_string())
            .size(11.5)
            .color(theme.kit.text_muted),
    )
}

// ── Shared Semantic Styling Helpers ──────────────────────────────────────────────────

fn is_dark(theme: OpenLarkTheme) -> bool {
    matches!(
        theme.kit.mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    )
}

fn v_line(color: Color) -> Div {
    div().w(1.0).h_full().flex_shrink_0().bg(color)
}

fn bar_fill(ratio: f32, height: f32, color: Color) -> Div {
    bar_fill_rect(ratio, height, height / 2.0, color)
}

fn bar_fill_rect(ratio: f32, height: f32, radius: f32, color: Color) -> Div {
    let mut d = div().h(height).rounded(radius).bg(color);
    d.style().width = Length::Percent(ratio.clamp(0.0, 1.0));
    d
}

fn status_colors(status: BaseStatus, theme: OpenLarkTheme) -> (Color, Color) {
    match status {
        BaseStatus::Todo => (theme.status_todo_bg, theme.status_todo_fg),
        BaseStatus::InProgress => (theme.status_prog_bg, theme.status_prog_fg),
        BaseStatus::Review => (theme.status_rev_bg, theme.status_rev_fg),
        BaseStatus::Done => (theme.status_done_bg, theme.status_done_fg),
    }
}

fn status_dot_color(status: BaseStatus, theme: OpenLarkTheme) -> Color {
    match status {
        BaseStatus::Todo => Color::rgb_u8(143, 149, 158),
        BaseStatus::InProgress => theme.kit.accent,
        BaseStatus::Review => Color::rgb_u8(255, 136, 0),
        BaseStatus::Done => Color::rgb_u8(0, 180, 42),
    }
}

fn priority_rank(pri: &str) -> u8 {
    match pri.trim().to_ascii_uppercase().as_str() {
        "P0" => 0,
        "P1" => 1,
        "P2" => 2,
        "P3" => 3,
        _ => 9,
    }
}

fn priority_colors(priority: &str, dark: bool) -> (Color, Color) {
    match priority.trim().to_ascii_uppercase().as_str() {
        "P0" => {
            if dark {
                (Color::rgb_u8(78, 28, 28), Color::rgb_u8(255, 134, 130))
            } else {
                (Color::rgb_u8(254, 236, 235), Color::rgb_u8(216, 48, 42))
            }
        }
        "P1" => {
            if dark {
                (Color::rgb_u8(76, 52, 18), Color::rgb_u8(255, 196, 102))
            } else {
                (Color::rgb_u8(255, 243, 224), Color::rgb_u8(204, 108, 0))
            }
        }
        _ => {
            if dark {
                (Color::rgb_u8(45, 48, 54), Color::rgb_u8(186, 192, 200))
            } else {
                (Color::rgb_u8(242, 243, 245), Color::rgb_u8(100, 106, 115))
            }
        }
    }
}

fn render_priority_pill(priority: &str, dark: bool) -> Div {
    let (bg, fg) = priority_colors(priority, dark);
    h_flex()
        .px(7.0)
        .py(2.0)
        .rounded(4.0)
        .bg(bg)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .child(
            text(priority.to_string())
                .size(11.0)
                .weight(600)
                .color(fg),
        )
}

fn avatar_color(owner: &str) -> Color {
    match owner {
        "Kay" => Color::rgb_u8(20, 86, 240),   // #1456F0
        "Alice" => Color::rgb_u8(128, 70, 243), // #8046F3
        "Bob" => Color::rgb_u8(0, 180, 42),     // #00B42A
        other => {
            let palette = [
                Color::rgb_u8(20, 86, 240),
                Color::rgb_u8(128, 70, 243),
                Color::rgb_u8(0, 180, 42),
                Color::rgb_u8(237, 109, 12),
                Color::rgb_u8(245, 74, 69),
                Color::rgb_u8(0, 166, 166),
            ];
            let hash: usize = other
                .bytes()
                .fold(0usize, |acc, b| acc.wrapping_add(b as usize));
            palette[hash % palette.len()]
        }
    }
}

fn render_avatar_dot(owner: &str, size: f32) -> Div {
    let initial = owner
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "U".to_string());
    h_flex()
        .w(size)
        .h(size)
        .flex_shrink_0()
        .rounded_full()
        .bg(avatar_color(owner))
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .size((size * 0.54).max(9.5))
                .weight(700)
                .color(Color::WHITE),
        )
}

fn short_due_date(date: &str) -> &str {
    // Convert "YYYY-MM-DD" to "MM-DD" for compact kanban cards
    if date.len() >= 10 && date.as_bytes().get(4) == Some(&b'-') {
        &date[5..10]
    } else {
        date
    }
}
