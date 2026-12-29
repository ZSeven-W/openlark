use super::*;
use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
use openlark_core::{hosted, project};

fn click(host: &mut WgpuWindowHost, id: &'static str) {
    host.render_scene().unwrap();
    let rect = host.window().element_bounds(&id.into()).expect(id);
    let center = rect.origin + rect.size * 0.5;
    host.mouse_move(center, Modifiers::empty());
    host.mouse_down(center, MouseButton::Left, Modifiers::empty(), 1);
    host.mouse_up(center, MouseButton::Left, Modifiers::empty());
    host.render_scene().unwrap();
}

fn mount() -> (WgpuWindowHost, Entity<View>) {
    let mut host = WgpuWindowHost::new_scene_only(1320, 1320, 1.);
    let mut s = hosted::workspace(None, "Teacher".into(), "2026-11-01".into());
    project::add_note(&mut s, None, "Review", "Review requires 3 approvals.");
    let view = View::spawn_initial(host.app_mut(), None, Some(s));
    host.mount_root_view(&view);
    host.update_entity(&view, |v, c| {
        v.workbench.set("hub-query", "Review");
        v.go_project("media", c);
    });
    click(&mut host, "lesson-search");
    (host, view)
}

#[test]
fn approval_is_invalidated_by_a_page_edit_or_revocation() {
    let (mut host, view) = mount();
    assert!(host
        .window()
        .element_bounds(&"lesson-play".into())
        .is_none());
    click(&mut host, "lesson-approve");
    host.update_entity(&view, |v, _| {
        assert!(v.workbench.media.approved);
        play(v);
        let job = v.workbench.take().unwrap();
        assert_eq!(job.op, "speak");
        assert_eq!(job.area, "media");
        assert!(job.data.get("evidence").is_none());
        // Avoid sending even this synthetic cue to a speech engine.
        v.workbench.media.playing = false;
        v.workbench.busy = false;
        v.workbench.pending = None;
    });
    click(&mut host, "lesson-story");
    host.update_entity(&view, |v, c| {
        v.workbench.set("lesson-title", "New title");
        v.workbench.set("lesson-text", "Edited script");
        c.notify();
    });
    click(&mut host, "lesson-edit");
    host.read_entity(&view, |v| {
        assert!(!v.workbench.media.approved);
        assert_eq!(current(v).unwrap().chapters[0].heading, "New title");
    });
    click(&mut host, "lesson-script");
    click(&mut host, "lesson-approve");
    host.update_entity(&view, |v, c| {
        v.snapshot.docs[0].trashed = true;
        export(v, "video");
        assert!(v.workbench.take().is_none());
        assert!(v.workbench.media.lesson.is_none());
        assert_eq!(v.workbench.value("lesson-text"), "");
        c.notify();
    });
}

#[test]
fn study_records_only_revision_digests_and_exports_native_slides() {
    let (mut host, view) = mount();
    click(&mut host, "lesson-map");
    click(&mut host, "lesson-study-0");
    let correct = host.read_entity(&view, |v| {
        let l = current(v).unwrap();
        media::question(&l.chapters, 0, l.zh).unwrap().correct
    });
    click(
        &mut host,
        if correct == 0 {
            "lesson-option-1"
        } else {
            "lesson-option-0"
        },
    );
    host.read_entity(&view, |v| {
        let progress: Review = hub::load(&v.snapshot, 1, "media");
        assert_eq!(progress.misses.len(), 1);
        assert!(!serde_json::to_string(&progress)
            .unwrap()
            .contains("approvals"));
    });
    click(&mut host, "lesson-script");
    click(&mut host, "lesson-approve");
    click(&mut host, "lesson-export");
    click(&mut host, "lesson-slides");
    host.read_entity(&view, |v| {
        assert_eq!(v.snapshot.slides.len(), 1);
        assert!(v.snapshot.slides[0].pages[0].notes.contains("approvals"));
        assert!(!v.workbench.open);
    });
}

#[test]
fn studio_handoff_limits_voice_to_the_reviewed_audience_and_keeps_citations() {
    use hub::studio::{Audience, Draft, Kind};
    let (mut host, view) = mount();
    host.update_entity(&view, |v, _| {
        let mut library = notebooks::Library::default();
        let book = library.create("Shared review", "external").unwrap();
        let source = v.workbench.evidence[0].doc_id;
        library
            .get_mut(&book)
            .unwrap()
            .attach(&v.snapshot, 1, source)
            .unwrap();
        library.write(&mut v.snapshot, 1).unwrap();
        v.workbench.notebook = book.clone();
        let evidence = notebooks::recall(&v.snapshot, 1, &book, "Review", 4);
        v.workbench.evidence = evidence.clone();
        for audience in [Audience::Client, Audience::Research, Audience::Product] {
            let mut d = Draft::build(
                &v.snapshot,
                1,
                &book,
                &evidence,
                Kind::Brief,
                audience,
                true,
            );
            d.parts[0].edit("Reviewed wording").unwrap();
            ensure_edited_lesson(v, &d).unwrap();
            assert!(!v.workbench.media.approved);
            let l = current(v).unwrap();
            assert_eq!(l.chapters[0].source, evidence[0]);
            assert!(l.markdown().contains(&l.chapters[0].citation()));
            assert!(l.markdown().contains("Reviewed wording"));
            assert_eq!(can_send(v, l), audience == Audience::Client);
            assert!(v.workbench.take().is_none());
        }
    });
}
