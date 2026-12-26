//! Keep visual rows at a fixed height and scroll to the caret when typing.
use super::*;
use crate::caret_text::CaretTextLine;
use jian_platform::{byte_to_utf16_offset, utf16_to_byte_offset};
use jian_ui::Modifiers;
use std::ops::Range;

const ROW: f32 = 21.;
const PAD: f32 = 10.;
const LINES: usize = 7;
const ID: &str = "feedback-message";

pub(super) struct Field {
    pub text: InputState,
    top: Option<usize>,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            text: InputState::new(""),
            top: None,
        }
    }
}

fn advance(ch: char) -> f32 {
    match ch {
        'i' | 'l' | '.' | ',' | ' ' | ':' | '!' => 4.,
        'W' | 'M' | 'w' | 'm' | '@' => 12.,
        c if c.is_ascii() => 8.4,
        _ => 14.,
    }
}

fn rows(value: &str, width: f32) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut x = 0.;
    for (pos, ch) in value.char_indices() {
        if ch == '\n' {
            lines.push(start..pos);
            start = pos + 1;
            x = 0.;
        } else {
            if x + advance(ch) > width && start < pos {
                lines.push(start..pos);
                start = pos;
                x = 0.;
            }
            x += advance(ch);
        }
    }
    lines.push(start..value.len());
    lines
}

fn position(value: &str, line: &Range<usize>, mut x: f32) -> u32 {
    let mut pos = line.start;
    for ch in value[line.clone()].chars() {
        if x < advance(ch) / 2. {
            break;
        }
        x -= advance(ch);
        pos += ch.len_utf8();
    }
    byte_to_utf16_offset(value, pos)
}

pub(super) fn render(
    input: &Entity<Field>,
    width: f32,
    label: &str,
    theme: OpenLarkTheme,
    win: &Window,
    cx: &Context<OpenLarkAppView>,
) -> Div {
    let field = cx.read_entity(input);
    let state = &field.text;
    let handle = state.focus_handle().clone();
    let focused = win.is_focused(&handle);
    let value = state.value();
    let max_width = width - 2. * PAD - 8.;
    let lines = rows(value, max_width);
    let (anchor, cursor) = state.selection_utf16();
    let byte = utf16_to_byte_offset(value, cursor);
    let row = lines.partition_point(|r| r.start <= byte).saturating_sub(1);
    let max_top = lines.len().saturating_sub(LINES);
    let top = field
        .top
        .unwrap_or_else(|| row.saturating_sub(LINES - 1))
        .min(max_top);
    let click = input.clone();
    let wheel = input.clone();
    let keys = input.clone();
    let kit = theme.kit;
    let mut area = v_flex()
        .id(ID)
        .w_full()
        .h(2. * PAD + ROW * LINES as f32 + 2.)
        .p(PAD)
        .overflow_hidden()
        .rounded(8.)
        .border_1()
        .border_color(if focused { kit.accent } else { kit.border })
        .bg(kit.surface)
        .track_focus(&handle)
        .key_context("TextArea")
        .a11y_role(jian_ui::accesskit::Role::MultilineTextInput)
        .a11y_label(label.to_owned())
        .a11y_value(value.to_owned())
        .on_click(move |ev, win, app| {
            win.focus(&handle);
            if let Some(rect) = win.element_bounds(&ID.into()) {
                click.update(app, |field, c| {
                    let value = field.text.value();
                    let lines = rows(value, max_width);
                    let i = top + ((ev.position.y - rect.origin.y - PAD) / ROW) as usize;
                    let pos = position(
                        value,
                        &lines[i.min(lines.len() - 1)],
                        ev.position.x - rect.origin.x - PAD,
                    );
                    field.text.set_selection_utf16(pos, pos);
                    c.notify()
                });
            }
        })
        .cursor(CursorStyle::Text)
        .on_scroll_wheel(move |ev, _, app| {
            if max_top == 0 {
                return false;
            }
            let next =
                (top as isize - ev.delta_y.signum() as isize).clamp(0, max_top as isize) as usize;
            if next == top {
                return false;
            }
            wheel.update(app, |f, c| {
                f.top = Some(next);
                c.notify()
            });
            true
        })
        .on_key_down(move |ev, _, app| {
            keys.update(app, |f, c| {
                let field = &mut f.text;
                let mods = ev.keystroke.modifiers;
                let extend = mods.contains(Modifiers::SHIFT);
                match ev.keystroke.key.as_str() {
                    "backspace" => field.backspace(),
                    "delete" => field.delete_forward(),
                    "arrowleft" => field.move_left(extend),
                    "arrowright" => field.move_right(extend),
                    "arrowup" | "arrowdown" | "home" | "end" => {
                        let (anchor, focus) = field.selection_utf16();
                        let value = field.value();
                        let byte = utf16_to_byte_offset(value, focus);
                        let lines = rows(value, max_width);
                        let i = lines.partition_point(|r| r.start <= byte).saturating_sub(1);
                        let x = value[lines[i].start..byte].chars().map(advance).sum();
                        let pos = match ev.keystroke.key.as_str() {
                            "arrowup" => position(value, &lines[i.saturating_sub(1)], x),
                            "arrowdown" => position(value, &lines[(i + 1).min(lines.len() - 1)], x),
                            "home" => byte_to_utf16_offset(value, lines[i].start),
                            _ => byte_to_utf16_offset(value, lines[i].end),
                        };
                        field.set_selection_utf16(if extend { anchor } else { pos }, pos);
                    }
                    "a" if mods.intersects(Modifiers::META | Modifiers::CONTROL) => {
                        field.select_all()
                    }
                    "enter" => field.insert_str("\n"),
                    "escape" | "tab" => return false,
                    _ if !mods
                        .intersects(Modifiers::CONTROL | Modifiers::META | Modifiers::ALT)
                        && !ev.raw_key.is_empty()
                        && !ev.raw_key.chars().any(char::is_control) =>
                    {
                        field.insert_str(&ev.raw_key)
                    }
                    _ => return false,
                }
                f.top = None;
                c.notify();
                true
            })
        });
    for (i, line) in lines.iter().enumerate().skip(top).take(LINES) {
        let caret = if focused && i == row {
            Some(byte - line.start)
        } else {
            None
        };
        area = area.child(
            div()
                .w_full()
                .h(ROW)
                .flex_shrink_0()
                .when(
                    focused && anchor != cursor && state.selected_text() == value,
                    |d| d.bg(theme.active_bg),
                )
                .child(
                    CaretTextLine::new(&value[line.clone()])
                        .caret(caret)
                        .size(13.5)
                        .color(kit.text_primary)
                        .caret_color(kit.accent),
                ),
        );
    }
    area
}

#[test]
fn wraps_without_losing_spaces_or_unicode() {
    let s = "A中\n\n😅 B\n";
    let r = rows(s, 24.);
    assert_eq!(
        r.iter().map(|line| &s[line.clone()]).collect::<Vec<_>>(),
        ["A中", "", "😅 ", "B", ""]
    );
    assert_eq!(position(s, &r[2], 14.), 6);
}
