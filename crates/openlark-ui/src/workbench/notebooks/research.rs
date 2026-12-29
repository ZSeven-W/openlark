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

fn loc(e: &Evidence) -> String {
    let raw = e.locator.split('@').next().unwrap_or_default();
    let mut pieces = raw.split(':');
    let kind = pieces.next().unwrap_or_default();
    let nums = pieces
        .filter_map(|p| p.parse::<usize>().ok())
        .collect::<Vec<_>>();
    match (kind, nums.as_slice()) {
        ("line" | "text", [n]) => format!("L{}", n.saturating_add(1)),
        ("page", [p, n]) => format!("PDF p.{p} · L{}", n.saturating_add(1)),
        ("slide", [n]) => format!("Slide {}", n.saturating_add(1)),
        ("time", [n, _, _]) => format!(
            "{:02}:{:02}:{:02}.{:03}",
            n / 3_600_000,
            n / 60_000 % 60,
            n / 1000 % 60,
            n % 1000
        ),
        ("cell", [i, r, c]) => format!(
            "{} · R{}C{}",
            i.saturating_add(1),
            r.saturating_add(1),
            c.saturating_add(1)
        ),
        _ => short(raw, 25),
    }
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
    v.workbench.notebooks.answer = Some(answer);
    v.workbench.notebooks.answer_book = id;
    v.workbench.notebooks.updating = existing;
    v.workbench.scroll = 0.;
}

