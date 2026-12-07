//! Comprehensive parity tests for Cloud Docs (`block_editor.rs`, `doc.rs`, `doc_extras.rs`)
//! and Spreadsheet (`sheet.rs`, `sheet_extras.rs`).

use jian_ui::{Color, TestAppContext, WgpuWindowHost};
use openlark_core::model::{NavModule, RemotePeer};
use openlark_ui::block_editor::{
    all_slash_menu_items, format_latex_preview, parse_doc_to_blocks, serialize_blocks_to_markdown,
    slash_menu_items, BlockKind, CollabTableData, ColumnsData, CountdownData, DocBlock, PollData,
    TabsData,
};
use openlark_ui::views::doc_extras::{
    compute_block_diff, DiffLineKind, DocSidePanel, OfflineDraftEntry, OfflineDraftStore,
    SuggestionKind, SuggestionStatus,
};
use openlark_ui::views::sheet_extras::{
    apply_formula_autocomplete, compute_pivot_table, compute_visible_rows,
    evaluate_cell_cond_visual, generate_formula_from_nl, match_formula_autocomplete,
    resolve_cell_sparkline, unique_column_values, ChartKind, CondFormatVisualKind, PivotAgg,
    PivotConfig, SheetCondFormatVisual, SheetSidePanel, SparklineKind, FORMULA_CATALOG,
};
use openlark_ui::OpenLarkAppView;

#[test]
fn doc_all_14_rich_blocks_slash_insertion_codecs_and_markdown_roundtrip() {
    assert_eq!(BlockKind::ALL.len(), 26);
    assert_eq!(BlockKind::RICH_KINDS.len(), 15);
    assert_eq!(slash_menu_items("").len(), 26);
    assert_eq!(all_slash_menu_items("").len(), 26);

    // Verify slash query search hits every rich block kind
    for (q, expected) in [
        ("table", BlockKind::CollabTable),
        ("columns", BlockKind::Columns),
        ("math", BlockKind::Math),
        ("mermaid", BlockKind::Mermaid),
        ("image", BlockKind::Image),
        ("audio", BlockKind::Audio),
        ("video", BlockKind::Video),
        ("file", BlockKind::FileAttachment),
        ("poll", BlockKind::Poll),
        ("countdown", BlockKind::Countdown),
        ("tabs", BlockKind::Tabs),
        ("synced", BlockKind::SyncedBlock),
        ("bookmark", BlockKind::LinkPreview),
        ("toc", BlockKind::SubpageToc),
    ] {
        let items = slash_menu_items(q);
        assert!(
            items.iter().any(|i| i.kind == expected),
            "slash query `{q}` should match {expected:?}"
        );
    }

    // Markdown shortcut for $$ -> Math and ```mermaid -> Mermaid
    let mut math_blk = DocBlock::new(1, BlockKind::Paragraph, "$$");
    assert_eq!(math_blk.try_markdown_shortcut(), Some(BlockKind::Math));
    assert!(format_latex_preview(&math_blk.text).contains('∑'));

    let mut mm_blk = DocBlock::new(2, BlockKind::Paragraph, "```mermaid");
    assert_eq!(mm_blk.try_markdown_shortcut(), Some(BlockKind::Mermaid));

    // Round-trip all 14 rich blocks through Markdown serialize -> parse
    let mut blocks = Vec::new();
    for (idx, kind) in BlockKind::RICH_KINDS.iter().copied().enumerate() {
        blocks.push(DocBlock::new((idx + 1) as u64, kind, ""));
    }
    let md = serialize_blocks_to_markdown(&blocks);
    let mut next_id = 100;
    let reparsed = parse_doc_to_blocks(&md, None, &mut next_id);
    assert_eq!(reparsed.len(), BlockKind::RICH_KINDS.len());
    for (orig, rt) in blocks.iter().zip(reparsed.iter()) {
        assert_eq!(
            orig.kind, rt.kind,
            "rich block {:?} must round-trip cleanly through Markdown",
            orig.kind
        );
    }

    // Exercise rich block interactive mutations inside OpenLarkAppView
    let mut cx = TestAppContext::new(1280.0, 900.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let mut last = v.doc_blocks.last().map(|b| b.id);
        for kind in BlockKind::RICH_KINDS {
            v.insert_block_after(last, BlockKind::Paragraph, None, vcx);
            let bid = v.active_block_id.unwrap();
            v.apply_rich_slash_command(bid, kind, None, vcx);
            match kind {
                BlockKind::CollabTable => {
                    v.collab_table_add_row(bid, vcx);
                    v.collab_table_add_col(bid, vcx);
                    v.collab_table_set_cell(bid, 1, 0, "核验单元格", vcx);
                    let tbl = CollabTableData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    );
                    assert_eq!(tbl.headers.len(), 4);
                    assert_eq!(tbl.rows.len(), 3);
                    assert_eq!(tbl.rows[0][0], "核验单元格");
                }
                BlockKind::Columns => {
                    v.columns_set_count(bid, 3, vcx);
                    let cols = ColumnsData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    );
                    assert_eq!(cols.columns.len(), 3);
                }
                BlockKind::Poll => {
                    let before = PollData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    )
                    .total_votes();
                    v.poll_vote_option(bid, 0, vcx);
                    v.poll_add_option(bid, "WASM 离线引擎", vcx);
                    let after = PollData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    );
                    assert_eq!(after.total_votes(), before + 1);
                    assert!(after.options.iter().any(|o| o.label == "WASM 离线引擎"));
                }
                BlockKind::Countdown => {
                    let before = CountdownData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    )
                    .days_remaining;
                    v.countdown_adjust_days(bid, 5, vcx);
                    let after = CountdownData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    )
                    .days_remaining;
                    assert_eq!(after, before + 5);
                }
                BlockKind::Tabs => {
                    v.tabs_add_tab(bid, vcx);
                    let tabs = TabsData::parse(
                        &v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text,
                    );
                    assert_eq!(tabs.tabs.len(), 4);
                }
                _ => {}
            }
            last = Some(bid);
        }
        vcx.notify();
    });

    let snap = cx.render_frame().expect("render doc with all 14 rich blocks");
    assert!(snap.bounds("doc-blocks-stack").is_some());
    assert!(snap.bounds("doc-extras-bar").is_none());
    let more = snap.bounds("hdr-more-btn").unwrap();
    assert!(cx.click(more.origin.x + 10.0, more.origin.y + 10.0));
    let popup = cx.render_frame().unwrap();
    assert!(popup.bounds("doc-btn-history").is_some());
    assert_eq!(snap.bounds("doc-view"), popup.bounds("doc-view"));
}

