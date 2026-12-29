//! Extractive lessons. Only the user's selected evidence produces copy.
//! Raw passages, playback, and narration edits live in the current view;
//! review progress uses revision-bound digests rather than source text.
use super::{digest, Evidence};
use crate::{project, SlideDeck, SlidePage, WorkspaceSnapshot};
use openlark_ooxml::{export_slides_to_pptx, PptxSlide};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod study;
pub use study::{connections, question, Link, Question, Review};
#[cfg(test)]
mod tests;

pub const MAX_CHAPTERS: usize = 12;
pub const MAX_SCRIPT: usize = 480;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    #[default]
    Dialogue,
    Brief,
    Critical,
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub source: Evidence,
    pub heading: String,
    pub script: String,
    pub edited: bool,
}

#[derive(Debug, Clone)]
pub struct Lesson {
    pub notebook: String,
    pub workspace: u64,
    pub format: Format,
    pub zh: bool,
    pub chapters: Vec<Chapter>,
    durations: Vec<u32>,
}

/// The only payload sent to the local media host. Provider requests are
/// constructed from individual reviewed lines, never from the snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    pub chapter: usize,
    pub voice: usize,
    pub text: String,
    pub title: String,
    pub citation: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

pub fn compact(s: &str, max: usize) -> String {
    let mut chars = s
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c });
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

impl Chapter {
    fn from_source(source: &Evidence) -> Self {
        let title = compact(&source.title, 46);
        Self {
            heading: title,
            script: compact(&source.snippet, 220),
            source: source.clone(),
            edited: false,
        }
    }

    pub fn citation(&self) -> String {
        let s = &self.source;
        format!(
            "{} · {} · {}",
            compact(&s.title, 42),
            compact(&s.locator, 56),
            compact(&s.revision, 16)
        )
    }

    fn lines(&self, format: Format, zh: bool) -> Vec<(usize, String)> {
        let name = &self.heading;
        let mut lines = vec![];
        let speaker = match (format, zh) {
            (Format::Brief, _) => 0,
            (Format::Dialogue, true) => {
                lines.push((0, format!("《{name}》中，最值得记住的是什么？")));
                1
            }
            (Format::Dialogue, false) => {
                lines.push((0, format!("What should we remember from {name}?")));
                1
            }
            (Format::Critical, true) => {
                lines.push((0, format!("先看《{name}》里的原始说法。")));
                0
            }
            (Format::Critical, false) => {
                lines.push((0, format!("Consider the claim from {name}.")));
                0
            }
        };
        lines.extend(
            split_sentences(&self.script)
                .into_iter()
                .map(|s| (speaker, s)),
        );
        if format == Format::Critical {
            let key = compact(&self.script, 25);
            lines.push((
                1,
                if zh {
                    format!("“{key}”适用于哪些条件？有反例或更新的记录吗？")
                } else {
                    format!(
                        "When does “{key}” apply? Can we find a counterexample or a newer source?"
                    )
                },
            ));
            let locator = compact(&self.source.locator, 38);
            lines.push((
                0,
                if zh {
                    format!("请核对原文 {locator}，再比较其他来源。")
                } else {
                    format!("Check {locator} against the other sources before generalizing.")
                },
            ));
        }
        lines
    }
}

// Bound each spoken unit to a short sentence. Cue timing becomes exact when
// native or provider-rendered audio is returned.
fn split_sentences(input: &str) -> Vec<String> {
    let mut lines = vec![];
    let mut part = String::new();
    let mut units = 0;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        part.push(c);
        units += if c.is_ascii() { 1 } else { 2 };
        if units >= 78
            || (units >= 48 && (c.is_whitespace() || ",，、".contains(c)))
            || "。！？!?；;\n".contains(c)
            || (c == '.' && chars.peek().is_none_or(|d| d.is_whitespace()))
        {
            if !part.trim().is_empty() {
                lines.push(part.trim().to_owned());
            }
            part.clear();
            units = 0;
        }
    }
    if !part.trim().is_empty() {
        lines.push(part.trim().to_owned());
    }
    lines
}

fn estimated_ms(text: &str) -> u32 {
    let units: usize = text.chars().map(|c| if c.is_ascii() { 1 } else { 3 }).sum();
    ((units as u32) * 72 + 500).clamp(1200, 18_000)
}

impl Lesson {
    pub fn build(
        workspace: u64,
        notebook: &str,
        selected: &[Evidence],
        format: Format,
        zh: bool,
    ) -> Result<Self, String> {
        if selected.is_empty() || selected.len() > MAX_CHAPTERS {
            return Err("请选择 1–12 条依据 · Select 1–12 sources".into());
        }
        let mut seen = BTreeSet::new();
        let mut chapters = vec![];
        for e in selected {
            if e.stale || e.id.is_empty() || compact(&e.snippet, 220).trim().is_empty() {
                return Err("请重新核对来源 · Refresh the sources".into());
            }
            if seen.insert((&e.id, &e.revision, &e.locator)) {
                chapters.push(Chapter::from_source(e));
            }
        }
        Ok(Self {
            workspace,
            notebook: notebook.into(),
            format,
            zh,
            chapters,
            durations: Vec::new(),
        })
    }

