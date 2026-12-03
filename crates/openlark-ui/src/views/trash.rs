use std::cell::RefCell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::DocMeta;
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::icons;
use crate::theme::OpenLarkTheme;

#[derive(Clone)]
enum TrashConfirm {
    Single(u64, String),
    EmptyAll(usize),
}

thread_local! {
    static PENDING_PURGE: RefCell<Option<TrashConfirm>> = const { RefCell::new(None) };
}

fn kind_display_label(kind: &str) -> &'static str {
    match kind {
        "sheet" => "表格",
        "base" => "多维表格",
        "slides" => "幻灯片",
        "board" | "whiteboard" => "画板",
        "folder" => "文件夹",
        _ => "文档",
    }
}

/// Trash view matching `apps/web/src/pages/trash.tsx`.
pub fn render_trash_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 96.0);
    let e_scroll = entity.clone();
    let e_restore_all = entity.clone();
    let e_empty_all = entity.clone();

    let trashed: Vec<&DocMeta> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| d.trashed)
        .collect();
    let trashed_ids: Vec<u64> = trashed.iter().map(|d| d.id).collect();
    let trashed_count = trashed.len();

    let pending = PENDING_PURGE.with(|p| p.borrow().clone());

    let mut list = v_flex().id("trash-list").w_full();
    list = list.child(div().w_full().h(1.0).bg(theme.kit.border));

    for (idx, doc) in trashed.iter().enumerate() {
        let did = doc.id;
        let dtitle = doc.title.clone();
        let e_restore = entity.clone();
        let e_purge = entity.clone();
        let deleted = doc
            .deleted_at
            .as_deref()
            .unwrap_or("已删除 · 可随时还原");

        list = list
            .child(
                h_flex()
                    .id(("trash-row", idx))
                    .w_full()
                    .h(54.0)
                    .px(8.0)
                    .gap(12.0)
                    .items_center()
                    .justify_between()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .flex_1()
                            .gap(10.0)
                            .items_center()
                            .child(icons::file_kind(&doc.kind, 18.0))
                            .child(
                                text(doc.title.clone())
                                    .size(13.5)
                                    .weight(500)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                Badge::new(("tr-kind", idx), kind_display_label(&doc.kind))
                                    .theme(theme.kit),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .when(!compact, |d| {
                                d.child(
                                    text(format!("{} · {}", doc.location, deleted))
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                )
                            })
                            .child(
                                Button::new(("trash-restore", idx), "还原")
                                    .secondary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_restore.update(app, |this, tcx| {
                                            this.restore_doc(did, tcx);
                                            tcx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new(("trash-purge", idx), "永久删除")
                                    .destructive()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        let title_copy = dtitle.clone();
                                        PENDING_PURGE.with(|p| {
                                            *p.borrow_mut() =
                                                Some(TrashConfirm::Single(did, title_copy));
                                        });
                                        e_purge.update(app, |_, tcx| tcx.notify());
                                    }),
                            ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    // Permanent delete confirmation dialog matching `apps/web/src/pages/trash.tsx` line 63
    let dialog_w = (profile.viewport_width - 32.0).clamp(280.0, 440.0);
    let (confirm_title, confirm_desc) = match &pending {
        Some(TrashConfirm::Single(_, title)) => (
            format!("永久删除「{title}」？"),
            "整个文档连同子内容会被彻底清除，无法恢复。".to_string(),
        ),
        Some(TrashConfirm::EmptyAll(n)) => (
            format!("清空回收站中的 {n} 项？"),
            "所有已删除的文档将被彻底清除，此操作不可撤销。".to_string(),
        ),
        None => (String::new(), String::new()),
    };
    let e_confirm_dismiss = entity.clone();
    let e_confirm_cancel = entity.clone();
    let e_confirm_ok = entity.clone();
    let pending_for_ok = pending.clone();
    let ids_for_purge_all = trashed_ids.clone();

    let confirm_dialog = Dialog::new("trash-purge-confirm", pending.is_some(), confirm_title)
        .size(dialog_w, 190.0)
        .theme(theme.kit)
        .body(
            text(confirm_desc)
                .size(13.0)
                .color(theme.kit.text_secondary),
        )
        .footer(
            h_flex()
                .gap(8.0)
                .child(
                    Button::new("trash-confirm-cancel", "取消")
                        .secondary()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            PENDING_PURGE.with(|p| *p.borrow_mut() = None);
                            e_confirm_cancel.update(app, |_, tcx| tcx.notify());
                        }),
                )
                .child(
                    Button::new("trash-confirm-ok", "确认永久删除")
                        .destructive()
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let target = pending_for_ok.clone();
                            let all_ids = ids_for_purge_all.clone();
                            PENDING_PURGE.with(|p| *p.borrow_mut() = None);
                            e_confirm_ok.update(app, |this, tcx| {
                                match target {
                                    Some(TrashConfirm::Single(id, _)) => {
                                        this.purge_doc(id, tcx);
                                    }
                                    Some(TrashConfirm::EmptyAll(_)) => {
                                        for id in all_ids {
                                            this.purge_doc(id, tcx);
                                        }
                                    }
                                    None => {}
                                }
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            PENDING_PURGE.with(|p| *p.borrow_mut() = None);
            e_confirm_dismiss.update(app, |_, tcx| tcx.notify());
        });

    let content = v_flex()
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(14.0)
        .child(
            h_flex()
                .w_full()
                .h(56.0)
                .pl(extra_pl)
                .pr(extra_pr)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            text("回收站")
                                .size(19.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Badge::new("trash-cnt", format!("{trashed_count} 项"))
                                .theme(theme.kit),
                        ),
                )
                .when(!trashed.is_empty(), |d| {
                    let ids_restore = trashed_ids.clone();
                    d.child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .child(
                                Button::new("trash-restore-all", "全部还原")
                                    .secondary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        let ids = ids_restore.clone();
                                        e_restore_all.update(app, |this, tcx| {
                                            for id in ids {
                                                this.restore_doc(id, tcx);
                                            }
                                            tcx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Button::new("trash-empty-all", "清空回收站")
                                    .destructive()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        PENDING_PURGE.with(|p| {
                                            *p.borrow_mut() =
                                                Some(TrashConfirm::EmptyAll(trashed_count));
                                        });
                                        e_empty_all.update(app, |_, tcx| tcx.notify());
                                    }),
                            ),
                    )
                }),
        )
        .child(
            text("删除的文档会连同子文档一起移到这里，可随时还原或永久删除。")
                .size(13.0)
                .color(theme.kit.text_secondary),
        )
        .child(if trashed.is_empty() {
            v_flex()
                .w_full()
                .p(48.0)
                .gap(12.0)
                .items_center()
                .justify_center()
                .child(
                    h_flex()
                        .w(48.0)
                        .h(48.0)
                        .rounded(24.0)
                        .bg(theme.sidebar_bg)
                        .items_center()
                        .justify_center()
                        .child(icons::trash(22.0, theme.kit.text_muted)),
                )
                .child(
                    text("回收站是空的")
                        .size(13.5)
                        .color(theme.kit.text_muted),
                )
        } else {
            list
        });

    div()
        .size_full()
        .child(
            VScroll::new("trash-view", view.main_scroll_y, content)
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
        )
        .child(confirm_dialog)
}
