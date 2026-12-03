#[cfg(feature = "jian")]
pub use jian_kit::Density;
#[cfg(feature = "jian")]
pub use jian_platform::{SafeAreaInsets, SizeClass};

#[cfg(not(feature = "jian"))]
pub use fallback::{Density, SafeAreaInsets, SizeClass};

/// Lightweight, API-compatible stand-ins for the `jian-kit` / `jian-platform`
/// layout types, used by headless builds (server, CLI, Docker) that are compiled
/// without the `jian` feature and therefore without the sibling `../jian` repo.
#[cfg(not(feature = "jian"))]
mod fallback {
    /// Adaptive density mode (mirrors `jian_kit::Density`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub enum Density {
        /// Dense desktop spacing.
        Compact,
        /// Balanced desktop/web spacing.
        #[default]
        Default,
        /// Touch-ergonomic spacing (`>= 44px` hit targets).
        Touch,
    }

    /// Safe-area insets in logical points (mirrors `jian_platform::SafeAreaInsets`).
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct SafeAreaInsets {
        pub top: f32,
        pub right: f32,
        pub bottom: f32,
        pub left: f32,
    }

    impl SafeAreaInsets {
        /// Create non-negative sanitized safe-area insets.
        pub fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
            fn sanitize(v: f32) -> f32 {
                if v.is_finite() && v > 0.0 {
                    v
                } else {
                    0.0
                }
            }
            Self {
                top: sanitize(top),
                right: sanitize(right),
                bottom: sanitize(bottom),
                left: sanitize(left),
            }
        }
    }

    /// Responsive viewport size class (mirrors `jian_platform::SizeClass`).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum SizeClass {
        /// Phone / narrow pane (`< 600px`).
        Compact,
        /// Tablet portrait / split window (`600px..1024px`).
        Medium,
        /// Desktop / tablet landscape (`>= 1024px`).
        Expanded,
    }

    impl SizeClass {
        /// Classify a logical viewport width.
        pub fn from_logical_width(width: f32) -> Self {
            if width < 600.0 {
                Self::Compact
            } else if width < 1024.0 {
                Self::Medium
            } else {
                Self::Expanded
            }
        }
    }
}

/// Responsive shell layout mode across Desktop, Tablet, and Mobile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutMode {
    /// Wide desktop / landscape tablet (`>= 1024px`): rail + secondary sidebar + workspace + optional AI copilot.
    Expanded,
    /// Tablet portrait / narrow desktop (`600..1024px`): compact rail + toggleable drawer + main workspace.
    Medium,
    /// Phone / compact mobile (`< 600px`): top bar + single-pane list/detail + bottom 5-tab bar + touch density.
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutProfile {
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub size_class: SizeClass,
    pub mode: LayoutMode,
    pub density: Density,
    pub safe_area: SafeAreaInsets,
}

pub fn compute_layout_profile(
    viewport_width: f32,
    viewport_height: f32,
    safe_area: SafeAreaInsets,
    density_override: Option<Density>,
) -> LayoutProfile {
    let size_class = SizeClass::from_logical_width(viewport_width);
    let mode = match size_class {
        SizeClass::Expanded => LayoutMode::Expanded,
        SizeClass::Medium => LayoutMode::Medium,
        SizeClass::Compact => LayoutMode::Compact,
    };
    let density = density_override.unwrap_or(match mode {
        LayoutMode::Compact => Density::Touch,
        LayoutMode::Medium | LayoutMode::Expanded => Density::Default,
    });
    LayoutProfile {
        viewport_width,
        viewport_height,
        size_class,
        mode,
        density,
        safe_area,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_desktop_tablet_and_mobile() {
        let d = compute_layout_profile(1280.0, 800.0, SafeAreaInsets::default(), None);
        assert_eq!(d.mode, LayoutMode::Expanded);
        assert_eq!(d.density, Density::Default);

        let t = compute_layout_profile(820.0, 1024.0, SafeAreaInsets::default(), None);
        assert_eq!(t.mode, LayoutMode::Medium);
        assert_eq!(t.density, Density::Default);

        let m = compute_layout_profile(390.0, 844.0, SafeAreaInsets::new(47.0, 0.0, 34.0, 0.0), None);
        assert_eq!(m.mode, LayoutMode::Compact);
        assert_eq!(m.density, Density::Touch);
    }
}
