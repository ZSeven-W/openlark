//! Markdown edits replayed onto a live CRDT document.

use openlark_collab::{Doc, Op, ROOT};
use openlark_core::doc_merge::{apply_markdown_edit, doc_blocks, doc_to_markdown};

fn doc_from(md: &str) -> Doc {
    let mut doc = Doc::new(1).unwrap();
    apply_markdown_edit(&mut doc, None, md).unwrap();
    doc
}

fn fork(doc: &mut Doc, client: u64) -> Doc {
    Doc::from_state(client, &doc.encode_state().unwrap()).unwrap()
}

fn deliver(ops: &[Op], to: &mut Doc) {
    for op in ops {
        to.apply(op.clone()).unwrap();
    }
}

#[test]
fn an_edit_without_a_base_reproduces_the_markdown() {
    let md = "# Title\nplain **bold** and [link](https://a.b)\n- [x] done\n  - nested\n> [!CALLOUT emoji=🔥 color=red] hot\n```rust\nfn a() {}\n\nfn b() {}\n```\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n\n---\n1. one\n2. two\n![pic](https://a.b/c.png)\n$$x^2$$\nlast\n";
    let mut doc = doc_from(md);
    assert_eq!(doc_to_markdown(&mut doc), md);
    // Shrinking and rewriting converges on the new text as well.
    for next in ["# Title\nlast\n", "", "other\n# Title\n", md] {
        apply_markdown_edit(&mut doc, None, next).unwrap();
        assert_eq!(doc_to_markdown(&mut doc), next);
        assert!(apply_markdown_edit(&mut doc, None, next)
            .unwrap()
            .is_empty());
    }
}

#[test]
fn inserting_a_block_on_top_emits_only_that_block() {
    let base = "one\ntwo\nthree\n";
    let mut doc = doc_from(base);
    let before: Vec<_> = doc_blocks(&mut doc).iter().map(|b| b.0).collect();
    let ops = apply_markdown_edit(&mut doc, Some(base), "zero\none\ntwo\nthree\n").unwrap();
    assert_eq!(ops.len(), 2, "{ops:?}");
    let after: Vec<_> = doc_blocks(&mut doc).iter().map(|b| b.0).collect();
    assert_eq!(after[1..], before[..]);
}

#[test]
fn an_edit_made_against_an_old_version_keeps_newer_remote_content() {
    let base = "intro\nbody text\nend\n";
    let mut doc = doc_from(base);
    let mut remote = fork(&mut doc, 9);
    let ops = apply_markdown_edit(
        &mut remote,
        Some(base),
        "intro by them\nbody text\nadded by them\nend\n",
    )
    .unwrap();
    deliver(&ops, &mut doc);
    // Our editor has not shown any of that yet.
    apply_markdown_edit(&mut doc, Some(base), "my intro\nbody text now\nend\n").unwrap();
    assert_eq!(
        doc_to_markdown(&mut doc),
        "my intro by them\nbody text now\nadded by them\nend\n"
    );
}

#[test]
fn formatting_and_unknown_attributes_survive_a_text_edit() {
    let mut doc = doc_from("plain **bold** text\n");
    let id = doc_blocks(&mut doc)[0].0;
    doc.format(id, 0, 5, "color", Some("red"), None).unwrap();
    doc.set_prop(id, "align", "center").unwrap();
    let base = doc_to_markdown(&mut doc);
    apply_markdown_edit(&mut doc, Some(&base), "pl_ain **bolder** text *x*\n").unwrap();
    let (_, _, block) = doc_blocks(&mut doc).remove(0);
    assert_eq!(block.text, "pl_ain bolder text x");
    assert_eq!(block.props.get("align").map(String::as_str), Some("center"));
    let marks: Vec<(String, Vec<String>)> = block
        .spans
        .iter()
        .map(|s| (s.text.clone(), s.marks.keys().cloned().collect()))
        .collect();
    let m = |t: &str, k: &[&str]| (t.to_string(), k.iter().map(|s| s.to_string()).collect());
    assert_eq!(
        marks,
        vec![
            m("pl_ain", &["color"]),
            m(" ", &[]),
            m("bolder", &["bold"]),
            m(" text ", &[]),
            m("x", &["italic"]),
        ]
    );
}

#[test]
fn changing_a_block_kind_keeps_its_identity_and_text() {
    let mut doc = doc_from("hello\nworld\n");
    let mut remote = fork(&mut doc, 9);
    let id = doc_blocks(&mut doc)[0].0;
    let theirs = remote.insert_text(id, 5, " there").unwrap().unwrap();
    apply_markdown_edit(&mut doc, Some("hello\nworld\n"), "# hello\nworld\n").unwrap();
    deliver(&[theirs], &mut doc);
    assert_eq!(doc_to_markdown(&mut doc), "# hello there\nworld\n");
}

