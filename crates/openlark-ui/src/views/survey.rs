//! Standalone Survey / Questionnaire Builder, Conditional Branching Logic,
//! Interactive Public Fill Mode, and Live Response Analytics Summary.

use std::collections::HashMap;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use crate::app_view::OpenLarkAppView;
use crate::i18n::{t, Locale};
use crate::icons;
use crate::theme::OpenLarkTheme;

/// Supported standalone survey question types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurveyQuestionType {
    SingleChoice,
    MultipleChoice,
    ShortText,
    LongText,
    Rating,
    Date,
    Dropdown,
}

impl SurveyQuestionType {
    pub const ALL: [SurveyQuestionType; 7] = [
        Self::SingleChoice,
        Self::MultipleChoice,
        Self::ShortText,
        Self::LongText,
        Self::Rating,
        Self::Date,
        Self::Dropdown,
    ];

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::SingleChoice => t(locale, "survey.qtype.single"),
            Self::MultipleChoice => t(locale, "survey.qtype.multi"),
            Self::ShortText => t(locale, "survey.qtype.short"),
            Self::LongText => t(locale, "survey.qtype.long"),
            Self::Rating => t(locale, "survey.qtype.rating"),
            Self::Date => t(locale, "survey.qtype.date"),
            Self::Dropdown => t(locale, "survey.qtype.dropdown"),
        }
    }

    pub fn has_options(self) -> bool {
        matches!(self, Self::SingleChoice | Self::MultipleChoice | Self::Dropdown)
    }

    pub fn next(self) -> Self {
        match self {
            Self::SingleChoice => Self::MultipleChoice,
            Self::MultipleChoice => Self::ShortText,
            Self::ShortText => Self::LongText,
            Self::LongText => Self::Rating,
            Self::Rating => Self::Date,
            Self::Date => Self::Dropdown,
            Self::Dropdown => Self::SingleChoice,
        }
    }
}

/// Conditional skip/branching rule showing a question only when an earlier
/// question's answer matches `expected_value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipCondition {
    pub depends_on_question_id: u64,
    pub expected_value: String,
}

/// Single survey question definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveyQuestion {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub kind: SurveyQuestionType,
    pub required: bool,
    pub options: Vec<String>,
    pub condition: Option<SkipCondition>,
}

/// Answer recorded for a single question during fill or submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurveyAnswer {
    Single(String),
    Multiple(Vec<String>),
    Text(String),
    Rating(u8),
    Date(String),
}

impl SurveyAnswer {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Single(s) | Self::Text(s) | Self::Date(s) => s.trim().is_empty(),
            Self::Multiple(v) => v.is_empty(),
            Self::Rating(r) => *r == 0,
        }
    }

    pub fn matches_expected(&self, expected: &str) -> bool {
        let exp = expected.trim();
        match self {
            Self::Single(s) | Self::Text(s) | Self::Date(s) => s.trim() == exp,
            Self::Multiple(v) => v.iter().any(|item| item.trim() == exp),
            Self::Rating(r) => {
                if let Some(rest) = exp.strip_prefix("<=") {
                    rest.trim().parse::<u8>().is_ok_and(|n| *r > 0 && *r <= n)
                } else if let Some(rest) = exp.strip_prefix(">=") {
                    rest.trim().parse::<u8>().is_ok_and(|n| *r >= n)
                } else {
                    exp.parse::<u8>().is_ok_and(|n| *r == n)
                }
            }
        }
    }
}

/// Submitted survey response entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurveyResponse {
    pub id: u64,
    pub respondent: String,
    pub submitted_at: String,
    pub answers: HashMap<u64, SurveyAnswer>,
}

/// Active mode inside the standalone Survey editor / public fill view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SurveyMode {
    #[default]
    Builder,
    PublicFill,
    Analytics,
}

/// Computed bar-chart bucket for one answer option or rating star.
#[derive(Debug, Clone, PartialEq)]
pub struct AnalyticsBucket {
    pub label: String,
    pub count: usize,
    pub pct: f32,
}

/// Computed analytics summary for one survey question.
#[derive(Debug, Clone, PartialEq)]
pub struct QuestionAnalytics {
    pub question_id: u64,
    pub title: String,
    pub kind: SurveyQuestionType,
    pub answered_count: usize,
    pub avg_rating: Option<f32>,
    pub buckets: Vec<AnalyticsBucket>,
    pub recent_texts: Vec<String>,
}

/// Full standalone Survey Builder, Public Fill, and Analytics state.
#[derive(Debug, Clone)]
pub struct SurveyState {
    pub title: String,
    pub description: String,
    pub share_url: String,
    pub mode: SurveyMode,
    pub questions: Vec<SurveyQuestion>,
    pub selected_question_id: Option<u64>,
    pub next_question_id: u64,
    pub draft_answers: HashMap<u64, SurveyAnswer>,
    pub responses: Vec<SurveyResponse>,
    pub validation_error: Option<String>,
    pub last_submit_notice: Option<String>,
    pub scroll_y: f32,
}

