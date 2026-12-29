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
        self.col()
            .child(self.small(&item.citation()))
            .child(
                self.row()
                    .child(self.btn(
                        "jump",
                        self.tr("查看原文", "Open source"),
                        false,
                        move |v, c| jump(v, c, idx),
                    ))
                    .child(self.btn("ask", self.tr("就此追问", "Ask about this"), false, follow)),
            )
            .child(self.field(
                "lesson-question",
                self.tr("针对当前章节的追问", "Question about this chapter"),
            ))
    }

    fn chapter_nav(&self, l: &Lesson) -> Div {
        let current = self.v.workbench.media.chapter;
        let mut nav = self.row();
        let cues = l.cues();
        for i in 0..l.chapters.len() {
            let pos = cues
                .iter()
                .find(|c| c.chapter == i)
                .map_or(0, |c| c.start_ms);
            nav = nav.child(self.btn(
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
        let mut settings = self.row();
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
                .child(self.btn(id, label, l.format == mode, move |v, _| set_format(v, mode)));
        }
        let cues = l.cues();
        let total = stamp(cues.last().map_or(0, |c| c.end_ms));
        let active = &cues[st.cue];
        let mut stage = self
            .card()
            .bg(t.active_bg)
            .border_color(t.active_bg)
            .child(
                self.row().child(icons::play(17., t.kit.accent)).child(
                    text(format!(
                        "{:02}  /  {:02}    ·    {}  /  {}{}",
                        idx + 1,
                        l.chapters.len(),
                        stamp(active.start_ms),
                        if l.timed() { "" } else { "≈ " },
                        total
                    ))
                    .size(13.)
                    .weight(600)
                    .color(t.kit.accent),
                ),
            )
            .child(self.title(&item.heading))
            .child(self.label(&active.text, 17., t.kit.text_primary, 500));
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
        stage = stage.child(actions);
        let mut list = self
            .card()
            .child(self.title(self.tr("同步字幕", "Synchronized captions")))
            .child(self.small(self.tr(
                "选择时间点定位到原句。首次导出音频前，时间为估算值。",
                "Select a time to seek to a line. Timing is estimated until audio is exported.",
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
                self.col()
                    .p(10.)
                    .rounded(8.)
                    .bg(if selected {
                        t.active_bg
                    } else {
                        t.surface_subtle
                    })
                    .child(
                        self.row()
                            .child(self.btn(
                                &format!("cue-{i}"),
                                &format!("▷  {pos}"),
                                false,
                                move |v, _| {
                                    if current(v).is_none() {
                                        older(v);
                                        return;
                                    }
                                    v.workbench.media.playing = false;
                                    v.workbench.media.cue = i;
                                    if v.workbench.media.approved {
                                        play(v)
                                    }
                                },
                            ))
                            .child(text(who).size(13.).weight(700).color(color)),
                    )
                    .child(self.label(&cue.text, 14., t.kit.text_primary, 450)),
            );
        }
        self.col()
            .child(settings)
            .child(self.chapter_nav(l))
            .child(stage)
            .child(self.source_actions(item, idx))
            .child(list)
    }

    pub(super) fn story(&self, l: &Lesson) -> Div {
        let index = self.v.workbench.media.chapter;
        let item = &l.chapters[index];
        let t = self.t;
        self.col()
            .child(self.chapter_nav(l))
            .child(
                self.card()
                    .bg(t.memory_soft)
                    .border_color(t.memory_soft)
                    .child(
                        self.row()
                            .child(icons::sparkles(19., t.memory_accent))
                            .child(
                                text(format!("{:02}  /  {:02}", index + 1, l.chapters.len()))
                                    .size(12.)
                                    .weight(650)
                                    .color(t.memory_accent),
                            ),
                    )
                    .child(self.label(&item.heading, 21., t.kit.text_primary, 700))
                    .child(self.label(&item.script, 15., t.kit.text_primary, 450))
                    .child(self.small(&item.citation())),
            )
            .child(
                self.card()
                    .child(self.title(self.tr("替换当前页", "Replace this page")))
                    .child(self.field("lesson-title", self.tr("章节标题", "Chapter title")))
                    .child(controls::field(
                        "lesson-text",
                        self.tr("本页讲稿", "Narration"),
                        t,
                        self.e.clone(),
                        self.win,
                        self.v,
                        Some(((self.w - 48.).max(120.), 4)),
                    ))
                    .child(
                        self.row()
                            .child(self.btn(
                                "edit",
                                self.tr("应用到本页", "Apply to page"),
                                true,
                                |v, _| edit(v),
                            ))
                            .child(self.btn(
                                "inspect",
                                self.tr("核对来源", "Check source"),
                                false,
                                move |v, c| jump(v, c, index),
                            )),
                    )
                    .child(self.small(self.tr(
                        "替换保留来源和其他章节。讲稿修改后需重新确认。",
                        "The source and other chapters stay unchanged. Review again after editing.",
                    ))),
            )
    }

    pub(super) fn map(&self, l: &Lesson) -> Div {
        let t = self.t;
        let expanded = &self.v.workbench.media.expanded;
        let mut root=self.col().child(self.card().bg(t.active_bg)
            .child(self.row().child(icons::network(20.,t.kit.accent))
                .child(text(self.tr("学习路径","Learning path")).size(15.).weight(670).color(t.kit.accent)))
            .child(self.small(self.tr("依章节学习，展开查看相关来源。关键词相同只表示线索，依赖关系与反例需要核实。","Study in order or expand a branch to explore sources. Shared terms are clues. Verify dependencies and counterexamples."))));
        for (i, chapter) in l.chapters.iter().enumerate() {
            let open = expanded.contains(&i);
            let mut node = self.card().child(
                self.row()
                    .child(self.btn(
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
                    .child(self.btn(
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
                    .pl(12.)
                    .child(self.small(&chapter.source.locator))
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
                            .child(self.btn(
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
                                false,
                                move |v, _| {
                                    select(v, i);
                                    switch(v, Tab::Study)
                                },
                            ))
                            .child(self.btn(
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
            .child(self.btn(
                "all",
                self.tr("全部闪卡", "All cards"),
                !review_only,
                |v, _| v.workbench.media.review_only = false,
            ))
            .child(self.btn(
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
        let mut nav = self.row();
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
            nav = nav.child(self.btn(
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
        top = top.child(nav);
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
        let mut card = self.card().child(self.small(&item.heading));
        if review.changed(&item.source) {
            card = card.child(self.label(
                self.tr("来源已修订，请重新核对", "Source revised. Check again."),
                13.,
                t.peer_3,
                550,
            ));
        }
        card = card.child(self.title(&question.prompt));
        let mut options = self.row();
        for (i, option) in question.answers.iter().enumerate() {
            options = options.child(self.btn(
                &format!("option-{i}"),
                &compact(option, ((self.w - 90.) / 14.).clamp(8., 34.) as usize),
                st.answer == Some(i),
                move |v, c| attempt(v, c, i),
            ));
        }
        card = card.child(options).child(self.row().child(self.btn(
            "reveal",
            self.tr("翻看原文", "Reveal source"),
            false,
            |v, _| v.workbench.media.revealed = true,
        )));
        if st.revealed || st.answer.is_some() {
            let correct = st.answer == Some(question.correct);
            let heading = if correct {
                self.tr("回答正确", "Correct")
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
        let mut root=self.card().child(self.title(self.tr("导出与创作","Export and create")))
            .child(self.small(self.tr("音频和 SRT 不含原始引用，保留出处请一并导出 Markdown 或 PPTX。请核对接收范围，导出后无法撤回。","Audio and SRT omit source references. Export Markdown or PPTX alongside them to retain citations. Check the audience before exporting. Files cannot be recalled.")));
        if !st.approved {
            return root.child(self.row().child(self.btn(
                "review-back",
                self.tr("先核对讲稿", "Review script first"),
                true,
                |v, _| switch(v, Tab::Script),
            )));
        }
        root = root.child(self.review());
        root = root.child(
            self.row()
                .child(self.btn("markdown", "Markdown", false, |v, _| export(v, "markdown")))
                .child(self.btn(
                    "srt",
                    if l.timed() { "SRT" } else { "SRT ≈" },
                    false,
                    |v, _| export(v, "srt"),
                ))
                .child(self.btn("pptx", "PPTX", false, |v, _| export(v, "pptx")))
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
                    self.btn("wav", self.tr("语音 WAV", "WAV speech"), false, |v, _| {
                        export(v, "wav")
                    }),
                )
                .child(self.btn(
                    "video",
                    self.tr("有声视频", "Narrated video"),
                    false,
                    |v, _| export(v, "video"),
                ));
        }
        video = video.child(self.btn(
            "silent",
            self.tr("字幕视频", "Captioned video"),
            false,
            |v, _| export(v, "silent"),
        ));
        let help = if cfg!(target_arch = "wasm32") {
            self.tr("本机语音仅供播放。可在浏览器生成无声 WebM 字幕视频。外部评审资料可在确认语音服务后导出有声版本。","Local voices are playback-only. Export silent captioned WebM locally. External-review notebooks can use an approved speech service.")
        } else {
            self.tr("音频使用本机语音。MP4 需要安装带字幕支持的 FFmpeg。导出音频后再保存 SRT 可使用实际时长。","Audio uses local voices. MP4 needs FFmpeg with subtitle support. Export SRT after audio for measured timing.")
        };
        root.child(video).child(self.small(help))
    }
}
