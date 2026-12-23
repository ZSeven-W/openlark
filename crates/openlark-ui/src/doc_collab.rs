//! Keeps the block editor in step with the shared document: brings changes from
//! others into the blocks on screen, and undoes only what this user did.

use std::collections::{HashMap, HashSet};

use jian_kit::{TextAreaState, ToastKind};
use jian_ui::prelude::*;
use openlark_core::doc_merge::{map_offset, merge_blocks, MergedText};
use openlark_ooxml::markdown::{markdown_table_rows, parse_markdown, to_markdown, MdBlock};

use crate::app_view::{push_capped, OpenLarkAppView};
use crate::block_editor::{
    parse_doc_to_blocks, serialize_blocks_to_markdown, BlockKind, CalloutTone, CollabTableData,
    DocBlock,
};
use crate::i18n::t;

/// Content of a block, without its identity and caret.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DocBlockSnapshot {
    pub kind: BlockKind,
    pub checked: bool,
    pub callout_tone: CalloutTone,
    pub code_lang: String,
    pub text: String,
}

type Blocks = Vec<DocBlockSnapshot>;

/// Title and content at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocState {
    pub title: String,
    pub blocks: Vec<DocBlockSnapshot>,
}

/// One undoable step of this user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocUndo {
    pub before: DocState,
    /// State right after the step. Recorded as soon as somebody else's change comes
    /// in; until then it is simply the current state.
    pub after: Option<DocState>,
}

/// What the editor knows about the shared version of the open document.
#[derive(Debug, Default)]
pub(crate) struct DocCollab {
    /// The shared document this editor's content is based on, and its Markdown.
    base: Blocks,
    base_text: String,
    /// Last text received from the sync engine.
    received: Option<String>,
    relaxed: RelaxedLines,
    /// Server and document the undo steps belong to.
    undo_scope: Option<(String, u64)>,
}

#[cfg_attr(
    not(any(feature = "native-http", feature = "wasm-http")),
    allow(dead_code)
)]
impl DocCollab {
    /// Markdown of the shared document as this editor last saw it.
    pub fn base_text(&self) -> &str {
        &self.base_text
    }
}

impl DocBlockSnapshot {
    pub fn of(b: &DocBlock) -> Self {
        Self {
            kind: b.kind,
            checked: b.checked,
            callout_tone: b.callout_tone,
            code_lang: b.code_lang.clone(),
            text: b.text.clone(),
        }
    }

    fn write_to(self, b: &mut DocBlock) {
        b.kind = self.kind;
        b.checked = self.checked;
        b.callout_tone = self.callout_tone;
        b.code_lang = self.code_lang;
        b.text = self.text;
    }

    fn into_block(self, id: u64) -> DocBlock {
        let mut b = DocBlock::new(id, self.kind, "");
        self.write_to(&mut b);
        b.caret = b.text.len();
        b
    }

    /// Empty paragraphs and the like do not exist in Markdown.
    fn is_shared(&self) -> bool {
        self.kind == BlockKind::Divider || !self.text.trim().is_empty()
    }

    fn to_merge_block(&self) -> MdBlock {
        let mut b = MdBlock {
            kind: self.kind.label().to_string(),
            ..MdBlock::default()
        };
        if self.checked {
            b.props.insert("checked".into(), "true".into());
        }
        if self.kind == BlockKind::Callout {
            b.props
                .insert("color".into(), format!("{:?}", self.callout_tone));
        }
        if !self.code_lang.is_empty() {
            b.props.insert("lang".into(), self.code_lang.clone());
        }
        if self.kind == BlockKind::CollabTable {
            // Tables merge by cell.
            let table = CollabTableData::parse(&self.text);
            let grid: Vec<_> = std::iter::once(table.headers).chain(table.rows).collect();
            let json = serde_json::to_string(&grid).unwrap_or_default();
            b.props.insert("tableData".into(), json);
        } else if self.kind != BlockKind::Divider {
            b.text.clone_from(&self.text);
        }
        b
    }
}

fn table_text(json: &str) -> Option<String> {
    let mut grid = markdown_table_rows(Some(json))?;
    let headers = grid.remove(0);
    Some(
        CollabTableData {
            headers,
            rows: grid,
        }
        .to_markdown(),
    )
}

fn snapshots(blocks: &[DocBlock]) -> Blocks {
    blocks.iter().map(DocBlockSnapshot::of).collect()
}

