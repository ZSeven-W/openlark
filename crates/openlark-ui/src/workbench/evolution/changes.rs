use super::*;
use domain::{Ledger, Rollout};

pub(super) fn signals(p: &Panel<'_>, l: &Ledger) -> Div {
    let state = &p.v.workbench.evolution;
    let mut row = p.row();
    let categories = ["feedback", "ci", "incident", "performance"];
    for (idx, label) in [
        p.tr("反馈", "Feedback"),
        "CI",
        p.tr("故障", "Incident"),
        p.tr("性能", "Performance"),
    ]
    .into_iter()
    .enumerate()
    {
        row = row.child(p.button(
            &format!("signal-{idx}"),
            label,
            idx == state.category,
            move |v, _| v.workbench.evolution.category = idx,
        ));
    }
    let mut body = p.stack().child(
        p.card()
            .child(p.title(p.tr("归集获准使用的线索", "Collect approved signals")))
            .child(p.description(p.tr(
                "先移除隐私、凭据和原始日志，只记录能复核的问题摘要。",
                "Remove private information, credentials and raw logs before recording a summary.",
            )))
            .child(row)
            .gap(16.)
            .child(p.field(
                "signal-text",
                p.tr("问题摘要", "Summary"),
                p.tr("哪些问题有共同现象？", "What are the common symptoms?"),
            ))
            .child(p.pair(
                p.field(
                    "signal-impact",
                    p.tr("影响范围", "Impact"),
                    p.tr("涉及哪些流程或人群？", "Affected groups or tasks"),
                ),
                p.field(
                    "signal-repro",
                    p.tr("如何复现", "Reproduction"),
                    p.tr("步骤和预期结果", "Steps and expected results"),
                ),
            ))
            .child(p.pair(
                p.field(
                    "signal-version",
                    p.tr("首次出现", "First seen"),
                    p.tr("版本或提交", "Version or commit"),
                ),
                p.field(
                    "signal-recipient",
                    p.tr("负责人", "Owner"),
                    p.tr("负责人或团队代号", "Owner or team alias"),
                ),
            ))
            .child(p.row().child(p.button(
                "signal-add",
                p.tr("记录并归组", "Record signal"),
                true,
                move |v, c| {
                    let w = &v.workbench;
                    let outcome = domain::report_signal(
                        &mut v.snapshot,
                        v.active_workspace_id,
                        domain::SignalInput {
                            category: categories[w.evolution.category],
                            text: w.value("signal-text"),
                            release: w.value("signal-version"),
                            recipient: w.value("signal-recipient"),
                            impact: w.value("signal-impact"),
                            reproduce: w.value("signal-repro"),
                        },
                    )
                    .map(|_| {
                        for k in ["signal-text", "signal-impact", "signal-repro"] {
                            v.workbench.set(k, "");
                        }
                        v.admin_extras
                            .locale
                            .text("线索已归组", "Signal recorded")
                            .into()
                    });
                    complete(v, c, outcome)
                },
            ))),
    );
    for (idx, (count, s)) in domain::groups(l).into_iter().take(40).enumerate() {
        let key = s.group.clone();
        let summary = s.summary.clone();
        let lookup = summary.clone();
        let mut details = p.stack();
        for obs in l
            .reports
            .iter()
            .rev()
            .filter(|r| r.group == s.group)
            .take(6)
        {
            if !obs.impact.is_empty() || !obs.reproduce.is_empty() {
                details = details.child(p.description(&format!(
                    "{} · {} · {}  /  {} · {}",
                    obs.release,
                    obs.recipient,
                    p.tr("影响", "Impact"),
                    obs.impact,
                    obs.reproduce
                )));
            }
        }
        body = body.child(
            p.card()
                .child(p.title(&s.summary))
                .child(details)
                .child(p.description(&format!(
                    "{} · {} × {count} · {} · {}",
                    p.tr("首次记录", "First seen"),
                    s.category,
                    s.release,
                    s.recipient
                )))
                .child(
                    p.row()
                        .child(p.button(
                            &format!("signal-graph-{idx}"),
                            p.tr("查看代码关联", "Explore graph"),
                            false,
                            move |v, c| {
                                v.workbench.set("cg-search", &lookup);
                                v.go_project("codegraph", c);
                            },
                        ))
                        .child(p.button(
                            &format!("signal-plan-{idx}"),
                            p.tr("提出改进", "Propose change"),
                            false,
                            move |v, _| {
                                v.workbench.evolution.signal = key.clone();
                                v.workbench.set("patch-reason", &summary);
                                v.workbench.evolution.tab = 3;
                                v.workbench.scroll = 0.;
                            },
                        )),
                ),
        )
    }
    body
}

