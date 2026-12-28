//! Adding a directory record does not provision an SSO identity or send mail.
use super::{t, LayoutProfile, Locale, OpenLarkAppView as View, OpenLarkTheme, OrgMember};
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::model::Collaborator;

pub(super) fn open(view: &mut View, cx: &mut Context<View>) {
    let state = &mut view.admin_extras.admin.directory;
    state.invite_open = true;
    state.menu_open = false;
    state.invalid_email = false;
    state.invite_role_idx = 0;
    let selected = state
        .selected_dept
        .as_deref()
        .filter(|d| view.snapshot.org_members.iter().any(|m| m.department == *d))
        .unwrap_or_default();
    cx.update_entity(&view.org_email_input, |input, c| {
        input.set_value("");
        c.notify();
    });
    cx.update_entity(&view.org_department_input, |input, c| {
        input.set_value(selected);
        c.notify();
    });
    cx.notify();
}

fn close(view: &mut View, cx: &mut Context<View>) {
    view.admin_extras.admin.directory.invite_open = false;
    cx.notify();
}

fn submit(view: &mut View, cx: &mut Context<View>) {
    let email = cx
        .read_entity(&view.org_email_input)
        .value()
        .trim()
        .to_owned();
    if email.chars().any(char::is_whitespace)
        || !email.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty() && !domain.is_empty() && !domain.contains('@')
        })
    {
        view.admin_extras.admin.directory.invalid_email = true;
        cx.notify();
        return;
    }
    let department = cx
        .read_entity(&view.org_department_input)
        .value()
        .trim()
        .to_owned();
    let name = email.split('@').next().unwrap_or_default().to_owned();
    let members = &mut view.snapshot.org_members;
    if !members.iter().any(|m| m.email.eq_ignore_ascii_case(&email)) {
        let role = if view.admin_extras.admin.directory.invite_role_idx == 1 {
            "Admin"
        } else {
            "Member"
        };
        members.push(OrgMember {
            id: members.iter().map(|m| m.id).max().unwrap_or(0) + 1,
            name: name.clone(),
            email: email.clone(),
            department,
            title: String::new(),
            role: role.to_owned(),
            mfa_enabled: false,
        });
    }
    if !view
        .snapshot
        .collaborators
        .iter()
        .any(|c| c.email.eq_ignore_ascii_case(&email))
    {
        view.snapshot.collaborators.push(Collaborator {
            initials: name
                .chars()
                .take(1)
                .collect::<String>()
                .to_ascii_uppercase(),
            name,
            email,
            role: "可编辑".to_owned(),
            color_hex: "#FF8800".to_owned(),
        });
    }
    view.admin_extras.admin.directory.selected_dept = None;
    close(view, cx);
}

pub(super) fn dialog(
    view: &View,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<View>,
) -> Dialog {
    let state = &view.admin_extras.admin.directory;
    let keys = entity.clone();
    let role = entity.clone();
    let cancel = entity.clone();
    let ok = entity.clone();
    let label = |value| {
        text(value)
            .size(12.)
            .weight(550)
            .color(theme.kit.text_secondary)
    };
    let title = locale.text("添加成员", "Add member");
    Dialog::new("org-invite-dialog", state.invite_open, title)
        .size((profile.viewport_width - 32.).clamp(280., 420.), 342.)
        .theme(theme.kit)
        .body(
            v_flex()
                .w_full()
                .gap(14.)
                .on_key_down(move |ev, _, app| match ev.keystroke.key.as_str() {
                    "enter" => {
                        keys.update(app, submit);
                        true
                    }
                    "escape" => {
                        keys.update(app, close);
                        true
                    }
                    _ => false,
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap(6.)
                        .child(label(t(locale, "auth.email")))
                        .child(
                            Input::new("org-invite-email-input", view.org_email_input.clone())
                                .theme(theme.kit),
                        )
                        .when(state.invalid_email, |d| {
                            d.child(
                                text(
                                    locale.text(
                                        "请输入有效的邮箱地址",
                                        "Enter a valid email address",
                                    ),
                                )
                                .size(12.)
                                .color(theme.kit.destructive),
                            )
                        }),
                )
                .child(
                    v_flex()
                        .w_full()
                        .gap(6.)
                        .child(label(locale.text("部门（选填）", "Department (optional)")))
                        .child(
                            Input::new("org-department-input", view.org_department_input.clone())
                                .theme(theme.kit),
                        ),
                )
                .child(
                    SegmentedControl::new(
                        "org-invite-role-seg",
                        locale.text("角色", "Role"),
                        vec![
                            SegmentItem::new("member", t(locale, "org.role.member")),
                            SegmentItem::new("admin", t(locale, "org.role.admin")),
                        ],
                        state.invite_role_idx,
                    )
                    .theme(theme.kit)
                    .on_change(move |idx, _, app| {
                        role.update(app, |v, c| {
                            v.admin_extras.admin.directory.invite_role_idx = idx;
                            c.notify();
                        })
                    }),
                ),
        )
        .footer(
            h_flex()
                .gap(8.)
                .child(
                    Button::new("org-invite-cancel", t(locale, "common.cancel"))
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| cancel.update(app, close)),
                )
                .child(
                    Button::new("org-invite-submit", title)
                        .primary()
                        .theme(theme.kit)
                        .on_click(move |_, app| ok.update(app, submit)),
                ),
        )
        .on_dismiss(move |_, app| entity.update(app, close))
}
