use super::properties::Properties;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub range: Range<usize>,
    pub target: String,
    pub anchor: String,
    pub label: String,
    pub embed: bool,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub key: String,
    pub line: usize,
    pub range: Range<usize>,
    pub name: Range<usize>,
}

pub fn completion(text: &str, caret: usize) -> Option<(Range<usize>, &str)> {
    let before = text.get(..caret)?;
    let i = before.rfind("[[")?;
    let prefix = &before[..i];
    let typed = &before[i + 2..];
    if typed.contains(['\r', '\n', ']', '[', '|'])
        || prefix.ends_with('\\')
        || prefix.matches('`').count() % 2 != 0
    {
        return None;
    }
    let to = if text[caret..].starts_with("]]") {
        caret + 2
    } else {
        caret
    };
    Some((i..to, typed))
}

pub(crate) fn scan(text: &str, raw_offset: usize, line: usize) -> Vec<Link> {
    let mut links = vec![];
    let mut offset = 0;
    while let Some(pos) = text[offset..].find("[[") {
        let start = offset + pos;
        offset = start + 2;
        if text[..start].ends_with('\\') {
            continue;
        }
        let Some(stop) = text[offset..].find("]]") else {
            break;
        };
        let mut inner = &text[offset..offset + stop];
        if let Some(i) = inner.rfind("[[") {
            offset += i;
            continue;
        }
        let embed = start > 0 && text.as_bytes()[start - 1] == b'!';
        let begin = start - usize::from(embed);
        let end = offset + stop + 2;
        offset = end;
        if inner.contains(['\r', '\n']) || inner.len() > 4096 {
            continue;
        }
        let label = if let Some((reference, name)) = inner.split_once('|') {
            inner = reference;
            name.trim()
        } else {
            ""
        };
        let (target, anchor) = inner.split_once('#').unwrap_or((inner, ""));
        if target.trim().is_empty() && anchor.trim().is_empty() {
            continue;
        }
        links.push(Link {
            range: (begin + raw_offset)..(end + raw_offset),
            target: target.trim().to_owned(),
            anchor: anchor.trim().to_owned(),
            label: label.to_owned(),
            embed,
            line,
        });
    }
    links
}

pub fn inline(text: &str) -> Vec<Link> {
    let mut found = vec![];
    let mut offset = 0;
    for region in code_free(text) {
        found.extend(scan(&text[region.clone()], region.start, offset));
        offset += text[region].matches('\n').count();
    }
    found
}

fn code_free(line: &str) -> Vec<Range<usize>> {
    let mut result = Vec::new();
    let mut start = 0;
    while let Some(loc) = line[start..].find('`') {
        let from = start + loc;
        let n = line[from..].bytes().take_while(|c| *c == b'`').count();
        let Some(ending) = line[from + n..].find(&line[from..from + n]) else {
            break;
        };
        result.push(start..from);
        start = from + n + ending + n;
    }
    if start < line.len() {
        result.push(start..line.len());
    }
    result
}

#[derive(Default, Debug)]
pub struct Parsed {
    pub links: Vec<Link>,
    pub anchors: Vec<Anchor>,
    pub plain: Vec<Range<usize>>,
    pub tags: Vec<String>,
    pub properties: Properties,
    pub open_tasks: usize,
    pub done_tasks: usize,
}

