//! The fonts that ship with the system must cover every character of the UI.
//!
//! Linux is left out: which fonts it has is up to the distribution.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use std::collections::BTreeSet;
use std::path::Path;

use jian_core::layout::measure::{FontStyleKind, StyledRun};
use jian_text::{FontSystem, ParagraphSpec, TextAlign, TextShaper};

#[test]
fn system_fonts_cover_the_text_of_the_app() {
    let mut used = BTreeSet::new();
    collect_chars(
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../openlark-ui/src/views"
        )),
        &mut used,
    );
    collect_chars(
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../openlark-ui/src/shell.rs"
        )),
        &mut used,
    );
    assert!(used.contains(&'库') && used.contains(&'⌘'));
    for (family, weight) in [("sans-serif", 400), ("sans-serif", 700), ("monospace", 400)] {
        let missing = missing(&used, family, weight);
        assert!(missing.is_empty(), "{family} {weight}: {missing:?}");
    }
}

/// Adds the non-ASCII characters of the Rust files at `path`.
fn collect_chars(path: &Path, chars: &mut BTreeSet<char>) {
    if path.is_dir() {
        for entry in std::fs::read_dir(path).unwrap() {
            collect_chars(&entry.unwrap().path(), chars);
        }
    } else if path.extension().is_some_and(|ext| ext == "rs") {
        let source = std::fs::read_to_string(path).unwrap();
        // Variation selectors only change the look of the character before them.
        let visible = |c: &char| {
            !c.is_ascii() && !matches!(c, '\u{200b}'..='\u{200d}' | '\u{fe0f}' | '\u{feff}')
        };
        chars.extend(source.chars().filter(visible));
    }
}

/// The characters that would be painted as an empty box.
fn missing(chars: &BTreeSet<char>, family: &str, weight: u16) -> String {
    let mut fonts = FontSystem::new();
    let mut shaper = TextShaper::new();
    let mut is_missing = |c: &char| {
        let text = c.to_string();
        let run = StyledRun {
            text: &text,
            font_family: Some(family),
            font_size: 14.0,
            font_weight: weight,
            font_style: FontStyleKind::Normal,
            letter_spacing: 0.0,
        };
        let layout = shaper.shape(
            &mut fonts,
            &ParagraphSpec {
                runs: &[run],
                line_height: 0.0,
                max_width: None,
                align: TextAlign::Start,
                quantize: false,
            },
        );
        let mut runs = layout.lines().iter().flat_map(|line| &line.runs);
        runs.any(|run| run.glyphs.iter().any(|glyph| glyph.id == 0))
    };
    chars.iter().copied().filter(|c| is_missing(c)).collect()
}
