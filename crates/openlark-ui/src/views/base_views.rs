use std::collections::{BTreeMap, HashMap, HashSet};

use jian_kit::prelude::*;
use jian_ui::prelude::*;
use jian_ui::{LayoutId, Length, Painter, Style};

use openlark_core::base_engine::{
    eval_base_formula, formula_valid, query_records, BaseCellValue, BaseField, BaseFormulaValue,
    BaseRichRecord, FieldType, QueryRecordsOptions, RecordGroup,
};
use openlark_core::model::{BaseRecord, BaseStatus, BaseTable};
use openlark_core::responsive::{LayoutMode, LayoutProfile};

use crate::app_view::{BaseViewMode, OpenLarkAppView};
use crate::icons;
use crate::theme::OpenLarkTheme;

// ── Field & Grouping Constants ───────────────────────────────────────────────────────

pub const FIELD_ID_TITLE: u64 = 1;
pub const FIELD_ID_STATUS: u64 = 2;
pub const FIELD_ID_PRIORITY: u64 = 3;
pub const FIELD_ID_OWNER: u64 = 4;
pub const FIELD_ID_ESTIMATE: u64 = 5;
pub const FIELD_ID_PROGRESS: u64 = 6;
pub const FIELD_ID_DUE_DATE: u64 = 7;
pub const FIELD_ID_MODULE: u64 = 8;
pub const FIELD_ID_DONE: u64 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseGroupField {
    Status,
    Priority,
    Owner,
    ModuleTag,
}

impl BaseGroupField {
    pub const ALL: [BaseGroupField; 4] = [
        BaseGroupField::Status,
        BaseGroupField::Priority,
        BaseGroupField::Owner,
        BaseGroupField::ModuleTag,
    ];

    pub fn field_id(self) -> u64 {
        match self {
            Self::Status => FIELD_ID_STATUS,
            Self::Priority => FIELD_ID_PRIORITY,
            Self::Owner => FIELD_ID_OWNER,
            Self::ModuleTag => FIELD_ID_MODULE,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "状态",
            Self::Priority => "优先级",
            Self::Owner => "负责人",
            Self::ModuleTag => "模块",
        }
    }

    pub fn next_opt(cur: Option<Self>) -> Option<Self> {
        match cur {
            None => Some(Self::Status),
            Some(Self::Status) => Some(Self::Priority),
            Some(Self::Priority) => Some(Self::Owner),
            Some(Self::Owner) => Some(Self::ModuleTag),
            Some(Self::ModuleTag) => None,
        }
    }
}

pub fn field_type_label(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Text => "文本",
        FieldType::Number => "数字",
        FieldType::Select => "单选",
        FieldType::Checkbox => "复选框",
        FieldType::Date => "日期",
        FieldType::MultiSelect => "多选",
        FieldType::Person => "人员",
        FieldType::Attachment => "附件",
        FieldType::CreatedBy => "创建人",
        FieldType::CreatedAt => "创建时间",
        FieldType::ModifiedAt => "修改时间",
        FieldType::Url => "超链接",
        FieldType::Phone => "电话号码",
        FieldType::Email => "邮箱",
        FieldType::Rating => "评分",
        FieldType::Formula => "公式",
        FieldType::Link => "单向/双向关联",
        FieldType::Lookup => "查找引用",
        FieldType::Currency => "货币",
        FieldType::Progress => "进度",
        FieldType::Autonumber => "自动编号",
        FieldType::Button => "按钮",
        FieldType::Location => "地理位置",
    }
}

// ── Form Builder & Conditional Branching ─────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormBranchOp {
    Equals,
    NotEquals,
    Contains,
}

