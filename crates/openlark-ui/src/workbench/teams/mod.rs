//! The shared view never merges delegated content into the user's documents,
//! model context, backup or clipboard. A server lease is ephemeral UI state.
use crate::{
    app_view::OpenLarkAppView as View, text_wrap::wrapped_text, theme::OpenLarkTheme,
    workbench::controls,
};
use jian_ui::prelude::*;
use openlark_core::hub::{
    now,
    teams::{Entry, Listing, Membership, Preview, Role},
};
use serde_json::{json, Value};

mod panel;

const BODY: &str = "team-body";
const COMMENT: &str = "team-comment";
const TARGET: &str = "team-recipient";
const QUERY: &str = "team-query";
const CREDENTIAL: &str = "teams-access-key";

struct Line {
    row: usize,
    body: String,
    folded: String,
}

// Build once per authorized revision. Keep the index in this view only,
// including when the document came from the encrypted offline lease.
fn index(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for (row, line) in text.lines().enumerate() {
        let mut chars = line.chars().peekable();
        while chars.peek().is_some() {
            let body: String = chars.by_ref().take(400).collect();
            lines.push(Line {
                row: row + 1,
                folded: body.to_lowercase(),
                body,
            });
        }
    }
    lines
}

#[derive(Default)]
pub struct State {
    index: Vec<Line>,
    list: Option<Listing>,
    active: Option<(String, u64)>,
    entries: Vec<Entry>,
    preview: Option<Preview>,
    offline: bool,
    offline_allowed: bool,
    pin_saved: bool,
    stale: Option<String>,
    role: Role,
    days: u16,
    folder: Option<u64>,
    last_check: i64,
    credential_origin: Option<String>,
    request: Option<Value>,
    confirmation: Option<String>,
    show_picker: bool,
    outgoing: bool,
    page: usize,
}

fn tr(v: &View, zh: &'static str, en: &'static str) -> &'static str {
    v.admin_extras.locale.text(zh, en)
}

fn clear_preview(v: &mut View) {
    let team = &mut v.workbench.teams;
    team.preview = None;
    team.index.clear();
    team.offline = false;
    team.pin_saved = false;
    team.stale = None;
    team.page = 0;
    for k in [BODY, COMMENT, QUERY] {
        v.workbench.set(k, "");
    }
}
fn clear_selection(v: &mut View) {
    clear_preview(v);
    let st = &mut v.workbench.teams;
    st.entries.clear();
    st.active = None;
    st.confirmation = None;
}

fn request(v: &mut View, mut data: Value) {
    if v.workbench.busy {
        v.workbench.status = tr(v, "请先等待当前操作完成", "Wait for the current operation").into();
        return;
    }
    let pending = json!({"op":data["op"],"id":data["id"],"generation":data["generation"]});
    if !v.web_storage && !cfg!(target_arch = "wasm32") {
        if v.workbench
            .teams
            .credential_origin
            .as_deref()
            .is_some_and(|o| o != v.server_url)
        {
            clear_selection(v);
            v.workbench.set(CREDENTIAL, "");
            v.workbench.teams.list = None;
            v.workbench.teams.credential_origin = None;
            return;
        }
        v.workbench.teams.credential_origin = Some(v.server_url.clone());
        let token = v.workbench.value(CREDENTIAL).trim();
        if token.is_empty() || v.server_url.trim().is_empty() || v.is_demo() {
            v.workbench.status = tr(
                v,
                "请连接自托管服务并输入个人访问令牌",
                "Connect your server and enter your personal access token",
            )
            .into();
            return;
        }
        data["selfHosted"] = json!({"origin":v.server_url,"token":token});
    }
    if v.workbench.request("teams", "command", data) {
        v.workbench.teams.request = Some(pending);
        v.workbench.teams.last_check = now();
        v.workbench.status.clear();
    }
}

fn action(v: &mut View, op: &str, mut payload: Value) {
    let st = &v.workbench.teams;
    let Some((id, generation)) = st.active.as_ref() else {
        return;
    };
    payload["id"] = json!(id);
    payload["generation"] = json!(generation);
    payload["op"] = json!(op);
    if let Some(p) = &st.preview {
        payload["doc"] = json!(p.doc);
        if matches!(op, "comment" | "propose") && !p.review.is_empty() {
            payload["review"] = json!(p.review);
        }
        if matches!(op, "edit" | "comment" | "draft" | "propose") {
            payload["revision"] = json!(p.revision)
        }
    }
    request(v, payload)
}

pub fn finish(v: &mut View, _op: &str, result: Result<Value, String>, cx: &mut Context<View>) {
    let Some(job) = v.workbench.teams.request.take() else {
        return;
    };
    if !v.workbench.open || v.workbench.section != "teams" {
        clear_selection(v);
        v.workbench.teams.list = None;
        return;
    }
    let op = job["op"].as_str().unwrap_or("");
    let result = result.and_then(|out| update(v, op, &job, &out));
    match result {
        Err(err) => {
            // Fail closed on network errors, including any previous preview.
            // Explicitly pinned offline copies require a separate local action.
            clear_selection(v);
            v.workbench.teams.list = None;
            v.workbench.status = err;
        }
        Ok(message) => {
            v.workbench.status = message.into();
        }
    }
    cx.notify()
}

