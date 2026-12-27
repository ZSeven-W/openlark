use crate::WorkspaceSnapshot;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub doc_id: u64,
    pub field: String,
    pub before: String,
    pub local: String,
    pub remote: String,
}

fn add(
    rows: &mut Vec<Conflict>,
    doc_id: u64,
    field: String,
    before: &str,
    local: &str,
    remote: &str,
) {
    if rows.len() >= 256 || local == remote || before == remote || before == local {
        return;
    }
    let short = |s: &str| s.chars().take(180).collect();
    rows.push(Conflict {
        doc_id,
        field,
        before: short(before),
        local: short(local),
        remote: short(remote),
    })
}

pub fn compare(
    base: &WorkspaceSnapshot,
    local: &WorkspaceSnapshot,
    remote: &WorkspaceSnapshot,
) -> Vec<Conflict> {
    let mut results = vec![];
    for d in &base.doc_contents {
        let (Some(mine), Some(theirs)) = (
            local.doc_contents.iter().find(|x| x.doc_id == d.doc_id),
            remote.doc_contents.iter().find(|x| x.doc_id == d.doc_id),
        ) else {
            continue;
        };
        if mine.markdown == theirs.markdown
            || d.markdown == mine.markdown
            || d.markdown == theirs.markdown
        {
            continue;
        }
        let mut b = d.markdown.lines();
        let mut m = mine.markdown.lines();
        let mut r = theirs.markdown.lines();
        for n in 1.. {
            let (bv, lv, rv) = (b.next(), m.next(), r.next());
            if bv.is_none() && lv.is_none() && rv.is_none() {
                break;
            }
            add(
                &mut results,
                d.doc_id,
                format!("L{n}"),
                bv.unwrap_or("∅"),
                lv.unwrap_or("∅"),
                rv.unwrap_or("∅"),
            );
            if results.len() >= 256 {
                return results;
            }
        }
    }
    for wb in &base.sheets {
        let (Some(mine), Some(theirs)) = (
            local.sheets.iter().find(|x| x.doc_id == wb.doc_id),
            remote.sheets.iter().find(|x| x.doc_id == wb.doc_id),
        ) else {
            continue;
        };
        for tab in &wb.sheets {
            let (Some(left), Some(right)) = (
                mine.sheets.iter().find(|x| x.id == tab.id),
                theirs.sheets.iter().find(|x| x.id == tab.id),
            ) else {
                continue;
            };
            if tab == left || tab == right || left == right {
                continue;
            }
            fn cells(w: &crate::Worksheet) -> BTreeMap<&str, &str> {
                w.cells
                    .iter()
                    .map(|c| (c.a1.as_str(), c.raw.as_str()))
                    .collect()
            }
            let (b, l, r) = (cells(tab), cells(left), cells(right));
            for key in l.keys().chain(r.keys()).collect::<BTreeSet<_>>() {
                add(
                    &mut results,
                    wb.doc_id,
                    format!("{}!{}", tab.title, key),
                    b.get(key).unwrap_or(&""),
                    l.get(key).unwrap_or(&""),
                    r.get(key).unwrap_or(&""),
                );
                if results.len() >= 256 {
                    return results;
                }
            }
        }
    }
    for a in &base.attachments {
        let read = |s: &WorkspaceSnapshot| {
            s.attachments
                .iter()
                .find(|x| x.id == a.id)
                .map(|f| format!("{} ({} B) · {}", f.name, f.size, f.url))
                .unwrap_or_else(|| "∅".into())
        };
        add(
            &mut results,
            a.doc_id,
            format!("📎 {}", a.name),
            &read(base),
            &read(local),
            &read(remote),
        )
    }
    for meta in &base.docs {
        let read = |s: &WorkspaceSnapshot| {
            s.docs
                .iter()
                .find(|d| d.id == meta.id && !d.trashed)
                .map(|d| format!("{} · {}", d.location, d.title))
                .unwrap_or_else(|| "∅".into())
        };
        add(
            &mut results,
            meta.id,
            meta.title.clone(),
            &read(base),
            &read(local),
            &read(remote),
        )
    }
    results
}
