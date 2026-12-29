use super::*;
fn selected() -> Vec<Evidence> {
    vec![
        Evidence {
            id: "x".into(),
            doc_id: 10,
            title: "计划".into(),
            revision: "v1".into(),
            locator: "page:4".into(),
            snippet: "上线预算是 1250 元。需要负责人批准。".into(),
            ..Default::default()
        },
        Evidence {
            id: "y".into(),
            doc_id: 11,
            title: "复盘".into(),
            revision: "v4".into(),
            locator: "01:12".into(),
            snippet: "上线预算不能超过 980 元。".into(),
            ..Default::default()
        },
    ]
}
fn lesson() -> Lesson {
    Lesson::build(1, "scope", &selected(), Format::Dialogue, true).unwrap()
}

#[test]
fn review_and_export_preserve_citations() {
    let mut l = lesson();
    let cues = l.cues();
    assert!(cues.iter().any(|c| c.voice == 1));
    assert!(cues.windows(2).all(|v| v[0].end_ms == v[1].start_ms));
    let timing = vec![1234; cues.len()];
    assert!(l.apply_durations(&timing));
    assert!(l.timed());
    assert!(srt(&l.cues()).contains("00:00:01,234"));
    assert!(!l.apply_durations(&[3]));
    l.edit(1, "讨论", "对比目标和已发生支出。").unwrap();
    assert!(!l.timed());
    assert_eq!(l.chapters[0].source.snippet, l.chapters[0].script);
    assert!(l.markdown().contains("01:12"));
    assert!(l.pptx().unwrap().starts_with(b"PK"));
    let mut s = crate::hosted::workspace(None, "student".into(), "today".into());
    let id = l.save_deck(&mut s).unwrap();
    assert_eq!(s.slides[0].doc_id, id);
    assert_eq!(s.slides[0].pages[1].title, "讨论");
    assert!(s.slides[0].pages[0].subtitle.contains("page:4"));
    l.set_format(Format::Brief);
    assert!(l.cues().iter().all(|c| c.voice == 0));
    l.set_format(Format::Critical);
    assert!(l.markdown().contains("反例"));
}

#[test]
fn quiz_progress_does_not_survive_changed_evidence_as_mastered() {
    let l = lesson();
    let q = question(&l.chapters, 0, true).unwrap();
    assert_eq!(q.answers[q.correct], "1250");
    assert!(!q.prompt.contains("1250"));
    let mut review = Review::default();
    let mut source = l.chapters[0].source.clone();
    review.answer(&source, false);
    assert!(review.needs_review(&source));
    review.answer(&source, true);
    assert!(!review.needs_review(&source));
    source.revision = "v2".into();
    assert!(review.changed(&source));
    assert!(review.needs_review(&source));
    let encoded = serde_json::to_string(&review).unwrap();
    assert!(!encoded.contains("上线"));
    review.answer(&source, true);
    assert_eq!(review.mastered.len(), 1);
    let links = connections(&l.chapters, 0);
    assert_eq!(links[0].target, 1);
    assert!(links[0].contrast);
}

#[test]
fn reject_empty_stale_or_oversize_narration() {
    let mut rows = selected();
    rows[0].stale = true;
    assert!(Lesson::build(1, "", &rows, Format::Brief, true).is_err());
    assert!(Lesson::build(1, "", &[], Format::Brief, true).is_err());
    assert!(lesson().edit(0, "x", &"界".repeat(MAX_SCRIPT + 1)).is_err());
    assert!(Lesson::build(
        1,
        "",
        &vec![rows[1].clone(); MAX_CHAPTERS + 1],
        Format::Brief,
        true
    )
    .is_err());
}
