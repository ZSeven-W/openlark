use super::{OpenLarkAppView, OpenLarkTheme};
use crate::caret_text::CaretTextLine;
use jian_kit::prelude::*;
use jian_platform::{byte_to_utf16_offset, utf16_to_byte_offset};
use jian_ui::{prelude::*, Modifiers};

pub fn button(
    id: &str,
    label: &str,
    primary: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    f: impl Fn(&mut OpenLarkAppView, &mut Context<OpenLarkAppView>) + 'static,
) -> Div {
    let k = theme.kit;
    h_flex()
        .id(id.to_owned())
        .h(32.)
        .px(12.)
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .rounded(7.)
        .border_1()
        .border_color(if primary { k.accent } else { k.border })
        .bg(if primary { k.accent } else { k.surface })
        .cursor_pointer()
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(label.to_owned())
        .when(!primary, |d| {
            d.hover(|s| s.bg(theme.active_bg).border_color(k.accent))
        })
        .on_click(move |_, _, app| {
            entity.update(app, |v, c| {
                f(v, c);
                c.notify()
            })
        })
        .child(
            text(label.to_owned())
                .size(13.)
                .weight(550)
                .color(if primary {
                    Color::WHITE
                } else {
                    k.text_primary
                }),
        )
}

fn advance(c: char) -> f32 {
    match c {
        'i' | 'l' | '.' | ' ' | ',' | '!' => 4.,
        'm' | 'w' | 'M' | 'W' | '@' => 11.,
        c if c.is_ascii() => 7.8,
        _ => 14.,
    }
}

fn edit(field: &mut InputState, key: &str, raw: &str, mods: Modifiers, multi: bool) -> bool {
    let shift = mods.contains(Modifiers::SHIFT);
    let command = mods.intersects(Modifiers::CONTROL | Modifiers::META);
    match key {
        "backspace" => field.backspace(),
        "delete" => field.delete_forward(),
        "arrowleft" => field.move_left(shift),
        "arrowright" => field.move_right(shift),
        "home" | "end" => {
            let pos = if key == "end" {
                field.value().encode_utf16().count() as u32
            } else {
                0
            };
            field.set_selection_utf16(
                if shift {
                    field.selection_utf16().0
                } else {
                    pos
                },
                pos,
            );
        }
        "a" if command => field.select_all(),
        "enter" if multi => field.insert_str("\n"),
        _ if !command
            && !mods.contains(Modifiers::ALT)
            && !raw.is_empty()
            && !raw.chars().any(char::is_control)
            && field.value().len() < if multi { 1_048_576 } else { 16384 } =>
        {
            field.insert_str(raw)
        }
        _ => return false,
    }
    true
}

pub fn input(
    id: &str,
    placeholder: &str,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    view: &OpenLarkAppView,
) -> Div {
    field(id, placeholder, theme, entity, window, view, None)
}

