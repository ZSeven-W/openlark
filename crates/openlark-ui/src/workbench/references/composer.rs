use super::*;
use jian_ui::MouseButton;

const QUERY: &str = "references-find";
const AREA: &str = "references-range";
const CAPTION: &str = "references-caption";

fn initial(ws: &WorkspaceSnapshot, doc: u64) -> Option<Source> {
    if let Some(sheet) = ws
        .sheets
        .iter()
        .find(|s| s.doc_id == doc)
        .and_then(|s| s.sheets.first())
    {
        return Some(Source::Cells {
            doc,
            tab: sheet.id,
            range: Range::cell(0, 0),
        });
    }
    let base = ws.bases.iter().find(|s| s.doc_id == doc)?;
    Some(
        base.records
            .first()
            .map(|r| Source::Record {
                doc,
                record: r.id,
                field: Field::Title,
            })
            .unwrap_or(Source::Filter {
                doc,
                status: None,
                field: Field::Title,
            }),
    )
}

fn destination(ws: &WorkspaceSnapshot, doc: u64) -> Option<Target> {
    match ws
        .docs
        .iter()
        .find(|d| d.id == doc && !d.trashed)?
        .kind
        .as_str()
    {
        "doc" => Some(Target::Doc { doc }),
        "board" | "whiteboard" => Some(Target::Board {
            doc,
            node: String::new(),
        }),
        "slides" => {
            let page = ws
                .slides
                .iter()
                .find(|s| s.doc_id == doc)?
                .pages
                .first()?
                .id;
            Some(Target::Slide {
                doc,
                page,
                element: 0,
            })
        }
        _ => None,
    }
}

pub(super) fn choose(v: &mut View, source: Source) {
    if let Source::Cells { range, .. } = &source {
        v.workbench.set(AREA, range.a1());
    } else {
        v.workbench.set(AREA, "");
    }
    let st = &mut v.workbench.references;
    st.source = Some(source);
    st.dragging = None;
    st.inserting = None;
}

fn picker(v: &View, t: OpenLarkTheme, e: &Handle, source: &Source, kind: bool) -> Div {
    let l = v.admin_extras.locale;
    let ws = &v.snapshot;
    let state = &v.workbench.references;
    let query = v.workbench.value(QUERY).trim().to_lowercase();
    let active = if kind {
        Some(source.id())
    } else {
        state.target.as_ref().map(Target::id)
    };
    let selected_space = ws
        .docs
        .iter()
        .find(|d| d.id == source.id())
        .map(|d| d.workspace_id);
    let docs: Vec<_> = ws
        .docs
        .iter()
        .filter(|d| {
            !d.trashed
                && if kind {
                    matches!(d.kind.as_str(), "sheet" | "base")
                } else {
                    Some(d.workspace_id) == selected_space
                        && matches!(d.kind.as_str(), "doc" | "board" | "whiteboard" | "slides")
                }
        })
        .filter(|d| {
            query.is_empty() || d.title.to_lowercase().contains(&query) || Some(d.id) == active
        })
        .collect();
    let pages = docs.len().div_ceil(8).max(1);
    let page = state.picker_page.min(pages - 1);
    let mut items = row();
    for d in docs.iter().skip(page * 8).take(8) {
        let id = d.id;
        let name = compact(&project::path(ws, id), 22);
        let chip = if kind {
            let Some(s) = initial(ws, id) else { continue };
            button(
                &format!("ref-source-{id}"),
                &name,
                active == Some(id),
                t,
                e.clone(),
                move |v, _| {
                    choose(v, s.clone());
                    v.workbench.references.grid_page = 0;
                    v.workbench.references.cell_col = 0;
                    v.workbench.references.target = None;
                    v.workbench.set(QUERY, "");
                },
            )
        } else {
            let Some(dest) = destination(ws, id) else {
                continue;
            };
            let pick = e.clone();
            let dst = dest.clone();
            button(
                &format!("ref-target-{id}"),
                &name,
                active == Some(id),
                t,
                e.clone(),
                move |v, _| {
                    v.workbench.references.target = Some(dest.clone());
                    v.workbench.references.dragging = None;
                },
            )
            .on_mouse_up(move |ev, _, app| {
                if ev.button != MouseButton::Left {
                    return false;
                }
                pick.update(app, |v, c| {
                    let Some(s) = v.workbench.references.dragging.take() else {
                        return false;
                    };
                    choose(v, s);
                    v.workbench.references.target = Some(dst.clone());
                    message(
                        v,
                        "已放置。请核对下方数据，再确认插入",
                        "Dropped. Check the preview and confirm insertion.",
                    );
                    c.notify();
                    true
                })
            })
        };
        items = items.child(
            h_flex()
                .items_center()
                .gap(6.)
                .child(crate::icons::file_kind(&d.kind, 16.))
                .child(chip),
        );
    }
    if pages > 1 {
        let suffix = if kind { "src" } else { "dst" };
        items = items
            .child(button(
                &format!("ref-prev-{suffix}"),
                "‹",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.picker_page = (page + pages - 1) % pages,
            ))
            .child(
                text(format!("{}/{}", page + 1, pages))
                    .size(12.)
                    .color(t.kit.text_secondary),
            )
            .child(button(
                &format!("ref-next-{suffix}"),
                "›",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.picker_page = (page + 1) % pages,
            ));
    }
    if docs.is_empty() {
        items = items.child(
            text(l.text("没有匹配的文件", "No matching files"))
                .size(13.)
                .color(t.kit.text_muted),
        );
    }
    items
}

