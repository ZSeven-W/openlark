use std::collections::{BTreeMap, HashMap};
use std::convert::Infallible;
use std::path::Path;
use std::time::{Duration, Instant};

use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket},
        DefaultBodyLimit, Path as AxumPath, Query, State, WebSocketUpgrade,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use openlark_core::formula::recalculate_worksheet;
use openlark_core::model::*;
use openlark_core::noema::{
    self, NoemaPageIndex, NoemaPolicyUpdateRequest, NoemaRecallRequest, NoemaRememberRequest,
    NoemaReviewAction,
};
use openlark_core::rag::ask_workspace_local;
use openlark_ooxml::{
    blocks_to_html, build_docx, export_mindmap_to_xmind, export_slides_to_pptx,
    extract_text_for_index, format_csv, from_mermaid, parse_csv, parse_docx, parse_html,
    parse_markdown, parse_xmind_to_mindmap, read_xlsx, render_board_svg, render_deck_svg,
    to_markdown, to_mermaid, write_xlsx, BoardSvgOptions, FlowEdge, FlowGraph, FlowNode,
    FlowShape, FromMermaidOptions, PptxSlide, SlideLayout, SlideSvgOptions, XlsxCell, XlsxScalar,
    XlsxSheet, XlsxWorkbook, XmindImportOptions,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

use crate::ai_stream;
use crate::collab_doc::EditError;
use crate::db::{BackupManifest, OrgDepartment, OrgGroup, OrgInvitation};
use crate::designs;
use crate::iam;
use crate::jobs;
use crate::mcp;
use crate::security::{
    check_dlp, generate_recovery_codes, generate_totp_secret, hash_password, hmac_sha256_hex,
    new_mfa_challenge_token, new_pat_token, new_session_token, now_unix_secs, seal_secret,
    security_headers_middleware, sha256_hex, unseal_secret, validate_dlp_rule, verify_password,
    verify_password_constant_time, verify_totp, DlpRule, DEFAULT_PBKDF2_ITERATIONS,
};
use crate::state::AppState;
use crate::storage;

const MAX_ATTACHMENT_BYTES: usize = 20 * 1024 * 1024; // 20 MiB
const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;

/// Export full SQLite database + attachment blobs into a SHA-256 verified `.tar.gz` archive.
pub fn export_backup(state: &AppState, out_path: &Path) -> Result<BackupManifest, String> {
    state.db.export_backup_to_path(out_path)
}

/// Restore full SQLite database + attachment blobs from a SHA-256 verified `.tar.gz` archive,
/// and refresh in-memory `AppState`.
pub fn restore_backup(state: &AppState, archive_path: &Path) -> Result<BackupManifest, String> {
    let manifest = state.db.restore_backup_from_path(archive_path)?;
    state.reload_from_db_blocking()?;
    Ok(manifest)
}

pub fn build_router(state: AppState) -> Router {
    let metrics = state.metrics.clone();
    Router::new()
        // System & Observability
        .merge(crate::teams::router())
        .route("/healthz", get(healthz))
        .route("/health", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_prometheus))
        .route("/api/openapi.json", get(openapi_spec))
        .route("/api/snapshot", get(get_snapshot))
        // Auth & Account Security
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/mfa/verify", post(verify_mfa_login))
        .route("/api/auth/tokens", get(list_pats).post(create_pat))
        .route("/api/auth/tokens/{tid}", delete(revoke_pat))
        .route("/api/me", get(get_me))
        .route("/api/me/password", post(change_password))
        .route("/api/me/sessions", get(list_sessions))
        .route("/api/me/sessions/{sid}", delete(revoke_session))
        .route("/api/me/sessions/revoke-others", post(revoke_other_sessions))
        .route("/api/me/tokens", get(list_pats).post(create_pat))
        .route("/api/me/tokens/{tid}", delete(revoke_pat))
        .route("/api/me/mfa", get(get_mfa))
        .route("/api/me/mfa/setup", post(setup_mfa))
        .route("/api/me/mfa/enable", post(enable_mfa))
        .route("/api/me/mfa/disable", post(disable_mfa))
        .route("/api/me/templates", get(list_templates).post(add_template))
        .route("/api/me/templates/{tid}", delete(delete_template))
        .route("/api/me/ai", get(get_ai_settings).put(put_ai_settings).delete(delete_ai_settings))
        .route("/api/me/ai/test", post(test_ai_settings))
        // Workspaces & Org
        .route("/api/workspaces", get(list_workspaces).post(create_workspace))
        .route("/api/workspaces/{wsId}", patch(rename_workspace).delete(delete_workspace))
        .route("/api/workspaces/{wsId}/transfer-owner", post(transfer_workspace_owner))
        .route("/api/workspaces/{wsId}/leave", post(leave_workspace))
        .route("/api/workspaces/{wsId}/org", get(get_workspace_org))
        .route("/api/workspaces/{wsId}/members", post(upsert_workspace_member))
        .route("/api/workspaces/{wsId}/invitations/{inviteId}", delete(revoke_invitation))
        .route("/api/invitations", get(list_my_invitations))
        .route("/api/invitations/{inviteId}/accept", post(accept_invitation))
        .route("/api/invitations/{inviteId}/decline", post(decline_invitation))
        .route("/api/workspaces/{wsId}/departments", get(list_departments).post(create_department))
        .route("/api/workspaces/{wsId}/departments/{deptId}", patch(update_department).delete(delete_department))
        .route("/api/workspaces/{wsId}/departments/{deptId}/members", put(set_department_member))
        .route("/api/workspaces/{wsId}/groups", get(list_groups).post(create_group))
        .route("/api/workspaces/{wsId}/groups/{groupId}", patch(update_group).delete(delete_group))
        .route("/api/workspaces/{wsId}/groups/{groupId}/members", put(set_group_member))
        .route("/api/org", get(list_org))
        .route("/api/org/members", post(invite_org_member))
        .route("/api/org/members/{mid}", patch(update_org_member))
        // Governance, Security Policy, DLP, Audit, Webhooks, Notification Channels, Storage
        .route("/api/workspaces/{wsId}/security-policy", get(get_ws_security_policy).put(put_ws_security_policy))
        .route("/api/security-policy", get(get_default_security_policy).put(put_default_security_policy))
        .route("/api/workspaces/{wsId}/dlp/check", post(ws_dlp_check))
        .route("/api/dlp/check", post(default_dlp_check))
        .route("/api/workspaces/{wsId}/audit-logs", get(list_ws_audit_logs))
        .route("/api/workspaces/{wsId}/audit-logs/export", get(export_ws_audit_logs))
        .route("/api/audit-logs", get(list_all_audit_logs))
        .route("/api/audit-logs/export", get(export_all_audit_logs))
        .route("/api/workspaces/{wsId}/webhooks", get(list_webhooks).post(create_webhook))
        .route("/api/workspaces/{wsId}/webhooks/{wid}", patch(update_webhook).delete(delete_webhook))
        .route("/api/workspaces/{wsId}/webhooks/{wid}/test", post(test_webhook))
        .route("/api/workspaces/{wsId}/webhooks/{wid}/deliveries", get(list_webhook_deliveries))
        .route("/api/workspaces/{wsId}/notification-channels", get(list_notif_channels).post(create_notif_channel))
        .route("/api/workspaces/{wsId}/notification-channels/{cid}", patch(update_notif_channel).delete(delete_notif_channel))
        .route("/api/workspaces/{wsId}/notification-channels/{cid}/test", post(test_notif_channel))
        .route("/api/workspaces/{wsId}/storage", get(get_ws_storage))
        .route("/api/workspaces/{wsId}/storage/quota", put(put_ws_storage_quota))
        .route("/api/workspaces/{wsId}/attachments/reindex", post(reindex_ws_attachments))
        // Docs, Content, Export/Import, Conditional Ops
        .route("/api/docs", get(list_docs).post(create_doc))
        .route("/api/docs/{id}", get(get_doc).patch(patch_doc).delete(delete_doc))
        .route("/api/docs/{id}/duplicate", post(duplicate_doc))
        .route("/api/docs/{id}/star", put(star_doc).delete(unstar_doc))
        .route("/api/docs/{id}/pin", put(pin_doc).delete(unpin_doc))
        .route("/api/docs/{id}/trash", post(trash_doc))
        .route("/api/docs/{id}/restore", post(restore_doc))
        .route("/api/trash/{id}/restore", post(restore_doc))
        .route("/api/docs/{id}/visit", post(visit_doc))
        .route("/api/docs/{id}/ancestors", get(doc_ancestors))
        .route("/api/docs/{id}/subpages", get(doc_subpages))
        .route("/api/docs/{id}/reactions", get(get_doc_reactions).post(toggle_doc_reaction))
        .route("/api/docs/{id}/references", get(doc_references))
        .route("/api/docs/{id}/content", get(get_doc_content).put(put_doc_content))
        .route("/api/docs/{id}/export", get(export_doc))
        .route("/api/docs/{id}/import", post(import_doc))
        .route("/api/docs/{id}/conditional-ops", post(commit_conditional_ops))
        .route("/api/docs/{id}/conditional-ops/{requestId}", get(get_conditional_ops))
        .route("/api/docs/{id}/conditional-ops/{requestId}/cancel", post(cancel_conditional_ops))
        // Shares & Public Links
        .route("/api/docs/{id}/shares", get(get_doc_shares).put(put_doc_shares))
        .route("/api/docs/{id}/link", put(put_doc_link))
        .route("/api/docs/{id}/link-password", put(put_doc_link_password))
        .route("/api/share/{token}", post(join_share_link))
        .route("/api/shared", get(list_shared_with_me))
        .route("/api/public/{token}", get(get_public_doc))
        .route("/api/public/{token}/verify-password", post(verify_public_password))
        .route("/api/public/{token}/files/{id}", get(get_public_file))
        // Versions
        .route("/api/docs/{id}/versions", get(list_versions).post(create_version))
        .route("/api/docs/{id}/versions/{seq}", get(get_version))
        .route("/api/docs/{id}/versions/{seq}/restore", post(restore_version))
        .route("/api/docs/{id}/named-version", post(create_named_version))
        .route("/api/docs/{id}/version-entries", get(list_versions).post(create_version))
        .route("/api/docs/{id}/version-entries/trash", get(list_deleted_versions))
        .route("/api/docs/{id}/version-entries/{entry}/preview", get(get_version))
        .route("/api/docs/{id}/version-entries/{entry}", patch(manage_version_entry))
        // Comments, Suggestions, Synced Blocks
        .route("/api/docs/{id}/comments", get(list_doc_comments).post(add_doc_comment))
        .route("/api/docs/{id}/comments/{cid}", patch(patch_doc_comment).delete(delete_doc_comment))
        .route("/api/docs/{id}/suggestions", get(list_suggestions).post(create_suggestion))
        .route("/api/docs/{id}/suggestions/{sid}", patch(patch_suggestion))
        .route("/api/docs/{id}/suggestions/{sid}/accept", post(accept_suggestion))
        .route("/api/docs/{id}/suggestions/{sid}/reject", post(reject_suggestion))
        .route("/api/docs/{id}/suggestions/{sid}/withdraw", post(withdraw_suggestion))
        .route("/api/docs/{id}/synced-blocks", post(create_synced_block))
        .route("/api/synced-blocks/{sid}", get(get_synced_block).put(update_synced_block))
        // Attachments
        .route("/api/docs/{id}/files", post(upload_file))
        .route("/api/files/{id}", get(get_file).delete(delete_file))
        // Lists & Search
        .route("/api/recent", get(list_docs))
        .route("/api/favorites", get(list_favorites))
        .route("/api/pins", get(list_pins))
        .route("/api/trash", get(list_trash))
        .route("/api/search", get(search_workspace))
        // Sheets
        .route("/api/sheets/{id}", get(get_sheet))
        .route("/api/sheets/{id}/cells", post(patch_sheet_cells))
        .route("/api/sheets/{id}/worksheets", post(create_worksheet))
        .route("/api/sheets/{id}/worksheets/{wid}", patch(patch_worksheet).delete(delete_worksheet))
        .route("/api/sheets/{id}/import-xlsx", post(import_sheet))
        .route("/api/sheets/{id}/import", post(import_sheet))
        .route("/api/sheets/{id}/export", get(export_sheet))
        .route("/api/sheets/{id}/comments", get(list_sheet_comments).post(add_sheet_comment))
        .route("/api/sheets/{id}/comments/{cid}", patch(patch_sheet_comment).delete(delete_sheet_comment))
        .route("/api/sheets/{id}/versions", get(list_sheet_versions).post(create_sheet_version))
        .route("/api/sheets/{id}/versions/{vid}/restore", post(restore_sheet_version))
        .route("/api/sheets/{id}/defined-names", get(get_sheet_defined_names).put(put_sheet_defined_names))
        // Bases
        .route("/api/bases", post(create_base))
        .route("/api/bases/{id}", get(get_base))
        .route("/api/bases/{id}/records", post(create_base_record))
        .route("/api/bases/{id}/records/{rid}", patch(patch_base_record).delete(delete_base_record))
        .route("/api/bases/{id}/records/{rid}/kanban-move", patch(move_kanban_card))
        .route("/api/bases/{id}/fields", get(list_base_fields).post(add_base_field))
        .route("/api/bases/{id}/fields/{fid}", patch(patch_base_field).delete(delete_base_field))
        .route("/api/bases/{id}/views", get(list_base_views).post(add_base_view))
        .route("/api/bases/{id}/views/{vid}", patch(patch_base_view).delete(delete_base_view))
        .route("/api/bases/{id}/views/{vid}/public-form", get(get_public_form_status).post(publish_public_form).delete(close_public_form))
        .route("/api/bases/{id}/dashboards", get(list_base_dashboards).post(create_base_dashboard))
        .route("/api/bases/{id}/dashboards/{did}", patch(patch_base_dashboard).delete(delete_base_dashboard))
        .route("/api/bases/{id}/query", post(query_base))
        .route("/api/bases/{id}/import", post(import_base_csv))
        .route("/api/bases/{id}/export", get(export_base_csv))
        .route("/api/forms/{token}", get(get_public_form).post(submit_public_form))
        // Slides
        .route("/api/slides/{id}", get(get_slides))
        .route("/api/slides/{id}/pages", get(list_slide_pages).post(add_slide_page))
        .route("/api/slides/{id}/pages/reorder", post(reorder_slide_pages))
        .route("/api/slides/{id}/pages/{pid}", patch(patch_slide_page).delete(delete_slide_page))
        .route("/api/slides/pages/{pid}", patch(patch_slide_page_flat).delete(delete_slide_page_flat))
        .route("/api/slides/{id}/export", get(export_slides))
        .route("/api/slides/{id}/comments", get(list_slides_comments).post(add_slides_comment))
        .route("/api/slides/{id}/comments/{cid}", patch(patch_slides_comment).delete(delete_slides_comment))
        .route("/api/slides/{id}/versions", get(list_slides_versions).post(create_slides_version))
        .route("/api/slides/{id}/versions/{vid}/restore", post(restore_slides_version))
        // Boards
        .route("/api/boards/{id}", get(get_board).patch(patch_board).put(put_board))
        .route("/api/boards/{id}/nodes", post(add_board_node))
        .route("/api/boards/{id}/export", get(export_board))
        .route("/api/boards/{id}/import", post(import_board))
        // OpenPencil Designs & Built-in AI Harness
        .route("/api/designs", get(designs::list_designs).post(designs::create_design))
        .route("/api/designs/templates", get(designs::list_design_templates))
        .route("/api/designs/from-template", post(designs::create_design_from_template))
        .route("/api/designs/import", post(designs::import_design))
        .route(
            "/api/designs/{id}",
            get(designs::get_design)
                .put(designs::update_design)
                .delete(designs::delete_design),
        )
        .route("/api/designs/{id}/svg", get(designs::get_design_svg))
        .route("/api/designs/{id}/code", get(designs::get_design_code))
        .route("/api/designs/{id}/lint", get(designs::get_design_lint))
        .route("/api/designs/{id}/versions", get(designs::list_design_versions))
        .route(
            "/api/designs/{id}/restore/{version}",
            post(designs::restore_design_version),
        )
        .route("/api/designs/{id}/export", get(designs::export_design))
        .route("/api/designs/{id}/backlinks", get(designs::get_design_backlinks))
        .route("/api/designs/{id}/ai-generate", post(designs::ai_generate_design))
        .route("/api/designs/{id}/ws", get(designs::ws_design_sync))
        .route(
            "/api/docs/{id}/embed/openpencil",
            post(designs::embed_openpencil_in_doc),
        )
        .route(
            "/api/ai/harness/config",
            get(designs::get_harness_config).put(designs::put_harness_config),
        )
        // Surveys
        .route("/api/surveys/{id}", get(get_survey).put(save_survey))
        .route("/api/surveys/{id}/status", post(set_survey_status))
        .route("/api/surveys/{id}/stats", get(get_survey_stats))
        .route("/api/public/surveys/{token}", get(get_public_survey))
        .route("/api/public/surveys/{token}/submit", post(submit_public_survey))
        // Drive & Wiki
        .route("/api/drive/children", get(list_drive_children))
        .route("/api/drive/folders", post(create_drive_folder))
        .route("/api/drive/nodes", post(create_drive_node))
        .route("/api/drive/files", post(upload_drive_file))
        .route("/api/drive/files/{id}", get(get_file))
        .route("/api/drive/move/{id}", post(move_drive_node))
        .route("/api/drive/rename/{id}", post(rename_drive_node))
        .route("/api/drive/trash/{id}", post(trash_doc))
        .route("/api/drive/restore/{id}", post(restore_doc))
        .route("/api/drive/purge/{id}", post(purge_drive_node))
        .route("/api/workspaces/{wsId}/wiki-spaces", get(list_wiki_spaces).post(create_wiki_space))
        .route("/api/wiki/spaces", get(list_wiki_spaces_default).post(create_wiki_space_default))
        .route("/api/wiki/spaces/{spaceId}", get(get_wiki_space).patch(patch_wiki_space).delete(delete_wiki_space))
        .route("/api/wiki/spaces/{spaceId}/grants", put(put_wiki_grant))
        .route("/api/wiki/spaces/{spaceId}/nodes", post(add_wiki_node))
        .route("/api/wiki/nodes/{id}/move", post(move_wiki_node))
        // Channels, Messages, Notifications
        .route("/api/channels", get(list_channels).post(create_channel))
        .route("/api/channels/{id}/messages", get(list_messages).post(send_message))
        .route("/api/notifications", get(list_notifications))
        .route("/api/notifications/read", post(mark_notifications_read))
        // AI, SSE Streaming, OCR, MCP & Backup
        .route("/api/ai/ask-workspace", post(ask_workspace))
        .route("/api/ai/workspace-ask/stream", post(ai_stream::workspace_ask_stream))
        .route("/api/ai/doc/stream", post(ai_stream::doc_ask_stream_body))
        .route("/api/docs/{id}/ai", post(doc_ai_ask))
        .route("/api/docs/{id}/ai/stream", post(ai_stream::doc_ask_stream_path))
        .route("/api/ocr", post(ai_stream::ocr_extract))
        .route("/api/ai/tools", get(list_ai_tools))
        .route("/api/ai/tools/{name}", post(call_ai_tool))
        .route("/api/mcp", post(mcp_endpoint))
        .merge(crate::agent_hub::router())
        // Noema Memory & Knowledge Base
        .route("/api/noema/state", get(noema_get_state))
        .route("/api/noema/remember", post(noema_remember))
        .route("/api/noema/review/{candidateId}", post(noema_review_decide))
        .route("/api/noema/recall", post(noema_recall))
        .route("/api/noema/catalog", get(noema_catalog))
        .route("/api/noema/distill/{docId}", post(noema_distill_doc))
        .route("/api/noema/forget/{memoryId}", post(noema_forget_memory))
        .route("/api/noema/policy", put(noema_set_policy))
        .route("/api/backup/export", post(http_export_backup))
        .route("/api/backup/restore", post(http_restore_backup))
        // Enterprise IAM: OIDC, SAML 2.0, SCIM 2.0, WebAuthn, Directory Sync, SMTP Password Reset
        .route("/api/admin/iam/oidc", get(iam::get_oidc_config).put(iam::put_oidc_config))
        .route("/api/admin/iam/saml", get(iam::get_saml_config).put(iam::put_saml_config))
        .route("/api/admin/iam/scim", get(iam::get_scim_config).put(iam::put_scim_config))
        .route("/api/auth/oidc/authorize", get(iam::oidc_authorize))
        .route("/api/auth/oidc/callback", get(iam::oidc_callback_get).post(iam::oidc_callback_post))
        .route("/api/auth/saml/metadata", get(iam::saml_metadata))
        .route("/api/auth/saml/login", get(iam::saml_login))
        .route("/api/auth/saml/acs", post(iam::saml_acs))
        .route("/scim/v2/ServiceProviderConfig", get(iam::scim_service_provider_config))
        .route("/scim/v2/Schemas", get(iam::scim_schemas))
        .route("/scim/v2/Users", get(iam::scim_list_users).post(iam::scim_create_user))
        .route(
            "/scim/v2/Users/{id}",
            get(iam::scim_get_user)
                .put(iam::scim_put_user)
                .patch(iam::scim_patch_user)
                .delete(iam::scim_delete_user),
        )
        .route("/scim/v2/Groups", get(iam::scim_list_groups).post(iam::scim_create_group))
        .route(
            "/scim/v2/Groups/{id}",
            get(iam::scim_get_group)
                .put(iam::scim_put_group)
                .patch(iam::scim_patch_group)
                .delete(iam::scim_delete_group),
        )
        .route("/api/auth/webauthn/register/begin", post(iam::webauthn_register_begin))
        .route("/api/auth/webauthn/register/finish", post(iam::webauthn_register_finish))
        .route(
            "/api/auth/webauthn/credentials",
            get(iam::webauthn_list_credentials).delete(iam::webauthn_delete_credential_query),
        )
        .route(
            "/api/auth/webauthn/credentials/{id}",
            delete(iam::webauthn_delete_credential_path),
        )
        .route("/api/auth/webauthn/login/begin", post(iam::webauthn_login_begin))
        .route("/api/auth/webauthn/login/finish", post(iam::webauthn_login_finish))
        .route(
            "/api/admin/directory/config",
            get(iam::get_directory_config).put(iam::put_directory_config),
        )
        .route("/api/admin/directory/sync", post(iam::trigger_directory_sync))
        .route("/api/admin/directory/runs", get(iam::list_directory_runs))
        .route("/api/admin/smtp/config", get(iam::get_smtp_config).put(iam::put_smtp_config))
        .route("/api/admin/smtp/outbox", get(iam::list_smtp_outbox))
        .route("/api/auth/password/forgot", post(iam::password_forgot))
        .route("/api/auth/password/reset", post(iam::password_reset))
        // Cluster Status, Background Jobs, Retention & Collab GC Admin
        .route("/api/admin/cluster/status", get(storage::get_cluster_status))
        .route("/api/admin/jobs/status", get(jobs::get_jobs_status))
        .route("/api/admin/jobs/run/{job}", post(jobs::trigger_job))
        .route(
            "/api/admin/retention/config",
            get(jobs::get_retention_config).put(jobs::put_retention_config),
        )
        .route("/api/admin/automations/logs", get(jobs::list_automation_logs))
        .route("/api/admin/collab/gc-stats", get(jobs::get_collab_gc_stats))
        // 4 Live WebSocket Hubs + legacy room
        .route("/api/sync", get(ws_doc_sync))
        .route("/api/sheets/{id}/ws", get(ws_sheet_sync))
        .route("/api/slides/{id}/ws", get(ws_slides_sync))
        .route("/api/bases/{id}/sync", get(ws_base_sync))
        .route("/api/sync/{room}", get(ws_room_sync))
        .route_layer(middleware::from_fn_with_state(state.clone(), crate::teams::legacy::guard))
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(metrics, security_headers_middleware))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Auth & Request Helpers
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(crate) struct AuthContext {
    pub(crate) user: User,
    pub(crate) session_hash: Option<String>,
    can_admin: bool,
}

