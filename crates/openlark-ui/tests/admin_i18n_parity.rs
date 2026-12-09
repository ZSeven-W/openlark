use jian_ui::{Color, TestAppContext, WgpuWindowHost};
use openlark_core::model::NavModule;
use openlark_ui::i18n::{all_translation_keys, nav_label, nav_short_label, t, Locale};
use openlark_ui::views::drive::{RichFileFormat, StructuredPreview, UploadStatus};
use openlark_ui::views::org::{
    AdminTab, ChannelKind, DirectorySyncProvider, DlpAction, DlpSeverity, OPENAPI_ENDPOINTS,
};
use openlark_ui::views::overlays::{AccountSecurityTab, AuthSubTab};
use openlark_ui::views::settings::SettingsPage;
use openlark_ui::views::survey::{SkipCondition, SurveyMode, SurveyQuestionType};
use openlark_ui::OpenLarkAppView;

const ALL_MODULES: [NavModule; 14] = [
    NavModule::Home,
    NavModule::Drive,
    NavModule::Wiki,
    NavModule::Ai,
    NavModule::Recent,
    NavModule::Favorites,
    NavModule::Org,
    NavModule::Trash,
    NavModule::Doc,
    NavModule::Sheet,
    NavModule::Base,
    NavModule::Slides,
    NavModule::Whiteboard,
    NavModule::Design,
];

#[test]
fn i18n_catalog_completeness_and_live_locale_switching() {
    let keys = all_translation_keys();
    assert!(keys.len() >= 100, "catalog should cover all UI sections");
    for key in keys {
        let zh = t(Locale::ZhCn, key);
        let en = t(Locale::EnUs, key);
        let vi = t(Locale::ViVn, key);
        assert!(!zh.trim().is_empty(), "empty zh-CN translation for {key}");
        assert!(!en.trim().is_empty(), "empty en-US translation for {key}");
        assert!(!vi.trim().is_empty(), "empty vi-VN translation for {key}");
        assert_ne!(zh, key, "zh-CN fell back to raw key for {key}");
        assert_ne!(en, key, "en-US fell back to raw key for {key}");
        assert_ne!(vi, key, "vi-VN fell back to raw key for {key}");
    }

    for m in ALL_MODULES {
        assert!(!nav_label(Locale::ZhCn, m).is_empty());
        assert!(!nav_label(Locale::EnUs, m).is_empty());
        assert!(!nav_short_label(Locale::ZhCn, m).is_empty());
        assert!(!nav_short_label(Locale::EnUs, m).is_empty());
        assert!(!nav_label(Locale::ViVn, m).is_empty());
        assert!(!nav_short_label(Locale::ViVn, m).is_empty());
    }

    // Locale cycle and tag parsing.
    assert_eq!(Locale::ZhCn.toggle(), Locale::EnUs);
    assert_eq!(Locale::EnUs.toggle(), Locale::ViVn);
    assert_eq!(Locale::ViVn.toggle(), Locale::ZhCn);
    assert_eq!(Locale::from_tag("vi_VN.UTF-8"), Some(Locale::ViVn));
    assert_eq!(Locale::from_tag("en"), Some(Locale::EnUs));
    assert_eq!(Locale::from_tag("fr"), None);

    // Language is available from the desktop sidebar and editor overflow menu.
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    assert_eq!(view.read(&cx.app).admin_extras.locale, Locale::ZhCn);
    let snap_zh = cx.render_frame().expect("zh-CN desktop render");
    let lang_btn = snap_zh
        .bounds("sb-lang-btn")
        .expect("sidebar language switcher button bounds");
    assert!(cx.click(
        lang_btn.origin.x + lang_btn.size.x * 0.5,
        lang_btn.origin.y + lang_btn.size.y * 0.5,
    ));
    assert_eq!(view.read(&cx.app).admin_extras.locale, Locale::EnUs);

    // Switch to Doc editor and advance to Vietnamese from More.
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Doc);
        vcx.notify();
    });
    let snap_en_doc = cx.render_frame().expect("en-US doc render");
    let more = snap_en_doc.bounds("hdr-more-btn").expect("editor menu");
    assert!(cx.click(more.origin.x + 12.0, more.origin.y + 12.0));
    let hdr_lang = cx
        .render_frame()
        .expect("open editor menu")
        .bounds("hdr-lang-btn")
        .expect("topbar language switcher button bounds");
    assert!(cx.click(
        hdr_lang.origin.x + hdr_lang.size.x * 0.5,
        hdr_lang.origin.y + hdr_lang.size.y * 0.5,
    ));
    assert_eq!(view.read(&cx.app).admin_extras.locale, Locale::ViVn);
}

