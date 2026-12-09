//! Organization Directory & Enterprise Governance Admin Console:
//! - Directory (members, departments, roles, MFA status, invite)
//! - Audit Logs (searchable/filterable table + CSV/JSON export)
//! - DLP Rules (create/toggle/edit regex/keyword rules + live compliance scan)
//! - Storage Quota (org/workspace/user bar charts, file type breakdown, policy editor)
//! - Webhooks (add/test/toggle/delete endpoints + event subscriptions + delivery log)
//! - Notification Channels (Email/SMTP, Lark/Feishu, Slack, DingTalk, WeCom + test send)
//! - OpenAPI Explorer (REST/SCIM/AI/MCP routes + method badges + sample payloads + Try It)
//! - IAM & Directory Sync (OIDC/SAML, SCIM 2.0 token rotation, LDAP/WeCom/DingTalk sync)

use std::cell::RefCell;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::{Collaborator, OrgMember};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::OpenLarkAppView;
use crate::i18n::{t, Locale};
use crate::theme::OpenLarkTheme;

const ORG_DEPARTMENTS: [&str; 4] = [
    "核心协同套件",
    "Rust 后端与同步",
    "多端客户端体验",
    "产品设计与增长",
];

/// Top-level tabs in the Enterprise Governance Admin Console.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdminTab {
    #[default]
    Directory,
    AuditLogs,
    DlpRules,
    StorageQuota,
    Webhooks,
    Notifications,
    OpenApi,
    IamSync,
}

impl AdminTab {
    pub const ALL: [AdminTab; 8] = [
        Self::Directory,
        Self::AuditLogs,
        Self::DlpRules,
        Self::StorageQuota,
        Self::Webhooks,
        Self::Notifications,
        Self::OpenApi,
        Self::IamSync,
    ];

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Directory => t(locale, "org.tab.directory"),
            Self::AuditLogs => t(locale, "org.tab.audit"),
            Self::DlpRules => t(locale, "org.tab.dlp"),
            Self::StorageQuota => t(locale, "org.tab.quota"),
            Self::Webhooks => t(locale, "org.tab.webhooks"),
            Self::Notifications => t(locale, "org.tab.notifications"),
            Self::OpenApi => t(locale, "org.tab.openapi"),
            Self::IamSync => t(locale, "org.tab.iam"),
        }
    }
}

/// Searchable security audit log record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditLogEntry {
    pub id: u64,
    pub actor: String,
    pub action: String,
    pub category: String,
    pub resource: String,
    pub ip: String,
    pub timestamp: String,
}

/// Data Loss Prevention action taken on rule match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlpAction {
    Block,
    Warn,
    Redact,
}

impl DlpAction {
    pub fn next(self) -> Self {
        match self {
            Self::Block => Self::Warn,
            Self::Warn => Self::Redact,
            Self::Redact => Self::Block,
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Block => t(locale, "dlp.action.block"),
            Self::Warn => t(locale, "dlp.action.warn"),
            Self::Redact => t(locale, "dlp.action.redact"),
        }
    }
}

/// Severity level for a DLP rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DlpSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl DlpSeverity {
    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Medium,
            Self::Medium => Self::High,
            Self::High => Self::Critical,
            Self::Critical => Self::Low,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
            Self::Critical => "CRITICAL",
        }
    }
}

/// DLP regex/keyword rule definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlpRule {
    pub id: u64,
    pub name: String,
    pub pattern: String,
    pub is_regex: bool,
    pub action: DlpAction,
    pub severity: DlpSeverity,
    pub enabled: bool,
}

/// Result of running DLP rules against a text snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DlpMatch {
    pub rule_id: u64,
    pub rule_name: String,
    pub action: DlpAction,
    pub severity: DlpSeverity,
    pub matched_token: String,
}

/// Storage usage row for an org/workspace/user entity.
#[derive(Debug, Clone, PartialEq)]
pub struct QuotaUsageRow {
    pub name: String,
    pub scope: String,
    pub used_gb: f32,
    pub limit_gb: f32,
}

/// Storage breakdown by file category.
#[derive(Debug, Clone, PartialEq)]
pub struct FileTypeStorageRow {
    pub kind_label_zh: &'static str,
    pub kind_label_en: &'static str,
    pub used_gb: f32,
    pub file_count: u32,
}

/// Storage quota & policy state.
#[derive(Debug, Clone)]
pub struct StorageQuotaState {
    pub org_limit_gb: u32,
    pub warn_threshold_pct: u8,
    pub max_file_size_mb: u32,
    pub quotas: Vec<QuotaUsageRow>,
    pub by_type: Vec<FileTypeStorageRow>,
    pub policy_notice: Option<String>,
}

/// Webhook endpoint registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookEndpoint {
    pub id: u64,
    pub name: String,
    pub url: String,
    pub events: Vec<String>,
    pub secret_hint: String,
    pub active: bool,
}

/// Webhook recent delivery log record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookDelivery {
    pub id: u64,
    pub webhook_id: u64,
    pub event: String,
    pub status_code: u16,
    pub latency_ms: u32,
    pub timestamp: String,
}

/// Enterprise notification channel provider kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    EmailSmtp,
    LarkFeishu,
    Slack,
    DingTalk,
    WeCom,
}

impl ChannelKind {
    pub const ALL: [ChannelKind; 5] = [
        Self::EmailSmtp,
        Self::LarkFeishu,
        Self::Slack,
        Self::DingTalk,
        Self::WeCom,
    ];

    pub fn label(self, locale: Locale) -> &'static str {
        match (locale, self) {
            (Locale::ZhCn, Self::EmailSmtp) => "邮件 / SMTP",
            (Locale::EnUs, Self::EmailSmtp) => "Email / SMTP",
            (Locale::ViVn, Self::EmailSmtp) => "Email / SMTP",
            (Locale::ZhCn, Self::LarkFeishu) => "飞书 / Lark 机器人",
            (Locale::EnUs, Self::LarkFeishu) => "Lark / Feishu Bot",
            (Locale::ViVn, Self::LarkFeishu) => "Bot Lark / Feishu",
            (_, Self::Slack) => "Slack Webhook",
            (Locale::ZhCn, Self::DingTalk) => "钉钉机器人",
            (Locale::EnUs, Self::DingTalk) => "DingTalk Bot",
            (Locale::ViVn, Self::DingTalk) => "Bot DingTalk",
            (Locale::ZhCn, Self::WeCom) => "企业微信机器人",
            (Locale::EnUs, Self::WeCom) => "WeCom Bot",
            (Locale::ViVn, Self::WeCom) => "Bot WeCom",
        }
    }
}

/// Configured notification channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationChannel {
    pub id: u64,
    pub kind: ChannelKind,
    pub name: String,
    pub target: String,
    pub enabled: bool,
    pub last_test_status: Option<String>,
}

/// Endpoint entry shown in the OpenAPI Explorer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiEndpointSpec {
    pub id: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub category: &'static str,
    pub summary_zh: &'static str,
    pub summary_en: &'static str,
    pub sample_payload: &'static str,
}

pub const OPENAPI_ENDPOINTS: &[ApiEndpointSpec] = &[
    ApiEndpointSpec {
        id: "healthz",
        method: "GET",
        path: "/healthz",
        category: "REST",
        summary_zh: "服务健康检查与版本探测",
        summary_en: "Service liveness & version health check",
        sample_payload: "",
    },
    ApiEndpointSpec {
        id: "auth-login",
        method: "POST",
        path: "/api/auth/login",
        category: "REST",
        summary_zh: "邮箱密码登录并签发会话/JWT",
        summary_en: "Authenticate with email/password and issue session",
        sample_payload: "{\n  \"email\": \"kay@openlark.dev\",\n  \"password\": \"••••••••\"\n}",
    },
    ApiEndpointSpec {
        id: "docs-list",
        method: "GET",
        path: "/api/docs",
        category: "REST",
        summary_zh: "列出工作空间内所有协同文档与文件夹",
        summary_en: "List collaborative docs and folders in workspace",
        sample_payload: "",
    },
    ApiEndpointSpec {
        id: "audit-export",
        method: "GET",
        path: "/api/audit-logs/export?format=json",
        category: "REST",
        summary_zh: "导出企业级安全审计日志 (CSV/JSON)",
        summary_en: "Export enterprise security audit logs (CSV/JSON)",
        sample_payload: "",
    },
    ApiEndpointSpec {
        id: "dlp-check",
        method: "POST",
        path: "/api/dlp/check",
        category: "REST",
        summary_zh: "执行 DLP 敏感数据合规检测",
        summary_en: "Run DLP sensitive content compliance inspection",
        sample_payload: "{\n  \"content\": \"API_KEY=sk-live-981234567890\",\n  \"resource\": \"doc:10\"\n}",
    },
    ApiEndpointSpec {
        id: "scim-users",
        method: "GET",
        path: "/scim/v2/Users",
        category: "SCIM",
        summary_zh: "SCIM 2.0 列出/同步企业成员目录",
        summary_en: "SCIM 2.0 list & sync enterprise user directory",
        sample_payload: "",
    },
    ApiEndpointSpec {
        id: "scim-create-user",
        method: "POST",
        path: "/scim/v2/Users",
        category: "SCIM",
        summary_zh: "SCIM 2.0 自动开通新员工账号",
        summary_en: "SCIM 2.0 provision new employee account",
        sample_payload: "{\n  \"schemas\": [\"urn:ietf:params:scim:schemas:core:2.0:User\"],\n  \"userName\": \"lin.yue@openlark.dev\",\n  \"active\": true\n}",
    },
    ApiEndpointSpec {
        id: "ai-ask",
        method: "POST",
        path: "/api/ai/ask",
        category: "AI",
        summary_zh: "基于知识库索引的 Rust RAG 语义问答",
        summary_en: "Workspace RAG semantic Q&A with citations",
        sample_payload: "{\n  \"query\": \"总结本周核心进展\",\n  \"top_k\": 5\n}",
    },
    ApiEndpointSpec {
        id: "mcp-tools",
        method: "POST",
        path: "/api/mcp/rpc",
        category: "MCP",
        summary_zh: "MCP (Model Context Protocol) 工具列表与调用",
        summary_en: "MCP JSON-RPC tools/list and tool invocation",
        sample_payload: "{\n  \"jsonrpc\": \"2.0\",\n  \"id\": 1,\n  \"method\": \"tools/list\",\n  \"params\": {}\n}",
    },
];

