//! App-wide preferences. The editor and document shortcuts open the same pages.
mod design;
pub(crate) mod feedback;
mod feedback_input;
mod general;
mod languages;
pub mod storage;
mod knowledge;
#[cfg(not(target_arch = "wasm32"))]
pub mod hosted;
#[cfg(not(target_arch = "wasm32"))]
mod photo;

pub(crate) fn account_avatar(id: &'static str, view: &OpenLarkAppView, size: f32, theme: OpenLarkTheme) -> Div {
    let user = &view.snapshot.user;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some((key, bytes)) = &view.hosted.photo {
        return div().id(id).w(size).h(size).flex_shrink_0().a11y_label(user.name.clone())
            .child(photo::Photo { bytes: bytes.clone(), id: *key, size });
    }
    super::editor_header::avatar(id, &user.initials, &user.name, theme.kit.accent, size, theme)
}


use crate::app_view::OpenLarkAppView;
use crate::i18n::{t, Locale};
use crate::icons;
use crate::theme::OpenLarkTheme;
use design::DesignDraft;
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::responsive::LayoutProfile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    General,
    Account,
    Connection,
    AiDesign,
    Knowledge,
    Feedback,
}

impl SettingsPage {
    fn label(self, locale: Locale, short: bool) -> &'static str {
        t(
            locale,
            match self {
                Self::General => "settings.general",
                Self::Account if short => "shell.security_short",
                Self::Account => "shell.security_entry",
                Self::Connection if short => "settings.network_short",
                Self::Connection => "settings.network",
                Self::Knowledge => return match (locale, short) {
                    (Locale::ZhCn, true) => "问答",
                    (Locale::ZhCn, false) => "知识库问答",
                    (_, _) => locale.text("知识库问答", "Q&A"),
                },
                Self::Feedback => return locale.text(if short { "反馈" } else { "问题反馈" }, "Feedback"),
                Self::AiDesign => "op.harness_short",
            },
        )
    }

    fn id(self) -> &'static str {
        match self {
            Self::General => "settings-nav-general",
            Self::Account => "settings-nav-account",
            Self::Connection => "settings-nav-connection",
            Self::Knowledge => "settings-nav-knowledge",
            Self::AiDesign => "settings-nav-ai",
            Self::Feedback => "settings-nav-feedback",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsState {
    pub page: SettingsPage,
    pub(super) scroll_y: f32,
    focus: FocusHandle,
    design: Option<DesignDraft>,
    language_open: bool,
    migration: Option<DesignDraft>,
    knowledge: Option<DesignDraft>,
    protocol: crate::views::knowledge_model::Protocol,
}

impl OpenLarkAppView {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn model_field_focused(&self, window: &Window, app: &App) -> bool {
        let Some(settings) = &self.admin_extras.settings else { return false };
        let draft = match settings.page {
            SettingsPage::Knowledge => settings.knowledge.as_ref(),
            SettingsPage::Account => settings.migration.as_ref(),
            SettingsPage::AiDesign => settings.design.as_ref(),
            _ => None,
        };
        draft.is_some_and(|d| [&d.key, &d.model, &d.endpoint].iter()
            .any(|input| window.is_focused(input.read(app).focus_handle())))
    }

    #[cfg(not(target_arch="wasm32"))]
    pub fn take_import_credentials(&mut self,cx:&mut Context<Self>)->Option<(String,String)>{
        let draft=self.admin_extras.settings.as_mut()?.migration.as_ref()?;
        let email=cx.read_entity(&draft.model).value().trim().to_owned();
        let password=cx.read_entity(&draft.key).value().to_owned();
        cx.update_entity(&draft.key,|i,c|{i.set_value("");c.notify()});cx.notify();
        Some((email,password))
    }

    pub(crate) fn pick_language(&mut self, cx: &mut Context<Self>) {
        if !self.web_storage {
            self.admin_extras.toggle_locale();
        } else if cfg!(target_arch = "wasm32") {
            self.web_action = Some("language");
        } else {
            self.open_settings(SettingsPage::General, cx);
            if let Some(s) = self.admin_extras.settings.as_mut() {
                s.language_open = true;
                s.scroll_y = 240.0;
            }
        }
        cx.notify();
    }

    pub fn open_settings(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.account_menu_open = false;
        self.mobile_drawer_open = false;
        self.mobile_more_sheet_open = false;
        self.editor_menu = None;
        self.cancel_design_drag();
        let settings = self
            .admin_extras
            .settings
            .get_or_insert_with(|| SettingsState {
                page,
                scroll_y: 0.0,
                focus: FocusHandle::new(),
                design: None,
                language_open: false,
                migration: None,
                knowledge: None,
                protocol: self.knowledge_model.config.as_ref().map(|c|c.protocol).unwrap_or_default(),
            });
        if page == SettingsPage::Feedback && self.web_storage {
            self.feedback.open(cx);
        }
        settings.language_open = false;
        settings.migration = None;
        settings.page = page;
        settings.scroll_y = 0.0;
        if page == SettingsPage::Knowledge && settings.knowledge.is_none() {
            settings.knowledge = Some(knowledge::draft(&self.knowledge_model, cx));
        }
        if let Some(draft) = settings.knowledge.as_mut() {
            draft.reveal = false;
        }
        if page == SettingsPage::AiDesign && settings.design.is_none() {
            settings.design = Some(DesignDraft::new(&self.openpencil.harness, cx));
        }
        if let Some(draft) = settings.design.as_mut() {
            draft.reveal = false;
            draft.picking = false;
        }
        if page == SettingsPage::Connection {
            let url = self.server_url.clone();
            cx.update_entity(&self.server_url_input, |input, c| {
                input.set_value(url);
                c.notify();
            });
        }
        cx.notify();
    }

    pub(crate) fn close_connection_settings(&mut self) {
        if self
            .admin_extras
            .settings
            .as_ref()
            .is_some_and(|s| s.page == SettingsPage::Connection)
        {
            self.admin_extras.settings = None;
        }
    }
}

fn dismiss(entity: &Entity<OpenLarkAppView>, win: &mut Window, app: &mut App) {
    win.blur();
    entity.update(app, |v, cx| {
        v.admin_extras.settings = None;
        cx.notify();
    });
}

fn navigation(
    view: &OpenLarkAppView,
    page: SettingsPage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    compact: bool,
) -> Div {
    let locale = view.admin_extras.locale;
    let mut list = if compact {
        h_flex().w_full().px(10.0).pb(9.0).gap(2.0)
    } else {
        v_flex().w_full().px(12.0).gap(4.0)
    };
    for item in [
        SettingsPage::General,
        SettingsPage::Account,
        SettingsPage::Connection,
        SettingsPage::Knowledge,
        SettingsPage::AiDesign,
        SettingsPage::Feedback,
    ] {
        let active = page == item;
        let ink = if active {
            theme.kit.accent
        } else {
            theme.kit.text_secondary
        };
        let icon = match item {
            SettingsPage::General => icons::settings(17.0, ink),
            SettingsPage::Account => icons::lock(true, 17.0, ink),
            SettingsPage::Connection => icons::cloud_check(18.0, ink),
            SettingsPage::Knowledge => icons::brain(18.0, ink),
            SettingsPage::Feedback => icons::comment(17.0, ink),
            SettingsPage::AiDesign => icons::sparkles(18.0, ink),
        };
        let icon_only = compact && !matches!(locale, Locale::ZhCn);
        let e = entity.clone();
        let label = item.label(locale, compact || !matches!(locale, Locale::ZhCn | Locale::ZhTw));
        list = list.child(
            h_flex()
                .id(item.id())
                .h(if compact { 34.0 } else { 36.0 })
                .when(compact, |d| d.flex_1().min_w(0.0).justify_center())
                .when(!compact, |d| d.w_full().px(12.0).gap(10.0))
                .when(!compact || icon_only, |d| d.child(icon))
                .items_center()
                .rounded(7.0)
                .cursor_pointer()
                .a11y_role(jian_ui::accesskit::Role::Tab)
                .a11y_label(item.label(locale, false))
                .when(active, |d| d.bg(theme.active_bg))
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, win, app| {
                    e.update(app, |v, cx| {
                        v.open_settings(item, cx);
                        if let Some(s) = &v.admin_extras.settings {
                            win.focus(&s.focus);
                        }
                    })
                })
                .when(!icon_only, |d| d.child(
                    text(label)
                        .size(if compact { 12.5 } else { 14.0 })
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )),
        );
    }
    if compact {
        return list;
    }
    let user = &view.snapshot.user;
    v_flex()
        .id("settings-nav")
        .w(186.0)
        .h_full()
        .flex_shrink_0()
        .bg(theme.sidebar_bg)
        .child(
            div().w_full().pl(24.0).pt(22.0).pb(20.0).child(
                text(t(locale, "settings.title"))
                    .size(20.0)
                    .weight(600)
                    .color(theme.kit.text_primary),
            ),
        )
        .child(list)
        .child(div().flex_1())
        .when(view.web_storage && cfg!(target_arch = "wasm32"), |d| {
            d.child(div().id("web-cloud-controls").w_full().h(146.0).flex_shrink_0())
        })
        .child(
            h_flex()
                .w_full()
                .p(18.0)
                .gap(8.0)
                .items_center()
                .child(account_avatar("settings-avatar", view, 30.0, theme))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(0.0).overflow_hidden()
                        .gap(2.0)
                        .child(
                            text(user.name.clone())
                                .size(13.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(view.active_workspace_name())
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .when(view.web_storage, |d| {
                    #[cfg(not(target_arch = "wasm32"))]
                    {d.child(hosted::sign_out(view,theme,entity.clone()))}
                    #[cfg(target_arch = "wasm32")]
                    d.child(div().id("settings-sign-out").w(28.0).h(28.0).flex_shrink_0())
                })
        )
}

fn action(
    id: &'static str,
    label: &'static str,
    primary: bool,
    theme: OpenLarkTheme,
    click: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .min_w(56.0)
        .px(12.0)
        .h(30.0)
        .justify_center()
        .items_center()
        .rounded(6.0)
        .cursor_pointer()
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(label)
        .when(primary, |d| {
            d.bg(theme.kit.accent)
                .hover(|s| s.bg(theme.kit.accent_hover))
        })
        .when(!primary, |d| {
            d.border_1()
                .border_color(theme.kit.border)
                .hover(|s| s.bg(theme.hover_bg))
        })
        .on_click(move |_, win, app| click(win, app))
        .child(text(label).size(13.0).weight(500).color(if primary {
            Color::WHITE
        } else {
            theme.kit.text_primary
        }))
}

fn footer(
    view: &OpenLarkAppView,
    page: SettingsPage,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    pad: f32,
) -> Div {
    let l = view.admin_extras.locale;
    let e = entity.clone();
    let mut row = h_flex()
        .id("settings-footer")
        .w_full()
        .h(56.0)
        .px(pad)
        .gap(10.0)
        .items_center()
        .flex_shrink_0();
    if page == SettingsPage::AiDesign {
        let reset = entity.clone();
        row = row.child(
            h_flex()
                .id("settings-ai-reset")
                .h(32.0)
                .items_center()
                .cursor_pointer()
                .on_click(move |_, win, app| {
                    reset.update(app, |v, cx| {
                        if let Some(state) = &mut v.admin_extras.settings {
                            state.design = Some(DesignDraft::new(&Default::default(), cx));
                            win.focus(&state.focus);
                            cx.notify();
                        }
                    })
                })
                .child(
                    text(t(l, "settings.reset"))
                        .size(13.0)
                        .color(theme.kit.text_secondary),
                ),
        );
    }
    if page == SettingsPage::Knowledge {
        return knowledge::footer(row.child(div().flex_1()), theme, entity, l, view.knowledge_model.config.is_some());
    }
    row = row.child(div().flex_1()).child(action(
        "settings-cancel",
        t(
            l,
            if matches!(page, SettingsPage::AiDesign | SettingsPage::Connection) {
                "common.cancel"
            } else {
                "common.done"
            },
        ),
        !matches!(page, SettingsPage::AiDesign | SettingsPage::Connection),
        theme,
        move |win, app| dismiss(&e, win, app),
    ));
    match page {
        SettingsPage::AiDesign => row.child(action(
            "op-harness-save",
            t(l, "common.save"),
            true,
            theme,
            move |win, app| {
                win.blur();
                entity.update(app, |v, cx| {
                    if !v
                        .admin_extras
                        .settings
                        .as_ref()
                        .and_then(|s| s.design.as_ref())
                        .is_some_and(|draft| draft.is_valid(cx))
                    {
                        v.push_toast(t(l, "settings.invalid"), ToastKind::Error, cx);
                        cx.notify();
                        return;
                    }
                    if let Some(draft) = v.admin_extras.settings.take().and_then(|s| s.design) {
                        draft.commit(v, cx);
                    }
                    cx.notify();
                });
            },
        )),
        SettingsPage::Connection => {
            let input = view.server_url_input.clone();
            row.child(action(
                "srv-connect",
                t(l, "overlay.server_connect"),
                true,
                theme,
                move |_, app| {
                    let url = input.read(app).value().to_owned();
                    entity.update(app, |v, cx| {
                        v.connect_server(&url, cx);
                        cx.notify();
                    });
                },
            ))
        }
        _ => row,
    }
}

pub(super) fn render(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let Some(settings) = &view.admin_extras.settings else {
        return div();
    };
    let locale = view.admin_extras.locale;
    let safe = window.display_metrics().effective_safe_area();
    let w = (profile.viewport_width - safe.left - safe.right - 24.0).clamp(230.0, 810.0);
    let compact = w < 675.0 || (cfg!(target_arch = "wasm32") && profile.viewport_height - safe.top - safe.bottom < 528.0);
    let h = (profile.viewport_height - safe.top - safe.bottom - 32.0)
        .clamp(210.0, if compact { 762.0 } else { 532.0 });
    let pad = if compact { 16.0 } else { 28.0 };
    let content_w = w - 2.0 - pad * 2.0 - if compact { 0.0 } else { 187.0 };
    let page = settings.page;
    if !window.contains_focus(&settings.focus) {
        window.focus(&settings.focus);
    }
    let e = entity.clone();
    let head = h_flex()
        .id("settings-header")
        .w_full()
        .flex_shrink_0()
        .h(if compact { 54.0 } else { 68.0 })
        .pl(pad)
        .pr(if compact { 10.0 } else { 16.0 })
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(10.0)
                .items_center()
                .child(
                    text(page.label(locale, false))
                        .size(if compact { 17.0 } else { 19.0 })
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .when(page == SettingsPage::AiDesign, |d| {
                    d.child(
                        h_flex()
                            .gap(5.0)
                            .items_center()
                            .px(8.0)
                            .h(21.0)
                            .rounded(5.0)
                            .bg(theme.sidebar_bg)
                            .child(div().w(6.0).h(6.0).rounded(3.0).bg(theme.kit.accent))
                            .child(
                                text("OpenPencil")
                                    .size(11.5)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                }),
        )
        .child(
            icons::icon_button(
                "settings-close",
                icons::close(18.0, theme.kit.text_secondary),
                30.0,
                theme.hover_bg,
                move |_, win, app| dismiss(&e, win, app),
            )
            .a11y_label(t(locale, "common.close")),
        );
    let nav = navigation(view, page, theme, entity.clone(), compact);
    let contents = match page {
        SettingsPage::Feedback => feedback::render(view, theme, entity.clone(), content_w, window, cx),
        SettingsPage::General => general::render(view, theme, entity.clone(), content_w, compact),
        // The Web profile shares the same account controls and current quota
        // with the pre-editor home. It occupies the actual layout slot below.
        #[cfg(target_arch = "wasm32")]
        SettingsPage::Account if view.web_storage => div(),
        #[cfg(not(target_arch = "wasm32"))]
        SettingsPage::Account if view.web_storage => hosted::render(view, theme, entity.clone(),content_w,window,cx),
        SettingsPage::Account => {
            super::overlays::security_content(view, locale, theme, entity.clone())
        }
        SettingsPage::Connection => general::connection(view, theme, entity.clone()),
        SettingsPage::Knowledge => knowledge::render(view, theme, entity.clone(), content_w, window, cx),
        SettingsPage::AiDesign => design::render(
            settings.design.as_ref().unwrap(),
            locale,
            theme,
            entity.clone(),
            content_w,
            window,
            cx,
        ),
    };
    let scroll = entity.clone();
    let body = VScroll::new(
        "settings-scroll",
        settings.scroll_y,
        div().w_full().px(pad).pt(4.0).pb(18.0).child(contents),
    )
    .theme(theme.kit)
    .on_scroll(move |dy, max, _, app| {
        scroll.update(app, |v, cx| {
            if let Some(s) = v.admin_extras.settings.as_mut() {
                s.scroll_y = (s.scroll_y - dy).clamp(0.0, max);
                cx.notify();
            }
        })
    });
    let mut right = v_flex()
        .flex_1()
        .min_w(0.0)
        .h_full()
        .bg(theme.canvas_bg)
        .child(head);
    let mut main = h_flex().size_full();
    if compact {
        right = right.child(nav);
    } else {
        main = main
            .child(nav)
            .child(div().w(1.0).h_full().bg(theme.kit.border));
    }
    let row = footer(view, page, theme, entity.clone(), pad);
    let mut kit = theme.kit;
    kit.surface_elevated = theme.canvas_bg;
    kit.radius_lg = 14.0;
    kit.border_strong = theme.kit.border;
    kit.overlay_backdrop = Color::rgba_u8(20, 28, 45, 0.32);
    let content = div().w_full().flex_1().min_h(0.0);
    let content = if cfg!(target_arch = "wasm32") && view.web_storage && page == SettingsPage::Account {
        content.id("web-account-panel")
    } else {
        content.child(body)
    };
    let instant = matches!(page, SettingsPage::General | SettingsPage::Feedback) || (view.web_storage && page == SettingsPage::Account);
    let details = right.child(content).when(!instant, |d| {
        d.child(div().w_full().h(1.0).bg(theme.kit.border)).child(row)
    });
    div().child(
        Dialog::new("settings-dialog", true, "")
            .size(w, h)
            .theme(kit)
            .focus_handle(&settings.focus)
            .body(main.child(details))
            .on_dismiss(move |win, app| dismiss(&entity, win, app)),
    )
}