fn propose(v: &mut View, c: &mut Context<View>) {
    let w = &v.workbench;
    let Some(target) = w.evidence.iter().find(|e| {
        !e.stale
            && e.snippet
                .to_lowercase()
                .contains(&w.value("patch-expand").to_lowercase())
            && notebooks::verify(&v.snapshot, v.active_workspace_id, &w.notebook, e)
    }) else {
        v.workbench.status = v
            .admin_extras
            .locale
            .text(
                "请先在笔记本中查找包含扩展词的有效证据。",
                "Select current evidence containing the expansion term first.",
            )
            .into();
        return;
    };
    let d = domain::Draft {
        notebook: &w.notebook,
        signal: &w.evolution.signal,
        trigger: w.value("patch-trigger"),
        expand: w.value("patch-expand"),
        motivation: w.value("patch-reason"),
        target,
    };
    let outcome = domain::draft(&mut v.snapshot, v.active_workspace_id, d).map(|_| {
        v.workbench.set("patch-trigger", "");
        v.workbench.set("patch-expand", "");
        v.workbench.set("patch-reason", "");
        v.workbench.evolution.signal.clear();
        v.admin_extras
            .locale
            .text(
                "已生成候选补丁，尚未启用。",
                "Candidate generated. Not active.",
            )
            .into()
    });
    complete(v, c, outcome)
}

fn measure(p: &Panel<'_>, label: &str, m: &domain::Measurement) -> Div {
    let hit = |b| {
        if b {
            p.tr("命中", "Hit")
        } else {
            p.tr("未命中", "Miss")
        }
    };
    p.description(&format!(
        "{label} · {} ({} B, {} μs) → {} ({} B, {} μs)",
        hit(m.baseline_hit),
        m.baseline_bytes,
        m.baseline_us,
        hit(m.candidate_hit),
        m.candidate_bytes,
        m.candidate_us
    ))
}

