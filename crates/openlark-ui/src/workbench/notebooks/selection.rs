use super::*;
use crate::icons;

pub(super) struct Choice {
    pub selected: bool,
    name: String,
    id: String,
}

impl Frame<'_> {
    pub(super) fn selections(&self, book: Option<&Book>, lib: &Library) -> Vec<Choice> {
        if let Some(b) = book {
            // Active document paths can move. Re-evaluate exclusions even if
            // a source was selected before its folder was excluded.
            let paths = nb::catalog(&self.v.snapshot, self.workspace())
                .into_iter()
                .collect::<std::collections::BTreeMap<_, _>>();
            return b
                .sources
                .iter()
                .filter_map(|src| {
                    let path = if src.doc_id == 0 {
                        let version = src.revisions.iter().rfind(|rev| {
                            src.pinned.as_ref().is_none_or(|pin| pin == &rev.revision)
                        })?;
                        if !version.error.is_empty() {
                            return None;
                        }
                        &version.path
                    } else {
                        paths.get(&src.doc_id)?
                    };
                    if b.excludes(path) {
                        return None;
                    }
                    Some(Choice {
                        id: src.id.clone(),
                        name: path.clone(),
                        selected: src.included,
                    })
                })
                .collect();
        }
        // Derived notes and task boards are deliberately absent from default recall.
        let mut derived = lib
            .saved
            .iter()
            .map(|n| n.doc_id)
            .collect::<std::collections::BTreeSet<_>>();
        for gap in &lib.gaps {
            derived.insert(gap.doc);
            if let Some(id) = gap.board() {
                derived.insert(id);
            }
        }
        nb::catalog(&self.v.snapshot, self.workspace())
            .into_iter()
            .filter(|(id, _)| !derived.contains(id))
            .map(|(id, name)| Choice {
                id: format!("doc-{id}"),
                name,
                selected: true,
            })
            .collect()
    }

    pub(super) fn selection_panel(&self, book: Option<&Book>, items: &[Choice]) -> Div {
        let t = self.t;
        let mut panel = col().pt(10.).gap(6.).child(surface::rule(t));
        let title = if book.is_some() {
            self.l("本次检索范围", "Search scope")
        } else {
            self.l("工作区中的可用文档", "Available workspace documents")
        };
        panel = panel.child(
            row()
                .child(self.label(title))
                .child(div().flex_1())
                .child(self.link(
                    "nb-manage-shortcut",
                    self.l("管理来源", "Manage sources"),
                    true,
                    |v, _| change_tab(v, Tab::Sources),
                )),
        );
        if items.is_empty() {
            return panel.child(self.note(self.l(
                "添加文档或导入资料后即可检索。",
                "Add documents or import sources to begin.",
            )));
        }
        for item in items.iter().take(6) {
            let id = item.id.clone();
            let label = short(&item.name, ((self.w - 120.) / 13.).max(8.) as usize);
            let mut line = row().gap(9.).px(6.).py(4.).rounded(6.);
            if book.is_some() {
                let action = self.e.clone();
                line = line
                    .id(format!("nb-choice-{id}"))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.hover_bg))
                    .a11y_role(jian_ui::accesskit::Role::Button)
                    .a11y_label(label.clone())
                    .on_click(move |_, _, app| {
                        action.update(app, |v, c| {
                            if let Err(err) = edit_book(v, |_, b| {
                                let src = b.source(&id)?;
                                src.included = !src.included;
                                Ok(())
                            }) {
                                v.workbench.status = err;
                            }
                            c.notify();
                        })
                    })
                    .child(icons::todo_box(
                        item.selected,
                        16.,
                        t.kit.accent,
                        t.kit.border,
                    ));
            } else {
                line = line.child(icons::doc_color(16.));
            }
            panel = panel
                .child(line.child(text(label).size(13.).weight(480).color(t.kit.text_primary)));
        }
        if items.len() > 6 {
            panel = panel.child(self.note(&format!(
                "{} {}",
                self.l("全部来源", "Total sources"),
                items.len()
            )));
        }
        if book.is_none() {
            panel = panel
                .child(row().child(self.note(self.l(
                    "新建笔记本即可单独勾选文档、导入资料和固定版本。",
                    "Create a notebook to select documents, import files and pin versions.",
                ))))
                .child(row().child(self.link(
                    "nb-select-create",
                    self.l("新建笔记本", "New notebook"),
                    true,
                    |v, _| v.workbench.notebooks.new_book = true,
                )));
        }
        panel
    }

    pub(super) fn empty_library(&self) -> Div {
        self.panel()
            .gap(12.)
            .py(25.)
            .items_center()
            .child(
                h_flex()
                    .w(42.)
                    .h(42.)
                    .items_center()
                    .justify_center()
                    .rounded(12.)
                    .bg(self.t.active_bg)
                    .child(icons::wiki(22., self.t.kit.accent)),
            )
            .child(self.label(self.l("选择资料，开始研究", "Choose sources to start")))
            .child(self.link(
                "nb-add-first",
                self.l("选择文档或导入资料", "Select documents or import files"),
                true,
                |v, _| {
                    change_tab(v, Tab::Sources);
                    if v.workbench.notebook.is_empty() {
                        v.workbench.notebooks.new_book = true;
                    }
                },
            ))
    }
}
