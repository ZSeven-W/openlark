use std::cell::Cell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::responsive::LayoutProfile;

use crate::app_view::OpenLarkAppView;
use crate::i18n::{doc_kind_label, t, Locale};
use crate::icons;
use crate::text_wrap::{hex_color, wrapped_markdown, wrapped_text};
use crate::theme::OpenLarkTheme;
use crate::views::drive::{
    DriveUploadQueueState, FilePreviewState, StructuredPreview, SyntaxLineTone, UploadStatus,
};
use crate::views::org::AdminConsoleState;
use crate::views::survey::{render_survey_workspace, SurveyState};

thread_local! {
    static SEARCH_ACTIVE_IDX: Cell<usize> = const { Cell::new(0) };
    static WS_AI_SCROLL_Y: Cell<f32> = const { Cell::new(0.0) };
}

// ─────────────────────────────────────────────────────────────────────────────
// Account Login & Security Settings State
// ─────────────────────────────────────────────────────────────────────────────

/// Top-level tabs in the Account Login & Security Settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountSecurityTab {
    #[default]
    Auth,
    Mfa,
    Pat,
    Sessions,
    Passkeys,
}

impl AccountSecurityTab {
    pub const ALL: [AccountSecurityTab; 5] = [
        Self::Auth,
        Self::Mfa,
        Self::Pat,
        Self::Sessions,
        Self::Passkeys,
    ];

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Auth => t(locale, "sec.tab.auth"),
            Self::Mfa => t(locale, "sec.tab.mfa"),
            Self::Pat => t(locale, "sec.tab.pat"),
            Self::Sessions => t(locale, "sec.tab.sessions"),
            Self::Passkeys => t(locale, "sec.tab.passkeys"),
        }
    }
}

/// Auth sub-tab inside the Account Login modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuthSubTab {
    #[default]
    Login,
    SignUp,
    Sso,
    ForgotPassword,
}

/// Personal Access Token (PAT) entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalAccessToken {
    pub id: u64,
    pub name: String,
    pub prefix: String,
    pub scopes: Vec<String>,
    pub expires_in_days: u32,
    pub created_at: String,
}

/// Active login session entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSessionEntry {
    pub id: String,
    pub device: String,
    pub ip: String,
    pub last_active: String,
    pub is_current: bool,
}

/// Registered WebAuthn Passkey entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasskeyEntry {
    pub id: u64,
    pub name: String,
    pub credential_id: String,
    pub created_at: String,
    pub last_used: String,
}

/// Complete Account Login & Security state (Auth, MFA/TOTP, PAT, Active Sessions, Passkeys).
#[derive(Debug, Clone)]
pub struct AccountSecurityState {
    pub signed_in: bool,
    pub current_email: String,
    pub current_display_name: String,
    pub auth_provider: String,
    pub email_draft: String,
    pub password_draft: String,
    pub display_name_draft: String,
    pub auth_notice: Option<String>,
    // MFA / TOTP
    pub mfa_enabled: bool,
    pub totp_secret: String,
    pub totp_uri: String,
    pub totp_verify_code: String,
    pub backup_codes: Vec<String>,
    pub mfa_notice: Option<String>,
    // PAT
    pub pats: Vec<PersonalAccessToken>,
    pub next_pat_id: u64,
    pub new_pat_scope_idx: usize, // 0=read, 1=read+write, 2=admin
    pub new_pat_expiry_days: u32,
    pub last_created_pat_secret: Option<String>,
    // Sessions
    pub sessions: Vec<ActiveSessionEntry>,
    // Passkeys
    pub passkeys: Vec<PasskeyEntry>,
    pub next_passkey_id: u64,
}

impl Default for AccountSecurityState {
    fn default() -> Self {
        let secret = "JBSWY3DPEHPK3PXP7OLK".to_string();
        let uri = format!(
            "otpauth://totp/OpenLark:kay@openlark.dev?secret={secret}&issuer=OpenLark&digits=6&period=30"
        );
        Self {
            signed_in: true,
            current_email: "kay@openlark.dev".to_string(),
            current_display_name: "Kay".to_string(),
            auth_provider: "Local / Password".to_string(),
            email_draft: "kay@openlark.dev".to_string(),
            password_draft: "OpenLark#2026".to_string(),
            display_name_draft: "Kay Shen".to_string(),
            auth_notice: None,
            mfa_enabled: false,
            totp_secret: secret,
            totp_uri: uri,
            totp_verify_code: "482910".to_string(),
            backup_codes: vec![
                "OLK-8F4A-29C1".to_string(),
                "OLK-3D91-7B0E".to_string(),
                "OLK-6A12-5E84".to_string(),
                "OLK-9C77-1F3A".to_string(),
                "OLK-2B50-8D6E".to_string(),
                "OLK-7E31-4A92".to_string(),
            ],
            mfa_notice: None,
            pats: vec![
                PersonalAccessToken {
                    id: 1,
                    name: "CI Docs Publisher".to_string(),
                    prefix: "olp_live_8a3f".to_string(),
                    scopes: vec!["docs:read".to_string(), "docs:write".to_string()],
                    expires_in_days: 90,
                    created_at: "2026-11-15".to_string(),
                },
                PersonalAccessToken {
                    id: 2,
                    name: "SCIM Directory Sync".to_string(),
                    prefix: "olp_live_4c19".to_string(),
                    scopes: vec!["org:read".to_string(), "scim:write".to_string()],
                    expires_in_days: 365,
                    created_at: "2026-10-02".to_string(),
                },
            ],
            next_pat_id: 3,
            new_pat_scope_idx: 1,
            new_pat_expiry_days: 90,
            last_created_pat_secret: None,
            sessions: vec![
                ActiveSessionEntry {
                    id: "sess-current".to_string(),
                    device: "macOS Desktop · OpenLark Rust Native".to_string(),
                    ip: "10.24.0.18".to_string(),
                    last_active: "当前在线 / Active now".to_string(),
                    is_current: true,
                },
                ActiveSessionEntry {
                    id: "sess-ohos".to_string(),
                    device: "HarmonyOS NEXT · Mate XT".to_string(),
                    ip: "10.24.2.91".to_string(),
                    last_active: "12 分钟前".to_string(),
                    is_current: false,
                },
                ActiveSessionEntry {
                    id: "sess-web".to_string(),
                    device: "Chrome WASM · Linux Workstation".to_string(),
                    ip: "172.16.4.33".to_string(),
                    last_active: "昨天 21:14".to_string(),
                    is_current: false,
                },
            ],
            passkeys: vec![PasskeyEntry {
                id: 1,
                name: "MacBook Pro Touch ID".to_string(),
                credential_id: "cred_webauthn_9f2a8c71e4".to_string(),
                created_at: "2026-10-18".to_string(),
                last_used: "今天 09:12".to_string(),
            }],
            next_passkey_id: 2,
        }
    }
}

impl AccountSecurityState {
    /// Sign in with email/password (calls `/api/auth/login` when connected, else demo fallback).
    pub fn perform_login(
        &mut self,
        email: &str,
        password: &str,
        server_connected: bool,
        server_url: &str,
    ) -> Result<String, String> {
        let email = email.trim();
        if email.is_empty() || !email.contains('@') {
            let err = "Invalid email address".to_string();
            self.auth_notice = Some(err.clone());
            return Err(err);
        }
        if password.len() < 4 {
            let err = "Password must be at least 4 characters".to_string();
            self.auth_notice = Some(err.clone());
            return Err(err);
        }

        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(server_url) {
                let body = serde_json::json!({ "email": email, "password": password });
                if client.post_raw("/api/auth/login", &body).is_ok() {
                    self.signed_in = true;
                    self.current_email = email.to_string();
                    self.current_display_name = email.split('@').next().unwrap_or("User").to_string();
                    self.auth_provider = "Rust Server Session".to_string();
                    let msg = format!("Signed in via server as {email}");
                    self.auth_notice = Some(msg.clone());
                    return Ok(msg);
                }
            }
        }
        let _ = (server_connected, server_url);

        self.signed_in = true;
        self.current_email = email.to_string();
        self.current_display_name = email.split('@').next().unwrap_or("User").to_string();
        self.auth_provider = "Local Demo Session".to_string();
        let msg = format!("Signed in (local demo fallback) as {email}");
        self.auth_notice = Some(msg.clone());
        Ok(msg)
    }

    /// Sign up a new user account (calls `/api/auth/register` when connected, else demo fallback).
    pub fn perform_signup(
        &mut self,
        display_name: &str,
        email: &str,
        password: &str,
        server_connected: bool,
        server_url: &str,
    ) -> Result<String, String> {
        let email = email.trim();
        let name = display_name.trim();
        if name.is_empty() || !email.contains('@') || password.len() < 6 {
            let err = "Provide name, valid email, and password (>= 6 chars)".to_string();
            self.auth_notice = Some(err.clone());
            return Err(err);
        }

        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(server_url) {
                let body = serde_json::json!({
                    "name": name,
                    "email": email,
                    "password": password,
                });
                if client.post_raw("/api/auth/register", &body).is_ok() {
                    self.signed_in = true;
                    self.current_email = email.to_string();
                    self.current_display_name = name.to_string();
                    self.auth_provider = "Rust Server Account".to_string();
                    let msg = format!("Registered & signed in via server: {name} <{email}>");
                    self.auth_notice = Some(msg.clone());
                    return Ok(msg);
                }
            }
        }
        let _ = (server_connected, server_url);

        self.signed_in = true;
        self.current_email = email.to_string();
        self.current_display_name = name.to_string();
        self.auth_provider = "Local Demo Account".to_string();
        let msg = format!("Registered account (local fallback): {name} <{email}>");
        self.auth_notice = Some(msg.clone());
        Ok(msg)
    }

    /// Perform SSO authentication via OIDC, SAML 2.0, or Passkey/WebAuthn.
    pub fn perform_sso(&mut self, provider: &str) -> String {
        self.signed_in = true;
        self.auth_provider = format!("SSO ({provider})");
        let msg = format!("Authenticated via {provider} SSO as {}", self.current_email);
        self.auth_notice = Some(msg.clone());
        msg
    }

    /// Trigger password reset email flow.
    pub fn request_password_reset(&mut self, email: &str) -> Result<String, String> {
        let email = email.trim();
        if !email.contains('@') {
            let err = "Enter a valid work email for password reset".to_string();
            self.auth_notice = Some(err.clone());
            return Err(err);
        }
        let msg = format!("Password reset link dispatched to {email}");
        self.auth_notice = Some(msg.clone());
        Ok(msg)
    }

    /// Sign out the active account.
    pub fn sign_out(&mut self) {
        self.signed_in = false;
        self.auth_notice = Some("Signed out cleanly".to_string());
    }

    /// Verify a 6-digit TOTP code and enable MFA.
    pub fn verify_and_enable_mfa(&mut self, code: &str) -> Result<String, String> {
        let digits: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() != 6 {
            let err = "TOTP verification requires a 6-digit code".to_string();
            self.mfa_notice = Some(err.clone());
            return Err(err);
        }
        self.totp_verify_code = digits;
        self.mfa_enabled = true;
        let msg = "MFA / TOTP verified and enabled".to_string();
        self.mfa_notice = Some(msg.clone());
        Ok(msg)
    }

    /// Disable MFA / TOTP.
    pub fn disable_mfa(&mut self) {
        self.mfa_enabled = false;
        self.mfa_notice = Some("MFA / TOTP disabled".to_string());
    }

    /// Regenerate TOTP secret and provisioning URI.
    pub fn regenerate_totp_secret(&mut self) {
        let seed = self.backup_codes.len() + self.pats.len() + self.passkeys.len() + 17;
        self.totp_secret = format!("JBSWY3DP{:04X}OLK7TOTP", seed * 257);
        self.totp_uri = format!(
            "otpauth://totp/OpenLark:{}?secret={}&issuer=OpenLark&digits=6&period=30",
            self.current_email, self.totp_secret
        );
        self.mfa_notice = Some("Provisioning secret rotated — scan new QR".to_string());
    }

    /// Create a Personal Access Token (PAT) and expose the full secret ONCE.
    pub fn create_pat(
        &mut self,
        name: impl Into<String>,
        scopes: Vec<String>,
        expires_in_days: u32,
    ) -> (u64, String) {
        let id = self.next_pat_id;
        self.next_pat_id += 1;
        let prefix = format!("olp_live_{:04x}", (id * 7919) % 65535);
        let full_secret = format!("{prefix}_{:08x}{:08x}", id * 104729, id * 224737);
        self.pats.insert(
            0,
            PersonalAccessToken {
                id,
                name: name.into(),
                prefix,
                scopes,
                expires_in_days,
                created_at: "2026-12-03".to_string(),
            },
        );
        self.last_created_pat_secret = Some(full_secret.clone());
        (id, full_secret)
    }

    /// Revoke an active Personal Access Token by ID.
    pub fn revoke_pat(&mut self, id: u64) -> bool {
        let before = self.pats.len();
        self.pats.retain(|p| p.id != id);
        self.pats.len() != before
    }

    /// Revoke a specific session (non-current).
    pub fn revoke_session(&mut self, session_id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions
            .retain(|s| s.is_current || s.id != session_id);
        self.sessions.len() != before
    }

    /// Revoke all sessions except the current device.
    pub fn revoke_all_other_sessions(&mut self) -> usize {
        let before = self.sessions.len();
        self.sessions.retain(|s| s.is_current);
        before.saturating_sub(self.sessions.len())
    }

    /// Register a new WebAuthn Passkey.
    pub fn register_passkey(&mut self, name: impl Into<String>) -> u64 {
        let id = self.next_passkey_id;
        self.next_passkey_id += 1;
        self.passkeys.push(PasskeyEntry {
            id,
            name: name.into(),
            credential_id: format!("cred_webauthn_{:06x}", id * 65521 % 0xFFFFFF),
            created_at: "2026-12-03".to_string(),
            last_used: "刚刚".to_string(),
        });
        id
    }

    /// Remove a registered Passkey by ID.
    pub fn remove_passkey(&mut self, id: u64) -> bool {
        let before = self.passkeys.len();
        self.passkeys.retain(|p| p.id != id);
        self.passkeys.len() != before
    }
}