#[test]
fn account_login_signup_sso_mfa_pat_sessions_passkeys_flows() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // Click sidebar security button to open modal
    let snap = cx.render_frame().expect("initial render");
    let sec_btn = snap
        .bounds("sb-security-btn")
        .expect("sidebar security button bounds");
    assert!(cx.click(
        sec_btn.origin.x + sec_btn.size.x * 0.5,
        sec_btn.origin.y + sec_btn.size.y * 0.5,
    ));
    assert_eq!(
        view.read(&cx.app)
            .admin_extras
            .settings
            .as_ref()
            .unwrap()
            .page,
        SettingsPage::Account
    );

    // Auth flows: Login validation, Login success, SignUp, SSO (OIDC/SAML/Passkey), Forgot Password, SignOut
    view.update(&mut cx.app, |v, vcx| {
        let auth = &mut v.admin_extras.auth;
        assert!(auth.perform_login("invalid", "1234", false, "").is_err());
        assert!(auth
            .perform_login("alice@openlark.dev", "Secret123", false, "")
            .is_ok());
        assert!(auth.signed_in);
        assert_eq!(auth.current_email, "alice@openlark.dev");

        assert!(auth
            .perform_signup("Bob Lin", "bob@openlark.dev", "Pass#2026", false, "")
            .is_ok());
        assert_eq!(auth.current_display_name, "Bob Lin");

        let oidc = auth.perform_sso("OIDC");
        assert!(oidc.contains("OIDC"));
        let saml = auth.perform_sso("SAML 2.0");
        assert!(saml.contains("SAML 2.0"));
        let pk = auth.perform_sso("Passkey / WebAuthn");
        assert!(pk.contains("Passkey"));

        assert!(auth.request_password_reset("bob@openlark.dev").is_ok());
        auth.sign_out();
        assert!(!auth.signed_in);
        vcx.notify();
    });

    // Render all 4 Auth sub-tabs
    for sub in [
        AuthSubTab::Login,
        AuthSubTab::SignUp,
        AuthSubTab::Sso,
        AuthSubTab::ForgotPassword,
    ] {
        view.update(&mut cx.app, |v, vcx| {
            v.admin_extras.security_tab = AccountSecurityTab::Auth;
            v.admin_extras.auth_sub_tab = sub;
            vcx.notify();
        });
        let s = cx.render_frame().expect("render auth sub-tab");
        assert!(s.bounds("account-security-modal").is_some());
    }

    // MFA / TOTP flow
    view.update(&mut cx.app, |v, vcx| {
        v.admin_extras.security_tab = AccountSecurityTab::Mfa;
        let auth = &mut v.admin_extras.auth;
        assert!(auth.totp_uri.starts_with("otpauth://totp/"));
        assert!(!auth.backup_codes.is_empty());
        assert!(auth.verify_and_enable_mfa("123").is_err());
        assert!(auth.verify_and_enable_mfa("654321").is_ok());
        assert!(auth.mfa_enabled);
        let old_secret = auth.totp_secret.clone();
        auth.regenerate_totp_secret();
        assert_ne!(auth.totp_secret, old_secret);
        auth.disable_mfa();
        assert!(!auth.mfa_enabled);
        vcx.notify();
    });
    let snap_mfa = cx.render_frame().expect("render mfa tab");
    assert!(snap_mfa.bounds("sec-panel-mfa").is_some());

    // PAT create (display once) + revoke
    view.update(&mut cx.app, |v, vcx| {
        v.admin_extras.security_tab = AccountSecurityTab::Pat;
        let auth = &mut v.admin_extras.auth;
        let before = auth.pats.len();
        let (pid, secret) =
            auth.create_pat("Deploy Bot", vec!["docs:read".to_string()], 30);
        assert_eq!(auth.pats.len(), before + 1);
        assert_eq!(auth.last_created_pat_secret.as_deref(), Some(secret.as_str()));
        assert!(auth.revoke_pat(pid));
        assert_eq!(auth.pats.len(), before);
        vcx.notify();
    });
    let snap_pat = cx.render_frame().expect("render pat tab");
    assert!(snap_pat.bounds("sec-panel-pat").is_some());

    // Active Sessions revoke individual & revoke all others
    view.update(&mut cx.app, |v, vcx| {
        v.admin_extras.security_tab = AccountSecurityTab::Sessions;
        let auth = &mut v.admin_extras.auth;
        assert!(auth.sessions.len() >= 3);
        assert!(auth.revoke_session("sess-ohos"));
        // Current session cannot be removed via revoke_session
        assert!(!auth.revoke_session("sess-current"));
        let revoked_rest = auth.revoke_all_other_sessions();
        assert!(revoked_rest >= 1);
        assert_eq!(auth.sessions.len(), 1);
        assert!(auth.sessions[0].is_current);
        vcx.notify();
    });
    let snap_sess = cx.render_frame().expect("render sessions tab");
    assert!(snap_sess.bounds("sec-panel-sessions").is_some());

    // Passkeys register & remove
    view.update(&mut cx.app, |v, vcx| {
        v.admin_extras.security_tab = AccountSecurityTab::Passkeys;
        let auth = &mut v.admin_extras.auth;
        let before = auth.passkeys.len();
        let pk_id = auth.register_passkey("YubiKey 5C NFC");
        assert_eq!(auth.passkeys.len(), before + 1);
        assert!(auth.remove_passkey(pk_id));
        assert_eq!(auth.passkeys.len(), before);
        vcx.notify();
    });
    let snap_pk = cx.render_frame().expect("render passkeys tab");
    assert!(snap_pk.bounds("sec-panel-passkeys").is_some());
}

