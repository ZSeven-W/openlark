use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{DocMeta, NavModule};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{HomeTab, HomeViewKind, OpenLarkAppView};
use crate::icons;
use crate::theme::OpenLarkTheme;

/// Home / Recent / Favorites page matching `apps/web/src/pages/home.tsx`.
pub fn render_home_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let page_title = match view.active_module {
        NavModule::Recent => "最近访问",
        NavModule::Favorites => "收藏",
        _ => "主页",
    };
    let is_subpage = matches!(view.active_module, NavModule::Recent | NavModule::Favorites);
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 120.0);

    let e_new_top = entity.clone();
    let e_scroll = entity.clone();

    let header = h_flex()
        .w_full()
        .h(64.0)
        .pl(extra_pl)
        .pr(extra_pr)
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .when_some(
                    super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                    |d, btn| d.child(btn),
                )
                .child(
                    div().id("home-page-title").child(
                        text(page_title)
                            .size(20.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                ),
        )
        .when(is_subpage, |d| {
            d.child(
                h_flex()
                    .id("home-new-doc-btn")
                    .h(30.0)
                    .px(12.0)
                    .gap(6.0)
                    .items_center()
                    .rounded(6.0)
                    .bg(theme.kit.accent)
                    .hover(|s| s.bg(theme.kit.accent_hover))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_new_top.update(app, |this, tcx| {
                            this.home_new_menu_open = !this.home_new_menu_open;
                            tcx.notify();
                        });
                    })
                    .child(icons::add(13.0, Color::WHITE))
                    .child(text("新建").size(13.0).weight(500).color(Color::WHITE))
                    .child(icons::chevron_down(12.0, Color::WHITE)),
            )
        });

    let mut content = v_flex()
        .id("home-scroll-inner")
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(16.0)
        .child(header);

    // 3 white bordered action cards matching `apps/web/src/pages/home.tsx` lines 333-342
    if !is_subpage {
        let e_act_new = entity.clone();
        let e_act_sync = entity.clone();
        let e_act_tpl = entity.clone();

        let cards_row = h_flex()
            .w_full()
            .pl(extra_pl)
            .pr(extra_pr)
            .gap(12.0)
            .flex_wrap()
            .child(action_card(
                "qa-create",
                icons::new_doc_glyph(26.0),
                "新建",
                "新建文档开始协作",
                true,
                view.home_new_menu_open,
                compact,
                theme,
                move |app| {
                    e_act_new.update(app, |this, tcx| {
                        this.home_new_menu_open = !this.home_new_menu_open;
                        tcx.notify();
                    });
                },
            ))
            .child(action_card(
                "qa-sync",
                icons::upload_glyph(26.0),
                "上传与导入",
                "同步 Rust 后端或导入文档",
                false,
                false,
                compact,
                theme,
                move |app| {
                    e_act_sync.update(app, |this, tcx| {
                        this.home_new_menu_open = false;
                        this.server_dialog_open = true;
                        tcx.notify();
                    });
                },
            ))
            .child(action_card(
                "qa-tpl",
                icons::template_glyph(26.0),
                "模板库",
                "选择模板快速新建",
                false,
                false,
                compact,
                theme,
                move |app| {
                    e_act_tpl.update(app, |this, tcx| {
                        this.home_new_menu_open = false;
                        this.template_dialog_open = true;
                        tcx.notify();
                    });
                },
            ));

        content = content.child(cards_row);
    }

    // Inline "新建" dropdown menu matching `apps/web/src/pages/home.tsx` lines 310-321
    if view.home_new_menu_open {
        let items = [
            ("文档", "doc", "未命名文档", false),
            ("表格", "sheet", "未命名表格", false),
            ("多维表格", "base", "未命名多维表格", false),
            ("幻灯片", "slides", "未命名幻灯片", false),
            ("画板", "board", "未命名画板", false),
            ("思维导图", "board", "未命名思维导图", true),
            ("文件夹", "folder", "未命名文件夹", false),
        ];
        let mut menu_box = v_flex()
            .id("home-new-dropdown")
            .w(240.0)
            .py(4.0)
            .bg(theme.canvas_bg)
            .border_1()
            .border_color(theme.kit.border)
            .rounded(8.0)
            .shadow_md();

        for (i, (label, kind, default_title, is_mindmap)) in items.iter().enumerate() {
            if *kind == "folder" {
                menu_box = menu_box.child(div().w_full().h(1.0).my(3.0).bg(theme.kit.border));
            }
            let e_item = entity.clone();
            let k = (*kind).to_string();
            let t = (*default_title).to_string();
            let mindmap = *is_mindmap;
            menu_box = menu_box.child(
                h_flex()
                    .id(("home-new-opt", i))
                    .w_full()
                    .h(36.0)
                    .px(14.0)
                    .gap(10.0)
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_item.update(app, |this, tcx| {
                            this.create_new_item(&t, &k, tcx);
                            if k == "board" {
                                this.board_mode_mindmap = mindmap;
                            }
                            tcx.notify();
                        });
                    })
                    .child(icons::file_kind(kind, 18.0))
                    .child(text(*label).size(13.5).color(theme.kit.text_primary)),
            );
        }
        content = content.child(
            h_flex()
                .w_full()
                .when(is_subpage, |d| d.justify_end())
                .child(menu_box),
        );
    }

    // Pinned docs collapsible strip matching `apps/web/src/pages/home.tsx` lines 350-371
    let pinned_docs: Vec<&DocMeta> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder" && d.pinned)
        .collect();

    if !is_subpage && !pinned_docs.is_empty() {
        let e_toggle_pins = entity.clone();
        let mut pin_section = v_flex().w_full().gap(10.0).child(
            h_flex()
                .id("home-pins-hdr")
                .px(4.0)
                .py(2.0)
                .gap(6.0)
                .items_center()
                .rounded(4.0)
                .hover(|s| s.bg(theme.hover_bg))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_toggle_pins.update(app, |this, tcx| {
                        this.home_pins_collapsed = !this.home_pins_collapsed;
                        tcx.notify();
                    });
                })
                .child(if view.home_pins_collapsed {
                    icons::chevron_right(13.0, theme.kit.text_muted)
                } else {
                    icons::chevron_down(13.0, theme.kit.text_muted)
                })
                .child(
                    text("置顶文档")
                        .size(13.0)
                        .weight(500)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    Badge::new("home-pin-cnt", format!("{}", pinned_docs.len())).theme(theme.kit),
                ),
        );

        if !view.home_pins_collapsed {
            let mut pin_row = h_flex().w_full().gap(10.0).flex_wrap();
            for (idx, doc) in pinned_docs.iter().enumerate() {
                let did = doc.id;
                let e_open = entity.clone();
                let e_unpin = entity.clone();
                pin_row = pin_row.child(
                    h_flex()
                        .id(("home-pin-card", idx))
                        .when(compact, |d| d.w_full())
                        .when(!compact, |d| d.w(240.0))
                        .px(14.0)
                        .py(10.0)
                        .gap(10.0)
                        .items_center()
                        .justify_between()
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .rounded(8.0)
                        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                        .child(
                            h_flex()
                                .id(("home-pin-open", idx))
                                .flex_1()
                                .gap(10.0)
                                .items_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_open.update(app, |this, tcx| {
                                        this.open_doc(did, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::file_kind(&doc.kind, 18.0))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .gap(2.0)
                                        .child(
                                            text(doc.title.clone())
                                                .size(13.0)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            text(format!("{} · {}", doc.location, doc.updated_at))
                                                .size(11.0)
                                                .color(theme.kit.text_muted),
                                        ),
                                ),
                        )
                        .child(icons::icon_button(
                            ("home-unpin", idx),
                            icons::close(13.0, theme.kit.text_muted),
                            24.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_unpin.update(app, |this, tcx| {
                                    this.toggle_pin(did, tcx);
                                    tcx.notify();
                                });
                            },
                        )),
                );
            }
            pin_section = pin_section.child(pin_row);
        }
        content = content.child(pin_section);
    }

    // Filter tabs + Type filter + List/Grid toggle matching `apps/web/src/pages/home.tsx` lines 372-377
    let active_tab = match view.active_module {
        NavModule::Favorites => HomeTab::Favorites,
        _ => view.home_tab,
    };
    let e_type_filter = entity.clone();
    let e_view_list = entity.clone();
    let e_view_grid = entity.clone();

    let tab_defs = [
        (HomeTab::Recent, "最近访问"),
        (HomeTab::Updated, "最近更新"),
        (HomeTab::Mine, "我创建的"),
        (HomeTab::Shared, "与我共享"),
        (HomeTab::Favorites, "收藏"),
    ];

    let mut tabs_row = h_flex().gap(22.0).items_center().flex_wrap();
    if is_subpage {
        tabs_row = tabs_row.child(
            div().pb(10.0).child(
                text(if view.active_module == NavModule::Favorites {
                    "收藏的文档"
                } else {
                    "最近访问"
                })
                .size(14.0)
                .weight(600)
                .color(theme.kit.text_primary),
            ),
        );
    } else {
        for (idx, (tab, label)) in tab_defs.iter().enumerate() {
            let is_active = *tab == active_tab;
            let t = *tab;
            let e_tab = entity.clone();
            tabs_row = tabs_row.child(
                v_flex()
                    .id(("home-tab", idx))
                    .px(4.0)
                    .pt(6.0)
                    .gap(8.0)
                    .items_center()
                    .rounded(4.0)
                    .when(!is_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_tab.update(app, |this, tcx| {
                            this.home_tab = t;
                            tcx.notify();
                        });
                    })
                    .child(
                        text(*label)
                            .size(14.0)
                            .weight(if is_active { 600 } else { 400 })
                            .color(if is_active {
                                theme.kit.accent
                            } else {
                                theme.kit.text_secondary
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(2.0)
                            .bg(if is_active {
                                theme.kit.accent
                            } else {
                                Color::TRANSPARENT
                            }),
                    ),
            );
        }
    }

    let filter_active = view.home_kind_filter != "all";
    let controls_right = h_flex()
        .gap(8.0)
        .items_center()
        .pb(6.0)
        .child(
            h_flex()
                .id("home-type-filter")
                .h(28.0)
                .px(8.0)
                .gap(4.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .when(filter_active, |d| d.bg(theme.active_bg))
                .when(!filter_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_type_filter.update(app, |this, tcx| {
                        this.cycle_home_kind_filter();
                        tcx.notify();
                    });
                })
                .child(
                    text(view.home_kind_filter_label())
                        .size(12.5)
                        .weight(if filter_active { 600 } else { 400 })
                        .color(if filter_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                )
                .child(icons::chevron_down(
                    12.0,
                    if filter_active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_muted
                    },
                )),
        )
        .child(
            h_flex()
                .p(2.0)
                .gap(2.0)
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .child(
                    h_flex()
                        .id("home-view-list")
                        .w(28.0)
                        .h(26.0)
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .cursor_pointer()
                        .when(view.home_view_kind == HomeViewKind::List, |d| {
                            d.bg(theme.canvas_bg)
                        })
                        .when(view.home_view_kind != HomeViewKind::List, |d| {
                            d.hover(|s| s.bg(theme.hover_bg))
                        })
                        .on_click(move |_, _, app| {
                            e_view_list.update(app, |this, tcx| {
                                this.home_view_kind = HomeViewKind::List;
                                tcx.notify();
                            });
                        })
                        .child(icons::list_view(
                            14.0,
                            if view.home_view_kind == HomeViewKind::List {
                                theme.kit.accent
                            } else {
                                theme.kit.text_muted
                            },
                        )),
                )
                .child(
                    h_flex()
                        .id("home-view-grid")
                        .w(28.0)
                        .h(26.0)
                        .items_center()
                        .justify_center()
                        .rounded(5.0)
                        .cursor_pointer()
                        .when(view.home_view_kind == HomeViewKind::Grid, |d| {
                            d.bg(theme.canvas_bg)
                        })
                        .when(view.home_view_kind != HomeViewKind::Grid, |d| {
                            d.hover(|s| s.bg(theme.hover_bg))
                        })
                        .on_click(move |_, _, app| {
                            e_view_grid.update(app, |this, tcx| {
                                this.home_view_kind = HomeViewKind::Grid;
                                tcx.notify();
                            });
                        })
                        .child(icons::grid_view(
                            14.0,
                            if view.home_view_kind == HomeViewKind::Grid {
                                theme.kit.accent
                            } else {
                                theme.kit.text_muted
                            },
                        )),
                ),
        );

    let bar_row = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_end()
                .flex_wrap()
                .gap(8.0)
                .child(tabs_row)
                .child(controls_right),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    content = content.child(bar_row);

    let filtered: Vec<&DocMeta> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter(|d| {
            view.home_kind_filter == "all" || d.kind == view.home_kind_filter
        })
        .filter(|d| match active_tab {
            HomeTab::Recent | HomeTab::Updated => true,
            HomeTab::Mine => d.creator_name == view.snapshot.user.name,
            HomeTab::Shared => d.creator_name != view.snapshot.user.name,
            HomeTab::Favorites => d.starred,
        })
        .collect();

    let all_ids: Vec<u64> = filtered.iter().map(|d| d.id).collect();
    if !view.selected_doc_ids.is_empty() {
        let e_sel_all = entity.clone();
        let e_b_fav = entity.clone();
        let e_b_pin = entity.clone();
        let e_b_trash = entity.clone();
        let e_b_clear = entity.clone();
        let batch_ids = all_ids.clone();
        let all_selected = !batch_ids.is_empty()
            && batch_ids
                .iter()
                .all(|id| view.selected_doc_ids.contains(id));

        content = content.child(
            h_flex()
                .id("home-batch-bar")
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .flex_wrap()
                .items_center()
                .bg(theme.callout_bg)
                .border_1()
                .border_color(theme.callout_border)
                .rounded(6.0)
                .child(
                    Button::new("batch-all", if all_selected { "取消全选" } else { "全选" })
                        .ghost()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let ids = batch_ids.clone();
                            e_sel_all.update(app, |this, tcx| {
                                if all_selected {
                                    this.clear_selected_docs();
                                } else {
                                    this.select_all_docs(ids);
                                }
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    text(format!("已选择 {} 项", view.selected_doc_ids.len()))
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("batch-fav", "收藏")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_b_fav.update(app, |this, tcx| {
                                this.batch_favorite_selected(tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("batch-pin", "置顶")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_b_pin.update(app, |this, tcx| {
                                this.batch_pin_selected(tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("batch-trash", "删除")
                        .destructive()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_b_trash.update(app, |this, tcx| {
                                this.batch_trash_selected(tcx);
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("batch-clear", "取消选择")
                        .ghost()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_b_clear.update(app, |this, tcx| {
                                this.clear_selected_docs();
                                tcx.notify();
                            });
                        }),
                ),
        );
    }

    if filtered.is_empty() {
        let empty_msg = if view.home_kind_filter != "all" {
            "没有此类型的文档"
        } else {
            match active_tab {
                HomeTab::Favorites => "还没有收藏的文档",
                HomeTab::Shared => "还没有与我共享的文档",
                HomeTab::Mine => "暂无我创建的文档",
                HomeTab::Recent => "还没有最近访问的文档",
                HomeTab::Updated => "暂无最近更新的文档",
            }
        };
        let e_empty_act = entity.clone();
        let has_filter = view.home_kind_filter != "all";
        content = content.child(
            v_flex()
                .w_full()
                .p(44.0)
                .gap(12.0)
                .items_center()
                .justify_center()
                .child(
                    h_flex()
                        .w(48.0)
                        .h(48.0)
                        .rounded(24.0)
                        .bg(theme.sidebar_bg)
                        .items_center()
                        .justify_center()
                        .child(if active_tab == HomeTab::Favorites {
                            icons::star(false, 22.0, theme.kit.text_muted)
                        } else {
                            icons::drive(22.0, theme.kit.text_muted)
                        }),
                )
                .child(text(empty_msg).size(13.5).color(theme.kit.text_muted))
                .child(
                    Button::new(
                        "home-empty-action",
                        if has_filter { "查看所有类型" } else { "+ 新建文档" },
                    )
                    .secondary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_empty_act.update(app, |this, tcx| {
                            if has_filter {
                                this.home_kind_filter = "all".to_string();
                            } else {
                                this.create_new_item("未命名文档", "doc", tcx);
                            }
                            tcx.notify();
                        });
                    }),
                ),
        );
    } else if view.home_view_kind == HomeViewKind::Grid {
        let mut grid = h_flex().w_full().gap(12.0).flex_wrap();
        for (idx, doc) in filtered.iter().enumerate() {
            let did = doc.id;
            let is_sel = view.selected_doc_ids.contains(&did);
            let e_sel = entity.clone();
            let e_open = entity.clone();
            let e_open_title = entity.clone();
            let e_star = entity.clone();
            let e_pin = entity.clone();
            let e_ren = entity.clone();
            let e_dup = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();
            grid = grid.child(
                v_flex()
                    .id(("home-grid-card", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(268.0))
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(if is_sel {
                        theme.kit.accent
                    } else {
                        theme.kit.border
                    })
                    .rounded(8.0)
                    .hover(|s| s.border_color(theme.kit.accent))
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(96.0)
                            .bg(if is_sel {
                                theme.callout_bg
                            } else {
                                theme.sidebar_bg
                            })
                            .child(
                                h_flex()
                                    .id(("home-g-preview", idx))
                                    .size_full()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_open.update(app, |this, tcx| {
                                            this.open_doc(did, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(icons::file_kind(&doc.kind, 34.0)),
                            )
                            .child(
                                h_flex()
                                    .id(("home-g-chk", idx))
                                    .absolute()
                                    .left(8.0)
                                    .top(8.0)
                                    .w(22.0)
                                    .h(22.0)
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_sel.update(app, |this, tcx| {
                                            this.toggle_select_doc(did);
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        h_flex()
                                            .w(16.0)
                                            .h(16.0)
                                            .rounded(3.0)
                                            .items_center()
                                            .justify_center()
                                            .bg(if is_sel {
                                                theme.kit.accent
                                            } else {
                                                theme.canvas_bg
                                            })
                                            .border_1()
                                            .border_color(if is_sel {
                                                theme.kit.accent
                                            } else {
                                                theme.kit.border_strong
                                            })
                                            .when(is_sel, |d| {
                                                d.child(icons::check(11.0, Color::WHITE))
                                            }),
                                    ),
                            ),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .p(12.0)
                            .gap(6.0)
                            .child(
                                v_flex()
                                    .id(("home-g-title", idx))
                                    .w_full()
                                    .gap(2.0)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_open_title.update(app, |this, tcx| {
                                            this.open_doc(did, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(doc.title.clone())
                                            .size(13.5)
                                            .weight(600)
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(format!("{} · {}", doc.creator_name, doc.updated_at))
                                            .size(11.0)
                                            .color(theme.kit.text_muted),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(2.0)
                                    .flex_wrap()
                                    .items_center()
                                    .child(icons::icon_button(
                                        ("home-g-star", idx),
                                        icons::star(doc.starred, 15.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_star.update(app, |this, tcx| {
                                                this.toggle_star(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(
                                        Button::new(
                                            ("home-g-pin", idx),
                                            if doc.pinned { "已置顶" } else { "置顶" },
                                        )
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_pin.update(app, |this, tcx| {
                                                this.toggle_pin(did, tcx);
                                                tcx.notify();
                                            });
                                        }),
                                    )
                                    .child(
                                        Button::new(("home-g-ren", idx), "重命名")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |win, app| {
                                                let fh = ren_focus.read(app).focus_handle().clone();
                                                e_ren.update(app, |this, tcx| {
                                                    this.open_rename_dialog(did, tcx);
                                                    tcx.notify();
                                                });
                                                win.focus(&fh);
                                            }),
                                    )
                                    .child(
                                        Button::new(("home-g-dup", idx), "副本")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_dup.update(app, |this, tcx| {
                                                    this.duplicate_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("home-g-share", idx), "分享")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_share.update(app, |this, tcx| {
                                                    this.open_doc(did, tcx);
                                                    this.share_drawer_open = true;
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("home-g-del", idx), "删除")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_trash.update(app, |this, tcx| {
                                                    this.trash_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    ),
                            ),
                    ),
            );
        }
        content = content.child(grid);
    } else {
        // Hairline 5-column table matching `apps/web/src/pages/home.tsx` lines 386-465
        let show_full_cols = profile.mode == LayoutMode::Expanded;
        let mut table = v_flex().id("home-doc-table").w_full();
        let time_col_label = if active_tab == HomeTab::Recent {
            "最近访问"
        } else {
            "最近更新"
        };

        if view.selected_doc_ids.is_empty() {
            let e_sel_all_hdr = entity.clone();
            let ids_for_hdr = all_ids.clone();
            table = table
                .child(
                    h_flex()
                        .w_full()
                        .h(38.0)
                        .px(8.0)
                        .gap(10.0)
                        .items_center()
                        .child(
                            h_flex()
                                .id("home-select-all-chk")
                                .w(24.0)
                                .h(24.0)
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    let ids = ids_for_hdr.clone();
                                    e_sel_all_hdr.update(app, |this, tcx| {
                                        this.select_all_docs(ids);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    div()
                                        .w(16.0)
                                        .h(16.0)
                                        .rounded(3.0)
                                        .bg(theme.canvas_bg)
                                        .border_1()
                                        .border_color(theme.kit.border_strong),
                                ),
                        )
                        .child(
                            div().flex_1().child(
                                text("标题")
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                        .when(show_full_cols, |d| {
                            d.child(
                                div().w(105.0).child(
                                    text("位置")
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                            .child(
                                div().w(84.0).child(
                                    text("所有者")
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                            .child(
                                div().w(96.0).child(
                                    text("创建时间")
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .when(!compact, |d| {
                            d.child(
                                div().w(86.0).child(
                                    text(time_col_label)
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            div().w(if compact { 126.0 } else { 276.0 }).child(
                                text("操作")
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        ),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border));
        }

        for (idx, doc) in filtered.iter().enumerate() {
            let did = doc.id;
            let is_sel = view.selected_doc_ids.contains(&did);
            let e_sel = entity.clone();
            let e_open = entity.clone();
            let e_star = entity.clone();
            let e_pin = entity.clone();
            let e_dup = entity.clone();
            let e_ren = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();

            table = table
                .child(
                    h_flex()
                        .id(("home-list-row", idx))
                        .w_full()
                        .h(54.0)
                        .px(8.0)
                        .gap(10.0)
                        .items_center()
                        .when(is_sel, |d| d.bg(theme.callout_bg))
                        .when(!is_sel, |d| d.hover(|s| s.bg(theme.hover_bg)))
                        .child(
                            h_flex()
                                .id(("home-row-chk", idx))
                                .w(24.0)
                                .h(24.0)
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_sel.update(app, |this, tcx| {
                                        this.toggle_select_doc(did);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    h_flex()
                                        .w(16.0)
                                        .h(16.0)
                                        .rounded(3.0)
                                        .items_center()
                                        .justify_center()
                                        .bg(if is_sel {
                                            theme.kit.accent
                                        } else {
                                            theme.canvas_bg
                                        })
                                        .border_1()
                                        .border_color(if is_sel {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.border_strong
                                        })
                                        .when(is_sel, |d| {
                                            d.child(icons::check(11.0, Color::WHITE))
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .id(("home-row-open", idx))
                                .flex_1()
                                .gap(10.0)
                                .items_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_open.update(app, |this, tcx| {
                                        this.open_doc(did, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::file_kind(&doc.kind, 18.0))
                                .child(
                                    text(doc.title.clone())
                                        .size(13.5)
                                        .weight(500)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .when(show_full_cols, |d| {
                            d.child(
                                div().w(105.0).child(
                                    text(doc.location.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(84.0).child(
                                    text(doc.creator_name.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(96.0).child(
                                    text(doc.created_at.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .when(!compact, |d| {
                            d.child(
                                div().w(86.0).child(
                                    text(doc.updated_at.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            h_flex()
                                .w(if compact { 126.0 } else { 276.0 })
                                .gap(2.0)
                                .items_center()
                                .child(icons::icon_button(
                                    ("home-star", idx),
                                    icons::star(doc.starred, 15.0, theme.kit.text_muted),
                                    26.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_star.update(app, |this, tcx| {
                                            this.toggle_star(did, tcx);
                                            tcx.notify();
                                        });
                                    },
                                ))
                                .when(!compact, |d| {
                                    d.child(
                                        Button::new(
                                            ("home-pin", idx),
                                            if doc.pinned { "已置顶" } else { "置顶" },
                                        )
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_pin.update(app, |this, tcx| {
                                                this.toggle_pin(did, tcx);
                                                tcx.notify();
                                            });
                                        }),
                                    )
                                    .child(
                                        Button::new(("home-ren", idx), "重命名")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |win, app| {
                                                let fh = ren_focus.read(app).focus_handle().clone();
                                                e_ren.update(app, |this, tcx| {
                                                    this.open_rename_dialog(did, tcx);
                                                    tcx.notify();
                                                });
                                                win.focus(&fh);
                                            }),
                                    )
                                    .child(
                                        Button::new(("home-dup", idx), "副本")
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_dup.update(app, |this, tcx| {
                                                    this.duplicate_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                })
                                .child(
                                    Button::new(("home-share-row", idx), "分享")
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_share.update(app, |this, tcx| {
                                                this.open_doc(did, tcx);
                                                this.share_drawer_open = true;
                                                tcx.notify();
                                            });
                                        }),
                                )
                                .child(
                                    Button::new(("home-trash", idx), "删除")
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_trash.update(app, |this, tcx| {
                                                this.trash_doc(did, tcx);
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border));
        }

        content = content.child(table);
    }

    div().size_full().child(
        VScroll::new("home-view", view.main_scroll_y, content)
            .bg(theme.canvas_bg)
            .theme(theme.kit)
            .on_scroll(move |dy, max_s, _, app| {
                e_scroll.update(app, |this, tcx| {
                    this.scroll_main_clamped(dy, max_s);
                    tcx.notify();
                });
            }),
    )
}

#[allow(clippy::too_many_arguments)]
fn action_card(
    id: &'static str,
    icon: icons::SvgIcon,
    title: &'static str,
    desc: &'static str,
    show_chevron: bool,
    active: bool,
    compact: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(210.0).max_w(305.0))
        .h(64.0)
        .px(16.0)
        .gap(12.0)
        .items_center()
        .rounded(8.0)
        .overflow_hidden()
        .bg(if active { theme.callout_bg } else { theme.canvas_bg })
        .border_1()
        .border_color(if active { theme.kit.accent } else { theme.kit.border })
        .hover(|s| s.bg(theme.hover_bg))
        .cursor_pointer()
        .on_click(move |_, _, app| on_press(app))
        .child(
            h_flex()
                .w(34.0)
                .h(34.0)
                .flex_shrink_0()
                .rounded(8.0)
                .items_center()
                .justify_center()
                .bg(theme.sidebar_bg)
                .child(icon),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(0.0)
                .overflow_hidden()
                .gap(2.0)
                .child(
                    text(title)
                        .size(14.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(desc)
                        .size(11.5)
                        .color(theme.kit.text_muted),
                ),
        )
        .when(show_chevron, |d| {
            d.child(icons::chevron_down(13.0, theme.kit.text_muted))
        })
}
