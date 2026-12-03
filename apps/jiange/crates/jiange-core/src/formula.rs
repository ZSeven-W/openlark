use std::collections::{HashMap, HashSet};

use crate::model::{parse_a1, Worksheet};

/// Recalculate every cell in `ws`, resolving `=SUM(...)`, `=AVERAGE(...)`,
/// `=MIN(...)`, `=MAX(...)`, `=COUNT(...)`, and arithmetic expressions with cell refs.
pub fn recalculate_worksheet(ws: &mut Worksheet) {
    let mut raw_map: HashMap<(usize, usize), String> = HashMap::with_capacity(ws.cells.len());
    for cell in &ws.cells {
        raw_map.insert((cell.row, cell.col), cell.raw.clone());
    }

    let mut memo: HashMap<(usize, usize), Result<String, &'static str>> = HashMap::new();
    for cell in &mut ws.cells {
        let mut visiting = HashSet::new();
        let val = eval_cell((cell.row, cell.col), &raw_map, &mut memo, &mut visiting);
        cell.computed = match val {
            Ok(s) => s,
            Err(e) => e.to_string(),
        };
    }
}

fn eval_cell(
    coord: (usize, usize),
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<String, &'static str> {
    if let Some(cached) = memo.get(&coord) {
        return cached.clone();
    }
    if !visiting.insert(coord) {
        return Err("#CYCLE!");
    }

    let result = match raw_map.get(&coord) {
        None => Ok(String::new()),
        Some(raw) => {
            let trimmed = raw.trim();
            if let Some(expr) = trimmed.strip_prefix('=') {
                eval_formula(expr.trim(), raw_map, memo, visiting).map(format_number)
            } else {
                Ok(raw.clone())
            }
        }
    };

    visiting.remove(&coord);
    memo.insert(coord, result.clone());
    result
}

fn eval_cell_num(
    coord: (usize, usize),
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    let text = eval_cell(coord, raw_map, memo, visiting)?;
    if text.starts_with('#') {
        return Err("#REF!");
    }
    if text.trim().is_empty() {
        return Ok(0.0);
    }
    text.trim().parse::<f64>().map_err(|_| "#VALUE!")
}

fn format_number(v: f64) -> String {
    if !v.is_finite() {
        return "#NUM!".to_string();
    }
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn eval_formula(
    expr: &str,
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    let mut tokens = tokenize(expr)?;
    let mut pos = 0usize;
    let val = parse_add_sub(&mut tokens, &mut pos, raw_map, memo, visiting)?;
    if pos != tokens.len() {
        return Err("#PARSE!");
    }
    Ok(val)
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
    Colon,
    Comma,
}

fn tokenize(expr: &str) -> Result<Vec<Token>, &'static str> {
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                out.push(Token::Plus);
                i += 1;
            }
            '-' => {
                out.push(Token::Minus);
                i += 1;
            }
            '*' => {
                out.push(Token::Star);
                i += 1;
            }
            '/' => {
                out.push(Token::Slash);
                i += 1;
            }
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            ':' => {
                out.push(Token::Colon);
                i += 1;
            }
            ',' => {
                out.push(Token::Comma);
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                while i < bytes.len() && ((bytes[i] as char).is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                let n: f64 = expr[start..i].parse().map_err(|_| "#NUM!")?;
                out.push(Token::Num(n));
            }
            'A'..='Z' | 'a'..='z' | '_' => {
                let start = i;
                while i < bytes.len()
                    && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] == b'_')
                {
                    i += 1;
                }
                out.push(Token::Ident(expr[start..i].to_ascii_uppercase()));
            }
            _ => return Err("#NAME?"),
        }
    }
    Ok(out)
}

fn parse_add_sub(
    tokens: &mut [Token],
    pos: &mut usize,
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    let mut lhs = parse_mul_div(tokens, pos, raw_map, memo, visiting)?;
    while *pos < tokens.len() {
        match tokens[*pos] {
            Token::Plus => {
                *pos += 1;
                lhs += parse_mul_div(tokens, pos, raw_map, memo, visiting)?;
            }
            Token::Minus => {
                *pos += 1;
                lhs -= parse_mul_div(tokens, pos, raw_map, memo, visiting)?;
            }
            _ => break,
        }
    }
    Ok(lhs)
}

