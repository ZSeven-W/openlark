use super::*;
use crate::{hosted, project};

fn sample() -> (WorkspaceSnapshot, Evidence) {
    let mut s = hosted::workspace(None, "Owner".into(), project::today());
    project::add_note(
        &mut s,
        None,
        "Tradeoffs",
        "Redwood uses staged deployment with validation",
    );
    let e = notebooks::recall(&s, 1, "", "Redwood", 1).remove(0);
    (s, e)
}

#[test]
fn receipt_is_not_proof_and_old_versions_are_not_returned() {
    let (mut s, e) = sample();
    let seed = Lesson {
        goal: "Release".into(),
        revision: "r5".into(),
        check: "test".into(),
        result: "staged".into(),
        ..Default::default()
    };
    let id = propose(&mut s, 1, seed.clone(), &[]).unwrap();
    assert!(advance(&mut s, 1, &id, Stage::Enabled, "ok").is_err());
    advance(&mut s, 1, &id, Stage::Reviewed, "reviewed").unwrap();
    assert!(advance(&mut s, 1, &id, Stage::Verified, "reviewed").is_err());
    let id = propose(&mut s, 1, seed.clone(), std::slice::from_ref(&e)).unwrap();
    assert!(propose(&mut s, 1, seed, std::slice::from_ref(&e)).is_err());
    for stage in [Stage::Reviewed, Stage::Verified, Stage::Enabled] {
        advance(&mut s, 1, &id, stage, "test passed").unwrap()
    }
    assert_eq!(recall(&s, 1, "", "release").len(), 1);
    assert!(recall(&s, 1, "unknown", "Release").is_empty());
    s.doc_contents[0].revision += 1;
    assert!(recall(&s, 1, "", "Release").is_empty());
}
#[test]
fn approved_experiment_reverts_after_missing_expected_evidence() {
    let (mut s, e) = sample();
    let id = draft(
        &mut s,
        1,
        Draft {
            notebook: "",
            signal: "",
            trigger: "acorn",
            expand: "Redwood",
            motivation: "new term",
            target: &e,
        },
    )
    .unwrap();
    assert!(approve(&mut s, 1, &id, 20).is_err());
    let a = evaluate(&mut s, 1, &id, "acorn", false).unwrap();
    assert!(!a.baseline_hit && a.candidate_hit);
    assert_eq!(tune(&s, 1, "", "acorn"), "acorn");
    assert!(evaluate(&mut s, 1, &id, "ACORN", true).is_err());
    evaluate(&mut s, 1, &id, "acorn launch", true).unwrap();
    assert!(approve(&mut s, 1, &id, 100).is_err());
    approve(&mut s, 1, &id, 20).unwrap();
    let sample = (0..1000)
        .map(|i| format!("acorn probe{i}"))
        .find(|q| tune(&s, 1, "", q) != *q)
        .unwrap();
    assert!(!notebooks::recall(&s, 1, "", &sample, 1).is_empty());
    for _ in 0..3 {
        observe(&mut s, 1, "", &sample, std::slice::from_ref(&e)).unwrap()
    }
    approve(&mut s, 1, &id, 100).unwrap();
    assert_eq!(tune(&s, 1, "", "acorn"), "acorn Redwood");
    assert_eq!(tune(&s, 1, "different", "acorn"), "acorn");
    observe(&mut s, 1, "", "acorn", &[]).unwrap();
    observe(&mut s, 1, "", "acorn", &[]).unwrap();
    assert_eq!(tune(&s, 1, "", "acorn"), "acorn");
    assert_eq!(read(&s, 1).patches[0].state, Rollout::Reverted);
    assert_eq!(read(&s, 1).notices.len(), 1);
}

#[test]
fn grouped_feedback_and_protected_fields() {
    let (mut s, e) = sample();
    for n in [101, 102] {
        record_signal(
            &mut s,
            1,
            "ci",
            &format!("Step {n} failed example@example.org"),
            "v1",
            "Test",
        )
        .unwrap();
    }
    let l = read(&s, 1);
    assert_eq!(groups(&l)[0].0, 2);
    assert!(!l.reports[0].summary.contains('@'));
    s.user.id = 22;
    assert!(draft(
        &mut s,
        1,
        Draft {
            notebook: "",
            signal: "",
            trigger: "juno",
            expand: "Redwood",
            motivation: "test",
            target: &e
        }
    )
    .is_err());
}

#[test]
fn dependency_change_requires_reverification_for_that_revision_only() {
    let (mut s, e) = sample();
    let item = Lesson {
        goal: "Release".into(),
        revision: "v2".into(),
        result: "ok".into(),
        check: "check".into(),
        ..Default::default()
    };
    let id = propose(&mut s, 1, item, &[e]).unwrap();
    for stage in [Stage::Reviewed, Stage::Verified, Stage::Enabled] {
        advance(&mut s, 1, &id, stage, "checked").unwrap();
    }
    assert!(invalidate_revision(&mut s, 1, "", "other", "changed").is_err());
    assert!(invalidate_revision(&mut s, 1, "other", "v2", "changed").is_err());
    assert_eq!(recall(&s, 1, "", "Release").len(), 1);
    assert_eq!(
        invalidate_revision(&mut s, 1, "", "v2", "dependency changed").unwrap(),
        1
    );
    assert!(recall(&s, 1, "", "Release").is_empty());
    assert!(advance(&mut s, 1, &id, Stage::Enabled, "skip verification").is_err());
    assert!(read(&s, 1).lessons[0].verified_by.is_none());
}
