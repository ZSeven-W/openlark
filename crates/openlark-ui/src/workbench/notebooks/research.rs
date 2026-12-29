use super::*;

fn playback(edition: &nb::Edition, ix: usize) -> Option<(u64, u64)> {
    if edition.kind != "transcript" || edition.file.is_empty() {
        return None;
    }
    let cue = edition
        .rows
        .get(ix)?
        .locator
        .split('@')
        .next()?
        .strip_prefix("time:")?;
    let mut fields = cue.split(':');
    let start = fields.next()?.parse::<u64>().ok()?;
    let end = fields.next()?.parse::<u64>().ok()?;
    fields.next()?.parse::<usize>().ok()?;
    (fields.next().is_none() && start < end && end <= 3_600_000_000)
        .then(|| (start, end.min(start + 60_000)))
}

pub(super) fn loc(e: &Evidence) -> String {
    super::super::hub_ui::location(&e.locator)
}

pub(super) fn search(v: &mut View, existing: Option<u64>) {
    let w = v.active_workspace_id;
    let id = v.workbench.notebook.clone();
    let question = v.workbench.value("hub-query").trim().to_string();
    if question.is_empty() {
        v.workbench.status = tr(v, "请输入问题。", "Enter a question.").into();
        return;
    }
    if v.workbench
        .notebooks
        .focus
        .as_ref()
        .is_some_and(|h| !nb::verify(&v.snapshot, w, &id, h))
    {
        invalid(v);
        return;
    }
    let then = crate::evidence::timestamp();
    let mut answer = nb::ask(&v.snapshot, w, &id, &question, 8);
    if let Some(origin) = v.workbench.notebooks.focus.as_ref() {
        if !answer.hits.iter().any(|e| e.id == origin.id) {
            // Keep an explicitly selected paragraph visible as context, but
            // never treat it as a verified answer to an unrelated question.
            let mut source = origin.clone();
            source.reason = "context".into();
            answer.hits.push(source);
            answer.owners.push(Default::default());
        }
    }
    hub::quality::record(
        &mut v.snapshot,
        w,
        &id,
        &answer.question,
        &answer.hits,
        crate::evidence::timestamp().saturating_sub(then),
    );
    v.workbench.status.clear();
    v.workbench.evidence = answer
        .hits
        .iter()
        .filter(|h| !h.stale && h.reason != "context")
        .cloned()
        .collect();
    v.workbench.notebooks.show_citations = false;
    v.workbench.notebooks.selecting = false;
    v.workbench.notebooks.answer = Some(answer);
    v.workbench.notebooks.answer_book = id;
    v.workbench.notebooks.updating = existing;
    v.workbench.scroll = 0.;
}

pub(super) fn save(v: &mut View, cx: &mut Ctx, existing: Option<u64>) {
    let Some(answer) = v.workbench.notebooks.answer.as_ref() else {
        return;
    };
    match nb::save_note(
        &mut v.snapshot,
        v.active_workspace_id,
        &v.workbench.notebook,
        answer,
        existing,
    ) {
        Ok(id) => {
            v.project_changed(cx);
            v.workbench.notebooks.updating = Some(id);
            v.workbench.status = tr(v, "已保存为可编辑笔记。", "Saved as an editable note.").into();
        }
        Err(err) => v.workbench.status = err,
    }
}

