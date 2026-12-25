use jian_ui::{Entity, WgpuWindowHost};
use openlark_ui::{i18n::Locale, OpenLarkAppView};

#[derive(Default)]
pub struct Preference {
    editor: Option<Entity<OpenLarkAppView>>,
    locale: Option<Locale>,
}
impl Preference {
    pub fn poll(
        &mut self,
        host: &mut WgpuWindowHost,
        view: Option<&Entity<OpenLarkAppView>>,
    ) -> bool {
        let Some(v) = view else {
            self.editor = None;
            return false;
        };
        if self
            .editor
            .as_ref()
            .is_none_or(|old| old.entity_id() != v.entity_id())
        {
            self.editor = Some(v.clone());
            let lang = self.locale.unwrap_or_else(|| {
                std::env::home_dir()
                    .and_then(|h| std::fs::read_to_string(h.join(".openlark/ui-language")).ok())
                    .as_deref()
                    .and_then(Locale::from_code)
                    .unwrap_or_default()
            });
            self.locale = Some(lang);
            host.update_entity(v, |v, cx| {
                v.admin_extras.locale = lang;
                cx.notify()
            });
            return true;
        }
        let lang = host.read_entity(v, |v| v.admin_extras.locale);
        if self.locale != Some(lang) {
            self.locale = Some(lang);
            if let Some(home) = std::env::home_dir() {
                let dir = home.join(".openlark");
                if std::fs::create_dir_all(&dir).is_ok() {
                    let _ = std::fs::write(dir.join("ui-language"), lang.code());
                }
            }
        }
        false
    }
}