impl FormBranchOp {
    pub fn label(self) -> &'static str {
        match self {
            Self::Equals => "等于",
            Self::NotEquals => "不等于",
            Self::Contains => "包含",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Equals => Self::NotEquals,
            Self::NotEquals => Self::Contains,
            Self::Contains => Self::Equals,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormBranchRule {
    pub id: u64,
    pub target_field: String,
    pub source_field: String,
    pub op: FormBranchOp,
    pub expected_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseFormState {
    pub public_fill_mode: bool,
    pub form_title: String,
    pub form_desc: String,
    pub draft_title: String,
    pub draft_owner: String,
    pub draft_priority: String,
    pub draft_status: BaseStatus,
    pub draft_estimate_days: u8,
    pub draft_due_date: String,
    pub draft_module_tag: String,
    pub draft_escalation_reason: String,
    pub branch_rules: Vec<FormBranchRule>,
    pub submissions_count: usize,
    pub last_submitted_record_id: Option<u64>,
}

impl Default for BaseFormState {
    fn default() -> Self {
        Self {
            public_fill_mode: false,
            form_title: "研发需求收集表".to_string(),
            form_desc: "提交后将自动写入当前多维表格，支持条件分支动态展示字段。".to_string(),
            draft_title: "新需求提案".to_string(),
            draft_owner: "Kay".to_string(),
            draft_priority: "P1".to_string(),
            draft_status: BaseStatus::Todo,
            draft_estimate_days: 3,
            draft_due_date: "2026-06-15".to_string(),
            draft_module_tag: "Core".to_string(),
            draft_escalation_reason: "核心链路阻塞，需加急评审".to_string(),
            branch_rules: vec![FormBranchRule {
                id: 1,
                target_field: "escalation_reason".to_string(),
                source_field: "priority".to_string(),
                op: FormBranchOp::Equals,
                expected_value: "P0".to_string(),
            }],
            submissions_count: 0,
            last_submitted_record_id: None,
        }
    }
}

impl BaseFormState {
    pub fn field_value(&self, field: &str) -> String {
        match field {
            "title" => self.draft_title.clone(),
            "owner" => self.draft_owner.clone(),
            "priority" => self.draft_priority.clone(),
            "status" => self.draft_status.label().to_string(),
            "module_tag" => self.draft_module_tag.clone(),
            "due_date" => self.draft_due_date.clone(),
            "escalation_reason" => self.draft_escalation_reason.clone(),
            _ => String::new(),
        }
    }

    pub fn is_field_visible(&self, target_field: &str) -> bool {
        let matching: Vec<&FormBranchRule> = self
            .branch_rules
            .iter()
            .filter(|r| r.target_field == target_field)
            .collect();
        if matching.is_empty() {
            return true;
        }
        matching.iter().all(|rule| {
            let actual = self.field_value(&rule.source_field);
            match rule.op {
                FormBranchOp::Equals => actual.eq_ignore_ascii_case(&rule.expected_value),
                FormBranchOp::NotEquals => !actual.eq_ignore_ascii_case(&rule.expected_value),
                FormBranchOp::Contains => actual
                    .to_ascii_lowercase()
                    .contains(&rule.expected_value.to_ascii_lowercase()),
            }
        })
    }
}

// ── Automation Rules ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationTrigger {
    OnRecordCreated,
    OnStatusChanged,
    OnPriorityChanged,
    OnFieldUpdated,
}

impl AutomationTrigger {
    pub fn label(self) -> &'static str {
        match self {
            Self::OnRecordCreated => "新增记录时",
            Self::OnStatusChanged => "状态变更时",
            Self::OnPriorityChanged => "优先级变更时",
            Self::OnFieldUpdated => "字段更新时",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::OnRecordCreated => Self::OnStatusChanged,
            Self::OnStatusChanged => Self::OnPriorityChanged,
            Self::OnPriorityChanged => Self::OnFieldUpdated,
            Self::OnFieldUpdated => Self::OnRecordCreated,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomationAction {
    MarkDoneAnd100,
    AssignCurrentUser,
    EscalatePriorityP0,
    SendWebhookNotice,
}

impl AutomationAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::MarkDoneAnd100 => "自动勾选完成并设进度为 100%",
            Self::AssignCurrentUser => "指派给当前用户",
            Self::EscalatePriorityP0 => "自动升级优先级为 P0",
            Self::SendWebhookNotice => "发送飞书群机器人通知",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::MarkDoneAnd100 => Self::AssignCurrentUser,
            Self::AssignCurrentUser => Self::EscalatePriorityP0,
            Self::EscalatePriorityP0 => Self::SendWebhookNotice,
            Self::SendWebhookNotice => Self::MarkDoneAnd100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseAutomationRule {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub trigger: AutomationTrigger,
    pub condition_field: String,
    pub condition_value: String,
    pub action: AutomationAction,
    pub run_count: usize,
    pub last_result: String,
}

// ── View-level RBAC ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseViewRole {
    Owner,
    Editor,
    Commenter,
    Viewer,
}

impl BaseViewRole {
    pub const ALL: [BaseViewRole; 4] = [
        BaseViewRole::Owner,
        BaseViewRole::Editor,
        BaseViewRole::Commenter,
        BaseViewRole::Viewer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Owner => "所有者",
            Self::Editor => "可编辑",
            Self::Commenter => "可评论",
            Self::Viewer => "仅阅读",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewRbacPolicy {
    pub active_role: BaseViewRole,
    pub role_can_edit: HashMap<BaseViewRole, bool>,
    pub role_can_comment: HashMap<BaseViewRole, bool>,
    pub role_can_export: HashMap<BaseViewRole, bool>,
    pub hidden_fields: HashSet<String>,
    pub locked_fields: HashSet<String>,
}

impl Default for ViewRbacPolicy {
    fn default() -> Self {
        let mut role_can_edit = HashMap::new();
        role_can_edit.insert(BaseViewRole::Owner, true);
        role_can_edit.insert(BaseViewRole::Editor, true);
        role_can_edit.insert(BaseViewRole::Commenter, false);
        role_can_edit.insert(BaseViewRole::Viewer, false);

        let mut role_can_comment = HashMap::new();
        role_can_comment.insert(BaseViewRole::Owner, true);
        role_can_comment.insert(BaseViewRole::Editor, true);
        role_can_comment.insert(BaseViewRole::Commenter, true);
        role_can_comment.insert(BaseViewRole::Viewer, false);

        let mut role_can_export = HashMap::new();
        role_can_export.insert(BaseViewRole::Owner, true);
        role_can_export.insert(BaseViewRole::Editor, true);
        role_can_export.insert(BaseViewRole::Commenter, false);
        role_can_export.insert(BaseViewRole::Viewer, false);

        Self {
            active_role: BaseViewRole::Owner,
            role_can_edit,
            role_can_comment,
            role_can_export,
            hidden_fields: HashSet::new(),
            locked_fields: HashSet::new(),
        }
    }
}

impl ViewRbacPolicy {
    pub fn can_edit_field(&self, field_key: &str) -> bool {
        let role_ok = *self.role_can_edit.get(&self.active_role).unwrap_or(&false);
        role_ok && !self.locked_fields.contains(field_key)
    }

    pub fn is_field_visible(&self, field_key: &str) -> bool {
        !self.hidden_fields.contains(field_key)
    }
}

// ── Field Config Draft & Rollup ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollupAgg {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

impl RollupAgg {
    pub fn label(self) -> &'static str {
        match self {
            Self::Count => "计数",
            Self::Sum => "求和",
            Self::Avg => "平均值",
            Self::Min => "最小值",
            Self::Max => "最大值",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Self::Count => Self::Sum,
            Self::Sum => Self::Avg,
            Self::Avg => Self::Min,
            Self::Min => Self::Max,
            Self::Max => Self::Count,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomFieldConfig {
    pub field: BaseField,
    pub rollup_agg: RollupAgg,
}

// ── Master BaseExtrasState ───────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct BaseExtrasState {
    /// Selected record for quick inspect drawer across Gallery / Calendar / Gantt / Hierarchy.
    pub inspected_record_id: Option<u64>,

    /// Calendar view active year/month.
    pub calendar_year: i32,
    pub calendar_month: u32,

    /// Gantt start-day offset per record_id (relative to timeline anchor) + dependencies `(pred_id, succ_id)`.
    pub gantt_start_offsets: HashMap<u64, i32>,
    pub gantt_dependencies: Vec<(u64, u64)>,

    /// Hierarchy parent mapping (`child_id -> parent_id`) + collapsed parent record IDs.
    pub hierarchy_parents: HashMap<u64, u64>,
    pub hierarchy_collapsed: HashSet<u64>,

    /// Form builder / public form fill state.
    pub form: BaseFormState,

    /// Multi-level grouping state (0, 1, or 2 levels) + collapsed group keys.
    pub group_primary: Option<BaseGroupField>,
    pub group_secondary: Option<BaseGroupField>,
    pub collapsed_groups: HashSet<String>,

    /// Field Config Modal state & per-table configured `BaseField`s.
    pub field_config_open: bool,
    pub table_fields: HashMap<u64, Vec<CustomFieldConfig>>,
    pub draft_field_name: String,
    pub draft_field_type: FieldType,
    pub draft_formula_expr: String,
    pub draft_target_table_id: Option<u64>,
    pub draft_rollup_agg: RollupAgg,

    /// Automation panel state.
    pub automation_panel_open: bool,
    pub automations: Vec<BaseAutomationRule>,
    pub automation_logs: Vec<String>,

    /// View-level RBAC panel state.
    pub rbac_panel_open: bool,
    pub view_rbac: HashMap<BaseViewMode, ViewRbacPolicy>,

    /// Next synthetic ID counter for rules/fields/tables.
    pub next_id: u64,
}

impl Default for BaseExtrasState {
    fn default() -> Self {
        let mut gantt_start_offsets = HashMap::new();
        gantt_start_offsets.insert(1, 0);
        gantt_start_offsets.insert(2, 3);
        gantt_start_offsets.insert(3, 6);
        gantt_start_offsets.insert(4, 2);
        gantt_start_offsets.insert(5, 8);
        gantt_start_offsets.insert(6, 5);

        let mut hierarchy_parents = HashMap::new();
        hierarchy_parents.insert(2, 1);
        hierarchy_parents.insert(3, 1);
        hierarchy_parents.insert(5, 4);

        let mut view_rbac = HashMap::new();
        for mode in [
            BaseViewMode::Grid,
            BaseViewMode::Kanban,
            BaseViewMode::Dashboard,
            BaseViewMode::Gallery,
            BaseViewMode::Calendar,
            BaseViewMode::Gantt,
            BaseViewMode::Hierarchy,
            BaseViewMode::Form,
        ] {
            view_rbac.insert(mode, ViewRbacPolicy::default());
        }

        Self {
            inspected_record_id: None,
            calendar_year: 2026,
            calendar_month: 6,
            gantt_start_offsets,
            gantt_dependencies: vec![(1, 2), (2, 3), (4, 5)],
            hierarchy_parents,
            hierarchy_collapsed: HashSet::new(),
            form: BaseFormState::default(),
            group_primary: None,
            group_secondary: None,
            collapsed_groups: HashSet::new(),
            field_config_open: false,
            table_fields: HashMap::new(),
            draft_field_name: "工时评分".to_string(),
            draft_field_type: FieldType::Formula,
            draft_formula_expr: "IF([Estimate] > 3, [Progress] * 2, [Progress])".to_string(),
            draft_target_table_id: None,
            draft_rollup_agg: RollupAgg::Sum,
            automation_panel_open: false,
            automations: vec![
                BaseAutomationRule {
                    id: 1,
                    name: "已完成记录自动同步 100% 进度".to_string(),
                    enabled: true,
                    trigger: AutomationTrigger::OnStatusChanged,
                    condition_field: "status".to_string(),
                    condition_value: "已完成".to_string(),
                    action: AutomationAction::MarkDoneAnd100,
                    run_count: 0,
                    last_result: "尚未运行".to_string(),
                },
                BaseAutomationRule {
                    id: 2,
                    name: "P0 高优需求通知群机器人".to_string(),
                    enabled: true,
                    trigger: AutomationTrigger::OnPriorityChanged,
                    condition_field: "priority".to_string(),
                    condition_value: "P0".to_string(),
                    action: AutomationAction::SendWebhookNotice,
                    run_count: 0,
                    last_result: "尚未运行".to_string(),
                },
            ],
            automation_logs: Vec::new(),
            rbac_panel_open: false,
            view_rbac,
            next_id: 100,
        }
    }
}

// ── Core Engine Bridge (`openlark-core::base_engine`) ────────────────────────────────

pub fn default_schema_fields(table_id: u64) -> Vec<CustomFieldConfig> {
    let mk = |id: u64, name: &str, ft: FieldType, primary: bool, pos: i32, opts: &[&str]| {
        CustomFieldConfig {
            field: BaseField {
                id,
                table_id,
                target_table_id: None,
                link_field_id: None,
                lookup_field_id: None,
                name: name.to_string(),
                field_type: ft,
                is_primary: primary,
                description: None,
                options: opts.iter().map(|s| s.to_string()).collect(),
                option_colors: Vec::new(),
                formula: None,
                position: pos,
                multiple: false,
                default_value: None,
            },
            rollup_agg: RollupAgg::Count,
        }
    };
    vec![
        mk(FIELD_ID_TITLE, "Title", FieldType::Text, true, 0, &[]),
        mk(
            FIELD_ID_STATUS,
            "Status",
            FieldType::Select,
            false,
            1,
            &["待开始", "进行中", "评审中", "已完成"],
        ),
        mk(
            FIELD_ID_PRIORITY,
            "Priority",
            FieldType::Select,
            false,
            2,
            &["P0", "P1", "P2", "P3"],
        ),
        mk(FIELD_ID_OWNER, "Owner", FieldType::Person, false, 3, &[]),
        mk(FIELD_ID_ESTIMATE, "Estimate", FieldType::Number, false, 4, &[]),
        mk(FIELD_ID_PROGRESS, "Progress", FieldType::Progress, false, 5, &[]),
        mk(FIELD_ID_DUE_DATE, "DueDate", FieldType::Date, false, 6, &[]),
        mk(FIELD_ID_MODULE, "Module", FieldType::Select, false, 7, &[]),
        mk(FIELD_ID_DONE, "Done", FieldType::Checkbox, false, 8, &[]),
    ]
}

pub fn build_engine_fields_and_records(
    table: &BaseTable,
    extras: &BaseExtrasState,
) -> (Vec<BaseField>, Vec<BaseRichRecord>) {
    let fields: Vec<BaseField> = extras
        .table_fields
        .get(&table.doc_id)
        .cloned()
        .unwrap_or_else(|| default_schema_fields(table.doc_id))
        .into_iter()
        .map(|c| c.field)
        .collect();

    let records = table
        .records
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            let mut cells = BTreeMap::new();
            cells.insert(FIELD_ID_TITLE.to_string(), BaseCellValue::Text(r.title.clone()));
            cells.insert(
                FIELD_ID_STATUS.to_string(),
                BaseCellValue::Text(r.status.label().to_string()),
            );
            cells.insert(
                FIELD_ID_PRIORITY.to_string(),
                BaseCellValue::Text(r.priority.clone()),
            );
            cells.insert(FIELD_ID_OWNER.to_string(), BaseCellValue::Text(r.owner.clone()));
            cells.insert(
                FIELD_ID_ESTIMATE.to_string(),
                BaseCellValue::Number(r.estimate_days as f64),
            );
            cells.insert(
                FIELD_ID_PROGRESS.to_string(),
                BaseCellValue::Number(r.progress as f64),
            );
            cells.insert(
                FIELD_ID_DUE_DATE.to_string(),
                BaseCellValue::Text(r.due_date.clone()),
            );
            cells.insert(
                FIELD_ID_MODULE.to_string(),
                BaseCellValue::Text(r.module_tag.clone()),
            );
            cells.insert(FIELD_ID_DONE.to_string(), BaseCellValue::Bool(r.done));
            BaseRichRecord {
                id: r.id,
                base_id: table.doc_id,
                table_id: table.doc_id,
                cells,
                position: idx as i32,
                creator_id: Some(1),
                created_at: None,
                updated_at: None,
            }
        })
        .collect();

    (fields, records)
}

pub fn compute_multilevel_groups(
    table: &BaseTable,
    visible_ids: &HashSet<u64>,
    extras: &BaseExtrasState,
) -> Vec<RecordGroup> {
    let mut group_ids = Vec::new();
    if let Some(p) = extras.group_primary {
        group_ids.push(p.field_id());
    }
    if let Some(s) = extras.group_secondary {
        if Some(s) != extras.group_primary {
            group_ids.push(s.field_id());
        }
    }
    if group_ids.is_empty() {
        return Vec::new();
    }
    let (fields, all_records) = build_engine_fields_and_records(table, extras);
    let filtered: Vec<BaseRichRecord> = all_records
        .into_iter()
        .filter(|r| visible_ids.contains(&r.id))
        .collect();
    let opts = QueryRecordsOptions {
        filters: None,
        sorts: Vec::new(),
        search: None,
        group_by: None,
        groups: group_ids,
        limit: None,
        offset: None,
    };
    query_records(&filtered, &fields, &opts).groups
}

pub fn evaluate_formula_preview(expr: &str, sample: Option<&BaseRecord>) -> Result<String, String> {
    if !formula_valid(expr) {
        return Err("公式语法错误".to_string());
    }
    let mut env = HashMap::new();
    if let Some(rec) = sample {
        env.insert("title".to_string(), BaseFormulaValue::Text(rec.title.clone()));
        env.insert(
            "status".to_string(),
            BaseFormulaValue::Text(rec.status.label().to_string()),
        );
        env.insert("priority".to_string(), BaseFormulaValue::Text(rec.priority.clone()));
        env.insert("owner".to_string(), BaseFormulaValue::Text(rec.owner.clone()));
        env.insert(
            "estimate".to_string(),
            BaseFormulaValue::Number(rec.estimate_days as f64),
        );
        env.insert(
            "progress".to_string(),
            BaseFormulaValue::Number(rec.progress as f64),
        );
        env.insert("done".to_string(), BaseFormulaValue::Bool(rec.done));
    } else {
        env.insert("estimate".to_string(), BaseFormulaValue::Number(5.0));
        env.insert("progress".to_string(), BaseFormulaValue::Number(60.0));
    }
    match eval_base_formula(expr, &env) {
        Ok(BaseFormulaValue::Null) => Ok("空".to_string()),
        Ok(BaseFormulaValue::Bool(b)) => Ok(if b { "true" } else { "false" }.to_string()),
        Ok(BaseFormulaValue::Number(n)) => {
            if (n - n.round()).abs() < 1e-6 {
                Ok(format!("{}", n.round() as i64))
            } else {
                Ok(format!("{n:.2}"))
            }
        }
        Ok(BaseFormulaValue::Text(s)) => Ok(s),
        Err(e) => Err(e.to_string()),
    }
}

// ── State Mutation Methods on `OpenLarkAppView` ──────────────────────────────────────

impl OpenLarkAppView {
    pub fn active_base_table(&self) -> Option<&BaseTable> {
        self.snapshot
            .bases
            .iter()
            .find(|b| b.doc_id == self.active_base_doc_id)
            .or_else(|| self.snapshot.bases.first())
    }

    pub fn active_base_table_mut(&mut self) -> Option<&mut BaseTable> {
        let doc_id = self.active_base_doc_id;
        if let Some(pos) = self.snapshot.bases.iter().position(|b| b.doc_id == doc_id) {
            self.snapshot.bases.get_mut(pos)
        } else {
            self.snapshot.bases.first_mut()
        }
    }

    /// Add a brand new table to the current Base and switch to it.
    pub fn add_base_table(&mut self, name: Option<&str>, cx: &mut Context<Self>) -> u64 {
        // Real tables need a document entry with a workspace-wide identifier.
        if !self.is_demo() {
            let title = name.map(str::trim).filter(|n| !n.is_empty())
                .map(str::to_owned).unwrap_or_else(|| format!("数据表 {}", self.snapshot.bases.len()+1));
            self.create_new_item(&title, "base", cx);
            let id = self.active_base_doc_id;
            self.base_extras.table_fields.insert(id, default_schema_fields(id));
            return id;
        }
        let next_doc_id = openlark_core::project::next_id(&self.snapshot);
        let idx = self.snapshot.bases.len() + 1;
        let table_name = name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("数据表 {idx}"));
        let starter_record = BaseRecord {
            id: 1,
            title: format!("{table_name} · 初始事项"),
            owner: self.snapshot.user.name.clone(),
            status: BaseStatus::Todo,
            priority: "P1".to_string(),
            estimate_days: 2,
            progress: 0,
            due_date: format!(
                "{:04}-{:02}-15",
                self.base_extras.calendar_year, self.base_extras.calendar_month
            ),
            done: false,
            module_tag: "Base".to_string(),
        };
        self.snapshot.bases.push(BaseTable {
            doc_id: next_doc_id,
            name: table_name.clone(),
            revision: 1,
            records: vec![starter_record],
        });
        self.active_base_doc_id = next_doc_id;
        self.selected_base_row = 0;
        self.base_extras
            .table_fields
            .insert(next_doc_id, default_schema_fields(next_doc_id));
        self.push_toast(
            &format!("已新建数据表「{table_name}」"),
            ToastKind::Success,
            cx,
        );
        next_doc_id
    }

    pub fn switch_base_table(&mut self, doc_id: u64) {
        if self.snapshot.bases.iter().any(|b| b.doc_id == doc_id) {
            self.commit_base_inline_edit();
            self.active_base_doc_id = doc_id;
            self.selected_base_row = 0;
            self.base_extras.inspected_record_id = None;
        }
    }

    pub fn base_calendar_step_month(&mut self, delta: i32) {
        let mut y = self.base_extras.calendar_year;
        let mut m = self.base_extras.calendar_month as i32 + delta;
        while m > 12 {
            m -= 12;
            y += 1;
        }
        while m < 1 {
            m += 12;
            y -= 1;
        }
        self.base_extras.calendar_year = y;
        self.base_extras.calendar_month = m as u32;
    }

    pub fn base_add_record_on_date(&mut self, due_date: &str, cx: &mut Context<Self>) -> Option<u64> {
        self.push_base_undo();
        let new_id = self.new_record_id();
        let owner = self.snapshot.user.name.clone();
        let table = self.active_base_table_mut()?;
        table.records.push(BaseRecord {
            id: new_id,
            title: format!("日程事项 ({due_date})"),
            owner,
            status: BaseStatus::Todo,
            priority: "P1".to_string(),
            estimate_days: 2,
            progress: 0,
            due_date: due_date.to_string(),
            done: false,
            module_tag: "Calendar".to_string(),
        });
        table.revision += 1;
        let new_id = self.share_new_base_record(new_id);
        self.base_extras.inspected_record_id = Some(new_id);
        self.push_toast(&format!("已在 {due_date} 新增记录"), ToastKind::Success, cx);
        Some(new_id)
    }

    pub fn gantt_shift_record(&mut self, record_id: u64, delta_days: i32) {
        let entry = self
            .base_extras
            .gantt_start_offsets
            .entry(record_id)
            .or_insert(0);
        *entry = (*entry + delta_days).clamp(0, 24);
    }

    pub fn gantt_resize_record(&mut self, record_id: u64, delta_days: i32) {
        self.push_base_undo();
        if let Some(table) = self.active_base_table_mut() {
            if let Some(rec) = table.records.iter_mut().find(|r| r.id == record_id) {
                let next = (rec.estimate_days as i32 + delta_days).clamp(1, 21) as u8;
                rec.estimate_days = next;
                table.revision += 1;
            }
        }
    }

    pub fn gantt_add_dependency(&mut self, from_id: u64, to_id: u64) -> bool {
        if from_id == to_id {
            return false;
        }
        if !self.base_extras.gantt_dependencies.contains(&(from_id, to_id)) {
            self.base_extras.gantt_dependencies.push((from_id, to_id));
            return true;
        }
        false
    }

    pub fn gantt_remove_dependency(&mut self, from_id: u64, to_id: u64) {
        self.base_extras
            .gantt_dependencies
            .retain(|&(a, b)| !(a == from_id && b == to_id));
    }

    pub fn toggle_hierarchy_collapse(&mut self, record_id: u64) {
        if !self.base_extras.hierarchy_collapsed.remove(&record_id) {
            self.base_extras.hierarchy_collapsed.insert(record_id);
        }
    }

    pub fn add_hierarchy_child(
        &mut self,
        parent_id: u64,
        title: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        self.push_base_undo();
        let owner = self.snapshot.user.name.clone();
        let new_id = self.new_record_id();
        let table = self.active_base_table_mut()?;
        let parent_title = table
            .records
            .iter()
            .find(|r| r.id == parent_id)
            .map(|r| r.title.clone())
            .unwrap_or_else(|| format!("#{parent_id}"));
        let child_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("子任务 · {parent_title}"));
        table.records.push(BaseRecord {
            id: new_id,
            title: child_title,
            owner,
            status: BaseStatus::Todo,
            priority: "P1".to_string(),
            estimate_days: 2,
            progress: 0,
            due_date: openlark_core::project::today(),
            done: false,
            module_tag: "Subtask".to_string(),
        });
        table.revision += 1;
        let new_id = self.share_new_base_record(new_id);
        self.base_extras.hierarchy_parents.insert(new_id, parent_id);
        self.base_extras.hierarchy_collapsed.remove(&parent_id);
        self.push_toast("已添加子级记录", ToastKind::Success, cx);
        Some(new_id)
    }

    /// Submit the interactive Base Form, applying conditional visibility rules and inserting a real `BaseRecord`.
    pub fn submit_base_form(&mut self, cx: &mut Context<Self>) -> Option<u64> {
        let form = self.base_extras.form.clone();
        let escalation_visible = form.is_field_visible("escalation_reason");
        let base_title = if form.draft_title.trim().is_empty() {
            "表单提交记录".to_string()
        } else {
            form.draft_title.trim().to_string()
        };
        let final_title = if escalation_visible && !form.draft_escalation_reason.trim().is_empty() {
            format!("{base_title} [加急: {}]", form.draft_escalation_reason.trim())
        } else {
            base_title
        };
        self.push_base_undo();
        let new_id = self.new_record_id();
        let table = self.active_base_table_mut()?;
        let done = form.draft_status == BaseStatus::Done;
        table.records.push(BaseRecord {
            id: new_id,
            title: final_title,
            owner: form.draft_owner.clone(),
            status: form.draft_status,
            priority: form.draft_priority.clone(),
            estimate_days: form.draft_estimate_days.max(1),
            progress: if done { 100 } else { 0 },
            due_date: form.draft_due_date.clone(),
            done,
            module_tag: form.draft_module_tag.clone(),
        });
        table.revision += 1;
        let new_id = self.share_new_base_record(new_id);
        self.base_extras.form.submissions_count += 1;
        self.base_extras.form.last_submitted_record_id = Some(new_id);
        self.push_toast(
            &format!("表单提交成功，已创建记录 #{new_id}"),
            ToastKind::Success,
            cx,
        );
        Some(new_id)
    }

    /// Add a configured field (supporting all 23 `FieldType`s, formula, relation/lookup/rollup) to active table.
    pub fn add_configured_base_field(&mut self, cx: &mut Context<Self>) -> u64 {
        let doc_id = self.active_base_doc_id;
        let fields = self
            .base_extras
            .table_fields
            .entry(doc_id)
            .or_insert_with(|| default_schema_fields(doc_id));
        let fid = fields.iter().map(|f| f.field.id).max().unwrap_or(20) + 1;
        let ft = self.base_extras.draft_field_type;
        let name = if self.base_extras.draft_field_name.trim().is_empty() {
            format!("{}_{fid}", field_type_label(ft))
        } else {
            self.base_extras.draft_field_name.trim().to_string()
        };
        let formula = if ft == FieldType::Formula {
            Some(self.base_extras.draft_formula_expr.clone())
        } else {
            None
        };
        let target_table_id = if matches!(ft, FieldType::Link | FieldType::Lookup) {
            self.base_extras
                .draft_target_table_id
                .or_else(|| self.snapshot.bases.first().map(|b| b.doc_id))
        } else {
            None
        };
        let pos = fields.len() as i32;
        fields.push(CustomFieldConfig {
            field: BaseField {
                id: fid,
                table_id: doc_id,
                target_table_id,
                link_field_id: if ft == FieldType::Lookup { Some(1) } else { None },
                lookup_field_id: if ft == FieldType::Lookup { Some(FIELD_ID_ESTIMATE) } else { None },
                name: name.clone(),
                field_type: ft,
                is_primary: false,
                description: Some(format!("类型: {}", field_type_label(ft))),
                options: Vec::new(),
                option_colors: Vec::new(),
                formula,
                position: pos,
                multiple: matches!(ft, FieldType::MultiSelect | FieldType::Link),
                default_value: None,
            },
            rollup_agg: self.base_extras.draft_rollup_agg,
        });
        self.push_toast(
            &format!("已添加字段「{name}」({})", field_type_label(ft)),
            ToastKind::Success,
            cx,
        );
        fid
    }

    pub fn add_base_automation_rule(&mut self, cx: &mut Context<Self>) -> u64 {
        let id = self.base_extras.next_id;
        self.base_extras.next_id += 1;
        self.base_extras.automations.push(BaseAutomationRule {
            id,
            name: format!("自定义自动化 #{id}"),
            enabled: true,
            trigger: AutomationTrigger::OnRecordCreated,
            condition_field: "priority".to_string(),
            condition_value: "P1".to_string(),
            action: AutomationAction::AssignCurrentUser,
            run_count: 0,
            last_result: "等待运行".to_string(),
        });
        self.push_toast(&format!("已新建自动化规则 #{id}"), ToastKind::Success, cx);
        id
    }

    /// Test-run an automation rule against live records in the active BaseTable.
    pub fn test_run_base_automation(&mut self, rule_id: u64, cx: &mut Context<Self>) -> usize {
        let Some(rule) = self
            .base_extras
            .automations
            .iter()
            .find(|r| r.id == rule_id)
            .cloned()
        else {
            return 0;
        };

        let mut matched = 0usize;
        let owner = self.snapshot.user.name.clone();
        if let Some(table) = self.active_base_table_mut() {
            for rec in &mut table.records {
                let cond_ok = match rule.condition_field.as_str() {
                    "status" => rec.status.label() == rule.condition_value,
                    "priority" => rec.priority.eq_ignore_ascii_case(&rule.condition_value),
                    "owner" => rec.owner.eq_ignore_ascii_case(&rule.condition_value),
                    _ => true,
                };
                if cond_ok {
                    matched += 1;
                    match rule.action {
                        AutomationAction::MarkDoneAnd100 => {
                            rec.done = true;
                            rec.progress = 100;
                        }
                        AutomationAction::AssignCurrentUser => {
                            rec.owner.clone_from(&owner);
                        }
                        AutomationAction::EscalatePriorityP0 => {
                            rec.priority = "P0".to_string();
                        }
                        AutomationAction::SendWebhookNotice => {}
                    }
                }
            }
            if matched > 0 {
                table.revision += 1;
            }
        }

        let summary = format!(
            "命中 {matched} 条记录 · 执行「{}」",
            rule.action.label()
        );
        if let Some(r_mut) = self
            .base_extras
            .automations
            .iter_mut()
            .find(|r| r.id == rule_id)
        {
            r_mut.run_count += 1;
            r_mut.last_result = summary.clone();
        }
        self.base_extras
            .automation_logs
            .insert(0, format!("[{}] {}", rule.name, summary));
        self.base_extras.automation_logs.truncate(20);
        self.push_toast(
            &format!("自动化试运行完成：{summary}"),
            ToastKind::Success,
            cx,
        );
        matched
    }

    pub fn active_view_rbac(&self) -> ViewRbacPolicy {
        self.base_extras
            .view_rbac
            .get(&self.base_mode)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_view_rbac_role(&mut self, mode: BaseViewMode, role: BaseViewRole) {
        let policy = self.base_extras.view_rbac.entry(mode).or_default();
        policy.active_role = role;
    }

    pub fn toggle_view_rbac_field_hidden(&mut self, mode: BaseViewMode, field_key: &str) {
        let policy = self.base_extras.view_rbac.entry(mode).or_default();
        if !policy.hidden_fields.remove(field_key) {
            policy.hidden_fields.insert(field_key.to_string());
        }
    }

    pub fn toggle_view_rbac_field_locked(&mut self, mode: BaseViewMode, field_key: &str) {
        let policy = self.base_extras.view_rbac.entry(mode).or_default();
        if !policy.locked_fields.remove(field_key) {
            policy.locked_fields.insert(field_key.to_string());
        }
    }
}

// ── Multi-Table Tabs Bar ─────────────────────────────────────────────────────────────

pub fn render_table_tabs_bar(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_add_tbl = entity.clone();
    let mut tabs = h_flex().items_center().gap(4.0).overflow_hidden();

    for (idx, tbl) in view.snapshot.bases.iter().enumerate() {
        let active = tbl.doc_id == view.active_base_doc_id
            || (idx == 0
                && !view
                    .snapshot
                    .bases
                    .iter()
                    .any(|b| b.doc_id == view.active_base_doc_id));
        let tid = tbl.doc_id;
        let e_sw = entity.clone();
        tabs = tabs.child(
            h_flex()
                .id(("base-table-tab", idx))
                .h(26.0)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .rounded(5.0)
                .cursor_pointer()
                .bg(if active {
                    theme.canvas_bg
                } else {
                    Color::TRANSPARENT
                })
                .when(active, |d| {
                    d.border_1().border_color(theme.kit.border_strong)
                })
                .hover(move |s| {
                    if active {
                        s.bg(theme.canvas_bg)
                    } else {
                        s.bg(theme.hover_bg)
                    }
                })
                .on_click(move |_, _, app| {
                    e_sw.update(app, |this, tcx| {
                        this.switch_base_table(tid);
                        tcx.notify();
                    });
                })
                .child(icons::base_color(13.0))
                .child(
                    text(tbl.name.clone())
                        .size(12.0)
                        .weight(if active { 600 } else { 500 })
                        .color(if active {
                            theme.kit.text_primary
                        } else {
                            theme.kit.text_secondary
                        }),
                )
                .child(
                    text(format!("{}", tbl.records.len()))
                        .size(10.5)
                        .color(theme.kit.text_muted),
                ),
        );
    }

    h_flex()
        .id("base-table-tabs-bar")
        .w_full()
        .h(28.0)
        .flex_shrink_0()
        .px(12.0)
        .gap(8.0)
        .items_center()
        .justify_between()
        .bg(theme.sidebar_bg)
        .child(
            h_flex()
                .items_center()
                .gap(6.0)
                .child(tabs)
                .child(
                    h_flex()
                        .id("base-add-table-btn")
                        .h(24.0)
                        .px(8.0)
                        .gap(4.0)
                        .items_center()
                        .rounded(5.0)
                        .cursor_pointer()
                        .border_1()
                        .border_color(theme.kit.border)
                        .bg(theme.canvas_bg)
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_add_tbl.update(app, |this, tcx| {
                                this.add_base_table(None, tcx);
                                tcx.notify();
                            });
                        })
                        .child(icons::add(11.0, theme.kit.accent))
                        .child(
                            text("新建数据表")
                                .size(11.5)
                                .weight(500)
                                .color(theme.kit.accent),
                        ),
                ),
        )
        .child(
            text(format!("共 {} 张数据表", view.snapshot.bases.len()))
                .size(11.0)
                .color(theme.kit.text_muted),
        )
}

// ── Multi-level Grouping Renderer (Grid) ─────────────────────────────────────────────

pub fn render_multilevel_grouped_grid(
    view: &OpenLarkAppView,
    table: &BaseTable,
    visible: &[&BaseRecord],
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let visible_ids: HashSet<u64> = visible.iter().map(|r| r.id).collect();
    let rec_by_id: HashMap<u64, &BaseRecord> = visible.iter().map(|&r| (r.id, r)).collect();
    let groups = compute_multilevel_groups(table, &visible_ids, &view.base_extras);

    let mut container = v_flex().id("base-grouped-grid").w_full().p(12.0).gap(10.0);

    for (gi, grp) in groups.iter().enumerate() {
        let gkey = format!("L1:{}", grp.key);
        let collapsed = view.base_extras.collapsed_groups.contains(&gkey);
        let total_days: usize = grp
            .records
            .iter()
            .filter_map(|r| rec_by_id.get(&r.id))
            .map(|r| r.estimate_days as usize)
            .sum();
        let avg_prog: usize = if grp.records.is_empty() {
            0
        } else {
            grp.records
                .iter()
                .filter_map(|r| rec_by_id.get(&r.id))
                .map(|r| r.progress as usize)
                .sum::<usize>()
                / grp.records.len()
        };

        let e_tog = entity.clone();
        let gk_click = gkey.clone();
        let mut group_card = v_flex()
            .id(("base-group-l1", gi))
            .w_full()
            .rounded(8.0)
            .bg(theme.canvas_bg)
            .border_1()
            .border_color(theme.kit.border)
            .overflow_hidden()
            .child(
                h_flex()
                    .id(("base-group-l1-hdr", gi))
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .bg(theme.sidebar_bg)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.hover_bg))
                    .on_click(move |_, _, app| {
                        let k = gk_click.clone();
                        e_tog.update(app, |this, tcx| {
                            if !this.base_extras.collapsed_groups.remove(&k) {
                                this.base_extras.collapsed_groups.insert(k);
                            }
                            tcx.notify();
                        });
                    })
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(text(if collapsed { "▸" } else { "▾" }).size(12.0).color(theme.kit.text_muted))
                            .child(
                                text(grp.label.clone())
                                    .size(13.0)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                h_flex()
                                    .px(6.0)
                                    .py(1.0)
                                    .rounded_full()
                                    .bg(theme.active_bg)
                                    .child(
                                        text(format!("{} 条", grp.records.len()))
                                            .size(11.0)
                                            .weight(600)
                                            .color(theme.kit.accent),
                                    ),
                            ),
                    )
                    .child(
                        text(format!("估时合计 {total_days}d · 平均进度 {avg_prog}%"))
                            .size(11.5)
                            .color(theme.kit.text_secondary),
                    ),
            );

        if !collapsed {
            if !grp.sub_groups.is_empty() {
                for (si, sub) in grp.sub_groups.iter().enumerate() {
                    let skey = format!("L2:{}:{}", grp.key, sub.key);
                    let sub_collapsed = view.base_extras.collapsed_groups.contains(&skey);
                    let sub_days: usize = sub
                        .records
                        .iter()
                        .filter_map(|r| rec_by_id.get(&r.id))
                        .map(|r| r.estimate_days as usize)
                        .sum();
                    let e_sub = entity.clone();
                    let sk_click = skey.clone();

                    group_card = group_card
                        .child(div().w_full().h(1.0).bg(theme.kit.border))
                        .child(
                            h_flex()
                                .id(("base-group-l2-hdr", gi * 100 + si))
                                .w_full()
                                .h(30.0)
                                .pl(28.0)
                                .pr(12.0)
                                .gap(6.0)
                                .items_center()
                                .justify_between()
                                .bg(if dark {
                                    Color::rgb_u8(34, 38, 44)
                                } else {
                                    Color::rgb_u8(248, 249, 251)
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    let k = sk_click.clone();
                                    e_sub.update(app, |this, tcx| {
                                        if !this.base_extras.collapsed_groups.remove(&k) {
                                            this.base_extras.collapsed_groups.insert(k);
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    h_flex()
                                        .gap(6.0)
                                        .items_center()
                                        .child(
                                            text(if sub_collapsed { "▸" } else { "▾" })
                                                .size(11.0)
                                                .color(theme.kit.text_muted),
                                        )
                                        .child(
                                            text(sub.label.clone())
                                                .size(12.0)
                                                .weight(600)
                                                .color(theme.kit.text_secondary),
                                        )
                                        .child(
                                            text(format!("({} 条)", sub.records.len()))
                                                .size(11.0)
                                                .color(theme.kit.text_muted),
                                        ),
                                )
                                .child(
                                    text(format!("估时 {sub_days}d"))
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                ),
                        );

                    if !sub_collapsed {
                        for rr in &sub.records {
                            if let Some(&rec) = rec_by_id.get(&rr.id) {
                                group_card = group_card.child(render_compact_record_row(
                                    rec,
                                    40.0,
                                    dark,
                                    theme,
                                    entity.clone(),
                                ));
                            }
                        }
                    }
                }
            } else {
                for rr in &grp.records {
                    if let Some(&rec) = rec_by_id.get(&rr.id) {
                        group_card = group_card.child(render_compact_record_row(
                            rec,
                            16.0,
                            dark,
                            theme,
                            entity.clone(),
                        ));
                    }
                }
            }
        }
        container = container.child(group_card);
    }

    container
}

fn render_compact_record_row(
    rec: &BaseRecord,
    left_pad: f32,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let rid = rec.id;
    let e_adv = entity.clone();
    let e_done = entity;
    let (p_bg, p_fg) = priority_badge_colors(&rec.priority, dark);
    h_flex()
        .id(("base-grp-row", rid as usize))
        .w_full()
        .h(34.0)
        .pl(left_pad)
        .pr(12.0)
        .gap(10.0)
        .items_center()
        .border_1()
        .border_color(theme.kit.border)
        .hover(|s| s.bg(theme.hover_bg))
        .child(
            h_flex()
                .size(18.0)
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_done.update(app, |this, tcx| {
                        this.toggle_base_record_done(rid, tcx);
                        tcx.notify();
                    });
                })
                .child(icons::todo_box(
                    rec.done,
                    14.0,
                    theme.kit.accent,
                    theme.kit.border_strong,
                )),
        )
        .child(
            div().flex_1().overflow_hidden().child(
                text(rec.title.clone())
                    .size(12.5)
                    .weight(500)
                    .color(theme.kit.text_primary),
            ),
        )
        .child(
            h_flex()
                .px(6.0)
                .py(1.5)
                .rounded(4.0)
                .bg(p_bg)
                .child(text(rec.priority.clone()).size(10.5).weight(600).color(p_fg)),
        )
        .child(
            text(rec.owner.clone())
                .size(11.5)
                .color(theme.kit.text_secondary),
        )
        .child(
            h_flex()
                .px(7.0)
                .py(2.0)
                .rounded(10.0)
                .bg(theme.active_bg)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_adv.update(app, |this, tcx| {
                        this.advance_base_record_status(rid, tcx);
                        tcx.notify();
                    });
                })
                .child(
                    text(rec.status.label())
                        .size(11.0)
                        .weight(600)
                        .color(theme.kit.accent),
                ),
        )
        .child(
            text(format!("{}d · {}%", rec.estimate_days, rec.progress))
                .size(11.0)
                .color(theme.kit.text_muted),
        )
}

