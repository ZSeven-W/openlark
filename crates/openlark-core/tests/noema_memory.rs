use openlark_core::noema::*;
use openlark_core::rag::ask_workspace_local;
use openlark_core::seed::default_snapshot;

#[test]
fn secret_gate_blocks_credentials_and_records_audit() {
    let mut state = default_snapshot().noema;
    let before_audit = state.audit_log.len();

    let res = submit_candidate(
        &mut state,
        NoemaRememberRequest {
            text: "Use OpenAI key sk-proj-1234567890abcdef1234567890 for sync".to_string(),
            scope: NoemaScope::Project,
            kind: NoemaMemoryKind::Constraint,
            sensitivity: NoemaSensitivity::Internal,
            tags: vec![],
            entities: vec![],
            source_doc_id: None,
            source_doc_title: None,
            wiki_space_id: None,
            confidence: 0.9,
            importance: 0.8,
        },
        "Kay",
        "刚刚",
    );
    assert_eq!(res, NoemaSubmitOutcome::RejectedSecret);
    assert_eq!(state.audit_log.len(), before_audit + 1);
    assert_eq!(state.audit_log[0].action, "candidate_rejected_secret");
}

#[test]
fn hippocampus_accept_edit_merge_reject_and_conflict_supersede() {
    let mut state = default_snapshot().noema;
    let initial_active = state.active_memory_count();

    // Edit a pending candidate
    let edit_res = review_decide(
        &mut state,
        "cand_107",
        NoemaReviewAction::Edit {
            body: "OpenLark 知识库默认采用海马体审核模式，机密内容严禁自动入库。 #安全".to_string(),
            reason: "clarify wording".to_string(),
        },
        "Kay",
        "刚刚",
    );
    assert_eq!(edit_res, Ok(NoemaReviewOutcome::Edited));

    // Accept the edited candidate
    let acc_res = review_decide(&mut state, "cand_107", NoemaReviewAction::Accept, "Kay", "刚刚")
        .expect("accept cand_107");
    assert!(matches!(acc_res, NoemaReviewOutcome::Accepted { .. }));
    assert_eq!(state.active_memory_count(), initial_active + 1);

    // Accept conflicting candidate cand_109 -> should tombstone mem_101 and add supersedes link
    let conf_res =
        review_decide(&mut state, "cand_109", NoemaReviewAction::Accept, "Kay", "刚刚")
            .expect("accept conflicting cand_109");
    let NoemaReviewOutcome::Accepted { memory_id } = conf_res else {
        panic!("expected Accepted");
    };
    let old_mem = state.memories.iter().find(|m| m.id == "mem_101").unwrap();
    assert_eq!(old_mem.status, NoemaMemoryStatus::Tombstoned);
    let new_mem = state.memories.iter().find(|m| m.id == memory_id).unwrap();
    assert!(new_mem
        .links
        .iter()
        .any(|l| l.rel == "supersedes" && l.target == "mem_101"));

    // Merge cand_108 into mem_103
    let merge_res = review_decide(
        &mut state,
        "cand_108",
        NoemaReviewAction::Merge {
            target_memory_id: "mem_103".to_string(),
            reason: "combine release constraint".to_string(),
        },
        "Kay",
        "刚刚",
    );
    assert_eq!(
        merge_res,
        Ok(NoemaReviewOutcome::Merged {
            target_memory_id: "mem_103".to_string()
        })
    );
    let merged = state.memories.iter().find(|m| m.id == "mem_103").unwrap();
    assert!(merged.body.contains("OpenLark 2.0"));
}

#[test]
fn doc_distillation_pageindex_and_three_source_fusion_recall() {
    let mut snap = default_snapshot();
    let outcome = distill_doc_to_candidates(
        &mut snap.noema,
        99,
        "分布式缓存规范",
        "## 缓存策略\n- 禁止在本地未加密存储敏感用户令牌，必须使用 AES-GCM 封装。\n- 采用分级缓存架构并在节点重连时执行水位线校验。",
        Some(1),
        "Kay",
        "刚刚",
    );
    assert!(outcome.queued >= 2);

    let catalog = NoemaPageIndex::build(&snap.noema.memories);
    assert!(!catalog.pages.is_empty());
    let md = catalog.to_markdown();
    assert!(md.contains("# Noema Memory Catalog (index.md)"));

    let pack = fusion_recall(&snap.noema, "CRDT 水位线", 1200, 5);
    assert!(!pack.hits.is_empty());
    assert!(!pack.hits[0].sources.is_empty());
    assert!(!pack.hits[0].explanation.is_empty());

    let rag = ask_workspace_local(&snap, "CRDT 水位线");
    assert_eq!(rag.engine, "rust-local-rag+noema-rrf");
    assert!(rag.citations.iter().any(|c| c.source_type == "memory"));
}

#[cfg(feature = "noema")]
#[test]
fn native_noema_core_bridge_persists_markdown_and_inbox() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("openlark_noema_bridge_{stamp}"));
    let bridge = NativeNoemaBridge::open(&dir, "kay").expect("open native noema bridge");

    let submit_res = bridge
        .sync_submit(&NoemaRememberRequest {
            text: "OpenLark native bridge writes markdown cortex records.".to_string(),
            scope: NoemaScope::User,
            kind: NoemaMemoryKind::Fact,
            sensitivity: NoemaSensitivity::Internal,
            tags: vec!["openlark".to_string()],
            entities: vec!["OpenLark".to_string()],
            source_doc_id: None,
            source_doc_title: None,
            wiki_space_id: None,
            confidence: 0.95,
            importance: 0.85,
        })
        .expect("submit to noema-core");
    assert!(submit_res.contains("Queued") || submit_res.contains("AutoAccepted"));

    let pending = bridge
        .engine
        .review_list(&bridge.principal)
        .expect("list pending");
    if let Some(first) = pending.first() {
        bridge.sync_review(first.id.as_str(), &NoemaReviewAction::Accept);
    }

    let mut hydrated = NoemaMemoryState::default();
    bridge.hydrate_into(&mut hydrated);
    assert!(hydrated.native_engine_active);
    assert!(!hydrated.memories.is_empty());

    let recalled = bridge
        .native_recall_summaries("markdown cortex records", 512)
        .expect("native recall");
    assert!(!recalled.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