#[test]
fn nested_children_survive_when_their_parent_is_removed() {
    let mut doc = Doc::new(1).unwrap();
    let parent = doc.create_block("paragraph", ROOT, 0).unwrap().id();
    doc.insert_text(parent, 0, "parent").unwrap();
    let child = doc.create_block("paragraph", parent, 0).unwrap().id();
    doc.insert_text(child, 0, "child").unwrap();
    let tail = doc.create_block("paragraph", ROOT, 1).unwrap().id();
    doc.insert_text(tail, 0, "tail").unwrap();
    apply_markdown_edit(&mut doc, None, "child\nnew\ntail\n").unwrap();
    assert_eq!(doc_to_markdown(&mut doc), "child\nnew\ntail\n");
    assert!(doc.has_block(child));
}

/// Two editors and a server exchange Markdown edits that are always made against
/// what each editor last saw. Every word typed must reach everybody exactly once.
#[test]
fn random_markdown_sessions_converge_without_losing_words() {
    let mut seed = 0x5eed_u64;
    let mut rnd = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    for round in 0..150 {
        let start: String = (0..4)
            .map(|i| format!("alpha{i} beta{i} gamma{i} delta{i}\n"))
            .collect();
        let mut server = doc_from(&start);
        let mut docs = [fork(&mut server, 11), fork(&mut server, 12)];
        let mut shown = [start.clone(), start.clone()];
        let mut typed = Vec::new();
        for step in 0..12 {
            let mut outbox: [Vec<Op>; 2] = Default::default();
            for who in 0..2 {
                for _ in 0..1 + rnd(3) {
                    let mut lines: Vec<String> = shown[who].lines().map(str::to_owned).collect();
                    let word = format!("w{round}x{step}x{who}x{}", typed.len());
                    let at = rnd(lines.len().max(1));
                    match rnd(4) {
                        0 | 1 if !lines.is_empty() => {
                            let l = lines[at].clone();
                            let cut = l
                                .char_indices()
                                .map(|c| c.0)
                                .filter(|&i| l[i..].starts_with(' '))
                                .nth(rnd(2))
                                .unwrap_or(l.len());
                            lines[at] = format!("{} {word}{}", &l[..cut], &l[cut..]);
                            typed.push(word);
                        }
                        2 if lines.len() > 1 => {
                            let l = lines.remove(at);
                            lines.insert(rnd(lines.len() + 1), l);
                        }
                        _ => {
                            lines.insert(at.min(lines.len()), word.clone());
                            typed.push(word);
                        }
                    }
                    let next: String = lines.iter().map(|l| format!("{l}\n")).collect();
                    // `shown` can be older than the document itself.
                    let ops =
                        apply_markdown_edit(&mut docs[who], Some(&shown[who]), &next).unwrap();
                    outbox[who].extend(ops);
                    shown[who] = next;
                }
            }
            for who in 0..2 {
                deliver(&outbox[who], &mut docs[1 - who]);
                deliver(&outbox[who], &mut server);
                if rnd(3) > 0 {
                    shown[who] = doc_to_markdown(&mut docs[who]);
                }
            }
        }
        let text = doc_to_markdown(&mut server);
        assert_eq!(doc_to_markdown(&mut docs[0]), text);
        assert_eq!(doc_to_markdown(&mut docs[1]), text);
        for w in &typed {
            let n = text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|t| t == w)
                .count();
            assert_eq!(n, 1, "round {round}: {w}\n{text}");
        }
    }
}

#[test]
fn both_sides_growing_the_same_paragraph_keep_their_words() {
    let base = "alpha0 beta0 gamma0\nalpha1 beta1 gamma1\nalpha2 beta2 gamma2\n";
    let ours = "w17x1\nw17x18\nw17x27\nalpha0 beta0 gamma0\nw17x2\nw17x12\nw17x25\nalpha1 beta1 gamma1 w17x5\nalpha2 beta2 gamma2\n";
    let mut doc = doc_from("w17x9\nalpha0 beta0 gamma0\nw17x10\nw17x8 w17x7\nw17x4 w17x0 alpha1 beta1 gamma1 w17x21\nw17x16\nw17x6 w17x15 w17x14 alpha2 beta2 gamma2 w17x20\n");
    apply_markdown_edit(&mut doc, Some(base), ours).unwrap();
    let text = doc_to_markdown(&mut doc);
    assert!(
        text.contains("w17x4 w17x0 alpha1 beta1 gamma1 w17x5 w17x21\n"),
        "{text}"
    );
}