/// Directory sync external provider choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectorySyncProvider {
    Ldap,
    WeCom,
    DingTalk,
}

impl DirectorySyncProvider {
    pub const ALL: [DirectorySyncProvider; 3] = [Self::Ldap, Self::WeCom, Self::DingTalk];

    pub fn label(self, locale: Locale) -> &'static str {
        match (locale, self) {
            (_, Self::Ldap) => "LDAP / Active Directory",
            (Locale::ZhCn, Self::WeCom) => "企业微信 (WeCom)",
            (Locale::EnUs, Self::WeCom) => "WeCom Directory",
            (Locale::ViVn, Self::WeCom) => "Danh bạ WeCom",
            (Locale::ZhCn, Self::DingTalk) => "钉钉组织架构 (DingTalk)",
            (Locale::EnUs, Self::DingTalk) => "DingTalk Directory",
            (Locale::ViVn, Self::DingTalk) => "Danh bạ DingTalk",
        }
    }
}

/// Enterprise IAM & Directory Sync configuration state.
#[derive(Debug, Clone)]
pub struct IamSyncState {
    pub oidc_enabled: bool,
    pub oidc_issuer: String,
    pub saml_enabled: bool,
    pub saml_entity_id: String,
    pub scim_enabled: bool,
    pub scim_token: String,
    pub scim_token_version: u32,
    pub sync_provider: DirectorySyncProvider,
    pub auto_sync_enabled: bool,
    pub last_sync_at: String,
    pub synced_user_count: usize,
    pub sync_log: Vec<String>,
}

/// Complete Enterprise Governance Admin Console state stored in `view.admin_extras.admin`.
#[derive(Debug, Clone)]
pub struct AdminConsoleState {
    pub active_tab: AdminTab,
    // Audit logs
    pub audit_logs: Vec<AuditLogEntry>,
    pub audit_search: String,
    pub audit_category_filter: String,
    pub last_audit_export_format: Option<String>,
    pub last_audit_export_payload: Option<String>,
    // DLP rules
    pub dlp_rules: Vec<DlpRule>,
    pub next_dlp_id: u64,
    pub dlp_test_input: String,
    pub dlp_last_matches: Vec<DlpMatch>,
    // Storage quota
    pub storage: StorageQuotaState,
    // Webhooks
    pub webhooks: Vec<WebhookEndpoint>,
    pub next_webhook_id: u64,
    pub webhook_deliveries: Vec<WebhookDelivery>,
    pub next_delivery_id: u64,
    // Notifications
    pub channels: Vec<NotificationChannel>,
    pub next_channel_id: u64,
    // OpenAPI Explorer
    pub openapi_category: String,
    pub selected_endpoint_idx: usize,
    pub openapi_last_status: Option<u16>,
    pub openapi_last_response: Option<String>,
    // IAM & Directory Sync
    pub iam: IamSyncState,
}

impl Default for AdminConsoleState {
    fn default() -> Self {
        Self {
            active_tab: AdminTab::Directory,
            audit_logs: vec![
                AuditLogEntry {
                    id: 1001,
                    actor: "kay@openlark.dev".to_string(),
                    action: "auth.mfa.enabled".to_string(),
                    category: "auth".to_string(),
                    resource: "user:kay".to_string(),
                    ip: "10.24.0.18".to_string(),
                    timestamp: "2026-12-03 14:22:10".to_string(),
                },
                AuditLogEntry {
                    id: 1002,
                    actor: "lin.yue@openlark.dev".to_string(),
                    action: "doc.share.public_link".to_string(),
                    category: "doc".to_string(),
                    resource: "doc:10 (Q4 产品路线图)".to_string(),
                    ip: "10.24.1.42".to_string(),
                    timestamp: "2026-12-03 13:58:04".to_string(),
                },
                AuditLogEntry {
                    id: 1003,
                    actor: "system-dlp".to_string(),
                    action: "dlp.rule.triggered".to_string(),
                    category: "security".to_string(),
                    resource: "sheet:20 (Q4 营收模型)".to_string(),
                    ip: "127.0.0.1".to_string(),
                    timestamp: "2026-12-03 12:41:19".to_string(),
                },
                AuditLogEntry {
                    id: 1004,
                    actor: "chen.ming@openlark.dev".to_string(),
                    action: "webhook.delivery.succeeded".to_string(),
                    category: "admin".to_string(),
                    resource: "webhook:1 (SIEM Collector)".to_string(),
                    ip: "10.24.3.7".to_string(),
                    timestamp: "2026-12-03 11:15:52".to_string(),
                },
                AuditLogEntry {
                    id: 1005,
                    actor: "scim-provisioner".to_string(),
                    action: "iam.scim.user_synced".to_string(),
                    category: "iam".to_string(),
                    resource: "org:default (+3 users)".to_string(),
                    ip: "172.16.0.5".to_string(),
                    timestamp: "2026-12-03 09:00:01".to_string(),
                },
            ],
            audit_search: String::new(),
            audit_category_filter: "all".to_string(),
            last_audit_export_format: None,
            last_audit_export_payload: None,
            dlp_rules: vec![
                DlpRule {
                    id: 1,
                    name: "API Secret / Bearer Token".to_string(),
                    pattern: "sk-live-".to_string(),
                    is_regex: false,
                    action: DlpAction::Block,
                    severity: DlpSeverity::Critical,
                    enabled: true,
                },
                DlpRule {
                    id: 2,
                    name: "身份证号 / National ID".to_string(),
                    pattern: "ID_CARD:".to_string(),
                    is_regex: false,
                    action: DlpAction::Redact,
                    severity: DlpSeverity::High,
                    enabled: true,
                },
                DlpRule {
                    id: 3,
                    name: "机密财务外发关键词 (Confidential)".to_string(),
                    pattern: "CONFIDENTIAL".to_string(),
                    is_regex: false,
                    action: DlpAction::Warn,
                    severity: DlpSeverity::Medium,
                    enabled: true,
                },
            ],
            next_dlp_id: 4,
            dlp_test_input: "Draft note with sk-live-994120 and CONFIDENTIAL Q4 forecast".to_string(),
            dlp_last_matches: Vec::new(),
            storage: StorageQuotaState {
                org_limit_gb: 500,
                warn_threshold_pct: 80,
                max_file_size_mb: 512,
                quotas: vec![
                    QuotaUsageRow {
                        name: "核心协同空间 (Workspace #1)".to_string(),
                        scope: "Workspace".to_string(),
                        used_gb: 142.5,
                        limit_gb: 250.0,
                    },
                    QuotaUsageRow {
                        name: "研发知识库 (Workspace #2)".to_string(),
                        scope: "Workspace".to_string(),
                        used_gb: 68.2,
                        limit_gb: 150.0,
                    },
                    QuotaUsageRow {
                        name: "Kay (个人云盘)".to_string(),
                        scope: "User".to_string(),
                        used_gb: 18.6,
                        limit_gb: 50.0,
                    },
                    QuotaUsageRow {
                        name: "林悦 (个人云盘)".to_string(),
                        scope: "User".to_string(),
                        used_gb: 12.4,
                        limit_gb: 50.0,
                    },
                ],
                by_type: vec![
                    FileTypeStorageRow {
                        kind_label_zh: "云文档与 DOCX/PDF",
                        kind_label_en: "Docs & DOCX/PDF",
                        used_gb: 84.3,
                        file_count: 1420,
                    },
                    FileTypeStorageRow {
                        kind_label_zh: "电子表格与多维表",
                        kind_label_en: "Sheets & Base",
                        used_gb: 46.8,
                        file_count: 580,
                    },
                    FileTypeStorageRow {
                        kind_label_zh: "图片与音视频媒体",
                        kind_label_en: "Images & Audio/Video",
                        used_gb: 78.9,
                        file_count: 890,
                    },
                    FileTypeStorageRow {
                        kind_label_zh: "幻灯片与画板附件",
                        kind_label_en: "Slides & Board Assets",
                        used_gb: 31.7,
                        file_count: 345,
                    },
                ],
                policy_notice: None,
            },
            webhooks: vec![
                WebhookEndpoint {
                    id: 1,
                    name: "SIEM Audit Stream".to_string(),
                    url: "https://siem.corp.internal/hooks/openlark".to_string(),
                    events: vec![
                        "audit.logged".to_string(),
                        "dlp.triggered".to_string(),
                        "auth.login".to_string(),
                    ],
                    secret_hint: "whsec_••••8a4f".to_string(),
                    active: true,
                },
                WebhookEndpoint {
                    id: 2,
                    name: "CI Doc Sync Bot".to_string(),
                    url: "https://ci.openlark.dev/webhooks/doc-published".to_string(),
                    events: vec!["doc.updated".to_string(), "wiki.published".to_string()],
                    secret_hint: "whsec_••••3c19".to_string(),
                    active: true,
                },
            ],
            next_webhook_id: 3,
            webhook_deliveries: vec![
                WebhookDelivery {
                    id: 1,
                    webhook_id: 1,
                    event: "dlp.triggered".to_string(),
                    status_code: 200,
                    latency_ms: 42,
                    timestamp: "2026-12-03 14:10:02".to_string(),
                },
                WebhookDelivery {
                    id: 2,
                    webhook_id: 2,
                    event: "doc.updated".to_string(),
                    status_code: 202,
                    latency_ms: 68,
                    timestamp: "2026-12-03 13:45:19".to_string(),
                },
            ],
            next_delivery_id: 3,
            channels: vec![
                NotificationChannel {
                    id: 1,
                    kind: ChannelKind::EmailSmtp,
                    name: "Corporate SMTP Relay".to_string(),
                    target: "smtp.openlark.dev:587 (sec-alerts@openlark.dev)".to_string(),
                    enabled: true,
                    last_test_status: Some("250 OK (118ms)".to_string()),
                },
                NotificationChannel {
                    id: 2,
                    kind: ChannelKind::LarkFeishu,
                    name: "安全运营群机器人".to_string(),
                    target: "https://open.feishu.cn/open-apis/bot/v2/hook/ol-sec".to_string(),
                    enabled: true,
                    last_test_status: Some("200 OK (64ms)".to_string()),
                },
                NotificationChannel {
                    id: 3,
                    kind: ChannelKind::Slack,
                    name: "#sec-ops-alerts".to_string(),
                    target: "https://hooks.slack.com/services/T000/B000/OLK".to_string(),
                    enabled: true,
                    last_test_status: None,
                },
                NotificationChannel {
                    id: 4,
                    kind: ChannelKind::DingTalk,
                    name: "钉钉安全值班群".to_string(),
                    target: "https://oapi.dingtalk.com/robot/send?access_token=ol-dt".to_string(),
                    enabled: false,
                    last_test_status: None,
                },
                NotificationChannel {
                    id: 5,
                    kind: ChannelKind::WeCom,
                    name: "企微运维告警群".to_string(),
                    target: "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=ol-wc".to_string(),
                    enabled: true,
                    last_test_status: None,
                },
            ],
            next_channel_id: 6,
            openapi_category: "ALL".to_string(),
            selected_endpoint_idx: 0,
            openapi_last_status: None,
            openapi_last_response: None,
            iam: IamSyncState {
                oidc_enabled: true,
                oidc_issuer: "https://sso.openlark.dev/realms/enterprise".to_string(),
                saml_enabled: false,
                saml_entity_id: "urn:openlark:sp:enterprise".to_string(),
                scim_enabled: true,
                scim_token: "scim_live_ol_v1_7f3a9b2c1d8e".to_string(),
                scim_token_version: 1,
                sync_provider: DirectorySyncProvider::Ldap,
                auto_sync_enabled: true,
                last_sync_at: "2026-12-03 09:00:01".to_string(),
                synced_user_count: 18,
                sync_log: vec![
                    "[09:00:01] LDAP sync completed: 18 users, 4 departments, 0 errors".to_string(),
                ],
            },
        }
    }
}

