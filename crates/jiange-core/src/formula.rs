pub mod numfmt;
pub mod rules;

mod functions;
mod query;

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::formula::functions::eval_builtin_call;
use crate::formula::numfmt::{format_numfmt, format_number_default, parse_date_to_serial};
use crate::formula::rules::{
    evaluate_conditional_formats, evaluate_sheet_validation, CondFormatStyle,
    SheetConditionalFormat, SheetDataValidation, ValidationEvalResult,
};
use crate::model::{parse_a1, SheetWorkbook, Worksheet};

pub type CellKey = (String, usize, usize);

#[derive(Debug, Clone, PartialEq)]
pub struct FormulaLambda {
    pub params: Vec<String>,
    pub body: AstNode,
    pub captured: BTreeMap<String, FormulaValue>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormulaValue {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),
    Array(Vec<Vec<FormulaValue>>),
    Lambda(FormulaLambda),
}

impl FormulaValue {
    pub fn from_raw_literal(raw: &str) -> Self {
        let t = raw.trim();
        if t.is_empty() {
            return FormulaValue::Empty;
        }
        if t.eq_ignore_ascii_case("TRUE") {
            return FormulaValue::Bool(true);
        }
        if t.eq_ignore_ascii_case("FALSE") {
            return FormulaValue::Bool(false);
        }
        if t.starts_with('#') && (t.ends_with('!') || t.ends_with('?') || t == "#N/A") {
            return FormulaValue::Error(t.to_string());
        }
        if let Ok(n) = t.parse::<f64>() {
            if n.is_finite() {
                return FormulaValue::Number(n);
            }
        }
        FormulaValue::Text(raw.to_string())
    }

    pub fn is_error(&self) -> bool {
        matches!(self, FormulaValue::Error(_))
    }

    pub fn display(&self) -> String {
        match self {
            FormulaValue::Empty => String::new(),
            FormulaValue::Number(n) => format_number_default(*n),
            FormulaValue::Text(s) => s.clone(),
            FormulaValue::Bool(b) => {
                if *b {
                    "TRUE".to_string()
                } else {
                    "FALSE".to_string()
                }
            }
            FormulaValue::Error(e) => e.clone(),
            FormulaValue::Array(rows) => rows
                .first()
                .and_then(|r| r.first())
                .map(FormulaValue::display)
                .unwrap_or_default(),
            FormulaValue::Lambda(_) => "#LAMBDA".to_string(),
        }
    }

    pub fn as_text(&self) -> String {
        self.display()
    }

    pub fn as_text_result(&self) -> Result<String, String> {
        match self {
            FormulaValue::Error(e) => Err(e.clone()),
            other => Ok(other.display()),
        }
    }

