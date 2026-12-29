use super::{OpenLarkAppView, OpenLarkTheme};
use crate::caret_text::CaretTextLine;
use jian_kit::prelude::*;
use jian_platform::{byte_to_utf16_offset, utf16_to_byte_offset};
use jian_ui::{prelude::*, Modifiers};

// A text run is not a flex box. Measure the actual painted run at render time
// for centering (including fallback CJK fonts). The estimate only reserves space.
pub(crate) fn label_width(label: &str, px: f32) -> f32 {
    (label
        .chars()
        .map(|ch| match ch {
            'i' | 'l' | 'I' | '!' | '.' | ',' | ' ' | ':' | ';' | '|' => 0.35,
            'm' | 'w' | 'M' | 'W' | '@' => 0.96,
            _ if ch.is_ascii_uppercase() => 0.72,
            _ if ch.is_ascii() => 0.59,
            _ => 1.0,
        })
        .sum::<f32>()
        * px)
        .ceil()
        + 2.
}

pub(super) fn caption(label: &str, px: f32, weight: u16, ink: Color) -> Div {
    div()
        .w(label_width(label, px))
        .h((px * 1.5).ceil())
        .flex_shrink_0()
        .child(crate::icons::CenteredTextElement::new(
            label, px, weight, ink,
        ))
}

type View = OpenLarkAppView;

fn target(
    id: &str,
    label: &str,
    entity: Entity<View>,
    act: impl Fn(&mut View, &mut Context<View>) + 'static,
) -> Div {
    h_flex()
        .id(id.to_owned())
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .a11y_role(jian_ui::accesskit::Role::Button)
        .a11y_label(label.to_owned())
        .on_click(move |_, _, app| {
            entity.update(app, |v, c| {
                act(v, c);
                c.notify()
            })
        })
}
pub fn button(
    id: &str,
    label: &str,
    primary: bool,
    theme: OpenLarkTheme,
    entity: Entity<View>,
    act: impl Fn(&mut View, &mut Context<View>) + 'static,
) -> Div {
    let k = theme.kit;
    let (background, stroke, ink) = if primary {
        (k.accent, k.accent, Color::WHITE)
    } else {
        (theme.surface_card, k.border, k.text_primary)
    };
    target(id, label, entity, act)
        .h(32.)
        .px(12.)
        .rounded(8.)
        .border_1()
        .border_color(stroke)
        .bg(background)
        .hover(move |s| {
            if primary {
                s.bg(k.accent_hover).border_color(k.accent_hover)
            } else {
                s.bg(theme.callout_bg).border_color(theme.callout_border)
            }
        })
        .child(caption(label, 13., if primary { 600 } else { 500 }, ink))
}
pub fn link(
    id: &str,
    label: &str,
    primary: bool,
    theme: OpenLarkTheme,
    entity: Entity<View>,
    act: impl Fn(&mut View, &mut Context<View>) + 'static,
) -> Div {
    let k = theme.kit;
    target(id, label, entity, act)
        .px(5.)
        .h(30.)
        .rounded(6.)
        .hover(move |s| s.bg(theme.active_bg))
        .child(caption(
            label,
            13.,
            if primary { 600 } else { 500 },
            if primary { k.accent } else { k.text_secondary },
        ))
}
pub fn tab(
    id: &str,
    label: &str,
    active: bool,
    theme: OpenLarkTheme,
    entity: Entity<View>,
    act: impl Fn(&mut View, &mut Context<View>) + 'static,
) -> Div {
    let k = theme.kit;
    let ink = if active { k.accent } else { k.text_secondary };
    let w = label_width(label, 14.) + 16.;
    target(id, label, entity, act)
        .flex_col()
        .w(w)
        .h(40.)
        .when(!active, |d| {
            d.rounded(6.).hover(move |s| s.bg(theme.hover_bg))
        })
        .child(
            div()
                .w_full()
                .h(38.)
                .child(crate::icons::CenteredTextElement::new(
                    label,
                    14.,
                    if active { 650 } else { 500 },
                    ink,
                )),
        )
        .child(div().w_full().h(2.).when(active, |d| d.bg(k.accent)))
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
    let query = id == "hub-query";
    let px = if query { 16. } else { 13. };
    let scale = px / 13.;
    let inset = if query { 5. } else { 10. };
    let line_height = if query { 24. } else { 20. };
    let padding = if query { 10. } else { 6. };
    let visible_width = (width - 2. * inset - 8.).max(48.);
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
            if x + (advance(ch) * scale) > visible_width && i > last {
                starts.push(i);
                last = i;
                x = 0.;
            }
            x += advance(ch) * scale;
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
                .size(px)
                .placeholder(if value.is_empty() {
                    placeholder.to_owned()
                } else {
                    String::new()
                })
                .placeholder_color(k.text_muted)
                .color(k.text_primary)
                .caret_color(k.accent);
            div().h(line_height).w_full().flex_shrink_0().child(line)
        })
        .collect::<Vec<_>>();
    let key_initial = state.clone();
    let click_initial = state.clone();
    v_flex()
        .id(name.clone())
        .w_full()
        .min_w(0.)
        .h(if query {
            44.
        } else {
            14. + line_height * rows as f32
        })
        .px(inset)
        .py(padding)
        .overflow_hidden()
        .flex_shrink_0()
        .rounded(8.)
        .when(!query, |d| {
            d.border_1()
                .border_color(if focused { k.accent } else { k.border })
        })
        .bg(if focused && anchor != focus {
            theme.active_bg
        } else {
            theme.surface_card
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
                        + ((ev.position.y - bounds.origin.y - padding) / line_height).max(0.)
                            as usize)
                        .min(starts.len() - 1);
                    let value = field.value();
                    let mut pos = starts[line].min(value.len());
                    let end = starts
                        .get(line + 1)
                        .copied()
                        .unwrap_or(value.len())
                        .min(value.len());
                    let mut x = ev.position.x - bounds.origin.x - inset;
                    if let Some(rest) = value.get(pos..end) {
                        for ch in rest.chars() {
                            if x < (advance(ch) * scale) * 0.5 || ch == '\n' {
                                break;
                            }
                            x -= advance(ch) * scale;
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
