//! Stand-ins for fonts a design asks for that are not installed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    static FAMILIES: RefCell<HashMap<String, Rc<str>>> = RefCell::new(HashMap::new());
}

/// `family` if it is installed, otherwise a generic of the same style.
///
/// Naming the generic matters for bold text: with an unknown family the
/// renderer smears the regular face instead of using a real bold one. Layout
/// and painting both go through here so their widths agree.
pub fn available_family(family: &str) -> Rc<str> {
    FAMILIES.with(|families| {
        if let Some(known) = families.borrow().get(family) {
            return Rc::clone(known);
        }
        let resolved: Rc<str> = if is_installed(family) {
            family.into()
        } else {
            generic_family(family).into()
        };
        families
            .borrow_mut()
            .insert(family.to_string(), Rc::clone(&resolved));
        resolved
    })
}

/// Fonts can be added while running, for example by a web host.
pub fn forget_families() {
    FAMILIES.with(|families| families.borrow_mut().clear());
}

fn is_installed(family: &str) -> bool {
    use jian_text::font_stack::{parse_font_family_stack, FontFamilyItem};
    let items = parse_font_family_stack(Some(family));
    items
        .iter()
        .any(|item| matches!(item, FontFamilyItem::Generic(_)))
        || super::layout::with_fonts(|fonts| {
            jian_text::font_stack::concrete_family_candidates(Some(family))
                .iter()
                .any(|name| fonts.has_family(name))
        })
}

fn generic_family(family: &str) -> &'static str {
    let name = family.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if has(&["mono", "code", "courier", "consol", "menlo"]) {
        "monospace"
    } else if !has(&["sans"])
        && has(&[
            "serif", "garamond", "playfair", "georgia", "times", "song", "ming", "宋", "明",
        ])
    {
        "serif"
    } else {
        "sans-serif"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fonts_fall_back_to_the_same_style() {
        for (family, generic) in [
            ("Space Mono", "monospace"),
            ("Cormorant Garamond", "serif"),
            ("Noto Serif SC", "serif"),
            ("Noto Sans SC", "sans-serif"),
            ("", "sans-serif"),
        ] {
            assert_eq!(generic_family(family), generic, "{family}");
        }
        assert_eq!(&*available_family("sans-serif"), "sans-serif");
        assert_eq!(&*available_family("No Such Font Anywhere"), "sans-serif");
    }
}
