use super::*;
use crate::icons;
use media::{connections, question, Chapter};

fn attempt(v: &mut View, c: &mut Context<View>, choice: usize) {
    let Some(l) = current(v) else {
        older(v);
        return;
    };
    let idx = v.workbench.media.chapter;
    let Some(q) = question(&l.chapters, idx, l.zh) else {
        return;
    };
    let mut review: Review = match hub::try_load(&v.snapshot, v.active_workspace_id, "media") {
        Ok(r) => r,
        Err(err) => {
            v.workbench.status = err;
            return;
        }
    };
    review.answer(&l.chapters[idx].source, choice == q.correct);
    if let Err(err) = hub::save(&mut v.snapshot, v.active_workspace_id, "media", &review) {
        v.workbench.status = err;
        return;
    }
    v.workbench.media.answer = Some(choice);
    c.notify();
}

fn source_label(item: &Chapter) -> String {
    let e = &item.source;
    format!(
        "{}   ·   {}   ·   {}",
        compact(&e.title, 42),
        compact(&hub::studio::location(e), 44),
        compact(&e.revision, 10)
    )
}

impl Ui<'_> {
    fn review(&self) -> Div {
        let approved = self.v.workbench.media.approved;
        let mut row = self.row().child(self.btn(
            "approve",
            if approved {
                self.tr("撤回确认", "Revoke approval")
            } else {
                self.tr("我已核对讲稿", "Approve script")
            },
            !approved,
            |v, _| {
                if current(v).is_none() {
                    older(v);
                    return;
                }
                let st = &mut v.workbench.media;
                st.approved = !st.approved;
                st.playing = false;
            },
        ));
        if approved {
            row = row.child(icons::check(17., self.t.status_done_fg)).child(
                text(self.tr("已确认", "Reviewed"))
                    .size(12.)
                    .color(self.t.status_done_fg),
            );
        }
        row
    }

    fn source_actions(&self, item: &Chapter, idx: usize) -> Div {
        let k = self.t.kit;
        let field = self.field(
            "lesson-question",
            self.tr("针对当前章节提问", "Ask about this chapter"),
        );
        let ask = self.link("ask", self.tr("追问", "Ask"), true, follow);
        let query = if self.w >= 380. {
            h_flex()
                .w_full()
                .items_center()
                .gap(8.)
                .child(div().min_w(0.).flex_1().child(field))
                .child(ask)
        } else {
            self.col().child(field).child(self.row().child(ask))
        };
        self.col()
            .gap(8.)
            .child(
                self.row()
                    .gap(5.)
                    .child(icons::quote(15., k.text_secondary))
                    .child(controls::caption(
                        self.tr("引用依据", "Citation"),
                        13.,
                        550,
                        k.text_secondary,
                    ))
                    .child(div().flex_1())
                    .child(self.link(
                        "jump",
                        self.tr("查看原文", "Open source"),
                        true,
                        move |v, c| jump(v, c, idx),
                    )),
            )
            .child(self.small(&source_label(item)))
            .child(query)
    }

    fn chapter_nav(&self, l: &Lesson) -> Div {
        let current = self.v.workbench.media.chapter;
        let mut nav = self
            .row()
            .gap(4.)
            .child(icons::clock(15., self.t.kit.text_secondary));
        let cues = l.cues();
        for i in 0..l.chapters.len() {
            let pos = cues
                .iter()
                .find(|c| c.chapter == i)
                .map_or(0, |c| c.start_ms);
            nav = nav.child(self.option(
                &format!("chapter-{i}"),
                &format!("{:02}   {}", i + 1, stamp(pos)),
                current == i,
                move |v, _| select(v, i),
            ));
        }
        nav
    }

    pub(super) fn script(&self, l: &Lesson) -> Div {
        let st = &self.v.workbench.media;
        let idx = st.chapter;
        let t = self.t;
        let item = &l.chapters[idx];
        let (columns, left, right) = self.columns();
        let mut settings = self.row().gap(5.);
        for (id, mode, label) in [
            (
                "dialogue",
                Format::Dialogue,
                self.tr("双人对谈", "Dialogue"),
            ),
            ("brief", Format::Brief, self.tr("短讲", "Brief")),
            (
                "critical",
                Format::Critical,
                self.tr("批判性讨论", "Critique"),
            ),
        ] {
            settings = settings
                .child(self.option(id, label, l.format == mode, move |v, _| set_format(v, mode)));
        }
        let cues = l.cues();
        let total = stamp(cues.last().map_or(0, |c| c.end_ms));
        let active = &cues[st.cue];
        let mut track = h_flex().w_full().gap(3.).min_w(0.);
        let segments = cues.len().min(36);
        for i in 0..segments {
            track = track.child(div().flex_1().min_w(0.).h(4.).rounded(2.).bg(
                if i <= st.cue * segments / cues.len() {
                    t.kit.accent
                } else {
                    t.callout_border
                },
            ));
        }
        let mut stage = left.card().w(left.w).gap(14.).child(settings).child(
            left.col()
                .rounded(10.)
                .p(16.)
                .gap(12.)
                .bg(t.callout_bg)
                .child(
                    left.row()
                        .child(icons::play(17., t.kit.accent))
                        .child(controls::caption(
                            &format!("{:02} / {:02}", idx + 1, l.chapters.len()),
                            13.,
                            600,
                            t.kit.accent,
                        ))
                        .child(div().flex_1())
                        .child(controls::caption(
                            &format!(
                                "{}  /  {}{}",
                                stamp(active.start_ms),
                                if l.timed() { "" } else { "≈ " },
                                total
                            ),
                            12.,
                            550,
                            t.kit.text_secondary,
                        )),
                )
                .child(left.subview(left.w - 24.).title(&item.heading))
                .child(
                    left.subview(left.w - 24.)
                        .label(&active.text, 17., t.kit.text_primary, 500),
                )
                .child(track),
        );
        let mut actions = self.review();
        if st.approved {
            let playing = st.playing;
            let system = if playing {
                self.tr("本句后暂停", "Pause after line")
            } else {
                self.tr("本机语音播放", "Play local voice")
            };
            actions = actions.child(self.btn("play", system, true, move |v, _| {
                if playing {
                    v.workbench.media.playing = false
                } else {
                    play(v)
                }
            }));
        }
        stage = stage
            .child(actions)
            .child(left.line())
            .child(left.source_actions(item, idx));
        let mut list = right
            .card()
            .w(right.w)
            .gap(10.)
            .child(right.section(
                icons::bullet_list(17., t.kit.accent),
                self.tr("同步字幕", "Synchronized captions"),
            ))
            .child(right.small(self.tr(
                "点时间跳到原句。导出音频前显示估算时长。",
                "Select a time to seek. Timing is estimated until audio export.",
            )));
        for (i, cue) in cues.iter().enumerate().filter(|(_, c)| c.chapter == idx) {
            let selected = i == st.cue;
            let color = if selected {
                t.kit.accent
            } else {
                t.kit.text_secondary
            };
            let pos = stamp(cue.start_ms);
            let who = if cue.voice == 0 { "A" } else { "B" };
            list = list.child(
                right
                    .col()
                    .gap(4.)
                    .p(10.)
                    .rounded(8.)
                    .bg(if selected {
                        t.active_bg
                    } else {
                        t.surface_subtle
                    })
                    .child(
                        self.row()
                            .child(icons::play(13., color))
                            .child(self.link(&format!("cue-{i}"), &pos, selected, move |v, _| {
                                if current(v).is_none() {
                                    older(v);
                                    return;
                                }
                                v.workbench.media.playing = false;
                                v.workbench.media.cue = i;
                                if v.workbench.media.approved {
                                    play(v)
                                }
                            }))
                            .child(controls::caption(who, 13., 700, color)),
                    )
                    .child(right.subview(right.w - 20.).label(
                        &cue.text,
                        14.,
                        t.kit.text_primary,
                        450,
                    )),
            );
        }
        self.col()
            .gap(14.)
            .child(self.chapter_nav(l))
            .child(columns.child(stage).child(list))
    }

    pub(super) fn story(&self, l: &Lesson) -> Div {
        let index = self.v.workbench.media.chapter;
        let item = &l.chapters[index];
        let t = self.t;
        let (columns, left, right) = self.columns();
        let page = left
            .card()
            .w(left.w)
            .p(22.)
            .gap(16.)
            .child(
                left.row()
                    .child(icons::image_cover(18., t.memory_accent))
                    .child(controls::caption(
                        &format!("{:02} / {:02}", index + 1, l.chapters.len()),
                        13.,
                        650,
                        t.memory_accent,
                    ))
                    .child(div().flex_1())
                    .child(self.link(
                        "inspect",
                        self.tr("核对来源", "Check source"),
                        true,
                        move |v, c| jump(v, c, index),
                    )),
            )
            .child(left.line())
            .child(left.label(&item.heading, 21., t.kit.text_primary, 700))
            .child(left.label(&item.script, 15., t.kit.text_primary, 450))
            .child(left.line())
            .child(left.small(&source_label(item)));
        let edit_card = right
            .card()
            .w(right.w)
            .child(right.section(
                icons::edit(16., t.kit.accent),
                self.tr("编辑当前页", "Edit page"),
            ))
            .child(right.field("lesson-title", self.tr("章节标题", "Chapter title")))
            .child(controls::field(
                "lesson-text",
                self.tr("本页讲稿", "Narration"),
                t,
                self.e.clone(),
                self.win,
                self.v,
                Some(((right.w - 42.).max(120.), 5)),
            ))
            .child(right.small(self.tr(
                "保留原始引用。修改后需再次确认讲稿。",
                "Sources are preserved. Review again after editing.",
            )))
            .child(right.row().child(self.btn(
                "edit",
                self.tr("应用到本页", "Apply to page"),
                true,
                |v, _| edit(v),
            )));
        self.col()
            .gap(14.)
            .child(self.chapter_nav(l))
            .child(columns.child(page).child(edit_card))
    }

    pub(super) fn map(&self, l: &Lesson) -> Div {
        let t = self.t;
        let expanded = &self.v.workbench.media.expanded;
        let mut root=self.col().gap(12.)
            .child(self.row().child(icons::network(18.,t.kit.accent))
                .child(controls::caption(self.tr("学习路径","Learning path"),15.,650,t.kit.text_primary))
                .child(controls::caption(&format!("·  {}",l.chapters.len()),13.,500,t.kit.text_secondary)))
            .child(self.small(self.tr("展开章节查看依据。相同关键词只表示关联，依赖关系和反例需要核实。","Expand chapters for evidence. Shared terms are clues. Verify dependencies and counterexamples.")));
        for (i, chapter) in l.chapters.iter().enumerate() {
            let open = expanded.contains(&i);
            let mut node = self
                .card()
                .py(12.)
                .when(open, |d| d.border_color(t.callout_border))
                .child(
                    self.row()
                        .child(self.option(
                            &format!("expand-{i}"),
                            &format!("{}   {:02}", if open { "−" } else { "+" }, i + 1),
                            open,
                            move |v, _| {
                                let set = &mut v.workbench.media.expanded;
                                if !set.remove(&i) {
                                    set.insert(i);
                                }
                            },
                        ))
                        .child(self.link(
                            &format!("node-{i}"),
                            &compact(
                                &chapter.heading,
                                ((self.w - 135.) / 15.).clamp(6., 40.) as usize,
                            ),
                            false,
                            move |v, c| jump(v, c, i),
                        )),
                );
            if open {
                let mut branch = self
                    .col()
                    .flex_1()
                    .min_w(0.)
                    .pl(14.)
                    .child(self.small(&hub::studio::location(&chapter.source)))
                    .child(self.label(
                        &compact(&chapter.source.snippet, 126),
                        14.,
                        t.kit.text_primary,
                        450,
                    ));
                for related in connections(&l.chapters, i) {
                    let next = related.target;
                    let prefix = if related.contrast {
                        self.tr("可能的反例", "Possible counterexample")
                    } else {
                        self.tr("关联", "Related")
                    };
                    branch = branch.child(
                        self.row()
                            .child(self.link(
                                &format!("peer-{i}-{next}"),
                                &format!("↳  {prefix}  {:02}", next + 1),
                                false,
                                move |v, _| {
                                    select(v, next);
                                    v.workbench.media.expanded.insert(next);
                                },
                            ))
                            .child(
                                text(compact(&related.shared, 22))
                                    .size(12.)
                                    .color(t.kit.text_secondary),
                            ),
                    );
                }
                node = node
                    .child(
                        h_flex()
                            .w_full()
                            .min_w(0.)
                            .child(div().w(2.).bg(t.memory_border))
                            .child(branch),
                    )
                    .child(
                        self.row()
                            .child(self.btn(
                                &format!("study-{i}"),
                                self.tr("开始练习", "Start practice"),
                                true,
                                move |v, _| {
                                    select(v, i);
                                    switch(v, Tab::Study)
                                },
                            ))
                            .child(self.link(
                                &format!("listen-{i}"),
                                self.tr("查看讲稿", "Script"),
                                false,
                                move |v, _| {
                                    select(v, i);
                                    switch(v, Tab::Script)
                                },
                            )),
                    );
            }
            root = root.child(node);
        }
        root
    }

    pub(super) fn study(&self, l: &Lesson) -> Div {
        let st = &self.v.workbench.media;
        let t = self.t;
        let review: Review = hub::load(&self.v.snapshot, self.v.active_workspace_id, "media");
        let review_indices = l
            .chapters
            .iter()
            .enumerate()
            .filter(|(_, ch)| review.needs_review(&ch.source))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let review_only = st.review_only;
        let mut top = self
            .row()
            .child(self.option(
                "all",
                self.tr("全部闪卡", "All cards"),
                !review_only,
                |v, _| v.workbench.media.review_only = false,
            ))
            .child(self.option(
                "misses",
                &format!(
                    "{}  {}",
                    self.tr("错题与修订", "Review"),
                    review_indices.len()
                ),
                review_only,
                move |v, _| {
                    v.workbench.media.review_only = true;
                },
            ));
        let mut nav = h_flex().items_center().gap(4.).min_w(0.).flex_wrap();
        for (i, chapter) in l.chapters.iter().enumerate() {
            if review_only && !review_indices.contains(&i) {
                continue;
            }
            let e = &chapter.source;
            let icon = if review.changed(e) {
                " ↻"
            } else if review.misses.contains(&media::fingerprint(e)) {
                " !"
            } else if review.mastered.contains(&media::fingerprint(e)) {
                " ✓"
            } else {
                ""
            };
            nav = nav.child(self.option(
                &format!("card-{i}"),
                &format!("{:02}{icon}", i + 1),
                st.chapter == i,
                move |v, _| select(v, i),
            ));
        }
        if review_only && review_indices.is_empty() {
            return self.col().child(top).child(
                self.card()
                    .child(self.title(self.tr("没有待复习的题目", "No cards due for review"))),
            );
        }
        top = top.child(div().flex_1()).child(nav);
        if review_only && !review_indices.contains(&st.chapter) {
            return self
                .col()
                .child(top)
                .child(self.small(self.tr("选择一个待复习章节", "Select a chapter to review")));
        }
        let item = &l.chapters[st.chapter];
        let Some(question) = question(&l.chapters, st.chapter, l.zh) else {
            return top;
        };
        let mut card = self
            .card()
            .gap(16.)
            .child(self.section(
                icons::wiki(17., t.kit.accent),
                &format!(
                    "{}   {:02} / {:02}",
                    self.tr("填空练习", "Practice"),
                    st.chapter + 1,
                    l.chapters.len()
                ),
            ))
            .child(self.small(&item.heading))
            .child(self.line());
        if review.changed(&item.source) {
            card = card.child(self.label(
                self.tr("来源已修订，请重新核对", "Source revised. Check again."),
                13.,
                t.peer_3,
                550,
            ));
        }
        card = card.child(self.label(&question.prompt, 18., t.kit.text_primary, 600));
        let mut options = self.col().gap(8.);
        for (i, option) in question.answers.iter().enumerate() {
            let label = format!(
                "{}    {}",
                (b'A' + i as u8) as char,
                compact(option, ((self.w - 108.) / 14.).clamp(7., 34.) as usize)
            );
            let chosen = st.answer == Some(i);
            let background = if chosen && i == question.correct {
                t.status_done_bg
            } else if chosen {
                t.status_rev_bg
            } else {
                t.surface_subtle
            };
            options = options.child(
                self.link(&format!("option-{i}"), &label, chosen, move |v, c| {
                    attempt(v, c, i)
                })
                .w_full()
                .h(40.)
                .px(14.)
                .justify_start()
                .rounded(9.)
                .bg(background)
                .when(chosen && i == question.correct, |d| {
                    d.gap(10.).child(icons::check(16., t.status_done_fg))
                }),
            );
        }
        card = card
            .child(options)
            .child(
                self.row()
                    .child(icons::eye(16., t.kit.accent))
                    .child(self.link(
                        "reveal",
                        self.tr("翻看原文", "Reveal source"),
                        false,
                        |v, _| v.workbench.media.revealed = true,
                    )),
            );
        if st.revealed || st.answer.is_some() {
            let correct = st.answer == Some(question.correct);
            let heading = if correct {
                self.tr("回答正确", "Correct")
            } else if st.answer.is_some() {
                self.tr("再核对一下原文", "Check the passage again")
            } else {
                self.tr("原文依据", "Source evidence")
            };
            card = card
                .child(self.label(
                    heading,
                    14.,
                    if correct {
                        t.status_done_fg
                    } else {
                        t.kit.accent
                    },
                    650,
                ))
                .child(self.label(&item.source.snippet, 14., t.kit.text_primary, 450))
                .child(self.source_actions(item, st.chapter));
        }
        self.col().child(top).child(card)
    }

    pub(super) fn export_panel(&self, l: &Lesson) -> Div {
        let st = &self.v.workbench.media;
        let mut root=self.card().child(self.section(icons::arrow_down(16.,self.t.kit.accent),self.tr("导出与创作","Export and create")))
            .child(self.small(self.tr("音频和 SRT 不含原始引用，保留出处请一并导出 Markdown 或 PPTX。请核对接收范围，导出后无法撤回。","Audio and SRT omit source references. Export Markdown or PPTX alongside them to retain citations. Check the audience before exporting. Files cannot be recalled.")));
        if !st.approved {
            return root.child(self.row().child(self.btn(
                "review-back",
                self.tr("先核对讲稿", "Review script first"),
                true,
                |v, _| switch(v, Tab::Script),
            )));
        }
        root = root
            .child(self.review())
            .child(self.line())
            .child(self.section(
                icons::outline(15., self.t.kit.accent),
                self.tr("文稿与字幕", "Documents and captions"),
            ));
        root = root.child(
            self.row()
                .child(self.link("markdown", "Markdown", true, |v, _| export(v, "markdown")))
                .child(self.link(
                    "srt",
                    if l.timed() { "SRT" } else { "SRT ≈" },
                    true,
                    |v, _| export(v, "srt"),
                ))
                .child(self.link("pptx", "PPTX", true, |v, _| export(v, "pptx")))
                .child(self.btn(
                    "slides",
                    self.tr("保存为演示稿", "Save as slides"),
                    true,
                    save_deck,
                )),
        );
        let mut video = self.row();
        let can_voice = !cfg!(target_arch = "wasm32") || can_send(self.v, l);
        if can_voice {
            video = video
                .child(
                    self.link("wav", self.tr("语音 WAV", "WAV speech"), true, |v, _| {
                        export(v, "wav")
                    }),
                )
                .child(self.link(
                    "video",
                    self.tr("有声视频", "Narrated video"),
                    true,
                    |v, _| export(v, "video"),
                ));
        }
        video = video.child(self.link(
            "silent",
            self.tr("字幕视频", "Captioned video"),
            true,
            |v, _| export(v, "silent"),
        ));
        let help = if cfg!(target_arch = "wasm32") {
            self.tr("本机语音仅供播放。可在浏览器生成无声 WebM 字幕视频。外部评审资料可在确认语音服务后导出有声版本。","Local voices are playback-only. Export silent captioned WebM locally. External-review notebooks can use an approved speech service.")
        } else {
            self.tr("音频使用本机语音。MP4 需要安装带字幕支持的 FFmpeg。导出音频后再保存 SRT 可使用实际时长。","Audio uses local voices. MP4 needs FFmpeg with subtitle support. Export SRT after audio for measured timing.")
        };
        root.child(self.line())
            .child(self.section(
                icons::play(15., self.t.kit.accent),
                self.tr("音频与视频", "Audio and video"),
            ))
            .child(video)
            .child(self.small(help))
    }
}
