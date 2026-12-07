use jian_kit::{Density, Theme, ThemeMode};
use jian_ui::Color;

/// OpenLark semantic palette matching `apps/web/src/index.css` and `design/tokens/op-variables.css`.
#[derive(Debug, Clone, Copy)]
pub struct OpenLarkTheme {
    pub kit: Theme,
    pub sidebar_bg: Color,
    pub canvas_bg: Color,
    pub surface_card: Color,
    pub surface_subtle: Color,
    pub border_subtle: Color,
    pub hover_bg: Color,
    pub active_bg: Color,
    pub callout_bg: Color,
    pub callout_border: Color,
    pub memory_accent: Color,
    pub memory_soft: Color,
    pub memory_border: Color,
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
                kit.surface_elevated = Color::rgb_u8(247, 248, 250); // #F7F8FA
                kit.surface_hover = Color::rgb_u8(236, 238, 242); // #ECEEF2
                kit.border = Color::rgb_u8(224, 227, 232); // #E0E3E8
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
                    sidebar_bg: Color::rgb_u8(247, 248, 250), // #F7F8FA
                    canvas_bg: Color::WHITE,
                    surface_card: Color::WHITE,
                    surface_subtle: Color::rgb_u8(247, 248, 250), // #F7F8FA
                    border_subtle: Color::rgb_u8(236, 238, 242), // #ECEEF2
                    hover_bg: Color::rgb_u8(236, 238, 242),
                    active_bg: Color::rgb_u8(235, 242, 255), // #EBF2FF
                    callout_bg: Color::rgb_u8(240, 245, 255), // #F0F5FF
                    callout_border: Color::rgb_u8(206, 222, 255), // #CEDEFF
                    memory_accent: Color::rgb_u8(99, 71, 245), // #6347F5
                    memory_soft: Color::rgb_u8(242, 238, 255), // #F2EEFF
                    memory_border: Color::rgb_u8(216, 204, 255), // #D8CCFF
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
                let primary = Color::rgb_u8(64, 128, 255); // #4080FF
                kit.accent = primary;
                kit.accent_hover = Color::rgb_u8(92, 146, 255);
                kit.background = Color::rgb_u8(19, 21, 25); // #131519
                kit.surface = Color::rgb_u8(30, 33, 38); // #1E2126
                kit.surface_elevated = Color::rgb_u8(26, 29, 34); // #1A1D22
                kit.surface_hover = Color::rgb_u8(42, 46, 53); // #2A2E35
                kit.border = Color::rgb_u8(54, 58, 66); // #363A42
                kit.text_primary = Color::rgb_u8(234, 236, 240); // #EAECF0
                kit.text_secondary = Color::rgb_u8(168, 174, 184); // #A8AEB8
                kit.text_muted = Color::rgb_u8(112, 118, 128); // #707680
                kit.radius_sm = 6.0;
                kit.radius_md = 8.0;
                kit.radius_lg = 10.0;

                Self {
                    kit,
                    sidebar_bg: Color::rgb_u8(23, 25, 29), // #17191D
                    canvas_bg: Color::rgb_u8(19, 21, 25), // #131519
                    surface_card: Color::rgb_u8(30, 33, 38), // #1E2126
                    surface_subtle: Color::rgb_u8(26, 29, 34), // #1A1D22
                    border_subtle: Color::rgb_u8(42, 45, 51), // #2A2D33
                    hover_bg: Color::rgb_u8(42, 46, 53),
                    active_bg: Color::rgb_u8(30, 49, 86), // #1E3156
                    callout_bg: Color::rgb_u8(27, 41, 69),
                    callout_border: Color::rgb_u8(54, 84, 140),
                    memory_accent: Color::rgb_u8(154, 130, 255), // #9A82FF
                    memory_soft: Color::rgb_u8(38, 32, 68), // #262044
                    memory_border: Color::rgb_u8(67, 55, 120), // #433778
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
                surface_card: Color::WHITE,
                surface_subtle: Color::rgb_u8(242, 244, 248),
                border_subtle: Color::rgb_u8(216, 220, 228),
                hover_bg: Color::rgb_u8(224, 228, 236),
                active_bg: Color::rgb_u8(212, 226, 255),
                callout_bg: Color::rgb_u8(232, 240, 255),
                callout_border: kit.accent,
                memory_accent: Color::rgb_u8(78, 52, 224),
                memory_soft: Color::rgb_u8(236, 230, 255),
                memory_border: Color::rgb_u8(140, 114, 240),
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
                surface_card: Color::rgb_u8(18, 20, 24),
                surface_subtle: Color::rgb_u8(22, 24, 30),
                border_subtle: Color::rgb_u8(48, 52, 62),
                hover_bg: Color::rgb_u8(36, 36, 48),
                active_bg: Color::rgb_u8(26, 58, 122),
                callout_bg: Color::rgb_u8(20, 32, 58),
                callout_border: kit.accent,
                memory_accent: Color::rgb_u8(178, 158, 255),
                memory_soft: Color::rgb_u8(32, 24, 62),
                memory_border: Color::rgb_u8(124, 102, 228),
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
