use super::{controls, OpenLarkAppView, OpenLarkTheme};
use jian_ui::prelude::*;
pub(super) type View = OpenLarkAppView;
pub(super) struct Panel<'a> {
    pub v: &'a View,
    pub t: OpenLarkTheme,
    pub e: Entity<View>,
    pub w: f32,
    pub win: &'a Window,
}
impl Panel<'_> {
    pub fn tr(&self, zh: &'static str, en: &'static str) -> &'static str {
        self.v.admin_extras.locale.text(zh, en)
    }
    pub fn button(
        &self,
        id: &str,
        label: &str,
        primary: bool,
        action: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::button(id, label, primary, self.t, self.e.clone(), action)
    }
    pub fn input(&self, id: &str, label: &str) -> Div {
        controls::input(id, label, self.t, self.e.clone(), self.win, self.v)
    }
    pub fn row(&self) -> Div {
        h_flex().w_full().items_center().gap(8.).flex_wrap()
    }
    pub fn stack(&self) -> Div {
        v_flex().w_full().gap(14.)
    }
    pub fn card(&self) -> Div {
        v_flex()
            .w_full()
            .p(16.)
            .gap(10.)
            .rounded(12.)
            .border_1()
            .border_color(self.t.border_subtle)
            .bg(self.t.canvas_bg)
    }
    pub fn title(&self, label: &str) -> Div {
        crate::text_wrap::wrapped_text(
            label,
            ((self.w - 60.) / 9.2).max(16.) as usize,
            15.,
            self.t.kit.text_primary,
            650,
        )
    }
    pub fn description(&self, label: &str) -> Div {
        crate::text_wrap::wrapped_text(
            label,
            ((self.w - 60.) / 7.8).max(16.) as usize,
            13.,
            self.t.kit.text_secondary,
            450,
        )
    }
    pub fn banner(&self, heading: &str, desc: &str) -> Div {
        self.card()
            .bg(self.t.active_bg)
            .border_color(self.t.active_bg)
            .child(self.title(heading))
            .child(self.description(desc))
    }
    pub fn badge(&self, label: &str) -> Div {
        h_flex()
            .px(9.)
            .h(24.)
            .rounded(6.)
            .items_center()
            .bg(self.t.active_bg)
            .child(
                text(short(label, 30))
                    .size(12.)
                    .weight(550)
                    .color(self.t.kit.accent),
            )
    }
    pub fn metrics(&self, values: &[(&str, String)]) -> Div {
        let n = (values.len() as f32).min(((self.w + 10.) / 166.).floor().max(1.));
        let width = ((self.w - 10. * (n - 1.)) / n).floor();
        let mut row = self.row();
        for (label, value) in values {
            row = row.child(
                v_flex()
                    .w(width)
                    .rounded(10.)
                    .p(14.)
                    .gap(6.)
                    .bg(self.t.surface_subtle)
                    .child(
                        text(label.to_string())
                            .size(12.)
                            .color(self.t.kit.text_secondary),
                    )
                    .child(
                        text(value.clone())
                            .size(21.)
                            .weight(670)
                            .color(self.t.kit.text_primary),
                    ),
            );
        }
        row
    }
}
pub(super) fn short(s: &str, n: usize) -> String {
    let mut iter = s.chars().map(|c| if c.is_control() { ' ' } else { c });
    let mut result: String = iter.by_ref().take(n).collect();
    if iter.next().is_some() {
        result.push('…')
    }
    result
}
pub(super) fn complete(v: &mut View, c: &mut Context<View>, outcome: Result<String, String>) {
    match outcome {
        Ok(label) => {
            v.workbench.status = label;
            v.project_changed(c)
        }
        Err(message) => v.workbench.status = message,
    }
}