// ── 1. Gallery View ──────────────────────────────────────────────────────────────────

pub fn render_gallery_view(
    view: &OpenLarkAppView,
    visible: &[&BaseRecord],
    profile: LayoutProfile,
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let cols = match profile.mode {
        LayoutMode::Compact => 1,
        LayoutMode::Medium => 2,
        LayoutMode::Expanded => 3,
    };

    let mut grid = v_flex().id("base-gallery-view").w_full().p(16.0).gap(12.0);
    let e_add = entity.clone();

    grid = grid.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text(format!("画册视图 · 共 {} 张卡片", visible.len()))
                    .size(13.0)
                    .weight(600)
                    .color(theme.kit.text_primary),
            )
            .child(
                h_flex()
                    .id("base-gallery-add-card")
                    .h(28.0)
                    .px(10.0)
                    .gap(5.0)
                    .items_center()
                    .rounded(6.0)
                    .bg(theme.kit.accent)
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_add.update(app, |this, tcx| {
                            this.add_base_record_with_title("画册新卡片", tcx);
                            tcx.notify();
                        });
                    })
                    .child(icons::add(12.0, Color::WHITE))
                    .child(text("新增卡片").size(12.0).weight(600).color(Color::WHITE)),
            ),
    );

    for chunk in visible.chunks(cols) {
        let mut row = h_flex().w_full().gap(12.0).items_stretch();
        for &rec in chunk {
            let rid = rec.id;
            let selected = view.base_extras.inspected_record_id == Some(rid);
            let cover = status_accent_color(rec.status, theme);
            let (pri_bg, pri_fg) = priority_badge_colors(&rec.priority, dark);
            let e_ins = entity.clone();
            let e_adv = entity.clone();
            let prog_ratio = (rec.progress as f32 / 100.0).clamp(0.0, 1.0);
            let mut prog_bar = div().h(5.0).rounded_full().bg(cover);
            prog_bar.style().width = Length::Percent(prog_ratio);

            row = row.child(
                v_flex()
                    .id(("base-gallery-card", rid as usize))
                    .flex_1()
                    .min_w(180.0)
                    .rounded(10.0)
                    .bg(theme.canvas_bg)
                    .border_width(if selected { 1.5 } else { 1.0 })
                    .border_color(if selected {
                        theme.kit.accent
                    } else {
                        theme.kit.border
                    })
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme.kit.accent))
                    .on_click(move |_, _, app| {
                        e_ins.update(app, |this, tcx| {
                            this.base_extras.inspected_record_id = Some(rid);
                            tcx.notify();
                        });
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .h(46.0)
                            .px(12.0)
                            .items_center()
                            .justify_between()
                            .bg(tint(cover, if dark { 0.28 } else { 0.14 }))
                            .child(
                                h_flex()
                                    .px(7.0)
                                    .py(2.0)
                                    .rounded_full()
                                    .bg(cover)
                                    .child(
                                        text(rec.module_tag.clone())
                                            .size(10.5)
                                            .weight(600)
                                            .color(Color::WHITE),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .px(6.0)
                                    .py(2.0)
                                    .rounded(4.0)
                                    .bg(pri_bg)
                                    .child(
                                        text(rec.priority.clone())
                                            .size(10.5)
                                            .weight(700)
                                            .color(pri_fg),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .p(12.0)
                            .gap(8.0)
                            .child(
                                text(rec.title.clone())
                                    .size(13.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        text(format!("负责人: {}", rec.owner))
                                            .size(11.5)
                                            .color(theme.kit.text_secondary),
                                    )
                                    .child(
                                        text(rec.due_date.clone())
                                            .size(11.0)
                                            .color(theme.kit.text_muted),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(5.0)
                                    .rounded_full()
                                    .bg(theme.sidebar_bg)
                                    .overflow_hidden()
                                    .child(prog_bar),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        h_flex()
                                            .id(("base-gallery-status", rid as usize))
                                            .px(8.0)
                                            .py(2.5)
                                            .rounded_full()
                                            .bg(tint(cover, 0.14))
                                            .cursor_pointer()
                                            .on_click(move |_, _, app| {
                                                e_adv.update(app, |this, tcx| {
                                                    this.advance_base_record_status(rid, tcx);
                                                    tcx.notify();
                                                });
                                            })
                                            .child(
                                                text(rec.status.label())
                                                    .size(11.0)
                                                    .weight(600)
                                                    .color(cover),
                                            ),
                                    )
                                    .child(
                                        text(format!("{}d · {}%", rec.estimate_days, rec.progress))
                                            .size(11.0)
                                            .color(theme.kit.text_muted),
                                    ),
                            ),
                    ),
            );
        }
        grid = grid.child(row);
    }

    if let Some(insp) = view
        .base_extras
        .inspected_record_id
        .and_then(|id| visible.iter().find(|r| r.id == id).copied())
    {
        grid = grid.child(render_record_inspect_banner(insp, theme, entity));
    }

    grid
}

// ── 2. Calendar View ─────────────────────────────────────────────────────────────────

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm returning 0 = Monday .. 6 = Sunday.
fn first_weekday_mon0(year: i32, month: u32) -> u32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sun0 = (y + y / 4 - y / 100 + y / 400 + t[(month - 1) as usize] + 1).rem_euclid(7) as u32;
    (sun0 + 6) % 7
}