fn drag(t: OpenLarkTheme, e: Handle, id: &str, label: &str, source: Source, active: bool) -> Div {
    let down = e.clone();
    let selection = source.clone();
    h_flex()
        .id(id.to_owned())
        .h(32.)
        .px(10.)
        .rounded(7.)
        .items_center()
        .flex_shrink_0()
        .bg(if active { t.active_bg } else { t.sidebar_bg })
        .border_1()
        .border_color(if active { t.kit.accent } else { t.kit.border })
        .hover(|s| s.border_color(t.kit.accent))
        .cursor(CursorStyle::Grab)
        .on_mouse_down(move |ev, _, app| {
            if ev.button != MouseButton::Left {
                return false;
            }
            down.update(app, |v, c| {
                v.workbench.references.dragging = Some(source.clone());
                c.notify();
            });
            false
        })
        .on_click(move |_, _, app| {
            e.update(app, |v, c| {
                choose(v, selection.clone());
                c.notify()
            })
        })
        .child(
            text(label.to_owned())
                .size(12.5)
                .weight(if active { 620 } else { 485 })
                .color(if active {
                    t.kit.accent
                } else {
                    t.kit.text_primary
                }),
        )
}

fn insert(v: &mut View, c: &mut Ctx, key: (u64, u64, usize, u64)) {
    let (doc, tab, at, revision) = key;
    let Some(book) = v.snapshot.sheets.iter().find(|s| s.doc_id == doc) else {
        return;
    };
    if book.revision != revision || v.workbench.references.inserting.take() != Some(key) {
        failure(v, Error::Stale);
        return;
    }
    let moving = doc == v.active_sheet_doc_id
        && book
            .sheets
            .get(v.active_sheet_tab_idx)
            .is_some_and(|s| s.id == tab)
        && v.selected_cell.0 >= at;
    if let Err(err) = refs::insert_row(&mut v.snapshot, doc, tab, at) {
        failure(v, err);
        return;
    }
    let mut range = Range::parse(v.workbench.value(AREA)).unwrap_or(Range::cell(at, 0));
    range.top += 1;
    range.bottom += 1;
    choose(v, Source::Cells { doc, tab, range });
    if moving {
        v.selected_cell.0 += 1;
        v.sync_formula_input_from_selected(c);
    }
    v.sheet_undo_stack.clear();
    v.sheet_redo_stack.clear();
    v.project_changed(c);
    message(
        v,
        "已插入，引用仍指向原记录",
        "Inserted. Links follow the original records.",
    );
}