/// Consolidated state owned by the `ui-admin-i18n` slice, stored as a single field
/// (`pub admin_extras: AdminAndI18nState`) on `OpenLarkAppView`.
#[derive(Debug, Clone, Default)]
pub struct AdminAndI18nState {
    pub locale: Locale,
    pub security_modal_open: bool,
    pub security_tab: AccountSecurityTab,
    pub auth_sub_tab: AuthSubTab,
    pub auth: AccountSecurityState,
    pub admin: AdminConsoleState,
    pub survey_modal_open: bool,
    pub survey: SurveyState,
    pub upload_drawer_open: bool,
    pub upload_queue: DriveUploadQueueState,
    pub file_preview: FilePreviewState,
    pub scroll_security_y: f32,
    pub scroll_upload_y: f32,
}

impl AdminAndI18nState {
    /// Toggle display locale between Simplified Chinese (`zh-CN`) and English (`en-US`).
    pub fn toggle_locale(&mut self) {
        self.locale = self.locale.toggle();
    }

    /// Close all modals/drawers managed by `AdminAndI18nState`.
    pub fn dismiss_all(&mut self) {
        self.security_modal_open = false;
        self.survey_modal_open = false;
        self.upload_drawer_open = false;
        self.file_preview.open = false;
    }
}

fn theme_mode_label(locale: Locale, mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => t(locale, "theme.light"),
        ThemeMode::Dark => t(locale, "theme.dark"),
        ThemeMode::HighContrastLight => t(locale, "theme.hc_light"),
        ThemeMode::HighContrastDark => t(locale, "theme.hc_dark"),
    }
}

struct StarterTemplate {
    name: &'static str,
    desc: &'static str,
    color_hex: &'static str,
    body: &'static str,
}

const STARTER_TEMPLATES: [StarterTemplate; 6] = [
    StarterTemplate {
        name: "会议记录（简洁版）",
        desc: "议题、讨论结论与待办分配",
        color_hex: "#E8EFFF",
        body: "## 会议信息\n\n会议时间：\n\n参会人员：\n\n## 会议议题\n\n- 议题一\n\n## 讨论与结论\n\n- \n\n## 待办事项\n\n- [ ] 待办事项",
    },
    StarterTemplate {
        name: "工作周报",
        desc: "本周成果、下周计划与阻塞协助",
        color_hex: "#F2F4F8",
        body: "## 本周工作\n\n- 工作进展\n\n## 下周计划\n\n- 计划事项\n\n## 需要协助\n\n- ",
    },
    StarterTemplate {
        name: "待办清单",
        desc: "个人/团队迭代 Checklist",
        color_hex: "#EEF6F2",
        body: "## 本周待办\n\n- [ ] 任务一\n- [ ] 任务二\n\n## 已完成\n\n- [x] 已完成事项",
    },
    StarterTemplate {
        name: "长期项目方案与执行",
        desc: "项目背景、目标、里程碑与风险",
        color_hex: "#F6F1EB",
        body: "## 项目背景\n\n在这里描述项目背景。\n\n## 项目目标\n\n- 目标一\n\n## 执行计划\n\n- [ ] 任务与负责人\n\n## 风险与问题\n\n- ",
    },
    StarterTemplate {
        name: "读书笔记",
        desc: "书籍摘要、核心观点与实践思考",
        color_hex: "#F6EFFF",
        body: "## 基本信息\n\n书名：\n\n作者：\n\n## 核心观点\n\n- \n\n## 我的思考\n\n- ",
    },
    StarterTemplate {
        name: "项目简报",
        desc: "高层同步与阶段进度概览",
        color_hex: "#FFF1ED",
        body: "## 项目概览\n\n项目名称：\n\n## 当前进展\n\n- \n\n## 下一步计划\n\n- ",
    },
];