pub fn render_calendar_view(
    view: &OpenLarkAppView,
    visible: &[&BaseRecord],
    _dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let year = view.base_extras.calendar_year;
    let month = view.base_extras.calendar_month;
    let total_days = days_in_month(year, month);
    let offset = first_weekday_mon0(year, month);

    // Map day -> records matching YYYY-MM-DD (or fallback day distribution when dates are in another month)
    let mut by_day: HashMap<u32, Vec<&BaseRecord>> = HashMap::new();
    let prefix = format!("{year:04}-{month:02}-");
    let mut matched_any = false;
    for &rec in visible {
        if let Some(rest) = rec.due_date.strip_prefix(&prefix) {
            if let Ok(day) = rest.chars().take(2).collect::<String>().parse::<u32>() {
                if (1..=total_days).contains(&day) {
                    by_day.entry(day).or_default().push(rec);
                    matched_any = true;
                }
            }
        }
    }
    if !matched_any {
        for (idx, &rec) in visible.iter().enumerate() {
            let day = (((idx as u32) * 3 + 2) % total_days) + 1;
            by_day.entry(day).or_default().push(rec);
        }
    }

    let e_prev = entity.clone();
    let e_next = entity.clone();

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(
                    h_flex()
                        .id("base-cal-prev-month")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .border_1()
                        .border_color(theme.kit.border)
                        .bg(theme.canvas_bg)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_prev.update(app, |this, tcx| {
                                this.base_calendar_step_month(-1);
                                tcx.notify();
                            });
                        })
                        .child(text("‹ 上月").size(12.0).color(theme.kit.text_primary)),
                )
                .child(
                    text(format!("{year} 年 {month:02} 月"))
                        .size(14.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .id("base-cal-next-month")
                        .h(26.0)
                        .px(8.0)
                        .items_center()
                        .rounded(5.0)
                        .border_1()
                        .border_color(theme.kit.border)
                        .bg(theme.canvas_bg)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.hover_bg))
                        .on_click(move |_, _, app| {
                            e_next.update(app, |this, tcx| {
                                this.base_calendar_step_month(1);
                                tcx.notify();
                            });
                        })
                        .child(text("下月 ›").size(12.0).color(theme.kit.text_primary)),
                ),
        )
        .child(
            text(format!("本月日程 · {} 条记录", visible.len()))
                .size(12.0)
                .color(theme.kit.text_secondary),
        );

    let mut weekday_row = h_flex().w_full().gap(4.0);
    for wd in ["周一", "周二", "周三", "周四", "周五", "周六", "周日"] {
        weekday_row = weekday_row.child(
            h_flex()
                .flex_1()
                .h(24.0)
                .items_center()
                .justify_center()
                .child(
                    text(wd)
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                ),
        );
    }

    let total_cells = (offset + total_days).div_ceil(7) * 7;
    let mut weeks_col = v_flex().w_full().gap(4.0);
    for week in 0..(total_cells / 7) {
        let mut row = h_flex().w_full().gap(4.0);
        for dow in 0..7 {
            let cell_idx = week * 7 + dow;
            if cell_idx < offset || cell_idx >= offset + total_days {
                row = row.child(
                    div()
                        .flex_1()
                        .min_h(82.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .opacity(0.45),
                );
                continue;
            }
            let day = cell_idx - offset + 1;
            let date_str = format!("{year:04}-{month:02}-{day:02}");
            let e_add = entity.clone();
            let date_for_add = date_str.clone();
            let mut cell = v_flex()
                .id(("base-cal-day", day as usize))
                .flex_1()
                .min_h(82.0)
                .p(6.0)
                .gap(4.0)
                .rounded(6.0)
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!("{day}"))
                                .size(11.5)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .id(("base-cal-add", day as usize))
                                .size(18.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover_bg))
                                .on_click(move |_, _, app| {
                                    let d = date_for_add.clone();
                                    e_add.update(app, |this, tcx| {
                                        this.base_add_record_on_date(&d, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::add(10.0, theme.kit.text_muted)),
                        ),
                );

            if let Some(recs) = by_day.get(&day) {
                for rec in recs.iter().take(3) {
                    let rid = rec.id;
                    let col = status_accent_color(rec.status, theme);
                    let e_ins = entity.clone();
                    cell = cell.child(
                        h_flex()
                            .id(("base-cal-pill", rid as usize))
                            .w_full()
                            .px(5.0)
                            .py(2.0)
                            .rounded(4.0)
                            .bg(tint(col, 0.16))
                            .border_1()
                            .border_color(tint(col, 0.35))
                            .cursor_pointer()
                            .overflow_hidden()
                            .on_click(move |_, _, app| {
                                e_ins.update(app, |this, tcx| {
                                    this.base_extras.inspected_record_id = Some(rid);
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(truncate(&rec.title, 10))
                                    .size(10.5)
                                    .weight(500)
                                    .color(col),
                            ),
                    );
                }
            }
            row = row.child(cell);
        }
        weeks_col = weeks_col.child(row);
    }

    let mut root = v_flex()
        .id("base-calendar-view")
        .w_full()
        .p(16.0)
        .gap(10.0)
        .child(header)
        .child(weekday_row)
        .child(weeks_col);

    if let Some(insp) = view
        .base_extras
        .inspected_record_id
        .and_then(|id| visible.iter().find(|r| r.id == id).copied())
    {
        root = root.child(render_record_inspect_banner(insp, theme, entity));
    }
    root
}

// ── 3. Gantt View (Duration Bars + Visual Dependency Connector Lines) ────────────────

struct GanttBarGeom {
    record_id: u64,
    row_idx: usize,
    start_day: f32,
    duration_days: f32,
    color: Color,
}

struct GanttDependencyCanvas {
    bars: Vec<GanttBarGeom>,
    deps: Vec<(u64, u64)>,
    total_days: f32,
    row_h: f32,
    arrow_color: Color,
}

impl Element for GanttDependencyCanvas {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from("base-gantt-dep-canvas"))
    }

    fn request_layout(
        &mut self,
        _id: Option<&ElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            width: Length::Percent(1.0),
            height: Length::Percent(1.0),
            ..Default::default()
        };
        (window.request_layout(style.to_taffy_style(), &[]), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&ElementId>,
        _bounds: Rect,
        _state: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&ElementId>,
        bounds: Rect,
        _state: &mut (),
        _pre: &mut (),
        _window: &mut Window,
        _cx: &mut App,
        painter: &mut dyn Painter,
    ) {
        let w = bounds.size.x.max(1.0);
        let day_w = w / self.total_days.max(1.0);
        let by_id: HashMap<u64, &GanttBarGeom> =
            self.bars.iter().map(|b| (b.record_id, b)).collect();

        for &(from_id, to_id) in &self.deps {
            let (Some(a), Some(b)) = (by_id.get(&from_id), by_id.get(&to_id)) else {
                continue;
            };
            let x1 = bounds.origin.x + (a.start_day + a.duration_days) * day_w;
            let y1 = bounds.origin.y + (a.row_idx as f32 + 0.5) * self.row_h;
            let x2 = bounds.origin.x + b.start_day * day_w;
            let y2 = bounds.origin.y + (b.row_idx as f32 + 0.5) * self.row_h;
            let elbow_x = (x1 + 10.0).max((x1 + x2) * 0.5);

            let p0 = Point2D::new(x1, y1);
            let p1 = Point2D::new(elbow_x, y1);
            let p2 = Point2D::new(elbow_x, y2);
            let p3 = Point2D::new(x2, y2);

            let line_col = self.arrow_color;
            painter.fill_oval(Rect::xywh(p0.x - 2.5, p0.y - 2.5, 5.0, 5.0), a.color);
            painter.stroke_line(p0, p1, line_col, 1.8);
            painter.stroke_line(p1, p2, line_col, 1.8);
            painter.stroke_line(p2, p3, line_col, 1.8);

            // Arrowhead pointing into successor bar left edge
            let tip = p3;
            let ah = 6.0;
            let dir = if x2 >= elbow_x { 1.0 } else { -1.0 };
            painter.fill_polygon(
                &[
                    tip,
                    Point2D::new(tip.x - dir * ah, tip.y - ah * 0.6),
                    Point2D::new(tip.x - dir * ah, tip.y + ah * 0.6),
                ],
                line_col,
            );
        }
    }
}

impl IntoElement for GanttDependencyCanvas {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

pub fn render_gantt_view(
    view: &OpenLarkAppView,
    visible: &[&BaseRecord],
    _dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let total_days: usize = 20;
    let row_h = 40.0_f32;
    let day_px = 34.0_f32;
    let timeline_w = (total_days as f32) * day_px;

    let mut scale_hdr = h_flex().w(timeline_w).h(30.0).items_center().bg(theme.sidebar_bg);
    for d in 1..=total_days {
        scale_hdr = scale_hdr.child(
            h_flex()
                .w(day_px)
                .h_full()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(theme.kit.border)
                .child(text(format!("D{d}")).size(10.5).color(theme.kit.text_muted)),
        );
    }

    let mut bars_geom = Vec::new();
    let mut left_rows = v_flex().w(220.0).flex_shrink_0();
    let mut track_rows = v_flex().w(timeline_w);

    for (idx, &rec) in visible.iter().enumerate() {
        let rid = rec.id;
        let start_day = *view
            .base_extras
            .gantt_start_offsets
            .get(&rid)
            .unwrap_or(&((idx as i32 * 2) % 10));
        let dur = (rec.estimate_days as i32).clamp(1, 14);
        let col = status_accent_color(rec.status, theme);
        bars_geom.push(GanttBarGeom {
            record_id: rid,
            row_idx: idx,
            start_day: start_day as f32,
            duration_days: dur as f32,
            color: col,
        });

        let e_left = entity.clone();
        let e_right = entity.clone();
        let e_shorter = entity.clone();
        let e_longer = entity.clone();
        let e_link = entity.clone();
        let next_rec_id = visible.get(idx + 1).map(|r| r.id);

        left_rows = left_rows.child(
            h_flex()
                .id(("base-gantt-task", rid as usize))
                .w_full()
                .h(row_h)
                .px(10.0)
                .gap(6.0)
                .items_center()
                .justify_between()
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    text(truncate(&rec.title, 12))
                        .size(12.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                )
                .child(
                    h_flex()
                        .gap(3.0)
                        .items_center()
                        .child(
                            h_flex()
                                .id(("base-gantt-shift-l", rid as usize))
                                .size(18.0)
                                .items_center()
                                .justify_center()
                                .rounded(3.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_left.update(app, |this, tcx| {
                                        this.gantt_shift_record(rid, -1);
                                        tcx.notify();
                                    });
                                })
                                .child(text("‹").size(11.0).color(theme.kit.text_secondary)),
                        )
                        .child(
                            h_flex()
                                .id(("base-gantt-shift-r", rid as usize))
                                .size(18.0)
                                .items_center()
                                .justify_center()
                                .rounded(3.0)
                                .bg(theme.sidebar_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_right.update(app, |this, tcx| {
                                        this.gantt_shift_record(rid, 1);
                                        tcx.notify();
                                    });
                                })
                                .child(text("›").size(11.0).color(theme.kit.text_secondary)),
                        )
                        .when_some(next_rec_id, |d, nid| {
                            d.child(
                                h_flex()
                                    .id(("base-gantt-link", rid as usize))
                                    .px(4.0)
                                    .h(18.0)
                                    .items_center()
                                    .rounded(3.0)
                                    .bg(theme.active_bg)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_link.update(app, |this, tcx| {
                                            this.gantt_add_dependency(rid, nid);
                                            tcx.notify();
                                        });
                                    })
                                    .child(text("依赖").size(9.5).color(theme.kit.accent)),
                            )
                        }),
                ),
        );

        let bar_left = (start_day as f32) * day_px;
        let bar_w = ((dur as f32) * day_px).max(46.0);
        track_rows = track_rows.child(
            div()
                .relative()
                .w(timeline_w)
                .h(row_h)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .id(("base-gantt-bar", rid as usize))
                        .absolute()
                        .left(bar_left)
                        .top(8.0)
                        .w(bar_w)
                        .h(24.0)
                        .px(6.0)
                        .gap(4.0)
                        .items_center()
                        .justify_between()
                        .rounded(5.0)
                        .bg(col)
                        .child(
                            h_flex()
                                .id(("base-gantt-dur-dec", rid as usize))
                                .size(14.0)
                                .items_center()
                                .justify_center()
                                .rounded(3.0)
                                .bg(Color::rgba_u8(255, 255, 255, 0.22))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_shorter.update(app, |this, tcx| {
                                        this.gantt_resize_record(rid, -1);
                                        tcx.notify();
                                    });
                                })
                                .child(text("-").size(10.0).weight(700).color(Color::WHITE)),
                        )
                        .child(
                            text(format!("{}d", dur))
                                .size(10.5)
                                .weight(700)
                                .color(Color::WHITE),
                        )
                        .child(
                            h_flex()
                                .id(("base-gantt-dur-inc", rid as usize))
                                .size(14.0)
                                .items_center()
                                .justify_center()
                                .rounded(3.0)
                                .bg(Color::rgba_u8(255, 255, 255, 0.22))
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_longer.update(app, |this, tcx| {
                                        this.gantt_resize_record(rid, 1);
                                        tcx.notify();
                                    });
                                })
                                .child(text("+").size(10.0).weight(700).color(Color::WHITE)),
                        ),
                ),
        );
    }

    let total_h = (visible.len().max(1) as f32) * row_h;
    let dep_overlay = div()
        .absolute()
        .top(0.0)
        .left(0.0)
        .w(timeline_w)
        .h(total_h)
        .child(GanttDependencyCanvas {
            bars: bars_geom,
            deps: view.base_extras.gantt_dependencies.clone(),
            total_days: total_days as f32,
            row_h,
            arrow_color: Color::rgb_u8(255, 136, 0),
        });

    let timeline_panel = v_flex()
        .flex_1()
        .overflow_hidden()
        .child(scale_hdr)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            div()
                .relative()
                .w(timeline_w)
                .h(total_h)
                .child(track_rows)
                .child(dep_overlay),
        );

    v_flex()
        .id("base-gantt-view")
        .w_full()
        .p(16.0)
        .gap(10.0)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(format!(
                        "甘特图 · {} 条任务 · {} 条依赖连线 (depends_on)",
                        visible.len(),
                        view.base_extras.gantt_dependencies.len()
                    ))
                    .size(13.0)
                    .weight(600)
                    .color(theme.kit.text_primary),
                )
                .child(
                    text("点击 ‹/› 移动排期 · 点击 -/+ 调整工期 · 点击「依赖」创建任务连线")
                        .size(11.0)
                        .color(theme.kit.text_muted),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .rounded(8.0)
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.kit.border)
                .overflow_hidden()
                .child(
                    v_flex()
                        .w(220.0)
                        .flex_shrink_0()
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            h_flex()
                                .w_full()
                                .h(30.0)
                                .px(10.0)
                                .items_center()
                                .bg(theme.sidebar_bg)
                                .border_1()
                                .border_color(theme.kit.border)
                                .child(
                                    text("任务名称 / 排期调节")
                                        .size(11.5)
                                        .weight(600)
                                        .color(theme.kit.text_secondary),
                                ),
                        )
                        .child(left_rows),
                )
                .child(timeline_panel),
        )
}

