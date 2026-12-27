//! The project window is a shared Jian view, rendered by the native and WASM hosts.
//! Sensitive input, draft text, local handles and pending IO stay outside the snapshot.
use crate::{app_view::OpenLarkAppView, theme::OpenLarkTheme};
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
pub mod automation;
pub mod continuity;
pub mod controls;
pub mod delivery;
pub mod formats;
pub mod knowledge;
mod palette;
pub mod references;
pub mod vault;

#[derive(Default)]
pub struct Workbench {
    pub open: bool,
    pub section: &'static str,
    pub status: String,
    pub vault: vault::State,
    pub knowledge: knowledge::State,
    pub references: references::State,
    pub automation: automation::State,
    pub delivery: delivery::State,
    pub formats: formats::State,
    pub continuity: continuity::State,
    fields: BTreeMap<String, InputState>,
    queued: Option<Job>,
    pending: Option<(u64, String, String)>,
    pub busy: bool,
    pub remaining: Option<u64>,
    serial: u64,
    scroll: f32,
    rail: f32,
    pair: [u64; 2],
}

#[derive(serde::Serialize)]
pub struct Job {
    pub id: u64,
    pub area: String,
    pub op: String,
    pub data: Value,
}

impl Workbench {
    pub fn reset_scope(&mut self) {
        // Keep request IDs unique, so a late file import or clipboard reply from
        // the previous workspace cannot be mistaken for a new request.
        *self = Self {
            serial: self.serial,
            remaining: self.remaining,
            ..Self::default()
        };
    }
    pub fn value(&self, id: &str) -> &str {
        self.fields
            .get(id)
            .map(InputState::value)
            .unwrap_or_default()
    }
    pub fn set(&mut self, id: &str, value: impl Into<String>) {
        self.fields
            .entry(id.to_string())
            .or_insert_with(|| InputState::new(""))
            .set_value(value);
    }
    pub fn paste(&mut self, focus: Option<jian_ui::FocusId>, text: &str) -> bool {
        if !self.open || focus.is_none() {
            return false;
        }
        if let Some((key, field)) = self
            .fields
            .iter_mut()
            .find(|(_, field)| Some(field.focus_handle().id()) == focus)
        {
            let content = if key == "journal-body" {
                text.to_owned()
            } else {
                text.lines().collect::<Vec<_>>().join(" ")
            };
            if field.value().len() + content.len() <= 1_048_576 {
                field.insert_str(&content)
            }
            return true;
        }
        false
    }
    pub fn is_focused(&self, window: &Window) -> bool {
        self.open
            && self
                .fields
                .values()
                .any(|f| window.is_focused(f.focus_handle()))
    }
    pub fn request(&mut self, area: &str, op: &str, data: Value) -> bool {
        if self.busy {
            return false;
        }
        self.serial = self.serial.wrapping_add(1);
        self.busy = true;
        self.pending = Some((self.serial, area.into(), op.into()));
        self.queued = Some(Job {
            id: self.serial,
            area: area.into(),
            op: op.into(),
            data,
        });
        true
    }
    pub fn take(&mut self) -> Option<Job> {
        self.queued.take()
    }
}

impl OpenLarkAppView {
    pub fn project_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_drive_tree(cx);
        if self.active_module == openlark_core::NavModule::Doc {
            if self
                .snapshot
                .docs
                .iter()
                .any(|d| d.id == self.active_doc_id && !d.trashed)
            {
                self.load_active_doc_blocks();
            } else {
                self.switch_module(openlark_core::NavModule::Home)
            }
        }
        cx.notify();
    }

    pub fn go_project(&mut self, section: &str, cx: &mut Context<Self>) {
        self.workbench.open = true;
        self.workbench.section = panel(section).0;
        self.workbench.scroll = 0.;
        self.workbench.status.clear();
        self.editor_menu = None;
        self.share_drawer_open = false;
        self.account_menu_open = false;
        self.search_open = false;
        self.home_new_menu_open = false;
        self.workspace_ai_open = false;
        cx.notify();
    }
    pub fn close_project(&mut self, cx: &mut Context<Self>) {
        self.workbench.open = false;
        self.workbench.status.clear();
        cx.notify();
    }
    pub fn project_tick(&mut self, cx: &mut Context<Self>) -> bool {
        vault::watch(self);
        let changed = self.reference_tick(cx);
        automation::poll(self, cx) | formats::poll(self, cx) | changed
    }
    pub fn finish_project(
        &mut self,
        id: u64,
        result: Result<Value, String>,
        cx: &mut Context<Self>,
    ) {
        if self.workbench.pending.as_ref().is_none_or(|p| p.0 != id) {
            return;
        }
        let (_, area, op) = self.workbench.pending.take().unwrap();
        self.workbench.busy = false;
        match area.as_str() {
            "vault" => vault::finish(self, &op, result, cx),
            "delivery" => delivery::finish(self, &op, result, cx),
            "formats" => formats::finish(self, &op, result, cx),
            "continuity" => continuity::finish(self, &op, result, cx),
            _ => self.workbench.status = "Unsupported operation".into(),
        }
        cx.notify();
    }
}

const SECTIONS: [(&str, &str, &str); 8] = [
    ("palette", "命令与布局", "Commands"),
    ("vault", "笔记库与日记", "Notes & journals"),
    ("knowledge", "知识网络", "Knowledge"),
    ("references", "跨文件引用", "Linked data"),
    ("automation", "项目与 AI", "Projects & AI"),
    ("delivery", "客户交付", "Delivery"),
    ("formats", "批量导入导出", "Import & export"),
    ("continuity", "离线与备份", "Offline & backups"),
];
fn panel(name: &str) -> (&'static str, &'static str, &'static str) {
    SECTIONS
        .iter()
        .find(|s| s.0 == name)
        .copied()
        .unwrap_or(SECTIONS[0])
}

