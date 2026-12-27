use super::*;
use openlark_ooxml::csv::ColumnType;

fn csv(v: &OpenLarkAppView, t: OpenLarkTheme, e: Entity<OpenLarkAppView>) -> Div {
    let tr = |cn, en| label(v, cn, en);
    let opts = &v.workbench.formats.options;
    let mut encoding = bar();
    for (i, name) in ["", "UTF-8", "GBK", "Big5", "UTF-16LE", "UTF-16BE"]
        .into_iter()
        .enumerate()
    {
        let codec = if name.is_empty() {
            None
        } else {
            Some(name.to_owned())
        };
        encoding = encoding.child(button(
            &format!("formats-codec-{i}"),
            if i == 0 {
                tr("自动编码", "Auto encoding")
            } else {
                name
            },
            opts.encoding == codec,
            t,
            e.clone(),
            move |v, _| {
                v.workbench.formats.options.encoding = codec.clone();
                refresh(v);
            },
        ));
    }
    let mut delimiter = bar();
    for (i, (caption, c)) in [
        (tr("自动分隔", "Auto delimiter"), None),
        ("CSV ,", Some(',')),
        ("TSV", Some('\t')),
        ("; ", Some(';')),
        ("|", Some('|')),
    ]
    .into_iter()
    .enumerate()
    {
        delimiter = delimiter.child(button(
            &format!("formats-delim-{i}"),
            caption,
            opts.delimiter == c,
            t,
            e.clone(),
            move |v, _| {
                v.workbench.formats.options.delimiter = c;
                refresh(v);
            },
        ));
    }
    panel(t)
        .child(title(
            tr(
                "数据表解析 · 应用于本批 CSV / TSV",
                "CSV / TSV settings for this batch",
            ),
            t,
        ))
        .child(encoding)
        .child(delimiter)
        .child(small(
            tr(
                "首行作为列名，编号和长数字自动保留为文本。点击列可指定文本。",
                "First row is used for labels. Click a column to preserve it as text.",
            ),
            t,
        ))
}

fn differences(v: &OpenLarkAppView, r: &formats::ImportRow, t: OpenLarkTheme) -> Div {
    let tr = |cn, en| label(v, cn, en);
    let Some((before, after)) = &r.comparison else {
        return small(
            tr("选择本次导入的主版本", "Choose a version for this import"),
            t,
        );
    };
    let half = |name: &str, value: &str| {
        v_flex()
            .flex_1()
            .min_w(0.)
            .p(7.)
            .bg(t.sidebar_bg)
            .rounded(6.)
            .child(small(name, t))
            .child(title(value, t))
    };
    h_flex()
        .w_full()
        .gap(7.)
        .child(half(
            r.conflict
                .as_deref()
                .unwrap_or_else(|| tr("当前版本", "Current")),
            before,
        ))
        .child(half(
            tr("此版本 · 保留原件", "Incoming · keeps original"),
            after,
        ))
}

