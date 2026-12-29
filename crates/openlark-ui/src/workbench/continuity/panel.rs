use super::*;
use crate::{
    icons,
    text_wrap::wrapped_text,
    theme::OpenLarkTheme,
    workbench::controls::{button, input, link, tab as tab_control},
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
    h_flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .gap(9.)
        .flex_wrap()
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
            ((w - 70.) / 8.).max(18.) as usize,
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
            .rounded(12.)
            .border_1()
            .border_color(t.kit.border)
            .bg(t.surface_card)
            .flex_shrink_0()
            .p(if w < 500. { 14. } else { 20. })
            .gap(14.)
    };
    let rule = || div().h(1.).w_full().flex_shrink_0().bg(t.kit.border);
    let head = |icon: icons::SvgIcon, label: &str| {
        row()
            .gap(11.)
            .child(
                h_flex()
                    .w(34.)
                    .h(34.)
                    .rounded(10.)
                    .items_center()
                    .justify_center()
                    .bg(t.active_bg)
                    .child(icon),
            )
            .child(div().flex_1().min_w(0.).child(wrapped_text(
                label,
                ((w - 100.) / 8.6).max(13.) as usize,
                16.,
                t.kit.text_primary,
                640,
            )))
    };
    let callout = |label: &str| {
        v_flex()
            .w_full()
            .rounded(9.)
            .p(12.)
            .bg(t.surface_subtle)
            .child(body(label))
    };
    let lab = |s: &str| short(s, ((w - 80.) / 14.).clamp(10., 42.) as usize);
    let mut tabs = row().gap(if w > 540. { 18. } else { 4. });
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
        tabs = tabs.child(tab_control(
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
    let root = v_flex()
        .w_full()
        .gap(19.)
        .flex_shrink_0()
        .child(v_flex().w_full().flex_shrink_0().child(tabs).child(rule()));
    if cfg!(target_arch = "wasm32") && matches!(s.tab, 0 | 1) {
        let offline = s.tab == 0;
        let title = if offline {
            tr("离线访问项目", "Offline access")
        } else {
            tr("定期备份", "Scheduled backups")
        };
        let hint = if offline {
            tr(
                "在桌面版选择要离线使用的文件夹或文档，关联附件可一起加密保存。",
                "Use the desktop app to pin a folder or document with its linked files.",
            )
        } else {
            tr("在桌面版设置备份周期，选择本机目录或 S3 存储，并单独保管恢复密钥。","Set up scheduled backups to a local folder or S3 in the desktop app. Store your recovery key separately.")
        };
        let id = if offline {
            "continuity-web-export"
        } else {
            "continuity-web-pack"
        };
        let actions = row()
            .child(button(
                id,
                tr("导出迁移包", "Export archive"),
                true,
                t,
                e.clone(),
                |v, _| ask(v, "archive", Value::Null),
            ))
            .child(link(
                "continuity-to-restore",
                tr("恢复与迁移", "Restore & migrate"),
                true,
                t,
                e,
                |v, _| {
                    v.workbench.continuity.tab = 2;
                    v.workbench.scroll = 0.;
                },
            ));
        return root.child(card().child(head(icons::drive(18.,t.kit.accent),title)).child(body(hint)).child(rule())
            .child(name(tr("下载云空间副本","Download a cloud copy")))
            .child(body(tr("迁移包附带校验清单，未加密。请将它保存在安全的位置。","The archive includes a verification manifest and is unencrypted. Store it securely.")))
            .child(actions));
    }
    if s.tab == 0 {
        let mut panel=card().child(head(icons::drive(18.,t.kit.accent),tr("选择离线内容","Choose offline content")))
            .child(body(tr("选中文件夹或文档后，将一并保存子项、内部引用和关联附件。私人查询和忽略项不包含在内。","Select a folder or document to include its contents, internal references and linked files. Private queries and ignored items are excluded."))).child(rule());
        let docs = v
            .snapshot
            .docs
            .iter()
            .filter(|d| !d.trashed)
            .collect::<Vec<_>>();
        let mut picks = v_flex().w_full().flex_shrink_0().gap(4.);
        for doc in docs.iter().skip(s.pin_page * LIMIT).take(LIMIT) {
            let id = doc.id;
            let title = lab(&openlark_core::project::path(&v.snapshot, id));
            let selected = s.pin == Some(id);
            picks = picks.child(
                row()
                    .rounded(8.)
                    .gap(7.)
                    .px(10.)
                    .py(3.)
                    .bg(if selected {
                        t.active_bg
                    } else {
                        t.surface_card
                    })
                    .child(icons::file_kind(&doc.kind, 17.))
                    .child(link(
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
                    .when(selected, |d| {
                        d.child(div().flex_1())
                            .child(icons::check(16., t.kit.accent))
                    }),
            )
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
                panel = panel.child(callout(&display)).child(
                    row()
                        .child(link(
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
                panel = panel.child(row().child(button(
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
                )));
            }
        }
        return root.child(panel);
    }
    if s.tab == 1 {
        let mut panel=card().child(head(icons::clock(18.,t.kit.accent),tr("备份计划","Backup schedule")))
            .child(body(tr("桌面版登录期间自动备份，休眠后会补跑。恢复密钥保存在系统钥匙串，请另存一份并与备份分开保管。","Backups run while signed in and catch up after sleep. Keep a copy of your recovery key separate from your backups.")));
        if let Some(label) = s.catalog["schedule"].as_str() {
            panel = panel.child(callout(label))
        }
        if let Some(error) = s.catalog["failure"].as_str() {
            panel = panel.child(body(error))
        }
        let mut fields = if w > 600. { h_flex() } else { v_flex() };
        fields = fields.w_full().gap(16.).flex_shrink_0();
        for (id, hint, label) in [
            (
                "continuity-hours",
                "24",
                tr("备份间隔（1–720 小时）", "Interval (1–720 hours)"),
            ),
            (
                "continuity-keep",
                "7",
                tr("保留副本（1–365 份）", "Keep copies (1–365)"),
            ),
        ] {
            fields = fields.child(
                v_flex()
                    .min_w(0.)
                    .gap(8.)
                    .when(w > 600., |d| d.flex_1())
                    .when(w <= 600., |d| d.w_full())
                    .child(body(label))
                    .child(input(id, hint, t, e.clone(), win, v)),
            );
        }
        panel = panel.child(fields).child(rule());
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
            .child(link(
                "continuity-manual",
                tr("立即备份", "Back up now"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "backup", Value::Null),
            ))
            .child(link(
                "continuity-key",
                tr("另存恢复密钥", "Save recovery key"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "key", Value::Null),
            ));
        if s.catalog["schedule"].is_string() {
            actions = actions.child(link(
                "continuity-disable",
                tr("暂停计划", "Pause schedule"),
                false,
                t,
                e.clone(),
                |v, _| ask(v, "stop", Value::Null),
            ));
        }
        let mut list = card().child(
            row()
                .justify_between()
                .child(name(tr("离线副本与备份", "Local copies & backups")))
                .child(link(
                    "continuity-refresh",
                    tr("刷新", "Refresh"),
                    true,
                    t,
                    e.clone(),
                    |v, _| ask(v, "list", Value::Null),
                )),
        );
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
                list = list.child(rule()).child(
                    row()
                        .child(icons::lock(true, 15., t.kit.text_secondary))
                        .child(div().flex_1().min_w(0.).child(wrapped_text(
                            &label,
                            ((w - 200.) / 8.).max(12.) as usize,
                            13.,
                            t.kit.text_primary,
                            500,
                        )))
                        .child(link(
                            &format!("continuity-load-{id}"),
                            tr("打开并校验", "Open & verify"),
                            true,
                            t,
                            e.clone(),
                            move |v, _| ask(v, "load", json!({"id":id})),
                        )),
                );
            }
            if items.len() > LIMIT {
                list = list.child(pager(1, s.archive_page, items.len()))
            }
        }
        return root.child(panel.child(actions)).child(list);
    }
    if s.tab == 3 {
        let mut panel = card().child(head(
            icons::cloud_check(18., t.kit.accent),
            tr("同步记录", "Sync history"),
        ));
        if s.conflicts.is_empty() {
            return root.child(panel.child(callout(tr(
                "尚未记录同步冲突。两端同时修改同一内容时，可在这里核对版本。",
                "No conflicts recorded. Concurrent changes will appear here for comparison.",
            ))));
        }
        panel = panel.child(body(tr(
            "云端内容保留在原位置，本机修改已另存为冲突副本。",
            "Remote content stays in place. Local edits are available as conflict copies.",
        )));
        for item in s.conflicts.iter().skip(s.conflict_page * LIMIT).take(LIMIT) {
            let path = openlark_core::project::path(&v.snapshot, item.doc_id);
            panel = panel
                .child(rule())
                .child(body(&format!("{path} · {}", item.field)));
            for (label, value) in [
                (tr("之前", "Before"), &item.before),
                (tr("本机", "Local"), &item.local),
                (tr("云端", "Remote"), &item.remote),
            ] {
                panel = panel.child(callout(&format!("{label}　{value}")));
            }
        }
        if s.conflicts.len() > LIMIT {
            panel = panel.child(pager(3, s.conflict_page, s.conflicts.len()))
        }
        return root.child(panel);
    }
    let mut recovery=card().child(head(icons::upload_tray(18.,t.kit.accent),tr("从备份或自建空间迁回","Restore or return from self-hosting")))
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
                .child(link(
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
    let mut picks = row().child(link(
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
        picks = picks.child(link(
            &format!("continuity-select-{id}"),
            &lab(&openlark_core::project::path(a, id)),
            s.root == Some(id),
            t,
            e.clone(),
            move |v, _| select(v, Some(id)),
        ));
    }
    if !s.transferring {
        recovery = recovery.child(rule()).child(picks)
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
        extras = extras.child(link(
            "continuity-drill",
            tr("空目录恢复演练", "Test restore"),
            false,
            t,
            e.clone(),
            |v, _| ask(v, "drill", Value::Null),
        ))
    }
    extras = extras.child(link(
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
                ask(v, "close", Value::Null);
            }
        },
    ));
    recovery = recovery.child(extras);
    if !review.files.is_empty() {
        let mut attachments = card().child(head(
            icons::drive(17., t.kit.accent),
            tr("归档附件", "Archived files"),
        ));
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
