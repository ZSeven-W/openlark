use super::*;
use domain::external as api;
use serde_json::Value;

fn proposal(v: &View) -> domain::Outcome<api::Proposal> {
    let w = &v.workbench;
    api::Proposal::new(
        w.value("experiment-task").trim(),
        w.value("experiment-commit").trim(),
        &w.evolution.hash,
    )
}
fn send(v: &mut View, op: &str, task: &str) {
    if v.workbench.busy {
        return;
    }
    let data = if op == "proposal" {
        match proposal(v).and_then(|p| serde_json::to_value(p).map_err(|e| e.to_string())) {
            Ok(data) => data,
            Err(err) => {
                v.workbench.status = err;
                return;
            }
        }
    } else {
        Value::Null
    };
    if v.workbench.request("experiment", op, data.clone()) {
        v.workbench.evolution.pending = Some((v.active_workspace_id, task.into(), data));
    }
}
pub(crate) fn finish(
    v: &mut View,
    op: &str,
    result: Result<Value, String>,
    cx: &mut Context<View>,
) {
    let Some((w, task, payload)) = v.workbench.evolution.pending.take() else {
        return;
    };
    if w != v.active_workspace_id {
        return;
    }
    let locale = v.admin_extras.locale;
    let outcome = result.and_then(|data| {
        if data.is_null() {
            return Ok(String::new());
        }
        match op {
            "patch" => {
                v.workbench.evolution.hash =
                    data["hash"].as_str().ok_or("Patch unavailable")?.into();
                Ok(locale
                    .text("已在本机计算补丁摘要", "Patch hashed locally")
                    .into())
            }
            "proposal" if data["saved"] == true => {
                let p = serde_json::from_value(payload).map_err(|_| "Invalid request")?;
                api::register(&mut v.snapshot, w, p)?;
                Ok(locale
                    .text(
                        "提案已导出，等待独立验证",
                        "Proposal exported for independent testing",
                    )
                    .into())
            }
            "receipt" => {
                api::import(
                    &mut v.snapshot,
                    w,
                    &task,
                    data["text"].as_str().ok_or("Missing receipt")?,
                )?;
                Ok(locale
                    .text(
                        "已导入回执，需人工复核",
                        "Receipt imported for manual review",
                    )
                    .into())
            }
            _ => Err("Unknown action".into()),
        }
    });
    complete(v, cx, outcome)
}
fn stats(p: &Panel<'_>, label: &str, m: &api::Metrics) -> Div {
    p.description(&format!(
        "{} · {} {}/{} · {} {}/{} · {} ms · {} {}",
        label,
        p.tr("开发集", "Tests"),
        m.passed,
        m.total,
        p.tr("留出集", "Holdout"),
        m.holdout_passed,
        m.holdout_total,
        m.elapsed_ms,
        m.cost_units,
        p.tr("成本单位", "cost units")
    ))
}

pub(super) fn render(p: &Panel<'_>, l: &domain::Ledger) -> Div {
    let mut body=p.stack().child(p.banner(p.tr("隔离验证代码补丁","Isolated patch verification"),p.tr("仅导出任务 ID、目标提交和本地补丁的摘要。由维护者使用 scripts/hub-experiment.py 在独立目录验证和演练回滚。回执不具备执行或生产发布权限。","Export the task ID, commit and patch digest. A maintainer runs scripts/hub-experiment.py in a disposable workspace. Receipts are not deployment credentials.")))
 .child(p.card()
 .child(p.input("experiment-task",p.tr("任务 ID","Task ID")))
 .child(p.input("experiment-commit",p.tr("目标 Git 提交的完整哈希","Full Git commit hash")))
 .child(p.description(&format!("SHA-256   {}",short(&p.v.workbench.evolution.hash,24))))
 .child(p.row().child(p.button("experiment-file",p.tr("选择补丁","Choose patch"),false,|v,_|send(v,"patch","")))
 .child(p.button("experiment-export",p.tr("导出提案","Export proposal"),true,|v,_|send(v,"proposal","")))));
    for (i, proposal) in l.proposals.iter().rev().take(24).enumerate() {
        let task = proposal.task.clone();
        let mut card = p.card().child(p.title(&task)).child(p.description(&format!(
            "Git {} · SHA-256 {}",
            short(&proposal.target, 12),
            short(&proposal.patch_sha256, 16)
        )));
        for r in l
            .receipts
            .iter()
            .rev()
            .filter(|x| x.task == proposal.task)
            .take(4)
        {
            card = card
                .child(
                    p.row()
                        .child(p.badge(&format!("{} · {}%", r.decision, r.percent)))
                        .child(p.badge(&r.reason)),
                )
                .child(stats(p, p.tr("基线", "Baseline"), &r.baseline))
                .child(stats(p, p.tr("候选", "Candidate"), &r.candidate_metrics));
        }
        if let Some(r) = l
            .receipts
            .iter()
            .rev()
            .find(|r| r.task == task)
            .filter(|r| matches!(r.decision.as_str(), "reverted" | "rejected"))
        {
            if let Some(lesson) = l
                .lessons
                .iter()
                .find(|entry| entry.receipt == task && entry.stage != domain::Stage::Retired)
            {
                let claim = r.approval.clone();
                let name = task.clone();
                card = card
                    .child(p.description(&format!(
                        "{} · {}",
                        p.tr("受影响的经验", "Affected experience"),
                        short(&lesson.goal, 80)
                    )))
                    .child(p.row().child(p.button(
                        &format!("confirm-failure-{i}"),
                        p.tr(
                            "确认失败并停用关联经验",
                            "Confirm failure and retire lesson",
                        ),
                        false,
                        move |v, c| {
                            let outcome = api::confirm_failure(
                                &mut v.snapshot,
                                v.active_workspace_id,
                                &name,
                                &claim,
                            )
                            .map(|_| {
                                v.admin_extras
                                    .locale
                                    .text("关联经验已停用", "Lesson retired")
                                    .to_string()
                            });
                            complete(v, c, outcome)
                        },
                    )));
            }
        }
        card = card.child(p.row().child(p.button(
            &format!("experiment-receipt-{i}"),
            p.tr("导入回执", "Import receipt"),
            false,
            move |v, _| send(v, "receipt", &task),
        )));
        body = body.child(card);
    }
    body
}