    pub fn as_number_strict(&self) -> Option<f64> {
        match self {
            FormulaValue::Number(n) => Some(*n),
            FormulaValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            FormulaValue::Text(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Result<f64, String> {
        match self {
            FormulaValue::Empty => Ok(0.0),
            FormulaValue::Number(n) => Ok(*n),
            FormulaValue::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
            FormulaValue::Text(s) => {
                let t = s.trim();
                if t.is_empty() {
                    return Ok(0.0);
                }
                if let Ok(n) = t.parse::<f64>() {
                    if n.is_finite() {
                        return Ok(n);
                    }
                }
                if let Some(serial) = parse_date_to_serial(t) {
                    return Ok(serial);
                }
                Err("#VALUE!".to_string())
            }
            FormulaValue::Error(e) => Err(e.clone()),
            FormulaValue::Array(rows) => rows
                .first()
                .and_then(|r| r.first())
                .unwrap_or(&FormulaValue::Empty)
                .as_number(),
            FormulaValue::Lambda(_) => Err("#VALUE!".to_string()),
        }
    }

    pub fn as_bool(&self) -> Result<bool, String> {
        match self {
            FormulaValue::Empty => Ok(false),
            FormulaValue::Bool(b) => Ok(*b),
            FormulaValue::Number(n) => Ok(n.abs() >= 1e-12),
            FormulaValue::Text(s) => {
                if s.eq_ignore_ascii_case("TRUE") {
                    Ok(true)
                } else if s.eq_ignore_ascii_case("FALSE") || s.is_empty() {
                    Ok(false)
                } else {
                    Err("#VALUE!".to_string())
                }
            }
            FormulaValue::Error(e) => Err(e.clone()),
            FormulaValue::Array(rows) => rows
                .first()
                .and_then(|r| r.first())
                .unwrap_or(&FormulaValue::Empty)
                .as_bool(),
            FormulaValue::Lambda(_) => Err("#VALUE!".to_string()),
        }
    }

    pub fn compare_for_sort(&self, other: &Self) -> Ordering {
        match (self, other) {
            (FormulaValue::Empty, FormulaValue::Empty) => Ordering::Equal,
            (FormulaValue::Empty, _) => Ordering::Less,
            (_, FormulaValue::Empty) => Ordering::Greater,
            (FormulaValue::Number(a), FormulaValue::Number(b)) => a.total_cmp(b),
            (FormulaValue::Bool(a), FormulaValue::Bool(b)) => a.cmp(b),
            (FormulaValue::Text(a), FormulaValue::Text(b)) => {
                a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
            }
            (FormulaValue::Number(a), FormulaValue::Text(b)) => {
                if let Ok(bn) = b.trim().parse::<f64>() {
                    a.total_cmp(&bn)
                } else {
                    Ordering::Less
                }
            }
            (FormulaValue::Text(a), FormulaValue::Number(b)) => {
                if let Ok(an) = a.trim().parse::<f64>() {
                    an.total_cmp(b)
                } else {
                    Ordering::Greater
                }
            }
            _ => self.display().cmp(&other.display()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CellRef {
    pub sheet: Option<String>,
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RangeRef {
    pub sheet: Option<String>,
    pub r1: usize,
    pub c1: usize,
    pub r2: usize,
    pub c2: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AstNode {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(String),
    ArrayLiteral(Vec<Vec<AstNode>>),
    Cell(CellRef),
    Range(RangeRef),
    Ident(String),
    Unary {
        op: char,
        expr: Box<AstNode>,
    },
    Percent(Box<AstNode>),
    Binary {
        op: BinOp,
        left: Box<AstNode>,
        right: Box<AstNode>,
    },
    Call {
        name: String,
        args: Vec<AstNode>,
    },
    Invoke {
        callee: Box<AstNode>,
        args: Vec<AstNode>,
    },
}

// ---------------------------------------------------------------------------
// Lexer & Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(String),
    Ident(String),
    QuotedSheet(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Amp,
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Bang,
}

fn tokenize(src: &str) -> Result<Vec<Tok>, &'static str> {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '"' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'"' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                            s.push('"');
                            i += 2;
                        } else {
                            break;
                        }
                    } else if let Some(c) = src[i..].chars().next() {
                        s.push(c);
                        i += c.len_utf8();
                    }
                }
                if i >= bytes.len() || bytes[i] != b'"' {
                    return Err("#PARSE!");
                }
                i += 1;
                out.push(Tok::Str(s));
            }
            '\'' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                            s.push('\'');
                            i += 2;
                        } else {
                            break;
                        }
                    } else if let Some(c) = src[i..].chars().next() {
                        s.push(c);
                        i += c.len_utf8();
                    }
                }
                if i >= bytes.len() || bytes[i] != b'\'' {
                    return Err("#PARSE!");
                }
                i += 1;
                out.push(Tok::QuotedSheet(s));
            }
            '#' => {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'/'
                        || bytes[i] == b'!'
                        || bytes[i] == b'?')
                {
                    i += 1;
                }
                out.push(Tok::Err(src[start..i].to_ascii_uppercase()));
            }
            '+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            '-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            '*' => {
                out.push(Tok::Star);
                i += 1;
            }
            '/' => {
                out.push(Tok::Slash);
                i += 1;
            }
            '^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            '%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            '&' => {
                out.push(Tok::Amp);
                i += 1;
            }
            '=' => {
                out.push(Tok::Eq);
                i += 1;
            }
            '<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Lte);
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    out.push(Tok::Neq);
                    i += 2;
                } else {
                    out.push(Tok::Lt);
                    i += 1;
                }
            }
            '>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Gte);
                    i += 2;
                } else {
                    out.push(Tok::Gt);
                    i += 1;
                }
            }
            '!' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Tok::Neq);
                    i += 2;
                } else {
                    out.push(Tok::Bang);
                    i += 1;
                }
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            '{' => {
                out.push(Tok::LBrace);
                i += 1;
            }
            '}' => {
                out.push(Tok::RBrace);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            ';' => {
                out.push(Tok::Semi);
                i += 1;
            }
            ':' => {
                out.push(Tok::Colon);
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                    let save = i;
                    i += 1;
                    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
                        i += 1;
                    }
                    let exp_digits = i;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    if i == exp_digits {
                        i = save;
                    }
                }
                let n: f64 = src[start..i].parse().map_err(|_| "#NUM!")?;
                out.push(Tok::Num(n));
            }
            'A'..='Z' | 'a'..='z' | '_' | '$' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || bytes[i] == b'_'
                        || bytes[i] == b'.'
                        || bytes[i] == b'$')
                {
                    i += 1;
                }
                let ident = &src[start..i];
                if ident.eq_ignore_ascii_case("TRUE") {
                    out.push(Tok::Bool(true));
                } else if ident.eq_ignore_ascii_case("FALSE") {
                    out.push(Tok::Bool(false));
                } else {
                    out.push(Tok::Ident(ident.to_string()));
                }
            }
            _ => return Err("#NAME?"),
        }
    }
    Ok(out)
}

