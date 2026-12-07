//! Commands shared by the editor overflow and embedded design menus.
use super::doc_extras::{DocSidePanel, SuggestionStatus};
use super::openpencil_embed::{parse_block_op_doc, OpenPencilEmbedViewMode};
use super::settings::SettingsPage;
use crate::app_view::OpenLarkAppView;
use crate::i18n::t;
use crate::icons::{self, SvgIcon};
use crate::theme::OpenLarkTheme;
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::model::NavModule;
use openlark_core::openpencil::OpTemplateKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorMenu {
    More,
    Files,
    Design(u64),
    Pages(u64),
    Studio,
    Shapes,
}

impl OpenLarkAppView {
    pub(crate) fn show_editor_menu(&mut self, menu: EditorMenu) {
        self.block_menu_id = None;
        self.slash_menu_block_id = None;
        self.editor_menu_scroll_y = 0.0;
        self.editor_menu = Some(menu);
    }

    fn toggle_doc_panel(&mut self, panel: DocSidePanel) {
        self.doc_extras.active_panel = if self.doc_extras.active_panel == panel {
            DocSidePanel::None
        } else {
            self.doc_comments_open = false;
            panel
        };
    }
}

enum Item {
    Normal,
    Enabled(bool),
    Toggle(bool),
    Next,
}
use Item::*;

struct MenuList {
    entity: Entity<OpenLarkAppView>,
    theme: OpenLarkTheme,
    rows: Vec<Div>,
    height: f32,
}

impl MenuList {
    fn row(
        &mut self,
        id: impl Into<ElementId>,
        icon: SvgIcon,
        label: impl Into<String>,
        state: Item,
        action: impl Fn(&mut OpenLarkAppView, &mut Window, &mut Context<OpenLarkAppView>) + 'static,
    ) {
        let label = label.into();
        let theme = self.theme;
        let enabled = !matches!(state, Enabled(false));
        let checked = matches!(state, Toggle(true));
        let height = if theme.kit.density == Density::Touch {
            42.0
        } else {
            32.0
        };
        let e = self.entity.clone();
        let row = h_flex()
            .id(id)
            .w_full()
            .h(height)
            .rounded(5.0)
            .px(9.0)
            .gap(10.0)
            .items_center()
            .a11y_role(jian_ui::accesskit::Role::MenuItem)
            .a11y_label(label.clone())
            .cursor(if enabled {
                CursorStyle::Pointer
            } else {
                CursorStyle::NotAllowed
            })
            .when(enabled, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |_, win, app| {
                if enabled {
                    e.update(app, |v, cx| {
                        v.editor_menu = None;
                        action(v, win, cx);
                        cx.notify();
                    });
                }
            })
            .child(icon)
            .child(
                div()
                    .flex_1()
                    .min_w(0.0)
                    .child(text(label).size(13.5).color(if enabled {
                        theme.kit.text_primary
                    } else {
                        theme.kit.text_muted
                    })),
            )
            .when(checked, |d| d.child(icons::check(15.0, theme.kit.accent)))
            .when(matches!(state, Next), |d| {
                d.child(icons::chevron_right(14.0, theme.kit.text_muted))
            });
        self.rows.push(row);
        self.height += height;
    }

    fn divider(&mut self) {
        self.rows.push(
            div()
                .w_full()
                .h(9.0)
                .py(4.0)
                .px(6.0)
                .child(div().w_full().h(1.0).bg(self.theme.kit.border)),
        );
        self.height += 9.0;
    }

