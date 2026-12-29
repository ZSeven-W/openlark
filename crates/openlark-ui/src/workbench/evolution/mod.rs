//! Reviewed experience, feedback and bounded changes to project search.
use super::hub_ui::*;
use crate::theme::OpenLarkTheme;
use domain::{Kind, Lesson, Stage};
use jian_ui::prelude::*;
use openlark_core::hub::{evolution as domain, notebooks};
mod changes;
mod exchange;
pub(crate) use exchange::finish;

#[derive(Default)]
pub struct State {
    pub tab: usize,
    kind: Kind,
    signal: String,
    category: usize,
    detail: String,
    hash: String,
    pending: Option<(u64, String, serde_json::Value)>,
}

fn record(v: &mut View, c: &mut Context<View>) {
    let w = &v.workbench;
    let field = |k: &str| w.value(k).trim().to_owned();
    let lesson = Lesson {
        goal: field("experience-goal"),
        result: field("experience-result"),
        receipt: field("experience-receipt"),
        baseline: field("experience-base"),
        revision: field("experience-version"),
        environment: field("experience-env"),
        attempts: field("experience-attempts"),
        diff: field("experience-diff"),
        check: field("experience-check"),
        rollback: field("experience-rollback"),
        kind: w.evolution.kind,
        notebook: w.notebook.clone(),
        ..Default::default()
    };
    let outcome =
        domain::propose(&mut v.snapshot, v.active_workspace_id, lesson, &w.evidence).map(|id| {
            v.workbench.evolution.detail = id;
            v.workbench.evolution.tab = 1;
            for id in [
                "goal", "result", "receipt", "evidence", "base", "version", "env", "attempts",
                "diff", "check", "rollback", "note",
            ] {
                v.workbench.set(&format!("experience-{id}"), "")
            }
            v.workbench.scroll = 0.;
            v.admin_extras
                .locale
                .text(
                    "候选经验已保存，复核前不会用于召回。",
                    "Candidate saved. Review before recall.",
                )
                .to_string()
        });
    complete(v, c, outcome)
}
fn kind(p: &Panel<'_>, k: Kind) -> &'static str {
    match k {
        Kind::Success => p.tr("成功做法", "Success"),
        Kind::Regression => p.tr("失败反例", "Regression"),
        Kind::Environment => p.tr("环境故障", "Environment"),
        Kind::Timeout => p.tr("超时", "Timeout"),
        Kind::Cancelled => p.tr("已取消", "Cancelled"),
    }
}
fn stage(p: &Panel<'_>, s: Stage) -> &'static str {
    match s {
        Stage::Candidate => p.tr("待复核", "Candidate"),
        Stage::Reviewed => p.tr("待验证", "Reviewed"),
        Stage::Verified => p.tr("已验证", "Verified"),
        Stage::Enabled => p.tr("已启用", "Enabled"),
        Stage::Retired => p.tr("已撤回", "Withdrawn"),
    }
}
fn compose(p: &Panel<'_>) -> Div {
    let v = p.v;
    let receipt = v.workbench.value("experience-receipt");
    let mut card = p.card().gap(16.).child(p.lead(
        crate::icons::edit(17., p.t.kit.accent),
        p.tr("记录任务结果", "Task outcome"),
    ));
    if !receipt.is_empty() {
        card = card
            .child(p.description(&format!(
                "{} · {}",
                p.tr("回执", "Receipt"),
                short(receipt, 40)
            )))
            .child(p.description(&short(v.workbench.value("experience-evidence"), 160)))
    }
    let mut options = p.row();
    for k in [
        Kind::Success,
        Kind::Regression,
        Kind::Environment,
        Kind::Timeout,
        Kind::Cancelled,
    ] {
        options = options.child(p.button(
            &format!("exp-kind-{k:?}"),
            kind(p, k),
            k == v.workbench.evolution.kind,
            move |v, _| v.workbench.evolution.kind = k,
        ));
    }
    card = card.child(options);
    card = card.child(p.field(
        "experience-goal",
        p.tr("任务目标", "Goal"),
        p.tr("要解决什么问题？", "What problem are you solving?"),
    ));
    for [(left, lzh, len, lhzh, lhen), (right, rzh, ren, rhzh, rhen)] in [
        [
            (
                "result",
                "观察结果",
                "Outcome",
                "仅填写脱敏后的结果",
                "Describe a sanitized outcome",
            ),
            (
                "env",
                "环境",
                "Environment",
                "运行环境和引擎",
                "Runtime and engine",
            ),
        ],
        [
            (
                "base",
                "对照基线",
                "Baseline",
                "原始版本或提交",
                "Original revision",
            ),
            (
                "version",
                "适用版本",
                "Applies to",
                "目标版本或提交",
                "Target revision",
            ),
        ],
        [
            (
                "attempts",
                "尝试记录",
                "Attempts",
                "试过的方法、反例和失败原因",
                "Approaches and counterexamples",
            ),
            (
                "diff",
                "变更",
                "Change",
                "只写与结果相关的改动",
                "Relevant changes",
            ),
        ],
        [
            (
                "check",
                "复验方法",
                "Verification",
                "验证步骤和期望结果",
                "Steps and expected results",
            ),
            (
                "rollback",
                "失效条件",
                "Rollback",
                "什么情况下必须撤回？",
                "When should this be withdrawn?",
            ),
        ],
    ] {
        card = card.child(p.pair(
            p.field(
                &format!("experience-{left}"),
                p.tr(lzh, len),
                p.tr(lhzh, lhen),
            ),
            p.field(
                &format!("experience-{right}"),
                p.tr(rzh, ren),
                p.tr(rhzh, rhen),
            ),
        ));
    }
    card = card.child(div().w_full().h(1.).bg(p.t.border_subtle));
    let refs = v
        .workbench
        .evidence
        .iter()
        .filter(|e| {
            !e.stale
                && notebooks::verify(&v.snapshot, v.active_workspace_id, &v.workbench.notebook, e)
        })
        .count();
    let access = p
        .row()
        .child(p.button(
            "exp-submit",
            p.tr("保存为候选", "Save candidate"),
            true,
            record,
        ))
        .child(p.button(
            "exp-source",
            p.tr("选择原始证据", "Select evidence"),
            false,
            |v, c| v.go_project("notebooks", c),
        ))
        .child(p.badge(&format!("{} {}", refs, p.tr("条有效引用", "valid sources"))));
    card.child(access).child(p.description(p.tr("仅绑定当前笔记本的有效引用。没有原始依据、版本和复验结果的候选无法启用。","Valid notebook citations only. Activation requires sources, a revision and a verified outcome.")))
}

fn review(p: &Panel<'_>, ledger: &domain::Ledger) -> Div {
    let v = p.v;
    let ws = v.active_workspace_id;
    let book = &v.workbench.notebook;
    let query = v.workbench.value("experience-filter").trim();
    let mut col = p.stack().child(p.input(
        "experience-filter",
        p.tr(
            "筛选已启用的项目经验，留空查看全部记录",
            "Search enabled experience or leave blank for all",
        ),
    ));
    let retrieved = domain::recall(&v.snapshot, ws, book, query);
    let current = notebooks::current_refs(&v.snapshot, ws, book);
    let items = ledger
        .lessons
        .iter()
        .rev()
        .filter(|a| {
            a.notebook == *book && (query.is_empty() || retrieved.iter().any(|l| l.id == a.id))
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        return col.child(p.banner(
            p.tr("暂时没有匹配记录", "No matching records"),
            p.tr(
                "先在项目笔记本中选取证据，再从任务回执创建候选经验。",
                "Select notebook evidence and create a candidate from the task receipt.",
            ),
        ));
    }
    if items
        .iter()
        .any(|l| matches!(l.stage, Stage::Enabled | Stage::Verified))
    {
        col = col.child(
            p.card()
                .child(p.title(p.tr("依赖变更或复测失败", "Dependency change or failed check")))
                .child(p.input(
                    "invalidate-version",
                    p.tr("原适用版本（完全匹配）", "Previous revision (exact match)"),
                ))
                .child(p.input(
                    "invalidate-why",
                    p.tr("变更原因与待复核项", "What changed and why?"),
                ))
                .child(p.row().child(p.button(
                    "invalidate-revision",
                    p.tr(
                        "暂停此版本的经验并要求复验",
                        "Pause matching lessons for recheck",
                    ),
                    false,
                    move |v, c| {
                        let wb = &v.workbench;
                        let outcome = domain::invalidate_revision(
                            &mut v.snapshot,
                            v.active_workspace_id,
                            &wb.notebook,
                            wb.value("invalidate-version"),
                            wb.value("invalidate-why"),
                        )
                        .map(|n| {
                            v.workbench.set("invalidate-version", "");
                            v.workbench.set("invalidate-why", "");
                            format!(
                                "{} · {n}",
                                v.admin_extras
                                    .locale
                                    .text("已暂停，等待复验", "Paused for verification")
                            )
                        });
                        complete(v, c, outcome)
                    },
                ))),
        );
    }
    for (i, row) in items.into_iter().take(24).enumerate() {
        let id = row.id.clone();
        let toggle = id.clone();
        let detail = v.workbench.evolution.detail == id;
        let mut body = p
            .card()
            .child(
                p.row()
                    .child(p.badge(stage(p, row.stage)))
                    .child(p.badge(kind(p, row.kind)))
                    .child(p.button(
                        &format!("exp-detail-{i}"),
                        p.tr("详情", "Details"),
                        false,
                        move |v, _| {
                            v.workbench.evolution.detail = if detail {
                                String::new()
                            } else {
                                toggle.clone()
                            };
                        },
                    )),
            )
            .child(p.title(&row.goal))
            .child(p.description(&row.result));
        let valid = !row.refs.is_empty() && row.refs.iter().all(|r| current.contains(r));
        if !valid && row.stage != Stage::Retired {
            body = body
                .child(p.badge(p.tr("证据缺失或已变化 · 暂停召回", "Missing or changed sources")))
        }
        if domain::conflicting(ledger, row) {
            body = body.child(p.badge(p.tr("结论冲突", "Conflicting record")))
        }
        if detail {
            for (label, value) in [
                (p.tr("适用版本", "Revision"), &row.revision),
                (p.tr("运行环境", "Environment"), &row.environment),
                (p.tr("尝试", "Attempts"), &row.attempts),
                (p.tr("变更", "Change"), &row.diff),
                (p.tr("复验", "Verify"), &row.check),
                (p.tr("回滚", "Rollback"), &row.rollback),
            ] {
                if !value.is_empty() {
                    body = body.child(p.description(&format!("{label} · {value}")))
                }
            }
            for h in &row.history {
                body = body.child(p.description(h))
            }
            if row.stage != Stage::Retired {
                body = body.child(p.input(
                    "experience-note",
                    p.tr(
                        "填写人工核验结论或撤回原因",
                        "Verification result or reason to withdraw",
                    ),
                ));
                let mut actions = p.row();
                let next = match row.stage {
                    Stage::Candidate => Some((Stage::Reviewed, p.tr("复核通过", "Review"))),
                    Stage::Reviewed => {
                        Some((Stage::Verified, p.tr("确认已复验", "Confirm test result")))
                    }
                    Stage::Verified => {
                        Some((Stage::Enabled, p.tr("批准启用", "Approve activation")))
                    }
                    _ => None,
                };
                for (next, label) in next
                    .into_iter()
                    .chain([(Stage::Retired, p.tr("撤回", "Withdraw"))])
                {
                    let k = id.clone();
                    actions = actions.child(p.button(
                        &format!("experience-{next:?}-{i}"),
                        label,
                        next != Stage::Retired,
                        move |v, c| {
                            let outcome = domain::advance(
                                &mut v.snapshot,
                                v.active_workspace_id,
                                &k,
                                next,
                                v.workbench.value("experience-note"),
                            )
                            .map(|_| {
                                v.workbench.set("experience-note", "");
                                v.admin_extras
                                    .locale
                                    .text("审核状态已更新", "Review state updated")
                                    .into()
                            });
                            complete(v, c, outcome)
                        },
                    ));
                }
                body = body.child(actions)
            }
        }
        col = col.child(body);
    }
    col
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Context<View>,
) -> Div {
    let p = Panel { v, t, e, w, win };
    let ledger = domain::read(&v.snapshot, v.active_workspace_id);
    let mut nav = p.row();
    let labels = [
        p.tr("任务回执", "Outcome"),
        p.tr("经验库", "Experience"),
        p.tr("问题归组", "Signals"),
        p.tr("改进与灰度", "Experiments"),
        p.tr("代码补丁", "Code patches"),
    ];
    for (index, label) in labels.into_iter().enumerate() {
        nav = nav.child(p.tab(
            &format!("evo-tab-{index}"),
            label,
            v.workbench.evolution.tab == index,
            move |v, _| {
                v.workbench.evolution.tab = index;
                v.workbench.scroll = 0.;
                v.workbench.status.clear()
            },
        ));
    }
    let content = match v.workbench.evolution.tab {
        0 => compose(&p),
        1 => review(&p, &ledger),
        2 => changes::signals(&p, &ledger),
        3 => changes::experiments(&p, &ledger),
        _ => exchange::render(&p, &ledger),
    };
    p.stack()
        .child(
            v_flex()
                .w_full()
                .child(nav)
                .child(div().w_full().h(1.).bg(t.kit.border)),
        )
        .child(content)
}
