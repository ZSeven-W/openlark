//! Turns a merged Markdown edit into the smallest matching set of CRDT operations.

use std::collections::{BTreeMap, HashMap, HashSet};

use openlark_collab::{parse_key, reconcile_marks, CollabError, Doc, Op, OpId, ROOT};
use openlark_ooxml::markdown::{parse_markdown, to_collab_markdown, MdBlock, MdSpan};

use super::align::increasing_run;
use super::text::{MergedChar, RichText};
use super::{merge_blocks, prop_value, MergedBlock, MergedText};

/// Inline marks Markdown can express; others on the live text are left alone.
const MARKDOWN_MARKS: [&str; 6] = ["bold", "code", "italic", "link", "strike", "underline"];

/// Visible blocks of `doc` in document order, with their CRDT identity and parent.
pub fn doc_blocks(doc: &mut Doc) -> Vec<(OpId, OpId, MdBlock)> {
    doc.view()
        .blocks
        .into_iter()
        .filter_map(|b| {
            let id = parse_key(&b.id)?;
            let parent = parse_key(&b.parent).unwrap_or(ROOT);
            let text: String = b.spans.iter().map(|s| s.text.as_str()).collect();
            let spans = b
                .spans
                .into_iter()
                .map(|s| MdSpan::with_marks(s.text, s.marks))
                .collect();
            Some((
                id,
                parent,
                MdBlock {
                    kind: b.block_type,
                    text,
                    props: b.props,
                    spans,
                },
            ))
        })
        .collect()
}

/// Markdown projection of the visible document.
pub fn doc_to_markdown(doc: &mut Doc) -> String {
    let blocks: Vec<MdBlock> = doc_blocks(doc).into_iter().map(|(_, _, b)| b).collect();
    to_collab_markdown(&blocks)
}

/// Older documents keep the banner on top outside the text. Returns the document
/// with the banner as an ordinary block, where it can be edited together.
pub fn with_callout(markdown: &str, callout: Option<&str>) -> String {
    let banner = callout
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>();
    if banner.is_empty() {
        return markdown.to_string();
    }
    let banner = format!("> [!NOTE] {}", banner.join(" "));
    let block = parse_markdown(&banner);
    let present = |b: &MdBlock| b.kind == block[0].kind && b.text == block[0].text;
    if parse_markdown(markdown).iter().any(present) {
        return markdown.to_string();
    }
    format!("{banner}\n\n{markdown}").trim_end().to_string()
}

/// The document `theirs` with the changes between `base` and `ours` added to it.
pub fn merge_markdown(base: &str, ours: &str, theirs: &str) -> String {
    let build = || -> Result<String, CollabError> {
        let mut doc = Doc::new(1)?;
        apply_markdown_edit(&mut doc, None, theirs)?;
        apply_markdown_edit(&mut doc, Some(base), ours)?;
        Ok(doc_to_markdown(&mut doc))
    };
    // Building a fresh replica only fails if its clock overflows.
    build().unwrap_or_else(|_| ours.to_string())
}

/// Operations produced by a Markdown edit.
#[derive(Debug, Default)]
pub struct EditLog {
    pub ops: Vec<Op>,
    pub tables: Vec<TableWrite>,
}

/// A whole-table register write. Unlike text it cannot merge inside the CRDT, so
/// the sender keeps enough context to redo the merge if somebody else got in first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableWrite {
    pub block: OpId,
    pub op: OpId,
    pub base: String,
    pub value: String,
}

/// Applies the edit `base_md` → `new_md` to `doc` and returns the operations.
///
/// `base_md` is the document as the author last saw it. Whatever the live document
/// contains beyond that is kept. Without a base the live document itself is the
/// base, so the result reads exactly like `new_md`.
pub fn apply_markdown_edit(
    doc: &mut Doc,
    base_md: Option<&str>,
    new_md: &str,
) -> Result<Vec<Op>, CollabError> {
    let mut log = EditLog::default();
    log_markdown_edit(doc, base_md, new_md, &mut log)?;
    Ok(log.ops)
}

