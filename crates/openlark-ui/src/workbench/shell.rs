//! Navigation shared by the knowledge and project views.
use super::*;
use crate::icons::{self, IconLayer, SvgIcon};
use controls::caption;
use jian_kit::ThemeMode;
type View = OpenLarkAppView;

pub(super) fn palette(mut t: OpenLarkTheme) -> OpenLarkTheme {
    let rgb = Color::rgb_u8;
    // Leave high contrast settings intact.
    if t.kit.mode == ThemeMode::Light && t.kit.text_primary != rgb(0, 0, 0) {
        t.sidebar_bg = rgb(240, 244, 251);
        t.canvas_bg = rgb(247, 249, 253);
        t.surface_subtle = rgb(245, 248, 252);
        t.kit.text_primary = rgb(23, 36, 65);
        t.kit.text_secondary = rgb(79, 96, 125);
        t.kit.text_muted = rgb(112, 128, 155);
        t.kit.border = rgb(221, 228, 240);
        t.border_subtle = rgb(227, 233, 244);
        t.hover_bg = rgb(231, 237, 248);
        t.active_bg = rgb(226, 237, 255);
        t.callout_border = rgb(194, 213, 255);
        t.kit.accent = rgb(27, 86, 239);
        t.kit.accent_hover = rgb(20, 70, 215);
    }
    t
}

pub(super) fn group_title(hub: bool, v: &View) -> &'static str {
    if hub {
        v.admin_extras.locale.text("知识中枢", "Knowledge hub")
    } else {
        v.admin_extras.locale.text("工作台", "Workbench")
    }
}

fn nav_glyph(id: &str, size: f32, color: Color) -> SvgIcon {
    let path=match id{
        "studio"=>"M8 3H16M10 3V10L4 19Q3 21 6 21H18Q21 21 20 19L14 10V3M7 14H17",
        "teams"=>"M14 20H3V17Q3 14 8 14H9Q14 14 14 17ZM12 7A3.5 3.5 0 1 1 5 7A3.5 3.5 0 1 1 12 7ZM16 4Q20 4 20 7Q20 11 16 11M17 14Q21 14 21 18V20H17",
        "agents"=>"M3 7L12 2L21 7V17L12 22L3 17ZM3 7L12 12L21 7M12 12V22M7.5 4.5L16.5 9.5V14",
        "quality"=>"M6 3H18Q21 3 21 6V18Q21 21 18 21H6Q3 21 3 18V6Q3 3 6 3ZM7.5 12L10.5 15L16.5 9",
        "evolution"=>"M2 7L12 2L22 7L12 12ZM2 12L12 17L22 12M2 17L12 22L22 17",
        "media"=>"M6 4L20 12L6 20Z",
        "palette"=>"M9 9H15V15H9ZM9 9V6A3 3 0 1 0 6 9ZM15 9V6A3 3 0 1 1 18 9ZM9 15V18A3 3 0 1 1 6 15ZM15 15V18A3 3 0 1 0 18 15Z",
        _=>return match id{
            "notebooks"=>icons::wiki,
            "codegraph"=>icons::code,
            "vault"=>icons::outline,
            "knowledge"=>icons::network,
            "references"=>icons::link,
            "automation"=>icons::sparkles,
            "delivery"=>icons::share,
            "formats"=>icons::upload_tray,
            "continuity"=>icons::shield,
            _=>icons::grid_view,
        }(size,color)
    };
    SvgIcon::new(
        size,
        vec![IconLayer::Stroke {
            d: path,
            color,
            width: 1.8,
        }],
    )
}
fn toggle(v: &View, t: OpenLarkTheme, e: Entity<View>, hub: bool) -> Div {
    let k = t.kit;
    let mut row = h_flex()
        .h(40.)
        .w_full()
        .items_center()
        .p(3.)
        .rounded(10.)
        .bg(t.surface_card);
    for is_hub in [false, true] {
        let active = is_hub == hub;
        let title = group_title(is_hub, v);
        let ink = if active { k.accent } else { k.text_secondary };
        let target = if is_hub { "notebooks" } else { "palette" };
        let entity = e.clone();
        let item = h_flex()
            .items_center()
            .justify_center()
            .flex_1()
            .min_w(0.)
            .h(34.)
            .rounded(7.)
            .gap(6.)
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(title)
            .when(active, |d| d.bg(t.active_bg))
            .when(!active, move |d| {
                d.id("project-switch-group")
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover_bg))
                    .on_click(move |_, _, app| entity.update(app, |v, c| v.go_project(target, c)))
            })
            .when(title.chars().count() <= 5, |d| {
                d.child(icons::grid_view(15., ink))
            })
            .child(
                text(title)
                    .color(ink)
                    .size(if title.len() > 12 { 12. } else { 13. })
                    .weight(if active { 620 } else { 500 }),
            );
        row = row.child(item);
    }
    row
}

