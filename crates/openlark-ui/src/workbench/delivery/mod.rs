//! Hosted delivery workbench, shared by the native client and the Web editor.
//! Selections and the capability live in this view, not the workspace file.
use crate::{app_view::OpenLarkAppView, theme::OpenLarkTheme, workbench::controls};
use jian_ui::prelude::*;
use openlark_core::delivery::{self, File, Listing, Material, Publication, Record};
use serde::Deserialize;
use serde_json::{json, Value};

mod compose;
mod inspect;
mod visibility;
mod widgets;

const TITLE: &str = "delivery-title";
const CLIENT: &str = "delivery-client";
const NOTE: &str = "delivery-note";
const FIND: &str = "delivery-filter";
const PER_PAGE: usize = 8;
type App = OpenLarkAppView;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Mode {
    #[default]
    Compose,
    Pick,
    Preview,
    Manage,
    Inspect,
    Review,
    Version,
    Revoke,
    Clear,
}
#[derive(Deserialize)]
struct Details {
    entry: Listing,
    record: Record,
    token: Option<String>,
}
#[derive(Default)]
pub struct State {
    mode: Mode,
    details: Option<Details>,
    listings: Vec<Listing>,
    days: usize,
    downloads: bool,
    history: bool,
    picked: Vec<Material>,
    files: Vec<File>,
    approved: Vec<File>,
    candidate: Option<Material>,
    doc_page: usize,
    field_page: usize,
    file_page: usize,
    preview: Option<Publication>,
    version: u32,
    review_page: usize,
    delivery_page: usize,
    preview_page: usize,
}