    fn more(&mut self, view: &OpenLarkAppView) {
        let locale = view.admin_extras.locale;
        let tr = |key| t(locale, key);
        let ink = self.theme.kit.text_secondary;
        if view.active_module == NavModule::Doc {
            let editable = !view.doc_locked;
            let extras = &view.doc_extras;
            let pending = extras
                .suggestions
                .iter()
                .filter(|s| s.doc_id == view.active_doc_id && s.status == SuggestionStatus::Pending)
                .count();
            let mut suggest = tr("doc.suggest").to_owned();
            if pending > 0 {
                suggest.push_str(&format!(" ({pending})"));
            }
            self.row(
                "doc-btn-find",
                icons::search(16.0, ink),
                tr("doc.find"),
                Toggle(extras.find_bar_open),
                |v, _, _| v.doc_extras.find_bar_open = !v.doc_extras.find_bar_open,
            );
            if self.theme.kit.density == Density::Touch {
                self.row(
                    "doc-block-format",
                    icons::list_view(16.0, ink),
                    tr("doc.format"),
                    Enabled(editable),
                    |v, _, _| {
                        v.block_menu_id = v
                            .active_block_id
                            .or_else(|| v.doc_blocks.first().map(|b| b.id))
                    },
                );
            }
            self.row(
                "doc-insert-openpencil-btn",
                icons::design_color(16.0),
                tr("op.insert_design"),
                Enabled(editable),
                |v, _, cx| {
                    v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, cx);
                },
            );
            self.row(
                "doc-ai-ask",
                icons::sparkles(16.0, self.theme.kit.accent),
                tr("doc.summarize"),
                Normal,
                |v, _, cx| {
                    v.ai_drawer_open = true;
                    v.share_drawer_open = false;
                    let title = v
                        .active_doc_meta()
                        .map(|d| d.title.as_str())
                        .unwrap_or_default();
                    v.ask_ai(&format!("总结文档《{title}》"), cx);
                },
            );
            self.row(
                "doc-btn-distill-noema",
                icons::brain(16.0, self.theme.memory_accent),
                tr("doc.distill_memory"),
                Normal,
                |v, _, cx| {
                    v.distill_active_doc_to_noema(cx);
                },
            );
            self.row(
                "doc-cover-btn",
                icons::image_cover(16.0, ink),
                tr(if view.doc_cover_idx.is_some() {
                    "doc.change_cover"
                } else {
                    "doc.cover"
                }),
                Enabled(editable),
                |v, _, _| v.cycle_doc_cover(),
            );
            self.divider();
            self.row(
                "doc-btn-suggest",
                icons::edit(16.0, ink),
                suggest,
                Toggle(extras.suggesting_mode),
                |v, _, _| {
                    v.toggle_doc_suggesting_mode();
                    if v.doc_extras.suggesting_mode {
                        v.doc_comments_open = false;
                        v.doc_extras.active_panel = DocSidePanel::Suggestions;
                    } else {
                        v.doc_extras.active_panel = DocSidePanel::None;
                    }
                },
            );
            self.row(
                "doc-btn-history",
                icons::clock(16.0, ink),
                tr("doc.history"),
                Toggle(extras.active_panel == DocSidePanel::History),
                |v, _, _| v.toggle_doc_panel(DocSidePanel::History),
            );
            self.row(
                "doc-btn-backlinks",
                icons::link(16.0, ink),
                tr("doc.backlinks"),
                Toggle(extras.active_panel == DocSidePanel::Backlinks),
                |v, _, _| v.toggle_doc_panel(DocSidePanel::Backlinks),
            );
            self.row(
                "doc-lock-btn",
                icons::lock(true, 16.0, ink),
                tr("doc.lock"),
                Toggle(view.doc_locked),
                |v, _, _| v.doc_locked = !v.doc_locked,
            );
            self.row(
                "doc-btn-watermark",
                icons::grid_view(16.0, ink),
                tr("doc.watermark"),
                Toggle(extras.watermark_enabled),
                |v, _, _| v.doc_extras.watermark_enabled = !v.doc_extras.watermark_enabled,
            );
            self.divider();
            self.row(
                "doc-undo-btn",
                icons::undo(false, 16.0, ink),
                tr("doc.undo"),
                Enabled(editable && view.can_undo_active()),
                |v, _, cx| v.undo_active_module(cx),
            );
            self.row(
                "doc-redo-btn",
                icons::undo(true, 16.0, ink),
                tr("doc.redo"),
                Enabled(editable && view.can_redo_active()),
                |v, _, cx| v.redo_active_module(cx),
            );
            self.row(
                "doc-save-btn",
                icons::cloud_check(16.0, ink),
                tr("common.save"),
                Enabled(editable),
                |v, _, cx| v.save_active_doc(cx),
            );
            self.row(
                "doc-files-btn",
                icons::drive(16.0, ink),
                tr("doc.files"),
                Next,
                |v, _, _| v.show_editor_menu(EditorMenu::Files),
            );
            self.divider();
        } else {
            self.row(
                "hdr-upload-btn",
                icons::arrow_up(16.0, ink),
                tr("shell.uploads_entry"),
                Normal,
                |v, _, _| v.admin_extras.upload_drawer_open = true,
            );
            self.row(
                "hdr-security-btn",
                icons::lock(true, 16.0, ink),
                tr("shell.security_entry"),
                Normal,
                |v, _, cx| v.open_settings(SettingsPage::Account, cx),
            );
        }
        self.row(
            "hdr-settings-btn",
            icons::settings(16.0, ink),
            t(locale, "settings.title"),
            Normal,
            |v, _, cx| v.open_settings(SettingsPage::General, cx),
        );
        self.row(
            "hdr-lang-btn",
            icons::list_view(16.0, ink),
            locale.switch_label(),
            Normal,
            |v, _, _| v.admin_extras.toggle_locale(),
        );
    }

    fn files(&mut self, view: &OpenLarkAppView) {
        let tr = |key| t(view.admin_extras.locale, key);
        let ink = self.theme.kit.text_secondary;
        self.row(
            "doc-menu-back",
            icons::more(16.0, ink),
            tr("doc.back"),
            Normal,
            |v, _, _| v.show_editor_menu(EditorMenu::More),
        );
        self.divider();
        let mut drafts = tr("doc.drafts").to_owned();
        let count = view.doc_extras.draft_store.len();
        if count > 0 {
            drafts.push_str(&format!(" ({count})"));
        }
        self.row(
            "doc-btn-drafts",
            icons::drive(16.0, ink),
            drafts,
            Toggle(view.doc_extras.active_panel == DocSidePanel::Drafts),
            |v, _, _| v.toggle_doc_panel(DocSidePanel::Drafts),
        );
        self.row(
            "doc-btn-save-draft",
            icons::copy(16.0, ink),
            tr("doc.save_draft"),
            Normal,
            |v, _, cx| {
                let _ = v.save_active_doc_offline_draft(cx);
            },
        );
        self.divider();
        self.row(
            "doc-exp-docx",
            icons::arrow_down(16.0, ink),
            format!("{} DOCX", tr("common.export")),
            Normal,
            |v, _, cx| {
                let _ = v.export_active_doc_docx(cx);
            },
        );
        self.row(
            "doc-exp-md",
            icons::arrow_down(16.0, ink),
            format!("{} Markdown", tr("common.export")),
            Normal,
            |v, _, cx| {
                v.export_active_doc_markdown(cx);
            },
        );
        self.row(
            "doc-exp-pdf",
            icons::arrow_down(16.0, ink),
            format!("{} PDF", tr("common.export")),
            Normal,
            |v, _, cx| {
                v.export_active_doc_pdf_html(cx);
            },
        );
        self.row(
            "doc-imp-md",
            icons::arrow_up(16.0, ink),
            tr("doc.import_md"),
            Enabled(!view.doc_locked),
            |v, _, cx| {
                let sample = concat!(
                    "# 导入文档示例\n\n",
                    "> [!NOTE] 已通过 openlark-ooxml 解析导入\n\n",
                    "- 支持标题、列表、公式与表格",
                );
                v.push_doc_undo();
                v.import_markdown_into_active_doc(sample, cx);
            },
        );
    }

    fn studio(&mut self, view: &OpenLarkAppView) {
        let tr = |key| t(view.admin_extras.locale, key);
        let ink = self.theme.kit.text_secondary;
        let st = &view.openpencil;
        self.row(
            "op-top-tpl",
            icons::grid_view(16.0, ink),
            tr("op.templates"),
            Toggle(st.template_menu_open),
            |v, _, _| {
                v.openpencil.template_menu_open = !v.openpencil.template_menu_open;
                v.openpencil.import_modal_open = false;
            },
        );
        self.row(
            "op-top-import",
            icons::arrow_up(16.0, ink),
            tr("op.import_op"),
            Toggle(st.import_modal_open),
            |v, _, _| {
                v.openpencil.import_modal_open = !v.openpencil.import_modal_open;
                v.openpencil.template_menu_open = false;
            },
        );
        self.row(
            "op-top-export-op",
            icons::arrow_down(16.0, ink),
            tr("op.export_op"),
            Normal,
            |v, _, cx| {
                v.studio_export_op(cx);
            },
        );
        self.row(
            "op-top-export-svg",
            icons::arrow_down(16.0, ink),
            tr("op.export_svg"),
            Normal,
            |v, _, cx| {
                v.studio_export_svg(cx);
            },
        );
        self.divider();
        self.row(
            "op-menu-undo",
            icons::undo(false, 16.0, ink),
            tr("doc.undo"),
            Enabled(!st.undo_stack.is_empty()),
            |v, _, cx| {
                v.studio_undo(cx);
            },
        );
        self.row(
            "op-menu-redo",
            icons::undo(true, 16.0, ink),
            tr("doc.redo"),
            Enabled(!st.redo_stack.is_empty()),
            |v, _, cx| {
                v.studio_redo(cx);
            },
        );
        self.divider();
        self.row(
            "op-top-harness",
            icons::settings(16.0, ink),
            tr("op.harness_title"),
            Normal,
            |v, _, cx| v.open_settings(SettingsPage::AiDesign, cx),
        );
    }

    fn design(&mut self, view: &OpenLarkAppView, bid: u64, idx: usize) {
        let locale = view.admin_extras.locale;
        let ink = self.theme.kit.text_secondary;
        let editable = !view.doc_locked;
        let st = view.openpencil.embed_blocks.get(&bid);
        let current = st.map(|s| s.view_mode).unwrap_or_default();
        use OpenPencilEmbedViewMode::*;
        for (mi, (mode, key, icon)) in [
            (Canvas, "op.canvas", icons::design(16.0, ink)),
            (Code, "op.code", icons::code(16.0, ink)),
            (Lint, "op.lint", icons::todo_box(true, 16.0, ink, ink)),
        ]
        .into_iter()
        .enumerate()
        {
            self.row(
                ("op-blk-mode", idx * 8 + mi),
                icon,
                t(locale, key),
                Toggle(current == mode),
                move |v, _, _| {
                    let s = v.openpencil.embed_blocks.entry(bid).or_default();
                    s.view_mode = mode;
                    s.close_panels();
                },
            );
        }
        self.divider();
        if editable {
            self.row(
                ("op-blk-tpl", idx),
                icons::grid_view(16.0, ink),
                t(locale, "op.templates"),
                Toggle(st.is_some_and(|s| s.template_picker_open)),
                move |v, _, _| {
                    let s = v.openpencil.embed_blocks.entry(bid).or_default();
                    let open = !s.template_picker_open;
                    s.close_panels();
                    s.template_picker_open = open;
                    s.view_mode = Canvas;
                },
            );
            self.row(
                ("op-blk-harness", idx),
                icons::sparkles(16.0, self.theme.kit.accent),
                t(locale, "op.generate"),
                Toggle(st.is_some_and(|s| s.harness_bar_open)),
                move |v, _, _| {
                    let s = v.openpencil.embed_blocks.entry(bid).or_default();
                    let open = !s.harness_bar_open;
                    s.close_panels();
                    s.harness_bar_open = open;
                    s.view_mode = Canvas;
                },
            );
            self.row(
                ("op-blk-imp", idx),
                icons::arrow_up(16.0, ink),
                t(locale, "op.import_op"),
                Toggle(st.is_some_and(|s| s.import_panel_open)),
                move |v, _, _| {
                    let s = v.openpencil.embed_blocks.entry(bid).or_default();
                    let open = !s.import_panel_open;
                    s.close_panels();
                    s.import_panel_open = open;
                    s.view_mode = Canvas;
                },
            );
        }
        self.row(
            ("op-blk-svg", idx),
            icons::arrow_down(16.0, ink),
            t(locale, "op.export_svg"),
            Normal,
            move |v, _, cx| {
                v.openpencil_block_export_svg(bid, cx);
            },
        );
        if editable {
            self.divider();
            self.row(
                ("op-blk-undo", idx),
                icons::undo(false, 16.0, ink),
                t(locale, "doc.undo"),
                Enabled(st.is_some_and(|s| !s.local_undo.is_empty())),
                move |v, _, cx| {
                    v.openpencil_block_undo(bid, cx);
                },
            );
            self.row(
                ("op-blk-redo", idx),
                icons::undo(true, 16.0, ink),
                t(locale, "doc.redo"),
                Enabled(st.is_some_and(|s| !s.local_redo.is_empty())),
                move |v, _, cx| {
                    v.openpencil_block_redo(bid, cx);
                },
            );
        }
    }
}

