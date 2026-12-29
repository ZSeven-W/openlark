//! Compare the current, authorized passages. Never synthesize a rule or a winner.
use super::{
    research::{loc, save},
    surface::*,
    *,
};
use crate::icons;

fn body<'a>(source: &'a str, key: &str) -> &'a str {
    if let Some((label, value)) = source.split_once(['：', ':', '=']) {
        if label.trim_matches([' ', '#', '*', '-']).to_lowercase() == key {
            return value.trim();
        }
    }
    source
}

// Highlight the first differing clause, retaining the original wording and
// punctuation. The link to the underlying paragraph always uses its full ID.
fn excerpt<'a>(s: &'a str, other: &str) -> (&'a str, &'a str) {
    for (ix, c) in s.char_indices() {
        if matches!(c, '，' | ',' | '；' | ';' | '。' | '！') {
            let split = ix + c.len_utf8();
            if !other.starts_with(&s[..split]) {
                return s.split_at(split);
            }
        }
    }
    (s, "")
}

impl Frame<'_> {
    pub(super) fn results_header(&self, answer: &Answer, used: usize) -> Div {
        row()
            .gap(10.)
            .child(self.label(self.l("引用来源", "Cited sources")))
            .child(self.badge(&used.to_string()))
            .child(div().flex_1())
            .child(
                text(format!(
                    "{}  {}",
                    self.l("已检索", "Searched"),
                    answer.searched.len()
                ))
                .size(12.5)
                .color(self.t.kit.text_secondary),
            )
    }

    pub(super) fn result_actions(&self) -> Div {
        let t = self.t;
        let icon_color = t.kit.text_secondary;
        let mut line = row().gap(14.).px(4.).child(
            h_flex()
                .items_center()
                .gap(2.)
                .child(glyph(NOTE, t.kit.accent))
                .child(self.link(
                    "nb-save",
                    self.l("另存为笔记", "Save as note"),
                    true,
                    |v, c| save(v, c, None),
                )),
        );
        if let Some(doc) = self.state().updating {
            line = line.child(self.link(
                "nb-apply",
                self.l("确认更新引用", "Apply refresh"),
                true,
                move |v, c| save(v, c, Some(doc)),
            ))
        }
        if !self.v.workbench.evidence.is_empty() {
            line = line
                .when(self.w > 540., |d| d.child(divider(t)))
                .child(
                    h_flex()
                        .items_center()
                        .gap(2.)
                        .child(glyph(LAB, icon_color))
                        .child(self.link(
                            "nb-open-studio",
                            self.l("研究工作室", "Research studio"),
                            false,
                            |v, c| v.go_project("studio", c),
                        )),
                )
                .when(self.w > 540., |d| d.child(divider(t)))
                .child(
                    h_flex()
                        .items_center()
                        .gap(2.)
                        .child(icons::quote(17., icon_color))
                        .child(self.link(
                            "nb-quality",
                            self.l("评价引用", "Review evidence"),
                            false,
                            |v, c| v.go_project("quality", c),
                        )),
                );
        }
        line
    }

    fn compared_excerpt(&self, original: &str, other: &str, width: f32) -> Div {
        let (first, last) = excerpt(original, other);
        let k = self.t.kit;
        let estimate = |v: &str| {
            v.chars()
                .map(|ch| if ch.is_ascii() { 8.2 } else { 14.6 })
                .sum::<f32>()
        };
        if estimate(original) + 18. <= width {
            return row()
                .gap(4.)
                .child(
                    h_flex()
                        .px(6.)
                        .h(26.)
                        .rounded(5.)
                        .items_center()
                        .bg(self.t.status_rev_bg)
                        .child(
                            text(first.to_owned())
                                .size(14.)
                                .weight(650)
                                .color(k.text_primary),
                        ),
                )
                .when(!last.is_empty(), |d| {
                    d.child(
                        text(last.to_owned())
                            .size(14.)
                            .weight(510)
                            .color(k.text_primary),
                    )
                });
        }
        let mut result = col().gap(5.).child(
            div()
                .w_full()
                .px(6.)
                .py(4.)
                .rounded(5.)
                .bg(self.t.status_rev_bg)
                .child(self.wrap(first, width - 16., 14., k.text_primary, 610)),
        );
        if !last.is_empty() {
            result = result.child(self.wrap(last, width, 14., k.text_primary, 470))
        }
        result
    }

    fn comparison_side(&self, answer: &Answer, c: &nb::Conflict, ix: usize, width: f32) -> Div {
        let k = self.t.kit;
        let e = &answer.hits[ix];
        let (owner, date) = &answer.owners[ix];
        let other = &answer.hits[if ix == c.left { c.right } else { c.left }];
        let author = if owner.is_empty() {
            self.l("未知作者", "Unknown author")
        } else {
            owner.as_str()
        };
        let when = if date.is_empty() {
            self.l("未注明日期", "Undated")
        } else {
            date.split('T').next().unwrap_or(date)
        };
        let source = e.clone();
        let action = self.e.clone();
        let title = short(&e.title, ((width - 85.) / 15.).max(7.) as usize);
        col()
            .when(self.w >= 760., |d| d.flex_1())
            .id(format!("nb-conflict-{}-{}-{ix}", c.left, c.right))
            .p(14.)
            .gap(10.)
            .rounded(10.)
            .bg(self.t.surface_card)
            .border_1()
            .border_color(k.border)
            .cursor_pointer()
            .hover(move |s| s.border_color(k.accent))
            .a11y_role(jian_ui::accesskit::Role::Button)
            .a11y_label(format!(
                "{} · {}",
                self.l("查看原文", "Open source"),
                e.title
            ))
            .on_click(move |_, _, app| action.update(app, |v, cx| jump(v, &source, cx)))
            .child(
                row()
                    .gap(10.)
                    .child(self.badge(&format!("[{}] {}", ix + 1, loc(e))))
                    .child(text(title).size(15.).weight(650).color(k.text_primary)),
            )
            .child(self.compared_excerpt(
                body(&e.snippet, &c.key),
                body(&other.snippet, &c.key),
                width,
            ))
            .child(
                row()
                    .gap(13.)
                    .child(
                        h_flex()
                            .gap(5.)
                            .items_center()
                            .child(glyph(PERSON, k.text_secondary))
                            .child(text(short(author, 13)).size(12.5).color(k.text_secondary)),
                    )
                    .child(
                        h_flex()
                            .gap(5.)
                            .items_center()
                            .child(glyph(DATE, k.text_secondary))
                            .child(text(short(when, 12)).size(12.5).color(k.text_secondary)),
                    )
                    .when(width > 310., |d| d.child(divider(self.t)))
                    .child(
                        text(if e.stale {
                            self.l("历史版本", "Older pin")
                        } else {
                            self.l("当前版本", "Current")
                        })
                        .size(12.5)
                        .weight(520)
                        .color(if e.stale {
                            self.t.status_rev_fg
                        } else {
                            k.text_secondary
                        }),
                    ),
            )
    }

    pub(super) fn comparison(&self, answer: &Answer, c: &nb::Conflict) -> Div {
        let t = self.t;
        let wide = self.w >= 760.;
        let width = if wide {
            (self.w - 48.) / 2. - 32.
        } else {
            self.w - 65.
        };
        let mut sides = if wide {
            h_flex().min_w(0.).w_full().gap(12.)
        } else {
            col()
        };
        for ix in [c.left, c.right] {
            sides = sides.child(self.comparison_side(answer, c, ix, width));
        }
        let key = short(&c.key, ((self.w - 160.) / 17.).max(5.) as usize);
        let headline = if c.key.ends_with("门槛") {
            format!(
                "{}{}{}",
                self.l("发现两种", "Two different "),
                key.trim_end_matches("门槛"),
                self.l("口径", " thresholds")
            )
        } else {
            format!("{} · {key}", self.l("来源说法不一致", "Sources disagree"))
        };
        let primary = answer
            .conflicts
            .first()
            .is_some_and(|x| x.left == c.left && x.right == c.right);
        let mut inside = col().px(14.).pt(14.).pb(10.).gap(14.).child(sides);
        let source = answer.hits[c.left].clone();
        let count = answer
            .hits
            .iter()
            .filter(|h| h.reason != "context")
            .map(|h| (&h.title, h.doc_id))
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        if primary {
            inside = inside.child(rule(t)).child(
                row()
                    .gap(5.)
                    .child(icons::quote(16., t.kit.text_secondary))
                    .child(self.link(
                        "nb-show-citations",
                        &format!("{}  {count}", self.l("引用来源", "Sources")),
                        false,
                        |v, _| {
                            let state = &mut v.workbench.notebooks;
                            state.show_citations = !state.show_citations;
                        },
                    ))
                    .child(if self.state().show_citations {
                        icons::chevron_right(14., t.kit.text_secondary)
                    } else {
                        icons::chevron_down(14., t.kit.text_secondary)
                    })
                    .child(div().flex_1())
                    .child(glyph(JUMP, t.kit.accent))
                    .child(self.link(
                        "nb-original",
                        self.l("查看原文", "View source"),
                        true,
                        move |v, cx| jump(v, &source, cx),
                    )),
            );
        }
        col()
            .gap(0.)
            .rounded(12.)
            .border_1()
            .border_color(t.status_rev_bg)
            .bg(t.surface_card)
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(10.)
                    .px(17.)
                    .py(12.)
                    .bg(t.status_rev_bg)
                    .child(glyph(WARNING, t.status_rev_fg))
                    .child(
                        text(headline)
                            .size(16.)
                            .weight(650)
                            .color(t.kit.text_primary),
                    ),
            )
            .child(inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn differing_clause_keeps_verbatim_quote() {
        let text = "门槛：3 项通过，含权限检查。";
        let quoted = body(text, "门槛");
        let (mark, tail) = excerpt(quoted, "2 项通过，其他。");
        assert_eq!(mark, "3 项通过，");
        assert_eq!(format!("{mark}{tail}"), quoted);
        assert_eq!(body("复核时间 12:30", "日期"), "复核时间 12:30");
    }
}
