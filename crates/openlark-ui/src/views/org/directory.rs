use super::{member, AdminTab};
use crate::{
    app_view::OpenLarkAppView,
    i18n::t,
    icons::{self, IconLayer, SvgIcon},
    theme::OpenLarkTheme,
};
use jian_ui::prelude::*;

type View = OpenLarkAppView;

// A compact organization chart. Use the same palette as the rest of the
// workspace and keep the illustration independent of account data.
fn diagram(theme: OpenLarkTheme) -> SvgIcon {
    let fill = |d, color| IconLayer::Fill {
        d,
        viewbox: 120.,
        color,
        even_odd: false,
    };
    let dot = |cx, cy, r, color| IconLayer::Oval {
        cx,
        cy,
        r,
        color,
        viewbox: 120.,
    };
    let ink = theme.kit.accent;
    let panel = theme.active_bg;
    let mut layers=vec![
        dot(60.,61.,48.,theme.surface_subtle),
        dot(18.,30.,3.,panel),
        dot(109.,63.,2.,theme.peer_3),
        fill("M92 18L94 24L100 26L94 28L92 34L90 28L84 26L90 24Z",theme.memory_accent),
        fill("M9 54L10.6 58.4L15 60L10.6 61.6L9 66L7.4 61.6L3 60L7.4 58.4Z",ink),
        fill("M59 43H61V58H96Q102 58 102 64V80H100V65Q100 60 96 60H61V80H59V60H24Q20 60 20 65V80H18V64Q18 58 24 58H59Z",theme.kit.accent),
        fill("M48 12H72Q82 12 82 22V41Q82 51 72 51H48Q38 51 38 41V22Q38 12 48 12Z",panel),
        fill("M48 8H72Q82 8 82 18V37Q82 47 72 47H48Q38 47 38 37V18Q38 8 48 8Z",ink),
        fill("M48 8H72Q82 8 82 18V19L38 34V18Q38 8 48 8Z",Color::rgba_u8(255,255,255,0.13)),
        dot(60.,22.,5.8,Color::WHITE),
        fill("M49 37Q49 30 60 30Q71 30 71 37Q71 39 69 39H51Q49 39 49 37Z",Color::WHITE),
    ];
    for (x, color, path) in [
        (
            19.,
            theme.memory_accent,
            "M10 94Q10 87 19 87Q28 87 28 94V95H10Z",
        ),
        (60., ink, "M51 94Q51 87 60 87Q69 87 69 94V95H51Z"),
        (
            101.,
            theme.status_done_fg,
            "M92 94Q92 87 101 87Q110 87 110 94V95H92Z",
        ),
    ] {
        layers.extend([
            dot(x, 87., 18., theme.border_subtle),
            dot(x, 85., 17., theme.canvas_bg),
            dot(
                x,
                85.,
                14.,
                if x == 19. {
                    theme.memory_soft
                } else if x == 60. {
                    panel
                } else {
                    theme.status_done_bg
                },
            ),
            dot(x, 81., 4.5, color),
            fill(path, color),
        ]);
    }
    SvgIcon::new(128., layers)
}

fn add(view: &View, entity: Entity<View>, theme: OpenLarkTheme) -> Div {
    let focus = view.org_email_input.clone();
    let label = view.admin_extras.locale.text("添加成员", "Add member");
    h_flex()
        .id("org-invite-open-btn")
        .h(36.)
        .px(16.)
        .gap(6.)
        .items_center()
        .justify_center()
        .bg(theme.kit.accent)
        .rounded(8.)
        .cursor_pointer()
        .hover(|s| s.bg(theme.kit.accent_hover))
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(label)
        .on_click(move |_, win, app| {
            let handle = focus.read(app).focus_handle().clone();
            entity.update(app, member::open);
            win.focus(&handle);
        })
        .child(icons::add(16., Color::WHITE))
        .child(text(label).size(13.).weight(600).color(Color::WHITE))
}

