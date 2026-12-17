//! Chinese (`zh-CN`) / English (`en-US`) / Vietnamese (`vi-VN`) internationalization catalog for OpenLark UI.

use openlark_core::model::NavModule;

/// Active display locale for the OpenLark UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    ZhCn,
    EnUs,
    ViVn,
}

impl Locale {
    /// Cycle through the supported locales: Chinese → English → Vietnamese → Chinese.
    pub fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ViVn,
            Self::ViVn => Self::ZhCn,
        }
    }

    /// All supported locales, in switcher order.
    pub const ALL: [Locale; 3] = [Locale::ZhCn, Locale::EnUs, Locale::ViVn];

    /// Parse a BCP-47-ish tag (`zh`, `zh-CN`, `en`, `en-US`, `vi`, `vi-VN`, case-insensitive).
    pub fn from_tag(tag: &str) -> Option<Self> {
        let lower = tag.trim().to_ascii_lowercase().replace('_', "-");
        let primary = lower.split(['-', '.']).next().unwrap_or("");
        match primary {
            "zh" => Some(Self::ZhCn),
            "en" => Some(Self::EnUs),
            "vi" => Some(Self::ViVn),
            _ => None,
        }
    }

    /// Initial locale from `OPENLARK_LOCALE` (falls back to the default).
    pub fn from_env() -> Self {
        std::env::var("OPENLARK_LOCALE")
            .ok()
            .and_then(|v| Self::from_tag(&v))
            .unwrap_or_default()
    }

    /// BCP-47 language tag.
    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
            Self::ViVn => "vi-VN",
        }
    }

    /// Compact switcher badge showing current / alternate language.
    pub fn switch_label(self) -> &'static str {
        match self {
            Self::ZhCn => "中 / EN",
            Self::EnUs => "EN / VI",
            Self::ViVn => "VI / 中",
        }
    }

    /// Human-readable display name.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
            Self::ViVn => "Tiếng Việt",
        }
    }
}

/// Localized navigation label for `NavModule`.
pub fn nav_label(locale: Locale, module: NavModule) -> &'static str {
    match (locale, module) {
        (Locale::ZhCn, NavModule::Home) => "主页",
        (Locale::EnUs, NavModule::Home) => "Home",
        (Locale::ViVn, NavModule::Home) => "Trang chủ",
        (Locale::ZhCn, NavModule::Drive) => "云盘",
        (Locale::EnUs, NavModule::Drive) => "Drive",
        (Locale::ViVn, NavModule::Drive) => "Drive",
        (Locale::ZhCn, NavModule::Wiki) => "知识库",
        (Locale::EnUs, NavModule::Wiki) => "Wiki",
        (Locale::ViVn, NavModule::Wiki) => "Wiki",
        (Locale::ZhCn, NavModule::Ai) => "知识库 AI 问答",
        (Locale::EnUs, NavModule::Ai) => "Workspace AI",
        (Locale::ViVn, NavModule::Ai) => "Hỏi AI về tài liệu",
        (Locale::ZhCn, NavModule::Recent) => "最近访问",
        (Locale::EnUs, NavModule::Recent) => "Recent",
        (Locale::ViVn, NavModule::Recent) => "Gần đây",
        (Locale::ZhCn, NavModule::Favorites) => "收藏",
        (Locale::EnUs, NavModule::Favorites) => "Starred",
        (Locale::ViVn, NavModule::Favorites) => "Đã gắn sao",
        (Locale::ZhCn, NavModule::Org) => "组织架构",
        (Locale::EnUs, NavModule::Org) => "Organization",
        (Locale::ViVn, NavModule::Org) => "Tổ chức",
        (Locale::ZhCn, NavModule::Trash) => "回收站",
        (Locale::EnUs, NavModule::Trash) => "Trash",
        (Locale::ViVn, NavModule::Trash) => "Thùng rác",
        (Locale::ZhCn, NavModule::Doc) => "云文档",
        (Locale::EnUs, NavModule::Doc) => "Docs",
        (Locale::ViVn, NavModule::Doc) => "Tài liệu",
        (Locale::ZhCn, NavModule::Sheet) => "电子表格",
        (Locale::EnUs, NavModule::Sheet) => "Sheets",
        (Locale::ViVn, NavModule::Sheet) => "Bảng tính",
        (Locale::ZhCn, NavModule::Base) => "多维表格",
        (Locale::EnUs, NavModule::Base) => "Base",
        (Locale::ViVn, NavModule::Base) => "Base",
        (Locale::ZhCn, NavModule::Slides) => "幻灯片",
        (Locale::EnUs, NavModule::Slides) => "Slides",
        (Locale::ViVn, NavModule::Slides) => "Trình chiếu",
        (Locale::ZhCn, NavModule::Whiteboard) => "画板",
        (Locale::EnUs, NavModule::Whiteboard) => "Whiteboard",
        (Locale::ViVn, NavModule::Whiteboard) => "Bảng vẽ",
        (Locale::ZhCn, NavModule::Design) => "设计稿",
        (Locale::EnUs, NavModule::Design) => "Design",
        (Locale::ViVn, NavModule::Design) => "Thiết kế",
    }
}

/// Compact localized navigation label for mobile tab bars.
pub fn nav_short_label(locale: Locale, module: NavModule) -> &'static str {
    match (locale, module) {
        (Locale::ZhCn, NavModule::Ai) => "AI 问答",
        (Locale::EnUs, NavModule::Ai) => "AI",
        (Locale::ViVn, NavModule::Ai) => "AI",
        (Locale::ViVn, NavModule::Favorites) => "Gắn sao",
        _ => nav_label(locale, module),
    }
}

/// Localized document kind label.
pub fn doc_kind_label(locale: Locale, kind: &str) -> &'static str {
    match (locale, kind) {
        (Locale::ZhCn, "sheet") => "表格",
        (Locale::EnUs, "sheet") => "Sheet",
        (Locale::ViVn, "sheet") => "Bảng tính",
        (Locale::ZhCn, "base") => "多维表格",
        (Locale::EnUs, "base") => "Base",
        (Locale::ViVn, "base") => "Base",
        (Locale::ZhCn, "slides") => "幻灯片",
        (Locale::EnUs, "slides") => "Slides",
        (Locale::ViVn, "slides") => "Trình chiếu",
        (Locale::ZhCn, "board" | "whiteboard") => "画板",
        (Locale::EnUs, "board" | "whiteboard") => "Board",
        (Locale::ViVn, "board" | "whiteboard") => "Bảng vẽ",
        (Locale::ZhCn, "design" | "openpencil") => "设计稿",
        (Locale::EnUs, "design" | "openpencil") => "Design",
        (Locale::ViVn, "design" | "openpencil") => "Thiết kế",
        (Locale::ZhCn, "folder") => "文件夹",
        (Locale::EnUs, "folder") => "Folder",
        (Locale::ViVn, "folder") => "Thư mục",
        (Locale::ZhCn, _) => "文档",
        (Locale::EnUs, _) => "Doc",
        (Locale::ViVn, _) => "Tài liệu",
    }
}

struct TranslationEntry {
    key: &'static str,
    zh_cn: &'static str,
    en_us: &'static str,
    vi_vn: &'static str,
}