fn to_text(blocks: &[DocBlockSnapshot]) -> String {
    let blocks: Vec<DocBlock> = blocks.iter().map(|b| b.clone().into_block(0)).collect();
    serialize_blocks_to_markdown(&blocks)
}

fn parse(markdown: &str) -> Blocks {
    let mut blocks = snapshots(&parse_doc_to_blocks(markdown, None, &mut 1));
    blocks.retain(DocBlockSnapshot::is_shared);
    blocks
}

/// Removes the backslashes that make no difference to the meaning of a line.
///
/// The shared document escapes every special character, but the editor shows the
/// source of a line as it is.
fn relax_line(line: &str) -> String {
    let meaning = parse_markdown(line);
    let same = |s: &str| parse_markdown(s) == meaning;
    let removable = |s: &str, from: usize| {
        s[from..]
            .match_indices('\\')
            .map(|(i, _)| from + i)
            .find(|&i| {
                s[i + 1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_punctuation())
            })
    };

    let mut all = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek().is_some_and(char::is_ascii_punctuation) {
            all.extend(chars.next());
        } else {
            all.push(c);
        }
    }
    if same(&all) {
        return all;
    }
    // Some are needed: decide one by one, unless that would take long.
    let mut out = line.to_string();
    if line.matches('\\').count() > 64 {
        return out;
    }
    let mut from = 0;
    while let Some(i) = removable(&out, from) {
        let mut shorter = out.clone();
        shorter.remove(i);
        let skipped = shorter[i..].chars().next().map_or(0, char::len_utf8);
        from = i + skipped;
        if same(&shorter) {
            out = shorter;
        } else {
            from += 1;
        }
    }
    out
}

/// Lines of the shared document and what the editor makes of them.
type RelaxedLines = HashMap<String, String>;

/// The shared Markdown the way the editor would have written it. `known` speeds up
/// the next call for a similar text.
fn relax_escapes(markdown: &str, known: &mut RelaxedLines) -> String {
    if !markdown.contains('\\') {
        return markdown.to_string();
    }
    let mut fence: Option<usize> = None;
    let mut out = Vec::new();
    let mut used = RelaxedLines::new();
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
        let in_code = fence.is_some();
        match fence {
            Some(open) if ticks >= open && trimmed.trim_end().len() == ticks => fence = None,
            None if ticks >= 3 => fence = Some(ticks),
            _ => {}
        }
        if in_code || fence.is_some() || trimmed.starts_with('|') || !line.contains('\\') {
            out.push(line.to_string());
        } else {
            let relaxed = match known.remove(line).or_else(|| used.get(line).cloned()) {
                Some(relaxed) => relaxed,
                None => relax_line(line),
            };
            used.insert(line.to_string(), relaxed.clone());
            out.push(relaxed);
        }
    }
    *known = used;
    out.join("\n")
}

/// Reads the shared Markdown. Blocks that say the same as one in `base` keep the
/// wording of `base`, so that differences in notation do not look like edits.
fn read_shared(markdown: &str, base: &[DocBlockSnapshot], known: &mut RelaxedLines) -> Blocks {
    let shared = parse(&relax_escapes(markdown, known));
    let present: HashSet<&DocBlockSnapshot> = shared.iter().collect();
    let mut spellings: HashMap<DocBlockSnapshot, Vec<(Blocks, &DocBlockSnapshot)>> = HashMap::new();
    for own in base
        .iter()
        .filter(|b| b.is_shared() && !present.contains(b))
    {
        let text = to_text(std::slice::from_ref(own));
        let round_trip = parse(&relax_escapes(
            &to_markdown(&parse_markdown(&text)),
            &mut RelaxedLines::new(),
        ));
        if let Some(first) = round_trip.first() {
            spellings
                .entry(first.clone())
                .or_default()
                .push((round_trip, own));
        }
    }
    let mut out = Vec::with_capacity(shared.len());
    let mut i = 0;
    while i < shared.len() {
        let known = spellings.get_mut(&shared[i]).and_then(|options| {
            let hit = options
                .iter()
                .position(|(run, _)| shared[i..].starts_with(run))?;
            Some(options.remove(hit))
        });
        if let Some((run, own)) = known {
            out.push(own.clone());
            i += run.len();
        } else {
            out.push(shared[i].clone());
            i += 1;
        }
    }
    out
}

/// A merged block and the blocks it came from.
struct Merged {
    ours: Option<usize>,
    theirs: Option<usize>,
    block: DocBlockSnapshot,
}