fn tr(v: &App, cn: &'static str, en: &'static str) -> &'static str {
    v.admin_extras.locale.text(cn, en)
}
fn request(v: &mut App, op: &str, data: Value) {
    if v.workbench.request("delivery", op, data) {
        v.workbench.status.clear();
    } else {
        v.workbench.status = tr(v, "请等待上一步完成", "Wait for the previous request").into();
    }
}
fn mode(v: &mut App, page: Mode) {
    v.workbench.scroll = 0.;
    v.workbench.status.clear();
    v.workbench.delivery.mode = page;
}
fn reset(v: &mut App) {
    v.workbench.delivery = State::default();
    for id in [TITLE, NOTE, CLIENT, FIND] {
        v.workbench.set(id, String::new());
    }
    mode(v, Mode::Compose);
}
fn revise(v: &mut App) {
    let state = &mut v.workbench.delivery;
    let Some(d) = state.details.as_ref() else {
        return;
    };
    let Some(edition) = d.record.editions.last() else {
        return;
    };
    let client = d.entry.client.clone();
    let title = edition.content.title.clone();
    state.approved.clear();
    state.downloads = false;
    state.history = false;
    state.picked.clear();
    state.candidate = None;
    state.preview = None;
    state.doc_page = 0;
    v.workbench.set(CLIENT, client);
    v.workbench.set(TITLE, title);
    v.workbench.set(NOTE, String::new());
    v.workbench.set(FIND, String::new());
    mode(v, Mode::Compose);
    v.workbench.status = tr(
        v,
        "将更新原客户链接。请重新勾选材料，旧版本默认不再公开。",
        "Same customer URL. Re-select the materials. Earlier versions will be hidden by default.",
    )
    .into();
}
fn preview(v: &mut App) {
    let state = &v.workbench.delivery;
    let publication = Publication {
        title: v.workbench.value(TITLE).trim().into(),
        note: v.workbench.value(NOTE).trim().into(),
        materials: state.picked.clone(),
        files: state.approved.clone(),
    };
    let client = v.workbench.value(CLIENT).trim();
    let valid =
        Record::new(client.into()).and_then(|_| publication.validate(&v.snapshot, &state.files));
    if let Err(f) = valid {
        v.workbench.status = match f {
            delivery::Fault::Changed | delivery::Fault::Missing => tr(
                v,
                "来源已变化，请移除后重新选择并核对附件",
                "Source changed. Remove and reselect it, then verify attachments.",
            ),
            delivery::Fault::Full => tr(
                v,
                "本次内容超过 192 KiB，请减少材料",
                "Reduce the selection to 192 KiB or less.",
            ),
            _ => tr(
                v,
                "请填写客户与封面标题，并至少选择一项可见内容",
                "Enter a recipient and cover title, and select at least one field.",
            ),
        }
        .into();
        return;
    }
    if !studio_sources_available(v, &publication) {
        v.workbench.status = tr(
            v,
            "请从研究工作室重新生成客户版。",
            "Rebuild the client edition in Studio.",
        )
        .into();
        return;
    }
    if !visibility::screened(v, &publication) {
        v.workbench.status = tr(
            v,
            "所选单元格已隐藏，请重新选择",
            "A selected cell is now hidden. Review your selection.",
        )
        .into();
        return;
    }
    if publication.materials.iter().any(|m| {
        !v.snapshot
            .docs
            .iter()
            .any(|d| d.id == m.doc && d.workspace_id == v.active_workspace_id)
    }) {
        v.workbench.status = tr(
            v,
            "请仅选择当前工作区的材料",
            "Use only materials from this workspace.",
        )
        .into();
        return;
    }
    v.workbench.delivery.preview = Some(publication);
    v.workbench.delivery.preview_page = 0;
    mode(v, Mode::Preview);
}
fn publish(v: &mut App) {
    if !v.web_storage {
        v.workbench.status = tr(
            v,
            "发布需要托管账号",
            "A hosted account is required to publish.",
        )
        .into();
        return;
    }
    let s = &v.workbench.delivery;
    let Some(p) = s.preview.as_ref() else { return };
    if p.validate(&v.snapshot, &s.files).is_err()
        || !visibility::screened(v, p)
        || !studio_sources_available(v, p)
    {
        v.workbench.status = tr(
            v,
            "来源已变更，请重新预览",
            "Materials changed. Preview the release again.",
        )
        .into();
        return;
    }
    let entry = s.details.as_ref().map(|d| &d.entry);
    let payload = json!({"id":entry.map(|d|&d.id),"client":v.workbench.value(CLIENT).trim(),
        "expected":entry.map_or(0,|d|d.version),"days":days(s.days),"downloads":s.downloads,"history":s.history,"content":p});
    request(v, "publish", payload);
}
fn days(i: usize) -> u64 {
    [7, 30, 1][i % 3]
}
fn refresh(v: &mut App) {
    if let Some(d) = v.workbench.delivery.details.as_ref() {
        let payload = json!({"id":d.entry.id});
        request(v, "inspect", payload);
    } else {
        request(v, "list", json!({}));
    }
}
fn apply(
    v: &mut App,
    op: &str,
    data: Value,
    cx: &mut Context<App>,
) -> Result<(), serde_json::Error> {
    match op {
        "list" => {
            v.workbench.delivery.listings = serde_json::from_value(data["entries"].clone())?;
            v.workbench.delivery.delivery_page = 0;
            mode(v, Mode::Manage);
        }
        "copy" => {
            v.workbench.status = if data["manual"] == true {
                tr(v, "请在窗口中复制链接", "Copy the link in the dialog")
            } else {
                tr(v, "客户链接已复制", "Client link copied")
            }
            .into();
        }
        "files" => {
            let files: Vec<File> = serde_json::from_value(data["files"].clone())?;
            let s = &mut v.workbench.delivery;
            s.approved.retain(|old| files.contains(old));
            s.files = files;
            s.file_page = 0;
            if s.files.is_empty() {
                v.workbench.status = tr(v, "还没有云附件", "No hosted files yet").into();
            }
        }
        _ => {
            let d: Details = serde_json::from_value(data)?;
            let changed = delivery::update_inbox(&mut v.snapshot, &d.entry.id, Some(&d.record));
            let count = d.record.feedback.len();
            let state = &mut v.workbench.delivery;
            state.version = d.entry.version;
            state.details = Some(d);
            state.preview_page = 0;
            state.review_page = state.review_page.min(count.saturating_sub(1) / PER_PAGE);
            if op == "publish" {
                state.preview = None;
                state.picked.clear();
                state.approved.clear();
            }
            mode(
                v,
                if op == "resolve" {
                    Mode::Review
                } else {
                    Mode::Inspect
                },
            );
            if changed {
                v.project_changed(cx);
            }
            v.workbench.status = match op {
                "publish" => tr(
                    v,
                    "已发布固定版本。请只将链接发给指定客户。",
                    "Frozen edition published. Send the link only to the intended recipient.",
                ),
                "revoke" => tr(
                    v,
                    "已撤销此客户的全部版本和附件访问",
                    "All editions and downloads revoked for this recipient.",
                ),
                "resolve" => tr(v, "已处理反馈", "Marked as resolved"),
                "clear" => tr(
                    v,
                    "已清空已撤销的副本，保留撤销记录",
                    "Revoked content cleared. Audit entry retained.",
                ),
                _ => "",
            }
            .into();
        }
    }
    Ok(())
}
pub fn finish(v: &mut App, op: &str, result: Result<Value, String>, cx: &mut Context<App>) {
    match result {
        Err(e) => v.workbench.status = e,
        Ok(data) => {
            if apply(v, op, data, cx).is_err() {
                v.workbench.status = tr(
                    v,
                    "交付响应格式异常，请刷新",
                    "Could not read the release. Refresh and try again.",
                )
                .into();
            }
        }
    }
    cx.notify()
}

