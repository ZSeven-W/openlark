//! The global settings dialog and editor shortcuts must share one editable session.
use jian_kit::ThemeMode;
use jian_ui::{ElementId, Entity, Modifiers, TestAppContext};
use openlark_core::model::NavModule;
use openlark_core::openpencil::OpTemplateKind;
use openlark_ui::views::op_harness::presets::{
    BuiltinAgentKind, BuiltinAgentPresetKey, BUILTIN_AGENT_PRESETS,
};
use openlark_ui::{views::settings::SettingsPage, OpenLarkAppView};

fn mount(w: f32, h: f32) -> (TestAppContext, Entity<OpenLarkAppView>) {
    let mut cx = TestAppContext::new(w, h);
    cx.bind_keys(OpenLarkAppView::default_keybindings());
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);
    cx.render_frame().unwrap();
    (cx, view)
}
fn click(cx: &mut TestAppContext, id: impl Into<ElementId>) {
    let id = id.into();
    let rect = cx
        .window
        .element_bounds(&id)
        .unwrap_or_else(|| panic!("missing {id:?}"));
    let pt = rect.origin + rect.size * 0.5;
    assert!(cx.click(pt.x, pt.y), "click {id:?} at {pt:?}");
    cx.render_frame().unwrap();
}

#[test]
fn sidebar_and_studio_share_settings_without_moving_the_design() {
    let (mut cx, view) = mount(1252.0, 815.0);
    click(&mut cx, "sb-settings-btn");
    assert_eq!(
        view.read(&cx.app)
            .admin_extras
            .settings
            .as_ref()
            .unwrap()
            .page,
        SettingsPage::General
    );
    click(&mut cx, "settings-dark");
    assert_eq!(view.read(&cx.app).theme_mode, ThemeMode::Dark);
    click(&mut cx, "settings-light");
    click(&mut cx, "settings-nav-account");
    assert!(cx
        .window
        .element_bounds(&"account-security-modal".into())
        .is_some());
    click(&mut cx, "settings-nav-connection");
    assert!(cx.window.element_bounds(&"srv-url-input".into()).is_some());
    click(&mut cx, "settings-nav-ai");
    let modal = cx.window.element_bounds(&"settings-dialog".into()).unwrap();
    click(&mut cx, "op-harness-model");
    assert!(cx.key_down("a", Modifiers::META));
    assert!(cx.key_down("local-design", Modifiers::empty()));
    assert!(cx
        .window
        .element_bounds(&"settings-temperature".into())
        .is_none());
    assert!(cx.window.element_bounds(&"op-harness-sys".into()).is_none());
    click(&mut cx, "settings-nav-general");
    click(&mut cx, "settings-nav-ai");
    click(&mut cx, "op-harness-save");
    let config = &view.read(&cx.app).openpencil.harness;
    assert_eq!(config.model, "local-design");
    assert!(view.read(&cx.app).admin_extras.settings.is_none());
    view.update(&mut cx.app, |v, c| {
        v.switch_module(NavModule::Design);
        c.notify();
    });
    let before = cx.render_frame().unwrap();
    click(&mut cx, "op-studio-harness-cfg-link");
    let settings = cx.render_frame().unwrap();
    assert_eq!(settings.bounds("settings-dialog"), Some(modal));
    assert_eq!(
        before.bounds("op-studio-canvas-area"),
        settings.bounds("op-studio-canvas-area")
    );
    assert!(settings.bounds("op-builtin-harness-modal").is_none());
    assert!(settings.bounds("settings-ai-design").is_some());
    click(&mut cx, "settings-ai-reset");
    click(&mut cx, "settings-cancel");
    let cfg = &view.read(&cx.app).openpencil.harness;
    assert_eq!(cfg.model, "local-design");
}

#[test]
fn provider_picker_uses_op_presets_and_cancel_drops_the_draft() {
    let (mut cx, view) = mount(1252.0, 815.0);
    let original = view.read(&cx.app).openpencil.harness.clone();
    view.update(&mut cx.app, |v, c| {
        v.open_settings(SettingsPage::AiDesign, c)
    });
    cx.render_frame().unwrap();
    click(&mut cx, "op-provider-picker");
    let idx = BUILTIN_AGENT_PRESETS
        .iter()
        .position(|p| p.key == BuiltinAgentPresetKey::DeepSeek)
        .unwrap();
    click(&mut cx, ("harness-provider", idx));
    click(&mut cx, ("op-protocol", 1usize));
    assert_eq!(view.read(&cx.app).openpencil.harness, original);
    click(&mut cx, "op-harness-save");
    let saved = view.read(&cx.app).openpencil.harness.clone();
    assert_eq!(saved.kind, BuiltinAgentKind::Anthropic);
    assert_eq!(saved.preset, BuiltinAgentPresetKey::DeepSeek);
    assert_eq!(
        saved.api_base_url,
        BUILTIN_AGENT_PRESETS[idx].alt_base_url.unwrap()
    );
    assert_eq!(saved.model, BUILTIN_AGENT_PRESETS[idx].model);
    assert!(!saved.ready());
    click(&mut cx, "sb-settings-btn");
    click(&mut cx, "settings-nav-ai");
    click(&mut cx, "op-provider-picker");
    click(&mut cx, ("harness-provider", 0usize));
    assert!(cx.key_down("escape", Modifiers::empty()));
    assert!(view.read(&cx.app).admin_extras.settings.is_none());
    assert_eq!(view.read(&cx.app).openpencil.harness, saved);
}

#[test]
fn embedded_settings_do_not_leave_the_document_and_small_screens_scroll() {
    let (mut cx, view) = mount(1252.0, 815.0);
    let idx = view.update(&mut cx.app, |v, c| {
        v.switch_module(NavModule::Doc);
        v.doc_blocks.clear();
        let bid = v.insert_openpencil_block(Some(OpTemplateKind::UiCard), false, c);
        v.openpencil
            .embed_blocks
            .get_mut(&bid)
            .unwrap()
            .harness_bar_open = true;
        c.notify();
        v.doc_blocks.iter().position(|b| b.id == bid).unwrap()
    });
    cx.render_frame().unwrap();
    click(&mut cx, ("op-blk-harness-cfg", idx));
    assert_eq!(view.read(&cx.app).active_module, NavModule::Doc);
    assert!(cx
        .window
        .element_bounds(&"settings-ai-design".into())
        .is_some());
    cx.window.resize(320., 620., 1.);
    let frame = cx.render_frame().unwrap();
    let vp = frame.bounds("settings-scroll").unwrap();
    let button = frame.bounds("op-harness-save").unwrap();
    assert!(button.origin.y + button.size.y <= 620.);
    assert!(cx.scroll(vp.origin.x + 8., vp.origin.y + 20., 0., -400.));
    let scrolled = cx.render_frame().unwrap();
    let prompt = scrolled.bounds("op-harness-key").unwrap();
    assert!(prompt.origin.y + prompt.size.y <= vp.origin.y + vp.size.y);
    assert_eq!(scrolled.bounds("op-harness-save"), Some(button));
    click(&mut cx, "settings-close");
    assert_eq!(view.read(&cx.app).active_module, NavModule::Doc);
}