pub(crate) fn render(
    view: &OpenLarkAppView,
    kind: EditorMenu,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let mut list = MenuList {
        entity: entity.clone(),
        theme,
        rows: Vec::new(),
        height: 0.0,
    };
    let (menu_id, trigger, width) = match kind {
        EditorMenu::Shapes => {
            use super::openpencil_studio::{tool_icon, OpStudioTool};
            for (idx, shape) in [
                OpStudioTool::Rect,
                OpStudioTool::Ellipse,
                OpStudioTool::Line,
            ]
            .into_iter()
            .enumerate()
            {
                list.row(
                    ("op-shape", idx),
                    tool_icon(shape, 16.0, theme.kit.text_secondary),
                    shape.label(),
                    Toggle(view.openpencil.shape_tool == shape),
                    move |v, _, _| {
                        v.openpencil.shape_tool = shape;
                        v.openpencil.active_tool = shape;
                    },
                );
            }
            ("op-shape-menu", ElementId::from("op-shapes"), 158.0)
        }
        EditorMenu::Studio => {
            list.studio(view);
            ("op-studio-menu", ElementId::from("op-top-more"), 206.0)
        }
        EditorMenu::More | EditorMenu::Files => {
            if kind == EditorMenu::More {
                list.more(view);
            } else {
                list.files(view);
            }
            ("doc-more-menu", ElementId::from("hdr-more-btn"), 226.0_f32)
        }
        EditorMenu::Design(bid) | EditorMenu::Pages(bid) => {
            let Some((idx, b)) = view
                .doc_blocks
                .iter()
                .enumerate()
                .find(|(_, b)| b.id == bid)
            else {
                return div();
            };
            if kind == EditorMenu::Pages(bid) {
                let doc = parse_block_op_doc(&b.text);
                let current = view
                    .openpencil
                    .embed_blocks
                    .get(&bid)
                    .map_or(0, |s| s.page_idx);
                for (pi, p) in doc.pages.iter().enumerate() {
                    list.row(
                        ("op-blk-page", idx * 16 + pi),
                        icons::outline(16.0, theme.kit.text_secondary),
                        p.name.clone(),
                        Toggle(pi == current),
                        move |v, _, _| {
                            let s = v.openpencil.embed_blocks.entry(bid).or_default();
                            s.page_idx = pi;
                            s.zoom_scale = 1.0;
                            s.manual_view = None;
                            s.selected_node_id = None;
                            s.drag = None;
                        },
                    );
                }
                (
                    "op-pages-menu",
                    ElementId::from(("op-blk-pages", idx)),
                    200.0,
                )
            } else {
                list.design(view, bid, idx);
                ("op-more-menu", ElementId::from(("op-blk-more", idx)), 196.0)
            }
        }
    };
    let (vw, vh) = window.viewport_size();
    let sa = window.display_metrics().effective_safe_area();
    let x_min = sa.left + 8.0;
    let y_min = sa.top + 8.0;
    let bottom = vh - sa.bottom - 8.0;
    let width = width.min((vw - sa.right - x_min - 8.0).max(1.0));
    let mut kit = theme.kit;
    kit.surface_elevated = theme.canvas_bg;
    kit.border_strong = kit.border;
    kit.density = Density::Compact;
    let height = (list.height + 2.0 * kit.density.padding_y() + 2.0).min((bottom - y_min).max(1.0));
    let anchor =
        window
            .element_bounds(&trigger)
            .unwrap_or(Rect::xywh(vw - 42.0, sa.top + 10.0, 30.0, 32.0));
    let raw_x = match kind {
        EditorMenu::Studio => anchor.origin.x,
        EditorMenu::Shapes => anchor.origin.x + anchor.size.x + 12.0,
        _ => anchor.origin.x + anchor.size.x - width,
    };
    let x = raw_x.clamp(x_min, (vw - sa.right - width - 8.0).max(x_min));
    let below = anchor.origin.y + anchor.size.y + 6.0;
    let above = anchor.origin.y - height - 6.0;
    let y = if below + height > bottom && above >= y_min {
        above
    } else {
        below.clamp(y_min, (bottom - height).max(y_min))
    };
    let scroll = entity.clone();
    let mut rows = v_flex().w_full();
    for row in list.rows {
        rows = rows.child(row);
    }
    let content = VScroll::new("editor-menu-scroll", view.editor_menu_scroll_y, rows)
        .theme(kit)
        .on_scroll(move |dy, max, _, app| {
            scroll.update(app, |v, cx| {
                v.editor_menu_scroll_y = (v.editor_menu_scroll_y - dy).clamp(0.0, max);
                cx.notify();
            })
        });
    div().child(
        Popover::new(menu_id, true, Rect::xywh(x, y, width, height), content)
            .theme(kit)
            .on_dismiss(move |_, app| {
                entity.update(app, |v, cx| {
                    v.editor_menu = None;
                    cx.notify();
                })
            }),
    )
}
