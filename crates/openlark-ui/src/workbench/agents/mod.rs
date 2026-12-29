//! Grants, credentials, request previews and receipt history never enter the
//! workspace. The host supplies the owner session and keeps its bearer private.
use crate::{
    app_view::OpenLarkAppView as View, i18n::Locale, theme::OpenLarkTheme, workbench::controls,
};
use jian_ui::prelude::*;
use openlark_core::hub::{agents::Mode, notebooks, now};
use serde_json::{json, Value};
use std::collections::BTreeSet;

mod cards;
mod review;

pub struct State {
    name_mode: Mode,
    days: u8,
    notebook: Option<String>,
    propose: bool,
    lessons: bool,
    form: bool,
    requests: Vec<Value>,
    detail: Value,
    selected: BTreeSet<(String, String)>,
    credential: Option<(String, String)>,
    endpoint: String,
    loaded: bool,
    workspace: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            name_mode: Mode::Review,
            days: 7,
            notebook: None,
            propose: false,
            lessons: false,
            form: false,
            requests: Vec::new(),
            detail: Value::Null,
            selected: BTreeSet::new(),
            credential: None,
            endpoint: String::new(),
            loaded: false,
            workspace: 0,
        }
    }
}

pub fn leave(v: &mut View) {
    v.workbench.agents = State::default();
    v.workbench.fields.retain(|k, _| !k.starts_with("agent-"));
}

fn send(v: &mut View, op: &str, mut request: Value) {
    if v.workbench.busy {
        return;
    }
    let l = v.admin_extras.locale;
    if op != "copy" {
        request["workspace"] = json!(v.active_workspace_id);
        if !v.web_storage {
            request["origin"] = json!(v.server_url);
            let session = v.workbench.value("agent-session-key").trim();
            if session.is_empty() && !cfg!(target_arch = "wasm32") {
                v.workbench.status = l
                    .text(
                        "请填写当前自建服务的登录凭据",
                        "Enter this server’s session token",
                    )
                    .into();
                return;
            }
            request["session"] = json!(session);
        }
    }
    v.workbench.agents.workspace = v.active_workspace_id;
    v.workbench.status.clear();
    v.workbench.request("agents", op, request);
}

fn issue(v: &mut View) {
    let name = v.workbench.value("agent-name").trim();
    let model = v.workbench.value("agent-model").trim();
    if name.is_empty() || model.is_empty() {
        v.workbench.status = v
            .admin_extras
            .locale
            .text(
                "请填写名称和接收模型",
                "Enter an agent name and destination model",
            )
            .into();
        return;
    }
    let st = &v.workbench.agents;
    let notebook = st.notebook.as_ref().unwrap_or(&v.workbench.notebook);
    let req = json!({"name":name,"notebook":notebook,"mode":st.name_mode,"days":st.days,
        "model":model,"propose":st.propose,"lessons":st.lessons});
    send(v, "grant", req)
}

pub fn finish(v: &mut View, op: &str, result: Result<Value, String>, _cx: &mut Context<View>) {
    let st = &mut v.workbench.agents;
    if !v.workbench.open || v.workbench.section != "agents" || st.workspace != v.active_workspace_id
    {
        return;
    }
    let locale = v.admin_extras.locale;
    let value = match result {
        Ok(value) => value,
        Err(message) => {
            st.detail = Value::Null;
            st.selected.clear();
            v.workbench.status = message;
            return;
        }
    };
    if let Some(endpoint) = value["endpoint"].as_str() {
        st.endpoint = endpoint.to_owned()
    }
    if op == "copy" {
        st.credential = None;
        v.workbench.status = if value["manual"] == true {
            locale.text("请在弹窗内复制凭据", "Copy the credential in the dialog")
        } else {
            locale.text(
                "已复制，请妥善保管",
                "Copied. Keep this credential private.",
            )
        }
        .to_owned();
        return;
    }
    st.selected.clear();
    if op == "grant" {
        if let (Some(key), Some(id)) = (value["token"].as_str(), value["grant"]["id"].as_str()) {
            st.credential = Some((id.into(), key.into()));
            st.form = false;
            st.detail = Value::Null;
            st.requests.insert(0, value["grant"].clone());
            st.propose = false;
            st.lessons = false;
            st.name_mode = Mode::Review;
            st.notebook = None;
            v.workbench.set("agent-name", "");
            v.workbench.set("agent-model", "");
            v.workbench.scroll = 0.;
        }
        return;
    }
    if op == "revoke" {
        st.detail = Value::Null;
        st.credential = None;
        st.requests.clear();
        v.workbench.status = locale.text("已撤销此授权", "Access revoked").into();
        send(v, "list", json!({}));
        return;
    }
    if op == "list" {
        st.requests = value["grants"].as_array().cloned().unwrap_or_default();
        st.loaded = true;
        st.detail = Value::Null;
        st.form = false;
        if let Some((id, _)) = &st.credential {
            if !st
                .requests
                .iter()
                .any(|g| g["id"] == *id && g["active"] == true)
            {
                st.credential = None
            }
        }
        v.workbench.scroll = 0.;
        return;
    }
    if let Some(item) = st
        .requests
        .iter_mut()
        .find(|r| r["id"] == value["grant"]["id"])
    {
        *item = value["grant"].clone()
    }
    st.detail = value;
    v.workbench.scroll = 0.;
}

