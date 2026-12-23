//! Character-level three-way merge of one block's text and inline marks.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use openlark_ooxml::markdown::MdBlock;

use super::align::lcs_pairs;

pub(crate) type Marks = Arc<BTreeMap<String, String>>;

/// One character of a merged block and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedChar {
    pub ch: char,
    pub(crate) marks: Marks,
    /// Index in our text, if the character is there.
    pub ours: Option<usize>,
    /// Index in their text, if the character is there.
    pub theirs: Option<usize>,
}

/// Text split into characters that share their mark sets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RichText {
    pub chars: Vec<char>,
    pub marks: Vec<Marks>,
}

impl RichText {
    pub fn of(block: &MdBlock) -> Self {
        let mut out = Self::default();
        if block.spans.is_empty() {
            out.chars = block.text.chars().collect();
            out.marks = vec![Marks::default(); out.chars.len()];
            return out;
        }
        for span in &block.spans {
            let marks = Arc::new(span.marks.clone());
            for ch in span.text.chars() {
                out.chars.push(ch);
                out.marks.push(Arc::clone(&marks));
            }
        }
        out
    }
}

fn is_word(c: char) -> bool {
    // Scripts written without spaces are compared character by character.
    c.is_alphanumeric() && (c as u32) < 0x2E80
}

/// Splits text into words, single symbols, and single CJK characters.
pub(crate) fn tokenize(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_word = false;
    for (i, c) in s.char_indices() {
        let word = is_word(c);
        if i > start && !(in_word && word) {
            out.push(&s[start..i]);
            start = i;
        }
        in_word = word;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// For a pure insertion or deletion of `longer[at..at + len]`, moves the change
/// left to where it starts and ends between words. "one [two ]three" and
/// "one t[wo t]hree" give the same text but combine differently with other edits.
fn snap_to_words(longer: &[char], at: usize, len: usize) -> usize {
    let clean =
        |i: usize| i == 0 || i == longer.len() || !is_word(longer[i - 1]) || !is_word(longer[i]);
    let mut p = at;
    loop {
        if clean(p) && clean(p + len) {
            return p;
        }
        if p == 0 || longer[p - 1] != longer[p + len - 1] {
            return at;
        }
        p -= 1;
    }
}

/// Lengths of the common prefix and of the common suffix behind it.
pub(crate) fn common_affixes(a: &[char], b: &[char]) -> (usize, usize) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (prefix, suffix)
}

/// [`common_affixes`] shortened to whole words. Otherwise the last letter of one
/// word could pass for the last letter of an unrelated one.
pub(crate) fn common_word_affixes(a: &[char], b: &[char]) -> (usize, usize) {
    let (mut prefix, mut suffix) = common_affixes(a, b);
    let word = |s: &[char], i: usize| s.get(i).copied().is_some_and(is_word);
    while prefix > 0 && word(a, prefix - 1) && (word(a, prefix) || word(b, prefix)) {
        prefix -= 1;
    }
    while suffix > 0 && word(a, a.len() - suffix) {
        let before = |s: &[char]| s.len() > suffix && word(s, s.len() - suffix - 1);
        if !before(a) && !before(b) {
            break;
        }
        suffix -= 1;
    }
    (prefix, suffix)
}

/// Where a caret at character `at` of `from` belongs in `to`: behind the character
/// it follows, or the closest one before that still exists.
pub fn map_offset(from: &str, to: &str, at: usize) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (from.chars().collect(), to.chars().collect());
    let map = align_chars(&a, &b);
    let kept = map[..at.min(a.len())].iter().rev().find_map(|m| *m);
    kept.map_or(0, |i| i + 1)
}

