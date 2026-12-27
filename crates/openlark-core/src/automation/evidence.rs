use super::*;
use crate::model::BaseRecord;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum Location {
    Line(usize),
    Cell { sheet: u64, a1: String },
    Task(u64),
    Slide(u64),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Anchor {
    pub doc: u64,
    pub location: Location,
}

impl Anchor {
    pub fn label(&self) -> String {
        match &self.location {
            Location::Line(i) => format!("L{}", i + 1),
            Location::Cell { sheet, a1 } => format!("{sheet}!{a1}"),
            Location::Task(id) => format!("#{id}"),
            Location::Slide(id) => format!("P{id}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub anchor: Anchor,
    pub title: String,
    pub text: String,
    pub revision: u64,
    /// A sheet's visible row/column heading informs local conflict detection.
    /// This metadata is never sent as hidden model context.
    pub heading: String,
}

impl Source {
    pub fn current(&self, s: &WorkspaceSnapshot, scope: Scope) -> bool {
        scope.contains(s, self.anchor.doc)
            && source_at(s, scope, &self.anchor).is_some_and(|item| item == *self)
    }
    pub fn cite(&self) -> String {
        format!("{} · {}", self.title, self.anchor.label())
    }
}

fn task_evidence(record: &BaseRecord) -> String {
    [&record.title, &record.owner, &record.due_date]
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn source_at(s: &WorkspaceSnapshot, scope: Scope, a: &Anchor) -> Option<Source> {
    if !scope.contains(s, a.doc) {
        return None;
    }
    let title = s.docs.iter().find(|d| d.id == a.doc)?.title.clone();
    let mut heading = String::new();
    let (raw, revision) = match &a.location {
        Location::Line(i) => {
            let d = s.doc_contents.iter().find(|e| e.doc_id == a.doc)?;
            (d.markdown.lines().nth(*i)?.to_string(), d.revision)
        }
        Location::Cell { sheet, a1 } => {
            let w = s.sheets.iter().find(|e| e.doc_id == a.doc)?;
            let tab = w.sheets.iter().find(|x| x.id == *sheet)?;
            let c = tab.get_cell_by_a1(a1)?;
            let labels = [(c.row, c.col.saturating_sub(1)), (c.row, 0), (0, c.col)];
            heading = labels
                .into_iter()
                .filter(|pair| *pair != (c.row, c.col))
                .filter_map(|(r, k)| tab.get_cell(r, k))
                .map(|v| v.raw.trim())
                .find(|v| !v.is_empty() && !v.starts_with('=') && v.parse::<f64>().is_err())
                .map(|h| short(h, 80))
                .unwrap_or_default();
            (
                if c.raw.starts_with('=') {
                    format!("{} → {}", c.raw, c.computed)
                } else {
                    c.raw.clone()
                },
                w.revision,
            )
        }
        Location::Task(id) => {
            let b = s.bases.iter().find(|e| e.doc_id == a.doc)?;
            let row = b.records.iter().find(|r| r.id == *id)?;
            heading = row.due_date.clone();
            (task_evidence(row), b.revision)
        }
        Location::Slide(id) => {
            let deck = s.slides.iter().find(|e| e.doc_id == a.doc)?;
            let p = deck.pages.iter().find(|p| p.id == *id)?;
            (
                std::iter::once(p.title.clone())
                    .chain(p.bullets.iter().cloned())
                    .collect::<Vec<_>>()
                    .join("\n"),
                deck.revision,
            )
        }
    };
    if raw.trim().is_empty() {
        return None;
    }
    Some(Source {
        anchor: a.clone(),
        title,
        text: raw,
        revision,
        heading,
    })
}

/// Limit UI work to the requested page. A large workbook won't be sent whole.
pub fn sources(
    s: &WorkspaceSnapshot,
    scope: Scope,
    id: u64,
    query: &str,
    offset: usize,
    limit: usize,
) -> Vec<Source> {
    if !scope.contains(s, id) {
        return vec![];
    }
    let q = query.trim().to_lowercase();
    let accept =
        |text: &str| !text.trim().is_empty() && (q.is_empty() || text.to_lowercase().contains(&q));
    let lines = s
        .doc_contents
        .iter()
        .filter(|d| d.doc_id == id)
        .flat_map(|d| d.markdown.lines().enumerate())
        .filter(|(_, line)| accept(line))
        .map(|(i, _)| Location::Line(i));
    let cells = s
        .sheets
        .iter()
        .filter(|d| d.doc_id == id)
        .flat_map(|d| &d.sheets)
        .flat_map(|w| w.cells.iter().map(move |c| (w, c)))
        .filter(|(_, c)| accept(&c.raw) || accept(&c.computed) || accept(&c.a1))
        .map(|(w, c)| Location::Cell {
            sheet: w.id,
            a1: c.a1.clone(),
        });
    let rows = s
        .bases
        .iter()
        .filter(|d| d.doc_id == id)
        .flat_map(|b| &b.records)
        .filter(|r| accept(&task_evidence(r)))
        .map(|r| Location::Task(r.id));
    let slides = s
        .slides
        .iter()
        .filter(|d| d.doc_id == id)
        .flat_map(|b| &b.pages)
        .filter(|p| accept(&p.title) || p.bullets.iter().any(|text| accept(text)))
        .map(|p| Location::Slide(p.id));
    lines
        .chain(cells)
        .chain(rows)
        .chain(slides)
        .skip(offset)
        .take(limit)
        .filter_map(|location| source_at(s, scope, &Anchor { doc: id, location }))
        .collect()
}

fn fact_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(||Regex::new(r"(?i)[0-9]{4}[-/.年][0-9]{1,2}[-/.月][0-9]{1,2}日?|[-+]?[0-9]+(?:,[0-9]{3})*(?:\.[0-9]+)?(?:%|万人|万|元|人)?").unwrap())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub index: usize,
    pub text: String,
    pub span: std::ops::Range<usize>,
}

pub fn label_for(text: &str) -> String {
    let value = text.to_lowercase();
    for (key, words) in [
        (
            "人数",
            &[
                "人数",
                "来宾",
                "参会",
                "attendee",
                "guests",
                "headcount",
                "participants",
            ][..],
        ),
        (
            "日期",
            &[
                "日期", "截止", "交付", "期限", "到期", "deadline", "due", "date", "delivery",
            ][..],
        ),
        (
            "预算",
            &[
                "预算", "总价", "报价", "金额", "成本", "budget", "cost", "total", "quote",
            ][..],
        ),
        ("单价", &["单价", "人均", "unit price", "rate"][..]),
    ] {
        if words.iter().any(|w| value.contains(w)) {
            return key.into();
        }
    }
    let key = value
        .rsplit(['，', '。', '：', ',', ';', '；', '\n'])
        .find(|s| !s.trim().is_empty())
        .unwrap_or("");
    short(
        key.trim_matches(|c: char| !c.is_alphanumeric() || "为共是约".contains(c)),
        36,
    )
}

pub fn facts(selected: &[Source]) -> Vec<Fact> {
    let mut items = Vec::new();
    for (index, source) in selected.iter().enumerate() {
        if matches!(source.anchor.location, Location::Cell { .. }) && source.text.starts_with('=') {
            continue;
        }
        let mut start = 0;
        for m in fact_pattern().find_iter(&source.text).take(25) {
            let mut label = label_for(&source.text[start..m.start()]);
            let raw = m.as_str();
            if label.is_empty() {
                label = label_for(&source.heading);
            }
            let suffix = source.text[m.end()..].trim_start();
            if (raw.ends_with('人')
                || suffix.starts_with('人')
                || suffix.starts_with("位来宾")
                || suffix.starts_with("attendees")
                || suffix.starts_with("guests"))
                && label != "单价"
            {
                label = "人数".into();
            }
            if raw.chars().filter(|c| "-/.年月".contains(*c)).count() >= 2 {
                label = "日期".into();
            }
            if label.is_empty() {
                label = source.cite();
            }
            items.push(Fact {
                label,
                index,
                text: raw.to_owned(),
                span: m.range(),
            });
            start = m.end();
        }
    }
    items
}

pub fn conflicts(selected: &[Source]) -> BTreeMap<String, Vec<Fact>> {
    let mut groups: BTreeMap<_, Vec<Fact>> = BTreeMap::new();
    for f in facts(selected) {
        groups.entry(f.label.clone()).or_default().push(f);
    }
    groups.retain(|_, v| {
        let variants = v
            .iter()
            .map(|f| normalized(&f.text))
            .collect::<BTreeSet<_>>();
        variants.len() > 1
            && v.iter()
                .any(|f| selected[f.index].anchor.doc != selected[v[0].index].anchor.doc)
    });
    groups
}

pub(super) fn normalized(value: &str) -> String {
    if let Some(d) = parse_day(value) {
        return d;
    }
    value.replace([',', '人', '元'], "")
}

pub fn parse_day(value: &str) -> Option<String> {
    let normalized = value
        .trim_end_matches('日')
        .replace(['年', '月', '/', '.'], "-");
    NaiveDate::parse_from_str(&normalized, "%Y-%m-%d")
        .ok()
        .map(|d| d.to_string())
}

pub fn mentioned_date(text: &str) -> Option<String> {
    fact_pattern()
        .find_iter(text)
        .find_map(|m| parse_day(m.as_str()))
}

/// Extract one targeted numerical or date action. A model may suggest prose,
/// but can never choose an executable location or formula.
pub fn requested_value(instruction: &str) -> Option<(String, String)> {
    if ![
        "换成",
        "变成",
        "改",
        "调整",
        "设置",
        "变更",
        "增加",
        "减少",
        "延期",
        "延至",
        "推迟",
        "提前",
        "提到",
        "升至",
        "降至",
        "改到",
        "调整到",
        "change",
        "move",
        "increase",
        "update",
        "set ",
        "postpone",
        "reduce",
        "adjust",
        "shift",
        "replace",
    ]
    .iter()
    .any(|intent| instruction.to_lowercase().contains(intent))
    {
        return None;
    }
    let value = fact_pattern().find_iter(instruction).last()?.as_str();
    let mut name = label_for(instruction);
    if let Some(day) = parse_day(value) {
        return Some(("日期".into(), day));
    }
    if value.ends_with('人') {
        name = "人数".into()
    }
    let amount = normalized(value);
    let n = amount.trim_end_matches(['万', '%']).parse::<f64>().ok()?;
    if !n.is_finite() || (name == "人数" && (n <= 0.0 || n.fract() != 0.0)) {
        return None;
    }
    Some((name, amount))
}

pub(super) fn substitute(before: &str, value: &str) -> String {
    if normalized(before) == normalized(value) {
        return before.to_owned();
    }
    if parse_day(value).is_some() {
        return value.to_owned();
    }
    let suffix = if before.ends_with('人') {
        "人"
    } else if before.ends_with('元') {
        "元"
    } else {
        ""
    };
    format!("{value}{suffix}")
}