// ── 4. Hierarchy Tree View ───────────────────────────────────────────────────────────

pub fn flatten_hierarchy_rows<'a>(
    visible: &[&'a BaseRecord],
    parents: &HashMap<u64, u64>,
    collapsed: &HashSet<u64>,
) -> Vec<(&'a BaseRecord, usize, usize)> {
    let valid_ids: HashSet<u64> = visible.iter().map(|r| r.id).collect();
    let mut children_map: HashMap<Option<u64>, Vec<&'a BaseRecord>> = HashMap::new();
    for &rec in visible {
        let p = parents.get(&rec.id).copied().filter(|pid| valid_ids.contains(pid) && *pid != rec.id);
        children_map.entry(p).or_default().push(rec);
    }

    fn mark_hidden(
        parent_id: u64,
        children_map: &HashMap<Option<u64>, Vec<&BaseRecord>>,
        visited: &mut HashSet<u64>,
    ) {
        if let Some(list) = children_map.get(&Some(parent_id)) {
            for &rec in list {
                if visited.insert(rec.id) {
                    mark_hidden(rec.id, children_map, visited);
                }
            }
        }
    }

    let mut out = Vec::new();
    fn visit<'a>(
        parent: Option<u64>,
        depth: usize,
        children_map: &HashMap<Option<u64>, Vec<&'a BaseRecord>>,
        collapsed: &HashSet<u64>,
        visited: &mut HashSet<u64>,
        out: &mut Vec<(&'a BaseRecord, usize, usize)>,
    ) {
        if let Some(list) = children_map.get(&parent) {
            for &rec in list {
                if !visited.insert(rec.id) {
                    continue;
                }
                let child_cnt = children_map.get(&Some(rec.id)).map(|v| v.len()).unwrap_or(0);
                out.push((rec, depth, child_cnt));
                if child_cnt > 0 {
                    if collapsed.contains(&rec.id) {
                        mark_hidden(rec.id, children_map, visited);
                    } else {
                        visit(Some(rec.id), depth + 1, children_map, collapsed, visited, out);
                    }
                }
            }
        }
    }

    let mut visited = HashSet::new();
    visit(None, 0, &children_map, collapsed, &mut visited, &mut out);
    // Include any cyclic fallback nodes at root depth
    for &rec in visible {
        if visited.insert(rec.id) {
            out.push((rec, 0, 0));
        }
    }
    out
}