pub fn render(
    v: &OpenLarkAppView,
    t: OpenLarkTheme,
    e: Entity<OpenLarkAppView>,
    width: f32,
    plan: &ImportPlan,
) -> Div {
    let tr = |cn, en| label(v, cn, en);
    let st = &v.workbench.formats;
    let mut root = v_flex().w_full().gap(9.);
    let space = plan
        .remaining_bytes
        .map(bytes)
        .unwrap_or_else(|| "—".into());
    let n = plan.selected();
    let mut summary = bar()
        .child(button(
            "formats-reset",
            tr("仅补缺失项", "Retry missing"),
            false,
            t,
            e.clone(),
            |v, _| {
                v.workbench.formats.plan = None;
                refresh(v);
            },
        ))
        .child(button(
            "formats-toggle",
            if n == 0 {
                tr("选择可导入项", "Select safe files")
            } else {
                tr("清空勾选", "Deselect all")
            },
            false,
            t,
            e.clone(),
            move |v, _| {
                if let Some(plan) = &mut v.workbench.formats.plan {
                    for r in &mut plan.rows {
                        r.selected = n == 0 && r.available() && r.conflict.is_none();
                    }
                }
            },
        ));
    if n > 0 {
        summary = summary.child(button(
            "formats-apply",
            &format!("{} {n}", tr("确认导入", "Import")),
            true,
            t,
            e.clone(),
            apply,
        ));
    }
    root = root.child(
        panel(t)
            .child(title(
                format!(
                    "{} {n}/{}　{} {}　{} {}",
                    tr("已选", "Selected"),
                    plan.rows.len(),
                    tr("预计", "Approx."),
                    bytes(plan.estimate() as u64),
                    tr("剩余", "Available"),
                    space
                ),
                t,
            ))
            .child(small(
                tr(
                    "每个文件最多 20 MiB，工作区快照最多 64 MiB。同名内容不覆盖。",
                    "20 MiB per file · 64 MiB snapshot. Existing files stay unchanged.",
                ),
                t,
            ))
            .child(summary),
    );
    if !st.errors.is_empty() {
        let mut errors = panel(t).child(title(
            format!(
                "{} {}",
                st.errors.len(),
                tr("个文件未读取", "unreadable files")
            ),
            t,
        ));
        for err in st.errors.iter().take(10) {
            errors = errors.child(small(err, t));
        }
        root = root.child(errors);
    }
    if plan.rows.iter().any(|r| {
        r.path.to_ascii_lowercase().ends_with(".csv")
            || r.path.to_ascii_lowercase().ends_with(".tsv")
    }) {
        root = root.child(csv(v, t, e.clone()));
    }
    let start = st.offset;
    root = root.child(pages(v, t, e.clone(), plan.rows.len()));
    for (i, r) in plan.rows.iter().enumerate().skip(start).take(PAGE) {
        let mut head = bar();
        if r.available() {
            head = head.child(button(
                &format!("formats-row-{i}"),
                if r.selected {
                    tr("已选择", "Selected")
                } else if r.conflict.is_some() {
                    tr("用此版本", "Use this one")
                } else {
                    tr("选择", "Select")
                },
                r.selected,
                t,
                e.clone(),
                move |v, _| {
                    if let Some(p) = &mut v.workbench.formats.plan {
                        p.toggle(i);
                    }
                },
            ));
        }
        let indent = (r.path.matches('/').count().min(4) * 8) as f32;
        head = head.child(
            v_flex()
                .min_w(0.)
                .flex_1()
                .pl(indent)
                .child(title(&r.path, t))
                .child(small(
                    format!("{}　{}　{}", r.kind, bytes(r.bytes as u64), r.sample()),
                    t,
                )),
        );
        let mut item = panel(t).child(head);
        if let Some(err) = &r.error {
            item = item.child(small(
                if err == "Already imported" {
                    tr("已导入，跳过", "Already imported · skipped")
                } else {
                    err
                },
                t,
            ));
        }
        if let Some(dup) = &r.duplicate {
            item = item.child(small(
                format!(
                    "{} · {dup}",
                    tr("内容一致，复用同一附件", "Duplicate · reuses attachment")
                ),
                t,
            ));
        }
        if r.conflict.is_some() || r.duplicate.is_some() {
            item = item.child(small(
                format!("SHA-256　{}", r.digest.chars().take(16).collect::<String>()),
                t,
            ));
        }
        if r.conflict.is_some() {
            item = item.child(differences(v, r, t));
        }
        for warning in r.warnings().iter().take(6) {
            item = item.child(small(format!("• {warning}"), t));
        }
        if r.warnings().len() > 6 {
            item = item.child(small(
                format!(
                    "+ {} {}",
                    r.warnings().len() - 6,
                    tr("条转换提示", "conversion notices")
                ),
                t,
            ));
        }
        if !r.columns().is_empty() {
            let mut columns = bar();
            let page_size = if width < 500. { 4 } else { 10 };
            let count = r.columns().len();
            let offset = st.column_offset.min((count - 1) / page_size * page_size);
            for (index, col) in r.columns().iter().enumerate().skip(offset).take(page_size) {
                let label = match col.kind {
                    ColumnType::Text => tr("文本", "Text"),
                    ColumnType::Number => tr("数字", "Number"),
                    ColumnType::Date => tr("日期", "Date"),
                    ColumnType::Boolean => tr("布尔", "Bool"),
                };
                let cap = format!(
                    "{} · {} · {}",
                    col.name.chars().take(12).collect::<String>(),
                    label,
                    col.sample.chars().take(12).collect::<String>()
                );
                columns = columns.child(button(
                    &format!("formats-column-{i}-{index}"),
                    &cap,
                    st.options.text_columns.contains(&index),
                    t,
                    e.clone(),
                    move |v, _| {
                        let chosen = &mut v.workbench.formats.options.text_columns;
                        if !chosen.remove(&index) {
                            chosen.insert(index);
                        }
                        refresh(v);
                    },
                ));
            }
            if count > page_size {
                columns = columns.child(button(
                    &format!("formats-column-page-{i}"),
                    tr("切换列", "Next columns"),
                    false,
                    t,
                    e.clone(),
                    move |v, _| {
                        v.workbench.formats.column_offset = if offset + page_size >= count {
                            0
                        } else {
                            offset + page_size
                        }
                    },
                ));
            }
            item = item.child(columns);
        }
        root = root.child(item);
    }
    root
}
