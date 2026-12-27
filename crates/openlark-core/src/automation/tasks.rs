use super::*;
use crate::{BaseRecord, BaseStatus, BaseTable, DocContent};

pub fn task_key(board: u64, row: u64) -> String {
    format!("{board}/{row}")
}
pub fn parse_task(value: &str) -> Option<(u64, u64)> {
    let (a, b) = value.split_once('/')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Tracking {
    pub origin: Option<Anchor>,
    /// For plain paragraphs add one separate checkbox. For an existing
    /// checkbox use that line, preserving the rest of the source note.
    pub check_line: Option<usize>,
    pub comment: Option<String>,
    pub depends_on: BTreeSet<String>,
    pub completed: String,
    pub reminder: u32,
    pub history: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Task {
    pub key: String,
    pub board: u64,
    pub row: BaseRecord,
    pub track: Tracking,
}

pub fn tasks(s: &WorkspaceSnapshot, scope: Scope, ledger: &Ledger) -> Vec<Task> {
    s.bases
        .iter()
        .filter(|b| scope.contains(s, b.doc_id))
        .flat_map(|b| {
            b.records.iter().map(move |row| {
                let key = task_key(b.doc_id, row.id);
                Task {
                    track: ledger.tracks.get(&key).cloned().unwrap_or_default(),
                    board: b.doc_id,
                    row: row.clone(),
                    key,
                }
            })
        })
        .collect()
}

pub fn record(title: &str, id: u64, owner: &str, due: &str) -> BaseRecord {
    BaseRecord {
        id,
        title: short(title.trim(), 300),
        owner: short(owner.trim(), 80),
        due_date: due.into(),
        status: BaseStatus::Todo,
        priority: String::new(),
        estimate_days: 1,
        progress: 0,
        done: false,
        module_tag: String::new(),
    }
}

pub(crate) fn new_board(s: &mut WorkspaceSnapshot, scope: Scope, title: &str) -> u64 {
    let id = item(s, scope, title, "base");
    s.bases.push(BaseTable {
        doc_id: id,
        name: title.into(),
        revision: 1,
        records: vec![],
    });
    id
}

#[derive(Clone, Debug, Default)]
pub struct Assignment {
    pub title: String,
    pub owner: String,
    pub due: String,
    pub board: Option<u64>,
}

pub(crate) fn append(
    s: &mut WorkspaceSnapshot,
    ledger: &mut Ledger,
    scope: Scope,
    input: &Assignment,
    track: Tracking,
) -> Result<String> {
    if input.title.trim().is_empty() || !scope.valid(s) {
        return Err(ACCESS.into());
    }
    if !input.due.is_empty() {
        date(&input.due)?;
    }
    let id = match input.board {
        Some(id) if scope.contains(s, id) => id,
        Some(_) => return Err(ACCESS.into()),
        None => new_board(s, scope, "项目任务 · Tasks"),
    };
    let b = s.bases.iter_mut().find(|b| b.doc_id == id).ok_or(ACCESS)?;
    let row = b
        .records
        .iter()
        .map(|row| row.id)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or(STALE)?;
    let key = task_key(id, row);
    b.records
        .push(record(&input.title, row, &input.owner, &input.due));
    b.revision = b.revision.saturating_add(1);
    ledger.tracks.insert(key.clone(), track);
    Ok(key)
}

pub(crate) fn update_line(doc: &mut DocContent, line: usize, value: &str) -> Result<()> {
    let text = doc.markdown.lines().nth(line).ok_or(STALE)?;
    let start = text.as_ptr() as usize - doc.markdown.as_ptr() as usize;
    let end = start + text.len();
    doc.markdown.replace_range(start..end, value);
    doc.revision = doc.revision.saturating_add(1);
    Ok(())
}

pub fn task_from_note(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    source: &Source,
    mut input: Assignment,
) -> Result<String> {
    let Location::Line(index) = source.anchor.location else {
        return Err(ACCESS.into());
    };
    if !source.current(s, scope) {
        return Err(STALE.into());
    }
    let mut ledger = Ledger::read(s)?;
    if let Some((key, _)) = ledger.tracks.iter().find(|(key, track)| {
        track.origin.as_ref() == Some(&source.anchor)
            && parse_task(key).is_some_and(|(a, b)| {
                scope.contains(s, a)
                    && s.bases
                        .iter()
                        .any(|t| t.doc_id == a && t.records.iter().any(|r| r.id == b))
            })
    }) {
        return Ok(key.clone());
    }
    let body = source
        .text
        .trim()
        .trim_start_matches("- [ ] ")
        .trim_start_matches("- [x] ");
    if input.title.trim().is_empty() {
        input.title = body.into();
    }
    input.title = input.title.replace(['\n', '\r'], " ");
    if input.due.is_empty() {
        input.due = mentioned_date(body).unwrap_or_default();
    }
    let mut next = s.clone();
    let mut track = Tracking {
        origin: Some(source.anchor.clone()),
        ..Default::default()
    };
    let doc = next
        .doc_contents
        .iter_mut()
        .find(|c| c.doc_id == source.anchor.doc)
        .ok_or(ACCESS)?;
    if source.text.trim_start().strip_prefix("- [ ] ")
        == Some(short(input.title.trim(), 300).as_str())
    {
        track.check_line = Some(index);
    } else {
        // A separate marker keeps the original proposal/decision intact.
        if !doc.markdown.ends_with('\n') {
            doc.markdown.push('\n');
        }
        track.check_line = Some(doc.markdown.lines().count());
        doc.markdown.push_str(&format!(
            "- [ ] {}\n",
            short(input.title.trim(), 300).replace(['\r', '\n'], " ")
        ));
        doc.revision = doc.revision.saturating_add(1);
    }
    let key = append(&mut next, &mut ledger, scope, &input, track)?;
    ledger.save(&mut next)?;
    *s = next;
    Ok(key)
}

pub fn task_from_feedback(
    s: &mut WorkspaceSnapshot,
    project: u64,
    doc_id: u64,
    comment_id: &str,
    body: &str,
    _today: &str,
) -> Result<u64> {
    let mut ledger = Ledger::read(s)?;
    let scope = Scope::root(project);
    if !scope.contains(s, doc_id)
        || comment_id.is_empty()
        || comment_id.len() > 256
        || body.trim().is_empty()
    {
        return Err(ACCESS.into());
    }
    let label = format!("{doc_id}/{comment_id}");
    if let Some(t) = tasks(s, scope, &ledger)
        .into_iter()
        .find(|t| t.track.comment.as_deref() == Some(&label))
    {
        return Ok(t.board);
    }
    let mut next = s.clone();
    let board = next
        .bases
        .iter()
        .find(|b| b.name == "客户反馈 · Feedback" && scope.contains(s, b.doc_id))
        .map(|b| b.doc_id)
        .unwrap_or_else(|| new_board(&mut next, scope, "客户反馈 · Feedback"));
    let input = Assignment {
        title: body.into(),
        board: Some(board),
        ..Default::default()
    };
    append(
        &mut next,
        &mut ledger,
        scope,
        &input,
        Tracking {
            comment: Some(label),
            ..Default::default()
        },
    )?;
    ledger.save(&mut next)?;
    *s = next;
    Ok(board)
}

fn checkbox_line(raw: &str, expected: &str, old: &str) -> Option<usize> {
    let mut candidates = raw
        .lines()
        .enumerate()
        .filter(|(_, text)| text.trim_start().strip_prefix(old) == Some(expected));
    let first = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    Some(first.0)
}

/// Marking a task complete in the project view updates the matching checkbox.
/// Never update a stale row or an unrelated line that moved into its place.
pub fn set_done(
    s: &mut WorkspaceSnapshot,
    scope: Scope,
    task: &Task,
    done: bool,
    today: &str,
) -> Result<()> {
    let mut ledger = Ledger::read(s)?;
    if !scope.contains(s, task.board) {
        return Err(ACCESS.into());
    }
    let row = s
        .bases
        .iter()
        .find(|b| b.doc_id == task.board)
        .and_then(|b| b.records.iter().find(|r| r.id == task.row.id))
        .ok_or(STALE)?;
    if row != &task.row || task.key != task_key(task.board, row.id) {
        return Err(STALE.into());
    }
    let track = ledger.tracks.entry(task.key.clone()).or_default();
    if track != &task.track {
        return Err(STALE.into());
    }
    if done {
        date(today)?;
    }
    if let (Some(a), Some(_)) = (&track.origin, track.check_line) {
        if !scope.contains(s, a.doc) {
            return Err(ACCESS.into());
        }
        let doc = s
            .doc_contents
            .iter_mut()
            .find(|d| d.doc_id == a.doc)
            .ok_or(STALE)?;
        let old = if done { "- [ ] " } else { "- [x] " };
        let new = if done { "- [x] " } else { "- [ ] " };
        let line = checkbox_line(&doc.markdown, &task.row.title, old)
            .ok_or("原任务已移动、重名或改写 / Source task changed or ambiguous")?;
        let text = doc
            .markdown
            .lines()
            .nth(line)
            .unwrap_or_default()
            .replacen(old, new, 1);
        update_line(doc, line, &text)?;
        track.check_line = Some(line);
    }
    let board = s
        .bases
        .iter_mut()
        .find(|b| b.doc_id == task.board)
        .ok_or(STALE)?;
    let target = board
        .records
        .iter_mut()
        .find(|r| r.id == task.row.id)
        .ok_or(STALE)?;
    target.done = done;
    target.progress = if done { 100 } else { 0 };
    target.status = if done {
        BaseStatus::Done
    } else {
        BaseStatus::Todo
    };
    board.revision = board.revision.saturating_add(1);
    track.completed = if done {
        today.to_owned()
    } else {
        String::new()
    };
    ledger.save(s)
}

/// Reconcile changes made in the normal editor or table UI, not only in the
/// workbench. Each tracked pair has a last agreed state. A duplicate or
/// renamed checkbox is never chosen by guessing its current line number.
pub fn sync_checks(s: &mut WorkspaceSnapshot, today: &str) -> Result<usize> {
    let mut l = Ledger::read(s)?;
    let mut count = 0;
    for (key, track) in &mut l.tracks {
        let (Some(anchor), Some(_), Some((board, row))) =
            (&track.origin, track.check_line, parse_task(key))
        else {
            continue;
        };
        let Some(workspace) = s
            .docs
            .iter()
            .find(|d| d.id == board && !d.trashed)
            .map(|d| d.workspace_id)
        else {
            continue;
        };
        if !Scope::root(workspace).contains(s, anchor.doc)
            || !Scope::root(workspace).contains(s, board)
        {
            continue;
        }
        let Some(base) = s.bases.iter_mut().find(|b| b.doc_id == board) else {
            continue;
        };
        let Some(record) = base.records.iter_mut().find(|r| r.id == row) else {
            continue;
        };
        let Some(doc) = s.doc_contents.iter_mut().find(|d| d.doc_id == anchor.doc) else {
            continue;
        };
        let mut candidates = doc.markdown.lines().enumerate().filter_map(|(n, line)| {
            let trimmed = line.trim_start();
            ["- [x] ", "- [X] ", "- [ ] "].into_iter().find_map(|m| {
                (trimmed.strip_prefix(m) == Some(record.title.as_str())).then_some((
                    n,
                    m,
                    m != "- [ ] ",
                ))
            })
        });
        let Some((n, old, checked)) = candidates.next() else {
            continue;
        };
        if candidates.next().is_some() {
            continue;
        }
        let completed = record.done || record.status == BaseStatus::Done;
        let last = !track.completed.is_empty();
        if completed == last && checked == last {
            continue;
        }
        let done = if completed != last {
            completed
        } else {
            checked
        };
        if completed != checked {
            if completed != last {
                let new = if done { "- [x] " } else { "- [ ] " };
                let text = doc
                    .markdown
                    .lines()
                    .nth(n)
                    .ok_or(STALE)?
                    .replacen(old, new, 1);
                update_line(doc, n, &text)?;
            } else {
                record.done = done;
                record.progress = if done { 100 } else { 0 };
                record.status = if done {
                    BaseStatus::Done
                } else {
                    BaseStatus::Todo
                };
                base.revision = base.revision.saturating_add(1);
            }
        }
        track.completed = if done {
            today.to_string()
        } else {
            String::new()
        };
        track.check_line = Some(n);
        count += 1;
    }
    if count > 0 {
        l.save(s)?;
    }
    Ok(count)
}
