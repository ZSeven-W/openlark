use super::*;

/// One place to inspect downstream changes before touching any linked files.
pub(super) fn downstream(
    v: &View,
    t: OpenLarkTheme,
    e: &Handle,
    w: f32,
    source: &Source,
) -> Option<Div> {
    let s = &v.snapshot;
    if !s.projects.contains_key("references") {
        return None;
    }
    let links = refs::bindings(s).ok()?;
    let affected: Vec<_> = links
        .iter()
        .filter(|b| {
            if b.source.id() != source.id() || b.current(s).is_err() {
                return false;
            }
            match (&b.source, source) {
                (
                    Source::Cells {
                        tab: a, range: x, ..
                    },
                    Source::Cells {
                        tab: b, range: y, ..
                    },
                ) => {
                    a == b
                        && x.bottom >= y.top
                        && x.top <= y.bottom
                        && x.right >= y.left
                        && x.left <= y.right
                }
                (
                    Source::Record {
                        record: a,
                        field: x,
                        ..
                    },
                    Source::Record {
                        record: b,
                        field: y,
                        ..
                    },
                ) => a == b && x == y,
                (
                    Source::Filter { status, field, .. },
                    Source::Record {
                        record, field: f, ..
                    },
                ) => {
                    (*f == Field::Title || *field == *f || *f == Field::Status)
                        && s.bases
                            .iter()
                            .find(|t| t.doc_id == source.id())
                            .is_some_and(|base| {
                                base.records.iter().any(|r| {
                                    r.id == *record && status.is_none_or(|st| r.status == st)
                                })
                            })
                }
                (_, Source::Filter { .. }) => true,
                _ => false,
            }
        })
        .collect();
    if affected.is_empty() {
        return None;
    }
    let l = v.admin_extras.locale;
    let state = &v.workbench.references;
    let mut body = v_flex().w_full().gap(6.).child(row().child(button(
        "ref-impact",
        &format!(
            "{} · {}",
            l.text("影响范围", "Affected locations"),
            affected.len()
        ),
        state.inspecting,
        t,
        e.clone(),
        |v, _| v.workbench.references.inspecting = !v.workbench.references.inspecting,
    )));
    if state.inspecting {
        for b in affected {
            let owner = s
                .docs
                .iter()
                .find(|d| d.id == b.target.id())
                .map(|d| d.creator_name.as_str())
                .unwrap_or_default();
            let detail = format!(
                "{} · {} · {} · {}",
                kind_title(l, b.display),
                target_name(s, l, b),
                owner,
                mode_title(l, b.mode)
            );
            let id = b.id;
            body = body.child(
                v_flex()
                    .gap(6.)
                    .p(9.)
                    .rounded(7.)
                    .bg(t.sidebar_bg)
                    .child(hint(&detail, t, w - 18.))
                    .child(row().child(button(
                        &format!("ref-impact-{id}"),
                        l.text("查看引用", "Inspect"),
                        false,
                        t,
                        e.clone(),
                        move |v, _| {
                            v.workbench.set("references-library-search", "");
                            let state = &mut v.workbench.references;
                            state.panel = Panel::Library;
                            state.history = Some(id);
                            state.page = 0;
                            v.workbench.scroll = 0.;
                        },
                    ))),
            );
        }
    }
    Some(body)
}

pub(super) fn preview(v: &View, t: OpenLarkTheme, e: &Handle, w: f32, r: &Reading) -> Div {
    let l = v.admin_extras.locale;
    let expanded = v.workbench.references.expanded;
    let mut body = v_flex().w_full().gap(5.);
    let cells = r.rows.iter().map(Vec::len).sum::<usize>();
    if cells > 1 || r.rows.iter().flatten().any(|s| s.chars().count() > 26) {
        body = body.child(row().child(button(
            "ref-preview-all",
            if expanded {
                l.text("收起预览", "Collapse")
            } else {
                l.text("展开全部数值", "Preview all values")
            },
            false,
            t,
            e.clone(),
            |v, _| v.workbench.references.expanded = !v.workbench.references.expanded,
        )));
        if expanded {
            for (i, values) in r.rows.iter().enumerate() {
                let line = format!("#{}    {}", i + 1, values.join("   ·   "));
                body = body.child(hint(&line, t, w));
            }
        }
    }
    if v.workbench.references.display == Display::Chart {
        body=body.child(hint(l.text("末列为非负整数，首列作为标签，首行文字作为表头。每张图最多 5 个数值。","Use up to 5 non-negative integers in the last column. The first column supplies labels and a text header is skipped."),t,w));
    }
    body
}