pub fn render_hierarchy_view(
    view: &OpenLarkAppView,
    visible: &[&BaseRecord],
    dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let rows = flatten_hierarchy_rows(
        visible,
        &view.base_extras.hierarchy_parents,
        &view.base_extras.hierarchy_collapsed,
    );

    let mut table_card = v_flex()
        .w_full()
        .rounded(8.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .overflow_hidden()
        .child(
            h_flex()
                .w_full()
                .h(34.0)
                .px(12.0)
                .items_center()
                .justify_between()
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    text("层级结构 / 树形任务")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text("状态 · 负责人 · 子项操作")
                        .size(11.5)
                        .color(theme.kit.text_muted),
                ),
        );

    for (rec, depth, child_cnt) in rows {
        let rid = rec.id;
        let is_collapsed = view.base_extras.hierarchy_collapsed.contains(&rid);
        let indent = 12.0 + (depth as f32) * 24.0;
        let e_tog = entity.clone();
        let e_add_child = entity.clone();
        let (p_bg, p_fg) = priority_badge_colors(&rec.priority, dark);

        table_card = table_card.child(
            h_flex()
                .id(("base-hier-row", rid as usize))
                .w_full()
                .h(38.0)
                .pl(indent)
                .pr(12.0)
                .gap(8.0)
                .items_center()
                .justify_between()
                .border_1()
                .border_color(theme.kit.border)
                .hover(|s| s.bg(theme.hover_bg))
                .child(
                    h_flex()
                        .flex_1()
                        .gap(6.0)
                        .items_center()
                        .overflow_hidden()
                        .when(depth > 0, |d| {
                            d.child(text("├─").size(12.0).color(theme.kit.border_strong))
                        })
                        .child(
                            h_flex()
                                .id(("base-hier-toggle", rid as usize))
                                .size(20.0)
                                .items_center()
                                .justify_center()
                                .rounded(4.0)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.hover_bg))
                                .on_click(move |_, _, app| {
                                    e_tog.update(app, |this, tcx| {
                                        this.toggle_hierarchy_collapse(rid);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if child_cnt == 0 {
                                        "·"
                                    } else if is_collapsed {
                                        "▸"
                                    } else {
                                        "▾"
                                    })
                                    .size(12.0)
                                    .color(theme.kit.text_secondary),
                                ),
                        )
                        .child(
                            text(rec.title.clone())
                                .size(13.0)
                                .weight(if depth == 0 { 600 } else { 500 })
                                .color(theme.kit.text_primary),
                        )
                        .when(child_cnt > 0, |d| {
                            d.child(
                                h_flex()
                                    .px(6.0)
                                    .py(1.0)
                                    .rounded_full()
                                    .bg(theme.active_bg)
                                    .child(
                                        text(format!("{child_cnt} 子项"))
                                            .size(10.5)
                                            .weight(600)
                                            .color(theme.kit.accent),
                                    ),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .gap(8.0)
                        .items_center()
                        .flex_shrink_0()
                        .child(
                            h_flex()
                                .px(6.0)
                                .py(1.5)
                                .rounded(4.0)
                                .bg(p_bg)
                                .child(text(rec.priority.clone()).size(10.5).weight(600).color(p_fg)),
                        )
                        .child(text(rec.owner.clone()).size(11.5).color(theme.kit.text_secondary))
                        .child(
                            h_flex()
                                .id(("base-hier-add-child", rid as usize))
                                .h(24.0)
                                .px(8.0)
                                .gap(4.0)
                                .items_center()
                                .rounded(5.0)
                                .bg(theme.active_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_add_child.update(app, |this, tcx| {
                                        this.add_hierarchy_child(rid, None, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::add(10.5, theme.kit.accent))
                                .child(
                                    text("子任务")
                                        .size(11.0)
                                        .weight(600)
                                        .color(theme.kit.accent),
                                ),
                        ),
                ),
        );
    }

    v_flex()
        .id("base-hierarchy-view")
        .w_full()
        .p(16.0)
        .gap(10.0)
        .child(
            text("层级视图 · 支持父子展开折叠与快速拆解子任务".to_string())
                .size(13.0)
                .weight(600)
                .color(theme.kit.text_primary),
        )
        .child(table_card)
}

// ── 5. Form Builder & Public Form Fill View ──────────────────────────────────────────

pub fn render_form_view(
    view: &OpenLarkAppView,
    table: &BaseTable,
    _dark: bool,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let form = &view.base_extras.form;
    let fill_mode = form.public_fill_mode;
    let share_link = format!("https://openlark.app/form/{}/public", table.doc_id);
    let escalation_visible = form.is_field_visible("escalation_reason");

    let e_mode_b = entity.clone();
    let e_mode_f = entity.clone();
    let e_copy_link = entity.clone();
    let e_submit = entity.clone();
    let share_link_copy = share_link.clone();

    let mode_switch = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .child(
            h_flex()
                .gap(4.0)
                .p(3.0)
                .rounded(7.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .id("base-form-mode-builder")
                        .h(26.0)
                        .px(10.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(if !fill_mode {
                            theme.canvas_bg
                        } else {
                            Color::TRANSPARENT
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_mode_b.update(app, |this, tcx| {
                                this.base_extras.form.public_fill_mode = false;
                                tcx.notify();
                            });
                        })
                        .child(
                            text("表单设计器")
                                .size(12.0)
                                .weight(if !fill_mode { 600 } else { 500 })
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .id("base-form-mode-fill")
                        .h(26.0)
                        .px(10.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(if fill_mode {
                            theme.canvas_bg
                        } else {
                            Color::TRANSPARENT
                        })
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_mode_f.update(app, |this, tcx| {
                                this.base_extras.form.public_fill_mode = true;
                                tcx.notify();
                            });
                        })
                        .child(
                            text("公开填报预览")
                                .size(12.0)
                                .weight(if fill_mode { 600 } else { 500 })
                                .color(theme.kit.accent),
                        ),
                ),
        )
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(
                    h_flex()
                        .px(8.0)
                        .h(26.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(text(share_link).size(11.0).color(theme.kit.text_secondary)),
                )
                .child(
                    h_flex()
                        .id("base-form-copy-link")
                        .h(26.0)
                        .px(9.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.active_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            let url = share_link_copy.clone();
                            e_copy_link.update(app, |this, tcx| {
                                this.push_toast(
                                    &format!("已复制公开表单链接: {url}"),
                                    ToastKind::Success,
                                    tcx,
                                );
                                tcx.notify();
                            });
                        })
                        .child(text("复制公开链接").size(11.5).weight(600).color(theme.kit.accent)),
                ),
        );

    let mut pri_row = h_flex().gap(6.0);
    for (pidx, pri) in ["P0", "P1", "P2", "P3"].iter().enumerate() {
        let pri = *pri;
        let active = form.draft_priority == pri;
        let e_p = entity.clone();
        pri_row = pri_row.child(
            h_flex()
                .id(("base-form-pri", pidx))
                .h(28.0)
                .px(10.0)
                .items_center()
                .rounded(6.0)
                .bg(if active {
                    theme.kit.accent
                } else {
                    theme.sidebar_bg
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_p.update(app, |this, tcx| {
                        this.base_extras.form.draft_priority = pri.to_string();
                        tcx.notify();
                    });
                })
                .child(
                    text(pri)
                        .size(12.0)
                        .weight(600)
                        .color(if active {
                            Color::WHITE
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let mut form_card = v_flex()
        .id("base-form-card")
        .w_full()
        .max_w(680.0)
        .p(20.0)
        .gap(14.0)
        .rounded(10.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(
            v_flex()
                .gap(4.0)
                .child(
                    text(form.form_title.clone())
                        .size(18.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(form.form_desc.clone())
                        .size(12.0)
                        .color(theme.kit.text_secondary),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .gap(5.0)
                .child(text("1. 需求标题 *").size(12.5).weight(600).color(theme.kit.text_primary))
                .child(
                    h_flex()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(text(form.draft_title.clone()).size(12.5).color(theme.kit.text_primary)),
                ),
        )
        .child(
            v_flex()
                .gap(5.0)
                .child(
                    text("2. 优先级（选择 P0 将触发条件分支展示「加急原因」）")
                        .size(12.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .child(pri_row),
        )
        .child(
            h_flex()
                .w_full()
                .gap(12.0)
                .child(
                    v_flex()
                        .flex_1()
                        .gap(4.0)
                        .child(text("3. 负责人").size(12.0).weight(600).color(theme.kit.text_primary))
                        .child(
                            h_flex()
                                .h(32.0)
                                .px(10.0)
                                .items_center()
                                .rounded(6.0)
                                .bg(theme.sidebar_bg)
                                .child(text(form.draft_owner.clone()).size(12.0).color(theme.kit.text_primary)),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .gap(4.0)
                        .child(text("4. 截止日期").size(12.0).weight(600).color(theme.kit.text_primary))
                        .child(
                            h_flex()
                                .h(32.0)
                                .px(10.0)
                                .items_center()
                                .rounded(6.0)
                                .bg(theme.sidebar_bg)
                                .child(text(form.draft_due_date.clone()).size(12.0).color(theme.kit.text_primary)),
                        ),
                ),
        );

    if escalation_visible {
        form_card = form_card.child(
            v_flex()
                .id("base-form-conditional-escalation")
                .w_full()
                .p(12.0)
                .gap(5.0)
                .rounded(8.0)
                .bg(Color::rgba_u8(245, 74, 69, 0.08))
                .border_1()
                .border_color(Color::rgba_u8(245, 74, 69, 0.35))
                .child(
                    text("5. P0 加急原因（条件分支已触发：priority == P0）")
                        .size(12.5)
                        .weight(600)
                        .color(Color::rgb_u8(216, 48, 42)),
                )
                .child(
                    text(form.draft_escalation_reason.clone())
                        .size(12.0)
                        .color(theme.kit.text_primary),
                ),
        );
    }

    if !fill_mode {
        let mut rules_box = v_flex()
            .w_full()
            .p(10.0)
            .gap(6.0)
            .rounded(7.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                text(format!(
                    "条件分支规则 ({} 条)",
                    form.branch_rules.len()
                ))
                .size(12.0)
                .weight(600)
                .color(theme.kit.text_primary),
            );
        for (ri, rule) in form.branch_rules.iter().enumerate() {
            let e_op = entity.clone();
            let rid = rule.id;
            rules_box = rules_box.child(
                h_flex()
                    .id(("base-form-rule", ri))
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        text(format!(
                            "当 {} {} {} 时显示字段 {}",
                            rule.source_field,
                            rule.op.label(),
                            rule.expected_value,
                            rule.target_field
                        ))
                        .size(11.5)
                        .color(theme.kit.text_secondary),
                    )
                    .child(
                        h_flex()
                            .id(("base-form-rule-op", ri))
                            .px(7.0)
                            .py(2.0)
                            .rounded(4.0)
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_op.update(app, |this, tcx| {
                                    if let Some(r) = this
                                        .base_extras
                                        .form
                                        .branch_rules
                                        .iter_mut()
                                        .find(|r| r.id == rid)
                                    {
                                        r.op = r.op.cycle();
                                    }
                                    tcx.notify();
                                });
                            })
                            .child(text("切换条件").size(10.5).color(theme.kit.accent)),
                    ),
            );
        }
        form_card = form_card.child(rules_box);
    }

    form_card = form_card.child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                text(format!("已收集 {} 份提交", form.submissions_count))
                    .size(11.5)
                    .color(theme.kit.text_muted),
            )
            .child(
                h_flex()
                    .id("base-form-submit-btn")
                    .h(34.0)
                    .px(18.0)
                    .items_center()
                    .justify_center()
                    .rounded(6.0)
                    .bg(theme.kit.accent)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.kit.accent_hover))
                    .on_click(move |_, _, app| {
                        e_submit.update(app, |this, tcx| {
                            this.submit_base_form(tcx);
                            tcx.notify();
                        });
                    })
                    .child(text("提交并写入数据表").size(12.5).weight(600).color(Color::WHITE)),
            ),
    );

    v_flex()
        .id("base-form-view")
        .w_full()
        .p(16.0)
        .gap(14.0)
        .items_center()
        .child(mode_switch)
        .child(form_card)
}

// ── Field Config Modal (All 23 FieldTypes + Formula + Relation/Lookup/Rollup) ────────

pub fn render_field_config_modal(
    view: &OpenLarkAppView,
    table: &BaseTable,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_close = entity.clone();
    let e_add = entity.clone();
    let e_rollup = entity.clone();
    let e_target = entity.clone();

    let fields = view
        .base_extras
        .table_fields
        .get(&table.doc_id)
        .cloned()
        .unwrap_or_else(|| default_schema_fields(table.doc_id));
    let active_ft = view.base_extras.draft_field_type;
    let formula_eval =
        evaluate_formula_preview(&view.base_extras.draft_formula_expr, table.records.first());

    let mut type_grid = h_flex().w_full().gap(5.0).flex_wrap();
    for (idx, ft) in FieldType::ALL.iter().enumerate() {
        let selected = *ft == active_ft;
        let ft_copy = *ft;
        let e_ft = entity.clone();
        type_grid = type_grid.child(
            h_flex()
                .id(("base-field-type-opt", idx))
                .h(24.0)
                .px(8.0)
                .items_center()
                .rounded(5.0)
                .bg(if selected {
                    theme.kit.accent
                } else {
                    theme.sidebar_bg
                })
                .border_1()
                .border_color(if selected {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_ft.update(app, |this, tcx| {
                        this.base_extras.draft_field_type = ft_copy;
                        tcx.notify();
                    });
                })
                .child(
                    text(field_type_label(ft_copy))
                        .size(11.0)
                        .weight(if selected { 600 } else { 500 })
                        .color(if selected {
                            Color::WHITE
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let mut existing_list = v_flex().w_full().gap(4.0);
    for cfg in fields.iter().take(12) {
        existing_list = existing_list.child(
            h_flex()
                .w_full()
                .h(26.0)
                .px(8.0)
                .items_center()
                .justify_between()
                .rounded(5.0)
                .bg(theme.sidebar_bg)
                .child(
                    text(cfg.field.name.clone())
                        .size(11.5)
                        .weight(500)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(field_type_label(cfg.field.field_type))
                        .size(11.0)
                        .color(theme.kit.accent),
                ),
        );
    }

    let target_name = view
        .base_extras
        .draft_target_table_id
        .and_then(|tid| view.snapshot.bases.iter().find(|b| b.doc_id == tid))
        .or_else(|| view.snapshot.bases.first())
        .map(|b| b.name.clone())
        .unwrap_or_else(|| table.name.clone());

    let modal_card = v_flex()
        .id("base-field-config-modal")
        .w(580.0)
        .p(16.0)
        .gap(12.0)
        .rounded(10.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border_strong)
        .shadow_md()
        .block_mouse()
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text(format!(
                        "字段配置 · 支持全部 {} 种字段类型 / 公式 / 关联引用",
                        FieldType::ALL.len()
                    ))
                    .size(14.0)
                    .weight(700)
                    .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "base-field-modal-close",
                    icons::close(13.0, theme.kit.text_muted),
                    26.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.base_extras.field_config_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .gap(6.0)
                .child(
                    text("选择字段类型（23 种全量支持）")
                        .size(12.0)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(type_grid),
        )
        .when(active_ft == FieldType::Formula, |d| {
            let preview_txt = match &formula_eval {
                Ok(v) => format!("公式校验通过 · 首行求值 = {v}"),
                Err(e) => format!("校验失败: {e}"),
            };
            d.child(
                v_flex()
                    .w_full()
                    .p(10.0)
                    .gap(5.0)
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .child(
                        text(format!(
                            "公式表达式: {}",
                            view.base_extras.draft_formula_expr
                        ))
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                    )
                    .child(
                        text(preview_txt)
                            .size(11.0)
                            .color(if formula_eval.is_ok() {
                                Color::rgb_u8(0, 148, 36)
                            } else {
                                Color::rgb_u8(216, 48, 42)
                            }),
                    ),
            )
        })
        .when(matches!(active_ft, FieldType::Link | FieldType::Lookup), |d| {
            d.child(
                h_flex()
                    .w_full()
                    .p(10.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .rounded(6.0)
                    .bg(theme.sidebar_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .child(
                        text(format!("目标关联表: {target_name}"))
                            .size(11.5)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .child(
                                h_flex()
                                    .id("base-field-cycle-target")
                                    .px(8.0)
                                    .h(24.0)
                                    .items_center()
                                    .rounded(5.0)
                                    .bg(theme.canvas_bg)
                                    .border_1()
                                    .border_color(theme.kit.border)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_target.update(app, |this, tcx| {
                                            if !this.snapshot.bases.is_empty() {
                                                let cur = this.base_extras.draft_target_table_id;
                                                let idx = cur
                                                    .and_then(|id| {
                                                        this.snapshot
                                                            .bases
                                                            .iter()
                                                            .position(|b| b.doc_id == id)
                                                    })
                                                    .map(|i| (i + 1) % this.snapshot.bases.len())
                                                    .unwrap_or(0);
                                                this.base_extras.draft_target_table_id =
                                                    Some(this.snapshot.bases[idx].doc_id);
                                            }
                                            tcx.notify();
                                        });
                                    })
                                    .child(text("切换目标表").size(11.0).color(theme.kit.accent)),
                            )
                            .child(
                                h_flex()
                                    .id("base-field-cycle-rollup")
                                    .px(8.0)
                                    .h(24.0)
                                    .items_center()
                                    .rounded(5.0)
                                    .bg(theme.canvas_bg)
                                    .border_1()
                                    .border_color(theme.kit.border)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_rollup.update(app, |this, tcx| {
                                            this.base_extras.draft_rollup_agg =
                                                this.base_extras.draft_rollup_agg.cycle();
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(format!(
                                            "汇总: {}",
                                            view.base_extras.draft_rollup_agg.label()
                                        ))
                                        .size(11.0)
                                        .color(theme.kit.text_primary),
                                    ),
                            ),
                    ),
            )
        })
        .child(
            v_flex()
                .gap(4.0)
                .child(
                    text(format!("当前表字段 ({} 个)", fields.len()))
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(existing_list),
        )
        .child(
            h_flex()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    h_flex()
                        .id("base-field-confirm-add")
                        .h(30.0)
                        .px(14.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_add.update(app, |this, tcx| {
                                this.add_configured_base_field(tcx);
                                tcx.notify();
                            });
                        })
                        .child(
                            text(format!("添加「{}」字段", field_type_label(active_ft)))
                                .size(12.0)
                                .weight(600)
                                .color(Color::WHITE),
                        ),
                ),
        );

    h_flex()
        .id("base-field-config-backdrop")
        .absolute()
        .top(0.0)
        .left(0.0)
        .size_full()
        .items_center()
        .justify_center()
        .bg(Color::rgba_u8(15, 23, 42, 0.35))
        .child(modal_card)
}

// ── Automation Rules Drawer Panel ────────────────────────────────────────────────────

pub fn render_automation_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let e_close = entity.clone();
    let e_new = entity.clone();

    let mut rules_col = v_flex().w_full().gap(8.0);
    for rule in &view.base_extras.automations {
        let rid = rule.id;
        let e_tog = entity.clone();
        let e_run = entity.clone();
        let e_trig = entity.clone();
        let e_act = entity.clone();
        rules_col = rules_col.child(
            v_flex()
                .id(("base-auto-rule", rid as usize))
                .w_full()
                .p(10.0)
                .gap(6.0)
                .rounded(7.0)
                .bg(theme.sidebar_bg)
                .border_1()
                .border_color(theme.kit.border)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            text(rule.name.clone())
                                .size(12.0)
                                .weight(600)
                                .color(theme.kit.text_primary),
                        )
                        .child(
                            h_flex()
                                .id(("base-auto-toggle", rid as usize))
                                .px(7.0)
                                .py(2.0)
                                .rounded_full()
                                .bg(if rule.enabled {
                                    Color::rgba_u8(0, 180, 42, 0.16)
                                } else {
                                    theme.canvas_bg
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_tog.update(app, |this, tcx| {
                                        if let Some(r) = this
                                            .base_extras
                                            .automations
                                            .iter_mut()
                                            .find(|r| r.id == rid)
                                        {
                                            r.enabled = !r.enabled;
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if rule.enabled { "已启用" } else { "已暂停" })
                                        .size(10.5)
                                        .weight(600)
                                        .color(if rule.enabled {
                                            Color::rgb_u8(0, 148, 36)
                                        } else {
                                            theme.kit.text_muted
                                        }),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(4.0)
                        .flex_wrap()
                        .child(
                            h_flex()
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_trig.update(app, |this, tcx| {
                                        if let Some(r) = this
                                            .base_extras
                                            .automations
                                            .iter_mut()
                                            .find(|r| r.id == rid)
                                        {
                                            r.trigger = r.trigger.cycle();
                                        }
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(format!("触发: {}", rule.trigger.label()))
                                        .size(10.5)
                                        .color(theme.kit.accent),
                                ),
                        )
                        .child(
                            h_flex()
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(theme.canvas_bg)
                                .child(
                                    text(format!(
                                        "条件: {}={}",
                                        rule.condition_field, rule.condition_value
                                    ))
                                    .size(10.5)
                                    .color(theme.kit.text_secondary),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .px(6.0)
                        .py(2.0)
                        .rounded(4.0)
                        .bg(theme.canvas_bg)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_act.update(app, |this, tcx| {
                                if let Some(r) = this
                                    .base_extras
                                    .automations
                                    .iter_mut()
                                    .find(|r| r.id == rid)
                                {
                                    r.action = r.action.cycle();
                                }
                                tcx.notify();
                            });
                        })
                        .child(
                            text(format!("动作: {}", rule.action.label()))
                                .size(10.5)
                                .color(theme.kit.text_primary),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!("{} (运行 {} 次)", rule.last_result, rule.run_count))
                                .size(10.5)
                                .color(theme.kit.text_muted),
                        )
                        .child(
                            h_flex()
                                .id(("base-auto-run", rid as usize))
                                .h(24.0)
                                .px(8.0)
                                .items_center()
                                .rounded(5.0)
                                .bg(theme.kit.accent)
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_run.update(app, |this, tcx| {
                                        this.test_run_base_automation(rid, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(text("试运行").size(11.0).weight(600).color(Color::WHITE)),
                        ),
                ),
        );
    }

    v_flex()
        .id("base-automation-panel")
        .w(300.0)
        .h_full()
        .flex_shrink_0()
        .p(12.0)
        .gap(10.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text("自动化流程引擎")
                        .size(13.5)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "base-auto-close",
                    icons::close(13.0, theme.kit.text_muted),
                    24.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.base_extras.automation_panel_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(
            h_flex()
                .id("base-auto-add-rule")
                .w_full()
                .h(28.0)
                .gap(4.0)
                .items_center()
                .justify_center()
                .rounded(6.0)
                .bg(theme.active_bg)
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_new.update(app, |this, tcx| {
                        this.add_base_automation_rule(tcx);
                        tcx.notify();
                    });
                })
                .child(icons::add(11.5, theme.kit.accent))
                .child(text("新建自动化规则").size(12.0).weight(600).color(theme.kit.accent)),
        )
        .child(rules_col)
}

// ── View-level RBAC Permissions Drawer Panel ─────────────────────────────────────────

pub fn render_rbac_panel(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mode = view.base_mode;
    let policy = view.active_view_rbac();
    let e_close = entity.clone();

    let mut role_row = h_flex().w_full().gap(4.0).flex_wrap();
    for role in BaseViewRole::ALL {
        let active = policy.active_role == role;
        let e_r = entity.clone();
        role_row = role_row.child(
            h_flex()
                .id(("base-rbac-role", role as usize))
                .h(26.0)
                .px(8.0)
                .items_center()
                .rounded(5.0)
                .bg(if active {
                    theme.kit.accent
                } else {
                    theme.sidebar_bg
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_r.update(app, |this, tcx| {
                        this.set_view_rbac_role(mode, role);
                        tcx.notify();
                    });
                })
                .child(
                    text(role.label())
                        .size(11.5)
                        .weight(600)
                        .color(if active {
                            Color::WHITE
                        } else {
                            theme.kit.text_primary
                        }),
                ),
        );
    }

    let field_keys = [
        ("title", "标题"),
        ("status", "状态"),
        ("priority", "优先级"),
        ("owner", "负责人"),
        ("estimate_days", "估时"),
        ("due_date", "截止日期"),
    ];
    let mut fields_col = v_flex().w_full().gap(6.0);
    for (idx, (fk, flabel)) in field_keys.iter().enumerate() {
        let visible = policy.is_field_visible(fk);
        let locked = policy.locked_fields.contains(*fk);
        let e_vis = entity.clone();
        let e_lock = entity.clone();
        let fk_v = fk.to_string();
        let fk_l = fk.to_string();

        fields_col = fields_col.child(
            h_flex()
                .w_full()
                .h(30.0)
                .px(8.0)
                .items_center()
                .justify_between()
                .rounded(6.0)
                .bg(theme.sidebar_bg)
                .child(text(*flabel).size(12.0).color(theme.kit.text_primary))
                .child(
                    h_flex()
                        .gap(4.0)
                        .child(
                            h_flex()
                                .id(("base-rbac-vis", idx))
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(if visible {
                                    Color::rgba_u8(0, 180, 42, 0.14)
                                } else {
                                    theme.canvas_bg
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_vis.update(app, |this, tcx| {
                                        this.toggle_view_rbac_field_hidden(mode, &fk_v);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if visible { "可见" } else { "隐藏" })
                                        .size(10.5)
                                        .color(if visible {
                                            Color::rgb_u8(0, 148, 36)
                                        } else {
                                            theme.kit.text_muted
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .id(("base-rbac-lock", idx))
                                .px(6.0)
                                .py(2.0)
                                .rounded(4.0)
                                .bg(if locked {
                                    Color::rgba_u8(245, 74, 69, 0.14)
                                } else {
                                    theme.canvas_bg
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_lock.update(app, |this, tcx| {
                                        this.toggle_view_rbac_field_locked(mode, &fk_l);
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(if locked { "已锁定" } else { "可编辑" })
                                        .size(10.5)
                                        .color(if locked {
                                            Color::rgb_u8(216, 48, 42)
                                        } else {
                                            theme.kit.text_secondary
                                        }),
                                ),
                        ),
                ),
        );
    }

    v_flex()
        .id("base-rbac-panel")
        .w(290.0)
        .h_full()
        .flex_shrink_0()
        .p(12.0)
        .gap(10.0)
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    text("视图级权限 (RBAC)")
                        .size(13.5)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(icons::icon_button(
                    "base-rbac-close",
                    icons::close(13.0, theme.kit.text_muted),
                    24.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.base_extras.rbac_panel_open = false;
                            tcx.notify();
                        });
                    },
                )),
        )
        .child(
            v_flex()
                .gap(5.0)
                .child(
                    text("当前模拟/默认视图角色")
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(role_row),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            v_flex()
                .gap(6.0)
                .child(
                    text("字段可见性与编辑锁")
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.text_secondary),
                )
                .child(fields_col),
        )
}

// ── Shared Helpers ───────────────────────────────────────────────────────────────────

fn render_record_inspect_banner(
    rec: &BaseRecord,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let rid = rec.id;
    let e_adv = entity.clone();
    let e_close = entity;
    h_flex()
        .id("base-record-inspect-banner")
        .w_full()
        .p(12.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .rounded(8.0)
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.kit.accent)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(format!("记录详情 #{} · {}", rec.id, rec.title))
                        .size(13.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(format!(
                        "状态: {} · 优先级: {} · 负责人: {} · 截止: {} · 工期: {}d ({}%)",
                        rec.status.label(),
                        rec.priority,
                        rec.owner,
                        rec.due_date,
                        rec.estimate_days,
                        rec.progress
                    ))
                    .size(11.5)
                    .color(theme.kit.text_secondary),
                ),
        )
        .child(
            h_flex()
                .gap(6.0)
                .child(
                    h_flex()
                        .id("base-inspect-advance")
                        .h(26.0)
                        .px(10.0)
                        .items_center()
                        .rounded(5.0)
                        .bg(theme.kit.accent)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_adv.update(app, |this, tcx| {
                                this.advance_base_record_status(rid, tcx);
                                tcx.notify();
                            });
                        })
                        .child(text("推进状态").size(11.5).weight(600).color(Color::WHITE)),
                )
                .child(icons::icon_button(
                    "base-inspect-close",
                    icons::close(12.0, theme.kit.text_muted),
                    24.0,
                    theme.hover_bg,
                    move |_, _, app| {
                        e_close.update(app, |this, tcx| {
                            this.base_extras.inspected_record_id = None;
                            tcx.notify();
                        });
                    },
                )),
        )
}

fn status_accent_color(status: BaseStatus, theme: OpenLarkTheme) -> Color {
    match status {
        BaseStatus::Todo => Color::rgb_u8(100, 116, 139),
        BaseStatus::InProgress => theme.kit.accent,
        BaseStatus::Review => Color::rgb_u8(237, 109, 12),
        BaseStatus::Done => Color::rgb_u8(0, 180, 42),
    }
}

fn priority_badge_colors(priority: &str, dark: bool) -> (Color, Color) {
    match priority.trim().to_ascii_uppercase().as_str() {
        "P0" => {
            if dark {
                (Color::rgb_u8(78, 28, 28), Color::rgb_u8(255, 134, 130))
            } else {
                (Color::rgb_u8(254, 236, 235), Color::rgb_u8(216, 48, 42))
            }
        }
        "P1" => {
            if dark {
                (Color::rgb_u8(76, 52, 18), Color::rgb_u8(255, 196, 102))
            } else {
                (Color::rgb_u8(255, 243, 224), Color::rgb_u8(204, 108, 0))
            }
        }
        _ => {
            if dark {
                (Color::rgb_u8(45, 48, 54), Color::rgb_u8(186, 192, 200))
            } else {
                (Color::rgb_u8(242, 243, 245), Color::rgb_u8(100, 106, 115))
            }
        }
    }
}

fn tint(c: Color, alpha: f32) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: alpha.clamp(0.0, 1.0),
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in s.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