/// Extract before JSON, query or body parameters on instance-wide operations.
/// Workspace ownership, legacy sessions and anonymous demo users are not authority
/// to administer the server. Check the live user record on every request.
pub struct InstanceAdmin {
    pub(crate) user: User,
}

impl axum::extract::FromRequestParts<AppState> for InstanceAdmin {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Response> {
        let Some(ctx) = verified_credential(state, &parts.headers, parts.method.as_str())? else {
            return Err(err_resp(StatusCode::UNAUTHORIZED, "unauthorized"));
        };
        if !ctx.can_admin {
            return Err(err_resp(StatusCode::FORBIDDEN, "admin role required"));
        }
        Ok(Self { user: ctx.user })
    }
}

#[allow(clippy::result_large_err)]
pub(crate) async fn require_auth_public(
    state: &AppState,
    headers: &HeaderMap,
    method: &str,
) -> Result<AuthContext, Response> {
    require_auth(state, headers, method).await
}

pub(crate) fn client_ip_public(headers: &HeaderMap) -> String {
    client_ip(headers)
}

pub(crate) fn user_agent_public(headers: &HeaderMap) -> String {
    user_agent(headers)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_audit_public(
    state: &AppState,
    ws_id: u64,
    actor: &User,
    action: &str,
    resource_type: &str,
    resource_id: &str,
    detail: &str,
    ip: &str,
) {
    record_audit(state, ws_id, actor, action, resource_type, resource_id, detail, ip).await;
}

fn extract_token(headers: &HeaderMap) -> Option<(String, bool)> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(tok) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            return Some((tok.trim().to_string(), true));
        }
    }
    if let Some(cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie.split(';') {
            if let Some(val) = part.trim().strip_prefix("openlark_session=") {
                if !val.is_empty() {
                    return Some((val.to_string(), false));
                }
            }
        }
    }
    None
}

fn extract_share_cookie(headers: &HeaderMap, token: &str) -> bool {
    let key = format!("openlark_share_{token}=");
    if let Some(cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie.split(';') {
            if let Some(val) = part.trim().strip_prefix(&key) {
                return val == "1" || val == "true";
            }
        }
    }
    false
}

fn client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn user_agent(headers: &HeaderMap) -> String {
    headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown")
        .chars()
        .take(128)
        .collect()
}

fn pat_allows_method(scopes: &[String], method: &str) -> bool {
    if scopes.iter().any(|s| s == "admin") {
        return true;
    }
    if method == "GET" || method == "HEAD" {
        return scopes.iter().any(|s| s == "read" || s == "write");
    }
    scopes.iter().any(|s| s == "write")
}

#[allow(clippy::result_large_err)]
pub(crate) fn verified_credential(
    state: &AppState,
    headers: &HeaderMap,
    method: &str,
) -> Result<Option<AuthContext>, Response> {
    if mcp::agent_bearer(headers).is_some() {
        return Err(err_resp(StatusCode::FORBIDDEN, "knowledge endpoint required"));
    }
    let Some((token, bearer)) = extract_token(headers) else {
        return Ok(None);
    };
    let hash = sha256_hex(token.as_bytes());
    let (uid, session_hash, admin_scope) = if bearer && token.starts_with("ol_pat_") {
        let Some((uid, scopes)) = state.db.verify_pat(&hash).ok().flatten() else {
            return Err(err_resp(StatusCode::UNAUTHORIZED, "invalid_pat"));
        };
        if !pat_allows_method(&scopes, method) {
            return Err(err_resp(StatusCode::FORBIDDEN, "insufficient_scope"));
        }
        (uid, None, scopes.iter().any(|scope| scope == "admin"))
    } else {
        let Some(uid) = state.db.session_user_id(&hash).ok().flatten() else {
            return Ok(None);
        };
        (uid, Some(hash), true)
    };

    let Some(rec) = state.db.user_by_id(uid).ok().flatten() else {
        return Err(err_resp(StatusCode::UNAUTHORIZED, "unauthorized"));
    };
    Ok(Some(AuthContext {
        can_admin: admin_scope && matches!(rec.role.as_str(), "owner" | "admin"),
        user: rec.user,
        session_hash,
    }))
}

#[allow(clippy::result_large_err)]
async fn require_auth(
    state: &AppState,
    headers: &HeaderMap,
    method: &str,
) -> Result<AuthContext, Response> {
    if let Some(ctx) = verified_credential(state, headers, method)? {
        return Ok(ctx);
    }
    if let Some((tok, _)) = extract_token(headers) {
        // Legacy in-memory session map fallback
        let legacy_uid = {
            let g = state.inner.read().await;
            g.sessions.get(&tok).copied()
        };
        if let Some(uid) = legacy_uid {
            if let Ok(Some(rec)) = state.db.user_by_id(uid) {
                return Ok(AuthContext {
                    user: rec.user,
                    session_hash: Some(sha256_hex(tok.as_bytes())),
                    can_admin: false,
                });
            }
        }
    }

    let g = state.inner.read().await;
    if g.allow_anonymous_demo {
        return Ok(AuthContext {
            user: g.snapshot.user.clone(),
            session_hash: None,
            can_admin: false,
        });
    }
    Err((
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "unauthorized" })),
    )
        .into_response())
}

fn rate_limit_response(retry_after: u64) -> Response {
    let mut headers = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(&retry_after.to_string()) {
        headers.insert(header::RETRY_AFTER, v);
    }
    (
        StatusCode::TOO_MANY_REQUESTS,
        headers,
        Json(json!({ "error": "rate_limited", "retryAfter": retry_after })),
    )
        .into_response()
}

fn err_resp(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

#[allow(clippy::too_many_arguments)]
async fn record_audit(
    state: &AppState,
    ws_id: u64,
    actor: &User,
    action: &str,
    resource_type: &str,
    resource_id: &str,
    detail: &str,
    ip: &str,
) {
    let _ = state.db.insert_audit_log(
        ws_id,
        &AuditLogEntry {
            id: 0,
            actor_id: actor.id,
            actor_name: actor.name.clone(),
            action: action.to_string(),
            resource_type: resource_type.to_string(),
            resource_id: resource_id.to_string(),
            detail: detail.to_string(),
            ip: ip.to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
        },
    );
}

// ---------------------------------------------------------------------------
// System & Observability
// ---------------------------------------------------------------------------

async fn healthz() -> Json<Value> {
    Json(json!({
        "ok": true,
        "status": "ok",
        "service": "openlark-rust-server",
        "runtime": "axum-0.8",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn readyz(State(state): State<AppState>) -> Response {
    match state.db.ping() {
        Ok(()) => Json(json!({ "ok": true, "status": "ready" })).into_response(),
        Err(e) => err_resp(StatusCode::SERVICE_UNAVAILABLE, e),
    }
}

async fn metrics_prometheus(State(state): State<AppState>) -> Response {
    let rooms = state.collab_hub.active_doc_room_count().await;
    let body = state.metrics.render_prometheus(rooms);
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

async fn openapi_spec() -> Json<Value> {
    Json(json!({
        "openapi": "3.1.0",
        "info": { "title": "OpenLark Workspace API", "version": env!("CARGO_PKG_VERSION") },
        "paths": {
            "/healthz": { "get": { "summary": "Liveness check" } },
            "/readyz": { "get": { "summary": "Readiness check" } },
            "/metrics": { "get": { "summary": "Prometheus metrics" } },
            "/api/auth/register": { "post": { "summary": "Register account" } },
            "/api/auth/login": { "post": { "summary": "Login" } },
            "/api/docs": { "get": { "summary": "List docs" }, "post": { "summary": "Create doc" } },
            "/api/docs/{id}/export": { "get": { "summary": "Export doc (md|html|docx)" } },
            "/api/sheets/{id}/cells": { "post": { "summary": "Patch sheet cells" } },
            "/api/bases/{id}/records": { "post": { "summary": "Add base record" } },
            "/api/designs": { "get": { "summary": "List OpenPencil designs" }, "post": { "summary": "Create OpenPencil design" } },
            "/api/designs/{id}/svg": { "get": { "summary": "Render OpenPencil design page to SVG" } },
            "/api/designs/{id}/code": { "get": { "summary": "Export OpenPencil design to HTML/React/CSS/ArkTS" } },
            "/api/designs/{id}/lint": { "get": { "summary": "Run OpenPencil design lint checks" } },
            "/api/designs/{id}/ai-generate": { "post": { "summary": "Generate/refine design nodes via Built-in AI Harness" } },
            "/api/ai/harness/config": { "get": { "summary": "Get Built-in AI Harness config (redacted)" }, "put": { "summary": "Update Built-in AI Harness config" } },
            "/api/mcp": { "post": { "summary": "MCP JSON-RPC 2.0" } }
        }
    }))
}

async fn get_snapshot(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(guard.snapshot.clone()).into_response()
}

// ---------------------------------------------------------------------------
// Auth, Sessions, PATs, MFA, Password, Templates, AI Settings
// ---------------------------------------------------------------------------

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AuthCredentials>,
) -> Response {
    let ip = client_ip(&headers);
    if let Err(wait) =
        state
            .rate_limiter
            .check_and_record(&format!("reg:{ip}"), 30, Duration::from_secs(60))
    {
        return rate_limit_response(wait);
    }

    let email = req.email.trim().to_ascii_lowercase();
    if !email.contains('@') || !email.contains('.') || email.len() > 254 {
        return err_resp(StatusCode::BAD_REQUEST, "invalid email");
    }
    if req.password.len() < 8 || req.password.len() > 256 {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "password must be 8-256 characters",
        );
    }
    let name = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| email.split('@').next().unwrap_or("成员").to_string());

    let pw_hash = match hash_password(&req.password, DEFAULT_PBKDF2_ITERATIONS) {
        Ok(h) => h,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let (user, ws) = match state.db.create_user(&email, &name, &pw_hash) {
        Ok(pair) => pair,
        Err(e) if e.starts_with("conflict:") => {
            return err_resp(StatusCode::CONFLICT, "email already registered")
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let (token, tok_hash) = new_session_token();
    let _ = state.db.create_session(
        &tok_hash,
        user.id,
        "web",
        &ip,
        &user_agent(&headers),
        SESSION_TTL_SECS,
    );
    record_audit(
        &state,
        ws.id,
        &user,
        "auth.register",
        "user",
        &user.id.to_string(),
        &user.email,
        &ip,
    )
    .await;

    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = format!("openlark_session={token}; Path=/; HttpOnly; SameSite=Lax").parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    let resp = MeResponse {
        user,
        workspaces: vec![ws],
        token: Some(token),
    };
    (StatusCode::CREATED, resp_headers, Json(resp)).into_response()
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<AuthCredentials>,
) -> Response {
    let ip = client_ip(&headers);
    let email = req.email.trim().to_ascii_lowercase();
    if let Err(wait) =
        state
            .rate_limiter
            .check_and_record(&format!("login_ip:{ip}"), 40, Duration::from_secs(60))
    {
        return rate_limit_response(wait);
    }
    if let Err(wait) =
        state
            .rate_limiter
            .check_and_record(&format!("login_acct:{email}"), 15, Duration::from_secs(60))
    {
        return rate_limit_response(wait);
    }

    let user_rec = match state.db.user_by_email(&email) {
        Ok(r) => r,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut valid = verify_password_constant_time(
        &req.password,
        user_rec.as_ref().map(|r| r.password_hash.as_str()),
    );

    let allow_demo = state.inner.read().await.allow_anonymous_demo;
    if !valid && allow_demo && email == "kay@openlark.dev" && req.password == "demo" {
        valid = user_rec.is_some();
    }

    if !valid {
        return err_resp(StatusCode::UNAUTHORIZED, "invalid credentials");
    }

    let rec = user_rec.expect("verified user record");
    // Enforce SCIM/Directory deactivation flag
    let is_active = state
        .db
        .with_conn(|conn| {
            use rusqlite::OptionalExtension;
            conn.query_row(
                "SELECT active FROM scim_users_meta WHERE user_id = ?1",
                rusqlite::params![rec.user.id as i64],
                |r| Ok(r.get::<_, i64>(0)? != 0),
            )
            .optional()
            .map(|o| o.unwrap_or(true))
            .map_err(|e| e.to_string())
        })
        .unwrap_or(true);
    if !is_active {
        return err_resp(StatusCode::FORBIDDEN, "account is deactivated");
    }
    let workspaces = state.db.user_workspaces(rec.user.id).unwrap_or_default();
    let ws_id = workspaces.first().map(|w| w.id).unwrap_or(1);

    // Check MFA requirement
    if let Ok(Some((true, _, _))) = state.db.get_mfa(rec.user.id) {
        let (chal_tok, chal_hash) = new_mfa_challenge_token();
        let _ = state.db.create_mfa_challenge(&chal_hash, rec.user.id, 300);
        return Json(LoginResponse {
            user: rec.user,
            workspaces,
            token: None,
            mfa_required: true,
            mfa_challenge_token: Some(chal_tok),
            session_id: None,
        })
        .into_response();
    }

    let (token, tok_hash) = new_session_token();
    let _ = state.db.create_session(
        &tok_hash,
        rec.user.id,
        "web",
        &ip,
        &user_agent(&headers),
        SESSION_TTL_SECS,
    );
    record_audit(
        &state,
        ws_id,
        &rec.user,
        "auth.login",
        "session",
        &tok_hash[..12],
        "password",
        &ip,
    )
    .await;

    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = format!("openlark_session={token}; Path=/; HttpOnly; SameSite=Lax").parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    let resp = LoginResponse {
        user: rec.user,
        workspaces,
        token: Some(token),
        mfa_required: false,
        mfa_challenge_token: None,
        session_id: Some(tok_hash[..16].to_string()),
    };
    (StatusCode::OK, resp_headers, Json(resp)).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MfaVerifyBody {
    #[serde(alias = "challengeToken")]
    mfa_challenge_token: String,
    code: String,
}

async fn verify_mfa_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MfaVerifyBody>,
) -> Response {
    let ip = client_ip(&headers);
    let chal_hash = sha256_hex(req.mfa_challenge_token.as_bytes());
    let Some(uid) = state.db.consume_mfa_challenge(&chal_hash).ok().flatten() else {
        return err_resp(StatusCode::UNAUTHORIZED, "invalid or expired MFA challenge");
    };
    let Some((true, secret_enc, mut rec_hashes)) = state.db.get_mfa(uid).ok().flatten() else {
        return err_resp(StatusCode::UNAUTHORIZED, "MFA not enabled");
    };
    let Ok(secret_bytes) = unseal_secret(&state.db.server_key, &secret_enc) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "MFA unseal failed");
    };
    let secret_b32 = String::from_utf8_lossy(&secret_bytes);

    let mut verified = verify_totp(&secret_b32, &req.code, now_unix_secs());
    if !verified {
        let code_hash = sha256_hex(req.code.trim().as_bytes());
        if let Some(pos) = rec_hashes.iter().position(|h| h == &code_hash) {
            rec_hashes.remove(pos);
            let _ = state.db.save_mfa(uid, true, &secret_enc, &rec_hashes);
            verified = true;
        }
    }
    if !verified {
        return err_resp(StatusCode::UNAUTHORIZED, "invalid MFA code");
    }

    let Some(rec) = state.db.user_by_id(uid).ok().flatten() else {
        return err_resp(StatusCode::UNAUTHORIZED, "user not found");
    };
    let workspaces = state.db.user_workspaces(uid).unwrap_or_default();
    let (token, tok_hash) = new_session_token();
    let _ = state.db.create_session(
        &tok_hash,
        uid,
        "web",
        &ip,
        &user_agent(&headers),
        SESSION_TTL_SECS,
    );
    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = format!("openlark_session={token}; Path=/; HttpOnly; SameSite=Lax").parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    (
        StatusCode::OK,
        resp_headers,
        Json(LoginResponse {
            user: rec.user,
            workspaces,
            token: Some(token),
            mfa_required: false,
            mfa_challenge_token: None,
            session_id: Some(tok_hash[..16].to_string()),
        }),
    )
        .into_response()
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some((tok, _)) = extract_token(&headers) {
        let hash = sha256_hex(tok.as_bytes());
        let _ = state.db.delete_session(&hash);
        let mut guard = state.inner.write().await;
        guard.sessions.remove(&tok);
    }
    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = "openlark_session=; Path=/; Max-Age=0; HttpOnly".parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    (StatusCode::NO_CONTENT, resp_headers).into_response()
}

async fn get_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut workspaces = state.db.user_workspaces(ctx.user.id).unwrap_or_default();
    if workspaces.is_empty() {
        workspaces = state.inner.read().await.snapshot.workspaces.clone();
    }
    Json(MeResponse {
        user: ctx.user,
        workspaces,
        token: None,
    })
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordBody {
    old_password: String,
    new_password: String,
}

async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ChangePasswordBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if req.new_password.len() < 8 {
        return err_resp(StatusCode::BAD_REQUEST, "new password too short");
    }
    let Some(rec) = state.db.user_by_id(ctx.user.id).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "user not found");
    };
    if !verify_password(&req.old_password, &rec.password_hash) {
        return err_resp(StatusCode::UNAUTHORIZED, "wrong current password");
    }
    let Ok(new_hash) = hash_password(&req.new_password, DEFAULT_PBKDF2_ITERATIONS) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "hash failed");
    };
    let _ = state.db.update_user_password(ctx.user.id, &new_hash);
    if let Some(sh) = ctx.session_hash.as_deref() {
        let _ = state.db.revoke_other_sessions(ctx.user.id, sh);
    }
    Json(json!({ "ok": true })).into_response()
}