pub(super) fn field(
    id: &str,
    placeholder: &str,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    view: &OpenLarkAppView,
    area: Option<(f32, usize)>,
) -> Div {
    let state = view
        .workbench
        .fields
        .get(id)
        .cloned()
        .unwrap_or_else(|| InputState::new(""));
    let k = theme.kit;
    let handle = state.focus_handle().clone();
    let focused = window.is_focused(&handle);
    let key_name = id.to_owned();
    let click_name = key_name.clone();
    let click = entity.clone();
    let name = key_name.clone();
    let secret = id.contains("password")
        || id.contains("secret")
        || id.contains("passphrase")
        || id.ends_with("-key");
    let (width, rows) = area.unwrap_or_else(|| {
        let w = window
            .element_bounds(&name.clone().into())
            .map(|r| r.size.x)
            .unwrap_or(340.);
        (w, 1)
    });
    let visible_width = (width - 30.).max(48.);
    let (anchor, focus) = state.selection_utf16();
    let value = state.value();
    let cursor = utf16_to_byte_offset(value, focus);
    let mut starts = vec![0usize];
    let mut x = 0.;
    let mut last = 0;
    for (i, ch) in value.char_indices() {
        if ch == '\n' && area.is_some() {
            starts.push(i + 1);
            last = i + 1;
            x = 0.;
        } else {
            if x + advance(ch) > visible_width && i > last {
                starts.push(i);
                last = i;
                x = 0.;
            }
            x += advance(ch);
        }
    }
    let current = starts.partition_point(|s| *s <= cursor).saturating_sub(1);
    let top = if focused {
        current.saturating_sub(rows - 1)
    } else {
        0
    };
    let displayed = starts
        .iter()
        .enumerate()
        .skip(top)
        .take(rows)
        .map(|(i, &from)| {
            let to = starts.get(i + 1).copied().unwrap_or(value.len());
            let line = value[from..to].trim_end_matches('\n');
            let shown = if secret {
                "•".repeat(line.chars().count())
            } else {
                line.to_string()
            };
            let caret = if focused && current == i {
                let pos = (cursor - from).min(line.len());
                Some(if secret {
                    line[..pos].chars().count() * '•'.len_utf8()
                } else {
                    pos
                })
            } else {
                None
            };
            let line = CaretTextLine::new(shown)
                .caret(caret)
                .size(13.)
                .placeholder(if value.is_empty() {
                    placeholder.to_owned()
                } else {
                    String::new()
                })
                .placeholder_color(k.text_muted)
                .color(k.text_primary)
                .caret_color(k.accent);
            div().h(20.).w_full().flex_shrink_0().child(line)
        })
        .collect::<Vec<_>>();
    let key_initial = state.clone();
    let click_initial = state.clone();
    v_flex()
        .id(name.clone())
        .w_full()
        .min_w(0.)
        .h(14. + 20. * rows as f32)
        .px(10.)
        .py(6.)
        .overflow_hidden()
        .flex_shrink_0()
        .rounded(7.)
        .border_1()
        .border_color(if focused { k.accent } else { k.border })
        .bg(if focused && anchor != focus {
            theme.active_bg
        } else {
            k.surface
        })
        .track_focus(&handle)
        .key_context("TextArea")
        .cursor(CursorStyle::Text)
        .a11y_role(if area.is_some() {
            jian_ui::accesskit::Role::MultilineTextInput
        } else {
            jian_ui::accesskit::Role::TextInput
        })
        .a11y_label(placeholder.to_owned())
        .on_click(move |ev, win, app| {
            win.focus(&handle);
            let bounds = win.element_bounds(&name.clone().into());
            click.update(app, |v, c| {
                let field = v
                    .workbench
                    .fields
                    .entry(click_name.clone())
                    .or_insert_with(|| click_initial.clone());
                if let Some(bounds) = bounds {
                    let line = (top
                        + ((ev.position.y - bounds.origin.y - 6.) / 20.).max(0.) as usize)
                        .min(starts.len() - 1);
                    let value = field.value();
                    let mut pos = starts[line].min(value.len());
                    let end = starts
                        .get(line + 1)
                        .copied()
                        .unwrap_or(value.len())
                        .min(value.len());
                    let mut x = ev.position.x - bounds.origin.x - 10.;
                    if let Some(rest) = value.get(pos..end) {
                        for ch in rest.chars() {
                            if x < advance(ch) * 0.5 || ch == '\n' {
                                break;
                            }
                            x -= advance(ch);
                            pos += ch.len_utf8();
                        }
                        let off = byte_to_utf16_offset(value, pos);
                        field.set_selection_utf16(off, off);
                    }
                }
                c.notify();
            });
        })
        .on_key_down(move |ev, _, app| {
            entity.update(app, |v, c| {
                let field = v
                    .workbench
                    .fields
                    .entry(key_name.clone())
                    .or_insert_with(|| key_initial.clone());
                let changed = edit(
                    field,
                    ev.keystroke.key.as_str(),
                    &ev.raw_key,
                    ev.keystroke.modifiers,
                    area.is_some(),
                );
                if changed {
                    c.notify()
                }
                changed
            })
        })
        .children(displayed)
}
