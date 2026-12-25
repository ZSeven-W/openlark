use std::collections::HashMap;
use std::sync::OnceLock;

macro_rules! locales {
    ($(($variant:ident,$tag:literal,$label:literal)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum Locale {
            #[default]
            ZhCn, EnUs, $($variant),+
        }
        impl Locale {
            pub const ALL: [Self;18] = [Self::ZhCn,Self::EnUs,$(Self::$variant),+];
            pub fn code(self)->&'static str{
                match self { Self::ZhCn=>"zh-CN",Self::EnUs=>"en-US",$(Self::$variant=>$tag),+ }
            }
            pub fn display_name(self)->&'static str{
                match self{ Self::ZhCn=>"简体中文",Self::EnUs=>"English",$(Self::$variant=>$label),+ }
            }
            pub fn text(self,zh:&'static str,en:&'static str)->&'static str{
                match self{
                    Self::ZhCn=>zh,Self::EnUs=>en,
                    $(Self::$variant=>{
                        static DICT:OnceLock<HashMap<String,String>>=OnceLock::new();
                        DICT.get_or_init(||serde_json::from_str(include_str!(concat!($tag,".json"))).expect("UI language catalog"))
                            .get(en).map(String::as_str).unwrap_or(en)
                    }),+
                }
            }
        }
    };
}
locales!(
    (ZhTw, "zh-TW", "繁體中文"),
    (Ja, "ja", "日本語"),
    (Ko, "ko", "한국어"),
    (Fr, "fr", "Français"),
    (Es, "es", "Español"),
    (De, "de", "Deutsch"),
    (Pt, "pt", "Português"),
    (It, "it", "Italiano"),
    (Nl, "nl", "Nederlands"),
    (Pl, "pl", "Polski"),
    (Ru, "ru", "Русский"),
    (Hi, "hi", "हिन्दी"),
    (Tr, "tr", "Türkçe"),
    (Th, "th", "ไทย"),
    (Vi, "vi", "Tiếng Việt"),
    (Id, "id", "Bahasa Indonesia"),
);
impl Locale {
    pub fn from_code(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(value.trim()))
    }
    pub fn toggle(self) -> Self {
        match self {
            Self::EnUs => Self::ZhCn,
            _ => Self::EnUs,
        }
    }
    pub fn switch_label(self) -> &'static str {
        match self {
            Self::ZhCn => "中 / EN",
            Self::EnUs => "EN / 中",
            Self::ZhTw => "繁 / EN",
            _ => self.code(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;
    #[test]
    fn all_language_catalogs_are_loadable() {
        let mut codes = std::collections::HashSet::new();
        for l in Locale::ALL {
            assert!(codes.insert(l.code()));
            assert_eq!(Locale::from_code(l.code()), Some(l));
            for k in super::super::all_translation_keys() {
                assert!(!super::super::t(l, k).trim().is_empty())
            }
            if l != Locale::EnUs {
                assert_ne!(l.text("设置", "Settings"), "Settings")
            }
        }
        assert_eq!(codes.len(), 18);
        assert!(Locale::from_code("../bad").is_none());
    }
}