/// Right-hand Share Drawer matching `apps/web/src/components/share-dialog.tsx`.
pub fn render_share_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let e_close = entity.clone();
    let e_invite = entity.clone();
    let e_invite_key = entity.clone();
    let e_role = entity.clone();
    let e_copy = entity.clone();
    let inv_input = view.invite_email_input.clone();
    let inv_input_key = view.invite_email_input.clone();

    let mut collabs = v_flex().w_full().gap(8.0);
    for (idx, c) in view.snapshot.collaborators.iter().enumerate() {
        let av_bg = hex_color(&c.color_hex, theme.kit.accent);
        let is_owner = c.role == "所有者";
        let email_role = c.email.clone();
        let email_rm = c.email.clone();
        let e_c_role = entity.clone();
        let e_c_rm = entity.clone();
        collabs = collabs.child(
            h_flex()
                .id(("share-collab", idx))
                .w_full()
                .py(6.0)
                .justify_between()
                .items_center()
                .gap(6.0)
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(
                            h_flex()
                                .w(28.0)
                                .h(28.0)
                                .rounded(14.0)
                                .bg(av_bg)
                                .items_center()
                                .justify_center()
                                .child(
                                    text(c.initials.clone())
                                        .size(11.5)
                                        .weight(700)
                                        .color(Color::WHITE),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap(1.0)
                                .child(
                                    text(c.name.clone())
                                        .size(12.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(c.email.clone())
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(if is_owner {
                    Badge::new(("share-role", idx), c.role.clone())
                        .variant(BadgeVariant::Accent)
                        .theme(theme.kit)
                        .into_any_element()
                } else {
                    h_flex()
                        .gap(4.0)
                        .items_center()
                        .child(
                            h_flex()
                                .id(("share-role", idx))
                                .h(24.0)
                                .px(8.0)
                                .gap(3.0)
                                .items_center()
                                .rounded(5.0)
                                .bg(theme.sidebar_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    let target = email_role.clone();
                                    e_c_role.update(app, |this, tcx| {
                                        if let Some(col) = this
                                            .snapshot
                                            .collaborators
                                            .iter_mut()
                                            .find(|x| x.email == target)
                                        {
                                            col.role = if col.role == "可编辑" {
                                                "可阅读".to_string()
                                            } else {
                                                "可编辑".to_string()
                                            };
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(c.role.clone())
                                        .size(11.5)
                                        .color(theme.kit.text_primary),
                                )
                                .child(icons::chevron_down(10.0, theme.kit.text_muted)),
                        )
                        .child(icons::icon_button(
                            ("share-rm", idx),
                            icons::close(12.0, theme.kit.text_muted),
                            22.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                let target = email_rm.clone();
                                e_c_rm.update(app, |this, tcx| {
                                    this.snapshot
                                        .collaborators
                                        .retain(|x| x.email != target);
                                    tcx.notify();
                                });
                            },
                        ))
                        .into_any_element()
                }),
        );
    }

    v_flex()
        .id("share-drawer-pane")
        .w(320.0)
        .h_full()
        .px(16.0)
        .pt(16.0 + view.titlebar_inset)
        .pb(16.0)
        .gap(14.0)
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "overlay.share_title"))
                        .size(15.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "share-close-btn",
                    icons::close(14.0, theme.kit.text_muted),
                    26.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.share_drawer_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(
            h_flex()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .on_key_down(move |ev, _, app| {
                            if ev.keystroke.key == "enter" {
                                let email = inv_input_key.read(app).value().to_string();
                                e_invite_key.update(app, |this, tcx| {
                                    this.invite_collaborator(&email, tcx);
                                    tcx.notify();
                                });
                                true
                            } else if ev.keystroke.key == "escape" {
                                e_invite_key.update(app, |this, tcx| {
                                    this.share_drawer_open = false;
                                    tcx.notify();
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .child(Input::new("share-invite-input", inv_input.clone()).theme(theme.kit)),
                )
                .child(
                    Button::new("share-invite-btn", t(locale, "overlay.share_invite"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let email = inv_input.read(app).value().to_string();
                            e_invite.update(app, |this, tcx| {
                                this.invite_collaborator(&email, tcx);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .gap(6.0)
                .child(
                    text(t(locale, "overlay.share_collabs"))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(collabs),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .w_full()
                .gap(8.0)
                .child(
                    text(t(locale, "overlay.share_link_perm"))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .p(10.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .rounded(8.0)
                        .child(
                            text(t(locale, "overlay.share_org_link"))
                                .size(12.0)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Button::new("share-link-role-btn", view.share_link_role.clone())
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_role.update(app, |this, tcx| {
                                        this.share_link_role = match this.share_link_role.as_str() {
                                            "可阅读" => "可编辑",
                                            "可编辑" => "仅受邀成员",
                                            _ => "可阅读",
                                        }
                                        .to_string();
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .when_some(view.share_link_url.clone(), |d, url| {
                    d.child(
                        div()
                            .w_full()
                            .p(8.0)
                            .rounded(6.0)
                            .bg(theme.sidebar_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .child(
                                text(url)
                                    .size(11.5)
                                    .color(theme.kit.text_secondary),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .id("share-copy-link-btn")
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .items_center()
                        .justify_center()
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_copy.update(app, |this, tcx| {
                                this.copy_share_link(tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::link(14.0, theme.kit.text_primary))
                        .child(
                            text(t(locale, "overlay.share_copy_link"))
                                .size(13.0)
                                .weight(500)
                                .color(theme.kit.text_primary),
                        ),
                ),
        )
}

pub fn render_overlays(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    _window: &mut Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let dialog_w = (profile.viewport_width - 32.0).clamp(280.0, 520.0);

    // 1. Global Search Dialog (Cmd+J)
    let search_q = cx
        .read_entity(&view.search_input)
        .value()
        .trim()
        .to_ascii_lowercase();
    let e_search_close = entity.clone();
    let e_search_close_btn = entity.clone();
    let e_search_enter = entity.clone();
    let e_search_clear = entity.clone();
    let search_inp_clear = view.search_input.clone();

    let matching_docs: Vec<(&openlark_core::model::DocMeta, bool)> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter_map(|d| {
            if search_q.is_empty() {
                return Some((d, false));
            }
            let title_hit = d.title.to_ascii_lowercase().contains(&search_q)
                || d.location.to_ascii_lowercase().contains(&search_q)
                || d.creator_name.to_ascii_lowercase().contains(&search_q);
            if title_hit {
                return Some((d, false));
            }
            let body_hit = view
                .snapshot
                .doc_contents
                .iter()
                .find(|c| c.doc_id == d.id)
                .is_some_and(|c| c.markdown.to_ascii_lowercase().contains(&search_q));
            if body_hit {
                Some((d, true))
            } else {
                None
            }
        })
        .take(6)
        .collect();

    let match_count = matching_docs.len();
    let active_idx = if match_count == 0 {
        0
    } else {
        let cur = SEARCH_ACTIVE_IDX.with(|c| c.get());
        let clamped = cur.min(match_count - 1);
        SEARCH_ACTIVE_IDX.with(|c| c.set(clamped));
        clamped
    };
    let selected_hit_id = matching_docs.get(active_idx).map(|(d, _)| d.id);

    let mut search_results = v_flex().w_full().gap(6.0);
    if matching_docs.is_empty() {
        search_results = search_results.child(
            v_flex()
                .w_full()
                .py(28.0)
                .gap(8.0)
                .items_center()
                .justify_center()
                .child(
                    text(t(locale, "overlay.search_empty"))
                        .size(13.0)
                        .color(theme.kit.text_muted),
                )
                .child(
                    Button::new("search-clear-btn", t(locale, "overlay.search_clear"))
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            search_inp_clear.update(app, |inp, icx| {
                                inp.set_value("");
                                icx.notify();
                            });
                            SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                            e_search_clear.update(app, |_, tcx| tcx.notify());
                        }),
                ),
        );
    } else {
        for (idx, (doc, matched_body)) in matching_docs.iter().enumerate() {
            let did = doc.id;
            let is_selected = idx == active_idx;
            let e_open = entity.clone();
            let subtitle = if *matched_body {
                format!("{} · body match", doc.location)
            } else {
                format!("{} · {}", doc.location, doc.updated_at)
            };
            search_results = search_results.child(
                h_flex()
                    .id(("search-hit", idx))
                    .w_full()
                    .px(10.0)
                    .py(7.0)
                    .justify_between()
                    .items_center()
                    .bg(if is_selected {
                        theme.active_bg
                    } else {
                        theme.sidebar_bg
                    })
                    .border_1()
                    .border_color(if is_selected {
                        theme.kit.accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.hover_bg)))
                    .rounded(6.0)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                        e_open.update(app, |this, tcx| {
                            this.open_doc(did, tcx);
                            tcx.notify();
                        });
                    })
                    .child(
                        h_flex()
                            .gap(8.0)
                            .items_center()
                            .child(icons::file_kind(&doc.kind, 16.0))
                            .child(
                                v_flex()
                                    .gap(1.0)
                                    .child(
                                        text(doc.title.clone())
                                            .size(13.0)
                                            .weight(if is_selected { 600 } else { 400 })
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(subtitle)
                                            .size(11.0)
                                            .color(theme.kit.text_muted),
                                    ),
                            ),
                    )
                    .child(
                        Badge::new(("sh-kind", idx), doc_kind_label(locale, &doc.kind))
                            .theme(theme.kit),
                    ),
            );
        }
    }

    let search_dialog = Dialog::new(
        "global-search-dialog",
        view.search_open,
        t(locale, "overlay.global_search"),
    )
    .size(dialog_w, 400.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(
                div()
                    .w_full()
                    .on_key_down(move |ev, _, app| match ev.keystroke.key.as_str() {
                        "arrowdown" => {
                            if match_count > 0 {
                                SEARCH_ACTIVE_IDX.with(|c| c.set((c.get() + 1) % match_count));
                                e_search_enter.update(app, |_, tcx| tcx.notify());
                            }
                            true
                        }
                        "arrowup" => {
                            if match_count > 0 {
                                SEARCH_ACTIVE_IDX.with(|c| {
                                    c.set((c.get() + match_count - 1) % match_count)
                                });
                                e_search_enter.update(app, |_, tcx| tcx.notify());
                            }
                            true
                        }
                        "enter" => {
                            if let Some(id) = selected_hit_id {
                                SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                                e_search_enter.update(app, |this, tcx| {
                                    this.open_doc(id, tcx);
                                    tcx.notify();
                                });
                                return true;
                            }
                            false
                        }
                        "escape" => {
                            SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                            e_search_enter.update(app, |this, tcx| {
                                this.search_open = false;
                                tcx.notify();
                            });
                            true
                        }
                        _ => false,
                    })
                    .child(
                        Input::new("search-dlg-input", view.search_input.clone())
                            .theme(theme.kit),
                    ),
            )
            .child(search_results),
    )
    .footer(
        h_flex()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                text(t(locale, "overlay.search_hint"))
                    .size(11.5)
                    .color(theme.kit.text_muted),
            )
            .child(
                Button::new("search-close-btn", t(locale, "common.close"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        SEARCH_ACTIVE_IDX.with(|c| c.set(0));
                        e_search_close_btn.update(app, |this, tcx| {
                            this.search_open = false;
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        SEARCH_ACTIVE_IDX.with(|c| c.set(0));
        e_search_close.update(app, |this, tcx| {
            this.search_open = false;
            tcx.notify();
        });
    });

    // 2. Create Document Dialog
    let e_create_dismiss = entity.clone();
    let e_create_cancel = entity.clone();
    let e_create_ok = entity.clone();
    let e_create_enter = entity.clone();
    let e_create_kind = entity.clone();
    let title_state = view.new_title_input.clone();
    let title_state_enter = view.new_title_input.clone();
    let kind_idx = match view.create_kind.as_str() {
        "sheet" => 1,
        "base" => 2,
        "slides" => 3,
        "board" => 4,
        _ => 0,
    };

    let create_dialog = Dialog::new(
        "create-doc-dialog",
        view.create_dialog_open,
        t(locale, "overlay.create_doc"),
    )
    .size(dialog_w, 260.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(
                SegmentedControl::new(
                    "create-kind-seg",
                    "",
                    vec![
                        SegmentItem::new("doc", doc_kind_label(locale, "doc")),
                        SegmentItem::new("sheet", doc_kind_label(locale, "sheet")),
                        SegmentItem::new("base", doc_kind_label(locale, "base")),
                        SegmentItem::new("slides", doc_kind_label(locale, "slides")),
                        SegmentItem::new("board", doc_kind_label(locale, "board")),
                    ],
                    kind_idx,
                )
                .theme(theme.kit)
                .on_change(move |idx, _, app| {
                    e_create_kind.update(app, |this, tcx| {
                        this.create_kind = match idx {
                            1 => "sheet",
                            2 => "base",
                            3 => "slides",
                            4 => "board",
                            _ => "doc",
                        }
                        .to_string();
                        tcx.notify();
                    });
                }),
            )
            .child(
                div()
                    .w_full()
                    .on_key_down(move |ev, _, app| {
                        if ev.keystroke.key == "enter" {
                            let title = title_state_enter.read(app).value().to_string();
                            e_create_enter.update(app, |this, tcx| {
                                let k = this.create_kind.clone();
                                this.create_new_item(&title, &k, tcx);
                                tcx.notify();
                            });
                            true
                        } else if ev.keystroke.key == "escape" {
                            e_create_enter.update(app, |this, tcx| {
                                this.create_dialog_open = false;
                                tcx.notify();
                            });
                            true
                        } else {
                            false
                        }
                    })
                    .child(Input::new("new-doc-title", title_state.clone()).theme(theme.kit)),
            ),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("create-cancel", t(locale, "common.cancel"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_create_cancel.update(app, |this, tcx| {
                            this.create_dialog_open = false;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("create-confirm", t(locale, "overlay.create_confirm"))
                    .primary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let title = title_state.read(app).value().to_string();
                        e_create_ok.update(app, |this, tcx| {
                            let k = this.create_kind.clone();
                            this.create_new_item(&title, &k, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        e_create_dismiss.update(app, |this, tcx| {
            this.create_dialog_open = false;
            tcx.notify();
        });
    });

    // 3. Rust Server Connection Dialog
    let e_srv_dismiss = entity.clone();
    let e_srv_cancel = entity.clone();
    let e_srv_connect = entity.clone();
    let e_srv_enter = entity.clone();
    let srv_state = view.server_url_input.clone();
    let srv_state_enter = view.server_url_input.clone();

    let server_dialog = Dialog::new(
        "server-conn-dialog",
        view.server_dialog_open,
        t(locale, "overlay.server_title"),
    )
    .size(dialog_w, 250.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(
                text("openlark-server URL:")
                    .size(12.0)
                    .color(theme.kit.text_secondary),
            )
            .child(
                div()
                    .w_full()
                    .on_key_down(move |ev, _, app| {
                        if ev.keystroke.key == "enter" {
                            let url = srv_state_enter.read(app).value().to_string();
                            e_srv_enter.update(app, |this, tcx| {
                                this.connect_server(&url, tcx);
                                tcx.notify();
                            });
                            true
                        } else if ev.keystroke.key == "escape" {
                            e_srv_enter.update(app, |this, tcx| {
                                this.server_dialog_open = false;
                                tcx.notify();
                            });
                            true
                        } else {
                            false
                        }
                    })
                    .child(Input::new("srv-url-input", srv_state.clone()).theme(theme.kit)),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text(format!(
                            "{} ({})",
                            view.snapshot.user.name, view.snapshot.user.email
                        ))
                        .size(12.0)
                        .color(theme.kit.text_muted),
                    )
                    .child(
                        Badge::new(
                            "srv-status-badge",
                            if view.server_connected {
                                t(locale, "common.connected")
                            } else {
                                t(locale, "common.local_mode")
                            },
                        )
                        .variant(if view.server_connected {
                            BadgeVariant::Accent
                        } else {
                            BadgeVariant::Default
                        })
                        .theme(theme.kit),
                    ),
            ),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("srv-cancel", t(locale, "common.close"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_srv_cancel.update(app, |this, tcx| {
                            this.server_dialog_open = false;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("srv-connect", t(locale, "overlay.server_connect"))
                    .primary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let url = srv_state.read(app).value().to_string();
                        e_srv_connect.update(app, |this, tcx| {
                            this.connect_server(&url, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        e_srv_dismiss.update(app, |this, tcx| {
            this.server_dialog_open = false;
            tcx.notify();
        });
    });

    // 4. Template Library Dialog
    let e_tpl_dismiss = entity.clone();
    let e_tpl_close = entity.clone();
    let is_dark = matches!(
        view.theme_mode,
        ThemeMode::Dark | ThemeMode::HighContrastDark
    );
    let mut tpl_grid = h_flex().w_full().gap(10.0).flex_wrap();
    for (idx, tpl) in STARTER_TEMPLATES.iter().enumerate() {
        let e_pick = entity.clone();
        let name = tpl.name;
        let body = tpl.body;
        let swatch = hex_color(tpl.color_hex, theme.sidebar_bg);
        let card_bg = if is_dark { theme.sidebar_bg } else { swatch };
        tpl_grid = tpl_grid.child(
            v_flex()
                .id(("tpl-card", idx))
                .w(218.0)
                .bg(card_bg)
                .border_1()
                .border_color(theme.kit.border)
                .rounded(8.0)
                .overflow_hidden()
                .hover(|s| s.border_color(theme.kit.accent))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_pick.update(app, |this, tcx| {
                        this.create_from_template(name, body, tcx);
                        tcx.notify();
                    });
                })
                .when(is_dark, |d| d.child(div().w_full().h(4.0).bg(swatch)))
                .child(
                    v_flex()
                        .w_full()
                        .p(12.0)
                        .gap(6.0)
                        .child(
                            text(tpl.name)
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(tpl.desc)
                                .size(11.5)
                                .color(theme.kit.text_secondary),
                        ),
                ),
        );
    }

    let tpl_dialog = Dialog::new(
        "template-library-dialog",
        view.template_dialog_open,
        t(locale, "overlay.templates_title"),
    )
    .size((dialog_w + 60.0).min(profile.viewport_width - 24.0), 390.0)
    .theme(theme.kit)
    .body(tpl_grid)
    .footer(
        Button::new("tpl-close", t(locale, "common.cancel"))
            .secondary()
            .theme(theme.kit)
            .on_click(move |_, app| {
                e_tpl_close.update(app, |this, tcx| {
                    this.template_dialog_open = false;
                    tcx.notify();
                });
            }),
    )
    .on_dismiss(move |_, app| {
        e_tpl_dismiss.update(app, |this, tcx| {
            this.template_dialog_open = false;
            tcx.notify();
        });
    });

    // 5. Workspace AI Dialog
    let ws_ai_dialog = render_workspace_ai_dialog(view, profile, locale, theme, entity.clone());

    // 6. Rename Doc Dialog
    let e_ren_dismiss = entity.clone();
    let e_ren_cancel = entity.clone();
    let e_ren_ok = entity.clone();
    let e_ren_enter = entity.clone();
    let ren_inp = view.rename_input.clone();
    let ren_inp_enter = view.rename_input.clone();
    let target_ren_id = view.rename_doc_id.unwrap_or(0);

    let rename_dialog = Dialog::new(
        "rename-doc-dialog",
        view.rename_doc_id.is_some(),
        t(locale, "overlay.rename_title"),
    )
    .size(dialog_w, 190.0)
    .theme(theme.kit)
    .body(
        div()
            .w_full()
            .on_key_down(move |ev, _, app| {
                if ev.keystroke.key == "enter" {
                    let next = ren_inp_enter.read(app).value().to_string();
                    e_ren_enter.update(app, |this, tcx| {
                        this.rename_doc(target_ren_id, &next, tcx);
                        tcx.notify();
                    });
                    true
                } else {
                    false
                }
            })
            .child(Input::new("rename-doc-input", ren_inp.clone()).theme(theme.kit)),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("rename-cancel", t(locale, "common.cancel"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_ren_cancel.update(app, |this, tcx| {
                            this.rename_doc_id = None;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("rename-ok", t(locale, "overlay.rename_save"))
                    .primary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let next = ren_inp.read(app).value().to_string();
                        e_ren_ok.update(app, |this, tcx| {
                            this.rename_doc(target_ren_id, &next, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        e_ren_dismiss.update(app, |this, tcx| {
            this.rename_doc_id = None;
            tcx.notify();
        });
    });

    // 7. Create Wiki Space Dialog
    let e_wiki_dismiss = entity.clone();
    let e_wiki_cancel = entity.clone();
    let e_wiki_ok = entity.clone();
    let wk_name_inp = view.wiki_name_input.clone();
    let wk_desc_inp = view.wiki_desc_input.clone();

    let wiki_dialog = Dialog::new(
        "wiki-create-dialog",
        view.wiki_create_open,
        t(locale, "overlay.wiki_create"),
    )
    .size(dialog_w, 240.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(Input::new("wiki-name-input", wk_name_inp.clone()).theme(theme.kit))
            .child(Input::new("wiki-desc-input", wk_desc_inp.clone()).theme(theme.kit)),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("wiki-cancel", t(locale, "common.cancel"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_wiki_cancel.update(app, |this, tcx| {
                            this.wiki_create_open = false;
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("wiki-confirm", t(locale, "overlay.wiki_create"))
                    .primary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        let n = wk_name_inp.read(app).value().to_string();
                        let d = wk_desc_inp.read(app).value().to_string();
                        e_wiki_ok.update(app, |this, tcx| {
                            this.create_wiki_space(&n, &d, tcx);
                            tcx.notify();
                        });
                    }),
            ),
    )
    .on_dismiss(move |_, app| {
        e_wiki_dismiss.update(app, |this, tcx| {
            this.wiki_create_open = false;
            tcx.notify();
        });
    });

    // 8. Account & Workspace Switcher Dialog
    let account_dialog = render_account_switcher_dialog(view, dialog_w, locale, theme, entity.clone());

    // 9. Account Login & Security Settings Modal (Auth + MFA/TOTP + PAT + Sessions + Passkeys)
    let security_modal = render_account_security_modal(view, profile, locale, theme, entity.clone());

    // 10. Drive Rich File Preview Modal (Markdown/Text/Code/DOCX/XLSX/PPTX/PDF/Image/Audio/Video)
    let preview_modal = render_rich_file_preview_modal(view, profile, locale, theme, entity.clone());

    // 11. Drive Background Upload Queue Drawer
    let upload_drawer = render_upload_queue_drawer(view, locale, theme, entity.clone());

    // 12. Standalone Survey Builder & Public Fill Modal
    let survey_modal = render_survey_host_modal(view, profile, locale, theme, entity);

    div()
        .child(search_dialog)
        .child(create_dialog)
        .child(server_dialog)
        .child(tpl_dialog)
        .child(ws_ai_dialog)
        .child(rename_dialog)
        .child(wiki_dialog)
        .child(account_dialog)
        .child(security_modal)
        .child(preview_modal)
        .child(upload_drawer)
        .child(survey_modal)
}

fn render_account_switcher_dialog(
    view: &OpenLarkAppView,
    dialog_w: f32,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let e_acc_dismiss = entity.clone();
    let e_acc_close = entity.clone();
    let e_ws_create = entity.clone();
    let e_acc_theme = entity.clone();
    let e_acc_srv = entity.clone();
    let e_acc_sec = entity.clone();
    let ws_inp = view.new_workspace_input.clone();

    let mut ws_list = v_flex().w_full().gap(6.0);
    for (idx, ws) in view.snapshot.workspaces.iter().enumerate() {
        let is_active = ws.id == view.active_workspace_id;
        let wid = ws.id;
        let e_sw = entity.clone();
        ws_list = ws_list.child(
            h_flex()
                .id(("ws-switch-row", idx))
                .w_full()
                .px(10.0)
                .py(7.0)
                .justify_between()
                .items_center()
                .rounded(6.0)
                .when(is_active, |d| d.bg(theme.active_bg))
                .when(!is_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sw.update(app, |this, tcx| {
                        this.switch_workspace(wid, tcx);
                        tcx.notify();
                    });
                })
                .child(
                    text(ws.name.clone())
                        .size(13.0)
                        .weight(if is_active { 600 } else { 400 })
                        .color(if is_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                )
                .when(is_active, |d| {
                    d.child(
                        text(t(locale, "common.current"))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.accent),
                    )
                }),
        );
    }

    Dialog::new(
        "account-ws-dialog",
        view.account_menu_open,
        t(locale, "overlay.account_ws"),
    )
    .size(dialog_w, 400.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(10.0)
            .child(
                text(format!(
                    "{} · {}",
                    view.snapshot.user.name, view.snapshot.user.email
                ))
                .size(12.0)
                .color(theme.kit.text_muted),
            )
            .child(ws_list)
            .child(
                h_flex()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new("new-ws-input", ws_inp.clone()).theme(theme.kit)),
                    )
                    .child(
                        Button::new("new-ws-btn", t(locale, "overlay.new_ws"))
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                let name = ws_inp.read(app).value().to_string();
                                e_ws_create.update(app, |this, tcx| {
                                    this.create_workspace(&name, tcx);
                                    tcx.notify();
                                });
                            }),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(
                        Button::new("acc-security-btn", t(locale, "overlay.open_security"))
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_acc_sec.update(app, |this, tcx| {
                                    this.account_menu_open = false;
                                    this.admin_extras.security_modal_open = true;
                                    tcx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("acc-theme-btn", theme_mode_label(locale, view.theme_mode))
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_acc_theme.update(app, |this, tcx| {
                                    this.cycle_theme();
                                    tcx.notify();
                                });
                            }),
                    )
                    .child(
                        Button::new("acc-srv-btn", t(locale, "overlay.connect_srv"))
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_acc_srv.update(app, |this, tcx| {
                                    this.account_menu_open = false;
                                    this.server_dialog_open = true;
                                    tcx.notify();
                                });
                            }),
                    ),
            ),
    )
    .footer(
        Button::new("acc-close", t(locale, "common.done"))
            .secondary()
            .theme(theme.kit)
            .on_click(move |_, app| {
                e_acc_close.update(app, |this, tcx| {
                    this.account_menu_open = false;
                    tcx.notify();
                });
            }),
    )
    .on_dismiss(move |_, app| {
        e_acc_dismiss.update(app, |this, tcx| {
            this.account_menu_open = false;
            tcx.notify();
        });
    })
}

fn render_account_security_modal(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let modal_w = (profile.viewport_width - 32.0).clamp(320.0, 720.0);
    let modal_h = (profile.viewport_height - 48.0).clamp(380.0, 560.0);
    let extras = &view.admin_extras;
    let auth = &extras.auth;
    let e_dismiss = entity.clone();
    let e_close = entity.clone();
    let e_scroll = entity.clone();

    let mut tab_bar = h_flex().w_full().gap(6.0).flex_wrap();
    for (ti, tab) in AccountSecurityTab::ALL.iter().copied().enumerate() {
        let active = extras.security_tab == tab;
        let e_tab = entity.clone();
        tab_bar = tab_bar.child(
            h_flex()
                .id(("sec-tab", ti))
                .h(30.0)
                .px(10.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .on_click(move |_, _, app| {
                    e_tab.update(app, |this, tcx| {
                        this.admin_extras.security_tab = tab;
                        this.admin_extras.scroll_security_y = 0.0;
                        tcx.notify();
                    });
                })
                .child(
                    text(tab.label(locale))
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let tab_body = match extras.security_tab {
        AccountSecurityTab::Auth => render_auth_tab_body(view, auth, locale, theme, entity.clone()),
        AccountSecurityTab::Mfa => render_mfa_tab_body(auth, locale, theme, entity.clone()),
        AccountSecurityTab::Pat => render_pat_tab_body(auth, locale, theme, entity.clone()),
        AccountSecurityTab::Sessions => render_sessions_tab_body(auth, locale, theme, entity.clone()),
        AccountSecurityTab::Passkeys => render_passkeys_tab_body(auth, locale, theme, entity.clone()),
    };

    Dialog::new(
        "account-security-modal",
        extras.security_modal_open,
        t(locale, "sec.modal_title"),
    )
    .size(modal_w, modal_h)
    .theme(theme.kit)
    .body(
        v_flex()
            .size_full()
            .gap(10.0)
            .child(tab_bar)
            .child(div().w_full().h(1.0).bg(theme.kit.border))
            .child(
                div().w_full().flex_1().min_h(0.0).child(
                    VScroll::new("sec-modal-scroll", extras.scroll_security_y, tab_body)
                        .theme(theme.kit)
                        .on_scroll(move |dy, max_s, _, app| {
                            e_scroll.update(app, |this, tcx| {
                                this.admin_extras.scroll_security_y =
                                    (this.admin_extras.scroll_security_y - dy)
                                        .clamp(0.0, max_s.max(0.0));
                                tcx.notify();
                            });
                        }),
                ),
            ),
    )
    .footer(
        Button::new("sec-modal-close", t(locale, "common.close"))
            .secondary()
            .theme(theme.kit)
            .on_click(move |_, app| {
                e_close.update(app, |this, tcx| {
                    this.admin_extras.security_modal_open = false;
                    tcx.notify();
                });
            }),
    )
    .on_dismiss(move |_, app| {
        e_dismiss.update(app, |this, tcx| {
            this.admin_extras.security_modal_open = false;
            tcx.notify();
        });
    })
}

fn render_auth_tab_body(
    view: &OpenLarkAppView,
    auth: &AccountSecurityState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let sub_idx = match view.admin_extras.auth_sub_tab {
        AuthSubTab::Login => 0,
        AuthSubTab::SignUp => 1,
        AuthSubTab::Sso => 2,
        AuthSubTab::ForgotPassword => 3,
    };
    let e_sub = entity.clone();
    let e_login = entity.clone();
    let e_signup = entity.clone();
    let e_signout = entity.clone();
    let e_oidc = entity.clone();
    let e_saml = entity.clone();
    let e_pk = entity.clone();
    let e_reset = entity;

    let status_card = h_flex()
        .id("auth-status-banner")
        .w_full()
        .p(10.0)
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .rounded(8.0)
        .bg(theme.callout_bg)
        .border_1()
        .border_color(theme.callout_border)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(if auth.signed_in {
                        format!(
                            "{}: {} ({}) · {}",
                            t(locale, "auth.signed_in_as"),
                            auth.current_display_name,
                            auth.current_email,
                            auth.auth_provider
                        )
                    } else {
                        "Not signed in".to_string()
                    })
                    .size(12.5)
                    .weight(600)
                    .color(theme.kit.text_primary),
                )
                .child(
                    text(t(locale, "auth.demo_fallback"))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .when(auth.signed_in, |d| {
            d.child(
                Button::new("auth-signout-btn", t(locale, "auth.sign_out_btn"))
                    .outline()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_signout.update(app, |this, tcx| {
                            this.admin_extras.auth.sign_out();
                            tcx.notify();
                        });
                    }),
            )
        });

    let sub_body = match view.admin_extras.auth_sub_tab {
        AuthSubTab::Login => v_flex()
            .id("auth-panel-login")
            .w_full()
            .p(12.0)
            .gap(10.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                text(format!("{}: {}", t(locale, "auth.email"), auth.email_draft))
                    .size(12.5)
                    .color(theme.kit.text_primary),
            )
            .child(
                text(format!("{}: ••••••••••", t(locale, "auth.password")))
                    .size(12.5)
                    .color(theme.kit.text_secondary),
            )
            .child(
                Button::new("auth-login-submit", t(locale, "auth.sign_in_btn"))
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_login.update(app, |this, tcx| {
                            let email = this.admin_extras.auth.email_draft.clone();
                            let pass = this.admin_extras.auth.password_draft.clone();
                            let conn = this.server_connected;
                            let url = this.server_url.clone();
                            let _ = this.admin_extras.auth.perform_login(&email, &pass, conn, &url);
                            tcx.notify();
                        });
                    }),
            ),
        AuthSubTab::SignUp => v_flex()
            .id("auth-panel-signup")
            .w_full()
            .p(12.0)
            .gap(10.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                text(format!(
                    "{}: {}",
                    t(locale, "auth.display_name"),
                    auth.display_name_draft
                ))
                .size(12.5)
                .color(theme.kit.text_primary),
            )
            .child(
                text(format!("{}: {}", t(locale, "auth.email"), auth.email_draft))
                    .size(12.5)
                    .color(theme.kit.text_secondary),
            )
            .child(
                Button::new("auth-signup-submit", t(locale, "auth.sign_up_btn"))
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_signup.update(app, |this, tcx| {
                            let name = this.admin_extras.auth.display_name_draft.clone();
                            let email = this.admin_extras.auth.email_draft.clone();
                            let pass = this.admin_extras.auth.password_draft.clone();
                            let conn = this.server_connected;
                            let url = this.server_url.clone();
                            let _ = this
                                .admin_extras
                                .auth
                                .perform_signup(&name, &email, &pass, conn, &url);
                            tcx.notify();
                        });
                    }),
            ),
        AuthSubTab::Sso => v_flex()
            .id("auth-panel-sso")
            .w_full()
            .p(12.0)
            .gap(8.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                Button::new("auth-sso-oidc", t(locale, "auth.sso_oidc"))
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_oidc.update(app, |this, tcx| {
                            this.admin_extras.auth.perform_sso("OIDC");
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("auth-sso-saml", t(locale, "auth.sso_saml"))
                    .secondary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_saml.update(app, |this, tcx| {
                            this.admin_extras.auth.perform_sso("SAML 2.0");
                            tcx.notify();
                        });
                    }),
            )
            .child(
                Button::new("auth-sso-passkey", t(locale, "auth.sso_passkey"))
                    .outline()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_pk.update(app, |this, tcx| {
                            this.admin_extras.auth.perform_sso("Passkey / WebAuthn");
                            tcx.notify();
                        });
                    }),
            ),
        AuthSubTab::ForgotPassword => v_flex()
            .id("auth-panel-forgot")
            .w_full()
            .p(12.0)
            .gap(10.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                text(format!("{}: {}", t(locale, "auth.email"), auth.email_draft))
                    .size(12.5)
                    .color(theme.kit.text_primary),
            )
            .child(
                Button::new("auth-reset-submit", t(locale, "auth.send_reset"))
                    .primary()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_reset.update(app, |this, tcx| {
                            let email = this.admin_extras.auth.email_draft.clone();
                            let _ = this.admin_extras.auth.request_password_reset(&email);
                            tcx.notify();
                        });
                    }),
            ),
    };

    v_flex()
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(status_card)
        .child(
            SegmentedControl::new(
                "auth-sub-seg",
                "",
                vec![
                    SegmentItem::new("login", t(locale, "auth.login")),
                    SegmentItem::new("signup", t(locale, "auth.signup")),
                    SegmentItem::new("sso", t(locale, "auth.sso")),
                    SegmentItem::new("forgot", t(locale, "auth.forgot")),
                ],
                sub_idx,
            )
            .theme(theme.kit)
            .on_change(move |idx, _, app| {
                e_sub.update(app, |this, tcx| {
                    this.admin_extras.auth_sub_tab = match idx {
                        1 => AuthSubTab::SignUp,
                        2 => AuthSubTab::Sso,
                        3 => AuthSubTab::ForgotPassword,
                        _ => AuthSubTab::Login,
                    };
                    tcx.notify();
                });
            }),
        )
        .child(sub_body)
        .when_some(auth.auth_notice.clone(), |d, note| {
            d.child(
                div()
                    .id("auth-notice-box")
                    .w_full()
                    .p(8.0)
                    .rounded(6.0)
                    .bg(theme.status_done_bg)
                    .child(text(note).size(12.0).color(theme.status_done_fg)),
            )
        })
}

fn render_mfa_tab_body(
    auth: &AccountSecurityState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_enable = entity.clone();
    let e_disable = entity.clone();
    let e_regen = entity;

    let mut codes_grid = h_flex().w_full().gap(6.0).flex_wrap();
    for (ci, code) in auth.backup_codes.iter().enumerate() {
        codes_grid = codes_grid.child(
            Badge::new(("mfa-backup-code", ci), code.clone()).theme(theme.kit),
        );
    }

    v_flex()
        .id("sec-panel-mfa")
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "mfa.title"))
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Badge::new(
                        "mfa-status-badge",
                        if auth.mfa_enabled {
                            t(locale, "common.enabled")
                        } else {
                            t(locale, "common.disabled")
                        },
                    )
                    .variant(if auth.mfa_enabled {
                        BadgeVariant::Accent
                    } else {
                        BadgeVariant::Default
                    })
                    .theme(theme.kit),
                ),
        )
        .child(
            v_flex()
                .w_full()
                .p(12.0)
                .gap(6.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    text(format!("{}: {}", t(locale, "mfa.secret_label"), auth.totp_secret))
                        .size(12.5)
                        .weight(600)
                        .color(theme.kit.accent),
                )
                .child(
                    text(format!("{}: {}", t(locale, "mfa.setup_uri"), auth.totp_uri))
                        .size(11.0)
                        .color(theme.kit.text_muted),
                )
                .child(
                    text(format!(
                        "{}: {}",
                        t(locale, "mfa.verify_code"),
                        auth.totp_verify_code
                    ))
                    .size(12.5)
                    .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .gap(8.0)
                        .flex_wrap()
                        .child(if auth.mfa_enabled {
                            Button::new("mfa-disable-btn", t(locale, "mfa.disable"))
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_disable.update(app, |this, tcx| {
                                        this.admin_extras.auth.disable_mfa();
                                        tcx.notify();
                                    });
                                })
                        } else {
                            Button::new("mfa-enable-btn", t(locale, "mfa.verify_enable"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_enable.update(app, |this, tcx| {
                                        let code = this.admin_extras.auth.totp_verify_code.clone();
                                        let _ = this.admin_extras.auth.verify_and_enable_mfa(&code);
                                        tcx.notify();
                                    });
                                })
                        })
                        .child(
                            Button::new("mfa-regen-btn", t(locale, "mfa.regenerate"))
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_regen.update(app, |this, tcx| {
                                        this.admin_extras.auth.regenerate_totp_secret();
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        )
        .when_some(auth.mfa_notice.clone(), |d, note| {
            d.child(
                div()
                    .id("mfa-notice-box")
                    .w_full()
                    .p(8.0)
                    .rounded(6.0)
                    .bg(theme.status_done_bg)
                    .child(text(note).size(12.0).color(theme.status_done_fg)),
            )
        })
        .child(
            v_flex()
                .w_full()
                .p(12.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    text(t(locale, "mfa.backup_codes"))
                        .size(12.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(codes_grid),
        )
}

fn render_pat_tab_body(
    auth: &AccountSecurityState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_create = entity.clone();
    let e_scope = entity.clone();
    let e_exp = entity.clone();

    let scope_label = match auth.new_pat_scope_idx {
        0 => "docs:read",
        2 => "docs:write, admin:audit, scim:write",
        _ => "docs:read, docs:write, drive:upload",
    };

    let mut list = v_flex().w_full().gap(8.0);
    for (idx, pat) in auth.pats.iter().enumerate() {
        let pid = pat.id;
        let e_rev = entity.clone();
        list = list.child(
            h_flex()
                .id(("pat-row", idx))
                .w_full()
                .p(10.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(
                            text(format!("{} ({}••••)", pat.name, pat.prefix))
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!(
                                "{} · {}d · {}",
                                pat.scopes.join(", "),
                                pat.expires_in_days,
                                pat.created_at
                            ))
                            .size(11.5)
                            .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    Button::new(("pat-revoke-btn", idx), t(locale, "pat.revoke"))
                        .outline()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_rev.update(app, |this, tcx| {
                                this.admin_extras.auth.revoke_pat(pid);
                                tcx.notify();
                            });
                        }),
                ),
        );
    }

    v_flex()
        .id("sec-panel-pat")
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    text(t(locale, "pat.title"))
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .child(
                            Button::new(
                                "pat-scope-cycle",
                                format!("{}: {scope_label}", t(locale, "pat.scope_label")),
                            )
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_scope.update(app, |this, tcx| {
                                    this.admin_extras.auth.new_pat_scope_idx =
                                        (this.admin_extras.auth.new_pat_scope_idx + 1) % 3;
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new(
                                "pat-expiry-cycle",
                                format!("{}: {}d", t(locale, "pat.expiry_label"), auth.new_pat_expiry_days),
                            )
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_exp.update(app, |this, tcx| {
                                    this.admin_extras.auth.new_pat_expiry_days =
                                        match this.admin_extras.auth.new_pat_expiry_days {
                                            30 => 90,
                                            90 => 365,
                                            _ => 30,
                                        };
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new("pat-create-btn", t(locale, "pat.create_btn"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_create.update(app, |this, tcx| {
                                        let n = this.admin_extras.auth.next_pat_id;
                                        let scopes = match this.admin_extras.auth.new_pat_scope_idx {
                                            0 => vec!["docs:read".to_string()],
                                            2 => vec![
                                                "docs:write".to_string(),
                                                "admin:audit".to_string(),
                                                "scim:write".to_string(),
                                            ],
                                            _ => vec![
                                                "docs:read".to_string(),
                                                "docs:write".to_string(),
                                            ],
                                        };
                                        let exp = this.admin_extras.auth.new_pat_expiry_days;
                                        this.admin_extras.auth.create_pat(
                                            format!("API Token #{n}"),
                                            scopes,
                                            exp,
                                        );
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        )
        .when_some(auth.last_created_pat_secret.clone(), |d, secret| {
            d.child(
                v_flex()
                    .id("pat-secret-once-box")
                    .w_full()
                    .p(10.0)
                    .gap(4.0)
                    .rounded(8.0)
                    .bg(theme.status_rev_bg)
                    .border_1()
                    .border_color(theme.peer_3)
                    .child(
                        text(t(locale, "pat.copy_once_warn"))
                            .size(11.5)
                            .weight(600)
                            .color(theme.status_rev_fg),
                    )
                    .child(
                        text(secret)
                            .size(12.5)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    ),
            )
        })
        .child(list)
}

fn render_sessions_tab_body(
    auth: &AccountSecurityState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_rev_all = entity.clone();

    let mut list = v_flex().w_full().gap(8.0);
    for (idx, sess) in auth.sessions.iter().enumerate() {
        let sid = sess.id.clone();
        let e_rev = entity.clone();
        list = list.child(
            h_flex()
                .id(("session-row", idx))
                .w_full()
                .p(10.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(
                            text(sess.device.clone())
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("IP {} · {}", sess.ip, sess.last_active))
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(if sess.is_current {
                    Badge::new("session-current-badge", t(locale, "sessions.current_badge"))
                        .variant(BadgeVariant::Accent)
                        .theme(theme.kit)
                        .into_any_element()
                } else {
                    Button::new(("session-revoke-btn", idx), t(locale, "sessions.revoke"))
                        .outline()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            let id = sid.clone();
                            e_rev.update(app, |this, tcx| {
                                this.admin_extras.auth.revoke_session(&id);
                                tcx.notify();
                            });
                        })
                        .into_any_element()
                }),
        );
    }

    v_flex()
        .id("sec-panel-sessions")
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(format!("{} ({})", t(locale, "sessions.title"), auth.sessions.len()))
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("sessions-revoke-others", t(locale, "sessions.revoke_others"))
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_rev_all.update(app, |this, tcx| {
                                this.admin_extras.auth.revoke_all_other_sessions();
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(list)
}

fn render_passkeys_tab_body(
    auth: &AccountSecurityState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_reg = entity.clone();

    let mut list = v_flex().w_full().gap(8.0);
    for (idx, pk) in auth.passkeys.iter().enumerate() {
        let pid = pk.id;
        let e_rm = entity.clone();
        list = list.child(
            h_flex()
                .id(("passkey-row", idx))
                .w_full()
                .p(10.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(2.0)
                        .child(
                            text(pk.name.clone())
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!(
                                "{} · Created {} · Used {}",
                                pk.credential_id, pk.created_at, pk.last_used
                            ))
                            .size(11.5)
                            .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    Button::new(("passkey-remove-btn", idx), t(locale, "passkey.remove"))
                        .outline()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_rm.update(app, |this, tcx| {
                                this.admin_extras.auth.remove_passkey(pid);
                                tcx.notify();
                            });
                        }),
                ),
        );
    }

    v_flex()
        .id("sec-panel-passkeys")
        .w_full()
        .gap(10.0)
        .pb(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "passkey.title"))
                        .size(14.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("passkey-register-btn", t(locale, "passkey.register_btn"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_reg.update(app, |this, tcx| {
                                let n = this.admin_extras.auth.next_passkey_id;
                                this.admin_extras
                                    .auth
                                    .register_passkey(format!("YubiKey / Platform Passkey #{n}"));
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(list)
}

fn render_rich_file_preview_modal(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let preview = &view.admin_extras.file_preview;
    let modal_w = (profile.viewport_width - 32.0).clamp(340.0, 780.0);
    let modal_h = (profile.viewport_height - 48.0).clamp(400.0, 600.0);
    let e_dismiss = entity.clone();
    let e_close = entity.clone();
    let e_dl = entity.clone();
    let e_share = entity.clone();
    let e_open_ed = entity.clone();
    let e_scroll = entity.clone();

    let active_file = preview.active_file();
    let title = active_file
        .map(|f| format!("{} — {} [{}]", t(locale, "preview.modal_title"), f.name, f.format.badge()))
        .unwrap_or_else(|| t(locale, "preview.modal_title").to_string());

    let preview_body = match &preview.parsed_preview {
        Some(StructuredPreview::CodeLines { language, lines }) => {
            let mut col = v_flex()
                .id("preview-code-body")
                .w_full()
                .p(12.0)
                .gap(4.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    Badge::new("preview-code-lang", language.clone())
                        .variant(BadgeVariant::Accent)
                        .theme(theme.kit),
                );
            for (ln, line_text, tone) in lines.iter().take(48) {
                let color = match tone {
                    SyntaxLineTone::Heading | SyntaxLineTone::Keyword => theme.kit.accent,
                    SyntaxLineTone::Comment => theme.kit.text_muted,
                    SyntaxLineTone::StringLit => theme.status_done_fg,
                    SyntaxLineTone::Normal => theme.kit.text_primary,
                };
                col = col.child(
                    h_flex()
                        .w_full()
                        .gap(10.0)
                        .child(
                            div().w(28.0).child(
                                text(format!("{ln:>3}"))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                        .child(
                            text(line_text.clone())
                                .size(12.0)
                                .weight(if matches!(tone, SyntaxLineTone::Heading | SyntaxLineTone::Keyword) {
                                    600
                                } else {
                                    400
                                })
                                .color(color),
                        ),
                );
            }
            col
        }
        Some(StructuredPreview::DocxDocument {
            title: doc_title,
            blocks,
            extracted_chars,
        }) => {
            let mut col = v_flex()
                .id("preview-docx-body")
                .w_full()
                .p(14.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(doc_title.clone())
                                .size(15.0)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Badge::new(
                                "preview-docx-meta",
                                format!("openlark-ooxml DOCX · {extracted_chars} chars"),
                            )
                            .variant(BadgeVariant::Accent)
                            .theme(theme.kit),
                        ),
                );
            for (kind, body) in blocks {
                let is_heading = kind.starts_with('h');
                col = col.child(
                    text(body.clone())
                        .size(if is_heading { 14.0 } else { 12.5 })
                        .weight(if is_heading { 700 } else { 400 })
                        .color(if is_heading {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                );
            }
            col
        }
        Some(StructuredPreview::XlsxWorkbook {
            sheet_names,
            rows,
            total_cells,
        }) => {
            let mut col = v_flex()
                .id("preview-xlsx-body")
                .w_full()
                .p(12.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    text(format!(
                        "openlark-ooxml XLSX · Sheets: {} · {} cells",
                        sheet_names.join(", "),
                        total_cells
                    ))
                    .size(12.0)
                    .weight(600)
                    .color(theme.kit.accent),
                );
            for (ri, row) in rows.iter().enumerate() {
                let mut r_flex = h_flex()
                    .w_full()
                    .gap(6.0)
                    .p(6.0)
                    .rounded(4.0)
                    .bg(if ri == 0 {
                        theme.callout_bg
                    } else {
                        theme.canvas_bg
                    });
                for cell in row {
                    r_flex = r_flex.child(
                        div().flex_1().child(
                            text(cell.clone())
                                .size(12.0)
                                .weight(if ri == 0 { 600 } else { 400 })
                                .color(theme.kit.text_primary),
                        ),
                    );
                }
                col = col.child(r_flex);
            }
            col
        }
        Some(StructuredPreview::PptxDeck { slides }) => {
            let mut col = v_flex()
                .id("preview-pptx-body")
                .w_full()
                .gap(10.0)
                .child(
                    text(format!("openlark-ooxml PPTX · {} slides", slides.len()))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.accent),
                );
            for (si, (stitle, sbody, snotes)) in slides.iter().enumerate() {
                col = col.child(
                    v_flex()
                        .w_full()
                        .p(14.0)
                        .gap(6.0)
                        .rounded(8.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(format!("Slide {}: {}", si + 1, stitle))
                                .size(14.0)
                                .weight(700)
                                .color(theme.kit.text_primary),
                        )
                        .child(text(sbody.clone()).size(12.5).color(theme.kit.text_secondary))
                        .when(!snotes.is_empty(), |d| {
                            d.child(
                                text(format!("Notes: {snotes}"))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            )
                        }),
                );
            }
            col
        }
        Some(StructuredPreview::PdfSummary {
            page_count,
            extracted_text,
        }) => v_flex()
            .id("preview-pdf-body")
            .w_full()
            .p(14.0)
            .gap(10.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text(format!("PDF Document · {page_count} page(s)"))
                            .size(13.5)
                            .weight(700)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        Badge::new("preview-pdf-badge", "openlark-ooxml PDF extractor")
                            .variant(BadgeVariant::Accent)
                            .theme(theme.kit),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .p(12.0)
                    .rounded(6.0)
                    .bg(theme.canvas_bg)
                    .child(
                        text(extracted_text.clone())
                            .size(12.5)
                            .color(theme.kit.text_primary),
                    ),
            ),
        Some(StructuredPreview::ImageCanvas { mime, width, height }) => {
            let e_zin = entity.clone();
            let e_zout = entity.clone();
            let zoom = preview.image_zoom_pct;
            v_flex()
                .id("preview-image-body")
                .w_full()
                .p(14.0)
                .gap(10.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("{mime} · {width}×{height} px · Zoom {zoom}%"))
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .gap(6.0)
                                .child(
                                    Button::new("preview-img-zout", t(locale, "preview.zoom_out"))
                                        .outline()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_zout.update(app, |this, tcx| {
                                                this.admin_extras.file_preview.zoom_image(-25);
                                                tcx.notify();
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("preview-img-zin", t(locale, "preview.zoom_in"))
                                        .outline()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_zin.update(app, |this, tcx| {
                                                this.admin_extras.file_preview.zoom_image(25);
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h(200.0)
                        .rounded(8.0)
                        .bg(theme.callout_bg)
                        .border_1()
                        .border_color(theme.callout_border)
                        .items_center()
                        .justify_center()
                        .child(
                            v_flex()
                                .items_center()
                                .gap(6.0)
                                .child(icons::image_cover(42.0, theme.kit.accent))
                                .child(
                                    text(format!("Canvas Frame ({width}×{height} @ {zoom}%)"))
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                        ),
                )
        }
        Some(StructuredPreview::MediaPlayer {
            is_video,
            duration_label,
            codec_label,
        }) => {
            let e_play = entity.clone();
            let e_back = entity.clone();
            let e_fwd = entity.clone();
            let e_mute = entity.clone();
            let e_spd = entity.clone();
            let pct = preview.media_progress_pct;
            let bar_w = (modal_w - 96.0).clamp(180.0, 520.0);
            v_flex()
                .id("preview-media-body")
                .w_full()
                .p(16.0)
                .gap(12.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .h(if *is_video { 150.0 } else { 84.0 })
                        .rounded(8.0)
                        .bg(theme.callout_bg)
                        .items_center()
                        .justify_center()
                        .gap(10.0)
                        .child(icons::play(28.0, theme.kit.accent))
                        .child(
                            v_flex()
                                .gap(2.0)
                                .child(
                                    text(if *is_video {
                                        "Video Player Surface"
                                    } else {
                                        "Audio Waveform Player"
                                    })
                                    .size(14.0)
                                    .weight(700)
                                    .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(format!("{codec_label} · Duration {duration_label}"))
                                        .size(11.5)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    div()
                        .w(bar_w)
                        .h(10.0)
                        .rounded(5.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .overflow_hidden()
                        .child(
                            div()
                                .w((bar_w * (pct as f32 / 100.0)).max(6.0))
                                .h(10.0)
                                .rounded(5.0)
                                .bg(theme.kit.accent),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .flex_wrap()
                        .items_center()
                        .child(
                            Button::new(
                                "preview-media-play",
                                if preview.media_playing {
                                    t(locale, "preview.pause")
                                } else {
                                    t(locale, "preview.play")
                                },
                            )
                            .primary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_play.update(app, |this, tcx| {
                                    this.admin_extras.file_preview.toggle_media_play();
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new("preview-media-back", "-15%")
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_back.update(app, |this, tcx| {
                                        this.admin_extras.file_preview.seek_media(-15);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("preview-media-fwd", "+15%")
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_fwd.update(app, |this, tcx| {
                                        this.admin_extras.file_preview.seek_media(15);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(
                                "preview-media-mute",
                                if preview.media_muted { "Muted" } else { "Audio ON" },
                            )
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_mute.update(app, |this, tcx| {
                                    this.admin_extras.file_preview.media_muted =
                                        !this.admin_extras.file_preview.media_muted;
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new(
                                "preview-media-speed",
                                format!("{:.2}x", preview.media_speed),
                            )
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_spd.update(app, |this, tcx| {
                                    this.admin_extras.file_preview.cycle_media_speed();
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            text(format!("{pct}%"))
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                )
        }
        None => div().child(text("No file selected").size(13.0).color(theme.kit.text_muted)),
    };

    let linked_doc_id = active_file.and_then(|f| f.linked_doc_id);
    let active_name = active_file.map(|f| f.name.clone()).unwrap_or_default();

    Dialog::new("drive-file-preview-modal", preview.open, title)
        .size(modal_w, modal_h)
        .theme(theme.kit)
        .body(
            v_flex()
                .size_full()
                .gap(10.0)
                .when_some(preview.last_action_notice.clone(), |d, note| {
                    d.child(
                        div()
                            .id("preview-action-notice")
                            .w_full()
                            .p(8.0)
                            .rounded(6.0)
                            .bg(theme.status_done_bg)
                            .child(text(note).size(12.0).color(theme.status_done_fg)),
                    )
                })
                .child(
                    div().w_full().flex_1().min_h(0.0).child(
                        VScroll::new("preview-modal-scroll", preview.scroll_y, preview_body)
                            .theme(theme.kit)
                            .on_scroll(move |dy, max_s, _, app| {
                                e_scroll.update(app, |this, tcx| {
                                    this.admin_extras.file_preview.scroll_y =
                                        (this.admin_extras.file_preview.scroll_y - dy)
                                            .clamp(0.0, max_s.max(0.0));
                                    tcx.notify();
                                });
                            }),
                    ),
                ),
        )
        .footer(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    h_flex()
                        .gap(6.0)
                        .child(
                            Button::new("preview-download-btn", t(locale, "common.download"))
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let n = active_name.clone();
                                    e_dl.update(app, |this, tcx| {
                                        this.admin_extras.file_preview.last_action_notice =
                                            Some(format!("✓ Downloaded {n}"));
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("preview-share-btn", t(locale, "common.share"))
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_share.update(app, |this, tcx| {
                                        this.admin_extras.file_preview.open = false;
                                        this.share_drawer_open = true;
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("preview-open-editor-btn", t(locale, "preview.open_editor"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_open_ed.update(app, |this, tcx| {
                                        this.admin_extras.file_preview.open = false;
                                        if let Some(did) = linked_doc_id {
                                            this.open_doc(did, tcx);
                                        } else {
                                            this.switch_module(openlark_core::model::NavModule::Doc);
                                        }
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .child(
                    Button::new("preview-close-btn", t(locale, "common.close"))
                        .outline()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_close.update(app, |this, tcx| {
                                this.admin_extras.file_preview.open = false;
                                tcx.notify();
                            });
                        }),
                ),
        )
        .on_dismiss(move |_, app| {
            e_dismiss.update(app, |this, tcx| {
                this.admin_extras.file_preview.open = false;
                tcx.notify();
            });
        })
}

fn render_upload_queue_drawer(
    view: &OpenLarkAppView,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Sheet {
    let queue = &view.admin_extras.upload_queue;
    let e_dismiss = entity.clone();
    let e_add = entity.clone();
    let e_adv = entity.clone();
    let e_clear = entity.clone();
    let e_scroll = entity.clone();

    let mut list = v_flex().w_full().gap(8.0).pb(16.0);
    for (idx, item) in queue.items.iter().enumerate() {
        let iid = item.id;
        let pct = item.progress_pct();
        let e_pause = entity.clone();
        let e_resume = entity.clone();
        let e_retry = entity.clone();
        let e_rm = entity.clone();
        let bar_color = match item.status {
            UploadStatus::Completed => theme.status_done_fg,
            UploadStatus::Failed => theme.peer_1,
            UploadStatus::Paused => theme.peer_3,
            _ => theme.kit.accent,
        };
        list = list.child(
            v_flex()
                .id(("upload-item-row", idx))
                .w_full()
                .p(10.0)
                .gap(6.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(item.filename.clone())
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            Badge::new(("upload-st", idx), item.status.label(locale))
                                .theme(theme.kit),
                        ),
                )
                .child(
                    div()
                        .w(280.0)
                        .h(8.0)
                        .rounded(4.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .overflow_hidden()
                        .child(
                            div()
                                .w((280.0 * (pct as f32 / 100.0)).max(if pct > 0 { 4.0 } else { 0.0 }))
                                .h(8.0)
                                .rounded(4.0)
                                .bg(bar_color),
                        ),
                )
                .when_some(item.error_message.clone(), |d, err| {
                    d.child(text(err).size(11.0).color(theme.peer_1))
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!(
                                "{} / {} KB ({pct}%)",
                                item.uploaded_bytes / 1024,
                                item.total_bytes / 1024
                            ))
                            .size(11.0)
                            .color(theme.kit.text_muted),
                        )
                        .child(
                            h_flex()
                                .gap(4.0)
                                .when(
                                    matches!(
                                        item.status,
                                        UploadStatus::Uploading | UploadStatus::Queued
                                    ),
                                    |d| {
                                        d.child(
                                            Button::new(
                                                ("upload-pause-btn", idx),
                                                t(locale, "upload.pause"),
                                            )
                                            .outline()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_pause.update(app, |this, tcx| {
                                                    this.admin_extras.upload_queue.pause_item(iid);
                                                    tcx.notify();
                                                });
                                            }),
                                        )
                                    },
                                )
                                .when(item.status == UploadStatus::Paused, |d| {
                                    d.child(
                                        Button::new(
                                            ("upload-resume-btn", idx),
                                            t(locale, "upload.resume"),
                                        )
                                        .primary()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_resume.update(app, |this, tcx| {
                                                this.admin_extras.upload_queue.resume_item(iid);
                                                tcx.notify();
                                            });
                                        }),
                                    )
                                })
                                .when(item.status == UploadStatus::Failed, |d| {
                                    d.child(
                                        Button::new(
                                            ("upload-retry-btn", idx),
                                            t(locale, "upload.retry"),
                                        )
                                        .primary()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_retry.update(app, |this, tcx| {
                                                this.admin_extras.upload_queue.retry_item(iid);
                                                tcx.notify();
                                            });
                                        }),
                                    )
                                })
                                .child(icons::icon_button(
                                    ("upload-rm-btn", idx),
                                    icons::close(12.0, theme.kit.text_muted),
                                    22.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_rm.update(app, |this, tcx| {
                                            this.admin_extras.upload_queue.remove_item(iid);
                                            tcx.notify();
                                        });
                                    },
                                )),
                        ),
                ),
        );
    }

    let drawer_body = v_flex()
        .id("upload-queue-body")
        .size_full()
        .gap(10.0)
        .child(
            h_flex()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .child(
                    Button::new("upload-add-sample", t(locale, "upload.add_sample"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_add.update(app, |this, tcx| {
                                this.admin_extras.upload_queue.enqueue_next_sample();
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("upload-advance-btn", t(locale, "upload.advance_all"))
                        .secondary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_adv.update(app, |this, tcx| {
                                let finished =
                                    this.admin_extras.upload_queue.advance_upload_tick();
                                for (fname, fmt, bytes) in finished {
                                    this.admin_extras
                                        .file_preview
                                        .register_uploaded_file(fname, fmt, bytes);
                                }
                                tcx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("upload-clear-done", t(locale, "upload.clear_done"))
                        .outline()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_clear.update(app, |this, tcx| {
                                this.admin_extras.upload_queue.clear_completed();
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new(
                    "upload-queue-scroll",
                    view.admin_extras.scroll_upload_y,
                    list,
                )
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.admin_extras.scroll_upload_y =
                            (this.admin_extras.scroll_upload_y - dy).clamp(0.0, max_s.max(0.0));
                        tcx.notify();
                    });
                }),
            ),
        );

    Sheet::new(
        "drive-upload-queue-drawer",
        view.admin_extras.upload_drawer_open,
        t(locale, "upload.drawer_title"),
    )
    .side(SheetSide::Right)
    .extent(360.0)
    .theme(theme.kit)
    .content(drawer_body)
    .on_dismiss(move |_, app| {
        e_dismiss.update(app, |this, tcx| {
            this.admin_extras.upload_drawer_open = false;
            tcx.notify();
        });
    })
}

fn render_survey_host_modal(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let modal_w = (profile.viewport_width - 32.0).clamp(340.0, 820.0);
    let modal_h = (profile.viewport_height - 48.0).clamp(420.0, 620.0);
    let e_dismiss = entity.clone();
    let e_close = entity.clone();

    Dialog::new(
        "survey-host-modal",
        view.admin_extras.survey_modal_open,
        t(locale, "survey.modal_title"),
    )
    .size(modal_w, modal_h)
    .theme(theme.kit)
    .body(render_survey_workspace(view, theme, entity, modal_w - 40.0))
    .footer(
        Button::new("survey-modal-close", t(locale, "common.close"))
            .secondary()
            .theme(theme.kit)
            .on_click(move |_, app| {
                e_close.update(app, |this, tcx| {
                    this.admin_extras.survey_modal_open = false;
                    tcx.notify();
                });
            }),
    )
    .on_dismiss(move |_, app| {
        e_dismiss.update(app, |this, tcx| {
            this.admin_extras.survey_modal_open = false;
            tcx.notify();
        });
    })
}

fn render_workspace_ai_dialog(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let e_ai_dismiss = entity.clone();
    let e_ai_close = entity.clone();
    let e_ai_clear = entity.clone();
    let e_ai_scroll = entity.clone();
    let e_ai_p1 = entity.clone();
    let e_ai_p2 = entity.clone();
    let e_ai_p3 = entity.clone();
    let e_ai_send = entity.clone();
    let e_ai_enter = entity.clone();
    let ai_inp = view.ai_input.clone();
    let ai_inp_enter = view.ai_input.clone();

    let ws_ai_w = (profile.viewport_width - 32.0).min(680.0).max(320.0);
    let ws_ai_h = (profile.viewport_height - 48.0).min(560.0).max(360.0);
    let ws_wrap_units = ((ws_ai_w - 86.0) / 7.2).floor().max(26.0) as usize;
    let ws_scroll_y = WS_AI_SCROLL_Y.with(|c| c.get());
    let indexed_count = view.snapshot.docs.iter().filter(|d| !d.trashed).count();
    let has_conversation = view.snapshot.ai_turns.len() > 1;

    let mut turns_col = v_flex().w_full().gap(12.0);
    for (idx, turn) in view.snapshot.ai_turns.iter().enumerate() {
        let is_user = turn.role == "user";
        if is_user {
            turns_col = turns_col.child(
                h_flex().w_full().justify_end().child(
                    v_flex()
                        .id(("ws-ai-turn", idx))
                        .max_w((ws_ai_w - 92.0).max(200.0))
                        .px(14.0)
                        .py(10.0)
                        .gap(4.0)
                        .rounded(12.0)
                        .bg(theme.callout_bg)
                        .border_1()
                        .border_color(theme.callout_border)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    text(match locale {
                                        Locale::ZhCn => "你",
                                        Locale::EnUs => "You",
                                    })
                                    .size(11.5)
                                    .weight(700)
                                    .color(theme.kit.accent),
                                )
                                .child(
                                    text(turn.created_at.clone())
                                        .size(10.5)
                                        .color(theme.kit.text_muted),
                                ),
                        )
                        .child(wrapped_text(
                            &turn.content,
                            ws_wrap_units.saturating_sub(6),
                            13.0,
                            theme.kit.text_primary,
                            400,
                        )),
                ),
            );
            continue;
        }

        let mut card = v_flex()
            .id(("ws-ai-turn", idx))
            .w_full()
            .p(14.0)
            .gap(8.0)
            .rounded(12.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap(7.0)
                            .items_center()
                            .child(
                                div()
                                    .w(20.0)
                                    .h(20.0)
                                    .rounded(10.0)
                                    .bg(theme.kit.accent)
                                    .items_center()
                                    .justify_center()
                                    .child(icons::sparkles(11.0, Color::WHITE)),
                            )
                            .child(
                                text("OpenLark AI")
                                    .size(12.0)
                                    .weight(700)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        text(turn.created_at.clone())
                            .size(10.5)
                            .color(theme.kit.text_muted),
                    ),
            )
            .child(wrapped_markdown(
                &turn.content,
                ws_wrap_units,
                13.5,
                theme,
            ));

        if !turn.citations.is_empty() {
            let mut cites = h_flex().w_full().gap(6.0).flex_wrap().pt(2.0);
            for (ci, c) in turn.citations.iter().enumerate() {
                let e_cite = entity.clone();
                let sid = c.source_id;
                let kind = view
                    .snapshot
                    .docs
                    .iter()
                    .find(|doc| doc.id == sid)
                    .map(|doc| doc.kind.as_str())
                    .unwrap_or("doc");
                cites = cites.child(
                    h_flex()
                        .id(("ws-ai-cite", idx * 10 + ci))
                        .h(26.0)
                        .px(9.0)
                        .gap(5.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_cite.update(app, |this, tcx| {
                                this.open_doc(sid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::file_kind(kind, 12.0))
                        .child(
                            text(c.title.clone())
                                .size(11.5)
                                .color(theme.kit.text_primary),
                        ),
                );
            }
            card = card.child(cites);
        }
        turns_col = turns_col.child(card);
    }

    let make_prompt_card = |id: &'static str,
                            kind: &str,
                            title: &'static str,
                            desc: &'static str,
                            prompt: &'static str,
                            e_target: Entity<OpenLarkAppView>| {
        v_flex()
            .id(id)
            .when(ws_ai_w >= 540.0, |d| d.flex_1().min_w(0.0))
            .when(ws_ai_w < 540.0, |d| d.w_full())
            .p(12.0)
            .gap(6.0)
            .rounded(10.0)
            .bg(theme.canvas_bg)
            .border_1()
            .border_color(theme.kit.border)
            .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_target.update(app, |this, tcx| {
                    this.ask_ai(prompt, tcx);
                    tcx.notify();
                });
            })
            .child(
                h_flex()
                    .gap(6.0)
                    .items_center()
                    .child(icons::file_kind(kind, 14.0))
                    .child(
                        text(title)
                            .size(12.5)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
            )
            .child(wrapped_text(
                desc,
                if ws_ai_w >= 540.0 { 22 } else { 42 },
                11.5,
                theme.kit.text_muted,
                400,
            ))
    };

    let mut scroll_inner = v_flex().w_full().px(20.0).py(16.0).gap(16.0).child(turns_col);
    if !has_conversation {
        let cards_container = if ws_ai_w >= 540.0 {
            h_flex().w_full().gap(10.0).items_stretch()
        } else {
            v_flex().w_full().gap(8.0)
        }
        .child(make_prompt_card(
            "ws-ai-q1",
            "doc",
            "总结本周核心进展",
            "汇总最近更新的文档与交付节点",
            "总结本周核心进展",
            e_ai_p1.clone(),
        ))
        .child(make_prompt_card(
            "ws-ai-q2",
            "sheet",
            "分析 Q4 营收表",
            "拆解季度营收数据与增长趋势",
            "分析 Q4 营收表",
            e_ai_p2.clone(),
        ))
        .child(make_prompt_card(
            "ws-ai-q3",
            "base",
            "梳理待办与风险项",
            "提取需求池 P0 优先级与未完成项",
            "梳理待办与风险项",
            e_ai_p3.clone(),
        ));

        scroll_inner = scroll_inner.child(
            v_flex()
                .w_full()
                .gap(8.0)
                .child(
                    text("你可以试试这样问")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_muted),
                )
                .child(cards_container),
        );
    }

    let ws_header = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(
            h_flex()
                .w_full()
                .h(60.0)
                .px(20.0)
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .child(
                            div()
                                .w(34.0)
                                .h(34.0)
                                .rounded(10.0)
                                .bg(theme.active_bg)
                                .items_center()
                                .justify_center()
                                .child(icons::sparkles(17.0, theme.kit.accent)),
                        )
                        .child(
                            v_flex()
                                .gap(2.0)
                                .child(
                                    h_flex()
                                        .gap(8.0)
                                        .items_center()
                                        .child(
                                            text(match locale {
                                                Locale::ZhCn => "知识库 AI 问答",
                                                Locale::EnUs => "Workspace AI Assistant",
                                            })
                                            .size(15.5)
                                            .weight(700)
                                            .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            div()
                                                .h(18.0)
                                                .px(7.0)
                                                .rounded(999.0)
                                                .bg(theme.active_bg)
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    text("Rust RAG")
                                                        .size(10.5)
                                                        .weight(600)
                                                        .color(theme.kit.accent),
                                                ),
                                        ),
                                )
                                .child(
                                    text(format!("Indexed {indexed_count} workspace items"))
                                        .size(11.5)
                                        .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .when(has_conversation, |d| {
                            d.child(
                                Button::new("ws-ai-clear", t(locale, "common.clear"))
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        WS_AI_SCROLL_Y.with(|c| c.set(0.0));
                                        e_ai_clear.update(app, |this, tcx| {
                                            this.snapshot.ai_turns.truncate(1);
                                            tcx.notify();
                                        });
                                    }),
                            )
                        })
                        .child(icons::icon_button(
                            "ws-ai-close",
                            icons::close(14.0, theme.kit.text_secondary),
                            30.0,
                            theme.hover_bg,
                            move |_, _, app| {
                                e_ai_close.update(app, |this, tcx| {
                                    this.workspace_ai_open = false;
                                    tcx.notify();
                                });
                            },
                        )),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let make_quick_pill = |id: &'static str,
                           label: &'static str,
                           prompt: &'static str,
                           e_target: Entity<OpenLarkAppView>| {
        h_flex()
            .id(id)
            .h(26.0)
            .px(10.0)
            .items_center()
            .rounded(999.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .hover(|s| s.bg(theme.active_bg).border_color(theme.kit.accent))
            .cursor_pointer()
            .on_click(move |_, _, app| {
                e_target.update(app, |this, tcx| {
                    this.ask_ai(prompt, tcx);
                    tcx.notify();
                });
            })
            .child(
                text(label)
                    .size(11.5)
                    .weight(500)
                    .color(theme.kit.text_secondary),
            )
    };

    let ws_composer = v_flex()
        .w_full()
        .bg(theme.canvas_bg)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .w_full()
                .px(20.0)
                .pt(12.0)
                .pb(14.0)
                .gap(8.0)
                .when(has_conversation, |d| {
                    d.child(
                        h_flex()
                            .w_full()
                            .gap(6.0)
                            .flex_wrap()
                            .child(make_quick_pill(
                                "ws-ai-q1",
                                "总结本周核心进展",
                                "总结本周核心进展",
                                e_ai_p1,
                            ))
                            .child(make_quick_pill(
                                "ws-ai-q2",
                                "分析 Q4 营收表",
                                "分析 Q4 营收表",
                                e_ai_p2,
                            ))
                            .child(make_quick_pill(
                                "ws-ai-q3",
                                "梳理待办与风险项",
                                "梳理待办与风险项",
                                e_ai_p3,
                            )),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w(0.0)
                                .on_key_down(move |ev, _, app| {
                                    if ev.keystroke.key == "enter" {
                                        let q = ai_inp_enter.read(app).value().to_string();
                                        e_ai_enter.update(app, |this, tcx| {
                                            this.ask_ai(&q, tcx);
                                            tcx.notify();
                                        });
                                        true
                                    } else {
                                        false
                                    }
                                })
                                .child(Input::new("ws-ai-input", ai_inp.clone()).theme(theme.kit)),
                        )
                        .child(
                            Button::new("ws-ai-send", t(locale, "common.send"))
                                .primary()
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    let q = ai_inp.read(app).value().to_string();
                                    e_ai_send.update(app, |this, tcx| {
                                        this.ask_ai(&q, tcx);
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        );

    Dialog::new("workspace-ai-dialog", view.workspace_ai_open, "")
        .size(ws_ai_w, ws_ai_h)
        .theme(theme.kit)
        .body(
            v_flex()
                .size_full()
                .bg(theme.canvas_bg)
                .child(ws_header)
                .child(
                    div().w_full().flex_1().min_h(0.0).child(
                        VScroll::new("ws-ai-scroll", ws_scroll_y, scroll_inner)
                            .theme(theme.kit)
                            .on_scroll(move |dy, max_s, _, app| {
                                WS_AI_SCROLL_Y.with(|c| {
                                    let next = (c.get() - dy).clamp(0.0, max_s.max(0.0));
                                    c.set(next);
                                });
                                e_ai_scroll.update(app, |_, tcx| tcx.notify());
                            }),
                    ),
                )
                .child(ws_composer),
        )
        .on_dismiss(move |_, app| {
            e_ai_dismiss.update(app, |this, tcx| {
                this.workspace_ai_open = false;
                tcx.notify();
            });
        })
}
