//! Three-way merge of document blocks.
//!
//! The editor, the HTTP API and imports all describe an edit as "the document
//! used to look like `base` and should now look like `ours`". Meanwhile the live
//! document (`theirs`) may contain changes the author has never seen. Replaying
//! only what changed between `base` and `ours` keeps those changes intact.

mod align;
mod apply;
mod table;
mod text;

use std::collections::{BTreeMap, HashMap, VecDeque};

use openlark_ooxml::markdown::MdBlock;

pub use apply::{
    apply_markdown_edit, doc_blocks, doc_to_markdown, log_markdown_edit, merge_markdown,
    with_callout, EditLog, TableWrite,
};
pub use table::merge_tables;
pub use text::{map_offset, MergedChar};

use align::{align_blocks, block_hash, increasing_run};
use text::{merge_text, RichText};

/// Block properties that Markdown can express. Everything else a block carries is
/// invisible to a Markdown author, so its absence is never read as an edit.
pub(crate) const MARKDOWN_PROPS: [&str; 8] = [
    "checked",
    "color",
    "emoji",
    "indent",
    "lang",
    "name",
    "tableData",
    "url",
];

/// A block property with every spelling of "not set" folded into the empty string.
pub(crate) fn prop_value<'a>(b: &'a MdBlock, key: &str) -> &'a str {
    match b.props.get(key).map(String::as_str) {
        None | Some("0" | "false") => "",
        Some(v) => v,
    }
}

/// Text of a merged block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergedText {
    /// Exactly the text of `ours`.
    Ours,
    /// Exactly the text of `theirs`.
    Theirs,
    /// Changed on our side; every character knows its origin.
    Merged(Vec<MergedChar>),
}

/// One block of the merge result, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedBlock {
    /// Index of the matching block in each input.
    pub base: Option<usize>,
    pub ours: Option<usize>,
    pub theirs: Option<usize>,
    pub kind: String,
    pub props: BTreeMap<String, String>,
    pub text: MergedText,
}

impl MergedBlock {
    fn take(block: &MdBlock, text: MergedText) -> Self {
        Self {
            base: None,
            ours: None,
            theirs: None,
            kind: block.kind.clone(),
            props: block.props.clone(),
            text,
        }
    }

    /// Plain text of the block, given the inputs it was merged from.
    pub fn plain_text(&self, ours: &[MdBlock], theirs: &[MdBlock]) -> String {
        match &self.text {
            MergedText::Ours => self.ours.map(|i| ours[i].text.clone()).unwrap_or_default(),
            MergedText::Theirs => self
                .theirs
                .map(|i| theirs[i].text.clone())
                .unwrap_or_default(),
            MergedText::Merged(chars) => chars.iter().map(|c| c.ch).collect(),
        }
    }
}

fn same_content(a: &MdBlock, b: &MdBlock) -> bool {
    a.kind == b.kind
        && a.text == b.text
        && MARKDOWN_PROPS
            .iter()
            .all(|k| prop_value(a, k) == prop_value(b, k))
}

fn merge_block(base: &MdBlock, ours: &MdBlock, theirs: &MdBlock) -> MergedBlock {
    let mut out = MergedBlock::take(theirs, MergedText::Theirs);
    if ours.kind != base.kind {
        out.kind.clone_from(&ours.kind);
    }
    for key in base.props.keys().chain(ours.props.keys()) {
        let (b, o) = (prop_value(base, key), prop_value(ours, key));
        if b == o || o == prop_value(theirs, key) {
            continue;
        }
        let mut value = ours.props.get(key).cloned().unwrap_or_default();
        if key == "tableData" && prop_value(theirs, key) != b {
            value = merge_tables(b, o, prop_value(theirs, key)).unwrap_or(value);
        }
        out.props.insert(key.clone(), value);
    }
    let (b, o) = (RichText::of(base), RichText::of(ours));
    if b != o {
        out.text = MergedText::Merged(merge_text(&b, &o, &RichText::of(theirs)));
    }
    out
}

