use super::*;
use crate::views::knowledge_model::{ModelConfig, Protocol};
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Route {
    #[default]
    Search,
    Local(ModelConfig),
    Remote(ModelConfig),
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Approval {
    scope: a::Scope,
    route: Route,
    destination: String,
    excerpts: Vec<String>,
    context: String,
}

pub(super) struct Pending {
    review: Approval,
    rx: Receiver<Option<String>>,
}

fn destination(config: &ModelConfig) -> Option<(String, bool)> {
    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    {
        if !crate::views::knowledge_model::KnowledgeModel::valid(config) {
            return None;
        }
        let url = crate::views::knowledge_model::http::url(config)?;
        let local = crate::views::knowledge_model::http::loopback(&url);
        Some((url.to_string(), local))
    }
    #[cfg(not(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    )))]
    {
        let _ = config;
        None
    }
}

fn resolve(route: &Route) -> Option<(String, &ModelConfig)> {
    let config = match route {
        Route::Search => return None,
        Route::Local(cfg) | Route::Remote(cfg) => cfg,
    };
    let (url, local) = destination(config)?;
    if local != matches!(route, Route::Local(_)) {
        return None;
    }
    Some((url, config))
}

fn choose(v: &mut View, local: Option<bool>) {
    let sc = scope(v);
    let state = &mut v.workbench.automation;
    state.route.insert(sc, Route::Search);
    state.sending = None;
    state.consent = None;
    let Some(mode) = local else {
        return;
    };
    let Some(cfg) = v.knowledge_model.config.clone() else {
        v.workbench.status = "先配置模型 / Set up a provider first".into();
        return;
    };
    let route = if mode {
        Route::Local(cfg)
    } else {
        Route::Remote(cfg)
    };
    if resolve(&route).is_none() {
        v.workbench.status = "地址与当前模式不符 / Endpoint does not match this mode".into();
        return;
    }
    state.route.insert(sc, route);
}

fn approval(v: &View) -> Option<Approval> {
    let a = &v.workbench.automation;
    let p = a.proposal.as_ref()?;
    let sc = scope(v);
    if !compose::valid_proposal(v, p) || !p.resolved() {
        return None;
    }
    let route = a.route.get(&sc)?.clone();
    let (destination, cfg) = resolve(&route)?;
    if p.sources
        .iter()
        .any(|src| !a.permits(&v.snapshot, cfg, src.anchor.doc))
    {
        return None;
    }
    if v.knowledge_model.config.as_ref() != Some(cfg) {
        return None;
    }
    let excerpts = (0..p.sources.len())
        .map(|i| {
            v.workbench
                .value(&format!("automation-redact-{i}"))
                .to_string()
        })
        .collect::<Vec<_>>();
    if excerpts.iter().all(|e| e.trim().is_empty()) || excerpts.iter().any(|e| e.len() > 8192) {
        return None;
    }
    let context = a::context(&p.instruction, &excerpts);
    if context.len() > 64000 {
        return None;
    }
    Some(Approval {
        scope: sc,
        route,
        destination,
        excerpts,
        context,
    })
}

fn body(config: &ModelConfig, context: &str) -> Value {
    let instruction = a::INSTRUCTION;
    match config.protocol {
        Protocol::Chat => {
            json!({"model":config.model,"stream":false,"messages":[{"role":"system","content":instruction},{"role":"user","content":context}]})
        }
        Protocol::Responses => {
            json!({"model":config.model,"stream":false,"store":false,"instructions":instruction,"input":context})
        }
        Protocol::Messages => {
            json!({"model":config.model,"max_tokens":4096,"system":instruction,"messages":[{"role":"user","content":context}]})
        }
    }
}

fn send(v: &mut View, _cx: &mut Context<View>) {
    let Some(review) = v.workbench.automation.consent.take() else {
        return;
    };
    if approval(v).as_ref() != Some(&review) || v.workbench.automation.sending.is_some() {
        v.workbench.status = "内容或路由变化，请重新确认 / Review again".into();
        return;
    }
    let Some((_, cfg)) = resolve(&review.route) else {
        return;
    };
    let request = body(cfg, &review.context);
    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    {
        let cfg = cfg.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let work = async move {
            let _ = tx.send(crate::views::knowledge_model::http::ask(&cfg, request).await);
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                rt.block_on(work)
            }
        });
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(work);
        v.workbench.automation.sending = Some(Pending { review, rx });
    }
    #[cfg(not(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    )))]
    let _ = request;
}

