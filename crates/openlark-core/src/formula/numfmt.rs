use crate::formula::FormulaValue;

const EXCEL_EPOCH_DAYS: i64 = -25569; // days between 1899-12-30 and 1970-01-01 (1970-01-01 is serial 25569)
const SECS_PER_DAY: f64 = 86_400.0;

/// Howard Hinnant civil-from-days: days since 1970-01-01 -> (year, month 1..=12, day 1..=31).
pub fn days_to_civil(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

/// Howard Hinnant days-from-civil: (year, month 1..=12, day 1..=31) -> days since 1970-01-01.
pub fn civil_to_days(y: i32, m: u32, d: u32) -> i64 {
    let y = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m_adj = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

pub fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Convert Y/M/D H:M:S to Excel serial number (1899-12-30 epoch).
pub fn date_to_serial(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> f64 {
    let days = civil_to_days(y, m, d) - EXCEL_EPOCH_DAYS;
    let frac = ((hh as f64) * 3600.0 + (mm as f64) * 60.0 + (ss as f64)) / SECS_PER_DAY;
    days as f64 + frac
}

/// Convert Excel serial number to (year, month, day, hour, minute, second).
pub fn serial_to_datetime(serial: f64) -> (i32, u32, u32, u32, u32, u32) {
    let total_secs = (serial * SECS_PER_DAY).round() as i64;
    let days = total_secs.div_euclid(86_400);
    let rem_secs = total_secs.rem_euclid(86_400) as u32;
    let (y, m, d) = days_to_civil(days + EXCEL_EPOCH_DAYS);
    let hh = rem_secs / 3600;
    let mm = (rem_secs % 3600) / 60;
    let ss = rem_secs % 60;
    (y, m, d, hh, mm, ss)
}

/// Parse ISO date (`YYYY-MM-DD`, `YYYY/MM/DD`, optional `HH:MM[:SS]`) into Excel serial number.
pub fn parse_date_to_serial(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (date_part, time_part) = if let Some(idx) = s.find(['T', ' ']) {
        (&s[..idx], Some(s[idx + 1..].trim_end_matches('Z')))
    } else {
        (s, None)
    };
    let sep = if date_part.contains('-') {
        '-'
    } else if date_part.contains('/') {
        '/'
    } else {
        return None;
    };
    let parts: Vec<&str> = date_part.split(sep).collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let d: u32 = parts[2].parse().ok()?;
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    let (hh, mm, ss) = if let Some(tp) = time_part {
        let tp_clean = tp.split('.').next().unwrap_or(tp);
        let tparts: Vec<&str> = tp_clean.split(':').collect();
        if tparts.len() < 2 || tparts.len() > 3 {
            return None;
        }
        let hh: u32 = tparts[0].parse().ok()?;
        let mm: u32 = tparts[1].parse().ok()?;
        let ss: u32 = if tparts.len() == 3 {
            tparts[2].parse().ok()?
        } else {
            0
        };
        if hh > 23 || mm > 59 || ss > 59 {
            return None;
        }
        (hh, mm, ss)
    } else {
        (0, 0, 0)
    };
    Some(date_to_serial(y, m, d, hh, mm, ss))
}

/// Current UTC (year, month, day, hour, minute, second). WASM-safe.
pub fn current_ymd_hms() -> (i32, u32, u32, u32, u32, u32) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            let total = dur.as_secs() as i64;
            let days = total.div_euclid(86_400);
            let rem = total.rem_euclid(86_400) as u32;
            let (y, m, d) = days_to_civil(days);
            return (y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60);
        }
    }
    (2026, 12, 3, 0, 0, 0)
}

/// Default scalar number formatting matching Excel/Sheets general display.
pub fn format_number_default(v: f64) -> String {
    if !v.is_finite() {
        return "#NUM!".to_string();
    }
    let v = if v.abs() < 1e-12 { 0.0 } else { v };
    if (v - v.round()).abs() < 1e-9 && v.abs() < 9e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.10}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".to_string()
        } else {
            s.to_string()
        }
    }
}

