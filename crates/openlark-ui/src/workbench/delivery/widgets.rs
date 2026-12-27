use super::*;
use crate::text_wrap::wrapped_text;

pub(super) struct Panel<'a> {
    pub v: &'a App,
    pub t: OpenLarkTheme,
    pub e: Entity<App>,
    pub w: f32,
    pub window: &'a Window,
}

pub(super) fn day(seconds: u64) -> String {
    chrono::DateTime::from_timestamp(seconds as i64, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_default()
}
impl Panel<'_> {
    pub fn state(&self) -> &State {
        &self.v.workbench.delivery
    }
    pub fn tr(&self, cn: &'static str, en: &'static str) -> &'static str {
        tr(self.v, cn, en)
    }
    pub fn button(
        &self,
        key: &str,
        label: &str,
        primary: bool,
        f: impl Fn(&mut App, &mut Context<App>) + 'static,
    ) -> Div {
        controls::button(
            &format!("delivery-{key}"),
            label,
            primary,
            self.t,
            self.e.clone(),
            f,
        )
    }
    pub fn input(&self, key: &str, label: &str) -> Div {
        controls::input(key, label, self.t, self.e.clone(), self.window, self.v)
    }
    pub fn row(&self) -> Div {
        h_flex()
            .w_full()
            .flex_shrink_0()
            .gap(8.)
            .items_center()
            .flex_wrap()
    }
    pub fn column(&self) -> Div {
        v_flex().w_full().flex_shrink_0().gap(10.)
    }
    pub fn card(&self) -> Div {
        self.column()
            .p(14.)
            .rounded(11.)
            .border_1()
            .border_color(self.t.kit.border)
            .bg(self.t.kit.surface)
    }
    pub fn heading(&self, body: &str) -> Div {
        wrapped_text(
            body,
            ((self.w - 52.) / 9.).max(14.) as usize,
            15.,
            self.t.kit.text_primary,
            640,
        )
    }
    pub fn caption(&self, body: &str) -> Div {
        wrapped_text(
            body,
            ((self.w - 50.) / 7.5).max(12.) as usize,
            12.,
            self.t.kit.text_secondary,
            450,
        )
    }
    pub fn body(&self, body: &str) -> Div {
        wrapped_text(
            body,
            ((self.w - 56.) / 8.).max(12.) as usize,
            13.,
            self.t.kit.text_primary,
            480,
        )
    }
    pub fn badge(&self, body: &str) -> Div {
        h_flex()
            .px(9.)
            .py(4.)
            .rounded(6.)
            .bg(self.t.active_bg)
            .child(
                text(body.to_owned())
                    .size(12.)
                    .weight(570)
                    .color(self.t.kit.accent),
            )
    }
    pub fn pager(&self, id: &str, total: usize, index: usize, set: fn(&mut State, usize)) -> Div {
        let last = total.saturating_sub(1) / PER_PAGE;
        let index = index.min(last);
        let mut controls = self.row();
        if index > 0 {
            controls =
                controls.child(self.button(&format!("{id}-back"), "←", false, move |v, _| {
                    set(&mut v.workbench.delivery, index - 1)
                }));
        }
        controls = controls.child(self.badge(&format!("{} / {}", index + 1, last + 1)));
        if index < last {
            controls =
                controls.child(self.button(&format!("{id}-next"), "→", false, move |v, _| {
                    set(&mut v.workbench.delivery, index + 1)
                }));
        }
        controls
    }
    pub fn field(&self, field: &delivery::Field) -> Div {
        let where_ = match field.bounds {
            Some([x, y, w, h]) => format!("{}   ({x}, {y})   {w} × {h}", field.label),
            None => field.label.clone(),
        };
        self.column()
            .gap(3.)
            .child(self.caption(&where_))
            .child(self.body(&field.text))
    }
    pub fn contents(&self, p: &Publication) -> Div {
        let mut body = self.column().child(
            self.card()
                .bg(self.t.active_bg)
                .child(self.heading(&p.title))
                .when(!p.note.is_empty(), |d| d.child(self.body(&p.note))),
        );
        let mut rows = Vec::new();
        for (index, m) in p.materials.iter().enumerate() {
            for f in &m.fields {
                rows.push((index, m, f));
            }
        }
        let total = rows.len();
        let page = self
            .state()
            .preview_page
            .min(total.saturating_sub(1) / PER_PAGE);
        if total > PER_PAGE {
            body = body.child(self.pager("preview", total, page, |s, i| s.preview_page = i));
        }
        let mut last = None;
        for (index, m, f) in rows.into_iter().skip(page * PER_PAGE).take(PER_PAGE) {
            if last != Some(index) {
                body = body.child(self.heading(&format!("{}　{}", index + 1, m.title)));
                last = Some(index);
            }
            let mut line = self.card().p(11.).child(self.field(f));
            if let Some(bar) = f.bar {
                let max = m
                    .fields
                    .iter()
                    .filter_map(|v| v.bar)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                line = line.child(
                    div()
                        .h(6.)
                        .rounded(4.)
                        .w_full()
                        .bg(self.t.sidebar_bg)
                        .child(
                            div()
                                .rounded(4.)
                                .h(6.)
                                .bg(self.t.kit.accent)
                                .w(((self.w - 60.).max(10.) * bar as f32 / max as f32).max(0.)),
                        ),
                );
            }
            body = body.child(line)
        }
        if !p.files.is_empty() {
            body = body.child(self.heading(self.tr("随附文件", "Attachments")))
        }
        for f in &p.files {
            body = body.child(self.body(&format!("↓  {}  ·  {} KB", f.name, f.size.div_ceil(1024))))
        }
        body
    }
}