impl Default for SurveyState {
    fn default() -> Self {
        let questions = vec![
            SurveyQuestion {
                id: 1,
                title: "您对 OpenLark 纯 Rust 协作套件的整体满意度？".to_string(),
                description: "选择“需改进”将触发后续原因说明题（条件跳转示例）".to_string(),
                kind: SurveyQuestionType::SingleChoice,
                required: true,
                options: vec![
                    "非常满意".to_string(),
                    "满意".to_string(),
                    "一般".to_string(),
                    "需改进".to_string(),
                ],
                condition: None,
            },
            SurveyQuestion {
                id: 2,
                title: "请告诉我们需要重点改进的细节".to_string(),
                description: "仅当 Q1 选择“需改进”时显示".to_string(),
                kind: SurveyQuestionType::LongText,
                required: true,
                options: Vec::new(),
                condition: Some(SkipCondition {
                    depends_on_question_id: 1,
                    expected_value: "需改进".to_string(),
                }),
            },
            SurveyQuestion {
                id: 3,
                title: "您日常使用最多的协作模块（多选）".to_string(),
                description: "可选择多项高频使用场景".to_string(),
                kind: SurveyQuestionType::MultipleChoice,
                required: true,
                options: vec![
                    "云文档".to_string(),
                    "电子表格".to_string(),
                    "多维表格".to_string(),
                    "幻灯片与画板".to_string(),
                ],
                condition: None,
            },
            SurveyQuestion {
                id: 4,
                title: "综合体验评分 (1-5 星)".to_string(),
                description: "1 分为非常不满意，5 分为非常满意".to_string(),
                kind: SurveyQuestionType::Rating,
                required: true,
                options: Vec::new(),
                condition: None,
            },
            SurveyQuestion {
                id: 5,
                title: "您的团队规模".to_string(),
                description: "用于按团队规模分析性能与治理需求".to_string(),
                kind: SurveyQuestionType::Dropdown,
                required: false,
                options: vec![
                    "1-20 人".to_string(),
                    "21-100 人".to_string(),
                    "101-500 人".to_string(),
                    "500 人以上".to_string(),
                ],
                condition: None,
            },
            SurveyQuestion {
                id: 6,
                title: "计划全面部署日期".to_string(),
                description: "请选择预计团队切换日期".to_string(),
                kind: SurveyQuestionType::Date,
                required: false,
                options: Vec::new(),
                condition: None,
            },
            SurveyQuestion {
                id: 7,
                title: "联系人邮箱（可选）".to_string(),
                description: "如需跟进企业版试用请留存邮箱".to_string(),
                kind: SurveyQuestionType::ShortText,
                required: false,
                options: Vec::new(),
                condition: None,
            },
        ];

        let mut r1 = HashMap::new();
        r1.insert(1, SurveyAnswer::Single("非常满意".to_string()));
        r1.insert(
            3,
            SurveyAnswer::Multiple(vec!["云文档".to_string(), "电子表格".to_string()]),
        );
        r1.insert(4, SurveyAnswer::Rating(5));
        r1.insert(5, SurveyAnswer::Single("101-500 人".to_string()));
        r1.insert(6, SurveyAnswer::Date("2026-12-15".to_string()));
        r1.insert(7, SurveyAnswer::Text("alex@openlark.dev".to_string()));

        let mut r2 = HashMap::new();
        r2.insert(1, SurveyAnswer::Single("满意".to_string()));
        r2.insert(
            3,
            SurveyAnswer::Multiple(vec!["云文档".to_string(), "多维表格".to_string()]),
        );
        r2.insert(4, SurveyAnswer::Rating(4));
        r2.insert(5, SurveyAnswer::Single("21-100 人".to_string()));
        r2.insert(6, SurveyAnswer::Date("2027-01-10".to_string()));

        let mut r3 = HashMap::new();
        r3.insert(1, SurveyAnswer::Single("需改进".to_string()));
        r3.insert(
            2,
            SurveyAnswer::Text("希望增加更多行业问卷模板与定时导出功能".to_string()),
        );
        r3.insert(
            3,
            SurveyAnswer::Multiple(vec!["幻灯片与画板".to_string(), "云文档".to_string()]),
        );
        r3.insert(4, SurveyAnswer::Rating(3));
        r3.insert(5, SurveyAnswer::Single("500 人以上".to_string()));

        Self {
            title: "OpenLark Q4 企业协作体验调研".to_string(),
            description: "收集各部门对纯 Rust 协作办公套件、安全治理与多端体验的真实反馈。".to_string(),
            share_url: "https://openlark.dev/s/q4-workspace-feedback".to_string(),
            mode: SurveyMode::Builder,
            questions,
            selected_question_id: Some(1),
            next_question_id: 8,
            draft_answers: HashMap::new(),
            responses: vec![
                SurveyResponse {
                    id: 1,
                    respondent: "林悦 (产品)".to_string(),
                    submitted_at: "今天 10:15".to_string(),
                    answers: r1,
                },
                SurveyResponse {
                    id: 2,
                    respondent: "陈明 (工程)".to_string(),
                    submitted_at: "今天 11:42".to_string(),
                    answers: r2,
                },
                SurveyResponse {
                    id: 3,
                    respondent: "周琳 (安全)".to_string(),
                    submitted_at: "今天 13:08".to_string(),
                    answers: r3,
                },
            ],
            validation_error: None,
            last_submit_notice: None,
            scroll_y: 0.0,
        }
    }
}

