use super::*;

/// Keep the affordance next to the displayed value, without serializing
/// navigation pointers or privileged metadata in the public document.
fn chip(
    id: String,
    label: &'static str,
    t: OpenLarkTheme,
    e: Handle,
    f: impl Fn(&mut View, &mut Ctx) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .rounded(6.)
        .h(24.)
        .px(7.)
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(t.active_bg)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover_bg))
        .a11y_label(label)
        .a11y_role(jian_ui::accesskit::Role::Button)
        .on_click(move |_, win, app| {
            win.blur();
            e.update(app, |v, c| {
                f(v, c);
                c.notify()
            });
        })
        .child(text(label).size(11.5).color(t.kit.accent).weight(570))
}

pub(crate) fn from_sheet(v: &View, t: OpenLarkTheme, e: Handle) -> Div {
    let l = v.admin_extras.locale;
    chip(
        "ref-sheet-selection".into(),
        l.text("引用", "Link"),
        t,
        e,
        |v, c| {
            if v.sheet_editing_cell.is_some() {
                v.commit_sheet_inline_edit(c)
            }
            let doc = v.active_sheet_doc_id;
            let Some(tab) = v
                .snapshot
                .sheets
                .iter()
                .find(|s| s.doc_id == doc)
                .and_then(|s| s.sheets.get(v.active_sheet_tab_idx))
                .map(|s| s.id)
            else {
                return;
            };
            let (row, col) = v.selected_cell;
            let source = Source::Cells {
                doc,
                tab,
                range: Range::cell(row, col),
            };
            v.go_project("references", c);
            composer::choose(v, source);
            v.workbench.set("references-find", "");
            let state = &mut v.workbench.references;
            state.deletion = None;
            state.panel = Panel::Create;
            state.target = None;
            state.grid_page = row / 3;
            state.cell_col = col / 4;
        },
    )
}

pub(crate) fn from_base(v: &View, t: OpenLarkTheme, e: Handle) -> Div {
    let l = v.admin_extras.locale;
    chip(
        "ref-base-selection".into(),
        l.text("引用筛选", "Link filter"),
        t,
        e,
        |v, c| {
            v.commit_base_inline_edit();
            let doc = v.active_base_doc_id;
            let source = Source::Filter {
                doc,
                status: v.base_status_filter,
                field: Field::Progress,
            };
            v.go_project("references", c);
            composer::choose(v, source);
            v.workbench.set("references-find", "");
            let state = &mut v.workbench.references;
            state.deletion = None;
            state.panel = Panel::Create;
            state.target = None;
            state.grid_page = 0;
        },
    )
}

fn provenance(v: &View, t: OpenLarkTheme, e: Handle, id: u64) -> Div {
    let l = v.admin_extras.locale;
    chip(
        format!("ref-chip-{id}"),
        l.text("来源与历史", "Source & history"),
        t,
        e,
        move |v, c| {
            v.go_project("references", c);
            v.workbench.set("references-library-search", "");
            let state = &mut v.workbench.references;
            state.deletion = None;
            state.history = Some(id);
            state.panel = Panel::Library;
            state.page = 0;
        },
    )
}
pub(crate) fn paragraph(v: &View, t: OpenLarkTheme, e: &Handle, label: &str) -> Option<Div> {
    if v.workbench.references.active_text_doc != v.active_doc_id
        || v.workbench.references.active_text.is_empty()
    {
        return None;
    }
    let id = *v.workbench.references.active_text.get(label)?;
    Some(row().child(provenance(v, t, e.clone(), id)))
}
pub(crate) fn board(v: &View, t: OpenLarkTheme, e: &Handle, node: &str) -> Option<Div> {
    if !node.starts_with("ref-") {
        return None;
    }
    let b=refs::bindings(&v.snapshot).ok()?.into_iter().find(|b|
        matches!(b.target,Target::Board{doc, node:ref n} if doc==v.active_board_doc_id && n==node))?;
    Some(provenance(v, t, e.clone(), b.id))
}
pub(crate) fn slide(
    v: &View,
    t: OpenLarkTheme,
    e: &Handle,
    page: u64,
    element: u64,
) -> Option<Div> {
    let b = refs::bindings(&v.snapshot).ok()?.into_iter().find(|b| {
        b.target
            == Target::Slide {
                doc: v.active_slides_doc_id,
                page,
                element,
            }
    })?;
    Some(provenance(v, t, e.clone(), b.id))
}

pub(super) fn update_badges(v: &mut View, c: &mut Ctx) -> bool {
    let mut labels = std::collections::BTreeMap::new();
    if v.active_module == NavModule::Doc {
        for b in refs::bindings(&v.snapshot).unwrap_or_default() {
            if b.target
                == (Target::Doc {
                    doc: v.active_doc_id,
                })
            {
                if let Ok(label) = b.paragraph(&b.accepted) {
                    labels.insert(label, b.id);
                }
            }
        }
    }
    if v.workbench.references.active_text != labels
        || v.workbench.references.active_text_doc != v.active_doc_id
    {
        v.workbench.references.active_text_doc = v.active_doc_id;
        v.workbench.references.active_text = labels;
        c.notify();
        return true;
    }
    false
}