fn parse_a1_strip_dollar(s: &str) -> Option<(usize, usize)> {
    let clean = s.replace('$', "");
    parse_a1(&clean)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_expr(&mut self) -> Result<AstNode, &'static str> {
        self.parse_cmp()
    }

    fn parse_cmp(&mut self) -> Result<AstNode, &'static str> {
        let mut lhs = self.parse_concat()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Eq) => BinOp::Eq,
                Some(Tok::Neq) => BinOp::Neq,
                Some(Tok::Lt) => BinOp::Lt,
                Some(Tok::Lte) => BinOp::Lte,
                Some(Tok::Gt) => BinOp::Gt,
                Some(Tok::Gte) => BinOp::Gte,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_concat()?;
            lhs = AstNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_concat(&mut self) -> Result<AstNode, &'static str> {
        let mut lhs = self.parse_add_sub()?;
        while matches!(self.peek(), Some(Tok::Amp)) {
            self.pos += 1;
            let rhs = self.parse_add_sub()?;
            lhs = AstNode::Binary {
                op: BinOp::Concat,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add_sub(&mut self) -> Result<AstNode, &'static str> {
        let mut lhs = self.parse_mul_div()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul_div()?;
            lhs = AstNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul_div(&mut self) -> Result<AstNode, &'static str> {
        let mut lhs = self.parse_pow()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => BinOp::Mul,
                Some(Tok::Slash) => BinOp::Div,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_pow()?;
            lhs = AstNode::Binary {
                op,
                left: Box::new(lhs),
                right: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_pow(&mut self) -> Result<AstNode, &'static str> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.pos += 1;
            let exp = self.parse_pow()?;
            Ok(AstNode::Binary {
                op: BinOp::Pow,
                left: Box::new(base),
                right: Box::new(exp),
            })
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<AstNode, &'static str> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.pos += 1;
                Ok(AstNode::Unary {
                    op: '-',
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(Tok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<AstNode, &'static str> {
        let mut node = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Tok::Percent) => {
                    self.pos += 1;
                    node = AstNode::Percent(Box::new(node));
                }
                Some(Tok::LParen) => {
                    let args = self.parse_arg_list()?;
                    node = AstNode::Invoke {
                        callee: Box::new(node),
                        args,
                    };
                }
                _ => break,
            }
        }
        Ok(node)
    }

    fn parse_arg_list(&mut self) -> Result<Vec<AstNode>, &'static str> {
        if self.next() != Some(Tok::LParen) {
            return Err("#PARSE!");
        }
        let mut args = Vec::new();
        if self.peek() == Some(&Tok::RParen) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            if matches!(self.peek(), Some(Tok::Comma | Tok::Semi)) {
                args.push(AstNode::Empty);
            } else {
                args.push(self.parse_expr()?);
            }
            match self.peek() {
                Some(Tok::Comma | Tok::Semi) => {
                    self.pos += 1;
                }
                Some(Tok::RParen) => {
                    self.pos += 1;
                    break;
                }
                _ => return Err("#PARSE!"),
            }
        }
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<AstNode, &'static str> {
        let tok = self.next().ok_or("#PARSE!")?;
        match tok {
            Tok::Num(n) => Ok(AstNode::Number(n)),
            Tok::Str(s) => Ok(AstNode::Text(s)),
            Tok::Bool(b) => Ok(AstNode::Bool(b)),
            Tok::Err(e) => Ok(AstNode::Error(e)),
            Tok::LParen => {
                let expr = self.parse_expr()?;
                if self.next() != Some(Tok::RParen) {
                    return Err("#PARSE!");
                }
                Ok(expr)
            }
            Tok::LBrace => {
                let mut rows = Vec::new();
                let mut cur_row = Vec::new();
                if self.peek() != Some(&Tok::RBrace) {
                    loop {
                        cur_row.push(self.parse_expr()?);
                        match self.peek() {
                            Some(Tok::Comma) => {
                                self.pos += 1;
                            }
                            Some(Tok::Semi) => {
                                self.pos += 1;
                                rows.push(std::mem::take(&mut cur_row));
                            }
                            Some(Tok::RBrace) => {
                                rows.push(cur_row);
                                self.pos += 1;
                                break;
                            }
                            _ => return Err("#PARSE!"),
                        }
                    }
                } else {
                    self.pos += 1;
                }
                Ok(AstNode::ArrayLiteral(rows))
            }
            Tok::QuotedSheet(sheet_name) => {
                if self.next() != Some(Tok::Bang) {
                    return Err("#PARSE!");
                }
                self.parse_ref_after_sheet(Some(sheet_name))
            }
            Tok::Ident(name) => {
                if self.peek() == Some(&Tok::Bang) {
                    self.pos += 1;
                    return self.parse_ref_after_sheet(Some(name));
                }
                if self.peek() == Some(&Tok::LParen) {
                    let args = self.parse_arg_list()?;
                    return Ok(AstNode::Call {
                        name: name.to_ascii_uppercase(),
                        args,
                    });
                }
                if self.peek() == Some(&Tok::Colon) {
                    self.pos += 1;
                    let rhs_name = match self.next() {
                        Some(Tok::Ident(r)) => r,
                        _ => return Err("#REF!"),
                    };
                    let (r1, c1) = parse_a1_strip_dollar(&name).ok_or("#REF!")?;
                    let (r2, c2) = parse_a1_strip_dollar(&rhs_name).ok_or("#REF!")?;
                    return Ok(AstNode::Range(RangeRef {
                        sheet: None,
                        r1: r1.min(r2),
                        c1: c1.min(c2),
                        r2: r1.max(r2),
                        c2: c1.max(c2),
                    }));
                }
                if !name.contains('.') {
                    if let Some((row, col)) = parse_a1_strip_dollar(&name) {
                        return Ok(AstNode::Cell(CellRef {
                            sheet: None,
                            row,
                            col,
                        }));
                    }
                }
                Ok(AstNode::Ident(name.to_ascii_uppercase()))
            }
            _ => Err("#PARSE!"),
        }
    }

    fn parse_ref_after_sheet(&mut self, sheet: Option<String>) -> Result<AstNode, &'static str> {
        let first = match self.next() {
            Some(Tok::Ident(s)) => s,
            _ => return Err("#REF!"),
        };
        let (r1, c1) = parse_a1_strip_dollar(&first).ok_or("#REF!")?;
        if self.peek() == Some(&Tok::Colon) {
            self.pos += 1;
            let second = match self.next() {
                Some(Tok::Ident(s)) => s,
                _ => return Err("#REF!"),
            };
            let (r2, c2) = parse_a1_strip_dollar(&second).ok_or("#REF!")?;
            Ok(AstNode::Range(RangeRef {
                sheet,
                r1: r1.min(r2),
                c1: c1.min(c2),
                r2: r1.max(r2),
                c2: c1.max(c2),
            }))
        } else {
            Ok(AstNode::Cell(CellRef {
                sheet,
                row: r1,
                col: c1,
            }))
        }
    }
}

pub fn parse_formula_ast(expr: &str) -> Result<AstNode, &'static str> {
    let toks = tokenize(expr)?;
    if toks.is_empty() {
        return Ok(AstNode::Empty);
    }
    let mut p = Parser { toks, pos: 0 };
    let node = p.parse_expr()?;
    if p.pos != p.toks.len() {
        return Err("#PARSE!");
    }
    Ok(node)
}