pub(super) fn poll(v: &mut View, cx: &mut Context<View>) -> bool {
    let Some(job) = v.workbench.automation.sending.as_ref() else {
        return false;
    };
    let answer = match job.rx.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return false,
        Err(_) => None,
    };
    let job = v.workbench.automation.sending.take().unwrap();
    let status = if approval(v).as_ref() != Some(&job.review) {
        "已丢弃过期回复 / Outdated answer discarded".to_string()
    } else if let (Some(answer), Some(p)) = (answer, &mut v.workbench.automation.proposal) {
        match p.add_answer(&answer, &job.review.excerpts) {
            Ok(n) => {
                page(v, Page::Draft);
                format!("{n} 条 AI 建议待选 / Suggestions awaiting review")
            }
            Err(e) => e,
        }
    } else {
        "请求失败，保留本地草稿 / Model unavailable. Local drafts retained.".into()
    };
    if v.workbench.section == "automation" {
        v.workbench.status = status;
    }
    cx.notify();
    true
}

pub(super) fn fill(v: &mut View) {
    if let Some(p) = &v.workbench.automation.proposal {
        let texts = (0..p.sources.len())
            .map(|i| p.edited(i).to_string())
            .collect::<Vec<_>>();
        for (i, t) in texts.into_iter().enumerate() {
            v.workbench.set(&format!("automation-redact-{i}"), t)
        }
    }
    v.workbench.automation.consent = None;
}

impl Ui<'_> {
    pub(super) fn model(&self) -> Div {
        let policy = self
            .state
            .route
            .get(&self.scope)
            .cloned()
            .unwrap_or_default();
        let sc = self.scope;
        let mut root=self.card().child(self.title(self.tr("仅限当前项目 · 本次会话","Project access · this session")))
           .child(self.caption(self.tr("选择已配置的服务。模型和密钥仅保留在会话内。切换为仅检索后不会发送新的项目请求。","Select a configured provider. Keys stay in this session. Search only blocks new project requests.")))
           .child(self.row()
             .child(self.button("search-only",self.tr("仅检索","Search only"),policy==Route::Search,|v,_|choose(v,None)))
             .child(self.button("local",self.tr("本机模型","Local"),matches!(policy,Route::Local(_)),|v,_|choose(v,Some(true))))
             .child(self.button("remote",self.tr("远端服务","Remote"),matches!(policy,Route::Remote(_)),|v,_|choose(v,Some(false))))
             .child(self.button("settings",self.tr("配置服务","Configure"),false,|v,c|{v.close_project(c);v.open_settings(crate::views::settings::SettingsPage::Knowledge,c)})));
        if let Some((url, cfg)) = resolve(&policy) {
            root = root.child(self.lines(
                &format!("{}  ·  {}  ·  {:?}", url, cfg.model, cfg.protocol),
                12.,
                self.t.kit.accent,
            ));
            if self.v.knowledge_model.config.as_ref() != Some(cfg) {
                return root.child(self.caption(self.tr(
                    "配置已改变，请重新选择服务。",
                    "Select the provider again after changing settings.",
                )));
            }
        } else {
            return root.child(self.caption(self.tr(
                "当前不会调用任何模型。可在材料页生成本地草稿。",
                "No model will be called. Prepare local drafts under Sources.",
            )));
        }
        let Some(p) = self
            .state
            .proposal
            .as_ref()
            .filter(|p| p.scope == sc && compose::valid_proposal(self.v, p) && p.resolved())
        else {
            return root.child(self.caption(self.tr(
                "先选取材料、生成草稿并处理数值冲突。",
                "Choose sources, prepare drafts and resolve conflicts first.",
            )));
        };
        if self.state.sending.is_some() {
            return root.child(self.caption(self.tr("正在等待模型回复…", "Waiting for model…")));
        }
        root=root.child(self.title(self.tr("检查实际发送内容","Review outgoing text")))
             .child(self.caption(&p.instruction))
             .child(self.caption(self.tr("先载入片段，删去不需要发给模型的文字。留空的片段不提供原文。","Load excerpts, remove sensitive text or leave an excerpt blank. Only these values are sent.")))
             .child(self.row().child(self.button("fill",self.tr("载入所选片段","Load selected excerpts"),false,|v,_|fill(v))));
        for (i, src) in p.sources.iter().enumerate() {
            let key = format!("redact-{i}");
            root = root
                .child(self.caption(&format!("{} · {}", i + 1, src.cite())))
                .child(self.input(&key, self.tr("留空则不发送原文", "Leave blank to omit")))
                .child(self.caption(self.v.workbench.value(&format!("automation-{key}"))));
        }
        if let Some(confirm) = self
            .state
            .consent
            .as_ref()
            .filter(|review| approval(self.v).as_ref() == Some(*review))
        {
            root = root
                .child(self.title(&confirm.destination))
                .child(self.caption(a::INSTRUCTION))
                .child(self.caption(&confirm.context))
                .child(self.row().child(self.button(
                    "send",
                    self.tr("确认发送一次", "Send once"),
                    true,
                    send,
                )));
        } else {
            root=root.child(self.row().child(self.button("consent",self.tr("预览请求","Preview request"),true,|v,_|{
                let ok=approval(v);
                if ok.is_none(){v.workbench.status="请载入资料，每段最多 8 KB，合计不超过 64 KB / Load excerpts, max 8 KB each and 64 KB total".into()}
                v.workbench.automation.consent=ok;
            })));
        }
        root
    }
}

