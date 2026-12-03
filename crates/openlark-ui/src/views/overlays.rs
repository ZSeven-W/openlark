use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::responsive::LayoutProfile;

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::text_wrap::{hex_color, wrapped_markdown, wrapped_text};
use crate::theme::OpenLarkTheme;

thread_local! {
    static SEARCH_ACTIVE_IDX: Cell<usize> = const { Cell::new(0) };
    static WS_AI_SCROLL_Y: Cell<f32> = const { Cell::new(0.0) };
}

fn kind_cn_label(kind: &str) -> &'static str {
    match kind {
        "sheet" => "表格",
        "base" => "多维表格",
        "slides" => "幻灯片",
        "board" | "whiteboard" => "画板",
        "folder" => "文件夹",
        _ => "文档",
    }
}

fn theme_mode_label(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => "切换主题（当前：浅色）",
        ThemeMode::Dark => "切换主题（当前：深色）",
        ThemeMode::HighContrastLight => "切换主题（当前：高对比浅色）",
        ThemeMode::HighContrastDark => "切换主题（当前：高对比深色）",
    }
}

struct StarterTemplate {
    name: &'static str,
    desc: &'static str,
    color_hex: &'static str,
    body: &'static str,
}

const STARTER_TEMPLATES: [StarterTemplate; 6] = [
    StarterTemplate {
        name: "会议记录（简洁版）",
        desc: "议题、讨论结论与待办分配",
        color_hex: "#E8EFFF",
        body: "## 会议信息\n\n会议时间：\n\n参会人员：\n\n## 会议议题\n\n- 议题一\n\n## 讨论与结论\n\n- \n\n## 待办事项\n\n- [ ] 待办事项",
    },
    StarterTemplate {
        name: "工作周报",
        desc: "本周成果、下周计划与阻塞协助",
        color_hex: "#F2F4F8",
        body: "## 本周工作\n\n- 工作进展\n\n## 下周计划\n\n- 计划事项\n\n## 需要协助\n\n- ",
    },
    StarterTemplate {
        name: "待办清单",
        desc: "个人/团队迭代 Checklist",
        color_hex: "#EEF6F2",
        body: "## 本周待办\n\n- [ ] 任务一\n- [ ] 任务二\n\n## 已完成\n\n- [x] 已完成事项",
    },
    StarterTemplate {
        name: "长期项目方案与执行",
        desc: "项目背景、目标、里程碑与风险",
        color_hex: "#F6F1EB",
        body: "## 项目背景\n\n在这里描述项目背景。\n\n## 项目目标\n\n- 目标一\n\n## 执行计划\n\n- [ ] 任务与负责人\n\n## 风险与问题\n\n- ",
    },
    StarterTemplate {
        name: "读书笔记",
        desc: "书籍摘要、核心观点与实践思考",
        color_hex: "#F6EFFF",
        body: "## 基本信息\n\n书名：\n\n作者：\n\n## 核心观点\n\n- \n\n## 我的思考\n\n- ",
    },
    StarterTemplate {
        name: "项目简报",
        desc: "高层同步与阶段进度概览",
        color_hex: "#FFF1ED",
        body: "## 项目概览\n\n项目名称：\n\n## 当前进展\n\n- \n\n## 下一步计划\n\n- ",
    },
];