impl SurveyState {
    /// Add a new question of the specified type.
    pub fn add_question(&mut self, kind: SurveyQuestionType) -> u64 {
        let id = self.next_question_id;
        self.next_question_id += 1;
        let options = if kind.has_options() {
            vec![
                "选项 A".to_string(),
                "选项 B".to_string(),
                "选项 C".to_string(),
            ]
        } else {
            Vec::new()
        };
        let title = match kind {
            SurveyQuestionType::SingleChoice => format!("新建单选题 #{id}"),
            SurveyQuestionType::MultipleChoice => format!("新建多选题 #{id}"),
            SurveyQuestionType::ShortText => format!("新建单行填空题 #{id}"),
            SurveyQuestionType::LongText => format!("新建开放反馈题 #{id}"),
            SurveyQuestionType::Rating => format!("新建评分题 #{id}"),
            SurveyQuestionType::Date => format!("新建日期选择题 #{id}"),
            SurveyQuestionType::Dropdown => format!("新建下拉选择题 #{id}"),
        };
        self.questions.push(SurveyQuestion {
            id,
            title,
            description: String::new(),
            kind,
            required: false,
            options,
            condition: None,
        });
        self.selected_question_id = Some(id);
        id
    }

    /// Delete a question by ID and clean up any dependent skip conditions.
    pub fn delete_question(&mut self, id: u64) -> bool {
        let before = self.questions.len();
        self.questions.retain(|q| q.id != id);
        if self.questions.len() == before {
            return false;
        }
        for q in &mut self.questions {
            if q.condition
                .as_ref()
                .is_some_and(|c| c.depends_on_question_id == id)
            {
                q.condition = None;
            }
        }
        self.draft_answers.remove(&id);
        if self.selected_question_id == Some(id) {
            self.selected_question_id = self.questions.first().map(|q| q.id);
        }
        true
    }

    /// Move a question one slot earlier.
    pub fn move_question_up(&mut self, id: u64) -> bool {
        if let Some(pos) = self.questions.iter().position(|q| q.id == id) {
            if pos > 0 {
                self.questions.swap(pos, pos - 1);
                return true;
            }
        }
        false
    }

    /// Move a question one slot later.
    pub fn move_question_down(&mut self, id: u64) -> bool {
        if let Some(pos) = self.questions.iter().position(|q| q.id == id) {
            if pos + 1 < self.questions.len() {
                self.questions.swap(pos, pos + 1);
                return true;
            }
        }
        false
    }

    /// Toggle the required flag on a question.
    pub fn toggle_required(&mut self, id: u64) {
        if let Some(q) = self.questions.iter_mut().find(|q| q.id == id) {
            q.required = !q.required;
        }
    }

    /// Cycle question type, initializing default options if needed.
    pub fn cycle_question_type(&mut self, id: u64) {
        if let Some(q) = self.questions.iter_mut().find(|q| q.id == id) {
            q.kind = q.kind.next();
            if q.kind.has_options() && q.options.is_empty() {
                q.options = vec!["选项 A".to_string(), "选项 B".to_string()];
            }
        }
    }

    /// Append an option to a choice/dropdown question.
    pub fn add_option(&mut self, id: u64, label: impl Into<String>) {
        if let Some(q) = self.questions.iter_mut().find(|q| q.id == id) {
            let lbl = label.into();
            if !lbl.trim().is_empty() {
                q.options.push(lbl);
            }
        }
    }

    /// Set or clear conditional skip/branching logic on a question.
    pub fn set_condition(&mut self, id: u64, cond: Option<SkipCondition>) {
        if let Some(q) = self.questions.iter_mut().find(|q| q.id == id) {
            q.condition = cond;
        }
    }

    /// Toggle a conditional skip rule targeting the first earlier choice question.
    pub fn toggle_branching_to_prior(&mut self, id: u64) {
        let Some(pos) = self.questions.iter().position(|q| q.id == id) else {
            return;
        };
        if self.questions[pos].condition.is_some() {
            self.questions[pos].condition = None;
            return;
        }
        // Find an earlier question with options (or rating)
        if let Some(prior) = self.questions[..pos]
            .iter()
            .rev()
            .find(|q| q.kind.has_options() && !q.options.is_empty())
        {
            let cond = SkipCondition {
                depends_on_question_id: prior.id,
                expected_value: prior.options.last().cloned().unwrap_or_default(),
            };
            self.questions[pos].condition = Some(cond);
        }
    }

    /// Evaluate live conditional skip/branching logic for a question in Public Fill mode.
    pub fn is_question_visible(&self, question: &SurveyQuestion) -> bool {
        let Some(cond) = &question.condition else {
            return true;
        };
        self.draft_answers
            .get(&cond.depends_on_question_id)
            .is_some_and(|ans| ans.matches_expected(&cond.expected_value))
    }

    /// Return all currently visible questions in order.
    pub fn visible_questions(&self) -> Vec<&SurveyQuestion> {
        self.questions
            .iter()
            .filter(|q| self.is_question_visible(q))
            .collect()
    }

    pub fn set_single_answer(&mut self, q_id: u64, value: impl Into<String>) {
        self.draft_answers
            .insert(q_id, SurveyAnswer::Single(value.into()));
        self.validation_error = None;
    }

    pub fn toggle_multi_answer(&mut self, q_id: u64, value: &str) {
        let entry = self
            .draft_answers
            .entry(q_id)
            .or_insert_with(|| SurveyAnswer::Multiple(Vec::new()));
        if let SurveyAnswer::Multiple(list) = entry {
            if let Some(pos) = list.iter().position(|v| v == value) {
                list.remove(pos);
            } else {
                list.push(value.to_string());
            }
        } else {
            *entry = SurveyAnswer::Multiple(vec![value.to_string()]);
        }
        self.validation_error = None;
    }

    pub fn set_text_answer(&mut self, q_id: u64, value: impl Into<String>) {
        self.draft_answers
            .insert(q_id, SurveyAnswer::Text(value.into()));
        self.validation_error = None;
    }

