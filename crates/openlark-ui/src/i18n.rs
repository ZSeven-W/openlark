//! Bilingual Chinese (`zh-CN`) / English (`en-US`) internationalization catalog for OpenLark UI.

use openlark_core::model::NavModule;

/// Active display locale for the OpenLark UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    ZhCn,
    EnUs,
}

impl Locale {
    /// Toggle between Simplified Chinese and English.
    pub fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        }
    }

    /// BCP-47 language tag.
    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }

    /// Compact switcher badge showing current / alternate language.
    pub fn switch_label(self) -> &'static str {
        match self {
            Self::ZhCn => "中 / EN",
            Self::EnUs => "EN / 中",
        }
    }

    /// Human-readable display name.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
        }
    }
}

/// Localized navigation label for `NavModule`.
pub fn nav_label(locale: Locale, module: NavModule) -> &'static str {
    match (locale, module) {
        (Locale::ZhCn, NavModule::Home) => "主页",
        (Locale::EnUs, NavModule::Home) => "Home",
        (Locale::ZhCn, NavModule::Drive) => "云盘",
        (Locale::EnUs, NavModule::Drive) => "Drive",
        (Locale::ZhCn, NavModule::Wiki) => "知识库",
        (Locale::EnUs, NavModule::Wiki) => "Wiki",
        (Locale::ZhCn, NavModule::Ai) => "知识库 AI 问答",
        (Locale::EnUs, NavModule::Ai) => "Workspace AI",
        (Locale::ZhCn, NavModule::Recent) => "最近访问",
        (Locale::EnUs, NavModule::Recent) => "Recent",
        (Locale::ZhCn, NavModule::Favorites) => "收藏",
        (Locale::EnUs, NavModule::Favorites) => "Starred",
        (Locale::ZhCn, NavModule::Org) => "组织架构",
        (Locale::EnUs, NavModule::Org) => "Organization",
        (Locale::ZhCn, NavModule::Trash) => "回收站",
        (Locale::EnUs, NavModule::Trash) => "Trash",
        (Locale::ZhCn, NavModule::Doc) => "云文档",
        (Locale::EnUs, NavModule::Doc) => "Docs",
        (Locale::ZhCn, NavModule::Sheet) => "电子表格",
        (Locale::EnUs, NavModule::Sheet) => "Sheets",
        (Locale::ZhCn, NavModule::Base) => "多维表格",
        (Locale::EnUs, NavModule::Base) => "Base",
        (Locale::ZhCn, NavModule::Slides) => "幻灯片",
        (Locale::EnUs, NavModule::Slides) => "Slides",
        (Locale::ZhCn, NavModule::Whiteboard) => "画板",
        (Locale::EnUs, NavModule::Whiteboard) => "Whiteboard",
        (Locale::ZhCn, NavModule::Design) => "设计稿",
        (Locale::EnUs, NavModule::Design) => "Design",
    }
}

/// Compact localized navigation label for mobile tab bars.
pub fn nav_short_label(locale: Locale, module: NavModule) -> &'static str {
    match (locale, module) {
        (Locale::ZhCn, NavModule::Ai) => "AI 问答",
        (Locale::EnUs, NavModule::Ai) => "AI",
        _ => nav_label(locale, module),
    }
}

/// Localized document kind label.
pub fn doc_kind_label(locale: Locale, kind: &str) -> &'static str {
    match (locale, kind) {
        (Locale::ZhCn, "sheet") => "表格",
        (Locale::EnUs, "sheet") => "Sheet",
        (Locale::ZhCn, "base") => "多维表格",
        (Locale::EnUs, "base") => "Base",
        (Locale::ZhCn, "slides") => "幻灯片",
        (Locale::EnUs, "slides") => "Slides",
        (Locale::ZhCn, "board" | "whiteboard") => "画板",
        (Locale::EnUs, "board" | "whiteboard") => "Board",
        (Locale::ZhCn, "design" | "openpencil") => "设计稿",
        (Locale::EnUs, "design" | "openpencil") => "Design",
        (Locale::ZhCn, "folder") => "文件夹",
        (Locale::EnUs, "folder") => "Folder",
        (Locale::ZhCn, _) => "文档",
        (Locale::EnUs, _) => "Doc",
    }
}

struct TranslationEntry {
    key: &'static str,
    zh_cn: &'static str,
    en_us: &'static str,
}

