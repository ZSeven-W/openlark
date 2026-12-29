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
    pub fn tab(
        &self,
        id: &str,
        label: &str,
        active: bool,
        action: impl Fn(&mut View, &mut Context<View>) + 'static,
    ) -> Div {
        controls::tab(id, label, active, self.t, self.e.clone(), action)
    }
    pub fn input(&self, id: &str, label: &str) -> Div {
        controls::input(id, label, self.t, self.e.clone(), self.win, self.v)
    }
    pub fn pair(&self, left: Div, right: Div) -> Div {
        if self.w < 650. {
            return v_flex().w_full().gap(12.).child(left).child(right);
        }
        h_flex()
            .w_full()
            .gap(20.)
            .child(div().min_w(0.).flex_1().child(left))
            .child(div().min_w(0.).flex_1().child(right))
    }
    pub fn field(&self, id: &str, label: &str, placeholder: &str) -> Div {
        v_flex()
            .w_full()
            .gap(7.)
            .child(
                text(label.to_owned())
                    .size(13.)
                    .weight(560)
                    .color(self.t.kit.text_primary),
            )
            .child(self.input(id, placeholder))
    }
    pub fn lead(&self, icon: crate::icons::SvgIcon, title: &str) -> Div {
        self.row()
            .gap(10.)
            .child(
                h_flex()
                    .w(33.)
                    .h(33.)
                    .rounded(9.)
                    .items_center()
                    .justify_center()
                    .bg(self.t.active_bg)
                    .child(icon),
            )
            .child(
                text(title.to_owned())
                    .size(16.)
                    .weight(650)
                    .color(self.t.kit.text_primary),
            )
    }
    pub fn row(&self) -> Div {
        h_flex().w_full().items_center().gap(8.).flex_wrap()
    }
    pub fn stack(&self) -> Div {
        v_flex().w_full().gap(18.)
    }
    pub fn card(&self) -> Div {
        v_flex()
            .w_full()
            .p(if self.w >= 500. { 20. } else { 13. })
            .gap(10.)
            .rounded(12.)
            .border_1()
            .border_color(self.t.kit.border)
            .bg(self.t.surface_card)
    }
    pub fn title(&self, label: &str) -> Div {
        crate::text_wrap::wrapped_text(
            label,
            ((self.w - 60.) / 9.2).max(16.) as usize,
            16.,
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
            440,
        )
    }
    pub fn banner(&self, heading: &str, desc: &str) -> Div {
        self.card()
            .bg(self.t.callout_bg)
            .border_color(self.t.callout_border)
            .child(self.lead(crate::icons::outline(17., self.t.kit.accent), heading))
            .child(self.description(desc))
    }
    pub fn badge(&self, label: &str) -> Div {
        h_flex()
            .px(9.)
            .h(24.)
            .rounded(6.)
            .items_center()
            .bg(self.t.active_bg)
            .child(controls::caption(
                &short(label, 30),
                12.,
                550,
                self.t.kit.accent,
            ))
    }
    pub fn metrics(&self, values: &[(&str, String)]) -> Div {
        let n = (values.len() as f32).min(((self.w + 10.) / 166.).floor().max(1.));
        let width = ((self.w - 10. * (n - 1.)) / n).floor();
        let mut row = self.row();
        for (label, value) in values {
            row = row.child(
                v_flex()
                    .w(width)
                    .rounded(12.)
                    .border_1()
                    .border_color(self.t.kit.border)
                    .p(16.)
                    .gap(9.)
                    .bg(self.t.surface_card)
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

pub(super) fn location(locator: &str) -> String {
    let raw = locator.split('@').next().unwrap_or_default();
    let mut pieces = raw.split(':');
    let kind = pieces.next().unwrap_or_default();
    let nums = pieces
        .filter_map(|p| p.parse::<usize>().ok())
        .collect::<Vec<_>>();
    match (kind, nums.as_slice()) {
        ("line" | "text", [n]) => format!("L{}", n.saturating_add(1)),
        ("page", [p, n]) => format!("PDF p.{p} · L{}", n.saturating_add(1)),
        ("slide", [n]) => format!("Slide {}", n.saturating_add(1)),
        ("time", [n, _, _]) => format!(
            "{:02}:{:02}:{:02}.{:03}",
            n / 3_600_000,
            n / 60_000 % 60,
            n / 1000 % 60,
            n % 1000
        ),
        ("cell", [i, r, c]) => format!(
            "{} · R{}C{}",
            i.saturating_add(1),
            r.saturating_add(1),
            c.saturating_add(1)
        ),
        _ => short(raw, 25),
    }
}