    pub fn set_rating_answer(&mut self, q_id: u64, stars: u8) {
        self.draft_answers
            .insert(q_id, SurveyAnswer::Rating(stars.clamp(1, 5)));
        self.validation_error = None;
    }

    pub fn set_date_answer(&mut self, q_id: u64, date: impl Into<String>) {
        self.draft_answers
            .insert(q_id, SurveyAnswer::Date(date.into()));
        self.validation_error = None;
    }

    /// Validate all visible required questions and record a new response.
    pub fn submit_current_response(
        &mut self,
        respondent: impl Into<String>,
        locale: Locale,
    ) -> Result<u64, String> {
        let visible_ids: Vec<(u64, String, bool)> = self
            .questions
            .iter()
            .filter(|q| self.is_question_visible(q))
            .map(|q| (q.id, q.title.clone(), q.required))
            .collect();

        for (qid, title, req) in &visible_ids {
            if *req {
                let missing = self
                    .draft_answers
                    .get(qid)
                    .is_none_or(SurveyAnswer::is_empty);
                if missing {
                    let msg = match locale {
                        Locale::ZhCn => format!("请先完成必填题：{title}"),
                        Locale::EnUs => format!("Required question missing: {title}"),
                        Locale::ViVn => format!("Chưa trả lời câu bắt buộc: {title}"),
                    };
                    self.validation_error = Some(msg.clone());
                    return Err(msg);
                }
            }
        }

        let visible_set: std::collections::HashSet<u64> =
            visible_ids.into_iter().map(|(id, _, _)| id).collect();
        let filtered_answers: HashMap<u64, SurveyAnswer> = self
            .draft_answers
            .iter()
            .filter(|(k, v)| visible_set.contains(k) && !v.is_empty())
            .map(|(k, v)| (*k, v.clone()))
            .collect();

        let next_id = self.responses.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        self.responses.push(SurveyResponse {
            id: next_id,
            respondent: respondent.into(),
            submitted_at: match locale {
                Locale::ZhCn => "刚刚".to_string(),
                Locale::EnUs => "Just now".to_string(),
                Locale::ViVn => "Vừa xong".to_string(),
            },
            answers: filtered_answers,
        });
        self.draft_answers.clear();
        self.validation_error = None;
        self.last_submit_notice = Some(match locale {
            Locale::ZhCn => format!("答卷 #{next_id} 已成功提交！总回收 {} 份。", self.responses.len()),
            Locale::EnUs => format!(
                "Response #{next_id} submitted! Total {} responses.",
                self.responses.len()
            ),
            Locale::ViVn => format!(
                "Đã gửi câu trả lời #{next_id}! Tổng cộng {} câu trả lời.",
                self.responses.len()
            ),
        });
        Ok(next_id)
    }

    /// Compute live analytics & bar-chart distributions across all submitted responses.
    pub fn analytics_summary(&self) -> Vec<QuestionAnalytics> {
        let mut out = Vec::with_capacity(self.questions.len());
        for q in &self.questions {
            let mut answered_count = 0usize;
            let mut buckets = Vec::new();
            let mut avg_rating = None;
            let mut recent_texts = Vec::new();

            if q.kind.has_options() {
                let mut counts: Vec<usize> = vec![0; q.options.len()];
                for resp in &self.responses {
                    if let Some(ans) = resp.answers.get(&q.id) {
                        answered_count += 1;
                        for (oi, opt) in q.options.iter().enumerate() {
                            if ans.matches_expected(opt) {
                                counts[oi] += 1;
                            }
                        }
                    }
                }
                let denom = answered_count.max(1) as f32;
                for (opt, cnt) in q.options.iter().zip(counts) {
                    buckets.push(AnalyticsBucket {
                        label: opt.clone(),
                        count: cnt,
                        pct: (cnt as f32 * 100.0) / denom,
                    });
                }
            } else if q.kind == SurveyQuestionType::Rating {
                let mut star_counts = [0usize; 5];
                let mut sum = 0u32;
                for resp in &self.responses {
                    if let Some(SurveyAnswer::Rating(r)) = resp.answers.get(&q.id) {
                        if (1..=5).contains(r) {
                            answered_count += 1;
                            star_counts[(*r - 1) as usize] += 1;
                            sum += *r as u32;
                        }
                    }
                }
                if answered_count > 0 {
                    avg_rating = Some(sum as f32 / answered_count as f32);
                }
                let denom = answered_count.max(1) as f32;
                for star in (1..=5).rev() {
                    let cnt = star_counts[star - 1];
                    buckets.push(AnalyticsBucket {
                        label: format!("{star} ★"),
                        count: cnt,
                        pct: (cnt as f32 * 100.0) / denom,
                    });
                }
            } else {
                for resp in &self.responses {
                    if let Some(ans) = resp.answers.get(&q.id) {
                        if !ans.is_empty() {
                            answered_count += 1;
                            let val = match ans {
                                SurveyAnswer::Text(s) | SurveyAnswer::Date(s) | SurveyAnswer::Single(s) => s.clone(),
                                SurveyAnswer::Multiple(v) => v.join(", "),
                                SurveyAnswer::Rating(r) => format!("{r} ★"),
                            };
                            recent_texts.push(format!("{}: {}", resp.respondent, val));
                        }
                    }
                }
            }

            out.push(QuestionAnalytics {
                question_id: q.id,
                title: q.title.clone(),
                kind: q.kind,
                answered_count,
                avg_rating,
                buckets,
                recent_texts,
            });
        }
        out
    }
}