#[test]
fn enterprise_governance_admin_console_all_tabs() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Org);
        vcx.notify();
    });

    // 1. Audit Logs: search, category filter, CSV & JSON export
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::AuditLogs;
        admin.audit_category_filter = "security".to_string();
        assert_eq!(admin.filtered_audit_logs().len(), 1);
        admin.audit_category_filter = "all".to_string();
        admin.audit_search = "kay@openlark.dev".to_string();
        assert_eq!(admin.filtered_audit_logs().len(), 1);
        admin.audit_search.clear();

        let csv = admin.export_audit_csv();
        assert!(csv.starts_with("id,actor,action,category,resource,ip,timestamp\n"));
        assert!(csv.contains("auth.mfa.enabled"));
        let json_str = admin.export_audit_json();
        let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid audit JSON");
        assert!(parsed.as_array().is_some_and(|a| a.len() >= 5));
        vcx.notify();
    });
    let snap_audit = cx.render_frame().expect("render audit tab");
    assert!(snap_audit.bounds("admin-panel-audit").is_some());

    // 2. DLP Rules: add, toggle, cycle action/severity, live compliance scan, delete
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::DlpRules;
        let rid = admin.add_dlp_rule(
            "Private Key Header",
            "BEGIN PRIVATE KEY",
            DlpAction::Block,
            DlpSeverity::Critical,
        );
        let hits = admin.evaluate_dlp("leaked sk-live-123 and BEGIN PRIVATE KEY and CONFIDENTIAL");
        assert!(hits.len() >= 3);
        admin.toggle_dlp_rule(rid);
        let hits_after = admin.evaluate_dlp("BEGIN PRIVATE KEY");
        assert!(hits_after.is_empty());
        admin.cycle_dlp_action(rid);
        admin.cycle_dlp_severity(rid);
        admin.delete_dlp_rule(rid);
        assert!(admin.dlp_rules.iter().all(|r| r.id != rid));
        vcx.notify();
    });
    let snap_dlp = cx.render_frame().expect("render dlp tab");
    assert!(snap_dlp.bounds("admin-panel-dlp").is_some());

    // 3. Storage Quota: breakdown + policy edits
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::StorageQuota;
        let used = admin.total_storage_used_gb();
        assert!(used > 100.0);
        let orig_limit = admin.storage.org_limit_gb;
        admin.adjust_org_quota_gb(100);
        assert_eq!(admin.storage.org_limit_gb, orig_limit + 100);
        admin.adjust_warn_threshold(5);
        assert_eq!(admin.storage.warn_threshold_pct, 85);
        vcx.notify();
    });
    let snap_quota = cx.render_frame().expect("render quota tab");
    assert!(snap_quota.bounds("admin-panel-quota").is_some());

    // 4. Webhooks: add, toggle, test delivery, delete
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::Webhooks;
        let wid = admin.add_webhook(
            "Security Bus",
            "https://hooks.corp.dev/openlark",
            vec!["audit.logged".to_string()],
        );
        let d_ok = admin.trigger_webhook_test(wid).expect("test delivery");
        assert_eq!(d_ok.status_code, 200);
        admin.toggle_webhook(wid);
        let d_off = admin.trigger_webhook_test(wid).expect("disabled delivery");
        assert_eq!(d_off.status_code, 409);
        admin.delete_webhook(wid);
        assert!(admin.webhooks.iter().all(|w| w.id != wid));
        vcx.notify();
    });
    let snap_wh = cx.render_frame().expect("render webhooks tab");
    assert!(snap_wh.bounds("admin-panel-webhooks").is_some());

    // 5. Notification Channels: all 5 providers + add + test send
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::Notifications;
        for kind in ChannelKind::ALL {
            assert!(
                admin.channels.iter().any(|c| c.kind == kind),
                "missing seeded channel for {kind:?}"
            );
        }
        let cid = admin.add_notification_channel(
            ChannelKind::LarkFeishu,
            "On-Call Bot",
            "https://open.feishu.cn/hook/oncall",
        );
        let status = admin.test_notification_channel(cid).expect("test send");
        assert!(status.contains("200 OK"));
        admin.toggle_notification_channel(cid);
        let skipped = admin.test_notification_channel(cid).expect("disabled send");
        assert!(skipped.contains("Skipped"));
        vcx.notify();
    });
    let snap_notif = cx.render_frame().expect("render notifications tab");
    assert!(snap_notif.bounds("admin-panel-notifications").is_some());

    // 6. OpenAPI Explorer: REST / SCIM / AI / MCP routes & Try It
    view.update(&mut cx.app, |v, vcx| {
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::OpenApi;
        assert!(OPENAPI_ENDPOINTS.iter().any(|e| e.category == "SCIM"));
        assert!(OPENAPI_ENDPOINTS.iter().any(|e| e.category == "AI"));
        assert!(OPENAPI_ENDPOINTS.iter().any(|e| e.category == "MCP"));
        admin.selected_endpoint_idx = OPENAPI_ENDPOINTS
            .iter()
            .position(|e| e.id == "mcp-tools")
            .unwrap();
        let (status, resp) = admin.execute_openapi_try_it(false, "");
        assert_eq!(status, 200);
        assert!(resp.contains("search_workspace"));
        vcx.notify();
    });
    let snap_api = cx.render_frame().expect("render openapi tab");
    assert!(snap_api.bounds("admin-panel-openapi").is_some());

    // 7. IAM & Directory Sync: OIDC/SAML, SCIM token rotation, LDAP/WeCom/DingTalk sync
    view.update(&mut cx.app, |v, vcx| {
        let member_cnt = v.snapshot.org_members.len();
        let admin = &mut v.admin_extras.admin;
        admin.active_tab = AdminTab::IamSync;
        admin.iam.saml_enabled = true;
        let old_tok = admin.iam.scim_token.clone();
        let new_tok = admin.rotate_scim_token();
        assert_ne!(old_tok, new_tok);
        assert_eq!(admin.iam.scim_token_version, 2);

        admin.iam.sync_provider = DirectorySyncProvider::WeCom;
        let audit_before = admin.audit_logs.len();
        let log_line = admin.trigger_directory_sync(member_cnt);
        assert!(log_line.contains("WeCom"));
        assert_eq!(admin.audit_logs.len(), audit_before + 1);
        vcx.notify();
    });
    let snap_iam = cx.render_frame().expect("render iam tab");
    assert!(snap_iam.bounds("admin-panel-iam").is_some());

    // Verify all 8 tabs render cleanly in sequence
    for tab in AdminTab::ALL {
        view.update(&mut cx.app, |v, vcx| {
            v.admin_extras.admin.active_tab = tab;
            vcx.notify();
        });
        assert!(cx.render_frame().is_ok());
    }
}