/// Replays the changes between `base` and `ours` on top of `theirs`.
fn merge(
    base: &[DocBlockSnapshot],
    ours: &[DocBlockSnapshot],
    theirs: &[DocBlockSnapshot],
) -> Vec<Merged> {
    let convert = |blocks: &[DocBlockSnapshot]| -> Vec<MdBlock> {
        blocks
            .iter()
            .map(DocBlockSnapshot::to_merge_block)
            .collect()
    };
    let (b, o, t) = (convert(base), convert(ours), convert(theirs));
    merge_blocks(&b, &o, &t)
        .into_iter()
        .map(|m| {
            let source = match (&m.text, m.ours, m.theirs) {
                (MergedText::Theirs, _, Some(i)) => &theirs[i],
                (_, Some(i), _) => &ours[i],
                (_, _, Some(i)) => &theirs[i],
                _ => unreachable!("a merged block comes from somewhere"),
            };
            let prop = |key: &str| m.props.get(key).map(String::as_str).unwrap_or_default();
            let kind = BlockKind::ALL
                .into_iter()
                .find(|k| k.label() == m.kind)
                .unwrap_or(source.kind);
            let text = if kind == BlockKind::CollabTable {
                let same = [m.ours.map(|i| &o[i]), m.theirs.map(|i| &t[i])]
                    .into_iter()
                    .flatten()
                    .any(|x| {
                        x.props.get("tableData") == source.to_merge_block().props.get("tableData")
                            && x.props.get("tableData") == m.props.get("tableData")
                    });
                // Unchanged tables keep their exact spelling.
                (!same).then(|| table_text(prop("tableData"))).flatten()
            } else {
                Some(m.plain_text(&o, &t))
            };
            Merged {
                ours: m.ours,
                theirs: m.theirs,
                block: DocBlockSnapshot {
                    kind,
                    checked: prop("checked") == "true",
                    callout_tone: CalloutTone::ALL
                        .into_iter()
                        .find(|tone| format!("{tone:?}") == prop("color"))
                        .unwrap_or(CalloutTone::Blue),
                    code_lang: prop("lang").to_string(),
                    text: text.unwrap_or_else(|| source.text.clone()),
                },
            }
        })
        .collect()
}

/// Byte offset of a caret after its block's text changed.
fn move_caret(from: &str, to: &str, caret: usize) -> usize {
    let mut caret = caret.min(from.len());
    while !from.is_char_boundary(caret) {
        caret -= 1;
    }
    if from == to {
        return caret;
    }
    let chars = map_offset(from, to, from[..caret].chars().count());
    to.char_indices().nth(chars).map_or(to.len(), |(i, _)| i)
}

/// Byte offset behind the part of `to` that differs from `from`.
fn end_of_change(from: &str, to: &str) -> usize {
    let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
        a.take_while(|(x, y)| x == y)
            .map(|(x, _)| x.len_utf8())
            .sum()
    };
    let prefix = same(&mut from.chars().zip(to.chars()));
    let suffix = same(&mut from.chars().rev().zip(to.chars().rev()));
    (to.len() - suffix).max(prefix).min(to.len())
}

#[cfg_attr(
    not(any(feature = "native-http", feature = "wasm-http")),
    allow(dead_code)
)]
impl OpenLarkAppView {
    fn doc_state(&self) -> DocState {
        let title = self
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == self.active_doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_default();
        DocState {
            title,
            blocks: snapshots(&self.doc_blocks),
        }
    }

    /// Call after loading the blocks of the active document from the snapshot.
    pub(crate) fn reset_doc_collab(&mut self) {
        let base = snapshots(&self.doc_blocks);
        self.doc_collab.base_text = to_text(&base);
        self.doc_collab.base = base;
        self.doc_collab.received = None;
        let server = if self.server_connected {
            self.server_url.clone()
        } else {
            String::new()
        };
        let scope = Some((server, self.active_doc_id));
        if self.doc_collab.undo_scope != scope {
            // Steps of one document must never be replayed onto another.
            self.doc_undo_stack.clear();
            self.doc_redo_stack.clear();
            self.doc_collab.undo_scope = scope;
        }
    }

    /// The shared document now contains everything on screen, which reads `markdown`.
    pub fn mark_doc_shared(&mut self, markdown: &str) {
        self.doc_collab.base = snapshots(&self.doc_blocks);
        self.doc_collab.base_text = markdown.to_string();
    }