// Check all ancestors as well. Ambiguous IDs or a malformed folder chain
// must never turn a missing scope match into permission to disclose data.
fn live_parent(s: &openlark_core::WorkspaceSnapshot, workspace: u64, doc: u64) -> bool {
    if s.workspaces.iter().filter(|w| w.id == workspace).count() != 1 {
        return false;
    }
    let mut path = BTreeSet::new();
    let mut cursor = Some(doc);
    while let Some(id) = cursor {
        if !path.insert(id) {
            return false;
        }
        let mut candidates = s.docs.iter().filter(|d| d.id == id);
        let Some(d) = candidates.next() else {
            return false;
        };
        if candidates.next().is_some()
            || d.trashed
            || d.workspace_id != workspace
            || (id == doc) == (d.kind == "folder")
        {
            return false;
        }
        cursor = d.parent_id;
    }
    true
}

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
))]
fn parent_for(
    s: &openlark_core::WorkspaceSnapshot,
    workspace: u64,
    c: &openlark_core::AiCitation,
) -> Option<u64> {
    // Discovery keys attachments by attachment ID. Looking up a document
    // with that ID instead could apply an unrelated project's policy.
    let id = if c.source_type == "attachment" {
        let mut matches = s.attachments.iter().filter(|a| a.id == c.source_id);
        let file = matches.next()?;
        if matches.next().is_some() || file.name != c.title {
            return None;
        }
        file.doc_id
    } else {
        let doc = s.docs.iter().find(|d| d.id == c.source_id)?;
        if doc.kind != c.source_type || doc.title != c.title {
            return None;
        }
        doc.id
    };
    let mut hints = c.explain.iter().filter_map(|v| v.strip_prefix("doc:"));
    if hints
        .next()
        .is_some_and(|value| value.parse::<u64>().ok() != Some(id))
        || hints.next().is_some()
    {
        return None;
    }
    live_parent(s, workspace, id).then_some(id)
}

// A broad workspace selection may include explicitly restricted subfolders.
// A source must satisfy every policy covering it, not only the visible tab.
impl State {
    fn permits(&self, s: &openlark_core::WorkspaceSnapshot, cfg: &ModelConfig, doc: u64) -> bool {
        let Some(source) = s.docs.iter().find(|d| d.id == doc) else {
            return false;
        };
        if !live_parent(s, source.workspace_id, doc) {
            return false;
        }
        self.route.iter().all(|(scope, route)| {
            !scope.contains(s, doc) || resolve(route).is_some_and(|(_, allowed)| allowed == cfg)
        })
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    pub(crate) fn allows_context(
        &self,
        s: &openlark_core::WorkspaceSnapshot,
        workspace: u64,
        cfg: &ModelConfig,
        citations: &[openlark_core::AiCitation],
    ) -> bool {
        let mut included = 0;
        for citation in citations
            .iter()
            .filter(|c| c.memory_id.is_none() && c.source_type != "memory")
        {
            let Some(doc) = parent_for(s, workspace, citation) else {
                return false;
            };
            if !self.permits(s, cfg, doc) {
                return false;
            }
            included += 1;
        }
        included > 0
    }
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "native-http"))]
mod tests {
    use super::*;