#[test]
fn standalone_survey_builder_branching_public_fill_and_analytics() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    view.update(&mut cx.app, |v, vcx| {
        v.admin_extras.survey_modal_open = true;
        let s = &mut v.admin_extras.survey;

        // Builder: add all 7 question types, reorder, required toggle, conditional logic, delete
        let initial_len = s.questions.len();
        let mut added_ids = Vec::new();
        for qtype in SurveyQuestionType::ALL {
            added_ids.push(s.add_question(qtype));
        }
        assert_eq!(s.questions.len(), initial_len + 7);

        let last_id = *added_ids.last().unwrap();
        s.toggle_required(last_id);
        assert!(s.questions.iter().find(|q| q.id == last_id).unwrap().required);
        assert!(s.move_question_up(last_id));
        assert!(s.move_question_down(last_id));
        s.set_condition(
            last_id,
            Some(SkipCondition {
                depends_on_question_id: 1,
                expected_value: "非常满意".to_string(),
            }),
        );
        for id in added_ids {
            assert!(s.delete_question(id));
        }
        assert_eq!(s.questions.len(), initial_len);
        vcx.notify();
    });
    let snap_builder = cx.render_frame().expect("render survey builder");
    assert!(snap_builder.bounds("survey-host-modal").is_some());
    assert!(snap_builder.bounds("survey-workspace-root").is_some());

    // Public Fill Mode: live conditional branching + validation + submission
    view.update(&mut cx.app, |v, vcx| {
        let s = &mut v.admin_extras.survey;
        s.mode = SurveyMode::PublicFill;

        // Q2 depends on Q1 == "需改进", so initially hidden
        let q2 = s.questions.iter().find(|q| q.id == 2).unwrap().clone();
        assert!(!s.is_question_visible(&q2));

        // Selecting "需改进" reveals Q2 dynamically
        s.set_single_answer(1, "需改进");
        assert!(s.is_question_visible(&q2));

        // Submitting without filling required Q2 / Q3 / Q4 must fail validation
        assert!(s.submit_current_response("Tester", Locale::EnUs).is_err());
        assert!(s.validation_error.is_some());

        // Fill all required visible questions and submit
        s.set_text_answer(2, "Add dark mode survey themes");
        s.toggle_multi_answer(3, "云文档");
        s.toggle_multi_answer(3, "电子表格");
        s.set_rating_answer(4, 5);
        s.set_single_answer(5, "101-500 人");
        s.set_date_answer(6, "2027-01-01");
        s.set_text_answer(7, "tester@openlark.dev");

        let before_resp = s.responses.len();
        let rid = s
            .submit_current_response("Tester", Locale::EnUs)
            .expect("valid submission");
        assert_eq!(s.responses.len(), before_resp + 1);
        assert!(rid > 0);
        assert!(s.last_submit_notice.is_some());
        vcx.notify();
    });
    let snap_fill = cx.render_frame().expect("render survey public fill");
    assert!(snap_fill.bounds("survey-submit-banner").is_some());

    // Analytics Mode: bar-chart buckets & average rating
    view.update(&mut cx.app, |v, vcx| {
        let s = &mut v.admin_extras.survey;
        s.mode = SurveyMode::Analytics;
        let summary = s.analytics_summary();
        assert_eq!(summary.len(), s.questions.len());
        let q1_ana = summary.iter().find(|a| a.question_id == 1).unwrap();
        assert_eq!(q1_ana.answered_count, 4);
        assert_eq!(q1_ana.buckets.iter().map(|b| b.count).sum::<usize>(), 4);
        let q4_ana = summary.iter().find(|a| a.question_id == 4).unwrap();
        assert!(q4_ana.avg_rating.is_some_and(|avg| (avg - 4.25).abs() < 0.01));
        vcx.notify();
    });
    let snap_ana = cx.render_frame().expect("render survey analytics");
    assert!(snap_ana.bounds("survey-kpi-total").is_some());
}

