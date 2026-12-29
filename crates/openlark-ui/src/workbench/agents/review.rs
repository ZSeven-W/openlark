use super::{send, Ui};
use crate::{icons, text_wrap::wrapped_text};
use jian_ui::prelude::*;
use serde_json::{json, Value};

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

impl Ui<'_> {
    pub(super) fn review(&self) -> Div {
        let st = &self.v.workbench.agents;
        let item = &st.detail;
        let id = field(&item["grant"], "id").to_owned();
        let refresh = id.clone();
        let grant = &item["grant"];
        let heading = self
            .row()
            .child(self.link(
                "back",
                self.tr("返回授权", "Back to grants"),
                true,
                |v, _| send(v, "list", json!({})),
            ))
            .child(div().flex_1())
            .child(self.link(
                "refresh",
                self.tr("刷新请求", "Refresh requests"),
                false,
                move |v, _| send(v, "inspect", json!({"id":refresh})),
            ));
        let identity = self
            .row()
            .gap(12.)
            .child(self.glyph(icons::shield(19., self.t.kit.accent)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(0.)
                    .gap(4.)
                    .child(self.lines(field(grant, "name"), true))
                    .child(self.lines(
                        &format!(
                            "{}  ·  {}  ·  {}",
                            self.notebook(field(grant, "notebook")),
                            field(grant, "model"),
                            self.label_mode(field(grant, "mode"))
                        ),
                        false,
                    )),
            );
        let mut out = self
            .stack()
            .gap(14.)
            .id("agent-review")
            .child(heading)
            .child(identity);
        let manual = item["grant"]["mode"] == "manual";
        let requests = item["pending"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if requests.is_empty() {
            out = out.child(
                self.card().child(
                    self.row()
                        .child(icons::check(17., self.t.status_done_fg))
                        .child(div().flex_1().min_w(0.).child(self.lines(
                            self.tr("没有待审批的请求", "No requests awaiting review"),
                            false,
                        ))),
                ),
            );
        }
        for (i, p) in requests.iter().enumerate() {
            let preview = field(p, "id").to_owned();
            let ready = p["approved"] == true;
            let stale = p["stale"] == true;
            let mut card = self
                .card()
                .id(format!("agent-request-{i}"))
                .child(
                    self.row()
                        .gap(9.)
                        .child(icons::inbox(
                            18.,
                            if ready {
                                self.t.status_done_fg
                            } else {
                                self.t.status_rev_fg
                            },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.)
                                .child(self.lines(field(p, "task"), true)),
                        ),
                )
                .child(self.lines(
                    &format!(
                        "{} · {}  {}",
                        self.tr("接收方", "Recipient"),
                        field(p, "model"),
                        field(p, "branch")
                    ),
                    false,
                ));
            if let Some(paths) = p["files"].as_array().filter(|v| !v.is_empty()) {
                card = card.child(
                    self.lines(
                        &paths
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(" · "),
                        false,
                    ),
                );
            }
            if stale || ready {
                let message = if stale {
                    self.tr(
                        "来源已变化，请发起新请求",
                        "Sources changed. Request a new preview.",
                    )
                } else {
                    self.tr("已批准，等待领取", "Approved, awaiting retrieval")
                };
                card = card.child(self.row().child(self.chip(message, !stale)));
            } else {
                let evidence = p["evidence"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                let columns = if self.w >= 760. && evidence.len() > 1 {
                    2
                } else {
                    1
                };
                for (group, items) in evidence.chunks(columns).enumerate() {
                    let mut row = h_flex().w_full().flex_shrink_0().gap(12.);
                    for (slot, e) in items.iter().enumerate() {
                        let j = group * columns + slot;
                        let key = (preview.clone(), field(e, "id").to_owned());
                        let chosen = st.selected.contains(&key);
                        let body = field(e, "snippet");
                        let units =
                            (((self.w - 56.) / items.len() as f32 - 30.) / 8.).max(12.) as usize;
                        let mut tile = v_flex()
                            .flex_1()
                            .min_w(0.)
                            .gap(8.)
                            .p(13.)
                            .border_1()
                            .border_color(if chosen {
                                self.t.callout_border
                            } else {
                                self.t.kit.border
                            })
                            .bg(if chosen {
                                self.t.callout_bg
                            } else {
                                self.t.surface_card
                            })
                            .rounded(10.)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(8.)
                                    .child(self.chip(&format!("[{}]", j + 1), true))
                                    .child(div().min_w(0.).flex_1().child(wrapped_text(
                                        &format!(
                                            "{} · {}",
                                            field(e, "title"),
                                            super::super::hub_ui::location(field(e, "locator"))
                                        ),
                                        units.saturating_sub(8).max(10),
                                        13.,
                                        self.t.kit.text_primary,
                                        600,
                                    ))),
                            )
                            .child(wrapped_text(
                                body,
                                units,
                                13.5,
                                self.t.kit.text_primary,
                                470,
                            ))
                            .child(wrapped_text(
                                &format!(
                                    "{} · {} · {} {}",
                                    super::super::hub_ui::short(field(e, "revision"), 16),
                                    match field(e, "reason") {
                                        "text + title" =>
                                            self.tr("标题和正文匹配", "Title and text match"),
                                        "text" => self.tr("正文匹配", "Text match"),
                                        "title" => self.tr("标题匹配", "Title match"),
                                        other => other,
                                    },
                                    body.chars().count(),
                                    self.tr("字", "characters")
                                ),
                                units,
                                12.,
                                self.t.kit.text_secondary,
                                420,
                            ));
                        if manual {
                            let label = if chosen {
                                self.tr("已选择", "Selected")
                            } else {
                                self.tr("选择片段", "Select excerpt")
                            };
                            tile = tile.child(self.row().child(self.choice(
                                &format!("select-{i}-{j}"),
                                label,
                                chosen,
                                move |v, _| {
                                    let selected = &mut v.workbench.agents.selected;
                                    if !selected.remove(&key) {
                                        selected.insert(key.clone());
                                    }
                                },
                            )));
                        }
                        row = row.child(tile);
                    }
                    card = card.child(row);
                }
            }
            let mut actions = self.row().justify_end();
            let selected = st
                .selected
                .iter()
                .filter(|(p, _)| p == &preview)
                .map(|(_, key)| key.clone())
                .collect::<Vec<_>>();
            if !ready && !stale && (!manual || !selected.is_empty()) {
                let grant = id.clone();
                let req = preview.clone();
                let label = if manual {
                    self.tr("批准选中片段", "Approve selected")
                } else {
                    self.tr("批准本次发送", "Approve this request")
                };
                actions = actions.child(self.button(
                    &format!("approve-{i}"),
                    label,
                    true,
                    move |v, _| {
                        send(
                            v,
                            "approve",
                            json!({"id":grant,"preview":req,"selected":selected}),
                        )
                    },
                ));
            }
            let deny = id.clone();
            actions = actions.child(self.link(
                &format!("deny-{i}"),
                self.tr("取消请求", "Cancel request"),
                false,
                move |v, _| send(v, "deny", json!({"id":deny,"preview":preview})),
            ));
            out = out.child(card.child(self.rule()).child(actions))
        }
        let receipts = item["receipts"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        for (i, p) in item["proposals"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let receipt = field(p, "receipt").to_owned();
            let Some(r) = receipts.iter().find(|r| field(r, "id") == receipt) else {
                continue;
            };
            let goal = field(p, "goal").to_owned();
            let result = format!("{} · {}", field(p, "summary"), field(p, "result"));
            let source = receipt.clone();
            let refs = r["evidence"].clone();
            let notebook = field(r, "notebook").to_owned();
            let grant = id.clone();
            out = out.child(
                self.card()
                    .child(self.lines(
                        self.tr("候选经验 · 待人工复核", "Proposed lesson · Review required"),
                        true,
                    ))
                    .child(self.lines(&goal, true))
                    .child(self.lines(&result, false))
                    .child(self.lines(&source, false))
                    .child(
                        self.row()
                            .child(self.button(
                                &format!("propose-{i}"),
                                self.tr("带入经验草稿", "Open lesson draft"),
                                true,
                                move |v, c| {
                                    v.workbench.set("experience-goal", goal.clone());
                                    v.workbench.set("experience-result", result.clone());
                                    v.workbench.set("experience-receipt", source.clone());
                                    v.workbench.set("experience-evidence", refs.to_string());
                                    v.workbench.notebook = notebook.clone();
                                    // Never silently attach unrelated results from the owner's last query.
                                    v.workbench.evidence = refs
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .filter_map(|reference| {
                                            openlark_core::hub::notebooks::latest(
                                                &v.snapshot,
                                                v.active_workspace_id,
                                                &notebook,
                                                field(reference, "id"),
                                            )
                                            .filter(|e| e.revision == field(reference, "revision"))
                                        })
                                        .collect();
                                    v.go_project("evolution", c);
                                },
                            ))
                            .child(self.button(
                                &format!("dismiss-{i}"),
                                self.tr("忽略建议", "Dismiss"),
                                false,
                                move |v, _| {
                                    send(v, "dismiss", json!({"id":grant,"receipt":receipt}))
                                },
                            )),
                    ),
            );
        }
        out = out.child(
            self.row()
                .child(icons::clock(16., self.t.kit.text_secondary))
                .child(super::controls::caption(
                    self.tr("调用回执", "Access receipts"),
                    14.,
                    620,
                    self.t.kit.text_primary,
                ))
                .child(self.chip(&receipts.len().to_string(), false)),
        );
        if receipts.is_empty() {
            return out.child(self.lines(
                self.tr("尚无已发送的证据", "No evidence released yet"),
                false,
            ));
        }
        for receipt in receipts {
            let mut entry = self
                .card()
                .child(self.lines(
                    &format!("{} · {} B", field(receipt, "model"), receipt["bytes"]),
                    true,
                ))
                .child(self.lines(field(receipt, "id"), false));
            for item in receipt["evidence"].as_array().into_iter().flatten() {
                entry = entry.child(self.lines(
                    &format!("{} · {}", field(item, "id"), field(item, "revision")),
                    false,
                ));
            }
            out = out.child(entry);
        }
        out
    }
}