/// [`apply_markdown_edit`] that records into `log`. After an error `log` holds
/// exactly the operations that are already part of `doc`.
pub fn log_markdown_edit(
    doc: &mut Doc,
    base_md: Option<&str>,
    new_md: &str,
    log: &mut EditLog,
) -> Result<(), CollabError> {
    let base = match base_md {
        Some(md) if md == new_md => return Ok(()),
        Some(md) => parse_markdown(md),
        None => parse_markdown(&doc_to_markdown(doc)),
    };
    let ours = parse_markdown(new_md);
    if base == ours {
        return Ok(());
    }
    let mut ids = Vec::new();
    let mut theirs = Vec::new();
    let mut siblings: HashMap<OpId, Vec<OpId>> = HashMap::new();
    let mut parents = HashMap::new();
    for (id, parent, block) in doc_blocks(doc) {
        siblings.entry(parent).or_default().push(id);
        parents.insert(id, parent);
        ids.push(id);
        theirs.push(block);
    }
    let merged = merge_blocks(&base, &ours, &theirs);
    let mut writer = Writer {
        doc,
        log,
        siblings,
        parents,
    };

    let kept: Vec<usize> = merged.iter().filter_map(|m| m.theirs).collect();
    let mut in_place = increasing_run(&kept).into_iter();
    let gone: HashSet<OpId> = {
        let kept: HashSet<usize> = kept.iter().copied().collect();
        (0..ids.len())
            .filter(|t| !kept.contains(t))
            .map(|t| ids[t])
            .collect()
    };

    let mut prev = None;
    for m in &merged {
        let id = match m.theirs {
            Some(t) => {
                let id = ids[t];
                // Deleting a parent hides its children, so rescue the ones we keep.
                if !in_place.next().unwrap_or(true) || writer.has_ancestor_in(id, &gone) {
                    writer.place(id, prev, &gone)?;
                }
                writer.update(id, m, &theirs[t])?;
                id
            }
            None => writer.create(m, prev, &ours, &gone)?,
        };
        prev = Some(id);
    }
    for id in ids.iter().rev().filter(|id| gone.contains(id)) {
        let op = writer.doc.delete_block(*id)?;
        writer.log.ops.push(op);
    }
    Ok(())
}

struct Writer<'a> {
    doc: &'a mut Doc,
    log: &'a mut EditLog,
    siblings: HashMap<OpId, Vec<OpId>>,
    parents: HashMap<OpId, OpId>,
}

