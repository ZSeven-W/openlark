//! Sequence alignment used by the three-way merge.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use openlark_ooxml::markdown::MdBlock;

use super::prop_value;
use super::text::{common_affixes, common_word_affixes};

/// Largest dynamic-programming table (in cells) used before falling back to anchors.
const MAX_DP_CELLS: usize = 1_000_000;
/// Largest gap (in block pairs) that is matched by similarity exhaustively.
const MAX_SIMILARITY_PAIRS: usize = 4096;
/// Two blocks at or above this similarity are treated as the same edited block.
const SAME_BLOCK: f64 = 0.5;

/// Longest common subsequence of `a` and `b` as increasing index pairs.
///
/// Exact for small inputs. Large inputs are first split at elements that are
/// unique on both sides, so the cost stays close to linear.
pub(crate) fn lcs_pairs<T: Eq + Hash>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    lcs_into(a, b, 0, 0, &mut out);
    out
}

fn lcs_into<T: Eq + Hash>(
    a: &[T],
    b: &[T],
    a_off: usize,
    b_off: usize,
    out: &mut Vec<(usize, usize)>,
) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    out.extend((0..prefix).map(|i| (a_off + i, b_off + i)));
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let (a_off, b_off) = (a_off + prefix, b_off + prefix);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    if !ma.is_empty() && !mb.is_empty() {
        if ma.len().saturating_mul(mb.len()) <= MAX_DP_CELLS {
            lcs_dp(ma, mb, a_off, b_off, out);
        } else {
            let (mut pa, mut pb) = (0, 0);
            for (i, j) in unique_anchors(ma, mb) {
                lcs_into(&ma[pa..i], &mb[pb..j], a_off + pa, b_off + pb, out);
                out.push((a_off + i, b_off + j));
                (pa, pb) = (i + 1, j + 1);
            }
            if pa > 0 {
                lcs_into(&ma[pa..], &mb[pb..], a_off + pa, b_off + pb, out);
            }
        }
    }
    out.extend((0..suffix).map(|i| (a_off + ma.len() + i, b_off + mb.len() + i)));
}

fn lcs_dp<T: Eq>(a: &[T], b: &[T], a_off: usize, b_off: usize, out: &mut Vec<(usize, usize)>) {
    let w = b.len() + 1;
    let mut best = vec![0u32; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * w + j] = if a[i] == b[j] {
                best[(i + 1) * w + j + 1] + 1
            } else {
                best[(i + 1) * w + j].max(best[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.push((a_off + i, b_off + j));
            i += 1;
            j += 1;
        } else if best[(i + 1) * w + j] >= best[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Elements occurring exactly once on each side, reduced to an increasing run.
fn unique_anchors<T: Eq + Hash>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let mut seen: HashMap<&T, (usize, usize, usize, usize)> = HashMap::new();
    for (i, x) in a.iter().enumerate() {
        let e = seen.entry(x).or_default();
        e.0 += 1;
        e.1 = i;
    }
    for (j, y) in b.iter().enumerate() {
        if let Some(e) = seen.get_mut(y) {
            e.2 += 1;
            e.3 = j;
        }
    }
    let mut pairs: Vec<(usize, usize)> = seen
        .into_values()
        .filter(|&(ca, _, cb, _)| ca == 1 && cb == 1)
        .map(|(_, i, _, j)| (i, j))
        .collect();
    pairs.sort_unstable();
    let targets: Vec<usize> = pairs.iter().map(|&(_, j)| j).collect();
    let keep = increasing_run(&targets);
    pairs
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
}

/// Marks a longest strictly increasing subsequence of `seq`.
pub(crate) fn increasing_run(seq: &[usize]) -> Vec<bool> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; seq.len()];
    for (i, &v) in seq.iter().enumerate() {
        let at = tails.partition_point(|&t| seq[t] < v);
        if at > 0 {
            prev[i] = tails[at - 1];
        }
        if at == tails.len() {
            tails.push(i);
        } else {
            tails[at] = i;
        }
    }
    let mut keep = vec![false; seq.len()];
    let mut cur = tails.last().copied().unwrap_or(usize::MAX);
    while cur != usize::MAX {
        keep[cur] = true;
        cur = prev[cur];
    }
    keep
}

/// Identity of a block's Markdown-visible content, ignoring inline marks.
pub(crate) fn block_hash(b: &MdBlock) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    b.kind.hash(&mut h);
    b.text.hash(&mut h);
    for key in super::MARKDOWN_PROPS {
        prop_value(b, key).hash(&mut h);
    }
    h.finish()
}

