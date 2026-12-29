use super::*;

impl Frame<'_> {
    pub(super) fn repair(&self, status: &nb::Status, src: &nb::Source) -> Div {
        let mut actions = row();
        let doc = src.doc_id;
        if !status.error.is_empty() {
            let label = if doc == 0 {
                self.l("重新导入", "Reimport")
            } else {
                self.l("重新选择来源", "Choose replacement")
            };
            actions = actions.child(self.button(
                &format!("nb-retry-{}", src.id),
                label,
                false,
                move |v, _| {
                    let n = &mut v.workbench.notebooks;
                    n.offset = 0;
                    n.issues_only = false;
                    if doc == 0 {
                        n.import = true;
                        request(v, "files", Value::Null, "", "");
                    } else {
                        n.picker = true;
                        v.workbench.set("nb-filter", "");
                    }
                    v.workbench.scroll = 0.;
                },
            ));
        }
        if status.duplicate && src.included {
            let key = src.id.clone();
            actions = actions.child(self.button(
                &format!("nb-skip-{key}"),
                self.l("停用重复项", "Skip duplicate"),
                false,
                move |v, _| {
                    if let Err(err) = edit_book(v, |_, book| {
                        book.source(&key)?.included = false;
                        Ok(())
                    }) {
                        v.workbench.status = err
                    }
                },
            ));
        }
        if status.unchecked || status.changed {
            let key = src.id.clone();
            let revision = status.revision.clone();
            let unpin = status.changed;
            actions = actions.child(self.button(
                &format!("nb-accept-{key}"),
                if unpin {
                    self.l("改用新版", "Use latest")
                } else {
                    self.l("确认版本", "Confirm revision")
                },
                false,
                move |v, _| {
                    if let Err(err) = edit_book(v, |v, book| {
                        let current = nb::inspect(&v.snapshot, v.active_workspace_id, book)
                            .into_iter()
                            .find(|r| r.source == key)
                            .ok_or("Source unavailable")?;
                        if current.revision != revision
                            || current.excluded
                            || !current.error.is_empty()
                        {
                            return Err("Source changed. Review again.".into());
                        }
                        book.source(&key)?.pinned = None;
                        let latest = nb::inspect(&v.snapshot, v.active_workspace_id, book)
                            .into_iter()
                            .find(|row| row.source == key && !row.excluded && row.error.is_empty())
                            .ok_or("Latest version unavailable")?;
                        let src = book.source(&key)?;
                        src.synced = hub::now();
                        src.checked_revision = latest.revision;
                        Ok(())
                    }) {
                        v.workbench.status = err
                    }
                },
            ));
            if doc > 0 {
                actions = actions.child(self.button(
                    &format!("nb-view-new-{doc}"),
                    self.l("查看新版", "View latest"),
                    false,
                    move |v, c| {
                        if openlark_core::automation::Scope::root(v.active_workspace_id)
                            .contains(&v.snapshot, doc)
                        {
                            v.close_project(c);
                            v.open_doc(doc, c)
                        }
                    },
                ));
            }
        }
        actions
    }
}