/// Maps every character of `a` to the same character in `b`, if it survived.
fn align_chars(a: &[char], b: &[char]) -> Vec<Option<usize>> {
    let mut map = vec![None; a.len()];
    let link_affixes = |map: &mut [Option<usize>], a: Range<usize>, b: Range<usize>, p, s| {
        for d in 0..p {
            map[a.start + d] = Some(b.start + d);
        }
        for d in 1..=s {
            map[a.end - d] = Some(b.end - d);
        }
    };
    let (all_a, all_b) = (0..a.len(), 0..b.len());
    let (mut prefix, mut suffix) = common_affixes(a, b);
    if prefix + suffix == a.len().min(b.len()) {
        // Pure insertion or deletion, for example while typing.
        let (longer, gap) = if a.len() > b.len() {
            (a, a.len() - b.len())
        } else {
            (b, b.len() - a.len())
        };
        if gap > 0 {
            let p = snap_to_words(longer, prefix, gap);
            suffix += prefix - p;
            prefix = p;
        }
        link_affixes(&mut map, all_a, all_b, prefix, suffix);
        return map;
    }
    (prefix, suffix) = common_word_affixes(a, b);
    link_affixes(&mut map, all_a, all_b, prefix, suffix);

    let mid_a: String = a[prefix..a.len() - suffix].iter().collect();
    let mid_b: String = b[prefix..b.len() - suffix].iter().collect();
    let (ta, tb) = (tokenize(&mid_a), tokenize(&mid_b));
    let starts = |tokens: &[&str]| -> Vec<usize> {
        let mut at = prefix;
        let mut out = vec![at];
        for t in tokens {
            at += t.chars().count();
            out.push(at);
        }
        out
    };
    let (sa, sb) = (starts(&ta), starts(&tb));
    let (mut pi, mut pj) = (0, 0);
    for (i, j) in lcs_pairs(&ta, &tb)
        .into_iter()
        .chain([(ta.len(), tb.len())])
    {
        if i > pi && j > pj {
            // Words turned into others: keep the letters if it is a correction.
            let (ra, rb) = (sa[pi]..sa[i], sb[pj]..sb[j]);
            let (p, s) = common_affixes(&a[ra.clone()], &b[rb.clone()]);
            if 2 * (p + s) >= ra.len().min(rb.len()) {
                link_affixes(&mut map, ra, rb, p, s);
            }
        }
        if i < ta.len() {
            link_affixes(
                &mut map,
                sa[i]..sa[i + 1],
                sb[j]..sb[j + 1],
                sa[i + 1] - sa[i],
                0,
            );
        }
        (pi, pj) = (i + 1, j + 1);
    }
    map
}

fn invert(map: &[Option<usize>], len: usize) -> Vec<Option<usize>> {
    let mut out = vec![None; len];
    for (i, m) in map.iter().enumerate() {
        if let Some(j) = *m {
            out[j] = Some(i);
        }
    }
    out
}

fn merge_marks(base: &Marks, ours: &Marks, theirs: &Marks) -> Marks {
    if base == ours || ours == theirs {
        return Arc::clone(theirs);
    }
    let mut out = (**theirs).clone();
    for key in base.keys().chain(ours.keys()) {
        if base.get(key) != ours.get(key) {
            match ours.get(key) {
                Some(v) => out.insert(key.clone(), v.clone()),
                None => out.remove(key),
            };
        }
    }
    Arc::new(out)
}

