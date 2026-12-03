use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::formula::numfmt::{current_ymd_hms, parse_date_to_serial, serial_to_datetime};
use crate::formula::FormulaValue as SheetFormulaValue;

/// All 23 OpenLark Base field types matching `packages/base-sdk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Number,
    Select,
    Checkbox,
    Date,
    MultiSelect,
    Person,
    Attachment,
    CreatedBy,
    CreatedAt,
    ModifiedAt,
    Url,
    Phone,
    Email,
    Rating,
    Formula,
    Link,
    Lookup,
    Currency,
    Progress,
    Autonumber,
    Button,
    Location,
}

impl FieldType {
    pub const ALL: [FieldType; 23] = [
        FieldType::Text,
        FieldType::Number,
        FieldType::Select,
        FieldType::Checkbox,
        FieldType::Date,
        FieldType::MultiSelect,
        FieldType::Person,
        FieldType::Attachment,
        FieldType::CreatedBy,
        FieldType::CreatedAt,
        FieldType::ModifiedAt,
        FieldType::Url,
        FieldType::Phone,
        FieldType::Email,
        FieldType::Rating,
        FieldType::Formula,
        FieldType::Link,
        FieldType::Lookup,
        FieldType::Currency,
        FieldType::Progress,
        FieldType::Autonumber,
        FieldType::Button,
        FieldType::Location,
    ];

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::Number | Self::Rating | Self::Currency | Self::Progress | Self::Autonumber
        )
    }

    pub fn is_groupable(self) -> bool {
        matches!(
            self,
            Self::Select
                | Self::MultiSelect
                | Self::Person
                | Self::Date
                | Self::Checkbox
                | Self::Text
                | Self::Location
        )
    }
}

/// All 7 OpenLark Base view types matching `packages/base-sdk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BaseViewType {
    Grid,
    Kanban,
    Gallery,
    Calendar,
    Form,
    Gantt,
    Hierarchy,
}

impl BaseViewType {
    pub const ALL: [BaseViewType; 7] = [
        BaseViewType::Grid,
        BaseViewType::Kanban,
        BaseViewType::Gallery,
        BaseViewType::Calendar,
        BaseViewType::Form,
        BaseViewType::Gantt,
        BaseViewType::Hierarchy,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseAttachmentRef {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BaseCellValue {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Ids(Vec<u64>),
    Strings(Vec<String>),
    Attachments(Vec<BaseAttachmentRef>),
}

impl BaseCellValue {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Text(s) => s.is_empty(),
            Self::Ids(v) => v.is_empty(),
            Self::Strings(v) => v.is_empty(),
            Self::Attachments(v) => v.is_empty(),
            Self::Bool(_) | Self::Number(_) => false,
        }
    }

    pub fn format_text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => {
                if *b {
                    "true".to_string()
                } else {
                    "false".to_string()
                }
            }
            Self::Number(n) => {
                if (n - n.round()).abs() < 1e-9 && n.abs() < 9e15 {
                    format!("{}", n.round() as i64)
                } else {
                    n.to_string()
                }
            }
            Self::Text(s) => s.clone(),
            Self::Ids(ids) => ids
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            Self::Strings(ss) => ss.join(", "),
            Self::Attachments(atts) => atts
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    pub fn to_numeric(&self) -> Option<f64> {
        match self {
            Self::Number(n) if n.is_finite() => Some(*n),
            Self::Text(s) if !s.trim().is_empty() => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
            _ => None,
        }
    }

    pub fn to_bool(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0,
            Self::Text(s) => !s.is_empty() && !s.eq_ignore_ascii_case("false"),
            Self::Ids(v) => !v.is_empty(),
            Self::Strings(v) => !v.is_empty(),
            Self::Attachments(v) => !v.is_empty(),
        }
    }