#[test]
fn drive_upload_queue_and_all_format_rich_file_preview() {
    let mut cx = TestAppContext::new(1280.0, 800.0);
    let view = OpenLarkAppView::spawn(&mut cx.app, None);
    cx.mount_root_view(&view);

    // 1. Background Upload Queue pipeline: enqueue, chunk advance, pause/resume, fail/retry, clear completed
    view.update(&mut cx.app, |v, vcx| {
        v.switch_module(NavModule::Drive);
        v.admin_extras.upload_drawer_open = true;

        let q = &mut v.admin_extras.upload_queue;
        let new_id = q.enqueue_file("Budget_2027.xlsx", RichFileFormat::Xlsx, 400_000);
        assert_eq!(
            q.items.iter().find(|i| i.id == new_id).unwrap().status,
            UploadStatus::Queued
        );

        // Pause then resume
        q.pause_item(new_id);
        assert_eq!(
            q.items.iter().find(|i| i.id == new_id).unwrap().status,
            UploadStatus::Paused
        );
        q.resume_item(new_id);
        assert_eq!(
            q.items.iter().find(|i| i.id == new_id).unwrap().status,
            UploadStatus::Uploading
        );

        // Fail then retry
        q.fail_item(new_id, "Transient 503");
        assert_eq!(
            q.items.iter().find(|i| i.id == new_id).unwrap().status,
            UploadStatus::Failed
        );
        q.retry_item(new_id);

        // Advance chunks until completed and register into preview shelf
        for _ in 0..8 {
            let done = v.admin_extras.upload_queue.advance_upload_tick();
            for (fname, fmt, bytes) in done {
                v.admin_extras
                    .file_preview
                    .register_uploaded_file(fname, fmt, bytes);
            }
        }
        assert_eq!(
            v.admin_extras
                .upload_queue
                .items
                .iter()
                .find(|i| i.id == new_id)
                .unwrap()
                .status,
            UploadStatus::Completed
        );
        assert!(v
            .admin_extras
            .file_preview
            .files
            .iter()
            .any(|f| f.name == "Budget_2027.xlsx"));

        v.admin_extras.upload_queue.clear_completed();
        assert!(v
            .admin_extras
            .upload_queue
            .items
            .iter()
            .all(|i| i.status != UploadStatus::Completed));
        vcx.notify();
    });
    let snap_drawer = cx.render_frame().expect("render drive upload queue drawer");
    assert!(snap_drawer.bounds("drive-upload-queue-drawer").is_some());
    assert!(snap_drawer.bounds("dr-rich-files-grid").is_some());

    // 2. All-Format Rich File Preview (DOCX/XLSX/PPTX via openlark-ooxml, PDF, Image, Audio, Video, Code, Markdown, Text)
    let file_ids: Vec<(u64, RichFileFormat)> = view
        .read(&cx.app)
        .admin_extras
        .file_preview
        .files
        .iter()
        .map(|f| (f.id, f.format))
        .collect();

    for fmt in RichFileFormat::ALL {
        let (fid, _) = file_ids
            .iter()
            .copied()
            .find(|(_, f)| *f == fmt)
            .unwrap_or_else(|| panic!("missing preview sample for {fmt:?}"));
        view.update(&mut cx.app, |v, vcx| {
            v.admin_extras.upload_drawer_open = false;
            assert!(v.admin_extras.file_preview.open_file(fid));
            match (&v.admin_extras.file_preview.parsed_preview, fmt) {
                (Some(StructuredPreview::DocxDocument { blocks, extracted_chars, .. }), RichFileFormat::Docx) => {
                    assert!(!blocks.is_empty());
                    assert!(*extracted_chars > 20);
                }
                (Some(StructuredPreview::XlsxWorkbook { sheet_names, rows, total_cells }), RichFileFormat::Xlsx) => {
                    assert!(!sheet_names.is_empty());
                    assert!(rows.len() >= 3);
                    assert!(*total_cells >= 8);
                }
                (Some(StructuredPreview::PptxDeck { slides }), RichFileFormat::Pptx) => {
                    assert!(slides.len() >= 2);
                }
                (Some(StructuredPreview::PdfSummary { page_count, extracted_text }), RichFileFormat::Pdf) => {
                    assert!(*page_count >= 1);
                    assert!(extracted_text.contains("Security"));
                }
                (Some(StructuredPreview::ImageCanvas { mime, width, height }), RichFileFormat::Image) => {
                    assert_eq!(mime, "image/png");
                    assert_eq!((*width, *height), (1920, 1080));
                    v.admin_extras.file_preview.zoom_image(25);
                    assert_eq!(v.admin_extras.file_preview.image_zoom_pct, 125);
                }
                (Some(StructuredPreview::MediaPlayer { is_video, .. }), RichFileFormat::Audio | RichFileFormat::Video) => {
                    assert_eq!(*is_video, fmt == RichFileFormat::Video);
                    v.admin_extras.file_preview.toggle_media_play();
                    assert!(v.admin_extras.file_preview.media_playing);
                    v.admin_extras.file_preview.seek_media(20);
                    v.admin_extras.file_preview.cycle_media_speed();
                }
                (Some(StructuredPreview::CodeLines { lines, .. }), RichFileFormat::Markdown | RichFileFormat::Text | RichFileFormat::Code) => {
                    assert!(!lines.is_empty());
                }
                other => panic!("unexpected preview result for {fmt:?}: {other:?}"),
            }
            vcx.notify();
        });
        let snap = cx.render_frame().expect("render rich preview modal");
        assert!(snap.bounds("drive-file-preview-modal").is_some());
    }
}