fn sheet(v: &View, t: OpenLarkTheme, e: &Handle, win: &Window, source: &Source, w: f32) -> Div {
    let Source::Cells { doc, tab, range } = source else {
        return div();
    };
    let (doc, tab) = (*doc, *tab);
    let Some(wb) = v.snapshot.sheets.iter().find(|s| s.doc_id == doc) else {
        return div();
    };
    let Some(sheet) = wb.sheets.iter().find(|s| s.id == tab) else {
        return div();
    };
    let l = v.admin_extras.locale;
    let mut tabs = row();
    for item in &wb.sheets {
        let id = item.id;
        tabs = tabs.child(link(
            &format!("ref-sheet-{id}"),
            &compact(&item.title, 16),
            id == tab,
            t,
            e.clone(),
            move |v, _| {
                choose(
                    v,
                    Source::Cells {
                        doc,
                        tab: id,
                        range: Range::cell(0, 0),
                    },
                );
                v.workbench.references.grid_page = 0;
                v.workbench.references.cell_col = 0;
            },
        ));
    }
    let cols = if w < 520. { 2 } else { 4 };
    let cell_width = ((w - 44. - (cols - 1) as f32 * 7.) / cols as f32).max(78.);
    let pages = sheet.rows.max(1).div_ceil(3);
    let hpages = sheet.cols.max(1).div_ceil(cols);
    let page = v.workbench.references.grid_page.min(pages - 1);
    let hp = v.workbench.references.cell_col.min(hpages - 1);
    let focus = e.clone();
    let mut body = v_flex()
        .w_full()
        .gap(8.)
        .child(tabs)
        .child(hint(
            l.text(
                "选择单元格，或输入 A1、A2:B5 等区域地址。拖至下方文件以预览。",
                "Pick a cell or enter a range such as A2:B5. Drag it to a file below.",
            ),
            t,
            w,
        ))
        .child(input(AREA, "A1:B5", t, e.clone(), win, v));
    for r in page * 3..((page + 1) * 3).min(sheet.rows.max(1)) {
        let mut strip = row();
        for c in hp * cols..((hp + 1) * cols).min(sheet.cols.max(1)) {
            let a = Range::cell(r, c);
            let value = sheet
                .get_cell(r, c)
                .map(|cell| openlark_core::formats::display_value(&v.snapshot, doc, cell))
                .unwrap_or("—");
            let label = format!(
                "{} · {}",
                a.a1(),
                compact(value, ((cell_width - 68.) / 13.).clamp(2., 18.) as usize)
            );
            strip = strip.child(
                drag(
                    t,
                    e.clone(),
                    &format!("ref-cell-{r}-{c}"),
                    &label,
                    Source::Cells { doc, tab, range: a },
                    range.top == r && range.left == c,
                )
                .w(cell_width)
                .overflow_hidden(),
            );
        }
        body = body.child(strip);
    }
    let mut nav = row();
    if pages > 1 {
        nav = nav
            .child(button(
                "ref-row-prev",
                "↑",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.grid_page = (page + pages - 1) % pages,
            ))
            .child(
                text(format!(
                    "{}–{} / {}",
                    page * 3 + 1,
                    ((page + 1) * 3).min(sheet.rows),
                    sheet.rows
                ))
                .size(12.)
                .color(t.kit.text_secondary),
            )
            .child(button(
                "ref-row-next",
                "↓",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.grid_page = (page + 1) % pages,
            ));
    }
    if hpages > 1 {
        nav = nav
            .child(button(
                "ref-cols-prev",
                "←",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.cell_col = (hp + hpages - 1) % hpages,
            ))
            .child(button(
                "ref-cols-next",
                "→",
                false,
                t,
                e.clone(),
                move |v, _| v.workbench.references.cell_col = (hp + 1) % hpages,
            ));
    }
    if !v.server_connected {
        let key = (doc, tab, range.top, wb.revision);
        let armed = v.workbench.references.inserting == Some(key);
        let label = if armed {
            l.text("确认插入", "Confirm row")
        } else {
            l.text("上方插入一行", "Insert row above")
        };
        nav=nav.child(button("ref-insert-row",label,false,t,focus,move|v,c|{
            if armed {
                insert(v,c,key)
            } else {
                v.workbench.references.inserting=Some(key);
                message(v,"插入将调整下方公式和引用，并清空本机表格撤销记录。再次点击确认。",
                    "Insertion shifts formulas and links and clears local sheet undo. Click again to confirm.");
            }
        }));
    }
    body.child(nav)
}

fn base(v: &View, t: OpenLarkTheme, e: &Handle, source: &Source, w: f32) -> Div {
    let (doc, field) = match source {
        Source::Record { doc, field, .. } | Source::Filter { doc, field, .. } => (*doc, *field),
        _ => return div(),
    };
    let Some(base) = v.snapshot.bases.iter().find(|b| b.doc_id == doc) else {
        return div();
    };
    let l = v.admin_extras.locale;
    let mut fields = row();
    for f in Field::ALL {
        let mut selected = source.clone();
        match &mut selected {
            Source::Record { field, .. } | Source::Filter { field, .. } => *field = f,
            _ => {}
        }
        fields = fields.child(button(
            &format!("ref-field-{}", f.name()),
            field_title(l, f),
            field == f,
            t,
            e.clone(),
            move |v, _| choose(v, selected.clone()),
        ));
    }
    let mut filters = row();
    for status in std::iter::once(None).chain(BaseStatus::ALL.into_iter().map(Some)) {
        let src = Source::Filter { doc, status, field };
        let label = status
            .map(|s| s.label())
            .unwrap_or(l.text("全部记录", "All records"));
        filters = filters.child(drag(
            t,
            e.clone(),
            &format!("ref-filter-{status:?}"),
            label,
            src.clone(),
            src == *source,
        ));
    }
    let mut body=v_flex().w_full().gap(8.).child(fields)
        .child(hint(l.text("拖动筛选结果或单条记录字段，新增匹配项会进入下次更新。","Drag a filter or individual field. New matching rows will appear in future updates."),t,w))
        .child(filters);
    let pages = base.records.len().div_ceil(6).max(1);
    let page = v.workbench.references.grid_page.min(pages - 1);
    let mut records = row();
    for rec in base.records.iter().skip(page * 6).take(6) {
        let src = Source::Record {
            doc,
            record: rec.id,
            field,
        };
        let label = format!(
            "{} · {}",
            compact(&rec.title, 10),
            compact(&field.value(rec), 10)
        );
        records = records.child(drag(
            t,
            e.clone(),
            &format!("ref-record-{}", rec.id),
            &label,
            src.clone(),
            src == *source,
        ));
    }
    if pages > 1 {
        records = records.child(button(
            "ref-rec-next",
            &format!("{} / {pages}  ›", page + 1),
            false,
            t,
            e.clone(),
            move |v, _| v.workbench.references.grid_page = (page + 1) % pages,
        ));
    }
    body = body.child(records);
    body
}