async fn list_sessions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let sessions = state
        .db
        .list_user_sessions(ctx.user.id, ctx.session_hash.as_deref())
        .unwrap_or_default();
    Json(json!({ "sessions": sessions })).into_response()
}

async fn revoke_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match state.db.revoke_user_session(ctx.user.id, &sid) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "session not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn revoke_other_sessions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let count = if let Some(sh) = ctx.session_hash.as_deref() {
        state.db.revoke_other_sessions(ctx.user.id, sh).unwrap_or(0)
    } else {
        0
    };
    Json(json!({ "revoked": count })).into_response()
}

async fn list_pats(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let tokens = state.db.list_pats(ctx.user.id).unwrap_or_default();
    Json(json!({ "tokens": tokens })).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatePatBody {
    name: String,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    expires_in_days: Option<u32>,
}

async fn create_pat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreatePatBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let scopes = if req.scopes.is_empty() {
        vec!["read".to_string(), "write".to_string()]
    } else {
        req.scopes
    };
    // A limited PAT or a demo session must not mint a higher-privilege PAT.
    if scopes.iter().any(|scope| scope == "admin") && !ctx.can_admin {
        return err_resp(StatusCode::FORBIDDEN, "admin role required");
    }
    let expires_at = req.expires_in_days.map(|days| {
        (chrono::Utc::now() + chrono::Duration::days(days as i64)).to_rfc3339()
    });
    let (raw, prefix, hash) = new_pat_token();
    match state
        .db
        .create_pat(ctx.user.id, &req.name, &prefix, &hash, &scopes, expires_at, raw)
    {
        Ok(info) => (StatusCode::CREATED, Json(info)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn revoke_pat(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match state.db.delete_pat(ctx.user.id, tid) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "PAT not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_mfa(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let enabled = matches!(state.db.get_mfa(ctx.user.id), Ok(Some((true, _, _))));
    Json(json!({ "enabled": enabled })).into_response()
}

async fn setup_mfa(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let secret = generate_totp_secret();
    let recovery_codes = generate_recovery_codes(8);
    let recovery_hashes: Vec<String> = recovery_codes
        .iter()
        .map(|c| sha256_hex(c.as_bytes()))
        .collect();
    let Ok(sealed) = seal_secret(&state.db.server_key, secret.as_bytes()) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "seal failed");
    };
    if let Err(e) = state
        .db
        .save_mfa(ctx.user.id, false, &sealed, &recovery_hashes)
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let otpauth_url = format!(
        "otpauth://totp/OpenLark:{}?secret={}&issuer=OpenLark",
        urlencoding::encode(&ctx.user.email),
        secret
    );
    Json(MfaSetupInfo {
        enabled: false,
        secret,
        otpauth_url,
        recovery_codes,
    })
    .into_response()
}

#[derive(Deserialize)]
struct MfaCodeBody {
    code: String,
}

async fn enable_mfa(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<MfaCodeBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some((_, secret_enc, rec_hashes)) = state.db.get_mfa(ctx.user.id).ok().flatten() else {
        return err_resp(StatusCode::BAD_REQUEST, "run MFA setup first");
    };
    let Ok(secret_bytes) = unseal_secret(&state.db.server_key, &secret_enc) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "unseal failed");
    };
    let secret_b32 = String::from_utf8_lossy(&secret_bytes);
    if !verify_totp(&secret_b32, &req.code, now_unix_secs()) {
        return err_resp(StatusCode::BAD_REQUEST, "invalid TOTP code");
    }
    let _ = state
        .db
        .save_mfa(ctx.user.id, true, &secret_enc, &rec_hashes);
    Json(json!({ "enabled": true })).into_response()
}

async fn disable_mfa(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(code) = req.get("code").and_then(Value::as_str) {
        if let Some((true, secret_enc, _)) = state.db.get_mfa(ctx.user.id).ok().flatten() {
            if let Ok(sb) = unseal_secret(&state.db.server_key, &secret_enc) {
                if !verify_totp(&String::from_utf8_lossy(&sb), code, now_unix_secs()) {
                    return err_resp(StatusCode::UNAUTHORIZED, "invalid TOTP code");
                }
            }
        }
    }
    let _ = state.db.delete_mfa(ctx.user.id);
    Json(json!({ "enabled": false })).into_response()
}

async fn list_templates(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let val = state
        .db
        .get_user_extra(ctx.user.id, "templates_json")
        .unwrap_or(json!([]));
    let templates = if val.is_array() { val } else { json!([]) };
    Json(json!({ "templates": templates })).into_response()
}

async fn add_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let tid = state.db.alloc_id().unwrap_or(1);
    if let Some(obj) = body.as_object_mut() {
        obj.insert("id".into(), json!(tid));
    }
    let mut arr = state
        .db
        .get_user_extra(ctx.user.id, "templates_json")
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    arr.push(body.clone());
    let _ = state
        .db
        .set_user_extra(ctx.user.id, "templates_json", &Value::Array(arr));
    (StatusCode::CREATED, Json(body)).into_response()
}

async fn delete_template(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut arr = state
        .db
        .get_user_extra(ctx.user.id, "templates_json")
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    arr.retain(|v| v.get("id").and_then(Value::as_u64) != Some(tid));
    let _ = state
        .db
        .set_user_extra(ctx.user.id, "templates_json", &Value::Array(arr));
    StatusCode::NO_CONTENT.into_response()
}

async fn get_ai_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut cfg = state
        .db
        .get_user_extra(ctx.user.id, "ai_settings_json")
        .unwrap_or(json!({}));
    if let Some(obj) = cfg.as_object_mut() {
        let has_key = obj.contains_key("apiKeyEnc");
        obj.remove("apiKeyEnc");
        obj.insert("hasApiKey".into(), json!(has_key));
    }
    Json(cfg).into_response()
}

async fn put_ai_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Some(obj) = body.as_object_mut() {
        if let Some(raw_key) = obj
            .remove("apiKey")
            .and_then(|v| v.as_str().map(str::to_string))
        {
            if !raw_key.trim().is_empty() {
                if let Ok(enc) = seal_secret(&state.db.server_key, raw_key.as_bytes()) {
                    obj.insert("apiKeyEnc".into(), json!(enc));
                }
            }
        }
    }
    let _ = state
        .db
        .set_user_extra(ctx.user.id, "ai_settings_json", &body);
    Json(json!({ "ok": true })).into_response()
}

async fn delete_ai_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let _ = state
        .db
        .set_user_extra(ctx.user.id, "ai_settings_json", &json!({}));
    StatusCode::NO_CONTENT.into_response()
}

async fn test_ai_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let cfg = state
        .db
        .get_user_extra(ctx.user.id, "ai_settings_json")
        .unwrap_or(json!({}));
    let provider = cfg
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("local-rag");
    Json(json!({ "ok": true, "provider": provider })).into_response()
}

// ---------------------------------------------------------------------------
// Workspaces & Org
// ---------------------------------------------------------------------------

async fn list_workspaces(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut workspaces = state.db.user_workspaces(ctx.user.id).unwrap_or_default();
    if workspaces.is_empty() {
        workspaces = state.inner.read().await.snapshot.workspaces.clone();
    }
    Json(json!({ "workspaces": workspaces })).into_response()
}

async fn create_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("新建工作区")
        .trim()
        .to_string();
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let ws = Workspace {
        id,
        name,
        owner_id: ctx.user.id,
    };
    guard.snapshot.workspaces.push(ws.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(ws)).into_response()
}

async fn rename_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let Some(name) = body.get("name").and_then(Value::as_str) else {
        return err_resp(StatusCode::BAD_REQUEST, "missing name");
    };
    let mut guard = state.inner.write().await;
    let Some(ws) = guard
        .snapshot
        .workspaces
        .iter_mut()
        .find(|w| w.id == ws_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "workspace not found");
    };
    ws.name = name.to_string();
    let out = ws.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn delete_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    {
        let mut guard = state.inner.write().await;
        guard.snapshot.workspaces.retain(|w| w.id != ws_id);
    }
    let _ = state.db.delete_workspace(ws_id);
    StatusCode::NO_CONTENT.into_response()
}

async fn transfer_workspace_owner(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let Some(new_owner_id) = body
        .get("ownerId")
        .or_else(|| body.get("userId"))
        .and_then(Value::as_u64)
    else {
        return err_resp(StatusCode::BAD_REQUEST, "missing ownerId");
    };
    let mut guard = state.inner.write().await;
    let Some(ws) = guard
        .snapshot
        .workspaces
        .iter_mut()
        .find(|w| w.id == ws_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "workspace not found");
    };
    ws.owner_id = new_owner_id;
    let out = ws.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn leave_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    if guard
        .snapshot
        .workspaces
        .iter()
        .any(|w| w.id == ws_id && w.owner_id == ctx.user.id)
    {
        return err_resp(StatusCode::BAD_REQUEST, "owner must transfer ownership before leaving");
    }
    guard.snapshot.org_members.retain(|m| m.id != ctx.user.id);
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT.into_response()
}

async fn get_workspace_org(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let departments = state.db.list_departments(ws_id).unwrap_or_default();
    let groups = state.db.list_groups(ws_id).unwrap_or_default();
    let invitations = state.db.list_invitations(Some(ws_id), None).unwrap_or_default();
    Json(json!({
        "members": guard.snapshot.org_members,
        "departments": departments,
        "groups": groups,
        "invitations": invitations,
    }))
    .into_response()
}

async fn list_org(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(json!({ "members": guard.snapshot.org_members })).into_response()
}

async fn invite_org_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    upsert_workspace_member(State(state), headers, AxumPath(1), Json(body)).await
}

async fn upsert_workspace_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let email = body
        .get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_else(|| email.split('@').next().unwrap_or("成员"))
        .to_string();
    let role = body
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("member")
        .to_string();
    let department = body
        .get("department")
        .and_then(Value::as_str)
        .unwrap_or("产品研发")
        .to_string();

    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let member = OrgMember {
        id,
        name: name.clone(),
        email: email.clone(),
        department: department.clone(),
        title: "成员".to_string(),
        role: role.clone(),
        mfa_enabled: false,
    };
    if let Some(existing) = guard
        .snapshot
        .org_members
        .iter_mut()
        .find(|m| !email.is_empty() && m.email.eq_ignore_ascii_case(&email))
    {
        existing.role = role.clone();
        existing.department = department.clone();
        existing.name = name.clone();
        let out = existing.clone();
        drop(guard);
        state.persist().await;
        return Json(out).into_response();
    }
    guard.snapshot.org_members.push(member.clone());
    drop(guard);
    state.persist().await;

    let inv_id = state.db.alloc_id().unwrap_or(id + 1);
    let _ = state.db.save_invitation(&OrgInvitation {
        id: inv_id,
        workspace_id: ws_id,
        email,
        name,
        role,
        department,
        status: "pending".into(),
        invited_by: ctx.user.id,
        created_at: chrono::Utc::now().to_rfc3339(),
    });
    (StatusCode::CREATED, Json(member)).into_response()
}

async fn update_org_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(m) = guard.snapshot.org_members.iter_mut().find(|m| m.id == mid) else {
        return err_resp(StatusCode::NOT_FOUND, "member not found");
    };
    if let Some(r) = body.get("role").and_then(Value::as_str) {
        m.role = r.to_string();
    }
    if let Some(d) = body.get("department").and_then(Value::as_str) {
        m.department = d.to_string();
    }
    if let Some(t) = body.get("title").and_then(Value::as_str) {
        m.title = t.to_string();
    }
    if let Some(n) = body.get("name").and_then(Value::as_str) {
        m.name = n.to_string();
    }
    let out = m.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn revoke_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, invite_id)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    match state.db.delete_invitation(ws_id, invite_id) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "invitation not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_my_invitations(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let invs = state
        .db
        .list_invitations(None, Some(&ctx.user.email))
        .unwrap_or_default();
    Json(json!({ "invitations": invs })).into_response()
}

async fn respond_invitation_inner(
    state: AppState,
    headers: HeaderMap,
    invite_id: u64,
    accept: bool,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let invs = state.db.list_invitations(None, None).unwrap_or_default();
    let Some(mut inv) = invs.into_iter().find(|i| i.id == invite_id) else {
        return err_resp(StatusCode::NOT_FOUND, "invitation not found");
    };
    inv.status = if accept { "accepted" } else { "declined" }.into();
    let _ = state.db.save_invitation(&inv);
    if accept {
        let mut guard = state.inner.write().await;
        if !guard
            .snapshot
            .org_members
            .iter()
            .any(|m| m.email.eq_ignore_ascii_case(&ctx.user.email))
        {
            guard.snapshot.org_members.push(OrgMember {
                id: ctx.user.id,
                name: ctx.user.name,
                email: ctx.user.email,
                department: inv.department.clone(),
                title: ctx.user.title,
                role: inv.role.clone(),
                mfa_enabled: false,
            });
        }
        drop(guard);
        state.persist().await;
    }
    Json(inv).into_response()
}

async fn accept_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(invite_id): AxumPath<u64>,
) -> Response {
    respond_invitation_inner(state, headers, invite_id, true).await
}

async fn decline_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(invite_id): AxumPath<u64>,
) -> Response {
    respond_invitation_inner(state, headers, invite_id, false).await
}

async fn list_departments(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "departments": state.db.list_departments(ws_id).unwrap_or_default() })).into_response()
}

async fn create_department(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let dept = OrgDepartment {
        id: state.db.alloc_id().unwrap_or(1),
        workspace_id: ws_id,
        name: body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("新部门")
            .to_string(),
        parent_id: body.get("parentId").and_then(Value::as_u64),
        member_ids: Vec::new(),
    };
    let _ = state.db.save_department(&dept);
    (StatusCode::CREATED, Json(dept)).into_response()
}

async fn update_department(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, dept_id)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let Some(mut dept) = state
        .db
        .list_departments(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|d| d.id == dept_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "department not found");
    };
    if let Some(n) = body.get("name").and_then(Value::as_str) {
        dept.name = n.to_string();
    }
    let _ = state.db.save_department(&dept);
    Json(dept).into_response()
}

async fn delete_department(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, dept_id)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_department(ws_id, dept_id);
    StatusCode::NO_CONTENT.into_response()
}

async fn set_department_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, dept_id)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let Some(mut dept) = state
        .db
        .list_departments(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|d| d.id == dept_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "department not found");
    };
    if let Some(ids) = body.get("memberIds").and_then(Value::as_array) {
        dept.member_ids = ids.iter().filter_map(Value::as_u64).collect();
    } else if let Some(uid) = body.get("userId").and_then(Value::as_u64) {
        let remove = body.get("remove").and_then(Value::as_bool).unwrap_or(false);
        if remove {
            dept.member_ids.retain(|&id| id != uid);
        } else if !dept.member_ids.contains(&uid) {
            dept.member_ids.push(uid);
        }
    }
    let _ = state.db.save_department(&dept);
    Json(dept).into_response()
}

async fn list_groups(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "groups": state.db.list_groups(ws_id).unwrap_or_default() })).into_response()
}

async fn create_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let grp = OrgGroup {
        id: state.db.alloc_id().unwrap_or(1),
        workspace_id: ws_id,
        name: body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("新用户组")
            .to_string(),
        description: body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        member_ids: Vec::new(),
    };
    let _ = state.db.save_group(&grp);
    (StatusCode::CREATED, Json(grp)).into_response()
}

async fn update_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, group_id)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let Some(mut grp) = state
        .db
        .list_groups(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|g| g.id == group_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "group not found");
    };
    if let Some(n) = body.get("name").and_then(Value::as_str) {
        grp.name = n.to_string();
    }
    if let Some(d) = body.get("description").and_then(Value::as_str) {
        grp.description = d.to_string();
    }
    let _ = state.db.save_group(&grp);
    Json(grp).into_response()
}

async fn delete_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, group_id)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_group(ws_id, group_id);
    StatusCode::NO_CONTENT.into_response()
}

async fn set_group_member(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, group_id)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let Some(mut grp) = state
        .db
        .list_groups(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|g| g.id == group_id)
    else {
        return err_resp(StatusCode::NOT_FOUND, "group not found");
    };
    if let Some(ids) = body.get("memberIds").and_then(Value::as_array) {
        grp.member_ids = ids.iter().filter_map(Value::as_u64).collect();
    } else if let Some(uid) = body.get("userId").and_then(Value::as_u64) {
        let remove = body.get("remove").and_then(Value::as_bool).unwrap_or(false);
        if remove {
            grp.member_ids.retain(|&id| id != uid);
        } else if !grp.member_ids.contains(&uid) {
            grp.member_ids.push(uid);
        }
    }
    let _ = state.db.save_group(&grp);
    Json(grp).into_response()
}

// ---------------------------------------------------------------------------
// Governance: Security Policy, DLP, Audit Logs, Webhooks, Notifications, Storage
// ---------------------------------------------------------------------------

async fn get_ws_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let (policy, rules) = state.db.get_security_policy(ws_id).unwrap_or_default();
    Json(json!({ "policy": policy, "dlpRules": rules })).into_response()
}

async fn get_default_security_policy(State(state): State<AppState>, headers: HeaderMap) -> Response {
    get_ws_security_policy(State(state), headers, AxumPath(1)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PutPolicyBody {
    #[serde(flatten)]
    policy: SecurityPolicy,
    #[serde(default)]
    dlp_rules: Option<Vec<DlpRule>>,
}

async fn put_ws_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(req): Json<PutPolicyBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (_, existing_rules) = state.db.get_security_policy(ws_id).unwrap_or_default();
    let rules = req.dlp_rules.unwrap_or(existing_rules);
    for rule in &rules {
        if let Err(e) = validate_dlp_rule(rule) {
            return err_resp(StatusCode::BAD_REQUEST, e);
        }
    }
    if let Err(e) = state.db.set_security_policy(ws_id, &req.policy, &rules) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit(
        &state,
        ws_id,
        &ctx.user,
        "security_policy.update",
        "workspace",
        &ws_id.to_string(),
        "updated security policy",
        &client_ip(&headers),
    )
    .await;
    Json(json!({ "policy": req.policy, "dlpRules": rules })).into_response()
}

async fn put_default_security_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Json<PutPolicyBody>,
) -> Response {
    put_ws_security_policy(State(state), headers, AxumPath(1), body).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DlpCheckBody {
    text: String,
    #[serde(default)]
    doc_id: Option<u64>,
}

async fn ws_dlp_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(req): Json<DlpCheckBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (_, custom_rules) = state.db.get_security_policy(ws_id).unwrap_or_default();
    let result = check_dlp(&req.text, &custom_rules);
    if result.blocked {
        record_audit(
            &state,
            ws_id,
            &ctx.user,
            "dlp.blocked",
            "doc",
            &req.doc_id.unwrap_or(0).to_string(),
            &result.summary,
            &client_ip(&headers),
        )
        .await;
    }
    Json(result).into_response()
}

async fn default_dlp_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Json<DlpCheckBody>,
) -> Response {
    ws_dlp_check(State(state), headers, AxumPath(1), body).await
}

#[derive(Deserialize)]
struct AuditQuery {
    #[serde(default)]
    limit: Option<usize>,
}

async fn list_ws_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let logs = state
        .db
        .list_audit_logs(Some(ws_id), q.limit.unwrap_or(100))
        .unwrap_or_default();
    Json(json!({ "logs": logs })).into_response()
}

async fn list_all_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let logs = state
        .db
        .list_audit_logs(None, q.limit.unwrap_or(100))
        .unwrap_or_default();
    Json(json!({ "logs": logs })).into_response()
}

async fn export_audit_csv(state: &AppState, ws_id: Option<u64>) -> Response {
    let logs = state.db.list_audit_logs(ws_id, 1000).unwrap_or_default();
    let mut rows = vec![vec![
        "id".to_string(),
        "actorId".to_string(),
        "actorName".to_string(),
        "action".to_string(),
        "resourceType".to_string(),
        "resourceId".to_string(),
        "detail".to_string(),
        "ip".to_string(),
        "createdAt".to_string(),
    ]];
    for l in logs {
        rows.push(vec![
            l.id.to_string(),
            l.actor_id.to_string(),
            l.actor_name,
            l.action,
            l.resource_type,
            l.resource_id,
            l.detail,
            l.ip,
            l.created_at,
        ]);
    }
    let csv = format_csv(&rows);
    ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response()
}

async fn export_ws_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    export_audit_csv(&state, Some(ws_id)).await
}

async fn export_all_audit_logs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    export_audit_csv(&state, None).await
}

