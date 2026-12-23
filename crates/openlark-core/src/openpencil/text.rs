//! Text styling and line breaking shared by the canvas and the SVG exporter.

use serde_json::Value;

use super::style::{color, number, OpColor};
use super::{is_wide_char, OpDocument, OpNode};

const DEFAULT_SIZE: f32 = 13.0;
const DEFAULT_LINE_HEIGHT: f32 = 1.2;
/// Text that must shrink to its box never goes below this share of its size.
const MIN_SHRINK: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpTextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// One restyled stretch of the text, as byte offsets.
#[derive(Debug, Clone, PartialEq)]
pub struct OpTextRun {
    pub start: usize,
    pub end: usize,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color: Option<OpColor>,
}

/// One visual line, as byte offsets, with its left edge inside the box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpTextLine {
    pub start: usize,
    pub end: usize,
    pub x: f32,
    pub width: f32,
    /// Extra advance after each space when the line is justified.
    pub space_extra: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct OpTextStyle {
    pub text: String,
    /// Covers the whole text, in order.
    pub runs: Vec<OpTextRun>,
    pub family: String,
    pub size: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub align: OpTextAlign,
    /// Break at the box edge. Otherwise the text keeps one line per paragraph.
    pub wrap: bool,
    pub lines: Vec<OpTextLine>,
}

/// Measures one stretch of text: text, family, size, weight, italic.
pub type MeasureText<'a> = dyn FnMut(&str, &str, f32, u16, bool) -> f32 + 'a;

impl OpTextStyle {
    /// Baseline-to-baseline distance.
    pub fn line_advance(&self) -> f32 {
        self.size * self.line_height
    }

    /// Runs clipped to `[start, end)`.
    pub fn runs_in(&self, start: usize, end: usize) -> impl Iterator<Item = OpTextRun> + '_ {
        self.runs.iter().filter_map(move |run| {
            let (from, to) = (run.start.max(start), run.end.min(end));
            (from < to).then(|| OpTextRun {
                start: from,
                end: to,
                ..run.clone()
            })
        })
    }

    fn width(&self, start: usize, end: usize, measure: &mut MeasureText<'_>) -> f32 {
        let mut width = 0.0;
        for run in self.runs_in(start, end) {
            let slice = &self.text[run.start..run.end];
            width += measure(slice, &self.family, run.size, run.weight, run.italic);
            width += self.letter_spacing * slice.chars().count() as f32;
        }
        width
    }

    /// Breaks the text for a box `box_width` wide and places every line.
    pub fn layout(&mut self, box_width: f32, measure: &mut MeasureText<'_>) {
        // Fonts differ slightly between machines; a line that fit exactly where
        // it was designed must not spill one character onto a new line here.
        let slack = (box_width * 0.05).ceil().min((self.size * 0.5).ceil());
        let limit = if self.wrap && box_width > 0.0 {
            box_width + slack
        } else {
            f32::INFINITY
        };
        let mut spans = Vec::new();
        let mut start = 0;
        for paragraph in self.text.split('\n') {
            let end = start + paragraph.len();
            self.break_paragraph(start, end, limit, measure, &mut spans);
            start = end + 1;
        }
        let mut widths: Vec<f32> = spans
            .iter()
            .map(|&(a, b)| self.width(a, b, measure))
            .collect();
        let widest = widths.iter().copied().fold(0.0, f32::max);
        if !self.wrap && box_width > 0.0 && widest > box_width + 0.5 {
            let scale = (box_width / widest).clamp(MIN_SHRINK, 1.0);
            self.size *= scale;
            self.letter_spacing *= scale;
            for run in &mut self.runs {
                run.size *= scale;
            }
            for width in &mut widths {
                *width *= scale;
            }
        }
        let last = spans.len().saturating_sub(1);
        self.lines = spans
            .into_iter()
            .zip(widths)
            .enumerate()
            .map(|(index, ((start, end), width))| {
                let spare = (box_width - (width - self.letter_spacing)).max(0.0);
                let spaces = self.text[start..end].matches(' ').count();
                let justify = self.align == OpTextAlign::Justify && index != last && spaces > 0;
                OpTextLine {
                    start,
                    end,
                    x: match self.align {
                        OpTextAlign::Center => spare / 2.0,
                        OpTextAlign::Right => spare,
                        _ => 0.0,
                    },
                    width,
                    space_extra: if justify { spare / spaces as f32 } else { 0.0 },
                }
            })
            .collect();
    }

    fn break_paragraph(
        &self,
        start: usize,
        end: usize,
        limit: f32,
        measure: &mut MeasureText<'_>,
        out: &mut Vec<(usize, usize)>,
    ) {
        if limit.is_infinite() || self.width(start, end, measure) <= limit {
            out.push((start, end));
            return;
        }
        let trim = |from: usize, to: usize| from + self.text[from..to].trim_end().len();
        let mut line_start = start;
        let mut used = 0.0;
        for (from, to) in break_units(&self.text, start, end) {
            // Trailing spaces hang past the edge instead of forcing a break.
            let visible = self.width(from, trim(from, to), measure);
            if used + visible > limit && from > line_start {
                out.push((line_start, trim(line_start, from)));
                line_start = from;
                used = 0.0;
            }
            let full = self.width(from, to, measure);
            if visible > limit {
                // One word wider than the box breaks between characters.
                for (offset, ch) in self.text[from..to].char_indices() {
                    let at = from + offset;
                    let advance = self.width(at, at + ch.len_utf8(), measure);
                    if used + advance > limit && at > line_start {
                        out.push((line_start, at));
                        line_start = at;
                        used = 0.0;
                    }
                    used += advance;
                }
            } else {
                used += full;
            }
        }
        if line_start < end || line_start == start {
            out.push((line_start, end));
        }
    }
}