    /// Puts `blocks` on screen. Blocks that already exist keep their identity, focus
    /// and caret; `existing` picks their current index.
    fn show_blocks(&mut self, blocks: Vec<Merged>, existing: impl Fn(&Merged) -> Option<usize>) {
        let mut old: Vec<Option<DocBlock>> = self.doc_blocks.drain(..).map(Some).collect();
        for m in blocks {
            let kept = existing(&m).and_then(|i| old[i].take());
            let block = if let Some(mut b) = kept {
                b.caret = move_caret(&b.text, &m.block.text, b.caret);
                m.block.write_to(&mut b);
                b
            } else {
                m.block.into_block(self.alloc_block_id())
            };
            self.doc_blocks.push(block);
        }
        if self.doc_blocks.is_empty() {
            let id = self.alloc_block_id();
            self.doc_blocks
                .push(DocBlock::new(id, BlockKind::Paragraph, ""));
        }
        let ids: HashSet<u64> = self.doc_blocks.iter().map(|b| b.id).collect();
        for id in [
            &mut self.active_block_id,
            &mut self.slash_menu_block_id,
            &mut self.block_menu_id,
        ] {
            *id = id.filter(|id| ids.contains(id));
        }
    }

    fn alloc_block_id(&mut self) -> u64 {
        let id = self.next_block_id.max(1);
        self.next_block_id = id + 1;
        id
    }

    /// Merges a new version of the shared document into the blocks on screen.
    /// Returns whether anything changed.
    pub fn apply_shared_doc(&mut self, markdown: &str, cx: &mut Context<Self>) -> bool {
        if self.doc_collab.received.as_deref() == Some(markdown) {
            return false;
        }
        self.doc_collab.received = Some(markdown.to_string());
        let mut base = std::mem::take(&mut self.doc_collab.base);
        let theirs = read_shared(markdown, &base, &mut self.doc_collab.relaxed);
        if base.iter().filter(|b| b.is_shared()).eq(theirs.iter()) {
            self.doc_collab.base = base;
            return false;
        }
        // Empty blocks exist only here. As additions of this user they stay.
        base.retain(DocBlockSnapshot::is_shared);
        let ours = self.doc_state();
        if let Some(step) = self.doc_undo_stack.last_mut() {
            step.after.get_or_insert_with(|| ours.clone());
        }
        let merged = merge(&base, &ours.blocks, &theirs);
        self.show_blocks(merged, |m| m.ours);
        self.doc_collab.base_text = to_text(&theirs);
        self.doc_collab.base = theirs;

        let text = serialize_blocks_to_markdown(&self.doc_blocks);
        let doc_id = self.active_doc_id;
        if let Some(c) = self
            .snapshot
            .doc_contents
            .iter_mut()
            .find(|c| c.doc_id == doc_id)
        {
            c.markdown.clone_from(&text);
            c.callout = None;
        }
        let editor = self.doc_editor.clone();
        cx.update_entity(&editor, |ed, ecx| {
            *ed = TextAreaState::new(text).with_wrap_columns(64);
            ecx.notify();
        });
        true
    }

    /// The server refused edits of this user, for example because the document was
    /// restored to an older version meanwhile. Nothing typed may disappear silently.
    pub(crate) fn on_doc_blocked(&mut self, cx: &mut Context<Self>) {
        if self.save_active_doc_offline_draft(cx).is_ok() {
            let msg = t(self.admin_extras.locale, "sync.doc_blocked");
            self.push_toast(msg, ToastKind::Error, cx);
        }
    }

    pub fn push_doc_undo(&mut self) {
        let step = DocUndo {
            before: self.doc_state(),
            after: None,
        };
        push_capped(&mut self.doc_undo_stack, step);
        self.doc_redo_stack.clear();
    }

    pub fn doc_undo(&mut self, cx: &mut Context<Self>) {
        while let Some(step) = self.doc_undo_stack.pop() {
            // The step before this one led to where this one started.
            if let Some(previous) = self.doc_undo_stack.last_mut() {
                previous.after.get_or_insert_with(|| step.before.clone());
            }
            if let Some(redo) = self.revert_step(step, cx) {
                push_capped(&mut self.doc_redo_stack, redo);
                return;
            }
        }
    }

    pub fn doc_redo(&mut self, cx: &mut Context<Self>) {
        while let Some(step) = self.doc_redo_stack.pop() {
            if let Some(undo) = self.revert_step(step, cx) {
                push_capped(&mut self.doc_undo_stack, undo);
                return;
            }
        }
    }

