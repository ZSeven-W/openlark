use std::cell::RefCell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{Collaborator, OrgMember};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::theme::OpenLarkTheme;

const ORG_DEPARTMENTS: [&str; 4] = [
    "核心协同套件",
    "Rust 后端与同步",
    "多端客户端体验",
    "产品设计与增长",
];

#[derive(Default)]
struct OrgUiState {
    selected_dept: Option<String>,
    invite_open: bool,
    invite_role_idx: usize, // 0 = Member, 1 = Admin
    invite_dept_idx: usize,
}

thread_local! {
    static ORG_UI: RefCell<OrgUiState> = RefCell::new(OrgUiState::default());
}

fn submit_org_invite(view: &mut OpenLarkAppView, raw_email: &str, cx: &mut Context<OpenLarkAppView>) {
    let trimmed = raw_email.trim();
    if trimmed.is_empty() {
        return;
    }
    let email = if trimmed.contains('@') {
        trimmed.to_string()
    } else {
        format!("{trimmed}@openlark.dev")
    };
    let (role_idx, dept_idx) = ORG_UI.with(|st| {
        let s = st.borrow();
        (s.invite_role_idx, s.invite_dept_idx)
    });
    let role = if role_idx == 1 { "Admin" } else { "Member" };
    let dept = ORG_DEPARTMENTS
        .get(dept_idx)
        .copied()
        .unwrap_or("核心协同套件");
    let display_name = email.split('@').next().unwrap_or("新成员").to_string();

    if !view
        .snapshot
        .org_members
        .iter()
        .any(|m| m.email.eq_ignore_ascii_case(&email))
    {
        let next_id = view
            .snapshot
            .org_members
            .iter()
            .map(|m| m.id)
            .max()
            .unwrap_or(0)
            + 1;
        view.snapshot.org_members.push(OrgMember {
            id: next_id,
            name: display_name.clone(),
            email: email.clone(),
            department: dept.to_string(),
            title: if role_idx == 1 {
                "空间管理员".to_string()
            } else {
                "研发成员".to_string()
            },
            role: role.to_string(),
            mfa_enabled: false,
        });
    }
    if !view
        .snapshot
        .collaborators
        .iter()
        .any(|c| c.email.eq_ignore_ascii_case(&email))
    {
        let initials: String = display_name.chars().take(1).collect();
        view.snapshot.collaborators.push(Collaborator {
            name: display_name,
            email,
            initials: initials.to_ascii_uppercase(),
            role: "可编辑".to_string(),
            color_hex: "#FF8800".to_string(),
        });
    }

    let inv_handle = view.invite_email_input.clone();
    cx.update_entity(&inv_handle, |inp, icx| {
        inp.set_value("");
        icx.notify();
    });
    ORG_UI.with(|st| {
        st.borrow_mut().invite_open = false;
    });
}