    pub fn to_id_list(&self) -> Vec<u64> {
        match self {
            Self::Ids(v) => v.clone(),
            Self::Number(n) if *n >= 0.0 => vec![n.trunc() as u64],
            Self::Text(s) => s
                .split(',')
                .filter_map(|p| p.trim().parse::<u64>().ok())
                .collect(),
            Self::Strings(ss) => ss.iter().filter_map(|s| s.trim().parse::<u64>().ok()).collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseTableSchema {
    pub id: u64,
    #[serde(default)]
    pub base_id: u64,
    pub name: String,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseField {
    pub id: u64,
    pub table_id: u64,
    #[serde(default)]
    pub target_table_id: Option<u64>,
    #[serde(default)]
    pub link_field_id: Option<u64>,
    #[serde(default)]
    pub lookup_field_id: Option<u64>,
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: FieldType,
    #[serde(default)]
    pub is_primary: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub option_colors: Vec<u32>,
    #[serde(default)]
    pub formula: Option<String>,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub multiple: bool,
    #[serde(default)]
    pub default_value: Option<BaseCellValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseRichRecord {
    pub id: u64,
    #[serde(default)]
    pub base_id: u64,
    pub table_id: u64,
    #[serde(default)]
    pub cells: BTreeMap<String, BaseCellValue>,
    #[serde(default)]
    pub position: i32,
    #[serde(default)]
    pub creator_id: Option<u64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

/// All 11 filter operators matching `packages/base-sdk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOp {
    Eq,
    Neq,
    Contains,
    NotContains,
    Gt,
    Gte,
    Lt,
    Lte,
    IsEmpty,
    IsNotEmpty,
    In,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterRule {
    pub f: u64,
    pub op: FilterOp,
    #[serde(default)]
    pub v: Option<BaseCellValue>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillRule {
    pub f: u64,
    pub op: FilterOp,
    #[serde(default)]
    pub v: Option<BaseCellValue>,
    pub color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterConj {
    #[default]
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FilterGroup {
    #[serde(default)]
    pub conj: FilterConj,
    #[serde(default)]
    pub rules: Vec<FilterRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortSpec {
    pub f: u64,
    pub asc: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CardConfig {
    #[serde(default)]
    pub fields: Vec<u64>,
    #[serde(default)]
    pub cover: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ViewConfig {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub desc: Option<String>,
    #[serde(default)]
    pub fields: Vec<u64>,
    #[serde(default)]
    pub required: Vec<u64>,
    #[serde(default)]
    pub filters: Option<FilterGroup>,
    #[serde(default)]
    pub sorts: Vec<SortSpec>,
    #[serde(default)]
    pub group: Option<u64>,
    #[serde(default)]
    pub groups: Vec<u64>,
    #[serde(default)]
    pub parent_field: Option<u64>,
    #[serde(default)]
    pub end_field: Option<u64>,
    #[serde(default)]
    pub hidden: Vec<u64>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub config_locked: bool,
    #[serde(default)]
    pub row_height: Option<String>,
    #[serde(default)]
    pub fills: Vec<FillRule>,
    #[serde(default)]
    pub frozen: Option<usize>,
    #[serde(default)]
    pub card: Option<CardConfig>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseView {
    pub id: u64,
    #[serde(default)]
    pub base_id: u64,
    pub table_id: u64,
    #[serde(rename = "type")]
    pub view_type: BaseViewType,
    pub name: String,
    #[serde(default)]
    pub config: ViewConfig,
    #[serde(default)]
    pub pos: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardWidgetType {
    Metric,
    Bar,
    HorizontalBar,
    Pie,
    Line,
    Pivot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardMetric {
    Count,
    Sum,
    Avg,
    Min,
    Max,
    CheckedPct,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardWidget {
    pub id: String,
    #[serde(rename = "type")]
    pub widget_type: DashboardWidgetType,
    pub title: String,
    #[serde(default)]
    pub table_id: Option<u64>,
    #[serde(default = "default_span")]
    pub span: u8,
    #[serde(default)]
    pub group_field_id: Option<u64>,
    pub metric: DashboardMetric,
    #[serde(default)]
    pub value_field_id: Option<u64>,
}

fn default_span() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseDashboard {
    pub id: u64,
    #[serde(default)]
    pub base_id: u64,
    pub name: String,
    #[serde(default)]
    pub widgets: Vec<DashboardWidget>,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseSnapshot {
    pub name: String,
    #[serde(default)]
    pub tables: Vec<BaseTableSchema>,
    #[serde(default)]
    pub fields: Vec<BaseField>,
    #[serde(default)]
    pub records: Vec<BaseRichRecord>,
    #[serde(default)]
    pub views: Vec<BaseView>,
    #[serde(default)]
    pub dashboards: Vec<BaseDashboard>,
}

// ---------------------------------------------------------------------------
// `[Field]` Topological Formula Engine (37 built-in functions)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum BaseFormulaValue {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
}

impl BaseFormulaValue {
    fn as_num(&self) -> Result<f64, &'static str> {
        match self {
            Self::Number(n) if n.is_finite() => Ok(*n),
            Self::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            Self::Text(s) => {
                let t = s.trim();
                if t.is_empty() {
                    return Err("#VALUE?");
                }
                t.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or("#VALUE?")
            }
            Self::Null => Err("#VALUE?"),
            _ => Err("#VALUE?"),
        }
    }

    fn as_str(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => {
                if *b {
                    "TRUE".to_string()
                } else {
                    "FALSE".to_string()
                }
            }
            Self::Number(n) => {
                if (n - n.round()).abs() < 1e-9 && n.abs() < 9e15 {
                    format!("{}", n.round() as i64)
                } else {
                    n.to_string()
                }
            }
            Self::Text(s) => s.clone(),
        }
    }

    fn as_bool(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0,
            Self::Text(s) => !s.is_empty(),
        }
    }

    pub fn into_cell_value(self) -> BaseCellValue {
        match self {
            Self::Null => BaseCellValue::Null,
            Self::Bool(b) => BaseCellValue::Bool(b),
            Self::Number(n) => BaseCellValue::Number(n),
            Self::Text(s) => BaseCellValue::Text(s),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum BTok {
    Num(f64),
    Str(String),
    Ref(String),
    Ident(String),
    Op(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormulaNode {
    Lit(BaseFormulaValue),
    Ref(String),
    Neg(Box<FormulaNode>),
    Bin {
        op: String,
        l: Box<FormulaNode>,
        r: Box<FormulaNode>,
    },
    Call {
        fn_name: String,
        args: Vec<FormulaNode>,
    },
}

fn tokenize_base_formula(src: &str) -> Result<Vec<BTok>, &'static str> {
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    let mut toks = Vec::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            let n: f64 = s.parse().map_err(|_| "#NUM?")?;
            toks.push(BTok::Num(n));
            continue;
        }
        if ch == '"' {
            i += 1;
            let mut v = String::new();
            while i < chars.len() && chars[i] != '"' {
                v.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err("#SYNTAX");
            }
            i += 1;
            toks.push(BTok::Str(v));
            continue;
        }
        if ch == '[' {
            i += 1;
            let mut v = String::new();
            while i < chars.len() && chars[i] != ']' {
                v.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err("#SYNTAX");
            }
            i += 1;
            toks.push(BTok::Ref(v.trim().to_string()));
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            toks.push(BTok::Ident(s.to_ascii_uppercase()));
            continue;
        }
        if i + 1 < chars.len() {
            let two: String = chars[i..i + 2].iter().collect();
            if matches!(two.as_str(), "<=" | ">=" | "!=" | "<>") {
                toks.push(BTok::Op(if two == "<>" { "!=".into() } else { two }));
                i += 2;
                continue;
            }
        }
        if "+-*/%^&=<>(),".contains(ch) {
            toks.push(BTok::Op(ch.to_string()));
            i += 1;
            continue;
        }
        return Err("#SYNTAX");
    }
    Ok(toks)
}

fn op_prec(op: &str) -> Option<u8> {
    match op {
        "&" => Some(1),
        "=" | "!=" | "<" | "<=" | ">" | ">=" => Some(2),
        "+" | "-" => Some(3),
        "*" | "/" | "%" => Some(4),
        _ => None,
    }
}

struct BaseParser {
    toks: Vec<BTok>,
    i: usize,
}

impl BaseParser {
    fn peek(&self) -> Option<&BTok> {
        self.toks.get(self.i)
    }

    fn next(&mut self) -> Result<BTok, &'static str> {
        let t = self.toks.get(self.i).cloned().ok_or("#SYNTAX")?;
        self.i += 1;
        Ok(t)
    }

    fn parse_expr(&mut self, min_prec: u8) -> Result<FormulaNode, &'static str> {
        let mut left = self.parse_unary()?;
        while let Some(op) = match self.peek() {
            Some(BTok::Op(o)) => op_prec(o)
                .filter(|&p| p >= min_prec)
                .map(|p| (o.clone(), p)),
            _ => None,
        } {
            self.next()?;
            let right = self.parse_expr(op.1 + 1)?;
            left = FormulaNode::Bin {
                op: op.0,
                l: Box::new(left),
                r: Box::new(right),
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<FormulaNode, &'static str> {
        if let Some(BTok::Op(o)) = self.peek().cloned() {
            if o == "-" || o == "+" {
                self.next()?;
                let v = self.parse_unary()?;
                return Ok(if o == "-" {
                    FormulaNode::Neg(Box::new(v))
                } else {
                    v
                });
            }
        }
        self.parse_pow()
    }

    fn parse_pow(&mut self) -> Result<FormulaNode, &'static str> {
        let base = self.parse_atom()?;
        if matches!(self.peek(), Some(BTok::Op(o)) if o == "^") {
            self.next()?;
            let r = self.parse_unary()?;
            return Ok(FormulaNode::Bin {
                op: "^".into(),
                l: Box::new(base),
                r: Box::new(r),
            });
        }
        Ok(base)
    }

    fn parse_atom(&mut self) -> Result<FormulaNode, &'static str> {
        match self.next()? {
            BTok::Num(n) => Ok(FormulaNode::Lit(BaseFormulaValue::Number(n))),
            BTok::Str(s) => Ok(FormulaNode::Lit(BaseFormulaValue::Text(s))),
            BTok::Ref(name) => Ok(FormulaNode::Ref(name)),
            BTok::Ident(name) => {
                if name == "TRUE" {
                    return Ok(FormulaNode::Lit(BaseFormulaValue::Bool(true)));
                }
                if name == "FALSE" {
                    return Ok(FormulaNode::Lit(BaseFormulaValue::Bool(false)));
                }
                if matches!(self.peek(), Some(BTok::Op(o)) if o == "(") {
                    self.next()?;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(BTok::Op(o)) if o == ")") {
                        args.push(self.parse_expr(0)?);
                        while matches!(self.peek(), Some(BTok::Op(o)) if o == ",") {
                            self.next()?;
                            args.push(self.parse_expr(0)?);
                        }
                    }
                    let end = self.next()?;
                    if end != BTok::Op(")".into()) {
                        return Err("#SYNTAX");
                    }
                    return Ok(FormulaNode::Call {
                        fn_name: name,
                        args,
                    });
                }
                Err("#NAME?")
            }
            BTok::Op(o) if o == "(" => {
                let e = self.parse_expr(0)?;
                if self.next()? != BTok::Op(")".into()) {
                    return Err("#SYNTAX");
                }
                Ok(e)
            }
            _ => Err("#SYNTAX"),
        }
    }
}

pub fn parse_base_formula(src: &str) -> Result<FormulaNode, &'static str> {
    let toks = tokenize_base_formula(src)?;
    let mut p = BaseParser { toks, i: 0 };
    let node = p.parse_expr(0)?;
    if p.i != p.toks.len() {
        return Err("#SYNTAX");
    }
    Ok(node)
}

pub fn formula_refs(src: &str) -> Vec<String> {
    let Ok(toks) = tokenize_base_formula(src) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in toks {
        if let BTok::Ref(r) = t {
            if seen.insert(r.clone()) {
                out.push(r);
            }
        }
    }
    out
}

pub fn formula_valid(src: &str) -> bool {
    parse_base_formula(src).is_ok()
}

fn eval_base_node(
    node: &FormulaNode,
    get_ref: &mut dyn FnMut(&str) -> Result<BaseFormulaValue, &'static str>,
) -> Result<BaseFormulaValue, &'static str> {
    match node {
        FormulaNode::Lit(v) => Ok(v.clone()),
        FormulaNode::Ref(name) => get_ref(name),
        FormulaNode::Neg(inner) => Ok(BaseFormulaValue::Number(-eval_base_node(inner, get_ref)?.as_num()?)),
        FormulaNode::Bin { op, l, r } => {
            if op == "&" {
                let lv = eval_base_node(l, get_ref)?;
                let rv = eval_base_node(r, get_ref)?;
                return Ok(BaseFormulaValue::Text(format!("{}{}", lv.as_str(), rv.as_str())));
            }
            let lv = eval_base_node(l, get_ref)?;
            let rv = eval_base_node(r, get_ref)?;
            if matches!(op.as_str(), "=" | "!=" | "<" | "<=" | ">" | ">=") {
                let b = if matches!(lv, BaseFormulaValue::Text(_))
                    || matches!(rv, BaseFormulaValue::Text(_))
                {
                    let a = lv.as_str();
                    let b = rv.as_str();
                    match op.as_str() {
                        "=" => a == b,
                        "!=" => a != b,
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    }
                } else {
                    let a = lv.as_num()?;
                    let b = rv.as_num()?;
                    match op.as_str() {
                        "=" => (a - b).abs() < 1e-12,
                        "!=" => (a - b).abs() >= 1e-12,
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    }
                };
                return Ok(BaseFormulaValue::Bool(b));
            }
            let x = lv.as_num()?;
            let y = rv.as_num()?;
            let res = match op.as_str() {
                "+" => x + y,
                "-" => x - y,
                "*" => x * y,
                "/" => {
                    if y == 0.0 {
                        return Err("#DIV/0!");
                    }
                    x / y
                }
                "%" => {
                    if y == 0.0 {
                        return Err("#DIV/0!");
                    }
                    x % y
                }
                "^" => x.powf(y),
                _ => return Err("#SYNTAX"),
            };
            Ok(BaseFormulaValue::Number(res))
        }
        FormulaNode::Call { fn_name, args } => {
            if fn_name == "IF" {
                if args.len() < 2 {
                    return Err("#SYNTAX");
                }
                return if eval_base_node(&args[0], get_ref)?.as_bool() {
                    eval_base_node(&args[1], get_ref)
                } else if args.len() >= 3 {
                    eval_base_node(&args[2], get_ref)
                } else {
                    Ok(BaseFormulaValue::Null)
                };
            }
            if fn_name == "IFS" {
                for chunk in args.as_chunks::<2>().0 {
                    if eval_base_node(&chunk[0], get_ref)?.as_bool() {
                        return eval_base_node(&chunk[1], get_ref);
                    }
                }
                return if args.len() % 2 == 1 {
                    eval_base_node(args.last().unwrap(), get_ref)
                } else {
                    Ok(BaseFormulaValue::Null)
                };
            }
            let mut evaled = Vec::with_capacity(args.len());
            for a in args {
                evaled.push(eval_base_node(a, get_ref)?);
            }
            eval_base_func(fn_name, &evaled)
        }
    }
}

fn eval_base_func(name: &str, a: &[BaseFormulaValue]) -> Result<BaseFormulaValue, &'static str> {
    let g = |idx: usize| -> Result<&BaseFormulaValue, &'static str> { a.get(idx).ok_or("#VALUE?") };
    match name {
        "ABS" => Ok(BaseFormulaValue::Number(g(0)?.as_num()?.abs())),
        "ROUND" => {
            let p = a.get(1).map(BaseFormulaValue::as_num).transpose()?.unwrap_or(0.0);
            let m = 10f64.powf(p);
            Ok(BaseFormulaValue::Number((g(0)?.as_num()? * m).round() / m))
        }
        "FLOOR" => Ok(BaseFormulaValue::Number(g(0)?.as_num()?.floor())),
        "CEILING" => Ok(BaseFormulaValue::Number(g(0)?.as_num()?.ceil())),
        "MOD" => {
            let x = g(0)?.as_num()?;
            let y = g(1)?.as_num()?;
            if y == 0.0 {
                Err("#DIV/0!")
            } else {
                Ok(BaseFormulaValue::Number(x % y))
            }
        }
        "POW" | "POWER" => Ok(BaseFormulaValue::Number(g(0)?.as_num()?.powf(g(1)?.as_num()?))),
        "SQRT" => {
            let x = g(0)?.as_num()?;
            if x < 0.0 {
                Err("#NUM?")
            } else {
                Ok(BaseFormulaValue::Number(x.sqrt()))
            }
        }
        "INT" => Ok(BaseFormulaValue::Number(g(0)?.as_num()?.trunc())),
        "MIN" => {
            if a.is_empty() {
                return Err("#VALUE?");
            }
            let mut m = f64::INFINITY;
            for x in a {
                m = m.min(x.as_num()?);
            }
            Ok(BaseFormulaValue::Number(m))
        }
        "MAX" => {
            if a.is_empty() {
                return Err("#VALUE?");
            }
            let mut m = f64::NEG_INFINITY;
            for x in a {
                m = m.max(x.as_num()?);
            }
            Ok(BaseFormulaValue::Number(m))
        }
        "SUM" => {
            let mut s = 0.0;
            for x in a {
                s += x.as_num()?;
            }
            Ok(BaseFormulaValue::Number(s))
        }
        "AVERAGE" => {
            if a.is_empty() {
                return Err("#DIV/0!");
            }
            let mut s = 0.0;
            for x in a {
                s += x.as_num()?;
            }
            Ok(BaseFormulaValue::Number(s / a.len() as f64))
        }
        "AND" => Ok(BaseFormulaValue::Bool(a.iter().all(BaseFormulaValue::as_bool))),
        "OR" => Ok(BaseFormulaValue::Bool(a.iter().any(BaseFormulaValue::as_bool))),
        "NOT" => Ok(BaseFormulaValue::Bool(!g(0)?.as_bool())),
        "ISBLANK" => Ok(BaseFormulaValue::Bool(matches!(
            a.first(),
            None | Some(BaseFormulaValue::Null)
        ) || matches!(a.first(), Some(BaseFormulaValue::Text(s)) if s.is_empty()))),
        "LEN" => Ok(BaseFormulaValue::Number(g(0)?.as_str().chars().count() as f64)),
        "UPPER" => Ok(BaseFormulaValue::Text(g(0)?.as_str().to_uppercase())),
        "LOWER" => Ok(BaseFormulaValue::Text(g(0)?.as_str().to_lowercase())),
        "CONCATENATE" | "CONCAT" => Ok(BaseFormulaValue::Text(
            a.iter().map(BaseFormulaValue::as_str).collect::<Vec<_>>().join(""),
        )),
        "LEFT" => {
            let s = g(0)?.as_str();
            let n = g(1)?.as_num()?.max(0.0).trunc() as usize;
            Ok(BaseFormulaValue::Text(s.chars().take(n).collect()))
        }
        "RIGHT" => {
            let s = g(0)?.as_str();
            let n = g(1)?.as_num()?.max(0.0).trunc() as usize;
            let cs: Vec<char> = s.chars().collect();
            let skip = cs.len().saturating_sub(n);
            Ok(BaseFormulaValue::Text(cs.into_iter().skip(skip).collect()))
        }
        "MID" => {
            let s = g(0)?.as_str();
            let start = (g(1)?.as_num()?.max(1.0).trunc() as usize) - 1;
            let len = g(2)?.as_num()?.max(0.0).trunc() as usize;
            Ok(BaseFormulaValue::Text(s.chars().skip(start).take(len).collect()))
        }
        "TRIM" => Ok(BaseFormulaValue::Text(g(0)?.as_str().trim().to_string())),
        "CONTAINS" => Ok(BaseFormulaValue::Bool(g(0)?.as_str().contains(&g(1)?.as_str()))),
        "BLANK" => Ok(BaseFormulaValue::Null),
        "VALUE" => {
            let s = g(0)?.as_str();
            let t = if s.is_empty() { "0" } else { s.trim() };
            t.parse::<f64>()
                .map(BaseFormulaValue::Number)
                .map_err(|_| "#VALUE?")
        }
        "TEXT" => Ok(BaseFormulaValue::Text(g(0)?.as_str())),
        "TODAY" => {
            let (y, m, d, _, _, _) = current_ymd_hms();
            Ok(BaseFormulaValue::Text(format!("{y:04}-{m:02}-{d:02}")))
        }
        "NOW" => {
            let (y, m, d, hh, mm, ss) = current_ymd_hms();
            Ok(BaseFormulaValue::Text(format!(
                "{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"
            )))
        }
        "YEAR" => {
            let s = g(0)?.as_str();
            let serial = parse_date_to_serial(&s).ok_or("#VALUE?")?;
            Ok(BaseFormulaValue::Number(serial_to_datetime(serial).0 as f64))
        }
        "MONTH" => {
            let s = g(0)?.as_str();
            let serial = parse_date_to_serial(&s).ok_or("#VALUE?")?;
            Ok(BaseFormulaValue::Number(serial_to_datetime(serial).1 as f64))
        }
        "DAY" => {
            let s = g(0)?.as_str();
            let serial = parse_date_to_serial(&s).ok_or("#VALUE?")?;
            Ok(BaseFormulaValue::Number(serial_to_datetime(serial).2 as f64))
        }
        _ => Err("#NAME?"),
    }
}

pub fn eval_base_formula(
    src: &str,
    env: &HashMap<String, BaseFormulaValue>,
) -> Result<BaseFormulaValue, &'static str> {
    let ast = parse_base_formula(src)?;
    eval_base_node(&ast, &mut |name| {
        Ok(env
            .get(&name.trim().to_ascii_lowercase())
            .cloned()
            .unwrap_or(BaseFormulaValue::Null))
    })
}

fn cell_to_base_formula_val(val: Option<&BaseCellValue>) -> BaseFormulaValue {
    match val {
        None | Some(BaseCellValue::Null) => BaseFormulaValue::Null,
        Some(BaseCellValue::Bool(b)) => BaseFormulaValue::Bool(*b),
        Some(BaseCellValue::Number(n)) => BaseFormulaValue::Number(*n),
        Some(BaseCellValue::Text(s)) => BaseFormulaValue::Text(s.clone()),
        Some(other) => BaseFormulaValue::Text(other.format_text()),
    }
}

/// Evaluate all `formula` fields on a single record in dependency order, detecting cycles (`#CYCLE`).
pub fn eval_record_formulas(
    record: &BaseRichRecord,
    fields: &[BaseField],
    computed_overrides: Option<&BTreeMap<u64, BaseCellValue>>,
) -> BTreeMap<u64, BaseFormulaValue> {
    let mut by_lower: HashMap<String, &BaseField> = HashMap::new();
    let mut formula_fields: Vec<&BaseField> = Vec::new();
    for f in fields {
        by_lower.insert(f.name.trim().to_ascii_lowercase(), f);
        if f.field_type == FieldType::Formula {
            formula_fields.push(f);
        }
    }

    let mut results: BTreeMap<u64, BaseFormulaValue> = BTreeMap::new();
    let mut visiting: HashSet<u64> = HashSet::new();
    let mut evaluated: HashSet<u64> = HashSet::new();

    fn eval_field(
        field: &BaseField,
        record: &BaseRichRecord,
        by_lower: &HashMap<String, &BaseField>,
        computed_overrides: Option<&BTreeMap<u64, BaseCellValue>>,
        results: &mut BTreeMap<u64, BaseFormulaValue>,
        visiting: &mut HashSet<u64>,
        evaluated: &mut HashSet<u64>,
    ) -> BaseFormulaValue {
        if evaluated.contains(&field.id) {
            return results.get(&field.id).cloned().unwrap_or(BaseFormulaValue::Null);
        }
        if !visiting.insert(field.id) {
            let cyc = BaseFormulaValue::Text("#CYCLE".to_string());
            results.insert(field.id, cyc.clone());
            return cyc;
        }
        let expr = field.formula.as_deref().unwrap_or("").trim();
        let out = if expr.is_empty() {
            BaseFormulaValue::Null
        } else {
            match parse_base_formula(expr) {
                Err(e) => BaseFormulaValue::Text(e.to_string()),
                Ok(ast) => {
                    let res = eval_base_node(&ast, &mut |name| {
                        let Some(&ref_field) = by_lower.get(&name.trim().to_ascii_lowercase()) else {
                            return Ok(BaseFormulaValue::Null);
                        };
                        if ref_field.field_type == FieldType::Formula {
                            let v = eval_field(
                                ref_field,
                                record,
                                by_lower,
                                computed_overrides,
                                results,
                                visiting,
                                evaluated,
                            );
                            if matches!(&v, BaseFormulaValue::Text(s) if s == "#CYCLE") {
                                return Err("#CYCLE");
                            }
                            return Ok(v);
                        }
                        if let Some(ov) = computed_overrides.and_then(|m| m.get(&ref_field.id)) {
                            return Ok(cell_to_base_formula_val(Some(ov)));
                        }
                        if ref_field.field_type == FieldType::Autonumber {
                            if let Some(BaseCellValue::Number(n)) = record.cells.get(&ref_field.id.to_string()) {
                                return Ok(BaseFormulaValue::Number(*n));
                            }
                            return Ok(BaseFormulaValue::Number(record.id as f64));
                        }
                        Ok(cell_to_base_formula_val(record.cells.get(&ref_field.id.to_string())))
                    });
                    match res {
                        Ok(v) => v,
                        Err(e) => BaseFormulaValue::Text(e.to_string()),
                    }
                }
            }
        };
        visiting.remove(&field.id);
        evaluated.insert(field.id);
        results.insert(field.id, out.clone());
        out
    }

    for f in formula_fields {
        eval_field(
            f,
            record,
            &by_lower,
            computed_overrides,
            &mut results,
            &mut visiting,
            &mut evaluated,
        );
    }
    results
}

// ---------------------------------------------------------------------------
// Cross-table Link & Lookup resolution + Query + Grouping + Stats
// ---------------------------------------------------------------------------

impl BaseSnapshot {
    pub fn table_fields(&self, table_id: u64) -> Vec<&BaseField> {
        let mut fs: Vec<&BaseField> = self.fields.iter().filter(|f| f.table_id == table_id).collect();
        fs.sort_by_key(|f| (f.position, f.id));
        fs
    }

    pub fn table_records(&self, table_id: u64) -> Vec<&BaseRichRecord> {
        let mut rs: Vec<&BaseRichRecord> =
            self.records.iter().filter(|r| r.table_id == table_id).collect();
        rs.sort_by_key(|r| (r.position, r.id));
        rs
    }

    /// Resolve cross-table `link` display labels and `lookup` field values for a record.
    pub fn resolve_links_and_lookups(
        &self,
        table_id: u64,
        record: &BaseRichRecord,
    ) -> BTreeMap<u64, BaseCellValue> {
        let mut resolved = BTreeMap::new();
        let fields = self.table_fields(table_id);

        for f in &fields {
            if f.field_type == FieldType::Link {
                if let Some(target_tid) = f.target_table_id {
                    let ids = record
                        .cells
                        .get(&f.id.to_string())
                        .map(BaseCellValue::to_id_list)
                        .unwrap_or_default();
                    let target_primary = self
                        .fields
                        .iter()
                        .find(|tf| tf.table_id == target_tid && tf.is_primary)
                        .or_else(|| self.fields.iter().find(|tf| tf.table_id == target_tid));
                    let labels: Vec<String> = ids
                        .iter()
                        .filter_map(|&rid| {
                            let target_rec = self
                                .records
                                .iter()
                                .find(|r| r.table_id == target_tid && r.id == rid)?;
                            let text = target_primary
                                .and_then(|pf| target_rec.cells.get(&pf.id.to_string()))
                                .map(BaseCellValue::format_text)
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| format!("#{rid}"));
                            Some(text)
                        })
                        .collect();
                    if !labels.is_empty() {
                        resolved.insert(f.id, BaseCellValue::Strings(labels));
                    }
                }
            }
        }

        for f in &fields {
            if f.field_type == FieldType::Lookup {
                if let (Some(link_fid), Some(lookup_fid)) = (f.link_field_id, f.lookup_field_id) {
                    let link_field = fields.iter().find(|lf| lf.id == link_fid);
                    if let Some(target_tid) = link_field.and_then(|lf| lf.target_table_id) {
                        let ids = record
                            .cells
                            .get(&link_fid.to_string())
                            .map(BaseCellValue::to_id_list)
                            .unwrap_or_default();
                        let vals: Vec<String> = ids
                            .iter()
                            .filter_map(|&rid| {
                                let target_rec = self
                                    .records
                                    .iter()
                                    .find(|r| r.table_id == target_tid && r.id == rid)?;
                                target_rec
                                    .cells
                                    .get(&lookup_fid.to_string())
                                    .map(BaseCellValue::format_text)
                            })
                            .filter(|s| !s.is_empty())
                            .collect();
                        let val = if vals.is_empty() {
                            BaseCellValue::Null
                        } else if vals.len() == 1 {
                            if let Ok(n) = vals[0].parse::<f64>() {
                                BaseCellValue::Number(n)
                            } else {
                                BaseCellValue::Text(vals[0].clone())
                            }
                        } else {
                            BaseCellValue::Strings(vals)
                        };
                        resolved.insert(f.id, val);
                    }
                }
            }
        }
        resolved
    }

    /// Recompute `lookup` and `formula` fields for all records in `table_id`.
    pub fn recalculate_table(&mut self, table_id: u64) {
        let fields_owned: Vec<BaseField> = self
            .fields
            .iter()
            .filter(|f| f.table_id == table_id)
            .cloned()
            .collect();

        let rec_ids: Vec<u64> = self
            .records
            .iter()
            .filter(|r| r.table_id == table_id)
            .map(|r| r.id)
            .collect();

        let mut updates: Vec<(u64, BTreeMap<u64, BaseCellValue>)> = Vec::new();
        for rid in rec_ids {
            if let Some(rec) = self
                .records
                .iter()
                .find(|r| r.table_id == table_id && r.id == rid)
            {
                let mut overrides = self.resolve_links_and_lookups(table_id, rec);
                let formula_vals = eval_record_formulas(rec, &fields_owned, Some(&overrides));
                for (fid, val) in formula_vals {
                    overrides.insert(fid, val.into_cell_value());
                }
                updates.push((rid, overrides));
            }
        }

        let lookup_ids: HashSet<u64> = fields_owned
            .iter()
            .filter(|f| matches!(f.field_type, FieldType::Lookup | FieldType::Formula))
            .map(|f| f.id)
            .collect();

        for (rid, map) in updates {
            if let Some(rec) = self
                .records
                .iter_mut()
                .find(|r| r.table_id == table_id && r.id == rid)
            {
                for (fid, val) in map {
                    if lookup_ids.contains(&fid) {
                        rec.cells.insert(fid.to_string(), val);
                    }
                }
            }
        }
    }

    /// Verify schema consistency, link/lookup targets, and formula cycles.
    pub fn verify(&self) -> BaseVerifyReport {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let table_ids: HashSet<u64> = self.tables.iter().map(|t| t.id).collect();
        let mut seen_table_names = HashSet::new();

        for t in &self.tables {
            if !seen_table_names.insert(t.name.trim().to_ascii_lowercase()) {
                errors.push(format!("duplicate table name: {}", t.name));
            }
            let t_fields = self.table_fields(t.id);
            if t_fields.is_empty() {
                warnings.push(format!("table '{}' has no fields", t.name));
            } else if !t_fields.iter().any(|f| f.is_primary) {
                warnings.push(format!("table '{}' has no primary field", t.name));
            }
            let mut seen_fnames = HashSet::new();
            for f in &t_fields {
                if !seen_fnames.insert(f.name.trim().to_ascii_lowercase()) {
                    errors.push(format!("table '{}' has duplicate field '{}'", t.name, f.name));
                }
                if f.field_type == FieldType::Link {
                    if let Some(tid) = f.target_table_id {
                        if !table_ids.contains(&tid) {
                            errors.push(format!(
                                "link field '{}' references missing table {tid}",
                                f.name
                            ));
                        }
                    } else {
                        errors.push(format!("link field '{}' missing targetTableId", f.name));
                    }
                }
                if f.field_type == FieldType::Lookup {
                    let link_f = f.link_field_id.and_then(|lid| t_fields.iter().find(|x| x.id == lid));
                    if let Some(lf) = link_f {
                        if let Some(tid) = lf.target_table_id {
                            if let Some(look_fid) = f.lookup_field_id {
                                let exists = self
                                    .fields
                                    .iter()
                                    .any(|tf| tf.table_id == tid && tf.id == look_fid);
                                if !exists {
                                    errors.push(format!(
                                        "lookup field '{}' references missing target field {look_fid}",
                                        f.name
                                    ));
                                }
                            } else {
                                errors.push(format!(
                                    "lookup field '{}' missing lookupFieldId",
                                    f.name
                                ));
                            }
                        }
                    } else {
                        errors.push(format!("lookup field '{}' missing valid linkFieldId", f.name));
                    }
                }
                if f.field_type == FieldType::Formula {
                    let expr = f.formula.as_deref().unwrap_or("");
                    if !expr.trim().is_empty() && !formula_valid(expr) {
                        errors.push(format!("formula field '{}' has invalid syntax: {expr}", f.name));
                    }
                }
            }

            // Detect formula cycles on first record or dummy record
            let dummy = BaseRichRecord {
                id: 0,
                base_id: 0,
                table_id: t.id,
                cells: BTreeMap::new(),
                position: 0,
                creator_id: None,
                created_at: None,
                updated_at: None,
            };
            let owned_fields: Vec<BaseField> = t_fields.into_iter().cloned().collect();
            let res = eval_record_formulas(&dummy, &owned_fields, None);
            for (fid, val) in res {
                if matches!(val, BaseFormulaValue::Text(s) if s == "#CYCLE") {
                    errors.push(format!(
                        "formula cycle detected in table '{}' field {fid}",
                        t.name
                    ));
                }
            }
        }

        for v in &self.views {
            if !table_ids.contains(&v.table_id) {
                errors.push(format!(
                    "view '{}' references missing table {}",
                    v.name, v.table_id
                ));
            }
        }

        BaseVerifyReport {
            ok: errors.is_empty(),
            errors,
            warnings,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseVerifyReport {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRecordsOptions {
    #[serde(default)]
    pub filters: Option<FilterGroup>,
    #[serde(default)]
    pub sorts: Vec<SortSpec>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub group_by: Option<u64>,
    #[serde(default)]
    pub groups: Vec<u64>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordGroup {
    pub key: String,
    pub label: String,
    pub records: Vec<BaseRichRecord>,
    #[serde(default)]
    pub sub_groups: Vec<RecordGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionStats {
    pub count: usize,
    pub filled: usize,
    pub empty: usize,
    pub unique: usize,
    pub numeric_count: usize,
    pub sum: Option<f64>,
    pub avg: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub checked_count: usize,
    pub checked_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRecordsResult {
    pub total: usize,
    pub records: Vec<BaseRichRecord>,
    #[serde(default)]
    pub groups: Vec<RecordGroup>,
    pub summary: SelectionStats,
}

pub fn evaluate_filter_rule(record: &BaseRichRecord, rule: &FilterRule) -> bool {
    let cell = record.cells.get(&rule.f.to_string());
    let val_empty = cell.is_none_or(BaseCellValue::is_empty);

    match rule.op {
        FilterOp::IsEmpty => val_empty,
        FilterOp::IsNotEmpty => !val_empty,
        FilterOp::Eq => {
            let rv = rule.v.as_ref();
            match cell {
                Some(BaseCellValue::Strings(arr)) => match rv {
                    Some(BaseCellValue::Strings(target)) => arr == target,
                    Some(other) => arr.iter().any(|x| x == &other.format_text()),
                    None => false,
                },
                Some(BaseCellValue::Ids(ids)) => match rv {
                    Some(BaseCellValue::Ids(target)) => ids == target,
                    Some(other) => ids.iter().any(|id| id.to_string() == other.format_text()),
                    None => false,
                },
                _ => {
                    let lhs = cell.map(BaseCellValue::format_text).unwrap_or_default();
                    let rhs = rv.map(BaseCellValue::format_text).unwrap_or_default();
                    lhs == rhs
                }
            }
        }
        FilterOp::Neq => !evaluate_filter_rule(
            record,
            &FilterRule {
                f: rule.f,
                op: FilterOp::Eq,
                v: rule.v.clone(),
            },
        ),
        FilterOp::Contains => {
            let target = rule.v.as_ref().map(BaseCellValue::format_text).unwrap_or_default();
            if let (Some(BaseCellValue::Strings(arr)), Some(BaseCellValue::Strings(req))) =
                (cell, rule.v.as_ref())
            {
                return req.iter().all(|x| arr.contains(x));
            }
            let hay = cell
                .map(BaseCellValue::format_text)
                .unwrap_or_default()
                .to_ascii_lowercase();
            hay.contains(&target.to_ascii_lowercase())
        }
        FilterOp::NotContains => !evaluate_filter_rule(
            record,
            &FilterRule {
                f: rule.f,
                op: FilterOp::Contains,
                v: rule.v.clone(),
            },
        ),
        FilterOp::In => {
            let candidates: Vec<String> = match rule.v.as_ref() {
                Some(BaseCellValue::Strings(ss)) => ss.clone(),
                Some(BaseCellValue::Ids(ids)) => ids.iter().map(u64::to_string).collect(),
                Some(other) => vec![other.format_text()],
                None => Vec::new(),
            };
            match cell {
                Some(BaseCellValue::Strings(arr)) => arr.iter().any(|x| candidates.contains(x)),
                Some(BaseCellValue::Ids(ids)) => {
                    ids.iter().any(|id| candidates.contains(&id.to_string()))
                }
                _ => candidates.contains(&cell.map(BaseCellValue::format_text).unwrap_or_default()),
            }
        }
        FilterOp::Gt | FilterOp::Gte | FilterOp::Lt | FilterOp::Lte => {
            let a_num = cell.and_then(BaseCellValue::to_numeric);
            let b_num = rule.v.as_ref().and_then(BaseCellValue::to_numeric);
            if let (Some(a), Some(b)) = (a_num, b_num) {
                return match rule.op {
                    FilterOp::Gt => a > b,
                    FilterOp::Gte => a >= b,
                    FilterOp::Lt => a < b,
                    FilterOp::Lte => a <= b,
                    _ => false,
                };
            }
            let sa = cell.map(BaseCellValue::format_text).unwrap_or_default();
            let sb = rule.v.as_ref().map(BaseCellValue::format_text).unwrap_or_default();
            if sa.is_empty() {
                return false;
            }
            match rule.op {
                FilterOp::Gt => sa > sb,
                FilterOp::Gte => sa >= sb,
                FilterOp::Lt => sa < sb,
                FilterOp::Lte => sa <= sb,
                _ => false,
            }
        }
    }
}

pub fn match_fill_rule(record: &BaseRichRecord, fills: &[FillRule]) -> Option<u32> {
    for rule in fills {
        let fr = FilterRule {
            f: rule.f,
            op: rule.op,
            v: rule.v.clone(),
        };
        if evaluate_filter_rule(record, &fr) {
            return Some(rule.color);
        }
    }
    None
}

fn compare_base_cells(
    a: Option<&BaseCellValue>,
    b: Option<&BaseCellValue>,
    field: Option<&BaseField>,
) -> std::cmp::Ordering {
    if let Some(f) = field {
        if f.field_type.is_numeric() {
            let na = a.and_then(BaseCellValue::to_numeric).unwrap_or(0.0);
            let nb = b.and_then(BaseCellValue::to_numeric).unwrap_or(0.0);
            return na.total_cmp(&nb);
        }
        if f.field_type == FieldType::Checkbox {
            let ba = a.is_some_and(BaseCellValue::to_bool);
            let bb = b.is_some_and(BaseCellValue::to_bool);
            return ba.cmp(&bb);
        }
        if f.field_type == FieldType::Select && !f.options.is_empty() {
            let sa = a.map(BaseCellValue::format_text).unwrap_or_default();
            let sb = b.map(BaseCellValue::format_text).unwrap_or_default();
            let ia = f.options.iter().position(|o| o == &sa);
            let ib = f.options.iter().position(|o| o == &sb);
            if let (Some(x), Some(y)) = (ia, ib) {
                return x.cmp(&y);
            }
        }
    }
    let sa = a.map(BaseCellValue::format_text).unwrap_or_default();
    let sb = b.map(BaseCellValue::format_text).unwrap_or_default();
    sa.to_ascii_lowercase().cmp(&sb.to_ascii_lowercase())
}

fn build_groups_recursive(
    records: &[BaseRichRecord],
    group_fields: &[u64],
    field_by_id: &HashMap<u64, &BaseField>,
) -> Vec<RecordGroup> {
    let Some((&gid, rest)) = group_fields.split_first() else {
        return Vec::new();
    };
    let g_field = field_by_id.get(&gid).copied();
    let mut order_keys: Vec<String> = Vec::new();
    let mut map: HashMap<String, (String, Vec<BaseRichRecord>)> = HashMap::new();

    for rec in records {
        let raw = rec.cells.get(&gid.to_string());
        let empty = raw.is_none_or(BaseCellValue::is_empty);
        let label = if empty {
            "(Empty)".to_string()
        } else {
            raw.map(BaseCellValue::format_text).unwrap_or_default()
        };
        let key = if empty {
            "__empty__".to_string()
        } else {
            label.clone()
        };
        if !map.contains_key(&key) {
            order_keys.push(key.clone());
            map.insert(key.clone(), (label, Vec::new()));
        }
        if let Some(entry) = map.get_mut(&key) {
            entry.1.push(rec.clone());
        }
    }

    if let Some(f) = g_field {
        if f.field_type == FieldType::Select && !f.options.is_empty() {
            order_keys.sort_by(|a, b| {
                if a == "__empty__" {
                    return std::cmp::Ordering::Greater;
                }
                if b == "__empty__" {
                    return std::cmp::Ordering::Less;
                }
                let ia = f.options.iter().position(|o| o == a).unwrap_or(9999);
                let ib = f.options.iter().position(|o| o == b).unwrap_or(9999);
                ia.cmp(&ib)
            });
        }
    }

    order_keys
        .into_iter()
        .filter_map(|k| {
            let (label, recs) = map.remove(&k)?;
            let sub_groups = build_groups_recursive(&recs, rest, field_by_id);
            Some(RecordGroup {
                key: k,
                label,
                records: recs,
                sub_groups,
            })
        })
        .collect()
}

pub fn compute_selection_stats(values: &[Option<&BaseCellValue>]) -> SelectionStats {
    let count = values.len();
    let mut filled = 0usize;
    let mut empty = 0usize;
    let mut unique_set = HashSet::new();
    let mut numeric_count = 0usize;
    let mut sum = 0.0;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut checked_count = 0usize;
    let mut bool_count = 0usize;

    for v in values {
        if v.is_none_or(BaseCellValue::is_empty) {
            empty += 1;
            continue;
        }
        let val = v.unwrap();
        filled += 1;
        unique_set.insert(val.format_text());
        if let BaseCellValue::Bool(b) = val {
            bool_count += 1;
            if *b {
                checked_count += 1;
            }
        }
        if let Some(n) = val.to_numeric() {
            numeric_count += 1;
            sum += n;
            min = min.min(n);
            max = max.max(n);
        }
    }

    SelectionStats {
        count,
        filled,
        empty,
        unique: unique_set.len(),
        numeric_count,
        sum: if numeric_count > 0 { Some(sum) } else { None },
        avg: if numeric_count > 0 {
            Some(sum / numeric_count as f64)
        } else {
            None
        },
        min: if numeric_count > 0 { Some(min) } else { None },
        max: if numeric_count > 0 { Some(max) } else { None },
        checked_count,
        checked_pct: if bool_count > 0 {
            Some((checked_count as f64 / bool_count as f64) * 100.0)
        } else {
            None
        },
    }
}

/// Query records with 11 filter ops, free-text search, multi-sort, multi-group, pagination, and KPI summary.
pub fn query_records(
    records: &[BaseRichRecord],
    fields: &[BaseField],
    options: &QueryRecordsOptions,
) -> QueryRecordsResult {
    let field_by_id: HashMap<u64, &BaseField> = fields.iter().map(|f| (f.id, f)).collect();
    // Filter/search/sort over borrowed records and only clone the returned page:
    // cloning every record (each owning a BTreeMap of cells) dominated latency on
    // large tables.
    let mut out: Vec<&BaseRichRecord> = records.iter().collect();

    if let Some(fg) = &options.filters {
        if !fg.rules.is_empty() {
            out.retain(|rec| match fg.conj {
                FilterConj::Or => fg.rules.iter().any(|r| evaluate_filter_rule(rec, r)),
                FilterConj::And => fg.rules.iter().all(|r| evaluate_filter_rule(rec, r)),
            });
        }
    }

    if let Some(kw) = options.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let lower = kw.to_ascii_lowercase();
        let field_keys: Vec<String> = fields.iter().map(|f| f.id.to_string()).collect();
        out.retain(|rec| {
            field_keys.iter().any(|key| {
                rec.cells
                    .get(key)
                    .is_some_and(|v| v.format_text().to_ascii_lowercase().contains(&lower))
            })
        });
    }

    if !options.sorts.is_empty() {
        let sort_keys: Vec<(String, Option<&BaseField>, bool)> = options
            .sorts
            .iter()
            .map(|s| (s.f.to_string(), field_by_id.get(&s.f).copied(), s.asc))
            .collect();
        out.sort_by(|a, b| {
            for (key, f, asc) in &sort_keys {
                let va = a.cells.get(key);
                let vb = b.cells.get(key);
                let ea = va.is_none_or(BaseCellValue::is_empty);
                let eb = vb.is_none_or(BaseCellValue::is_empty);
                if ea && eb {
                    continue;
                }
                if ea {
                    return std::cmp::Ordering::Greater;
                }
                if eb {
                    return std::cmp::Ordering::Less;
                }
                let cmp = compare_base_cells(va, vb, *f);
                if cmp != std::cmp::Ordering::Equal {
                    return if *asc { cmp } else { cmp.reverse() };
                }
            }
            a.position.cmp(&b.position).then(a.id.cmp(&b.id))
        });
    }

    let summary_field_key = fields
        .iter()
        .find(|f| f.field_type.is_numeric())
        .or_else(|| fields.first())
        .map(|f| f.id.to_string());
    let summary_vals: Vec<Option<&BaseCellValue>> = out
        .iter()
        .map(|r| summary_field_key.as_ref().and_then(|key| r.cells.get(key)))
        .collect();
    let summary = compute_selection_stats(&summary_vals);

    let total = out.len();
    let offset = options.offset.unwrap_or(0);
    let sliced: Vec<BaseRichRecord> = if offset >= out.len() {
        Vec::new()
    } else if let Some(lim) = options.limit {
        out.into_iter().skip(offset).take(lim).cloned().collect()
    } else {
        out.into_iter().skip(offset).cloned().collect()
    };

    let mut group_chain = options.groups.clone();
    if group_chain.is_empty() {
        if let Some(g) = options.group_by {
            group_chain.push(g);
        }
    }
    let groups = if !group_chain.is_empty() {
        build_groups_recursive(&sliced, &group_chain, &field_by_id)
    } else {
        Vec::new()
    };

    QueryRecordsResult {
        total,
        records: sliced,
        groups,
        summary,
    }
}

// ---------------------------------------------------------------------------
// BI Dashboard Aggregation
// ---------------------------------------------------------------------------

pub const DASHBOARD_PALETTE: [&str; 8] = [
    "#3370ff", "#00b42a", "#ff8800", "#7b56d9", "#f54a45", "#14b8a6", "#f59e0b", "#6366f1",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricSummary {
    pub value: f64,
    pub headline: String,
    pub subtext: String,
    #[serde(default)]
    pub progress_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedBucket {
    pub key: String,
    pub label: String,
    pub count: usize,
    pub value: f64,
    pub sum: f64,
    #[serde(default)]
    pub avg: Option<f64>,
    pub share_pct: f64,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupedSeries {
    pub buckets: Vec<GroupedBucket>,
    pub total_value: f64,
    pub total_count: usize,
    pub metric: DashboardMetric,
}

pub fn default_dashboard_widgets(
    fields: &[BaseField],
    table_id: Option<u64>,
) -> Vec<DashboardWidget> {
    let mut widgets = vec![DashboardWidget {
        id: "auto-total".into(),
        widget_type: DashboardWidgetType::Metric,
        title: "Total Records".into(),
        table_id,
        span: 1,
        group_field_id: None,
        metric: DashboardMetric::Count,
        value_field_id: None,
    }];
    let num_field = fields.iter().find(|f| f.field_type.is_numeric());
    if let Some(nf) = num_field {
        widgets.push(DashboardWidget {
            id: format!("auto-sum-{}", nf.id),
            widget_type: DashboardWidgetType::Metric,
            title: format!("{} Sum", nf.name),
            table_id,
            span: 1,
            group_field_id: None,
            metric: DashboardMetric::Sum,
            value_field_id: Some(nf.id),
        });
    }
    if let Some(cb) = fields.iter().find(|f| f.field_type == FieldType::Checkbox) {
        widgets.push(DashboardWidget {
            id: format!("auto-cb-{}", cb.id),
            widget_type: DashboardWidgetType::Metric,
            title: format!("{} Checked %", cb.name),
            table_id,
            span: 1,
            group_field_id: None,
            metric: DashboardMetric::CheckedPct,
            value_field_id: Some(cb.id),
        });
    }
    if let Some(sf) = fields
        .iter()
        .find(|f| matches!(f.field_type, FieldType::Select | FieldType::MultiSelect))
    {
        widgets.push(DashboardWidget {
            id: format!("auto-bar-{}", sf.id),
            widget_type: DashboardWidgetType::Bar,
            title: format!("By {}", sf.name),
            table_id,
            span: 1,
            group_field_id: Some(sf.id),
            metric: if num_field.is_some() {
                DashboardMetric::Sum
            } else {
                DashboardMetric::Count
            },
            value_field_id: num_field.map(|n| n.id),
        });
        widgets.push(DashboardWidget {
            id: format!("auto-pie-{}", sf.id),
            widget_type: DashboardWidgetType::Pie,
            title: format!("{} Distribution", sf.name),
            table_id,
            span: 1,
            group_field_id: Some(sf.id),
            metric: DashboardMetric::Count,
            value_field_id: None,
        });
    }
    widgets
}

fn fmt_metric_num(n: f64) -> String {
    if !n.is_finite() {
        return "—".to_string();
    }
    if (n - n.round()).abs() < 1e-9 && n.abs() < 9e15 {
        format!("{}", n.round() as i64)
    } else {
        format!("{n:.2}")
    }
}

pub fn compute_metric_summary(records: &[BaseRichRecord], widget: &DashboardWidget) -> MetricSummary {
    match widget.metric {
        DashboardMetric::Count => MetricSummary {
            value: records.len() as f64,
            headline: records.len().to_string(),
            subtext: "records".to_string(),
            progress_pct: None,
        },
        DashboardMetric::CheckedPct => {
            let key = widget.value_field_id.map(|id| id.to_string()).unwrap_or_default();
            let checked = records
                .iter()
                .filter(|r| r.cells.get(&key).is_some_and(BaseCellValue::to_bool))
                .count();
            let pct = if records.is_empty() {
                0.0
            } else {
                (checked as f64 / records.len() as f64) * 100.0
            };
            MetricSummary {
                value: pct,
                headline: format!("{pct:.1}%"),
                subtext: format!("{checked}/{} checked", records.len()),
                progress_pct: Some(pct),
            }
        }
        _ => {
            let key = widget.value_field_id.map(|id| id.to_string()).unwrap_or_default();
            let nums: Vec<f64> = records
                .iter()
                .filter_map(|r| r.cells.get(&key).and_then(BaseCellValue::to_numeric))
                .collect();
            if nums.is_empty() {
                return MetricSummary {
                    value: 0.0,
                    headline: "—".to_string(),
                    subtext: "0 numeric values".to_string(),
                    progress_pct: None,
                };
            }
            let val = match widget.metric {
                DashboardMetric::Sum => nums.iter().sum(),
                DashboardMetric::Avg => nums.iter().sum::<f64>() / nums.len() as f64,
                DashboardMetric::Min => nums.iter().copied().reduce(f64::min).unwrap_or(0.0),
                DashboardMetric::Max => nums.iter().copied().reduce(f64::max).unwrap_or(0.0),
                _ => 0.0,
            };
            MetricSummary {
                value: val,
                headline: fmt_metric_num(val),
                subtext: format!("from {} records", nums.len()),
                progress_pct: None,
            }
        }
    }
}

pub fn compute_grouped_series(
    records: &[BaseRichRecord],
    fields: &[BaseField],
    widget: &DashboardWidget,
) -> GroupedSeries {
    let g_field = widget
        .group_field_id
        .and_then(|gid| fields.iter().find(|f| f.id == gid));
    let val_key = widget.value_field_id.map(|id| id.to_string());

    struct Acc {
        label: String,
        count: usize,
        nums: Vec<f64>,
        checked: usize,
    }
    let mut acc: BTreeMap<String, Acc> = BTreeMap::new();

    let mut add_to = |key: String, label: String, rec: &BaseRichRecord| {
        let entry = acc.entry(key).or_insert_with(|| Acc {
            label,
            count: 0,
            nums: Vec::new(),
            checked: 0,
        });
        entry.count += 1;
        if let Some(vk) = &val_key {
            if let Some(n) = rec.cells.get(vk).and_then(BaseCellValue::to_numeric) {
                entry.nums.push(n);
            }
            if rec.cells.get(vk).is_some_and(BaseCellValue::to_bool) {
                entry.checked += 1;
            }
        }
    };

    for rec in records {
        let Some(gf) = g_field else {
            add_to("all".into(), "All".into(), rec);
            continue;
        };
        let raw = rec.cells.get(&gf.id.to_string());
        if raw.is_none_or(BaseCellValue::is_empty) {
            add_to("__empty__".into(), "(Empty)".into(), rec);
        } else if gf.field_type == FieldType::MultiSelect {
            if let Some(BaseCellValue::Strings(items)) = raw {
                for item in items {
                    add_to(item.clone(), item.clone(), rec);
                }
            } else {
                let lbl = raw.map(BaseCellValue::format_text).unwrap_or_default();
                add_to(lbl.clone(), lbl, rec);
            }
        } else {
            let lbl = raw.map(BaseCellValue::format_text).unwrap_or_default();
            add_to(lbl.clone(), lbl, rec);
        }
    }

    let mut buckets: Vec<GroupedBucket> = acc
        .into_iter()
        .enumerate()
        .map(|(idx, (key, item))| {
            let sum: f64 = item.nums.iter().sum();
            let avg = if item.nums.is_empty() {
                None
            } else {
                Some(sum / item.nums.len() as f64)
            };
            let value = match widget.metric {
                DashboardMetric::Count => item.count as f64,
                DashboardMetric::Sum => sum,
                DashboardMetric::Avg => avg.unwrap_or(0.0),
                DashboardMetric::Min => item.nums.iter().copied().reduce(f64::min).unwrap_or(0.0),
                DashboardMetric::Max => item.nums.iter().copied().reduce(f64::max).unwrap_or(0.0),
                DashboardMetric::CheckedPct => (item.checked as f64 / item.count.max(1) as f64) * 100.0,
            };
            GroupedBucket {
                key,
                label: item.label,
                count: item.count,
                value,
                sum,
                avg,
                share_pct: 0.0,
                color: DASHBOARD_PALETTE[idx % DASHBOARD_PALETTE.len()].to_string(),
            }
        })
        .collect();

    if g_field.is_some_and(|f| f.field_type == FieldType::Date) {
        buckets.sort_by(|a, b| a.label.cmp(&b.label));
    } else {
        buckets.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.label.cmp(&b.label)));
    }

    let total_value: f64 = buckets.iter().map(|b| b.value.max(0.0)).sum();
    for b in &mut buckets {
        b.share_pct = if total_value > 0.0 {
            (b.value.max(0.0) / total_value) * 100.0
        } else {
            0.0
        };
    }

    GroupedSeries {
        buckets,
        total_value,
        total_count: records.len(),
        metric: widget.metric,
    }
}

// ---------------------------------------------------------------------------
// CSV Import / Export via `openlark_ooxml::csv`
// ---------------------------------------------------------------------------

pub fn import_csv_to_base(table_name: &str, csv_text: &str) -> Result<BaseSnapshot, String> {
    let rows = openlark_ooxml::csv::parse_csv(csv_text);
    if rows.is_empty() {
        return Err("CSV is empty".to_string());
    }
    let headers = &rows[0];
    let data_rows = &rows[1..];
    let col_types = openlark_ooxml::csv::infer_column_types(data_rows, false);

    let table_id = 1u64;
    let mut fields = Vec::with_capacity(headers.len());
    for (idx, h) in headers.iter().enumerate() {
        let inferred = col_types
            .get(idx)
            .copied()
            .unwrap_or(openlark_ooxml::csv::ColumnType::Text);
        let ft = match inferred {
            openlark_ooxml::csv::ColumnType::Number => FieldType::Number,
            openlark_ooxml::csv::ColumnType::Boolean => FieldType::Checkbox,
            openlark_ooxml::csv::ColumnType::Date => FieldType::Date,
            _ => FieldType::Text,
        };
        fields.push(BaseField {
            id: (idx + 1) as u64,
            table_id,
            target_table_id: None,
            link_field_id: None,
            lookup_field_id: None,
            name: if h.trim().is_empty() {
                format!("Column {}", idx + 1)
            } else {
                h.trim().to_string()
            },
            field_type: ft,
            is_primary: idx == 0,
            description: None,
            options: Vec::new(),
            option_colors: Vec::new(),
            formula: None,
            position: idx as i32,
            multiple: false,
            default_value: None,
        });
    }

    let mut records = Vec::with_capacity(data_rows.len());
    for (r_idx, row) in data_rows.iter().enumerate() {
        let mut cells = BTreeMap::new();
        for (c_idx, val_str) in row.iter().enumerate() {
            if let Some(f) = fields.get(c_idx) {
                let cell_val = match f.field_type {
                    FieldType::Number => val_str
                        .trim()
                        .parse::<f64>()
                        .map(BaseCellValue::Number)
                        .unwrap_or_else(|_| BaseCellValue::Text(val_str.clone())),
                    FieldType::Checkbox => {
                        let lower = val_str.trim().to_ascii_lowercase();
                        BaseCellValue::Bool(matches!(lower.as_str(), "true" | "1" | "yes"))
                    }
                    _ => {
                        if val_str.is_empty() {
                            BaseCellValue::Null
                        } else {
                            BaseCellValue::Text(val_str.clone())
                        }
                    }
                };
                if !cell_val.is_empty() {
                    cells.insert(f.id.to_string(), cell_val);
                }
            }
        }
        records.push(BaseRichRecord {
            id: (r_idx + 1) as u64,
            base_id: 1,
            table_id,
            cells,
            position: r_idx as i32,
            creator_id: None,
            created_at: None,
            updated_at: None,
        });
    }

    Ok(BaseSnapshot {
        name: table_name.to_string(),
        tables: vec![BaseTableSchema {
            id: table_id,
            base_id: 1,
            name: table_name.to_string(),
            position: 0,
            is_default: true,
        }],
        fields,
        records,
        views: vec![BaseView {
            id: 1,
            base_id: 1,
            table_id,
            view_type: BaseViewType::Grid,
            name: "Grid View".to_string(),
            config: ViewConfig::default(),
            pos: 0,
        }],
        dashboards: Vec::new(),
    })
}

pub fn export_base_to_csv(snapshot: &BaseSnapshot, table_id: u64) -> String {
    let fields = snapshot.table_fields(table_id);
    let records = snapshot.table_records(table_id);
    let mut rows = Vec::with_capacity(records.len() + 1);
    rows.push(fields.iter().map(|f| f.name.clone()).collect());
    for rec in records {
        let row: Vec<String> = fields
            .iter()
            .map(|f| {
                rec.cells
                    .get(&f.id.to_string())
                    .map(BaseCellValue::format_text)
                    .unwrap_or_default()
            })
            .collect();
        rows.push(row);
    }
    openlark_ooxml::csv::format_csv(&rows)
}

#[allow(dead_code)]
fn _unused_sheet_val(_: SheetFormulaValue) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot() -> BaseSnapshot {
        BaseSnapshot {
            name: "PM Base".into(),
            tables: vec![
                BaseTableSchema {
                    id: 1,
                    base_id: 1,
                    name: "Tasks".into(),
                    position: 0,
                    is_default: true,
                },
                BaseTableSchema {
                    id: 2,
                    base_id: 1,
                    name: "Owners".into(),
                    position: 1,
                    is_default: false,
                },
            ],
            fields: vec![
                BaseField {
                    id: 101,
                    table_id: 1,
                    target_table_id: None,
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "Title".into(),
                    field_type: FieldType::Text,
                    is_primary: true,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: None,
                    position: 0,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 102,
                    table_id: 1,
                    target_table_id: None,
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "Hours".into(),
                    field_type: FieldType::Number,
                    is_primary: false,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: None,
                    position: 1,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 103,
                    table_id: 1,
                    target_table_id: None,
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "Cost".into(),
                    field_type: FieldType::Formula,
                    is_primary: false,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: Some("[Hours] * 100".into()),
                    position: 2,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 104,
                    table_id: 1,
                    target_table_id: Some(2),
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "OwnerLink".into(),
                    field_type: FieldType::Link,
                    is_primary: false,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: None,
                    position: 3,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 105,
                    table_id: 1,
                    target_table_id: None,
                    link_field_id: Some(104),
                    lookup_field_id: Some(202),
                    name: "OwnerTeam".into(),
                    field_type: FieldType::Lookup,
                    is_primary: false,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: None,
                    position: 4,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 201,
                    table_id: 2,
                    target_table_id: None,
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "Name".into(),
                    field_type: FieldType::Text,
                    is_primary: true,
                    description: None,
                    options: vec![],
                    option_colors: vec![],
                    formula: None,
                    position: 0,
                    multiple: false,
                    default_value: None,
                },
                BaseField {
                    id: 202,
                    table_id: 2,
                    target_table_id: None,
                    link_field_id: None,
                    lookup_field_id: None,
                    name: "Team".into(),
                    field_type: FieldType::Select,
                    is_primary: false,
                    description: None,
                    options: vec!["Core".into(), "AI".into()],
                    option_colors: vec![0, 1],
                    formula: None,
                    position: 1,
                    multiple: false,
                    default_value: None,
                },
            ],
            records: vec![
                BaseRichRecord {
                    id: 1,
                    base_id: 1,
                    table_id: 1,
                    cells: BTreeMap::from([
                        ("101".into(), BaseCellValue::Text("Sync Engine".into())),
                        ("102".into(), BaseCellValue::Number(8.0)),
                        ("104".into(), BaseCellValue::Ids(vec![10])),
                    ]),
                    position: 0,
                    creator_id: None,
                    created_at: None,
                    updated_at: None,
                },
                BaseRichRecord {
                    id: 2,
                    base_id: 1,
                    table_id: 1,
                    cells: BTreeMap::from([
                        ("101".into(), BaseCellValue::Text("RAG Search".into())),
                        ("102".into(), BaseCellValue::Number(5.0)),
                        ("104".into(), BaseCellValue::Ids(vec![11])),
                    ]),
                    position: 1,
                    creator_id: None,
                    created_at: None,
                    updated_at: None,
                },
                BaseRichRecord {
                    id: 10,
                    base_id: 1,
                    table_id: 2,
                    cells: BTreeMap::from([
                        ("201".into(), BaseCellValue::Text("Kay".into())),
                        ("202".into(), BaseCellValue::Text("Core".into())),
                    ]),
                    position: 0,
                    creator_id: None,
                    created_at: None,
                    updated_at: None,
                },
                BaseRichRecord {
                    id: 11,
                    base_id: 1,
                    table_id: 2,
                    cells: BTreeMap::from([
                        ("201".into(), BaseCellValue::Text("Alice".into())),
                        ("202".into(), BaseCellValue::Text("AI".into())),
                    ]),
                    position: 1,
                    creator_id: None,
                    created_at: None,
                    updated_at: None,
                },
            ],
            views: vec![],
            dashboards: vec![],
        }
    }

    #[test]
    fn resolves_links_lookups_formulas_and_queries() {
        assert_eq!(FieldType::ALL.len(), 23);
        assert_eq!(BaseViewType::ALL.len(), 7);

        let mut snap = sample_snapshot();
        snap.recalculate_table(1);
        assert!(snap.verify().ok);

        let t1_recs: Vec<BaseRichRecord> = snap
            .records
            .iter()
            .filter(|r| r.table_id == 1)
            .cloned()
            .collect();
        assert_eq!(
            t1_recs[0].cells.get("103").and_then(BaseCellValue::to_numeric),
            Some(800.0)
        );
        assert_eq!(
            t1_recs[0].cells.get("105").map(BaseCellValue::format_text).as_deref(),
            Some("Core")
        );

        let t1_fields: Vec<BaseField> = snap
            .fields
            .iter()
            .filter(|f| f.table_id == 1)
            .cloned()
            .collect();
        let q = query_records(
            &t1_recs,
            &t1_fields,
            &QueryRecordsOptions {
                filters: Some(FilterGroup {
                    conj: FilterConj::And,
                    rules: vec![FilterRule {
                        f: 102,
                        op: FilterOp::Gte,
                        v: Some(BaseCellValue::Number(5.0)),
                    }],
                }),
                sorts: vec![SortSpec { f: 102, asc: true }],
                group_by: Some(105),
                ..Default::default()
            },
        );
        assert_eq!(q.total, 2);
        assert_eq!(q.records[0].id, 2);
        assert_eq!(q.groups.len(), 2);
        assert_eq!(q.summary.sum, Some(13.0));
    }

    #[test]
    fn csv_roundtrip_and_dashboard_work() {
        let csv = "Task,Estimate,Done\nDesign,4,true\nImpl,8,false\n";
        let snap = import_csv_to_base("Sprint", csv).unwrap();
        assert_eq!(snap.tables.len(), 1);
        assert_eq!(snap.fields.len(), 3);
        assert_eq!(snap.records.len(), 2);
        assert_eq!(snap.fields[1].field_type, FieldType::Number);
        assert_eq!(snap.fields[2].field_type, FieldType::Checkbox);

        let widgets = default_dashboard_widgets(&snap.fields, Some(1));
        assert!(widgets.len() >= 3);
        let metric = compute_metric_summary(&snap.records, &widgets[1]);
        assert_eq!(metric.value, 12.0);

        let exported = export_base_to_csv(&snap, 1);
        assert!(exported.contains("Design,4,true"));
    }
}