fn section(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    entry: (&'static str, &'static str, &'static str),
    compact: bool,
) -> Div {
    let (id, zh, en) = entry;
    let label = v.admin_extras.locale.text(zh, en);
    let active = v.workbench.section == id;
    let ink = if active {
        t.kit.accent
    } else {
        t.kit.text_secondary
    };
    h_flex()
        .id(format!("project-section-{id}"))
        .h(if compact { 32. } else { 39. })
        .px(if compact { 8. } else { 13. })
        .items_center()
        .gap(11.)
        .rounded(8.)
        .when(!compact, |d| d.w_full().child(nav_glyph(id, 18., ink)))
        .when(active, |d| d.bg(t.active_bg))
        .when(!active, |d| d.hover(|s| s.bg(t.hover_bg)))
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(label)
        .cursor_pointer()
        .child(
            text(label)
                .size(if compact { 12. } else { 14. })
                .weight(if active { 620 } else { 500 })
                .color(if active { ink } else { t.kit.text_primary }),
        )
        .on_click(move |_, _, app| e.update(app, |v, c| v.go_project(id, c)))
}

pub(super) fn sidebar(v: &View, t: OpenLarkTheme, e: Entity<View>, width: f32, hub: bool) -> Div {
    let tr = |a: &'static str, b: &'static str| v.admin_extras.locale.text(a, b);
    let mut entries = v_flex().w_full().px(16.).pb(18.).gap(4.);
    for (index, &item) in (if hub { &HUB } else { &SECTIONS }).iter().enumerate() {
        if matches!(index, 0 | 4) {
            let label = match (hub, index) {
                (true, 0) => tr("研究", "Research"),
                (true, _) => tr("协作", "Collaboration"),
                (false, 0) => tr("工作空间", "Workspace"),
                _ => tr("项目工具", "Project tools"),
            };
            entries = entries.child(
                div()
                    .pt(if index == 0 { 23. } else { 24. })
                    .pl(10.)
                    .pb(6.)
                    .child(text(label).color(t.kit.text_muted).size(12.).weight(580)),
            );
        }
        entries = entries.child(section(v, t, e.clone(), item, false));
    }
    let side = e.clone();
    let rail = VScroll::new("project-rail", v.workbench.rail, entries)
        .theme(t.kit)
        .on_scroll(move |dy, max, _, app| {
            side.update(app, |v, c| {
                v.workbench.rail = (v.workbench.rail - dy).clamp(0., max);
                c.notify()
            })
        });
    let close = tr("返回首页", "Back to home");
    v_flex()
        .w(width)
        .flex_shrink_0()
        .h_full()
        .bg(t.sidebar_bg)
        .child(
            h_flex()
                .items_center()
                .gap(10.)
                .h(68.)
                .pl(23.)
                .flex_shrink_0()
                .child(icons::openlark_logo(27.))
                .child(
                    text("OpenLark")
                        .size(20.)
                        .weight(710)
                        .color(t.kit.text_primary),
                ),
        )
        .child(
            div()
                .w_full()
                .px(16.)
                .pt(4.)
                .flex_shrink_0()
                .child(toggle(v, t, e.clone(), hub)),
        )
        .child(rail)
        .child(
            v_flex()
                .w_full()
                .px(16.)
                .pb(16.)
                .gap(10.)
                .flex_shrink_0()
                .child(div().w_full().h(1.).bg(t.kit.border))
                .child(
                    h_flex()
                        .id("close-project")
                        .w_full()
                        .h(38.)
                        .rounded(8.)
                        .px(12.)
                        .items_center()
                        .gap(11.)
                        .cursor_pointer()
                        .a11y_role(jian_ui::accesskit::Role::Button)
                        .a11y_label(close)
                        .hover(move |s| s.bg(t.hover_bg))
                        .child(icons::home(17., t.kit.text_secondary))
                        .child(caption(close, 13., 530, t.kit.text_secondary))
                        .on_click(move |_, _, app| e.update(app, |v, c| v.close_project(c))),
                ),
        )
}

pub(super) fn header(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    compact: bool,
    pad: f32,
    hub: bool,
    title: &'static str,
) -> Div {
    let label = group_title(hub, v);
    let k = t.kit;
    let mut top = h_flex()
        .w_full()
        .px(pad)
        .h(if compact { 48. } else { 58. })
        .items_center()
        .gap(10.)
        .flex_shrink_0();
    if compact {
        let toggle = e.clone();
        top = top.child(
            h_flex()
                .id("project-menu")
                .w(30.)
                .h(32.)
                .rounded(7.)
                .items_center()
                .justify_center()
                .cursor_pointer()
                .a11y_role(jian_ui::accesskit::Role::Button)
                .a11y_label(label)
                .bg(if v.workbench.menu {
                    t.active_bg
                } else {
                    t.surface_card
                })
                .child(icons::list_view(18., k.accent))
                .on_click(move |_, _, app| {
                    toggle.update(app, |v, c| {
                        v.workbench.menu = !v.workbench.menu;
                        c.notify()
                    })
                }),
        );
    } else {
        top = top
            .child(text(label).size(14.).weight(520).color(k.text_secondary))
            .child(text("/").size(14.).color(k.text_muted));
    }
    top = top
        .child(text(title).size(14.).weight(600).color(k.text_primary))
        .child(div().flex_1())
        .when(v.workbench.busy, |d| {
            d.child(
                text(v.admin_extras.locale.text("处理中…", "Working…"))
                    .size(12.)
                    .color(k.accent),
            )
        });
    if compact {
        top = top.child(controls::link(
            "close-project",
            v.admin_extras.locale.text("返回", "Back"),
            false,
            t,
            e,
            |v, c| v.close_project(c),
        ));
    }
    top
}
pub(super) fn menu(v: &View, t: OpenLarkTheme, e: Entity<View>, hub: bool) -> Div {
    let mut links = h_flex().w_full().flex_wrap().gap(6.);
    for &entry in if hub { &HUB } else { &SECTIONS } {
        links = links.child(section(v, t, e.clone(), entry, true));
    }
    v_flex()
        .w_full()
        .p(10.)
        .gap(8.)
        .bg(t.sidebar_bg)
        .flex_shrink_0()
        .child(toggle(v, t, e, hub))
        .child(links)
}