    /// Use the same review policy as the client-facing research studio.
    /// Private source data remains eligible for local playback only.
    pub fn permits_external_voice(&self, snapshot: &WorkspaceSnapshot) -> bool {
        use super::studio::{displayable, safe_display, Audience};
        !self.chapters.is_empty()
            && self.chapters.iter().all(|c| {
                c.source.audience == "external"
                    && !c.source.stale
                    && displayable(snapshot, &c.source, Audience::Client)
                    && safe_display(&c.script)
                    && safe_display(&c.heading)
            })
    }

    pub fn set_format(&mut self, format: Format) {
        self.format = format;
        self.durations.clear();
    }

    pub fn edit(&mut self, idx: usize, title: &str, script: &str) -> Result<(), String> {
        if title.trim().is_empty()
            || title.chars().count() > 64
            || script.trim().is_empty()
            || script.chars().count() > MAX_SCRIPT
        {
            return Err(
                "标题 1–64 字，讲稿 1–480 字 · Enter a title (1–64) and script (1–480)".into(),
            );
        }
        let item = self
            .chapters
            .get_mut(idx)
            .ok_or("选择章节 · Select a chapter")?;
        item.heading = compact(title, 64);
        item.script = script.trim().to_string();
        item.edited = true;
        self.durations.clear();
        Ok(())
    }

    pub fn cues(&self) -> Vec<Cue> {
        let mut cues = Vec::new();
        let mut start_ms = 0;
        for (chapter, c) in self.chapters.iter().enumerate() {
            for (voice, text) in c.lines(self.format, self.zh) {
                let duration = self
                    .durations
                    .get(cues.len())
                    .copied()
                    .unwrap_or_else(|| estimated_ms(&text));
                let end_ms = start_ms + duration;
                cues.push(Cue {
                    chapter,
                    voice,
                    text,
                    start_ms,
                    end_ms,
                    title: c.heading.clone(),
                    citation: c.citation(),
                });
                start_ms = end_ms;
            }
        }
        cues
    }

    pub fn apply_durations(&mut self, durations: &[u32]) -> bool {
        if durations.len() != self.cues().len()
            || durations.iter().any(|&n| !(1..=120000).contains(&n))
        {
            return false;
        }
        self.durations = durations.to_vec();
        true
    }

    pub fn timed(&self) -> bool {
        !self.durations.is_empty()
    }

    pub fn markdown(&self) -> String {
        let mut out = String::new();
        for (i, c) in self.chapters.iter().enumerate() {
            out.push_str(&format!("## {:02} · {}\n\n", i + 1, c.heading));
            for (speaker, line) in c.lines(self.format, self.zh) {
                out.push_str(&format!(
                    "**{}**　{line}\n\n",
                    if speaker == 0 { "A" } else { "B" }
                ));
            }
            out.push_str(&format!("> {}\n\n", c.citation()));
        }
        out
    }

    pub fn pptx(&self) -> Result<Vec<u8>, String> {
        let pages = self
            .chapters
            .iter()
            .map(|c| PptxSlide {
                title: c.heading.clone(),
                body: format!("{}\n\n{}", c.script, c.citation()),
                notes: c
                    .lines(self.format, self.zh)
                    .into_iter()
                    .map(|(_, s)| s)
                    .collect::<Vec<_>>()
                    .join("\n"),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        export_slides_to_pptx(&pages).map_err(|e| e.to_string())
    }

    /// Invoked by an explicit save. Local and restricted sources must not use
    /// this path without first going through the audience review flow.
    pub fn save_deck(&self, s: &mut WorkspaceSnapshot) -> Result<u64, String> {
        let ws = s
            .workspaces
            .iter()
            .find(|w| w.id == self.workspace)
            .ok_or("Workspace changed")?;
        let ws_name = ws.name.clone();
        let Some(first) = self.chapters.first() else {
            return Err("No sources".into());
        };
        let title = format!(
            "{} · {}",
            if self.zh { "讲解" } else { "Lesson" },
            compact(&first.heading, 44)
        );
        let doc_id = project::add_item(s, None, &title, "slides");
        let meta = s.docs.last_mut().ok_or("Document missing")?;
        meta.workspace_id = self.workspace;
        meta.location = ws_name;
        let pages = self
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| SlidePage {
                id: i as u64 + 1,
                title: c.heading.clone(),
                subtitle: c.citation(),
                bullets: split_sentences(&c.script),
                accent_hex: ["#2156DF", "#087D62", "#754ACE"][i % 3].to_string(),
                notes: c
                    .lines(self.format, self.zh)
                    .into_iter()
                    .map(|(_, s)| s)
                    .collect::<Vec<_>>()
                    .join("\n"),
                elements: vec![],
            })
            .collect();
        s.slides.push(SlideDeck {
            doc_id,
            title,
            revision: 1,
            pages,
        });
        Ok(doc_id)
    }
}

pub fn stamp(ms: u32) -> String {
    let seconds = ms / 1000;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn srt_time(t: u32) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        t / 3_600_000,
        t / 60_000 % 60,
        t / 1_000 % 60,
        t % 1000
    )
}

pub fn srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}  {}\n\n",
            i + 1,
            srt_time(c.start_ms),
            srt_time(c.end_ms),
            if c.voice == 0 { "A" } else { "B" },
            c.text
                .replace(['\r', '\n'], " ")
                .replace('<', "‹")
                .replace('>', "›")
        ));
    }
    out
}

pub fn fingerprint(e: &Evidence) -> String {
    digest(&format!(
        "{}|{}|{}|{}",
        e.id, e.locator, e.revision, e.snippet
    ))
}