/// Splits `[start, end)` where a line may break: after spaces and hyphens, and
/// around wide characters except where punctuation must stay attached.
fn break_units(text: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let mut units = Vec::new();
    let mut unit_start = start;
    let mut previous: Option<char> = None;
    for (offset, ch) in text[start..end].char_indices() {
        let at = start + offset;
        if let Some(before) = previous {
            let after_gap = before.is_whitespace() && !ch.is_whitespace();
            let after_hyphen = before == '-' && ch.is_alphabetic();
            let wide = is_wide_char(before) || is_wide_char(ch);
            let attached = is_closing(ch) || is_opening(before) || ch.is_whitespace();
            if (after_gap || after_hyphen || wide) && !attached {
                units.push((unit_start, at));
                unit_start = at;
            }
        }
        previous = Some(ch);
    }
    if unit_start < end {
        units.push((unit_start, end));
    }
    units
}

fn is_closing(ch: char) -> bool {
    "，。、；：？！）】》」』”’…—·,.;:?!)]}%".contains(ch)
}

fn is_opening(ch: char) -> bool {
    "（【《「『“‘([{".contains(ch)
}

/// Average glyph widths, for places without a font engine.
pub fn estimate_width(text: &str, _family: &str, size: f32, weight: u16, _italic: bool) -> f32 {
    let em: f32 = text
        .chars()
        .map(|ch| match ch {
            _ if is_wide_char(ch) => 1.0,
            _ if ch.is_whitespace() => 0.28,
            'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.28,
            'f' | 't' | 'r' | '(' | ')' | '-' | '/' => 0.38,
            'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.88,
            _ if ch.is_uppercase() => 0.68,
            _ => 0.57,
        })
        .sum();
    em * size * if weight >= 600 { 1.05 } else { 1.0 }
}

/// Only a plain multiplier counts, as in OP Studio: a larger number is a pixel
/// value from another tool, and the box was laid out with the default.
fn line_height_multiplier(authored: Option<f32>) -> f32 {
    authored
        .filter(|value| *value > 0.0 && *value <= 4.0)
        .unwrap_or(DEFAULT_LINE_HEIGHT)
}

pub(super) fn resolve_text(doc: &OpDocument, node: &OpNode) -> OpTextStyle {
    let string = |key: &str| node.extra.get(key).and_then(Value::as_str);
    let flag = |key: &str| {
        node.extra
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let size = node
        .font_size
        .filter(|size| *size > 0.0)
        .unwrap_or(DEFAULT_SIZE);
    let weight = node.font_weight.unwrap_or(400);
    let text = node.content.clone().unwrap_or_default();
    let base = OpTextRun {
        start: 0,
        end: text.len(),
        size,
        weight,
        italic: string("fontStyle") == Some("italic"),
        underline: flag("underline"),
        strikethrough: flag("strikethrough"),
        color: None,
    };
    let runs = styled_runs(doc, node, &text, &base).unwrap_or_else(|| vec![base]);
    let family = node.font_family.as_deref().unwrap_or_default();
    OpTextStyle {
        text,
        runs,
        family: doc.resolve_color(family).trim().to_string(),
        size,
        line_height: line_height_multiplier(node.line_height),
        letter_spacing: number(&node.extra, "letterSpacing").unwrap_or(0.0),
        align: match node.text_align.as_deref() {
            Some("center") => OpTextAlign::Center,
            Some("right" | "end") => OpTextAlign::Right,
            Some("justify") => OpTextAlign::Justify,
            _ => OpTextAlign::Left,
        },
        wrap: string("textGrowth").is_some_and(|growth| growth.starts_with("fixed-width")),
        lines: Vec::new(),
    }
}

/// Styled segments parked by [`super::wire`], while they still match the text.
fn styled_runs(
    doc: &OpDocument,
    node: &OpNode,
    text: &str,
    base: &OpTextRun,
) -> Option<Vec<OpTextRun>> {
    let lifted = node.extra.get(super::wire::LIFTED_KEY)?.get("content")?;
    if lifted.get("value")?.as_str()? != text {
        return None;
    }
    let mut at = 0;
    let mut runs = Vec::new();
    for segment in lifted.get("raw")?.as_array()? {
        let Some(piece) = segment.get("text").and_then(Value::as_str) else {
            continue;
        };
        let flag = |key: &str| segment.get(key).and_then(Value::as_bool);
        let start = at;
        at += piece.len();
        runs.push(OpTextRun {
            start,
            end: at,
            size: segment
                .get("fontSize")
                .and_then(Value::as_f64)
                .map_or(base.size, |v| v as f32),
            weight: segment
                .get("fontWeight")
                .and_then(Value::as_u64)
                .map_or(base.weight, |v| v as u16),
            italic: match segment.get("fontStyle").and_then(Value::as_str) {
                Some(style) => style == "italic",
                None => base.italic,
            },
            underline: flag("underline").unwrap_or(base.underline),
            strikethrough: flag("strikethrough").unwrap_or(base.strikethrough),
            color: segment
                .get("fill")
                .and_then(Value::as_str)
                .and_then(|raw| color(doc, raw)),
        });
    }
    (at == text.len() && !runs.is_empty()).then_some(runs)
}