fn is_blank(b: &MdBlock) -> bool {
    b.text.is_empty() && prop_value(b, "tableData").is_empty() && prop_value(b, "url").is_empty()
}

fn words(s: &str) -> HashMap<&str, usize> {
    let mut out: HashMap<&str, usize> = HashMap::new();
    for t in super::text::tokenize(s) {
        if t.chars().any(char::is_alphanumeric) {
            *out.entry(t).or_default() += 1;
        }
    }
    out
}

/// How much of two blocks' content is shared, from 0 to 1.
pub(crate) fn similarity(a: &MdBlock, b: &MdBlock) -> f64 {
    let content = |m: &MdBlock| {
        [
            m.text.as_str(),
            prop_value(m, "tableData"),
            prop_value(m, "url"),
        ]
        .concat()
    };
    let (ta, tb) = (content(a), content(b));
    let kind = if a.kind == b.kind { 1.0 } else { 0.9 };
    if ta == tb {
        return kind;
    }
    let (ca, cb): (Vec<char>, Vec<char>) = (ta.chars().collect(), tb.chars().collect());
    let total = ca.len() + cb.len();
    let (prefix, suffix) = common_word_affixes(&ca, &cb);
    let mid = |c: &[char]| c[prefix..c.len() - suffix].iter().collect::<String>();
    let (ma, mb) = (mid(&ca), mid(&cb));
    let (wa, wb) = (words(&ma), words(&mb));
    let shared: usize = wa
        .iter()
        .map(|(w, n)| w.chars().count() * n.min(wb.get(w).unwrap_or(&0)))
        .sum();
    let (p, s) = common_affixes(&ca, &cb);
    let common = (prefix + suffix + shared).max(p + s) as f64;
    // A short paragraph that grew a lot is still the same paragraph.
    let grown = if common >= 4.0 {
        0.7 * common / ca.len().min(cb.len()) as f64
    } else {
        0.0
    };
    kind * grown.max(2.0 * common / total as f64)
}

/// Maps every base block to its counterpart in `other`.
///
/// Equal blocks are matched first, then edited ones by similarity, then moved
/// ones wherever they went. `rewrites` also pairs a completely rewritten block
/// with its replacement when the position leaves no doubt.
pub(crate) fn align_blocks(
    base: &[MdBlock],
    other: &[MdBlock],
    rewrites: bool,
) -> Vec<Option<usize>> {
    let hb: Vec<u64> = base.iter().map(block_hash).collect();
    let ho: Vec<u64> = other.iter().map(block_hash).collect();
    let mut map = vec![None; base.len()];
    let mut used = vec![false; other.len()];
    let link = |map: &mut Vec<Option<usize>>, used: &mut Vec<bool>, i: usize, j: usize| {
        map[i] = Some(j);
        used[j] = true;
    };
    let equal = lcs_pairs(&hb, &ho);
    let (mut pi, mut pj) = (0, 0);
    let mut gaps = Vec::new();
    for &(i, j) in equal.iter().chain([&(base.len(), other.len())]) {
        if i > pi && j > pj {
            gaps.push((pi..i, pj..j));
        }
        if i < base.len() {
            link(&mut map, &mut used, i, j);
        }
        (pi, pj) = (i + 1, j + 1);
    }
    for (bi, oj) in gaps {
        let similar = similar_pairs(&base[bi.clone()], &other[oj.clone()]);
        for (i, j) in similar {
            link(&mut map, &mut used, bi.start + i, oj.start + j);
        }
    }
    let mut free: HashMap<u64, Vec<usize>> = HashMap::new();
    for j in (0..other.len()).rev() {
        if !used[j] && !is_blank(&other[j]) {
            free.entry(ho[j]).or_default().push(j);
        }
    }
    for (i, slot) in map.iter_mut().enumerate() {
        if slot.is_none() {
            *slot = free.get_mut(&hb[i]).and_then(Vec::pop);
            if let Some(j) = *slot {
                used[j] = true;
            }
        }
    }
    // Moved and edited at once.
    let left: Vec<usize> = (0..base.len()).filter(|&i| map[i].is_none()).collect();
    let right: Vec<usize> = (0..other.len()).filter(|&j| !used[j]).collect();
    if left.len().saturating_mul(right.len()) <= MAX_SIMILARITY_PAIRS {
        let mut scored: Vec<(f64, usize, usize)> = Vec::new();
        for &i in &left {
            for &j in &right {
                let s = similarity(&base[i], &other[j]);
                if s >= SAME_BLOCK && !is_blank(&base[i]) {
                    scored.push((s, i, j));
                }
            }
        }
        scored.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
        for (_, i, j) in scored {
            if map[i].is_none() && !used[j] {
                link(&mut map, &mut used, i, j);
            }
        }
    }
    if rewrites {
        pair_rewrites(base, other, &mut map, &mut used);
    }
    map
}