fn collect_ast_deps(node: &AstNode, default_sheet: &str, out: &mut HashSet<CellKey>) {
    match node {
        AstNode::Cell(c) => {
            let s = c.sheet.as_deref().unwrap_or(default_sheet).to_string();
            out.insert((s, c.row, c.col));
        }
        AstNode::Range(r) => {
            let s = r.sheet.as_deref().unwrap_or(default_sheet).to_string();
            let max_r = r.r2.min(r.r1 + 512);
            let max_c = r.c2.min(r.c1 + 64);
            for row in r.r1..=max_r {
                for col in r.c1..=max_c {
                    out.insert((s.clone(), row, col));
                }
            }
        }
        AstNode::Unary { expr, .. } | AstNode::Percent(expr) => {
            collect_ast_deps(expr, default_sheet, out);
        }
        AstNode::Binary { left, right, .. } => {
            collect_ast_deps(left, default_sheet, out);
            collect_ast_deps(right, default_sheet, out);
        }
        AstNode::Call { args, .. } => {
            for a in args {
                collect_ast_deps(a, default_sheet, out);
            }
        }
        AstNode::Invoke { callee, args } => {
            collect_ast_deps(callee, default_sheet, out);
            for a in args {
                collect_ast_deps(a, default_sheet, out);
            }
        }
        AstNode::ArrayLiteral(rows) => {
            for r in rows {
                for cell in r {
                    collect_ast_deps(cell, default_sheet, out);
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Sheet Store & Incremental FormulaEngine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct SheetStore {
    pub raw: HashMap<(usize, usize), String>,
    pub asts: HashMap<(usize, usize), Result<AstNode, &'static str>>,
    pub numfmts: HashMap<(usize, usize), String>,
    pub validations: Vec<SheetDataValidation>,
    pub cond_formats: Vec<SheetConditionalFormat>,
}

#[derive(Debug, Clone, Default)]
pub struct FormulaEngine {
    sheets: BTreeMap<String, SheetStore>,
    sheet_order: Vec<String>,
    defined_names: BTreeMap<String, AstNode>,
    deps_forward: HashMap<CellKey, HashSet<CellKey>>,
    deps_reverse: HashMap<CellKey, HashSet<CellKey>>,
    dirty: HashSet<CellKey>,
    values: HashMap<CellKey, FormulaValue>,
    spill_owners: HashMap<CellKey, CellKey>,
    spilled_cells: HashMap<CellKey, Vec<CellKey>>,
}

pub struct EvalContext<'a> {
    pub engine: &'a FormulaEngine,
    pub current_sheet: &'a str,
    pub current_coord: CellKey,
    pub cache: &'a mut HashMap<CellKey, FormulaValue>,
    pub visiting: &'a mut HashSet<CellKey>,
    pub scopes: Vec<BTreeMap<String, FormulaValue>>,
}

impl<'a> EvalContext<'a> {
    pub fn snapshot_scope(&self) -> BTreeMap<String, FormulaValue> {
        let mut merged = BTreeMap::new();
        for s in &self.scopes {
            for (k, v) in s {
                merged.insert(k.clone(), v.clone());
            }
        }
        merged
    }

    pub fn lookup_var(&self, name: &str) -> Option<FormulaValue> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }

    pub fn eval_with_scope(
        &mut self,
        node: &AstNode,
        extra: &HashMap<String, FormulaValue>,
    ) -> FormulaValue {
        let mut map = BTreeMap::new();
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
        self.scopes.push(map);
        let res = self.eval_ast(node);
        self.scopes.pop();
        res
    }

    pub fn invoke_lambda(&mut self, lam: &FormulaLambda, args: &[FormulaValue]) -> FormulaValue {
        if args.len() != lam.params.len() {
            return FormulaValue::Error("#VALUE!".into());
        }
        let mut frame = lam.captured.clone();
        for (p, v) in lam.params.iter().zip(args.iter()) {
            frame.insert(p.clone(), v.clone());
        }
        self.scopes.push(frame);
        let res = self.eval_ast(&lam.body);
        self.scopes.pop();
        res
    }

    pub fn eval_cell(&mut self, key: &CellKey) -> FormulaValue {
        if let Some(cached) = self.cache.get(key) {
            return cached.clone();
        }
        if !self.visiting.insert(key.clone()) {
            return FormulaValue::Error("#CYCLE!".into());
        }
        let val = match self.engine.sheets.get(&key.0) {
            None => FormulaValue::Error("#REF!".into()),
            Some(store) => match store.raw.get(&(key.1, key.2)) {
                None => FormulaValue::Empty,
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.starts_with('=') {
                        match store.asts.get(&(key.1, key.2)) {
                            Some(Ok(ast)) => {
                                let mut sub_ctx = EvalContext {
                                    engine: self.engine,
                                    current_sheet: &key.0,
                                    current_coord: key.clone(),
                                    cache: self.cache,
                                    visiting: self.visiting,
                                    scopes: Vec::new(),
                                };
                                sub_ctx.eval_ast(ast)
                            }
                            Some(Err(e)) => FormulaValue::Error((*e).to_string()),
                            None => FormulaValue::Error("#PARSE!".into()),
                        }
                    } else {
                        FormulaValue::from_raw_literal(raw)
                    }
                }
            },
        };
        self.visiting.remove(key);
        self.cache.insert(key.clone(), val.clone());
        val
    }

    pub fn eval_ast(&mut self, node: &AstNode) -> FormulaValue {
        match node {
            AstNode::Empty => FormulaValue::Empty,
            AstNode::Number(n) => FormulaValue::Number(*n),
            AstNode::Text(s) => FormulaValue::Text(s.clone()),
            AstNode::Bool(b) => FormulaValue::Bool(*b),
            AstNode::Error(e) => FormulaValue::Error(e.clone()),
            AstNode::ArrayLiteral(rows) => {
                let mut out = Vec::with_capacity(rows.len());
                for r in rows {
                    let mut r_out = Vec::with_capacity(r.len());
                    for cell in r {
                        r_out.push(self.eval_ast(cell));
                    }
                    out.push(r_out);
                }
                FormulaValue::Array(out)
            }
            AstNode::Cell(c) => {
                let sheet = c.sheet.as_deref().unwrap_or(self.current_sheet);
                if !self.engine.sheets.contains_key(sheet) {
                    return FormulaValue::Error("#REF!".into());
                }
                self.eval_cell(&(sheet.to_string(), c.row, c.col))
            }
            AstNode::Range(r) => {
                let sheet = r.sheet.as_deref().unwrap_or(self.current_sheet);
                if !self.engine.sheets.contains_key(sheet) {
                    return FormulaValue::Error("#REF!".into());
                }
                let mut rows = Vec::with_capacity(r.r2 - r.r1 + 1);
                for row_idx in r.r1..=r.r2 {
                    let mut row_vals = Vec::with_capacity(r.c2 - r.c1 + 1);
                    for col_idx in r.c1..=r.c2 {
                        row_vals.push(self.eval_cell(&(sheet.to_string(), row_idx, col_idx)));
                    }
                    rows.push(row_vals);
                }
                FormulaValue::Array(rows)
            }
            AstNode::Ident(name) => {
                if let Some(v) = self.lookup_var(name) {
                    return v;
                }
                if let Some(def_ast) = self.engine.defined_names.get(name) {
                    return self.eval_ast(def_ast);
                }
                FormulaValue::Error("#NAME?".into())
            }
            AstNode::Unary { op, expr } => {
                let v = self.eval_ast(expr);
                match v.as_number() {
                    Ok(n) => FormulaValue::Number(if *op == '-' { -n } else { n }),
                    Err(e) => FormulaValue::Error(e),
                }
            }
            AstNode::Percent(expr) => {
                let v = self.eval_ast(expr);
                match v.as_number() {
                    Ok(n) => FormulaValue::Number(n * 0.01),
                    Err(e) => FormulaValue::Error(e),
                }
            }
            AstNode::Binary { op, left, right } => self.eval_binary(*op, left, right),
            AstNode::Call { name, args } => {
                if let Some(FormulaValue::Lambda(lam)) = self.lookup_var(name) {
                    let evaled: Vec<FormulaValue> = args.iter().map(|a| self.eval_ast(a)).collect();
                    return self.invoke_lambda(&lam, &evaled);
                }
                if let Some(def_ast) = self.engine.defined_names.get(name) {
                    if let FormulaValue::Lambda(lam) = self.eval_ast(def_ast) {
                        let evaled: Vec<FormulaValue> =
                            args.iter().map(|a| self.eval_ast(a)).collect();
                        return self.invoke_lambda(&lam, &evaled);
                    }
                }
                eval_builtin_call(name, args, self)
            }
            AstNode::Invoke { callee, args } => {
                let fn_val = self.eval_ast(callee);
                match fn_val {
                    FormulaValue::Lambda(lam) => {
                        let evaled: Vec<FormulaValue> =
                            args.iter().map(|a| self.eval_ast(a)).collect();
                        self.invoke_lambda(&lam, &evaled)
                    }
                    FormulaValue::Error(e) => FormulaValue::Error(e),
                    _ => FormulaValue::Error("#VALUE!".into()),
                }
            }
        }
    }

    fn eval_binary(&mut self, op: BinOp, left: &AstNode, right: &AstNode) -> FormulaValue {
        let lv = self.eval_ast(left);
        let rv = self.eval_ast(right);
        if let FormulaValue::Error(e) = &lv {
            return FormulaValue::Error(e.clone());
        }
        if let FormulaValue::Error(e) = &rv {
            return FormulaValue::Error(e.clone());
        }
        match op {
            BinOp::Concat => FormulaValue::Text(format!("{}{}", lv.as_text(), rv.as_text())),
            BinOp::Eq | BinOp::Neq | BinOp::Lt | BinOp::Lte | BinOp::Gt | BinOp::Gte => {
                let ord = lv.compare_for_sort(&rv);
                let b = match op {
                    BinOp::Eq => ord == Ordering::Equal,
                    BinOp::Neq => ord != Ordering::Equal,
                    BinOp::Lt => ord == Ordering::Less,
                    BinOp::Lte => ord != Ordering::Greater,
                    BinOp::Gt => ord == Ordering::Greater,
                    BinOp::Gte => ord != Ordering::Less,
                    _ => false,
                };
                FormulaValue::Bool(b)
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow => {
                let (Ok(a), Ok(b)) = (lv.as_number(), rv.as_number()) else {
                    return FormulaValue::Error("#VALUE!".into());
                };
                let res = match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    BinOp::Div => {
                        if b.abs() < 1e-12 {
                            return FormulaValue::Error("#DIV/0!".into());
                        }
                        a / b
                    }
                    BinOp::Pow => a.powf(b),
                    _ => 0.0,
                };
                if res.is_finite() {
                    FormulaValue::Number(res)
                } else {
                    FormulaValue::Error("#NUM!".into())
                }
            }
        }
    }
}

impl FormulaEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ensure_sheet(&mut self, name: &str) {
        if !self.sheets.contains_key(name) {
            self.sheets.insert(name.to_string(), SheetStore::default());
            self.sheet_order.push(name.to_string());
        }
    }

    pub fn is_formula_cell(&self, sheet: &str, row: usize, col: usize) -> bool {
        self.sheets
            .get(sheet)
            .and_then(|s| s.raw.get(&(row, col)))
            .is_some_and(|r| r.trim().starts_with('='))
    }

    pub fn load_worksheet(&mut self, ws: &Worksheet) {
        self.ensure_sheet(&ws.title);
        for cell in &ws.cells {
            self.set_cell(&ws.title, cell.row, cell.col, cell.raw.clone());
        }
        self.recalculate_dirty();
    }

    pub fn load_workbook(&mut self, wb: &SheetWorkbook) {
        for ws in &wb.sheets {
            self.ensure_sheet(&ws.title);
            for cell in &ws.cells {
                self.set_cell(&ws.title, cell.row, cell.col, cell.raw.clone());
            }
        }
        self.recalculate_dirty();
    }

    pub fn define_name(&mut self, name: impl Into<String>, expr: &str) -> Result<(), &'static str> {
        let trimmed = expr.trim();
        let body = trimmed.strip_prefix('=').unwrap_or(trimmed);
        let ast = parse_formula_ast(body)?;
        self.defined_names
            .insert(name.into().trim().to_ascii_uppercase(), ast);
        for (sname, store) in &self.sheets {
            for (&(r, c), raw) in &store.raw {
                if raw.trim().starts_with('=') {
                    self.dirty.insert((sname.clone(), r, c));
                }
            }
        }
        Ok(())
    }

    pub fn set_numfmt(&mut self, sheet: &str, row: usize, col: usize, fmt: impl Into<String>) {
        self.ensure_sheet(sheet);
        if let Some(store) = self.sheets.get_mut(sheet) {
            store.numfmts.insert((row, col), fmt.into());
        }
    }

    pub fn set_validations(&mut self, sheet: &str, rules: Vec<SheetDataValidation>) {
        self.ensure_sheet(sheet);
        if let Some(store) = self.sheets.get_mut(sheet) {
            store.validations = rules;
        }
    }

    pub fn set_conditional_formats(&mut self, sheet: &str, rules: Vec<SheetConditionalFormat>) {
        self.ensure_sheet(sheet);
        if let Some(store) = self.sheets.get_mut(sheet) {
            store.cond_formats = rules;
        }
    }

    pub fn validate_cell(&self, sheet: &str, row: usize, col: usize, raw: &str) -> ValidationEvalResult {
        let rules = self
            .sheets
            .get(sheet)
            .map(|s| s.validations.as_slice())
            .unwrap_or(&[]);
        evaluate_sheet_validation(raw, rules, row, col)
    }

    pub fn conditional_style(&self, sheet: &str, row: usize, col: usize) -> Option<CondFormatStyle> {
        let rules = self
            .sheets
            .get(sheet)
            .map(|s| s.cond_formats.as_slice())
            .unwrap_or(&[]);
        let val = self.get_value(sheet, row, col);
        evaluate_conditional_formats(val, rules, row, col)
    }

    /// Update a single cell's raw value, update DAG edges, and mark transitive dependents dirty.
    pub fn set_cell(&mut self, sheet: &str, row: usize, col: usize, raw: impl Into<String>) {
        self.ensure_sheet(sheet);
        let key: CellKey = (sheet.to_string(), row, col);
        let raw_str = raw.into();

        if let Some(old_deps) = self.deps_forward.remove(&key) {
            for dep in old_deps {
                if let Some(rev) = self.deps_reverse.get_mut(&dep) {
                    rev.remove(&key);
                }
            }
        }

        if let Some(anchor) = self.spill_owners.get(&key).cloned() {
            self.dirty.insert(anchor);
        }

        let trimmed = raw_str.trim();
        let store = self.sheets.get_mut(sheet).expect("sheet ensured");
        if raw_str.is_empty() {
            store.raw.remove(&(row, col));
            store.asts.remove(&(row, col));
        } else {
            store.raw.insert((row, col), raw_str.clone());
            if let Some(expr) = trimmed.strip_prefix('=') {
                let parsed = parse_formula_ast(expr.trim());
                if let Ok(ast) = &parsed {
                    let mut deps = HashSet::new();
                    collect_ast_deps(ast, sheet, &mut deps);
                    for dep in &deps {
                        self.deps_reverse
                            .entry(dep.clone())
                            .or_default()
                            .insert(key.clone());
                    }
                    self.deps_forward.insert(key.clone(), deps);
                }
                store.asts.insert((row, col), parsed);
            } else {
                store.asts.remove(&(row, col));
            }
        }

        self.mark_dirty_bfs(key);
    }

    fn mark_dirty_bfs(&mut self, root: CellKey) {
        let mut queue = VecDeque::new();
        queue.push_back(root);
        while let Some(cur) = queue.pop_front() {
            if self.dirty.insert(cur.clone()) {
                if let Some(dependents) = self.deps_reverse.get(&cur) {
                    for dep in dependents {
                        if !self.dirty.contains(dep) {
                            queue.push_back(dep.clone());
                        }
                    }
                }
            }
        }
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty.len()
    }

    /// Incrementally recalculate all dirty cells and return updated `(sheet, row, col, value)`.
    pub fn recalculate_dirty(&mut self) -> Vec<(String, usize, usize, FormulaValue)> {
        if self.dirty.is_empty() {
            return Vec::new();
        }
        let dirty_list: Vec<CellKey> = self.dirty.drain().collect();

        for key in &dirty_list {
            if let Some(old_targets) = self.spilled_cells.remove(key) {
                for tgt in old_targets {
                    self.spill_owners.remove(&tgt);
                    if !self
                        .sheets
                        .get(&tgt.0)
                        .is_some_and(|s| s.raw.contains_key(&(tgt.1, tgt.2)))
                    {
                        self.values.remove(&tgt);
                    }
                }
            }
        }

        let mut cache = HashMap::new();
        let mut visiting = HashSet::new();
        let mut updated = Vec::new();

        for key in dirty_list {
            let val = {
                let mut ctx = EvalContext {
                    engine: self,
                    current_sheet: &key.0,
                    current_coord: key.clone(),
                    cache: &mut cache,
                    visiting: &mut visiting,
                    scopes: Vec::new(),
                };
                ctx.eval_cell(&key)
            };

            if let FormulaValue::Array(ref rows) = val {
                let is_formula = self.is_formula_cell(&key.0, key.1, key.2);
                if is_formula && !rows.is_empty() {
                    let mut conflict = false;
                    let mut targets = Vec::new();
                    for (dr, r_vec) in rows.iter().enumerate() {
                        for (dc, _) in r_vec.iter().enumerate() {
                            if dr == 0 && dc == 0 {
                                continue;
                            }
                            let tgt = (key.0.clone(), key.1 + dr, key.2 + dc);
                            let occupied_raw = self
                                .sheets
                                .get(&tgt.0)
                                .is_some_and(|s| s.raw.contains_key(&(tgt.1, tgt.2)));
                            let occupied_spill = self
                                .spill_owners
                                .get(&tgt)
                                .is_some_and(|owner| owner != &key);
                            if occupied_raw || occupied_spill {
                                conflict = true;
                                break;
                            }
                            targets.push(tgt);
                        }
                        if conflict {
                            break;
                        }
                    }
                    if conflict {
                        let err = FormulaValue::Error("#SPILL!".into());
                        self.values.insert(key.clone(), err.clone());
                        updated.push((key.0, key.1, key.2, err));
                        continue;
                    }
                    let mut owned = Vec::new();
                    for (dr, r_vec) in rows.iter().enumerate() {
                        for (dc, cell_val) in r_vec.iter().enumerate() {
                            let tgt = (key.0.clone(), key.1 + dr, key.2 + dc);
                            if dr == 0 && dc == 0 {
                                self.values.insert(tgt.clone(), cell_val.clone());
                            } else {
                                self.spill_owners.insert(tgt.clone(), key.clone());
                                self.values.insert(tgt.clone(), cell_val.clone());
                                owned.push(tgt.clone());
                            }
                            updated.push((tgt.0, tgt.1, tgt.2, cell_val.clone()));
                        }
                    }
                    self.spilled_cells.insert(key.clone(), owned);
                    continue;
                }
            }

            if matches!(val, FormulaValue::Empty)
                && !self
                    .sheets
                    .get(&key.0)
                    .is_some_and(|s| s.raw.contains_key(&(key.1, key.2)))
            {
                self.values.remove(&key);
            } else {
                self.values.insert(key.clone(), val.clone());
            }
            updated.push((key.0, key.1, key.2, val));
        }

        updated
    }

    pub fn recalculate_all(&mut self) {
        for (sname, store) in &self.sheets {
            for &(r, c) in store.raw.keys() {
                self.dirty.insert((sname.clone(), r, c));
            }
        }
        self.recalculate_dirty();
    }

    pub fn get_value(&self, sheet: &str, row: usize, col: usize) -> &FormulaValue {
        self.values
            .get(&(sheet.to_string(), row, col))
            .unwrap_or(&FormulaValue::Empty)
    }

    pub fn get_display(&self, sheet: &str, row: usize, col: usize) -> String {
        let val = self.get_value(sheet, row, col);
        if let Some(fmt) = self
            .sheets
            .get(sheet)
            .and_then(|s| s.numfmts.get(&(row, col)))
        {
            return format_numfmt(val, fmt);
        }
        val.display()
    }

    pub fn sync_to_worksheet(&self, sheet: &str, ws: &mut Worksheet) {
        for cell in &mut ws.cells {
            cell.computed = self.get_display(sheet, cell.row, cell.col);
        }
    }

    pub fn eval_expression(&mut self, sheet: &str, expr: &str) -> FormulaValue {
        self.ensure_sheet(sheet);
        let body = expr.trim().strip_prefix('=').unwrap_or(expr).trim();
        let ast = match parse_formula_ast(body) {
            Ok(a) => a,
            Err(e) => return FormulaValue::Error(e.to_string()),
        };
        let mut cache = HashMap::new();
        let mut visiting = HashSet::new();
        let mut ctx = EvalContext {
            engine: self,
            current_sheet: sheet,
            current_coord: (sheet.to_string(), 0, 0),
            cache: &mut cache,
            visiting: &mut visiting,
            scopes: Vec::new(),
        };
        ctx.eval_ast(&ast)
    }
}

