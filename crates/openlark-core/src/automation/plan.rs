use super::*;
use chrono::Datelike;

#[derive(Debug, Clone)]
pub struct Shift {
    pub task: Task,
    pub after: String,
    pub explanation: String,
}

#[derive(Clone, Debug)]
pub struct Schedule {
    pub scope: Scope,
    pub shifts: Vec<Shift>,
    pub warnings: Vec<String>,
    baseline: Vec<(String, String, BTreeSet<String>, bool)>,
}

fn baseline(all: &[Task]) -> Vec<(String, String, BTreeSet<String>, bool)> {
    all.iter()
        .map(|t| {
            (
                t.key.clone(),
                t.row.due_date.clone(),
                t.track.depends_on.clone(),
                t.row.done,
            )
        })
        .collect()
}

pub fn dependency(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    task: &str,
    prerequisite: &str,
) -> Result<bool> {
    let mut l = Ledger::read(s)?;
    let all = tasks(s, scope, &l);
    let keys = all.iter().map(|t| t.key.as_str()).collect::<BTreeSet<_>>();
    if !keys.contains(task) || !keys.contains(prerequisite) {
        return Err(ACCESS.into());
    }
    let meta = l.tracks.entry(task.to_string()).or_default();
    if meta.depends_on.remove(prerequisite) {
        l.save(s)?;
        return Ok(false);
    }
    let mut todo = vec![prerequisite];
    let mut visited = BTreeSet::new();
    while let Some(k) = todo.pop() {
        if k == task {
            return Err("任务不能循环依赖 / Circular dependency".into());
        }
        if visited.insert(k) {
            if let Some(t) = all.iter().find(|t| t.key == k) {
                todo.extend(t.track.depends_on.iter().map(String::as_str))
            }
        }
    }
    meta.depends_on.insert(prerequisite.into());
    l.save(s)?;
    Ok(true)
}

