use super::*;

impl OpenLarkAppView {
    /// Ensures embed state exists for `block_id`.
    pub fn openpencil_embed_state(&self, block_id: u64) -> OpenPencilEmbedBlockState {
        self.openpencil
            .embed_blocks
            .get(&block_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Inserts a new `BlockKind::OpenPencil` block into the active Cloud Doc.
    pub fn insert_openpencil_block(
        &mut self,
        template: Option<OpTemplateKind>,
        open_picker: bool,
        cx: &mut Context<Self>,
    ) -> u64 {
        let after_id = self
            .active_block_id
            .or_else(|| self.doc_blocks.last().map(|b| b.id));
        self.insert_block_after(after_id, BlockKind::OpenPencil, None, cx);
        let bid = self
            .active_block_id
            .or_else(|| self.doc_blocks.last().map(|b| b.id))
            .unwrap_or(1);
        let doc = match template {
            Some(k) => create_starter_op_doc(k),
            None => create_blank_op_doc("Untitled Design"),
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == bid) {
            b.text = serialize_block_op_doc(&doc);
            b.code_lang = "openpencil".to_string();
            b.caret = b.text.len();
        }
        let st = self.openpencil.embed_blocks.entry(bid).or_default();
        st.manual_view = None;
        st.page_idx = 0;
        st.selected_node_id = None;
        st.template_picker_open = open_picker;
        self.sync_doc_blocks_to_snapshot(cx);
        let locale = self.admin_extras.locale;
        self.push_toast(
            &t(locale, "op.toast_inserted").replace("{name}", template_label(template, locale)),
            ToastKind::Success,
            cx,
        );
        bid
    }

    fn mutate_openpencil_block<F>(
        &mut self,
        block_id: u64,
        record_undo: bool,
        cx: &mut Context<Self>,
        f: F,
    ) -> bool
    where
        F: FnOnce(&mut OpDocument, usize) -> bool,
    {
        let Some(pos) = self.doc_blocks.iter().position(|b| b.id == block_id) else {
            return false;
        };
        let old_raw = self.doc_blocks[pos].text.clone();
        let mut op_doc = parse_block_op_doc(&old_raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(op_doc.pages.len().saturating_sub(1));

        if !f(&mut op_doc, page_idx) {
            return false;
        }

        if record_undo {
            self.push_doc_undo();
            let st = self.openpencil.embed_blocks.entry(block_id).or_default();
            st.local_undo.push(old_raw);
            if st.local_undo.len() > 40 {
                st.local_undo.remove(0);
            }
            st.local_redo.clear();
        }

        let new_raw = serialize_block_op_doc(&op_doc);
        if let Some(b) = self.doc_blocks.get_mut(pos) {
            b.text = new_raw;
            b.caret = b.text.len();
        }
        if record_undo {
            self.sync_doc_blocks_to_snapshot(cx);
        } else {
            // Continuous gestures (drag / resize) only update the live block; the
            // snapshot, collab broadcast and markdown editor are refreshed once the
            // gesture commits (see `Surface::commit`) instead of on every pointer move.
            self.openpencil.embed_sync_pending = true;
        }
        true
    }

    pub fn openpencil_block_apply_template(
        &mut self,
        block_id: u64,
        template: Option<OpTemplateKind>,
        cx: &mut Context<Self>,
    ) {
        let new_doc = match template {
            Some(k) => create_starter_op_doc(k),
            None => create_blank_op_doc("Untitled Design"),
        };
        let changed = self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = new_doc;
            true
        });
        if changed {
            let st = self.openpencil.embed_blocks.entry(block_id).or_default();
            st.manual_view = None;
            st.page_idx = 0;
            st.selected_node_id = None;
            st.template_picker_open = false;
            let locale = self.admin_extras.locale;
            self.push_toast(
                &t(locale, "op.toast_template").replace("{name}", template_label(template, locale)),
                ToastKind::Success,
                cx,
            );
        }
    }

    pub fn openpencil_block_select_node(
        &mut self,
        block_id: u64,
        node_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let selected_text = node_id.as_deref().and_then(|nid| {
            let b = self.doc_blocks.iter().find(|b| b.id == block_id)?;
            let doc = parse_block_op_doc(&b.text);
            let p = self
                .openpencil
                .embed_blocks
                .get(&block_id)
                .map(|s| s.page_idx)
                .unwrap_or(0)
                .min(doc.pages.len().saturating_sub(1));
            let node = doc.find_node(p, nid)?;
            Some(
                node.content
                    .clone()
                    .or_else(|| node.name.clone())
                    .unwrap_or_default(),
            )
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.selected_node_id = node_id;
        if let Some(txt) = selected_text {
            let inp_handle = self.openpencil.embed_text_input.clone();
            cx.update_entity(&inp_handle, |inp, icx| {
                inp.set_value(txt);
                icx.notify();
            });
        }
    }

    pub fn openpencil_block_hit_test_click(
        &mut self,
        block_id: u64,
        doc_x: f32,
        doc_y: f32,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())?;
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        let hit = doc.hit_test(page_idx, doc_x, doc_y);
        self.openpencil_block_select_node(block_id, hit.clone(), cx);
        hit
    }

    pub fn openpencil_block_move_node(
        &mut self,
        block_id: u64,
        node_id: &str,
        dx: f32,
        dy: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        self.mutate_openpencil_block(block_id, record_undo, cx, |doc, p| {
            doc.move_node(p, &nid, dx, dy)
        })
    }

    pub fn openpencil_block_resize_node(
        &mut self,
        block_id: u64,
        node_id: &str,
        w: f32,
        h: f32,
        record_undo: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        self.mutate_openpencil_block(block_id, record_undo, cx, |doc, p| {
            doc.resize_node(p, &nid, w.max(12.0), h.max(12.0))
        })
    }

    pub fn openpencil_block_update_text(
        &mut self,
        block_id: u64,
        node_id: &str,
        content: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        let text_val = content.to_string();
        self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            if doc.update_node_text(p, &nid, &text_val) {
                true
            } else if let Some(n) = doc.find_node_mut(p, &nid) {
                n.name = Some(text_val);
                true
            } else {
                false
            }
        })
    }

