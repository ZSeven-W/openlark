use jian_kit::{parse_markdown, InlineSpan, MarkdownBlock};
use jian_ui::prelude::*;

use crate::theme::OpenLarkTheme;

/// Wrap text into visual-width lines (CJK / wide chars = 2 units, ASCII = 1 unit)
/// so `jian_ui::text()` never overflows narrow cards or mobile screens.
pub fn wrap_text_lines(input: &str, max_units: usize) -> Vec<String> {
    let limit = max_units.max(8);
    let mut lines = Vec::new();
    for raw_line in input.split('\n') {
        if raw_line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut buf = String::new();
        let mut units = 0usize;
        for ch in raw_line.chars() {
            let w = if ch.is_ascii() { 1 } else { 2 };
            if units + w > limit && !buf.is_empty() {
                let line = std::mem::take(&mut buf);
                // Keep a word whole unless it takes up most of the line on its own.
                let word = line.rfind(' ').map(|at| at + 1).filter(|&at| {
                    let tail = &line[at..];
                    !tail.is_empty() && tail.is_ascii() && ch.is_ascii_graphic() && at * 3 > line.len()
                });
                match word {
                    Some(at) => {
                        buf.push_str(&line[at..]);
                        lines.push(line[..at].trim_end().to_string());
                    }
                    None => lines.push(line),
                }
                units = buf.len();
            }
            if ch == ' ' && buf.is_empty() && !lines.is_empty() && units == 0 {
                continue;
            }
            buf.push(ch);
            units += w;
        }
        if !buf.is_empty() {
            lines.push(buf);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Render multi-line wrapped text as a `v_flex()` column.
pub fn wrapped_text(
    content: &str,
    max_units: usize,
    size: f32,
    color: Color,
    weight: u16,
) -> Div {
    let mut col = v_flex().w_full().gap(2.0);
    for line in wrap_text_lines(content, max_units) {
        col = col.child(text(line).size(size).color(color).weight(weight));
    }
    col
}

fn wrap_inline_spans(spans: &[InlineSpan], max_units: usize) -> Vec<Vec<InlineSpan>> {
    let limit = max_units.max(16);
    let mut lines: Vec<Vec<InlineSpan>> = vec![Vec::new()];
    let mut units = 0usize;

    let push_chunk = |line: &mut Vec<InlineSpan>, variant: &InlineSpan, s: String| {
        if s.is_empty() {
            return;
        }
        let span = match variant {
            InlineSpan::Plain(_) => InlineSpan::Plain(s),
            InlineSpan::Bold(_) => InlineSpan::Bold(s),
            InlineSpan::Code(_) => InlineSpan::Code(s),
        };
        line.push(span);
    };

    for span in spans {
        let raw = match span {
            InlineSpan::Plain(s) | InlineSpan::Bold(s) | InlineSpan::Code(s) => s.as_str(),
        };
        if matches!(span, InlineSpan::Code(_)) {
            let code_units: usize = raw.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
            let extra = code_units + 2;
            if units > 0 && units + extra > limit {
                lines.push(Vec::new());
                units = 0;
            }
            push_chunk(lines.last_mut().unwrap(), span, raw.to_string());
            units += extra;
            continue;
        }

        let mut buf = String::new();
        for ch in raw.chars() {
            let w = if ch.is_ascii() { 1 } else { 2 };
            if units + w > limit && (units > 0 || !buf.is_empty()) {
                push_chunk(lines.last_mut().unwrap(), span, std::mem::take(&mut buf));
                lines.push(Vec::new());
                units = 0;
            }
            buf.push(ch);
            units += w;
        }
        push_chunk(lines.last_mut().unwrap(), span, buf);
    }

    lines.retain(|l| !l.is_empty());
    if lines.is_empty() {
        lines.push(Vec::new());
    }
    lines
}

fn render_wrapped_inline_spans(
    spans: &[InlineSpan],
    max_units: usize,
    font_size: f32,
    default_weight: u16,
    theme: OpenLarkTheme,
) -> Div {
    let mut col = v_flex().w_full().gap(4.0);
    for line in wrap_inline_spans(spans, max_units) {
        let mut row = h_flex().w_full().items_center();
        for span in line {
            match span {
                InlineSpan::Plain(s) => {
                    row = row.child(
                        text(s)
                            .size(font_size)
                            .weight(default_weight)
                            .color(theme.kit.text_primary),
                    );
                }
                InlineSpan::Bold(s) => {
                    row = row.child(
                        text(s)
                            .size(font_size)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    );
                }
                InlineSpan::Code(s) => {
                    row = row.child(
                        div()
                            .px(5.0)
                            .py(1.0)
                            .mx(2.0)
                            .rounded(4.0)
                            .bg(theme.active_bg)
                            .child(
                                text(s)
                                    .font_family("monospace")
                                    .size((font_size - 1.0).max(11.0))
                                    .color(theme.kit.accent),
                            ),
                    );
                }
            }
        }
        col = col.child(row);
    }
    col
}

/// Render Markdown blocks (`heading`, `paragraph`, `list`, `code`) with CJK-aware line wrapping
/// and crisp inline formatting (`**bold**`, `*italic*`, `` `code` ``) so assistant replies fit cleanly
/// inside narrow cards or full-width modals without raw `**` markers.
pub fn wrapped_markdown(
    content: &str,
    max_units: usize,
    font_size: f32,
    theme: OpenLarkTheme,
) -> Div {
    let blocks = parse_markdown(content);
    let mut col = v_flex().w_full().gap(8.0);
    for block in blocks {
        match block {
            MarkdownBlock::Heading { level, spans } => {
                let h_size = match level {
                    1 => font_size + 3.0,
                    2 => font_size + 2.0,
                    _ => font_size + 1.0,
                };
                col = col.child(render_wrapped_inline_spans(
                    &spans, max_units, h_size, 700, theme,
                ));
            }
            MarkdownBlock::Paragraph(spans) => {
                col = col.child(render_wrapped_inline_spans(
                    &spans, max_units, font_size, 400, theme,
                ));
            }
            MarkdownBlock::ListItem { marker, spans } => {
                col = col.child(
                    h_flex()
                        .w_full()
                        .pl(4.0)
                        .gap(6.0)
                        .items_start()
                        .child(
                            div().pt(1.0).child(
                                text(marker)
                                    .size(font_size)
                                    .weight(700)
                                    .color(theme.kit.accent),
                            ),
                        )
                        .child(div().flex_1().min_w(0.0).child(
                            render_wrapped_inline_spans(
                                &spans,
                                max_units.saturating_sub(3),
                                font_size,
                                400,
                                theme,
                            ),
                        )),
                );
            }
            MarkdownBlock::CodeBlock { language, code } => {
                let mut code_box = v_flex()
                    .w_full()
                    .p(10.0)
                    .gap(4.0)
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0);
                if let Some(lang) = language {
                    code_box = code_box.child(
                        text(lang)
                            .size((font_size - 2.0).max(10.0))
                            .color(theme.kit.text_muted),
                    );
                }
                for line in wrap_text_lines(&code, max_units.saturating_sub(4)) {
                    code_box = code_box.child(
                        text(line)
                            .font_family("monospace")
                            .size((font_size - 1.0).max(11.0))
                            .color(theme.kit.text_primary),
                    );
                }
                col = col.child(code_box);
            }
        }
    }
    col
}

/// Parse `#RRGGBB` into `jian_ui::Color`.
pub fn hex_color(hex: &str, fallback: Color) -> Color {
    let s = hex.trim().trim_start_matches('#');
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return Color::rgb_u8(r, g, b);
        }
    }
    fallback
}