fn protect(mut pos: usize, end: usize, links: &[Link], out: &mut Vec<Range<usize>>) {
    for link in links {
        if pos < link.range.start {
            out.push(pos..link.range.start)
        }
        pos = link.range.end;
    }
    if pos < end {
        // Do not wrap a mention within a Markdown hyperlink.
        out.push(pos..end)
    }
}
pub fn parse(markdown: &str) -> Parsed {
    let mut doc = Parsed {
        properties: Properties::parse(markdown),
        ..Default::default()
    };
    doc.tags = doc.properties.values(&["tag", "tags", "标签"]);
    // Keep source offsets for known note-valued properties so a rename can
    // repair those links too. Never touch custom YAML or comment contents.
    for key in ["project", "depends", "dependencies", "项目", "依赖"] {
        if let Some(field) = doc
            .properties
            .fields
            .get(key)
            .filter(|_| !doc.properties.issues.contains(key))
        {
            let mut at = field.range.start;
            let start_line = markdown[..at].matches('\n').count();
            for (n, line) in markdown[field.range.clone()]
                .split_inclusive('\n')
                .enumerate()
            {
                let raw = super::properties::uncomment(line).0;
                doc.links.extend(scan(raw, at, start_line + n));
                at += line.len();
            }
        }
    }
    doc.links.sort_by_key(|l| l.range.start);
    let mut offset = 0;
    let mut stack = Vec::<(usize, usize)>::new();
    let mut fence: Option<(char, usize)> = None;
    let (mut para, mut last_para) = (None, 0);
    for (line, raw) in markdown.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += raw.len();
        if start < doc.properties.body {
            continue;
        }
        let body = raw.trim_end_matches(['\r', '\n']);
        let trimmed = body.trim();
        if let Some((delimiter, count)) = fence {
            if trimmed.chars().take_while(|c| *c == delimiter).count() >= count
                && trimmed.trim_matches(delimiter).is_empty()
            {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let c = trimmed.chars().next().unwrap_or('`');
            fence = Some((c, trimmed.chars().take_while(|v| *v == c).count()));
            continue;
        }
        if trimmed.is_empty() {
            if let Some(p) = para.take() {
                last_para = p;
            }
            continue;
        }
        let indent = body.len() - body.trim_start().len();
        let leader = trimmed.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&leader) && trimmed[leader..].starts_with(char::is_whitespace) {
            while stack.last().is_some_and(|(level, _)| *level >= leader) {
                if let Some((_, k)) = stack.pop() {
                    doc.anchors[k].range.end = start;
                }
            }
            let title = trimmed[leader..].trim().trim_end_matches('#').trim_end();
            let p = start + indent + trimmed.len() - trimmed[leader..].trim_start().len();
            if !title.is_empty() {
                stack.push((leader, doc.anchors.len()));
                doc.anchors.push(Anchor {
                    key: title.to_owned(),
                    line,
                    range: start..markdown.len(),
                    name: p..p + title.len(),
                });
            }
            para = None;
        } else {
            if trimmed.starts_with("- [ ] ") || trimmed.starts_with("* [ ] ") {
                doc.open_tasks += 1;
            }
            if trimmed.starts_with("- [x] ")
                || trimmed.starts_with("- [X] ")
                || trimmed.starts_with("* [x] ")
            {
                doc.done_tasks += 1;
            }
            if ["- ", "* ", "+ "].iter().any(|v| trimmed.starts_with(v)) {
                para = None;
            }
            let p = *para.get_or_insert(start);
            if let Some(id) = trimmed.split_whitespace().last().filter(|v| {
                v.starts_with('^')
                    && v.len() > 1
                    && v[1..]
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            }) {
                let loc = start + body.trim_end().len() - id.len();
                let p = if id == trimmed && p == start && last_para >= doc.properties.body {
                    last_para
                } else {
                    p
                };
                doc.anchors.push(Anchor {
                    key: id.into(),
                    line,
                    range: p..start + body.len(),
                    name: loc..loc + id.len(),
                });
                para = None;
            }
        }
        for part in code_free(body) {
            let clip = &body[part.clone()];
            let links = scan(clip, start + part.start, line);
            protect(start + part.start, start + part.end, &links, &mut doc.plain);
            for tag in clip.split_whitespace().filter_map(|s| s.strip_prefix('#')) {
                let tag = tag.trim_end_matches(['.', ',', '。', '，', ';']);
                if !tag.is_empty()
                    && tag
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '-' | '/' | '_'))
                {
                    doc.tags.push(tag.to_owned())
                }
            }
            doc.links.extend(links);
        }
    }
    doc.tags.sort();
    doc.tags.dedup();
    doc
}