    pub fn openpencil_block_update_fill(
        &mut self,
        block_id: u64,
        node_id: &str,
        hex: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let nid = node_id.to_string();
        let color = hex.to_string();
        self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            doc.update_node_fill(p, &nid, &color)
        })
    }

    pub fn openpencil_block_delete_selected(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(nid) = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .and_then(|s| s.selected_node_id.clone())
        else {
            return false;
        };
        let deleted =
            self.mutate_openpencil_block(block_id, true, cx, |doc, p| doc.delete_node(p, &nid));
        if deleted {
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.selected_node_id = None;
            }
        }
        deleted
    }

    pub fn openpencil_block_duplicate_selected(
        &mut self,
        block_id: u64,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let nid = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .and_then(|s| s.selected_node_id.clone())?;
        let mut new_id = None;
        let ok = self.mutate_openpencil_block(block_id, true, cx, |doc, p| {
            if let Some(dup) = doc.duplicate_node(p, &nid) {
                new_id = Some(dup);
                true
            } else {
                false
            }
        });
        if ok {
            if let Some(ref dup_id) = new_id {
                self.openpencil_block_select_node(block_id, Some(dup_id.clone()), cx);
            }
        }
        new_id
    }

    pub fn openpencil_block_undo(&mut self, block_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(prev) = self
            .openpencil
            .embed_blocks
            .get_mut(&block_id)
            .and_then(|s| s.local_undo.pop())
        else {
            return false;
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let cur = std::mem::replace(&mut b.text, prev);
            b.caret = b.text.len();
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.local_redo.push(cur);
            }
            self.sync_doc_blocks_to_snapshot(cx);
            return true;
        }
        false
    }

    pub fn openpencil_block_redo(&mut self, block_id: u64, cx: &mut Context<Self>) -> bool {
        let Some(next) = self
            .openpencil
            .embed_blocks
            .get_mut(&block_id)
            .and_then(|s| s.local_redo.pop())
        else {
            return false;
        };
        if let Some(b) = self.doc_blocks.iter_mut().find(|b| b.id == block_id) {
            let cur = std::mem::replace(&mut b.text, next);
            b.caret = b.text.len();
            if let Some(st) = self.openpencil.embed_blocks.get_mut(&block_id) {
                st.local_undo.push(cur);
            }
            self.sync_doc_blocks_to_snapshot(cx);
            return true;
        }
        false
    }

    pub fn openpencil_block_import_json(
        &mut self,
        block_id: u64,
        raw_input: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let locale = self.admin_extras.locale;
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return Err(t(locale, "op.err_import_empty").to_owned());
        }
        #[cfg(not(target_arch = "wasm32"))]
        let json_src = if !trimmed.starts_with('{') && std::path::Path::new(trimmed).is_file() {
            std::fs::read_to_string(trimmed)
                .map_err(|e| format!("{} `{trimmed}`: {e}", t(locale, "op.err_import_read")))?
        } else {
            trimmed.to_string()
        };
        #[cfg(target_arch = "wasm32")]
        let json_src = trimmed.to_string();

        let imported = OpDocument::from_op_json(&json_src)?;
        let nodes = imported.total_node_count();
        self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = imported;
            true
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.manual_view = None;
        st.page_idx = 0;
        st.selected_node_id = None;
        st.import_panel_open = false;
        self.push_toast(
            &t(locale, "op.toast_imported").replace("{n}", &nodes.to_string()),
            ToastKind::Success,
            cx,
        );
        Ok(())
    }

    pub fn openpencil_block_export_svg(&mut self, block_id: u64, cx: &mut Context<Self>) -> String {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
            .unwrap_or_default();
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        let svg = render_op_to_svg(&doc, page_idx);
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.last_svg_export = Some(svg.clone());
        let msg =
            t(self.admin_extras.locale, "op.toast_svg").replace("{n}", &svg.len().to_string());
        self.push_toast(&msg, ToastKind::Success, cx);
        svg
    }

    pub fn openpencil_block_generate_with_harness(
        &mut self,
        block_id: u64,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
            .unwrap_or_default();
        let cur = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(cur.pages.len().saturating_sub(1));
        if self.doc_locked || prompt.trim().is_empty() {
            return;
        }
        if self.start_design_request(Some(block_id), prompt, &cur, page_idx, cx) {
            return;
        }
        let (generated, status) = generate_op_doc_with_builtin_harness(
            prompt,
            &cur,
            page_idx,
            &self.openpencil.harness,
            self.admin_extras.locale,
        );
        self.apply_embed_design(block_id, generated, status, cx);
    }

    pub(crate) fn apply_embed_design(
        &mut self,
        block_id: u64,
        generated: OpDocument,
        status: String,
        cx: &mut Context<Self>,
    ) {
        self.openpencil.harness.last_status = status.clone();
        self.mutate_openpencil_block(block_id, true, cx, |doc, _| {
            *doc = generated;
            true
        });
        let st = self.openpencil.embed_blocks.entry(block_id).or_default();
        st.selected_node_id = None;
        st.manual_view = None;
        self.push_toast(&status, ToastKind::Success, cx);
    }

    /// Opens an embedded Cloud Doc OpenPencil block directly inside OpenPencil Studio (Pro Mode),
    /// linking it so Studio edits automatically sync back to the block.
    pub fn open_doc_block_in_openpencil_studio(&mut self, block_id: u64, cx: &mut Context<Self>) {
        let Some(raw) = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.clone())
        else {
            return;
        };
        let doc = parse_block_op_doc(&raw);
        let page_idx = self
            .openpencil
            .embed_blocks
            .get(&block_id)
            .map(|s| s.page_idx)
            .unwrap_or(0)
            .min(doc.pages.len().saturating_sub(1));
        self.openpencil.doc = doc;
        self.openpencil.linked_scroll_y = self.main_scroll_y;
        self.openpencil.auto_fit = true;
        self.openpencil.layer_scroll_y = 0.0;
        self.openpencil.inspector_open = false;
        self.openpencil.collapsed_layers.clear();
        self.openpencil.variables_open = false;
        self.openpencil.compact_left_drawer_open = false;
        self.openpencil.compact_right_drawer_open = false;
        self.openpencil.template_menu_open = false;
        self.openpencil.import_modal_open = false;
        self.openpencil.drag = None;
        self.openpencil.active_tool = Default::default();
        self.openpencil.right_tab = Default::default();
        self.openpencil.active_page_idx = page_idx;
        self.openpencil.selected_node_id = None;
        self.openpencil.undo_stack.clear();
        self.openpencil.redo_stack.clear();
        self.openpencil.linked_doc_block = Some((self.active_doc_id, block_id));
        self.openpencil.linked_block_ordinal = self
            .doc_blocks
            .iter()
            .filter(|b| b.kind == BlockKind::OpenPencil)
            .position(|b| b.id == block_id)
            .unwrap_or(0);
        self.switch_module(NavModule::Design);
        cx.notify();
    }

    pub fn openpencil_block_code(&self, block_id: u64) -> String {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.as_str())
            .unwrap_or("");
        let doc = parse_block_op_doc(raw);
        let st = self.openpencil_embed_state(block_id);
        let p = st.page_idx.min(doc.pages.len().saturating_sub(1));
        export_op_code(&doc, p, st.code_target)
    }

    pub fn openpencil_block_lint(&self, block_id: u64) -> Vec<OpLintIssue> {
        let raw = self
            .doc_blocks
            .iter()
            .find(|b| b.id == block_id)
            .map(|b| b.text.as_str())
            .unwrap_or("");
        let doc = parse_block_op_doc(raw);
        let st = self.openpencil_embed_state(block_id);
        let p = st.page_idx.min(doc.pages.len().saturating_sub(1));
        lint_op_document(&doc, p)
    }
}