/// Render the full standalone Survey Builder / Public Fill / Analytics workspace.
pub fn render_survey_workspace(
    view: &OpenLarkAppView,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    content_w: f32,
) -> Div {
    let locale = view.admin_extras.locale;
    let survey = &view.admin_extras.survey;
    let e_mode = entity.clone();
    let e_scroll = entity.clone();

    let mode_idx = match survey.mode {
        SurveyMode::Builder => 0,
        SurveyMode::PublicFill => 1,
        SurveyMode::Analytics => 2,
    };

    let header = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(survey.title.clone())
                        .size(16.0)
                        .weight(700)
                        .color(theme.kit.text_primary),
                )
                .child(
                    text(format!(
                        "{} · {} {}",
                        survey.share_url,
                        survey.responses.len(),
                        t(locale, "survey.responses")
                    ))
                    .size(11.5)
                    .color(theme.kit.text_muted),
                ),
        )
        .child(
            SegmentedControl::new(
                "survey-mode-seg",
                "",
                vec![
                    SegmentItem::new("builder", t(locale, "survey.mode.builder")),
                    SegmentItem::new("fill", t(locale, "survey.mode.fill")),
                    SegmentItem::new("analytics", t(locale, "survey.mode.analytics")),
                ],
                mode_idx,
            )
            .theme(theme.kit)
            .on_change(move |idx, _, app| {
                e_mode.update(app, |this, tcx| {
                    this.admin_extras.survey.mode = match idx {
                        1 => SurveyMode::PublicFill,
                        2 => SurveyMode::Analytics,
                        _ => SurveyMode::Builder,
                    };
                    this.admin_extras.survey.scroll_y = 0.0;
                    tcx.notify();
                });
            }),
        );

    let body_content = match survey.mode {
        SurveyMode::Builder => render_builder_body(survey, locale, theme, entity.clone()),
        SurveyMode::PublicFill => {
            render_public_fill_body(view, survey, locale, theme, entity.clone())
        }
        SurveyMode::Analytics => render_analytics_body(survey, locale, theme, content_w),
    };

    v_flex()
        .id("survey-workspace-root")
        .size_full()
        .gap(12.0)
        .child(header)
        .child(div().w_full().h(1.0).bg(theme.kit.border))
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new("survey-scroll", survey.scroll_y, body_content)
                    .theme(theme.kit)
                    .on_scroll(move |dy, max_s, _, app| {
                        e_scroll.update(app, |this, tcx| {
                            this.admin_extras.survey.scroll_y =
                                (this.admin_extras.survey.scroll_y - dy).clamp(0.0, max_s.max(0.0));
                            tcx.notify();
                        });
                    }),
            ),
        )
}

