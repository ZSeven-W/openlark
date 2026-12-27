//! A configured endpoint does not grant standing permission to disclose content.
//! Keep the preview only in transient UI state. The provider sees no session data.
use super::{http, ModelConfig, OpenLarkAppView, Pending};
use crate::text_wrap::wrapped_text;
use crate::theme::OpenLarkTheme;
use jian_kit::prelude::*;
use jian_ui::prelude::*;
use openlark_core::AiTurn;

#[derive(Clone, PartialEq)]
pub(super) struct Review {
    pub(super) workspace: u64,
    pub(super) question: String,
    pub(super) original: AiTurn,
    pub(super) config: ModelConfig,
}

impl Review {
    fn valid(&self, v: &OpenLarkAppView) -> bool {
        v.active_workspace_id == self.workspace
            && v.knowledge_model.config.as_ref() == Some(&self.config)
            && v.snapshot.ai_turns.last() == Some(&self.original)
            && v.workbench.automation.allows_context(
                &v.snapshot,
                self.workspace,
                &self.config,
                &self.original.citations,
            )
    }
}

impl OpenLarkAppView {
    pub(super) fn confirm_knowledge(&mut self, expected: &Review) {
        if self.knowledge_model.busy() || self.knowledge_model.review.as_ref() != Some(expected) {
            return;
        }
        let Some(review) = self.knowledge_model.review.take() else {
            return;
        };
        if !review.valid(self) {
            return;
        }
        // An attachment may have moved, or its text may have changed without
        // its name changing. Re-run local retrieval only on confirmation.
        let fresh = openlark_core::discovery::search(&self.snapshot, &review.question, true, 5);
        if !fresh.into_iter().map(|hit| hit.citation()).eq(review
            .original
            .citations
            .iter()
            .filter(|c| c.memory_id.is_none() && c.source_type != "memory")
            .cloned())
        {
            return;
        }
        let cfg = review.config;
        let body = http::payload(&cfg, &review.question, &review.original.citations);
        let (tx, rx) = std::sync::mpsc::channel();
        let work = async move {
            let _ = tx.send(http::ask(&cfg, body).await);
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(work);
            }
        });
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(work);
        self.knowledge_model.pending = Some(Pending {
            receiver: rx,
            workspace: review.workspace,
            original: review.original,
        });
    }
}

pub(super) fn panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    units: usize,
) -> Option<Div> {
    let review = view
        .knowledge_model
        .review
        .as_ref()
        .filter(|r| r.valid(view))?
        .clone();
    let endpoint = http::url(&review.config)?;
    let context = http::context(&review.question, &review.original.citations);
    let locale = view.admin_extras.locale;
    let send = entity.clone();
    let width = units.saturating_sub(6).max(15);
    let mut card = v_flex()
        .w_full()
        .flex_shrink_0()
        .gap(8.)
        .p(13.)
        .rounded(10.)
        .border_1()
        .border_color(theme.kit.border)
        .bg(theme.active_bg)
        .child(wrapped_text(
            locale.text(
                "已完成本地检索，确认后才发送下列内容",
                "Local search complete. Review before sending.",
            ),
            width,
            13.,
            theme.kit.text_primary,
            620,
        ))
        .child(wrapped_text(
            &format!("{} · {}", endpoint, review.config.model),
            width,
            12.,
            theme.kit.accent,
            540,
        ))
        .child(wrapped_text(
            &review.question,
            width,
            12.,
            theme.kit.text_primary,
            500,
        ));
    for (idx, row) in context["sources"].as_array()?.iter().enumerate() {
        card = card.child(wrapped_text(
            &format!(
                "{}. {}\n{}",
                idx + 1,
                row["title"].as_str()?,
                row["excerpt"].as_str()?
            ),
            width,
            12.,
            theme.kit.text_secondary,
            400,
        ));
    }
    Some(
        card.child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap(6.)
                .child(
                    Button::new(
                        "knowledge-local-only",
                        locale.text("仅本次检索", "Keep local"),
                    )
                    .ghost()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        entity.update(app, |v, c| {
                            v.knowledge_model.review = None;
                            c.notify()
                        })
                    }),
                )
                .child(
                    Button::new(
                        "knowledge-send-once",
                        locale.text("确认发送一次", "Send once"),
                    )
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        send.update(app, |v, c| {
                            v.confirm_knowledge(&review);
                            c.notify()
                        })
                    }),
                ),
        ),
    )
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "native-http"))]
mod tests {
    use super::*;
    use crate::workbench::automation as ui;
    use jian_ui::{Modifiers, MouseButton, WgpuWindowHost};
    use openlark_core::{project, AttachmentMeta, WorkspaceSnapshot};