/// Applies our changes since `base` on top of `theirs`.
///
/// Text inserted by either side is always kept; text deleted by either side is
/// gone. Our insertions stay attached to the character they were typed after.
pub(crate) fn merge_text(base: &RichText, ours: &RichText, theirs: &RichText) -> Vec<MergedChar> {
    let b2o = align_chars(&base.chars, &ours.chars);
    let b2t = align_chars(&base.chars, &theirs.chars);
    let o2b = invert(&b2o, ours.chars.len());
    let t2b = invert(&b2t, theirs.chars.len());

    // Our insertions, grouped by the slot in `theirs` they go into: slot 0 is the
    // start of the text and slot `t + 1` follows character `t`.
    let mut slots: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    // Characters both sides inserted; ours is represented by theirs.
    let mut same: BTreeMap<usize, usize> = BTreeMap::new();
    let mut left: Option<usize> = None;
    let mut o = 0;
    while o < ours.chars.len() {
        if let Some(b) = o2b[o] {
            left = Some(b);
            o += 1;
            continue;
        }
        let start = o;
        while o < ours.chars.len() && o2b[o].is_none() {
            o += 1;
        }
        let slot = left
            .and_then(|l| b2t[..=l].iter().rev().find_map(|t| *t))
            .map_or(0, |t| t + 1);
        let theirs_run = t2b[slot..].iter().take_while(|b| b.is_none()).count();
        let run = &ours.chars[start..o];
        let other = &theirs.chars[slot..slot + theirs_run];
        let next = left.map_or(0, |l| l + 1);
        let both_replaced = next < base.chars.len() && b2o[next].is_none() && b2t[next].is_none();
        // Two people fixing the same word the same way should not double it, and
        // neither should a space both sides put at the same spot.
        let blank = |r: &[char]| r.iter().all(|c| c.is_whitespace());
        let shared = if both_replaced && run == other {
            run.len()
        } else if blank(run) || blank(other) {
            run.iter().zip(other).take_while(|(x, y)| x == y).count()
        } else {
            0
        };
        for d in 0..shared {
            same.insert(slot + d, start + d);
        }
        slots
            .entry(slot + shared)
            .or_default()
            .extend(start + shared..o);
    }

    let mut out = Vec::with_capacity(theirs.chars.len() + ours.chars.len());
    let emit = |slot: usize, out: &mut Vec<MergedChar>| {
        for &i in slots.get(&slot).into_iter().flatten() {
            out.push(MergedChar {
                ch: ours.chars[i],
                marks: Arc::clone(&ours.marks[i]),
                ours: Some(i),
                theirs: None,
            });
        }
    };
    emit(0, &mut out);
    for t in 0..theirs.chars.len() {
        let from_ours = t2b[t].map_or(same.get(&t).copied(), |b| b2o[b]);
        if t2b[t].is_none() || from_ours.is_some() {
            let marks = match (t2b[t], from_ours) {
                (Some(b), Some(i)) => merge_marks(&base.marks[b], &ours.marks[i], &theirs.marks[t]),
                _ => Arc::clone(&theirs.marks[t]),
            };
            out.push(MergedChar {
                ch: theirs.chars[t],
                marks,
                ours: from_ours,
                theirs: Some(t),
            });
        }
        emit(t + 1, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(base: &str, ours: &str, theirs: &str) -> String {
        let rich = |s: &str| RichText::of(&MdBlock::plain("paragraph", s));
        merge_text(&rich(base), &rich(ours), &rich(theirs))
            .iter()
            .map(|c| c.ch)
            .collect()
    }

    #[test]
    fn keeps_both_sides_of_a_text_edit() {
        assert_eq!(
            merge("the cat sat", "the big cat sat", "the cat sat down"),
            "the big cat sat down"
        );
        assert_eq!(
            merge("你好世界", "你好，世界", "你好世界！"),
            "你好，世界！"
        );
        assert_eq!(merge("hello", "", "hello world"), " world");
        assert_eq!(merge("", "ours", "theirs"), "ourstheirs");
        assert_eq!(
            merge("one two three", "one three", "one two 2 three"),
            "one 2 three"
        );
    }

    #[test]
    fn typing_continues_after_its_own_text() {
        // `theirs` already holds "1" typed by us and an "X" we have not seen.
        assert_eq!(merge("a1b", "a12b", "a1Xb"), "a12Xb");
    }

    #[test]
    fn identical_changes_are_not_doubled() {
        assert_eq!(merge("a wrld b", "a world b", "a wrld! b"), "a world! b");
        assert_eq!(
            merge("a gamma1", "a gamma1 x5", "a gamma1 x21"),
            "a gamma1 x5 x21"
        );
        assert_eq!(
            merge("gamma1", "gamma1 x5", "y4 gamma1 x21"),
            "y4 gamma1 x5 x21"
        );
        assert_eq!(merge("a wrold b", "a world b", "a world b"), "a world b");
        assert_eq!(merge("hello", "hello w", "hello "), "hello w");
        assert_eq!(merge("a teh b", "a the b", "a the b"), "a the b");
    }

    #[test]
    fn tokens_split_words_symbols_and_cjk() {
        assert_eq!(
            tokenize("ab1, 你好x"),
            vec!["ab1", ",", " ", "你", "好", "x"]
        );
        assert!(tokenize("").is_empty());
    }
}
