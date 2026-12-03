use serde::{Deserialize, Serialize};

use crate::formula::numfmt::parse_date_to_serial;
use crate::formula::FormulaValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetRect {
    pub top: usize,
    pub left: usize,
    pub bottom: usize,
    pub right: usize,
}

impl SheetRect {
    pub fn contains(&self, row: usize, col: usize) -> bool {
        row >= self.top && row <= self.bottom && col >= self.left && col <= self.right
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataValidationType {
    List,
    Number,
    TextLength,
    Date,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetDataValidation {
    pub id: String,
    pub rect: SheetRect,
    #[serde(rename = "type")]
    pub kind: DataValidationType,
    #[serde(default)]
    pub operator: String,
    #[serde(default)]
    pub value1: String,
    #[serde(default)]
    pub value2: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub strict: bool,
    #[serde(default)]
    pub error_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationEvalResult {
    pub valid: bool,
    pub strict: bool,
    pub message: String,
}

fn eval_cmp_op(op: &str, v: f64, v1: f64, v2: Option<f64>) -> bool {
    match op {
        "gt" => v > v1,
        "gte" => v >= v1,
        "lt" => v < v1,
        "lte" => v <= v1,
        "eq" => (v - v1).abs() < 1e-12,
        "neq" => (v - v1).abs() >= 1e-12,
        "between" => {
            let hi = v2.unwrap_or(v1);
            v >= v1.min(hi) && v <= v1.max(hi)
        }
        "not_between" => {
            let hi = v2.unwrap_or(v1);
            v < v1.min(hi) || v > v1.max(hi)
        }
        _ => true,
    }
}

pub fn evaluate_sheet_validation(
    raw: &str,
    rules: &[SheetDataValidation],
    row: usize,
    col: usize,
) -> ValidationEvalResult {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') || rules.is_empty() {
        return ValidationEvalResult {
            valid: true,
            strict: false,
            message: String::new(),
        };
    }

    let mut warning_res: Option<ValidationEvalResult> = None;
    for r in rules {
        if !r.rect.contains(row, col) {
            continue;
        }
        let mut ok = true;
        let mut fallback = "单元格内容不符合数据验证规则".to_string();
        match r.kind {
            DataValidationType::List => {
                ok = r.options.iter().any(|o| o == trimmed);
                fallback = format!("仅允许选择：{}", r.options.join(" / "));
            }
            DataValidationType::Number => {
                if let Ok(v) = trimmed.parse::<f64>() {
                    let v1 = r.value1.trim().parse::<f64>().ok();
                    let v2 = r.value2.trim().parse::<f64>().ok();
                    if let Some(a) = v1 {
                        ok = eval_cmp_op(&r.operator, v, a, v2);
                    }
                    fallback = "数字不在允许范围内".to_string();
                } else {
                    ok = false;
                    fallback = "必须输入有效数字".to_string();
                }
            }
            DataValidationType::TextLength => {
                let len = trimmed.chars().count() as f64;
                if let Ok(a) = r.value1.trim().parse::<f64>() {
                    let b = r.value2.trim().parse::<f64>().ok();
                    ok = eval_cmp_op(&r.operator, len, a, b);
                }
                fallback = "文本长度不符合要求".to_string();
            }
            DataValidationType::Date => {
                if let Some(d) = parse_date_to_serial(trimmed) {
                    let d1 = parse_date_to_serial(&r.value1);
                    let d2 = parse_date_to_serial(&r.value2);
                    if let Some(a) = d1 {
                        ok = eval_cmp_op(&r.operator, d, a, d2);
                    }
                    fallback = "日期不在允许范围内".to_string();
                } else {
                    ok = false;
                    fallback = "必须输入有效日期 (YYYY-MM-DD)".to_string();
                }
            }
            DataValidationType::Custom => {
                ok = true;
            }
        }
        if !ok {
            let msg = if r.error_message.is_empty() {
                fallback
            } else {
                r.error_message.clone()
            };
            let res = ValidationEvalResult {
                valid: false,
                strict: r.strict,
                message: msg,
            };
            if r.strict {
                return res;
            }
            if warning_res.is_none() {
                warning_res = Some(res);
            }
        }
    }

    warning_res.unwrap_or(ValidationEvalResult {
        valid: true,
        strict: false,
        message: String::new(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CondFormatOp {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
    Neq,
    Between,
    Contains,
    Empty,
    NotEmpty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetConditionalFormat {
    pub id: String,
    pub rect: SheetRect,
    pub op: CondFormatOp,
    #[serde(default)]
    pub value1: String,
    #[serde(default)]
    pub value2: String,
    #[serde(default)]
    pub bg: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub bold: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CondFormatStyle {
    pub bg: Option<String>,
    pub color: Option<String>,
    pub bold: bool,
}

pub fn evaluate_conditional_formats(
    val: &FormulaValue,
    rules: &[SheetConditionalFormat],
    row: usize,
    col: usize,
) -> Option<CondFormatStyle> {
    let text = val.display();
    let num = val.as_number_strict();

    for r in rules {
        if !r.rect.contains(row, col) {
            continue;
        }
        let matched = match r.op {
            CondFormatOp::Empty => matches!(val, FormulaValue::Empty) || text.trim().is_empty(),
            CondFormatOp::NotEmpty => !matches!(val, FormulaValue::Empty) && !text.trim().is_empty(),
            CondFormatOp::Contains => {
                !r.value1.is_empty()
                    && text
                        .to_ascii_lowercase()
                        .contains(&r.value1.to_ascii_lowercase())
            }
            CondFormatOp::Eq => {
                if let (Some(n), Ok(t)) = (num, r.value1.trim().parse::<f64>()) {
                    (n - t).abs() < 1e-12
                } else {
                    text == r.value1
                }
            }
            CondFormatOp::Neq => {
                if let (Some(n), Ok(t)) = (num, r.value1.trim().parse::<f64>()) {
                    (n - t).abs() >= 1e-12
                } else {
                    text != r.value1
                }
            }
            CondFormatOp::Gt | CondFormatOp::Gte | CondFormatOp::Lt | CondFormatOp::Lte => {
                if let (Some(n), Ok(t)) = (num, r.value1.trim().parse::<f64>()) {
                    match r.op {
                        CondFormatOp::Gt => n > t,
                        CondFormatOp::Gte => n >= t,
                        CondFormatOp::Lt => n < t,
                        CondFormatOp::Lte => n <= t,
                        _ => false,
                    }
                } else {
                    false
                }
            }
            CondFormatOp::Between => {
                if let (Some(n), Ok(a), Ok(b)) = (
                    num,
                    r.value1.trim().parse::<f64>(),
                    r.value2.trim().parse::<f64>(),
                ) {
                    n >= a.min(b) && n <= a.max(b)
                } else {
                    false
                }
            }
        };
        if matched {
            return Some(CondFormatStyle {
                bg: r.bg.clone(),
                color: r.color.clone(),
                bold: r.bold,
            });
        }
    }
    None
}