impl Frame<'_> {
    fn valid(&self, e: &Evidence) -> bool {
        nb::verify(&self.v.snapshot, self.workspace(), self.key(), e)
    }
    fn hit(&self, answer: &Answer, i: usize) -> Div {
        let e = &answer.hits[i];
        let (owner, date) = &answer.owners[i];
        let tag = if e.stale {
            self.l("固定旧版", "Older pin")
        } else if e.reason == "context" {
            self.l("追问上下文", "Context")
        } else {
            self.l("原文引用", "Source")
        };
        let source = e.clone();
        let focus = e.clone();
        let t = self.t;
        let header = row()
            .child(self.badge(&format!("[{}] {}", i + 1, loc(e))))
            .child(self.label(&short(&e.title, 27)))
            .child(div().flex_1())
            .child(text(tag).size(12.).weight(540).color(if e.stale {
                t.status_rev_fg
            } else {
                t.kit.text_secondary
            }));
        self.panel()
            .id(format!("nb-hit-{i}"))
            .child(header)
            .child(self.wrap(&e.snippet, self.w - 60., 14., self.t.kit.text_primary, 450))
            .child(surface::rule(t))
            .child(
                row()
                    .gap(9.)
                    .when(!owner.is_empty(), |d| {
                        d.child(surface::glyph(surface::PERSON, t.kit.text_secondary))
                            .child(
                                text(short(owner, 16))
                                    .size(12.5)
                                    .color(t.kit.text_secondary),
                            )
                    })
                    .when(!date.is_empty(), |d| {
                        d.child(surface::glyph(surface::DATE, t.kit.text_secondary))
                            .child(
                                text(short(date.split('T').next().unwrap_or(date), 12))
                                    .size(12.5)
                                    .color(t.kit.text_secondary),
                            )
                    })
                    .child(div().flex_1())
                    .child(self.link(
                        &format!("nb-jump-{i}"),
                        self.l("查看原文", "Open source"),
                        true,
                        move |v, c| jump(v, &source, c),
                    ))
                    .child(self.link(
                        &format!("nb-follow-{i}"),
                        self.l("围绕此处追问", "Follow up"),
                        false,
                        move |v, c| follow_up(v, &focus, "", c),
                    )),
            )
    }
    pub(super) fn ask(&self, book: Option<&Book>, lib: &Library) -> Div {
        let mut body = col().gap(if self.w > 660. { 24. } else { 14. });
        let available = self.selections(book, lib);
        let total = available.iter().filter(|row| row.selected).count();
        let mut pane = self.search_box(total);
        if let Some(focus) = &self.state().focus {
            if self.valid(focus) {
                pane = pane.child(self.note(&format!(
                    "{} · {} · {}",
                    focus.title,
                    loc(focus),
                    short(&focus.snippet, 95)
                )));
            }
            pane = pane.child(row().child(self.button(
                "nb-unfocus",
                self.l("取消追问", "Clear context"),
                false,
                |v, _| v.workbench.notebooks.focus = None,
            )));
        }
        if self.state().selecting {
            pane = pane.child(self.selection_panel(book, &available));
        }
        body = body.child(pane);
        let Some(answer) = self
            .state()
            .answer
            .as_ref()
            .filter(|_| self.state().answer_book == self.key())
        else {
            if total == 0 && !self.state().selecting {
                body = body.child(self.empty_library());
            }
            return body;
        };
        if !answer.hits.iter().all(|e| self.valid(e)) {
            return body.child(self.note(self.l(
                "来源已更改、失效或被撤回。请重新检索。",
                "A source changed, expired or was withdrawn. Search again.",
            )));
        }
        // Only show titles of passages that passed the current authorization
        // check. A search can predate a change in access to a non-hit source.
        let used = answer
            .hits
            .iter()
            .filter(|h| h.reason != "context")
            .map(|h| (&h.title, h.doc_id))
            .collect::<std::collections::BTreeSet<_>>();
        if answer.conflicts.is_empty() {
            if !answer.hits.is_empty() {
                body = body.child(self.results_header(answer, used.len()));
            }
        } else {
            for conflict in answer.conflicts.iter().take(4) {
                body = body.child(self.comparison(answer, conflict));
            }
        }
        if !answer.unknown.is_empty() || answer.hits.is_empty() {
            body = body.child(self.gaps(answer));
        }
        if answer.hits.is_empty() {
            return body;
        }
        body = body.child(self.result_actions());
        if !answer.conflicts.is_empty() && !self.state().show_citations {
            return body;
        }
        if !answer.conflicts.is_empty() {
            body = body.child(self.results_header(answer, used.len()));
        }
        for i in 0..answer.hits.len() {
            body = body.child(self.hit(answer, i))
        }
        body
    }

    pub(super) fn saved(&self, lib: &Library) -> Div {
        let (mut out, mut count) = self.tracking(lib);
        for note in lib.saved.iter().rev().filter(|n| n.notebook == self.key()) {
            let id = note.doc_id;
            let Some(meta) = self
                .v
                .snapshot
                .docs
                .iter()
                .find(|d| d.id == id && !d.trashed && d.workspace_id == self.workspace())
            else {
                continue;
            };
            count += 1;
            let question = note.question.clone();
            let mut panel = self
                .panel()
                .child(
                    row()
                        .child(surface::glyph(surface::NOTE, self.t.kit.accent))
                        .child(self.label(&meta.title))
                        .child(div().flex_1())
                        .child(
                            text(short(&meta.updated_at, 10))
                                .size(12.5)
                                .color(self.t.kit.text_secondary),
                        ),
                )
                .child(surface::rule(self.t));
            let mut changed = 0;
            for (ix, old) in note.refs.iter().enumerate() {
                if self.valid(old) {
                    continue;
                }
                changed += 1;
                let latest = nb::latest(&self.v.snapshot, self.workspace(), self.key(), &old.id);
                if let Some(new) = latest {
                    panel = panel
                        .child(self.note(&format!("[{}] {} · {}", ix + 1, new.title, loc(&new))))
                        .child(self.note(&format!("− {}", short(&old.snippet, 200))))
                        .child(self.note(&format!("＋ {}", short(&new.snippet, 200))));
                } else {
                    panel = panel.child(self.note(&format!(
                        "[{}] {}",
                        ix + 1,
                        self.l(
                            "来源不可用，请复核引用。",
                            "Source unavailable. Review this reference."
                        )
                    )));
                }
            }
            panel = panel.child(
                row()
                    .child(self.badge(&format!(
                        "{} {} / {}",
                        self.l("待复核", "Review"),
                        changed,
                        note.refs.len()
                    )))
                    .child(div().flex_1())
                    .child(self.link(
                        &format!("nb-note-{id}"),
                        self.l("编辑", "Edit"),
                        true,
                        move |v, c| {
                            v.close_project(c);
                            v.open_doc(id, c)
                        },
                    ))
                    .child(self.button(
                        &format!("nb-review-{id}"),
                        self.l("预览更新", "Preview refresh"),
                        false,
                        move |v, _| {
                            change_tab(v, Tab::Ask);
                            v.workbench.notebooks.focus = None;
                            v.workbench.set("hub-query", question.clone());
                            search(v, Some(id));
                        },
                    )),
            );
            out = out.child(panel)
        }
        if count == 0 {
            return out.child(
                self.panel()
                    .items_center()
                    .py(28.)
                    .child(
                        h_flex()
                            .w(42.)
                            .h(42.)
                            .items_center()
                            .justify_center()
                            .rounded(12.)
                            .bg(self.t.active_bg)
                            .child(surface::glyph(surface::NOTE, self.t.kit.accent)),
                    )
                    .child(self.label(self.l("还没有研究笔记", "No saved notes")))
                    .child(
                        text(self.l(
                            "保存问答后可在这里核对引用。",
                            "Save answers here to review citations.",
                        ))
                        .size(13.)
                        .color(self.t.kit.text_secondary),
                    )
                    .child(self.link(
                        "nb-saved-ask",
                        self.l("开始提问  →", "Ask a question  →"),
                        true,
                        |v, _| change_tab(v, Tab::Ask),
                    )),
            );
        }
        out
    }

    pub(super) fn reader(&self, ev: &Evidence) -> Div {
        let mut out = col().child(row().child(self.link(
            "nb-back",
            self.l("←  返回问答", "←  Back to answers"),
            true,
            |v, _| {
                v.workbench.notebooks.inspect = None;
                v.workbench.scroll = 0.
            },
        )));
        let Some((edition, target)) =
            nb::paragraph(&self.v.snapshot, self.workspace(), self.key(), ev)
        else {
            return out.child(self.note(self.l("引用已失效。", "Reference unavailable.")));
        };
        let ix = self.state().reading.min(edition.rows.len() - 1);
        let mut nav = row().child(self.label(&ev.title));
        if !edition.file.is_empty() {
            nav = nav.child(self.download(&edition))
        }
        if let Some((start, end)) = playback(&edition, ix) {
            let citation = ev.clone();
            nav = nav.child(self.button(
                "nb-read-play",
                self.l("播放这一段", "Play excerpt"),
                true,
                move |v, _| {
                    let w = v.active_workspace_id;
                    let Some((fresh, _)) =
                        nb::paragraph(&v.snapshot, w, &v.workbench.notebook, &citation)
                    else {
                        return invalid(v);
                    };
                    if playback(&fresh, ix) != Some((start, end)) {
                        return invalid(v);
                    }
                    let Some(data) = nb::source_data(&v.snapshot, w, &fresh) else {
                        return invalid(v);
                    };
                    let ext = fresh
                        .path
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let close = tr(v, "关闭", "Close");
                    let payload =
                        json!({"start":start,"end":end,"data":data,"ext":ext,"close":close});
                    request(v, "play", payload, "", "");
                },
            ));
        }
        if ix > 0 {
            nav = nav.child(self.button("nb-read-prev", "←", false, move |v, _| {
                v.workbench.notebooks.reading = ix - 1
            }))
        }
        nav = nav.child(self.button(
            "nb-read-reset",
            self.l("引用处", "Citation"),
            false,
            move |v, _| v.workbench.notebooks.reading = target,
        ));
        if ix + 1 < edition.rows.len() {
            nav = nav.child(self.button("nb-read-next", "→", false, move |v, _| {
                v.workbench.notebooks.reading = ix + 1
            }))
        }
        if edition.kind == "pdf" {
            let page = |r: &nb::Row| {
                r.locator
                    .strip_prefix("page:")
                    .and_then(|t| t.split(':').next())
                    .and_then(|n| n.parse::<usize>().ok())
            };
            if let Some(here) = page(&edition.rows[ix]) {
                let mut jump = row();
                if let Some(prev) = edition.rows[..ix]
                    .iter()
                    .rev()
                    .filter_map(page)
                    .find(|n| *n < here)
                {
                    if let Some(at) = edition.rows.iter().position(|r| page(r) == Some(prev)) {
                        jump = jump.child(self.button(
                            "nb-read-prev-page",
                            self.l("上一页", "Previous page"),
                            false,
                            move |v, _| v.workbench.notebooks.reading = at,
                        ));
                    }
                }
                if let Some(at) = edition
                    .rows
                    .iter()
                    .position(|r| page(r).is_some_and(|n| n > here))
                {
                    jump = jump.child(self.button(
                        "nb-read-next-page",
                        self.l("下一页", "Next page"),
                        false,
                        move |v, _| v.workbench.notebooks.reading = at,
                    ));
                }
                out = out.child(jump)
            }
        }
        out = out.child(nav).child(self.note(&format!(
            "{} · {} · {}",
            edition.owner,
            edition.date,
            short(&edition.revision, 14)
        )));
        for (n, r) in edition
            .rows
            .iter()
            .enumerate()
            .skip(ix.saturating_sub(1))
            .take(4)
        {
            let mut e = ev.clone();
            e.locator.clone_from(&r.locator);
            let mut p = self.panel();
            if n == target {
                p = p.child(self.label(self.l("原始引用", "Original citation")));
            }
            if n == ix {
                p = p.bg(self.t.active_bg)
            }
            out = out.child(p.child(row().child(self.badge(&loc(&e)))).child(self.wrap(
                &r.text,
                self.w - 60.,
                14.,
                self.t.kit.text_primary,
                450,
            )));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_indexed_media_with_valid_timestamps_offers_playback() {
        let mut source = nb::Edition {
            kind: "transcript".into(),
            file: "stored".into(),
            rows: vec![nb::Row {
                locator: "time:1200:98000:2@30".into(),
                text: "excerpt".into(),
            }],
            ..Default::default()
        };
        assert_eq!(playback(&source, 0), Some((1200, 61200)));
        assert_eq!(playback(&source, 1), None);
        source.kind = "captions".into();
        assert_eq!(playback(&source, 0), None);
        source.kind = "transcript".into();
        for loc in [
            "page:1:3",
            "time:3:1:0",
            "time:0:2",
            "time:18446744073709551615:1:2",
        ] {
            source.rows[0].locator = loc.into();
            assert_eq!(playback(&source, 0), None);
        }
    }
}