#[inline(never)]
pub(crate) fn render_project_view(
    v: &OpenLarkAppView,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    win: &Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = v.admin_extras.locale;
    let tr = |a: &'static str, b: &'static str| locale.text(a, b);
    let (width, _) = win.viewport_size();
    let compact = width < 740.;
    let pad = if compact { 12. } else { 24. };
    let sidebar = if compact { 0. } else { 192. };
    let w = (width - sidebar - 2. * pad - 12.).max(240.);
    let tab = panel(v.workbench.section);
    let kit = t.kit;
    let title = tr(tab.1, tab.2);
    let mut nav = if compact {
        h_flex().flex_wrap().gap(4.).w_full().p(7.)
    } else {
        v_flex().w_full().p(10.).gap(5.)
    };
    for &(id, zh, en) in &SECTIONS {
        let active = tab.0 == id;
        let action = e.clone();
        nav = nav.child(
            h_flex()
                .id(format!("project-section-{id}"))
                .h(if compact { 28. } else { 37. })
                .px(if compact { 6. } else { 10. })
                .items_center()
                .gap(9.)
                .rounded(8.)
                .when(!compact, |d| {
                    use crate::icons;
                    let icon = match id {
                        "vault" => icons::wiki,
                        "knowledge" => icons::network,
                        "references" => icons::link,
                        "automation" => icons::sparkles,
                        "delivery" => icons::share,
                        "formats" => icons::upload_tray,
                        "continuity" => icons::shield,
                        _ => icons::search,
                    };
                    d.w_full().child(icon(
                        16.,
                        if active {
                            kit.accent
                        } else {
                            kit.text_secondary
                        },
                    ))
                })
                .bg(if active { t.active_bg } else { t.sidebar_bg })
                .cursor_pointer()
                .when(!active, |d| d.hover(|s| s.bg(t.hover_bg)))
                .on_click(move |_, _, app| action.update(app, |v, c| v.go_project(id, c)))
                .child(
                    text(tr(zh, en))
                        .size(if compact { 11. } else { 13. })
                        .weight(if active { 650 } else { 480 })
                        .color(if active { kit.accent } else { kit.text_primary }),
                ),
        );
    }
    let body = match tab.0 {
        "vault" => vault::render(v, t, e.clone(), w, win, cx),
        "knowledge" => knowledge::render(v, t, e.clone(), w, win, cx),
        "references" => references::render(v, t, e.clone(), w, win, cx),
        "automation" => automation::render(v, t, e.clone(), w, win, cx),
        "delivery" => delivery::render(v, t, e.clone(), w, win, cx),
        "formats" => formats::render(v, t, e.clone(), w, win, cx),
        "continuity" => continuity::render(v, t, e.clone(), w, win, cx),
        _ => palette::render(v, t, e.clone(), w, win),
    };
    let scroll = e.clone();
    let contents = VScroll::new(
        "project-scroll",
        v.workbench.scroll,
        v_flex()
            .w_full()
            .px(pad)
            .pt(8.)
            .pb(42.)
            .gap(14.)
            .child(body),
    )
    .theme(kit)
    .on_scroll(move |dy, max, _, app| {
        scroll.update(app, |v, c| {
            v.workbench.scroll = (v.workbench.scroll - dy).clamp(0., max);
            c.notify();
        })
    });
    let close = controls::button(
        "close-project",
        tr("返回", "Back"),
        false,
        t,
        e.clone(),
        |v, c| v.close_project(c),
    );
    let header = h_flex()
        .w_full()
        .px(pad)
        .h(62.)
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .child(text(title).size(20.).weight(670).color(kit.text_primary))
        .child(
            h_flex()
                .gap(10.)
                .items_center()
                .when(v.workbench.busy, |d| {
                    d.child(
                        text(tr("处理中…", "Working…"))
                            .size(12.)
                            .color(kit.text_secondary),
                    )
                })
                .child(close),
        );
    let mut right = v_flex()
        .flex_1()
        .min_w(0.)
        .h_full()
        .bg(t.canvas_bg)
        .child(header);
    if !v.workbench.status.is_empty() {
        right =
            right.child(div().w_full().px(pad).pb(8.).child(
                div().w_full().rounded(7.).p(9.).bg(t.active_bg).child(
                    crate::text_wrap::wrapped_text(
                        &v.workbench.status,
                        ((w - 24.) / 7.5).max(15.) as usize,
                        13.,
                        kit.text_primary,
                        500,
                    ),
                ),
            ));
    }
    if compact {
        right = right.child(nav.bg(t.sidebar_bg));
        return right.child(contents);
    }
    let side = e.clone();
    let rail = VScroll::new("project-rail", v.workbench.rail, nav)
        .theme(kit)
        .on_scroll(move |dy, max, _, app| {
            side.update(app, |v, c| {
                v.workbench.rail = (v.workbench.rail - dy).clamp(0., max);
                c.notify();
            })
        });
    h_flex()
        .size_full()
        .child(
            v_flex()
                .w(sidebar)
                .h_full()
                .flex_shrink_0()
                .bg(t.sidebar_bg)
                .child(
                    h_flex()
                        .items_center()
                        .gap(8.)
                        .pl(20.)
                        .pt(22.)
                        .pb(14.)
                        .child(crate::icons::openlark_logo(23.))
                        .child(
                            text(tr("工作台", "Workbench"))
                                .size(17.)
                                .weight(670)
                                .color(kit.text_primary),
                        ),
                )
                .child(rail),
        )
        .child(right.child(contents))
}
