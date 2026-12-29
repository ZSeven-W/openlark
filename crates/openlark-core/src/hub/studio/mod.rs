//! Local, citation-first research. Raw sources and model prompts are not
//! persisted by the studio. Each output is projected for exactly one audience.
use super::{digest, Evidence};
use crate::{automation, delivery, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod analysis;
mod export;
mod native;
mod pdf;

pub use analysis::{compare, timeline_index, Comparison, Finding};
pub use export::{Export, FileFormat};
pub use native::{can_share, history, Edition, Target};

#[cfg(test)]
mod tests;

pub type Result<T> = std::result::Result<T, String>;
pub const MAX_REFERENCES: usize = 24;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Audience {
    /// Includes private evidence. Never silently reused for another audience.
    #[default]
    Research,
    Product,
    Client,
}

impl Audience {
    pub const ALL: [Self; 3] = [Self::Research, Self::Product, Self::Client];
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Research, true) => "Engineering",
            (Self::Research, false) => "研发",
            (Self::Product, true) => "Product",
            (Self::Product, false) => "产品",
            (Self::Client, true) => "Client",
            (Self::Client, false) => "客户",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Brief,
    Comparison,
    Timeline,
    Faq,
    Glossary,
    Tasks,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Brief,
        Self::Comparison,
        Self::Timeline,
        Self::Faq,
        Self::Glossary,
        Self::Tasks,
    ];
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Brief, true) => "Brief",
            (Self::Brief, false) => "简报",
            (Self::Comparison, true) => "Compare",
            (Self::Comparison, false) => "对比",
            (Self::Timeline, true) => "Timeline",
            (Self::Timeline, false) => "时间线",
            (Self::Faq, _) => "FAQ",
            (Self::Glossary, true) => "Glossary",
            (Self::Glossary, false) => "术语表",
            (Self::Tasks, true) => "Tasks",
            (Self::Tasks, false) => "任务",
        }
    }
}

/// Counts only; excluded titles, paths, and original file blobs never enter
/// the recipient preview, even as metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exclusions {
    pub outdated: usize,
    pub restricted: usize,
    pub opaque: usize,
    pub duplicates: usize,
}

impl Exclusions {
    pub fn count(&self) -> usize {
        self.outdated + self.restricted + self.opaque + self.duplicates
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub source: Evidence,
    pub heading: String,
    pub generated: String,
    pub manual: Option<String>,
    pub date: Option<String>,
    pub decision: bool,
    pub risk: bool,
}

impl Section {
    pub fn text(&self) -> &str {
        self.manual.as_deref().unwrap_or(&self.generated)
    }
    pub fn edit(&mut self, text: &str) -> Result<()> {
        let text = text.trim();
        if text.is_empty()
            || text.len() > 8192
            || text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err("请填写 1–8192 字节正文 / Enter 1–8192 bytes of text".into());
        }
        self.manual = (self.generated != text).then(|| text.to_owned());
        Ok(())
    }
}