pub(super) fn experiments(p: &Panel<'_>, l: &Ledger) -> Div {
    let v = p.v;
    let mut body=p.stack().child(p.banner(p.tr("受控改进 · 项目检索词","Controlled update · Search aliases"),
 p.tr("在隔离副本测试同一问题，再用独立问题复验。批准后先覆盖 20% 的匹配查询。连续观察期间累计两次未命中，或来源失效时停用。仅影响当前知识库，不执行外部程序。","Evaluate an isolated snapshot and a distinct holdout. Start with 20% of matching queries. Two misses or a revoked source disable the rule. Only the current notebook changes.")));
    for notice in l.notices.iter().rev().take(3) {
        body = body.child(p.description(notice))
    }
    let entry = p
        .card()
        .gap(14.)
        .child(p.lead(
            crate::icons::search(17., p.t.kit.accent),
            p.tr("给检索增加同义词", "Expand a search term"),
        ))
        .child(p.pair(
            p.field(
                "patch-trigger",
                p.tr("提问用词", "Query term"),
                p.tr("用户通常怎么问？", "Term in the question"),
            ),
            p.field(
                "patch-expand",
                p.tr("原文用词", "Source term"),
                p.tr("当前证据中使用的词", "Term in your source"),
            ),
        ))
        .child(p.field(
            "patch-reason",
            p.tr("变更说明", "Description"),
            p.tr("改进原因和预期效果", "Why make this change?"),
        ))
        .child(
            p.row()
                .child(p.button(
                    "patch-create",
                    p.tr("生成候选补丁", "Create patch"),
                    true,
                    propose,
                ))
                .child(p.button(
                    "patch-sources",
                    p.tr("查找依据", "Select evidence"),
                    false,
                    |v, c| v.go_project("notebooks", c),
                )),
        );
    body = body.child(entry);
    for (idx, patch) in l
        .patches
        .iter()
        .rev()
        .filter(|x| x.notebook == v.workbench.notebook)
        .take(20)
        .enumerate()
    {
        let name = match patch.state {
            Rollout::Draft => p.tr("待验证", "Draft"),
            Rollout::Tested => p.tr("等待批准", "Awaiting approval"),
            Rollout::Canary => p.tr("灰度中", "Trial"),
            Rollout::Live => p.tr("已启用", "Active"),
            Rollout::Reverted => p.tr("已回滚", "Rolled back"),
        };
        let mut card = p
            .card()
            .child(
                p.row()
                    .child(p.badge(name))
                    .child(p.badge(&short(&patch.id, 9))),
            )
            .child(p.title(&format!("{}  →  {}", patch.trigger, patch.expand)))
            .child(p.description(&patch.motivation))
            .child(p.description(&patch.diff()));
        if let Some(m) = &patch.training {
            card = card.child(measure(p, p.tr("开发集", "Training"), m))
        }
        if let Some(m) = &patch.holdout {
            card = card.child(measure(p, p.tr("留出集", "Holdout"), m))
        }
        if patch.state == Rollout::Draft {
            let hold = patch.training.as_ref().is_some_and(|m| m.candidate_hit);
            let k = format!("patch-question-{idx}");
            let id = patch.id.clone();
            card = card
                .child(p.input(
                    &k,
                    if hold {
                        p.tr("另一道包含触发词的留出题", "Independent holdout question")
                    } else {
                        p.tr("包含触发词的原始问题", "Original question with trigger")
                    },
                ))
                .child(p.row().child(p.button(
                    &format!("patch-evaluate-{idx}"),
                    if hold {
                        p.tr("独立复测", "Test holdout")
                    } else {
                        p.tr("隔离对照测试", "Isolated test")
                    },
                    true,
                    move |v, c| {
                        let result = domain::evaluate(
                            &mut v.snapshot,
                            v.active_workspace_id,
                            &id,
                            v.workbench.value(&k),
                            hold,
                        )
                        .map(|m| {
                            v.workbench.set(&k, "");
                            if m.candidate_hit {
                                v.admin_extras.locale.text("已找到目标证据", "Target found")
                            } else {
                                v.admin_extras
                                    .locale
                                    .text("目标未命中，保持停用", "Target missed. Inactive.")
                            }
                            .into()
                        });
                        complete(v, c, result)
                    },
                )));
        }
        if matches!(patch.state, Rollout::Canary | Rollout::Live) {
            card = card.child(p.description(&format!(
                "{}%  ·  {} {}  ·  {} {}",
                patch.percent,
                patch.attempts,
                p.tr("次观察", "observations"),
                patch.misses,
                p.tr("次未命中", "misses")
            )));
        }
        if matches!(patch.state, Rollout::Tested | Rollout::Canary) {
            let id = patch.id.clone();
            let percent = if patch.state == Rollout::Tested {
                20
            } else {
                100
            };
            card = card.child(p.row().child(p.button(
                &format!("patch-approve-{idx}"),
                if percent == 20 {
                    p.tr("批准 20% 灰度", "Approve 20% trial")
                } else {
                    p.tr("三次命中后全量启用", "Activate after 3 hits")
                },
                true,
                move |v, c| {
                    let outcome =
                        domain::approve(&mut v.snapshot, v.active_workspace_id, &id, percent)
                            .map(|_| format!("{percent}%"));
                    complete(v, c, outcome)
                },
            )))
        }
        if patch.state != Rollout::Reverted {
            let id = patch.id.clone();
            let k = format!("patch-back-{idx}");
            card = card
                .child(p.input(&k, p.tr("回滚原因", "Reason to roll back")))
                .child(p.row().child(p.button(
                    &format!("patch-rollback-{idx}"),
                    p.tr("回滚本次变更", "Roll back change"),
                    false,
                    move |v, c| {
                        let outcome = domain::rollback(
                            &mut v.snapshot,
                            v.active_workspace_id,
                            &id,
                            v.workbench.value(&k),
                        )
                        .map(|_| {
                            v.admin_extras
                                .locale
                                .text(
                                    "已回滚。关联经验暂停使用。",
                                    "Reverted. Linked experience retired.",
                                )
                                .into()
                        });
                        complete(v, c, outcome)
                    },
                )))
        } else {
            card = card.child(p.description(&patch.last_change))
        }
        body = body.child(card);
    }
    body
}
