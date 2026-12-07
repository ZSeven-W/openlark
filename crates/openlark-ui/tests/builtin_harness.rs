//! Local protocol fixtures; no provider account or live service is used.
#![cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]

use axum::{routing::post, Json, Router};
use jian_ui::TestAppContext;
use openlark_core::model::NavModule;
use openlark_core::openpencil::OpTemplateKind;
use openlark_ui::{
    views::{op_harness::presets::BuiltinAgentKind, openpencil_embed::parse_block_op_doc},
    OpenLarkAppView,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn response(anthropic: bool, first: bool) -> String {
    let tool = if first {
        "get_editor_state"
    } else {
        "batch_design"
    };
    let args = if first {
        json!({})
    } else {
        json!({"document":{
            "version":"0.8.5","name":"Fixture design",
            "children":[{"id":"frame-1","type":"frame","width":360,"height":200,"name":"Demo"}]
        }})
    }
    .to_string();
    let mid = args.len() / 2;
    let events = if anthropic {
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"read","name":tool}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":&args[..mid]}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":&args[mid..]}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        ]
    } else {
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read","function":{"name":tool,"arguments":&args[..mid]}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":&args[mid..]}}]},"finish_reason":"tool_calls"}]}),
        ]
    };
    events
        .into_iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

async fn exercise(anthropic: bool, embed: bool, change_during_generation: bool) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let path = if anthropic {
        "/v1/messages"
    } else {
        "/v1/chat/completions"
    };
    let router = Router::new().route(
        path,
        post(move |Json(body): Json<Value>| {
            let first = seen.fetch_add(1, Ordering::SeqCst) == 0;
            async move {
                assert!(body.get("temperature").is_none());
                assert_eq!(body["stream"], true);
                assert_eq!(body["model"], "fixture");
                assert!(body["tools"].as_array().unwrap().len() >= 2);
                if !first {
                    assert!(body["messages"].to_string().contains("card-title"));
                }
                response(anthropic, first)
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut cx = TestAppContext::new(1252.0, 815.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    let bid = view.update(&mut cx.app, |v, c| {
        v.switch_module(NavModule::Doc);
        let id = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c);
        v.openpencil.harness.kind = if anthropic {
            BuiltinAgentKind::Anthropic
        } else {
            BuiltinAgentKind::OpenAiCompat
        };
        v.studio_save_harness_config(
            url,
            "fixture".into(),
            "local-fixture".into(),
            "Generate a design".into(),
            c,
        );
        if embed {
            v.openpencil_block_generate_with_harness(id, "Create a page", c);
        } else {
            v.open_doc_block_in_openpencil_studio(id, c);
            v.studio_generate_with_builtin_harness("Create a page", c);
            if change_during_generation {
                v.studio_update_text("card-title", "Newer local edit", c);
            }
        }
        id
    });
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        while !view.update(&mut cx.app, |v, c| v.poll_remote_sync(c)) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let v = view.read(&cx.app);
    let doc = parse_block_op_doc(&v.doc_blocks.iter().find(|b| b.id == bid).unwrap().text);
    if change_during_generation {
        assert_eq!(
            doc.find_node(0, "card-title").unwrap().content.as_deref(),
            Some("Newer local edit")
        );
    } else {
        assert_eq!(doc.name, "Fixture design");
        if embed {
            assert_eq!(v.openpencil_embed_state(bid).local_undo.len(), 1);
        } else {
            assert_eq!(v.openpencil.doc.name, "Fixture design");
            assert_eq!(v.openpencil.undo_stack.len(), 1);
        }
    }
    server.abort();
}

#[tokio::test]
async fn openai_tool_loop_updates_the_linked_design() {
    exercise(false, false, false).await;
}
#[tokio::test]
async fn anthropic_tool_loop_updates_an_embedded_design() {
    exercise(true, true, false).await;
}
#[tokio::test]
async fn a_background_reply_does_not_overwrite_newer_edits() {
    exercise(false, false, true).await;
}
