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
        let id = format!("studio-{key}");
        let on_click = move |v: &mut View, c: &mut Ctx| {
            bind(v);
            action(v, c)
        };
        if key.starts_with("audience-") {
            return controls::tab(&id, label, selected, self.t, self.e.clone(), on_click);
        }
        let soft = key.starts_with("kind-") || key.starts_with("toggle-");
        controls::link(&id, label, selected, self.t, self.e.clone(), on_click)
            .when(soft, |d| d.px(8.).rounded(7.))
            .when(soft && selected, |d| d.bg(self.t.active_bg))
    }
    pub fn body(&self, text: &str, width: f32) -> Div {
        wrapped_text(
            text,
            ((width - 6.) / 8.2).max(10.) as usize,
            14.,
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
            .h(24.)
            .px(8.)
            .rounded(6.)
            .items_center()
            .justify_center()
            .bg(bg)
            .child(controls::caption(text_value, 12., 600, color))
    }
    pub fn line(&self) -> Div {
        div().w_full().h(1.).flex_shrink_0().bg(self.t.kit.border)
    }
    pub fn card(&self) -> Div {
        col()
            .rounded(12.)
            .border_1()
            .border_color(self.t.kit.border)
            .p(16.)
            .gap(12.)
            .bg(self.t.surface_card)
    }
    pub fn inset(&self) -> Div {
        col().rounded(9.).p(11.).gap(6.).bg(self.t.surface_subtle)
    }
    pub fn heading(&self, index: usize, label: &str) -> Div {
        let k = self.t.kit;
        let (bg, glyph) = match index {
            1 => (self.t.active_bg, icons::wiki(17., k.accent)),
            2 => (
                self.t.memory_soft,
                icons::comment(17., self.t.memory_accent),
            ),
            3 => (
                self.t.status_done_bg,
                icons::outline(17., self.t.status_done_fg),
            ),
            4 => (self.t.active_bg, icons::copy(16., k.accent)),
            5 => (self.t.memory_soft, icons::play(16., self.t.memory_accent)),
            _ => (self.t.active_bg, icons::arrow_down(16., k.accent)),
        };
        row()
            .gap(10.)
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
            .child(controls::caption(label, 16., 650, k.text_primary))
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
