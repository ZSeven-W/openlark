//! Keep the stand-alone demo's transient UI fixtures out of real workspaces.
//! This runs on initial binding only. Never strip records from a saved snapshot.
use crate::OpenLarkAppView;
use openlark_core::project::today;

impl OpenLarkAppView {
    pub(crate) fn is_demo(&self) -> bool {
        self.demo_workspace && !self.server_connected
    }

    pub(crate) fn bind_workspace_defaults(&mut self) {
        self.demo_workspace = false;
        let name = &self.snapshot.user.name;
        let extras = &mut self.admin_extras;
        extras.upload_queue = Default::default();
        extras.file_preview = Default::default();

        let auth = &mut extras.auth;
        auth.current_display_name.clone_from(name);
        auth.current_email.clone_from(&self.snapshot.user.email);
        auth.password_draft.clear();
        auth.email_draft.clear();
        auth.display_name_draft.clear();
        auth.pats.clear();
        auth.sessions.clear();
        auth.passkeys.clear();
        auth.totp_secret.clear();
        auth.totp_verify_code.clear();
        auth.totp_uri.clear();
        auth.backup_codes.clear();

        let admin = &mut extras.admin;
        admin.active_tab = crate::views::org::AdminTab::Directory;
        admin.audit_logs.clear();
        admin.dlp_rules.clear();
        admin.dlp_test_input.clear();
        admin.storage.quotas.clear();
        admin.storage.by_type.clear();
        admin.storage.org_limit_gb = 0;
        admin.webhooks.clear();
        admin.webhook_deliveries.clear();
        admin.channels.clear();
        admin.iam.auto_sync_enabled = false;
        admin.iam.oidc_enabled = false;
        admin.iam.scim_enabled = false;
        admin.iam.scim_token.clear();
        admin.iam.oidc_issuer.clear();
        admin.iam.saml_entity_id.clear();
        admin.iam.last_sync_at.clear();
        admin.iam.sync_log.clear();
        admin.iam.synced_user_count = 0;

        let survey = &mut extras.survey;
        survey.share_url.clear();
        survey.responses.clear();
        survey.questions.clear();
        survey.selected_question_id = None;
        survey.next_question_id = 1;
        survey.title.clear();
        survey.description.clear();

        self.doc_extras.doc_reactions.clear();
        self.doc_extras.versions.clear();
        self.doc_extras.selected_version_id = None;
        self.doc_extras.suggestions.clear();
        self.sheet_extras.charts.clear();
        self.sheet_extras.cell_history.clear();
        self.sheet_extras.cond_rules.clear();
        self.slides_extras.animations.clear();
        self.slides_extras.comments.clear();
        self.wb_extras.current_voter.clone_from(name);

        let base = &mut self.base_extras;
        base.automations.clear();
        base.gantt_start_offsets.clear();
        base.gantt_dependencies.clear();
        base.hierarchy_parents.clear();
        base.form.branch_rules.clear();
        base.form.draft_owner.clone_from(name);
        base.form.draft_escalation_reason.clear();
        let date = today();
        if let Some((year, month)) = date.get(..7).and_then(|s| s.split_once('-')) {
            if let (Ok(y), Ok(m)) = (year.parse(), month.parse()) {
                base.calendar_year = y;
                base.calendar_month = m;
            }
        }
        base.form.draft_due_date = date;
    }
}
