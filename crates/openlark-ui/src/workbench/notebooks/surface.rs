use super::*;
use crate::icons::{self, IconLayer, SvgIcon};

pub(super) const STACK: &str = "M2 7L12 2L22 7L12 12ZM2 12L12 17L22 12M2 17L12 22L22 17";
pub(super) const COMPUTER: &str = "M4 17V5Q4 4 5 4H19Q20 4 20 5V17ZM2 20H22";
pub(super) const WARNING: &str =
    "M10.5 4Q12 1 13.5 4L22 19Q23 21 20 21H4Q1 21 2 19ZM12 9V14M12 17V18";
pub(super) const PERSON: &str =
    "M16 7A4 4 0 1 1 8 7A4 4 0 1 1 16 7ZM4 21V19Q4 14 12 14Q20 14 20 19V21Z";
pub(super) const DATE: &str = "M3 5H21V21H3ZM3 10H21M7 3V7M17 3V7";
pub(super) const NOTE: &str = "M14 21H4V3H14L18 7V12M13 3V8H18M8 11H13M8 15H11M18 14V22M14 18H22";
pub(super) const LAB: &str = "M8 3H16M10 3V10L4 19Q3 21 6 21H18Q21 21 20 19L14 10V3M7 14H17";
pub(super) const JUMP: &str = "M13 4H4V20H20V12M10 14L21 3M15 3H21V9";
pub(super) fn glyph(d: &'static str, color: Color) -> SvgIcon {
    SvgIcon::new(
        17.,
        vec![IconLayer::Stroke {
            d,
            color,
            width: 1.75,
        }],
    )
}
pub(super) fn divider(t: Theme) -> Div {
    div().h(16.).w(1.).bg(t.kit.border).flex_shrink_0()
}
pub(super) fn rule(t: Theme) -> Div {
    div().h(1.).w_full().bg(t.kit.border).flex_shrink_0()
}
impl Frame<'_> {
    pub(super) fn link(
        &self,
        id: &str,
        label: &str,
        accent: bool,
        action: impl Fn(&mut View, &mut Ctx) + 'static,
    ) -> Div {
        controls::link(id, label, accent, self.t, self.e.clone(), action)
    }

    pub(super) fn heading(&self, lib: &Library, chosen: Option<&Book>) -> Div {
        let t = self.t;
        let name = chosen
            .map(|b| b.name.as_str())
            .or_else(|| {
                self.v
                    .snapshot
                    .workspaces
                    .iter()
                    .find(|w| w.id == self.workspace())
                    .map(|w| w.name.as_str())
            })
            .unwrap_or(self.l("当前工作区", "Workspace"));
        let size = if self.w < 510. { 21. } else { 26. };
        let space = if self.w < 450. { self.w } else { self.w - 290. };
        let heading_id = chosen
            .map(|book| format!("nb-select-{}", book.id))
            .unwrap_or_else(|| "nb-workspace-title".into());
        let mut line = row().gap(10.).child(
            h_flex().id(heading_id).items_center().gap(6.).child(
                text(short(name, (space / size).max(7.) as usize))
                    .size(size)
                    .weight(700)
                    .color(t.kit.text_primary),
            ),
        );
        if chosen.is_some() || !self.key().is_empty() {
            line = line.child(self.link(
                "nb-workspace",
                self.l("切换到工作区", "Workspace"),
                false,
                |v, _| select(v, ""),
            ));
        }
        let mut alternatives = row().gap(8.);
        let mut shown = 0;
        for book in lib.books.iter().filter(|b| b.id != self.key()) {
            let id = book.id.clone();
            let switch = self.link(
                &format!("nb-select-{id}"),
                &short(&book.name, 14),
                false,
                move |v, _| select(v, &id),
            );
            if shown == 0 && self.w > 890. {
                line = line.child(divider(t)).child(switch);
            } else {
                alternatives = alternatives.child(switch);
            }
            shown += 1;
        }
        line = line.child(div().flex_1()).child(
            self.button(
                "nb-new",
                self.l("＋ 新建笔记本", "＋ New notebook"),
                false,
                |v, _| v.workbench.notebooks.new_book = !v.workbench.notebooks.new_book,
            )
            .border_color(t.callout_border),
        );
        let mut head = col().gap(12.).child(line);
        if shown > 3 {
            head = head.child(row().child(self.link(
                "nb-more-books",
                &format!(
                    "{} · {shown}",
                    if self.state().more_books {
                        self.l("收起笔记本", "Fold notebooks")
                    } else {
                        self.l("切换笔记本", "Switch notebook")
                    }
                ),
                false,
                |v, _| {
                    let n = &mut v.workbench.notebooks;
                    n.more_books = !n.more_books;
                },
            )));
        }
        if shown > usize::from(self.w > 890.) && (shown <= 3 || self.state().more_books) {
            head = head.child(alternatives);
        }

        let mut tabs = row().gap(if self.w < 500. { 3. } else { 17. });
        for (id, name, tab) in [
            ("nb-ask-tab", self.l("有据问答", "Ask"), Tab::Ask),
            (
                "nb-sources-tab",
                self.l("管理来源", "Sources"),
                Tab::Sources,
            ),
            (
                "nb-saved-tab",
                self.l("研究笔记", "Saved notes"),
                Tab::Saved,
            ),
        ] {
            tabs = tabs.child(controls::tab(
                id,
                name,
                tab == self.state().tab,
                t,
                self.e.clone(),
                move |v, _| change_tab(v, tab),
            ));
        }
        if let Some(b) = chosen.filter(|_| self.state().tab == Tab::Sources) {
            tabs = tabs
                .child(div().flex_1())
                .child(self.badge(self.scope(&b.scope)))
        }
        head.child(col().gap(0.).child(tabs).child(rule(t)))
    }

    pub(super) fn search_box(&self, total: usize) -> Div {
        let t = self.t;
        let narrow = self.w < 480.;
        let mut tools = row().gap(if narrow { 4. } else { 10. }).child(
            h_flex()
                .items_center()
                .gap(3.)
                .child(glyph(STACK, t.kit.text_secondary))
                .child(self.link(
                    "nb-adjust",
                    &format!("{}  {total}", self.l("选择来源", "Sources")),
                    false,
                    |v, _| {
                        let n = &mut v.workbench.notebooks;
                        n.selecting = !n.selecting;
                    },
                ))
                .child(if self.state().selecting {
                    icons::chevron_right(14., t.kit.text_secondary)
                } else {
                    icons::chevron_down(14., t.kit.text_secondary)
                }),
        );
        if !narrow {
            tools = tools.child(divider(t)).child(
                h_flex()
                    .items_center()
                    .gap(7.)
                    .child(glyph(COMPUTER, t.kit.text_secondary))
                    .child(
                        text(self.l("本机检索", "On-device search"))
                            .size(13.)
                            .weight(500)
                            .color(t.kit.text_secondary),
                    ),
            );
        }
        tools = tools.child(div().flex_1()).child(
            self.button(
                "nb-ask",
                self.l("查找依据  →", "Find evidence  →"),
                true,
                |v, _| research::search(v, None),
            )
            .h(35.)
            .px(16.),
        );
        col()
            .id("nb-question-panel")
            .rounded(12.)
            .bg(t.surface_card)
            .border_1()
            .border_color(t.callout_border)
            .px(17.)
            .pb(12.)
            .pt(5.)
            .gap(0.)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(4.)
                    .child(icons::search(18., t.kit.text_secondary))
                    .child(div().min_w(0.).flex_1().child(self.input(
                        "hub-query",
                        self.l(
                            "输入问题、术语或函数名",
                            "Ask a question or search for a term or function",
                        ),
                    ))),
            )
            .child(rule(t))
            .child(tools.pt(10.))
    }
}