fn parse_mul_div(
    tokens: &mut [Token],
    pos: &mut usize,
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    let mut lhs = parse_unary(tokens, pos, raw_map, memo, visiting)?;
    while *pos < tokens.len() {
        match tokens[*pos] {
            Token::Star => {
                *pos += 1;
                lhs *= parse_unary(tokens, pos, raw_map, memo, visiting)?;
            }
            Token::Slash => {
                *pos += 1;
                let rhs = parse_unary(tokens, pos, raw_map, memo, visiting)?;
                if rhs.abs() < 1e-12 {
                    return Err("#DIV/0!");
                }
                lhs /= rhs;
            }
            _ => break,
        }
    }
    Ok(lhs)
}

fn parse_unary(
    tokens: &mut [Token],
    pos: &mut usize,
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    if *pos < tokens.len() {
        match tokens[*pos] {
            Token::Minus => {
                *pos += 1;
                return Ok(-parse_unary(tokens, pos, raw_map, memo, visiting)?);
            }
            Token::Plus => {
                *pos += 1;
                return parse_unary(tokens, pos, raw_map, memo, visiting);
            }
            _ => {}
        }
    }
    parse_primary(tokens, pos, raw_map, memo, visiting)
}

fn parse_primary(
    tokens: &mut [Token],
    pos: &mut usize,
    raw_map: &HashMap<(usize, usize), String>,
    memo: &mut HashMap<(usize, usize), Result<String, &'static str>>,
    visiting: &mut HashSet<(usize, usize)>,
) -> Result<f64, &'static str> {
    let tok = tokens.get(*pos).cloned().ok_or("#PARSE!")?;
    match tok {
        Token::Num(n) => {
            *pos += 1;
            Ok(n)
        }
        Token::LParen => {
            *pos += 1;
            let val = parse_add_sub(tokens, pos, raw_map, memo, visiting)?;
            if tokens.get(*pos) != Some(&Token::RParen) {
                return Err("#PARSE!");
            }
            *pos += 1;
            Ok(val)
        }
        Token::Ident(name) => {
            if tokens.get(*pos + 1) == Some(&Token::LParen) {
                *pos += 2;
                let mut args = Vec::new();
                while *pos < tokens.len() && tokens[*pos] != Token::RParen {
                    if let (Some(Token::Ident(a)), Some(Token::Colon), Some(Token::Ident(b))) =
                        (tokens.get(*pos), tokens.get(*pos + 1), tokens.get(*pos + 2))
                    {
                        let (r1, c1) = parse_a1(a).ok_or("#REF!")?;
                        let (r2, c2) = parse_a1(b).ok_or("#REF!")?;
                        *pos += 3;
                        for r in r1.min(r2)..=r1.max(r2) {
                            for c in c1.min(c2)..=c1.max(c2) {
                                if raw_map.contains_key(&(r, c)) {
                                    args.push(eval_cell_num((r, c), raw_map, memo, visiting)?);
                                }
                            }
                        }
                    } else {
                        args.push(parse_add_sub(tokens, pos, raw_map, memo, visiting)?);
                    }
                    if tokens.get(*pos) == Some(&Token::Comma) {
                        *pos += 1;
                    }
                }
                if tokens.get(*pos) != Some(&Token::RParen) {
                    return Err("#PARSE!");
                }
                *pos += 1;
                eval_function(&name, &args)
            } else {
                *pos += 1;
                let coord = parse_a1(&name).ok_or("#NAME?")?;
                eval_cell_num(coord, raw_map, memo, visiting)
            }
        }
        _ => Err("#PARSE!"),
    }
}

fn eval_function(name: &str, args: &[f64]) -> Result<f64, &'static str> {
    match name {
        "SUM" => Ok(args.iter().sum()),
        "AVERAGE" | "AVG" => {
            if args.is_empty() {
                Err("#DIV/0!")
            } else {
                Ok(args.iter().sum::<f64>() / args.len() as f64)
            }
        }
        "MIN" => args
            .iter()
            .copied()
            .reduce(f64::min)
            .ok_or("#VALUE!"),
        "MAX" => args
            .iter()
            .copied()
            .reduce(f64::max)
            .ok_or("#VALUE!"),
        "COUNT" => Ok(args.len() as f64),
        _ => Err("#NAME?"),
    }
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
}
