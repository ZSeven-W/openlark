//! GPU smoke test. Opt in on a graphics-enabled test host.
use jian_ui::WgpuWindowHost;
use openlark_ui::{i18n::Locale, views::settings::SettingsPage, OpenLarkAppView};

#[test]
#[ignore = "requires a GPU surface for a visual check"]
fn hosted_settings_render() {
    let mut host = WgpuWindowHost::new_offscreen(1240, 800, 1.).unwrap();
    let snapshot = openlark_core::hosted::workspace(None, "Lin".into(), "2026-01-02".into());
    let view = OpenLarkAppView::spawn_initial(
        host.app_mut(),
        Some("https://ol.zseven.cn".into()),
        Some(snapshot),
    );
    host.mount_root_view(&view);
    for (label, page, lang) in [
        ("desktop-account", SettingsPage::Account, Locale::ZhCn),
        ("desktop-general", SettingsPage::General, Locale::ZhCn),
        ("desktop-languages", SettingsPage::General, Locale::ZhCn),
        ("desktop-ja", SettingsPage::General, Locale::Ja),
        ("desktop-de", SettingsPage::Account, Locale::De),
        ("desktop-transfer", SettingsPage::Account, Locale::ZhCn),
    ] {
        host.update_entity(&view, |v, cx| {
            v.admin_extras.locale = lang;
            v.live_sync_status = "已同步".into();
            v.hosted.used = 186 * 1024 * 1024;
            v.hosted.limit = 1073741824;
            v.open_settings(page, cx);
        });
        host.render_offscreen_rgba8().unwrap();
        if matches!(label, "desktop-languages" | "desktop-transfer") {
            let id = if label == "desktop-languages" {
                "language-picker"
            } else {
                "account-migration"
            };
            let rect = host.window().element_bounds(&id.into()).unwrap();
            let point = rect.origin + rect.size * 0.5;
            let mods = jian_ui::Modifiers::empty();
            host.mouse_move(point, mods);
            host.mouse_down(point, jian_ui::MouseButton::Left, mods, 1);
            host.mouse_up(point, jian_ui::MouseButton::Left, mods);
        }
        let (_, pixels) = host.render_offscreen_rgba8().unwrap();
        assert!(host
            .window()
            .element_bounds(&"native-sign-out".into())
            .is_some());
        if let Some(dir) = std::env::var_os("OPENLARK_SHOTS") {
            let output =
                std::fs::File::create(std::path::Path::new(&dir).join(format!("{label}.png")))
                    .unwrap();
            let mut png = png::Encoder::new(output, 1240, 800);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
}
