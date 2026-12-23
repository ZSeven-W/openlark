//! Lucide outlines for `icon_font` nodes (ISC licence, 24-unit grid).
//!
//! The table is `name <tab> style+viewbox <tab> path`, sorted by name. Names
//! Lucide has since renamed are listed as `old <tab> = <tab> current`.

use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: &str = include_str!("../../assets/lucide-icons.tsv");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpIconPath {
    pub d: &'static str,
    pub viewbox: f32,
    /// Painted as a filled shape instead of a 2-unit outline.
    pub filled: bool,
}

/// Finds an outline by icon family and name. Only the families OP Studio draws
/// from its built-in catalogue are covered; font families return `None`.
pub fn op_icon_path(family: &str, name: &str) -> Option<OpIconPath> {
    if !matches!(
        family.trim().to_ascii_lowercase().as_str(),
        "" | "lucide" | "feather"
    ) {
        return None;
    }
    static INDEX: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        TABLE
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, '\t');
                Some((fields.next()?, (fields.next()?, fields.next()?)))
            })
            .collect()
    });
    let mut entry = *index.get(name.trim())?;
    if entry.0 == "=" {
        entry = *index.get(entry.1)?;
    }
    Some(OpIconPath {
        d: entry.1,
        viewbox: entry.0[1..].parse().ok()?,
        filled: entry.0.starts_with('f'),
    })
}