fn slide_picker(v: &View, t: OpenLarkTheme, e: &Handle) -> Div {
    let Some(Target::Slide { doc, page, .. }) = v.workbench.references.target else {
        return div();
    };
    let Some(deck) = v.snapshot.slides.iter().find(|d| d.doc_id == doc) else {
        return div();
    };
    let mut items = row();
    for (i, p) in deck.pages.iter().enumerate() {
        let page_id = p.id;
        items = items.child(button(
            &format!("ref-slide-{page_id}"),
            &format!("{} · {}", i + 1, compact(&p.title, 11)),
            page == page_id,
            t,
            e.clone(),
            move |v, _| {
                v.workbench.references.target = Some(Target::Slide {
                    doc,
                    page: page_id,
                    element: 0,
                })
            },
        ))
    }
    items
}

fn confirm(
    v: &View,
    t: OpenLarkTheme,
    e: &Handle,
    w: f32,
    source: Source,
    r: Reading,
    target: Target,
) -> Div {
    let l = v.admin_extras.locale;
    let st = &v.workbench.references;
    let caption = v.workbench.value(CAPTION).trim();
    let request = LinkRequest {
        expected: r.clone(),
        source,
        target: target.clone(),
        display: st.display,
        mode: st.mode,
        caption: if caption.is_empty() {
            format!(
                "{} {}",
                l.text("引用", "Reference"),
                refs::bindings(&v.snapshot).unwrap_or_default().len() + 1
            )
        } else {
            caption.to_owned()
        },
    };
    let path = project::path(&v.snapshot, target.id());
    let title = format!(
        "{}  →  {} ({})",
        request.caption,
        path,
        kind_title(l, st.display)
    );
    let mut body = panel(t)
        .child(step(t, "03", l.text("确认插入", "Before inserting")))
        .child(hint(&title, t, w))
        .child(hint(&r.summary(), t, w))
        .child(inspection::preview(v, t, e, w, &r));
    if r.rows.len() * r.rows.first().map(Vec::len).unwrap_or(0) > 4 {
        body = body.child(hint(
            &format!(
                "{} · {} × {}",
                l.text("区域大小", "Range size"),
                r.rows.len(),
                r.rows.first().map(Vec::len).unwrap_or(0)
            ),
            t,
            w,
        ));
    }
    let warning = l.text(
        "目标的分享和导出会包含这些值，停用访问后保留已写入内容。",
        "Values appear in shares and exports. Revoking access keeps inserted values.",
    );
    let label = l.text("插入引用", "Insert link");
    let action = button(
        "ref-confirm",
        label,
        true,
        t,
        e.clone(),
        move |v, c| match refs::bind(
            &mut v.snapshot,
            request.clone(),
            crate::evidence::timestamp(),
        ) {
            Ok(id) => {
                v.workbench.set(CAPTION, "");
                v.workbench.set("references-library-search", "");
                let st = &mut v.workbench.references;
                st.history = Some(id);
                st.target = None;
                st.panel = Panel::Library;
                st.page = 0;
                v.workbench.scroll = 0.;
                v.project_changed(c);
                message(
                    v,
                    "已插入，可查看修改记录或返回目标",
                    "Inserted. See the history or open the destination.",
                );
            }
            Err(err) => failure(v, err),
        },
    );
    body.child(
        div()
            .p(10.)
            .rounded(8.)
            .bg(t.status_rev_bg)
            .child(hint(warning, t, w - 20.)),
    )
    .child(row().child(action))
}