/// An in-session draft. Saving and exporting are separate explicit operations.
#[derive(Debug, Clone)]
pub struct Draft {
    pub workspace: u64,
    pub notebook: String,
    pub kind: Kind,
    pub audience: Audience,
    pub en: bool,
    pub parts: Vec<Section>,
    pub omitted: Exclusions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub heading: String,
    pub text: String,
    pub citation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projection {
    pub title: String,
    pub audience: Audience,
    pub kind: Kind,
    pub rows: Vec<Row>,
}

impl Projection {
    pub fn fingerprint(&self) -> String {
        digest(&serde_json::to_string(self).unwrap_or_default())
    }
}

/// The client-facing format is just visible text. Display text from sheet
/// excerpts may contain implicit column labels and hidden cells; slide snippets
/// can contain presenter notes. Only use native documents whose displayed lines
/// can be independently verified, or standalone text sources.
pub fn safe_display(value: &str) -> bool {
    let low = value.to_ascii_lowercase();
    !value.chars().any(|c| c.is_control() && c != '\n')
        && ![
            "%%",
            "<!--",
            "-->",
            "![",
            "](",
            "[[",
            "]]",
            "{%",
            "{{",
            "```",
            "|hidden|",
            "file:",
            "blob:",
            "data:",
            "://",
            "javascript:",
            "#share=",
            "/users/",
            "/home/",
            "../",
            "\\",
            "<",
            ">",
            "openlark:",
            "x-openlark",
            "authorization:",
            "api_key",
            "api key",
            "bearer ",
            "private key",
        ]
        .iter()
        .any(|v| low.contains(v))
        && !value
            .lines()
            .any(|l| l.trim_start().starts_with(['=', '/', '+', '@']))
}

pub fn displayable(s: &WorkspaceSnapshot, e: &Evidence, audience: Audience) -> bool {
    if audience == Audience::Research {
        return true;
    }
    // Restrict dissemination to selected visible text. Never attach originals.
    if !safe_display(&e.snippet) || !safe_display(&e.title) || !safe_display(&e.locator) {
        return false;
    }
    match e.kind.as_str() {
        "doc" | "wiki" if e.doc_id > 0 => {
            let Some(line) = e
                .locator
                .strip_prefix("line:")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_add(1))
            else {
                return false;
            };
            let expected = format!("¶ {line}");
            delivery::candidates(s, e.doc_id).is_some_and(|m| {
                m.fields
                    .iter()
                    .any(|f| f.label == expected && f.text.trim() == e.snippet.trim())
            })
        }
        "markdown" | "web" | "pdf" | "text" if e.doc_id == 0 => true,
        _ => false,
    }
}

fn permits(audience: Audience, e: &Evidence) -> bool {
    match audience {
        Audience::Client => e.audience == "external",
        Audience::Product => matches!(e.audience.as_str(), "team" | "external"),
        Audience::Research => matches!(e.audience.as_str(), "private" | "team" | "external"),
    }
}

/// Keep raw locators for navigation and use one-based labels in human output.
pub fn location(e: &Evidence) -> String {
    let location = e.locator.split('@').next().unwrap_or_default();
    if let Some(n) = location
        .strip_prefix("line:")
        .and_then(|n| n.parse::<usize>().ok())
    {
        return format!("L{}", n.saturating_add(1));
    }
    if let Some(n) = location
        .strip_prefix("slide:")
        .and_then(|n| n.parse::<usize>().ok())
    {
        return format!("P{}", n.saturating_add(1));
    }
    if let Some(parts) = location.strip_prefix("cell:") {
        let numbers = parts
            .split(':')
            .filter_map(|n| n.parse::<usize>().ok())
            .collect::<Vec<_>>();
        if let [tab, row, col] = numbers.as_slice() {
            if *tab < 16_384 && *col < 16_384 && *row < 1_048_576 {
                return format!(
                    "S{} · {}{}",
                    tab + 1,
                    crate::col_index_to_letters(*col),
                    row + 1
                );
            }
        }
    }
    location.to_string()
}

pub fn short(s: &str, n: usize) -> String {
    let mut c = s.chars();
    let summary: String = c.by_ref().take(n).collect();
    if c.next().is_some() {
        format!("{summary}…")
    } else {
        summary
    }
}

fn valid(e: &Evidence) -> bool {
    !e.id.is_empty()
        && !e.revision.is_empty()
        && !e.snippet.trim().is_empty()
        && !e.stale
        && e.snippet.len() <= 8192
        && e.title.len() <= 1024
        && e.locator.len() <= 1024
        && e.id.len() <= 1024
        && e.revision.len() <= 256
}

impl Draft {
    pub fn build(
        snapshot: &WorkspaceSnapshot,
        workspace: u64,
        notebook: &str,
        evidence: &[Evidence],
        kind: Kind,
        audience: Audience,
        en: bool,
    ) -> Self {
        let mut seen = BTreeSet::new();
        let mut omitted = Exclusions::default();
        let mut parts = vec![];
        for e in evidence {
            if !valid(e) {
                omitted.outdated += 1;
                continue;
            }
            if !permits(audience, e) {
                omitted.restricted += 1;
                continue;
            }
            if !displayable(snapshot, e, audience) {
                omitted.opaque += 1;
                continue;
            }
            if !seen.insert(&e.id) || parts.len() >= MAX_REFERENCES {
                omitted.duplicates += 1;
                continue;
            }
            parts.push(analysis::section(e, kind, audience, en));
        }
        if kind == Kind::Timeline {
            parts.sort_by_key(|p| (p.date.is_none(), p.date.clone()));
        } else if audience == Audience::Product {
            parts.sort_by_key(|p| (!p.risk, !p.decision));
        }
        Self {
            workspace,
            notebook: notebook.into(),
            kind,
            audience,
            en,
            parts,
            omitted,
        }
    }