async fn list_webhooks(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let mut hooks = state.db.list_webhooks(ws_id).unwrap_or_default();
    for h in &mut hooks {
        h.secret = None;
    }
    Json(json!({ "webhooks": hooks })).into_response()
}

async fn create_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let wid = state.db.alloc_id().unwrap_or(1);
    let wh = WebhookConfig {
        id: wid,
        name: body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Webhook")
            .to_string(),
        url: body
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        events: body
            .get("events")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["doc.updated".into()]),
        enabled: body.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        secret: body
            .get("secret")
            .and_then(Value::as_str)
            .map(str::to_string),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = state.db.save_webhook(ws_id, &wh);
    (StatusCode::CREATED, Json(wh)).into_response()
}

async fn update_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, wid)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let Some(mut wh) = state
        .db
        .list_webhooks(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|w| w.id == wid)
    else {
        return err_resp(StatusCode::NOT_FOUND, "webhook not found");
    };
    if let Some(n) = body.get("name").and_then(Value::as_str) {
        wh.name = n.to_string();
    }
    if let Some(u) = body.get("url").and_then(Value::as_str) {
        wh.url = u.to_string();
    }
    if let Some(en) = body.get("enabled").and_then(Value::as_bool) {
        wh.enabled = en;
    }
    let _ = state.db.save_webhook(ws_id, &wh);
    wh.secret = None;
    Json(wh).into_response()
}

async fn delete_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, wid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_webhook(ws_id, wid);
    StatusCode::NO_CONTENT.into_response()
}

async fn test_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, wid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let Some(wh) = state
        .db
        .list_webhooks(ws_id)
        .unwrap_or_default()
        .into_iter()
        .find(|w| w.id == wid)
    else {
        return err_resp(StatusCode::NOT_FOUND, "webhook not found");
    };
    let delivery = dispatch_webhook_event(&state, &wh, "webhook.test", json!({ "ping": true })).await;
    Json(delivery).into_response()
}

async fn dispatch_webhook_event(
    state: &AppState,
    wh: &WebhookConfig,
    event: &str,
    data: Value,
) -> WebhookDelivery {
    let payload_bytes = serde_json::to_vec(&json!({
        "event": event,
        "workspaceWebhookId": wh.id,
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "data": data,
    }))
    .unwrap_or_default();

    let started = Instant::now();
    let mut req = state
        .http_client
        .post(&wh.url)
        .header("Content-Type", "application/json")
        .header("X-OpenLark-Event", event);
    if let Some(sec) = &wh.secret {
        let sig = hmac_sha256_hex(sec.as_bytes(), &payload_bytes);
        req = req.header("X-OpenLark-Signature", format!("sha256={sig}"));
    }
    let (status_code, success, error) = match req.body(payload_bytes).send().await {
        Ok(resp) => {
            let code = resp.status().as_u16();
            (code, resp.status().is_success(), None)
        }
        Err(e) => (0, false, Some(e.to_string())),
    };
    let delivery = WebhookDelivery {
        id: state.db.alloc_id().unwrap_or(1),
        webhook_id: wh.id,
        event: event.to_string(),
        status_code,
        success,
        latency_ms: started.elapsed().as_millis() as u64,
        delivered_at: chrono::Utc::now().to_rfc3339(),
        error,
    };
    let _ = state.db.record_webhook_delivery(&delivery);
    delivery
}

async fn list_webhook_deliveries(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((_ws_id, wid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let deliveries = state.db.list_webhook_deliveries(wid).unwrap_or_default();
    Json(json!({ "deliveries": deliveries })).into_response()
}

async fn list_notif_channels(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "channels": state.db.list_notification_channels(ws_id).unwrap_or_default() })).into_response()
}

async fn create_notif_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(mut ch): Json<NotificationChannelConfig>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    ch.id = state.db.alloc_id().unwrap_or(1);
    let _ = state.db.save_notification_channel(ws_id, &ch);
    (StatusCode::CREATED, Json(ch)).into_response()
}

async fn update_notif_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, cid)): AxumPath<(u64, u64)>,
    Json(mut ch): Json<NotificationChannelConfig>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    ch.id = cid;
    let _ = state.db.save_notification_channel(ws_id, &ch);
    Json(ch).into_response()
}

async fn delete_notif_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, cid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_notification_channel(ws_id, cid);
    StatusCode::NO_CONTENT.into_response()
}

async fn test_notif_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((ws_id, cid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let exists = state
        .db
        .list_notification_channels(ws_id)
        .unwrap_or_default()
        .into_iter()
        .any(|c| c.id == cid);
    if !exists {
        return err_resp(StatusCode::NOT_FOUND, "notification channel not found");
    }
    Json(json!({ "ok": true, "delivered": true })).into_response()
}

async fn get_ws_storage(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let used = state.db.workspace_storage_used(ws_id).unwrap_or(0);
    let quota = state.db.workspace_storage_quota(ws_id).unwrap_or(0);
    Json(json!({ "workspaceId": ws_id, "usedBytes": used, "quotaBytes": quota })).into_response()
}

async fn put_ws_storage_quota(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let quota = body
        .get("quotaBytes")
        .and_then(Value::as_u64)
        .unwrap_or(crate::db::DEFAULT_STORAGE_QUOTA_BYTES);
    let _ = state.db.set_workspace_storage_quota(ws_id, quota);
    Json(json!({ "workspaceId": ws_id, "quotaBytes": quota })).into_response()
}

async fn reindex_ws_attachments(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(ws_id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let atts = state.db.list_attachments_for_workspace(ws_id).unwrap_or_default();
    let mut reindexed = 0usize;
    for att in atts {
        if let Ok(Some(bytes)) = state.blob_store.get_blob(&att.blob_key).await {
            if let Some(txt) = extract_text_for_index(&att.meta.name, &att.meta.mime, &bytes) {
                if state
                    .db
                    .upsert_attachment_index(att.meta.id, att.meta.doc_id, &att.meta.name, &txt)
                    .is_ok()
                {
                    reindexed += 1;
                }
            }
        }
    }
    Json(json!({ "reindexed": reindexed })).into_response()
}

// ---------------------------------------------------------------------------
// Docs, Content, Export/Import, Conditional Ops, Shares, Versions
// ---------------------------------------------------------------------------

async fn list_docs(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard.snapshot.docs.iter().filter(|d| !d.trashed).collect();
    Json(json!({ "docs": docs })).into_response()
}

async fn list_favorites(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.starred)
        .collect();
    Json(json!({ "docs": docs })).into_response()
}

async fn list_pins(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.pinned)
        .collect();
    Json(json!({ "docs": docs })).into_response()
}

async fn list_trash(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = guard.snapshot.docs.iter().filter(|d| d.trashed).collect();
    Json(json!({ "docs": docs })).into_response()
}

async fn create_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateDocRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let now = chrono::Local::now().format("今天 %H:%M").to_string();
    let date_only = chrono::Local::now().format("%Y-%m-%d").to_string();
    let icon = match req.kind.as_str() {
        "sheet" => "📊",
        "base" => "📋",
        "slides" => "📑",
        "board" => "🧩",
        "folder" => "📁",
        "survey" => "📝",
        _ => "📄",
    };
    let title = if req.title.trim().is_empty() {
        "未命名文档".to_string()
    } else {
        req.title.clone()
    };
    let meta = DocMeta {
        id,
        workspace_id: 1,
        parent_id: req.parent_id,
        title: title.clone(),
        icon: icon.to_string(),
        kind: req.kind.clone(),
        creator_name: ctx.user.name.clone(),
        location: format!("{} 的空间", ctx.user.name),
        starred: false,
        pinned: false,
        trashed: false,
        deleted_at: None,
        created_at: date_only,
        updated_at: now,
    };
    guard.snapshot.docs.push(meta.clone());
    match req.kind.as_str() {
        "doc" => guard.snapshot.doc_contents.push(DocContent {
            doc_id: id,
            markdown: format!("## 目标\n\n开始编写「{}」的协作内容…", meta.title),
            callout: None,
            revision: 1,
            comments: vec![],
        }),
        "sheet" => guard.snapshot.sheets.push(SheetWorkbook {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            sheets: vec![Worksheet {
                id: 1,
                title: "Sheet1".to_string(),
                rows: 6,
                cols: 5,
                cells: vec![SheetCell {
                    a1: "A1".to_string(),
                    row: 0,
                    col: 0,
                    raw: "项目".to_string(),
                    computed: "项目".to_string(),
                }],
            }],
        }),
        "base" => guard.snapshot.bases.push(BaseTable {
            doc_id: id,
            name: meta.title.clone(),
            revision: 1,
            records: vec![],
        }),
        "slides" => guard.snapshot.slides.push(SlideDeck {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            pages: vec![SlidePage {
                id: 1,
                title: meta.title.clone(),
                subtitle: "新建演示文稿".to_string(),
                bullets: vec!["点击「+ 新建页」继续完善内容".to_string()],
                accent_hex: "#1456F0".to_string(),
                notes: String::new(),
                elements: Vec::new(),
            }],
        }),
        "board" => guard.snapshot.boards.push(WhiteboardDoc {
            doc_id: id,
            title: meta.title.clone(),
            revision: 1,
            nodes: vec![BoardNode {
                id: "n1".to_string(),
                label: meta.title.clone(),
                x: 80.0,
                y: 80.0,
                w: 180.0,
                h: 60.0,
                color_hex: "#1456F0".to_string(),
                kind: "core".to_string(),
            }],
            edges: vec![],
        }),
        "survey" => {
            let tok = Uuid::new_v4().simple().to_string();
            let _ = state.db.save_survey(
                &SurveyDoc {
                    id,
                    doc_id: id,
                    title: meta.title.clone(),
                    description: String::new(),
                    status: "open".to_string(),
                    questions: Vec::new(),
                    updated_at: chrono::Utc::now().to_rfc3339(),
                },
                &tok,
            );
        }
        _ => {}
    }
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(meta)).into_response()
}

async fn get_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.docs.iter().find(|d| d.id == id) {
        Some(d) => Json(d).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "doc not found"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PatchDocBody {
    title: Option<String>,
    starred: Option<bool>,
    pinned: Option<bool>,
    icon: Option<String>,
    parent_id: Option<u64>,
}

async fn patch_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<PatchDocBody>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    if let Some(t) = body.title {
        doc.title = t;
    }
    if let Some(s) = body.starred {
        doc.starred = s;
    }
    if let Some(p) = body.pinned {
        doc.pinned = p;
    }
    if let Some(i) = body.icon {
        doc.icon = i;
    }
    if let Some(pid) = body.parent_id {
        doc.parent_id = Some(pid);
    }
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn delete_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    guard.snapshot.docs.retain(|d| d.id != id);
    guard.snapshot.doc_contents.retain(|c| c.doc_id != id);
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT.into_response()
}

async fn duplicate_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let Some(orig) = guard.snapshot.docs.iter().find(|d| d.id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    let new_id = guard.alloc_id();
    let mut copy = orig;
    copy.id = new_id;
    copy.title = format!("{} (副本)", copy.title);
    copy.creator_name = ctx.user.name;
    copy.starred = false;
    copy.pinned = false;
    guard.snapshot.docs.push(copy.clone());
    if let Some(dc) = guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id).cloned() {
        guard.snapshot.doc_contents.push(DocContent {
            doc_id: new_id,
            markdown: dc.markdown,
            callout: dc.callout,
            revision: 1,
            comments: Vec::new(),
        });
    }
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(copy)).into_response()
}

async fn toggle_doc_flag(
    state: AppState,
    headers: HeaderMap,
    id: u64,
    method: &str,
    is_star: bool,
    val: bool,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, method).await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    if is_star {
        doc.starred = val;
    } else {
        doc.pinned = val;
    }
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn star_doc(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    toggle_doc_flag(state, headers, id, "PUT", true, true).await
}
async fn unstar_doc(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    toggle_doc_flag(state, headers, id, "DELETE", true, false).await
}
async fn pin_doc(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    toggle_doc_flag(state, headers, id, "PUT", false, true).await
}
async fn unpin_doc(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    toggle_doc_flag(state, headers, id, "DELETE", false, false).await
}

async fn trash_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let now = chrono::Local::now().format("删除于 今天 %H:%M").to_string();
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    doc.trashed = true;
    doc.deleted_at = Some(now);
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn restore_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    doc.trashed = false;
    doc.deleted_at = None;
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn visit_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut arr = state
        .db
        .get_user_extra(ctx.user.id, "visit_history_json")
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    arr.retain(|v| v.get("docId").and_then(Value::as_u64) != Some(id));
    arr.insert(
        0,
        json!({ "docId": id, "visitedAt": chrono::Utc::now().to_rfc3339() }),
    );
    arr.truncate(50);
    let _ = state
        .db
        .set_user_extra(ctx.user.id, "visit_history_json", &Value::Array(arr));
    Json(json!({ "ok": true })).into_response()
}

async fn doc_ancestors(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let mut ancestors = Vec::new();
    let mut cur = guard.snapshot.docs.iter().find(|d| d.id == id).and_then(|d| d.parent_id);
    let mut hops = 0;
    while let Some(pid) = cur {
        if hops > 32 {
            break;
        }
        hops += 1;
        if let Some(p) = guard.snapshot.docs.iter().find(|d| d.id == pid) {
            ancestors.push(p.clone());
            cur = p.parent_id;
        } else {
            break;
        }
    }
    ancestors.reverse();
    Json(json!({ "ancestors": ancestors })).into_response()
}

async fn doc_subpages(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let subpages: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.parent_id == Some(id))
        .collect();
    Json(json!({ "subpages": subpages })).into_response()
}

async fn get_doc_reactions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let counts = state.db.list_doc_reactions(id).unwrap_or_default();
    let reactions: Vec<Value> = counts
        .into_iter()
        .map(|(emoji, count)| json!({ "emoji": emoji, "count": count }))
        .collect();
    Json(json!({ "reactions": reactions })).into_response()
}

async fn toggle_doc_reaction(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let emoji = body
        .get("emoji")
        .and_then(Value::as_str)
        .unwrap_or("👍")
        .trim();
    let counts = state
        .db
        .toggle_doc_reaction(id, ctx.user.id, emoji)
        .unwrap_or_default();
    let reactions: Vec<Value> = counts
        .into_iter()
        .map(|(e, count)| json!({ "emoji": e, "count": count }))
        .collect();
    Json(json!({ "reactions": reactions })).into_response()
}

async fn doc_references(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let needle = format!("/docs/{id}");
    let backlinks: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| {
            d.id != id
                && !d.trashed
                && guard
                    .snapshot
                    .doc_contents
                    .iter()
                    .find(|c| c.doc_id == d.id)
                    .is_some_and(|c| c.markdown.contains(&needle))
        })
        .collect();
    Json(json!({ "references": backlinks })).into_response()
}

async fn get_doc_content(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id) {
        Some(c) => Json(c).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "content not found"),
    }
}

#[derive(Deserialize)]
struct PutDocContentBody {
    markdown: String,
}

async fn put_doc_content(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<PutDocContentBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match replace_doc_markdown(&state, id, ctx.user.id, body.markdown).await {
        Ok(out) => {
            designs::sync_doc_markdown_design_refs(&state, id, &out.markdown);
            Json(out).into_response()
        }
        Err(e) => edit_err_resp(e),
    }
}

/// Makes a document read like `markdown`, merging with whoever has it open.
pub(crate) async fn replace_doc_markdown(
    state: &AppState,
    doc_id: u64,
    author_id: u64,
    markdown: String,
) -> Result<DocContent, EditError<Infallible>> {
    state
        .collab_hub
        .edit_doc_markdown(doc_id, author_id, &state.db, &state.inner, |_| Ok(markdown))
        .await
}

fn edit_err_resp<E>(err: EditError<E>) -> Response {
    match err {
        EditError::Failed(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        _ => err_resp(StatusCode::NOT_FOUND, "content not found"),
    }
}

#[derive(Deserialize)]
struct ExportQuery {
    #[serde(default = "default_export_format")]
    format: String,
}
fn default_export_format() -> String {
    "md".into()
}

async fn export_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ExportQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let fmt = q.format.trim().to_ascii_lowercase();
    let guard = state.inner.read().await;
    let Some(meta) = guard.snapshot.docs.iter().find(|d| d.id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };

    if meta.kind == "sheet" && (fmt == "xlsx" || fmt == "csv") {
        drop(guard);
        return export_sheet(State(state), headers, AxumPath(id), Query(q)).await;
    }
    if meta.kind == "slides" && (fmt == "pptx" || fmt == "svg") {
        drop(guard);
        return export_slides(State(state), headers, AxumPath(id), Query(q)).await;
    }
    if meta.kind == "board" && (fmt == "mermaid" || fmt == "xmind" || fmt == "svg") {
        drop(guard);
        return export_board(State(state), headers, AxumPath(id), Query(q)).await;
    }

    let md = guard
        .snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == id)
        .map(|c| c.markdown.clone())
        .unwrap_or_default();
    drop(guard);

    match fmt.as_str() {
        "md" | "markdown" => (
            [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
            md,
        )
            .into_response(),
        "html" => {
            let blocks = parse_markdown(&md);
            let html = blocks_to_html(&blocks);
            ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
        }
        "docx" => {
            let blocks = parse_markdown(&md);
            match build_docx(&blocks) {
                Ok(bytes) => (
                    [
                        (
                            header::CONTENT_TYPE,
                            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                        ),
                        (
                            header::CONTENT_DISPOSITION,
                            "attachment; filename=\"document.docx\"",
                        ),
                    ],
                    bytes,
                )
                    .into_response(),
                Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
            }
        }
        _ => err_resp(StatusCode::BAD_REQUEST, "unsupported export format"),
    }
}

async fn import_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let markdown = if content_type.contains("application/json") {
        let Ok(val) = serde_json::from_slice::<Value>(&body) else {
            return err_resp(StatusCode::BAD_REQUEST, "invalid JSON");
        };
        if let Some(md) = val.get("markdown").and_then(Value::as_str) {
            md.to_string()
        } else if let Some(html) = val.get("html").and_then(Value::as_str) {
            to_markdown(&parse_html(html))
        } else if let Some(b64) = val.get("docxBase64").and_then(Value::as_str) {
            let Ok(bytes) = B64.decode(b64) else {
                return err_resp(StatusCode::BAD_REQUEST, "invalid docxBase64");
            };
            match parse_docx(&bytes) {
                Ok(res) => to_markdown(&res.blocks),
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e.to_string()),
            }
        } else {
            return err_resp(StatusCode::BAD_REQUEST, "missing markdown/html/docxBase64");
        }
    } else if content_type.contains("wordprocessingml") || body.starts_with(b"PK\x03\x04") {
        match parse_docx(&body) {
            Ok(res) => to_markdown(&res.blocks),
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, e.to_string()),
        }
    } else if content_type.contains("text/html") {
        to_markdown(&parse_html(&String::from_utf8_lossy(&body)))
    } else {
        String::from_utf8_lossy(&body).to_string()
    };

    match replace_doc_markdown(&state, id, ctx.user.id, markdown).await {
        Ok(out) => Json(out).into_response(),
        Err(e) => edit_err_resp(e),
    }
}