impl AdminConsoleState {
    /// Filter audit logs by category and free-text query.
    pub fn filtered_audit_logs(&self) -> Vec<&AuditLogEntry> {
        let q = self.audit_search.trim().to_ascii_lowercase();
        let cat = self.audit_category_filter.as_str();
        self.audit_logs
            .iter()
            .filter(|e| cat == "all" || e.category.eq_ignore_ascii_case(cat))
            .filter(|e| {
                q.is_empty()
                    || e.actor.to_ascii_lowercase().contains(&q)
                    || e.action.to_ascii_lowercase().contains(&q)
                    || e.resource.to_ascii_lowercase().contains(&q)
                    || e.ip.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    /// Export currently filtered audit logs as CSV.
    pub fn export_audit_csv(&mut self) -> String {
        let mut csv = String::from("id,actor,action,category,resource,ip,timestamp\n");
        for e in self.filtered_audit_logs() {
            csv.push_str(&format!(
                "{},\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\"\n",
                e.id,
                e.actor.replace('"', "\"\""),
                e.action.replace('"', "\"\""),
                e.category.replace('"', "\"\""),
                e.resource.replace('"', "\"\""),
                e.ip,
                e.timestamp
            ));
        }
        self.last_audit_export_format = Some("CSV".to_string());
        self.last_audit_export_payload = Some(csv.clone());
        csv
    }

    /// Export currently filtered audit logs as JSON.
    pub fn export_audit_json(&mut self) -> String {
        let items: Vec<serde_json::Value> = self
            .filtered_audit_logs()
            .into_iter()
            .map(|e| {
                serde_json::json!({
                    "id": e.id,
                    "actor": e.actor,
                    "action": e.action,
                    "category": e.category,
                    "resource": e.resource,
                    "ip": e.ip,
                    "timestamp": e.timestamp,
                })
            })
            .collect();
        let json = serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string());
        self.last_audit_export_format = Some("JSON".to_string());
        self.last_audit_export_payload = Some(json.clone());
        json
    }

    /// Add a new DLP rule.
    pub fn add_dlp_rule(
        &mut self,
        name: impl Into<String>,
        pattern: impl Into<String>,
        action: DlpAction,
        severity: DlpSeverity,
    ) -> u64 {
        let id = self.next_dlp_id;
        self.next_dlp_id += 1;
        self.dlp_rules.push(DlpRule {
            id,
            name: name.into(),
            pattern: pattern.into(),
            is_regex: false,
            action,
            severity,
            enabled: true,
        });
        id
    }

    /// Toggle an existing DLP rule's enabled state.
    pub fn toggle_dlp_rule(&mut self, id: u64) {
        if let Some(r) = self.dlp_rules.iter_mut().find(|r| r.id == id) {
            r.enabled = !r.enabled;
        }
    }

    /// Cycle an existing DLP rule's action (`Block -> Warn -> Redact`).
    pub fn cycle_dlp_action(&mut self, id: u64) {
        if let Some(r) = self.dlp_rules.iter_mut().find(|r| r.id == id) {
            r.action = r.action.next();
        }
    }

    /// Cycle an existing DLP rule's severity.
    pub fn cycle_dlp_severity(&mut self, id: u64) {
        if let Some(r) = self.dlp_rules.iter_mut().find(|r| r.id == id) {
            r.severity = r.severity.next();
        }
    }

    /// Delete a DLP rule by ID.
    pub fn delete_dlp_rule(&mut self, id: u64) {
        self.dlp_rules.retain(|r| r.id != id);
    }

    /// Evaluate all enabled DLP rules against `sample`, storing and returning matches.
    pub fn evaluate_dlp(&mut self, sample: &str) -> Vec<DlpMatch> {
        self.dlp_test_input = sample.to_string();
        let lower_sample = sample.to_ascii_lowercase();
        let mut matches = Vec::new();
        for rule in &self.dlp_rules {
            if !rule.enabled || rule.pattern.trim().is_empty() {
                continue;
            }
            let pat = rule.pattern.trim();
            if lower_sample.contains(&pat.to_ascii_lowercase()) {
                matches.push(DlpMatch {
                    rule_id: rule.id,
                    rule_name: rule.name.clone(),
                    action: rule.action,
                    severity: rule.severity,
                    matched_token: pat.to_string(),
                });
            }
        }
        self.dlp_last_matches = matches.clone();
        matches
    }

    /// Adjust organization quota limit in GB.
    pub fn adjust_org_quota_gb(&mut self, delta_gb: i32) {
        let next = (self.storage.org_limit_gb as i32 + delta_gb).clamp(100, 10_000) as u32;
        self.storage.org_limit_gb = next;
        self.storage.policy_notice = Some(format!(
            "Org quota updated: {next} GB (warn at {}%, max file {} MB)",
            self.storage.warn_threshold_pct, self.storage.max_file_size_mb
        ));
    }

    /// Adjust quota warning threshold percentage.
    pub fn adjust_warn_threshold(&mut self, delta: i16) {
        let next = (self.storage.warn_threshold_pct as i16 + delta).clamp(50, 95) as u8;
        self.storage.warn_threshold_pct = next;
        self.storage.policy_notice = Some(format!(
            "Warning threshold updated to {next}% (org limit {} GB)",
            self.storage.org_limit_gb
        ));
    }

    /// Total storage used across file categories in GB.
    pub fn total_storage_used_gb(&self) -> f32 {
        self.storage.by_type.iter().map(|r| r.used_gb).sum()
    }

    /// Add a new webhook endpoint.
    pub fn add_webhook(
        &mut self,
        name: impl Into<String>,
        url: impl Into<String>,
        events: Vec<String>,
    ) -> u64 {
        let id = self.next_webhook_id;
        self.next_webhook_id += 1;
        self.webhooks.push(WebhookEndpoint {
            id,
            name: name.into(),
            url: url.into(),
            events,
            secret_hint: format!("whsec_••••{id:04x}"),
            active: true,
        });
        id
    }

    /// Toggle webhook active state.
    pub fn toggle_webhook(&mut self, id: u64) {
        if let Some(w) = self.webhooks.iter_mut().find(|w| w.id == id) {
            w.active = !w.active;
        }
    }

    /// Delete webhook endpoint.
    pub fn delete_webhook(&mut self, id: u64) {
        self.webhooks.retain(|w| w.id != id);
    }

    /// Trigger a test delivery for a webhook endpoint and record it in the delivery log.
    pub fn trigger_webhook_test(&mut self, webhook_id: u64) -> Option<WebhookDelivery> {
        let wh = self.webhooks.iter().find(|w| w.id == webhook_id)?;
        let did = self.next_delivery_id;
        self.next_delivery_id += 1;
        let delivery = WebhookDelivery {
            id: did,
            webhook_id,
            event: wh
                .events
                .first()
                .cloned()
                .unwrap_or_else(|| "ping.test".to_string()),
            status_code: if wh.active { 200 } else { 409 },
            latency_ms: 28 + (did as u32 * 7) % 55,
            timestamp: "刚刚".to_string(),
        };
        self.webhook_deliveries.insert(0, delivery.clone());
        Some(delivery)
    }

    /// Add a notification channel.
    pub fn add_notification_channel(
        &mut self,
        kind: ChannelKind,
        name: impl Into<String>,
        target: impl Into<String>,
    ) -> u64 {
        let id = self.next_channel_id;
        self.next_channel_id += 1;
        self.channels.push(NotificationChannel {
            id,
            kind,
            name: name.into(),
            target: target.into(),
            enabled: true,
            last_test_status: None,
        });
        id
    }

    /// Toggle notification channel enabled flag.
    pub fn toggle_notification_channel(&mut self, id: u64) {
        if let Some(c) = self.channels.iter_mut().find(|c| c.id == id) {
            c.enabled = !c.enabled;
        }
    }

    /// Send a test message through a notification channel.
    pub fn test_notification_channel(&mut self, id: u64) -> Option<String> {
        let ch = self.channels.iter_mut().find(|c| c.id == id)?;
        let status = if ch.enabled {
            format!("200 OK · Test delivered via {:?}", ch.kind)
        } else {
            "Skipped · Channel is disabled".to_string()
        };
        ch.last_test_status = Some(status.clone());
        Some(status)
    }

    /// Execute the selected OpenAPI endpoint ("Try It"), attempting live HTTP when connected
    /// or returning a structured simulated JSON payload offline.
    pub fn execute_openapi_try_it(
        &mut self,
        server_connected: bool,
        server_url: &str,
    ) -> (u16, String) {
        let spec = OPENAPI_ENDPOINTS
            .get(self.selected_endpoint_idx)
            .unwrap_or(&OPENAPI_ENDPOINTS[0]);

        #[cfg(all(not(target_arch = "wasm32"), feature = "native-http"))]
        if server_connected {
            if let Ok(client) = openlark_core::client::OpenLarkHttpClient::new(server_url) {
                let res = match spec.method {
                    "GET" => client.get_raw(spec.path),
                    "POST" => {
                        let body: serde_json::Value = serde_json::from_str(spec.sample_payload)
                            .unwrap_or_else(|_| serde_json::json!({}));
                        client.post_raw(spec.path, &body)
                    }
                    _ => client.get_raw(spec.path),
                };
                if let Ok(val) = res {
                    let pretty = serde_json::to_string_pretty(&val).unwrap_or_default();
                    self.openapi_last_status = Some(200);
                    self.openapi_last_response = Some(pretty.clone());
                    return (200, pretty);
                }
            }
        }
        let _ = (server_connected, server_url);

        let body = match spec.id {
            "healthz" => serde_json::json!({
                "status": "ok",
                "service": "openlark-server",
                "mode": "local-preview",
                "version": env!("CARGO_PKG_VERSION")
            }),
            "scim-users" => serde_json::json!({
                "schemas": ["urn:ietf:params:scim:api:messages:2.0:ListResponse"],
                "totalResults": self.iam.synced_user_count,
                "Resources": [
                    { "id": "u-1", "userName": "kay@openlark.dev", "active": true }
                ]
            }),
            "mcp-tools" => serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "result": {
                    "tools": ["search_workspace", "read_doc", "update_sheet", "run_dlp_check"]
                }
            }),
            _ => serde_json::json!({
                "ok": true,
                "method": spec.method,
                "endpoint": spec.path,
                "category": spec.category,
                "latency_ms": 14,
                "source": "openlark-openapi-sandbox"
            }),
        };
        let pretty = serde_json::to_string_pretty(&body).unwrap_or_default();
        self.openapi_last_status = Some(200);
        self.openapi_last_response = Some(pretty.clone());
        (200, pretty)
    }