fn render_builder_body(
    survey: &SurveyState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    // Question type palette bar to add any of the 7 question types
    let mut add_bar = h_flex().w_full().gap(6.0).flex_wrap().items_center().child(
        text(t(locale, "survey.add_question"))
            .size(12.0)
            .weight(600)
            .color(theme.kit.text_secondary),
    );
    for (ti, qtype) in SurveyQuestionType::ALL.iter().copied().enumerate() {
        let e_add = entity.clone();
        add_bar = add_bar.child(
            Button::new(("survey-add-type", ti), qtype.label(locale))
                .outline()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_add.update(app, |this, tcx| {
                        this.admin_extras.survey.add_question(qtype);
                        tcx.notify();
                    });
                }),
        );
    }

    let mut list = v_flex().w_full().gap(10.0).pb(16.0).child(add_bar);
    let total = survey.questions.len();

    for (idx, q) in survey.questions.iter().enumerate() {
        let qid = q.id;
        let selected = survey.selected_question_id == Some(qid);
        let e_sel = entity.clone();
        let e_req = entity.clone();
        let e_type = entity.clone();
        let e_branch = entity.clone();
        let e_up = entity.clone();
        let e_dn = entity.clone();
        let e_del = entity.clone();
        let e_add_opt = entity.clone();

        let mut card = v_flex()
            .id(("survey-q-card", idx))
            .w_full()
            .p(12.0)
            .gap(8.0)
            .rounded(8.0)
            .bg(if selected {
                theme.callout_bg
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
                    this.admin_extras.survey.selected_question_id = Some(qid);
                    tcx.notify();
                });
            })
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .flex_wrap()
                    .gap(6.0)
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .child(
                                text(format!("Q{}. {}", idx + 1, q.title))
                                    .size(13.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .when(q.required, |d| {
                                d.child(text("*").size(14.0).weight(700).color(theme.peer_1))
                            })
                            .child(
                                Badge::new(("survey-q-kind", idx), q.kind.label(locale))
                                    .variant(BadgeVariant::Accent)
                                    .theme(theme.kit),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(4.0)
                            .items_center()
                            .child(
                                Button::new(
                                    ("survey-q-req", idx),
                                    if q.required {
                                        t(locale, "survey.required")
                                    } else {
                                        t(locale, "survey.optional")
                                    },
                                )
                                .ghost()
                                .size(ButtonSize::Sm)
                                .theme(theme.kit)
                                .on_click(move |_, app| {
                                    e_req.update(app, |this, tcx| {
                                        this.admin_extras.survey.toggle_required(qid);
                                        tcx.notify();
                                    });
                                }),
                            )
                            .child(
                                Button::new(("survey-q-type-btn", idx), q.kind.label(locale))
                                    .outline()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_type.update(app, |this, tcx| {
                                            this.admin_extras.survey.cycle_question_type(qid);
                                            tcx.notify();
                                        });
                                    }),
                            )
                            .when(idx > 0, |d| {
                                d.child(
                                    Button::new(
                                        ("survey-q-branch", idx),
                                        t(locale, "survey.branching"),
                                    )
                                    .ghost()
                                    .size(ButtonSize::Sm)
                                    .theme(theme.kit)
                                    .on_click(move |_, app| {
                                        e_branch.update(app, |this, tcx| {
                                            this.admin_extras.survey.toggle_branching_to_prior(qid);
                                            tcx.notify();
                                        });
                                    }),
                                )
                            })
                            .when(idx > 0, |d| {
                                d.child(icons::icon_button(
                                    ("survey-q-up", idx),
                                    icons::arrow_up(13.0, theme.kit.text_secondary),
                                    24.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_up.update(app, |this, tcx| {
                                            this.admin_extras.survey.move_question_up(qid);
                                            tcx.notify();
                                        });
                                    },
                                ))
                            })
                            .when(idx + 1 < total, |d| {
                                d.child(icons::icon_button(
                                    ("survey-q-dn", idx),
                                    icons::arrow_down(13.0, theme.kit.text_secondary),
                                    24.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_dn.update(app, |this, tcx| {
                                            this.admin_extras.survey.move_question_down(qid);
                                            tcx.notify();
                                        });
                                    },
                                ))
                            })
                            .child(icons::icon_button(
                                ("survey-q-del", idx),
                                icons::trash(13.0, theme.peer_1),
                                24.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_del.update(app, |this, tcx| {
                                        this.admin_extras.survey.delete_question(qid);
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
            );

        if let Some(cond) = &q.condition {
            let cond_label = match locale {
                Locale::ZhCn => format!(
                    "条件逻辑：当题目 #{} 回答为「{}」时显示此题",
                    cond.depends_on_question_id, cond.expected_value
                ),
                Locale::EnUs => format!(
                    "Condition: Show when Q#{} equals \"{}\"",
                    cond.depends_on_question_id, cond.expected_value
                ),
                Locale::ViVn => format!(
                    "Điều kiện: hiện khi câu #{} trả lời là \"{}\"",
                    cond.depends_on_question_id, cond.expected_value
                ),
            };
            card = card.child(
                div()
                    .px(8.0)
                    .py(4.0)
                    .rounded(5.0)
                    .bg(theme.status_rev_bg)
                    .child(text(cond_label).size(11.5).color(theme.status_rev_fg)),
            );
        }

        if q.kind.has_options() {
            let mut opts_row = h_flex().w_full().gap(6.0).flex_wrap().items_center();
            for (oi, opt) in q.options.iter().enumerate() {
                opts_row = opts_row.child(
                    Badge::new(("survey-q-opt", idx * 32 + oi), opt.clone()).theme(theme.kit),
                );
            }
            let next_opt_n = q.options.len() + 1;
            opts_row = opts_row.child(
                Button::new(("survey-q-add-opt", idx), "+")
                    .ghost()
                    .size(ButtonSize::Sm)
                    .theme(theme.kit)
                    .on_click(move |_, app| {
                        e_add_opt.update(app, |this, tcx| {
                            let label = match this.admin_extras.locale {
                                Locale::ZhCn => format!("选项 {next_opt_n}"),
                                Locale::EnUs => format!("Option {next_opt_n}"),
                                Locale::ViVn => format!("Lựa chọn {next_opt_n}"),
                            };
                            this.admin_extras.survey.add_option(qid, label);
                            tcx.notify();
                        });
                    }),
            );
            card = card.child(opts_row);
        }

        list = list.child(card);
    }

    list
}

fn render_public_fill_body(
    view: &OpenLarkAppView,
    survey: &SurveyState,
    locale: Locale,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
) -> Div {
    let mut form = v_flex().w_full().gap(12.0).pb(20.0);

    if let Some(notice) = &survey.last_submit_notice {
        form = form.child(
            div()
                .id("survey-submit-banner")
                .w_full()
                .p(10.0)
                .rounded(8.0)
                .bg(theme.status_done_bg)
                .border_1()
                .border_color(theme.status_done_fg)
                .child(
                    text(notice.clone())
                        .size(12.5)
                        .weight(600)
                        .color(theme.status_done_fg),
                ),
        );
    }

    if let Some(err) = &survey.validation_error {
        form = form.child(
            div()
                .id("survey-error-banner")
                .w_full()
                .p(10.0)
                .rounded(8.0)
                .bg(theme.status_rev_bg)
                .border_1()
                .border_color(theme.peer_1)
                .child(text(err.clone()).size(12.5).weight(600).color(theme.peer_1)),
        );
    }

    let visible = survey.visible_questions();
    for (vidx, q) in visible.iter().enumerate() {
        let qid = q.id;
        let current_ans = survey.draft_answers.get(&qid);
        let mut q_card = v_flex()
            .id(("survey-fill-q", vidx))
            .w_full()
            .p(12.0)
            .gap(8.0)
            .rounded(8.0)
            .bg(theme.sidebar_bg)
            .border_1()
            .border_color(theme.kit.border)
            .child(
                h_flex()
                    .gap(4.0)
                    .items_center()
                    .child(
                        text(format!("{}. {}", vidx + 1, q.title))
                            .size(13.5)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    )
                    .when(q.required, |d| {
                        d.child(text("*").size(14.0).weight(700).color(theme.peer_1))
                    }),
            );

        if !q.description.is_empty() {
            q_card = q_card.child(
                text(q.description.clone())
                    .size(11.5)
                    .color(theme.kit.text_muted),
            );
        }

        match q.kind {
            SurveyQuestionType::SingleChoice | SurveyQuestionType::Dropdown => {
                let mut opts = h_flex().w_full().gap(6.0).flex_wrap();
                for (oi, opt) in q.options.iter().enumerate() {
                    let active = current_ans.is_some_and(|a| a.matches_expected(opt));
                    let opt_val = opt.clone();
                    let e_pick = entity.clone();
                    opts = opts.child(
                        h_flex()
                            .id(("survey-fill-opt", qid as usize * 32 + oi))
                            .h(30.0)
                            .px(10.0)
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
                                let v = opt_val.clone();
                                e_pick.update(app, |this, tcx| {
                                    this.admin_extras.survey.set_single_answer(qid, v);
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(opt.clone())
                                    .size(12.5)
                                    .weight(if active { 600 } else { 400 })
                                    .color(if active {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_primary
                                    }),
                            ),
                    );
                }
                q_card = q_card.child(opts);
            }
            SurveyQuestionType::MultipleChoice => {
                let mut opts = h_flex().w_full().gap(6.0).flex_wrap();
                for (oi, opt) in q.options.iter().enumerate() {
                    let active = current_ans.is_some_and(|a| a.matches_expected(opt));
                    let opt_val = opt.clone();
                    let e_pick = entity.clone();
                    opts = opts.child(
                        h_flex()
                            .id(("survey-fill-mopt", qid as usize * 32 + oi))
                            .h(30.0)
                            .px(10.0)
                            .gap(6.0)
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
                                let v = opt_val.clone();
                                e_pick.update(app, |this, tcx| {
                                    this.admin_extras.survey.toggle_multi_answer(qid, &v);
                                    tcx.notify();
                                });
                            })
                            .child(icons::todo_box(
                                active,
                                13.0,
                                theme.kit.accent,
                                theme.kit.border_strong,
                            ))
                            .child(
                                text(opt.clone())
                                    .size(12.5)
                                    .color(theme.kit.text_primary),
                            ),
                    );
                }
                q_card = q_card.child(opts);
            }
            SurveyQuestionType::Rating => {
                let current_r = match current_ans {
                    Some(SurveyAnswer::Rating(r)) => *r,
                    _ => 0,
                };
                let mut stars = h_flex().gap(6.0).items_center();
                for star in 1u8..=5u8 {
                    let lit = star <= current_r;
                    let e_star = entity.clone();
                    stars = stars.child(
                        h_flex()
                            .id(("survey-fill-star", qid as usize * 10 + star as usize))
                            .w(34.0)
                            .h(30.0)
                            .items_center()
                            .justify_center()
                            .rounded(6.0)
                            .cursor_pointer()
                            .bg(if lit {
                                theme.active_bg
                            } else {
                                theme.canvas_bg
                            })
                            .border_1()
                            .border_color(if lit {
                                theme.kit.accent
                            } else {
                                theme.kit.border
                            })
                            .on_click(move |_, _, app| {
                                e_star.update(app, |this, tcx| {
                                    this.admin_extras.survey.set_rating_answer(qid, star);
                                    tcx.notify();
                                });
                            })
                            .child(
                                text(format!("{star}★"))
                                    .size(12.5)
                                    .weight(600)
                                    .color(if lit {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    }),
                            ),
                    );
                }
                q_card = q_card.child(stars);
            }
            SurveyQuestionType::Date => {
                const PRESETS: [&str; 3] = ["2026-12-15", "2027-01-01", "2027-03-01"];
                let mut row = h_flex().gap(6.0).flex_wrap().items_center();
                for (di, dt) in PRESETS.iter().copied().enumerate() {
                    let active = current_ans.is_some_and(|a| a.matches_expected(dt));
                    let e_dt = entity.clone();
                    row = row.child(
                        Button::new(("survey-fill-date", qid as usize * 10 + di), dt)
                            .outline()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_dt.update(app, |this, tcx| {
                                    this.admin_extras.survey.set_date_answer(qid, dt);
                                    tcx.notify();
                                });
                            }),
                    );
                    if active {
                        row = row.child(
                            Badge::new(("survey-fill-date-ok", qid as usize * 10 + di), "✓")
                                .variant(BadgeVariant::Accent)
                                .theme(theme.kit),
                        );
                    }
                }
                q_card = q_card.child(row);
            }
            SurveyQuestionType::ShortText | SurveyQuestionType::LongText => {
                let existing = match current_ans {
                    Some(SurveyAnswer::Text(s)) => s.clone(),
                    _ => String::new(),
                };
                let sample_reply = if q.kind == SurveyQuestionType::LongText {
                    match locale {
                        Locale::ZhCn => "建议增强多维表格离线同步与批量导入导出速度",
                        Locale::EnUs => "Please add offline Base sync and faster batch export",
                        Locale::ViVn => "Mong có đồng bộ Base khi mất mạng và xuất hàng loạt nhanh hơn",
                    }
                } else {
                    "team@openlark.dev"
                };
                let e_fill = entity.clone();
                q_card = q_card.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(8.0)
                        .p(8.0)
                        .rounded(6.0)
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.kit.border)
                        .child(
                            text(if existing.is_empty() {
                                match locale {
                                    Locale::ZhCn => "点击右侧快捷填入或通过表单接口填写…".to_string(),
                                    Locale::EnUs => "Click quick-fill or enter response text…".to_string(),
                                    Locale::ViVn => "Bấm điền nhanh hoặc nhập câu trả lời…".to_string(),
                                }
                            } else {
                                existing
                            })
                            .size(12.5)
                            .color(theme.kit.text_primary),
                        )
                        .child(
                            Button::new(
                                ("survey-fill-text-quick", qid as usize),
                                match locale {
                                    Locale::ZhCn => "填入示例",
                                    Locale::EnUs => "Fill Sample",
                                    Locale::ViVn => "Điền mẫu",
                                },
                            )
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                e_fill.update(app, |this, tcx| {
                                    this.admin_extras.survey.set_text_answer(qid, sample_reply);
                                    tcx.notify();
                                });
                            }),
                        ),
                );
            }
        }

        form = form.child(q_card);
    }

    let respondent = view.snapshot.user.name.clone();
    let e_submit = entity;
    form.child(
        h_flex().w_full().justify_end().child(
            Button::new("survey-submit-response", t(locale, "survey.submit_btn"))
                .primary()
                .theme(theme.kit)
                .on_click(move |_, app| {
                    let name = respondent.clone();
                    e_submit.update(app, |this, tcx| {
                        let loc = this.admin_extras.locale;
                        let _ = this.admin_extras.survey.submit_current_response(name, loc);
                        tcx.notify();
                    });
                }),
        ),
    )
}