async fn commit_conditional_ops(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let req_id = body
        .get("requestId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let expected_rev = body.get("expectedRevision").and_then(Value::as_u64);

    let new_markdown = body.get("markdown").and_then(Value::as_str);

    // The revision is checked under the same lock that applies the edit.
    let result = state
        .collab_hub
        .edit_doc_markdown(id, ctx.user.id, &state.db, &state.inner, |c| {
            match (expected_rev, new_markdown) {
                (Some(exp), _) if exp != c.revision => Err((StatusCode::CONFLICT, c.revision)),
                (_, Some(md)) => Ok(md.to_string()),
                (_, None) => Err((StatusCode::OK, c.revision)),
            }
        })
        .await;
    let revision = match result {
        Ok(c) => c.revision,
        Err(EditError::Rejected((StatusCode::CONFLICT, current))) => {
            let res = json!({ "status": "conflict", "currentRevision": current });
            let _ = state
                .db
                .save_conditional_op(&req_id, id, "conflict", &res);
            return (StatusCode::CONFLICT, Json(res)).into_response();
        }
        // A pure revision check without new content.
        Err(EditError::Rejected((_, current))) => current,
        Err(EditError::NotFound) => return err_resp(StatusCode::NOT_FOUND, "doc not found"),
        Err(EditError::Failed(e)) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let out = json!({
        "requestId": req_id,
        "status": "committed",
        "revision": revision,
    });
    let _ = state
        .db
        .save_conditional_op(&req_id, id, "committed", &out);
    Json(out).into_response()
}

async fn get_conditional_ops(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, req_id)): AxumPath<(u64, String)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_conditional_op(&req_id, id) {
        Ok(Some((status, result))) => Json(json!({ "requestId": req_id, "status": status, "result": result })).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "conditional request not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn cancel_conditional_ops(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, req_id)): AxumPath<(u64, String)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let res = json!({ "requestId": req_id, "status": "cancelled" });
    let _ = state
        .db
        .save_conditional_op(&req_id, id, "cancelled", &res);
    Json(res).into_response()
}

// Shares & Public Links
async fn get_doc_shares(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let shares = state.db.get_doc_shares(id).unwrap_or_default();
    let link = state
        .db
        .get_share_link(id)
        .ok()
        .flatten()
        .map(|(l, _)| l)
        .unwrap_or_default();
    Json(json!({ "shares": shares, "link": link })).into_response()
}

#[derive(Deserialize)]
struct PutSharesBody {
    shares: Vec<ShareEntry>,
}

async fn put_doc_shares(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<PutSharesBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if let Err(e) = state.db.set_doc_shares(id, &body.shares) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    record_audit(
        &state,
        1,
        &ctx.user,
        "doc.shares_updated",
        "doc",
        &id.to_string(),
        &format!("{} entries", body.shares.len()),
        &client_ip(&headers),
    )
    .await;
    Json(json!({ "shares": body.shares })).into_response()
}

async fn put_doc_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(mut link): Json<ShareLinkInfo>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    if link.token.trim().is_empty() {
        link.token = Uuid::new_v4().simple().to_string();
    }
    if link.role.trim().is_empty() {
        link.role = "view".to_string();
    }
    if link.access.trim().is_empty() {
        link.access = "public".to_string();
    }
    if let Err(e) = state.db.set_share_link(id, &link, None) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(link).into_response()
}

#[derive(Deserialize)]
struct LinkPasswordBody {
    password: Option<String>,
}

async fn put_doc_link_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<LinkPasswordBody>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let pw_hash = match body.password.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) => match hash_password(pw, DEFAULT_PBKDF2_ITERATIONS) {
            Ok(h) => Some(h),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        None => None,
    };
    if state.db.get_share_link(id).ok().flatten().is_none() {
        let link = ShareLinkInfo {
            enabled: true,
            token: Uuid::new_v4().simple().to_string(),
            access: "public".into(),
            role: "view".into(),
            has_password: pw_hash.is_some(),
            expires_at: None,
        };
        let _ = state.db.set_share_link(id, &link, pw_hash);
        return Json(link).into_response();
    }
    match state.db.set_share_link_password(id, pw_hash) {
        Ok(Some(info)) => Json(info).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "share link not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn join_share_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
    body: Option<Json<Value>>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some((doc_id, link, pw_hash)) = state.db.find_doc_by_share_token(&token).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "share link not found");
    };
    if let Some(ref hash) = pw_hash {
        let supplied = body
            .as_ref()
            .and_then(|b| b.get("password"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !verify_password(supplied, hash) {
            return err_resp(StatusCode::FORBIDDEN, "password_required");
        }
    }
    let mut shares = state.db.get_doc_shares(doc_id).unwrap_or_default();
    if !shares.iter().any(|s| s.subject_id == ctx.user.id) {
        shares.push(ShareEntry {
            subject_type: "user".into(),
            subject_id: ctx.user.id,
            subject_name: ctx.user.name,
            email: ctx.user.email,
            role: link.role.clone(),
        });
        let _ = state.db.set_doc_shares(doc_id, &shares);
    }
    Json(json!({ "docId": doc_id, "role": link.role })).into_response()
}

async fn list_shared_with_me(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let shared_ids = state
        .db
        .list_shared_doc_ids_for_user(ctx.user.id, &ctx.user.email)
        .unwrap_or_default();
    let guard = state.inner.read().await;
    let docs: Vec<Value> = shared_ids
        .into_iter()
        .filter_map(|(did, role)| {
            guard
                .snapshot
                .docs
                .iter()
                .find(|d| d.id == did && !d.trashed)
                .map(|d| json!({ "doc": d, "role": role }))
        })
        .collect();
    Json(json!({ "docs": docs })).into_response()
}

async fn get_public_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> Response {
    let Some((doc_id, link, pw_hash)) = state.db.find_doc_by_share_token(&token).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "public link not found");
    };
    if let Some(ref hash) = pw_hash {
        let header_pw = headers
            .get("x-share-password")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let cookie_ok = extract_share_cookie(&headers, &token);
        if !cookie_ok && (header_pw.is_empty() || !verify_password(header_pw, hash)) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "password_required", "passwordRequired": true })),
            )
                .into_response();
        }
    }
    let guard = state.inner.read().await;
    let doc = guard.snapshot.docs.iter().find(|d| d.id == doc_id).cloned();
    let content = guard
        .snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == doc_id)
        .cloned();
    Json(json!({ "doc": doc, "content": content, "role": link.role })).into_response()
}

async fn verify_public_password(
    State(state): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let Some((doc_id, link, pw_hash)) = state.db.find_doc_by_share_token(&token).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "public link not found");
    };
    let supplied = body.get("password").and_then(Value::as_str).unwrap_or("");
    if let Some(ref hash) = pw_hash {
        if !verify_password(supplied, hash) {
            return err_resp(StatusCode::FORBIDDEN, "wrong link password");
        }
    }
    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = format!("openlark_share_{token}=1; Path=/; HttpOnly; SameSite=Lax").parse() {
        resp_headers.insert(header::SET_COOKIE, v);
    }
    let guard = state.inner.read().await;
    let doc = guard.snapshot.docs.iter().find(|d| d.id == doc_id).cloned();
    let content = guard
        .snapshot
        .doc_contents
        .iter()
        .find(|c| c.doc_id == doc_id)
        .cloned();
    (
        StatusCode::OK,
        resp_headers,
        Json(json!({ "verified": true, "doc": doc, "content": content, "role": link.role })),
    )
        .into_response()
}

async fn get_public_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((token, fid)): AxumPath<(String, u64)>,
) -> Response {
    let Some((doc_id, _, pw_hash)) = state.db.find_doc_by_share_token(&token).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "public link not found");
    };
    if pw_hash.is_some() && !extract_share_cookie(&headers, &token) {
        return err_resp(StatusCode::FORBIDDEN, "password_required");
    }
    let Some(att) = state.db.get_attachment(fid).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "file not found");
    };
    if att.meta.doc_id != doc_id {
        return err_resp(StatusCode::FORBIDDEN, "file does not belong to shared doc");
    }
    match state.blob_store.get_blob(&att.blob_key).await {
        Ok(Some(bytes)) => ([(header::CONTENT_TYPE, att.meta.mime)], bytes).into_response(),
        _ => err_resp(StatusCode::NOT_FOUND, "blob not found"),
    }
}

// Versions
async fn list_versions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let versions = state.db.list_doc_versions(id, false).unwrap_or_default();
    Json(json!({ "versions": versions })).into_response()
}

async fn list_deleted_versions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let versions = state.db.list_doc_versions(id, true).unwrap_or_default();
    Json(json!({ "versions": versions })).into_response()
}

async fn create_version_inner(
    state: AppState,
    headers: HeaderMap,
    id: u64,
    body: Value,
    kind: &str,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (doc_title, markdown, rev) = {
        let guard = state.inner.read().await;
        let t = guard
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| "文档".into());
        let Some(c) = guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "doc not found");
        };
        (t, c.markdown.clone(), c.revision)
    };
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&doc_title)
        .to_string();
    let label = body
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or(&title)
        .to_string();
    let (head_seq, _) = state.db.get_doc_head(id).unwrap_or((rev, 1));
    let seq = head_seq.max(rev);
    let snap_bytes = crate::collab_hub::markdown_to_doc_and_ops(&markdown, 1)
        .ok()
        .and_then(|(mut d, _)| d.encode_state().ok());
    match state.db.create_doc_version(
        id,
        seq,
        &title,
        &label,
        &ctx.user.name,
        kind,
        &markdown,
        snap_bytes.as_deref(),
    ) {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    create_version_inner(state, headers, id, body, "auto").await
}

async fn create_named_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    create_version_inner(state, headers, id, body, "named").await
}

async fn get_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, seq)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_doc_version(id, seq) {
        Ok(Some((detail, _))) => Json(detail).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "version not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn restore_version(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, seq)): AxumPath<(u64, u64)>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some((detail, snap_bytes)) = state.db.get_doc_version(id, seq).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "version not found");
    };
    let restored = state
        .collab_hub
        .restore_doc_epoch(id, &detail.markdown, snap_bytes.as_deref(), &state.db, &state.inner)
        .await;
    let (new_epoch, out) = match restored {
        Ok((_, epoch, content)) => (epoch, content),
        Err(e) => return edit_err_resp(e),
    };
    record_audit(
        &state,
        1,
        &ctx.user,
        "doc.version_restored",
        "doc",
        &id.to_string(),
        &format!("seq={seq}, epoch={new_epoch}"),
        &client_ip(&headers),
    )
    .await;
    let mut resp_headers = HeaderMap::new();
    if let Ok(v) = new_epoch.to_string().parse() {
        resp_headers.insert(axum::http::HeaderName::from_static("x-history-epoch"), v);
    }
    (StatusCode::OK, resp_headers, Json(out)).into_response()
}

async fn manage_version_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, entry)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let label = body.get("label").and_then(Value::as_str);
    let trashed = body.get("trashed").and_then(Value::as_bool);
    match state.db.update_version_entry_status(id, entry, label, trashed) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "version entry not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ---------------------------------------------------------------------------
// Comments, Suggestions, Synced Blocks
// ---------------------------------------------------------------------------

async fn list_doc_comments(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.doc_contents.iter().find(|c| c.doc_id == id) {
        Some(c) => Json(json!({ "comments": c.comments })).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "doc not found"),
    }
}

#[derive(Deserialize)]
struct AddCommentBody {
    body: String,
}

async fn add_doc_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<AddCommentBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let cid = guard.alloc_id();
    let now = chrono::Local::now().format("%H:%M").to_string();
    let Some(c) = guard.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "doc not found");
    };
    let comment = DocComment {
        id: cid,
        author_name: ctx.user.name,
        body: req.body,
        created_at: now,
    };
    c.comments.push(comment.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(comment)).into_response()
}

async fn patch_doc_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, cid)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let new_body = body.get("body").and_then(Value::as_str);
    let resolved = body.get("resolved").and_then(Value::as_bool);
    if let Some(nb) = new_body {
        let mut guard = state.inner.write().await;
        if let Some(c) = guard.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == id) {
            if let Some(cm) = c.comments.iter_mut().find(|m| m.id == cid) {
                cm.body = nb.to_string();
            }
        }
        drop(guard);
        state.persist().await;
    }
    match state.db.patch_comment("doc", id, cid, new_body, resolved) {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "comment not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_doc_comment(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, cid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    {
        let mut guard = state.inner.write().await;
        if let Some(c) = guard.snapshot.doc_contents.iter_mut().find(|c| c.doc_id == id) {
            c.comments.retain(|m| m.id != cid);
        }
    }
    state.persist().await;
    let _ = state.db.delete_comment("doc", id, cid);
    StatusCode::NO_CONTENT.into_response()
}

async fn list_suggestions(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let items = state.db.list_suggestions(id).unwrap_or_default();
    Json(json!({ "suggestions": items })).into_response()
}

async fn create_suggestion(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let now = chrono::Utc::now().to_rfc3339();
    let s = DocSuggestion {
        id: state.db.alloc_id().unwrap_or(1),
        doc_id: id,
        author_name: ctx.user.name,
        block_id: body
            .get("blockId")
            .and_then(Value::as_str)
            .unwrap_or("b1")
            .to_string(),
        original_text: body
            .get("originalText")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        suggested_text: body
            .get("suggestedText")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        note: body
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        status: "pending".to_string(),
        created_at: now.clone(),
        updated_at: now,
    };
    if let Err(e) = state.db.create_suggestion(&s) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (StatusCode::CREATED, Json(s)).into_response()
}

async fn patch_suggestion(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, sid)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    match state
        .db
        .update_suggestion(id, sid, body.get("note").and_then(Value::as_str), None)
    {
        Ok(Some(s)) => Json(s).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "suggestion not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn resolve_suggestion_inner(
    state: AppState,
    headers: HeaderMap,
    id: u64,
    sid: u64,
    status: &str,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    match state.db.update_suggestion(id, sid, None, Some(status)) {
        Ok(Some(s)) => {
            if status == "accepted" && !s.original_text.is_empty() {
                let edited = state
                    .collab_hub
                    .edit_doc_markdown(id, ctx.user.id, &state.db, &state.inner, |c| {
                        if c.markdown.contains(&s.original_text) {
                            Ok(c.markdown.replacen(&s.original_text, &s.suggested_text, 1))
                        } else {
                            Err(())
                        }
                    })
                    .await;
                if let Err(EditError::Failed(e)) = edited {
                    return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
                }
            }
            Json(s).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "suggestion not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn accept_suggestion(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, sid)): AxumPath<(u64, u64)>) -> Response {
    resolve_suggestion_inner(state, headers, id, sid, "accepted").await
}
async fn reject_suggestion(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, sid)): AxumPath<(u64, u64)>) -> Response {
    resolve_suggestion_inner(state, headers, id, sid, "rejected").await
}
async fn withdraw_suggestion(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, sid)): AxumPath<(u64, u64)>) -> Response {
    resolve_suggestion_inner(state, headers, id, sid, "withdrawn").await
}

async fn create_synced_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let blk = SyncedBlock {
        id: body
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("sb_{}", Uuid::new_v4().simple())),
        doc_id: id,
        title: body
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("同步块")
            .to_string(),
        markdown: body
            .get("markdown")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        revision: 1,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = state.db.save_synced_block(&blk);
    (StatusCode::CREATED, Json(blk)).into_response()
}

async fn get_synced_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    match state.db.get_synced_block(&sid) {
        Ok(Some(b)) => Json(b).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "synced block not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_synced_block(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sid): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let Some(mut blk) = state.db.get_synced_block(&sid).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "synced block not found");
    };
    if let Some(t) = body.get("title").and_then(Value::as_str) {
        blk.title = t.to_string();
    }
    if let Some(m) = body.get("markdown").and_then(Value::as_str) {
        blk.markdown = m.to_string();
    }
    blk.revision += 1;
    blk.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = state.db.save_synced_block(&blk);
    Json(blk).into_response()
}

// ---------------------------------------------------------------------------
// Attachments & Full-Text Search
// ---------------------------------------------------------------------------

fn parse_multipart_single_file(content_type: &str, body: &[u8]) -> Option<(String, String, Vec<u8>)> {
    let boundary_key = "boundary=";
    let b_pos = content_type.find(boundary_key)?;
    let boundary_raw = content_type[b_pos + boundary_key.len()..]
        .split(';')
        .next()?
        .trim()
        .trim_matches('"');
    let delim = format!("--{boundary_raw}");
    let delim_bytes = delim.as_bytes();
    let start = body
        .windows(delim_bytes.len())
        .position(|w| w == delim_bytes)?
        + delim_bytes.len();
    let rest = &body[start..];
    let rest = rest.strip_prefix(b"\r\n").or_else(|| rest.strip_prefix(b"\n"))?;
    let header_end = rest
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|p| (p, 4))
        .or_else(|| rest.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2)))?;
    let header_str = String::from_utf8_lossy(&rest[..header_end.0]);
    let mut filename = "attachment.bin".to_string();
    let mut mime = "application/octet-stream".to_string();
    for line in header_str.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("content-disposition:") {
            if let Some(fn_pos) = line.find("filename=\"") {
                let sub = &line[fn_pos + 10..];
                if let Some(end_q) = sub.find('"') {
                    filename = sub[..end_q].to_string();
                }
            }
        } else if lower.starts_with("content-type:") {
            mime = line.split_once(':')?.1.trim().to_string();
        }
    }
    let data_start = header_end.0 + header_end.1;
    let payload_slice = &rest[data_start..];
    let end_marker = format!("\r\n--{boundary_raw}");
    let end_pos = payload_slice
        .windows(end_marker.len())
        .position(|w| w == end_marker.as_bytes())
        .or_else(|| {
            let alt = format!("\n--{boundary_raw}");
            payload_slice
                .windows(alt.len())
                .position(|w| w == alt.as_bytes())
        })
        .unwrap_or(payload_slice.len());
    Some((filename, mime, payload_slice[..end_pos].to_vec()))
}

async fn upload_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let ws_id = {
        let guard = state.inner.read().await;
        guard
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.workspace_id)
            .unwrap_or(1)
    };
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream");
    let (filename, mime, file_bytes) = if ct.to_ascii_lowercase().contains("multipart/form-data") {
        match parse_multipart_single_file(ct, &body) {
            Some(parsed) => parsed,
            None => return err_resp(StatusCode::BAD_REQUEST, "invalid multipart upload"),
        }
    } else {
        let fname = headers
            .get("x-filename")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("upload.bin")
            .to_string();
        (fname, ct.to_string(), body.to_vec())
    };

    if file_bytes.len() > MAX_ATTACHMENT_BYTES {
        return err_resp(StatusCode::PAYLOAD_TOO_LARGE, "file exceeds 20 MiB limit");
    }
    let used = state.db.workspace_storage_used(ws_id).unwrap_or(0);
    let quota = state
        .db
        .workspace_storage_quota(ws_id)
        .unwrap_or(crate::db::DEFAULT_STORAGE_QUOTA_BYTES);
    if used + (file_bytes.len() as u64) > quota {
        return err_resp(StatusCode::PAYLOAD_TOO_LARGE, "workspace storage quota exceeded");
    }

    let extracted = extract_text_for_index(&filename, &mime, &file_bytes);
    let blob_key = match state.db.make_blob_key(id, &filename) {
        Ok(k) => k,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if let Err(e) = state.blob_store.put_blob(&blob_key, &file_bytes).await {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let sum = sha256_hex(&file_bytes);
    match state.db.save_attachment_record(
        id,
        ws_id,
        &filename,
        &mime,
        file_bytes.len() as u64,
        &blob_key,
        &sum,
        extracted,
    ) {
        Ok(stored) => {
            let mut guard = state.inner.write().await;
            guard.snapshot.attachments.push(stored.meta.clone());
            (StatusCode::CREATED, Json(stored.meta)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let Some(att) = state.db.get_attachment(id).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "file not found");
    };
    match state.blob_store.get_blob(&att.blob_key).await {
        Ok(Some(bytes)) => ([(header::CONTENT_TYPE, att.meta.mime)], bytes).into_response(),
        _ => err_resp(StatusCode::NOT_FOUND, "blob missing"),
    }
}

async fn delete_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    match state.db.delete_attachment_record(id) {
        Ok(Some(blob_key)) => {
            let _ = state.blob_store.delete_blob(&blob_key).await;
            let mut guard = state.inner.write().await;
            guard.snapshot.attachments.retain(|a| a.id != id);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "file not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}

async fn search_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SearchQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let q = query.q.trim().to_ascii_lowercase();
    let att_hits = if q.is_empty() {
        Vec::new()
    } else {
        state.db.search_attachments(&q).unwrap_or_default()
    };
    let att_doc_ids: Vec<u64> = att_hits.iter().map(|(did, _, _)| *did).collect();

    let guard = state.inner.read().await;
    let docs: Vec<&DocMeta> = if q.is_empty() {
        guard.snapshot.docs.iter().filter(|d| !d.trashed).collect()
    } else {
        guard
            .snapshot
            .docs
            .iter()
            .filter(|d| {
                !d.trashed
                    && (d.title.to_ascii_lowercase().contains(&q)
                        || att_doc_ids.contains(&d.id)
                        || guard
                            .snapshot
                            .doc_contents
                            .iter()
                            .find(|c| c.doc_id == d.id)
                            .is_some_and(|c| c.markdown.to_ascii_lowercase().contains(&q)))
            })
            .collect()
    };
    let attachments: Vec<Value> = att_hits
        .into_iter()
        .map(|(doc_id, name, txt)| {
            let snippet: String = txt.chars().take(180).collect();
            json!({ "docId": doc_id, "name": name, "snippet": snippet })
        })
        .collect();
    let design_hits: Vec<Value> = state
        .db
        .search_designs(&q)
        .unwrap_or_default()
        .into_iter()
        .map(|(summary, text_index)| {
            let snippet: String = text_index.chars().take(180).collect();
            json!({
                "id": summary.id,
                "workspaceId": summary.workspace_id,
                "title": summary.title,
                "version": summary.version,
                "pageCount": summary.page_count,
                "nodeCount": summary.node_count,
                "updatedAt": summary.updated_at,
                "snippet": snippet,
            })
        })
        .collect();
    Json(json!({ "docs": docs, "attachments": attachments, "designs": design_hits })).into_response()
}

// ---------------------------------------------------------------------------
// Sheets
// ---------------------------------------------------------------------------

async fn get_sheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.sheets.iter().find(|s| s.doc_id == id) {
        Some(s) => Json(s).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "sheet not found"),
    }
}

async fn patch_sheet_cells(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<SheetCellsPatchRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    // Check everything first, so that a bad reference does not leave half a patch.
    let mut patches = Vec::with_capacity(req.cells.len());
    for patch in req.cells {
        let Some(cell) = parse_a1(&patch.a1) else {
            return err_resp(StatusCode::BAD_REQUEST, "invalid A1");
        };
        patches.push((cell, patch));
    }
    let out = {
        let mut guard = state.inner.write().await;
        let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "sheet not found");
        };
        let sheet_pos = wb
            .sheets
            .iter()
            .position(|w| w.id == req.sheet_id)
            // Without an ID the first worksheet is meant. An unknown ID must not
            // write into a worksheet the author never looked at.
            .unwrap_or(if req.sheet_id == 0 { 0 } else { usize::MAX });
        let Some(ws) = wb.sheets.get_mut(sheet_pos) else {
            return err_resp(StatusCode::NOT_FOUND, "worksheet not found");
        };
        let ws_id = ws.id;
        let mut coords = Vec::with_capacity(patches.len());
        for ((r, c), patch) in patches {
            ws.set_cell_raw(r, c, patch.raw);
            ws.rows = ws.rows.max(r + 1);
            ws.cols = ws.cols.max(c + 1);
            coords.push((r, c, patch.a1));
        }
        recalculate_worksheet(ws);
        wb.revision += 1;
        let deltas: Vec<CellDelta> = coords
            .into_iter()
            .map(|(r, c, a1)| {
                let cell = ws.get_cell(r, c);
                CellDelta {
                    sheet_id: ws_id,
                    row: r,
                    col: c,
                    a1,
                    raw: cell.map(|x| x.raw.clone()).unwrap_or_default(),
                    computed: cell.map(|x| x.computed.clone()).unwrap_or_default(),
                    author: Some(ctx.user.name.clone()),
                }
            })
            .collect();
        // Announced while the store is locked, so everybody sees writes to one cell
        // in the order the server applied them.
        state
            .collab_hub
            .notify_sheet_cells(id, wb.revision, ctx.user.id, ws_id, &deltas)
            .await;
        wb.clone()
    };
    state.persist().await;
    Json(out).into_response()
}