const CATALOG: &[TranslationEntry] = &[
    // ── Common actions ───────────────────────────────────────────────────────
    TranslationEntry { key: "common.cancel", zh_cn: "取消", en_us: "Cancel", vi_vn: "Huỷ" },
    TranslationEntry { key: "common.close", zh_cn: "关闭", en_us: "Close", vi_vn: "Đóng" },
    TranslationEntry { key: "common.done", zh_cn: "完成", en_us: "Done", vi_vn: "Xong" },
    TranslationEntry { key: "common.save", zh_cn: "保存", en_us: "Save", vi_vn: "Lưu" },
    TranslationEntry { key: "common.create", zh_cn: "新建", en_us: "Create", vi_vn: "Tạo" },
    TranslationEntry { key: "common.delete", zh_cn: "删除", en_us: "Delete", vi_vn: "Xoá" },
    TranslationEntry { key: "common.edit", zh_cn: "编辑", en_us: "Edit", vi_vn: "Sửa" },
    TranslationEntry { key: "common.rename", zh_cn: "重命名", en_us: "Rename", vi_vn: "Đổi tên" },
    TranslationEntry { key: "common.duplicate", zh_cn: "副本", en_us: "Copy", vi_vn: "Tạo bản sao" },
    TranslationEntry { key: "common.share", zh_cn: "分享", en_us: "Share", vi_vn: "Chia sẻ" },
    TranslationEntry { key: "common.search", zh_cn: "搜索", en_us: "Search", vi_vn: "Tìm kiếm" },
    TranslationEntry { key: "common.preview", zh_cn: "预览", en_us: "Preview", vi_vn: "Xem trước" },
    TranslationEntry { key: "common.download", zh_cn: "下载", en_us: "Download", vi_vn: "Tải xuống" },
    TranslationEntry { key: "common.export", zh_cn: "导出", en_us: "Export", vi_vn: "Xuất" },
    TranslationEntry { key: "common.test", zh_cn: "测试", en_us: "Test", vi_vn: "Thử" },
    TranslationEntry { key: "common.add", zh_cn: "添加", en_us: "Add", vi_vn: "Thêm" },
    TranslationEntry { key: "common.enabled", zh_cn: "已启用", en_us: "Enabled", vi_vn: "Đang bật" },
    TranslationEntry { key: "common.disabled", zh_cn: "已禁用", en_us: "Disabled", vi_vn: "Đang tắt" },
    TranslationEntry { key: "common.current", zh_cn: "当前", en_us: "Current", vi_vn: "Hiện tại" },
    TranslationEntry { key: "common.clear", zh_cn: "清空", en_us: "Clear", vi_vn: "Xoá hết" },
    TranslationEntry { key: "common.submit", zh_cn: "提交", en_us: "Submit", vi_vn: "Gửi" },
    TranslationEntry { key: "common.send", zh_cn: "发送", en_us: "Send", vi_vn: "Gửi" },
    TranslationEntry { key: "common.more", zh_cn: "更多", en_us: "More", vi_vn: "Thêm" },
    TranslationEntry { key: "common.saved", zh_cn: "已保存", en_us: "Saved", vi_vn: "Đã lưu" },
    TranslationEntry { key: "common.locked", zh_cn: "已锁定", en_us: "Locked", vi_vn: "Đã khoá" },
    TranslationEntry { key: "common.connected", zh_cn: "已连接", en_us: "Connected", vi_vn: "Đã kết nối" },
    TranslationEntry { key: "common.local_mode", zh_cn: "本地模式", en_us: "Local Mode", vi_vn: "Chế độ cục bộ" },

    // ── Shell sidebar & topbar ───────────────────────────────────────────────
    TranslationEntry { key: "shell.brand_sub", zh_cn: "云文档", en_us: "Docs", vi_vn: "Tài liệu" },
    TranslationEntry { key: "shell.search_placeholder", zh_cn: "搜索标题和正文", en_us: "Search titles & body", vi_vn: "Tìm theo tiêu đề và nội dung" },
    TranslationEntry { key: "shell.quick_views", zh_cn: "快捷视图", en_us: "Quick Views", vi_vn: "Truy cập nhanh" },
    TranslationEntry { key: "shell.pinned_docs", zh_cn: "置顶文档", en_us: "Pinned Docs", vi_vn: "Tài liệu đã ghim" },
    TranslationEntry { key: "shell.no_pinned_docs", zh_cn: "暂无置顶文档", en_us: "No pinned docs", vi_vn: "Chưa ghim tài liệu nào" },
    TranslationEntry { key: "shell.my_library", zh_cn: "我的文档库", en_us: "My Library", vi_vn: "Thư viện của tôi" },
    TranslationEntry { key: "shell.suite_tools", zh_cn: "快捷工具", en_us: "Quick Tools", vi_vn: "Công cụ nhanh" },
    TranslationEntry { key: "shell.collab_suite", zh_cn: "协作套件", en_us: "Workspace Suite", vi_vn: "Bộ công cụ cộng tác" },
    TranslationEntry { key: "shell.survey_entry", zh_cn: "问卷表单", en_us: "Surveys", vi_vn: "Khảo sát" },
    TranslationEntry { key: "shell.security_entry", zh_cn: "账号与安全", en_us: "Account & Security", vi_vn: "Tài khoản & bảo mật" },
    TranslationEntry { key: "shell.uploads_entry", zh_cn: "上传队列", en_us: "Upload Queue", vi_vn: "Hàng đợi tải lên" },
    TranslationEntry { key: "shell.comments", zh_cn: "评论", en_us: "Comments", vi_vn: "Bình luận" },
    TranslationEntry { key: "shell.peers_online", zh_cn: "人协同中", en_us: "online", vi_vn: "đang trực tuyến" },
    TranslationEntry { key: "shell.api", zh_cn: "API", en_us: "API", vi_vn: "API" },
    TranslationEntry { key: "shell.security_short", zh_cn: "安全", en_us: "Security", vi_vn: "Bảo mật" },
    TranslationEntry { key: "shell.uploads_short", zh_cn: "上传", en_us: "Uploads", vi_vn: "Tải lên" },
    TranslationEntry { key: "shell.survey_short", zh_cn: "问卷", en_us: "Survey", vi_vn: "Khảo sát" },

    // ── Overlays (existing & new) ────────────────────────────────────────────
    TranslationEntry { key: "overlay.global_search", zh_cn: "全局搜索空间", en_us: "Global Workspace Search", vi_vn: "Tìm kiếm toàn bộ không gian" },
    TranslationEntry { key: "overlay.search_empty", zh_cn: "未找到匹配的文档或正文内容", en_us: "No matching documents found", vi_vn: "Không tìm thấy tài liệu phù hợp" },
    TranslationEntry { key: "overlay.search_clear", zh_cn: "清空搜索词", en_us: "Clear Search", vi_vn: "Xoá tìm kiếm" },
    TranslationEntry { key: "overlay.search_hint", zh_cn: "↑↓ 选择 · Enter 打开 · Esc 关闭", en_us: "↑↓ Navigate · Enter Open · Esc Close", vi_vn: "↑↓ Di chuyển · Enter Mở · Esc Đóng" },
    TranslationEntry { key: "overlay.create_doc", zh_cn: "新建协同文档", en_us: "New Collaborative File", vi_vn: "Tạo tài liệu cộng tác mới" },
    TranslationEntry { key: "overlay.create_confirm", zh_cn: "创建并打开", en_us: "Create & Open", vi_vn: "Tạo và mở" },
    TranslationEntry { key: "overlay.server_title", zh_cn: "连接纯 Rust 后端服务", en_us: "Connect Rust Backend Server", vi_vn: "Kết nối máy chủ Rust" },
    TranslationEntry { key: "overlay.server_connect", zh_cn: "连接并同步", en_us: "Connect & Sync", vi_vn: "Kết nối và đồng bộ" },
    TranslationEntry { key: "overlay.templates_title", zh_cn: "模板库 · 选择模板快速新建", en_us: "Templates · Quick Start", vi_vn: "Mẫu · Bắt đầu nhanh" },
    TranslationEntry { key: "overlay.rename_title", zh_cn: "重命名", en_us: "Rename", vi_vn: "Đổi tên" },
    TranslationEntry { key: "overlay.rename_save", zh_cn: "保存名称", en_us: "Save Name", vi_vn: "Lưu tên" },
    TranslationEntry { key: "overlay.wiki_create", zh_cn: "新建知识库", en_us: "Create Wiki Space", vi_vn: "Tạo không gian Wiki" },
    TranslationEntry { key: "overlay.account_ws", zh_cn: "账号与工作空间", en_us: "Account & Workspaces", vi_vn: "Tài khoản & không gian làm việc" },
    TranslationEntry { key: "overlay.new_ws", zh_cn: "+ 新建空间", en_us: "+ New Space", vi_vn: "+ Không gian mới" },
    TranslationEntry { key: "overlay.connect_srv", zh_cn: "连接 Rust 服务端", en_us: "Connect Rust Server", vi_vn: "Kết nối máy chủ Rust" },
    TranslationEntry { key: "overlay.open_security", zh_cn: "账号登录与安全设置", en_us: "Login & Security Settings", vi_vn: "Cài đặt đăng nhập & bảo mật" },
    TranslationEntry { key: "overlay.share_title", zh_cn: "分享与协作权限", en_us: "Share & Permissions", vi_vn: "Chia sẻ & phân quyền" },
    TranslationEntry { key: "overlay.share_invite", zh_cn: "邀请", en_us: "Invite", vi_vn: "Mời" },
    TranslationEntry { key: "overlay.share_collabs", zh_cn: "文档协作者", en_us: "Collaborators", vi_vn: "Người cộng tác" },
    TranslationEntry { key: "overlay.share_link_perm", zh_cn: "链接分享权限", en_us: "Link Sharing", vi_vn: "Chia sẻ qua liên kết" },
    TranslationEntry { key: "overlay.share_org_link", zh_cn: "获得链接的组织成员", en_us: "Org members with link", vi_vn: "Thành viên tổ chức có liên kết" },
    TranslationEntry { key: "overlay.share_copy_link", zh_cn: "复制文档链接", en_us: "Copy Document Link", vi_vn: "Sao chép liên kết tài liệu" },

    // ── Account Login & Security Settings Modal ──────────────────────────────
    TranslationEntry { key: "sec.modal_title", zh_cn: "账号登录与安全设置", en_us: "Account Login & Security Settings", vi_vn: "Cài đặt đăng nhập & bảo mật tài khoản" },
    TranslationEntry { key: "sec.tab.auth", zh_cn: "登录 / 认证", en_us: "Sign In / Auth", vi_vn: "Đăng nhập / Xác thực" },
    TranslationEntry { key: "sec.tab.mfa", zh_cn: "MFA / TOTP", en_us: "MFA / TOTP", vi_vn: "Xác thực 2 lớp (TOTP)" },
    TranslationEntry { key: "sec.tab.pat", zh_cn: "访问令牌 (PAT)", en_us: "Access Tokens (PAT)", vi_vn: "Mã truy cập (PAT)" },
    TranslationEntry { key: "sec.tab.sessions", zh_cn: "活跃会话", en_us: "Active Sessions", vi_vn: "Phiên đang hoạt động" },
    TranslationEntry { key: "sec.tab.passkeys", zh_cn: "通行密钥 (Passkey)", en_us: "Passkeys (WebAuthn)", vi_vn: "Passkey (WebAuthn)" },
    TranslationEntry { key: "auth.login", zh_cn: "账号登录", en_us: "Sign In", vi_vn: "Đăng nhập" },
    TranslationEntry { key: "auth.signup", zh_cn: "注册账号", en_us: "Sign Up", vi_vn: "Đăng ký" },
    TranslationEntry { key: "auth.sso", zh_cn: "企业单点登录 (SSO)", en_us: "Enterprise SSO", vi_vn: "SSO doanh nghiệp" },
    TranslationEntry { key: "auth.forgot", zh_cn: "忘记密码", en_us: "Forgot Password", vi_vn: "Quên mật khẩu" },
    TranslationEntry { key: "auth.email", zh_cn: "工作邮箱", en_us: "Work Email", vi_vn: "Email công việc" },
    TranslationEntry { key: "auth.password", zh_cn: "密码", en_us: "Password", vi_vn: "Mật khẩu" },
    TranslationEntry { key: "auth.display_name", zh_cn: "显示名称", en_us: "Display Name", vi_vn: "Tên hiển thị" },
    TranslationEntry { key: "auth.sign_in_btn", zh_cn: "立即登录", en_us: "Sign In", vi_vn: "Đăng nhập" },
    TranslationEntry { key: "auth.sign_up_btn", zh_cn: "创建账号", en_us: "Create Account", vi_vn: "Tạo tài khoản" },
    TranslationEntry { key: "auth.sign_out_btn", zh_cn: "退出登录", en_us: "Sign Out", vi_vn: "Đăng xuất" },
    TranslationEntry { key: "auth.sso_oidc", zh_cn: "使用 OIDC 登录", en_us: "Continue with OIDC", vi_vn: "Tiếp tục với OIDC" },
    TranslationEntry { key: "auth.sso_saml", zh_cn: "使用 SAML 2.0 登录", en_us: "Continue with SAML 2.0", vi_vn: "Tiếp tục với SAML 2.0" },
    TranslationEntry { key: "auth.sso_passkey", zh_cn: "使用 Passkey / WebAuthn 登录", en_us: "Continue with Passkey / WebAuthn", vi_vn: "Tiếp tục với Passkey / WebAuthn" },
    TranslationEntry { key: "auth.send_reset", zh_cn: "发送密码重置链接", en_us: "Send Password Reset Link", vi_vn: "Gửi liên kết đặt lại mật khẩu" },
    TranslationEntry { key: "auth.signed_in_as", zh_cn: "当前登录账号", en_us: "Signed in as", vi_vn: "Đang đăng nhập với" },
    TranslationEntry { key: "auth.demo_fallback", zh_cn: "离线时自动启用本地安全演示模式", en_us: "Uses local demo fallback when offline", vi_vn: "Dùng dữ liệu demo cục bộ khi mất mạng" },

    TranslationEntry { key: "mfa.title", zh_cn: "双因素认证 (TOTP Authenticator)", en_us: "Two-Factor Auth (TOTP Authenticator)", vi_vn: "Xác thực 2 lớp (ứng dụng TOTP)" },
    TranslationEntry { key: "mfa.setup_uri", zh_cn: "配置 URI / 二维码载荷", en_us: "Provisioning URI / QR Payload", vi_vn: "URI cấu hình / nội dung mã QR" },
    TranslationEntry { key: "mfa.secret_label", zh_cn: "Base32 密钥", en_us: "Base32 Secret", vi_vn: "Khoá bí mật Base32" },
    TranslationEntry { key: "mfa.verify_code", zh_cn: "6 位动态验证码", en_us: "6-Digit Verification Code", vi_vn: "Mã xác minh 6 số" },
    TranslationEntry { key: "mfa.verify_enable", zh_cn: "验证并启用 MFA", en_us: "Verify & Enable MFA", vi_vn: "Xác minh và bật 2 lớp" },
    TranslationEntry { key: "mfa.disable", zh_cn: "停用 MFA", en_us: "Disable MFA", vi_vn: "Tắt xác thực 2 lớp" },
    TranslationEntry { key: "mfa.regenerate", zh_cn: "刷新密钥", en_us: "Regenerate Secret", vi_vn: "Tạo lại khoá bí mật" },
    TranslationEntry { key: "mfa.backup_codes", zh_cn: "一次性备用恢复码", en_us: "One-Time Backup Codes", vi_vn: "Mã dự phòng dùng một lần" },

    TranslationEntry { key: "pat.title", zh_cn: "个人访问令牌 (Personal Access Tokens)", en_us: "Personal Access Tokens (PAT)", vi_vn: "Mã truy cập cá nhân (PAT)" },
    TranslationEntry { key: "pat.create_btn", zh_cn: "+ 创建新令牌", en_us: "+ Create Token", vi_vn: "+ Tạo mã" },
    TranslationEntry { key: "pat.revoke", zh_cn: "吊销", en_us: "Revoke", vi_vn: "Thu hồi" },
    TranslationEntry { key: "pat.copy_once_warn", zh_cn: "明文令牌仅显示一次，请妥善保存：", en_us: "Token shown once only — copy it now:", vi_vn: "Mã chỉ hiện một lần — hãy sao chép ngay:" },
    TranslationEntry { key: "pat.scope_label", zh_cn: "权限范围", en_us: "Scopes", vi_vn: "Phạm vi quyền" },
    TranslationEntry { key: "pat.expiry_label", zh_cn: "有效期", en_us: "Expiry", vi_vn: "Hết hạn" },

    TranslationEntry { key: "sessions.title", zh_cn: "活跃登录会话", en_us: "Active Login Sessions", vi_vn: "Phiên đăng nhập đang hoạt động" },
    TranslationEntry { key: "sessions.revoke_others", zh_cn: "吊销其他全部会话", en_us: "Revoke All Other Sessions", vi_vn: "Đăng xuất mọi phiên khác" },
    TranslationEntry { key: "sessions.revoke", zh_cn: "下线", en_us: "Revoke", vi_vn: "Thu hồi" },
    TranslationEntry { key: "sessions.current_badge", zh_cn: "当前设备", en_us: "This Device", vi_vn: "Thiết bị này" },

    TranslationEntry { key: "passkey.title", zh_cn: "WebAuthn 通行密钥 (Passkeys)", en_us: "WebAuthn Passkeys", vi_vn: "Passkey WebAuthn" },
    TranslationEntry { key: "passkey.register_btn", zh_cn: "+ 注册新 Passkey", en_us: "+ Register Passkey", vi_vn: "+ Đăng ký Passkey" },
    TranslationEntry { key: "passkey.remove", zh_cn: "移除", en_us: "Remove", vi_vn: "Gỡ" },

    // ── Enterprise Governance Admin Console (org.rs) ─────────────────────────
    TranslationEntry { key: "org.title", zh_cn: "企业治理与组织管理后台", en_us: "Enterprise Governance & Org Console", vi_vn: "Bảng điều khiển tổ chức & quản trị" },
    TranslationEntry { key: "org.badge", zh_cn: "企业安全与治理", en_us: "Enterprise Governance", vi_vn: "Quản trị doanh nghiệp" },
    TranslationEntry { key: "org.invite_btn", zh_cn: "+ 邀请成员", en_us: "+ Invite Member", vi_vn: "+ Mời thành viên" },
    TranslationEntry { key: "org.open_survey", zh_cn: "问卷管理", en_us: "Survey Builder", vi_vn: "Tạo khảo sát" },
    TranslationEntry { key: "org.tab.directory", zh_cn: "组织成员", en_us: "Directory", vi_vn: "Danh bạ" },
    TranslationEntry { key: "org.tab.audit", zh_cn: "审计日志", en_us: "Audit Logs", vi_vn: "Nhật ký kiểm tra" },
    TranslationEntry { key: "org.tab.dlp", zh_cn: "DLP 防泄漏", en_us: "DLP Rules", vi_vn: "Quy tắc chống rò rỉ (DLP)" },
    TranslationEntry { key: "org.tab.quota", zh_cn: "存储配额", en_us: "Storage Quota", vi_vn: "Dung lượng lưu trữ" },
    TranslationEntry { key: "org.tab.webhooks", zh_cn: "Webhooks", en_us: "Webhooks", vi_vn: "Webhook" },
    TranslationEntry { key: "org.tab.notifications", zh_cn: "通知渠道", en_us: "Notifications", vi_vn: "Thông báo" },
    TranslationEntry { key: "org.tab.openapi", zh_cn: "OpenAPI 调试", en_us: "OpenAPI Explorer", vi_vn: "Khám phá OpenAPI" },
    TranslationEntry { key: "org.tab.iam", zh_cn: "IAM 与目录同步", en_us: "IAM & Directory Sync", vi_vn: "IAM & đồng bộ danh bạ" },
    TranslationEntry { key: "org.all_members", zh_cn: "全部成员", en_us: "All Members", vi_vn: "Tất cả thành viên" },
    TranslationEntry { key: "org.stat.members", zh_cn: "组织成员", en_us: "Org Members", vi_vn: "Thành viên tổ chức" },
    TranslationEntry { key: "org.stat.depts", zh_cn: "组织部门", en_us: "Departments", vi_vn: "Phòng ban" },
    TranslationEntry { key: "org.stat.mfa", zh_cn: "MFA 安全覆盖", en_us: "MFA Coverage", vi_vn: "Tỷ lệ bật 2 lớp" },
    TranslationEntry { key: "org.col.member", zh_cn: "成员与邮箱", en_us: "Member & Email", vi_vn: "Thành viên & email" },
    TranslationEntry { key: "org.col.role_sec", zh_cn: "部门 / 角色（点击切换） / 安全状态", en_us: "Dept / Role (click) / Security", vi_vn: "Phòng ban / Vai trò (bấm) / Bảo mật" },
    TranslationEntry { key: "org.role.owner", zh_cn: "所有者", en_us: "Owner", vi_vn: "Chủ sở hữu" },
    TranslationEntry { key: "org.role.admin", zh_cn: "管理员", en_us: "Admin", vi_vn: "Quản trị viên" },
    TranslationEntry { key: "org.role.member", zh_cn: "普通成员", en_us: "Member", vi_vn: "Thành viên" },
    TranslationEntry { key: "org.mfa.on", zh_cn: "MFA 已启用", en_us: "MFA Enabled", vi_vn: "Đã bật 2 lớp" },
    TranslationEntry { key: "org.mfa.off", zh_cn: "未启用 MFA", en_us: "MFA Off", vi_vn: "Chưa bật 2 lớp" },

    TranslationEntry { key: "audit.title", zh_cn: "安全审计日志", en_us: "Security Audit Logs", vi_vn: "Nhật ký kiểm tra bảo mật" },
    TranslationEntry { key: "audit.export_csv", zh_cn: "导出 CSV", en_us: "Export CSV", vi_vn: "Xuất CSV" },
    TranslationEntry { key: "audit.export_json", zh_cn: "导出 JSON", en_us: "Export JSON", vi_vn: "Xuất JSON" },
    TranslationEntry { key: "audit.filter_all", zh_cn: "全部操作", en_us: "All Actions", vi_vn: "Mọi thao tác" },
    TranslationEntry { key: "audit.col.actor", zh_cn: "操作人", en_us: "Actor", vi_vn: "Người thực hiện" },
    TranslationEntry { key: "audit.col.action", zh_cn: "操作事件", en_us: "Action", vi_vn: "Thao tác" },
    TranslationEntry { key: "audit.col.resource", zh_cn: "目标资源", en_us: "Resource", vi_vn: "Tài nguyên" },
    TranslationEntry { key: "audit.col.ip", zh_cn: "来源 IP", en_us: "Source IP", vi_vn: "IP nguồn" },
    TranslationEntry { key: "audit.col.time", zh_cn: "时间", en_us: "Timestamp", vi_vn: "Thời gian" },

    TranslationEntry { key: "dlp.title", zh_cn: "数据防泄漏 (DLP) 规则引擎", en_us: "Data Loss Prevention (DLP) Rules", vi_vn: "Quy tắc chống rò rỉ dữ liệu (DLP)" },
    TranslationEntry { key: "dlp.add_rule", zh_cn: "+ 新增 DLP 规则", en_us: "+ Add DLP Rule", vi_vn: "+ Thêm quy tắc DLP" },
    TranslationEntry { key: "dlp.run_scan", zh_cn: "运行文本合规检测", en_us: "Run Compliance Check", vi_vn: "Chạy kiểm tra tuân thủ" },
    TranslationEntry { key: "dlp.action.block", zh_cn: "阻断 (Block)", en_us: "Block", vi_vn: "Chặn" },
    TranslationEntry { key: "dlp.action.warn", zh_cn: "告警 (Warn)", en_us: "Warn", vi_vn: "Cảnh báo" },
    TranslationEntry { key: "dlp.action.redact", zh_cn: "脱敏 (Redact)", en_us: "Redact", vi_vn: "Che thông tin" },

    TranslationEntry { key: "quota.title", zh_cn: "组织与工作空间存储配额", en_us: "Org & Workspace Storage Quota", vi_vn: "Dung lượng tổ chức & không gian" },
    TranslationEntry { key: "quota.breakdown", zh_cn: "按文件类型占用分布", en_us: "Usage Breakdown by File Type", vi_vn: "Dung lượng theo loại tệp" },
    TranslationEntry { key: "quota.policy", zh_cn: "配额策略配置", en_us: "Quota Policy Editor", vi_vn: "Sửa chính sách dung lượng" },
    TranslationEntry { key: "quota.workspaces", zh_cn: "工作空间与成员配额", en_us: "Workspace & User Quotas", vi_vn: "Hạn mức theo không gian & người dùng" },

    TranslationEntry { key: "webhook.title", zh_cn: "企业事件 Webhooks", en_us: "Enterprise Event Webhooks", vi_vn: "Webhook sự kiện doanh nghiệp" },
    TranslationEntry { key: "webhook.add", zh_cn: "+ 添加 Webhook", en_us: "+ Add Webhook", vi_vn: "+ Thêm webhook" },
    TranslationEntry { key: "webhook.deliveries", zh_cn: "最近投递记录", en_us: "Recent Delivery Log", vi_vn: "Nhật ký gửi gần đây" },

    TranslationEntry { key: "notif.title", zh_cn: "告警与审批通知渠道", en_us: "Alert & Workflow Notification Channels", vi_vn: "Kênh thông báo cảnh báo & quy trình" },
    TranslationEntry { key: "notif.add", zh_cn: "+ 添加渠道", en_us: "+ Add Channel", vi_vn: "+ Thêm kênh" },
    TranslationEntry { key: "notif.test_send", zh_cn: "发送测试", en_us: "Test Send", vi_vn: "Gửi thử" },

    TranslationEntry { key: "openapi.title", zh_cn: "OpenAPI / SCIM / AI / MCP 接口浏览器", en_us: "OpenAPI / SCIM / AI / MCP Explorer", vi_vn: "Khám phá OpenAPI / SCIM / AI / MCP" },
    TranslationEntry { key: "openapi.try_it", zh_cn: "发起测试请求 (Try It)", en_us: "Try It", vi_vn: "Chạy thử" },
    TranslationEntry { key: "openapi.payload", zh_cn: "示例请求载荷", en_us: "Sample Request Payload", vi_vn: "Dữ liệu gửi mẫu" },
    TranslationEntry { key: "openapi.response", zh_cn: "响应输出", en_us: "Response Output", vi_vn: "Kết quả trả về" },

    TranslationEntry { key: "iam.title", zh_cn: "企业身份认证 (IAM) 与目录同步", en_us: "Enterprise IAM & Directory Sync", vi_vn: "IAM & đồng bộ danh bạ doanh nghiệp" },
    TranslationEntry { key: "iam.sso_section", zh_cn: "单点登录 (OIDC / SAML 2.0)", en_us: "Single Sign-On (OIDC / SAML 2.0)", vi_vn: "Đăng nhập một lần (OIDC / SAML 2.0)" },
    TranslationEntry { key: "iam.scim_section", zh_cn: "SCIM 2.0 自动配置令牌", en_us: "SCIM 2.0 Provisioning Token", vi_vn: "Mã cấp quyền SCIM 2.0" },
    TranslationEntry { key: "iam.rotate_token", zh_cn: "轮换 SCIM 令牌", en_us: "Rotate SCIM Token", vi_vn: "Đổi mã SCIM" },
    TranslationEntry { key: "iam.dir_sync", zh_cn: "外部目录同步 (LDAP / 企微 / 钉钉)", en_us: "Directory Sync (LDAP / WeCom / DingTalk)", vi_vn: "Đồng bộ danh bạ (LDAP / WeCom / DingTalk)" },
    TranslationEntry { key: "iam.sync_now", zh_cn: "立即执行同步", en_us: "Sync Now", vi_vn: "Đồng bộ ngay" },

    // ── Standalone Survey Builder & Public Fill ──────────────────────────────
    TranslationEntry { key: "survey.modal_title", zh_cn: "独立问卷编辑器与公开填报", en_us: "Standalone Survey Builder & Public Fill", vi_vn: "Tạo khảo sát độc lập & điền công khai" },
    TranslationEntry { key: "survey.mode.builder", zh_cn: "题目设计", en_us: "Builder", vi_vn: "Soạn" },
    TranslationEntry { key: "survey.mode.fill", zh_cn: "公开填报预览", en_us: "Public Fill", vi_vn: "Điền công khai" },
    TranslationEntry { key: "survey.mode.analytics", zh_cn: "回收统计分析", en_us: "Analytics", vi_vn: "Phân tích" },
    TranslationEntry { key: "survey.add_question", zh_cn: "+ 添加题目", en_us: "+ Add Question", vi_vn: "+ Thêm câu hỏi" },
    TranslationEntry { key: "survey.required", zh_cn: "必填", en_us: "Required", vi_vn: "Bắt buộc" },
    TranslationEntry { key: "survey.optional", zh_cn: "选填", en_us: "Optional", vi_vn: "Không bắt buộc" },
    TranslationEntry { key: "survey.branching", zh_cn: "跳转/显示逻辑", en_us: "Conditional Logic", vi_vn: "Rẽ nhánh theo điều kiện" },
    TranslationEntry { key: "survey.submit_btn", zh_cn: "提交问卷答卷", en_us: "Submit Response", vi_vn: "Gửi câu trả lời" },
    TranslationEntry { key: "survey.responses", zh_cn: "份有效答卷", en_us: "responses", vi_vn: "câu trả lời" },
    TranslationEntry { key: "survey.qtype.single", zh_cn: "单选题", en_us: "Single Choice", vi_vn: "Một lựa chọn" },
    TranslationEntry { key: "survey.qtype.multi", zh_cn: "多选题", en_us: "Multiple Choice", vi_vn: "Nhiều lựa chọn" },
    TranslationEntry { key: "survey.qtype.short", zh_cn: "单行文本", en_us: "Short Text", vi_vn: "Văn bản ngắn" },
    TranslationEntry { key: "survey.qtype.long", zh_cn: "多行文本", en_us: "Long Text", vi_vn: "Văn bản dài" },
    TranslationEntry { key: "survey.qtype.rating", zh_cn: "评分 (1-5)", en_us: "Rating (1-5)", vi_vn: "Chấm điểm (1-5)" },
    TranslationEntry { key: "survey.qtype.date", zh_cn: "日期", en_us: "Date", vi_vn: "Ngày" },
    TranslationEntry { key: "survey.qtype.dropdown", zh_cn: "下拉选择", en_us: "Dropdown", vi_vn: "Danh sách thả xuống" },

    // ── Drive Upload Queue & Rich File Preview ───────────────────────────────
    TranslationEntry { key: "drive.title", zh_cn: "云盘", en_us: "Drive", vi_vn: "Drive" },
    TranslationEntry { key: "drive.new", zh_cn: "新建", en_us: "New", vi_vn: "Tạo mới" },
    TranslationEntry { key: "drive.new_desc", zh_cn: "新建文档开始协作", en_us: "Create a collaborative doc", vi_vn: "Tạo tài liệu cộng tác" },
    TranslationEntry { key: "drive.upload", zh_cn: "后台上传文件", en_us: "Upload Files", vi_vn: "Tải tệp lên" },
    TranslationEntry { key: "drive.upload_desc", zh_cn: "分片队列上传与进度追踪", en_us: "Chunked queue & progress", vi_vn: "Tải theo từng phần, có tiến độ" },
    TranslationEntry { key: "drive.new_folder", zh_cn: "新建文件夹", en_us: "New Folder", vi_vn: "Thư mục mới" },
    TranslationEntry { key: "drive.new_folder_desc", zh_cn: "在当前目录创建文件夹", en_us: "Create folder here", vi_vn: "Tạo thư mục tại đây" },
    TranslationEntry { key: "drive.templates", zh_cn: "模板库", en_us: "Templates", vi_vn: "Mẫu" },
    TranslationEntry { key: "drive.templates_desc", zh_cn: "选择模板快速新建", en_us: "Start from a template", vi_vn: "Bắt đầu từ mẫu có sẵn" },
    TranslationEntry { key: "drive.my_folders", zh_cn: "我的文件夹", en_us: "My Folders", vi_vn: "Thư mục của tôi" },
    TranslationEntry { key: "drive.shared_folders", zh_cn: "共享文件夹", en_us: "Shared Folders", vi_vn: "Thư mục được chia sẻ" },
    TranslationEntry { key: "drive.col.title", zh_cn: "标题", en_us: "Title", vi_vn: "Tiêu đề" },
    TranslationEntry { key: "drive.col.owner", zh_cn: "所有者", en_us: "Owner", vi_vn: "Chủ sở hữu" },
    TranslationEntry { key: "drive.col.updated", zh_cn: "最近更新", en_us: "Updated", vi_vn: "Cập nhật" },
    TranslationEntry { key: "drive.col.actions", zh_cn: "操作", en_us: "Actions", vi_vn: "Thao tác" },
    TranslationEntry { key: "drive.docs_heading", zh_cn: "文档", en_us: "Documents", vi_vn: "Tài liệu" },
    TranslationEntry { key: "drive.rich_files_heading", zh_cn: "多格式文件预览库 (DOCX/XLSX/PPTX/PDF/媒体/代码)", en_us: "Multi-Format Rich Preview Files", vi_vn: "Tệp xem trước nhiều định dạng" },
    TranslationEntry { key: "drive.empty", zh_cn: "当前目录下暂无文档", en_us: "No documents in this folder", vi_vn: "Thư mục này chưa có tài liệu" },
    TranslationEntry { key: "drive.no_match", zh_cn: "没有匹配的文档", en_us: "No matching documents", vi_vn: "Không có tài liệu phù hợp" },
    TranslationEntry { key: "drive.clear_filter", zh_cn: "清空过滤", en_us: "Clear Filter", vi_vn: "Bỏ lọc" },

    TranslationEntry { key: "upload.drawer_title", zh_cn: "后台上传队列", en_us: "Background Upload Queue", vi_vn: "Hàng đợi tải lên chạy nền" },
    TranslationEntry { key: "upload.add_sample", zh_cn: "+ 加入上传任务", en_us: "+ Enqueue File", vi_vn: "+ Thêm tệp vào hàng đợi" },
    TranslationEntry { key: "upload.advance_all", zh_cn: "推进分片上传", en_us: "Advance Chunks", vi_vn: "Tải tiếp các phần" },
    TranslationEntry { key: "upload.clear_done", zh_cn: "清理已完成", en_us: "Clear Completed", vi_vn: "Xoá mục đã xong" },
    TranslationEntry { key: "upload.pause", zh_cn: "暂停", en_us: "Pause", vi_vn: "Tạm dừng" },
    TranslationEntry { key: "upload.resume", zh_cn: "继续", en_us: "Resume", vi_vn: "Tiếp tục" },
    TranslationEntry { key: "upload.retry", zh_cn: "重试", en_us: "Retry", vi_vn: "Thử lại" },
    TranslationEntry { key: "upload.status.queued", zh_cn: "排队中", en_us: "Queued", vi_vn: "Đang chờ" },
    TranslationEntry { key: "upload.status.uploading", zh_cn: "上传中", en_us: "Uploading", vi_vn: "Đang tải lên" },
    TranslationEntry { key: "upload.status.paused", zh_cn: "已暂停", en_us: "Paused", vi_vn: "Đã tạm dừng" },
    TranslationEntry { key: "upload.status.completed", zh_cn: "已完成", en_us: "Completed", vi_vn: "Hoàn tất" },
    TranslationEntry { key: "upload.status.failed", zh_cn: "上传失败", en_us: "Failed", vi_vn: "Lỗi" },

    TranslationEntry { key: "preview.modal_title", zh_cn: "多格式文件富预览", en_us: "Rich File Preview", vi_vn: "Xem trước tệp" },
    TranslationEntry { key: "preview.open_editor", zh_cn: "在编辑器中打开", en_us: "Open in Editor", vi_vn: "Mở trong trình soạn thảo" },
    TranslationEntry { key: "preview.play", zh_cn: "播放", en_us: "Play", vi_vn: "Phát" },
    TranslationEntry { key: "preview.pause", zh_cn: "暂停", en_us: "Pause", vi_vn: "Tạm dừng" },
    TranslationEntry { key: "preview.zoom_in", zh_cn: "放大", en_us: "Zoom +", vi_vn: "Phóng to" },
    TranslationEntry { key: "preview.zoom_out", zh_cn: "缩小", en_us: "Zoom -", vi_vn: "Thu nhỏ" },

    // ── Wiki ─────────────────────────────────────────────────────────────────
    TranslationEntry { key: "wiki.title", zh_cn: "知识库", en_us: "Wiki", vi_vn: "Wiki" },
    TranslationEntry { key: "wiki.new_space", zh_cn: "+ 新建知识库", en_us: "+ New Wiki Space", vi_vn: "+ Không gian Wiki mới" },
    TranslationEntry { key: "wiki.new_page", zh_cn: "+ 新建词条页面", en_us: "+ New Page", vi_vn: "+ Trang mới" },

    // ── OpenPencil Studio & Doc Embed ────────────────────────────────────────
    TranslationEntry { key: "doc.outline", zh_cn: "目录", en_us: "Outline", vi_vn: "Mục lục" },
    TranslationEntry { key: "doc.sidebar", zh_cn: "展开侧边栏", en_us: "Open sidebar", vi_vn: "Mở thanh bên" },
    TranslationEntry { key: "doc.theme", zh_cn: "切换主题", en_us: "Toggle theme", vi_vn: "Đổi giao diện sáng/tối" },
    TranslationEntry { key: "doc.star", zh_cn: "收藏文档", en_us: "Star document", vi_vn: "Gắn sao tài liệu" },
    TranslationEntry { key: "doc.follow", zh_cn: "跟随", en_us: "Follow", vi_vn: "Theo dõi" },
    TranslationEntry { key: "doc.just_updated", zh_cn: "刚刚修改", en_us: "Edited just now", vi_vn: "Vừa chỉnh sửa" },
    TranslationEntry { key: "doc.updated", zh_cn: "最近修改于", en_us: "Last edited", vi_vn: "Sửa lần cuối" },
    TranslationEntry { key: "doc.cover", zh_cn: "添加封面", en_us: "Add cover", vi_vn: "Thêm ảnh bìa" },
    TranslationEntry { key: "doc.change_cover", zh_cn: "更换封面", en_us: "Change cover", vi_vn: "Đổi ảnh bìa" },
    TranslationEntry { key: "doc.find", zh_cn: "查找和替换", en_us: "Find and replace", vi_vn: "Tìm và thay thế" },
    TranslationEntry { key: "doc.format", zh_cn: "设置段落格式", en_us: "Format block", vi_vn: "Định dạng khối" },
    TranslationEntry { key: "doc.summarize", zh_cn: "AI 总结文档", en_us: "Summarize with AI", vi_vn: "Tóm tắt bằng AI" },
    TranslationEntry { key: "doc.suggest", zh_cn: "建议模式", en_us: "Suggesting", vi_vn: "Chế độ góp ý" },
    TranslationEntry { key: "doc.history", zh_cn: "历史版本", en_us: "Version history", vi_vn: "Lịch sử phiên bản" },
    TranslationEntry { key: "doc.backlinks", zh_cn: "反向链接", en_us: "Backlinks", vi_vn: "Liên kết ngược" },
    TranslationEntry { key: "doc.lock", zh_cn: "锁定文档", en_us: "Lock document", vi_vn: "Khoá tài liệu" },
    TranslationEntry { key: "doc.watermark", zh_cn: "防泄密水印", en_us: "Watermark", vi_vn: "Hình mờ chống lộ" },
    TranslationEntry { key: "doc.undo", zh_cn: "撤销", en_us: "Undo", vi_vn: "Hoàn tác" },
    TranslationEntry { key: "doc.redo", zh_cn: "重做", en_us: "Redo", vi_vn: "Làm lại" },
    TranslationEntry { key: "doc.files", zh_cn: "草稿与导入导出", en_us: "Drafts, import & export", vi_vn: "Bản nháp, nhập & xuất" },
    TranslationEntry { key: "doc.back", zh_cn: "返回更多操作", en_us: "Back to more actions", vi_vn: "Quay lại thao tác khác" },
    TranslationEntry { key: "doc.drafts", zh_cn: "离线草稿箱", en_us: "Offline drafts", vi_vn: "Bản nháp ngoại tuyến" },
    TranslationEntry { key: "doc.save_draft", zh_cn: "保存为草稿", en_us: "Save draft", vi_vn: "Lưu bản nháp" },
    TranslationEntry { key: "doc.import_md", zh_cn: "导入 Markdown 示例", en_us: "Import Markdown sample", vi_vn: "Nhập Markdown mẫu" },
    TranslationEntry { key: "op.generate", zh_cn: "AI 生成设计稿", en_us: "Generate with AI", vi_vn: "Tạo bằng AI" },

    TranslationEntry { key: "op.title", zh_cn: "OpenPencil 设计稿", en_us: "OpenPencil Design", vi_vn: "Bản thiết kế OpenPencil" },
    TranslationEntry { key: "op.insert_design", zh_cn: "插入设计稿", en_us: "Insert Design", vi_vn: "Chèn bản thiết kế" },
    TranslationEntry { key: "op.open_studio", zh_cn: "在 OpenPencil 中编辑", en_us: "Edit in OpenPencil", vi_vn: "Sửa trong OpenPencil" },
    TranslationEntry { key: "op.sync_to_doc", zh_cn: "同步回文档", en_us: "Sync to Doc", vi_vn: "Đồng bộ về tài liệu" },
    TranslationEntry { key: "op.canvas", zh_cn: "画布", en_us: "Canvas", vi_vn: "Khung vẽ" },
    TranslationEntry { key: "op.code", zh_cn: "代码", en_us: "Code", vi_vn: "Mã" },
    TranslationEntry { key: "op.lint", zh_cn: "检查", en_us: "Lint", vi_vn: "Kiểm tra" },
    TranslationEntry { key: "op.design_tab", zh_cn: "设计", en_us: "Design", vi_vn: "Thiết kế" },
    TranslationEntry { key: "op.pages", zh_cn: "页面", en_us: "Pages", vi_vn: "Trang" },
    TranslationEntry { key: "op.select_hint", zh_cn: "选择图层后，可在这里编辑属性。", en_us: "Select a layer to edit its properties.", vi_vn: "Chọn một lớp để sửa thuộc tính." },
    TranslationEntry { key: "op.text", zh_cn: "文本", en_us: "Text", vi_vn: "Chữ" },
    TranslationEntry { key: "op.layer_name", zh_cn: "图层名", en_us: "Layer name", vi_vn: "Tên lớp" },
    TranslationEntry { key: "op.apply", zh_cn: "应用", en_us: "Apply", vi_vn: "Áp dụng" },
    TranslationEntry { key: "op.visibility", zh_cn: "切换图层可见性", en_us: "Toggle layer visibility", vi_vn: "Ẩn/hiện lớp" },
    TranslationEntry { key: "op.lock_layer", zh_cn: "锁定或解锁图层", en_us: "Toggle layer lock", vi_vn: "Khoá/mở khoá lớp" },
    TranslationEntry { key: "op.file", zh_cn: "文件菜单", en_us: "File menu", vi_vn: "Menu tệp" },
    TranslationEntry { key: "op.back", zh_cn: "返回", en_us: "Back", vi_vn: "Quay lại" },
    TranslationEntry { key: "op.properties", zh_cn: "属性面板", en_us: "Properties", vi_vn: "Thuộc tính" },
    TranslationEntry { key: "op.fit", zh_cn: "适应画布", en_us: "Fit to canvas", vi_vn: "Vừa khung vẽ" },
    TranslationEntry { key: "op.shapes", zh_cn: "形状工具", en_us: "Shapes", vi_vn: "Hình khối" },
    TranslationEntry { key: "op.zoom_in", zh_cn: "放大", en_us: "Zoom in", vi_vn: "Phóng to" },
    TranslationEntry { key: "op.zoom_out", zh_cn: "缩小", en_us: "Zoom out", vi_vn: "Thu nhỏ" },
    TranslationEntry { key: "op.toggle_children", zh_cn: "展开或折叠图层", en_us: "Expand or collapse layer", vi_vn: "Mở rộng/thu gọn lớp" },
    TranslationEntry { key: "op.try_prompt", zh_cn: "试试这些设计", en_us: "Try a design prompt", vi_vn: "Thử gợi ý thiết kế" },
    TranslationEntry { key: "op.prompt_mobile", zh_cn: "设计手机端首页", en_us: "Design a mobile app", vi_vn: "Thiết kế màn hình app di động" },
    TranslationEntry { key: "op.prompt_dashboard", zh_cn: "制作工作区数据看板", en_us: "Create a workspace dashboard", vi_vn: "Tạo dashboard số liệu" },
    TranslationEntry { key: "op.prompt_diagram", zh_cn: "绘制系统架构图", en_us: "Draw a system diagram", vi_vn: "Vẽ sơ đồ hệ thống" },
    TranslationEntry { key: "op.no_warnings", zh_cn: "当前页面无设计规范告警", en_us: "No design issues found", vi_vn: "Không có lỗi thiết kế" },
    TranslationEntry { key: "op.geometry", zh_cn: "位置与尺寸", en_us: "Position and size", vi_vn: "Vị trí và kích thước" },
    TranslationEntry { key: "op.fill", zh_cn: "填充", en_us: "Fill", vi_vn: "Màu nền" },
    TranslationEntry { key: "op.radius", zh_cn: "圆角", en_us: "Radius", vi_vn: "Bo góc" },
    TranslationEntry { key: "op.size", zh_cn: "字号", en_us: "Font size", vi_vn: "Cỡ chữ" },
    TranslationEntry { key: "op.font", zh_cn: "文字", en_us: "Typography", vi_vn: "Kiểu chữ" },
    TranslationEntry { key: "op.layers", zh_cn: "图层", en_us: "Layers", vi_vn: "Lớp" },
    TranslationEntry { key: "op.variables", zh_cn: "设计变量", en_us: "Variables", vi_vn: "Biến" },
    TranslationEntry { key: "op.templates", zh_cn: "模板", en_us: "Templates", vi_vn: "Mẫu" },
    TranslationEntry { key: "op.import_op", zh_cn: "导入 .op", en_us: "Import .op", vi_vn: "Nhập .op" },
    TranslationEntry { key: "op.export_op", zh_cn: "导出 .op", en_us: "Export .op", vi_vn: "Xuất .op" },
    TranslationEntry { key: "op.export_svg", zh_cn: "导出 SVG", en_us: "Export SVG", vi_vn: "Xuất SVG" },
    TranslationEntry { key: "settings.title", zh_cn: "设置", en_us: "Settings", vi_vn: "Cài đặt" },
    TranslationEntry { key: "settings.general", zh_cn: "通用", en_us: "General", vi_vn: "Chung" },
    TranslationEntry { key: "settings.network", zh_cn: "服务器连接", en_us: "Server connection", vi_vn: "Kết nối máy chủ" },
    TranslationEntry { key: "settings.network_short", zh_cn: "连接", en_us: "Server", vi_vn: "Máy chủ" },
    TranslationEntry { key: "settings.server_url", zh_cn: "服务器地址", en_us: "Server URL", vi_vn: "Địa chỉ máy chủ" },
    TranslationEntry { key: "settings.appearance", zh_cn: "外观", en_us: "Appearance", vi_vn: "Giao diện" },
    TranslationEntry { key: "settings.language", zh_cn: "界面语言", en_us: "Language", vi_vn: "Ngôn ngữ" },
    TranslationEntry { key: "settings.light", zh_cn: "浅色", en_us: "Light", vi_vn: "Sáng" },
    TranslationEntry { key: "settings.dark", zh_cn: "深色", en_us: "Dark", vi_vn: "Tối" },
    TranslationEntry { key: "settings.contrast", zh_cn: "高对比度", en_us: "High contrast", vi_vn: "Tương phản cao" },
    TranslationEntry { key: "settings.builtin", zh_cn: "内置 Harness", en_us: "Built-in Harness", vi_vn: "Harness có sẵn" },
    TranslationEntry { key: "settings.provider", zh_cn: "服务商", en_us: "Provider", vi_vn: "Nhà cung cấp" },
    TranslationEntry { key: "settings.protocol", zh_cn: "API 协议", en_us: "API format", vi_vn: "Định dạng API" },
    TranslationEntry { key: "settings.display", zh_cn: "显示名称", en_us: "Display name", vi_vn: "Tên hiển thị" },
    TranslationEntry { key: "settings.custom", zh_cn: "自定义", en_us: "Custom", vi_vn: "Tuỳ chỉnh" },
    TranslationEntry { key: "settings.compatible", zh_cn: "OpenAI 兼容", en_us: "OpenAI compatible", vi_vn: "Tương thích OpenAI" },
    TranslationEntry { key: "settings.key_hint2", zh_cn: "未填写密钥时使用本地模板。", en_us: "Leave the key empty to use local templates.", vi_vn: "Để trống khoá thì dùng mẫu cục bộ." },
    TranslationEntry { key: "settings.offline", zh_cn: "本地模板", en_us: "Local templates", vi_vn: "Mẫu cục bộ" },
    TranslationEntry { key: "settings.running", zh_cn: "正在生成设计稿…", en_us: "Generating design…", vi_vn: "Đang tạo bản thiết kế…" },
    TranslationEntry { key: "settings.invalid", zh_cn: "请检查 API 地址和模型名称。", en_us: "Check the API endpoint and model name.", vi_vn: "Kiểm tra lại địa chỉ API và tên model." },
    TranslationEntry { key: "settings.error", zh_cn: "生成失败，请检查服务商、模型和密钥。", en_us: "Generation failed. Check the provider, model and key.", vi_vn: "Tạo thất bại. Kiểm tra nhà cung cấp, model và khoá." },
    TranslationEntry { key: "settings.changed", zh_cn: "设计稿已变化，未覆盖当前内容。", en_us: "The design changed. Your edits were kept.", vi_vn: "Bản thiết kế đã thay đổi. Phần bạn sửa vẫn được giữ." },
    TranslationEntry { key: "settings.unavailable", zh_cn: "当前版本不支持网络模型。", en_us: "Network models are unavailable in this build.", vi_vn: "Bản này không hỗ trợ model qua mạng." },
    TranslationEntry { key: "settings.generated", zh_cn: "已更新设计稿", en_us: "Design updated", vi_vn: "Đã cập nhật bản thiết kế" },
    TranslationEntry { key: "settings.key_hint", zh_cn: "请输入 API 密钥", en_us: "Enter API key", vi_vn: "Nhập khoá API" },
    TranslationEntry { key: "settings.show", zh_cn: "显示密钥", en_us: "Show key", vi_vn: "Hiện khoá" },
    TranslationEntry { key: "settings.hide", zh_cn: "隐藏密钥", en_us: "Hide key", vi_vn: "Ẩn khoá" },
    TranslationEntry { key: "settings.optional", zh_cn: "选填", en_us: "Optional", vi_vn: "Không bắt buộc" },
    TranslationEntry { key: "settings.session", zh_cn: "设置仅在本次运行中保留。", en_us: "Settings are kept for this session only.", vi_vn: "Cài đặt chỉ giữ trong lần chạy này." },
    TranslationEntry { key: "settings.reset", zh_cn: "恢复默认", en_us: "Reset", vi_vn: "Đặt lại" },
    TranslationEntry { key: "settings.saved", zh_cn: "已保存 AI 设计设置", en_us: "AI design settings saved", vi_vn: "Đã lưu cài đặt thiết kế AI" },
    TranslationEntry { key: "op.harness_title", zh_cn: "AI 设计设置", en_us: "AI design settings", vi_vn: "Cài đặt thiết kế AI" },
    TranslationEntry { key: "op.harness_short", zh_cn: "AI 设计", en_us: "AI design", vi_vn: "Thiết kế AI" },
    TranslationEntry { key: "op.harness_generate", zh_cn: "生成设计稿", en_us: "Generate Design", vi_vn: "Tạo bản thiết kế" },
    TranslationEntry { key: "op.harness_base_url", zh_cn: "API 地址", en_us: "API Base URL", vi_vn: "Địa chỉ API" },
    TranslationEntry { key: "op.harness_model", zh_cn: "模型名称", en_us: "Model Name", vi_vn: "Tên model" },
    TranslationEntry { key: "op.harness_api_key", zh_cn: "API 密钥", en_us: "API Key", vi_vn: "Khoá API" },
    TranslationEntry { key: "op.tpl_blank", zh_cn: "空白画布", en_us: "Blank canvas", vi_vn: "Khung vẽ trống" },
    TranslationEntry { key: "op.tpl_card", zh_cn: "指标卡片", en_us: "Metric card", vi_vn: "Thẻ chỉ số" },
    TranslationEntry { key: "op.tpl_mobile", zh_cn: "移动端页面", en_us: "Mobile screen", vi_vn: "Màn hình di động" },
    TranslationEntry { key: "op.tpl_hero", zh_cn: "产品首屏", en_us: "Landing hero", vi_vn: "Phần mở đầu trang giới thiệu" },
    TranslationEntry { key: "op.tpl_arch", zh_cn: "架构图", en_us: "Architecture diagram", vi_vn: "Sơ đồ kiến trúc" },
    TranslationEntry { key: "op.tpl_kit", zh_cn: "组件库", en_us: "Component kit", vi_vn: "Bộ thành phần" },
    TranslationEntry { key: "op.import", zh_cn: "导入", en_us: "Import", vi_vn: "Nhập" },
    TranslationEntry { key: "op.configure", zh_cn: "配置", en_us: "Configure", vi_vn: "Cấu hình" },
    TranslationEntry { key: "op.meta_layers", zh_cn: "{n} 个图层", en_us: "{n} layers", vi_vn: "{n} lớp" },
    TranslationEntry { key: "op.more_lines", zh_cn: "还有 {n} 行…", en_us: "{n} more lines…", vi_vn: "Còn {n} dòng…" },
    TranslationEntry { key: "op.lint_error", zh_cn: "错误", en_us: "Error", vi_vn: "Lỗi" },
    TranslationEntry { key: "op.lint_warning", zh_cn: "警告", en_us: "Warning", vi_vn: "Cảnh báo" },
    TranslationEntry { key: "op.lint_info", zh_cn: "提示", en_us: "Info", vi_vn: "Thông tin" },
    TranslationEntry { key: "op.toast_inserted", zh_cn: "已插入 OpenPencil 设计稿（{name}）", en_us: "Inserted OpenPencil design ({name})", vi_vn: "Đã chèn bản thiết kế OpenPencil ({name})" },
    TranslationEntry { key: "op.toast_template", zh_cn: "已应用设计模板：{name}", en_us: "Applied template: {name}", vi_vn: "Đã áp dụng mẫu: {name}" },
    TranslationEntry { key: "op.toast_new", zh_cn: "已新建设计稿：{name}", en_us: "New design: {name}", vi_vn: "Bản thiết kế mới: {name}" },
    TranslationEntry { key: "op.toast_imported", zh_cn: "已导入 .op 设计稿（{n} 个节点）", en_us: "Imported .op design ({n} nodes)", vi_vn: "Đã nhập bản thiết kế .op ({n} nút)" },
    TranslationEntry { key: "op.toast_svg", zh_cn: "已导出 SVG（{n} 字节）", en_us: "Exported SVG ({n} bytes)", vi_vn: "Đã xuất SVG ({n} byte)" },
    TranslationEntry { key: "op.toast_op", zh_cn: "已导出 .op 设计稿（{n} 字节）", en_us: "Exported .op design ({n} bytes)", vi_vn: "Đã xuất bản thiết kế .op ({n} byte)" },
    TranslationEntry { key: "op.toast_synced", zh_cn: "设计稿修改已同步回云文档", en_us: "Design changes synced back to the doc", vi_vn: "Đã đồng bộ thay đổi thiết kế về tài liệu" },
    TranslationEntry { key: "op.err_import_empty", zh_cn: "请输入 .op JSON 内容或文件路径", en_us: "Enter .op JSON or a file path", vi_vn: "Nhập nội dung JSON .op hoặc đường dẫn tệp" },
    TranslationEntry { key: "op.err_import_read", zh_cn: "无法读取 .op 文件", en_us: "Could not read the .op file", vi_vn: "Không đọc được tệp .op" },
    TranslationEntry { key: "op.harness_empty", zh_cn: "请输入设计描述（例如：登录卡片 / 仪表盘 / 系统架构图）", en_us: "Describe a design (e.g. login card, dashboard, system diagram)", vi_vn: "Mô tả bản thiết kế (vd: thẻ đăng nhập, dashboard, sơ đồ hệ thống)" },
    TranslationEntry { key: "op.harness_added", zh_cn: "已通过本地模板追加新节点", en_us: "Added a node from local templates", vi_vn: "Đã thêm một nút từ mẫu cục bộ" },
    TranslationEntry { key: "op.harness_generated", zh_cn: "已通过本地模板生成 {n} 个矢量节点", en_us: "Generated {n} vector nodes from local templates", vi_vn: "Đã tạo {n} nút vector từ mẫu cục bộ" },
    TranslationEntry { key: "op.new_from_template", zh_cn: "从模板新建", en_us: "New from template", vi_vn: "Tạo từ mẫu" },
    TranslationEntry { key: "op.left_panels", zh_cn: "页面 / 图层 / 变量", en_us: "Pages / Layers / Variables", vi_vn: "Trang / Lớp / Biến" },
    TranslationEntry { key: "op.right_panels", zh_cn: "属性 / 代码 / 检查", en_us: "Properties / Code / Lint", vi_vn: "Thuộc tính / Mã / Kiểm tra" },
    TranslationEntry { key: "op.text_hint", zh_cn: "双击或在右侧编辑文本", en_us: "Double-click or edit text on the right", vi_vn: "Nhấp đúp hoặc sửa chữ ở bên phải" },

    // ── Theme labels ─────────────────────────────────────────────────────────
    TranslationEntry { key: "theme.light", zh_cn: "切换主题（当前：浅色）", en_us: "Theme (Light)", vi_vn: "Giao diện (Sáng)" },
    TranslationEntry { key: "theme.dark", zh_cn: "切换主题（当前：深色）", en_us: "Theme (Dark)", vi_vn: "Giao diện (Tối)" },
    TranslationEntry { key: "theme.hc_light", zh_cn: "切换主题（当前：高对比浅色）", en_us: "Theme (High Contrast Light)", vi_vn: "Giao diện (Sáng tương phản cao)" },
    TranslationEntry { key: "theme.hc_dark", zh_cn: "切换主题（当前：高对比深色）", en_us: "Theme (High Contrast Dark)", vi_vn: "Giao diện (Tối tương phản cao)" },

    // ── Noema Memory & Knowledge Base ────────────────────────────────────────
    TranslationEntry { key: "home.subtitle", zh_cn: "统一协同文档、多维表格与 Noema 记忆知识库", en_us: "Docs, Base & Noema Memory Knowledge Hub", vi_vn: "Tài liệu, Base và kho tri thức Noema" },
    TranslationEntry { key: "home.ask_ai", zh_cn: "AI 融合问答", en_us: "Ask AI", vi_vn: "Hỏi AI" },
    TranslationEntry { key: "home.noema_card", zh_cn: "知识库与记忆", en_us: "Wiki & Noema", vi_vn: "Wiki & Noema" },
    TranslationEntry { key: "doc.distill_memory", zh_cn: "沉淀到 Noema 记忆", en_us: "Distill to Noema", vi_vn: "Lưu vào bộ nhớ Noema" },
    TranslationEntry { key: "wiki.subtitle", zh_cn: "Noema 记忆增强知识库 · 非向量可解释召回", en_us: "Noema-Powered Knowledge Base · Explainable Recall", vi_vn: "Kho tri thức có bộ nhớ Noema · Truy xuất giải thích được" },
    TranslationEntry { key: "wiki.tab.spaces", zh_cn: "知识空间", en_us: "Spaces", vi_vn: "Không gian" },
    TranslationEntry { key: "wiki.tab.cortex", zh_cn: "皮层记忆", en_us: "Cortex", vi_vn: "Bộ nhớ chính" },
    TranslationEntry { key: "wiki.tab.hippocampus", zh_cn: "海马体审核", en_us: "Hippocampus", vi_vn: "Chờ duyệt" },
    TranslationEntry { key: "wiki.tab.pageindex", zh_cn: "主题图谱", en_us: "PageIndex", vi_vn: "Bản đồ chủ đề" },
    TranslationEntry { key: "wiki.tab.recall", zh_cn: "融合召回与审计", en_us: "Recall & Audit", vi_vn: "Truy xuất & kiểm tra" },
    TranslationEntry { key: "noema.remember_btn", zh_cn: "写入记忆", en_us: "Remember", vi_vn: "Ghi nhớ" },
    TranslationEntry { key: "noema.distill_btn", zh_cn: "沉淀记忆", en_us: "Distill", vi_vn: "Chắt lọc" },
    TranslationEntry { key: "noema.accept", zh_cn: "通过入库", en_us: "Accept", vi_vn: "Duyệt" },
    TranslationEntry { key: "noema.edit", zh_cn: "编辑", en_us: "Edit", vi_vn: "Sửa" },
    TranslationEntry { key: "noema.merge", zh_cn: "合并", en_us: "Merge", vi_vn: "Gộp" },
    TranslationEntry { key: "noema.reject", zh_cn: "拒绝", en_us: "Reject", vi_vn: "Từ chối" },
    TranslationEntry { key: "noema.forget", zh_cn: "遗忘归档", en_us: "Forget", vi_vn: "Quên" },
    TranslationEntry { key: "noema.recall_run", zh_cn: "执行融合召回", en_us: "Run Recall", vi_vn: "Chạy truy xuất" },
    TranslationEntry { key: "noema.save_to_memory", zh_cn: "存入 Noema 记忆", en_us: "Save to Noema", vi_vn: "Lưu vào Noema" },
    TranslationEntry { key: "wiki.llm_health_label", zh_cn: "LLM-Wiki 知识健康度", en_us: "LLM-Wiki Health", vi_vn: "Sức khoẻ LLM-Wiki" },
    TranslationEntry { key: "wiki.llm_healthy", zh_cn: "健康 · 0 断链", en_us: "Healthy · 0 broken", vi_vn: "Ổn · 0 liên kết hỏng" },
    TranslationEntry { key: "wiki.llm_reverse_hint", zh_cn: "CLI 代码倒推：openlark wiki reverse <repo> --push", en_us: "CLI Reverse: openlark wiki reverse <repo> --push", vi_vn: "Lệnh CLI: openlark wiki reverse <repo> --push" },

    // ── Home (vi-VN contribution) ────────────────────────────────────────────
    TranslationEntry { key: "home.recent", zh_cn: "最近访问", en_us: "Recent", vi_vn: "Gần đây" },
    TranslationEntry { key: "home.starred", zh_cn: "收藏", en_us: "Starred", vi_vn: "Gắn sao" },
    TranslationEntry { key: "home.title", zh_cn: "主页", en_us: "Home", vi_vn: "Trang chủ" },
    TranslationEntry { key: "home.new", zh_cn: "新建", en_us: "New", vi_vn: "Tạo mới" },
    TranslationEntry { key: "home.new_desc", zh_cn: "新建文档、表格或画板", en_us: "Create a doc, sheet or board", vi_vn: "Tạo tài liệu, bảng tính hoặc bảng vẽ" },
    TranslationEntry { key: "home.upload", zh_cn: "上传与导入", en_us: "Upload & Import", vi_vn: "Tải lên & nhập" },
    TranslationEntry { key: "home.upload_desc", zh_cn: "同步 Rust 后端或导入文档", en_us: "Sync the Rust server or import files", vi_vn: "Đồng bộ máy chủ Rust hoặc nhập tài liệu" },
    TranslationEntry { key: "home.templates", zh_cn: "模板库", en_us: "Templates", vi_vn: "Thư viện mẫu" },
    TranslationEntry { key: "home.templates_desc", zh_cn: "选择结构化模板快速开始", en_us: "Start fast from a structured template", vi_vn: "Bắt đầu nhanh từ mẫu có sẵn" },
    TranslationEntry { key: "home.pinned", zh_cn: "置顶文档", en_us: "Pinned", vi_vn: "Đã ghim" },
    TranslationEntry { key: "home.updated", zh_cn: "最近更新", en_us: "Updated", vi_vn: "Mới cập nhật" },
    TranslationEntry { key: "home.mine", zh_cn: "我创建的", en_us: "Created by me", vi_vn: "Tôi tạo" },
    TranslationEntry { key: "home.shared", zh_cn: "与我共享", en_us: "Shared with me", vi_vn: "Được chia sẻ" },
    TranslationEntry { key: "home.starred_docs", zh_cn: "收藏的文档", en_us: "Starred documents", vi_vn: "Tài liệu đã gắn sao" },
    TranslationEntry { key: "home.deselect_all", zh_cn: "取消全选", en_us: "Deselect all", vi_vn: "Bỏ chọn tất cả" },
    TranslationEntry { key: "home.select_all", zh_cn: "全选", en_us: "Select all", vi_vn: "Chọn tất cả" },
    TranslationEntry { key: "home.pin", zh_cn: "置顶", en_us: "Pin", vi_vn: "Ghim" },
    TranslationEntry { key: "home.delete", zh_cn: "删除", en_us: "Delete", vi_vn: "Xoá" },
    TranslationEntry { key: "home.cancel_selection", zh_cn: "取消选择", en_us: "Cancel", vi_vn: "Bỏ chọn" },
    TranslationEntry { key: "home.empty_kind", zh_cn: "没有此类型的文档", en_us: "No documents of this type", vi_vn: "Không có tài liệu loại này" },
    TranslationEntry { key: "home.empty_starred", zh_cn: "还没有收藏的文档", en_us: "No starred documents yet", vi_vn: "Chưa gắn sao tài liệu nào" },
    TranslationEntry { key: "home.empty_shared", zh_cn: "还没有与我共享的文档", en_us: "Nothing has been shared with you yet", vi_vn: "Chưa có tài liệu nào được chia sẻ" },
    TranslationEntry { key: "home.empty_mine", zh_cn: "暂无我创建的文档", en_us: "You haven't created any documents", vi_vn: "Bạn chưa tạo tài liệu nào" },
    TranslationEntry { key: "home.empty_recent", zh_cn: "还没有最近访问的文档", en_us: "No recently opened documents", vi_vn: "Chưa mở tài liệu nào gần đây" },
    TranslationEntry { key: "home.empty_updated", zh_cn: "暂无最近更新的文档", en_us: "No recently updated documents", vi_vn: "Chưa có tài liệu mới cập nhật" },
    TranslationEntry { key: "home.all_kinds", zh_cn: "所有类型", en_us: "All types", vi_vn: "Mọi loại" },
    TranslationEntry { key: "home.show_all_kinds", zh_cn: "查看所有类型", en_us: "Show all types", vi_vn: "Xem mọi loại" },
    TranslationEntry { key: "home.new_doc", zh_cn: "+ 新建文档", en_us: "+ New document", vi_vn: "+ Tài liệu mới" },
    TranslationEntry { key: "home.col_title", zh_cn: "标题", en_us: "Title", vi_vn: "Tiêu đề" },
    TranslationEntry { key: "home.col_location", zh_cn: "位置", en_us: "Location", vi_vn: "Vị trí" },
    TranslationEntry { key: "home.col_owner", zh_cn: "所有者", en_us: "Owner", vi_vn: "Chủ sở hữu" },
    TranslationEntry { key: "home.col_created", zh_cn: "创建时间", en_us: "Created", vi_vn: "Ngày tạo" },
    TranslationEntry { key: "home.col_actions", zh_cn: "操作", en_us: "Actions", vi_vn: "Thao tác" },
    TranslationEntry { key: "home.unpin", zh_cn: "取消置顶", en_us: "Unpin", vi_vn: "Bỏ ghim" },
    TranslationEntry { key: "home.rename", zh_cn: "重命名", en_us: "Rename", vi_vn: "Đổi tên" },
    TranslationEntry { key: "home.duplicate", zh_cn: "创建副本", en_us: "Make a copy", vi_vn: "Tạo bản sao" },
    TranslationEntry { key: "home.share", zh_cn: "分享", en_us: "Share", vi_vn: "Chia sẻ" },
    TranslationEntry { key: "home.trash", zh_cn: "移至回收站", en_us: "Move to trash", vi_vn: "Chuyển vào thùng rác" },
    TranslationEntry { key: "home.kind_doc", zh_cn: "文档", en_us: "Doc", vi_vn: "Tài liệu" },
    TranslationEntry { key: "home.kind_sheet", zh_cn: "表格", en_us: "Sheet", vi_vn: "Bảng tính" },
    TranslationEntry { key: "home.kind_base", zh_cn: "多维表格", en_us: "Base", vi_vn: "Base" },
    TranslationEntry { key: "home.kind_slides", zh_cn: "幻灯片", en_us: "Slides", vi_vn: "Trình chiếu" },
    TranslationEntry { key: "home.kind_board", zh_cn: "画板", en_us: "Board", vi_vn: "Bảng vẽ" },
    TranslationEntry { key: "home.kind_mindmap", zh_cn: "思维导图", en_us: "Mind map", vi_vn: "Sơ đồ tư duy" },
    TranslationEntry { key: "home.kind_design", zh_cn: "OpenPencil 设计稿", en_us: "OpenPencil design", vi_vn: "Bản thiết kế OpenPencil" },
    TranslationEntry { key: "home.kind_folder", zh_cn: "文件夹", en_us: "Folder", vi_vn: "Thư mục" },
    TranslationEntry { key: "home.untitled_doc", zh_cn: "未命名文档", en_us: "Untitled doc", vi_vn: "Tài liệu chưa đặt tên" },
    TranslationEntry { key: "home.untitled_sheet", zh_cn: "未命名表格", en_us: "Untitled sheet", vi_vn: "Bảng tính chưa đặt tên" },
    TranslationEntry { key: "home.untitled_base", zh_cn: "未命名多维表格", en_us: "Untitled base", vi_vn: "Base chưa đặt tên" },
    TranslationEntry { key: "home.untitled_slides", zh_cn: "未命名幻灯片", en_us: "Untitled slides", vi_vn: "Trình chiếu chưa đặt tên" },
    TranslationEntry { key: "home.untitled_board", zh_cn: "未命名画板", en_us: "Untitled board", vi_vn: "Bảng vẽ chưa đặt tên" },
    TranslationEntry { key: "home.untitled_mindmap", zh_cn: "未命名思维导图", en_us: "Untitled mind map", vi_vn: "Sơ đồ tư duy chưa đặt tên" },
    TranslationEntry { key: "home.untitled_design", zh_cn: "未命名设计稿", en_us: "Untitled design", vi_vn: "Bản thiết kế chưa đặt tên" },
    TranslationEntry { key: "home.untitled_folder", zh_cn: "未命名文件夹", en_us: "Untitled folder", vi_vn: "Thư mục chưa đặt tên" },
    TranslationEntry { key: "home.meta", zh_cn: "{ws} · {docs} 篇文档 · {mem} 条 Noema 皮层记忆", en_us: "{ws} · {docs} docs · {mem} Noema memories", vi_vn: "{ws} · {docs} tài liệu · {mem} ký ức Noema" },
    TranslationEntry { key: "home.noema_pending", zh_cn: "{c} 条皮层 · {p} 条待审核", en_us: "{c} memories · {p} pending review", vi_vn: "{c} ký ức · {p} chờ duyệt" },
    TranslationEntry { key: "home.noema_idle", zh_cn: "{c} 条皮层记忆 · PageIndex", en_us: "{c} memories · PageIndex", vi_vn: "{c} ký ức · PageIndex" },
    TranslationEntry { key: "home.selected", zh_cn: "已选择 {n} 项", en_us: "{n} selected", vi_vn: "Đã chọn {n} mục" },
];

/// Look up a localized UI string by key. Falls back to `key` if unknown.
pub fn t(locale: Locale, key: &'static str) -> &'static str {
    for entry in CATALOG {
        if entry.key == key {
            return match locale {
                Locale::ZhCn => entry.zh_cn,
                Locale::EnUs => entry.en_us,
                Locale::ViVn => entry.vi_vn,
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
        Locale::ViVn => e.vi_vn,
    })
}

/// Returns all registered translation keys (useful for parity/completeness tests).
pub fn all_translation_keys() -> Vec<&'static str> {
    CATALOG.iter().map(|e| e.key).collect()
}
