//! Shared, single-row document header. Only the breadcrumb may shrink.
use jian_ui::prelude::*;
use openlark_core::model::NavModule;
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use super::editor_menu::EditorMenu;
use crate::app_view::OpenLarkAppView;
use crate::i18n::t;
use crate::icons;
use crate::text_wrap::hex_color;
use crate::theme::OpenLarkTheme;

pub(crate) fn avatar(
    id: impl Into<ElementId>,
    initials: &str,
    name: &str,
    color: Color,
    size: f32,
    theme: OpenLarkTheme,
) -> Div {
    let label = if initials.is_empty() { name } else { initials };
    h_flex()
        .id(id)
        .w(size)
        .h(size)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(size / 2.0)
        .border_1()
        .border_color(theme.canvas_bg)
        .bg(color)
        .a11y_role(jian_ui::accesskit::Role::Image)
        .a11y_label(name.to_owned())
        .child(
            text(label.chars().take(1).collect::<String>())
                .size(size * 0.45)
                .weight(600)
                .color(Color::WHITE),
        )
}

fn collaborators(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut group = h_flex().items_center().px(6.0);
    let cursors = view.active_doc_remote_cursors();
    if cursors.is_empty() {
        // The workspace directory includes sample and offline users. Only show the viewer here.
        let me = &view.snapshot.user;
        return group.child(avatar(
            "hdr-peer-self",
            &me.initials,
            &me.name,
            theme.kit.accent,
            26.0,
            theme,
        ));
    }
    for (idx, peer) in cursors.iter().take(3).enumerate() {
        let id = peer.client_id;
        let follow = entity.clone();
        let color = hex_color(&peer.color_hex, theme.kit.accent);
        let following = view.doc_extras.following_peer_id == Some(id);
        let face = avatar(
            ("hdr-live-peer", idx),
            &peer.initials,
            &peer.name,
            color,
            27.0,
            theme,
        );
        group = group.child(
            face.mx(-2.0)
                .when(view.active_module == NavModule::Doc, |d| {
                    d.cursor_pointer()
                        .a11y_role(jian_ui::accesskit::Role::Button)
                        .a11y_label(format!(
                            "{} {}",
                            t(view.admin_extras.locale, "doc.follow"),
                            peer.name
                        ))
                        .when(following, |d| d.border_color(theme.kit.accent))
                        .on_click(move |_, _, app| {
                            follow.update(app, |v, cx| {
                                v.toggle_follow_peer(id);
                                cx.notify();
                            });
                        })
                }),
        );
    }
    group.child(
        div().id("hdr-live-peer-count").pl(7.0).child(
            text(format!(
                "{} {}",
                cursors.len() + 1,
                t(view.admin_extras.locale, "shell.peers_online")
            ))
            .size(12.0)
            .color(theme.kit.text_secondary),
        ),
    )
}

