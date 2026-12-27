use super::*;
use crate::{
    text_wrap::wrapped_text,
    theme::OpenLarkTheme,
    workbench::controls::{button, input},
};

const LIMIT: usize = 6;
fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1_048_576 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / 1_048_576.)
    }
}
fn short(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    } else {
        s.to_owned()
    }
}
fn row() -> Div {
    h_flex().w_full().items_center().gap(7.).flex_wrap()
}
fn page(s: &mut State, tab: u8) -> &mut usize {
    match tab {
        0 => &mut s.pin_page,
        1 => &mut s.archive_page,
        3 => &mut s.conflict_page,
        4 => &mut s.file_page,
        _ => &mut s.page,
    }
}

pub fn render(
    v: &View,
    t: OpenLarkTheme,
    e: Entity<View>,
    w: f32,
    win: &Window,
    _cx: &mut Context<View>,
) -> Div {
    let s = &v.workbench.continuity;
    let locale = v.admin_extras.locale;
    let tr = |z, en| locale.text(z, en);
    let body = |s: &str| {
        wrapped_text(
            s,
            ((w - 42.) / 7.8).max(18.) as usize,
            13.,
            t.kit.text_secondary,
            400,
        )
    };
    let name = |s: &str| {
        text(s.to_owned())
            .size(15.)
            .weight(650)
            .color(t.kit.text_primary)
    };
    let card = || {
        v_flex()
            .w_full()
            .rounded(10.)
            .border_1()
            .border_color(t.kit.border)
            .bg(t.kit.surface)
            .p(15.)
            .gap(10.)
    };
    let lab = |s: &str| short(s, ((w - 80.) / 14.).clamp(10., 42.) as usize);
    let mut tabs = row();
    for (tab, label) in [
        tr("离线项目", "Offline projects"),
        tr("备份", "Backups"),
        tr("恢复与迁移", "Restore & migrate"),
        tr("冲突检查", "Conflicts"),
    ]
    .into_iter()
    .enumerate()
    {
        let tab = tab as u8;
        tabs = tabs.child(button(
            &format!("continuity-tab-{tab}"),
            label,
            s.tab == tab,
            t,
            e.clone(),
            move |v, _| {
                v.workbench.continuity.tab = tab;
                if tab == 1 && !cfg!(target_arch = "wasm32") {
                    ask(v, "list", Value::Null)
                }
            },
        ))
    }
    let pager = |tab: u8, offset: usize, total: usize| {
        let p = offset.min(total.saturating_sub(1) / LIMIT);
        let mut buttons = row();
        if p > 0 {
            buttons = buttons.child(button(
                &format!("continuity-prev-{tab}"),
                "‹",
                false,
                t,
                e.clone(),
                move |v, _| *page(&mut v.workbench.continuity, tab) = p - 1,
            ))
        }
        buttons = buttons.child(body(&format!(
            "{}/{} · {}",
            p + 1,
            total.div_ceil(LIMIT).max(1),
            total
        )));
        if (p + 1) * LIMIT < total {
            buttons = buttons.child(button(
                &format!("continuity-next-{tab}"),
                "›",
                false,
                t,
                e.clone(),
                move |v, _| *page(&mut v.workbench.continuity, tab) = p + 1,
            ))
        }
        buttons
    };
    let root = v_flex().w_full().gap(13.).child(tabs);
    if s.tab == 0 {
        let mut panel = card().child(name(tr("把项目带到离线环境", "Take a project offline")));
        if cfg!(target_arch = "wasm32") {
            return root.child(panel.child(body(tr("使用桌面版固定项目与附件。也可以将当前云空间导出为未加密的迁移包，请妥善保存。","Pin projects and files on desktop. An exported cloud archive is unencrypted. Keep it private."))).child(button("continuity-web-export",tr("导出迁移包","Export archive"),true,t,e,|v,_|ask(v,"archive",Value::Null))));
        }
        panel=panel.child(body(tr("选择一个目录或文档。仅保存它及其子项、内部引用和关联附件。排除私人查询和忽略项。通过备份列表可随时读取本机副本。","Select a folder or document to save its contents, internal references and linked files. Private searches and ignored matches stay out. Open local copies in Backups.")));
        let docs = v
            .snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed)
            .collect::<Vec<_>>();
        let mut picks = row();
        for doc in docs.iter().skip(s.pin_page * LIMIT).take(LIMIT) {
            let id = doc.id;
            let title = lab(&openlark_core::project::path(&v.snapshot, id));
            picks = picks.child(button(
                &format!("continuity-pin-{id}"),
                &title,
                s.pin == Some(id),
                t,
                e.clone(),
                move |v, _| {
                    v.workbench.continuity.pin = Some(id);
                    v.workbench.continuity.include_unlinked = false;
                    ask(v, "files", Value::Null);
                },
            ))
        }
        if docs.is_empty() {
            return root.child(panel.child(body(tr(
                "先在工作区建一个文档。",
                "Create a document first.",
            ))));
        }
        panel = panel.child(picks);
        if docs.len() > LIMIT {
            panel = panel.child(pager(0, s.pin_page, docs.len()))
        }
        if let Some(id) = s.pin {
            if let Ok(selected) = domain::project(&v.snapshot, id) {
                let linked = domain::attachment_ids(&selected);
                let files = s
                    .files
                    .iter()
                    .filter(|f| {
                        s.include_unlinked || linked.contains(f["id"].as_str().unwrap_or(""))
                    })
                    .collect::<Vec<_>>();
                let bytes = files.iter().filter_map(|f| f["size"].as_u64()).sum::<u64>()
                    + serde_json::to_vec(&selected).map_or(0, |v| v.len() as u64);
                let display = format!(
                    "{} · {} {} · {} {} · {}",
                    openlark_core::project::path(&v.snapshot, id),
                    selected.docs.len(),
                    tr("项", "items"),
                    files.len(),
                    tr("份附件", "files"),
                    size(bytes)
                );
                panel = panel.child(body(&display)).child(
                    row()
                        .child(button(
                            "continuity-files",
                            tr("核对云附件", "Check files"),
                            false,
                            t,
                            e.clone(),
                            |v, _| ask(v, "files", Value::Null),
                        ))
                        .child(button(
                            "continuity-all",
                            tr("包含全部独立附件", "Include all standalone files"),
                            s.include_unlinked,
                            t,
                            e.clone(),
                            |v, _| {
                                let s = &mut v.workbench.continuity;
                                s.include_unlinked = !s.include_unlinked
                            },
                        )),
                );
                panel = panel.child(button(
                    "continuity-pin",
                    tr("加密保存到本机", "Save encrypted copy"),
                    true,
                    t,
                    e,
                    move |v, _| {
                        ask(
                            v,
                            "pin",
                            json!({"root":id,"allFiles":v.workbench.continuity.include_unlinked}),
                        )
                    },
                ));
            }
        }
        return root.child(panel);
    }
    if s.tab == 1 {
        let mut panel = card().child(name(tr("备份计划", "Backup schedule")));
        if cfg!(target_arch = "wasm32") {
            return root.child(panel.child(body(tr("自动加密备份在桌面版运行。此处可导出带校验清单的未加密迁移包。","Scheduled encrypted backups run on desktop. You can download an unencrypted, verified migration archive here."))).child(button("continuity-web-pack",tr("导出迁移包","Export archive"),true,t,e,|v,_|ask(v,"archive",Value::Null))));
        }
        panel=panel.child(body(tr("桌面端登录期间到时备份，唤醒后补跑。恢复密钥只在系统钥匙串，务必另存并与备份分开保管。","Back up while signed in on desktop, catching up after sleep. Save a separate copy of your recovery key.")));
        if let Some(label) = s.catalog["schedule"].as_str() {
            panel = panel.child(body(label))
        }
        if let Some(error) = s.catalog["failure"].as_str() {
            panel = panel.child(body(error))
        }
        panel = panel
            .child(body(tr(
                "间隔小时数（1–720，默认 24）",
                "Interval in hours (1–720, default 24)",
            )))
            .child(input("continuity-hours", "24", t, e.clone(), win, v))
            .child(body(tr(
                "保留份数（1–365，默认 7）",
                "Copies to retain (1–365, default 7)",
            )))
            .child(input("continuity-keep", "7", t, e.clone(), win, v));
        let mut actions = row();
        for (key, label) in [
            ("directory", tr("选择目录", "Choose directory")),
            ("s3", tr("配置 S3", "Configure S3")),
        ] {
            actions=actions.child(button(&format!("continuity-{key}"),label,key=="directory",t,e.clone(),move|v,_|{
                let hours=v.workbench.value("continuity-hours");
                let keep=v.workbench.value("continuity-keep");
                let config=json!({"target":key,"hours":if hours.is_empty(){"24"}else{hours},"keep":if keep.is_empty(){"7"}else{keep}});
                ask(v,"schedule",config)
            }));
        }
        actions = actions
            .child(button(
                "continuity-manual",
                tr("立即备份", "Back up now"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "backup", Value::Null),
            ))
            .child(button(
                "continuity-key",
                tr("另存恢复密钥", "Save recovery key"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "key", Value::Null),
            ));
        if s.catalog["schedule"].is_string() {
            actions = actions.child(button(
                "continuity-disable",
                tr("暂停计划", "Pause schedule"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "stop", Value::Null),
            ));
        }
        let mut list = card()
            .child(name(tr("离线副本与备份", "Local copies & backups")))
            .child(button(
                "continuity-refresh",
                tr("刷新", "Refresh"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "list", Value::Null),
            ));
        if let Some(items) = s.catalog["items"].as_array() {
            if items.is_empty() {
                list = list.child(body(tr("还没有备份。", "No backups yet.")))
            }
            for entry in items.iter().skip(s.archive_page * LIMIT).take(LIMIT) {
                let id = entry["id"].clone();
                let label = format!(
                    "{} · {} · {} {} · {}",
                    entry["date"].as_str().unwrap_or(""),
                    entry["scope"].as_str().unwrap_or_default(),
                    entry["docs"],
                    tr("项", "items"),
                    size(entry["bytes"].as_u64().unwrap_or(0))
                );
                list = list.child(body(&label)).child(button(
                    &format!("continuity-load-{id}"),
                    tr("打开并校验", "Open & verify"),
                    false,
                    t,
                    e.clone(),
                    move |v, _| ask(v, "load", json!({"id":id})),
                ));
            }
            if items.len() > LIMIT {
                list = list.child(pager(1, s.archive_page, items.len()))
            }
        }
        return root.child(panel.child(actions)).child(list);
    }
    if s.tab == 3 {
        let mut panel=card().child(name(tr("最近一次同步冲突","Last sync conflicts")))
            .child(body(tr("原文、单元格或文件在两端都已修改。云端版本保留在原位置，本地修改请查看冲突副本。","Check concurrent text, cell and file changes. Remote versions keep their IDs. Review local conflict copies before resolving.")));
        if s.conflicts.is_empty() {
            panel = panel.child(body(tr("尚未记录冲突。", "No recorded conflicts.")))
        }
        for item in s.conflicts.iter().skip(s.conflict_page * LIMIT).take(LIMIT) {
            let path = openlark_core::project::path(&v.snapshot, item.doc_id);
            panel = panel.child(body(&format!(
                "{path} · {}\n{}  {}\n{}  {}\n{}  {}",
                item.field,
                tr("之前", "Before"),
                item.before,
                tr("本机", "Local"),
                item.local,
                tr("云端", "Remote"),
                item.remote
            )))
        }
        if s.conflicts.len() > LIMIT {
            panel = panel.child(pager(3, s.conflict_page, s.conflicts.len()))
        }
        return root.child(panel);
    }
    let mut recovery=card().child(name(tr("从备份或自建空间迁回","Restore or return from self-hosting")))
        .child(body(tr("从自建服务器用 --export-cloud 导出，再选择 .tar 文件。新账号只继承内容，旧角色、登录与分享权限不会迁移。","Create a .tar with --export-cloud on the self-hosted server. Roles, sessions and link permissions are excluded.")));
    if !s.transferring {
        recovery = recovery.child(
            row()
                .child(button(
                    "continuity-open",
                    tr("选择备份或迁移包", "Choose archive"),
                    true,
                    t,
                    e.clone(),
                    |v, _| ask(v, "open", Value::Null),
                ))
                .child(button(
                    "continuity-archive",
                    tr("导出未加密迁移包", "Export plain archive"),
                    false,
                    t,
                    e.clone(),
                    |v, _| ask(v, "archive", Value::Null),
                )),
        );
    }
    let Some(review) = &s.inspection else {
        return root.child(recovery);
    };
    let a = &review.snapshot;
    recovery = recovery.child(body(&format!(
        "{} → {} · {} {} · {} {} · {}",
        a.user.name,
        v.snapshot.user.name,
        a.docs.len(),
        tr("项", "items"),
        review.files.len(),
        tr("份附件", "files"),
        short(&review.fingerprint, 15)
    )));
    recovery = recovery.child(body(&format!(
        "{} · {} (#{})",
        tr("目标工作区", "Destination workspace"),
        v.active_workspace_name(),
        v.active_workspace_id
    )));
    let mut picks = row().child(button(
        "continuity-everything",
        tr("整个工作区", "Entire workspace"),
        s.root.is_none(),
        t,
        e.clone(),
        |v, _| select(v, None),
    ));
    let rows = a.docs.iter().filter(|d| !d.trashed).collect::<Vec<_>>();
    for doc in rows.iter().skip(s.page * LIMIT).take(LIMIT) {
        let id = doc.id;
        picks = picks.child(button(
            &format!("continuity-select-{id}"),
            &lab(&openlark_core::project::path(a, id)),
            s.root == Some(id),
            t,
            e.clone(),
            move |v, _| select(v, Some(id)),
        ));
    }
    if !s.transferring {
        recovery = recovery.child(picks)
    }
    if rows.len() > LIMIT {
        recovery = recovery.child(pager(2, s.page, rows.len()))
    }
    if let Some(id) = s.root {
        if let Some(row) = a.doc_contents.iter().find(|d| d.doc_id == id) {
            recovery = recovery.child(body(&short(&row.markdown, 600)))
        }
    }
    if !s.transferring {
        let mut inspect = row();
        for (i, (mode, label)) in [
            (RestoreMode::Copy, tr("另存副本", "Restore copies")),
            (
                RestoreMode::Replace,
                tr("原目录新建恢复版", "New version in original folder"),
            ),
            (
                RestoreMode::Migrate,
                tr("迁回空白云空间", "Return to empty cloud"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if (mode == RestoreMode::Replace && s.root.is_none())
                || (mode == RestoreMode::Migrate && s.root.is_some())
            {
                continue;
            }
            inspect = inspect.child(button(
                &format!("continuity-preview-{i}"),
                label,
                s.preview.is_some() && mode == s.mode,
                t,
                e.clone(),
                move |v, _| {
                    let result = preview(v, mode);
                    notice(v, result)
                },
            ));
        }
        recovery = recovery
            .child(body(tr(
                "先检查范围和容量，确认后再写入。",
                "Check scope and quota before writing.",
            )))
            .child(inspect);
    }
    if let Some(plan) = &s.preview {
        if s.mode == RestoreMode::Replace {
            recovery=recovery.child(body(tr("原文和旧分享链接不变。恢复内容会获得新编号，需单独分享。","Original content and links are untouched. The recovered version gets a new ID and needs separate sharing.")))
        }
        recovery = recovery.child(body(&format!(
            "{} {} · {} {} · {} / {} · {} {} · {} {}",
            plan.docs,
            tr("项", "items"),
            plan.files.len(),
            tr("份附件", "files"),
            size(plan.bytes),
            size(review.limit),
            plan.dropped,
            tr("个旧成员权限不迁移", "former memberships excluded"),
            plan.unsupported,
            tr("个不支持的扩展", "unsupported extensions")
        )));
        recovery = recovery.child(body(&format!(
            "{} {}/{}",
            tr("已核对附件", "Verified attachments"),
            s.receipts.len(),
            plan.files.len()
        )));
        if s.transferring && !s.paused {
            recovery = recovery.child(button(
                "continuity-pause",
                tr("当前文件后暂停", "Pause after current file"),
                false,
                t,
                e.clone(),
                |v, _| v.workbench.continuity.paused = true,
            ));
        } else if !s.transferring {
            recovery = recovery.child(button(
                "continuity-confirm",
                tr("确认并继续", "Confirm & continue"),
                true,
                t,
                e.clone(),
                |v, c| {
                    if v.workbench.busy {
                        return;
                    }
                    v.workbench.continuity.paused = false;
                    let result = next(v, c);
                    notice(v, result)
                },
            ))
        }
    }
    if s.applied.is_some() {
        recovery=recovery.child(button("continuity-verify",tr("核对云端","Verify cloud data"),true,t,e.clone(),|v,_|{
            let state=&v.workbench.continuity;
            let info=json!({"fingerprint":state.inspection.as_ref().map(|i|&i.fingerprint),"receipts":state.receipts});
            ask(v,"verify",info)
        }))
    }
    let mut extras = row();
    if !cfg!(target_arch = "wasm32") {
        extras = extras.child(button(
            "continuity-drill",
            tr("空目录恢复演练", "Test restore"),
            false,
            t,
            e.clone(),
            |v, _| ask(v, "drill", Value::Null),
        ))
    }
    extras = extras.child(button(
        "continuity-close",
        tr("关闭预览", "Close preview"),
        false,
        t,
        e.clone(),
        |v, _| {
            let state = &mut v.workbench.continuity;
            if !state.transferring {
                state.inspection = None;
                state.preview = None;
                state.receipts.clear();
                ask(v,"close",Value::Null);
            }
        },
    ));
    recovery = recovery.child(extras);
    if !review.files.is_empty() {
        let mut attachments = card().child(name(tr("归档附件", "Archived files")));
        for (i, item) in review
            .files
            .iter()
            .enumerate()
            .skip(s.file_page * LIMIT)
            .take(LIMIT)
        {
            attachments = attachments
                .child(body(&format!("{} · {}", item.name, size(item.size))))
                .child(button(
                    &format!("continuity-extract-{i}"),
                    tr("另存附件", "Save file"),
                    false,
                    t,
                    e.clone(),
                    move |v, _| ask(v, "extract", json!({"index":i})),
                ));
        }
        if review.files.len() > LIMIT {
            attachments = attachments.child(pager(4, s.file_page, review.files.len()))
        }
        return root.child(recovery).child(attachments);
    }
    root.child(recovery)
}

fn select(v: &mut View, id: Option<u64>) {
    let state = &mut v.workbench.continuity;
    if !state.transferring {
        state.root = id;
        state.preview = None;
        state.receipts.clear();
        state.applied = None;
    }
}
