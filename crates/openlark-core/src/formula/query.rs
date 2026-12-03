use std::collections::BTreeMap;

use crate::formula::FormulaValue;

#[derive(Debug, Clone)]
enum SelectItem {
    All,
    Col(usize),
    Agg { func: String, col: usize, header: String },
}

#[derive(Debug, Clone)]
struct OrderSpec {
    col_idx: usize, // index in output or source col
    is_agg_idx: bool,
    asc: bool,
}

fn parse_col_ref(tok: &str, col_count: usize) -> Option<usize> {
    let t = tok.trim().to_ascii_uppercase();
    if let Some(rest) = t.strip_prefix("COL") {
        if let Ok(n) = rest.parse::<usize>() {
            if n >= 1 && n <= col_count {
                return Some(n - 1);
            }
        }
    }
    if !t.is_empty() && t.chars().all(|c| c.is_ascii_uppercase()) {
        let mut idx = 0usize;
        for c in t.chars() {
            idx = idx * 26 + ((c as u8 - b'A') as usize + 1);
        }
        let zero = idx - 1;
        if zero < col_count {
            return Some(zero);
        }
    }
    None
}

fn split_top_level_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for ch in s.chars() {
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                cur.push(ch);
            }
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth -= 1;
                cur.push(ch);
            }
            ',' if depth == 0 => {
                if !cur.trim().is_empty() {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn find_kw_outside_quotes(haystack_upper: &str, raw: &str, kw: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut depth = 0i32;
    let bytes = raw.as_bytes();
    let kw_len = kw.len();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if ch == '(' {
            depth += 1;
            i += 1;
            continue;
        }
        if ch == ')' {
            depth -= 1;
            i += 1;
            continue;
        }
        if depth == 0 && i + kw_len <= haystack_upper.len() && &haystack_upper[i..i + kw_len] == kw {
            let prev_ok = i == 0 || (bytes[i - 1] as char).is_ascii_whitespace();
            let next_ok = i + kw_len == bytes.len() || (bytes[i + kw_len] as char).is_ascii_whitespace();
            if prev_ok && next_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn parse_literal(s: &str) -> FormulaValue {
    let t = s.trim();
    if (t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"')) {
        return FormulaValue::Text(t[1..t.len() - 1].to_string());
    }
    if t.eq_ignore_ascii_case("TRUE") {
        return FormulaValue::Bool(true);
    }
    if t.eq_ignore_ascii_case("FALSE") {
        return FormulaValue::Bool(false);
    }
    if t.eq_ignore_ascii_case("NULL") {
        return FormulaValue::Empty;
    }
    if let Ok(n) = t.parse::<f64>() {
        return FormulaValue::Number(n);
    }
    FormulaValue::Text(t.to_string())
}

fn eval_where_clause(row: &[FormulaValue], clause: &str, col_count: usize) -> Result<bool, String> {
    let c = clause.trim();
    if c.is_empty() {
        return Ok(true);
    }
    let upper = c.to_ascii_uppercase();
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "OR") {
        return Ok(
            eval_where_clause(row, &c[..idx], col_count)?
                || eval_where_clause(row, &c[idx + 2..], col_count)?,
        );
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "AND") {
        return Ok(
            eval_where_clause(row, &c[..idx], col_count)?
                && eval_where_clause(row, &c[idx + 3..], col_count)?,
        );
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "IS NOT NULL") {
        let col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
        return Ok(!matches!(row.get(col), None | Some(FormulaValue::Empty)));
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "IS NULL") {
        let col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
        return Ok(matches!(row.get(col), None | Some(FormulaValue::Empty)));
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "CONTAINS") {
        let col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
        let rhs = parse_literal(&c[idx + 8..]).as_text();
        let lhs = row.get(col).map(FormulaValue::as_text).unwrap_or_default();
        return Ok(lhs.contains(&rhs));
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "STARTS WITH") {
        let col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
        let rhs = parse_literal(&c[idx + 11..]).as_text();
        let lhs = row.get(col).map(FormulaValue::as_text).unwrap_or_default();
        return Ok(lhs.starts_with(&rhs));
    }
    if let Some(idx) = find_kw_outside_quotes(&upper, c, "ENDS WITH") {
        let col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
        let rhs = parse_literal(&c[idx + 9..]).as_text();
        let lhs = row.get(col).map(FormulaValue::as_text).unwrap_or_default();
        return Ok(lhs.ends_with(&rhs));
    }

    for op in ["!=", "<>", "<=", ">=", "=", "<", ">"] {
        if let Some(idx) = c.find(op) {
            let lhs_col = parse_col_ref(&c[..idx], col_count).ok_or("#VALUE!")?;
            let lhs = row.get(lhs_col).cloned().unwrap_or(FormulaValue::Empty);
            let rhs = parse_literal(&c[idx + op.len()..]);
            let ord = lhs.compare_for_sort(&rhs);
            return Ok(match op {
                "=" => ord == std::cmp::Ordering::Equal,
                "!=" | "<>" => ord != std::cmp::Ordering::Equal,
                "<" => ord == std::cmp::Ordering::Less,
                "<=" => ord != std::cmp::Ordering::Greater,
                ">" => ord == std::cmp::Ordering::Greater,
                ">=" => ord != std::cmp::Ordering::Less,
                _ => false,
            });
        }
    }
    Err("#VALUE!".to_string())
}

fn eval_agg(func: &str, rows: &[&[FormulaValue]], col: usize) -> FormulaValue {
    let vals: Vec<&FormulaValue> = rows.iter().filter_map(|r| r.get(col)).collect();
    match func {
        "COUNT" => {
            let cnt = vals
                .iter()
                .filter(|v| !matches!(v, FormulaValue::Empty))
                .count();
            FormulaValue::Number(cnt as f64)
        }
        "SUM" => {
            let sum: f64 = vals.iter().filter_map(|v| v.as_number_strict()).sum();
            FormulaValue::Number(sum)
        }
        "AVG" | "AVERAGE" => {
            let nums: Vec<f64> = vals.iter().filter_map(|v| v.as_number_strict()).collect();
            if nums.is_empty() {
                FormulaValue::Empty
            } else {
                FormulaValue::Number(nums.iter().sum::<f64>() / nums.len() as f64)
            }
        }
        "MIN" => {
            let nums: Vec<f64> = vals.iter().filter_map(|v| v.as_number_strict()).collect();
            nums.into_iter()
                .reduce(f64::min)
                .map(FormulaValue::Number)
                .unwrap_or(FormulaValue::Empty)
        }
        "MAX" => {
            let nums: Vec<f64> = vals.iter().filter_map(|v| v.as_number_strict()).collect();
            nums.into_iter()
                .reduce(f64::max)
                .map(FormulaValue::Number)
                .unwrap_or(FormulaValue::Empty)
        }
        _ => FormulaValue::Error("#NAME?".to_string()),
    }
}

pub fn eval_query_sql(
    table: &[Vec<FormulaValue>],
    sql: &str,
    headers: usize,
) -> Result<FormulaValue, String> {
    if table.is_empty() {
        return Ok(FormulaValue::Array(Vec::new()));
    }
    let col_count = table.iter().map(Vec::len).max().unwrap_or(0);
    if col_count == 0 {
        return Ok(FormulaValue::Array(Vec::new()));
    }
    let hdr_rows = headers.min(table.len());
    let header_row: Vec<String> = (0..col_count)
        .map(|c| {
            if hdr_rows > 0 {
                let s = table[hdr_rows - 1]
                    .get(c)
                    .map(FormulaValue::as_text)
                    .unwrap_or_default();
                if s.is_empty() {
                    format!("Col{}", c + 1)
                } else {
                    s
                }
            } else {
                format!("Col{}", c + 1)
            }
        })
        .collect();
    let data_rows: Vec<&[FormulaValue]> = table[hdr_rows..].iter().map(Vec::as_slice).collect();

    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return Ok(FormulaValue::Array(table.to_vec()));
    }
    let upper = trimmed.to_ascii_uppercase();
    let keywords = ["SELECT", "WHERE", "GROUP BY", "ORDER BY", "LIMIT", "OFFSET", "LABEL"];
    let mut spans: Vec<(&str, usize)> = Vec::new();
    for kw in keywords {
        if let Some(pos) = find_kw_outside_quotes(&upper, trimmed, kw) {
            spans.push((kw, pos));
        }
    }
    spans.sort_by_key(|s| s.1);

    let mut clauses: BTreeMap<&str, &str> = BTreeMap::new();
    for (idx, (kw, start)) in spans.iter().enumerate() {
        let body_start = start + kw.len();
        let body_end = spans.get(idx + 1).map(|x| x.1).unwrap_or(trimmed.len());
        clauses.insert(*kw, trimmed[body_start..body_end].trim());
    }

    // Filter rows via WHERE
    let filtered: Vec<&[FormulaValue]> = if let Some(where_clause) = clauses.get("WHERE") {
        let mut out = Vec::new();
        for r in data_rows {
            if eval_where_clause(r, where_clause, col_count)? {
                out.push(r);
            }
        }
        out
    } else {
        data_rows
    };

    // Parse SELECT list
    let select_str = clauses.get("SELECT").copied().unwrap_or("*");
    let mut select_items = Vec::new();
    if select_str == "*" || select_str.is_empty() {
        select_items.push(SelectItem::All);
    } else {
        for part in split_top_level_commas(select_str) {
            let p_up = part.to_ascii_uppercase();
            if let Some(lp) = p_up.find('(') {
                if p_up.ends_with(')') {
                    let func = p_up[..lp].trim().to_string();
                    let inner = &part[lp + 1..part.len() - 1];
                    let col = parse_col_ref(inner, col_count).ok_or("#VALUE!")?;
                    let hdr = format!("{func}({})", header_row[col]);
                    select_items.push(SelectItem::Agg {
                        func,
                        col,
                        header: hdr,
                    });
                    continue;
                }
            }
            let col = parse_col_ref(&part, col_count).ok_or("#VALUE!")?;
            select_items.push(SelectItem::Col(col));
        }
    }

    let has_agg = select_items
        .iter()
        .any(|item| matches!(item, SelectItem::Agg { .. }));

    // Build output rows
    let mut out_headers: Vec<FormulaValue> = Vec::new();
    for item in &select_items {
        match item {
            SelectItem::All => {
                for h in &header_row {
                    out_headers.push(FormulaValue::Text(h.clone()));
                }
            }
            SelectItem::Col(c) => {
                out_headers.push(FormulaValue::Text(header_row[*c].clone()));
            }
            SelectItem::Agg { header, .. } => {
                out_headers.push(FormulaValue::Text(header.clone()));
            }
        }
    }

    let mut body_rows: Vec<Vec<FormulaValue>> = Vec::new();
    if let Some(group_str) = clauses.get("GROUP BY") {
        let group_cols: Vec<usize> = split_top_level_commas(group_str)
            .iter()
            .map(|c| parse_col_ref(c, col_count).ok_or_else(|| "#VALUE!".to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let mut buckets: BTreeMap<Vec<String>, Vec<&[FormulaValue]>> = BTreeMap::new();
        for r in &filtered {
            let key: Vec<String> = group_cols
                .iter()
                .map(|c| r.get(*c).map(FormulaValue::as_text).unwrap_or_default())
                .collect();
            buckets.entry(key).or_default().push(*r);
        }
        for (_k, grp_rows) in buckets {
            let first = grp_rows[0];
            let mut row_out = Vec::new();
            for item in &select_items {
                match item {
                    SelectItem::All => {
                        for c in 0..col_count {
                            row_out.push(first.get(c).cloned().unwrap_or(FormulaValue::Empty));
                        }
                    }
                    SelectItem::Col(c) => {
                        row_out.push(first.get(*c).cloned().unwrap_or(FormulaValue::Empty));
                    }
                    SelectItem::Agg { func, col, .. } => {
                        row_out.push(eval_agg(func, &grp_rows, *col));
                    }
                }
            }
            body_rows.push(row_out);
        }
    } else if has_agg {
        let mut row_out = Vec::new();
        for item in &select_items {
            match item {
                SelectItem::Agg { func, col, .. } => {
                    row_out.push(eval_agg(func, &filtered, *col));
                }
                SelectItem::Col(c) => {
                    let v = filtered
                        .first()
                        .and_then(|r| r.get(*c))
                        .cloned()
                        .unwrap_or(FormulaValue::Empty);
                    row_out.push(v);
                }
                SelectItem::All => {
                    for c in 0..col_count {
                        let v = filtered
                            .first()
                            .and_then(|r| r.get(c))
                            .cloned()
                            .unwrap_or(FormulaValue::Empty);
                        row_out.push(v);
                    }
                }
            }
        }
        body_rows.push(row_out);
    } else {
        for r in &filtered {
            let mut row_out = Vec::new();
            for item in &select_items {
                match item {
                    SelectItem::All => {
                        for c in 0..col_count {
                            row_out.push(r.get(c).cloned().unwrap_or(FormulaValue::Empty));
                        }
                    }
                    SelectItem::Col(c) => {
                        row_out.push(r.get(*c).cloned().unwrap_or(FormulaValue::Empty));
                    }
                    SelectItem::Agg { .. } => {}
                }
            }
            body_rows.push(row_out);
        }
    }

    // ORDER BY
    if let Some(order_str) = clauses.get("ORDER BY") {
        let mut specs = Vec::new();
        for part in split_top_level_commas(order_str) {
            let toks: Vec<&str> = part.split_whitespace().collect();
            if toks.is_empty() {
                continue;
            }
            let asc = toks
                .get(1)
                .map(|d| !d.eq_ignore_ascii_case("DESC"))
                .unwrap_or(true);
            if let Some(src_col) = parse_col_ref(toks[0], col_count) {
                // Find matching index in select_items
                let mut out_idx = src_col;
                let mut found = false;
                let mut cursor = 0usize;
                for item in &select_items {
                    match item {
                        SelectItem::All => {
                            out_idx = cursor + src_col;
                            found = true;
                            break;
                        }
                        SelectItem::Col(c) if *c == src_col => {
                            out_idx = cursor;
                            found = true;
                            break;
                        }
                        _ => cursor += 1,
                    }
                }
                if found {
                    specs.push(OrderSpec {
                        col_idx: out_idx,
                        is_agg_idx: false,
                        asc,
                    });
                }
            } else if toks[0].contains('(') {
                // Match agg header
                let up = toks[0].to_ascii_uppercase();
                for (idx, item) in select_items.iter().enumerate() {
                    if let SelectItem::Agg { func, col, .. } = item {
                        let col_letter = crate::model::col_index_to_letters(*col);
                        if up == format!("{func}({col_letter})") {
                            specs.push(OrderSpec {
                                col_idx: idx,
                                is_agg_idx: true,
                                asc,
                            });
                        }
                    }
                }
            }
        }
        let _ = specs.iter().map(|s| s.is_agg_idx).count();
        if !specs.is_empty() {
            body_rows.sort_by(|a, b| {
                for s in &specs {
                    let va = a.get(s.col_idx).unwrap_or(&FormulaValue::Empty);
                    let vb = b.get(s.col_idx).unwrap_or(&FormulaValue::Empty);
                    let ord = va.compare_for_sort(vb);
                    if ord != std::cmp::Ordering::Equal {
                        return if s.asc { ord } else { ord.reverse() };
                    }
                }
                std::cmp::Ordering::Equal
            });
        }
    }

    // OFFSET & LIMIT
    let offset = clauses
        .get("OFFSET")
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let limit = clauses
        .get("LIMIT")
        .and_then(|s| s.trim().parse::<usize>().ok());

    let sliced: Vec<Vec<FormulaValue>> = if offset >= body_rows.len() {
        Vec::new()
    } else if let Some(lim) = limit {
        body_rows.into_iter().skip(offset).take(lim).collect()
    } else {
        body_rows.into_iter().skip(offset).collect()
    };

    let mut result = Vec::new();
    if hdr_rows > 0 {
        result.push(out_headers);
    }
    result.extend(sliced);
    Ok(FormulaValue::Array(result))
}