struct Ui<'a> {
    v: &'a View,
    t: OpenLarkTheme,
    e: Entity<View>,
    win: &'a Window,
    l: Locale,
    w: f32,
}
impl Ui<'_> {
    fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        self.l.text(zh, en)
    }
    fn button(
        &self,
        id: &str,
        label: &str,
        primary: bool,
        click: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::button(
            &format!("agent-{id}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            click,
        )
    }
    fn input(&self, key: &str, label: &str) -> Div {
        controls::input(key, label, self.t, self.e.clone(), self.win, self.v)
    }
    fn row(&self) -> Div {
        h_flex()
            .flex_shrink_0()
            .flex_wrap()
            .w_full()
            .gap(8.)
            .items_center()
    }
    fn stack(&self) -> Div {
        v_flex().w_full().min_w(0.).gap(10.).flex_shrink_0()
    }
    fn card(&self) -> Div {
        self.stack()
            .p(if self.w < 460. { 14. } else { 18. })
            .border_1()
            .border_color(self.t.kit.border)
            .rounded(12.)
            .bg(self.t.surface_card)
    }
    fn lines(&self, label: &str, primary: bool) -> Div {
        let units = ((self.w - 86.) / 8.4).max(16.) as usize;
        crate::text_wrap::wrapped_text(
            label,
            units,
            if primary { 15. } else { 13. },
            if primary {
                self.t.kit.text_primary
            } else {
                self.t.kit.text_secondary
            },
            if primary { 610 } else { 420 },
        )
        .flex_shrink_0()
    }
    fn chip(&self, label: &str, on: bool) -> Div {
        h_flex()
            .items_center()
            .h(25.)
            .px(8.)
            .rounded(7.)
            .bg(if on {
                self.t.active_bg
            } else {
                self.t.sidebar_bg
            })
            .child(text(label.to_owned()).size(12.).weight(600).color(if on {
                self.t.kit.accent
            } else {
                self.t.kit.text_secondary
            }))
    }
    fn label_mode(&self, mode: &str) -> &'static str {
        match mode {
            "auto" => self.tr("自动召回", "Automatic"),
            "manual" => self.tr("手选片段", "Manual"),
            _ => self.tr("推荐后确认", "Review first"),
        }
    }
    fn notebook(&self, id: &str) -> String {
        if id.is_empty() {
            return self
                .tr("当前空间的可读文档", "Accessible workspace documents")
                .into();
        }
        notebooks::list(&self.v.snapshot, self.v.active_workspace_id)
            .into_iter()
            .find(|(k, _)| k == id)
            .map(|(_, n)| n)
            .unwrap_or_else(|| self.tr("笔记本已不可用", "Notebook unavailable").to_owned())
    }
    fn form(&self) -> Div {
        let st = &self.v.workbench.agents;
        let selected = st.notebook.as_ref().unwrap_or(&self.v.workbench.notebook);
        let mut books = self.row();
        for (i, (id, name)) in std::iter::once((String::new(), self.notebook("")))
            .chain(notebooks::list(
                &self.v.snapshot,
                self.v.active_workspace_id,
            ))
            .enumerate()
        {
            let active = selected == &id;
            let name = name
                .chars()
                .take(if self.w < 550. { 15 } else { 32 })
                .collect::<String>();
            books = books.child(
                self.choice(&format!("source-{i}"), &name, active, move |v, _| {
                    v.workbench.agents.notebook = Some(id.clone())
                }),
            );
        }
        let mut modes = self.row();
        for (mode, key) in [
            (Mode::Review, "review"),
            (Mode::Manual, "manual"),
            (Mode::Auto, "auto"),
        ] {
            modes = modes.child(self.choice(
                &format!("mode-{key}"),
                self.label_mode(key),
                mode == st.name_mode,
                move |v, _| v.workbench.agents.name_mode = mode,
            ))
        }
        let mut days = self.row();
        for n in [1, 7, 30, 90] {
            let label = format!("{n} {}", self.tr("天", "days"));
            days = days.child(self.choice(
                &format!("days-{n}"),
                &label,
                st.days == n,
                move |v, _| v.workbench.agents.days = n,
            ))
        }
        let hint=match st.name_mode{
            Mode::Review=>self.tr("每次请求都需确认。授权前，Agent 仅能得到请求编号。","Each request needs approval. Until then the agent receives no source text."),
            Mode::Manual=>self.tr("只发送你逐条勾选的证据。","Only the evidence you explicitly select can be retrieved."),
            Mode::Auto=>self.tr("此范围内的请求会直接返回资料片段。只为可信客户端启用。","This client can retrieve matching excerpts without review. Enable only for trusted clients."),
        };
        let options = self
            .row()
            .child(self.choice(
                "lessons",
                self.tr("召回已验证经验", "Read verified lessons"),
                st.lessons,
                |v, _| {
                    let st = &mut v.workbench.agents;
                    st.lessons = !st.lessons;
                },
            ))
            .child(self.choice(
                "proposal",
                self.tr("提交候选经验", "Propose lessons"),
                st.propose,
                |v, _| {
                    let st = &mut v.workbench.agents;
                    st.propose = !st.propose;
                },
            ));
        let disclosure = self.tr(
            "凭据只显示一次。接收方由客户端声明，获准读取的内容可能被保留。",
            "Copy the credential once. The client declares its recipient and may retain released text.",
        );
        let buttons = self
            .row()
            .child(self.button(
                "submit",
                self.tr("确认授权", "Authorize"),
                true,
                |v, _| issue(v),
            ))
            .child(
                self.link("cancel", self.tr("取消", "Cancel"), false, |v, _| {
                    v.workbench.agents.form = false
                }),
            );
        self.card()
            .id("agent-form")
            .child(self.lines(self.tr("新增独立授权", "Create an independent grant"), true))
            .child(self.input("agent-name", self.tr("Agent 名称", "Agent name")))
            .child(self.input(
                "agent-model",
                self.tr(
                    "接收模型或执行环境的准确名称",
                    "Exact recipient model or runtime name",
                ),
            ))
            .child(self.rule())
            .child(self.lines(self.tr("资料范围", "Sources"), true))
            .child(books)
            .child(self.lines(self.tr("召回方式", "Retrieval mode"), true))
            .child(modes)
            .child(self.lines(hint, false))
            .child(self.lines(self.tr("有效期", "Validity"), true))
            .child(days)
            .child(self.lines(
                self.tr("可选权限，默认关闭", "Optional privileges, off by default"),
                false,
            ))
            .child(options)
            .child(self.rule())
            .child(self.lines(disclosure, false))
            .child(buttons)
    }
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Context<View>,
) -> Div {
    let ui = Ui {
        v,
        t,
        e,
        win,
        l: v.admin_extras.locale,
        w,
    };
    let st = &v.workbench.agents;
    let mut panel = ui.stack().gap(16.).id("agent-hub");
    if !v.web_storage {
        panel = panel.child(ui.lines(
            &format!(
                "{} · {}",
                ui.tr("自托管服务", "Self-hosted server"),
                v.server_url
            ),
            false,
        ));
        if !cfg!(target_arch = "wasm32") {
            panel = panel.child(ui.input(
                "agent-session-key",
                ui.tr(
                    "自托管登录会话，离开本页清除",
                    "Server session, cleared when leaving this page",
                ),
            ))
        }
    }
    if let Some((_, key)) = &st.credential {
        let key = key.clone();
        panel = panel.child(
            ui.card()
                .id("agent-secret")
                .bg(t.active_bg)
                .child(ui.lines(
                    ui.tr(
                        "授权已创建，请立即复制独立凭据",
                        "Grant created. Copy the credential now.",
                    ),
                    true,
                ))
                .child(ui.lines(&st.endpoint, false))
                .child(
                    ui.row()
                        .child(ui.button(
                            "copy",
                            ui.tr("复制一次性显示的凭据", "Copy credential"),
                            true,
                            move |v, _| send(v, "copy", json!({"token":key})),
                        ))
                        .child(ui.button("clear", ui.tr("隐藏", "Hide"), false, |v, _| {
                            v.workbench.agents.credential = None
                        })),
                ),
        );
    }
    if st.form {
        return panel.child(ui.form());
    }
    if st.detail.is_object() {
        return panel.child(ui.review());
    }
    panel.child(ui.grants())
}
