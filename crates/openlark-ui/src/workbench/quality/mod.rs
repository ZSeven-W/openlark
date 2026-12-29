use super::hub_ui::*;
use crate::theme::OpenLarkTheme;
use jian_ui::prelude::*;
use openlark_core::hub::{
    evolution, notebooks,
    quality::{self as q, Rating},
};
#[derive(Default)]
pub struct State {
    pub tab: usize,
}
fn ratio(ok: usize, total: usize) -> String {
    if total == 0 {
        "—".into()
    } else {
        format!("{:.0}%  ·  {ok}/{total}", 100. * ok as f64 / total as f64)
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
    let p = Panel { v, t, e, w, win };
    let ws = v.active_workspace_id;
    let mut tabs = p.row();
    for (idx, label) in [
        p.tr("来源反馈", "Source review"),
        p.tr("召回记录", "Recall history"),
        p.tr("对照评测", "Benchmark"),
    ]
    .into_iter()
    .enumerate()
    {
        tabs = tabs.child(p.tab(
            &format!("quality-tab-{idx}"),
            label,
            v.workbench.quality.tab == idx,
            move |v, _| {
                v.workbench.quality.tab = idx;
                v.workbench.scroll = 0.;
                v.workbench.status.clear()
            },
        ))
    }
    let state = q::history(&v.snapshot, ws);
    let content = match v.workbench.quality.tab {
        0 => review(&p, &state),
        1 => history(&p, &state),
        _ => benchmark(&p, &state),
    };
    p.stack()
        .child(
            v_flex()
                .w_full()
                .child(tabs)
                .child(div().w_full().h(1.).bg(t.kit.border)),
        )
        .child(content)
}

fn review(p: &Panel<'_>, state: &q::History) -> Div {
    let v = p.v;
    let ws = v.active_workspace_id;
    let mut body = p.stack();
    let mut live = vec![];
    let ledger = evolution::read(&v.snapshot, ws);
    for (idx, e) in v.workbench.evidence.iter().take(10).enumerate() {
        if !notebooks::verify(&v.snapshot, ws, &v.workbench.notebook, e) {
            continue;
        }
        live.push(e.clone());
        let related = q::impact(&v.snapshot, ws, e);
        let dependencies = affected(p, idx, e, &ledger, &related);
        let mut actions = p.row();
        for (i, (name, rating)) in [
            (p.tr("有帮助", "Helpful"), Rating::Useful),
            (p.tr("已过期", "Outdated"), Rating::Outdated),
            (p.tr("引用有误", "Wrong citation"), Rating::Wrong),
            (p.tr("停用此版本", "Withdraw revision"), Rating::Withdrawn),
        ]
        .into_iter()
        .enumerate()
        {
            let key = q::revision(e);
            actions = actions.child(p.button(
                &format!("quality-rate-{idx}-{i}"),
                name,
                false,
                move |v, c| {
                    let Some(row) = v
                        .workbench
                        .evidence
                        .iter()
                        .find(|e| {
                            q::revision(e) == key
                                && notebooks::verify(
                                    &v.snapshot,
                                    v.active_workspace_id,
                                    &v.workbench.notebook,
                                    e,
                                )
                        })
                        .cloned()
                    else {
                        return;
                    };
                    let result = rate(v, &[row], rating);
                    complete(v, c, result)
                },
            ));
        }
        body = body.child(
            p.card()
                .child(p.lead(
                    crate::icons::quote(17., p.t.kit.accent),
                    &format!("{}  ·  {}", short(&e.title, 32), location(&e.locator)),
                ))
                .child(p.description(&short(&e.snippet, 180)))
                .child(p.description(&format!(
                    "{} {}  ·  {} {}",
                    p.tr("关联成果", "Affected outputs"),
                    related.len(),
                    p.tr("版本", "Revision"),
                    short(&e.revision, 12)
                )))
                .child(dependencies)
                .child(actions),
        )
    }
    if !live.is_empty() && live.len() == v.workbench.evidence.len() {
        let mut controls = p.row();
        for (supported, label) in [
            (true, p.tr("原文支持结论", "Supported by evidence")),
            (false, p.tr("依据不足", "Insufficient evidence")),
        ] {
            controls = controls.child(p.button(
                &format!("support-{supported}"),
                label,
                false,
                move |v, c| {
                    let wb = &v.workbench;
                    let result = q::check_support(
                        &mut v.snapshot,
                        v.active_workspace_id,
                        &wb.notebook,
                        wb.value("hub-query"),
                        &wb.evidence,
                        supported,
                    )
                    .map(|_| {
                        v.admin_extras
                            .locale
                            .text("已记录结论复核结果", "Conclusion reviewed")
                            .to_string()
                    });
                    complete(v, c, result)
                },
            ));
        }
        body = body.child(
            p.card()
                .child(p.title(p.tr("复核本次回答", "Review this answer")))
                .child(controls),
        );
    }
    if live.is_empty() {
        body = body.child(
            p.card()
                .child(p.lead(
                    crate::icons::quote(17., p.t.kit.accent),
                    p.tr("还没有待核对的引用", "No citations to review yet"),
                ))
                .child(p.description(p.tr(
                    "在项目笔记本中提问，再检查来源、过期记录和受影响的成果。",
                    "Ask in a notebook first to review citations and affected outputs.",
                )))
                .child(p.row().child(p.button(
                    "quality-notebook",
                    p.tr("前往笔记本", "Open notebook"),
                    true,
                    |v, c| v.go_project("notebooks", c),
                ))),
        )
    } else if live.len() > 1 {
        body = body.child(p.row().child(p.button(
            "quality-bulk",
            p.tr("停用以上版本", "Withdraw listed revisions"),
            false,
            move |v, c| {
                if live.iter().any(|e| {
                    !notebooks::verify(&v.snapshot, v.active_workspace_id, &v.workbench.notebook, e)
                }) {
                    return;
                }
                let result = rate(v, &live, Rating::Withdrawn);
                complete(v, c, result)
            },
        )))
    }
    for (id, r) in state.ratings.iter().filter(|(_, v)| !v.reviewed).take(20) {
        let mut list = p.row();
        for (withdraw, label) in [
            (false, p.tr("确认保留", "Keep")),
            (true, p.tr("确认停用", "Withdraw")),
        ] {
            let id = id.clone();
            list = list.child(p.button(
                &format!("review-{withdraw}-{id}"),
                label,
                false,
                move |v, c| {
                    let result = q::resolve(&mut v.snapshot, v.active_workspace_id, &id, withdraw)
                        .map(|_| {
                            v.admin_extras
                                .locale
                                .text("复核完成", "Reviewed")
                                .to_string()
                        });
                    if withdraw {
                        v.workbench.evidence.clear()
                    }
                    complete(v, c, result)
                },
            ));
        }
        let title = v
            .snapshot
            .docs
            .iter()
            .find(|d| d.workspace_id == ws && d.id == r.doc_id && !d.trashed)
            .map(|d| d.title.as_str())
            .unwrap_or("—");
        body = body.child(
            p.card()
                .child(p.title(&format!(
                    "{} · {title} · {}",
                    p.tr("待复核", "Review"),
                    if r.status == Rating::Wrong {
                        p.tr("引用有误", "Wrong citation")
                    } else {
                        p.tr("已过期", "Outdated")
                    }
                )))
                .child(list),
        )
    }
    body
}

fn affected(
    p: &Panel<'_>,
    idx: usize,
    e: &openlark_core::hub::Evidence,
    ledger: &evolution::Ledger,
    related: &[u64],
) -> Div {
    let v = p.v;
    let ws = v.active_workspace_id;
    let key = q::revision(e);
    let mut cards = p.stack();
    for &id in related.iter().take(12) {
        if let Some(d) = v
            .snapshot
            .docs
            .iter()
            .find(|d| d.workspace_id == ws && d.id == id && !d.trashed)
        {
            let label = format!(
                "{}  ·  {}",
                p.tr("查看成果", "View output"),
                short(&d.title, 38)
            );
            cards = cards.child(p.row().child(p.button(
                &format!("impact-{idx}-{id}"),
                &label,
                false,
                move |v, c| {
                    if v.active_workspace_id == ws
                        && v.snapshot
                            .docs
                            .iter()
                            .any(|d| d.workspace_id == ws && d.id == id && !d.trashed)
                    {
                        v.open_doc(id, c);
                    }
                },
            )));
        }
    }
    for lesson in ledger
        .lessons
        .iter()
        .filter(|l| l.notebook == v.workbench.notebook && l.refs.contains(&key))
        .take(8)
    {
        cards = cards.child(p.description(&format!(
            "{} · {} · {:?}",
            p.tr("引用经验", "Experience"),
            short(&lesson.goal, 48),
            lesson.stage
        )));
    }
    for patch in ledger
        .patches
        .iter()
        .filter(|a| a.notebook == v.workbench.notebook && a.target == key)
        .take(8)
    {
        cards = cards.child(p.description(&format!(
            "{} · {} → {} · {:?}  {}",
            p.tr("关联规则", "Rule"),
            patch.trigger,
            patch.expand,
            patch.state,
            short(&patch.last_change, 48)
        )));
    }
    cards
}

fn rate(
    v: &mut View,
    items: &[openlark_core::hub::Evidence],
    rating: Rating,
) -> Result<String, String> {
    let ws = v.active_workspace_id;
    let total = q::feedback(&mut v.snapshot, ws, items, rating)?;
    if rating == Rating::Withdrawn {
        let keys = items
            .iter()
            .map(q::revision)
            .collect::<std::collections::BTreeSet<_>>();

        v.workbench
            .evidence
            .retain(|e| !keys.contains(&q::revision(e)));
    }
    Ok(format!(
        "{} · {total} {}",
        v.admin_extras.locale.text("反馈已记录", "Feedback saved"),
        v.admin_extras.locale.text("次关联查询", "related queries")
    ))
}

fn history(p: &Panel<'_>, state: &q::History) -> Div {
    let mut stack = p.stack().child(
        p.metrics(&[
            (p.tr("查询", "Queries"), state.events.len().to_string()),
            (
                p.tr("有依据", "With sources"),
                state
                    .events
                    .iter()
                    .filter(|e| !e.refs.is_empty())
                    .count()
                    .to_string(),
            ),
            (
                p.tr("已采纳", "Accepted"),
                state
                    .events
                    .iter()
                    .filter(|e| e.accepted)
                    .count()
                    .to_string(),
            ),
            (
                p.tr("待复核", "Open reviews"),
                state
                    .ratings
                    .values()
                    .filter(|r| !r.reviewed)
                    .count()
                    .to_string(),
            ),
        ]),
    );
    stack = stack.child(p.description(p.tr(
        "仅记录查询摘要指纹与来源版本，最多保留最近 128 次。点击来源反馈可检查当前引用。",
        "Only fingerprints and source revisions are kept, for the last 128 queries.",
    )));
    let ws = p.v.active_workspace_id;
    let ledger = evolution::read(&p.v.snapshot, ws);
    let book = &p.v.workbench.notebook;
    let current = notebooks::current_refs(&p.v.snapshot, ws, book);
    let reviewed = state
        .events
        .iter()
        .filter(|e| &e.notebook == book)
        .filter_map(|e| e.supported)
        .collect::<Vec<_>>();
    if !reviewed.is_empty() {
        stack = stack.child(p.title(&format!(
            "{} · {}",
            p.tr("人工核对后有依据的回答", "Human-reviewed support rate"),
            ratio(reviewed.iter().filter(|v| **v).count(), reviewed.len())
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    let stale = state
        .events
        .iter()
        .filter(|v| &v.notebook == book)
        .flat_map(|v| &v.refs)
        .filter(|k| {
            !current.contains(*k)
                || ledger.patches.iter().any(|a| {
                    a.state == evolution::Rollout::Reverted
                        && &a.notebook == book
                        && &a.target == *k
                })
        })
        .filter(|k| seen.insert(*k))
        .take(10);
    for (i, key) in stale.enumerate() {
        let e = openlark_core::hub::Evidence {
            id: key.0.clone(),
            revision: key.1.clone(),
            ..Default::default()
        };
        let docs = q::impact(&p.v.snapshot, ws, &e);
        let note = if current.contains(key) {
            p.tr(
                "规则已回滚，请核对关联结论",
                "Rule reverted, review outputs",
            )
        } else {
            p.tr(
                "版本或范围已变更，请核对关联结论",
                "Revision or scope changed, review outputs",
            )
        };
        stack = stack.child(
            p.card()
                .child(p.title(&format!("{} · {}", note, short(&e.revision, 10))))
                .child(affected(p, i, &e, &ledger, &docs)),
        );
    }
    for event in state.events.iter().take(24) {
        let when = chrono::DateTime::from_timestamp(event.at, 0)
            .map(|v| v.format("%m-%d %H:%M UTC").to_string())
            .unwrap_or_default();
        stack = stack.child(
            p.card()
                .child(p.title(&format!(
                    "{when}   ·   {} ms   ·   {} B",
                    event.latency_ms, event.bytes
                )))
                .child(p.description(&format!(
                    "{} · {} {} · {}",
                    short(&event.question_hash, 10),
                    event.refs.len(),
                    p.tr("条来源", "sources"),
                    if event.accepted {
                        p.tr("已采纳", "Accepted")
                    } else {
                        "—"
                    }
                ))),
        )
    }
    stack
}

fn benchmark(p: &Panel<'_>, state: &q::History) -> Div {
    let header = p
        .row()
        .child(
            p.lead(
                crate::icons::todo_box(true, 17., p.t.kit.accent, p.t.kit.border),
                p.tr("离线对照评测", "Offline evaluation"),
            )
            .w(if p.w < 520. { p.w - 50. } else { 250. }),
        )
        .child(div().flex_1())
        .child(p.button(
            "quality-run",
            if state.report.is_some() {
                p.tr("重新评测", "Run again")
            } else {
                p.tr("运行 100 题", "Run 100 cases")
            },
            true,
            |v, c| {
                let report = q::benchmark::run();
                let result = q::report(&mut v.snapshot, v.active_workspace_id, report).map(|_| {
                    v.admin_extras
                        .locale
                        .text("评测已完成", "Benchmark complete")
                        .to_string()
                });
                complete(v, c, result)
            },
        ));
    let mut result=p.stack().child(p.card().child(header)
        .child(p.description(p.tr("合成题覆盖代码符号、来源矛盾、版本变化、无答案及跨空间隔离，每类 20 题。仅衡量检索和定位。","20 synthetic cases each for code, conflicting sources, revisions, abstention and isolation. Measures retrieval and citation lookup."))));
    let Some(report) = &state.report else {
        return result;
    };
    result = result
        .child(p.metrics(&[
            (
                p.tr("前五命中", "Top 5"),
                ratio(report.hit, report.answerable),
            ),
            (
                p.tr("正确拒答", "Abstention"),
                ratio(
                    report.correct_abstentions,
                    report.cases.saturating_sub(report.answerable),
                ),
            ),
            (
                p.tr("引用定位", "Traceable"),
                ratio(report.verified, report.returned),
            ),
            (p.tr("越权结果", "Leaks"), report.leaks.to_string()),
        ]))
        .child(p.title(p.tr(
            "相同资料与 4 KiB 证据预算",
            "Same corpus and 4 KiB evidence budget",
        )));
    let max = report
        .arms
        .iter()
        .map(|a| a.bytes)
        .max()
        .unwrap_or_default()
        .max(1);
    for (i, a) in report.arms.iter().enumerate() {
        let mut bar = div().h(6.).rounded(3.).bg(if i == 2 {
            p.t.status_done_fg
        } else {
            p.t.kit.accent
        });
        bar.style().width = jian_ui::Length::Percent(a.bytes as f32 / max as f32);
        result = result.child(
            p.card()
                .child(p.title(&format!(
                    "{}   ·   {} / {}   ·   {} B",
                    [
                        p.tr("不召回", "No context"),
                        p.tr("手选全文", "Full text"),
                        p.tr("按需取证", "On demand")
                    ][i],
                    a.answers,
                    report.answerable,
                    a.bytes
                )))
                .child(
                    div()
                        .w_full()
                        .h(6.)
                        .rounded(3.)
                        .bg(p.t.border_subtle)
                        .child(bar),
                ),
        )
    }
    result = result.child(p.description(&format!(
        "{} {}/20 · P95 {:.2} ms · {} {}",
        p.tr("冲突识别", "Conflicts"),
        report.conflicts,
        report.p95_us as f64 / 1000.,
        report.failures.len(),
        p.tr("项待检查", "cases to review")
    )));
    for line in report.failures.iter().take(20) {
        result = result.child(p.description(line))
    }
    result
}
