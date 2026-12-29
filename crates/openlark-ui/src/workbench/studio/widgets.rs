use super::*;
use crate::{icons, text_wrap::wrapped_text};

pub(super) struct Ui<'a> {
    pub v: &'a View,
    pub st: &'a State,
    pub t: Theme,
    pub e: Entity<View>,
    pub w: f32,
    pub win: &'a Window,
}

pub(super) fn col() -> Div {
    v_flex().w_full().min_w(0.).gap(10.).flex_shrink_0()
}
pub(super) fn row() -> Div {
    h_flex()
        .w_full()
        .min_w(0.)
        .gap(7.)
        .items_center()
        .flex_wrap()
        .flex_shrink_0()
}

impl Ui<'_> {
    pub fn label(&self, zh: &'static str, en: &'static str) -> &'static str {
        tr(self.v, zh, en)
    }
    pub fn button(
        &self,
        key: &str,
        label: &str,
        selected: bool,
        action: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::button(
            &format!("studio-{key}"),
            label,
            selected,
            self.t,
            self.e.clone(),
            move |v, c| {
                bind(v);
                action(v, c)
            },
        )
    }
    pub fn choice(
        &self,
        key: &str,
        label: &str,
        selected: bool,
        action: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        let k = self.t.kit;
        let entity = self.e.clone();
        h_flex()
            .id(format!("studio-{key}"))
            .h(28.)
            .px(9.)
            .items_center()
            .rounded(7.)
            .bg(if selected {
                self.t.active_bg
            } else {
                self.t.surface_subtle
            })
            .cursor_pointer()
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(label.to_owned())
            .hover(|s| s.bg(self.t.hover_bg))
            .on_click(move |_, _, app| {
                entity.update(app, |v, c| {
                    bind(v);
                    action(v, c);
                    c.notify()
                })
            })
            .child(
                text(label.to_owned())
                    .size(12.)
                    .weight(if selected { 650 } else { 500 })
                    .color(if selected { k.accent } else { k.text_secondary }),
            )
    }
    pub fn body(&self, text: &str, width: f32) -> Div {
        wrapped_text(
            text,
            ((width - 8.) / 7.6).max(10.) as usize,
            13.,
            self.t.kit.text_primary,
            450,
        )
    }
    pub fn title(&self, text: &str, width: f32) -> Div {
        wrapped_text(
            text,
            ((width - 8.) / 8.4).max(10.) as usize,
            14.,
            self.t.kit.text_primary,
            650,
        )
    }
    pub fn subtle(&self, text: &str, width: f32) -> Div {
        wrapped_text(
            text,
            ((width - 8.) / 7.3).max(10.) as usize,
            12.,
            self.t.kit.text_secondary,
            450,
        )
    }
    pub fn badge(&self, text_value: &str, warning: bool) -> Div {
        let (color, bg) = if warning {
            (self.t.status_rev_fg, self.t.status_rev_bg)
        } else {
            (self.t.kit.accent, self.t.active_bg)
        };
        h_flex()
            .h(23.)
            .px(8.)
            .rounded(6.)
            .items_center()
            .bg(bg)
            .child(
                text(text_value.to_owned())
                    .size(11.5)
                    .weight(600)
                    .color(color),
            )
    }
    pub fn card(&self) -> Div {
        col()
            .rounded(12.)
            .border_1()
            .border_color(self.t.border_subtle)
            .p(15.)
            .bg(self.t.kit.surface)
    }
    pub fn inset(&self) -> Div {
        col().rounded(9.).p(11.).gap(6.).bg(self.t.surface_subtle)
    }
    pub fn heading(&self, index: usize, label: &str) -> Div {
        let (tone, bg, glyph) = match index {
            1 => (
                self.t.kit.accent,
                self.t.active_bg,
                icons::wiki(16., self.t.kit.accent),
            ),
            2 => (
                self.t.memory_accent,
                self.t.memory_soft,
                icons::sparkles(16., self.t.memory_accent),
            ),
            _ => (
                self.t.status_done_fg,
                self.t.status_done_bg,
                icons::bullet_list(16., self.t.status_done_fg),
            ),
        };
        row()
            .child(
                h_flex()
                    .w(30.)
                    .h(30.)
                    .rounded(9.)
                    .items_center()
                    .justify_center()
                    .bg(bg)
                    .child(glyph),
            )
            .child(
                text(label.to_owned())
                    .size(15.)
                    .weight(650)
                    .color(self.t.kit.text_primary),
            )
            .child(div().h(1.).flex_1().bg(self.t.border_subtle))
            .child(text(format!("0{index}")).size(11.).weight(600).color(tone))
    }
    pub fn pages(&self, key: &'static str, count: usize, current: usize, limit: usize) -> Div {
        let total = count.div_ceil(limit);
        let at = current.min(total.saturating_sub(1));
        let change = move |page| {
            move |v: &mut View, _: &mut Ctx| {
                let st = &mut v.workbench.studio;
                match key {
                    "proof" => st.preview_page = page,
                    "part" => st.section_page = page,
                    _ => st.source_page = page,
                }
                v.workbench.scroll = 0.;
            }
        };
        row()
            .child(self.choice(
                &format!("{key}-prev"),
                "←",
                false,
                change(at.saturating_sub(1)),
            ))
            .child(self.badge(&format!("{} / {}", at + 1, total), false))
            .child(self.choice(
                &format!("{key}-next"),
                "→",
                false,
                change((at + 1).min(total.saturating_sub(1))),
            ))
    }
}