    /// Rotate the SCIM 2.0 bearer provisioning token.
    pub fn rotate_scim_token(&mut self) -> String {
        self.iam.scim_token_version += 1;
        let v = self.iam.scim_token_version;
        let tok = format!("scim_live_ol_v{v}_{:04x}{:04x}", v * 7919 % 65535, v * 3571 % 65535);
        self.iam.scim_token = tok.clone();
        self.iam
            .sync_log
            .insert(0, format!("[now] Rotated SCIM 2.0 bearer token to v{v}"));
        tok
    }

    /// Trigger a manual directory sync for the active provider (LDAP / WeCom / DingTalk).
    pub fn trigger_directory_sync(&mut self, current_member_count: usize) -> String {
        self.iam.synced_user_count = current_member_count.max(self.iam.synced_user_count) + 1;
        self.iam.last_sync_at = "刚刚 (2026-12-03)".to_string();
        let entry = format!(
            "[now] {:?} manual sync succeeded: {} users reconciled, 0 conflicts",
            self.iam.sync_provider, self.iam.synced_user_count
        );
        self.iam.sync_log.insert(0, entry.clone());
        self.audit_logs.insert(
            0,
            AuditLogEntry {
                id: self.audit_logs.iter().map(|a| a.id).max().unwrap_or(1000) + 1,
                actor: "iam-sync-runner".to_string(),
                action: format!("iam.{:?}.manual_sync", self.iam.sync_provider).to_ascii_lowercase(),
                category: "iam".to_string(),
                resource: format!("org:default ({} users)", self.iam.synced_user_count),
                ip: "127.0.0.1".to_string(),
                timestamp: "刚刚".to_string(),
            },
        );
        entry
    }
}

#[derive(Default)]
struct OrgUiState {
    selected_dept: Option<String>,
    invite_open: bool,
    invite_role_idx: usize, // 0 = Member, 1 = Admin
    invite_dept_idx: usize,
}

thread_local! {
    static ORG_UI: RefCell<OrgUiState> = RefCell::new(OrgUiState::default());
}

fn submit_org_invite(
    view: &mut OpenLarkAppView,
    raw_email: &str,
    cx: &mut Context<OpenLarkAppView>,
) {
    let trimmed = raw_email.trim();
    if trimmed.is_empty() {
        return;
    }
    let email = if trimmed.contains('@') {
        trimmed.to_string()
    } else {
        format!("{trimmed}@openlark.dev")
    };
    let (role_idx, dept_idx) = ORG_UI.with(|st| {
        let s = st.borrow();
        (s.invite_role_idx, s.invite_dept_idx)
    });
    let role = if role_idx == 1 { "Admin" } else { "Member" };
    let dept = ORG_DEPARTMENTS
        .get(dept_idx)
        .copied()
        .unwrap_or("核心协同套件");
    let display_name = email.split('@').next().unwrap_or("新成员").to_string();

    if !view
        .snapshot
        .org_members
        .iter()
        .any(|m| m.email.eq_ignore_ascii_case(&email))
    {
        let next_id = view
            .snapshot
            .org_members
            .iter()
            .map(|m| m.id)
            .max()
            .unwrap_or(0)
            + 1;
        view.snapshot.org_members.push(OrgMember {
            id: next_id,
            name: display_name.clone(),
            email: email.clone(),
            department: dept.to_string(),
            title: if role_idx == 1 {
                "空间管理员".to_string()
            } else {
                "研发成员".to_string()
            },
            role: role.to_string(),
            mfa_enabled: false,
        });
    }
    if !view
        .snapshot
        .collaborators
        .iter()
        .any(|c| c.email.eq_ignore_ascii_case(&email))
    {
        let initials: String = display_name.chars().take(1).collect();
        view.snapshot.collaborators.push(Collaborator {
            name: display_name,
            email,
            initials: initials.to_ascii_uppercase(),
            role: "可编辑".to_string(),
            color_hex: "#FF8800".to_string(),
        });
    }

    let inv_handle = view.invite_email_input.clone();
    cx.update_entity(&inv_handle, |inp, icx| {
        inp.set_value("");
        icx.notify();
    });
    ORG_UI.with(|st| {
        st.borrow_mut().invite_open = false;
    });
}

