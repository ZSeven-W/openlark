//! Group obvious filename revisions only within the same folder. Dates, bare
//! numbers and arbitrary names never imply permission to overwrite a document.
use super::convert::Content;
use super::*;
use regex::Regex;
use std::sync::OnceLock;

pub(super) fn family(path: &str) -> String {
    static SUFFIX: OnceLock<Regex> = OnceLock::new();
    let pattern=SUFFIX.get_or_init(||Regex::new(r"(?i)(?:[ _.-]+(?:v(?:er)?\d+(?:\.\d+)*|final|copy|定稿|副本|修订版)|[ _.-]*[(（]\d+[)）])$").unwrap());
    let (dir, name) = split(path);
    let reduced = pattern.replace(name, "");
    let stem = if reduced.is_empty() { name } else { &reduced };
    format!("{dir}/{stem}").to_lowercase()
}

enum Body<'a> {
    Note(&'a str),
    Sheet(&'a SheetWorkbook),
    Deck(&'a SlideDeck),
    Board(&'a WhiteboardDoc),
    Asset,
}

impl<'a> Body<'a> {
    fn live(s: &'a WorkspaceSnapshot, id: u64) -> Self {
        if let Some(v) = s.doc_contents.iter().find(|x| x.doc_id == id) {
            return Self::Note(&v.markdown);
        }
        if let Some(v) = s.sheets.iter().find(|x| x.doc_id == id) {
            return Self::Sheet(v);
        }
        if let Some(v) = s.slides.iter().find(|x| x.doc_id == id) {
            return Self::Deck(v);
        }
        if let Some(v) = s.boards.iter().find(|x| x.doc_id == id) {
            return Self::Board(v);
        }
        Self::Asset
    }
    fn incoming(c: &'a Content) -> Self {
        match c {
            Content::Note(t) => Self::Note(t),
            Content::Sheet(b) => Self::Sheet(b),
            Content::Slides(d) => Self::Deck(d),
            Content::Board(b) => Self::Board(b),
            Content::Asset => Self::Asset,
        }
    }
}

fn show(a: Option<&str>) -> String {
    a.unwrap_or("—").chars().take(120).collect()
}
fn first<'a>(
    mut a: impl Iterator<Item = &'a str>,
    mut b: impl Iterator<Item = &'a str>,
) -> (String, String) {
    loop {
        let pair = (a.next(), b.next());
        if pair.0 != pair.1 {
            return (show(pair.0), show(pair.1));
        }
        if pair.0.is_none() {
            return ("=".into(), "=".into());
        }
    }
}

fn difference(a: Body<'_>, b: Body<'_>) -> (String, String) {
    match (a, b) {
        (Body::Note(a), Body::Note(b)) => first(a.lines(), b.lines()),
        (Body::Sheet(a), Body::Sheet(b)) => {
            let mut left = a.sheets.iter().flat_map(|sheet| {
                sheet
                    .cells
                    .iter()
                    .map(move |cell| (&sheet.title, &cell.a1, &cell.raw))
            });
            let mut right = b.sheets.iter().flat_map(|sheet| {
                sheet
                    .cells
                    .iter()
                    .map(move |cell| (&sheet.title, &cell.a1, &cell.raw))
            });
            let describe = |item: Option<(&String, &String, &String)>| {
                item.map(|(name, cell, value)| format!("{name}!{cell} · {}", show(Some(value))))
                    .unwrap_or_else(|| "—".into())
            };
            loop {
                let pair = (left.next(), right.next());
                if pair.0 != pair.1 {
                    break (describe(pair.0), describe(pair.1));
                }
                if pair.0.is_none() {
                    break ("=".into(), "=".into());
                }
            }
        }
        (Body::Deck(a), Body::Deck(b)) => {
            fn lines(d: &SlideDeck) -> impl Iterator<Item = &str> {
                d.pages.iter().flat_map(|p| {
                    std::iter::once(p.title.as_str())
                        .chain(p.bullets.iter().map(String::as_str))
                        .chain(p.elements.iter().map(|e| e.body.as_str()))
                })
            }
            first(lines(a), lines(b))
        }
        (Body::Board(a), Body::Board(b)) => first(
            a.nodes.iter().map(|n| n.label.as_str()),
            b.nodes.iter().map(|n| n.label.as_str()),
        ),
        _ => ("—".into(), "—".into()),
    }
}

pub(super) fn compare(
    current: &WorkspaceSnapshot,
    previous: Option<&Content>,
    doc: Option<u64>,
    incoming: &Content,
) -> (String, String) {
    let from = if let Some(id) = doc {
        Body::live(current, id)
    } else if let Some(c) = previous {
        Body::incoming(c)
    } else {
        Body::Asset
    };
    difference(from, Body::incoming(incoming))
}