pub(super) fn compose(v: &View, t: OpenLarkTheme, e: Handle, w: f32, win: &Window) -> Div {
    let l = v.admin_extras.locale;
    let ws = &v.snapshot;
    let st = &v.workbench.references;
    let selected = st
        .source
        .clone()
        .filter(|s| refs::can_link(ws, s.id()))
        .or_else(|| {
            ws.docs
                .iter()
                .filter(|d| !d.trashed && refs::can_link(ws, d.id))
                .find_map(|d| initial(ws, d.id))
        });
    let Some(mut source) = selected else {
        return empty(t,l.text("还没有可引用的数据","No source data yet"),l.text("先创建一张电子表格或多维表格，再把数据引用到文档、白板和演示稿。仅支持自己管理的工作区。","Create a sheet or base, then link data in your documents, boards or decks. Only owner-managed workspaces are supported."),w,false);
    };
    let mut body = v_flex().w_full().gap(12.).child(input(
        QUERY,
        l.text(
            "按文件名筛选来源和目标",
            "Find sources and destinations by name",
        ),
        t,
        e.clone(),
        win,
        v,
    ));
    let source_w = if w >= 965. { (w - 16.) * 0.57 } else { w };
    let mut src = panel(t)
        .child(step(t, "01", l.text("选择数据来源", "Select source")))
        .child(picker(v, t, &e, &source, true));
    if let Source::Cells { range, .. } = &mut source {
        let value = v.workbench.value(AREA);
        if !value.trim().is_empty() {
            if let Ok(r) = Range::parse(value) {
                *range = r
            } else {
                return body.child(src.child(input(AREA, "A1:B5", t, e.clone(), win, v)).child(
                    hint(
                        l.text(
                            "地址无效，最多 512 个单元格",
                            "Invalid address, limit 512 cells",
                        ),
                        t,
                        w,
                    ),
                ));
            }
        }
        src = src.child(sheet(v, t, &e, win, &source, source_w));
    } else {
        src = src.child(base(v, t, &e, &source, source_w));
    }
    let reading = refs::table(ws, &source);
    let title = source_name(ws, l, &source);
    if let Ok(read) = &reading {
        src = src.child(
            row()
                .child(drag(
                    t,
                    e.clone(),
                    "ref-drag",
                    &format!("⠿  {}", compact(&read.summary(), 24)),
                    source.clone(),
                    true,
                ))
                .child(
                    text(format!("v{}", read.revision))
                        .size(12.)
                        .color(t.kit.text_muted),
                ),
        );
    } else {
        src = src.child(hint(
            l.text("数据不可用，请调整选择", "Selection unavailable"),
            t,
            w,
        ));
    }
    if let Some(impact) = inspection::downstream(v, t, &e, source_w, &source) {
        src = src.child(impact);
    }
    src = src.child(hint(&title, t, source_w));
    let mut dest = panel(t)
        .child(step(
            t,
            "02",
            l.text("选择或拖入目标文件", "Choose destination"),
        ))
        .child(picker(v, t, &e, &source, false))
        .child(slide_picker(v, t, &e));
    if st.target.is_some() {
        let mut kinds = row().child(hint(l.text("显示为", "Display"), t, w));
        for d in [Display::Value, Display::Table, Display::Chart] {
            kinds = kinds.child(button(
                &format!("ref-kind-{d:?}"),
                kind_title(l, d),
                st.display == d,
                t,
                e.clone(),
                move |v, _| v.workbench.references.display = d,
            ))
        }
        let mut modes = row().child(hint(l.text("更新方式", "Updates"), t, w));
        for m in [Mode::Review, Mode::Follow, Mode::Frozen] {
            modes = modes.child(button(
                &format!("ref-mode-{m:?}"),
                mode_title(l, m),
                st.mode == m,
                t,
                e.clone(),
                move |v, _| v.workbench.references.mode = m,
            ));
        }
        dest = dest.child(kinds).child(modes).child(input(
            CAPTION,
            l.text("显示名称（可选）", "Display label (optional)"),
            t,
            e.clone(),
            win,
            v,
        ));
    }
    body = if w >= 965. {
        body.child(
            h_flex()
                .items_start()
                .w_full()
                .gap(16.)
                .child(src.w(source_w).flex_shrink_0())
                .child(dest.w(w - 16. - source_w).flex_shrink_0()),
        )
    } else {
        body.child(src).child(dest)
    };
    if let (Some(dst), Ok(read)) = (&st.target, reading) {
        body = body.child(confirm(v, t, &e, w, source, read, dst.clone()))
    }
    body
}