#[test]
fn doc_remote_cursors_follow_mode_track_changes_diff_restore_find_replace() {
    let mut cx = TestAppContext::new(1280.0, 860.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);

        // 1. Remote collaborator cursors & Follow Mode
        v.remote_peers.push(RemotePeer {
            client_id: 42,
            user_id: Some(7),
            name: "林晨".into(),
            initials: "林".into(),
            color_hex: "#F54A45".into(),
            cursor: Some(serde_json::json!({ "blockIdx": 1, "offset": 4 })),
            selection: Some(serde_json::json!({ "start": 4, "end": 12 })),
            state: serde_json::Value::Null,
        });
        let cursors = v.active_doc_remote_cursors();
        assert_eq!(cursors.len(), 1);
        assert_eq!(cursors[0].block_idx, 1);
        v.toggle_follow_peer(42);
        assert_eq!(v.doc_extras.following_peer_id, Some(42));
        if v.doc_blocks.len() > 1 {
            assert_eq!(v.active_block_id, Some(v.doc_blocks[1].id));
        }

        // 2. Track Changes / Suggestions Accept & Reject
        v.toggle_doc_suggesting_mode();
        assert!(v.doc_extras.suggesting_mode);
        let target_bid = v.doc_blocks[0].id;
        let orig_text = v.doc_blocks[0].text.clone();
        let acc_id = v.record_doc_suggestion(
            target_bid,
            SuggestionKind::Replace,
            orig_text.clone(),
            "已采纳的修订建议正文",
            "张敏",
        );
        let rej_id = v.record_doc_suggestion(
            target_bid,
            SuggestionKind::Replace,
            "已采纳的修订建议正文",
            "将被拒绝的草稿",
            "陈浩",
        );
        assert!(v.accept_doc_suggestion(acc_id, vcx));
        assert_eq!(v.doc_blocks[0].text, "已采纳的修订建议正文");
        assert!(v.reject_doc_suggestion(rej_id, vcx));
        assert_eq!(v.doc_blocks[0].text, "已采纳的修订建议正文");
        assert_eq!(
            v.doc_extras
                .suggestions
                .iter()
                .find(|s| s.id == rej_id)
                .unwrap()
                .status,
            SuggestionStatus::Rejected
        );

        // 3. Version History + Diff + Restore
        let snap_v = v.capture_doc_version_snapshot("里程碑快照 A");
        let saved_first_text = v.doc_blocks[0].text.clone();
        v.doc_blocks[0].text = "临时修改后的文本 beta".into();
        let diff = compute_block_diff(
            "# 标题\n\n第一段旧内容\n\n待删除段",
            "# 标题\n\n第一段新内容\n\n新增段落",
        );
        assert!(diff.iter().any(|d| d.kind == DiffLineKind::Unchanged));
        assert!(diff
            .iter()
            .any(|d| matches!(d.kind, DiffLineKind::Modified | DiffLineKind::Added)));

        assert!(v.restore_doc_version(snap_v, vcx));
        assert_eq!(v.doc_blocks[0].text, saved_first_text);

        // 4. In-Document Find & Replace
        v.doc_blocks[0].text = "OpenLark 文档引擎支持 OpenLark 实时协同".into();
        v.doc_extras.find_bar_open = true;
        v.doc_extras.find_query = "OpenLark".into();
        v.doc_extras.replace_text = "LarkRust".into();
        let matches = v.compute_doc_find_matches();
        assert!(matches.len() >= 2);
        v.find_next_doc_match();
        v.find_prev_doc_match();
        assert!(v.replace_current_doc_match(vcx));
        assert!(v.doc_blocks[0].text.contains("LarkRust"));
        let replaced_rest = v.replace_all_doc_matches(vcx);
        assert!(replaced_rest >= 1);
        assert!(!v.doc_blocks[0].text.contains("OpenLark"));

        // 5. Reactions, Backlinks & Watermark
        v.toggle_doc_reaction("🔥");
        assert!(v
            .doc_extras
            .doc_reactions
            .get(&v.active_doc_id)
            .unwrap()
            .iter()
            .any(|p| p.emoji == "🔥" && p.count == 1));
        v.toggle_block_reaction(v.doc_blocks[0].id, "👍");
        let backlinks = v.compute_doc_backlinks();
        assert!(!backlinks.is_empty());
        v.doc_extras.watermark_enabled = true;
        v.doc_extras.active_panel = DocSidePanel::History;

        vcx.notify();
    });

    let snap = cx.render_frame().expect("render doc with extras panels");
    assert!(snap.bounds("doc-find-replace-bar").is_some());
    assert!(snap.bounds("doc-reactions-bar").is_some());
    assert!(snap.bounds("doc-watermark-overlay").is_some());
    assert!(snap.bounds("doc-extra-side-panel").is_some());
    assert!(snap.bounds("doc-version-diff-box").is_some());
}