fn render_analytics_body(
    survey: &SurveyState,
    locale: Locale,
    theme: OpenLarkTheme,
    content_w: f32,
) -> Div {
    let summary = survey.analytics_summary();
    let bar_max_w = (content_w - 220.0).clamp(120.0, 360.0);

    let mut root = v_flex().w_full().gap(12.0).pb(20.0).child(
        h_flex()
            .w_full()
            .gap(10.0)
            .flex_wrap()
            .child(metric_pill(
                "survey-kpi-total",
                match locale {
                    Locale::ZhCn => "总回收答卷",
                    Locale::EnUs => "Total Responses",
                    Locale::ViVn => "Tổng số câu trả lời",
                },
                format!("{}", survey.responses.len()),
                theme,
            ))
            .child(metric_pill(
                "survey-kpi-qs",
                match locale {
                    Locale::ZhCn => "问卷题目数",
                    Locale::EnUs => "Questions",
                    Locale::ViVn => "Số câu hỏi",
                },
                format!("{}", survey.questions.len()),
                theme,
            ))
            .child(metric_pill(
                "survey-kpi-branch",
                match locale {
                    Locale::ZhCn => "条件分支规则",
                    Locale::EnUs => "Branch Rules",
                    Locale::ViVn => "Quy tắc rẽ nhánh",
                },
                format!(
                    "{}",
                    survey
                        .questions
                        .iter()
                        .filter(|q| q.condition.is_some())
                        .count()
                ),
                theme,
            )),
    );

    for (idx, item) in summary.iter().enumerate() {
        let mut card = v_flex()
            .id(("survey-ana-card", idx))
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
                        text(format!("Q{}. {}", idx + 1, item.title))
                            .size(13.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    )
                    .child(
                        text(if let Some(avg) = item.avg_rating {
                            format!("{:.2} ★ ({})", avg, item.answered_count)
                        } else {
                            format!("{} {}", item.answered_count, t(locale, "survey.responses"))
                        })
                        .size(11.5)
                        .weight(600)
                        .color(theme.kit.accent),
                    ),
            );

        for (bi, bucket) in item.buckets.iter().enumerate() {
            let fill_w = (bar_max_w * (bucket.pct / 100.0)).max(if bucket.count > 0 { 6.0 } else { 0.0 });
            card = card.child(
                h_flex()
                    .id(("survey-ana-bar", idx * 16 + bi))
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        div().w(108.0).child(
                            text(bucket.label.clone())
                                .size(12.0)
                                .color(theme.kit.text_secondary),
                        ),
                    )
                    .child(
                        div()
                            .w(bar_max_w)
                            .h(12.0)
                            .rounded(6.0)
                            .bg(theme.canvas_bg)
                            .border_1()
                            .border_color(theme.kit.border)
                            .overflow_hidden()
                            .child(div().w(fill_w).h(12.0).rounded(6.0).bg(theme.kit.accent)),
                    )
                    .child(
                        text(format!("{} ({:.0}%)", bucket.count, bucket.pct))
                            .size(11.5)
                            .color(theme.kit.text_muted),
                    ),
            );
        }

        for txt in &item.recent_texts {
            card = card.child(
                div()
                    .w_full()
                    .px(8.0)
                    .py(5.0)
                    .rounded(5.0)
                    .bg(theme.canvas_bg)
                    .child(text(txt.clone()).size(12.0).color(theme.kit.text_secondary)),
            );
        }

        root = root.child(card);
    }

    root
}

fn metric_pill(
    id: &'static str,
    label: &'static str,
    value: String,
    theme: OpenLarkTheme,
) -> Div {
    v_flex()
        .id(id)
        .flex_1()
        .min_w(120.0)
        .p(10.0)
        .gap(3.0)
        .rounded(8.0)
        .bg(theme.sidebar_bg)
        .border_1()
        .border_color(theme.kit.border)
        .child(text(label).size(11.0).color(theme.kit.text_muted))
        .child(
            text(value)
                .size(16.0)
                .weight(700)
                .color(theme.kit.text_primary),
        )
}