pub fn render_org_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    _cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let locale = view.admin_extras.locale;
    let admin = &view.admin_extras.admin;
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 96.0);
    let e_scroll = entity.clone();
    let e_open_invite = entity.clone();
    let e_open_survey = entity.clone();
    let inv_focus = view.invite_email_input.clone();

    let total_members = view.snapshot.org_members.len();
    let mfa_count = view
        .snapshot
        .org_members
        .iter()
        .filter(|m| m.mfa_enabled)
        .count();

    // Enterprise Admin Console tab navigation strip
    let mut tab_strip = h_flex()
        .id("admin-tab-strip")
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .pb(6.0);
    for (ti, tab) in AdminTab::ALL.iter().copied().enumerate() {
        let active = admin.active_tab == tab;
        let e_tab = entity.clone();
        tab_strip = tab_strip.child(
            h_flex()
                .id(("admin-tab", ti))
                .h(32.0)
                .px(12.0)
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
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    e_tab.update(app, |this, tcx| {
                        this.admin_extras.admin.active_tab = tab;
                        this.main_scroll_y = 0.0;
                        tcx.notify();
                    });
                })
                .child(
                    text(tab.label(locale))
                        .size(12.5)
                        .weight(if active { 600 } else { 500 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let tab_body = match admin.active_tab {
        AdminTab::Directory => render_directory_tab(view, locale, compact, theme, entity.clone()),
        AdminTab::AuditLogs => render_audit_logs_tab(admin, locale, theme, entity.clone()),
        AdminTab::DlpRules => render_dlp_rules_tab(admin, locale, theme, entity.clone()),
        AdminTab::StorageQuota => {
            render_storage_quota_tab(admin, locale, compact, theme, entity.clone())
        }
        AdminTab::Webhooks => render_webhooks_tab(admin, locale, theme, entity.clone()),
        AdminTab::Notifications => render_notifications_tab(admin, locale, theme, entity.clone()),
        AdminTab::OpenApi => render_openapi_tab(admin, locale, theme, entity.clone()),
        AdminTab::IamSync => render_iam_sync_tab(admin, locale, theme, entity.clone()),
    };

    let invite_dialog = render_invite_dialog(view, profile, locale, theme, entity.clone());

    let subtitle = match locale {
        Locale::ZhCn => format!(
            "{} · 共 {} 名成员 · {} 人已启用 MFA",
            view.active_workspace_name(),
            total_members,
            mfa_count
        ),
        Locale::EnUs => format!(
            "{} · {} members · {} MFA enabled",
            view.active_workspace_name(),
            total_members,
            mfa_count
        ),
        Locale::ViVn => format!(
            "{} · {} thành viên · {} người đã bật 2 lớp",
            view.active_workspace_name(),
            total_members,
            mfa_count
        ),
    };

    let content = v_flex()
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(14.0)
        .child(
            h_flex()
                .w_full()
                .min_h(64.0)
                .pl(extra_pl)
                .pr(extra_pr)
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    h_flex()
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            v_flex()
                                .gap(4.0)
                                .child(
                                    text(t(locale, "org.title"))
                                        .size(20.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(subtitle)
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .flex_wrap()
                        .child(Badge::new("org-badge", t(locale, "org.badge")).theme(theme.kit))
                        .child(
                            Button::new("org-open-survey-btn", t(locale, "org.open_survey"))
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_open_survey.update(app, |this, tcx| {
                                        this.admin_extras.survey_modal_open = true;
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("org-invite-open-btn", t(locale, "org.invite_btn"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |win, app| {
                                    let fh = inv_focus.read(app).focus_handle().clone();
                                    ORG_UI.with(|st| st.borrow_mut().invite_open = true);
                                    e_open_invite.update(app, |_, tcx| tcx.notify());
                                    win.focus(&fh);
                                }),
                        ),
                ),
        )
        .child(tab_strip)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(tab_body);

    div()
        .size_full()
        .child(
            VScroll::new("org-view", view.main_scroll_y, content)
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
        )
        .child(invite_dialog)
}

fn render_directory_tab(
    view: &OpenLarkAppView,
    locale: Locale,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let selected_dept = ORG_UI.with(|st| st.borrow().selected_dept.clone());
    let total_members = view.snapshot.org_members.len();
    let mfa_count = view
        .snapshot
        .org_members
        .iter()
        .filter(|m| m.mfa_enabled)
        .count();
    let mfa_pct = (mfa_count * 100).checked_div(total_members).unwrap_or(0);

    let mut departments: Vec<String> = Vec::new();
    for m in &view.snapshot.org_members {
        if !departments.contains(&m.department) {
            departments.push(m.department.clone());
        }
    }

    let filtered_members: Vec<&OrgMember> = view
        .snapshot
        .org_members
        .iter()
        .filter(|m| {
            selected_dept
                .as_deref()
                .is_none_or(|dept| m.department == dept)
        })
        .collect();

    let mut dept_bar = h_flex().w_full().gap(6.0).flex_wrap().items_center();
    let all_active = selected_dept.is_none();
    let e_dept_all = entity.clone();
    dept_bar = dept_bar.child(
        h_flex()
            .id("org-dept-all")
            .h(30.0)
            .px(12.0)
            .items_center()
            .rounded(6.0)
            .cursor_pointer()
            .bg(if all_active {
                theme.active_bg
            } else {
                theme.sidebar_bg
            })
            .when(!all_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
            .on_click(move |_, _, app| {
                ORG_UI.with(|st| st.borrow_mut().selected_dept = None);
                e_dept_all.update(app, |_, tcx| tcx.notify());
            })
            .child(
                text(format!("{} ({total_members})", t(locale, "org.all_members")))
                    .size(12.5)
                    .weight(if all_active { 600 } else { 400 })
                    .color(if all_active {
                        theme.kit.accent
                    } else {
                        theme.kit.text_secondary
                    }),
            ),
    );

    for (di, dept) in departments.iter().enumerate() {
        let is_active = selected_dept.as_deref() == Some(dept.as_str());
        let cnt = view
            .snapshot
            .org_members
            .iter()
            .filter(|m| &m.department == dept)
            .count();
        let dept_clone = dept.clone();
        let e_dept = entity.clone();
        dept_bar = dept_bar.child(
            h_flex()
                .id(("org-dept-tab", di))
                .h(30.0)
                .px(12.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if is_active {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .when(!is_active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    let next = dept_clone.clone();
                    ORG_UI.with(|st| st.borrow_mut().selected_dept = Some(next));
                    e_dept.update(app, |_, tcx| tcx.notify());
                })
                .child(
                    text(format!("{dept} ({cnt})"))
                        .size(12.5)
                        .weight(if is_active { 600 } else { 400 })
                        .color(if is_active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    let stats_row = h_flex()
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .child(org_stat_card(
            "org-stat-members",
            t(locale, "org.stat.members"),
            format!("{total_members}"),
            theme,
            compact,
        ))
        .child(org_stat_card(
            "org-stat-depts",
            t(locale, "org.stat.depts"),
            format!("{}", departments.len()),
            theme,
            compact,
        ))
        .child(org_stat_card(
            "org-stat-mfa",
            t(locale, "org.stat.mfa"),
            format!("{mfa_count}/{total_members} ({mfa_pct}%)"),
            theme,
            compact,
        ));

    let mut list = v_flex()
        .id("org-members-list")
        .w_full()
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .rounded(8.0)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(36.0)
                .px(14.0)
                .items_center()
                .justify_between()
                .bg(theme.sidebar_bg)
                .child(
                    text(t(locale, "org.col.member"))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(t(locale, "org.col.role_sec"))
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    for (idx, m) in filtered_members.iter().enumerate() {
        let member_id = m.id;
        let is_owner = m.role.eq_ignore_ascii_case("owner");
        let initial: String = m.name.chars().take(1).collect();
        let bg_color = match idx % 3 {
            0 => theme.kit.accent,
            1 => theme.peer_2,
            _ => theme.peer_3,
        };
        let e_role = entity.clone();
        let e_mfa = entity.clone();

        list = list
            .child(
                h_flex()
                    .id(("org-member-row", idx))
                    .w_full()
                    .px(14.0)
                    .py(12.0)
                    .gap(10.0)
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .gap(10.0)
                            .items_center()
                            .child(
                                h_flex()
                                    .w(30.0)
                                    .h(30.0)
                                    .rounded(15.0)
                                    .bg(bg_color)
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        text(initial)
                                            .size(12.0)
                                            .weight(700)
                                            .color(Color::WHITE),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap(2.0)
                                    .child(
                                        text(format!("{} · {}", m.name, m.title))
                                            .size(13.5)
                                            .weight(600)
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(m.email.clone())
                                            .size(11.5)
                                            .color(theme.kit.text_muted),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .flex_wrap()
                            .child(
                                Badge::new(("org-dept", idx), m.department.clone())
                                    .theme(theme.kit),
                            )
                            .child(if is_owner {
                                h_flex()
                                    .id(("org-role-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(theme.callout_bg)
                                    .child(
                                        text(t(locale, "org.role.owner"))
                                            .size(11.5)
                                            .weight(600)
                                            .color(theme.kit.accent),
                                    )
                            } else {
                                let role_label = if m.role.eq_ignore_ascii_case("admin") {
                                    t(locale, "org.role.admin")
                                } else {
                                    t(locale, "org.role.member")
                                };
                                h_flex()
                                    .id(("org-role-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(theme.sidebar_bg)
                                    .border_1()
                                    .border_color(theme.kit.border)
                                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_role.update(app, |this, tcx| {
                                            if let Some(mem) = this
                                                .snapshot
                                                .org_members
                                                .iter_mut()
                                                .find(|x| x.id == member_id)
                                            {
                                                mem.role = if mem.role.eq_ignore_ascii_case("admin")
                                                {
                                                    "Member".to_string()
                                                } else {
                                                    "Admin".to_string()
                                                };
                                            }
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(role_label)
                                            .size(11.5)
                                            .weight(500)
                                            .color(theme.kit.text_primary),
                                    )
                            })
                            .child(
                                h_flex()
                                    .id(("org-mfa-btn", idx))
                                    .h(24.0)
                                    .px(8.0)
                                    .items_center()
                                    .rounded(6.0)
                                    .bg(if m.mfa_enabled {
                                        theme.status_done_bg
                                    } else {
                                        theme.sidebar_bg
                                    })
                                    .border_1()
                                    .border_color(if m.mfa_enabled {
                                        theme.status_done_fg
                                    } else {
                                        theme.kit.border
                                    })
                                    .hover(|s| s.bg(theme.hover_bg))
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_mfa.update(app, |this, tcx| {
                                            if let Some(mem) = this
                                                .snapshot
                                                .org_members
                                                .iter_mut()
                                                .find(|x| x.id == member_id)
                                            {
                                                mem.mfa_enabled = !mem.mfa_enabled;
                                            }
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(if m.mfa_enabled {
                                            t(locale, "org.mfa.on")
                                        } else {
                                            t(locale, "org.mfa.off")
                                        })
                                        .size(11.5)
                                        .weight(500)
                                        .color(if m.mfa_enabled {
                                            theme.status_done_fg
                                        } else {
                                            theme.kit.text_muted
                                        }),
                                    ),
                            ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    v_flex()
        .id("admin-panel-directory")
        .w_full()
        .gap(14.0)
        .child(stats_row)
        .child(dept_bar)
        .child(list)
}

fn render_audit_logs_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_csv = entity.clone();
    let e_json = entity.clone();
    let categories = ["all", "auth", "doc", "security", "admin", "iam"];
    let mut filter_bar = h_flex().w_full().gap(6.0).flex_wrap().items_center();
    for (ci, cat) in categories.iter().enumerate() {
        let active = admin.audit_category_filter == *cat;
        let cat_s = (*cat).to_string();
        let e_cat = entity.clone();
        let label = if *cat == "all" {
            t(locale, "audit.filter_all").to_string()
        } else {
            cat.to_ascii_uppercase()
        };
        filter_bar = filter_bar.child(
            h_flex()
                .id(("audit-cat", ci))
                .h(28.0)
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
                    let next = cat_s.clone();
                    e_cat.update(app, |this, tcx| {
                        this.admin_extras.admin.audit_category_filter = next;
                        tcx.notify();
                    });
                })
                .child(
                    text(label)
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    let rows = admin.filtered_audit_logs();
    let mut table = v_flex()
        .id("admin-audit-table")
        .w_full()
        .rounded(8.0)
        .border_1()
        .border_color(theme.kit.border)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(34.0)
                .px(12.0)
                .gap(8.0)
                .items_center()
                .bg(theme.sidebar_bg)
                .child(div().w(150.0).child(text(t(locale, "audit.col.actor")).size(11.5).weight(600).color(theme.kit.text_secondary)))
                .child(div().w(160.0).child(text(t(locale, "audit.col.action")).size(11.5).weight(600).color(theme.kit.text_secondary)))
                .child(div().flex_1().child(text(t(locale, "audit.col.resource")).size(11.5).weight(600).color(theme.kit.text_secondary)))
                .child(div().w(96.0).child(text(t(locale, "audit.col.ip")).size(11.5).weight(600).color(theme.kit.text_secondary)))
                .child(div().w(130.0).child(text(t(locale, "audit.col.time")).size(11.5).weight(600).color(theme.kit.text_secondary))),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    for (idx, e) in rows.iter().enumerate() {
        table = table
            .child(
                h_flex()
                    .id(("audit-row", idx))
                    .w_full()
                    .px(12.0)
                    .py(9.0)
                    .gap(8.0)
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(div().w(150.0).child(text(e.actor.clone()).size(12.0).weight(500).color(theme.kit.text_primary)))
                    .child(div().w(160.0).child(Badge::new(("audit-act", idx), e.action.clone()).theme(theme.kit)))
                    .child(div().flex_1().child(text(e.resource.clone()).size(12.0).color(theme.kit.text_secondary)))
                    .child(div().w(96.0).child(text(e.ip.clone()).size(11.5).color(theme.kit.text_muted)))
                    .child(div().w(130.0).child(text(e.timestamp.clone()).size(11.5).color(theme.kit.text_muted))),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    v_flex()
        .id("admin-panel-audit")
        .w_full()
        .gap(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .flex_wrap()
                .gap(8.0)
                .child(
                    text(format!("{} ({})", t(locale, "audit.title"), rows.len()))
                        .size(15.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .gap(8.0)
                        .child(
                            Button::new("audit-export-csv", t(locale, "audit.export_csv"))
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_csv.update(app, |this, tcx| {
                                        this.admin_extras.admin.export_audit_csv();
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("audit-export-json", t(locale, "audit.export_json"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_json.update(app, |this, tcx| {
                                        this.admin_extras.admin.export_audit_json();
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        )
        .child(filter_bar)
        .when_some(admin.last_audit_export_format.clone(), |d, fmt| {
            let bytes = admin
                .last_audit_export_payload
                .as_ref()
                .map(|s| s.len())
                .unwrap_or(0);
            d.child(
                div()
                    .id("audit-export-banner")
                    .w_full()
                    .p(10.0)
                    .rounded(6.0)
                    .bg(theme.status_done_bg)
                    .child(
                        text(format!("✓ Exported {fmt} audit report ({bytes} bytes)"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.status_done_fg),
                    ),
            )
        })
        .child(table)
}

fn render_dlp_rules_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add = entity.clone();
    let e_scan = entity.clone();

    let mut rules_col = v_flex().w_full().gap(8.0);
    for (idx, r) in admin.dlp_rules.iter().enumerate() {
        let rid = r.id;
        let e_tog = entity.clone();
        let e_act = entity.clone();
        let e_sev = entity.clone();
        let e_del = entity.clone();
        rules_col = rules_col.child(
            h_flex()
                .id(("dlp-rule-row", idx))
                .w_full()
                .p(12.0)
                .gap(8.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(3.0)
                        .child(
                            text(r.name.clone())
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("Pattern: `{}`", r.pattern))
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .flex_wrap()
                        .child(
                            Button::new(("dlp-act-btn", idx), r.action.label(locale))
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_act.update(app, |this, tcx| {
                                        this.admin_extras.admin.cycle_dlp_action(rid);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(("dlp-sev-btn", idx), r.severity.as_str())
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_sev.update(app, |this, tcx| {
                                        this.admin_extras.admin.cycle_dlp_severity(rid);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(
                                ("dlp-toggle-btn", idx),
                                if r.enabled {
                                    t(locale, "common.enabled")
                                } else {
                                    t(locale, "common.disabled")
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_tog.update(app, |this, tcx| {
                                    this.admin_extras.admin.toggle_dlp_rule(rid);
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new(("dlp-del-btn", idx), t(locale, "common.delete"))
                                .ghost()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_del.update(app, |this, tcx| {
                                        this.admin_extras.admin.delete_dlp_rule(rid);
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        );
    }

    let mut scan_panel = v_flex()
        .id("dlp-scan-panel")
        .w_full()
        .p(12.0)
        .gap(8.0)
        .rounded(8.0)
        .bg(theme.callout_bg)
        .border_1()
        .border_color(theme.callout_border)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(format!("Sample: {}", admin.dlp_test_input))
                        .size(12.0)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("dlp-run-scan-btn", t(locale, "dlp.run_scan"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_scan.update(app, |this, tcx| {
                                let sample = this.admin_extras.admin.dlp_test_input.clone();
                                this.admin_extras.admin.evaluate_dlp(&sample);
                                tcx.notify();
                            });
                        }),
                ),
        );

    for (mi, m) in admin.dlp_last_matches.iter().enumerate() {
        scan_panel = scan_panel.child(
            div()
                .id(("dlp-match-row", mi))
                .px(8.0)
                .py(5.0)
                .rounded(5.0)
                .bg(theme.status_rev_bg)
                .child(
                    text(format!(
                        "[{}] {} -> {} (matched `{}`)",
                        m.severity.as_str(),
                        m.rule_name,
                        m.action.label(locale),
                        m.matched_token
                    ))
                    .size(12.0)
                    .color(theme.status_rev_fg),
                ),
        );
    }

    v_flex()
        .id("admin-panel-dlp")
        .w_full()
        .gap(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "dlp.title"))
                        .size(15.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("dlp-add-rule-btn", t(locale, "dlp.add_rule"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_add.update(app, |this, tcx| {
                                let n = this.admin_extras.admin.next_dlp_id;
                                this.admin_extras.admin.add_dlp_rule(
                                    format!("Custom Secret Rule #{n}"),
                                    format!("SECRET_TOKEN_{n}"),
                                    DlpAction::Block,
                                    DlpSeverity::High,
                                );
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(rules_col)
        .child(scan_panel)
}

fn render_storage_quota_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    compact: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let total_used = admin.total_storage_used_gb();
    let org_limit = admin.storage.org_limit_gb as f32;
    let total_pct = ((total_used / org_limit.max(1.0)) * 100.0).min(100.0);
    let e_inc = entity.clone();
    let e_dec = entity.clone();
    let e_warn_up = entity.clone();
    let e_warn_dn = entity;

    let mut ws_bars = v_flex().w_full().gap(8.0);
    for (idx, q) in admin.storage.quotas.iter().enumerate() {
        let pct = ((q.used_gb / q.limit_gb.max(1.0)) * 100.0).min(100.0);
        let bar_w = if compact { 180.0 } else { 320.0 };
        ws_bars = ws_bars.child(
            v_flex()
                .id(("quota-ws-row", idx))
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
                            text(format!("{} [{}]", q.name, q.scope))
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            text(format!("{:.1} / {:.0} GB ({:.0}%)", q.used_gb, q.limit_gb, pct))
                                .size(12.0)
                                .color(theme.kit.text_secondary),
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
                                .w((bar_w * (pct / 100.0)).max(4.0))
                                .h(10.0)
                                .rounded(5.0)
                                .bg(if pct >= admin.storage.warn_threshold_pct as f32 {
                                    theme.peer_3
                                } else {
                                    theme.kit.accent
                                }),
                        ),
                ),
        );
    }

    let mut type_cards = h_flex().w_full().gap(10.0).flex_wrap();
    for (idx, row) in admin.storage.by_type.iter().enumerate() {
        let lbl = match locale {
            Locale::ZhCn => row.kind_label_zh,
            Locale::EnUs | Locale::ViVn => row.kind_label_en,
        };
        type_cards = type_cards.child(
            v_flex()
                .id(("quota-type-card", idx))
                .flex_1()
                .min_w(160.0)
                .p(12.0)
                .gap(4.0)
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(text(lbl).size(12.0).color(theme.kit.text_muted))
                .child(
                    text(format!("{:.1} GB", row.used_gb))
                        .size(16.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(format!("{} files", row.file_count))
                        .size(11.5)
                        .color(theme.kit.text_secondary),
                ),
        );
    }

    v_flex()
        .id("admin-panel-quota")
        .w_full()
        .gap(14.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "quota.title"))
                        .size(15.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Badge::new(
                        "quota-total-badge",
                        format!("{:.1} / {} GB ({:.0}%)", total_used, admin.storage.org_limit_gb, total_pct),
                    )
                    .variant(BadgeVariant::Accent)
                    .theme(theme.kit),
                ),
        )
        .child(
            text(t(locale, "quota.breakdown"))
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_secondary),
        )
        .child(type_cards)
        .child(
            text(t(locale, "quota.workspaces"))
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_secondary),
        )
        .child(ws_bars)
        .child(
            v_flex()
                .id("quota-policy-editor")
                .w_full()
                .p(12.0)
                .gap(8.0)
                .rounded(8.0)
                .bg(theme.callout_bg)
                .border_1()
                .border_color(theme.callout_border)
                .child(
                    text(t(locale, "quota.policy"))
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap(8.0)
                        .flex_wrap()
                        .items_center()
                        .child(
                            Button::new("quota-dec-btn", "-100 GB")
                                .secondary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_dec.update(app, |this, tcx| {
                                        this.admin_extras.admin.adjust_org_quota_gb(-100);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("quota-inc-btn", "+100 GB")
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_inc.update(app, |this, tcx| {
                                        this.admin_extras.admin.adjust_org_quota_gb(100);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("quota-warn-dn", "Warn -5%")
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_warn_dn.update(app, |this, tcx| {
                                        this.admin_extras.admin.adjust_warn_threshold(-5);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("quota-warn-up", "Warn +5%")
                                .outline()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_warn_up.update(app, |this, tcx| {
                                        this.admin_extras.admin.adjust_warn_threshold(5);
                                        tcx.notify();
                                    });
                                }),
                        ),
                )
                .when_some(admin.storage.policy_notice.clone(), |d, note| {
                    d.child(text(note).size(12.0).color(theme.kit.accent))
                }),
        )
}

fn render_webhooks_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add = entity.clone();

    let mut hooks_col = v_flex().w_full().gap(8.0);
    for (idx, wh) in admin.webhooks.iter().enumerate() {
        let wid = wh.id;
        let e_test = entity.clone();
        let e_tog = entity.clone();
        let e_del = entity.clone();
        hooks_col = hooks_col.child(
            h_flex()
                .id(("webhook-row", idx))
                .w_full()
                .p(12.0)
                .gap(8.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(3.0)
                        .child(
                            text(format!("{} · {}", wh.name, wh.secret_hint))
                                .size(13.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(text(wh.url.clone()).size(11.5).color(theme.kit.text_muted))
                        .child(
                            text(format!("Events: {}", wh.events.join(", ")))
                                .size(11.5)
                                .color(theme.kit.accent),
                        ),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .items_center()
                        .child(
                            Button::new(("webhook-test-btn", idx), t(locale, "common.test"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_test.update(app, |this, tcx| {
                                        this.admin_extras.admin.trigger_webhook_test(wid);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(
                                ("webhook-tog-btn", idx),
                                if wh.active {
                                    t(locale, "common.enabled")
                                } else {
                                    t(locale, "common.disabled")
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_tog.update(app, |this, tcx| {
                                    this.admin_extras.admin.toggle_webhook(wid);
                                    tcx.notify();
                                });
                            }),
                        )
                        .child(
                            Button::new(("webhook-del-btn", idx), t(locale, "common.delete"))
                                .ghost()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_del.update(app, |this, tcx| {
                                        this.admin_extras.admin.delete_webhook(wid);
                                        tcx.notify();
                                    });
                                }),
                        ),
                ),
        );
    }

    let mut deliv_col = v_flex().w_full().gap(6.0);
    for (idx, d) in admin.webhook_deliveries.iter().take(6).enumerate() {
        deliv_col = deliv_col.child(
            h_flex()
                .id(("webhook-delivery-row", idx))
                .w_full()
                .px(10.0)
                .py(7.0)
                .justify_between()
                .items_center()
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .child(
                    text(format!(
                        "#{} · webhook:{} · {}",
                        d.id, d.webhook_id, d.event
                    ))
                    .size(12.0)
                    .color(theme.kit.text_primary),
                )
                .child(
                    text(format!("HTTP {} · {}ms · {}", d.status_code, d.latency_ms, d.timestamp))
                        .size(11.5)
                        .color(if d.status_code < 300 {
                            theme.status_done_fg
                        } else {
                            theme.peer_1
                        }),
                ),
        );
    }

    v_flex()
        .id("admin-panel-webhooks")
        .w_full()
        .gap(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "webhook.title"))
                        .size(15.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("webhook-add-btn", t(locale, "webhook.add"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_add.update(app, |this, tcx| {
                                let n = this.admin_extras.admin.next_webhook_id;
                                this.admin_extras.admin.add_webhook(
                                    format!("Automation Hook #{n}"),
                                    format!("https://hooks.openlark.dev/v1/endpoint-{n}"),
                                    vec!["doc.created".to_string(), "survey.submitted".to_string()],
                                );
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(hooks_col)
        .child(
            text(t(locale, "webhook.deliveries"))
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_secondary),
        )
        .child(deliv_col)
}

fn render_notifications_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add = entity.clone();

    let mut list = v_flex().w_full().gap(8.0);
    for (idx, ch) in admin.channels.iter().enumerate() {
        let cid = ch.id;
        let e_tog = entity.clone();
        let e_test = entity.clone();
        list = list.child(
            h_flex()
                .id(("notif-ch-row", idx))
                .w_full()
                .p(12.0)
                .gap(8.0)
                .justify_between()
                .items_center()
                .flex_wrap()
                .rounded(8.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    v_flex()
                        .gap(3.0)
                        .child(
                            h_flex()
                                .gap(6.0)
                                .items_center()
                                .child(
                                    Badge::new(("notif-kind", idx), ch.kind.label(locale))
                                        .variant(BadgeVariant::Accent)
                                        .theme(theme.kit),
                                )
                                .child(
                                    text(ch.name.clone())
                                        .size(13.5)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .child(
                            text(ch.target.clone())
                                .size(11.5)
                                .color(theme.kit.text_muted),
                        )
                        .when_some(ch.last_test_status.clone(), |d, st| {
                            d.child(text(st).size(11.5).color(theme.status_done_fg))
                        }),
                )
                .child(
                    h_flex()
                        .gap(6.0)
                        .child(
                            Button::new(("notif-test-btn", idx), t(locale, "notif.test_send"))
                                .primary()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_test.update(app, |this, tcx| {
                                        this.admin_extras.admin.test_notification_channel(cid);
                                        tcx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new(
                                ("notif-tog-btn", idx),
                                if ch.enabled {
                                    t(locale, "common.enabled")
                                } else {
                                    t(locale, "common.disabled")
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_tog.update(app, |this, tcx| {
                                    this.admin_extras.admin.toggle_notification_channel(cid);
                                    tcx.notify();
                                });
                            }),
                        ),
                ),
        );
    }

    v_flex()
        .id("admin-panel-notifications")
        .w_full()
        .gap(12.0)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(t(locale, "notif.title"))
                        .size(15.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("notif-add-btn", t(locale, "notif.add"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_add.update(app, |this, tcx| {
                                let n = this.admin_extras.admin.next_channel_id;
                                let kind = ChannelKind::ALL[(n as usize) % ChannelKind::ALL.len()];
                                this.admin_extras.admin.add_notification_channel(
                                    kind,
                                    format!("Custom Alert Channel #{n}"),
                                    format!("https://notify.openlark.dev/channels/{n}"),
                                );
                                tcx.notify();
                            });
                        }),
                ),
        )
        .child(list)
}

fn render_openapi_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let cats = ["ALL", "REST", "SCIM", "AI", "MCP"];
    let mut cat_bar = h_flex().w_full().gap(6.0).flex_wrap();
    for (ci, c) in cats.iter().enumerate() {
        let active = admin.openapi_category == *c;
        let next_c = (*c).to_string();
        let e_cat = entity.clone();
        cat_bar = cat_bar.child(
            h_flex()
                .id(("openapi-cat", ci))
                .h(28.0)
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
                    let v = next_c.clone();
                    e_cat.update(app, |this, tcx| {
                        this.admin_extras.admin.openapi_category = v;
                        tcx.notify();
                    });
                })
                .child(
                    text(*c)
                        .size(12.0)
                        .weight(if active { 600 } else { 400 })
                        .color(if active {
                            theme.kit.accent
                        } else {
                            theme.kit.text_secondary
                        }),
                ),
        );
    }

    let mut ep_list = v_flex().w_full().gap(6.0);
    for (idx, ep) in OPENAPI_ENDPOINTS.iter().enumerate() {
        if admin.openapi_category != "ALL" && ep.category != admin.openapi_category {
            continue;
        }
        let selected = admin.selected_endpoint_idx == idx;
        let e_sel = entity.clone();
        let summary = match locale {
            Locale::ZhCn => ep.summary_zh,
            Locale::EnUs | Locale::ViVn => ep.summary_en,
        };
        ep_list = ep_list.child(
            h_flex()
                .id(("openapi-ep", idx))
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if selected {
                    theme.active_bg
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if selected {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.admin_extras.admin.selected_endpoint_idx = idx;
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .child(
                            Badge::new(("openapi-meth", idx), ep.method)
                                .variant(BadgeVariant::Accent)
                                .theme(theme.kit),
                        )
                        .child(
                            text(ep.path)
                                .size(12.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    text(summary)
                        .size(11.5)
                        .color(theme.kit.text_secondary),
                ),
        );
    }

    let active_ep = OPENAPI_ENDPOINTS
        .get(admin.selected_endpoint_idx)
        .unwrap_or(&OPENAPI_ENDPOINTS[0]);
    let e_try = entity;

    let try_panel = v_flex()
        .id("openapi-try-panel")
        .w_full()
        .p(12.0)
        .gap(8.0)
        .rounded(8.0)
        .bg(theme.callout_bg)
        .border_1()
        .border_color(theme.callout_border)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    text(format!("{} {}", active_ep.method, active_ep.path))
                        .size(13.5)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    Button::new("openapi-try-btn", t(locale, "openapi.try_it"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |_, app| {
                            e_try.update(app, |this, tcx| {
                                let conn = this.server_connected;
                                let url = this.server_url.clone();
                                this.admin_extras.admin.execute_openapi_try_it(conn, &url);
                                tcx.notify();
                            });
                        }),
                ),
        )
        .when(!active_ep.sample_payload.is_empty(), |d| {
            d.child(
                v_flex()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(t(locale, "openapi.payload"))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.text_secondary),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(8.0)
                            .rounded(6.0)
                            .bg(theme.canvas_bg)
                            .child(
                                text(active_ep.sample_payload)
                                    .size(11.5)
                                    .color(theme.kit.text_primary),
                            ),
                    ),
            )
        })
        .when_some(admin.openapi_last_response.clone(), |d, resp| {
            let code = admin.openapi_last_status.unwrap_or(200);
            d.child(
                v_flex()
                    .id("openapi-response-box")
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(format!("{} (HTTP {code})", t(locale, "openapi.response")))
                            .size(11.5)
                            .weight(600)
                            .color(theme.status_done_fg),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(8.0)
                            .rounded(6.0)
                            .bg(theme.canvas_bg)
                            .child(text(resp).size(11.5).color(theme.kit.text_primary)),
                    ),
            )
        });

    v_flex()
        .id("admin-panel-openapi")
        .w_full()
        .gap(12.0)
        .child(
            text(t(locale, "openapi.title"))
                .size(15.5)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(cat_bar)
        .child(ep_list)
        .child(try_panel)
}

fn render_iam_sync_tab(
    admin: &AdminConsoleState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let iam = &admin.iam;
    let e_oidc = entity.clone();
    let e_saml = entity.clone();
    let e_scim_tog = entity.clone();
    let e_scim_rot = entity.clone();
    let e_auto = entity.clone();
    let e_sync = entity.clone();

    let mut prov_row = h_flex().w_full().gap(8.0).flex_wrap();
    for (pi, prov) in DirectorySyncProvider::ALL.iter().copied().enumerate() {
        let active = iam.sync_provider == prov;
        let e_prov = entity.clone();
        prov_row = prov_row.child(
            h_flex()
                .id(("iam-sync-prov", pi))
                .h(30.0)
                .px(12.0)
                .items_center()
                .rounded(6.0)
                .cursor_pointer()
                .bg(if active {
                    theme.active_bg
                } else {
                    theme.canvas_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .on_click(move |_, _, app| {
                    e_prov.update(app, |this, tcx| {
                        this.admin_extras.admin.iam.sync_provider = prov;
                        tcx.notify();
                    });
                })
                .child(
                    text(prov.label(locale))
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

    let mut logs_col = v_flex().w_full().gap(4.0);
    for (li, line) in iam.sync_log.iter().take(5).enumerate() {
        logs_col = logs_col.child(
            div()
                .id(("iam-sync-log", li))
                .w_full()
                .px(8.0)
                .py(5.0)
                .rounded(5.0)
                .bg(theme.canvas_bg)
                .child(text(line.clone()).size(11.5).color(theme.kit.text_secondary)),
        );
    }

    v_flex()
        .id("admin-panel-iam")
        .w_full()
        .gap(12.0)
        .child(
            text(t(locale, "iam.title"))
                .size(15.5)
                .weight(600)
                .color(theme.kit.text_primary),
        )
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
                    text(t(locale, "iam.sso_section"))
                        .size(13.0)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("OIDC Issuer: {}", iam.oidc_issuer))
                                .size(12.0)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            Button::new(
                                "iam-oidc-toggle",
                                if iam.oidc_enabled {
                                    t(locale, "common.enabled")
                                } else {
                                    t(locale, "common.disabled")
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_oidc.update(app, |this, tcx| {
                                    this.admin_extras.admin.iam.oidc_enabled =
                                        !this.admin_extras.admin.iam.oidc_enabled;
                                    tcx.notify();
                                });
                            }),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(format!("SAML 2.0 Entity ID: {}", iam.saml_entity_id))
                                .size(12.0)
                                .color(theme.kit.text_secondary),
                        )
                        .child(
                            Button::new(
                                "iam-saml-toggle",
                                if iam.saml_enabled {
                                    t(locale, "common.enabled")
                                } else {
                                    t(locale, "common.disabled")
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_saml.update(app, |this, tcx| {
                                    this.admin_extras.admin.iam.saml_enabled =
                                        !this.admin_extras.admin.iam.saml_enabled;
                                    tcx.notify();
                                });
                            }),
                        ),
                ),
        )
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
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            text(t(locale, "iam.scim_section"))
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .gap(6.0)
                                .child(
                                    Button::new(
                                        "iam-scim-toggle",
                                        if iam.scim_enabled {
                                            t(locale, "common.enabled")
                                        } else {
                                            t(locale, "common.disabled")
                                        },
                                    )
                                    .secondary()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_scim_tog.update(app, |this, tcx| {
                                            this.admin_extras.admin.iam.scim_enabled =
                                                !this.admin_extras.admin.iam.scim_enabled;
                                            tcx.notify();
                                        });
                                    }),
                                )
                                .child(
                                    Button::new("iam-scim-rotate", t(locale, "iam.rotate_token"))
                                        .primary()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_scim_rot.update(app, |this, tcx| {
                                                this.admin_extras.admin.rotate_scim_token();
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .p(8.0)
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .child(
                            text(format!("Bearer {} (v{})", iam.scim_token, iam.scim_token_version))
                                .size(12.0)
                                .color(theme.kit.accent),
                        ),
                ),
        )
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
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .flex_wrap()
                        .gap(6.0)
                        .child(
                            text(t(locale, "iam.dir_sync"))
                                .size(13.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .gap(6.0)
                                .child(
                                    Button::new(
                                        "iam-autosync-toggle",
                                        if iam.auto_sync_enabled {
                                            "Auto-Sync: ON"
                                        } else {
                                            "Auto-Sync: OFF"
                                        },
                                    )
                                    .outline()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_auto.update(app, |this, tcx| {
                                            this.admin_extras.admin.iam.auto_sync_enabled =
                                                !this.admin_extras.admin.iam.auto_sync_enabled;
                                            tcx.notify();
                                        });
                                    }),
                                )
                                .child(
                                    Button::new("iam-sync-now-btn", t(locale, "iam.sync_now"))
                                        .primary()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_sync.update(app, |this, tcx| {
                                                let cnt = this.snapshot.org_members.len();
                                                this.admin_extras.admin.trigger_directory_sync(cnt);
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(prov_row)
                .child(
                    text(format!(
                        "Last sync: {} · Synced users: {}",
                        iam.last_sync_at, iam.synced_user_count
                    ))
                    .size(12.0)
                    .color(theme.kit.text_muted),
                )
                .child(logs_col),
        )
}

fn render_invite_dialog(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Dialog {
    let (invite_open, invite_role_idx, invite_dept_idx) = ORG_UI.with(|st| {
        let s = st.borrow();
        (s.invite_open, s.invite_role_idx, s.invite_dept_idx)
    });

    let dialog_w = (profile.viewport_width - 32.0).clamp(280.0, 480.0);
    let inv_inp = view.invite_email_input.clone();
    let inv_inp_enter = view.invite_email_input.clone();
    let e_inv_dismiss = entity.clone();
    let e_inv_cancel = entity.clone();
    let e_inv_ok = entity.clone();
    let e_inv_enter = entity.clone();
    let e_inv_role = entity.clone();

    let mut dept_picker = h_flex().w_full().gap(6.0).flex_wrap();
    for (i, dname) in ORG_DEPARTMENTS.iter().enumerate() {
        let active = invite_dept_idx == i;
        let e_pick = entity.clone();
        dept_picker = dept_picker.child(
            h_flex()
                .id(("org-inv-dept", i))
                .h(28.0)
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
                .when(!active, |d| d.hover(|s| s.bg(theme.hover_bg)))
                .on_click(move |_, _, app| {
                    ORG_UI.with(|st| st.borrow_mut().invite_dept_idx = i);
                    e_pick.update(app, |_, tcx| tcx.notify());
                })
                .child(
                    text(*dname)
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

    Dialog::new(
        "org-invite-dialog",
        invite_open,
        match locale {
            Locale::ZhCn => "邀请成员加入组织",
            Locale::EnUs => "Invite Member to Organization",
            Locale::ViVn => "Mời thành viên vào tổ chức",
        },
    )
    .size(dialog_w, 320.0)
    .theme(theme.kit)
    .body(
        v_flex()
            .w_full()
            .gap(12.0)
            .child(
                v_flex()
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(t(locale, "auth.email"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.text_secondary),
                    )
                    .child(
                        div()
                            .w_full()
                            .on_key_down(move |ev, _, app| {
                                if ev.keystroke.key == "enter" {
                                    let email = inv_inp_enter.read(app).value().to_string();
                                    e_inv_enter.update(app, |this, tcx| {
                                        submit_org_invite(this, &email, tcx);
                                        tcx.notify();
                                    });
                                    true
                                } else if ev.keystroke.key == "escape" {
                                    ORG_UI.with(|st| st.borrow_mut().invite_open = false);
                                    e_inv_enter.update(app, |_, tcx| tcx.notify());
                                    true
                                } else {
                                    false
                                }
                            })
                            .child(
                                Input::new("org-invite-email-input", inv_inp.clone())
                                    .theme(theme.kit),
                            ),
                    ),
            )
            .child(
                SegmentedControl::new(
                    "org-invite-role-seg",
                    match locale {
                        Locale::ZhCn => "组织角色",
                        Locale::EnUs => "Org Role",
                        Locale::ViVn => "Vai trò trong tổ chức",
                    },
                    vec![
                        SegmentItem::new("member", t(locale, "org.role.member")),
                        SegmentItem::new("admin", t(locale, "org.role.admin")),
                    ],
                    invite_role_idx,
                )
                .theme(theme.kit)
                .on_change(move |idx, _, app| {
                    ORG_UI.with(|st| st.borrow_mut().invite_role_idx = idx);
                    e_inv_role.update(app, |_, tcx| tcx.notify());
                }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(6.0)
                    .child(
                        text(t(locale, "org.stat.depts"))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.text_secondary),
                    )
                    .child(dept_picker),
            ),
    )
    .footer(
        h_flex()
            .gap(8.0)
            .child(
                Button::new("org-invite-cancel", t(locale, "common.cancel"))
                    .secondary()
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        ORG_UI.with(|st| st.borrow_mut().invite_open = false);
                        e_inv_cancel.update(app, |_, tcx| tcx.notify());
                    }),
            )
            .child(
                Button::new(
                    "org-invite-submit",
                    match locale {
                        Locale::ZhCn => "发送邀请",
                        Locale::EnUs => "Send Invite",
                        Locale::ViVn => "Gửi lời mời",
                    },
                )
                .primary()
                .theme(theme.kit)
                .on_click(move |_, app| {
                    let email = inv_inp.read(app).value().to_string();
                    e_inv_ok.update(app, |this, tcx| {
                        submit_org_invite(this, &email, tcx);
                        tcx.notify();
                    });
                }),
            ),
    )
    .on_dismiss(move |_, app| {
        ORG_UI.with(|st| st.borrow_mut().invite_open = false);
        e_inv_dismiss.update(app, |_, tcx| tcx.notify());
    })
}

fn org_stat_card(
    id: &'static str,
    label: &'static str,
    value: String,
    theme: OpenLarkTheme,
    compact: bool,
) -> Div {
    v_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(160.0))
        .p(12.0)
        .gap(4.0)
        .rounded(8.0)
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(text(label).size(11.5).color(theme.kit.text_muted))
        .child(
            text(value)
                .size(16.0)
                .weight(700)
                .color(theme.kit.text_primary),
        )
}
