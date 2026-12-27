//! Preserve textual Markdown constructs that have no equivalent rich inline
//! run. Carry the syntax in the current span itself, never in original text
//! metadata, so deleting a span removes it from the resulting document.
use super::{MdBlock, MdSpan};
use std::collections::BTreeMap;

pub(super) fn syntax(text: &str) -> Option<usize> {
    let s = text.strip_prefix('!').unwrap_or(text);
    let bang = text.len() - s.len();
    if let Some(rest) = s.strip_prefix("[[") {
        return rest.find("]]").map(|at| bang + at + 4);
    }
    let label = s.strip_prefix('[')?;
    let end = label.find(']')?;
    if label[..end].contains(['[', '\r', '\n']) {
        return None;
    }
    let tail = &label[end + 1..];
    let offset = bang + end + 2;
    if let Some(id) = tail.strip_prefix('[') {
        let end = id.find(']')?;
        if !id[..end].contains(['[', '\r', '\n']) {
            return Some(offset + end + 2);
        }
    }
    if tail.starts_with(':') && bang == 0 {
        return Some(offset + 1);
    }
    if let Some(target) = tail.strip_prefix("(<") {
        return target.find(">)").map(|at| offset + at + 4);
    }
    if bang > 0 && tail.starts_with('(') {
        let mut chars = tail.char_indices();
        let mut depth = 0;
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(offset + i + 1);
                    }
                }
                '\n' | '\r' => return None,
                _ => (),
            }
        }
    }
    None
}

pub(super) fn literal(text: &str, marks: &BTreeMap<String, String>) -> MdSpan {
    let mut marks = marks.clone();
    marks.insert("mdSyntax".into(), "1".into());
    MdSpan::with_marks(text, marks)
}

pub(super) fn valid(span: &MdSpan) -> bool {
    span.marks.contains_key("mdSyntax") && syntax(&span.text) == Some(span.text.len())
}

pub(super) fn blank(last: Option<&mut MdBlock>) {
    if let Some(b) = last {
        let count = b
            .props
            .get("blankAfter")
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(0)
            .min(255);
        b.props.insert("blankAfter".into(), (count + 1).to_string());
    }
}

pub(super) fn separate(out: &mut Vec<String>, previous: &MdBlock) {
    if let Some(n) = previous
        .props
        .get("blankAfter")
        .and_then(|s| s.parse::<usize>().ok())
    {
        out.resize(out.len() + n.min(256), String::new());
    }
}

#[cfg(test)]
mod tests {
    use super::super::{parse_markdown, to_markdown};
    #[test]
    fn portable_links_and_images_survive_markdown_roundtrip() {
        let input="# 周报\n\n图片在段落中间 ![图标](../资源/图标.png) 的例子。\n\n![另一张图](<../资源/品牌 A.png>)\n\n详见 [上周小结][weekly] 和 ![[项目#^id]]。\n\n[weekly]: ../方案%20A/周报.md\n";
        let blocks = parse_markdown(input);
        assert_eq!(to_markdown(&blocks), input);
        let mut edited = blocks;
        edited.retain(|b| !b.text.contains("上周小结"));
        assert!(!to_markdown(&edited).contains("上周小结"));
    }
    #[test]
    fn ordinary_links_remain_editable_and_text_stays_escaped() {
        let input = "[[任务/同步|同步]][[第二项]] [链接](url) \\[方括号\\]\n";
        let blocks = parse_markdown(input);
        assert!(blocks[0].spans.iter().any(|s| s.link() == Some("url")));
        assert_eq!(to_markdown(&blocks), input);
    }
}
