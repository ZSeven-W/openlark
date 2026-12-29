use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{DocMeta, NavModule};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{HomeTab, HomeViewKind, OpenLarkAppView, WikiTab};
use crate::i18n::{doc_kind_label, t};
use crate::icons;
use crate::theme::OpenLarkTheme;

/// Home / Recent / Favorites page with refined card hierarchy, Noema memory bridge, and decluttered table.
pub fn render_home_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let page_title = match view.active_module {
        NavModule::Recent => locale.text("最近访问","Recent"),
        NavModule::Favorites => locale.text("收藏","Starred"),
        _ => locale.text("主页","Home"),
    };
    let is_subpage = matches!(view.active_module, NavModule::Recent | NavModule::Favorites);
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 36.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 120.0);

    let e_new_top = entity.clone();
    let e_ask_ai = entity.clone();
    let e_scroll = entity.clone();

    let total_docs = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .count();
    let cortex_count = view.snapshot.noema.active_memory_count();
    let pending_count = view.snapshot.noema.pending_candidate_count();

    let header = h_flex()
        .w_full()
        .min_h(56.0)
        .pl(extra_pl)
        .pr(extra_pr)
        .items_center()
        .justify_between()
        .gap(12.0)
        .child(
            v_flex()
                .flex_1()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            div().id("home-page-title").child(
                                text(page_title)
                                    .size(if compact { 20.0 } else { 22.0 })
                                    .weight(700)
                                    .color(theme.kit.text_primary),
                            ),
                        ),
                )
                .when(!compact && !is_subpage, |d| {
                    d.child(
                        text(format!(
                            "{} · {} {} · {} Noema {}",
                            view.active_workspace_name(),
                            total_docs, locale.text("篇文档","Documents"),
                            cortex_count, locale.text("记忆","Memories")
                        ))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                    )
                }),
        )
        .child(
            h_flex()
                .flex_shrink_0()
                .gap(8.0)
                .items_center()
                .when(!is_subpage && profile.viewport_width >= 1060., |d| d.child(crate::workbench::controls::button(
                    "home-knowledge-hub", locale.text("知识中枢","Knowledge hub"),false,theme,entity.clone(),
                    |v,c|v.go_project("notebooks",c))))
                .when(!is_subpage, |d| d.child(crate::workbench::controls::button(
                    "home-workbench", locale.text("工作台","Workbench"),false,theme,entity.clone(),
                    |v,c|v.go_project("palette",c))))
                .when(!is_subpage, |d| {
                    d.child(
                        h_flex()
                            .id("home-ask-ai-pill")
                            .h(32.0)
                            .px(12.0)
                            .gap(6.0)
                            .items_center()
                            .rounded(8.0)
                            .bg(theme.memory_soft)
                            .border_1()
                            .border_color(theme.memory_border)
                            .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_ask_ai.update(app, |this, tcx| {
                                    this.workspace_ai_open = true;
                                    tcx.notify();
                                });
                            })
                            .child(icons::sparkles(14.0, theme.memory_accent))
                            .child(
                                text(t(locale, "home.ask_ai"))
                                    .size(12.5)
                                    .weight(600)
                                    .color(theme.memory_accent),
                            ),
                    )
                })
                .when(is_subpage, |d| {
                    d.child(
                        h_flex()
                            .id("home-new-doc-btn")
                            .h(32.0)
                            .px(12.0)
                            .gap(6.0)
                            .items_center()
                            .rounded(8.0)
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
                            .child(text(locale.text("新建","New")).size(13.0).weight(500).color(Color::WHITE))
                            .child(icons::chevron_down(12.0, Color::WHITE)),
                    )
                }),
        );

    let mut content = v_flex()
        .id("home-scroll-inner")
        .w_full()
        .max_w(1180.0)
        .px(pad)
        .pt(view.titlebar_inset + 12.0)
        .pb(48.0)
        .gap(20.0)
        .child(header);

    // 4 balanced quick-action cards
    if !is_subpage {
        let e_act_new = entity.clone();
        let e_act_sync = entity.clone();
        let e_act_tpl = entity.clone();
        let e_act_noema = entity.clone();
        let noema_desc = if pending_count > 0 {
            format!("{cortex_count} {} · {pending_count} {}",locale.text("条皮层","Memories"),locale.text("条待审核","Pending"))
        } else {
            format!("{cortex_count} {} · PageIndex",locale.text("条皮层记忆","Memories"))
        };

        let cards_row = h_flex()
            .w_full()
            .pl(extra_pl)
            .pr(extra_pr)
            .gap(12.0)
            .flex_wrap()
            .child(action_card(
                "qa-create",
                icons::new_doc_glyph(22.0),
                theme.active_bg,
                locale.text("新建","New"),
                locale.text("新建文档、表格或画板","New document"),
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
                icons::upload_glyph(22.0),
                theme.status_rev_bg,
                if view.web_storage { locale.text("云空间附件","Cloud attachments") } else { locale.text("上传与导入","Import and upload") },
                if view.web_storage { locale.text("上传、下载和管理文件","Upload and download files") } else { locale.text("同步 Rust 后端或导入文档","Import") },
                false,
                false,
                compact,
                theme,
                move |app| {
                    e_act_sync.update(app, |this, tcx| {
                        this.home_new_menu_open = false;
                        if this.web_storage {
                            this.web_action = Some("files");
                        } else {
                            this.open_settings(crate::views::settings::SettingsPage::Connection, tcx);
                        }
                        tcx.notify();
                    });
                },
            ))
            .child(action_card(
                "qa-tpl",
                icons::template_glyph(22.0),
                theme.status_done_bg,
                locale.text("模板库","Template library"),
                locale.text("选择结构化模板快速开始","Start with a template"),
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
            ))
            .child(action_card_owned(
                "qa-noema",
                icons::brain(20.0, theme.memory_accent),
                theme.memory_soft,
                t(locale, "home.noema_card"),
                noema_desc,
                false,
                false,
                compact,
                theme,
                move |app| {
                    e_act_noema.update(app, |this, tcx| {
                        this.home_new_menu_open = false;
                        this.wiki_tab = if this.snapshot.noema.pending_candidate_count() > 0 {
                            WikiTab::Hippocampus
                        } else {
                            WikiTab::Cortex
                        };
                        this.switch_module(NavModule::Wiki);
                        tcx.notify();
                    });
                },
            ));

        content = content.child(cards_row);
    }

    // Pinned docs collapsible strip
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
                    text(locale.text("置顶文档","Pinned"))
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(icons::count_badge(
                    "home-pin-cnt",
                    format!("{}", pinned_docs.len()),
                    theme.surface_subtle,
                    theme.kit.text_primary,
                    Some(theme.border_subtle),
                )),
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
                        .when(!compact, |d| d.flex_1().min_w(220.0).max_w(360.0))
                        .px(14.0)
                        .py(11.0)
                        .gap(10.0)
                        .items_center()
                        .justify_between()
                        .bg(theme.surface_card)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .rounded(10.0)
                        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                        .child(
                            h_flex()
                                .id(("home-pin-open", idx))
                                .flex_1()
                                .min_w(0.0)
                                .gap(10.0)
                                .items_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_open.update(app, |this, tcx| {
                                        this.open_doc(did, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    h_flex()
                                        .w(32.0)
                                        .h(32.0)
                                        .flex_shrink_0()
                                        .rounded(8.0)
                                        .bg(theme.surface_subtle)
                                        .items_center()
                                        .justify_center()
                                        .child(icons::file_kind(&doc.kind, 18.0)),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(0.0)
                                        .gap(2.0)
                                        .child(
                                            text(doc.title.clone())
                                                .size(13.0)
                                                .weight(600)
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

    // Filter tabs + Type filter + List/Grid toggle
    let active_tab = match view.active_module {
        NavModule::Favorites => HomeTab::Favorites,
        _ => view.home_tab,
    };
    let e_type_filter = entity.clone();
    let e_view_list = entity.clone();
    let e_view_grid = entity.clone();

    let tab_defs = [
        (HomeTab::Recent, locale.text("最近访问","Recent")),
        (HomeTab::Updated, locale.text("最近更新","Last modified")),
        (HomeTab::Mine, locale.text("我创建的","Created by me")),
        (HomeTab::Shared, locale.text("与我共享","Shared with me")),
        (HomeTab::Favorites, locale.text("收藏","Starred")),
    ];

    let mut tabs_row = h_flex().gap(20.0).items_center().flex_wrap();
    if is_subpage {
        tabs_row = tabs_row.child(
            div().pb(8.0).child(
                text(if view.active_module == NavModule::Favorites {
                    locale.text("收藏的文档","Starred")
                } else {
                    locale.text("最近访问","Recent")
                })
                .size(14.5)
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
                            .rounded(999.0)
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
                .h(30.0)
                .px(10.0)
                .gap(4.0)
                .items_center()
                .rounded(7.0)
                .border_1()
                .border_color(if filter_active {
                    theme.kit.accent
                } else {
                    theme.border_subtle
                })
                .bg(if filter_active {
                    theme.active_bg
                } else {
                    theme.surface_card
                })
                .cursor_pointer()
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
                .rounded(7.0)
                .bg(theme.surface_subtle)
                .border_1()
                .border_color(theme.border_subtle)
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
                            d.bg(theme.surface_card)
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
                            d.bg(theme.surface_card)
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
        .child(div().w_full().h(1.0).bg(theme.border_subtle));

    content = content.child(bar_row);

    let mut filtered: Vec<&DocMeta> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter(|d| view.home_kind_filter == "all" || d.kind == view.home_kind_filter)
        .filter(|d| match active_tab {
            HomeTab::Recent | HomeTab::Updated => true,
            HomeTab::Mine => d.creator_name == view.snapshot.user.name,
            HomeTab::Shared => d.creator_name != view.snapshot.user.name,
            HomeTab::Favorites => d.starred,
        })
        .collect();

    if active_tab==HomeTab::Recent {
        filtered.sort_by_key(|d|std::cmp::Reverse(view.snapshot.visits.get(&d.id).copied().unwrap_or_default()));
    }else if active_tab==HomeTab::Updated{
        filtered.sort_by(|a,b|b.updated_at.cmp(&a.updated_at));
    }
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
                .rounded(8.0)
                .child(
                    Button::new("batch-all", if all_selected { locale.text("取消全选","Clear selection") } else { locale.text("全选","Select all") })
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
                    Button::new("batch-fav", locale.text("收藏","Starred"))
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
                    Button::new("batch-pin", locale.text("置顶","Pin"))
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
                    Button::new("batch-trash", locale.text("删除","Delete"))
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
                    Button::new("batch-clear", locale.text("取消选择","Clear selection"))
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
            locale.text("没有此类型的文档","No matching documents")
        } else {
            match active_tab {
                HomeTab::Favorites => locale.text("还没有收藏的文档","No starred documents"),
                HomeTab::Shared => locale.text("还没有与我共享的文档","No documents yet"),
                HomeTab::Mine => locale.text("暂无我创建的文档","No documents yet"),
                HomeTab::Recent => locale.text("还没有最近访问的文档","No recent documents"),
                HomeTab::Updated => locale.text("暂无最近更新的文档","No documents yet"),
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
                .rounded(10.0)
                .border_1()
                .border_color(theme.border_subtle)
                .bg(theme.surface_subtle)
                .child(
                    h_flex()
                        .w(48.0)
                        .h(48.0)
                        .rounded(24.0)
                        .bg(theme.surface_card)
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
                        if has_filter {
                            locale.text("查看所有类型","All types")
                        } else {
                            locale.text("+ 新建文档","New document")
                        },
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
                    .bg(theme.surface_card)
                    .border_1()
                    .border_color(if is_sel {
                        theme.kit.accent
                    } else {
                        theme.border_subtle
                    })
                    .rounded(10.0)
                    .hover(|s| s.border_color(theme.kit.accent))
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(92.0)
                            .bg(if is_sel {
                                theme.callout_bg
                            } else {
                                theme.surface_subtle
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
                                    .child(icons::file_kind(&doc.kind, 32.0)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right(8.0)
                                    .top(8.0)
                                    .px(7.0)
                                    .py(2.0)
                                    .rounded(999.0)
                                    .bg(theme.surface_card)
                                    .border_1()
                                    .border_color(theme.border_subtle)
                                    .child(
                                        text(doc_kind_label(locale, &doc.kind))
                                            .size(10.0)
                                            .weight(600)
                                            .color(theme.kit.text_secondary),
                                    ),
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
                                            .rounded(4.0)
                                            .items_center()
                                            .justify_center()
                                            .bg(if is_sel {
                                                theme.kit.accent
                                            } else {
                                                theme.surface_card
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
                    .child(div().w_full().h(1.0).bg(theme.border_subtle))
                    .child(
                        v_flex()
                            .w_full()
                            .p(12.0)
                            .gap(8.0)
                            .child(
                                v_flex()
                                    .id(("home-g-title", idx))
                                    .w_full()
                                    .min_w(0.0)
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
                                    .justify_between()
                                    .items_center()
                                    .child(icons::icon_button(
                                        ("home-g-star", idx),
                                        icons::star(doc.starred, 14.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_star.update(app, |this, tcx| {
                                                this.toggle_star(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(icons::icon_button(
                                        ("home-g-pin", idx),
                                        icons::pin(
                                            doc.pinned,
                                            14.0,
                                            if doc.pinned {
                                                theme.kit.accent
                                            } else {
                                                theme.kit.text_muted
                                            },
                                        ),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_pin.update(app, |this, tcx| {
                                                this.toggle_pin(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(icons::icon_button(
                                        ("home-g-ren", idx),
                                        icons::edit(14.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, win, app| {
                                            let fh = ren_focus.read(app).focus_handle().clone();
                                            e_ren.update(app, |this, tcx| {
                                                this.open_rename_dialog(did, tcx);
                                                tcx.notify();
                                            });
                                            win.focus(&fh);
                                        },
                                    ))
                                    .child(icons::icon_button(
                                        ("home-g-dup", idx),
                                        icons::copy(14.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_dup.update(app, |this, tcx| {
                                                this.duplicate_doc(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(icons::icon_button(
                                        ("home-g-share", idx),
                                        icons::share(14.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_share.update(app, |this, tcx| {
                                                this.open_doc(did, tcx);
                                                this.share_drawer_open = true;
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(icons::icon_button(
                                        ("home-g-del", idx),
                                        icons::trash(14.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_trash.update(app, |this, tcx| {
                                                this.trash_doc(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    )),
                            ),
                    ),
            );
        }
        content = content.child(grid);
    } else {
        // Framed, spacious table with compact icon action buttons (zero right-edge clipping)
        let show_full_cols = profile.mode == LayoutMode::Expanded;
        let action_col_w = if compact { 96.0 } else { 184.0 };
        let mut table = v_flex()
            .id("home-doc-table")
            .w_full()
            .rounded(10.0)
            .border_1()
            .border_color(theme.border_subtle)
            .bg(theme.surface_card)
            .overflow_hidden();

        let time_col_label = if active_tab == HomeTab::Recent {
            locale.text("最近访问","Recent")
        } else {
            locale.text("最近更新","Last modified")
        };

        if view.selected_doc_ids.is_empty() {
            let e_sel_all_hdr = entity.clone();
            let ids_for_hdr = all_ids.clone();
            table = table
                .child(
                    h_flex()
                        .w_full()
                        .h(38.0)
                        .px(12.0)
                        .gap(10.0)
                        .items_center()
                        .bg(theme.surface_subtle)
                        .child(
                            h_flex()
                                .id("home-select-all-chk")
                                .w(24.0)
                                .h(24.0)
                                .flex_shrink_0()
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
                                        .w(15.0)
                                        .h(15.0)
                                        .rounded(4.0)
                                        .bg(theme.surface_card)
                                        .border_1()
                                        .border_color(theme.kit.border_strong),
                                ),
                        )
                        .child(
                            div().flex_1().min_w(0.0).child(
                                text(locale.text("标题","Title"))
                                    .size(12.0)
                                    .weight(500)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                        .when(show_full_cols, |d| {
                            d.child(
                                div().w(100.0).flex_shrink_0().child(
                                    text(locale.text("位置","Location"))
                                        .size(12.0)
                                        .weight(500)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                            .child(
                                div().w(76.0).flex_shrink_0().child(
                                    text(locale.text("所有者","Owner"))
                                        .size(12.0)
                                        .weight(500)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                            .child(
                                div().w(92.0).flex_shrink_0().child(
                                    text(locale.text("创建时间","Created"))
                                        .size(12.0)
                                        .weight(500)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .when(!compact, |d| {
                            d.child(
                                div().w(86.0).flex_shrink_0().child(
                                    text(time_col_label)
                                        .size(12.0)
                                        .weight(500)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            div().w(action_col_w).flex_shrink_0().child(
                                text(locale.text("操作","Actions"))
                                    .size(12.0)
                                    .weight(500)
                                    .color(theme.kit.text_muted),
                            ),
                        ),
                )
                .child(div().w_full().h(1.0).bg(theme.border_subtle));
        }

        let last_row = filtered.len().saturating_sub(1);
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
                        .h(52.0)
                        .px(12.0)
                        .gap(10.0)
                        .items_center()
                        .when(is_sel, |d| d.bg(theme.callout_bg))
                        .when(!is_sel, |d| d.hover(|s| s.bg(theme.hover_bg)))
                        .child(
                            h_flex()
                                .id(("home-row-chk", idx))
                                .w(24.0)
                                .h(24.0)
                                .flex_shrink_0()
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
                                        .w(15.0)
                                        .h(15.0)
                                        .rounded(4.0)
                                        .items_center()
                                        .justify_center()
                                        .bg(if is_sel {
                                            theme.kit.accent
                                        } else {
                                            theme.surface_card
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
                                .min_w(0.0)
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
                                div().w(100.0).flex_shrink_0().child(
                                    text(doc.location.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(76.0).flex_shrink_0().child(
                                    text(doc.creator_name.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(92.0).flex_shrink_0().child(
                                    text(doc.created_at.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .when(!compact, |d| {
                            d.child(
                                div().w(86.0).flex_shrink_0().child(
                                    text(if active_tab==HomeTab::Recent {
                                        crate::evidence::when_opened(view.snapshot.visits.get(&doc.id).copied(),locale)
                                    }else{doc.updated_at.chars().take(10).collect()})
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            h_flex()
                                .w(action_col_w)
                                .flex_shrink_0()
                                .gap(3.0)
                                .items_center()
                                .child(
                                    icons::icon_button(
                                        ("home-star", idx),
                                        icons::star(doc.starred, 15.0, theme.kit.text_muted),
                                        28.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_star.update(app, |this, tcx| {
                                                this.toggle_star(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    )
                                    .a11y_label(locale.text("收藏","Starred")),
                                )
                                .when(!compact, |d| {
                                    d.child(
                                        icons::icon_button(
                                            ("home-pin", idx),
                                            icons::pin(
                                                doc.pinned,
                                                15.0,
                                                if doc.pinned {
                                                    theme.kit.accent
                                                } else {
                                                    theme.kit.text_muted
                                                },
                                            ),
                                            28.0,
                                            theme.hover_bg,
                                            move |_, _, app| {
                                                e_pin.update(app, |this, tcx| {
                                                    this.toggle_pin(did, tcx);
                                                    tcx.notify();
                                                });
                                            },
                                        )
                                        .when(doc.pinned, |b| b.bg(theme.active_bg))
                                        .a11y_label(if doc.pinned { locale.text("取消置顶","Unpin") } else { locale.text("置顶","Pin") }),
                                    )
                                    .child(
                                        icons::icon_button(
                                            ("home-ren", idx),
                                            icons::edit(14.5, theme.kit.text_muted),
                                            28.0,
                                            theme.hover_bg,
                                            move |_, win, app| {
                                                let fh = ren_focus.read(app).focus_handle().clone();
                                                e_ren.update(app, |this, tcx| {
                                                    this.open_rename_dialog(did, tcx);
                                                    tcx.notify();
                                                });
                                                win.focus(&fh);
                                            },
                                        )
                                        .a11y_label(locale.text("重命名","Rename")),
                                    )
                                    .child(
                                        icons::icon_button(
                                            ("home-dup", idx),
                                            icons::copy(14.5, theme.kit.text_muted),
                                            28.0,
                                            theme.hover_bg,
                                            move |_, _, app| {
                                                e_dup.update(app, |this, tcx| {
                                                    this.duplicate_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            },
                                        )
                                        .a11y_label(locale.text("创建副本","Make a copy")),
                                    )
                                })
                                .child(
                                    icons::icon_button(
                                        ("home-share-row", idx),
                                        icons::share(14.5, theme.kit.text_muted),
                                        28.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_share.update(app, |this, tcx| {
                                                this.open_doc(did, tcx);
                                                this.share_drawer_open = true;
                                                tcx.notify();
                                            });
                                        },
                                    )
                                    .a11y_label(locale.text("分享","Share")),
                                )
                                .child(
                                    icons::icon_button(
                                        ("home-trash", idx),
                                        icons::trash(14.5, theme.kit.text_muted),
                                        28.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_trash.update(app, |this, tcx| {
                                                this.trash_doc(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    )
                                    .a11y_label(locale.text("移至回收站","Move to trash")),
                                ),
                        ),
                )
                .when(idx < last_row, |d| {
                    d.child(div().w_full().h(1.0).bg(theme.border_subtle))
                });
        }

        content = content.child(table);
    }

    let centered_scroll = h_flex().w_full().justify_center().child(content);
    let mut root = div().relative().size_full().child(
        VScroll::new("home-view", view.main_scroll_y, centered_scroll)
            .bg(theme.canvas_bg)
            .theme(theme.kit)
            .on_scroll(move |dy, max_s, _, app| {
                e_scroll.update(app, |this, tcx| {
                    this.scroll_main_clamped(dy, max_s);
                    tcx.notify();
                });
            }),
    );

    if view.home_new_menu_open {
        let e_dismiss = entity.clone();
        let items = [
            ("文档", "doc", "未命名文档", false),
            ("表格", "sheet", "未命名表格", false),
            ("多维表格", "base", "未命名多维表格", false),
            ("幻灯片", "slides", "未命名幻灯片", false),
            ("画板", "board", "未命名画板", false),
            ("思维导图", "board", "未命名思维导图", true),
            ("OpenPencil 设计稿", "design", "未命名设计稿", false),
            ("文件夹", "folder", "未命名文件夹", false),
        ];
        let mut menu_box = v_flex()
            .id("home-new-dropdown")
            .w(232.0)
            .py(6.0)
            .bg(theme.surface_card)
            .border_1()
            .border_color(theme.kit.border)
            .rounded(10.0)
            .shadow_md()
            .block_mouse();

        for (i, (label, kind, default_title, is_mindmap)) in items.iter().enumerate() {
            if *kind == "folder" {
                menu_box = menu_box.child(div().w_full().h(1.0).my(4.0).bg(theme.border_subtle));
            }
            let e_item = entity.clone();
            let k = (*kind).to_string();
            let t = (*default_title).to_string();
            let mindmap = *is_mindmap;
            let item_icon = if *kind == "design" {
                icons::design_color(18.0)
            } else {
                icons::file_kind(kind, 18.0)
            };
            menu_box = menu_box.child(
                h_flex()
                    .id(("home-new-opt", i))
                    .w_full()
                    .h(34.0)
                    .px(14.0)
                    .gap(10.0)
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_item.update(app, |this, tcx| {
                            if k == "design" {
                                this.home_new_menu_open = false;
                                this.switch_module(NavModule::Design);
                            } else {
                                this.create_new_item(&t, &k, tcx);
                                if k == "board" {
                                    this.board_mode_mindmap = mindmap;
                                }
                            }
                            tcx.notify();
                        });
                    })
                    .child(item_icon)
                    .child(text(*label).size(13.5).color(theme.kit.text_primary)),
            );
        }

        let dropdown_top = if is_subpage {
            view.titlebar_inset + 62.0
        } else {
            view.titlebar_inset + 164.0
        };
        let positioned_menu = if is_subpage {
            menu_box.absolute().top(dropdown_top).right(pad + extra_pr)
        } else {
            menu_box.absolute().top(dropdown_top).left(pad + extra_pl)
        };

        root = root
            .child(
                div()
                    .id("home-new-backdrop")
                    .absolute()
                    .top(0.0)
                    .left(0.0)
                    .size_full()
                    .on_click(move |_, _, app| {
                        e_dismiss.update(app, |this, tcx| {
                            this.home_new_menu_open = false;
                            tcx.notify();
                        });
                    }),
            )
            .child(positioned_menu);
    }

    root
}

#[allow(clippy::too_many_arguments)]
fn action_card(
    id: &'static str,
    icon: icons::SvgIcon,
    well_bg: Color,
    title: &'static str,
    desc: &'static str,
    show_chevron: bool,
    active: bool,
    compact: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut App) + 'static,
) -> Div {
    action_card_owned(
        id,
        icon,
        well_bg,
        title,
        desc.to_string(),
        show_chevron,
        active,
        compact,
        theme,
        on_press,
    )
}

#[allow(clippy::too_many_arguments)]
fn action_card_owned(
    id: &'static str,
    icon: icons::SvgIcon,
    well_bg: Color,
    title: &'static str,
    desc: String,
    show_chevron: bool,
    active: bool,
    compact: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(195.0))
        .h(72.0)
        .px(16.0)
        .gap(12.0)
        .items_center()
        .rounded(10.0)
        .overflow_hidden()
        .bg(if active {
            theme.callout_bg
        } else {
            theme.surface_card
        })
        .border_1()
        .border_color(if active {
            theme.kit.accent
        } else {
            theme.border_subtle
        })
        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
        .cursor_pointer()
        .on_click(move |_, _, app| on_press(app))
        .child(
            h_flex()
                .w(38.0)
                .h(38.0)
                .flex_shrink_0()
                .rounded(10.0)
                .items_center()
                .justify_center()
                .bg(well_bg)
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
                        .weight(600)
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