/// Pairs runs of leftover blocks that sit between the same two neighbours.
fn pair_rewrites(
    base: &[MdBlock],
    other: &[MdBlock],
    map: &mut [Option<usize>],
    used: &mut [bool],
) {
    let mut i = 0;
    while i < base.len() {
        if map[i].is_some() {
            i += 1;
            continue;
        }
        let len = map[i..].iter().take_while(|m| m.is_none()).count();
        let from = i.checked_sub(1).and_then(|p| map[p]).map_or(0, |o| o + 1);
        let free = used[from..].iter().take_while(|u| !**u).count();
        let end = map.get(i + len).copied().flatten().unwrap_or(other.len());
        if free == len && from + len == end {
            for d in 0..len {
                if base[i + d].kind == other[from + d].kind {
                    map[i + d] = Some(from + d);
                    used[from + d] = true;
                }
            }
        }
        i += len;
    }
}

fn similar_pairs(a: &[MdBlock], b: &[MdBlock]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if a.len().saturating_mul(b.len()) > MAX_SIMILARITY_PAIRS {
        // Large rewrites: look a few blocks ahead instead of scoring every pair.
        let mut from = 0;
        for (i, x) in a.iter().enumerate() {
            let window = from..(from + 8).min(b.len());
            if let Some(j) = window
                .into_iter()
                .find(|&j| similarity(x, &b[j]) >= SAME_BLOCK)
            {
                out.push((i, j));
                from = j + 1;
            }
        }
        return out;
    }
    let w = b.len() + 1;
    let mut best = vec![0.0f64; (a.len() + 1) * w];
    let mut score = vec![0.0f64; a.len() * b.len()];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let s = similarity(&a[i], &b[j]);
            let s = if s >= SAME_BLOCK { s } else { 0.0 };
            score[i * b.len() + j] = s;
            let skip = best[(i + 1) * w + j].max(best[i * w + j + 1]);
            best[i * w + j] = skip.max(if s > 0.0 {
                s + best[(i + 1) * w + j + 1]
            } else {
                0.0
            });
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let s = score[i * b.len() + j];
        if s > 0.0 && best[i * w + j] <= s + best[(i + 1) * w + j + 1] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if best[(i + 1) * w + j] >= best[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcs_handles_edits_on_both_ends_and_large_inputs() {
        let pairs = lcs_pairs(b"xabcy", b"abzc");
        assert_eq!(pairs, vec![(1, 0), (2, 1), (3, 3)]);
        // Big enough to leave the dynamic-programming path.
        let a: Vec<u32> = (0..5000).collect();
        let mut b: Vec<u32> = a.iter().copied().filter(|n| n % 7 != 0).collect();
        b.insert(0, 90_000);
        b.push(90_001);
        assert_eq!(lcs_pairs(&a, &b).len(), b.len() - 2);
    }

    #[test]
    fn increasing_run_keeps_the_longest_order() {
        assert_eq!(increasing_run(&[3, 0, 1, 2]), vec![false, true, true, true]);
        assert!(increasing_run(&[]).is_empty());
    }

    #[test]
    fn blocks_are_matched_when_edited_and_when_moved() {
        let p = |t: &str| MdBlock::plain("paragraph", t);
        let base = [p("alpha one"), p("beta two"), p("gamma three")];
        let other = [p("gamma three"), p("new"), p("alpha one!"), p("beta two")];
        assert_eq!(
            align_blocks(&base, &other, false),
            vec![Some(2), Some(3), Some(0)]
        );
    }
}