fn update(v: &mut View, op: &str, job: &Value, out: &Value) -> Result<&'static str, String> {
    let invalid = tr(
        v,
        "响应已失效，请重新授权",
        "Invalid response. Reauthorize.",
    );
    if out.get("memberships").is_some() {
        let mut list: Listing = serde_json::from_value(out.clone()).map_err(|_| invalid)?;
        let stamp = now();
        list.memberships = list
            .memberships
            .into_iter()
            .filter_map(|m| m.visible_for(&list.account, stamp))
            .collect();
        let st = &v.workbench.teams;
        let old_account = st.list.as_ref().map(|l| &l.account);
        if old_account.is_some_and(|id| id != &list.account)
            || st.active.as_ref().is_some_and(|(id, gen)| {
                !list
                    .memberships
                    .iter()
                    .any(|m| &m.id == id && m.generation == *gen && m.accepted)
            })
        {
            clear_selection(v);
        }
        v.workbench.teams.list = Some(list);
        v.workbench.teams.last_check = stamp;
        v.workbench.teams.confirmation = None;
        if op == "invite" {
            v.workbench.set(TARGET, "");
            return Ok(tr(
                v,
                "邀请已加入对方的团队收件箱",
                "Invitation added to the team inbox",
            ));
        }
        return Ok(if op == "list" {
            ""
        } else {
            tr(v, "团队权限已更新", "Permissions updated")
        });
    }
    if op == "copy" && out["copied"] == true {
        return Ok(tr(v, "账号 ID 已复制", "Account ID copied"));
    }
    if op == "forget" && out["forgotten"] == true {
        clear_selection(v);
        return Ok(tr(
            v,
            "此设备上的共享副本已移除",
            "Local shared copy removed",
        ));
    }
    if op == "pin" && out["pinned"] == true {
        v.workbench.teams.pin_saved = true;
        return Ok(tr(
            v,
            "已将这篇文档加密保存到本机",
            "Saved an encrypted copy to this device",
        ));
    }
    if op == "draft" && out["draftSaved"] == true {
        return Ok(tr(v, "离线草稿已加密保存", "Offline draft saved locally"));
    }
    let source = if op == "resume" { out } else { job };
    let id = source["id"].as_str().ok_or(invalid)?.to_owned();
    let generation = source["generation"].as_u64().ok_or(invalid)?;
    if op == "browse" {
        let entries: Vec<Entry> =
            serde_json::from_value(out["entries"].clone()).map_err(|_| invalid)?;
        if v.workbench
            .teams
            .active
            .as_ref()
            .is_none_or(|(old, _)| old != &id)
        {
            clear_selection(v)
        }
        let state = &mut v.workbench.teams;
        state.active = Some((id, generation));
        state.entries = entries;
        state.last_check = now();
        v.workbench.scroll = 0.;
        return Ok("");
    }
    let doc: Preview = serde_json::from_value(out["preview"].clone()).map_err(|_| invalid)?;
    let offline = out["offline"] == true;
    if doc.expires <= now() || (offline && doc.offline_until <= now()) {
        return Err(invalid.into());
    }
    if op == "resume" {
        clear_selection(v)
    }
    v.workbench.set(
        BODY,
        doc.draft
            .as_ref()
            .map(|d| d.text.as_str())
            .or_else(|| out["draft"].as_str())
            .unwrap_or(&doc.text),
    );
    v.workbench.set(COMMENT, "");
    v.workbench.set(QUERY, "");
    let st = &mut v.workbench.teams;
    st.page = 0;
    st.active = Some((id, generation));
    st.stale = out["staleDraft"].as_str().map(str::to_string);
    st.offline = offline;
    st.pin_saved = op == "resume";
    st.last_check = now();
    st.index = index(&doc.text);
    st.preview = Some(doc);
    v.workbench.scroll = 0.;
    Ok(match op {
        "propose" => tr(
            v,
            "审阅稿已回交，原件未修改",
            "Review draft returned. Original unchanged.",
        ),
        "comment" => tr(v, "评论已保存", "Comment saved"),
        "edit" => tr(v, "服务器已保存新版本", "New revision saved"),
        _ => "",
    })
}

/// No remote body remains available after losing access or leaving the view.
pub fn tick(v: &mut View) -> bool {
    let s = &v.workbench.teams;
    if !v.workbench.open || v.workbench.section != "teams" {
        if s.list.is_some() || s.active.is_some() || !v.workbench.value(CREDENTIAL).is_empty() {
            clear_selection(v);
            v.workbench.teams.list = None;
            v.workbench.teams.credential_origin = None;
            v.workbench.set(CREDENTIAL, "");
            return true;
        }
        return false;
    }
    let now = now();
    if s.preview
        .as_ref()
        .is_some_and(|p| p.expires <= now || (s.offline && p.offline_until <= now))
        || s.entries.iter().any(|e| e.expires <= now)
    {
        clear_selection(v);
        v.workbench.teams.list = None;
        v.workbench.status =
            tr(v, "共享已到期，请刷新", "Access expired. Refresh the list.").into();
        return true;
    }
    if !s.offline
        && (s.list.is_some() || s.active.is_some())
        && !v.workbench.busy
        && now.saturating_sub(s.last_check) >= 30
    {
        request(v, json!({"op":"list"}));
        return true;
    }
    false
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Context<View>,
) -> Div {
    panel::render(v, t, e, w, win)
}