pub(super) fn header(
    view: &View,
    entity: Entity<View>,
    theme: OpenLarkTheme,
    collapsed: Option<Div>,
    insets: (f32, f32),
    compact: bool,
) -> Div {
    let locale = view.admin_extras.locale;
    let k = theme.kit;
    let survey = entity.clone();
    let mut actions = h_flex().gap(10.).items_center().flex_wrap().child(
        h_flex()
            .id("org-open-survey-btn")
            .gap(7.)
            .items_center()
            .h(34.)
            .px(11.)
            .rounded(8.)
            .border_1()
            .border_color(k.border)
            .cursor_pointer()
            .hover(|s| s.bg(theme.hover_bg))
            .on_click(move |_, _, app| {
                survey.update(app, |v, c| {
                    v.admin_extras.survey_modal_open = true;
                    c.notify()
                })
            })
            .child(icons::bullet_list(16., k.text_secondary))
            .child(
                text(t(locale, "org.open_survey"))
                    .size(13.)
                    .weight(500)
                    .color(k.text_primary),
            ),
    );
    if !view.snapshot.org_members.is_empty()
        || view.admin_extras.admin.active_tab != AdminTab::Directory
    {
        actions = actions.child(add(view, entity.clone(), theme));
    }
    let workspace = view.active_workspace_name().to_owned();
    let menu = entity.clone();
    h_flex()
        .w_full()
        .pl(insets.0)
        .pr(insets.1)
        .min_h(if compact { 54. } else { 66. })
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.)
        .child(
            h_flex()
                .items_center()
                .gap(12.)
                .when_some(collapsed, |d, btn| d.child(btn))
                .when(compact, |d| {
                    d.child(
                        h_flex()
                            .id("org-section-toggle")
                            .h(36.)
                            .items_center()
                            .gap(6.)
                            .cursor_pointer()
                            .a11y_role(jian_ui::accesskit::Role::Button)
                            .a11y_label(view.admin_extras.admin.active_tab.label(locale))
                            .on_click(move |_, _, app| {
                                menu.update(app, |v, c| {
                                    let state = &mut v.admin_extras.admin.directory;
                                    state.menu_open = !state.menu_open;
                                    c.notify();
                                })
                            })
                            .child(
                                text(view.admin_extras.admin.active_tab.label(locale))
                                    .size(16.)
                                    .weight(650)
                                    .color(k.text_primary),
                            )
                            .child(icons::chevron_down(16., k.text_secondary)),
                    )
                })
                .when(!compact, |d| {
                    d.child(
                        text(locale.text("组织架构", "Organization"))
                            .size(24.)
                            .weight(680)
                            .color(k.text_primary),
                    )
                })
                .when(!compact, |d| {
                    d.child(div().h(16.).w(1.).bg(k.border))
                        .child(text(workspace).size(13.).color(k.text_secondary))
                }),
        )
        .child(actions)
}

pub(super) fn tabs(view: &View, entity: Entity<View>, theme: OpenLarkTheme, compact: bool) -> Div {
    let k = theme.kit;
    if compact && !view.admin_extras.admin.directory.menu_open {
        return div().w_full().h(1.).bg(theme.border_subtle);
    }
    let mut strip = h_flex()
        .id("admin-tab-strip")
        .w_full()
        .gap(if compact { 10. } else { 22. })
        .flex_wrap()
        .items_center();
    for (index, tab) in AdminTab::ALL.into_iter().enumerate() {
        if !available(view, tab) {
            continue;
        }
        let selected = view.admin_extras.admin.active_tab == tab;
        let color = if selected { k.accent } else { k.text_secondary };
        let icon = match tab {
            AdminTab::Directory => icons::network,
            AdminTab::AuditLogs => icons::clock,
            AdminTab::DlpRules => icons::shield,
            AdminTab::StorageQuota => icons::drive,
            AdminTab::Webhooks => icons::link,
            AdminTab::Notifications => icons::inbox,
            AdminTab::OpenApi => icons::code,
            AdminTab::IamSync => icons::globe,
        };
        let switch = entity.clone();
        strip = strip.child(
            v_flex()
                .id(("admin-tab", index))
                .flex_shrink_0()
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    switch.update(app, |v, c| {
                        v.admin_extras.admin.active_tab = tab;
                        v.admin_extras.admin.directory.menu_open = false;
                        v.main_scroll_y = 0.;
                        c.notify();
                    })
                })
                .child(
                    h_flex()
                        .h(if compact { 32. } else { 39. })
                        .px(3.)
                        .gap(6.)
                        .items_center()
                        .rounded(5.)
                        .hover(|s| s.bg(theme.hover_bg))
                        .when(!compact, |d| d.child(icon(15., color)))
                        .child(
                            text(tab.label(view.admin_extras.locale))
                                .size(if compact { 12. } else { 13. })
                                .weight(if selected { 650 } else { 500 })
                                .color(color),
                        ),
                )
                .child(div().h(2.).w_full().rounded(1.).bg(if selected {
                    k.accent
                } else {
                    theme.canvas_bg
                })),
        );
    }
    v_flex()
        .w_full()
        .child(strip)
        .child(div().w_full().h(1.).bg(theme.border_subtle))
}