    #[test]
    fn offline_and_nested_routes_cannot_be_overridden_by_broader_selection() {
        let cfg = |url: &str| ModelConfig {
            api_base_url: url.into(),
            model: "private-agent".into(),
            api_key: "test-only".into(),
            ..Default::default()
        };
        let loopback = cfg("http://127.0.0.1:9000");
        let remote = cfg("https://provider.example.test/v1");
        assert!(resolve(&Route::Search).is_none());
        assert!(resolve(&Route::Local(remote.clone())).is_none());
        assert!(resolve(&Route::Remote(loopback.clone())).is_none());
        for url in [
            "http://localhost.invalid",
            "https://localhost.invalid",
            "http://localhost@provider.example.test",
            "https://127.0.0.1.example.test",
            "http://192.0.2.1",
        ] {
            assert!(resolve(&Route::Local(cfg(url))).is_none());
        }
        let mut s = openlark_core::hosted::workspace(None, "Fixture".into(), "2026-03-04".into());
        let folder = project::add_item(&mut s, None, "Restricted", "folder");
        let doc = project::add_note(&mut s, Some(folder), "Private", "Secret");
        let mut state = State::default();
        state
            .route
            .insert(a::Scope::root(1), Route::Remote(remote.clone()));
        let restricted = a::Scope {
            workspace: 1,
            folder: Some(folder),
        };
        state.route.insert(restricted, Route::Search);
        assert!(!state.permits(&s, &remote, doc));
        state.route.insert(restricted, Route::Local(loopback));
        assert!(!state.permits(&s, &remote, doc));
    }

    #[tokio::test]
    async fn loopback_redirect_does_not_forward_payload_or_key() {
        use axum::{
            http::{HeaderMap, StatusCode},
            routing::post,
            Router,
        };
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cfg = ModelConfig {
            api_base_url: format!("http://{}", listener.local_addr().unwrap()),
            model: "test".into(),
            ..Default::default()
        };
        let visited = Arc::new(AtomicBool::new(false));
        let redirected = visited.clone();
        let app = Router::new()
            .route(
                "/v1/chat/completions",
                post(|h: HeaderMap| async move {
                    assert!(!h.contains_key("authorization"));
                    (
                        StatusCode::TEMPORARY_REDIRECT,
                        [("location", "/unexpected")],
                    )
                }),
            )
            .route(
                "/unexpected",
                post(move || async move {
                    redirected.store(true, Ordering::SeqCst);
                    "unexpected"
                }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        assert!(resolve(&Route::Local(cfg.clone())).is_some());
        let result =
            crate::views::knowledge_model::http::ask(&cfg, body(&cfg, "only a fixture")).await;
        server.abort();
        assert!(result.is_none());
        assert!(!visited.load(Ordering::SeqCst))
    }
}

#[cfg(all(test, not(target_arch = "wasm32"), feature = "native-http"))]
#[test]
fn restricted_attachment_cannot_borrow_permissions_from_a_same_number_document() {
    let cfg = ModelConfig {
        model: "fixture".into(),
        api_base_url: "https://provider.example.test/v1".into(),
        api_key: "test".into(),
        ..Default::default()
    };
    let mut s = openlark_core::hosted::workspace(None, "Test".into(), "2026-01-03".into());
    let folder = project::add_item(&mut s, None, "Restricted", "folder");
    let parent = project::add_note(&mut s, Some(folder), "Budget", "No details");
    let unrelated = project::add_note(&mut s, None, "Open", "Allowed");
    let mut state = State::default();
    state
        .route
        .insert(a::Scope::root(1), Route::Remote(cfg.clone()));
    state.route.insert(
        a::Scope {
            workspace: 1,
            folder: Some(folder),
        },
        Route::Search,
    );
    for id in [99, unrelated] {
        s.attachments = vec![openlark_core::AttachmentMeta {
            id,
            doc_id: parent,
            name: "private.txt".into(),
            extracted_text: Some("attachment-test-047".into()),
            ..Default::default()
        }];
        let items = openlark_core::rag::ask_workspace_local(&s, "attachment-test-047").citations;
        assert!(items
            .iter()
            .any(|c| c.source_id == id && c.source_type == "attachment"));
        assert!(!state.allows_context(&s, 1, &cfg, &items));
        assert!(state.permits(&s, &cfg, unrelated));
    }
}
