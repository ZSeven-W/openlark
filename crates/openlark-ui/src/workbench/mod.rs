//! The project window is a shared Jian view, rendered by the native and WASM hosts.
//! Sensitive input, draft text, local handles and pending IO stay outside the snapshot.
use crate::{app_view::OpenLarkAppView, theme::OpenLarkTheme};
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
pub mod agents;
pub mod automation;
pub mod codegraph;
pub mod continuity;
pub mod controls;
pub mod delivery;
pub mod evolution;
pub mod formats;
mod hub_ui;
pub mod knowledge;
pub mod media;
pub mod notebooks;
mod palette;
pub mod quality;
pub mod references;
mod shell;
pub mod studio;
pub mod teams;
pub mod vault;

#[derive(Default)]
pub struct Workbench {
    pub open: bool,
    pub section: &'static str,
    pub status: String,
    pub notebook: String,
    pub evidence: Vec<openlark_core::hub::Evidence>,
    pub notebooks: notebooks::State,
    pub studio: studio::State,
    pub codegraph: codegraph::State,
    pub media: media::State,
    pub agents: agents::State,
    pub teams: teams::State,
    pub quality: quality::State,
    pub evolution: evolution::State,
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
    menu: bool,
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
            let content = if matches!(key.as_str(), "journal-body" | "team-body") {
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
        if self.workbench.section == "agents" && section != "agents" {
            agents::leave(self);
        }
        if in_hub(self.workbench.section) != in_hub(section) {
            self.workbench.rail = 0.;
        }
        if section == "evolution" && self.workbench.section == "agents" {
            self.workbench.evolution.tab = 0;
        }
        if section == "studio" && (self.workbench.section != section || !self.workbench.open) {
            studio::enter(self);
        }
        self.workbench.menu = false;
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
        if self.workbench.section == "agents" {
            agents::leave(self);
        }
        self.workbench.open = false;
        self.workbench.status.clear();
        cx.notify();
    }
    pub fn project_tick(&mut self, cx: &mut Context<Self>) -> bool {
        vault::watch(self);
        let changed = self.reference_tick(cx);
        automation::poll(self, cx)
            | formats::poll(self, cx)
            | teams::tick(self)
            | notebooks::poll(self, cx)
            | changed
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
            "notebooks" => notebooks::finish(self, &op, result, cx),
            "studio" => studio::finish(self, &op, result, cx),
            "codegraph" => codegraph::finish(self, &op, result, cx),
            "media" => media::finish(self, &op, result, cx),
            "agents" => agents::finish(self, &op, result, cx),
            "teams" => teams::finish(self, &op, result, cx),
            "experiment" => evolution::finish(self, &op, result, cx),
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
const HUB: [(&str, &str, &str); 8] = [
    ("notebooks", "项目笔记本", "Notebooks"),
    ("studio", "研究工作室", "Research studio"),
    ("codegraph", "代码图谱", "Code graph"),
    ("media", "讲解与学习", "Lessons"),
    ("agents", "Agent 召回", "Agent access"),
    ("teams", "团队与共享", "Team sharing"),
    ("quality", "召回评测", "Evaluation"),
    ("evolution", "经验与改进", "Improvement"),
];
fn in_hub(section: &str) -> bool {
    HUB.iter().any(|entry| entry.0 == section)
}
fn panel(name: &str) -> (&'static str, &'static str, &'static str) {
    SECTIONS
        .iter()
        .chain(HUB.iter())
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
    let compact = width < 760.;
    let t = shell::palette(t);
    let sidebar = if compact {
        0.
    } else if width < 1080. {
        204.
    } else {
        228.
    };
    let pad: f32 = if compact {
        14.
    } else if width < 1080. {
        20.
    } else {
        32.
    };
    let pad = pad.max((width - sidebar - 1440.) * 0.5);
    let w = (width - sidebar - 2. * pad - 10.).max(220.);
    let tab = panel(v.workbench.section);
    let hub = in_hub(tab.0);
    let title = tr(tab.1, tab.2);
    let kit = t.kit;
    let body = match tab.0 {
        "notebooks" => notebooks::render(v, t, e.clone(), w, win, cx),
        "studio" => studio::render(v, t, e.clone(), w, win, cx),
        "codegraph" => codegraph::render(v, t, e.clone(), w, win, cx),
        "media" => media::render(v, t, e.clone(), w, win, cx),
        "agents" => agents::render(v, t, e.clone(), w, win, cx),
        "teams" => teams::render(v, t, e.clone(), w, win, cx),
        "quality" => quality::render(v, t, e.clone(), w, win, cx),
        "evolution" => evolution::render(v, t, e.clone(), w, win, cx),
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
            .pt(if compact { 6. } else { 10. })
            .pb(48.)
            .gap(18.)
            .when(tab.0 != "notebooks" && !compact, |d| {
                d.child(text(title).size(26.).weight(700).color(kit.text_primary))
            })
            .child(body),
    )
    .theme(kit)
    .on_scroll(move |dy, max, _, app| {
        scroll.update(app, |v, c| {
            v.workbench.scroll = (v.workbench.scroll - dy).clamp(0., max);
            c.notify();
        })
    });
    let header = shell::header(v, t, e.clone(), compact, pad, hub, title);
    let mut right = v_flex()
        .flex_1()
        .min_w(0.)
        .h_full()
        .bg(t.canvas_bg)
        .child(header);
    if compact && v.workbench.menu {
        right = right.child(shell::menu(v, t, e.clone(), hub));
    }
    if !v.workbench.status.is_empty() {
        right = right.child(
            div().w_full().px(pad).pb(4.).child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(10.)
                    .rounded(9.)
                    .px(14.)
                    .py(9.)
                    .bg(t.active_bg)
                    .child(crate::icons::inbox(16., kit.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(0.)
                            .child(crate::text_wrap::wrapped_text(
                                &v.workbench.status,
                                ((w - 72.) / 8.).max(12.) as usize,
                                13.,
                                kit.text_primary,
                                500,
                            )),
                    )
                    .child(controls::link(
                        "clear-project-status",
                        tr("关闭", "Close"),
                        true,
                        t,
                        e.clone(),
                        |v, _| v.workbench.status.clear(),
                    )),
            ),
        );
    }
    if compact {
        return right.child(contents);
    }
    h_flex()
        .size_full()
        .child(shell::sidebar(v, t, e, sidebar, hub))
        .child(div().h_full().w(1.).bg(t.border_subtle).flex_shrink_0())
        .child(right.child(contents))
}