async fn create_worksheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "sheet not found");
    };
    let next_wid = wb.sheets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let title = body
        .get("title")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("Sheet{next_wid}"));
    wb.sheets.push(Worksheet {
        id: next_wid,
        title,
        rows: 10,
        cols: 6,
        cells: Vec::new(),
    });
    wb.revision += 1;
    let out = wb.clone();
    // An empty cell list tells everybody to reload the workbook.
    state
        .collab_hub
        .notify_sheet_cells(id, out.revision, ctx.user.id, next_wid, &[])
        .await;
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn patch_worksheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, wid)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PATCH").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "sheet not found");
    };
    let Some(ws) = wb.sheets.iter_mut().find(|w| w.id == wid) else {
        return err_resp(StatusCode::NOT_FOUND, "worksheet not found");
    };
    if let Some(t) = body.get("title").and_then(Value::as_str) {
        ws.title = t.to_string();
    }
    wb.revision += 1;
    let out = wb.clone();
    // An empty cell list tells everybody to reload the workbook.
    state
        .collab_hub
        .notify_sheet_cells(id, out.revision, ctx.user.id, wid, &[])
        .await;
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn delete_worksheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, wid)): AxumPath<(u64, u64)>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "sheet not found");
    };
    wb.sheets.retain(|w| w.id != wid);
    wb.revision += 1;
    let out = wb.clone();
    // An empty cell list tells everybody to reload the workbook.
    state
        .collab_hub
        .notify_sheet_cells(id, out.revision, ctx.user.id, wid, &[])
        .await;
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn export_sheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ExportQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(wb) = guard.snapshot.sheets.iter().find(|s| s.doc_id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "sheet not found");
    };
    drop(guard);
    match q.format.trim().to_ascii_lowercase().as_str() {
        "csv" => {
            let Some(ws) = wb.sheets.first() else {
                return ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], "").into_response();
            };
            let max_r = ws.cells.iter().map(|c| c.row + 1).max().unwrap_or(ws.rows);
            let max_c = ws.cells.iter().map(|c| c.col + 1).max().unwrap_or(ws.cols);
            let mut grid = vec![vec![String::new(); max_c]; max_r];
            for cell in &ws.cells {
                if cell.row < max_r && cell.col < max_c {
                    grid[cell.row][cell.col] = if cell.computed.is_empty() {
                        cell.raw.clone()
                    } else {
                        cell.computed.clone()
                    };
                }
            }
            let csv = format_csv(&grid);
            ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response()
        }
        _ => {
            let xwb = XlsxWorkbook {
                sheets: wb
                    .sheets
                    .iter()
                    .map(|ws| XlsxSheet {
                        name: ws.title.clone(),
                        cells: ws
                            .cells
                            .iter()
                            .map(|c| {
                                if c.raw.starts_with('=') {
                                    let cached = c
                                        .computed
                                        .parse::<f64>()
                                        .ok()
                                        .map(XlsxScalar::Number)
                                        .or_else(|| Some(XlsxScalar::String(c.computed.clone())));
                                    XlsxCell::formula(c.row as u32, c.col as u32, &c.raw, cached)
                                } else if let Ok(num) = c.raw.parse::<f64>() {
                                    XlsxCell::number(c.row as u32, c.col as u32, num)
                                } else {
                                    XlsxCell::string(c.row as u32, c.col as u32, &c.raw)
                                }
                            })
                            .collect(),
                        ..Default::default()
                    })
                    .collect(),
                defined_names: Vec::new(),
            };
            match write_xlsx(&xwb) {
                Ok(bytes) => (
                    [
                        (
                            header::CONTENT_TYPE,
                            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                        ),
                        (
                            header::CONTENT_DISPOSITION,
                            "attachment; filename=\"sheet.xlsx\"",
                        ),
                    ],
                    bytes,
                )
                    .into_response(),
                Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
            }
        }
    }
}

async fn import_sheet(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let imported_sheets: Vec<Worksheet> = if ct.contains("text/csv") {
        let rows = parse_csv(&String::from_utf8_lossy(&body));
        let mut ws = Worksheet {
            id: 1,
            title: "Imported".into(),
            rows: rows.len().max(1),
            cols: rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1),
            cells: Vec::new(),
        };
        for (r, row) in rows.iter().enumerate() {
            for (c, val) in row.iter().enumerate() {
                if !val.is_empty() {
                    ws.set_cell_raw(r, c, val.clone());
                }
            }
        }
        recalculate_worksheet(&mut ws);
        vec![ws]
    } else {
        let res = match read_xlsx(&body) {
            Ok(r) => r,
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, e.to_string()),
        };
        res.workbook
            .sheets
            .into_iter()
            .enumerate()
            .map(|(idx, xs)| {
                let mut ws = Worksheet {
                    id: (idx + 1) as u64,
                    title: xs.name,
                    rows: xs.cells.iter().map(|c| c.row as usize + 1).max().unwrap_or(1),
                    cols: xs.cells.iter().map(|c| c.col as usize + 1).max().unwrap_or(1),
                    cells: Vec::new(),
                };
                for c in xs.cells {
                    let raw = if let Some(f) = c.formula {
                        if f.starts_with('=') { f } else { format!("={f}") }
                    } else {
                        match c.value {
                            Some(XlsxScalar::Number(n)) => n.to_string(),
                            Some(XlsxScalar::String(s)) => s,
                            Some(XlsxScalar::Boolean(b)) => b.to_string(),
                            Some(XlsxScalar::Error(e)) => e.error,
                            None => String::new(),
                        }
                    };
                    if !raw.is_empty() {
                        ws.set_cell_raw(c.row as usize, c.col as usize, raw);
                    }
                }
                recalculate_worksheet(&mut ws);
                ws
            })
            .collect()
    };

    let out = {
        let mut guard = state.inner.write().await;
        let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "sheet not found");
        };
        if !imported_sheets.is_empty() {
            wb.sheets = imported_sheets;
        }
        wb.revision += 1;
        wb.clone()
    };
    state.persist().await;
    state
        .collab_hub
        .notify_sheet_cells(id, out.revision, ctx.user.id, 1, &[])
        .await;
    Json(out).into_response()
}

async fn list_sheet_comments(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "comments": state.db.list_comments("sheet", id).unwrap_or_default() })).into_response()
}
async fn add_sheet_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let text = body.get("body").and_then(Value::as_str).unwrap_or("");
    match state.db.add_comment("sheet", id, 0, &ctx.user.name, text) {
        Ok(c) => (StatusCode::CREATED, Json(c)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
async fn patch_sheet_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, cid)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    match state.db.patch_comment("sheet", id, cid, body.get("body").and_then(Value::as_str), body.get("resolved").and_then(Value::as_bool)) {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "comment not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
async fn delete_sheet_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, cid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_comment("sheet", id, cid);
    StatusCode::NO_CONTENT.into_response()
}

async fn list_sheet_versions(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("sheets", "doc_id", id, "versions_json").unwrap_or(json!([]));
    Json(json!({ "versions": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn create_sheet_version(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let snap = {
        let guard = state.inner.read().await;
        guard.snapshot.sheets.iter().find(|s| s.doc_id == id).cloned()
    };
    let Some(wb) = snap else {
        return err_resp(StatusCode::NOT_FOUND, "sheet not found");
    };
    let vid = state.db.alloc_id().unwrap_or(1);
    let mut versions = state.db.get_table_json_col("sheets", "doc_id", id, "versions_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let entry = json!({
        "id": vid,
        "title": body.get("title").and_then(Value::as_str).unwrap_or("Saved Version"),
        "authorName": ctx.user.name,
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "workbook": wb,
    });
    versions.insert(0, entry.clone());
    let _ = state.db.set_table_json_col("sheets", "doc_id", id, "versions_json", &Value::Array(versions));
    (StatusCode::CREATED, Json(entry)).into_response()
}
async fn restore_sheet_version(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let versions = state.db.get_table_json_col("sheets", "doc_id", id, "versions_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let Some(found) = versions.into_iter().find(|v| v.get("id").and_then(Value::as_u64) == Some(vid)) else {
        return err_resp(StatusCode::NOT_FOUND, "sheet version not found");
    };
    let Ok(restored_wb) = serde_json::from_value::<SheetWorkbook>(found["workbook"].clone()) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "invalid snapshot");
    };
    let mut guard = state.inner.write().await;
    if let Some(wb) = guard.snapshot.sheets.iter_mut().find(|s| s.doc_id == id) {
        *wb = restored_wb.clone();
        wb.revision += 1;
    }
    drop(guard);
    state.persist().await;
    Json(restored_wb).into_response()
}
async fn get_sheet_defined_names(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("sheets", "doc_id", id, "defined_names_json").unwrap_or(json!([]));
    Json(json!({ "definedNames": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn put_sheet_defined_names(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let names = body.get("definedNames").cloned().unwrap_or(body);
    let _ = state.db.set_table_json_col("sheets", "doc_id", id, "defined_names_json", &names);
    Json(json!({ "definedNames": names })).into_response()
}

// ---------------------------------------------------------------------------
// Bases
// ---------------------------------------------------------------------------

async fn create_base(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let title = body.get("name").or_else(|| body.get("title")).and_then(Value::as_str).unwrap_or("多维表格").to_string();
    create_doc(
        State(state),
        headers,
        Json(CreateDocRequest {
            title,
            kind: "base".into(),
            parent_id: body.get("parentId").and_then(Value::as_u64),
        }),
    )
    .await
}

async fn get_base(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.bases.iter().find(|b| b.doc_id == id) {
        Some(b) => Json(b).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "base not found"),
    }
}

async fn create_base_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<CreateBaseRecordRequest>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let out = {
        let mut guard = state.inner.write().await;
        let rid = guard.alloc_id();
        let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "base not found");
        };
        table.records.push(BaseRecord {
            id: rid,
            title: req.title,
            owner: req.owner,
            status: req.status,
            priority: req.priority,
            estimate_days: 2,
            progress: req.progress.min(100),
            due_date: req.due_date,
            done: req.status == BaseStatus::Done,
            module_tag: req.module_tag,
        });
        table.revision += 1;
        table.clone()
    };
    state.persist().await;
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn patch_base_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, rid)): AxumPath<(u64, u64)>,
    Json(req): Json<PatchBaseRecordRequest>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let out = {
        let mut guard = state.inner.write().await;
        let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "base not found");
        };
        let Some(rec) = table.records.iter_mut().find(|r| r.id == rid) else {
            return err_resp(StatusCode::NOT_FOUND, "record not found");
        };
        if let Some(status) = req.status {
            rec.status = status;
            rec.done = status == BaseStatus::Done;
        }
        if let Some(progress) = req.progress {
            rec.progress = progress.min(100);
        }
        if let Some(done) = req.done {
            rec.done = done;
            if done {
                rec.status = BaseStatus::Done;
                rec.progress = 100;
            }
        }
        if let Some(title) = req.title {
            rec.title = title;
        }
        table.revision += 1;
        table.clone()
    };
    state.persist().await;
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    Json(out).into_response()
}

async fn delete_base_record(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, rid)): AxumPath<(u64, u64)>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let out = {
        let mut guard = state.inner.write().await;
        let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "base not found");
        };
        table.records.retain(|r| r.id != rid);
        table.revision += 1;
        table.clone()
    };
    state.persist().await;
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    Json(out).into_response()
}

async fn move_kanban_card(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath((id, rid)): AxumPath<(u64, u64)>,
    Json(body): Json<Value>,
) -> Response {
    let status: Option<BaseStatus> = body
        .get("status")
        .or_else(|| body.get("targetColumn"))
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    patch_base_record(
        State(state),
        headers,
        AxumPath((id, rid)),
        Json(PatchBaseRecordRequest {
            status,
            progress: None,
            done: None,
            title: None,
        }),
    )
    .await
}

async fn list_base_fields(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("bases", "doc_id", id, "fields_json").unwrap_or(json!([]));
    Json(json!({ "fields": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn add_base_field(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(mut body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let fid = state.db.alloc_id().unwrap_or(1);
    if let Some(obj) = body.as_object_mut() {
        obj.insert("id".into(), json!(fid));
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "fields_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.push(body.clone());
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "fields_json", &Value::Array(arr));
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    (StatusCode::CREATED, Json(body)).into_response()
}
async fn patch_base_field(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, fid)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "fields_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    if let Some(f) = arr.iter_mut().find(|v| v.get("id").and_then(Value::as_u64) == Some(fid)) {
        if let (Some(dst), Some(src)) = (f.as_object_mut(), body.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "fields_json", &Value::Array(arr.clone()));
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    Json(json!({ "fields": arr })).into_response()
}
async fn delete_base_field(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, fid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "fields_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.retain(|v| v.get("id").and_then(Value::as_u64) != Some(fid));
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "fields_json", &Value::Array(arr));
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    StatusCode::NO_CONTENT.into_response()
}

async fn list_base_views(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("bases", "doc_id", id, "views_json").unwrap_or(json!([]));
    Json(json!({ "views": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn add_base_view(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(mut body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let vid = state.db.alloc_id().unwrap_or(1);
    if let Some(obj) = body.as_object_mut() {
        obj.insert("id".into(), json!(vid));
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "views_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.push(body.clone());
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "views_json", &Value::Array(arr));
    (StatusCode::CREATED, Json(body)).into_response()
}
async fn patch_base_view(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "views_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    if let Some(f) = arr.iter_mut().find(|v| v.get("id").and_then(Value::as_u64) == Some(vid)) {
        if let (Some(dst), Some(src)) = (f.as_object_mut(), body.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "views_json", &Value::Array(arr.clone()));
    Json(json!({ "views": arr })).into_response()
}
async fn delete_base_view(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "views_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.retain(|v| v.get("id").and_then(Value::as_u64) != Some(vid));
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "views_json", &Value::Array(arr));
    StatusCode::NO_CONTENT.into_response()
}

async fn get_public_form_status(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let forms = state.db.get_table_json_col("bases", "doc_id", id, "forms_json").unwrap_or(json!({}));
    let info = forms.get(vid.to_string()).cloned().unwrap_or(json!({ "enabled": false }));
    Json(info).into_response()
}
async fn publish_public_form(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let token = Uuid::new_v4().simple().to_string();
    let mut forms = state.db.get_table_json_col("bases", "doc_id", id, "forms_json").ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let entry = json!({ "enabled": true, "token": token, "baseId": id, "viewId": vid });
    forms.insert(vid.to_string(), entry.clone());
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "forms_json", &Value::Object(forms));
    let _ = state.db.set_meta(&format!("form_tok_{token}"), &json!({ "baseId": id, "viewId": vid }).to_string());
    Json(entry).into_response()
}
async fn close_public_form(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let mut forms = state.db.get_table_json_col("bases", "doc_id", id, "forms_json").ok().and_then(|v| v.as_object().cloned()).unwrap_or_default();
    forms.insert(vid.to_string(), json!({ "enabled": false }));
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "forms_json", &Value::Object(forms));
    StatusCode::NO_CONTENT.into_response()
}
async fn get_public_form(State(state): State<AppState>, AxumPath(token): AxumPath<String>) -> Response {
    let Some(raw) = state.db.get_meta(&format!("form_tok_{token}")).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "form not found");
    };
    let val: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    let base_id = val.get("baseId").and_then(Value::as_u64).unwrap_or(0);
    let guard = state.inner.read().await;
    let base = guard.snapshot.bases.iter().find(|b| b.doc_id == base_id).cloned();
    Json(json!({ "token": token, "base": base })).into_response()
}
async fn submit_public_form(State(state): State<AppState>, AxumPath(token): AxumPath<String>, Json(body): Json<Value>) -> Response {
    let Some(raw) = state.db.get_meta(&format!("form_tok_{token}")).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "form not found");
    };
    let val: Value = serde_json::from_str(&raw).unwrap_or(json!({}));
    let base_id = val.get("baseId").and_then(Value::as_u64).unwrap_or(0);
    let out = {
        let mut guard = state.inner.write().await;
        let rid = guard.alloc_id();
        let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == base_id) else {
            return err_resp(StatusCode::NOT_FOUND, "base not found");
        };
        let rec = BaseRecord {
            id: rid,
            title: body.get("title").and_then(Value::as_str).unwrap_or("表单提交").to_string(),
            owner: body.get("owner").and_then(Value::as_str).unwrap_or("匿名访客").to_string(),
            status: BaseStatus::Todo,
            priority: body.get("priority").and_then(Value::as_str).unwrap_or("P1").to_string(),
            estimate_days: 1,
            progress: 0,
            due_date: body.get("dueDate").and_then(Value::as_str).unwrap_or("").to_string(),
            done: false,
            module_tag: "Form".to_string(),
        };
        table.records.push(rec.clone());
        table.revision += 1;
        rec
    };
    state.persist().await;
    state.collab_hub.notify_base_changed(base_id, Some(base_id)).await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn list_base_dashboards(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("bases", "doc_id", id, "dashboards_json").unwrap_or(json!([]));
    Json(json!({ "dashboards": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn create_base_dashboard(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(mut body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let did = state.db.alloc_id().unwrap_or(1);
    if let Some(obj) = body.as_object_mut() {
        obj.insert("id".into(), json!(did));
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "dashboards_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.push(body.clone());
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "dashboards_json", &Value::Array(arr));
    (StatusCode::CREATED, Json(body)).into_response()
}
async fn patch_base_dashboard(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, did)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "dashboards_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    if let Some(d) = arr.iter_mut().find(|v| v.get("id").and_then(Value::as_u64) == Some(did)) {
        if let (Some(dst), Some(src)) = (d.as_object_mut(), body.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "dashboards_json", &Value::Array(arr.clone()));
    Json(json!({ "dashboards": arr })).into_response()
}
async fn delete_base_dashboard(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, did)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let mut arr = state.db.get_table_json_col("bases", "doc_id", id, "dashboards_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    arr.retain(|v| v.get("id").and_then(Value::as_u64) != Some(did));
    let _ = state.db.set_table_json_col("bases", "doc_id", id, "dashboards_json", &Value::Array(arr));
    StatusCode::NO_CONTENT.into_response()
}

async fn query_base(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(table) = guard.snapshot.bases.iter().find(|b| b.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "base not found");
    };
    let q = body
        .get("q")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let status_filter = body.get("status").and_then(Value::as_str);
    let owner_filter = body.get("owner").and_then(Value::as_str);
    let priority_filter = body.get("priority").and_then(Value::as_str);

    let records: Vec<BaseRecord> = table
        .records
        .iter()
        .filter(|r| {
            (q.is_empty()
                || r.title.to_ascii_lowercase().contains(&q)
                || r.module_tag.to_ascii_lowercase().contains(&q))
                && status_filter.is_none_or(|s| r.status.label() == s)
                && owner_filter.is_none_or(|o| r.owner == o)
                && priority_filter.is_none_or(|p| r.priority == p)
        })
        .cloned()
        .collect();
    Json(json!({ "records": records, "total": records.len(), "revision": table.revision })).into_response()
}

async fn export_base_csv(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(table) = guard.snapshot.bases.iter().find(|b| b.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "base not found");
    };
    let mut rows = vec![vec![
        "id".to_string(),
        "title".to_string(),
        "owner".to_string(),
        "status".to_string(),
        "priority".to_string(),
        "progress".to_string(),
        "dueDate".to_string(),
        "moduleTag".to_string(),
    ]];
    for r in &table.records {
        rows.push(vec![
            r.id.to_string(),
            r.title.clone(),
            r.owner.clone(),
            r.status.label().to_string(),
            r.priority.clone(),
            r.progress.to_string(),
            r.due_date.clone(),
            r.module_tag.clone(),
        ]);
    }
    let csv = format_csv(&rows);
    ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response()
}

async fn import_base_csv(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let csv_text = if let Ok(v) = serde_json::from_slice::<Value>(&body) {
        v.get("csv").and_then(Value::as_str).unwrap_or("").to_string()
    } else {
        String::from_utf8_lossy(&body).to_string()
    };
    let rows = parse_csv(&csv_text);
    if rows.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "empty CSV");
    }
    let start_idx = if rows[0].first().is_some_and(|h| h.eq_ignore_ascii_case("title") || h == "标题" || h.eq_ignore_ascii_case("id")) {
        1
    } else {
        0
    };
    let out = {
        let mut guard = state.inner.write().await;
        let mut new_records = Vec::new();
        for row in rows.iter().skip(start_idx) {
            if row.is_empty() || row.iter().all(|c| c.trim().is_empty()) {
                continue;
            }
            let rid = guard.alloc_id();
            let has_id_col = rows[0].first().is_some_and(|h| h.eq_ignore_ascii_case("id"));
            let off = usize::from(has_id_col);
            let title = row.get(off).cloned().unwrap_or_else(|| "导入记录".into());
            let owner = row.get(off + 1).cloned().unwrap_or_else(|| "Kay".into());
            let status_str = row.get(off + 2).map(String::as_str).unwrap_or("待办");
            let status = match status_str {
                "进行中" => BaseStatus::InProgress,
                "评审中" => BaseStatus::Review,
                "已完成" => BaseStatus::Done,
                _ => BaseStatus::Todo,
            };
            let priority = row.get(off + 3).cloned().unwrap_or_else(|| "P1".into());
            let progress = row.get(off + 4).and_then(|s| s.parse::<u8>().ok()).unwrap_or(0).min(100);
            let due_date = row.get(off + 5).cloned().unwrap_or_default();
            let module_tag = row.get(off + 6).cloned().unwrap_or_else(|| "CSV".into());
            new_records.push(BaseRecord {
                id: rid,
                title,
                owner,
                status,
                priority,
                estimate_days: 1,
                progress,
                due_date,
                done: status == BaseStatus::Done,
                module_tag,
            });
        }
        let Some(table) = guard.snapshot.bases.iter_mut().find(|b| b.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "base not found");
        };
        table.records.extend(new_records);
        table.revision += 1;
        table.clone()
    };
    state.persist().await;
    state.collab_hub.notify_base_changed(id, Some(id)).await;
    Json(out).into_response()
}