impl Writer<'_> {
    fn has_ancestor_in(&self, id: OpId, set: &HashSet<OpId>) -> bool {
        let mut cur = self.parents.get(&id).copied();
        while let Some(p) = cur.filter(|p| *p != ROOT) {
            if set.contains(&p) {
                return true;
            }
            cur = self.parents.get(&p).copied();
        }
        false
    }

    /// Parent, index and neighbours of the slot right behind `prev`.
    fn slot_after(&self, prev: Option<OpId>, gone: &HashSet<OpId>) -> (OpId, usize) {
        let Some(prev) = prev else {
            return (ROOT, 0);
        };
        // Behind a block with children means in front of its first child.
        if self.siblings.get(&prev).is_some_and(|k| !k.is_empty()) && !gone.contains(&prev) {
            return (prev, 0);
        }
        let parent = self.parents.get(&prev).copied().unwrap_or(ROOT);
        let index = self
            .siblings
            .get(&parent)
            .and_then(|k| k.iter().rposition(|x| *x == prev))
            .map_or(0, |i| i + 1);
        (parent, index)
    }

    fn neighbours(&self, parent: OpId, index: usize) -> (Option<OpId>, Vec<OpId>) {
        let kids = self
            .siblings
            .get(&parent)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let after = index.checked_sub(1).map(|i| kids[i]);
        // Older documents may hold ties; the doc skips past them.
        let before = kids[index..].iter().take(16).copied().collect();
        (after, before)
    }

    fn place(
        &mut self,
        id: OpId,
        prev: Option<OpId>,
        gone: &HashSet<OpId>,
    ) -> Result<(), CollabError> {
        if let Some(kids) = self.parents.get(&id).and_then(|p| self.siblings.get_mut(p)) {
            kids.retain(|x| *x != id);
        }
        let (parent, index) = self.slot_after(prev, gone);
        let (after, before) = self.neighbours(parent, index);
        let op = self.doc.move_block_between(id, parent, after, &before)?;
        self.log.ops.push(op);
        self.siblings.entry(parent).or_default().insert(index, id);
        self.parents.insert(id, parent);
        Ok(())
    }

    fn create(
        &mut self,
        m: &MergedBlock,
        prev: Option<OpId>,
        ours: &[MdBlock],
        gone: &HashSet<OpId>,
    ) -> Result<OpId, CollabError> {
        let (parent, index) = self.slot_after(prev, gone);
        let (after, before) = self.neighbours(parent, index);
        let op = self
            .doc
            .create_block_between(&m.kind, parent, after, &before)?;
        let id = op.id();
        self.log.ops.push(op);
        self.siblings.entry(parent).or_default().insert(index, id);
        self.parents.insert(id, parent);
        for (key, value) in &m.props {
            let op = self.doc.set_prop(id, key, value)?;
            self.log.ops.push(op);
        }
        let rich = m.ours.map(|o| RichText::of(&ours[o])).unwrap_or_default();
        let text: String = rich.chars.iter().collect();
        if let Some(op) = self.doc.insert_text(id, 0, &text)? {
            self.log.ops.push(op);
        }
        if rich.marks.iter().any(|k| !k.is_empty()) {
            let want: Vec<BTreeMap<String, String>> =
                rich.marks.iter().map(|k| (**k).clone()).collect();
            self.log
                .ops
                .extend(reconcile_marks(self.doc, id, 0, &want)?);
        }
        Ok(id)
    }

    fn update(&mut self, id: OpId, m: &MergedBlock, theirs: &MdBlock) -> Result<(), CollabError> {
        if m.kind != theirs.kind {
            let op = self.doc.set_prop(id, "type", &m.kind)?;
            self.log.ops.push(op);
        }
        for (key, value) in &m.props {
            let same = theirs.props.get(key) == Some(value)
                || (value.is_empty() && prop_value(theirs, key).is_empty());
            if !same {
                let op = self.doc.set_prop(id, key, value)?;
                if key == "tableData" {
                    self.log.tables.push(TableWrite {
                        block: id,
                        op: op.id(),
                        base: theirs.props.get(key).cloned().unwrap_or_default(),
                        value: value.clone(),
                    });
                }
                self.log.ops.push(op);
            }
        }
        if let MergedText::Merged(chars) = &m.text {
            self.write_text(id, chars, &RichText::of(theirs))?;
        }
        Ok(())
    }

    fn write_text(
        &mut self,
        id: OpId,
        chars: &[MergedChar],
        theirs: &RichText,
    ) -> Result<(), CollabError> {
        let mut keep = vec![false; theirs.chars.len()];
        for c in chars {
            if let Some(t) = c.theirs {
                keep[t] = true;
            }
        }
        let mut end = keep.len();
        while end > 0 {
            if keep[end - 1] {
                end -= 1;
                continue;
            }
            let start = keep[..end].iter().rposition(|k| *k).map_or(0, |p| p + 1);
            self.log
                .ops
                .extend(self.doc.delete_text(id, start, end - start)?);
            end = start;
        }
        let mut i = 0;
        while i < chars.len() {
            let run: String = chars[i..]
                .iter()
                .take_while(|c| c.theirs.is_none())
                .map(|c| c.ch)
                .collect();
            let n = run.chars().count();
            if let Some(op) = self.doc.insert_text(id, i, &run)? {
                self.log.ops.push(op);
            }
            i += n.max(1);
        }

        let touched = |c: &MergedChar| match c.theirs {
            Some(t) => c.marks != theirs.marks[t],
            None => true,
        };
        let Some(first) = chars.iter().position(touched) else {
            return Ok(());
        };
        let last = chars.iter().rposition(touched).unwrap_or(first);
        let current = self.doc.rich_chars(id)?;
        let want: Vec<BTreeMap<String, String>> = chars[first..=last]
            .iter()
            .zip(&current[first..=last])
            .map(|(c, cur)| {
                let mut marks = cur.marks.clone();
                if touched(c) {
                    marks.retain(|k, _| !MARKDOWN_MARKS.contains(&k.as_str()));
                    marks.extend(c.marks.iter().map(|(k, v)| (k.clone(), v.clone())));
                }
                marks
            })
            .collect();
        self.log
            .ops
            .extend(reconcile_marks(self.doc, id, first, &want)?);
        Ok(())
    }
}