pub fn render_org_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 96.0);
    let e_scroll = entity.clone();
    let e_open_invite = entity.clone();
    let inv_focus = view.invite_email_input.clone();

    let (selected_dept, invite_open, invite_role_idx, invite_dept_idx) = ORG_UI.with(|st| {
        let s = st.borrow();
        (
            s.selected_dept.clone(),
            s.invite_open,
            s.invite_role_idx,
            s.invite_dept_idx,
        )
    });

    let total_members = view.snapshot.org_members.len();
    let mfa_count = view
        .snapshot
        .org_members
        .iter()
        .filter(|m| m.mfa_enabled)
        .count();
    let mfa_pct = if total_members == 0 {
        0
    } else {
        (mfa_count * 100) / total_members
    };

    let mut departments: Vec<String> = Vec::new();
    for m in &view.snapshot.org_members {
        if !departments.contains(&m.department) {
            departments.push(m.department.clone());
        }
    }

    let filtered_members: Vec<&OrgMember> = view
        .snapshot
        .org_members
        .iter()
        .filter(|m| {
            selected_dept
                .as_deref()
                .is_none_or(|dept| m.department == dept)
        })
        .collect();

    // Department filter strip
    let mut dept_bar = h_flex().w_full().gap(6.0).flex_wrap().items_center();
    let all_active = selected_dept.is_none();
    let e_dept_all = entity.clone();
    dept_bar = dept_bar.child(
        h_flex()
            .id("org-dept-all")
            .h(30.0)
            .px(12.0)
            .items_center()
            .rounded(6.0)
            .cursor_pointer()
            .bg(if all_active {
                theme.active_bg
            } else {
                theme.sidebar_bg
            })
            .when(!all_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |_, _, app| {
                ORG_UI.with(|st| st.borrow_mut().selected_dept = None);
                e_dept_all.update(app, |_, tcx| tcx.notify());
            })
            .child(
                text(format!("全部成员 ({total_members})"))
                    .size(12.5)
                    .weight(if all_active { 600 } else { 400 })
                    .color(if all_active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            ),
    );

    for (di, dept) in departments.iter().enumerate() {
        let is_active = selected_dept.as_deref() == Some(dept.as_str());
        let cnt = view
            .snapshot
            .org_members
            .iter()
            .filter(|m| &m.department == dept)
            .count();
        let dept_clone = dept.clone();
        let e_dept = entity.clone();
        dept_bar = dept_bar.child(
            h_flex()
                .id(("org-dept-tab", di))
                .h(30.0)
                .px(12.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if is_active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .when(!is_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    let next = dept_clone.clone();
                    ORG_UI.with(|st| st.borrow_mut().selected_dept = Some(next));
                    e_dept.update(app, |_, tcx| tcx.notify());
                })
                .child(
                    text(format!("{dept} ({cnt})"))
                        .size(12.5)
                        .weight(if is_active { 600 } else { 400 })
                        .color(if is_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    // Summary KPI strip
    let stats_row = h_flex()
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .child(org_stat_card(
            "org-stat-members",
            "组织成员",
            format!("{total_members} 人"),
            theme,
            compact,
        ))
        .child(org_stat_card(
            "org-stat-depts",
            "组织部门",
            format!("{} 个", departments.len()),
            theme,
            compact,
        ))
        .child(org_stat_card(
            "org-stat-mfa",
            "MFA 安全覆盖",
            format!("{mfa_count}/{total_members} ({mfa_pct}%)"),
            theme,
            compact,
        ));

    let mut list = v_flex()
        .id("org-members-list")
        .w_full()
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .overflow_hidden();

    list = list
        .child(
            h_flex()
                .w_full()
                .h(36.0)
                .px(14.0)
                .items_center()
                .justify_between()
                .bg(theme.sidebar_bg)
                .child(
                    text("成员与邮箱")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text("部门 / 角色（点击切换） / 安全状态")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    for (idx, m) in filtered_members.iter().enumerate() {
        let member_id = m.id;
        let is_owner = m.role.eq_ignore_ascii_case("owner");
        let initial: String = m.name.chars().take(1).collect();
        let bg_color = match idx % 3 {
            0 => theme.kit.accent,
            1 => theme.peer_2,
            _ => theme.peer_3,
        };
        let e_role = entity.clone();
        let e_mfa = entity.clone();

        list = list
            .child(
                h_flex()
                    .id(("org-member-row", idx))
                    .w_full()
                    .px(14.0)
                    .py(12.0)
                    .gap(10.0)
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .gap(10.0)
                            .items_center()
                            .child(
                                h_flex()
                                    .w(30.0)
                                    .h(30.0)
                                    .rounded(15.0)
                                    .bg(bg_color)
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        text(initial)
                                            .size(12.0)
                                            .weight(700)
                                            .color(Color::WHITE),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap(2.0)
                                    .child(
                                        text(format!("{} · {}", m.name, m.title))
                                            .size(13.5)
                                            .weight(600)
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(m.email.clone())
                                            .size(11.5)
                                            .color(theme.kit.text_muted),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .flex_wrap()
                            .child(
                                Badge::new(("org-dept", idx), m.department.clone())
                                    .theme(theme.kit),
                            )
                            .child(if is_owner {
                                h_flex()
                                    .id(("org-role-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(theme.callout_bg)
                                    .child(
                                        text("所有者")
                                            .size(11.5)
                                            .weight(600)
                                            .color(theme.kit.accent),
                                    )
                            } else {
                                let role_label = if m.role.eq_ignore_ascii_case("admin") {
                                    "管理员"
                                } else {
                                    "普通成员"
                                };
                                h_flex()
                                    .id(("org-role-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(theme.sidebar_bg)
                                    .border_1()
                                    .border_color(theme.kit.border)
                                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_role.update(app, |this, tcx| {
                                            if let Some(mem) = this
                                                .snapshot
                                                .org_members
                                                .iter_mut()
                                                .find(|x| x.id == member_id)
                                            {
                                                mem.role = if mem.role.eq_ignore_ascii_case("admin")
                                                {
                                                    "Member".to_string()
                                                } else {
                                                    "Admin".to_string()
                                                };
                                            }
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(role_label)
                                            .size(11.5)
                                            .weight(500)
                                            .color(theme.kit.text_primary),
                                    )
                            })
                            .child(
                                h_flex()
                                    .id(("org-mfa-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(if m.mfa_enabled {
                                        theme.status_done_bg
                                    } else {
                                        theme.sidebar_bg
                                    })
                                    .border_1()
                                    .border_color(if m.mfa_enabled {
                                        theme.status_done_fg
                                    } else {
                                        theme.kit.border
                                    })
                                    .hover(|s| s.bg(theme.hover_bg))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_mfa.update(app, |this, tcx| {
                                            if let Some(mem) = this
                                                .snapshot
                                                .org_members
                                                .iter_mut()
                                                .find(|x| x.id == member_id)
                                            {
                                                mem.mfa_enabled = !mem.mfa_enabled;
                                            }
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(if m.mfa_enabled {
                                            "MFA 已启用"
                                        } else {
                                            "未启用 MFA"
                                        })
                                        .size(11.5)
                                        .weight(500)
                                        .color(if m.mfa_enabled {
                                            theme.status_done_fg
                                        } else {
                                            theme.kit.text_muted
                                        }),
                                    ),
                            ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // Invite Member Dialog
    let dialog_w = (profile.viewport_width - 32.0).clamp(280.0, 480.0);
    let inv_inp = view.invite_email_input.clone();
    let inv_inp_enter = view.invite_email_input.clone();
    let e_inv_dismiss = entity.clone();
    let e_inv_cancel = entity.clone();
    let e_inv_ok = entity.clone();
    let e_inv_enter = entity.clone();
    let e_inv_role = entity.clone();

    let mut dept_picker = h_flex().w_full().gap(6.0).flex_wrap();
    for (i, dname) in ORG_DEPARTMENTS.iter().enumerate() {
        let active = invite_dept_idx == i;
        let e_pick = entity.clone();
        dept_picker = dept_picker.child(
            h_flex()
                .id(("org-inv-dept", i))
                .h(28.0)
                .px(10.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    ORG_UI.with(|st| st.borrow_mut().invite_dept_idx = i);
                    e_pick.update(app, |_, tcx| tcx.notify());
                })
                .child(
                    text(*dname)
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let invite_dialog = Dialog::new("org-invite-dialog", invite_open, "邀请成员加入组织")
        .size(dialog_w, 320.0)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(12.0)
                .child(
                    v_flex()
                        .w_full()
                        .gap(4.0)
                        .child(
                            text("成员邮箱")
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            div()
                                .w_full()
                                .on_key_down(move |ev, _, app| {
                                    if ev.keystroke.key == "enter" {
                                        let email = inv_inp_enter.read(app).value().to_string();
                                        e_inv_enter.update(app, |this, tcx| {
                                            submit_org_invite(this, &email, tcx);
                                            tcx.notify();
                                        });
                                        true
                                    } else if ev.keystroke.key == "escape" {
                                        ORG_UI.with(|st| st.borrow_mut().invite_open = false);
                                        e_inv_enter.update(app, |_, tcx| tcx.notify());
                                        true
                                    } else {
                                        false
                                    }
                                })
                                .child(
                                    Input::new("org-invite-email-input", inv_inp.clone())
                                        .theme(theme.kit),
                                ),
                        ),
                )
                .child(
                    SegmentedControl::new(
                        "org-invite-role-seg",
                        "组织角色",
                        vec![
                            SegmentItem::new("member", "普通成员"),
                            SegmentItem::new("admin", "管理员"),
                        ],
                        invite_role_idx,
                    )
                    .theme(theme.kit)
                    .on_change(move |idx, _, app| {
                        ORG_UI.with(|st| st.borrow_mut().invite_role_idx = idx);
                        e_inv_role.update(app, |_, tcx| tcx.notify());
                    }),
                )
                .child(
                    v_flex()
                        .w_full()
                        .gap(6.0)
                        .child(
                            text("归属部门")
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_secondary),
                        )
                        .child(dept_picker),
                ),
        )
        .footer(
            h_flex()
                .gap(8.0)
                .child(
                    Button::new("org-invite-cancel", "取消")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            ORG_UI.with(|st| st.borrow_mut().invite_open = false);
                            e_inv_cancel.update(app, |_, tcx| tcx.notify());
                        }),
                )
                .child(
                    Button::new("org-invite-submit", "发送邀请")
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let email = inv_inp.read(app).value().to_string();
                            e_inv_ok.update(app, |this, tcx| {
                                submit_org_invite(this, &email, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            ORG_UI.with(|st| st.borrow_mut().invite_open = false);
            e_inv_dismiss.update(app, |_, tcx| tcx.notify());
        });

    let content = v_flex()
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(14.0)
        .child(
            h_flex()
                .w_full()
                .h(64.0)
                .pl(extra_pl)
                .pr(extra_pr)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            v_flex()
                                .gap(4.0)
                                .child(
                                    text("组织架构")
                                        .size(20.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!(
                                        "{} · 共 {} 名成员 · {} 人已启用 MFA",
                                        view.active_workspace_name(),
                                        total_members,
                                        mfa_count
                                    ))
                                    .size(12.5)
                                    .color(theme.kit.text_secondary),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(Badge::new("org-badge", "企业安全与权限").theme(theme.kit))
                        .child(
                            Button::new("org-invite-open-btn", "+ 邀请成员")
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |win, app| {
                                    let fh = inv_focus.read(app).focus_handle().clone();
                                    ORG_UI.with(|st| st.borrow_mut().invite_open = true);
                                    e_open_invite.update(app, |_, tcx| tcx.notify());
                                    win.focus(&fh);
                                }),
                        ),
                ),
        )
        .child(stats_row)
        .child(dept_bar)
        .child(list);

    div()
        .size_full()
        .child(
            VScroll::new("org-view", view.main_scroll_y, content)
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
        )
        .child(invite_dialog)
}

fn org_stat_card(
    id: &'static str,
    label: &'static str,
    value: String,
    theme: OpenLarkTheme,
    compact: bool,
) -> Div {
    v_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(160.0))
        .p(12.0)
        .gap(4.0)
        .rounded(8.0)
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(text(label).size(11.5).color(theme.kit.text_muted))
        .child(
            text(value)
                .size(16.0)
                .weight(700)
                .color(theme.kit.text_primary),
        )
}