// ---------------------------------------------------------------------------
// Slides
// ---------------------------------------------------------------------------

async fn get_slides(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.slides.iter().find(|s| s.doc_id == id) {
        Some(s) => Json(s).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "slides not found"),
    }
}

async fn list_slide_pages(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.slides.iter().find(|s| s.doc_id == id) {
        Some(s) => Json(json!({ "pages": s.pages })).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "slides not found"),
    }
}

#[derive(Deserialize)]
struct AddSlidePageBody {
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    bullets: Vec<String>,
}

async fn add_slide_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<AddSlidePageBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let out = {
        let mut guard = state.inner.write().await;
        let pid = guard.alloc_id();
        let Some(deck) = guard.snapshot.slides.iter_mut().find(|s| s.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "slides not found");
        };
        deck.pages.push(SlidePage {
            id: pid,
            title: req.title,
            subtitle: req.subtitle,
            bullets: req.bullets,
            accent_hex: "#1456F0".to_string(),
            notes: String::new(),
            elements: Vec::new(),
        });
        deck.revision += 1;
        deck.clone()
    };
    state.persist().await;
    state
        .collab_hub
        .notify_slides_revision(id, out.revision, ctx.user.id)
        .await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn patch_slide_page_inner(
    state: AppState,
    headers: HeaderMap,
    deck_filter: Option<u64>,
    pid: u64,
    body: Value,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PATCH").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (out, deck_id) = {
        let mut guard = state.inner.write().await;
        let mut found = None;
        for deck in &mut guard.snapshot.slides {
            if deck_filter.is_some_and(|id| deck.doc_id != id) {
                continue;
            }
            if let Some(page) = deck.pages.iter_mut().find(|p| p.id == pid) {
                if let Some(t) = body.get("title").and_then(Value::as_str) {
                    page.title = t.to_string();
                }
                if let Some(st) = body.get("subtitle").and_then(Value::as_str) {
                    page.subtitle = st.to_string();
                }
                if let Some(n) = body.get("notes").and_then(Value::as_str) {
                    page.notes = n.to_string();
                }
                if let Some(ax) = body.get("accentHex").and_then(Value::as_str) {
                    page.accent_hex = ax.to_string();
                }
                if let Some(b) = body.get("bullets").and_then(Value::as_array) {
                    page.bullets = b.iter().filter_map(Value::as_str).map(str::to_string).collect();
                }
                deck.revision += 1;
                found = Some((deck.clone(), deck.doc_id));
                break;
            }
        }
        let Some(res) = found else {
            return err_resp(StatusCode::NOT_FOUND, "slide page not found");
        };
        res
    };
    state.persist().await;
    state
        .collab_hub
        .notify_slides_revision(deck_id, out.revision, ctx.user.id)
        .await;
    Json(out).into_response()
}

async fn patch_slide_page(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, pid)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    patch_slide_page_inner(state, headers, Some(id), pid, body).await
}
async fn patch_slide_page_flat(State(state): State<AppState>, headers: HeaderMap, AxumPath(pid): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    patch_slide_page_inner(state, headers, None, pid, body).await
}

async fn delete_slide_page_inner(state: AppState, headers: HeaderMap, deck_filter: Option<u64>, pid: u64) -> Response {
    let ctx = match require_auth(&state, &headers, "DELETE").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let (out, deck_id) = {
        let mut guard = state.inner.write().await;
        let mut found = None;
        for deck in &mut guard.snapshot.slides {
            if deck_filter.is_some_and(|id| deck.doc_id != id) {
                continue;
            }
            let before = deck.pages.len();
            deck.pages.retain(|p| p.id != pid);
            if deck.pages.len() != before {
                deck.revision += 1;
                found = Some((deck.clone(), deck.doc_id));
                break;
            }
        }
        let Some(res) = found else {
            return err_resp(StatusCode::NOT_FOUND, "slide page not found");
        };
        res
    };
    state.persist().await;
    state
        .collab_hub
        .notify_slides_revision(deck_id, out.revision, ctx.user.id)
        .await;
    Json(out).into_response()
}

async fn delete_slide_page(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, pid)): AxumPath<(u64, u64)>) -> Response {
    delete_slide_page_inner(state, headers, Some(id), pid).await
}
async fn delete_slide_page_flat(State(state): State<AppState>, headers: HeaderMap, AxumPath(pid): AxumPath<u64>) -> Response {
    delete_slide_page_inner(state, headers, None, pid).await
}

/// Arranges the pages named in `order` accordingly. Pages the author did not know
/// about, for example because somebody just added them, stay behind the page they
/// followed before.
fn reorder_pages(pages: &mut Vec<SlidePage>, order: &[u64]) {
    let mut followers: HashMap<Option<u64>, Vec<SlidePage>> = HashMap::new();
    let mut listed: HashMap<u64, SlidePage> = HashMap::new();
    let mut anchor = None;
    for page in pages.drain(..) {
        if order.contains(&page.id) {
            anchor = Some(page.id);
            listed.insert(page.id, page);
        } else {
            followers.entry(anchor).or_default().push(page);
        }
    }
    pages.extend(followers.remove(&None).unwrap_or_default());
    for id in order {
        if let Some(page) = listed.remove(id) {
            pages.push(page);
            pages.extend(followers.remove(&Some(*id)).unwrap_or_default());
        }
    }
}

async fn reorder_slide_pages(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let order: Vec<u64> = body
        .get("pageIds")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    let out = {
        let mut guard = state.inner.write().await;
        let Some(deck) = guard.snapshot.slides.iter_mut().find(|s| s.doc_id == id) else {
            return err_resp(StatusCode::NOT_FOUND, "slides not found");
        };
        reorder_pages(&mut deck.pages, &order);
        deck.revision += 1;
        deck.clone()
    };
    state.persist().await;
    state
        .collab_hub
        .notify_slides_revision(id, out.revision, ctx.user.id)
        .await;
    Json(out).into_response()
}

async fn export_slides(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ExportQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(deck) = guard.snapshot.slides.iter().find(|s| s.doc_id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "slides not found");
    };
    drop(guard);

    let pptx_pages: Vec<PptxSlide> = deck
        .pages
        .iter()
        .map(|p| PptxSlide {
            title: p.title.clone(),
            body: std::iter::once(p.subtitle.as_str())
                .filter(|s| !s.is_empty())
                .chain(p.bullets.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
            background: "#FFFFFF".into(),
            layout: SlideLayout::Default,
            notes: p.notes.clone(),
            hidden: false,
            shapes: Vec::new(),
        })
        .collect();

    match q.format.trim().to_ascii_lowercase().as_str() {
        "svg" => {
            let svgs = render_deck_svg(
                &pptx_pages,
                &SlideSvgOptions {
                    width: 1280,
                    height: 720,
                    theme: Default::default(),
                    media: BTreeMap::new(),
                },
            );
            let combined = svgs.join("\n");
            ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], combined).into_response()
        }
        _ => match export_slides_to_pptx(&pptx_pages) {
            Ok(bytes) => (
                [
                    (
                        header::CONTENT_TYPE,
                        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
                    ),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"slides.pptx\"",
                    ),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
    }
}

async fn list_slides_comments(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "comments": state.db.list_comments("slides", id).unwrap_or_default() })).into_response()
}
async fn add_slides_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let text = body.get("body").and_then(Value::as_str).unwrap_or("");
    let page_id = body.get("pageId").and_then(Value::as_u64).unwrap_or(0);
    match state.db.add_comment("slides", id, page_id, &ctx.user.name, text) {
        Ok(c) => (StatusCode::CREATED, Json(c)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
async fn patch_slides_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, cid)): AxumPath<(u64, u64)>, Json(body): Json<Value>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    match state.db.patch_comment("slides", id, cid, body.get("body").and_then(Value::as_str), body.get("resolved").and_then(Value::as_bool)) {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "comment not found"),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
async fn delete_slides_comment(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, cid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    let _ = state.db.delete_comment("slides", id, cid);
    StatusCode::NO_CONTENT.into_response()
}

async fn list_slides_versions(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let v = state.db.get_table_json_col("slides", "doc_id", id, "versions_json").unwrap_or(json!([]));
    Json(json!({ "versions": if v.is_array() { v } else { json!([]) } })).into_response()
}
async fn create_slides_version(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>, Json(body): Json<Value>) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let deck = {
        let guard = state.inner.read().await;
        guard.snapshot.slides.iter().find(|s| s.doc_id == id).cloned()
    };
    let Some(d) = deck else {
        return err_resp(StatusCode::NOT_FOUND, "slides not found");
    };
    let vid = state.db.alloc_id().unwrap_or(1);
    let mut versions = state.db.get_table_json_col("slides", "doc_id", id, "versions_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let entry = json!({
        "id": vid,
        "title": body.get("title").and_then(Value::as_str).unwrap_or("Saved Version"),
        "authorName": ctx.user.name,
        "createdAt": chrono::Utc::now().to_rfc3339(),
        "deck": d,
    });
    versions.insert(0, entry.clone());
    let _ = state.db.set_table_json_col("slides", "doc_id", id, "versions_json", &Value::Array(versions));
    (StatusCode::CREATED, Json(entry)).into_response()
}
async fn restore_slides_version(State(state): State<AppState>, headers: HeaderMap, AxumPath((id, vid)): AxumPath<(u64, u64)>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let versions = state.db.get_table_json_col("slides", "doc_id", id, "versions_json").ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let Some(found) = versions.into_iter().find(|v| v.get("id").and_then(Value::as_u64) == Some(vid)) else {
        return err_resp(StatusCode::NOT_FOUND, "slides version not found");
    };
    let Ok(restored) = serde_json::from_value::<SlideDeck>(found["deck"].clone()) else {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, "invalid snapshot");
    };
    let mut guard = state.inner.write().await;
    if let Some(d) = guard.snapshot.slides.iter_mut().find(|s| s.doc_id == id) {
        *d = restored.clone();
        d.revision += 1;
    }
    drop(guard);
    state.persist().await;
    Json(restored).into_response()
}

// ---------------------------------------------------------------------------
// Boards
// ---------------------------------------------------------------------------

async fn get_board(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    match guard.snapshot.boards.iter().find(|b| b.doc_id == id) {
        Some(b) => Json(b).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "board not found"),
    }
}

async fn add_board_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(node): Json<BoardNode>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(board) = guard.snapshot.boards.iter_mut().find(|b| b.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "board not found");
    };
    board.nodes.push(node);
    board.revision += 1;
    let out = board.clone();
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(out)).into_response()
}

async fn patch_board(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(board) = guard.snapshot.boards.iter_mut().find(|b| b.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "board not found");
    };
    if let Some(t) = body.get("title").and_then(Value::as_str) {
        board.title = t.to_string();
    }
    if let Some(nodes) = body.get("nodes").and_then(|v| serde_json::from_value::<Vec<BoardNode>>(v.clone()).ok()) {
        board.nodes = nodes;
    }
    if let Some(edges) = body.get("edges").and_then(|v| serde_json::from_value::<Vec<BoardEdge>>(v.clone()).ok()) {
        board.edges = edges;
    }
    board.revision += 1;
    let out = board.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn put_board(state: State<AppState>, headers: HeaderMap, id: AxumPath<u64>, body: Json<Value>) -> Response {
    patch_board(state, headers, id, body).await
}

fn board_to_flow_graph(board: &WhiteboardDoc) -> FlowGraph {
    FlowGraph {
        nodes: board
            .nodes
            .iter()
            .map(|n| FlowNode {
                id: n.id.clone(),
                x: n.x as f64,
                y: n.y as f64,
                w: n.w as f64,
                h: n.h as f64,
                shape: FlowShape::Rect,
                text: n.label.clone(),
                fill: Some(n.color_hex.clone()),
                ..Default::default()
            })
            .collect(),
        edges: board
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| FlowEdge {
                id: format!("e{i}"),
                from: e.from.clone(),
                to: e.to.clone(),
                label: if e.label.is_empty() {
                    None
                } else {
                    Some(e.label.clone())
                },
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

async fn export_board(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ExportQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(board) = guard.snapshot.boards.iter().find(|b| b.doc_id == id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "board not found");
    };
    drop(guard);
    let fg = board_to_flow_graph(&board);
    match q.format.trim().to_ascii_lowercase().as_str() {
        "mermaid" => (
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            to_mermaid(&fg),
        )
            .into_response(),
        "xmind" => match export_mindmap_to_xmind(&fg) {
            Ok(bytes) => (
                [
                    (header::CONTENT_TYPE, "application/octet-stream"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"board.xmind\"",
                    ),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
        },
        _ => {
            let svg = render_board_svg(&fg, &BoardSvgOptions::default());
            ([(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], svg).into_response()
        }
    }
}

async fn import_board(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Bytes,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let fg = if body.starts_with(b"PK\x03\x04") {
        match parse_xmind_to_mindmap(&body, &XmindImportOptions::default()) {
            Ok(res) => FlowGraph {
                nodes: res
                    .mind
                    .iter()
                    .enumerate()
                    .map(|(i, m)| FlowNode {
                        id: m.id.clone(),
                        x: m.x.unwrap_or(100.0 + (i as f64) * 180.0),
                        y: m.y.unwrap_or(120.0 + ((i % 4) as f64) * 90.0),
                        w: 160.0,
                        h: 54.0,
                        shape: FlowShape::Rect,
                        text: m.text.clone(),
                        ..Default::default()
                    })
                    .collect(),
                edges: res
                    .mind
                    .iter()
                    .filter_map(|m| {
                        m.parent.as_ref().map(|p| FlowEdge {
                            id: format!("e_{}_{}", p, m.id),
                            from: p.clone(),
                            to: m.id.clone(),
                            ..Default::default()
                        })
                    })
                    .collect(),
                ..Default::default()
            },
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, e.to_string()),
        }
    } else {
        let code = if let Ok(v) = serde_json::from_slice::<Value>(&body) {
            v.get("mermaid")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        } else {
            String::from_utf8_lossy(&body).to_string()
        };
        from_mermaid(&code, &FromMermaidOptions::default())
    };
    let mut guard = state.inner.write().await;
    let Some(board) = guard.snapshot.boards.iter_mut().find(|b| b.doc_id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "board not found");
    };
    board.nodes = fg
        .nodes
        .into_iter()
        .map(|n| BoardNode {
            id: n.id,
            label: n.text,
            x: n.x as f32,
            y: n.y as f32,
            w: n.w as f32,
            h: n.h as f32,
            color_hex: n.fill.unwrap_or_else(|| "#1456F0".into()),
            kind: "node".into(),
        })
        .collect();
    board.edges = fg
        .edges
        .into_iter()
        .map(|e| BoardEdge {
            from: e.from,
            to: e.to,
            label: e.label.unwrap_or_default(),
        })
        .collect();
    board.revision += 1;
    let out = board.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

// ---------------------------------------------------------------------------
// Surveys
// ---------------------------------------------------------------------------

async fn get_survey(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    if let Ok(Some((s, token))) = state.db.get_survey(id) {
        return Json(json!({ "survey": s, "publicToken": token })).into_response();
    }
    let s = SurveyDoc {
        id,
        doc_id: id,
        title: "问卷调查".into(),
        description: String::new(),
        status: "open".into(),
        questions: Vec::new(),
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    let tok = Uuid::new_v4().simple().to_string();
    let _ = state.db.save_survey(&s, &tok);
    Json(json!({ "survey": s, "publicToken": tok })).into_response()
}

async fn save_survey(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(mut s): Json<SurveyDoc>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    s.id = id;
    s.doc_id = id;
    if s.status.is_empty() {
        s.status = "open".into();
    }
    s.updated_at = chrono::Utc::now().to_rfc3339();
    let token = state
        .db
        .get_survey(id)
        .ok()
        .flatten()
        .map(|(_, t)| t)
        .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
    let _ = state.db.save_survey(&s, &token);
    Json(json!({ "survey": s, "publicToken": token })).into_response()
}

async fn set_survey_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let Some((mut s, tok)) = state.db.get_survey(id).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "survey not found");
    };
    s.status = body
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("open")
        .to_string();
    s.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = state.db.save_survey(&s, &tok);
    Json(s).into_response()
}

async fn get_survey_stats(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let responses = state.db.list_survey_responses(id).unwrap_or_default();
    let total = responses.len() as u64;
    Json(SurveyStats {
        survey_id: id,
        total_responses: total,
        completion_rate: if total > 0 { 1.0 } else { 0.0 },
        question_stats: Vec::new(),
    })
    .into_response()
}

async fn get_public_survey(
    State(state): State<AppState>,
    AxumPath(token): AxumPath<String>,
) -> Response {
    match state.db.get_survey_by_token(&token) {
        Ok(Some(s)) => Json(s).into_response(),
        _ => err_resp(StatusCode::NOT_FOUND, "survey not found"),
    }
}

async fn submit_public_survey(
    State(state): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let Some(s) = state.db.get_survey_by_token(&token).ok().flatten() else {
        return err_resp(StatusCode::NOT_FOUND, "survey not found");
    };
    if s.status == "closed" {
        return err_resp(StatusCode::FORBIDDEN, "survey is closed");
    }
    let sub = SurveySubmission {
        id: state.db.alloc_id().unwrap_or(1),
        survey_id: s.id,
        respondent: body
            .get("respondent")
            .and_then(Value::as_str)
            .unwrap_or("匿名")
            .to_string(),
        answers: body.get("answers").cloned().unwrap_or(body),
        submitted_at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = state.db.add_survey_response(&sub);
    (StatusCode::CREATED, Json(sub)).into_response()
}

// ---------------------------------------------------------------------------
// Drive & Wiki Spaces
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveChildrenQuery {
    #[serde(default)]
    parent_id: Option<u64>,
}

async fn list_drive_children(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<DriveChildrenQuery>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let items: Vec<&DocMeta> = guard
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.parent_id == q.parent_id)
        .collect();
    Json(json!({ "items": items })).into_response()
}

async fn create_drive_folder(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    let title = body.get("title").or_else(|| body.get("name")).and_then(Value::as_str).unwrap_or("新建文件夹").to_string();
    create_doc(
        State(state),
        headers,
        Json(CreateDocRequest {
            title,
            kind: "folder".into(),
            parent_id: body.get("parentId").and_then(Value::as_u64),
        }),
    )
    .await
}

async fn create_drive_node(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<CreateDocRequest>) -> Response {
    create_doc(State(state), headers, Json(req)).await
}

async fn upload_drive_file(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    upload_file(State(state), headers, AxumPath(0), body).await
}

async fn move_drive_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let parent_id = body.get("parentId").and_then(Value::as_u64);
    let mut guard = state.inner.write().await;
    let Some(doc) = guard.snapshot.docs.iter_mut().find(|d| d.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "node not found");
    };
    doc.parent_id = parent_id;
    let out = doc.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn rename_drive_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let title = body.get("title").or_else(|| body.get("name")).and_then(Value::as_str).map(str::to_string);
    patch_doc(
        State(state),
        headers,
        AxumPath(id),
        Json(PatchDocBody {
            title,
            starred: None,
            pinned: None,
            icon: None,
            parent_id: None,
        }),
    )
    .await
}

