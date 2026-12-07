//! In-process OpenPencil provider bridge. No CLI agents or external tool servers.
pub mod presets;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
))]
mod transport;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
))]
mod wire;

use crate::{i18n::t, OpenLarkAppView};
use jian_kit::ToastKind;
use jian_ui::prelude::*;
use openlark_core::openpencil::OpDocument;
use presets::{builtin_agent_preset, BuiltinAgentKind, BuiltinAgentPresetKey};

#[derive(Clone, PartialEq)]
pub struct BuiltinHarnessConfig {
    pub preset: BuiltinAgentPresetKey,
    pub kind: BuiltinAgentKind,
    pub display_name: String,
    pub api_base_url: String,
    pub model: String,
    pub api_key: String,
    pub system_prompt: String,
    pub last_status: String,
}

impl std::fmt::Debug for BuiltinHarnessConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuiltinHarnessConfig")
            .field("preset", &self.preset)
            .field("kind", &self.kind)
            .field("model", &self.model)
            .field("api_key", &"[redacted]")
            .finish_non_exhaustive()
    }
}

impl Default for BuiltinHarnessConfig {
    fn default() -> Self {
        let provider = builtin_agent_preset(BuiltinAgentPresetKey::OpenAi);
        Self {
            preset: provider.key,
            kind: provider.kind,
            display_name: provider.display_name.into(),
            api_base_url: provider.base_url.into(),
            model: provider.model.into(),
            api_key: String::new(),
            system_prompt: concat!(
                "Design accessible OpenPencil layouts. ",
                "Reuse the document's existing components and design variables.",
            )
            .into(),
            last_status: String::new(),
        }
    }
}

impl BuiltinHarnessConfig {
    pub fn ready(&self) -> bool {
        !self.api_key.trim().is_empty()
            && !self.model.trim().is_empty()
            && !self.api_base_url.trim().is_empty()
    }
}

#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
))]
pub(super) struct PendingDesign {
    receiver: std::sync::mpsc::Receiver<Result<OpDocument, ()>>,
    source: OpDocument,
    block: Option<u64>,
    link: Option<(u64, u64)>,
    workspace: u64,
    doc: u64,
    page: usize,
}

#[cfg(not(any(
    all(not(target_arch = "wasm32"), feature = "native-http"),
    all(target_arch = "wasm32", feature = "wasm-http")
)))]
pub(super) struct PendingDesign;

impl OpenLarkAppView {
    /// Returning false means that the user hasn't configured a provider.
    pub(super) fn start_design_request(
        &mut self,
        block: Option<u64>,
        prompt: &str,
        current: &OpDocument,
        page: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.openpencil.harness.ready() {
            return false;
        }
        if self.openpencil.design_request.is_some() {
            self.push_toast(
                t(self.admin_extras.locale, "settings.running"),
                ToastKind::Info,
                cx,
            );
            return true;
        }
        #[cfg(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        ))]
        {
            let cfg = self.openpencil.harness.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let prompt = prompt.to_owned();
            let source = current.clone();
            let work = async move {
                let result = transport::run(&cfg, &prompt, &source, page).await;
                let _ = tx.send(result);
            };
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(work);
                }
            });
            #[cfg(target_arch = "wasm32")]
            wasm_bindgen_futures::spawn_local(work);
            self.openpencil.design_request = Some(PendingDesign {
                receiver: rx,
                source: current.clone(),
                block,
                link: self.openpencil.linked_doc_block,
                workspace: self.active_workspace_id,
                doc: self.active_doc_id,
                page,
            });
            cx.notify();
        }
        #[cfg(not(any(
            all(not(target_arch = "wasm32"), feature = "native-http"),
            all(target_arch = "wasm32", feature = "wasm-http")
        )))]
        {
            let _ = (block, prompt, current, page);
            self.push_toast(
                t(self.admin_extras.locale, "settings.unavailable"),
                ToastKind::Error,
                cx,
            );
        }
        true
    }

    #[cfg(any(
        all(not(target_arch = "wasm32"), feature = "native-http"),
        all(target_arch = "wasm32", feature = "wasm-http")
    ))]
    pub(crate) fn poll_design_request(&mut self, cx: &mut Context<Self>) -> bool {
        use super::openpencil_embed::parse_block_op_doc;
        use openlark_core::model::NavModule;
        use std::sync::mpsc::TryRecvError;
        let Some(pending) = self.openpencil.design_request.as_ref() else {
            return false;
        };
        let result = match pending.receiver.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(()),
            Ok(result) => result,
        };
        let job = self.openpencil.design_request.take().unwrap();
        let locale = self.admin_extras.locale;
        let current = job.workspace == self.active_workspace_id
            && job.doc == self.active_doc_id
            && match job.block {
                Some(id) => {
                    self.active_module == NavModule::Doc
                        && !self.doc_locked
                        && self
                            .doc_blocks
                            .iter()
                            .find(|b| b.id == id)
                            .is_some_and(|b| parse_block_op_doc(&b.text) == job.source)
                        && self
                            .openpencil
                            .embed_blocks
                            .get(&id)
                            .map_or(0, |b| b.page_idx)
                            == job.page
                }
                None => {
                    self.active_module == NavModule::Design
                        && self.openpencil.linked_doc_block == job.link
                        && self.openpencil.active_page() == job.page
                        && self.openpencil.doc == job.source
                }
            };
        let msg = t(locale, "settings.generated").to_owned();
        match result {
            Err(()) => self.push_toast(t(locale, "settings.error"), ToastKind::Error, cx),
            Ok(_) if !current => {
                self.push_toast(t(locale, "settings.changed"), ToastKind::Info, cx)
            }
            Ok(doc) => match job.block {
                Some(id) => self.apply_embed_design(id, doc, msg, cx),
                None => self.apply_studio_design(doc, msg, cx),
            },
        }
        cx.notify();
        true
    }
}
