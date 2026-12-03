use jian_kit::{Density, Theme, ThemeMode};
use jian_ui::Color;

/// OpenLark semantic palette matching `apps/web/src/index.css` and `design/tokens/op-variables.css`.
#[derive(Debug, Clone, Copy)]
pub struct OpenLarkTheme {
    pub kit: Theme,
    pub sidebar_bg: Color,
    pub canvas_bg: Color,
    pub hover_bg: Color,
    pub active_bg: Color,
    pub callout_bg: Color,
    pub callout_border: Color,
    pub peer_1: Color,
    pub peer_2: Color,
    pub peer_3: Color,
    pub status_done_bg: Color,
    pub status_done_fg: Color,
    pub status_todo_bg: Color,
    pub status_todo_fg: Color,
    pub status_prog_bg: Color,
    pub status_prog_fg: Color,
    pub status_rev_bg: Color,
    pub status_rev_fg: Color,
}

impl OpenLarkTheme {
    pub fn resolve(mode: ThemeMode, density: Density) -> Self {
        let mut kit = Theme::new(mode, density);
        let peer_1 = Color::rgb_u8(245, 74, 69);  // #F54A45
        let peer_2 = Color::rgb_u8(0, 180, 42);   // #00B42A
        let peer_3 = Color::rgb_u8(255, 136, 0);  // #FF8800

        match mode {
            ThemeMode::Light => {
                let primary = Color::rgb_u8(20, 86, 240); // #1456F0
                kit.accent = primary;
                kit.accent_hover = Color::rgb_u8(15, 74, 209); // #0F4AD1
                kit.background = Color::WHITE; // #FFFFFF canvas
                kit.surface = Color::WHITE;
                kit.surface_elevated = Color::rgb_u8(245, 246, 247); // #F5F6F7
                kit.surface_hover = Color::rgb_u8(235, 236, 237); // #EBECED
                kit.border = Color::rgb_u8(222, 224, 227); // #DEE0E3
                kit.border_strong = Color::rgb_u8(192, 196, 204);
                kit.text_primary = Color::rgb_u8(31, 35, 41); // #1F2329
                kit.text_secondary = Color::rgb_u8(100, 106, 115); // #646A73
                kit.text_muted = Color::rgb_u8(143, 149, 158); // #8F959E
                kit.success = peer_2;
                kit.destructive = peer_1;
                kit.radius_sm = 6.0;
                kit.radius_md = 8.0;
                kit.radius_lg = 10.0;

                Self {
                    kit,
                    sidebar_bg: Color::rgb_u8(245, 246, 247), // #F5F6F7
                    canvas_bg: Color::WHITE,
                    hover_bg: Color::rgb_u8(235, 236, 237),
                    active_bg: Color::rgb_u8(225, 234, 255), // #E1EAFF
                    callout_bg: Color::rgb_u8(238, 244, 255), // #EEF4FF
                    callout_border: Color::rgb_u8(199, 216, 255), // #C7D8FF
                    peer_1,
                    peer_2,
                    peer_3,
                    status_done_bg: Color::rgb_u8(227, 249, 229),
                    status_done_fg: Color::rgb_u8(0, 148, 36),
                    status_todo_bg: Color::rgb_u8(242, 243, 245),
                    status_todo_fg: Color::rgb_u8(100, 106, 115),
                    status_prog_bg: Color::rgb_u8(225, 234, 255),
                    status_prog_fg: primary,
                    status_rev_bg: Color::rgb_u8(255, 243, 224),
                    status_rev_fg: Color::rgb_u8(204, 108, 0),
                }
            }
            ThemeMode::Dark => {
                let primary = Color::rgb_u8(51, 112, 255); // #3370FF
                kit.accent = primary;
                kit.accent_hover = Color::rgb_u8(76, 125, 255);
                kit.background = Color::rgb_u8(20, 22, 25); // #141619
                kit.surface = Color::rgb_u8(35, 38, 42); // #23262A
                kit.surface_elevated = Color::rgb_u8(26, 28, 31); // #1A1C1F
                kit.surface_hover = Color::rgb_u8(42, 46, 49); // #2A2E31
                kit.border = Color::rgb_u8(60, 64, 67); // #3C4043
                kit.text_primary = Color::rgb_u8(232, 234, 237); // #E8EAED
                kit.text_secondary = Color::rgb_u8(168, 173, 179); // #A8ADB3
                kit.text_muted = Color::rgb_u8(111, 116, 121); // #6F7479
                kit.radius_sm = 6.0;
                kit.radius_md = 8.0;
                kit.radius_lg = 10.0;

                Self {
                    kit,
                    sidebar_bg: Color::rgb_u8(26, 28, 31),
                    canvas_bg: Color::rgb_u8(20, 22, 25),
                    hover_bg: Color::rgb_u8(42, 46, 49),
                    active_bg: Color::rgb_u8(29, 52, 97), // #1D3461
                    callout_bg: Color::rgb_u8(29, 43, 71),
                    callout_border: Color::rgb_u8(54, 84, 140),
                    peer_1,
                    peer_2,
                    peer_3,
                    status_done_bg: Color::rgb_u8(22, 68, 36),
                    status_done_fg: Color::rgb_u8(118, 232, 146),
                    status_todo_bg: Color::rgb_u8(45, 48, 54),
                    status_todo_fg: Color::rgb_u8(186, 192, 200),
                    status_prog_bg: Color::rgb_u8(29, 52, 97),
                    status_prog_fg: Color::rgb_u8(130, 176, 255),
                    status_rev_bg: Color::rgb_u8(76, 52, 18),
                    status_rev_fg: Color::rgb_u8(255, 196, 102),
                }
            }
            ThemeMode::HighContrastLight => Self {
                kit,
                sidebar_bg: Color::rgb_u8(245, 246, 247),
                canvas_bg: Color::WHITE,
                hover_bg: Color::rgb_u8(224, 228, 236),
                active_bg: Color::rgb_u8(212, 226, 255),
                callout_bg: Color::rgb_u8(232, 240, 255),
                callout_border: kit.accent,
                peer_1,
                peer_2,
                peer_3,
                status_done_bg: Color::rgb_u8(216, 246, 220),
                status_done_fg: Color::rgb_u8(0, 96, 40),
                status_todo_bg: Color::rgb_u8(232, 234, 238),
                status_todo_fg: Color::BLACK,
                status_prog_bg: Color::rgb_u8(212, 226, 255),
                status_prog_fg: kit.accent,
                status_rev_bg: Color::rgb_u8(255, 238, 204),
                status_rev_fg: Color::rgb_u8(118, 66, 0),
            },
            ThemeMode::HighContrastDark => Self {
                kit,
                sidebar_bg: Color::rgb_u8(12, 12, 16),
                canvas_bg: Color::BLACK,
                hover_bg: Color::rgb_u8(36, 36, 48),
                active_bg: Color::rgb_u8(26, 58, 122),
                callout_bg: Color::rgb_u8(20, 32, 58),
                callout_border: kit.accent,
                peer_1,
                peer_2,
                peer_3,
                status_done_bg: Color::rgb_u8(14, 58, 28),
                status_done_fg: kit.success,
                status_todo_bg: Color::rgb_u8(36, 36, 48),
                status_todo_fg: Color::WHITE,
                status_prog_bg: Color::rgb_u8(26, 58, 122),
                status_prog_fg: kit.accent,
                status_rev_bg: Color::rgb_u8(70, 44, 12),
                status_rev_fg: kit.warning,
            },
        }
    }
}