async fn purge_drive_node(State(state): State<AppState>, headers: HeaderMap, AxumPath(id): AxumPath<u64>) -> Response {
    delete_doc(State(state), headers, AxumPath(id)).await
}

async fn list_wiki_spaces(State(state): State<AppState>, headers: HeaderMap, AxumPath(_ws_id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(json!({ "spaces": guard.snapshot.wiki_spaces })).into_response()
}
async fn list_wiki_spaces_default(State(state): State<AppState>, headers: HeaderMap) -> Response {
    list_wiki_spaces(State(state), headers, AxumPath(1)).await
}

async fn create_wiki_space(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(_ws_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let sp = WikiSpace {
        id,
        name: body
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("新知识库")
            .to_string(),
        description: body
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        doc_count: 0,
        member_count: 1,
        updated_at: chrono::Utc::now().format("%Y-%m-%d").to_string(),
    };
    guard.snapshot.wiki_spaces.push(sp.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(sp)).into_response()
}
async fn create_wiki_space_default(State(state): State<AppState>, headers: HeaderMap, body: Json<Value>) -> Response {
    create_wiki_space(State(state), headers, AxumPath(1), body).await
}

async fn get_wiki_space(State(state): State<AppState>, headers: HeaderMap, AxumPath(space_id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let Some(sp) = guard.snapshot.wiki_spaces.iter().find(|s| s.id == space_id).cloned() else {
        return err_resp(StatusCode::NOT_FOUND, "wiki space not found");
    };
    drop(guard);
    let nodes = state.db.get_table_json_col("wiki_spaces", "id", space_id, "nodes_json").unwrap_or(json!([]));
    let grants = state.db.list_wiki_grants(space_id).unwrap_or_default();
    Json(json!({ "space": sp, "nodes": nodes, "grants": grants })).into_response()
}

async fn patch_wiki_space(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(space_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PATCH").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let Some(sp) = guard.snapshot.wiki_spaces.iter_mut().find(|s| s.id == space_id) else {
        return err_resp(StatusCode::NOT_FOUND, "wiki space not found");
    };
    if let Some(n) = body.get("name").and_then(Value::as_str) {
        sp.name = n.to_string();
    }
    if let Some(d) = body.get("description").and_then(Value::as_str) {
        sp.description = d.to_string();
    }
    let out = sp.clone();
    drop(guard);
    state.persist().await;
    Json(out).into_response()
}

async fn delete_wiki_space(State(state): State<AppState>, headers: HeaderMap, AxumPath(space_id): AxumPath<u64>) -> Response {
    if let Err(r) = require_auth(&state, &headers, "DELETE").await {
        return r;
    }
    {
        let mut guard = state.inner.write().await;
        guard.snapshot.wiki_spaces.retain(|s| s.id != space_id);
    }
    let _ = state.db.delete_wiki_space(space_id);
    StatusCode::NO_CONTENT.into_response()
}

async fn put_wiki_grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(space_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "PUT").await {
        return r;
    }
    let subject_type = body.get("subjectType").and_then(Value::as_str).unwrap_or("user");
    let subject_id = body.get("subjectId").and_then(Value::as_u64).unwrap_or(1);
    let role = body.get("role").and_then(Value::as_str).unwrap_or("edit");
    let _ = state.db.set_wiki_grant(space_id, subject_type, subject_id, role);
    Json(json!({ "grants": state.db.list_wiki_grants(space_id).unwrap_or_default() })).into_response()
}

async fn add_wiki_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(space_id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    let title = body.get("title").and_then(Value::as_str).unwrap_or("知识库页面").to_string();
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or("doc").to_string();
    let doc_resp = create_doc(
        State(state.clone()),
        headers,
        Json(CreateDocRequest {
            title: title.clone(),
            kind,
            parent_id: body.get("parentId").and_then(Value::as_u64),
        }),
    )
    .await;
    if doc_resp.status() == StatusCode::CREATED {
        let mut nodes = state
            .db
            .get_table_json_col("wiki_spaces", "id", space_id, "nodes_json")
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let nid = state.db.alloc_id().unwrap_or(1);
        nodes.push(json!({ "id": nid, "title": title, "spaceId": space_id }));
        let _ = state
            .db
            .set_table_json_col("wiki_spaces", "id", space_id, "nodes_json", &Value::Array(nodes));
    }
    doc_resp
}

async fn move_wiki_node(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    body: Json<Value>,
) -> Response {
    move_drive_node(State(state), headers, AxumPath(id), body).await
}

// ---------------------------------------------------------------------------
// Channels, Messages, Notifications, AI, MCP, Backup
// ---------------------------------------------------------------------------

async fn list_channels(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(json!({ "channels": guard.snapshot.channels })).into_response()
}

#[derive(Deserialize)]
struct CreateChannelBody {
    name: String,
    topic: String,
}

async fn create_channel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateChannelBody>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    let id = guard.alloc_id();
    let ch = Channel {
        id,
        name: req.name,
        topic: req.topic,
        kind: ChannelKind::Group,
        unread: 0,
        member_count: 1,
        last_message_preview: "新会话已创建".to_string(),
        updated_at: chrono::Local::now().format("%H:%M").to_string(),
    };
    guard.snapshot.channels.push(ch.clone());
    drop(guard);
    state.persist().await;
    (StatusCode::CREATED, Json(ch)).into_response()
}

async fn list_messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    let messages: Vec<&ChatMessage> = guard
        .snapshot
        .messages
        .iter()
        .filter(|m| m.channel_id == id)
        .collect();
    Json(json!({ "messages": messages })).into_response()
}

async fn send_message(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(req): Json<SendMessageRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut guard = state.inner.write().await;
    let mid = guard.alloc_id();
    let now = chrono::Local::now().format("%H:%M").to_string();
    let Some(ch) = guard.snapshot.channels.iter_mut().find(|c| c.id == id) else {
        return err_resp(StatusCode::NOT_FOUND, "channel not found");
    };
    ch.last_message_preview = format!("{}: {}", ctx.user.name, req.content);
    ch.updated_at = now.clone();
    ch.unread = 0;
    let msg = ChatMessage {
        id: mid,
        channel_id: id,
        sender_id: ctx.user.id,
        sender_name: ctx.user.name,
        sender_initials: ctx.user.initials,
        content: req.content,
        created_at: now,
        linked_doc_id: req.linked_doc_id,
    };
    guard.snapshot.messages.push(msg.clone());
    drop(guard);
    state.persist().await;
    state
        .broadcast_room(&format!("channel:{id}"), json!({ "type": "message", "message": msg }))
        .await;
    (StatusCode::CREATED, Json(msg)).into_response()
}

async fn list_notifications(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(json!({ "notifications": guard.snapshot.notifications })).into_response()
}

async fn mark_notifications_read(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let mut guard = state.inner.write().await;
    for n in &mut guard.snapshot.notifications {
        n.read = true;
    }
    drop(guard);
    state.persist().await;
    StatusCode::NO_CONTENT.into_response()
}

async fn ask_workspace(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WorkspaceAskRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let mut local_res = {
        let guard = state.inner.read().await;
        ask_workspace_local(&guard.snapshot, &req.question)
    };
    designs::augment_rag_with_designs(
        &state,
        &req.question,
        &mut local_res.citations,
        &mut local_res.answer,
    );

    // Optional OpenAI/Anthropic proxy if user configured an API key
    if let Ok(cfg) = state.db.get_user_extra(ctx.user.id, "ai_settings_json") {
        if let Some(enc_key) = cfg.get("apiKeyEnc").and_then(Value::as_str) {
            if let Ok(raw_key) = unseal_secret(&state.db.server_key, enc_key) {
                let api_key = String::from_utf8_lossy(&raw_key).to_string();
                let base_url = cfg
                    .get("baseUrl")
                    .and_then(Value::as_str)
                    .unwrap_or("https://api.openai.com/v1")
                    .trim_end_matches('/');
                let model = cfg
                    .get("model")
                    .and_then(Value::as_str)
                    .unwrap_or("gpt-4o-mini");
                let prompt = format!(
                    "Workspace context:\n{}\n\nQuestion: {}",
                    local_res.answer, req.question
                );
                if let Ok(resp) = state
                    .http_client
                    .post(format!("{base_url}/chat/completions"))
                    .bearer_auth(&api_key)
                    .json(&json!({
                        "model": model,
                        "messages": [{ "role": "user", "content": prompt }],
                    }))
                    .send()
                    .await
                {
                    if let Ok(val) = resp.json::<Value>().await {
                        if let Some(content) = val
                            .pointer("/choices/0/message/content")
                            .and_then(Value::as_str)
                        {
                            return Json(WorkspaceAskResponse {
                                answer: content.to_string(),
                                citations: local_res.citations,
                                engine: format!("proxy:{model}"),
                            })
                            .into_response();
                        }
                    }
                }
            }
        }
    }

    Json(local_res).into_response()
}

async fn doc_ai_ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let prompt = body
        .get("question")
        .or_else(|| body.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or("总结文档");
    let guard = state.inner.read().await;
    let doc_title = guard
        .snapshot
        .docs
        .iter()
        .find(|d| d.id == id)
        .map(|d| d.title.clone())
        .unwrap_or_default();
    let res = ask_workspace_local(&guard.snapshot, &format!("{doc_title} {prompt}"));
    Json(res).into_response()
}

async fn list_ai_tools(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    Json(json!({ "tools": mcp::list_tools() })).into_response()
}

async fn call_ai_tool(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(name): AxumPath<String>,
    Json(args): Json<Value>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    match mcp::call_tool(&state, &name, &args).await {
        Ok(result) => Json(json!({ "ok": true, "result": result })).into_response(),
        Err((code, msg)) => (
            StatusCode::from_u16(code).unwrap_or(StatusCode::BAD_REQUEST),
            Json(json!({ "error": msg })),
        )
            .into_response(),
    }
}

async fn mcp_endpoint(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if mcp::agent_bearer(&headers).is_some() {
        return crate::agent_hub::call(State(state), headers, Json(body)).await;
    }
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    Json(mcp::handle_mcp_rpc(&state, body).await).into_response()
}

async fn http_export_backup(
    State(state): State<AppState>,
    ctx: InstanceAdmin,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    if let Some(Json(v)) = body {
        if let Some(out_path) = v.get("outPath").and_then(Value::as_str) {
            match export_backup(&state, Path::new(out_path)) {
                Ok(manifest) => {
                    record_audit(
                        &state,
                        1,
                        &ctx.user,
                        "backup.export",
                        "system",
                        out_path,
                        &format!("{} tables", manifest.tables.len()),
                        &client_ip(&headers),
                    )
                    .await;
                    return Json(manifest).into_response();
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        }
    }
    let tmp = std::env::temp_dir().join(format!("openlark-backup-{}.tar.gz", Uuid::new_v4()));
    match export_backup(&state, &tmp) {
        Ok(_) => {
            let bytes = std::fs::read(&tmp).unwrap_or_default();
            let _ = std::fs::remove_file(&tmp);
            (
                [
                    (header::CONTENT_TYPE, "application/gzip"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"openlark-backup.tar.gz\"",
                    ),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn http_restore_backup(
    State(state): State<AppState>,
    _admin: InstanceAdmin,
    body: Bytes,
) -> Response {
    if let Ok(v) = serde_json::from_slice::<Value>(&body) {
        if let Some(path_str) = v.get("archivePath").and_then(Value::as_str) {
            return match restore_backup(&state, Path::new(path_str)) {
                Ok(manifest) => Json(manifest).into_response(),
                Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
            };
        }
    }
    let tmp = std::env::temp_dir().join(format!("openlark-restore-{}.tar.gz", Uuid::new_v4()));
    if let Err(e) = std::fs::write(&tmp, &body) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let res = restore_backup(&state, &tmp);
    let _ = std::fs::remove_file(&tmp);
    match res {
        Ok(manifest) => Json(manifest).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

// ---------------------------------------------------------------------------
// 4 Live WebSocket Hubs + Legacy Room Sync
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SyncQuery {
    #[serde(default)]
    protocol: Option<String>,
}

async fn ws_doc_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SyncQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let allow_anon = state.inner.read().await.allow_anonymous_demo;
    let hub = state.collab_hub.clone();
    let db = state.db.clone();
    let store = state.inner.clone();
    let metrics = state.metrics.clone();
    ws.on_upgrade(move |socket| async move {
        hub.serve_doc_ws(
            socket,
            ctx.user.id,
            ctx.user.name,
            q.protocol,
            allow_anon,
            db,
            store,
            metrics,
        )
        .await;
    })
}

async fn ws_sheet_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    ws: WebSocketUpgrade,
) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let hub = state.collab_hub.clone();
    let metrics = state.metrics.clone();
    // An HTTP writer can run as soon as the client sees the 101. Register
    // before returning it so early revisions wait in this connection's queue.
    let (peer, rx) = hub.subscribe_sheet(id, ctx.user.id, ctx.user.name).await;
    let conn_id = peer.conn_id;
    let cleanup = hub.clone();
    ws.on_failed_upgrade(move |_| {
        tokio::spawn(async move { cleanup.leave_sheet(id, conn_id).await });
    })
    .on_upgrade(move |socket| async move {
        hub.serve_subscribed_sheet(socket, id, peer, rx, metrics).await;
    })
}

async fn ws_slides_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    ws: WebSocketUpgrade,
) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let hub = state.collab_hub.clone();
    let metrics = state.metrics.clone();
    ws.on_upgrade(move |socket| async move {
        hub.serve_slides_ws(socket, id, ctx.user.id, ctx.user.name, metrics)
            .await;
    })
}

async fn ws_base_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<u64>,
    ws: WebSocketUpgrade,
) -> Response {
    let ctx = match require_auth(&state, &headers, "GET").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let hub = state.collab_hub.clone();
    let metrics = state.metrics.clone();
    ws.on_upgrade(move |socket| async move {
        hub.serve_base_ws(socket, id, ctx.user.id, ctx.user.name, metrics)
            .await;
    })
}

async fn ws_room_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(room): AxumPath<String>,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    ws.on_upgrade(move |socket| handle_ws_room(state, room, socket))
}

async fn handle_ws_room(state: AppState, room: String, mut socket: WebSocket) {
    let tx = state.room_sender(&room).await;
    let mut rx = tx.subscribe();

    let _ = socket
        .send(Message::Text(
            json!({ "type": "joined", "room": room }).to_string().into(),
        ))
        .await;

    loop {
        tokio::select! {
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        let _ = tx.send(text.to_string());
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            outbound = rx.recv() => {
                if let Ok(msg) = outbound {
                    if socket.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Noema Memory & Knowledge Base API
// ---------------------------------------------------------------------------

async fn noema_get_state(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let guard = state.inner.read().await;
    Json(&guard.snapshot.noema).into_response()
}

async fn noema_remember(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NoemaRememberRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    #[cfg(feature = "noema")]
    if let Some(bridge) = &state.noema_bridge {
        let _ = bridge.sync_submit(&req);
    }
    let outcome = {
        let mut guard = state.inner.write().await;
        noema::submit_candidate(&mut guard.snapshot.noema, req, &ctx.user.name, "刚刚")
    };
    state.persist().await;
    Json(outcome).into_response()
}

async fn noema_review_decide(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(candidate_id): AxumPath<String>,
    Json(action): Json<NoemaReviewAction>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    #[cfg(feature = "noema")]
    if let Some(bridge) = &state.noema_bridge {
        bridge.sync_review(&candidate_id, &action);
    }
    let res = {
        let mut guard = state.inner.write().await;
        noema::review_decide(
            &mut guard.snapshot.noema,
            &candidate_id,
            action,
            &ctx.user.name,
            "刚刚",
        )
    };
    match res {
        Ok(outcome) => {
            state.persist().await;
            Json(outcome).into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn noema_recall(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NoemaRecallRequest>,
) -> Response {
    if let Err(r) = require_auth(&state, &headers, "POST").await {
        return r;
    }
    let pack = {
        let guard = state.inner.read().await;
        noema::fusion_recall(&guard.snapshot.noema, &req.query, req.budget_tokens, req.limit)
    };
    Json(pack).into_response()
}

async fn noema_catalog(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = require_auth(&state, &headers, "GET").await {
        return r;
    }
    let catalog = {
        let guard = state.inner.read().await;
        NoemaPageIndex::build(&guard.snapshot.noema.memories)
    };
    Json(catalog).into_response()
}

async fn noema_distill_doc(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<u64>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let outcome = {
        let mut guard = state.inner.write().await;
        let doc_title = guard
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.title.clone());
        let Some(title) = doc_title else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "doc not found" }))).into_response();
        };
        let markdown = guard
            .snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == doc_id)
            .map(|c| c.markdown.clone())
            .unwrap_or_default();
        let wiki_space_id = guard.snapshot.wiki_spaces.first().map(|s| s.id);
        noema::distill_doc_to_candidates(
            &mut guard.snapshot.noema,
            doc_id,
            &title,
            &markdown,
            wiki_space_id,
            &ctx.user.name,
            "刚刚",
        )
    };
    state.persist().await;
    Json(outcome).into_response()
}

#[derive(Deserialize)]
struct ForgetBody {
    #[serde(default)]
    hard: bool,
}

async fn noema_forget_memory(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(memory_id): AxumPath<String>,
    Json(body): Json<ForgetBody>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    #[cfg(feature = "noema")]
    if let Some(bridge) = &state.noema_bridge {
        bridge.sync_forget(&memory_id, body.hard);
    }
    let res = {
        let mut guard = state.inner.write().await;
        noema::forget_memory(
            &mut guard.snapshot.noema,
            &memory_id,
            body.hard,
            &ctx.user.name,
            "刚刚",
        )
    };
    match res {
        Ok(mode) => {
            state.persist().await;
            Json(json!({ "memoryId": memory_id, "mode": mode })).into_response()
        }
        Err(err) => (StatusCode::NOT_FOUND, Json(json!({ "error": err }))).into_response(),
    }
}

async fn noema_set_policy(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<NoemaPolicyUpdateRequest>,
) -> Response {
    let ctx = match require_auth(&state, &headers, "PUT").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    #[cfg(feature = "noema")]
    if let Some(bridge) = &state.noema_bridge {
        bridge.sync_policy(req.write_policy);
    }
    let updated = {
        let mut guard = state.inner.write().await;
        noema::set_write_policy(
            &mut guard.snapshot.noema,
            req.write_policy,
            &ctx.user.name,
            "刚刚",
        );
        guard.snapshot.noema.clone()
    };
    state.persist().await;
    Json(updated).into_response()
}