fn save(v: &mut View, cx: &mut Ctx, existing: Option<u64>) {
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
        let mut header = row()
            .child(self.badge(&format!("[{}] {}", i + 1, loc(e))))
            .child(self.label(&short(&e.title, 27)))
            .child(self.badge(tag));
        if !owner.is_empty() {
            header = header.child(self.badge(&short(owner, 16)))
        }
        self.panel()
            .id(format!("nb-hit-{i}"))
            .child(header)
            .child(self.wrap(&e.snippet, self.w - 60., 14., self.t.kit.text_primary, 450))
            .child(self.note(&format!(
                "{} · {} · {}",
                short(date, 19),
                short(&e.revision, 13),
                e.reason
            )))
            .child(
                row()
                    .child(self.button(
                        &format!("nb-jump-{i}"),
                        self.l("查看原文", "Open source"),
                        false,
                        move |v, c| jump(v, &source, c),
                    ))
                    .child(self.button(
                        &format!("nb-follow-{i}"),
                        self.l("围绕此处追问", "Follow up"),
                        false,
                        move |v, c| follow_up(v, &focus, "", c),
                    )),
            )
    }
    fn conflict(&self, answer: &Answer, c: &nb::Conflict) -> Div {
        let width = if self.w >= 700. {
            self.w / 2. - 64.
        } else {
            self.w - 76.
        };
        let mut sides = if self.w >= 700. {
            h_flex().gap(9.).w_full()
        } else {
            col()
        };
        for ix in [c.left, c.right] {
            let h = &answer.hits[ix];
            let (author, date) = &answer.owners[ix];
            let source = h.clone();
            sides = sides.child(
                col()
                    .when(self.w >= 700., |d| d.flex_1())
                    .rounded(9.)
                    .bg(self.t.surface_subtle)
                    .p(12.)
                    .child(self.wrap(
                        &format!("[{}] {} · {}", ix + 1, h.title, loc(h)),
                        width,
                        13.,
                        self.t.kit.accent,
                        600,
                    ))
                    .child(self.wrap(&h.snippet, width, 13., self.t.kit.text_primary, 500))
                    .child(self.wrap(
                        &format!(
                            "{author} · {} · {}",
                            short(date, 19),
                            if h.stale {
                                self.l("历史版本", "Archived")
                            } else {
                                self.l("当前版本", "Current")
                            }
                        ),
                        width,
                        12.,
                        self.t.kit.text_secondary,
                        420,
                    ))
                    .child(row().child(self.button(
                        &format!("nb-conflict-{}-{}-{ix}", c.left, c.right),
                        self.l("核对原文", "Inspect source"),
                        false,
                        move |v, c| jump(v, &source, c),
                    ))),
            );
        }
        self.panel()
            .child(self.label(&format!(
                "{} · {}",
                self.l("来源差异待核对", "Check possible disagreement"),
                c.key
            )))
            .child(sides)
            .child(self.note(self.l(
                "未自动采纳任一结论，请核对原文。",
                "Check both sources before using either value.",
            )))
    }

    pub(super) fn ask(&self, book: Option<&Book>) -> Div {
        let mut body = col().gap(14.);
        let mut pane = self.panel().id("nb-question-panel");
        let total = book.map_or_else(
            || {
                self.v
                    .snapshot
                    .docs
                    .iter()
                    .filter(|d| {
                        d.workspace_id == self.workspace() && !d.trashed && d.kind != "folder"
                    })
                    .count()
            },
            |b| b.sources.iter().filter(|s| s.included).count(),
        );
        pane = pane
            .child(
                row()
                    .child(self.label(self.l("用选定资料回答", "Ask selected sources")))
                    .child(self.badge(self.l("本机检索", "On-device search"))),
            )
            .child(self.note(&format!(
                    "{} · {total} · {}",
                    book.map(|b| b.name.as_str())
                        .unwrap_or(self.l("当前工作区", "Workspace")),
                    self.l(
                        "只在本机检索，由工作区保存引用回执。",
                        "Search runs locally. Citation receipts are stored in this workspace."
                    )
                )));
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
        pane = pane
            .child(self.input(
                "hub-query",
                self.l("输入问题、术语或函数名", "Question, term or function name"),
            ))
            .child(
                row()
                    .child(self.button(
                        "nb-ask",
                        self.l("查找依据", "Find evidence"),
                        true,
                        |v, _| search(v, None),
                    ))
                    .child(self.button(
                        "nb-adjust",
                        self.l("选择来源", "Choose sources"),
                        false,
                        |v, _| {
                            change_tab(v, Tab::Sources);
                            if v.workbench.notebook.is_empty() {
                                v.workbench.notebooks.new_book = true
                            }
                        },
                    )),
            );
        body = body.child(pane);
        let Some(answer) = self
            .state()
            .answer
            .as_ref()
            .filter(|_| self.state().answer_book == self.key())
        else {
            if total == 0 {
                body = body.child(self.note(self.l(
                    "先加入文档、网页快照或字幕，再开始提问。",
                    "Add documents, web snapshots or captions to begin.",
                )))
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
            .map(|h| short(&h.title, 22))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        body = body
            .child(self.label(&answer.question))
            .child(self.note(&format!(
                "{} {} · {} {}  {}",
                self.l("检索来源", "Searched"),
                answer.searched.len(),
                self.l("引用来源", "Cited"),
                used.len(),
                short(&used.join(" / "), 240)
            )));
        for conflict in answer.conflicts.iter().take(4) {
            body = body.child(self.conflict(answer, conflict))
        }
        if !answer.unknown.is_empty() || answer.hits.is_empty() {
            body = body.child(self.gaps(answer));
        }
        if answer.hits.is_empty() {
            return body;
        }
        let mut actions = row().child(self.button(
            "nb-save",
            self.l("另存为笔记", "Save as note"),
            true,
            |v, c| save(v, c, None),
        ));
        if let Some(doc) = self.state().updating {
            actions = actions.child(self.button(
                "nb-apply",
                self.l("确认更新引用", "Apply refresh"),
                false,
                move |v, c| save(v, c, Some(doc)),
            ))
        }
        if !self.v.workbench.evidence.is_empty() {
            actions = actions
                .child(self.button(
                    "nb-open-studio",
                    self.l("研究工作室", "Research studio"),
                    false,
                    |v, c| v.go_project("studio", c),
                ))
                .child(self.button(
                    "nb-quality",
                    self.l("评价引用", "Review evidence"),
                    false,
                    |v, c| v.go_project("quality", c),
                ));
        }
        body = body.child(actions);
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
            let mut panel = self.panel().child(self.label(&meta.title));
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
                    .child(self.button(
                        &format!("nb-note-{id}"),
                        self.l("编辑", "Edit"),
                        false,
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
            return out.child(self.note(self.l(
                "提问后保存为研究笔记，可在这里核对引用变化。",
                "Save an answer as a note to review source changes here.",
            )));
        }
        out
    }

    pub(super) fn reader(&self, ev: &Evidence) -> Div {
        let mut out = col().child(row().child(self.button(
            "nb-back",
            self.l("返回问答", "Back to answers"),
            false,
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
