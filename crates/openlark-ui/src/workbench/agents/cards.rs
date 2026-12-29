//! Compact grant rows keep identity, scope and revocation adjacent.
use super::*;
use crate::icons;

impl Ui<'_> {
    pub(super) fn link(
        &self,
        id: &str,
        label: &str,
        primary: bool,
        f: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::link(
            &format!("agent-{id}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            f,
        )
    }
    pub(super) fn choice(
        &self,
        id: &str,
        label: &str,
        selected: bool,
        f: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        self.link(id, label, selected, f)
            .px(10.)
            .when(selected, |d| d.bg(self.t.active_bg))
    }
    pub(super) fn rule(&self) -> Div {
        div().w_full().h(1.).flex_shrink_0().bg(self.t.kit.border)
    }
    pub(super) fn glyph(&self, icon: icons::SvgIcon) -> Div {
        h_flex()
            .w(36.)
            .h(36.)
            .rounded(10.)
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .bg(self.t.active_bg)
            .child(icon)
    }
    pub(super) fn grants(&self) -> Div {
        let st = &self.v.workbench.agents;
        let mut out = self.stack().gap(16.);
        let mut bar = self.row().gap(10.);
        if self.w > 470. {
            bar = bar
                .child(icons::shield(17., self.t.kit.accent))
                .child(controls::caption(
                    self.tr("应用授权", "Client grants"),
                    15.,
                    650,
                    self.t.kit.text_primary,
                ));
            if st.loaded {
                bar = bar.child(self.chip(&st.requests.len().to_string(), false));
            }
            bar = bar.child(div().flex_1());
        }
        bar = bar
            .child(self.link(
                "list",
                self.tr("刷新授权", "Refresh grants"),
                false,
                |v, _| send(v, "list", json!({})),
            ))
            .child(
                self.button("new", self.tr("新增授权", "New grant"), true, |v, _| {
                    v.workbench.agents.credential = None;
                    v.workbench.agents.form = true;
                    v.workbench.scroll = 0.;
                }),
            );
        out = out.child(bar);
        if st.requests.is_empty() {
            let headline = if st.loaded {
                self.tr("暂无已授权的应用", "No grants yet")
            } else {
                self.tr(
                    "管理应用的知识访问权限",
                    "Choose what your agents can access",
                )
            };
            let hint = if st.loaded {
                self.tr(
                    "选择项目或笔记本。使用「推荐后确认」时，每次发送前都能核对来源和接收方。",
                    "Choose a notebook and use Review first to verify each recipient and excerpt.",
                )
            } else {
                self.tr(
                    "刷新以查看已有授权，或为兼容 MCP、HTTP 的客户端创建独立授权。",
                    "Refresh to see existing grants or add a compatible MCP or HTTP client.",
                )
            };
            let mut welcome = self
                .card()
                .p(22.)
                .gap(15.)
                .child(self.glyph(icons::network(21., self.t.kit.accent)))
                .child(self.lines(headline, true))
                .child(self.lines(hint, false))
                .child(self.rule());
            for (icon, label) in [
                (
                    icons::wiki(16., self.t.kit.text_secondary),
                    self.tr("按项目或笔记本限定范围", "Scope by workspace or notebook"),
                ),
                (
                    icons::eye(16., self.t.kit.text_secondary),
                    self.tr("发送前逐条核对证据", "Review evidence before release"),
                ),
                (
                    icons::clock(16., self.t.kit.text_secondary),
                    self.tr("查看调用回执，随时撤销", "Check receipts and revoke access"),
                ),
            ] {
                welcome = welcome.child(
                    self.row()
                        .child(icon)
                        .child(div().flex_1().min_w(0.).child(self.lines(label, false))),
                );
            }
            return out.child(welcome);
        }
        for (i, grant) in st.requests.iter().enumerate() {
            out = out.child(self.grant(i, grant));
        }
        out
    }
    fn grant(&self, i: usize, grant: &Value) -> Div {
        let id = grant["id"].as_str().unwrap_or_default().to_owned();
        let revoke = id.clone();
        let expiry = grant["expires"].as_i64().unwrap_or_default();
        let active = grant["active"] == true && expiry > now();
        let name = grant["name"].as_str().unwrap_or_default();
        let mode = self.label_mode(grant["mode"].as_str().unwrap_or_default());
        let notebook = self.notebook(grant["notebook"].as_str().unwrap_or_default());
        let target = grant["model"].as_str().unwrap_or_default();
        let status = if active {
            format!(
                "{} {} {}",
                self.tr("剩余", "Valid for"),
                ((expiry - now()).max(0) + 86399) / 86400,
                self.tr("天", "days")
            )
        } else {
            self.tr("已失效", "Inactive").to_owned()
        };
        let mut heading = self
            .row()
            .gap(12.)
            .child(self.glyph(icons::network(18., self.t.kit.accent)))
            .child(
                div()
                    .flex_1()
                    .min_w(0.)
                    .child(crate::text_wrap::wrapped_text(
                        name,
                        ((self.w - 225.) / 8.5).max(12.) as usize,
                        16.,
                        self.t.kit.text_primary,
                        650,
                    )),
            );
        if self.w >= 390. {
            heading = heading.child(self.chip(&status, active));
        }
        let card = self
            .card()
            .child(heading)
            .child(self.lines(&format!("{notebook}  ·  {target}"), false));
        let mut meta = self.row().gap(10.).child(self.chip(mode, false));
        if self.w < 390. {
            meta = meta.child(self.chip(&status, active));
        }
        let pending = grant["pending"].as_u64().unwrap_or_default();
        meta = meta
            .child(self.chip(
                &format!("{pending} {}", self.tr("项请求", "requests")),
                pending > 0,
            ))
            .child(self.chip(
                &format!(
                    "{} {}",
                    grant["receipts"].as_u64().unwrap_or_default(),
                    self.tr("份回执", "receipts")
                ),
                false,
            ));
        if grant["proposals"].as_u64().unwrap_or_default() > 0 {
            meta = meta.child(self.chip(self.tr("候选经验", "Proposals"), true));
        }
        if active {
            let actions = h_flex()
                .gap(10.)
                .items_center()
                .flex_wrap()
                .child(self.link(
                    &format!("revoke-{i}"),
                    self.tr("撤销授权", "Revoke"),
                    false,
                    move |v, _| send(v, "revoke", json!({"id":revoke})),
                ))
                .child(self.link(
                    &format!("inspect-{i}"),
                    self.tr("审批与回执", "Review & receipts"),
                    true,
                    move |v, _| send(v, "inspect", json!({"id":id})),
                ));
            if self.w > 720. {
                meta = meta.child(div().flex_1()).child(actions);
            } else {
                return card.child(meta).child(self.rule()).child(actions);
            }
        }
        card.child(self.rule()).child(meta)
    }
}