pub(crate) fn render(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    extra_pl: f32,
    extra_pr: f32,
) -> Div {
    let locale = view.admin_extras.locale;
    let mobile = profile.mode == LayoutMode::Compact;
    let drawer = profile.mode != LayoutMode::Expanded;
    let doc = view.active_module == NavModule::Doc;
    let width = crate::shell::workspace_width(view, profile) - extra_pl - extra_pr;
    let wide = width >= 740.0;
    let pad = if mobile {
        8.0
    } else if wide {
        18.0
    } else {
        12.0
    };
    let inset = if mobile { 0.0 } else { view.titlebar_inset };
    let ink = theme.kit.text_secondary;
    let accent = theme.kit.accent;
    let meta = view.active_doc_meta();
    let starred = meta.is_some_and(|m| m.starred);
    let id = meta.map(|m| m.id).unwrap_or(view.active_doc_id);
    let workspace = view.active_workspace_name();
    let parent_id = meta.and_then(|m| m.parent_id);
    let parent = meta
        .map(|m| m.location.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(workspace);
    let title = if doc {
        meta.map(|m| m.title.clone())
            .unwrap_or_else(|| view.current_breadcrumb())
    } else {
        view.current_breadcrumb()
    };

    let mut left = h_flex()
        .id("hdr-document")
        .flex_1()
        .min_w(0.0)
        .items_center()
        .gap(6.0)
        .overflow_hidden();
    if drawer || view.sidebar_collapsed {
        let e = entity.clone();
        left = left.child(
            icons::icon_button(
                if mobile {
                    "mob-menu-btn"
                } else {
                    "hdr-expand-sb"
                },
                icons::sidebar_fold(true, 18.0, ink),
                32.0,
                theme.hover_bg,
                move |_, _, app| {
                    e.update(app, |v, cx| {
                        if drawer {
                            v.mobile_drawer_open = true;
                        } else {
                            v.sidebar_collapsed = false;
                        }
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "doc.sidebar")),
        );
    }
    if doc && !mobile {
        let e = entity.clone();
        left = left.child(
            icons::icon_button(
                "doc-outline-toggle",
                icons::outline(18.0, if view.doc_outline_open { accent } else { ink }),
                30.0,
                theme.hover_bg,
                move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.doc_outline_open = !v.doc_outline_open;
                        cx.notify();
                    })
                },
            )
            .when(view.doc_outline_open, |d| d.bg(theme.active_bg))
            .a11y_label(t(locale, "doc.outline")),
        );
    }
    if wide {
        let e = entity.clone();
        left = left
            .child(
                h_flex()
                    .id("hdr-ws-link")
                    .max_w(155.0)
                    .h(28.0)
                    .px(3.0)
                    .items_center()
                    .rounded(4.0)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        e.update(app, |v, cx| {
                            if let Some(id) = parent_id {
                                v.open_doc(id, cx);
                            } else {
                                v.switch_module(NavModule::Home);
                            }
                            cx.notify();
                        })
                    })
                    .child(text(parent).size(13.0).color(ink)),
            )
            .child(icons::chevron_right(12.0, theme.kit.text_muted));
    }
    if !mobile {
        left = left.child(icons::file_kind(
            meta.map(|m| m.kind.as_str()).unwrap_or("doc"),
            18.0,
        ));
    }
    left = left.child(
        text(title)
            .id("hdr-doc-title")
            .size(14.0)
            .weight(500)
            .color(theme.kit.text_primary),
    );
    if !mobile {
        let e = entity.clone();
        left = left.child(
            icons::icon_button(
                "hdr-doc-star",
                icons::star(starred, 16.0, theme.kit.text_muted),
                26.0,
                theme.hover_bg,
                move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.toggle_star(id, cx);
                        cx.notify();
                    })
                },
            )
            .a11y_label(t(locale, "doc.star")),
        );
        let locked = doc && view.doc_locked;
        let state = if locked {
            t(locale, "common.locked")
        } else if view.server_connected || view.web_storage {
            &view.live_sync_status
        } else {
            t(locale, "common.saved")
        };
        let saved = !locked && (!(view.server_connected||view.web_storage) || state.starts_with("已同步") || state.starts_with("已保存") || state.starts_with("Saved"));
        let muted = theme.kit.text_muted;
        let mut sync = h_flex()
            .id("hdr-save-state")
            .gap(4.0)
            .items_center()
            .flex_shrink_0()
            .a11y_label(state.to_owned());
        sync = sync.child(if locked {
            icons::lock(true, 15.0, ink)
        } else if saved {
            icons::cloud_check(17.0, muted)
        } else {
            icons::clock(15.0, theme.kit.warning)
        });
        if !saved || width >= 910.0 {
            sync = sync.child(text(state).size(12.0).color(ink));
        }
        left = left.child(sync);
    }

    let mut actions = h_flex()
        .id("hdr-actions")
        .flex_shrink_0()
        .items_center()
        .gap(if wide { 5.0 } else { 2.0 });
    if doc && (wide || view.focus_layout.is_some()) {
        let focus=entity.clone();
        let active=view.focus_layout.is_some();
        let title=if active {locale.text("退出专注","Exit focus")}else{locale.text("专注","Focus")};
        actions=actions.child(h_flex().id("hdr-writing").px(9.).h(29.).rounded(7.).gap(6.).items_center()
            .when(active,|d|d.bg(theme.active_bg))
            .hover(|s|s.bg(theme.hover_bg)).cursor_pointer()
            .a11y_role(jian_ui::accesskit::Role::Button).a11y_label(title)
            .on_click(move|_,_,app|focus.update(app,|v,cx|{v.toggle_writing();cx.notify()}))
            .child(icons::SvgIcon::new(15.,vec![icons::IconLayer::Stroke{
                d:if active{"M9 3V9H3 M15 3V9H21 M3 15H9V21 M15 21V15H21"}else{"M3 9V3H9 M15 3H21V9 M3 15V21H9 M15 21H21V15"},color:if active{accent}else{ink},width:1.8}]))
            .child(text(title).size(12.5).color(if active{accent}else{ink})));
    }
    if view.focus_layout.is_none() && (wide || (!view.remote_peers.is_empty() && width >= 600.0)) {
        actions = actions.child(collaborators(view, theme, entity.clone()));
    }
    let e = entity.clone();
    let share_label=if view.web_storage{locale.text("链接分享","Share link")}else{t(locale,"common.share")};
    let share_button = h_flex()
            .id("hdr-share-btn")
            .h(32.0)
            .px(if mobile { 9.0 } else { 12.0 })
            .items_center()
            .gap(5.0)
            .rounded(6.0)
            .bg(accent)
            .hover(|s| s.bg(theme.kit.accent_hover))
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(share_label)
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e.update(app, |v, cx| {
                    v.share_drawer_open = !v.share_drawer_open;
                    if !v.web_storage {v.ai_drawer_open = false;}
                    v.editor_menu=None;
                    cx.notify();
                })
            })
            .when(!mobile || view.web_storage, |d| d.child(if view.web_storage{icons::link(16.,Color::WHITE)}else{icons::share(16.0, Color::WHITE)}))
            .when(!mobile || !view.web_storage,|d|d.child(text(share_label).size(13.).weight(550).color(Color::WHITE)));
    if doc {
        let e = entity.clone();
        actions = actions.child(
            icons::icon_button(
                "hdr-comments-btn",
                icons::comment(18.0, if view.doc_comments_open { accent } else { ink }),
                32.0,
                theme.hover_bg,
                move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.doc_comments_open = !v.doc_comments_open;
                        if v.doc_comments_open {
                            v.doc_extras.active_panel = super::doc_extras::DocSidePanel::None;
                        }
                        cx.notify();
                    })
                },
            )
            .when(view.doc_comments_open, |d| d.bg(theme.active_bg))
            .a11y_label(t(locale, "shell.comments")),
        );
    }
    if !mobile {
        let e = entity.clone();
        let input = view.search_input.clone();
        actions = actions.child(
            icons::icon_button(
                "hdr-search-btn",
                icons::search(18.0, ink),
                32.0,
                theme.hover_bg,
                move |_, win, app| {
                    let focus = input.read(app).focus_handle().clone();
                    e.update(app, |v, cx| {
                        v.search_open = true;
                        cx.notify();
                    });
                    win.focus(&focus);
                },
            )
            .a11y_label(t(locale, "common.search")),
        );
        if width >= 520.0 {
            let e = entity.clone();
            let input = view.new_title_input.clone();
            actions = actions.child(
                icons::icon_button(
                    "hdr-new-btn",
                    icons::add(18.0, ink),
                    32.0,
                    theme.hover_bg,
                    move |_, win, app| {
                        let focus = input.read(app).focus_handle().clone();
                        e.update(app, |v, cx| {
                            v.create_dialog_open = true;
                            cx.notify();
                        });
                        win.focus(&focus);
                    },
                )
                .a11y_label(t(locale, "common.create")),
            );
        }
        let e = entity.clone();
        actions = actions.child(
            icons::icon_button(
                "hdr-ai-btn",
                icons::sparkles(18.0, accent),
                32.0,
                theme.hover_bg,
                move |_, _, app| {
                    e.update(app, |v, cx| {
                        v.ai_drawer_open = !v.ai_drawer_open;
                        v.share_drawer_open = false;
                        cx.notify();
                    })
                },
            )
            .when(view.ai_drawer_open, |d| d.bg(theme.active_bg))
            .a11y_label("AI"),
        );
    }
    actions = actions.child(
        icons::icon_button(
            "hdr-more-btn",
            icons::more(19.0, ink),
            32.0,
            theme.hover_bg,
            move |_, _, app| {
                entity.update(app, |v, cx| {
                    v.show_editor_menu(EditorMenu::More);
                    cx.notify();
                })
            },
        )
        .when(
            matches!(view.editor_menu, Some(EditorMenu::More | EditorMenu::Files)),
            |d| d.bg(theme.hover_bg),
        )
        .a11y_label(t(locale, "common.more")),
    );

    actions=actions.child(share_button);
    h_flex()
        .id(if mobile {
            "mobile-header"
        } else {
            "openlark-top-header"
        })
        .w_full()
        .h(52.0 + inset)
        .flex_shrink_0()
        .pt(inset)
        .pl(pad + extra_pl)
        .pr(pad + extra_pr)
        .items_center()
        .gap(12.0)
        .bg(theme.canvas_bg)
        .child(left)
        .child(actions)
}