#[test]
fn doc_ooxml_export_import_and_persistent_offline_draft_store() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Real DOCX / Markdown / PDF-HTML export & DOCX import via openlark-ooxml
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let md_art = v.export_active_doc_markdown(vcx);
        assert!(!md_art.bytes.is_empty());

        let pdf_art = v.export_active_doc_pdf_html(vcx);
        let html_str = String::from_utf8(pdf_art.bytes.clone()).unwrap();
        assert!(html_str.contains("<!doctype html>") && html_str.contains("@page"));

        let docx_art = v.export_active_doc_docx(vcx).expect("build docx");
        assert!(docx_art.bytes.starts_with(b"PK"));

        let imported_blocks = v
            .import_docx_bytes_into_active_doc(&docx_art.bytes, vcx)
            .expect("import docx");
        assert!(imported_blocks >= 1);
        vcx.notify();
    });

    // 2. Persistent OfflineDraftStore on disk (native)
    #[cfg(not(target_arch = "wasm32"))]
    {
        let tmp_dir = std::env::temp_dir().join(format!(
            "openlark-doc-draft-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let mut store = OfflineDraftStore::with_dir(&tmp_dir);
        store
            .save_draft(OfflineDraftEntry {
                doc_id: 999,
                title: "离线草稿文档".into(),
                markdown: "# 断网编辑\n\n内容已落盘保存".into(),
                saved_at: "2026-12-03".into(),
                dirty: true,
            })
            .expect("persist draft");
        assert_eq!(store.len(), 1);

        // Re-open store from disk in a brand-new instance to prove real persistence
        let reloaded = OfflineDraftStore::with_dir(&tmp_dir);
        let loaded = reloaded.load_draft(999).expect("reloaded draft from disk");
        assert_eq!(loaded.title, "离线草稿文档");
        assert!(loaded.markdown.contains("内容已落盘保存"));

        // Wire into OpenLarkAppView restore & discard
        view.update(&mut cx.app, |v, vcx| {
            v.doc_extras.draft_store = reloaded;
            assert!(v.restore_offline_draft(999, vcx));
            assert!(v.doc_blocks.iter().any(|b| b.text.contains("断网编辑")));
            assert!(v.discard_offline_draft(999, vcx));
            assert!(v.doc_extras.draft_store.is_empty());
            vcx.notify();
        });
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

#[test]
fn sheet_autocomplete_charts_pivot_sparkline_merge_condfmt_filter_grouping_ooxml_ai() {
    // 1. 165+ formula catalog & autocomplete matching
    assert!(
        FORMULA_CATALOG.len() >= 165,
        "formula catalog must cover 160+ functions, found {}",
        FORMULA_CATALOG.len()
    );
    let sum_hits = match_formula_autocomplete("=SUM", 10);
    assert!(sum_hits.iter().any(|s| s.name == "SUM"));
    assert!(sum_hits.iter().any(|s| s.name == "SUMIF"));
    assert!(sum_hits.iter().any(|s| s.name == "SUMIFS"));
    assert_eq!(apply_formula_autocomplete("=1+SU", "SUMIF"), "=1+SUMIF(");
    assert!(match_formula_autocomplete("=XLO", 5)
        .iter()
        .any(|s| s.name == "XLOOKUP"));
    assert!(match_formula_autocomplete("=SPA", 5)
        .iter()
        .any(|s| s.name == "SPARKLINE"));

    let mut cx = TestAppContext::new(1280.0, 900.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Sheet);

        // 2. Charts (Bar / Line / Pie) + Pivot Table (SUM / AVG / COUNT)
        let chart_id = v.add_sheet_chart(ChartKind::Pie, "营收占比");
        assert!(v.sheet_extras.charts.iter().any(|c| c.id == chart_id));
        v.sheet_extras.active_panel = SheetSidePanel::Pivot;
        let ws_clone = v.snapshot.sheets[0].sheets[0].clone();
        let pivot_sum = compute_pivot_table(
            &ws_clone,
            &PivotConfig {
                row_col: 0,
                value_col: 3,
                agg: PivotAgg::Sum,
            },
        );
        assert!(!pivot_sum.rows.is_empty());
        assert!(pivot_sum.grand_total > 0.0);
        let pivot_cnt = compute_pivot_table(
            &ws_clone,
            &PivotConfig {
                row_col: 0,
                value_col: 3,
                agg: PivotAgg::Count,
            },
        );
        assert_eq!(pivot_cnt.grand_total as usize, pivot_sum.rows.len());

        // 3. Inline cell Sparkline (both configured and `=SPARKLINE(...)`)
        v.set_cell_sparkline(1, 5, "B2:D2", SparklineKind::Bar);
        let sp = resolve_cell_sparkline(
            &v.snapshot.sheets[0].sheets[0],
            &v.sheet_extras,
            0,
            1,
            5,
        );
        assert!(sp.is_some());
        assert!(!sp.unwrap().1.is_empty());

        // 4. Merged cells toggle & Conditional Formatting evaluation
        assert!(v.toggle_merge_cells(0, 5, 0, 6));
        assert_eq!(v.sheet_extras.merged_regions.len(), 1);
        v.sheet_extras.cond_rules.push(SheetCondFormatVisual {
            id: 99,
            tab_idx: 0,
            r1: 1,
            c1: 3,
            r2: 6,
            c2: 3,
            kind: CondFormatVisualKind::HighlightGreaterThan {
                threshold: 100.0,
                bg: Color::rgba_u8(0, 180, 42, 0.2),
                fg: Color::rgb_u8(0, 120, 30),
            },
        });
        let cond = evaluate_cell_cond_visual(
            &v.snapshot.sheets[0].sheets[0],
            &v.sheet_extras,
            0,
            1,
            3,
        );
        assert!(cond.is_some());
        assert!(cond.unwrap().data_bar_ratio.is_some());

        // 5. Column Filter & Row/Col Collapse Grouping
        let uniques = unique_column_values(&v.snapshot.sheets[0].sheets[0], 0);
        assert!(!uniques.is_empty());
        let first_val = uniques[0].clone();
        v.toggle_column_filter_value(0, &first_val);
        let vis_after_filter =
            compute_visible_rows(&v.snapshot.sheets[0].sheets[0], 10, &v.sheet_extras);
        assert!(vis_after_filter.len() < 10);
        v.clear_column_filter(0);
        v.add_or_toggle_row_group(1, 3);
        v.add_or_toggle_row_group(1, 3); // collapse
        let vis_after_collapse =
            compute_visible_rows(&v.snapshot.sheets[0].sheets[0], 10, &v.sheet_extras);
        assert!(!vis_after_collapse.contains(&2));
        assert!(!vis_after_collapse.contains(&3));
        v.add_or_toggle_row_group(1, 3); // expand again
        v.add_or_toggle_col_group(1, 2);

        // 6. Cell History & Snapshot Restore
        let snap_id = v.capture_sheet_snapshot("基准快照").unwrap();
        v.selected_cell = (1, 1);
        v.record_sheet_cell_history(0, 1, 1, "100".into(), "777".into());
        v.apply_sheet_formula("777", vcx);
        assert_eq!(
            v.snapshot.sheets[0].sheets[0].get_cell(1, 1).unwrap().raw,
            "777"
        );
        assert!(v.restore_sheet_snapshot(snap_id, vcx));
        assert_ne!(
            v.snapshot.sheets[0].sheets[0].get_cell(1, 1).unwrap().raw,
            "777"
        );

        // 7. Remote Collaborator Selection Boxes
        v.remote_peers.push(RemotePeer {
            client_id: 88,
            user_id: Some(9),
            name: "周晴".into(),
            initials: "周".into(),
            color_hex: "#00B42A".into(),
            cursor: Some(serde_json::json!({ "a1": "C3" })),
            selection: None,
            state: serde_json::Value::Null,
        });
        let r_sels = v.active_sheet_remote_selections();
        assert_eq!(r_sels.len(), 1);
        assert_eq!((r_sels[0].row, r_sels[0].col), (2, 2));

        // 8. AI Formula Assistant Modal
        let (gen_f, _gen_exp) =
            generate_formula_from_nl("sum column B where A > 10", &v.snapshot.sheets[0].sheets[0]);
        assert!(gen_f.starts_with("=SUMIF("));
        v.sheet_extras.ai_formula_open = true;
        v.run_ai_formula_prompt("计算 D 列平均值");
        assert!(v.sheet_extras.ai_formula_result.starts_with("=AVERAGE("));
        v.selected_cell = (7, 3);
        v.insert_ai_formula_into_active_cell(vcx);
        assert!(v.snapshot.sheets[0].sheets[0]
            .get_cell(7, 3)
            .unwrap()
            .raw
            .starts_with("=AVERAGE("));

        // 9. XLSX & CSV Export / Import via openlark-ooxml
        let xlsx_art = v.export_active_sheet_xlsx(vcx).expect("export xlsx");
        assert!(xlsx_art.bytes.starts_with(b"PK"));
        let csv_art = v.export_active_sheet_csv(vcx).expect("export csv");
        assert!(!csv_art.bytes.is_empty());

        let imported_csv = v.import_csv_into_active_sheet("名称,单价,数量,小计\nA,10,5,=B2*C2", vcx);
        assert_eq!(imported_csv, 8);
        assert_eq!(
            v.snapshot.sheets[0].sheets[0]
                .get_cell_by_a1("D2")
                .unwrap()
                .computed,
            "50"
        );

        let imported_xlsx = v
            .import_xlsx_bytes_into_active_sheet(&xlsx_art.bytes, vcx)
            .expect("import xlsx");
        assert!(imported_xlsx > 0);

        // Open overlays for render verification
        v.sheet_extras.filter_popup_col = Some(0);
        v.sheet_extras.ai_formula_open = true;
        v.sheet_extras.charts_visible = true;
        let fh = v.formula_input.clone();
        vcx.update_entity(&fh, |inp, icx| {
            inp.set_value("=SUM".to_string());
            icx.notify();
        });
        vcx.notify();
    });

    let snap = cx.render_frame().expect("render sheet with all extras");
    assert!(snap.bounds("sheet-extras-toolbar").is_some());
    assert!(snap.bounds("sheet-formula-autocomplete").is_some());
    assert!(snap.bounds("sheet-ai-formula-modal").is_some());
    assert!(snap.bounds("sheet-col-filter-popup").is_some());
    assert!(snap.bounds("sheet-floating-chart-card").is_some());
    assert!(snap.bounds("sheet-extra-side-panel").is_some());
}

#[test]
fn headless_scene_only_renders_doc_and_sheet_full_parity_views() {
    let mut host = WgpuWindowHost::new_scene_only(2560, 1600, 2.0);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // Render Cloud Docs with rich blocks + watermark + find bar + history diff drawer
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Doc);
        let last = v.doc_blocks.last().map(|b| b.id);
        v.insert_block_after(last, BlockKind::Paragraph, None, vcx);
        let bid = v.active_block_id.unwrap();
        v.apply_rich_slash_command(bid, BlockKind::CollabTable, None, vcx);
        v.insert_block_after(Some(bid), BlockKind::Paragraph, None, vcx);
        let bid2 = v.active_block_id.unwrap();
        v.apply_rich_slash_command(bid2, BlockKind::Poll, None, vcx);
        v.doc_extras.watermark_enabled = true;
        v.doc_extras.find_bar_open = true;
        v.doc_extras.find_query = "OpenLark".into();
        v.doc_extras.active_panel = DocSidePanel::History;
        vcx.notify();
    });
    let (doc_scene, doc_rep) = host.render_scene().expect("scene-only render doc");
    assert!(
        !doc_scene.is_empty(),
        "Cloud Docs scene-only render must produce draw primitives"
    );
    assert_eq!(doc_rep.frame_index, 1);
    assert_eq!(doc_rep.physical_size.width, 2560);

    // Render Spreadsheet with autocomplete + floating chart + pivot drawer + AI modal
    host.update_entity(&view, |v, vcx| {
        v.switch_module(NavModule::Sheet);
        v.sheet_extras.charts_visible = true;
        v.sheet_extras.active_panel = SheetSidePanel::Pivot;
        v.sheet_extras.ai_formula_open = true;
        v.set_cell_sparkline(1, 4, "B2:D2", SparklineKind::Bar);
        v.toggle_merge_cells(0, 4, 0, 5);
        let fh = v.formula_input.clone();
        vcx.update_entity(&fh, |inp, icx| {
            inp.set_value("=AVERAGE".to_string());
            icx.notify();
        });
        vcx.notify();
    });
    let (sheet_scene, sheet_rep) = host.render_scene().expect("scene-only render sheet");
    assert!(
        !sheet_scene.is_empty(),
        "Spreadsheet scene-only render must produce draw primitives"
    );
    assert_eq!(sheet_rep.frame_index, 2);
    assert_eq!(sheet_rep.physical_size.height, 1600);
}
