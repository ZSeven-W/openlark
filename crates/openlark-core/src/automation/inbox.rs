use super::*;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Due,
    Review,
    Comment,
    Broken,
    Approval,
}

#[derive(Debug, Clone)]
pub struct InboxItem {
    pub doc: u64,
    pub key: String,
    pub title: String,
    pub category: Category,
    pub group: String,
    pub snoozed: bool,
}

pub fn inbox(s: &WorkspaceSnapshot, filter: Option<Scope>, today: &str) -> Result<Vec<InboxItem>> {
    let day = date(today)?;
    let ledger = Ledger::read(s)?;
    let mut items = Vec::new();
    let mut append = |doc: u64, category: Category, id: &str, title: String| {
        let Some(meta) = s.docs.iter().find(|d| d.id == doc && !d.trashed) else {
            return;
        };
        if !filter
            .unwrap_or_else(|| Scope::root(meta.workspace_id))
            .contains(s, doc)
        {
            return;
        }
        let hash = Sha256::digest(format!("{doc}/{category:?}/{id}"));
        let key = format!("{hash:x}");
        if ledger.dismissed.contains(&key) {
            return;
        }
        items.push(InboxItem {
            group: project::path(s, doc),
            snoozed: ledger
                .deferred
                .get(&key)
                .is_some_and(|d| d.as_str() > today),
            doc,
            category,
            key,
            title,
        });
    };
    for board in &s.bases {
        for r in &board.records {
            if r.done {
                continue;
            }
            let key = task_key(board.doc_id, r.id);
            let id = format!("{}:{}", key, r.due_date);
            let days = ledger
                .tracks
                .get(&key)
                .map(|t| u64::from(t.reminder))
                .unwrap_or_default();
            if date(&r.due_date)
                .is_ok_and(|d| d <= day.checked_add_days(Days::new(days)).unwrap_or(day))
            {
                append(
                    board.doc_id,
                    Category::Due,
                    &id,
                    format!("{} · {} · {}", r.due_date, r.title, r.owner),
                );
            }
            if r.status == crate::BaseStatus::Review {
                append(board.doc_id, Category::Review, &id, r.title.clone());
            }
        }
    }
    for (doc, key, label) in crate::delivery::inbox(s) {
        append(doc, Category::Comment, &key, label)
    }
    for (doc, key, label) in crate::references::inbox(s) {
        append(doc, Category::Review, &format!("link/{key}"), label)
    }
    for (doc, key, label) in crate::knowledge::inbox(s) {
        append(doc, Category::Broken, &key, label)
    }
    items.sort_by(|a, b| (a.snoozed, &a.title).cmp(&(b.snoozed, &b.title)));
    Ok(items)
}

pub fn process_inbox(
    s: &mut WorkspaceSnapshot,
    keys: &BTreeSet<String>,
    defer_until: Option<&str>,
    today: &str,
) -> Result<usize> {
    if let Some(until) = defer_until {
        if date(until)? <= date(today)? {
            return Err("稍后日期必须在今天之后 / Choose a future date".into());
        }
    }
    let mut l = Ledger::read(s)?;
    let mut count = 0;
    for i in inbox(s, None, today)? {
        if !keys.contains(&i.key) {
            continue;
        }
        match defer_until {
            Some(until) => {
                l.deferred.insert(i.key, until.into());
            }
            None => {
                l.deferred.remove(&i.key);
                l.dismissed.insert(i.key);
            }
        }
        count += 1;
    }
    if count == 0 {
        return Err("未选择任何有效条目 / No current selection".into());
    }
    l.save(s)?;
    Ok(count)
}