pub(super) fn empty(
    view: &View,
    theme: OpenLarkTheme,
    entity: Entity<View>,
    compact: bool,
    width: f32,
) -> Div {
    let locale = view.admin_extras.locale;
    let k = theme.kit;
    v_flex()
        .id("admin-panel-directory")
        .w_full()
        .items_center()
        .pt(if compact { 28. } else { 72. })
        .pb(36.)
        .child(diagram(theme))
        .child(
            text(locale.text("还没有组织成员", "No members yet"))
                .size(20.)
                .weight(650)
                .color(k.text_primary),
        )
        .child(
            div().pt(8.).pb(22.).child(
                crate::text_wrap::wrapped_text(
                    locale.text(
                        "添加成员后，可以在这里按部门查看成员和角色。",
                        "Add members to view your team by department and role.",
                    ),
                    if compact {
                        ((width - 50.) / 7.) as usize
                    } else {
                        86
                    },
                    if compact { 12. } else { 13.5 },
                    k.text_secondary,
                    400,
                )
                .items_center(),
            ),
        )
        .child(add(view, entity, theme))
}

pub(super) fn stat(
    id: &'static str,
    label: &'static str,
    value: String,
    theme: OpenLarkTheme,
    compact: bool,
) -> Div {
    let (glyph, ink, bg): (fn(f32, Color) -> SvgIcon, _, _) = match id {
        "org-stat-members" => (icons::network, theme.kit.accent, theme.active_bg),
        "org-stat-depts" => (icons::building, theme.memory_accent, theme.memory_soft),
        _ => (icons::shield, theme.status_done_fg, theme.status_done_bg),
    };
    h_flex()
        .id(id)
        .flex_1()
        .min_w(if compact { 84. } else { 155. })
        .gap(12.)
        .p(if compact { 9. } else { 15. })
        .items_center()
        .rounded(11.)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.border_subtle)
        .when(!compact, |d| {
            d.child(
                h_flex()
                    .items_center()
                    .justify_center()
                    .w(38.)
                    .h(38.)
                    .rounded(10.)
                    .bg(bg)
                    .child(glyph(20., ink)),
            )
        })
        .child(
            v_flex()
                .gap(3.)
                .child(
                    text(label)
                        .size(if compact { 11. } else { 12. })
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(value)
                        .size(20.)
                        .weight(650)
                        .color(theme.kit.text_primary),
                ),
        )
}

// The standalone sandbox simulates admin services. Workspace accounts only
// expose tools backed by the current directory or the saved account quota.
pub(super) fn available(view: &View, tab: AdminTab) -> bool {
    view.is_demo()
        || tab == AdminTab::Directory
        || (tab == AdminTab::StorageQuota && view.web_storage)
}

pub(super) fn quota(view: &View, theme: OpenLarkTheme, entity: Entity<View>) -> Div {
    use crate::views::settings::storage::size;
    let locale = view.admin_extras.locale;
    let k = theme.kit;
    let (used, limit) = (view.hosted.used, view.hosted.limit);
    let ratio = if limit == 0 {
        0.
    } else {
        (used as f32 / limit as f32).min(1.)
    };
    let label = locale.text("云空间附件", "Cloud attachments");
    let mut fill = div()
        .h(6.)
        .rounded(3.)
        .bg(if ratio > 0.9 { k.destructive } else { k.accent });
    fill.style().width = jian_ui::Length::Percent(ratio);
    v_flex()
        .id("org-account-usage")
        .w_full()
        .gap(14.)
        .p(20.)
        .rounded(12.)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            h_flex()
                .w_full()
                .gap(10.)
                .items_center()
                .flex_wrap()
                .child(icons::cloud_check(20., k.accent))
                .child(
                    text(locale.text("云空间", "Cloud storage"))
                        .size(15.)
                        .weight(600)
                        .color(k.text_primary),
                )
                .child(
                    text(if limit == 0 {
                        "—".to_string()
                    } else {
                        format!("{} / {}", size(used), size(limit))
                    })
                    .size(14.)
                    .color(k.text_secondary),
                ),
        )
        .child(
            div()
                .w_full()
                .h(6.)
                .rounded(3.)
                .bg(theme.border_subtle)
                .overflow_hidden()
                .child(fill),
        )
        .child(
            h_flex().child(
                h_flex()
                    .id("org-files")
                    .h(32.)
                    .px(10.)
                    .gap(6.)
                    .items_center()
                    .bg(theme.active_bg)
                    .rounded(7.)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        entity.update(app, |v, c| {
                            v.admin_extras.upload_drawer_open = true;
                            c.notify()
                        })
                    })
                    .child(text(label).size(13.).color(k.accent))
                    .child(icons::chevron_right(14., k.accent)),
            ),
        )
}
