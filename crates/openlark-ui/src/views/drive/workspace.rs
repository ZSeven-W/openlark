//! Workspace previews are derived only from the selected live document.
//! They do not belong to the example shelf or to the upload queue.
use super::{
    build_structured_preview, OpenLarkAppView, PreviewFileItem, RichFileFormat, StructuredPreview,
};
use openlark_core::WorkspaceSnapshot;

pub(super) fn open(view: &mut OpenLarkAppView, id: u64) {
    let snapshot = &view.snapshot;
    let Some(doc) = snapshot
        .docs
        .iter()
        .find(|d| d.id == id && !d.trashed && d.workspace_id == view.active_workspace_id)
    else {
        return;
    };
    let body = match doc.kind.as_str() {
        "doc" => snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == id)
            .map(|c| c.markdown.clone()),
        "base" => snapshot.bases.iter().find(|b| b.doc_id == id).map(|b| {
            b.records
                .iter()
                .take(100)
                .map(|r| r.title.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        }),
        "board" => snapshot.boards.iter().find(|b| b.doc_id == id).map(|b| {
            b.nodes
                .iter()
                .take(100)
                .map(|n| n.label.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        }),
        _ => None,
    };
    let state = &mut view.admin_extras.file_preview;
    state.open_workspace_doc(id, &doc.title, &doc.kind, body.as_deref());
    if let Some(item) = &mut state.workspace_preview {
        item.owner.clone_from(&doc.creator_name);
        item.updated_at.clone_from(&doc.updated_at);
        if matches!(item.format, RichFileFormat::Xlsx | RichFileFormat::Pptx) {
            state.parsed_preview = Some(preview(item, Some(snapshot)));
        }
    }
}

pub(super) fn preview(
    item: &PreviewFileItem,
    snapshot: Option<&WorkspaceSnapshot>,
) -> StructuredPreview {
    match item.format {
        RichFileFormat::Xlsx => {
            let sheets = snapshot
                .and_then(|s| {
                    s.sheets
                        .iter()
                        .find(|w| Some(w.doc_id) == item.linked_doc_id)
                })
                .map(|w| w.sheets.as_slice())
                .unwrap_or_default();
            let mut rows = Vec::new();
            let mut total_cells = 0;
            if let Some(sheet) = sheets.first() {
                total_cells = sheet.cells.len();
                let height = sheet
                    .cells
                    .iter()
                    .map(|c| c.row.saturating_add(1))
                    .max()
                    .unwrap_or(0)
                    .min(13);
                let width = sheet
                    .cells
                    .iter()
                    .map(|c| c.col.saturating_add(1))
                    .max()
                    .unwrap_or(0)
                    .min(7);
                rows = vec![vec![String::new(); width]; height];
                for cell in &sheet.cells {
                    if let Some(slot) = rows.get_mut(cell.row).and_then(|r| r.get_mut(cell.col)) {
                        slot.clone_from(if cell.computed.is_empty() {
                            &cell.raw
                        } else {
                            &cell.computed
                        });
                    }
                }
            }
            StructuredPreview::XlsxWorkbook {
                sheet_names: sheets.iter().map(|s| s.title.clone()).collect(),
                rows,
                total_cells,
            }
        }
        RichFileFormat::Pptx => {
            let slides = snapshot
                .and_then(|s| {
                    s.slides
                        .iter()
                        .find(|d| Some(d.doc_id) == item.linked_doc_id)
                })
                .map(|d| {
                    d.pages
                        .iter()
                        .take(40)
                        .map(|p| {
                            let body = std::iter::once(p.subtitle.as_str())
                                .chain(p.bullets.iter().map(String::as_str))
                                .chain(
                                    p.elements
                                        .iter()
                                        .flat_map(|e| [e.title.as_str(), e.body.as_str()]),
                                )
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join("\n");
                            (p.title.clone(), body, p.notes.clone())
                        })
                        .collect()
                })
                .unwrap_or_default();
            StructuredPreview::PptxDeck { slides }
        }
        _ if item.text_source.is_none() => StructuredPreview::CodeLines {
            language: item.format.badge().to_owned(),
            lines: Vec::new(),
        },
        _ => build_structured_preview(item),
    }
}