/// Right-hand Share Drawer matching `apps/web/src/components/share-dialog.tsx`.
pub fn render_share_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_close = entity.clone();
    let e_invite = entity.clone();
    let e_invite_key = entity.clone();
    let e_role = entity.clone();
    let e_copy = entity.clone();
    let inv_input = view.invite_email_input.clone();
    let inv_input_key = view.invite_email_input.clone();

    let mut collabs = v_flex().w_full().gap(8.0);
    for (idx, c) in view.snapshot.collaborators.iter().enumerate() {
        let av_bg = hex_color(&c.color_hex, theme.kit.accent);
        let is_owner = c.role == "所有者";
        let email_role = c.email.clone();
        let email_rm = c.email.clone();
        let e_c_role = entity.clone();
        let e_c_rm = entity.clone();
        collabs = collabs.child(
            h_flex()
                .id(("share-collab", idx))
                .w_full()
                .py(6.0)
                .justify_between()
                .items_center()
                .gap(6.0)
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(
                            h_flex()
                                .w(28.0)
                                .h(28.0)
                                .rounded(14.0)
                                .bg(av_bg)
                                .items_center()
                                .justify_center()
                                .child(
                                    text(c.initials.clone())
                                        .size(11.5)
                                        .weight(700)
                                        .color(Color::WHITE),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap(1.0)
                                .child(
                                    text(c.name.clone())
                                        .size(12.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(c.email.clone())
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(if is_owner {
                    Badge::new(("share-role", idx), c.role.clone())
                        .variant(BadgeVariant::Accent)
                        .theme(theme.kit)
                        .into_any_element()
                } else {
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(
                            h_flex()
                                .id(("share-role", idx))
                                .h(24.0)
                                .px(8.0)
                                .gap(3.0)
                                .items_center()
                                .rounded(5.0)
                                .bg(theme.sidebar_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    let target = email_role.clone();
                                    e_c_role.update(app, |this, tcx| {
                                        if let Some(col) = this
                                            .snapshot
                                            .collaborators
                                            .iter_mut()
                                            .find(|x| x.email == target)
                                        {
                                            col.role = if col.role == "可编辑" {
                                                "可阅读".to_string()
                                            } else {
                                                "可编辑".to_string()
                                            };
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(c.role.clone())
                                        .size(11.5)
                                        .color(theme.kit.text_primary),
                                )
                                .child(icons::chevron_down(10.0, theme.kit.text_muted)),
                        )
                        .child(icons::icon_button(
                            ("share-rm", idx),
                            icons::close(12.0, theme.kit.text_muted),
                            22.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                let target = email_rm.clone();
                                e_c_rm.update(app, |this, tcx| {
                                    this.snapshot
                                        .collaborators
                                        .retain(|x| x.email != target);
                                    tcx.notify();
                                });
                            },
                        ))
                        .into_any_element()
                }),
        );
    }

    v_flex()
        .id("share-drawer-pane")
        .w(320.0)
        .h_full()
        .px(16.0)
        .pt(16.0 + view.titlebar_inset)
        .pb(16.0)
        .gap(14.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text("分享与协作权限")
                        .size(15.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "share-close-btn",
                    icons::close(14.0, theme.kit.text_muted),
                    26.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.share_drawer_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .on_key_down(move |ev, _, app| {
                            if ev.keystroke.key == "enter" {
                                let email = inv_input_key.read(app).value().to_string();
                                e_invite_key.update(app, |this, tcx| {
                                    this.invite_collaborator(&email, tcx);
                                    tcx.notify();
                                });
                                true
                            } else if ev.keystroke.key == "escape" {
                                e_invite_key.update(app, |this, tcx| {
                                    this.share_drawer_open = false;
                                    tcx.notify();
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .child(Input::new("share-invite-input", inv_input.clone()).theme(theme.kit)),
                )
                .child(
                    Button::new("share-invite-btn", "邀请")
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let email = inv_input.read(app).value().to_string();
                            e_invite.update(app, |this, tcx| {
                                this.invite_collaborator(&email, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .gap(6.0)
                .child(
                    text("文档协作者")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(collabs),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .w_full()
                .gap(8.0)
                .child(
                    text("链接分享权限")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .p(10.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .rounded(8.0)
                        .child(
                            text("获得链接的组织成员")
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Button::new("share-link-role-btn", view.share_link_role.clone())
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_role.update(app, |this, tcx| {
                                        this.share_link_role = match this.share_link_role.as_str() {
                                            "可阅读" => "可编辑",
                                            "可编辑" => "仅受邀成员",
                                            _ => "可阅读",
                                        }
                                        .to_string();
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .when_some(view.share_link_url.clone(), |d, url| {
                    d.child(
                        div()
                            .w_full()
                            .p(8.0)
                            .rounded(6.0)
                            .bg(theme.sidebar_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .child(
                                text(url)
                                    .size(11.5)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .id("share-copy-link-btn")
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_copy.update(app, |this, tcx| {
                                this.copy_share_link(tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::link(14.0, theme.kit.text_primary))
                        .child(
                            text("复制文档链接")
                                .size(13.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        ),
                ),
        )
}

pub fn render_overlays(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    _window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let dialog_w = (profile.viewport_width - 32.0).clamp(280.0, 520.0);

    // 1. Global Search Dialog (Cmd+J)
    let search_q = cx
        .read_entity(&view.search_input)
        .value()
        .trim()
        .to_ascii_lowercase();
    let e_search_close = entity.clone();
    let e_search_close_btn = entity.clone();
    let e_search_enter = entity.clone();
    let e_search_clear = entity.clone();
    let search_inp_clear = view.search_input.clone();

    let matching_docs: Vec<(&openlark_core::model::DocMeta, bool)> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter_map(|d| {
            if search_q.is_empty() {
                return Some((d, false));
            }
            let title_hit = d.title.to_ascii_lowercase().contains(&search_q)
                || d.location.to_ascii_lowercase().contains(&search_q)
                || d.creator_name.to_ascii_lowercase().contains(&search_q);
            if title_hit {
                return Some((d, false));
            }
            let body_hit = view
                .snapshot
                .doc_contents
                .iter()
                .find(|c| c.doc_id == d.id)
                .is_some_and(|c| c.markdown.to_ascii_lowercase().contains(&search_q));
            if body_hit {
                Some((d, true))
            } else {
                None
            }
        })
        .take(6)
        .collect();

    let match_count = matching_docs.len();
    let active_idx = if match_count == 0 {
        0
    } else {
        let cur = SEARCH_ACTIVE_IDX.with(|c| c.get());
        let clamped = cur.min(match_count - 1);
        SEARCH_ACTIVE_IDX.with(|c| c.set(clamped));
        clamped
    };
    let selected_hit_id = matching_docs.get(active_idx).map(|(d, _)| d.id);

    let mut search_results = v_flex().w_full().gap(6.0);
    if matching_docs.is_empty() {
        search_results = search_results.child(
            v_flex()
                .w_full()
                .py(28.0)
                .gap(8.0)
                .items_center()
                .justify_center()
                .child(
                    text("未找到匹配的文档或正文内容")
                        .size(13.0)
                        .color(theme.kit.text_muted),
                )
                .child(
                    Button::new("search-clear-btn", "清空搜索词")
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            search_inp_clear.update(app, |inp, icx| {
                                inp.set_value("");
                                icx.notify();
                            });
                            SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                            e_search_clear.update(app, |_, tcx| tcx.notify());
                        }),
                ),
        );
    } else {
        for (idx, (doc, matched_body)) in matching_docs.iter().enumerate() {
            let did = doc.id;
            let is_selected = idx == active_idx;
            let e_open = entity.clone();
            let subtitle = if *matched_body {
                format!("{} · 匹配正文", doc.location)
            } else {
                format!("{} · {}", doc.location, doc.updated_at)
            };
            search_results = search_results.child(
                h_flex()
                    .id(("search-hit", idx))
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .justify_between()
                    .items_center()
                    .bg(if is_selected {
                        theme.active_bg
                    } else {
                        theme.sidebar_bg
                    })
                    .border_1()
                    .border_color(if is_selected {
                        theme.kit.accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .rounded(6.0)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                        e_open.update(app, |this, tcx| {
                            this.open_doc(did, tcx);
                            tcx.notify();
                        });
                    })
                    .child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .child(icons::file_kind(&doc.kind, 16.0))
                            .child(
                                v_flex()
                                    .gap(1.0)
                                    .child(
                                        text(doc.title.clone())
                                            .size(13.0)
                                            .weight(if is_selected { 600 } else { 400 })
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(subtitle)
                                            .size(11.0)
                                            .color(theme.kit.text_muted),
                                    ),
                            ),
                    )
                    .child(
                        Badge::new(("sh-kind", idx), kind_cn_label(&doc.kind)).theme(theme.kit),
                    ),
            );
        }
    }

    let search_dialog = Dialog::new("global-search-dialog", view.search_open, "全局搜索空间")
        .size(dialog_w, 400.0)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(10.0)
                .child(
                    div()
                        .w_full()
                        .on_key_down(move |ev, _, app| match ev.keystroke.key.as_str() {
                            "arrowdown" => {
                                if match_count > 0 {
                                    SEARCH_ACTIVE_IDX.with(|c| c.set((c.get() + 1) % match_count));
                                    e_search_enter.update(app, |_, tcx| tcx.notify());
                                }
                                true
                            }
                            "arrowup" => {
                                if match_count > 0 {
                                    SEARCH_ACTIVE_IDX.with(|c| {
                                        c.set((c.get() + match_count - 1) % match_count)
                                    });
                                    e_search_enter.update(app, |_, tcx| tcx.notify());
                                }
                                true
                            }
                            "enter" => {
                                if let Some(id) = selected_hit_id {
                                    SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                                    e_search_enter.update(app, |this, tcx| {
                                        this.open_doc(id, tcx);
                                        tcx.notify();
                                    });
                                    return true;
                                }
                                false
                            }
                            "escape" => {
                                SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                                e_search_enter.update(app, |this, tcx| {
                                    this.search_open = false;
                                    tcx.notify();
                                });
                                true
                            }
                            _ => false,
                        })
                        .child(
                            Input::new("search-dlg-input", view.search_input.clone())
                                .theme(theme.kit),
                        ),
                )
                .child(search_results),
        )
        .footer(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text("↑↓ 选择 · Enter 打开 · Esc 关闭")
                        .size(11.5)
                        .color(theme.kit.text_muted),
                )
                .child(
                    Button::new("search-close-btn", "关闭")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                            e_search_close_btn.update(app, |this, tcx| {
                                this.search_open = false;
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            SEARCH_ACTIVE_IDX.with(|c| c.set(0));
            e_search_close.update(app, |this, tcx| {
                this.search_open = false;
                tcx.notify();
            });
        });

    // 2. Create Document Dialog
    let e_create_dismiss = entity.clone();
    let e_create_cancel = entity.clone();
    let e_create_ok = entity.clone();
    let e_create_enter = entity.clone();
    let e_create_kind = entity.clone();
    let title_state = view.new_title_input.clone();
    let title_state_enter = view.new_title_input.clone();
    let kind_idx = match view.create_kind.as_str() {
        "sheet" => 1,
        "base" => 2,
        "slides" => 3,
        "board" => 4,
        _ => 0,
    };

    let create_dialog = Dialog::new("create-doc-dialog", view.create_dialog_open, "新建协同文档")
        .size(dialog_w, 260.0)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(10.0)
                .child(
                    SegmentedControl::new(
                        "create-kind-seg",
                        "文档类型",
                        vec![
                            SegmentItem::new("doc", "文档"),
                            SegmentItem::new("sheet", "表格"),
                            SegmentItem::new("base", "多维表"),
                            SegmentItem::new("slides", "PPT"),
                            SegmentItem::new("board", "画板"),
                        ],
                        kind_idx,
                    )
                    .theme(theme.kit)
                    .on_change(move |idx, _, app| {
                        e_create_kind.update(app, |this, tcx| {
                            this.create_kind = match idx {
                                1 => "sheet",
                                2 => "base",
                                3 => "slides",
                                4 => "board",
                                _ => "doc",
                            }
                            .to_string();
                            tcx.notify();
                        });
                    }),
                )
                .child(
                    div()
                        .w_full()
                        .on_key_down(move |ev, _, app| {
                            if ev.keystroke.key == "enter" {
                                let t = title_state_enter.read(app).value().to_string();
                                e_create_enter.update(app, |this, tcx| {
                                    let k = this.create_kind.clone();
                                    this.create_new_item(&t, &k, tcx);
                                    tcx.notify();
                                });
                                true
                            } else if ev.keystroke.key == "escape" {
                                e_create_enter.update(app, |this, tcx| {
                                    this.create_dialog_open = false;
                                    tcx.notify();
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .child(Input::new("new-doc-title", title_state.clone()).theme(theme.kit)),
                ),
        )
        .footer(
            h_flex()
                .gap(8.0)
                .child(
                    Button::new("create-cancel", "取消")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_create_cancel.update(app, |this, tcx| {
                                this.create_dialog_open = false;
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("create-confirm", "创建并打开")
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let t = title_state.read(app).value().to_string();
                            e_create_ok.update(app, |this, tcx| {
                                let k = this.create_kind.clone();
                                this.create_new_item(&t, &k, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            e_create_dismiss.update(app, |this, tcx| {
                this.create_dialog_open = false;
                tcx.notify();
            });
        });

    // 3. Rust Server Connection Dialog
    let e_srv_dismiss = entity.clone();
    let e_srv_cancel = entity.clone();
    let e_srv_connect = entity.clone();
    let e_srv_enter = entity.clone();
    let srv_state = view.server_url_input.clone();
    let srv_state_enter = view.server_url_input.clone();

    let server_dialog = Dialog::new(
        "server-conn-dialog",
        view.server_dialog_open,
        "连接纯 Rust 后端服务",
    )
    .size(dialog_w, 250.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(
                text("输入 openlark-server 地址（已用 Axum 替换原 Go API）：")
                    .size(12.0)
                    .color(theme.kit.text_secondary),
            )
            .child(
                div()
                    .w_full()
                    .on_key_down(move |ev, _, app| {
                        if ev.keystroke.key == "enter" {
                            let url = srv_state_enter.read(app).value().to_string();
                            e_srv_enter.update(app, |this, tcx| {
                                this.connect_server(&url, tcx);
                                tcx.notify();
                            });
                            true
                        } else if ev.keystroke.key == "escape" {
                            e_srv_enter.update(app, |this, tcx| {
                                this.server_dialog_open = false;
                                tcx.notify();
                            });
                            true
                        } else {
                            false
                        }
                    })
                    .child(Input::new("srv-url-input", srv_state.clone()).theme(theme.kit)),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text(format!(
                            "当前账号：{} ({})",
                            view.snapshot.user.name, view.snapshot.user.email
                        ))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                    )
                    .child(
                        Badge::new(
                            "srv-status-badge",
                            if view.server_connected {
                                "已连接"
                            } else {
                                "本地模式"
                            },
                        )
                        .variant(if view.server_connected {
                            BadgeVariant::Accent
                        } else {
                            BadgeVariant::Default
                        })
                        .theme(theme.kit),
                    ),
            ),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("srv-cancel", "关闭")
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_srv_cancel.update(app, |this, tcx| {
                            this.server_dialog_open = false;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("srv-connect", "连接并同步")
                    .primary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let url = srv_state.read(app).value().to_string();
                        e_srv_connect.update(app, |this, tcx| {
                            this.connect_server(&url, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        e_srv_dismiss.update(app, |this, tcx| {
            this.server_dialog_open = false;
            tcx.notify();
        });
    });

    // 4. Template Library Dialog matching `apps/web/src/pages/template-library.tsx`
    let e_tpl_dismiss = entity.clone();
    let e_tpl_close = entity.clone();
    let is_dark = matches!(
        view.theme_mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let mut tpl_grid = h_flex().w_full().gap(10.0).flex_wrap();
    for (idx, tpl) in STARTER_TEMPLATES.iter().enumerate() {
        let e_pick = entity.clone();
        let name = tpl.name;
        let body = tpl.body;
        let swatch = hex_color(tpl.color_hex, theme.sidebar_bg);
        let card_bg = if is_dark { theme.sidebar_bg } else { swatch };
        tpl_grid = tpl_grid.child(
            v_flex()
                .id(("tpl-card", idx))
                .w(218.0)
                .bg(card_bg)
                .border_1()
                .border_color(theme.kit.border)
                .rounded(8.0)
                .overflow_hidden()
                .hover(|s| s.border_color(theme.kit.accent))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_pick.update(app, |this, tcx| {
                        this.create_from_template(name, body, tcx);
                        tcx.notify();
                    });
                })
                .when(is_dark, |d| d.child(div().w_full().h(4.0).bg(swatch)))
                .child(
                    v_flex()
                        .w_full()
                        .p(12.0)
                        .gap(6.0)
                        .child(
                            text(tpl.name)
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(tpl.desc)
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                        ),
                ),
        );
    }

    let tpl_dialog = Dialog::new("template-library-dialog", view.template_dialog_open, "模板库 · 选择模板快速新建")
        .size((dialog_w + 60.0).min(profile.viewport_width - 24.0), 390.0)
        .theme(theme.kit)
        .body(tpl_grid)
        .footer(
            Button::new("tpl-close", "取消")
                .secondary()
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_tpl_close.update(app, |this, tcx| {
                        this.template_dialog_open = false;
                        tcx.notify();
                    });
                }),
        )
        .on_dismiss(move |_, app| {
            e_tpl_dismiss.update(app, |this, tcx| {
                this.template_dialog_open = false;
                tcx.notify();
            });
        });

    // 5. Workspace AI Dialog matching `apps/web/src/components/workspace-ai-dialog.tsx`
    let e_ai_dismiss = entity.clone();
    let e_ai_close = entity.clone();
    let e_ai_clear = entity.clone();
    let e_ai_scroll = entity.clone();
    let e_ai_p1 = entity.clone();
    let e_ai_p2 = entity.clone();
    let e_ai_p3 = entity.clone();
    let e_ai_send = entity.clone();
    let e_ai_enter = entity.clone();
    let ai_inp = view.ai_input.clone();
    let ai_inp_enter = view.ai_input.clone();

    let ws_ai_w = (profile.viewport_width - 32.0).min(680.0).max(320.0);
    let ws_ai_h = (profile.viewport_height - 48.0).min(560.0).max(360.0);
    let ws_wrap_units = ((ws_ai_w - 86.0) / 7.2).floor().max(26.0) as usize;
    let ws_scroll_y = WS_AI_SCROLL_Y.with(|c| c.get());
    let indexed_count = view.snapshot.docs.iter().filter(|d| !d.trashed).count();
    let has_conversation = view.snapshot.ai_turns.len() > 1;

    let mut turns_col = v_flex().w_full().gap(12.0);
    for (idx, turn) in view.snapshot.ai_turns.iter().enumerate() {
        let is_user = turn.role == "user";
        if is_user {
            turns_col = turns_col.child(
                h_flex().w_full().justify_end().child(
                    v_flex()
                        .id(("ws-ai-turn", idx))
                        .max_w((ws_ai_w - 92.0).max(200.0))
                        .px(14.0)
                        .py(10.0)
                        .gap(4.0)
                        .rounded(12.0)
                        .bg(theme.callout_bg)
                        .border_1()
                        .border_color(theme.callout_border)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    text("你")
                                        .size(11.5)
                                        .weight(700)
                                        .color(theme.kit.accent),
                                )
                                .child(
                                    text(turn.created_at.clone())
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(wrapped_text(
                            &turn.content,
                            ws_wrap_units.saturating_sub(6),
                            13.0,
                            theme.kit.text_primary,
                            400,
                        )),
                ),
            );
            continue;
        }

        let mut card = v_flex()
            .id(("ws-ai-turn", idx))
            .w_full()
            .p(14.0)
            .gap(8.0)
            .rounded(12.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap(7.0)
                            .items_center()
                            .child(
                                div()
                                    .w(20.0)
                                    .h(20.0)
                                    .rounded(10.0)
                                    .bg(theme.kit.accent)
                                    .items_center()
                                    .justify_center()
                                    .child(icons::sparkles(11.0, Color::WHITE)),
                            )
                            .child(
                                text("OpenLark AI")
                                    .size(12.0)
                                    .weight(700)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        text(turn.created_at.clone())
                            .size(10.5)
                            .color(theme.kit.text_muted),
                    ),
            )
            .child(wrapped_markdown(
                &turn.content,
                ws_wrap_units,
                13.5,
                theme,
            ));

        if !turn.citations.is_empty() {
            let mut cites = h_flex().w_full().gap(6.0).flex_wrap().pt(2.0);
            for (ci, c) in turn.citations.iter().enumerate() {
                let e_cite = entity.clone();
                let sid = c.source_id;
                let kind = view
                    .snapshot
                    .docs
                    .iter()
                    .find(|doc| doc.id == sid)
                    .map(|doc| doc.kind.as_str())
                    .unwrap_or("doc");
                cites = cites.child(
                    h_flex()
                        .id(("ws-ai-cite", idx * 10 + ci))
                        .h(26.0)
                        .px(9.0)
                        .gap(5.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_cite.update(app, |this, tcx| {
                                this.open_doc(sid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::file_kind(kind, 12.0))
                        .child(
                            text(c.title.clone())
                                .size(11.5)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
            card = card.child(cites);
        }
        turns_col = turns_col.child(card);
    }

    let make_prompt_card = |id: &'static str,
                            kind: &str,
                            title: &'static str,
                            desc: &'static str,
                            prompt: &'static str,
                            e_target: Entity<OpenLarkAppView>| {
        v_flex()
            .id(id)
            .when(ws_ai_w >= 540.0, |d| d.flex_1().min_w(0.0))
            .when(ws_ai_w < 540.0, |d| d.w_full())
            .p(12.0)
            .gap(6.0)
            .rounded(10.0)
            .bg(theme.canvas_bg)
            .border_1()
            .border_color(theme.kit.border)
            .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_target.update(app, |this, tcx| {
                    this.ask_ai(prompt, tcx);
                    tcx.notify();
                });
            })
            .child(
                h_flex()
                    .gap(6.0)
                    .items_center()
                    .child(icons::file_kind(kind, 14.0))
                    .child(
                        text(title)
                            .size(12.5)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
            )
            .child(
                wrapped_text(
                    desc,
                    if ws_ai_w >= 540.0 { 22 } else { 42 },
                    11.5,
                    theme.kit.text_muted,
                    400,
                ),
            )
    };

    let mut scroll_inner = v_flex().w_full().px(20.0).py(16.0).gap(16.0).child(turns_col);
    if !has_conversation {
        let cards_container = if ws_ai_w >= 540.0 {
            h_flex().w_full().gap(10.0).items_stretch()
        } else {
            v_flex().w_full().gap(8.0)
        }
        .child(make_prompt_card(
            "ws-ai-q1",
            "doc",
            "总结本周核心进展",
            "汇总最近更新的文档与交付节点",
            "总结本周核心进展",
            e_ai_p1.clone(),
        ))
        .child(make_prompt_card(
            "ws-ai-q2",
            "sheet",
            "分析 Q4 营收表",
            "拆解季度营收数据与增长趋势",
            "分析 Q4 营收表",
            e_ai_p2.clone(),
        ))
        .child(make_prompt_card(
            "ws-ai-q3",
            "base",
            "梳理待办与风险项",
            "提取需求池 P0 优先级与未完成项",
            "梳理待办与风险项",
            e_ai_p3.clone(),
        ));

        scroll_inner = scroll_inner.child(
            v_flex()
                .w_full()
                .gap(8.0)
                .child(
                    text("你可以试试这样问")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_muted),
                )
                .child(cards_container),
        );
    }

    let ws_header = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .h(60.0)
                .px(20.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .child(
                            div()
                                .w(34.0)
                                .h(34.0)
                                .rounded(10.0)
                                .bg(theme.active_bg)
                                .items_center()
                                .justify_center()
                                .child(icons::sparkles(17.0, theme.kit.accent)),
                        )
                        .child(
                            v_flex()
                                .gap(2.0)
                                .child(
                                    h_flex()
                                        .gap(8.0)
                                        .items_center()
                                        .child(
                                            text("知识库 AI 问答")
                                                .size(15.5)
                                                .weight(700)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            div()
                                                .h(18.0)
                                                .px(7.0)
                                                .rounded(999.0)
                                                .bg(theme.active_bg)
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    text("Rust RAG")
                                                        .size(10.5)
                                                        .weight(600)
                                                        .color(theme.kit.accent),
                                                ),
                                        ),
                                )
                                .child(
                                    text(format!(
                                        "已索引 {indexed_count} 篇空间文档与表格 · 支持溯源引用"
                                    ))
                                    .size(11.5)
                                    .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .when(has_conversation, |d| {
                            d.child(
                                Button::new("ws-ai-clear", "清空对话")
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        WS_AI_SCROLL_Y.with(|c| c.set(0.0));
                                        e_ai_clear.update(app, |this, tcx| {
                                            this.snapshot.ai_turns.truncate(1);
                                            tcx.notify();
                                        });
                                    }),
                            )
                        })
                        .child(icons::icon_button(
                            "ws-ai-close",
                            icons::close(14.0, theme.kit.text_secondary),
                            30.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_ai_close.update(app, |this, tcx| {
                                    this.workspace_ai_open = false;
                                    tcx.notify();
                                });
                            },
                        )),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let make_quick_pill = |id: &'static str,
                           label: &'static str,
                           prompt: &'static str,
                           e_target: Entity<OpenLarkAppView>| {
        h_flex()
            .id(id)
            .h(26.0)
            .px(10.0)
            .items_center()
            .rounded(999.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_target.update(app, |this, tcx| {
                    this.ask_ai(prompt, tcx);
                    tcx.notify();
                });
            })
            .child(
                text(label)
                    .size(11.5)
                    .weight(500)
                    .color(theme.kit.text_secondary),
            )
    };

    let ws_composer = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .w_full()
                .px(20.0)
                .pt(12.0)
                .pb(14.0)
                .gap(8.0)
                .when(has_conversation, |d| {
                    d.child(
                        h_flex()
                            .w_full()
                            .gap(6.0)
                            .flex_wrap()
                            .child(make_quick_pill(
                                "ws-ai-q1",
                                "总结本周核心进展",
                                "总结本周核心进展",
                                e_ai_p1,
                            ))
                            .child(make_quick_pill(
                                "ws-ai-q2",
                                "分析 Q4 营收表",
                                "分析 Q4 营收表",
                                e_ai_p2,
                            ))
                            .child(make_quick_pill(
                                "ws-ai-q3",
                                "梳理待办与风险项",
                                "梳理待办与风险项",
                                e_ai_p3,
                            )),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.0)
                                .on_key_down(move |ev, _, app| {
                                    if ev.keystroke.key == "enter" {
                                        let q = ai_inp_enter.read(app).value().to_string();
                                        e_ai_enter.update(app, |this, tcx| {
                                            this.ask_ai(&q, tcx);
                                            tcx.notify();
                                        });
                                        true
                                    } else {
                                        false
                                    }
                                })
                                .child(Input::new("ws-ai-input", ai_inp.clone()).theme(theme.kit)),
                        )
                        .child(
                            Button::new("ws-ai-send", "发送")
                                .primary()
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let q = ai_inp.read(app).value().to_string();
                                    e_ai_send.update(app, |this, tcx| {
                                        this.ask_ai(&q, tcx);
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text("本地纯 Rust 检索引擎驱动 · 回答均附带文档引用")
                                .size(11.0)
                                .color(theme.kit.text_muted),
                        )
                        .when(ws_ai_w >= 460.0, |d| {
                            d.child(
                                text("Enter 发送 · Esc 关闭")
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            )
                        }),
                ),
        );

    let ws_ai_dialog = Dialog::new("workspace-ai-dialog", view.workspace_ai_open, "")
        .size(ws_ai_w, ws_ai_h)
        .theme(theme.kit)
        .body(
            v_flex()
                .size_full()
                .bg(theme.canvas_bg)
                .child(ws_header)
                .child(
                    div().w_full().flex_1().min_h(0.0).child(
                        VScroll::new("ws-ai-scroll", ws_scroll_y, scroll_inner)
                            .theme(theme.kit)
                            .on_scroll(move |dy, max_s, _, app| {
                                WS_AI_SCROLL_Y.with(|c| {
                                    let next = (c.get() - dy).clamp(0.0, max_s.max(0.0));
                                    c.set(next);
                                });
                                e_ai_scroll.update(app, |_, tcx| tcx.notify());
                            }),
                    ),
                )
                .child(ws_composer),
        )
        .on_dismiss(move |_, app| {
            e_ai_dismiss.update(app, |this, tcx| {
                this.workspace_ai_open = false;
                tcx.notify();
            });
        });

    // 6. Rename Doc Dialog
    let e_ren_dismiss = entity.clone();
    let e_ren_cancel = entity.clone();
    let e_ren_ok = entity.clone();
    let e_ren_enter = entity.clone();
    let ren_inp = view.rename_input.clone();
    let ren_inp_enter = view.rename_input.clone();
    let target_ren_id = view.rename_doc_id.unwrap_or(0);

    let rename_dialog = Dialog::new("rename-doc-dialog", view.rename_doc_id.is_some(), "重命名")
        .size(dialog_w, 190.0)
        .theme(theme.kit)
        .body(
            div()
                .w_full()
                .on_key_down(move |ev, _, app| {
                    if ev.keystroke.key == "enter" {
                        let next = ren_inp_enter.read(app).value().to_string();
                        e_ren_enter.update(app, |this, tcx| {
                            this.rename_doc(target_ren_id, &next, tcx);
                            tcx.notify();
                        });
                        true
                    } else {
                        false
                    }
                })
                .child(Input::new("rename-doc-input", ren_inp.clone()).theme(theme.kit)),
        )
        .footer(
            h_flex()
                .gap(8.0)
                .child(
                    Button::new("rename-cancel", "取消")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_ren_cancel.update(app, |this, tcx| {
                                this.rename_doc_id = None;
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("rename-ok", "保存名称")
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let next = ren_inp.read(app).value().to_string();
                            e_ren_ok.update(app, |this, tcx| {
                                this.rename_doc(target_ren_id, &next, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            e_ren_dismiss.update(app, |this, tcx| {
                this.rename_doc_id = None;
                tcx.notify();
            });
        });

    // 7. Create Wiki Space Dialog
    let e_wiki_dismiss = entity.clone();
    let e_wiki_cancel = entity.clone();
    let e_wiki_ok = entity.clone();
    let wk_name_inp = view.wiki_name_input.clone();
    let wk_desc_inp = view.wiki_desc_input.clone();

    let wiki_dialog = Dialog::new("wiki-create-dialog", view.wiki_create_open, "新建知识库")
        .size(dialog_w, 240.0)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(10.0)
                .child(Input::new("wiki-name-input", wk_name_inp.clone()).theme(theme.kit))
                .child(Input::new("wiki-desc-input", wk_desc_inp.clone()).theme(theme.kit)),
        )
        .footer(
            h_flex()
                .gap(8.0)
                .child(
                    Button::new("wiki-cancel", "取消")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_wiki_cancel.update(app, |this, tcx| {
                                this.wiki_create_open = false;
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("wiki-confirm", "创建知识库")
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let n = wk_name_inp.read(app).value().to_string();
                            let d = wk_desc_inp.read(app).value().to_string();
                            e_wiki_ok.update(app, |this, tcx| {
                                this.create_wiki_space(&n, &d, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            e_wiki_dismiss.update(app, |this, tcx| {
                this.wiki_create_open = false;
                tcx.notify();
            });
        });

    // 8. Account & Workspace Switcher Dialog
    let e_acc_dismiss = entity.clone();
    let e_acc_close = entity.clone();
    let e_ws_create = entity.clone();
    let e_acc_theme = entity.clone();
    let e_acc_srv = entity.clone();
    let ws_inp = view.new_workspace_input.clone();

    let mut ws_list = v_flex().w_full().gap(6.0);
    for (idx, ws) in view.snapshot.workspaces.iter().enumerate() {
        let is_active = ws.id == view.active_workspace_id;
        let wid = ws.id;
        let e_sw = entity.clone();
        ws_list = ws_list.child(
            h_flex()
                .id(("ws-switch-row", idx))
                .w_full()
                .px(10.0)
                .py(7.0)
                .justify_between()
                .items_center()
                .rounded(6.0)
                .when(is_active, |d| d.bg(theme.active_bg))
                .when(!is_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sw.update(app, |this, tcx| {
                        this.switch_workspace(wid, tcx);
                        tcx.notify();
                    });
                })
                .child(
                    text(ws.name.clone())
                        .size(13.0)
                        .weight(if is_active { 600 } else { 400 })
                        .color(if is_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )
                .when(is_active, |d| {
                    d.child(text("当前").size(11.5).weight(600).color(theme.kit.accent))
                }),
        );
    }

    let account_dialog = Dialog::new("account-ws-dialog", view.account_menu_open, "账号与工作空间")
        .size(dialog_w, 360.0)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(10.0)
                .child(
                    text(format!("{} · {}", view.snapshot.user.name, view.snapshot.user.email))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                )
                .child(ws_list)
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new("new-ws-input", ws_inp.clone()).theme(theme.kit)),
                        )
                        .child(
                            Button::new("new-ws-btn", "+ 新建空间")
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let name = ws_inp.read(app).value().to_string();
                                    e_ws_create.update(app, |this, tcx| {
                                        this.create_workspace(&name, tcx);
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .child(
                            Button::new("acc-theme-btn", theme_mode_label(view.theme_mode))
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_acc_theme.update(app, |this, tcx| {
                                        this.cycle_theme();
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("acc-srv-btn", "连接 Rust 服务端")
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_acc_srv.update(app, |this, tcx| {
                                        this.account_menu_open = false;
                                        this.server_dialog_open = true;
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        )
        .footer(
            Button::new("acc-close", "完成")
                .secondary()
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_acc_close.update(app, |this, tcx| {
                        this.account_menu_open = false;
                        tcx.notify();
                    });
                }),
        )
        .on_dismiss(move |_, app| {
            e_acc_dismiss.update(app, |this, tcx| {
                this.account_menu_open = false;
                tcx.notify();
            });
        });

    div()
        .child(search_dialog)
        .child(create_dialog)
        .child(server_dialog)
        .child(tpl_dialog)
        .child(ws_ai_dialog)
        .child(rename_dialog)
        .child(wiki_dialog)
        .child(account_dialog)
}
