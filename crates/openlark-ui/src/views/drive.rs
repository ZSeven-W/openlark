use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::NavModule;
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::theme::OpenLarkTheme;

/// Drive & Wiki view matching `apps/web/src/pages/drive-page.tsx` and `wiki-spaces-page.tsx`.
pub fn render_drive_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let is_wiki = view.active_module == NavModule::Wiki;
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };

    if is_wiki {
        return render_wiki_view(view, profile, theme, entity, window);
    }

    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 120.0);

    let e_new = entity.clone();
    let e_srv = entity.clone();
    let e_folder = entity.clone();
    let e_tpl = entity.clone();
    let e_mine = entity.clone();
    let e_shared = entity.clone();
    let e_list_btn = entity.clone();
    let e_grid_btn = entity.clone();
    let e_root_crumb = entity.clone();
    let e_scroll = entity.clone();
    let new_title_focus = view.new_title_input.clone();
    let filter_q = cx
        .read_entity(&view.drive_filter_input)
        .value()
        .trim()
        .to_ascii_lowercase();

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
                    div().id("drive-page-title").child(
                        text("云盘")
                            .size(20.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                ),
        )
        .child(
            div().w(if compact { 170.0 } else { 240.0 }).child(
                Input::new("drive-filter-input", view.drive_filter_input.clone())
                    .theme(theme.kit),
            ),
        );

    let action_cards = h_flex()
        .w_full()
        .pl(extra_pl)
        .pr(extra_pr)
        .gap(12.0)
        .flex_wrap()
        .child(drive_card(
            "dr-new",
            icons::new_doc_glyph(24.0),
            "新建",
            "新建文档开始协作",
            compact,
            theme,
            move |win, app| {
                let fh = new_title_focus.read(app).focus_handle().clone();
                e_new.update(app, |this, tcx| {
                    this.create_dialog_open = true;
                    tcx.notify();
                });
                win.focus(&fh);
            },
        ))
        .child(drive_card(
            "dr-sync",
            icons::upload_glyph(24.0),
            "同步或导入",
            "连接纯 Rust Axum 服务",
            compact,
            theme,
            move |_, app| {
                e_srv.update(app, |this, tcx| {
                    this.server_dialog_open = true;
                    tcx.notify();
                });
            },
        ))
        .child(drive_card(
            "dr-folder",
            icons::folder_color(24.0),
            "新建文件夹",
            "在当前目录创建文件夹",
            compact,
            theme,
            move |_, app| {
                e_folder.update(app, |this, tcx| {
                    this.create_new_item("未命名文件夹", "folder", tcx);
                    tcx.notify();
                });
            },
        ))
        .child(drive_card(
            "dr-tpl",
            icons::template_glyph(24.0),
            "模板库",
            "选择模板快速新建",
            compact,
            theme,
            move |_, app| {
                e_tpl.update(app, |this, tcx| {
                    this.template_dialog_open = true;
                    tcx.notify();
                });
            },
        ));

    // Scope tabs + Grid/List switch matching `drive-page.tsx` line 313
    let scope_bar = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_end()
                .flex_wrap()
                .gap(10.0)
                .child(
                    h_flex()
                        .gap(18.0)
                        .items_center()
                        .child(
                            v_flex()
                                .id("dr-scope-mine")
                                .px(4.0)
                                .pt(4.0)
                                .gap(6.0)
                                .items_center()
                                .rounded(4.0)
                                .when(view.drive_shared_scope, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_mine.update(app, |this, tcx| {
                                        this.drive_shared_scope = false;
                                        this.active_drive_folder_id = None;
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text("我的文件夹")
                                        .size(14.0)
                                        .weight(if !view.drive_shared_scope { 600 } else { 400 })
                                        .color(if !view.drive_shared_scope {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.text_secondary
                                        }),
                                )
                                .child(div().w_full().h(2.0).bg(if !view.drive_shared_scope {
                                    theme.kit.accent
                                } else {
                                    Color::TRANSPARENT
                                })),
                        )
                        .child(
                            v_flex()
                                .id("dr-scope-shared")
                                .px(4.0)
                                .pt(4.0)
                                .gap(6.0)
                                .items_center()
                                .rounded(4.0)
                                .when(!view.drive_shared_scope, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_shared.update(app, |this, tcx| {
                                        this.drive_shared_scope = true;
                                        this.active_drive_folder_id = None;
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text("共享文件夹")
                                        .size(14.0)
                                        .weight(if view.drive_shared_scope { 600 } else { 400 })
                                        .color(if view.drive_shared_scope {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.text_secondary
                                        }),
                                )
                                .child(div().w_full().h(2.0).bg(if view.drive_shared_scope {
                                    theme.kit.accent
                                } else {
                                    Color::TRANSPARENT
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .id("dr-view-toggle")
                        .p(2.0)
                        .gap(2.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .child(
                            h_flex()
                                .id("dr-view-list")
                                .w(28.0)
                                .h(26.0)
                                .items_center()
                                .justify_center()
                                .rounded(5.0)
                                .cursor_pointer()
                                .when(!view.drive_grid_mode, |d| d.bg(theme.canvas_bg))
                                .when(view.drive_grid_mode, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .on_click(move |_, _, app| {
                                    e_list_btn.update(app, |this, tcx| {
                                        this.drive_grid_mode = false;
                                        tcx.notify();
                                    });
                                })
                                .child(icons::list_view(
                                    14.0,
                                    if !view.drive_grid_mode {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .id("dr-view-grid")
                                .w(28.0)
                                .h(26.0)
                                .items_center()
                                .justify_center()
                                .rounded(5.0)
                                .cursor_pointer()
                                .when(view.drive_grid_mode, |d| d.bg(theme.canvas_bg))
                                .when(!view.drive_grid_mode, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .on_click(move |_, _, app| {
                                    e_grid_btn.update(app, |this, tcx| {
                                        this.drive_grid_mode = true;
                                        tcx.notify();
                                    });
                                })
                                .child(icons::grid_view(
                                    14.0,
                                    if view.drive_grid_mode {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    },
                                )),
                        ),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut content = v_flex()
        .id("drive-scroll-inner")
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(16.0)
        .child(header)
        .child(action_cards)
        .child(scope_bar);

    // Full ancestor breadcrumb chain when inside a subfolder
    if let Some(fid) = view.active_drive_folder_id {
        let mut chain: Vec<(u64, String)> = Vec::new();
        let mut cursor = Some(fid);
        let mut guard = 0;
        while let Some(cur_id) = cursor {
            if guard > 16 {
                break;
            }
            guard += 1;
            if let Some(d) = view.snapshot.docs.iter().find(|d| d.id == cur_id) {
                chain.push((d.id, d.title.clone()));
                cursor = d.parent_id;
            } else {
                break;
            }
        }
        chain.reverse();

        let mut crumbs = h_flex().gap(4.0).items_center().flex_wrap().child(
            div()
                .id("dr-crumb-root")
                .px(6.0)
                .py(2.0)
                .rounded(4.0)
                .hover(|s| s.bg(theme.hover_bg))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_root_crumb.update(app, |this, tcx| {
                        this.active_drive_folder_id = None;
                        tcx.notify();
                    });
                })
                .child(
                    text(if view.drive_shared_scope {
                        "共享文件夹"
                    } else {
                        "我的文件夹"
                    })
                    .size(13.0)
                    .color(theme.kit.accent),
                ),
        );

        let last_idx = chain.len().saturating_sub(1);
        for (ci, (cid, cname)) in chain.into_iter().enumerate() {
            let is_last = ci == last_idx;
            crumbs = crumbs.child(icons::chevron_right(12.0, theme.kit.text_muted));
            if is_last {
                crumbs = crumbs.child(
                    div().px(4.0).py(2.0).child(
                        text(cname)
                            .size(13.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                );
            } else {
                let e_crumb = entity.clone();
                crumbs = crumbs.child(
                    div()
                        .id(("dr-crumb", ci))
                        .px(6.0)
                        .py(2.0)
                        .rounded(4.0)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_crumb.update(app, |this, tcx| {
                                this.active_drive_folder_id = Some(cid);
                                tcx.notify();
                            });
                        })
                        .child(text(cname).size(13.0).color(theme.kit.accent)),
                );
            }
        }
        content = content.child(crumbs);
    }

    // Folders Grid
    let folders: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind == "folder" && d.parent_id == view.active_drive_folder_id)
        .filter(|d| {
            view.active_drive_folder_id.is_some()
                || !view.drive_shared_scope
                || d.creator_name != view.snapshot.user.name
        })
        .filter(|d| filter_q.is_empty() || d.title.to_ascii_lowercase().contains(&filter_q))
        .collect();

    if !folders.is_empty() {
        let mut f_grid = h_flex().w_full().gap(10.0).flex_wrap();
        for (idx, f) in folders.iter().enumerate() {
            let fid = f.id;
            let e_open_f = entity.clone();
            let e_ren_f = entity.clone();
            let e_trash_f = entity.clone();
            let ren_focus = view.rename_input.clone();
            f_grid = f_grid.child(
                h_flex()
                    .id(("dr-folder-card", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(232.0))
                    .h(56.0)
                    .px(12.0)
                    .gap(6.0)
                    .items_center()
                    .justify_between()
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0)
                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                    .child(
                        h_flex()
                            .id(("dr-f-open", idx))
                            .flex_1()
                            .gap(8.0)
                            .items_center()
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open_f.update(app, |this, tcx| {
                                    this.active_drive_folder_id = Some(fid);
                                    tcx.notify();
                                });
                            })
                            .child(icons::folder_color(18.0))
                            .child(
                                text(f.title.clone())
                                    .size(13.0)
                                    .weight(500)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(2.0)
                            .items_center()
                            .child(icons::icon_button(
                                ("dr-f-ren", idx),
                                icons::edit(13.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, win, app| {
                                    let fh = ren_focus.read(app).focus_handle().clone();
                                    e_ren_f.update(app, |this, tcx| {
                                        this.open_rename_dialog(fid, tcx);
                                        tcx.notify();
                                    });
                                    win.focus(&fh);
                                },
                            ))
                            .child(icons::icon_button(
                                ("dr-f-del", idx),
                                icons::trash(13.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_trash_f.update(app, |this, tcx| {
                                        this.trash_doc(fid, tcx);
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
            );
        }
        content = content.child(f_grid);
    }

    // Documents inside current directory / scope
    let files: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter(|d| {
            if let Some(fid) = view.active_drive_folder_id {
                d.parent_id == Some(fid)
            } else if view.drive_shared_scope {
                d.creator_name != view.snapshot.user.name
            } else {
                true
            }
        })
        .filter(|d| filter_q.is_empty() || d.title.to_ascii_lowercase().contains(&filter_q))
        .collect();

    content = content.child(
        text(format!("文档 ({})", files.len()))
            .size(15.0)
            .weight(600)
            .color(theme.kit.text_primary),
    );

    if files.is_empty() {
        let filter_inp = view.drive_filter_input.clone();
        let e_clear = entity.clone();
        content = content.child(
            v_flex()
                .w_full()
                .p(36.0)
                .gap(10.0)
                .items_center()
                .justify_center()
                .child(
                    text(if filter_q.is_empty() {
                        "当前目录下暂无文档"
                    } else {
                        "没有匹配的文档"
                    })
                    .size(13.0)
                    .color(theme.kit.text_muted),
                )
                .when(!filter_q.is_empty(), |d| {
                    d.child(
                        Button::new("dr-clear-filter", "清空过滤")
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                filter_inp.update(app, |inp, icx| {
                                    inp.set_value("");
                                    icx.notify();
                                });
                                e_clear.update(app, |_, tcx| tcx.notify());
                            }),
                    )
                }),
        );
    } else if view.drive_grid_mode {
        let mut grid = h_flex().id("dr-file-grid").w_full().gap(12.0).flex_wrap();
        for (idx, doc) in files.iter().enumerate() {
            let did = doc.id;
            let e_open = entity.clone();
            let e_open_t = entity.clone();
            let e_star = entity.clone();
            let e_ren = entity.clone();
            let e_dup = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();
            grid = grid.child(
                v_flex()
                    .id(("dr-grid-card", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(248.0))
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0)
                    .hover(|s| s.border_color(theme.kit.accent))
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .id(("dr-g-preview", idx))
                            .w_full()
                            .h(88.0)
                            .items_center()
                            .justify_center()
                            .bg(theme.sidebar_bg)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open.update(app, |this, tcx| {
                                    this.open_doc(did, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(icons::file_kind(&doc.kind, 32.0)),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .p(12.0)
                            .gap(6.0)
                            .child(
                                v_flex()
                                    .id(("dr-g-title", idx))
                                    .w_full()
                                    .gap(2.0)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_open_t.update(app, |this, tcx| {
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
                                        text(format!(
                                            "{} · {} · {}",
                                            doc.location, doc.creator_name, doc.updated_at
                                        ))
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
                                        ("dr-g-star", idx),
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
                                        Button::new(("dr-g-ren", idx), "重命名")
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
                                        Button::new(("dr-g-dup", idx), "副本")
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
                                        Button::new(("dr-g-share", idx), "分享")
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
                                        Button::new(("dr-g-del", idx), "删除")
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
        let mut table = v_flex().id("dr-file-table").w_full();
        table = table
            .child(
                h_flex()
                    .w_full()
                    .h(36.0)
                    .px(8.0)
                    .gap(10.0)
                    .items_center()
                    .justify_between()
                    .child(
                        div().flex_1().child(
                            text("标题")
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                    )
                    .when(!compact, |d| {
                        d.child(
                            div().w(96.0).child(
                                text("所有者")
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                        .child(
                            div().w(96.0).child(
                                text("最近更新")
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                    })
                    .child(
                        div().w(if compact { 112.0 } else { 246.0 }).child(
                            text("操作")
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));

        for (idx, doc) in files.iter().enumerate() {
            let did = doc.id;
            let e_open = entity.clone();
            let e_star = entity.clone();
            let e_ren = entity.clone();
            let e_dup = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();

            table = table
                .child(
                    h_flex()
                        .id(("dr-file-row", idx))
                        .w_full()
                        .h(52.0)
                        .px(8.0)
                        .gap(10.0)
                        .items_center()
                        .justify_between()
                        .hover(|s| s.bg(theme.hover_bg))
                        .child(
                            h_flex()
                                .id(("dr-file-open", idx))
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
                                        .gap(1.0)
                                        .child(
                                            text(doc.title.clone())
                                                .size(13.5)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            text(doc.location.clone())
                                                .size(11.0)
                                                .color(theme.kit.text_muted),
                                        ),
                                ),
                        )
                        .when(!compact, |d| {
                            d.child(
                                div().w(96.0).child(
                                    text(doc.creator_name.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(96.0).child(
                                    text(doc.updated_at.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            h_flex()
                                .w(if compact { 112.0 } else { 246.0 })
                                .gap(2.0)
                                .items_center()
                                .child(icons::icon_button(
                                    ("dr-star", idx),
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
                                        Button::new(("dr-ren", idx), "重命名")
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
                                        Button::new(("dr-dup", idx), "副本")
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
                                        Button::new(("dr-share", idx), "分享")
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
                                })
                                .child(
                                    Button::new(("dr-del", idx), "删除")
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
        VScroll::new("drive-view", view.main_scroll_y, content)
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

fn render_wiki_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 110.0);
    let e_new_wiki = entity.clone();
    let e_new_page = entity.clone();
    let e_scroll = entity.clone();
    let wiki_name_focus = view.wiki_name_input.clone();

    let active_space = view
        .active_wiki_space_id
        .and_then(|sid| view.snapshot.wiki_spaces.iter().find(|s| s.id == sid))
        .or_else(|| view.snapshot.wiki_spaces.first());
    let active_space_id = active_space.map(|s| s.id);
    let active_space_name = active_space
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "知识空间".to_string());
    let active_space_desc = active_space
        .map(|s| s.description.clone())
        .unwrap_or_default();

    let header = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .pl(pad + extra_pl)
                .pr(pad + extra_pr)
                .pt(view.titlebar_inset + 14.0)
                .pb(14.0)
                .justify_between()
                .items_center()
                .gap(10.0)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            h_flex()
                                .w(36.0)
                                .h(36.0)
                                .flex_shrink_0()
                                .rounded(8.0)
                                .bg(theme.callout_bg)
                                .items_center()
                                .justify_center()
                                .child(icons::wiki(18.0, theme.kit.accent)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(2.0)
                                .child(
                                    text("知识库")
                                        .size(18.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!(
                                        "独立知识空间与结构化目录树 · 共 {} 个知识库",
                                        view.snapshot.wiki_spaces.len()
                                    ))
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    Button::new("wiki-new-btn", "+ 新建知识库")
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |win, app| {
                            let fh = wiki_name_focus.read(app).focus_handle().clone();
                            e_new_wiki.update(app, |this, tcx| {
                                this.wiki_create_open = true;
                                tcx.notify();
                            });
                            win.focus(&fh);
                        }),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut spaces_grid = h_flex().w_full().gap(12.0).flex_wrap();
    for (idx, sp) in view.snapshot.wiki_spaces.iter().enumerate() {
        let active = active_space_id == Some(sp.id);
        let sid = sp.id;
        let e_sel = entity.clone();
        spaces_grid = spaces_grid.child(
            v_flex()
                .id(("wiki-space-card", idx))
                .when(compact, |d| d.w_full())
                .when(!compact, |d| d.flex_1().min_w(240.0))
                .p(16.0)
                .gap(8.0)
                .overflow_hidden()
                .bg(if active {
                    theme.callout_bg
                } else {
                    theme.canvas_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .rounded(10.0)
                .when(!active, |d| {
                    d.hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.active_wiki_space_id = Some(sid);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(8.0)
                                .items_center()
                                .child(icons::wiki(16.0, theme.kit.accent))
                                .child(
                                    text(sp.name.clone())
                                        .size(15.0)
                                        .weight(700)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .when(active, |d| {
                            d.child(
                                Badge::new(("wiki-sp-active", idx), "当前")
                                    .variant(BadgeVariant::Accent)
                                    .theme(theme.kit),
                            )
                        }),
                )
                .child(
                    text(sp.description.clone())
                        .size(12.5)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(format!(
                        "{} 篇文档 · {} 位成员 · {}",
                        sp.doc_count, sp.member_count, sp.updated_at
                    ))
                    .size(11.5)
                    .color(theme.kit.text_muted),
                ),
        );
    }

    let wiki_docs: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .collect();

    let space_section_hdr = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(format!("{} · 空间词条文档 ({})", active_space_name, wiki_docs.len()))
                        .size(14.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .when(!active_space_desc.is_empty(), |d| {
                    d.child(
                        text(active_space_desc)
                            .size(12.0)
                            .color(theme.kit.text_muted),
                    )
                }),
        )
        .child(
            Button::new("wiki-new-page-btn", "+ 新建词条页面")
                .secondary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_new_page.update(app, |this, tcx| {
                        this.create_new_item("未命名知识库页面", "doc", tcx);
                        if let Some(sid) = this.active_wiki_space_id {
                            if let Some(sp) = this
                                .snapshot
                                .wiki_spaces
                                .iter_mut()
                                .find(|s| s.id == sid)
                            {
                                sp.doc_count += 1;
                                sp.updated_at = "刚刚".to_string();
                            }
                        }
                        tcx.notify();
                    });
                }),
        );

    let mut docs_list = v_flex().w_full();
    docs_list = docs_list.child(div().w_full().h(1.0).bg(theme.kit.border));
    for (idx, doc) in wiki_docs.into_iter().enumerate() {
        let did = doc.id;
        let e_open = entity.clone();
        let e_star = entity.clone();
        let e_ren = entity.clone();
        let ren_focus = view.rename_input.clone();
        docs_list = docs_list
            .child(
                h_flex()
                    .id(("wiki-doc-row", idx))
                    .w_full()
                    .h(48.0)
                    .px(10.0)
                    .gap(10.0)
                    .justify_between()
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .id(("wiki-doc-open", idx))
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
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .when(!compact, |d| {
                                d.child(
                                    text(format!("{} · {}", doc.location, doc.updated_at))
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                )
                            })
                            .child(icons::icon_button(
                                ("wiki-doc-star", idx),
                                icons::star(doc.starred, 14.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_star.update(app, |this, tcx| {
                                        this.toggle_star(did, tcx);
                                        tcx.notify();
                                    });
                                },
                            ))
                            .when(!compact, |d| {
                                d.child(icons::icon_button(
                                    ("wiki-doc-ren", idx),
                                    icons::edit(13.0, theme.kit.text_muted),
                                    24.0,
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
                            }),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    v_flex()
        .id("wiki-view")
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(header)
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new(
                    "wiki-scroll-viewport",
                    view.main_scroll_y,
                    v_flex()
                        .w_full()
                        .px(pad)
                        .py(20.0)
                        .gap(18.0)
                        .child(spaces_grid)
                        .child(space_section_hdr)
                        .child(docs_list),
                )
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
            ),
        )
}

fn drive_card(
    id: &'static str,
    icon: icons::SvgIcon,
    title: &'static str,
    desc: &'static str,
    compact: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(190.0))
        .h(64.0)
        .px(14.0)
        .gap(10.0)
        .items_center()
        .rounded(8.0)
        .overflow_hidden()
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .hover(|s| s.bg(theme.hover_bg))
        .cursor_pointer()
        .on_click(move |_, win, app| on_press(win, app))
        .child(
            h_flex()
                .w(32.0)
                .h(32.0)
                .flex_shrink_0()
                .rounded(7.0)
                .bg(theme.sidebar_bg)
                .items_center()
                .justify_center()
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
                .child(text(desc).size(11.5).color(theme.kit.text_muted)),
        )
}