    fn sample() -> (WorkspaceSnapshot, ModelConfig) {
        let mut s = openlark_core::hosted::workspace(None, "Test".into(), "2026-01-03".into());
        let folder = project::add_item(&mut s, None, "Restricted", "folder");
        let parent = project::add_note(&mut s, Some(folder), "Parent", "Public label");
        s.attachments.push(AttachmentMeta {
            id: 99,
            doc_id: parent,
            name: "report.txt".into(),
            extracted_text: Some("sensitive_keyword_03".into()),
            ..Default::default()
        });
        let config = ModelConfig {
            model: "fixture".into(),
            api_base_url: "https://provider.example.test/v1".into(),
            api_key: "fixture-key".into(),
            ..Default::default()
        };
        (s, config)
    }

    #[test]
    fn attachments_require_unique_live_parents_in_the_active_workspace() {
        let (s, cfg) = sample();
        let items = openlark_core::rag::ask_workspace_local(&s, "sensitive_keyword_03").citations;
        assert!(items
            .iter()
            .any(|c| c.source_type == "attachment" && c.source_id == 99));
        let state = ui::State::default();
        assert!(state.allows_context(&s, 1, &cfg, &items));
        assert!(!state.allows_context(&s, 2, &cfg, &items));
        let mut none = s.clone();
        none.attachments.clear();
        assert!(!state.allows_context(&none, 1, &cfg, &items));
        let mut orphan = s.clone();
        orphan.docs.retain(|d| d.id != orphan.attachments[0].doc_id);
        assert!(!state.allows_context(&orphan, 1, &cfg, &items));
        let mut copy = s.clone();
        copy.attachments.push(copy.attachments[0].clone());
        assert!(!state.allows_context(&copy, 1, &cfg, &items));
        let mut duplicate = s.clone();
        duplicate.docs.push(duplicate.docs[1].clone());
        assert!(!state.allows_context(&duplicate, 1, &cfg, &items));
        let mut unavailable = s.clone();
        unavailable.docs[0].trashed = true;
        assert!(!state.allows_context(&unavailable, 1, &cfg, &items));
        let mut moved = s.clone();
        moved.docs[1].workspace_id = 2;
        assert!(!state.allows_context(&moved, 1, &cfg, &items));
        let mut remapped = s.clone();
        remapped.attachments[0].doc_id = project::add_note(&mut remapped, None, "Other", "New");
        assert!(!state.allows_context(&remapped, 1, &cfg, &items));
    }

    #[tokio::test]
    async fn qa_uses_explicit_review_and_rechecks_attachment_text_before_sending() {
        use axum::{routing::post, Json, Router};
        use serde_json::{json, Value};
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let (s, mut cfg) = sample();
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        cfg.api_base_url = format!("http://{}/v1", socket.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| async move {
                seen.fetch_add(1, Ordering::SeqCst);
                assert!(body["messages"][1]["content"]
                    .as_str()
                    .unwrap()
                    .contains("report.txt"));
                Json(json!({"choices":[{"message":{"content":"Local reply"}}]}))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let mut h = WgpuWindowHost::new_scene_only(1440, 1300, 1.);
        let v = OpenLarkAppView::spawn_initial(h.app_mut(), None, Some(s));
        h.mount_root_view(&v);
        h.update_entity(&v, |view, c| {
            view.knowledge_model.config = Some(cfg);
            view.active_module = openlark_core::NavModule::Ai;
            view.ask_ai("sensitive_keyword_03", c);
            assert!(view.knowledge_model.review.is_some());
            assert!(!view.knowledge_model.busy());
            let earlier = view.knowledge_model.review.clone().unwrap();
            view.snapshot.attachments[0].extracted_text = Some("changed".into());
            view.confirm_knowledge(&earlier);
            assert!(!view.knowledge_model.busy());
            view.snapshot.attachments[0].extracted_text = Some("sensitive_keyword_03".into());
            view.ask_ai("sensitive_keyword_03", c);
            c.notify()
        });
        let _ = h.render_scene();
        assert_eq!(count.load(Ordering::SeqCst), 0);
        let r = h
            .window()
            .element_bounds(&"knowledge-send-once".into())
            .expect("missing consent button");
        let p = r.origin + r.size * 0.5;
        h.mouse_move(p, Modifiers::empty());
        h.mouse_down(p, MouseButton::Left, Modifiers::empty(), 1);
        h.mouse_up(p, MouseButton::Left, Modifiers::empty());
        for _ in 0..100 {
            if h.update_entity(&v, OpenLarkAppView::poll_knowledge) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        h.read_entity(&v, |v| {
            assert!(v.knowledge_model.review.is_none());
            assert_eq!(v.snapshot.ai_turns.last().unwrap().content, "Local reply");
        });
        server.abort();
    }
}