/// A milestone moves explicitly. A successor moves only if its own duration
/// no longer fits, preserving existing slack and never re-opening finished work.
pub fn simulate(s: &WorkspaceSnapshot, scope: Scope, task: &str, to: &str) -> Result<Schedule> {
    let l = Ledger::read(s)?;
    let all = tasks(s, scope, &l);
    let mut warnings = Vec::new();
    let root = all.iter().find(|t| t.key == task).ok_or(ACCESS)?;
    if root.row.done {
        return Err("已完成的任务不能延期 / Completed milestone".into());
    }
    let target = date(to)?;
    for k in &root.track.depends_on {
        let p = all
            .iter()
            .find(|t| &t.key == k)
            .ok_or("依赖缺失，请先修复 / Missing dependency")?;
        if !p.row.done
            && date(&p.row.due_date)?
                .checked_add_days(Days::new(u64::from(root.row.estimate_days.max(1))))
                .ok_or(STALE)?
                > target
        {
            return Err("不能早于未完成的前序任务 / Predecessor ends too late".into());
        }
    }
    let mut dates = BTreeMap::from([(root.key.clone(), target)]);
    let mut reasons = BTreeMap::new();
    let mut changed = true;
    for _ in 0..=all.len() {
        changed = false;
        for t in &all {
            if t.key == task
                || t.row.done
                || !t.track.depends_on.iter().any(|k| dates.contains_key(k))
            {
                continue;
            }
            let mut current = dates
                .get(&t.key)
                .copied()
                .or_else(|| date(&t.row.due_date).ok());
            for k in &t.track.depends_on {
                let p = all
                    .iter()
                    .find(|t| &t.key == k)
                    .ok_or("依赖缺失，请先修复 / Missing dependency")?;
                if p.row.done {
                    continue;
                }
                let due = dates
                    .get(k)
                    .copied()
                    .or_else(|| date(&p.row.due_date).ok())
                    .ok_or("前序任务缺少日期 / Predecessor date missing")?;
                let earliest = due
                    .checked_add_days(Days::new(u64::from(t.row.estimate_days.max(1))))
                    .ok_or(STALE)?;
                if current.is_none_or(|d| earliest > d) {
                    dates.insert(t.key.clone(), earliest);
                    current = Some(earliest);
                    reasons.insert(t.key.clone(), format!("{} → {}", p.row.title, t.row.title));
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    if changed {
        return Err("循环排期 / Circular schedule".into());
    }
    let mut shifts = Vec::new();
    for t in &all {
        let Some(after) = dates.get(&t.key) else {
            continue;
        };
        let next = after.to_string();
        if !t.row.owner.is_empty()
            && all.iter().any(|o| {
                o.key != t.key
                    && !o.row.done
                    && o.row.owner == t.row.owner
                    && dates
                        .get(&o.key)
                        .map(ToString::to_string)
                        .unwrap_or_else(|| o.row.due_date.clone())
                        == next
            })
        {
            warnings.push(format!("{} · {} · {}", t.row.owner, next, t.row.title));
        }
        if next != t.row.due_date {
            shifts.push(Shift {
                task: t.clone(),
                after: next,
                explanation: reasons
                    .remove(&t.key)
                    .unwrap_or_else(|| "里程碑 · Milestone".into()),
            })
        }
    }
    if shifts.is_empty() {
        return Err("日期未变化 / No date changes".into());
    }
    Ok(Schedule {
        scope,
        shifts,
        warnings,
        baseline: baseline(&all),
    })
}

impl Schedule {
    pub fn apply(&self, s: &mut WorkspaceSnapshot) -> Result<()> {
        let mut l = Ledger::read(s)?;
        let all = tasks(s, self.scope, &l);
        if baseline(&all) != self.baseline
            || self.shifts.iter().any(|change| {
                !all.iter()
                    .any(|t| t.key == change.task.key && t.row == change.task.row)
            })
        {
            return Err(STALE.into());
        }
        let mut next = s.clone();
        for change in &self.shifts {
            let task = &change.task;
            let b = next
                .bases
                .iter_mut()
                .find(|b| b.doc_id == task.board)
                .ok_or(STALE)?;
            let r = b
                .records
                .iter_mut()
                .find(|r| r.id == task.row.id)
                .ok_or(STALE)?;
            r.due_date = change.after.clone();
            b.revision = b.revision.saturating_add(1);
            let h = &mut l.tracks.entry(task.key.clone()).or_default().history;
            h.push(format!(
                "{} · {} → {} · {}",
                project::today(),
                task.row.due_date,
                r.due_date,
                change.explanation
            ));
            if h.len() > 20 {
                h.remove(0);
            }
        }
        l.save(&mut next)?;
        *s = next;
        Ok(())
    }
}

/// Create at most one immutable copy of each reporting period. Only tasks
/// explicitly completed in the period count as completions. Older incomplete
/// tasks are carried forward, and provenance includes the delaying dependency.
pub fn weekly_preview(
    s: &WorkspaceSnapshot,
    scope: Scope,
    as_of: &str,
) -> Result<(String, String)> {
    if !scope.valid(s) {
        return Err(ACCESS.into());
    }
    let day = date(as_of)?;
    let monday = day
        .checked_sub_days(Days::new(day.weekday().num_days_from_monday() as u64))
        .ok_or(STALE)?;
    let week = monday.to_string();
    let l = Ledger::read(s)?;
    let all = tasks(s, scope, &l);
    let mut completed = Vec::new();
    let mut open = Vec::new();
    let mut blocked = Vec::new();
    let mut total = 0u64;
    let mut done = 0u64;
    let mut outstanding_days = 0u64;
    let mut overdue = 0u64;
    let mut moves = Vec::new();
    for t in &all {
        let r = &t.row;
        let label = format!(
            "{} · {} · {} · [↗](/base/{})",
            r.title.replace(['\r', '\n'], " "),
            r.owner,
            r.due_date,
            t.board
        );
        if r.done {
            if (week.as_str()..=as_of).contains(&t.track.completed.as_str()) {
                completed.push(label);
                done += 1;
            } else {
                continue;
            }
        } else {
            outstanding_days += u64::from(r.estimate_days);
            if !r.due_date.is_empty() && r.due_date.as_str() < as_of {
                overdue += 1;
            }
            let reason = t
                .track
                .depends_on
                .iter()
                .filter_map(|dep| all.iter().find(|t| t.key == *dep && !t.row.done))
                .map(|t| t.row.title.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            if !reason.is_empty() {
                blocked.push(format!("{label} ← {reason}"))
            } else if !r.due_date.is_empty() && r.due_date.as_str() < as_of {
                blocked.push(label)
            } else {
                open.push(label)
            }
        }
        moves.extend(
            t.track
                .history
                .iter()
                .filter(|h| {
                    h.as_str() >= week.as_str() && h.get(..10).is_some_and(|day| day <= as_of)
                })
                .cloned(),
        );
        total += 1;
    }
    let kpi = format!(
        "{} / {} · {}%",
        done,
        total,
        (done * 100).checked_div(total).unwrap_or_default()
    );
    let mut content=format!("# 项目周报 · Weekly report · {week}\n\n{} · {week} — {as_of}\n\n完成 / Completed · {kpi}\n",scope.label(s));
    content.push_str(&format!(
        "\n剩余工作日 / Remaining workdays · {outstanding_days}\n逾期 / Overdue · {overdue}\n"
    ));
    for (header, rows) in [
        ("本周完成 / Done", completed),
        ("阻塞和逾期 / Blocked", blocked),
        ("未完成结转 / Carry forward", open),
        ("排期变化 / Schedule history", moves),
    ] {
        content.push_str(&format!("\n## {header} ({})\n", rows.len()));
        for row in rows {
            content.push_str("- ");
            content.push_str(&row);
            content.push('\n');
        }
    }
    Ok((week, content))
}

pub fn weekly(s: &mut WorkspaceSnapshot, scope: Scope, as_of: &str, expected: &str) -> Result<u64> {
    let mut l = Ledger::read(s)?;
    let (week, content) = weekly_preview(s, scope, as_of)?;
    let key = format!("{}:{week}", scope.key());
    if let Some(&id) = l.reports.get(&key) {
        if scope.contains(s, id) {
            return Ok(id);
        }
        return Err("本期已有归档，请从回收站恢复 / Recover the archived report first".into());
    }
    if expected != content {
        return Err(STALE.into());
    }
    let doc = note(s, scope, &format!("周报 · {week}"), &content);
    l.reports.insert(key, doc);
    l.save(s)?;
    Ok(doc)
}

pub fn reminder(s: &mut WorkspaceSnapshot, scope: Scope, key: &str, days: u32) -> Result<()> {
    let mut l = Ledger::read(s)?;
    if days > 365 || !tasks(s, scope, &l).iter().any(|t| t.key == key) {
        return Err(ACCESS.into());
    }
    l.tracks.entry(key.into()).or_default().reminder = days;
    l.save(s)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recurrence {
    pub scope: Scope,
    pub next: String,
}

fn next_monday(today: &str) -> Result<String> {
    let days = 7 - date(today)?.weekday().num_days_from_monday();
    date_add(today, i64::from(days))
}

pub fn schedule_reports(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    on: bool,
    today: &str,
) -> Result<()> {
    if !scope.valid(s) {
        return Err(ACCESS.into());
    }
    let mut ledger = Ledger::read(s)?;
    if on {
        ledger.recurring.insert(
            scope.key(),
            Recurrence {
                scope,
                next: next_monday(today)?,
            },
        );
    } else {
        ledger.recurring.remove(&scope.key());
    }
    ledger.save(s)
}

/// Once a week while the host is running, or on the first subsequent open.
/// Catch up only the last full week. Do not invent intermediate history.
pub fn archive_due(s: &mut WorkspaceSnapshot, today: &str) -> Result<usize> {
    let ledger = Ledger::read(s)?;
    if ledger.recurring.is_empty() {
        return Ok(0);
    }
    let checked = date(today)?;
    let cutoff = date_add(
        today,
        -1 - i64::from(checked.weekday().num_days_from_monday()),
    )?;
    let mut archived = 0;
    for schedule in ledger.recurring.values().take(100) {
        let sc = schedule.scope;
        if !sc.valid(s) || date(&schedule.next)? > checked {
            continue;
        }
        let (week, body) = weekly_preview(s, sc, &cutoff)?;
        let key = format!("{}:{week}", sc.key());
        if !ledger.reports.contains_key(&key) {
            weekly(s, sc, &cutoff, &body)?;
        }
        let mut updated = Ledger::read(s)?;
        if let Some(item) = updated.recurring.get_mut(&sc.key()) {
            item.next = next_monday(today)?
        }
        updated.save(s)?;
        archived += 1;
    }
    Ok(archived)
}