pub fn render(
    v: &App,
    t: OpenLarkTheme,
    e: Entity<App>,
    w: f32,
    window: &Window,
    _cx: &mut Context<App>,
) -> Div {
    let panel = widgets::Panel { v, t, e, w, window };
    let state = &v.workbench.delivery;
    let nav = panel
        .row()
        .gap(12.)
        .child(panel.button(
            "new",
            panel.tr("新建交付", "New delivery"),
            matches!(state.mode, Mode::Compose | Mode::Pick | Mode::Preview),
            |v, _| reset(v),
        ))
        .child(panel.button(
            "manage",
            panel.tr("客户与反馈", "Recipients"),
            matches!(
                state.mode,
                Mode::Manage
                    | Mode::Inspect
                    | Mode::Review
                    | Mode::Version
                    | Mode::Revoke
                    | Mode::Clear
            ),
            |v, _| request(v, "list", json!({})),
        ));
    let mut pane = v_flex().w_full().min_w(0.).flex_shrink_0().gap(16.).child(
        v_flex()
            .w_full()
            .child(nav)
            .child(div().w_full().h(1.).bg(t.kit.border)),
    );
    if !v.web_storage {
        pane = pane.child(h_flex().w_full().p(12.).gap(9.).items_center().rounded(10.).bg(t.active_bg)
            .child(crate::icons::cloud_check(18.,t.kit.accent))
            .child(div().flex_1().min_w(0.).child(panel.caption(panel.tr(
            "可在本机预览。发布与反馈需要登录云空间。",
            "Local previews are available. Sign in to a hosted workspace to publish and review.",
        )))))
    }
    if v.workbench.busy {
        return pane
            .child(panel.caption(panel.tr("正在读取交付服务…", "Contacting delivery service…")));
    }
    let body = match state.mode {
        Mode::Compose => panel.compose(),
        Mode::Pick => panel.pick(),
        Mode::Preview => panel.preview(),
        Mode::Manage => panel.manage(),
        Mode::Inspect | Mode::Review | Mode::Version | Mode::Revoke | Mode::Clear => {
            panel.inspect()
        }
    };
    pane.child(body)
}

fn studio_sources_available(v: &App, release: &Publication) -> bool {
    release.materials.iter().all(|item| {
        openlark_core::hub::studio::can_share(&v.snapshot, v.active_workspace_id, item.doc)
    })
}

/// Populate a new review, never publish or inherit a prior recipient, file,
/// download permission or link. The guest projection is checked again here.
pub(super) fn prepare_studio(v: &mut App, id: u64, cx: &mut Context<App>) {
    let Some(material) = delivery::candidates(&v.snapshot, id).filter(|m| {
        !m.fields.is_empty()
            && openlark_core::hub::studio::can_share(&v.snapshot, v.active_workspace_id, id)
    }) else {
        v.workbench.status = tr(v, "没有可安全交付的内容", "Nothing to deliver").into();
        return;
    };
    reset(v);
    v.workbench.set(TITLE, material.title.clone());
    v.workbench.delivery.picked.push(material);
    v.go_project("delivery", cx);
    v.workbench.status = tr(
        v,
        "已生成客户副本。请填写收件人，复核可见内容后再发布。",
        "Client copy created. Enter a recipient and review the visible content before publishing.",
    )
    .into();
}

/// Honor the same transient row and column filters as the delivery picker.
pub(super) fn studio_cell_visible(
    v: &App,
    doc_id: u64,
    tab: usize,
    row: usize,
    col: usize,
) -> bool {
    if tab >= 16_384 || row >= 1_048_576 || col >= 16_384 {
        return false;
    }
    let column = openlark_core::col_index_to_letters(col);
    let label = format!("S{} · {}{}", tab + 1, column, row + 1);
    visibility::allowed(v, doc_id, &label)
}
