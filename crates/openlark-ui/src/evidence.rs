use crate::OpenLarkAppView;
use jian_ui::prelude::*;
use openlark_core::{
    cloud_changes,
    model::{NavModule, WorkspaceSnapshot},
};

pub(crate) fn timestamp() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}

pub fn when_opened(at:Option<u64>, l:crate::i18n::Locale)->String{
    let Some(at)=at else{return "—".into()};
    let seconds=timestamp().saturating_sub(at)/1000;
    match seconds{
        0..60=>l.text("刚刚","Now").to_owned(),
        60..3600=>format!("{} {}",seconds/60,l.text("分钟前","min")),
        3600..86400=>format!("{} {}",seconds/3600,l.text("小时前","h")),
        _=>format!("{} {}",seconds/86400,l.text("天前","d")),
    }
}

impl OpenLarkAppView {
    pub fn visit_evidence(&mut self, id: u64, locator: &str, cx: &mut Context<Self>) {
        if !self.snapshot.docs.iter().any(|d| d.id == id && !d.trashed) {
            return;
        }
        self.open_doc(id, cx);
        self.ai_drawer_open = false;
        let mut parts = locator.split(':');
        let kind = parts.next().unwrap_or_default();
        let n = parts
            .filter_map(|s| s.parse::<usize>().ok())
            .collect::<Vec<_>>();
        match (kind, n.as_slice(), self.active_module) {
            ("cell", [sheet, row, col], NavModule::Sheet) => {
                if self
                    .snapshot
                    .sheets
                    .iter()
                    .find(|d| d.doc_id == id)
                    .and_then(|d| d.sheets.get(*sheet))
                    .and_then(|ws| ws.get_cell(*row, *col))
                    .is_some()
                {
                    self.active_sheet_tab_idx = *sheet;
                    self.select_sheet_cell(*row, *col, false, None, cx);
                }
            }
            ("slide", [page], NavModule::Slides) => {
                if self
                    .active_slide_deck()
                    .is_some_and(|d| *page < d.pages.len())
                {
                    self.active_slide_idx = *page
                }
            }
            ("line", [line], NavModule::Doc) => {
                let Some(raw) = self
                    .snapshot
                    .doc_contents
                    .iter()
                    .find(|d| d.doc_id == id)
                    .and_then(|d| d.markdown.lines().nth(*line))
                else {
                    return;
                };
                let snippet = raw.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
                let idx = self
                    .doc_blocks
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| {
                        !b.text.is_empty()
                            && (b.text.contains(snippet) || snippet.contains(&b.text))
                    })
                    .min_by_key(|(i, _)| i.abs_diff(*line))
                    .map(|(i, _)| i)
                    .unwrap_or(*line);
                if let Some(b) = self.doc_blocks.get(idx) {
                    self.evidence_block = Some(b.id);
                    self.active_block_id = Some(b.id);
                    self.main_scroll_y = (self
                        .doc_blocks
                        .iter()
                        .take(idx)
                        .map(|b| 32. + (b.text.chars().count() / 52) as f32 * 20.)
                        .sum::<f32>()
                        - 40.)
                        .max(0.);
                }
            }
            _ => {}
        }
        cx.notify();
    }
    pub fn integrate_cloud(
        &mut self,
        base: &WorkspaceSnapshot,
        server: &WorkspaceSnapshot,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if !self.web_storage || self.sheet_editing_cell.is_some() {
            return None;
        }
        let active = self.active_doc_meta().map(|d| d.id);
        crate::workbench::continuity::record_conflicts(self,base,server);
        let merged = cloud_changes::reconcile(base, &self.snapshot, server)?;
        let n = merged.copies.len();
        self.snapshot = merged.snapshot;
        self.refresh_drive_tree(cx);
        if let Some(old) = active {
            let id = *merged.copies.get(&old).unwrap_or(&old);
            if self.snapshot.docs.iter().any(|d| d.id == id && !d.trashed) {
                let y = self.main_scroll_y;
                self.open_doc(id, cx);
                self.main_scroll_y = y;
            } else {
                self.switch_module(NavModule::Home);
            }
        }
        if n > 0 {
            self.push_toast(
                self.admin_extras.locale.text(
                    "两端修改均已保留，请查看冲突副本",
                    "Both edits kept. Review the conflict copy.",
                ),
                jian_kit::ToastKind::Info,
                cx,
            );
        }
        cx.notify();
        Some(n)
    }
}