fn format_date_code(serial: f64, code: &str) -> String {
    let (y, m, d, hh, mm, ss) = serial_to_datetime(serial);
    let months_short = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let months_full = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September",
        "October", "November", "December",
    ];
    let lower = code.to_ascii_lowercase();
    let has_ampm = lower.contains("am/pm");
    let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };

    let mut out = String::new();
    let bytes = code.as_bytes();
    let mut i = 0usize;
    let mut seen_hour = false;

    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '"' {
            if let Some(rel_end) = code[i + 1..].find('"') {
                out.push_str(&code[i + 1..i + 1 + rel_end]);
                i += rel_end + 2;
                continue;
            } else {
                out.push_str(&code[i + 1..]);
                break;
            }
        }
        if ch == '\\' {
            if i + 1 < code.len() {
                if let Some(next_ch) = code[i + 1..].chars().next() {
                    out.push(next_ch);
                    i += 1 + next_ch.len_utf8();
                    continue;
                }
            }
            i += 1;
            continue;
        }
        let rest = &lower[i..];
        if rest.starts_with("am/pm") {
            out.push_str(if hh >= 12 { "PM" } else { "AM" });
            i += 5;
        } else if rest.starts_with("yyyy") {
            out.push_str(&format!("{y:04}"));
            i += 4;
        } else if rest.starts_with("yy") {
            out.push_str(&format!("{:02}", y.rem_euclid(100)));
            i += 2;
        } else if rest.starts_with("mmmm") {
            out.push_str(months_full[(m as usize).saturating_sub(1).min(11)]);
            i += 4;
        } else if rest.starts_with("mmm") {
            out.push_str(months_short[(m as usize).saturating_sub(1).min(11)]);
            i += 3;
        } else if let Some(after_mm) = rest.strip_prefix("mm") {
            let next_is_sec = after_mm.trim_start_matches(':').starts_with('s');
            if seen_hour || next_is_sec {
                out.push_str(&format!("{mm:02}"));
            } else {
                out.push_str(&format!("{m:02}"));
            }
            i += 2;
        } else if rest.starts_with('m') {
            if seen_hour {
                out.push_str(&mm.to_string());
            } else {
                out.push_str(&m.to_string());
            }
            i += 1;
        } else if rest.starts_with("dd") {
            out.push_str(&format!("{d:02}"));
            i += 2;
        } else if rest.starts_with('d') {
            out.push_str(&d.to_string());
            i += 1;
        } else if rest.starts_with("hh") {
            seen_hour = true;
            out.push_str(&format!("{:02}", if has_ampm { h12 } else { hh }));
            i += 2;
        } else if rest.starts_with('h') {
            seen_hour = true;
            out.push_str(&format!("{}", if has_ampm { h12 } else { hh }));
            i += 1;
        } else if rest.starts_with("ss") {
            out.push_str(&format!("{ss:02}"));
            i += 2;
        } else if rest.starts_with('s') {
            out.push_str(&ss.to_string());
            i += 1;
        } else if let Some(c) = code[i..].chars().next() {
            out.push(c);
            i += c.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn strip_brackets_and_quotes(section: &str) -> (String, String) {
    let mut cleaned = String::new();
    let mut without_literals = String::new();
    let mut chars = section.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            for inner in chars.by_ref() {
                if inner == ']' {
                    break;
                }
            }
            continue;
        }
        cleaned.push(c);
        if c == '"' {
            for inner in chars.by_ref() {
                cleaned.push(inner);
                if inner == '"' {
                    break;
                }
            }
        } else if c == '\\' {
            if let Some(esc) = chars.next() {
                cleaned.push(esc);
            }
        } else {
            without_literals.push(c);
        }
    }
    (cleaned, without_literals)
}

fn with_thousands_sep(int_str: &str) -> String {
    let neg = int_str.starts_with('-');
    let digits = int_str.trim_start_matches('-');
    let mut out = String::new();
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let rev: String = out.chars().rev().collect();
    if neg {
        format!("-{rev}")
    } else {
        rev
    }
}