const CATALOG: &[TranslationEntry] = &[
    // ── Common actions ───────────────────────────────────────────────────────
    TranslationEntry { key: "common.cancel", zh_cn: "取消", en_us: "Cancel" },
    TranslationEntry { key: "common.close", zh_cn: "关闭", en_us: "Close" },
    TranslationEntry { key: "common.done", zh_cn: "完成", en_us: "Done" },
    TranslationEntry { key: "common.save", zh_cn: "保存", en_us: "Save" },
    TranslationEntry { key: "common.create", zh_cn: "新建", en_us: "Create" },
    TranslationEntry { key: "common.delete", zh_cn: "删除", en_us: "Delete" },
    TranslationEntry { key: "common.edit", zh_cn: "编辑", en_us: "Edit" },
    TranslationEntry { key: "common.rename", zh_cn: "重命名", en_us: "Rename" },
    TranslationEntry { key: "common.duplicate", zh_cn: "副本", en_us: "Copy" },
    TranslationEntry { key: "common.share", zh_cn: "分享", en_us: "Share" },
    TranslationEntry { key: "common.search", zh_cn: "搜索", en_us: "Search" },
    TranslationEntry { key: "common.preview", zh_cn: "预览", en_us: "Preview" },
    TranslationEntry { key: "common.download", zh_cn: "下载", en_us: "Download" },
    TranslationEntry { key: "common.export", zh_cn: "导出", en_us: "Export" },
    TranslationEntry { key: "common.test", zh_cn: "测试", en_us: "Test" },
    TranslationEntry { key: "common.add", zh_cn: "添加", en_us: "Add" },
    TranslationEntry { key: "common.enabled", zh_cn: "已启用", en_us: "Enabled" },
    TranslationEntry { key: "common.disabled", zh_cn: "已禁用", en_us: "Disabled" },
    TranslationEntry { key: "common.current", zh_cn: "当前", en_us: "Current" },
    TranslationEntry { key: "common.clear", zh_cn: "清空", en_us: "Clear" },
    TranslationEntry { key: "common.submit", zh_cn: "提交", en_us: "Submit" },
    TranslationEntry { key: "common.send", zh_cn: "发送", en_us: "Send" },
    TranslationEntry { key: "common.more", zh_cn: "更多", en_us: "More" },
    TranslationEntry { key: "common.saved", zh_cn: "已保存", en_us: "Saved" },
    TranslationEntry { key: "common.locked", zh_cn: "已锁定", en_us: "Locked" },
    TranslationEntry { key: "common.connected", zh_cn: "已连接", en_us: "Connected" },
    TranslationEntry { key: "common.local_mode", zh_cn: "本地模式", en_us: "Local Mode" },

    // ── Shell sidebar & topbar ───────────────────────────────────────────────
    TranslationEntry { key: "shell.brand_sub", zh_cn: "云文档", en_us: "Docs" },
    TranslationEntry { key: "shell.search_placeholder", zh_cn: "搜索标题和正文", en_us: "Search titles & body" },
    TranslationEntry { key: "shell.quick_views", zh_cn: "快捷视图", en_us: "Quick Views" },
    TranslationEntry { key: "shell.pinned_docs", zh_cn: "置顶文档", en_us: "Pinned Docs" },
    TranslationEntry { key: "shell.no_pinned_docs", zh_cn: "暂无置顶文档", en_us: "No pinned docs" },
    TranslationEntry { key: "shell.my_library", zh_cn: "我的文档库", en_us: "My Library" },
    TranslationEntry { key: "shell.suite_tools", zh_cn: "快捷工具", en_us: "Quick Tools" },
    TranslationEntry { key: "shell.collab_suite", zh_cn: "协作套件", en_us: "Workspace Suite" },
    TranslationEntry { key: "shell.survey_entry", zh_cn: "问卷表单", en_us: "Surveys" },
    TranslationEntry { key: "shell.security_entry", zh_cn: "账号与安全", en_us: "Account & Security" },
    TranslationEntry { key: "shell.uploads_entry", zh_cn: "上传队列", en_us: "Upload Queue" },
    TranslationEntry { key: "shell.comments", zh_cn: "评论", en_us: "Comments" },
    TranslationEntry { key: "shell.peers_online", zh_cn: "人协同中", en_us: "online" },
    TranslationEntry { key: "shell.api", zh_cn: "API", en_us: "API" },
    TranslationEntry { key: "shell.security_short", zh_cn: "安全", en_us: "Security" },
    TranslationEntry { key: "shell.uploads_short", zh_cn: "上传", en_us: "Uploads" },
    TranslationEntry { key: "shell.survey_short", zh_cn: "问卷", en_us: "Survey" },

    // ── Overlays (existing & new) ────────────────────────────────────────────
    TranslationEntry { key: "overlay.global_search", zh_cn: "全局搜索空间", en_us: "Global Workspace Search" },
    TranslationEntry { key: "overlay.search_empty", zh_cn: "未找到匹配的文档或正文内容", en_us: "No matching documents found" },
    TranslationEntry { key: "overlay.search_clear", zh_cn: "清空搜索词", en_us: "Clear Search" },
    TranslationEntry { key: "overlay.search_hint", zh_cn: "↑↓ 选择 · Enter 打开 · Esc 关闭", en_us: "↑↓ Navigate · Enter Open · Esc Close" },
    TranslationEntry { key: "overlay.create_doc", zh_cn: "新建协同文档", en_us: "New Collaborative File" },
    TranslationEntry { key: "overlay.create_confirm", zh_cn: "创建并打开", en_us: "Create & Open" },
    TranslationEntry { key: "overlay.server_title", zh_cn: "连接纯 Rust 后端服务", en_us: "Connect Rust Backend Server" },
    TranslationEntry { key: "overlay.server_connect", zh_cn: "连接并同步", en_us: "Connect & Sync" },
    TranslationEntry { key: "overlay.templates_title", zh_cn: "模板库 · 选择模板快速新建", en_us: "Templates · Quick Start" },
    TranslationEntry { key: "overlay.rename_title", zh_cn: "重命名", en_us: "Rename" },
    TranslationEntry { key: "overlay.rename_save", zh_cn: "保存名称", en_us: "Save Name" },
    TranslationEntry { key: "overlay.wiki_create", zh_cn: "新建知识库", en_us: "Create Wiki Space" },
    TranslationEntry { key: "overlay.account_ws", zh_cn: "账号与工作空间", en_us: "Account & Workspaces" },
    TranslationEntry { key: "overlay.new_ws", zh_cn: "+ 新建空间", en_us: "+ New Space" },
    TranslationEntry { key: "overlay.connect_srv", zh_cn: "连接 Rust 服务端", en_us: "Connect Rust Server" },
    TranslationEntry { key: "overlay.open_security", zh_cn: "账号登录与安全设置", en_us: "Login & Security Settings" },
    TranslationEntry { key: "overlay.share_title", zh_cn: "分享与协作权限", en_us: "Share & Permissions" },
    TranslationEntry { key: "overlay.share_invite", zh_cn: "邀请", en_us: "Invite" },
    TranslationEntry { key: "overlay.share_collabs", zh_cn: "文档协作者", en_us: "Collaborators" },
    TranslationEntry { key: "overlay.share_link_perm", zh_cn: "链接分享权限", en_us: "Link Sharing" },
    TranslationEntry { key: "overlay.share_org_link", zh_cn: "获得链接的组织成员", en_us: "Org members with link" },
    TranslationEntry { key: "overlay.share_copy_link", zh_cn: "复制文档链接", en_us: "Copy Document Link" },

    // ── Account Login & Security Settings Modal ──────────────────────────────
    TranslationEntry { key: "sec.modal_title", zh_cn: "账号登录与安全设置", en_us: "Account Login & Security Settings" },
    TranslationEntry { key: "sec.tab.auth", zh_cn: "登录 / 认证", en_us: "Sign In / Auth" },
    TranslationEntry { key: "sec.tab.mfa", zh_cn: "MFA / TOTP", en_us: "MFA / TOTP" },
    TranslationEntry { key: "sec.tab.pat", zh_cn: "访问令牌 (PAT)", en_us: "Access Tokens (PAT)" },
    TranslationEntry { key: "sec.tab.sessions", zh_cn: "活跃会话", en_us: "Active Sessions" },
    TranslationEntry { key: "sec.tab.passkeys", zh_cn: "通行密钥 (Passkey)", en_us: "Passkeys (WebAuthn)" },
    TranslationEntry { key: "auth.login", zh_cn: "账号登录", en_us: "Sign In" },
    TranslationEntry { key: "auth.signup", zh_cn: "注册账号", en_us: "Sign Up" },
    TranslationEntry { key: "auth.sso", zh_cn: "企业单点登录 (SSO)", en_us: "Enterprise SSO" },
    TranslationEntry { key: "auth.forgot", zh_cn: "忘记密码", en_us: "Forgot Password" },
    TranslationEntry { key: "auth.email", zh_cn: "工作邮箱", en_us: "Work Email" },
    TranslationEntry { key: "auth.password", zh_cn: "密码", en_us: "Password" },
    TranslationEntry { key: "auth.display_name", zh_cn: "显示名称", en_us: "Display Name" },
    TranslationEntry { key: "auth.sign_in_btn", zh_cn: "立即登录", en_us: "Sign In" },
    TranslationEntry { key: "auth.sign_up_btn", zh_cn: "创建账号", en_us: "Create Account" },
    TranslationEntry { key: "auth.sign_out_btn", zh_cn: "退出登录", en_us: "Sign Out" },
    TranslationEntry { key: "auth.sso_oidc", zh_cn: "使用 OIDC 登录", en_us: "Continue with OIDC" },
    TranslationEntry { key: "auth.sso_saml", zh_cn: "使用 SAML 2.0 登录", en_us: "Continue with SAML 2.0" },
    TranslationEntry { key: "auth.sso_passkey", zh_cn: "使用 Passkey / WebAuthn 登录", en_us: "Continue with Passkey / WebAuthn" },
    TranslationEntry { key: "auth.send_reset", zh_cn: "发送密码重置链接", en_us: "Send Password Reset Link" },
    TranslationEntry { key: "auth.signed_in_as", zh_cn: "当前登录账号", en_us: "Signed in as" },
    TranslationEntry { key: "auth.demo_fallback", zh_cn: "离线时自动启用本地安全演示模式", en_us: "Uses local demo fallback when offline" },

    TranslationEntry { key: "mfa.title", zh_cn: "双因素认证 (TOTP Authenticator)", en_us: "Two-Factor Auth (TOTP Authenticator)" },
    TranslationEntry { key: "mfa.setup_uri", zh_cn: "配置 URI / 二维码载荷", en_us: "Provisioning URI / QR Payload" },
    TranslationEntry { key: "mfa.secret_label", zh_cn: "Base32 密钥", en_us: "Base32 Secret" },
    TranslationEntry { key: "mfa.verify_code", zh_cn: "6 位动态验证码", en_us: "6-Digit Verification Code" },
    TranslationEntry { key: "mfa.verify_enable", zh_cn: "验证并启用 MFA", en_us: "Verify & Enable MFA" },
    TranslationEntry { key: "mfa.disable", zh_cn: "停用 MFA", en_us: "Disable MFA" },
    TranslationEntry { key: "mfa.regenerate", zh_cn: "刷新密钥", en_us: "Regenerate Secret" },
    TranslationEntry { key: "mfa.backup_codes", zh_cn: "一次性备用恢复码", en_us: "One-Time Backup Codes" },

    TranslationEntry { key: "pat.title", zh_cn: "个人访问令牌 (Personal Access Tokens)", en_us: "Personal Access Tokens (PAT)" },
    TranslationEntry { key: "pat.create_btn", zh_cn: "+ 创建新令牌", en_us: "+ Create Token" },
    TranslationEntry { key: "pat.revoke", zh_cn: "吊销", en_us: "Revoke" },
    TranslationEntry { key: "pat.copy_once_warn", zh_cn: "明文令牌仅显示一次，请妥善保存：", en_us: "Token shown once only — copy it now:" },
    TranslationEntry { key: "pat.scope_label", zh_cn: "权限范围", en_us: "Scopes" },
    TranslationEntry { key: "pat.expiry_label", zh_cn: "有效期", en_us: "Expiry" },

    TranslationEntry { key: "sessions.title", zh_cn: "活跃登录会话", en_us: "Active Login Sessions" },
    TranslationEntry { key: "sessions.revoke_others", zh_cn: "吊销其他全部会话", en_us: "Revoke All Other Sessions" },
    TranslationEntry { key: "sessions.revoke", zh_cn: "下线", en_us: "Revoke" },
    TranslationEntry { key: "sessions.current_badge", zh_cn: "当前设备", en_us: "This Device" },

    TranslationEntry { key: "passkey.title", zh_cn: "WebAuthn 通行密钥 (Passkeys)", en_us: "WebAuthn Passkeys" },
    TranslationEntry { key: "passkey.register_btn", zh_cn: "+ 注册新 Passkey", en_us: "+ Register Passkey" },
    TranslationEntry { key: "passkey.remove", zh_cn: "移除", en_us: "Remove" },

    // ── Enterprise Governance Admin Console (org.rs) ─────────────────────────
    TranslationEntry { key: "org.title", zh_cn: "企业治理与组织管理后台", en_us: "Enterprise Governance & Org Console" },
    TranslationEntry { key: "org.badge", zh_cn: "企业安全与治理", en_us: "Enterprise Governance" },
    TranslationEntry { key: "org.invite_btn", zh_cn: "+ 邀请成员", en_us: "+ Invite Member" },
    TranslationEntry { key: "org.open_survey", zh_cn: "问卷管理", en_us: "Survey Builder" },
    TranslationEntry { key: "org.tab.directory", zh_cn: "组织成员", en_us: "Directory" },
    TranslationEntry { key: "org.tab.audit", zh_cn: "审计日志", en_us: "Audit Logs" },
    TranslationEntry { key: "org.tab.dlp", zh_cn: "DLP 防泄漏", en_us: "DLP Rules" },
    TranslationEntry { key: "org.tab.quota", zh_cn: "存储配额", en_us: "Storage Quota" },
    TranslationEntry { key: "org.tab.webhooks", zh_cn: "Webhooks", en_us: "Webhooks" },
    TranslationEntry { key: "org.tab.notifications", zh_cn: "通知渠道", en_us: "Notifications" },
    TranslationEntry { key: "org.tab.openapi", zh_cn: "OpenAPI 调试", en_us: "OpenAPI Explorer" },
    TranslationEntry { key: "org.tab.iam", zh_cn: "IAM 与目录同步", en_us: "IAM & Directory Sync" },
    TranslationEntry { key: "org.all_members", zh_cn: "全部成员", en_us: "All Members" },
    TranslationEntry { key: "org.stat.members", zh_cn: "组织成员", en_us: "Org Members" },
    TranslationEntry { key: "org.stat.depts", zh_cn: "组织部门", en_us: "Departments" },
    TranslationEntry { key: "org.stat.mfa", zh_cn: "MFA 安全覆盖", en_us: "MFA Coverage" },
    TranslationEntry { key: "org.col.member", zh_cn: "成员与邮箱", en_us: "Member & Email" },
    TranslationEntry { key: "org.col.role_sec", zh_cn: "部门 / 角色（点击切换） / 安全状态", en_us: "Dept / Role (click) / Security" },
    TranslationEntry { key: "org.role.owner", zh_cn: "所有者", en_us: "Owner" },
    TranslationEntry { key: "org.role.admin", zh_cn: "管理员", en_us: "Admin" },
    TranslationEntry { key: "org.role.member", zh_cn: "普通成员", en_us: "Member" },
    TranslationEntry { key: "org.mfa.on", zh_cn: "MFA 已启用", en_us: "MFA Enabled" },
    TranslationEntry { key: "org.mfa.off", zh_cn: "未启用 MFA", en_us: "MFA Off" },

    TranslationEntry { key: "audit.title", zh_cn: "安全审计日志", en_us: "Security Audit Logs" },
    TranslationEntry { key: "audit.export_csv", zh_cn: "导出 CSV", en_us: "Export CSV" },
    TranslationEntry { key: "audit.export_json", zh_cn: "导出 JSON", en_us: "Export JSON" },
    TranslationEntry { key: "audit.filter_all", zh_cn: "全部操作", en_us: "All Actions" },
    TranslationEntry { key: "audit.col.actor", zh_cn: "操作人", en_us: "Actor" },
    TranslationEntry { key: "audit.col.action", zh_cn: "操作事件", en_us: "Action" },
    TranslationEntry { key: "audit.col.resource", zh_cn: "目标资源", en_us: "Resource" },
    TranslationEntry { key: "audit.col.ip", zh_cn: "来源 IP", en_us: "Source IP" },
    TranslationEntry { key: "audit.col.time", zh_cn: "时间", en_us: "Timestamp" },

    TranslationEntry { key: "dlp.title", zh_cn: "数据防泄漏 (DLP) 规则引擎", en_us: "Data Loss Prevention (DLP) Rules" },
    TranslationEntry { key: "dlp.add_rule", zh_cn: "+ 新增 DLP 规则", en_us: "+ Add DLP Rule" },
    TranslationEntry { key: "dlp.run_scan", zh_cn: "运行文本合规检测", en_us: "Run Compliance Check" },
    TranslationEntry { key: "dlp.action.block", zh_cn: "阻断 (Block)", en_us: "Block" },
    TranslationEntry { key: "dlp.action.warn", zh_cn: "告警 (Warn)", en_us: "Warn" },
    TranslationEntry { key: "dlp.action.redact", zh_cn: "脱敏 (Redact)", en_us: "Redact" },

    TranslationEntry { key: "quota.title", zh_cn: "组织与工作空间存储配额", en_us: "Org & Workspace Storage Quota" },
    TranslationEntry { key: "quota.breakdown", zh_cn: "按文件类型占用分布", en_us: "Usage Breakdown by File Type" },
    TranslationEntry { key: "quota.policy", zh_cn: "配额策略配置", en_us: "Quota Policy Editor" },
    TranslationEntry { key: "quota.workspaces", zh_cn: "工作空间与成员配额", en_us: "Workspace & User Quotas" },

    TranslationEntry { key: "webhook.title", zh_cn: "企业事件 Webhooks", en_us: "Enterprise Event Webhooks" },
    TranslationEntry { key: "webhook.add", zh_cn: "+ 添加 Webhook", en_us: "+ Add Webhook" },
    TranslationEntry { key: "webhook.deliveries", zh_cn: "最近投递记录", en_us: "Recent Delivery Log" },

    TranslationEntry { key: "notif.title", zh_cn: "告警与审批通知渠道", en_us: "Alert & Workflow Notification Channels" },
    TranslationEntry { key: "notif.add", zh_cn: "+ 添加渠道", en_us: "+ Add Channel" },
    TranslationEntry { key: "notif.test_send", zh_cn: "发送测试", en_us: "Test Send" },

    TranslationEntry { key: "openapi.title", zh_cn: "OpenAPI / SCIM / AI / MCP 接口浏览器", en_us: "OpenAPI / SCIM / AI / MCP Explorer" },
    TranslationEntry { key: "openapi.try_it", zh_cn: "发起测试请求 (Try It)", en_us: "Try It" },
    TranslationEntry { key: "openapi.payload", zh_cn: "示例请求载荷", en_us: "Sample Request Payload" },
    TranslationEntry { key: "openapi.response", zh_cn: "响应输出", en_us: "Response Output" },

    TranslationEntry { key: "iam.title", zh_cn: "企业身份认证 (IAM) 与目录同步", en_us: "Enterprise IAM & Directory Sync" },
    TranslationEntry { key: "iam.sso_section", zh_cn: "单点登录 (OIDC / SAML 2.0)", en_us: "Single Sign-On (OIDC / SAML 2.0)" },
    TranslationEntry { key: "iam.scim_section", zh_cn: "SCIM 2.0 自动配置令牌", en_us: "SCIM 2.0 Provisioning Token" },
    TranslationEntry { key: "iam.rotate_token", zh_cn: "轮换 SCIM 令牌", en_us: "Rotate SCIM Token" },
    TranslationEntry { key: "iam.dir_sync", zh_cn: "外部目录同步 (LDAP / 企微 / 钉钉)", en_us: "Directory Sync (LDAP / WeCom / DingTalk)" },
    TranslationEntry { key: "iam.sync_now", zh_cn: "立即执行同步", en_us: "Sync Now" },

    // ── Standalone Survey Builder & Public Fill ──────────────────────────────
    TranslationEntry { key: "survey.modal_title", zh_cn: "独立问卷编辑器与公开填报", en_us: "Standalone Survey Builder & Public Fill" },
    TranslationEntry { key: "survey.mode.builder", zh_cn: "题目设计", en_us: "Builder" },
    TranslationEntry { key: "survey.mode.fill", zh_cn: "公开填报预览", en_us: "Public Fill" },
    TranslationEntry { key: "survey.mode.analytics", zh_cn: "回收统计分析", en_us: "Analytics" },
    TranslationEntry { key: "survey.add_question", zh_cn: "+ 添加题目", en_us: "+ Add Question" },
    TranslationEntry { key: "survey.required", zh_cn: "必填", en_us: "Required" },
    TranslationEntry { key: "survey.optional", zh_cn: "选填", en_us: "Optional" },
    TranslationEntry { key: "survey.branching", zh_cn: "跳转/显示逻辑", en_us: "Conditional Logic" },
    TranslationEntry { key: "survey.submit_btn", zh_cn: "提交问卷答卷", en_us: "Submit Response" },
    TranslationEntry { key: "survey.responses", zh_cn: "份有效答卷", en_us: "responses" },
    TranslationEntry { key: "survey.qtype.single", zh_cn: "单选题", en_us: "Single Choice" },
    TranslationEntry { key: "survey.qtype.multi", zh_cn: "多选题", en_us: "Multiple Choice" },
    TranslationEntry { key: "survey.qtype.short", zh_cn: "单行文本", en_us: "Short Text" },
    TranslationEntry { key: "survey.qtype.long", zh_cn: "多行文本", en_us: "Long Text" },
    TranslationEntry { key: "survey.qtype.rating", zh_cn: "评分 (1-5)", en_us: "Rating (1-5)" },
    TranslationEntry { key: "survey.qtype.date", zh_cn: "日期", en_us: "Date" },
    TranslationEntry { key: "survey.qtype.dropdown", zh_cn: "下拉选择", en_us: "Dropdown" },

    // ── Drive Upload Queue & Rich File Preview ───────────────────────────────
    TranslationEntry { key: "drive.title", zh_cn: "云盘", en_us: "Drive" },
    TranslationEntry { key: "drive.new", zh_cn: "新建", en_us: "New" },
    TranslationEntry { key: "drive.new_desc", zh_cn: "新建文档开始协作", en_us: "Create a collaborative doc" },
    TranslationEntry { key: "drive.upload", zh_cn: "后台上传文件", en_us: "Upload Files" },
    TranslationEntry { key: "drive.upload_desc", zh_cn: "分片队列上传与进度追踪", en_us: "Chunked queue & progress" },
    TranslationEntry { key: "drive.new_folder", zh_cn: "新建文件夹", en_us: "New Folder" },
    TranslationEntry { key: "drive.new_folder_desc", zh_cn: "在当前目录创建文件夹", en_us: "Create folder here" },
    TranslationEntry { key: "drive.templates", zh_cn: "模板库", en_us: "Templates" },
    TranslationEntry { key: "drive.templates_desc", zh_cn: "选择模板快速新建", en_us: "Start from a template" },
    TranslationEntry { key: "drive.my_folders", zh_cn: "我的文件夹", en_us: "My Folders" },
    TranslationEntry { key: "drive.shared_folders", zh_cn: "共享文件夹", en_us: "Shared Folders" },
    TranslationEntry { key: "drive.col.title", zh_cn: "标题", en_us: "Title" },
    TranslationEntry { key: "drive.col.owner", zh_cn: "所有者", en_us: "Owner" },
    TranslationEntry { key: "drive.col.updated", zh_cn: "最近更新", en_us: "Updated" },
    TranslationEntry { key: "drive.col.actions", zh_cn: "操作", en_us: "Actions" },
    TranslationEntry { key: "drive.docs_heading", zh_cn: "文档", en_us: "Documents" },
    TranslationEntry { key: "drive.rich_files_heading", zh_cn: "多格式文件预览库 (DOCX/XLSX/PPTX/PDF/媒体/代码)", en_us: "Multi-Format Rich Preview Files" },
    TranslationEntry { key: "drive.empty", zh_cn: "当前目录下暂无文档", en_us: "No documents in this folder" },
    TranslationEntry { key: "drive.no_match", zh_cn: "没有匹配的文档", en_us: "No matching documents" },
    TranslationEntry { key: "drive.clear_filter", zh_cn: "清空过滤", en_us: "Clear Filter" },

    TranslationEntry { key: "upload.drawer_title", zh_cn: "后台上传队列", en_us: "Background Upload Queue" },
    TranslationEntry { key: "upload.add_sample", zh_cn: "+ 加入上传任务", en_us: "+ Enqueue File" },
    TranslationEntry { key: "upload.advance_all", zh_cn: "推进分片上传", en_us: "Advance Chunks" },
    TranslationEntry { key: "upload.clear_done", zh_cn: "清理已完成", en_us: "Clear Completed" },
    TranslationEntry { key: "upload.pause", zh_cn: "暂停", en_us: "Pause" },
    TranslationEntry { key: "upload.resume", zh_cn: "继续", en_us: "Resume" },
    TranslationEntry { key: "upload.retry", zh_cn: "重试", en_us: "Retry" },
    TranslationEntry { key: "upload.status.queued", zh_cn: "排队中", en_us: "Queued" },
    TranslationEntry { key: "upload.status.uploading", zh_cn: "上传中", en_us: "Uploading" },
    TranslationEntry { key: "upload.status.paused", zh_cn: "已暂停", en_us: "Paused" },
    TranslationEntry { key: "upload.status.completed", zh_cn: "已完成", en_us: "Completed" },
    TranslationEntry { key: "upload.status.failed", zh_cn: "上传失败", en_us: "Failed" },

    TranslationEntry { key: "preview.modal_title", zh_cn: "多格式文件富预览", en_us: "Rich File Preview" },
    TranslationEntry { key: "preview.open_editor", zh_cn: "在编辑器中打开", en_us: "Open in Editor" },
    TranslationEntry { key: "preview.play", zh_cn: "播放", en_us: "Play" },
    TranslationEntry { key: "preview.pause", zh_cn: "暂停", en_us: "Pause" },
    TranslationEntry { key: "preview.zoom_in", zh_cn: "放大", en_us: "Zoom +" },
    TranslationEntry { key: "preview.zoom_out", zh_cn: "缩小", en_us: "Zoom -" },

    // ── Wiki ─────────────────────────────────────────────────────────────────
    TranslationEntry { key: "wiki.title", zh_cn: "知识库", en_us: "Wiki" },
    TranslationEntry { key: "wiki.new_space", zh_cn: "+ 新建知识库", en_us: "+ New Wiki Space" },
    TranslationEntry { key: "wiki.new_page", zh_cn: "+ 新建词条页面", en_us: "+ New Page" },

    // ── OpenPencil Studio & Doc Embed ────────────────────────────────────────
    TranslationEntry { key: "doc.outline", zh_cn: "目录", en_us: "Outline" },
    TranslationEntry { key: "doc.sidebar", zh_cn: "展开侧边栏", en_us: "Open sidebar" },
    TranslationEntry { key: "doc.theme", zh_cn: "切换主题", en_us: "Toggle theme" },
    TranslationEntry { key: "doc.star", zh_cn: "收藏文档", en_us: "Star document" },
    TranslationEntry { key: "doc.follow", zh_cn: "跟随", en_us: "Follow" },
    TranslationEntry { key: "doc.just_updated", zh_cn: "刚刚修改", en_us: "Edited just now" },
    TranslationEntry { key: "doc.updated", zh_cn: "最近修改于", en_us: "Last edited" },
    TranslationEntry { key: "doc.cover", zh_cn: "添加封面", en_us: "Add cover" },
    TranslationEntry { key: "doc.change_cover", zh_cn: "更换封面", en_us: "Change cover" },
    TranslationEntry { key: "doc.find", zh_cn: "查找和替换", en_us: "Find and replace" },
    TranslationEntry { key: "doc.format", zh_cn: "设置段落格式", en_us: "Format block" },
    TranslationEntry { key: "doc.summarize", zh_cn: "AI 总结文档", en_us: "Summarize with AI" },
    TranslationEntry { key: "doc.suggest", zh_cn: "建议模式", en_us: "Suggesting" },
    TranslationEntry { key: "doc.history", zh_cn: "历史版本", en_us: "Version history" },
    TranslationEntry { key: "doc.backlinks", zh_cn: "反向链接", en_us: "Backlinks" },
    TranslationEntry { key: "doc.lock", zh_cn: "锁定文档", en_us: "Lock document" },
    TranslationEntry { key: "doc.watermark", zh_cn: "防泄密水印", en_us: "Watermark" },
    TranslationEntry { key: "doc.undo", zh_cn: "撤销", en_us: "Undo" },
    TranslationEntry { key: "doc.redo", zh_cn: "重做", en_us: "Redo" },
    TranslationEntry { key: "doc.files", zh_cn: "草稿与导入导出", en_us: "Drafts, import & export" },
    TranslationEntry { key: "doc.back", zh_cn: "返回更多操作", en_us: "Back to more actions" },
    TranslationEntry { key: "doc.drafts", zh_cn: "离线草稿箱", en_us: "Offline drafts" },
    TranslationEntry { key: "doc.save_draft", zh_cn: "保存为草稿", en_us: "Save draft" },
    TranslationEntry { key: "doc.import_md", zh_cn: "导入 Markdown 示例", en_us: "Import Markdown sample" },
    TranslationEntry { key: "op.generate", zh_cn: "AI 生成设计稿", en_us: "Generate with AI" },

    TranslationEntry { key: "op.title", zh_cn: "OpenPencil 设计稿", en_us: "OpenPencil Design" },
    TranslationEntry { key: "op.insert_design", zh_cn: "插入设计稿", en_us: "Insert Design" },
    TranslationEntry { key: "op.open_studio", zh_cn: "在 OpenPencil 中编辑", en_us: "Edit in OpenPencil" },
    TranslationEntry { key: "op.sync_to_doc", zh_cn: "同步回文档", en_us: "Sync to Doc" },
    TranslationEntry { key: "op.canvas", zh_cn: "画布", en_us: "Canvas" },
    TranslationEntry { key: "op.code", zh_cn: "代码", en_us: "Code" },
    TranslationEntry { key: "op.lint", zh_cn: "检查", en_us: "Lint" },
    TranslationEntry { key: "op.design_tab", zh_cn: "设计", en_us: "Design" },
    TranslationEntry { key: "op.pages", zh_cn: "页面", en_us: "Pages" },
    TranslationEntry { key: "op.select_hint", zh_cn: "选择图层后，可在这里编辑属性。", en_us: "Select a layer to edit its properties." },
    TranslationEntry { key: "op.text", zh_cn: "文本", en_us: "Text" },
    TranslationEntry { key: "op.layer_name", zh_cn: "图层名", en_us: "Layer name" },
    TranslationEntry { key: "op.apply", zh_cn: "应用", en_us: "Apply" },
    TranslationEntry { key: "op.visibility", zh_cn: "切换图层可见性", en_us: "Toggle layer visibility" },
    TranslationEntry { key: "op.lock_layer", zh_cn: "锁定或解锁图层", en_us: "Toggle layer lock" },
    TranslationEntry { key: "op.file", zh_cn: "文件菜单", en_us: "File menu" },
    TranslationEntry { key: "op.back", zh_cn: "返回", en_us: "Back" },
    TranslationEntry { key: "op.properties", zh_cn: "属性面板", en_us: "Properties" },
    TranslationEntry { key: "op.fit", zh_cn: "适应画布", en_us: "Fit to canvas" },
    TranslationEntry { key: "op.shapes", zh_cn: "形状工具", en_us: "Shapes" },
    TranslationEntry { key: "op.zoom_in", zh_cn: "放大", en_us: "Zoom in" },
    TranslationEntry { key: "op.zoom_out", zh_cn: "缩小", en_us: "Zoom out" },
    TranslationEntry { key: "op.toggle_children", zh_cn: "展开或折叠图层", en_us: "Expand or collapse layer" },
    TranslationEntry { key: "op.try_prompt", zh_cn: "试试这些设计", en_us: "Try a design prompt" },
    TranslationEntry { key: "op.prompt_mobile", zh_cn: "设计手机端首页", en_us: "Design a mobile app" },
    TranslationEntry { key: "op.prompt_dashboard", zh_cn: "制作工作区数据看板", en_us: "Create a workspace dashboard" },
    TranslationEntry { key: "op.prompt_diagram", zh_cn: "绘制系统架构图", en_us: "Draw a system diagram" },
    TranslationEntry { key: "op.no_warnings", zh_cn: "当前页面无设计规范告警", en_us: "No design issues found" },
    TranslationEntry { key: "op.geometry", zh_cn: "位置与尺寸", en_us: "Position and size" },
    TranslationEntry { key: "op.fill", zh_cn: "填充", en_us: "Fill" },
    TranslationEntry { key: "op.radius", zh_cn: "圆角", en_us: "Radius" },
    TranslationEntry { key: "op.size", zh_cn: "字号", en_us: "Font size" },
    TranslationEntry { key: "op.font", zh_cn: "文字", en_us: "Typography" },
    TranslationEntry { key: "op.layers", zh_cn: "图层", en_us: "Layers" },
    TranslationEntry { key: "op.variables", zh_cn: "设计变量", en_us: "Variables" },
    TranslationEntry { key: "op.templates", zh_cn: "模板", en_us: "Templates" },
    TranslationEntry { key: "op.import_op", zh_cn: "导入 .op", en_us: "Import .op" },
    TranslationEntry { key: "op.export_op", zh_cn: "导出 .op", en_us: "Export .op" },
    TranslationEntry { key: "op.export_svg", zh_cn: "导出 SVG", en_us: "Export SVG" },
    TranslationEntry { key: "settings.title", zh_cn: "设置", en_us: "Settings" },
    TranslationEntry { key: "settings.general", zh_cn: "通用", en_us: "General" },
    TranslationEntry { key: "settings.network", zh_cn: "服务器连接", en_us: "Server connection" },
    TranslationEntry { key: "settings.network_short", zh_cn: "连接", en_us: "Server" },
    TranslationEntry { key: "settings.server_url", zh_cn: "服务器地址", en_us: "Server URL" },
    TranslationEntry { key: "settings.appearance", zh_cn: "外观", en_us: "Appearance" },
    TranslationEntry { key: "settings.language", zh_cn: "界面语言", en_us: "Language" },
    TranslationEntry { key: "settings.light", zh_cn: "浅色", en_us: "Light" },
    TranslationEntry { key: "settings.dark", zh_cn: "深色", en_us: "Dark" },
    TranslationEntry { key: "settings.contrast", zh_cn: "高对比度", en_us: "High contrast" },
    TranslationEntry { key: "settings.builtin", zh_cn: "内置 Harness", en_us: "Built-in Harness" },
    TranslationEntry { key: "settings.provider", zh_cn: "服务商", en_us: "Provider" },
    TranslationEntry { key: "settings.protocol", zh_cn: "API 协议", en_us: "API format" },
    TranslationEntry { key: "settings.display", zh_cn: "显示名称", en_us: "Display name" },
    TranslationEntry { key: "settings.custom", zh_cn: "自定义", en_us: "Custom" },
    TranslationEntry { key: "settings.compatible", zh_cn: "OpenAI 兼容", en_us: "OpenAI compatible" },
    TranslationEntry { key: "settings.key_hint2", zh_cn: "未填写密钥时使用本地模板。", en_us: "Leave the key empty to use local templates." },
    TranslationEntry { key: "settings.offline", zh_cn: "本地模板", en_us: "Local templates" },
    TranslationEntry { key: "settings.running", zh_cn: "正在生成设计稿…", en_us: "Generating design…" },
    TranslationEntry { key: "settings.invalid", zh_cn: "请检查 API 地址和模型名称。", en_us: "Check the API endpoint and model name." },
    TranslationEntry { key: "settings.error", zh_cn: "生成失败，请检查服务商、模型和密钥。", en_us: "Generation failed. Check the provider, model and key." },
    TranslationEntry { key: "settings.changed", zh_cn: "设计稿已变化，未覆盖当前内容。", en_us: "The design changed. Your edits were kept." },
    TranslationEntry { key: "settings.unavailable", zh_cn: "当前版本不支持网络模型。", en_us: "Network models are unavailable in this build." },
    TranslationEntry { key: "settings.generated", zh_cn: "已更新设计稿", en_us: "Design updated" },
    TranslationEntry { key: "settings.key_hint", zh_cn: "请输入 API 密钥", en_us: "Enter API key" },
    TranslationEntry { key: "settings.show", zh_cn: "显示密钥", en_us: "Show key" },
    TranslationEntry { key: "settings.hide", zh_cn: "隐藏密钥", en_us: "Hide key" },
    TranslationEntry { key: "settings.optional", zh_cn: "选填", en_us: "Optional" },
    TranslationEntry { key: "settings.session", zh_cn: "设置仅在本次运行中保留。", en_us: "Settings are kept for this session only." },
    TranslationEntry { key: "settings.reset", zh_cn: "恢复默认", en_us: "Reset" },
    TranslationEntry { key: "settings.saved", zh_cn: "已保存 AI 设计设置", en_us: "AI design settings saved" },
    TranslationEntry { key: "op.harness_title", zh_cn: "AI 设计设置", en_us: "AI design settings" },
    TranslationEntry { key: "op.harness_short", zh_cn: "AI 设计", en_us: "AI design" },
    TranslationEntry { key: "op.harness_generate", zh_cn: "生成设计稿", en_us: "Generate Design" },
    TranslationEntry { key: "op.harness_base_url", zh_cn: "API 地址", en_us: "API Base URL" },
    TranslationEntry { key: "op.harness_model", zh_cn: "模型名称", en_us: "Model Name" },
    TranslationEntry { key: "op.harness_api_key", zh_cn: "API 密钥", en_us: "API Key" },
    TranslationEntry { key: "op.tpl_blank", zh_cn: "空白画布", en_us: "Blank canvas" },
    TranslationEntry { key: "op.tpl_card", zh_cn: "指标卡片", en_us: "Metric card" },
    TranslationEntry { key: "op.tpl_mobile", zh_cn: "移动端页面", en_us: "Mobile screen" },
    TranslationEntry { key: "op.tpl_hero", zh_cn: "产品首屏", en_us: "Landing hero" },
    TranslationEntry { key: "op.tpl_arch", zh_cn: "架构图", en_us: "Architecture diagram" },
    TranslationEntry { key: "op.tpl_kit", zh_cn: "组件库", en_us: "Component kit" },
    TranslationEntry { key: "op.import", zh_cn: "导入", en_us: "Import" },
    TranslationEntry { key: "op.configure", zh_cn: "配置", en_us: "Configure" },
    TranslationEntry { key: "op.meta_layers", zh_cn: "{n} 个图层", en_us: "{n} layers" },
    TranslationEntry { key: "op.more_lines", zh_cn: "还有 {n} 行…", en_us: "{n} more lines…" },
    TranslationEntry { key: "op.lint_error", zh_cn: "错误", en_us: "Error" },
    TranslationEntry { key: "op.lint_warning", zh_cn: "警告", en_us: "Warning" },
    TranslationEntry { key: "op.lint_info", zh_cn: "提示", en_us: "Info" },
    TranslationEntry { key: "op.toast_inserted", zh_cn: "已插入 OpenPencil 设计稿（{name}）", en_us: "Inserted OpenPencil design ({name})" },
    TranslationEntry { key: "op.toast_template", zh_cn: "已应用设计模板：{name}", en_us: "Applied template: {name}" },
    TranslationEntry { key: "op.toast_new", zh_cn: "已新建设计稿：{name}", en_us: "New design: {name}" },
    TranslationEntry { key: "op.toast_imported", zh_cn: "已导入 .op 设计稿（{n} 个节点）", en_us: "Imported .op design ({n} nodes)" },
    TranslationEntry { key: "op.toast_svg", zh_cn: "已导出 SVG（{n} 字节）", en_us: "Exported SVG ({n} bytes)" },
    TranslationEntry { key: "op.toast_op", zh_cn: "已导出 .op 设计稿（{n} 字节）", en_us: "Exported .op design ({n} bytes)" },
    TranslationEntry { key: "op.toast_synced", zh_cn: "设计稿修改已同步回云文档", en_us: "Design changes synced back to the doc" },
    TranslationEntry { key: "op.err_import_empty", zh_cn: "请输入 .op JSON 内容或文件路径", en_us: "Enter .op JSON or a file path" },
    TranslationEntry { key: "op.err_import_read", zh_cn: "无法读取 .op 文件", en_us: "Could not read the .op file" },
    TranslationEntry { key: "op.harness_empty", zh_cn: "请输入设计描述（例如：登录卡片 / 仪表盘 / 系统架构图）", en_us: "Describe a design (e.g. login card, dashboard, system diagram)" },
    TranslationEntry { key: "op.harness_added", zh_cn: "已通过本地模板追加新节点", en_us: "Added a node from local templates" },
    TranslationEntry { key: "op.harness_generated", zh_cn: "已通过本地模板生成 {n} 个矢量节点", en_us: "Generated {n} vector nodes from local templates" },
    TranslationEntry { key: "op.new_from_template", zh_cn: "从模板新建", en_us: "New from template" },
    TranslationEntry { key: "op.left_panels", zh_cn: "页面 / 图层 / 变量", en_us: "Pages / Layers / Variables" },
    TranslationEntry { key: "op.right_panels", zh_cn: "属性 / 代码 / 检查", en_us: "Properties / Code / Lint" },
    TranslationEntry { key: "op.text_hint", zh_cn: "双击或在右侧编辑文本", en_us: "Double-click or edit text on the right" },

    // ── Theme labels ─────────────────────────────────────────────────────────
    TranslationEntry { key: "theme.light", zh_cn: "切换主题（当前：浅色）", en_us: "Theme (Light)" },
    TranslationEntry { key: "theme.dark", zh_cn: "切换主题（当前：深色）", en_us: "Theme (Dark)" },
    TranslationEntry { key: "theme.hc_light", zh_cn: "切换主题（当前：高对比浅色）", en_us: "Theme (High Contrast Light)" },
    TranslationEntry { key: "theme.hc_dark", zh_cn: "切换主题（当前：高对比深色）", en_us: "Theme (High Contrast Dark)" },

    // ── Noema Memory & Knowledge Base ────────────────────────────────────────
    TranslationEntry { key: "home.subtitle", zh_cn: "统一协同文档、多维表格与 Noema 记忆知识库", en_us: "Docs, Base & Noema Memory Knowledge Hub" },
    TranslationEntry { key: "home.ask_ai", zh_cn: "AI 融合问答", en_us: "Ask AI" },
    TranslationEntry { key: "home.noema_card", zh_cn: "知识库与记忆", en_us: "Wiki & Noema" },
    TranslationEntry { key: "doc.distill_memory", zh_cn: "沉淀到 Noema 记忆", en_us: "Distill to Noema" },
    TranslationEntry { key: "wiki.subtitle", zh_cn: "Noema 记忆增强知识库 · 非向量可解释召回", en_us: "Noema-Powered Knowledge Base · Explainable Recall" },
    TranslationEntry { key: "wiki.tab.spaces", zh_cn: "知识空间", en_us: "Spaces" },
    TranslationEntry { key: "wiki.tab.cortex", zh_cn: "皮层记忆", en_us: "Cortex" },
    TranslationEntry { key: "wiki.tab.hippocampus", zh_cn: "海马体审核", en_us: "Hippocampus" },
    TranslationEntry { key: "wiki.tab.pageindex", zh_cn: "主题图谱", en_us: "PageIndex" },
    TranslationEntry { key: "wiki.tab.recall", zh_cn: "融合召回与审计", en_us: "Recall & Audit" },
    TranslationEntry { key: "noema.remember_btn", zh_cn: "写入记忆", en_us: "Remember" },
    TranslationEntry { key: "noema.distill_btn", zh_cn: "沉淀记忆", en_us: "Distill" },
    TranslationEntry { key: "noema.accept", zh_cn: "通过入库", en_us: "Accept" },
    TranslationEntry { key: "noema.edit", zh_cn: "编辑", en_us: "Edit" },
    TranslationEntry { key: "noema.merge", zh_cn: "合并", en_us: "Merge" },
    TranslationEntry { key: "noema.reject", zh_cn: "拒绝", en_us: "Reject" },
    TranslationEntry { key: "noema.forget", zh_cn: "遗忘归档", en_us: "Forget" },
    TranslationEntry { key: "noema.recall_run", zh_cn: "执行融合召回", en_us: "Run Recall" },
    TranslationEntry { key: "noema.save_to_memory", zh_cn: "存入 Noema 记忆", en_us: "Save to Noema" },
    TranslationEntry { key: "wiki.llm_health_label", zh_cn: "LLM-Wiki 知识健康度", en_us: "LLM-Wiki Health" },
    TranslationEntry { key: "wiki.llm_healthy", zh_cn: "健康 · 0 断链", en_us: "Healthy · 0 broken" },
    TranslationEntry { key: "wiki.llm_reverse_hint", zh_cn: "CLI 代码倒推：openlark wiki reverse <repo> --push", en_us: "CLI Reverse: openlark wiki reverse <repo> --push" },
];

/// Look up a localized UI string by key. Falls back to `key` if unknown.
pub fn t(locale: Locale, key: &'static str) -> &'static str {
    for entry in CATALOG {
        if entry.key == key {
            return match locale {
                Locale::ZhCn => entry.zh_cn,
                Locale::EnUs => entry.en_us,
            };
        }
    }
    key
}

/// Look up a localized UI string by dynamic key.
pub fn t_dyn(locale: Locale, key: &str) -> Option<&'static str> {
    CATALOG.iter().find(|e| e.key == key).map(|e| match locale {
        Locale::ZhCn => e.zh_cn,
        Locale::EnUs => e.en_us,
    })
}

/// Returns all registered translation keys (useful for parity/completeness tests).
pub fn all_translation_keys() -> Vec<&'static str> {
    CATALOG.iter().map(|e| e.key).collect()
}