    /// A replacement must refer to the same stable notebook locator. A moved
    /// or missing anchor needs a new selection, never a title-based match.
    pub fn revise(
        &mut self,
        s: &WorkspaceSnapshot,
        i: usize,
        replacement: &Evidence,
        keep_manual: bool,
    ) -> Result<()> {
        let part = self.parts.get_mut(i).ok_or("Missing paragraph")?;
        if !valid(replacement)
            || !permits(self.audience, replacement)
            || !displayable(s, replacement, self.audience)
            || part.source.id != replacement.id
            || part.source.doc_id != replacement.doc_id
            || part.source.kind != replacement.kind
            || part.source.locator != replacement.locator
        {
            return Err("引用已移动或不可用，请重新选择 / Select the source again".into());
        }
        let mut fresh = analysis::section(replacement, self.kind, self.audience, self.en);
        if keep_manual {
            fresh.manual.clone_from(&part.manual);
        }
        *part = fresh;
        if self.kind == Kind::Timeline {
            self.parts
                .sort_by_key(|p| (p.date.is_none(), p.date.clone()));
        }
        Ok(())
    }

    pub fn project(
        &self,
        s: &WorkspaceSnapshot,
        mut current: impl FnMut(&Evidence) -> bool,
    ) -> Result<Projection> {
        if self.parts.is_empty()
            || self.parts.len() > MAX_REFERENCES
            || !s.workspaces.iter().any(|w| w.id == self.workspace)
        {
            return Err("没有可交付内容 / No releasable content".into());
        }
        if self.parts.iter().any(|p| {
            !valid(&p.source)
                || !current(&p.source)
                || !permits(self.audience, &p.source)
                || !displayable(s, &p.source, self.audience)
        }) {
            return Err(
                "来源已变更或无权访问，请复核 / Recheck changed or unavailable sources".into(),
            );
        }
        let mut rows = vec![];
        if self.kind == Kind::Timeline {
            rows.extend(timeline_index(&self.parts, self.en));
        }
        if self.kind == Kind::Comparison {
            for finding in compare(&self.parts, self.en) {
                rows.push(Row {
                    heading: finding.heading(self.en),
                    text: finding.summary(&self.parts, self.en),
                    citation: finding
                        .references
                        .iter()
                        .map(|i| format!("[{}]", i + 1))
                        .collect::<Vec<_>>()
                        .join(" "),
                });
            }
        }
        for (i, part) in self.parts.iter().enumerate() {
            if self.audience != Audience::Research
                && (!safe_display(part.text()) || !safe_display(&part.heading))
            {
                return Err(
                    "内容含链接、附件或受限标记，无法外发 / Remove links or restricted fields"
                        .into(),
                );
            }
            let r = &part.source;
            let citation = if self.audience == Audience::Client {
                format!("[{}] {} · {}", i + 1, r.title, location(r))
            } else {
                format!(
                    "[{}] {} · {} · v{}",
                    i + 1,
                    r.title,
                    location(r),
                    short(&r.revision, 12)
                )
            };
            rows.push(Row {
                heading: part.heading.clone(),
                text: part.text().to_string(),
                citation,
            });
        }
        let title = format!(
            "{} · {}",
            self.kind.label(self.en),
            self.audience.label(self.en)
        );
        let report = Projection {
            title,
            kind: self.kind,
            audience: self.audience,
            rows,
        };
        if serde_json::to_vec(&report)
            .map_err(|e| e.to_string())?
            .len()
            > 192 * 1024
        {
            return Err("成果超过 192 KB，请减少来源 / Select fewer sources".into());
        }
        Ok(report)
    }
}