fn clean_literal_slice(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            continue;
        }
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn format_number_section(val: f64, section: &str) -> String {
    let (cleaned, without_literals) = strip_brackets_and_quotes(section);
    let lower_nl = without_literals.to_ascii_lowercase();
    if lower_nl.contains('y')
        || lower_nl.contains('d')
        || lower_nl.contains("m-")
        || lower_nl.contains("-m")
        || lower_nl.contains("m/")
        || lower_nl.contains("/m")
        || lower_nl.contains("h:m")
        || lower_nl.contains(":s")
    {
        return format_date_code(val, &cleaned);
    }

    if lower_nl.contains("e+") || lower_nl.contains("e-") {
        let digits = without_literals
            .split('.')
            .nth(1)
            .map(|p| p.chars().take_while(|c| *c == '0' || *c == '#').count())
            .unwrap_or(2);
        return format!("{val:.digits$e}").to_ascii_uppercase();
    }

    let is_percent = without_literals.contains('%');
    let scaled = if is_percent { val * 100.0 } else { val };
    let has_comma = without_literals.contains(',');

    let (min_frac, max_frac) = if let Some(dot_idx) = without_literals.find('.') {
        let after: String = without_literals[dot_idx + 1..]
            .chars()
            .take_while(|c| matches!(c, '0' | '#' | '?'))
            .collect();
        let min_f = after.chars().filter(|c| *c == '0').count();
        (min_f, after.len())
    } else {
        (0, 0)
    };

    let mut formatted_num = if max_frac > 0 {
        let raw = format!("{scaled:.max_frac$}");
        let (int_p, frac_p) = raw.split_once('.').unwrap_or((&raw, ""));
        let int_fmt = if has_comma {
            with_thousands_sep(int_p)
        } else {
            int_p.to_string()
        };
        let mut frac_chars: Vec<char> = frac_p.chars().collect();
        while frac_chars.len() > min_frac && frac_chars.last() == Some(&'0') {
            frac_chars.pop();
        }
        if frac_chars.is_empty() {
            int_fmt
        } else {
            let f_str: String = frac_chars.into_iter().collect();
            format!("{int_fmt}.{f_str}")
        }
    } else {
        let rounded = format!("{}", scaled.round() as i64);
        if has_comma {
            with_thousands_sep(&rounded)
        } else {
            rounded
        }
    };

    if formatted_num == "-0" {
        formatted_num = "0".to_string();
    }

    let first_placeholder = cleaned.find(['0', '#', '?']);
    let Some(first_idx) = first_placeholder else {
        return clean_literal_slice(&cleaned);
    };
    let last_idx = cleaned.rfind(['0', '#', '?']).unwrap_or(first_idx);
    let prefix = clean_literal_slice(&cleaned[..first_idx]);
    let suffix = clean_literal_slice(&cleaned[last_idx + 1..]);
    format!("{prefix}{formatted_num}{suffix}")
}

/// Format a `FormulaValue` using an Excel `numFmt` pattern string.
pub fn format_numfmt(val: &FormulaValue, fmt: &str) -> String {
    let trimmed = fmt.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("general") || trimmed == "@" {
        return val.display();
    }
    match val {
        FormulaValue::Error(e) => e.clone(),
        FormulaValue::Empty => String::new(),
        FormulaValue::Bool(b) => {
            if *b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        FormulaValue::Text(s) => {
            let sections: Vec<&str> = trimmed.split(';').collect();
            if sections.len() >= 4 {
                sections[3].replace('@', s)
            } else {
                s.clone()
            }
        }
        FormulaValue::Number(n) => {
            let sections: Vec<&str> = trimmed.split(';').collect();
            let chosen = if *n < 0.0 && sections.len() >= 2 {
                sections[1]
            } else if n.abs() < 1e-12 && sections.len() >= 3 {
                sections[2]
            } else {
                sections[0]
            };
            let mag = if *n < 0.0 && sections.len() >= 2 {
                n.abs()
            } else {
                *n
            };
            format_number_section(mag, chosen)
        }
        FormulaValue::Array(rows) => rows
            .first()
            .and_then(|r| r.first())
            .map(|v| format_numfmt(v, fmt))
            .unwrap_or_default(),
        FormulaValue::Lambda(_) => "#LAMBDA".to_string(),
    }
}