    /// Goes back from `step.after` to `step.before`, keeping everything that changed
    /// since. Returns the opposite step, or nothing if there is nothing left to do.
    fn revert_step(&mut self, step: DocUndo, cx: &mut Context<Self>) -> Option<DocUndo> {
        let now = self.doc_state();
        let after = step.after.unwrap_or_else(|| now.clone());
        let retitled = step.before.title != after.title && step.before.title != now.title;
        let merged = merge(&after.blocks, &step.before.blocks, &now.blocks);
        if !retitled && merged.iter().map(|m| &m.block).eq(now.blocks.iter()) {
            return None;
        }

        // Put the caret where something happens.
        let changed = merged
            .iter()
            .position(|m| m.theirs.is_none_or(|i| now.blocks[i] != m.block))
            .map(|i| {
                let old = merged[i].theirs.map_or("", |t| now.blocks[t].text.as_str());
                (i, end_of_change(old, &merged[i].block.text))
            });
        self.show_blocks(merged, |m| m.theirs);
        if let Some((i, caret)) = changed {
            self.doc_blocks[i].caret = caret;
            self.active_block_id = Some(self.doc_blocks[i].id);
        } else if self.active_block_id.is_none() {
            self.active_block_id = self.doc_blocks.first().map(|b| b.id);
        }
        self.slash_menu_block_id = None;
        self.block_menu_id = None;

        if retitled {
            let title = step.before.title;
            let doc_id = self.active_doc_id;
            if let Some(d) = self.snapshot.docs.iter_mut().find(|d| d.id == doc_id) {
                d.title.clone_from(&title);
            }
            self.doc_title_caret = title.len();
            let input = self.doc_title_input.clone();
            cx.update_entity(&input, |inp, icx| {
                inp.set_value(title);
                icx.notify();
            });
            self.refresh_drive_tree(cx);
        }
        self.sync_doc_blocks_to_snapshot(cx);
        Some(DocUndo {
            before: now,
            after: Some(self.doc_state()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared document after `text` went through the server.
    fn shared(text: &str) -> String {
        to_markdown(&parse_markdown(text))
    }

    fn relax(text: &str) -> String {
        let mut known = RelaxedLines::new();
        let first = relax_escapes(text, &mut known);
        assert_eq!(relax_escapes(text, &mut known), first);
        first
    }

    #[test]
    fn escapes_that_mean_nothing_are_not_shown() {
        for text in [
            "snake_case and #hash, 5 > 3 | yes!",
            "价格 $5 [1] a*b",
            r"\sum_{i=1} x",
            "C:\\dir\\file",
        ] {
            assert_eq!(relax(&shared(text)), text);
        }
        // Without the escape these would turn into markup.
        for text in ["\\# no heading", "\\*not italic\\*", "1\\. no list"] {
            let shown = relax(&shared(text));
            assert!(shown.contains('\\'), "{shown}");
            assert_eq!(parse_markdown(&shown), parse_markdown(text));
        }
        let code = "```rust\nlet a = \"\\_\";\n```";
        assert_eq!(relax(&shared(code)), code);
    }

    #[test]
    fn a_round_trip_through_the_server_is_not_an_edit() {
        let mut blocks = vec!["# T_1".to_string(), "- [x] done!".into(), "* item".into()];
        for kind in BlockKind::ALL {
            let b = DocBlock::new(1, kind, "a_b *c* `d` $e");
            blocks.push(serialize_blocks_to_markdown(&[b]));
        }
        for kind in BlockKind::RICH_KINDS {
            let b = DocBlock::new(1, kind, "");
            blocks.push(serialize_blocks_to_markdown(&[b]));
        }
        for text in &blocks {
            let base = parse(text);
            assert_eq!(
                read_shared(&shared(text), &base, &mut RelaxedLines::new()),
                base,
                "{text}"
            );
        }
        let all = blocks.join("\n\n");
        let base = parse(&all);
        assert_eq!(
            read_shared(&shared(&all), &base, &mut RelaxedLines::new()),
            base
        );
    }

    #[test]
    fn caret_follows_its_character() {
        assert_eq!(move_caret("hello world", "well hello world", 5), 10);
        assert_eq!(move_caret("hello world", "hello big world", 5), 5);
        assert_eq!(move_caret("你好世界", "说你好世界", 6), 9);
        assert_eq!(move_caret("abc", "", 2), 0);
    }
}