/// Backward-compatible single-worksheet recalculation entry point.
/// Recalculate every cell in `ws`, resolving formulas via `FormulaEngine`.
pub fn recalculate_worksheet(ws: &mut Worksheet) {
    let mut engine = FormulaEngine::new();
    engine.load_worksheet(ws);
    let title = ws.title.clone();
    engine.sync_to_worksheet(&title, ws);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SheetCell;

    #[test]
    fn evaluates_arithmetic_and_range_formulas() {
        let mut ws = Worksheet {
            id: 1,
            title: "Q4".into(),
            rows: 5,
            cols: 4,
            cells: vec![
                SheetCell { a1: "B2".into(), row: 1, col: 1, raw: "120".into(), computed: String::new() },
                SheetCell { a1: "C2".into(), row: 1, col: 2, raw: "49".into(), computed: String::new() },
                SheetCell { a1: "D2".into(), row: 1, col: 3, raw: "=B2*C2".into(), computed: String::new() },
                SheetCell { a1: "B3".into(), row: 2, col: 1, raw: "25".into(), computed: String::new() },
                SheetCell { a1: "C3".into(), row: 2, col: 2, raw: "299".into(), computed: String::new() },
                SheetCell { a1: "D3".into(), row: 2, col: 3, raw: "=B3*C3".into(), computed: String::new() },
                SheetCell { a1: "D4".into(), row: 3, col: 3, raw: "=SUM(D2:D3)".into(), computed: String::new() },
                SheetCell { a1: "D5".into(), row: 4, col: 3, raw: "=AVERAGE(D2:D3)".into(), computed: String::new() },
            ],
        };
        recalculate_worksheet(&mut ws);
        assert_eq!(ws.get_cell_by_a1("D2").unwrap().computed, "5880");
        assert_eq!(ws.get_cell_by_a1("D3").unwrap().computed, "7475");
        assert_eq!(ws.get_cell_by_a1("D4").unwrap().computed, "13355");
        assert_eq!(ws.get_cell_by_a1("D5").unwrap().computed, "6677.5");
    }

    #[test]
    fn detects_cyclic_formula() {
        let mut ws = Worksheet {
            id: 1,
            title: "Loop".into(),
            rows: 2,
            cols: 2,
            cells: vec![
                SheetCell { a1: "A1".into(), row: 0, col: 0, raw: "=B1".into(), computed: String::new() },
                SheetCell { a1: "B1".into(), row: 0, col: 1, raw: "=A1".into(), computed: String::new() },
            ],
        };
        recalculate_worksheet(&mut ws);
        assert_eq!(ws.get_cell_by_a1("A1").unwrap().computed, "#CYCLE!");
    }

    #[test]
    fn supports_incremental_dag_let_lambda_spill_and_140_funcs() {
        let mut eng = FormulaEngine::new();
        eng.set_cell("S1", 0, 0, "10");
        eng.set_cell("S1", 0, 1, "20");
        eng.set_cell("S1", 0, 2, "=A1+B1");
        eng.set_cell("S1", 1, 0, "=LET(x, C1, fn, LAMBDA(v, v*2), fn(x))");
        eng.set_cell("S1", 2, 0, "=SEQUENCE(3, 1, 5, 5)");
        eng.recalculate_dirty();

        assert_eq!(eng.get_display("S1", 0, 2), "30");
        assert_eq!(eng.get_display("S1", 1, 0), "60");
        assert_eq!(eng.get_display("S1", 2, 0), "5");
        assert_eq!(eng.get_display("S1", 3, 0), "10");
        assert_eq!(eng.get_display("S1", 4, 0), "15");

        eng.set_cell("S1", 0, 0, "15");
        assert!(eng.dirty_count() >= 3);
        eng.recalculate_dirty();
        assert_eq!(eng.get_display("S1", 0, 2), "35");
        assert_eq!(eng.get_display("S1", 1, 0), "70");

        eng.set_cell("S1", 3, 0, "BLOCKER");
        eng.recalculate_dirty();
        assert_eq!(eng.get_display("S1", 2, 0), "#SPILL!");

        eng.define_name("TAX_RATE", "0.08").unwrap();
        eng.set_cell("S1", 0, 3, "=1*TAX_RATE");
        eng.set_numfmt("S1", 0, 3, "0.0%");
        eng.recalculate_dirty();
        assert_eq!(eng.get_display("S1", 0, 3), "8.0%");

        assert_eq!(
            eng.eval_expression("S1", "=IFERROR(1/0, \"safe\")").display(),
            "safe"
        );
        assert_eq!(
            eng.eval_expression("S1", "=REGEXEXTRACT(\"ID-4289\", \"(\\d+)\")").display(),
            "4289"
        );
        assert_eq!(
            eng.eval_expression("S1", "=DATEDIF(\"2026-01-01\", \"2026-03-01\", \"M\")").display(),
            "2"
        );
        let pmt = eng.eval_expression("S1", "=ROUND(PMT(0.05/12, 12, -1200), 2)").display();
        assert_eq!(pmt, "102.73");

        let q = eng.eval_expression(
            "S1",
            "=INDEX(QUERY({\"Team\",\"Rev\";\"Core\",100;\"AI\",250}, \"SELECT A, B WHERE B > 120\", 1), 2, 1)",
        );
        assert_eq!(q.display(), "AI");
    }

    #[test]
    fn evaluates_validation_and_conditional_formatting() {
        use crate::formula::rules::{CondFormatOp, DataValidationType, SheetRect};

        let mut eng = FormulaEngine::new();
        eng.set_validations(
            "S1",
            vec![SheetDataValidation {
                id: "v1".into(),
                rect: SheetRect { top: 0, left: 0, bottom: 5, right: 0 },
                kind: DataValidationType::List,
                operator: String::new(),
                value1: String::new(),
                value2: String::new(),
                options: vec!["P0".into(), "P1".into()],
                strict: true,
                error_message: String::new(),
            }],
        );
        assert!(eng.validate_cell("S1", 1, 0, "P0").valid);
        assert!(!eng.validate_cell("S1", 1, 0, "P9").valid);

        eng.set_conditional_formats(
            "S1",
            vec![SheetConditionalFormat {
                id: "cf1".into(),
                rect: SheetRect { top: 0, left: 1, bottom: 5, right: 1 },
                op: CondFormatOp::Gt,
                value1: "50".into(),
                value2: String::new(),
                bg: Some("#fee2e2".into()),
                color: Some("#991b1b".into()),
                bold: true,
            }],
        );
        eng.set_cell("S1", 0, 1, "88");
        eng.recalculate_dirty();
        let style = eng.conditional_style("S1", 0, 1).unwrap();
        assert_eq!(style.bg.as_deref(), Some("#fee2e2"));
        assert!(style.bold);
    }
}