#[test]
fn headless_wgpu_scene_only_rendering_across_admin_survey_drive_and_locales() {
    let mut host = WgpuWindowHost::new_scene_only(1280, 800, 1.0);
    host.set_clear_color(Color::WHITE);
    let view = OpenLarkAppView::spawn(host.app_mut(), None);
    host.mount_root_view(&view);

    // 1. Render Org/Admin tabs in both zh-CN and en-US
    for locale in [Locale::ZhCn, Locale::EnUs] {
        for tab in [
            AdminTab::Directory,
            AdminTab::AuditLogs,
            AdminTab::DlpRules,
            AdminTab::StorageQuota,
            AdminTab::Webhooks,
            AdminTab::Notifications,
            AdminTab::OpenApi,
            AdminTab::IamSync,
        ] {
            host.update_entity(&view, |v, vcx| {
                v.admin_extras.locale = locale;
                v.switch_module(NavModule::Org);
                v.admin_extras.admin.active_tab = tab;
                vcx.notify();
            });
            host.render_scene()
                .unwrap_or_else(|e| panic!("scene_only render failed for {locale:?}/{tab:?}: {e:?}"));
        }
    }

    // 2. Render Account Security Modal tabs
    for sec_tab in AccountSecurityTab::ALL {
        host.update_entity(&view, |v, vcx| {
            v.admin_extras.dismiss_all();
            v.open_settings(SettingsPage::Account, vcx);
            v.admin_extras.security_tab = sec_tab;
            vcx.notify();
        });
        host.render_scene()
            .unwrap_or_else(|e| panic!("scene_only security modal {sec_tab:?} failed: {e:?}"));
    }

    // 3. Render Standalone Survey Modal modes
    for mode in [SurveyMode::Builder, SurveyMode::PublicFill, SurveyMode::Analytics] {
        host.update_entity(&view, |v, vcx| {
            v.admin_extras.dismiss_all();
            v.admin_extras.survey_modal_open = true;
            v.admin_extras.survey.mode = mode;
            vcx.notify();
        });
        host.render_scene()
            .unwrap_or_else(|e| panic!("scene_only survey modal {mode:?} failed: {e:?}"));
    }

    // 4. Render Drive with Upload Queue Drawer & Rich File Preview Modal
    host.update_entity(&view, |v, vcx| {
        v.admin_extras.dismiss_all();
        v.switch_module(NavModule::Drive);
        v.admin_extras.upload_drawer_open = true;
        vcx.notify();
    });
    host.render_scene()
        .expect("scene_only drive upload drawer");

    for fid in [1u64, 2, 3, 4, 5, 6, 10] {
        host.update_entity(&view, |v, vcx| {
            v.admin_extras.dismiss_all();
            v.admin_extras.file_preview.open_file(fid);
            vcx.notify();
        });
        host.render_scene()
            .unwrap_or_else(|e| panic!("scene_only rich file preview #{fid} failed: {e:?}"));
    }
}