/// Replays the changes between `base` and `ours` on top of `theirs`.
///
/// * Blocks added on either side are kept; an identical block added at the same
///   place by both is kept once.
/// * A block deleted on one side and edited on the other is kept: an edit is worth
///   more than a deletion made without seeing it.
/// * Text merges per character, properties and marks per key. When both sides
///   changed the same property, `ours` wins.
pub fn merge_blocks(base: &[MdBlock], ours: &[MdBlock], theirs: &[MdBlock]) -> Vec<MergedBlock> {
    merge_aligned(
        base,
        ours,
        theirs,
        &align_blocks(base, ours, true),
        &align_blocks(base, theirs, false),
    )
}

fn merge_aligned(
    base: &[MdBlock],
    ours: &[MdBlock],
    theirs: &[MdBlock],
    b2o: &[Option<usize>],
    b2t: &[Option<usize>],
) -> Vec<MergedBlock> {
    let mut o2b = vec![None; ours.len()];
    let mut t2b = vec![None; theirs.len()];
    for b in 0..base.len() {
        if let Some(o) = b2o[b] {
            o2b[o] = Some(b);
        }
        if let Some(t) = b2t[b] {
            t2b[t] = Some(b);
        }
    }

    // Blocks both sides added at the same place, keyed by the base block before them.
    let mut added: HashMap<(Option<usize>, u64), VecDeque<usize>> = HashMap::new();
    let mut left = None;
    for (t, block) in theirs.iter().enumerate() {
        match t2b[t] {
            Some(b) => left = Some(b),
            None => added
                .entry((left, block_hash(block)))
                .or_default()
                .push_back(t),
        }
    }

    // Which of our blocks changed place relative to each other?
    let matched: Vec<usize> = o2b.iter().flatten().copied().collect();
    let mut stays = increasing_run(&matched).into_iter();

    // Blocks that go right behind block `t` of `theirs` (or first, for `None`).
    let mut behind: HashMap<Option<usize>, Vec<MergedBlock>> = HashMap::new();
    let mut placed: Vec<Option<MergedBlock>> = theirs
        .iter()
        .enumerate()
        .map(|(t, block)| {
            let keep = match t2b[t] {
                None => true,
                Some(b) => b2o[b].is_some() || !same_content(&base[b], block),
            };
            keep.then(|| MergedBlock {
                base: t2b[t],
                theirs: Some(t),
                ..MergedBlock::take(block, MergedText::Theirs)
            })
        })
        .collect();

    let mut anchor = None;
    left = None;
    for (o, block) in ours.iter().enumerate() {
        let Some(b) = o2b[o] else {
            let twin = added
                .get_mut(&(left, block_hash(block)))
                .and_then(VecDeque::pop_front);
            if let Some(m) = twin.and_then(|t| placed[t].as_mut()) {
                m.ours = Some(o);
                anchor = m.theirs;
            } else {
                behind.entry(anchor).or_default().push(MergedBlock {
                    ours: Some(o),
                    ..MergedBlock::take(block, MergedText::Ours)
                });
            }
            continue;
        };
        left = Some(b);
        let in_order = stays.next().unwrap_or(true);
        match b2t[b] {
            Some(t) => {
                let merged = MergedBlock {
                    base: Some(b),
                    ours: Some(o),
                    theirs: Some(t),
                    ..merge_block(&base[b], block, &theirs[t])
                };
                if in_order {
                    placed[t] = Some(merged);
                    anchor = Some(t);
                } else {
                    placed[t] = None;
                    behind.entry(anchor).or_default().push(merged);
                }
            }
            None if !same_content(&base[b], block) => {
                behind.entry(anchor).or_default().push(MergedBlock {
                    base: Some(b),
                    ours: Some(o),
                    ..MergedBlock::take(block, MergedText::Ours)
                });
            }
            None => {}
        }
    }

    let mut out = behind.remove(&None).unwrap_or_default();
    for (t, block) in placed.into_iter().enumerate() {
        out.extend(block);
        out.extend(behind.remove(&Some(t)).into_iter().flatten());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use openlark_ooxml::markdown::parse_markdown;

    fn merged(base: &str, ours: &str, theirs: &str) -> Vec<String> {
        let (o, t) = (parse_markdown(ours), parse_markdown(theirs));
        merge_blocks(&parse_markdown(base), &o, &t)
            .iter()
            .map(|m| m.plain_text(&o, &t))
            .collect()
    }

    #[test]
    fn inserting_a_block_does_not_touch_the_ones_after_it() {
        assert_eq!(
            merged(
                "one\ntwo\nthree",
                "zero\none\ntwo\nthree",
                "one\ntwo edited\nthree"
            ),
            ["zero", "one", "two edited", "three"]
        );
    }

    #[test]
    fn both_sides_adding_blocks_keeps_all_of_them() {
        assert_eq!(
            merged("top\nend", "top\nmine\nend", "top\nyours\nend"),
            ["top", "mine", "yours", "end"]
        );
        assert_eq!(
            merged("top\nend", "top\nsame\nend", "top\nsame\nend"),
            ["top", "same", "end"]
        );
    }

    #[test]
    fn an_edit_beats_a_deletion_on_the_other_side() {
        assert_eq!(
            merged("keep me\nx", "x", "keep me please\nx"),
            ["keep me please", "x"]
        );
        assert_eq!(
            merged("keep me\nx", "keep me please\nx", "x"),
            ["keep me please", "x"]
        );
        assert_eq!(merged("drop me\nx", "x", "drop me\nx"), ["x"]);
        assert_eq!(merged("drop me\nx", "drop me\nx", "x"), ["x"]);
    }

    #[test]
    fn moves_combine_with_remote_edits() {
        assert_eq!(
            merged(
                "first block\nsecond block\nthird block",
                "third block\nfirst block\nsecond block",
                "first block\nsecond block\nthird block, edited"
            ),
            ["third block, edited", "first block", "second block"]
        );
    }

    #[test]
    fn different_cells_of_one_table_both_survive() {
        let base = "| a | b |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |";
        let (b, o, t) = (
            parse_markdown(base),
            parse_markdown(&base.replace("| 1 |", "| 10 |")),
            parse_markdown(&base.replace("| 4 |", "| 40 |")),
        );
        let m = merge_blocks(&b, &o, &t);
        assert_eq!(m.len(), 1);
        assert_eq!(
            m[0].props["tableData"],
            r#"[["a","b"],["10","2"],["3","40"]]"#
        );
    }

    #[test]
    fn random_merges_keep_every_new_word() {
        let mut seed = 7u64;
        let mut rnd = move |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut word = 0;
        for _ in 0..400 {
            let base: Vec<String> = (0..1 + rnd(8))
                .map(|i| format!("alpha{i} beta{i} gamma{i} delta{i}"))
                .collect();
            let mut fresh = Vec::new();
            let mut edit = |lines: &mut Vec<String>| {
                for _ in 0..1 + rnd(4) {
                    word += 1;
                    let w = format!("w{word}w");
                    let at = rnd(lines.len());
                    match rnd(4) {
                        0 => lines.insert(at, w.clone()),
                        1 => lines[at] = format!("{} {w}", lines[at]),
                        2 => lines[at] = format!("{w} {}", lines[at]),
                        _ => {
                            let l = lines.remove(at);
                            let to = rnd(lines.len() + 1);
                            lines.insert(to, l);
                            continue;
                        }
                    }
                    fresh.push(w);
                }
            };
            let (mut ours, mut theirs) = (base.clone(), base.clone());
            edit(&mut ours);
            edit(&mut theirs);
            let out = merged(&base.join("\n"), &ours.join("\n"), &theirs.join("\n")).join("\n");
            for w in &fresh {
                assert_eq!(
                    out.matches(w.as_str()).count(),
                    1,
                    "{w}: {ours:?} {theirs:?}\n{out}"
                );
            }
            for i in 0..base.len() {
                assert_eq!(
                    out.matches(&format!("beta{i}")).count(),
                    1,
                    "{ours:?} {theirs:?}\n{out}"
                );
            }
        }
    }
}
