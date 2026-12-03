use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use regex::RegexBuilder;

use crate::formula::numfmt::{
    current_ymd_hms, date_to_serial, days_in_month, format_numfmt, parse_date_to_serial,
    serial_to_datetime,
};
use crate::formula::query::eval_query_sql;
use crate::formula::{AstNode, CellKey, EvalContext, FormulaLambda, FormulaValue};
use crate::model::col_index_to_letters;

static RNG_STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

fn next_rand_f64() -> f64 {
    let mut x = RNG_STATE.load(Ordering::Relaxed);
    if x == 0x9E37_79B9_7F4A_7C15 {
        #[cfg(not(target_arch = "wasm32"))]
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            x ^= d.as_nanos() as u64;
        }
    }
    // xorshift64*
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    RNG_STATE.store(x, Ordering::Relaxed);
    let val = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
    ((val >> 11) as f64) / ((1u64 << 53) as f64)
}

pub fn eval_builtin_call(name: &str, args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    match name {
        // Lazy / special-form / scope / reference functions
        "IF" => fn_if(args, ctx),
        "IFS" => fn_ifs(args, ctx),
        "SWITCH" => fn_switch(args, ctx),
        "IFERROR" => fn_iferror(args, ctx, false),
        "IFNA" => fn_iferror(args, ctx, true),
        "AND" => fn_and(args, ctx),
        "OR" => fn_or(args, ctx),
        "XOR" => fn_xor(args, ctx),
        "LET" => fn_let(args, ctx),
        "LAMBDA" => fn_lambda(args, ctx),
        "MAP" => fn_map(args, ctx),
        "REDUCE" => fn_reduce(args, ctx),
        "SCAN" => fn_scan(args, ctx),
        "ARRAYFORMULA" => {
            if args.len() != 1 {
                FormulaValue::Error("#VALUE!".into())
            } else {
                ctx.eval_ast(&args[0])
            }
        }
        "ISFORMULA" => fn_isformula(args, ctx),
        "ROW" => fn_row_col(args, ctx, true),
        "COLUMN" => fn_row_col(args, ctx, false),
        "ROWS" => fn_rows_cols(args, ctx, true),
        "COLUMNS" => fn_rows_cols(args, ctx, false),
        "OFFSET" => fn_offset(args, ctx),
        "INDIRECT" => fn_indirect(args, ctx),
        "HYPERLINK" => {
            if args.is_empty() || args.len() > 2 {
                FormulaValue::Error("#VALUE!".into())
            } else if args.len() == 2 {
                ctx.eval_ast(&args[1])
            } else {
                ctx.eval_ast(&args[0])
            }
        }
        "IMAGE" => {
            if args.is_empty() {
                FormulaValue::Error("#VALUE!".into())
            } else {
                ctx.eval_ast(&args[0])
            }
        }
        // Conditional aggregations (take range ASTs directly for matching)
        "COUNTIF" => fn_single_cond_agg("COUNTIF", args, ctx),
        "SUMIF" => fn_single_cond_agg("SUMIF", args, ctx),
        "AVERAGEIF" => fn_single_cond_agg("AVERAGEIF", args, ctx),
        "COUNTIFS" => fn_multi_cond_agg("COUNTIFS", args, ctx),
        "SUMIFS" => fn_multi_cond_agg("SUMIFS", args, ctx),
        "AVERAGEIFS" => fn_multi_cond_agg("AVERAGEIFS", args, ctx),
        "MAXIFS" => fn_multi_cond_agg("MAXIFS", args, ctx),
        "MINIFS" => fn_multi_cond_agg("MINIFS", args, ctx),
        _ => {
            let evaled: Vec<FormulaValue> = args.iter().map(|a| ctx.eval_ast(a)).collect();
            eval_eager_builtin(name, &evaled)
        }
    }
}

pub fn eval_eager_builtin(name: &str, args: &[FormulaValue]) -> FormulaValue {
    match name {
        // --- Math & Trig ---
        "SUM" => {
            let nums = match collect_numeric_values(args, false) {
                Ok(n) => n,
                Err(e) => return FormulaValue::Error(e),
            };
            FormulaValue::Number(nums.into_iter().sum())
        }
        "SUMSQ" => match collect_numeric_values(args, false) {
            Ok(nums) => FormulaValue::Number(nums.into_iter().map(|x| x * x).sum()),
            Err(e) => FormulaValue::Error(e),
        },
        "PRODUCT" => match collect_numeric_values(args, false) {
            Ok(nums) => {
                if nums.is_empty() {
                    FormulaValue::Number(0.0)
                } else {
                    FormulaValue::Number(nums.into_iter().product())
                }
            }
            Err(e) => FormulaValue::Error(e),
        },
        "ABS" => map_num_1(args, |n| Ok(n.abs())),
        "SIGN" => map_num_1(args, |n| {
            Ok(if n > 0.0 {
                1.0
            } else if n < 0.0 {
                -1.0
            } else {
                0.0
            })
        }),
        "INT" => map_num_1(args, |n| Ok(n.floor())),
        "SQRT" => map_num_1(args, |n| {
            if n < 0.0 {
                Err("#NUM!".into())
            } else {
                Ok(n.sqrt())
            }
        }),
        "SQRTPI" => map_num_1(args, |n| {
            if n < 0.0 {
                Err("#NUM!".into())
            } else {
                Ok((n * std::f64::consts::PI).sqrt())
            }
        }),
        "EXP" => map_num_1(args, |n| Ok(n.exp())),
        "LN" => map_num_1(args, |n| {
            if n <= 0.0 {
                Err("#NUM!".into())
            } else {
                Ok(n.ln())
            }
        }),
        "LOG10" => map_num_1(args, |n| {
            if n <= 0.0 {
                Err("#NUM!".into())
            } else {
                Ok(n.log10())
            }
        }),
        "LOG" => {
            if args.is_empty() || args.len() > 2 {
                return FormulaValue::Error("#VALUE!".into());
            }
            let x = match arg_num(args, 0) {
                Ok(v) => v,
                Err(e) => return FormulaValue::Error(e),
            };
            let base = if args.len() == 2 {
                match arg_num(args, 1) {
                    Ok(v) => v,
                    Err(e) => return FormulaValue::Error(e),
                }
            } else {
                10.0
            };
            if x <= 0.0 || base <= 0.0 || (base - 1.0).abs() < 1e-12 {
                FormulaValue::Error("#NUM!".into())
            } else {
                FormulaValue::Number(x.ln() / base.ln())
            }
        }
        "SIN" => map_num_1(args, |n| Ok(n.sin())),
        "COS" => map_num_1(args, |n| Ok(n.cos())),
        "TAN" => map_num_1(args, |n| Ok(n.tan())),
        "ASIN" => map_num_1(args, |n| {
            if !(-1.0..=1.0).contains(&n) {
                Err("#NUM!".into())
            } else {
                Ok(n.asin())
            }
        }),
        "ACOS" => map_num_1(args, |n| {
            if !(-1.0..=1.0).contains(&n) {
                Err("#NUM!".into())
            } else {
                Ok(n.acos())
            }
        }),
        "ATAN" => map_num_1(args, |n| Ok(n.atan())),
        "ATAN2" => map_num_2(args, |x, y| {
            if x == 0.0 && y == 0.0 {
                Err("#DIV/0!".into())
            } else {
                Ok(y.atan2(x))
            }
        }),
        "RADIANS" => map_num_1(args, |n| Ok(n.to_radians())),
        "DEGREES" => map_num_1(args, |n| Ok(n.to_degrees())),
        "PI" => {
            if args.is_empty() {
                FormulaValue::Number(std::f64::consts::PI)
            } else {
                FormulaValue::Error("#VALUE!".into())
            }
        }
        "RAND" => {
            if args.is_empty() {
                FormulaValue::Number(next_rand_f64())
            } else {
                FormulaValue::Error("#VALUE!".into())
            }
        }
        "RANDBETWEEN" => map_num_2(args, |lo, hi| {
            let a = lo.ceil();
            let b = hi.floor();
            if a > b {
                Err("#NUM!".into())
            } else {
                let span = (b - a + 1.0).max(1.0);
                Ok(a + (next_rand_f64() * span).floor())
            }
        }),
        "ROUND" => fn_round(args, RoundMode::Nearest),
        "ROUNDUP" => fn_round(args, RoundMode::Up),
        "ROUNDDOWN" | "TRUNC" => fn_round(args, RoundMode::Down),
        "MROUND" => map_num_2(args, |n, mult| {
            if mult == 0.0 {
                Ok(0.0)
            } else if n * mult < 0.0 {
                Err("#NUM!".into())
            } else {
                Ok((n / mult).round() * mult)
            }
        }),
        "CEILING" | "CEILING.MATH" => fn_ceiling(args),
        "FLOOR" | "FLOOR.MATH" => fn_floor(args),
        "MOD" => map_num_2(args, |a, b| {
            if b == 0.0 {
                Err("#DIV/0!".into())
            } else {
                Ok(a - b * (a / b).floor())
            }
        }),
        "POWER" | "POW" => map_num_2(args, |a, b| {
            let r = a.powf(b);
            if r.is_nan() || !r.is_finite() {
                Err("#NUM!".into())
            } else {
                Ok(r)
            }
        }),
        "FACT" => map_num_1(args, |n| {
            if !(0.0..=170.0).contains(&n) {
                Err("#NUM!".into())
            } else {
                let k = n.trunc() as u64;
                let mut acc = 1.0f64;
                for i in 2..=k {
                    acc *= i as f64;
                }
                Ok(acc)
            }
        }),
        "COMBIN" => map_num_2(args, |n, k| {
            let n = n.trunc();
            let k = k.trunc();
            if n < 0.0 || k < 0.0 || k > n {
                Err("#NUM!".into())
            } else {
                let n = n as u64;
                let k = (k as u64).min(n - (k as u64));
                let mut res = 1.0f64;
                for i in 1..=k {
                    res = res * ((n - k + i) as f64) / (i as f64);
                }
                Ok(res.round())
            }
        }),
        "GCD" => fn_gcd_lcm(args, true),
        "LCM" => fn_gcd_lcm(args, false),
        "EVEN" => map_num_1(args, |n| {
            if n >= 0.0 {
                Ok((n / 2.0).ceil() * 2.0)
            } else {
                Ok((n / 2.0).floor() * 2.0)
            }
        }),
        "ODD" => map_num_1(args, |n| {
            if n == 0.0 {
                Ok(1.0)
            } else if n > 0.0 {
                let c = n.ceil();
                Ok(if (c as i64) % 2 == 1 { c } else { c + 1.0 })
            } else {
                let f = n.floor();
                Ok(if (f as i64).abs() % 2 == 1 { f } else { f - 1.0 })
            }
        }),

        // --- Statistical & Aggregation ---
        "AVERAGE" | "AVG" => match collect_numeric_values(args, false) {
            Ok(nums) if nums.is_empty() => FormulaValue::Error("#DIV/0!".into()),
            Ok(nums) => FormulaValue::Number(nums.iter().sum::<f64>() / nums.len() as f64),
            Err(e) => FormulaValue::Error(e),
        },
        "AVERAGEA" => match collect_numeric_values(args, true) {
            Ok(nums) if nums.is_empty() => FormulaValue::Error("#DIV/0!".into()),
            Ok(nums) => FormulaValue::Number(nums.iter().sum::<f64>() / nums.len() as f64),
            Err(e) => FormulaValue::Error(e),
        },
        "MIN" => match collect_numeric_values(args, false) {
            Ok(nums) => FormulaValue::Number(nums.into_iter().reduce(f64::min).unwrap_or(0.0)),
            Err(e) => FormulaValue::Error(e),
        },
        "MINA" => match collect_numeric_values(args, true) {
            Ok(nums) => FormulaValue::Number(nums.into_iter().reduce(f64::min).unwrap_or(0.0)),
            Err(e) => FormulaValue::Error(e),
        },
        "MAX" => match collect_numeric_values(args, false) {
            Ok(nums) => FormulaValue::Number(nums.into_iter().reduce(f64::max).unwrap_or(0.0)),
            Err(e) => FormulaValue::Error(e),
        },
        "MAXA" => match collect_numeric_values(args, true) {
            Ok(nums) => FormulaValue::Number(nums.into_iter().reduce(f64::max).unwrap_or(0.0)),
            Err(e) => FormulaValue::Error(e),
        },
        "COUNT" => {
            let mut count = 0usize;
            for a in args {
                for v in flatten_arg(a) {
                    if matches!(v, FormulaValue::Number(_)) {
                        count += 1;
                    }
                }
            }
            FormulaValue::Number(count as f64)
        }
        "COUNTA" => {
            let mut count = 0usize;
            for a in args {
                for v in flatten_arg(a) {
                    if !matches!(v, FormulaValue::Empty) {
                        count += 1;
                    }
                }
            }
            FormulaValue::Number(count as f64)
        }
        "COUNTBLANK" => {
            let mut count = 0usize;
            for a in args {
                for v in flatten_arg(a) {
                    if matches!(v, FormulaValue::Empty)
                        || matches!(&v, FormulaValue::Text(s) if s.is_empty())
                    {
                        count += 1;
                    }
                }
            }
            FormulaValue::Number(count as f64)
        }
        "MEDIAN" => match collect_numeric_values(args, false) {
            Ok(mut nums) => {
                if nums.is_empty() {
                    return FormulaValue::Error("#NUM!".into());
                }
                nums.sort_by(f64::total_cmp);
                let mid = nums.len() / 2;
                let m = if nums.len() % 2 == 1 {
                    nums[mid]
                } else {
                    (nums[mid - 1] + nums[mid]) / 2.0
                };
                FormulaValue::Number(m)
            }
            Err(e) => FormulaValue::Error(e),
        },
        "MODE" | "MODE.SNGL" => match collect_numeric_values(args, false) {
            Ok(nums) => {
                let mut counts: Vec<(f64, usize)> = Vec::new();
                for n in nums {
                    if let Some(entry) = counts.iter_mut().find(|(k, _)| (*k - n).abs() < 1e-12) {
                        entry.1 += 1;
                    } else {
                        counts.push((n, 1));
                    }
                }
                let best = counts.into_iter().filter(|(_, c)| *c > 1).max_by_key(|(_, c)| *c);
                match best {
                    Some((v, _)) => FormulaValue::Number(v),
                    None => FormulaValue::Error("#N/A".into()),
                }
            }
            Err(e) => FormulaValue::Error(e),
        },
        "STDEV" | "STDEV.S" => fn_variance(args, true, true),
        "STDEVP" | "STDEV.P" => fn_variance(args, false, true),
        "VAR" | "VAR.S" => fn_variance(args, true, false),
        "VARP" | "VAR.P" => fn_variance(args, false, false),
        "PERCENTILE" | "PERCENTILE.INC" => fn_percentile(args, true),
        "PERCENTILE.EXC" => fn_percentile(args, false),
        "QUARTILE" | "QUARTILE.INC" => fn_quartile(args),
        "LARGE" => fn_kth_extreme(args, true),
        "SMALL" => fn_kth_extreme(args, false),
        "RANK" | "RANK.EQ" => fn_rank(args),
        "SUMPRODUCT" => fn_sumproduct(args),
        "SUBTOTAL" => fn_subtotal(args),
        "CORREL" => fn_correl_slope_intercept(args, RegressionMode::Correl),
        "SLOPE" => fn_correl_slope_intercept(args, RegressionMode::Slope),
        "INTERCEPT" => fn_correl_slope_intercept(args, RegressionMode::Intercept),

        // --- Logical & Info ---
        "NOT" => {
            if args.len() != 1 {
                return FormulaValue::Error("#VALUE!".into());
            }
            match args[0].as_bool() {
                Ok(b) => FormulaValue::Bool(!b),
                Err(e) => FormulaValue::Error(e),
            }
        }
        "TRUE" => {
            if args.is_empty() {
                FormulaValue::Bool(true)
            } else {
                FormulaValue::Error("#VALUE!".into())
            }
        }
        "FALSE" => {
            if args.is_empty() {
                FormulaValue::Bool(false)
            } else {
                FormulaValue::Error("#VALUE!".into())
            }
        }
        "NA" => FormulaValue::Error("#N/A".into()),
        "ISBLANK" => check_single(args, |v| matches!(v, FormulaValue::Empty)),
        "ISERROR" => check_single(args, |v| matches!(v, FormulaValue::Error(_))),
        "ISERR" => check_single(args, |v| matches!(v, FormulaValue::Error(e) if e != "#N/A")),
        "ISNA" => check_single(args, |v| matches!(v, FormulaValue::Error(e) if e == "#N/A")),
        "ISNUMBER" => check_single(args, |v| matches!(v, FormulaValue::Number(_))),
        "ISTEXT" => check_single(args, |v| matches!(v, FormulaValue::Text(_))),
        "ISLOGICAL" => check_single(args, |v| matches!(v, FormulaValue::Bool(_))),
        "ISEVEN" => map_num_1_val(args, |n| FormulaValue::Bool((n.trunc() as i64) % 2 == 0)),
        "ISODD" => map_num_1_val(args, |n| FormulaValue::Bool((n.trunc() as i64).abs() % 2 == 1)),
        "TYPE" => {
            if args.len() != 1 {
                return FormulaValue::Error("#VALUE!".into());
            }
            let t = match &args[0] {
                FormulaValue::Empty | FormulaValue::Number(_) => 1,
                FormulaValue::Text(_) => 2,
                FormulaValue::Bool(_) => 4,
                FormulaValue::Error(_) => 16,
                FormulaValue::Array(_) => 64,
                FormulaValue::Lambda(_) => 128,
            };
            FormulaValue::Number(t as f64)
        }
        "ERROR.TYPE" => {
            if args.len() != 1 {
                return FormulaValue::Error("#VALUE!".into());
            }
            match &args[0] {
                FormulaValue::Error(e) => {
                    let code = match e.as_str() {
                        "#NULL!" => 1,
                        "#DIV/0!" => 2,
                        "#VALUE!" => 3,
                        "#REF!" => 4,
                        "#NAME?" => 5,
                        "#NUM!" => 6,
                        "#N/A" => 7,
                        _ => 8,
                    };
                    FormulaValue::Number(code as f64)
                }
                _ => FormulaValue::Error("#N/A".into()),
            }
        }
        "N" => {
            if args.len() != 1 {
                return FormulaValue::Error("#VALUE!".into());
            }
            match &args[0] {
                FormulaValue::Number(n) => FormulaValue::Number(*n),
                FormulaValue::Bool(b) => FormulaValue::Number(if *b { 1.0 } else { 0.0 }),
                FormulaValue::Error(e) => FormulaValue::Error(e.clone()),
                _ => FormulaValue::Number(0.0),
            }
        }
        "T" => {
            if args.len() != 1 {
                return FormulaValue::Error("#VALUE!".into());
            }
            match &args[0] {
                FormulaValue::Text(s) => FormulaValue::Text(s.clone()),
                FormulaValue::Error(e) => FormulaValue::Error(e.clone()),
                _ => FormulaValue::Text(String::new()),
            }
        }

        // --- Text ---
        "CONCAT" | "CONCATENATE" => {
            let mut out = String::new();
            for a in args {
                for v in flatten_arg(a) {
                    if let FormulaValue::Error(e) = v {
                        return FormulaValue::Error(e);
                    }
                    out.push_str(&v.as_text());
                }
            }
            FormulaValue::Text(out)
        }
        "TEXTJOIN" => fn_textjoin(args),
        "LEN" => map_str_1(args, |s| FormulaValue::Number(s.chars().count() as f64)),
        "UPPER" => map_str_1(args, |s| FormulaValue::Text(s.to_uppercase())),
        "LOWER" => map_str_1(args, |s| FormulaValue::Text(s.to_lowercase())),
        "PROPER" => map_str_1(args, |s| FormulaValue::Text(to_proper_case(s))),
        "TRIM" => map_str_1(args, |s| {
            let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
            FormulaValue::Text(collapsed)
        }),
        "CLEAN" => map_str_1(args, |s| {
            let cleaned: String = s.chars().filter(|c| !c.is_control()).collect();
            FormulaValue::Text(cleaned)
        }),
        "LEFT" => fn_left_right(args, true),
        "RIGHT" => fn_left_right(args, false),
        "MID" => fn_mid(args),
        "FIND" => fn_find_search(args, true),
        "SEARCH" => fn_find_search(args, false),
        "SUBSTITUTE" => fn_substitute(args),
        "REPLACE" => fn_replace(args),
        "TEXT" => fn_text(args),
        "VALUE" | "NUMBERVALUE" => fn_value(args),
        "FIXED" => fn_fixed(args),
        "REPT" => fn_rept(args),
        "EXACT" => {
            if args.len() != 2 {
                return FormulaValue::Error("#VALUE!".into());
            }
            match (first_scalar(&args[0]).as_text_result(), first_scalar(&args[1]).as_text_result()) {
                (Ok(a), Ok(b)) => FormulaValue::Bool(a == b),
                (Err(e), _) | (_, Err(e)) => FormulaValue::Error(e),
            }
        }
        "CHAR" => map_num_1_val(args, |n| {
            let code = n.trunc() as u32;
            match char::from_u32(code) {
                Some(ch) if code >= 1 => FormulaValue::Text(ch.to_string()),
                _ => FormulaValue::Error("#VALUE!".into()),
            }
        }),
        "CODE" => map_str_1(args, |s| match s.chars().next() {
            Some(ch) => FormulaValue::Number((ch as u32) as f64),
            None => FormulaValue::Error("#VALUE!".into()),
        }),
        "SPLIT" => fn_split(args),

        // --- Date & Time ---
        "TODAY" => {
            if !args.is_empty() {
                return FormulaValue::Error("#VALUE!".into());
            }
            let (y, m, d, _, _, _) = current_ymd_hms();
            FormulaValue::Number(date_to_serial(y, m, d, 0, 0, 0))
        }
        "NOW" => {
            if !args.is_empty() {
                return FormulaValue::Error("#VALUE!".into());
            }
            let (y, m, d, hh, mm, ss) = current_ymd_hms();
            FormulaValue::Number(date_to_serial(y, m, d, hh, mm, ss))
        }
        "DATE" => fn_date(args),
        "TIME" => fn_time(args),
        "DATEVALUE" => map_str_1(args, |s| match parse_date_to_serial(s) {
            Some(serial) => FormulaValue::Number(serial.floor()),
            None => FormulaValue::Error("#VALUE!".into()),
        }),
        "TIMEVALUE" => map_str_1(args, |s| match parse_date_to_serial(&format!("2000-01-01 {s}")) {
            Some(serial) => FormulaValue::Number(serial.fract()),
            None => FormulaValue::Error("#VALUE!".into()),
        }),
        "YEAR" => map_num_1(args, |n| Ok(serial_to_datetime(n).0 as f64)),
        "MONTH" => map_num_1(args, |n| Ok(serial_to_datetime(n).1 as f64)),
        "DAY" => map_num_1(args, |n| Ok(serial_to_datetime(n).2 as f64)),
        "HOUR" => map_num_1(args, |n| Ok(serial_to_datetime(n).3 as f64)),
        "MINUTE" => map_num_1(args, |n| Ok(serial_to_datetime(n).4 as f64)),
        "SECOND" => map_num_1(args, |n| Ok(serial_to_datetime(n).5 as f64)),
        "DAYS" => fn_days(args),
        "DATEDIF" => fn_datedif(args),
        "EDATE" => fn_edate(args, false),
        "EOMONTH" => fn_edate(args, true),
        "WEEKDAY" => fn_weekday(args),
        "WEEKNUM" => fn_weeknum(args, false),
        "ISOWEEKNUM" => fn_weeknum(args, true),
        "WORKDAY" => fn_workday(args),
        "NETWORKDAYS" => fn_networkdays(args),
        "YEARFRAC" => fn_yearfrac(args),

        // --- Lookup & Reference ---
        "VLOOKUP" => fn_vlookup(args),
        "HLOOKUP" => fn_hlookup(args),
        "XLOOKUP" => fn_xlookup(args),
        "INDEX" => fn_index(args),
        "MATCH" => fn_match(args),
        "XMATCH" => fn_xmatch(args),
        "CHOOSE" => fn_choose(args),
        "ADDRESS" => fn_address(args),
        "TRANSPOSE" => fn_transpose(args),

        // --- Financial ---
        "PMT" => fn_pmt(args),
        "PV" => fn_pv(args),
        "FV" => fn_fv(args),
        "NPV" => fn_npv(args),
        "IRR" => fn_irr(args),
        "NPER" => fn_nper(args),
        "RATE" => fn_rate(args),
        "SLN" => fn_sln(args),
        "DB" => fn_db(args),

        // --- Dynamic Arrays, Regex, Query ---
        "FILTER" => fn_filter(args),
        "SORT" => fn_sort(args),
        "SORTBY" => fn_sortby(args),
        "UNIQUE" => fn_unique(args),
        "SEQUENCE" => fn_sequence(args),
        "FLATTEN" => fn_flatten(args),
        "REGEXMATCH" => fn_regex_match(args),
        "REGEXREPLACE" => fn_regex_replace(args),
        "REGEXEXTRACT" => fn_regex_extract(args),
        "QUERY" => fn_query(args),

        _ => FormulaValue::Error("#NAME?".into()),
    }
}

// ---------------------------------------------------------------------------
// Helpers for argument coercion & range flattening
// ---------------------------------------------------------------------------

fn first_scalar(v: &FormulaValue) -> &FormulaValue {
    match v {
        FormulaValue::Array(rows) => rows
            .first()
            .and_then(|r| r.first())
            .unwrap_or(&FormulaValue::Empty),
        other => other,
    }
}

fn flatten_arg(v: &FormulaValue) -> Vec<FormulaValue> {
    match v {
        FormulaValue::Array(rows) => rows.iter().flat_map(|r| r.iter().cloned()).collect(),
        other => vec![other.clone()],
    }
}

fn to_2d_matrix(v: &FormulaValue) -> Vec<Vec<FormulaValue>> {
    match v {
        FormulaValue::Array(rows) => rows.clone(),
        other => vec![vec![other.clone()]],
    }
}

fn collect_numeric_values(args: &[FormulaValue], include_bool_text: bool) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            FormulaValue::Array(rows) => {
                for cell in rows.iter().flat_map(|r| r.iter()) {
                    match cell {
                        FormulaValue::Error(e) => return Err(e.clone()),
                        FormulaValue::Number(n) => out.push(*n),
                        FormulaValue::Bool(b) if include_bool_text => {
                            out.push(if *b { 1.0 } else { 0.0 })
                        }
                        FormulaValue::Text(_) if include_bool_text => out.push(0.0),
                        _ => {}
                    }
                }
            }
            FormulaValue::Error(e) => return Err(e.clone()),
            FormulaValue::Empty => {}
            other => {
                if include_bool_text {
                    match other {
                        FormulaValue::Number(n) => out.push(*n),
                        FormulaValue::Bool(b) => out.push(if *b { 1.0 } else { 0.0 }),
                        FormulaValue::Text(s) => out.push(s.trim().parse::<f64>().unwrap_or(0.0)),
                        _ => {}
                    }
                } else {
                    out.push(other.as_number()?);
                }
            }
        }
    }
    Ok(out)
}

fn arg_num(args: &[FormulaValue], idx: usize) -> Result<f64, String> {
    let v = args.get(idx).ok_or_else(|| "#VALUE!".to_string())?;
    first_scalar(v).as_number()
}

fn arg_str(args: &[FormulaValue], idx: usize) -> Result<String, String> {
    let v = args.get(idx).ok_or_else(|| "#VALUE!".to_string())?;
    first_scalar(v).as_text_result()
}

fn map_num_1(args: &[FormulaValue], f: impl FnOnce(f64) -> Result<f64, String>) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match arg_num(args, 0).and_then(f) {
        Ok(v) if v.is_finite() => FormulaValue::Number(v),
        Ok(_) => FormulaValue::Error("#NUM!".into()),
        Err(e) => FormulaValue::Error(e),
    }
}

fn map_num_1_val(args: &[FormulaValue], f: impl FnOnce(f64) -> FormulaValue) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match arg_num(args, 0) {
        Ok(v) => f(v),
        Err(e) => FormulaValue::Error(e),
    }
}

fn map_num_2(
    args: &[FormulaValue],
    f: impl FnOnce(f64, f64) -> Result<f64, String>,
) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match (arg_num(args, 0), arg_num(args, 1)) {
        (Ok(a), Ok(b)) => match f(a, b) {
            Ok(v) if v.is_finite() => FormulaValue::Number(v),
            Ok(_) => FormulaValue::Error("#NUM!".into()),
            Err(e) => FormulaValue::Error(e),
        },
        (Err(e), _) | (_, Err(e)) => FormulaValue::Error(e),
    }
}

fn map_str_1(args: &[FormulaValue], f: impl FnOnce(&str) -> FormulaValue) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match arg_str(args, 0) {
        Ok(s) => f(&s),
        Err(e) => FormulaValue::Error(e),
    }
}

fn check_single(args: &[FormulaValue], pred: impl FnOnce(&FormulaValue) -> bool) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    FormulaValue::Bool(pred(first_scalar(&args[0])))
}

// ---------------------------------------------------------------------------
// Special forms & logical
// ---------------------------------------------------------------------------

fn fn_if(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let cond = ctx.eval_ast(&args[0]);
    match first_scalar(&cond).as_bool() {
        Ok(true) => ctx.eval_ast(&args[1]),
        Ok(false) => {
            if args.len() == 3 {
                ctx.eval_ast(&args[2])
            } else {
                FormulaValue::Bool(false)
            }
        }
        Err(e) => FormulaValue::Error(e),
    }
}

fn fn_ifs(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() || !args.len().is_multiple_of(2) {
        return FormulaValue::Error("#VALUE!".into());
    }
    for pair in args.as_chunks::<2>().0 {
        let cond = ctx.eval_ast(&pair[0]);
        match first_scalar(&cond).as_bool() {
            Ok(true) => return ctx.eval_ast(&pair[1]),
            Ok(false) => {}
            Err(e) => return FormulaValue::Error(e),
        }
    }
    FormulaValue::Error("#N/A".into())
}

fn fn_switch(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() < 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let target = ctx.eval_ast(&args[0]);
    if let FormulaValue::Error(e) = first_scalar(&target) {
        return FormulaValue::Error(e.clone());
    }
    let mut i = 1usize;
    while i + 1 < args.len() {
        let candidate = ctx.eval_ast(&args[i]);
        if values_equal(first_scalar(&target), first_scalar(&candidate)) {
            return ctx.eval_ast(&args[i + 1]);
        }
        i += 2;
    }
    if i < args.len() {
        ctx.eval_ast(&args[i])
    } else {
        FormulaValue::Error("#N/A".into())
    }
}

fn fn_iferror(args: &[AstNode], ctx: &mut EvalContext<'_>, na_only: bool) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let val = ctx.eval_ast(&args[0]);
    match &val {
        FormulaValue::Error(e) if !na_only || e == "#N/A" => ctx.eval_ast(&args[1]),
        _ => val,
    }
}

fn fn_and(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut saw = false;
    for a in args {
        let v = ctx.eval_ast(a);
        for cell in flatten_arg(&v) {
            if matches!(cell, FormulaValue::Empty) {
                continue;
            }
            match cell.as_bool() {
                Ok(false) => return FormulaValue::Bool(false),
                Ok(true) => saw = true,
                Err(e) => return FormulaValue::Error(e),
            }
        }
    }
    if saw {
        FormulaValue::Bool(true)
    } else {
        FormulaValue::Error("#VALUE!".into())
    }
}

fn fn_or(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut saw = false;
    for a in args {
        let v = ctx.eval_ast(a);
        for cell in flatten_arg(&v) {
            if matches!(cell, FormulaValue::Empty) {
                continue;
            }
            match cell.as_bool() {
                Ok(true) => return FormulaValue::Bool(true),
                Ok(false) => saw = true,
                Err(e) => return FormulaValue::Error(e),
            }
        }
    }
    if saw {
        FormulaValue::Bool(false)
    } else {
        FormulaValue::Error("#VALUE!".into())
    }
}

fn fn_xor(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut parity = false;
    let mut saw = false;
    for a in args {
        let v = ctx.eval_ast(a);
        for cell in flatten_arg(&v) {
            if matches!(cell, FormulaValue::Empty) {
                continue;
            }
            match cell.as_bool() {
                Ok(b) => {
                    saw = true;
                    parity ^= b;
                }
                Err(e) => return FormulaValue::Error(e),
            }
        }
    }
    if saw {
        FormulaValue::Bool(parity)
    } else {
        FormulaValue::Error("#VALUE!".into())
    }
}

fn fn_let(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut bindings = HashMap::new();
    let pairs = (args.len() - 1) / 2;
    for i in 0..pairs {
        let name = match &args[i * 2] {
            AstNode::Ident(n) => n.clone(),
            AstNode::Cell(c) => format!("{}{}", col_index_to_letters(c.col), c.row + 1),
            _ => return FormulaValue::Error("#VALUE!".into()),
        };
        let val = ctx.eval_with_scope(&args[i * 2 + 1], &bindings);
        bindings.insert(name, val);
    }
    ctx.eval_with_scope(args.last().unwrap(), &bindings)
}

fn fn_lambda(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut params = Vec::new();
    for p in &args[..args.len() - 1] {
        match p {
            AstNode::Ident(n) => params.push(n.clone()),
            AstNode::Cell(c) => {
                params.push(format!("{}{}", col_index_to_letters(c.col), c.row + 1))
            }
            _ => return FormulaValue::Error("#VALUE!".into()),
        }
    }
    FormulaValue::Lambda(FormulaLambda {
        params,
        body: args.last().unwrap().clone(),
        captured: ctx.snapshot_scope(),
    })
}

fn fn_map(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() < 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let lam = match ctx.eval_ast(args.last().unwrap()) {
        FormulaValue::Lambda(l) => l,
        FormulaValue::Error(e) => return FormulaValue::Error(e),
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let matrices: Vec<Vec<Vec<FormulaValue>>> = args[..args.len() - 1]
        .iter()
        .map(|a| to_2d_matrix(&ctx.eval_ast(a)))
        .collect();
    let rows = matrices.iter().map(Vec::len).max().unwrap_or(0);
    let cols = matrices
        .iter()
        .flat_map(|m| m.iter().map(Vec::len))
        .max()
        .unwrap_or(0);
    let mut out = Vec::with_capacity(rows);
    for r in 0..rows {
        let mut row_out = Vec::with_capacity(cols);
        for c in 0..cols {
            let call_args: Vec<FormulaValue> = matrices
                .iter()
                .map(|m| {
                    m.get(r)
                        .and_then(|row| row.get(c))
                        .cloned()
                        .unwrap_or(FormulaValue::Empty)
                })
                .collect();
            row_out.push(ctx.invoke_lambda(&lam, &call_args));
        }
        out.push(row_out);
    }
    FormulaValue::Array(out)
}

fn fn_reduce(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut acc = ctx.eval_ast(&args[0]);
    let arr = ctx.eval_ast(&args[1]);
    let lam = match ctx.eval_ast(&args[2]) {
        FormulaValue::Lambda(l) => l,
        FormulaValue::Error(e) => return FormulaValue::Error(e),
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    for v in flatten_arg(&arr) {
        acc = ctx.invoke_lambda(&lam, &[acc, v]);
    }
    acc
}

fn fn_scan(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut acc = ctx.eval_ast(&args[0]);
    let mat = to_2d_matrix(&ctx.eval_ast(&args[1]));
    let lam = match ctx.eval_ast(&args[2]) {
        FormulaValue::Lambda(l) => l,
        FormulaValue::Error(e) => return FormulaValue::Error(e),
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let mut out = Vec::with_capacity(mat.len());
    for row in mat {
        let mut r_out = Vec::with_capacity(row.len());
        for v in row {
            acc = ctx.invoke_lambda(&lam, &[acc, v]);
            r_out.push(acc.clone());
        }
        out.push(r_out);
    }
    FormulaValue::Array(out)
}

// ---------------------------------------------------------------------------
// Reference & Info AST functions
// ---------------------------------------------------------------------------

fn fn_isformula(args: &[AstNode], ctx: &EvalContext<'_>) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match &args[0] {
        AstNode::Cell(c) => {
            let sheet = c.sheet.as_deref().unwrap_or(ctx.current_sheet);
            FormulaValue::Bool(ctx.engine.is_formula_cell(sheet, c.row, c.col))
        }
        _ => FormulaValue::Bool(false),
    }
}

fn fn_row_col(args: &[AstNode], ctx: &EvalContext<'_>, is_row: bool) -> FormulaValue {
    if args.is_empty() {
        let coord = if is_row {
            ctx.current_coord.1 + 1
        } else {
            ctx.current_coord.2 + 1
        };
        return FormulaValue::Number(coord as f64);
    }
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match &args[0] {
        AstNode::Cell(c) => FormulaValue::Number(if is_row { c.row + 1 } else { c.col + 1 } as f64),
        AstNode::Range(r) => {
            FormulaValue::Number(if is_row { r.r1.min(r.r2) + 1 } else { r.c1.min(r.c2) + 1 } as f64)
        }
        _ => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_rows_cols(args: &[AstNode], ctx: &mut EvalContext<'_>, is_rows: bool) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match &args[0] {
        AstNode::Cell(_) => FormulaValue::Number(1.0),
        AstNode::Range(r) => {
            let n = if is_rows {
                r.r1.abs_diff(r.r2) + 1
            } else {
                r.c1.abs_diff(r.c2) + 1
            };
            FormulaValue::Number(n as f64)
        }
        other => {
            let v = ctx.eval_ast(other);
            match v {
                FormulaValue::Array(rows) => {
                    let n = if is_rows {
                        rows.len()
                    } else {
                        rows.first().map(Vec::len).unwrap_or(0)
                    };
                    FormulaValue::Number(n as f64)
                }
                _ => FormulaValue::Number(1.0),
            }
        }
    }
}

fn fn_offset(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.len() < 3 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (sheet, base_r, base_c, base_h, base_w) = match &args[0] {
        AstNode::Cell(c) => (
            c.sheet.as_deref().unwrap_or(ctx.current_sheet).to_string(),
            c.row as isize,
            c.col as isize,
            1isize,
            1isize,
        ),
        AstNode::Range(r) => (
            r.sheet.as_deref().unwrap_or(ctx.current_sheet).to_string(),
            r.r1.min(r.r2) as isize,
            r.c1.min(r.c2) as isize,
            (r.r1.abs_diff(r.r2) + 1) as isize,
            (r.c1.abs_diff(r.c2) + 1) as isize,
        ),
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let row_off = match ctx.eval_ast(&args[1]).as_number() {
        Ok(n) => n.trunc() as isize,
        Err(e) => return FormulaValue::Error(e),
    };
    let col_off = match ctx.eval_ast(&args[2]).as_number() {
        Ok(n) => n.trunc() as isize,
        Err(e) => return FormulaValue::Error(e),
    };
    let height = if args.len() >= 4 {
        match ctx.eval_ast(&args[3]).as_number() {
            Ok(n) => n.trunc() as isize,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        base_h
    };
    let width = if args.len() == 5 {
        match ctx.eval_ast(&args[4]).as_number() {
            Ok(n) => n.trunc() as isize,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        base_w
    };

    let r0 = base_r + row_off;
    let c0 = base_c + col_off;
    if r0 < 0 || c0 < 0 || height <= 0 || width <= 0 {
        return FormulaValue::Error("#REF!".into());
    }
    if height == 1 && width == 1 {
        return ctx.eval_cell(&(sheet, r0 as usize, c0 as usize));
    }
    let mut rows = Vec::with_capacity(height as usize);
    for dr in 0..height as usize {
        let mut row = Vec::with_capacity(width as usize);
        for dc in 0..width as usize {
            row.push(ctx.eval_cell(&(sheet.clone(), r0 as usize + dr, c0 as usize + dc)));
        }
        rows.push(row);
    }
    FormulaValue::Array(rows)
}

fn fn_indirect(args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match ctx.eval_ast(&args[0]).as_text_result() {
        Ok(t) => t,
        Err(e) => return FormulaValue::Error(e),
    };
    let trimmed = s.trim();
    if let Some((sheet_part, ref_part)) = trimmed.split_once('!') {
        let sheet = sheet_part.trim().trim_matches('\'').to_string();
        return eval_ref_string(&sheet, ref_part, ctx);
    }
    eval_ref_string(ctx.current_sheet, trimmed, ctx)
}

fn eval_ref_string(sheet: &str, ref_str: &str, ctx: &mut EvalContext<'_>) -> FormulaValue {
    let clean = ref_str.replace('$', "");
    if let Some((a, b)) = clean.split_once(':') {
        let Some((r1, c1)) = crate::model::parse_a1(a) else {
            return FormulaValue::Error("#REF!".into());
        };
        let Some((r2, c2)) = crate::model::parse_a1(b) else {
            return FormulaValue::Error("#REF!".into());
        };
        let mut rows = Vec::new();
        for r in r1.min(r2)..=r1.max(r2) {
            let mut row = Vec::new();
            for c in c1.min(c2)..=c1.max(c2) {
                row.push(ctx.eval_cell(&(sheet.to_string(), r, c)));
            }
            rows.push(row);
        }
        FormulaValue::Array(rows)
    } else if let Some((r, c)) = crate::model::parse_a1(&clean) {
        ctx.eval_cell(&(sheet.to_string(), r, c))
    } else {
        FormulaValue::Error("#REF!".into())
    }
}

// ---------------------------------------------------------------------------
// Conditional Aggregations (COUNTIF / SUMIF / AVERAGEIF / *IFS)
// ---------------------------------------------------------------------------

fn matches_criteria(val: &FormulaValue, criteria: &FormulaValue) -> bool {
    let crit_str = match criteria {
        FormulaValue::Empty => return matches!(val, FormulaValue::Empty),
        FormulaValue::Bool(b) => {
            return matches!(val, FormulaValue::Bool(vb) if vb == b);
        }
        FormulaValue::Number(n) => {
            return val.as_number_strict().is_some_and(|vn| (vn - n).abs() < 1e-12);
        }
        FormulaValue::Text(s) => s.trim().to_string(),
        FormulaValue::Error(e) => return matches!(val, FormulaValue::Error(ve) if ve == e),
        _ => return false,
    };

    for (op, rest_opt) in [
        ("<>", crit_str.strip_prefix("<>")),
        ("!=", crit_str.strip_prefix("!=")),
        ("<=", crit_str.strip_prefix("<=")),
        (">=", crit_str.strip_prefix(">=")),
        ("<", crit_str.strip_prefix('<')),
        (">", crit_str.strip_prefix('>')),
        ("=", crit_str.strip_prefix('=')),
    ] {
        if let Some(rest) = rest_opt {
            let target = rest.trim();
            if target.is_empty() && (op == "=" || op == "<>" || op == "!=") {
                let empty = matches!(val, FormulaValue::Empty)
                    || matches!(val, FormulaValue::Text(t) if t.is_empty());
                return if op == "=" { empty } else { !empty };
            }
            if let Ok(tn) = target.parse::<f64>() {
                if let Some(vn) = val.as_number_strict() {
                    return match op {
                        "=" => (vn - tn).abs() < 1e-12,
                        "<>" | "!=" => (vn - tn).abs() >= 1e-12,
                        "<" => vn < tn,
                        "<=" => vn <= tn,
                        ">" => vn > tn,
                        ">=" => vn >= tn,
                        _ => false,
                    };
                } else {
                    return op == "<>" || op == "!=";
                }
            }
            let vs = val.as_text().to_ascii_lowercase();
            let ts = target.to_ascii_lowercase();
            return match op {
                "=" => wildcard_match(&ts, &vs),
                "<>" | "!=" => !wildcard_match(&ts, &vs),
                "<" => vs < ts,
                "<=" => vs <= ts,
                ">" => vs > ts,
                ">=" => vs >= ts,
                _ => false,
            };
        }
    }

    if let Ok(tn) = crit_str.parse::<f64>() {
        if let Some(vn) = val.as_number_strict() {
            return (vn - tn).abs() < 1e-12;
        }
    }
    wildcard_match(
        &crit_str.to_ascii_lowercase(),
        &val.as_text().to_ascii_lowercase(),
    )
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') && !pattern.contains('?') {
        return pattern == text;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        }
        for j in 1..=t.len() {
            if p[i - 1] == '*' {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if p[i - 1] == '?' || p[i - 1] == t[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[p.len()][t.len()]
}

fn fn_single_cond_agg(name: &str, args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    if (name == "COUNTIF" && args.len() != 2)
        || (name != "COUNTIF" && (args.len() < 2 || args.len() > 3))
    {
        return FormulaValue::Error("#VALUE!".into());
    }
    let crit_range = flatten_arg(&ctx.eval_ast(&args[0]));
    let crit_val = ctx.eval_ast(&args[1]);
    let crit = first_scalar(&crit_val);
    let val_range = if args.len() == 3 {
        flatten_arg(&ctx.eval_ast(&args[2]))
    } else {
        crit_range.clone()
    };

    let mut matched_nums = Vec::new();
    let mut count = 0usize;
    for (i, cv) in crit_range.iter().enumerate() {
        if matches_criteria(cv, crit) {
            count += 1;
            if let Some(vv) = val_range.get(i) {
                if let Some(n) = vv.as_number_strict() {
                    matched_nums.push(n);
                }
            }
        }
    }
    match name {
        "COUNTIF" => FormulaValue::Number(count as f64),
        "SUMIF" => FormulaValue::Number(matched_nums.into_iter().sum()),
        "AVERAGEIF" => {
            if matched_nums.is_empty() {
                FormulaValue::Error("#DIV/0!".into())
            } else {
                FormulaValue::Number(matched_nums.iter().sum::<f64>() / matched_nums.len() as f64)
            }
        }
        _ => FormulaValue::Error("#NAME?".into()),
    }
}

fn fn_multi_cond_agg(name: &str, args: &[AstNode], ctx: &mut EvalContext<'_>) -> FormulaValue {
    let (target_vals, pair_start) = if name == "COUNTIFS" {
        if args.is_empty() || !args.len().is_multiple_of(2) {
            return FormulaValue::Error("#VALUE!".into());
        }
        (None, 0)
    } else {
        if args.len() < 3 || args.len().is_multiple_of(2) {
            return FormulaValue::Error("#VALUE!".into());
        }
        (Some(flatten_arg(&ctx.eval_ast(&args[0]))), 1)
    };

    let mut pairs: Vec<(Vec<FormulaValue>, FormulaValue)> = Vec::new();
    for chunk in args[pair_start..].as_chunks::<2>().0 {
        let r = flatten_arg(&ctx.eval_ast(&chunk[0]));
        let c = first_scalar(&ctx.eval_ast(&chunk[1])).clone();
        pairs.push((r, c));
    }

    let len = target_vals
        .as_ref()
        .map(Vec::len)
        .unwrap_or_else(|| pairs.first().map(|p| p.0.len()).unwrap_or(0));

    let mut count = 0usize;
    let mut nums = Vec::new();
    for idx in 0..len {
        let all_match = pairs
            .iter()
            .all(|(r, c)| r.get(idx).is_some_and(|v| matches_criteria(v, c)));
        if all_match {
            count += 1;
            if let Some(tv) = &target_vals {
                if let Some(n) = tv.get(idx).and_then(FormulaValue::as_number_strict) {
                    nums.push(n);
                }
            }
        }
    }

    match name {
        "COUNTIFS" => FormulaValue::Number(count as f64),
        "SUMIFS" => FormulaValue::Number(nums.into_iter().sum()),
        "AVERAGEIFS" => {
            if nums.is_empty() {
                FormulaValue::Error("#DIV/0!".into())
            } else {
                FormulaValue::Number(nums.iter().sum::<f64>() / nums.len() as f64)
            }
        }
        "MAXIFS" => FormulaValue::Number(nums.into_iter().reduce(f64::max).unwrap_or(0.0)),
        "MINIFS" => FormulaValue::Number(nums.into_iter().reduce(f64::min).unwrap_or(0.0)),
        _ => FormulaValue::Error("#NAME?".into()),
    }
}

// ---------------------------------------------------------------------------
// Math & Stats implementations
// ---------------------------------------------------------------------------

enum RoundMode {
    Nearest,
    Up,
    Down,
}

fn fn_round(args: &[FormulaValue], mode: RoundMode) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let n = match arg_num(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let digits = if args.len() == 2 {
        match arg_num(args, 1) {
            Ok(d) => d.trunc() as i32,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        0
    };
    let factor = 10f64.powi(digits);
    let scaled = n * factor;
    let rounded = match mode {
        RoundMode::Nearest => scaled.round(),
        RoundMode::Up => {
            if scaled >= 0.0 {
                scaled.ceil()
            } else {
                scaled.floor()
            }
        }
        RoundMode::Down => scaled.trunc(),
    };
    FormulaValue::Number(rounded / factor)
}

fn fn_ceiling(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let n = match arg_num(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let sig = if args.len() == 2 {
        match arg_num(args, 1) {
            Ok(v) => v,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        1.0
    };
    if sig == 0.0 {
        return FormulaValue::Number(0.0);
    }
    FormulaValue::Number((n / sig).ceil() * sig)
}

fn fn_floor(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let n = match arg_num(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let sig = if args.len() == 2 {
        match arg_num(args, 1) {
            Ok(v) => v,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        1.0
    };
    if sig == 0.0 {
        return FormulaValue::Error("#DIV/0!".into());
    }
    FormulaValue::Number((n / sig).floor() * sig)
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

fn fn_gcd_lcm(args: &[FormulaValue], is_gcd: bool) -> FormulaValue {
    let nums = match collect_numeric_values(args, false) {
        Ok(n) => n,
        Err(e) => return FormulaValue::Error(e),
    };
    if nums.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut ints = Vec::new();
    for n in nums {
        if n < 0.0 {
            return FormulaValue::Error("#NUM!".into());
        }
        ints.push(n.trunc() as u64);
    }
    let mut acc = ints[0];
    for &x in &ints[1..] {
        if is_gcd {
            acc = gcd_u64(acc, x);
        } else if acc == 0 || x == 0 {
            acc = 0;
        } else {
            acc = (acc / gcd_u64(acc, x)).saturating_mul(x);
        }
    }
    FormulaValue::Number(acc as f64)
}

fn fn_variance(args: &[FormulaValue], sample: bool, sqrt: bool) -> FormulaValue {
    let nums = match collect_numeric_values(args, false) {
        Ok(n) => n,
        Err(e) => return FormulaValue::Error(e),
    };
    let min_len = if sample { 2 } else { 1 };
    if nums.len() < min_len {
        return FormulaValue::Error("#DIV/0!".into());
    }
    let mean = nums.iter().sum::<f64>() / nums.len() as f64;
    let ss: f64 = nums.iter().map(|x| (x - mean).powi(2)).sum();
    let denom = if sample {
        (nums.len() - 1) as f64
    } else {
        nums.len() as f64
    };
    let var = ss / denom;
    FormulaValue::Number(if sqrt { var.sqrt() } else { var })
}

fn fn_percentile(args: &[FormulaValue], inclusive: bool) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut nums = match collect_numeric_values(&args[..1], false) {
        Ok(n) => n,
        Err(e) => return FormulaValue::Error(e),
    };
    let k = match arg_num(args, 1) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    if nums.is_empty() || !(0.0..=1.0).contains(&k) {
        return FormulaValue::Error("#NUM!".into());
    }
    if !inclusive && (k <= 0.0 || k >= 1.0) {
        return FormulaValue::Error("#NUM!".into());
    }
    nums.sort_by(f64::total_cmp);
    let pos = if inclusive {
        k * ((nums.len() - 1) as f64)
    } else {
        k * ((nums.len() + 1) as f64) - 1.0
    };
    if pos < 0.0 || pos > (nums.len() - 1) as f64 {
        return FormulaValue::Error("#NUM!".into());
    }
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - (lo as f64);
    FormulaValue::Number(nums[lo] + (nums[hi] - nums[lo]) * frac)
}

fn fn_quartile(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let q = match arg_num(args, 1) {
        Ok(v) => v.trunc(),
        Err(e) => return FormulaValue::Error(e),
    };
    if !(0.0..=4.0).contains(&q) {
        return FormulaValue::Error("#NUM!".into());
    }
    fn_percentile(&[args[0].clone(), FormulaValue::Number(q / 4.0)], true)
}

fn fn_kth_extreme(args: &[FormulaValue], largest: bool) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut nums = match collect_numeric_values(&args[..1], false) {
        Ok(n) => n,
        Err(e) => return FormulaValue::Error(e),
    };
    let k = match arg_num(args, 1) {
        Ok(v) => v.trunc() as isize,
        Err(e) => return FormulaValue::Error(e),
    };
    if k < 1 || (k as usize) > nums.len() {
        return FormulaValue::Error("#NUM!".into());
    }
    nums.sort_by(f64::total_cmp);
    if largest {
        nums.reverse();
    }
    FormulaValue::Number(nums[(k - 1) as usize])
}

fn fn_rank(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let num = match arg_num(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let nums = match collect_numeric_values(&args[1..2], false) {
        Ok(n) => n,
        Err(e) => return FormulaValue::Error(e),
    };
    let ascending = if args.len() == 3 {
        arg_num(args, 2).unwrap_or(0.0) != 0.0
    } else {
        false
    };
    if !nums.iter().any(|x| (*x - num).abs() < 1e-12) {
        return FormulaValue::Error("#N/A".into());
    }
    let rank = nums
        .iter()
        .filter(|&&x| if ascending { x < num } else { x > num })
        .count()
        + 1;
    FormulaValue::Number(rank as f64)
}

fn fn_sumproduct(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let arrays: Vec<Vec<FormulaValue>> = args.iter().map(flatten_arg).collect();
    let len = arrays[0].len();
    if arrays.iter().any(|a| a.len() != len) {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut total = 0.0;
    for i in 0..len {
        let mut prod = 1.0;
        for arr in &arrays {
            match &arr[i] {
                FormulaValue::Error(e) => return FormulaValue::Error(e.clone()),
                FormulaValue::Number(n) => prod *= *n,
                FormulaValue::Bool(b) => prod *= if *b { 1.0 } else { 0.0 },
                _ => prod = 0.0,
            }
        }
        total += prod;
    }
    FormulaValue::Number(total)
}

fn fn_subtotal(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let code = match arg_num(args, 0) {
        Ok(v) => (v.trunc() as i32) % 100,
        Err(e) => return FormulaValue::Error(e),
    };
    let rest = &args[1..];
    match code {
        1 => eval_eager_builtin("AVERAGE", rest),
        2 => eval_eager_builtin("COUNT", rest),
        3 => eval_eager_builtin("COUNTA", rest),
        4 => eval_eager_builtin("MAX", rest),
        5 => eval_eager_builtin("MIN", rest),
        6 => eval_eager_builtin("PRODUCT", rest),
        7 => eval_eager_builtin("STDEV", rest),
        8 => eval_eager_builtin("STDEV.P", rest),
        9 => eval_eager_builtin("SUM", rest),
        10 => eval_eager_builtin("VAR", rest),
        11 => eval_eager_builtin("VAR.P", rest),
        _ => FormulaValue::Error("#VALUE!".into()),
    }
}

enum RegressionMode {
    Correl,
    Slope,
    Intercept,
}

fn fn_correl_slope_intercept(args: &[FormulaValue], mode: RegressionMode) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let ys = flatten_arg(&args[0]);
    let xs = flatten_arg(&args[1]);
    if ys.len() != xs.len() {
        return FormulaValue::Error("#N/A".into());
    }
    let mut pairs = Vec::new();
    for (y, x) in ys.iter().zip(xs.iter()) {
        if let (Some(yn), Some(xn)) = (y.as_number_strict(), x.as_number_strict()) {
            pairs.push((xn, yn));
        }
    }
    if pairs.len() < 2 {
        return FormulaValue::Error("#DIV/0!".into());
    }
    let n = pairs.len() as f64;
    let mx = pairs.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let my = pairs.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let sxx: f64 = pairs.iter().map(|(x, _)| (x - mx).powi(2)).sum();
    let syy: f64 = pairs.iter().map(|(_, y)| (y - my).powi(2)).sum();
    let sxy: f64 = pairs.iter().map(|(x, y)| (x - mx) * (y - my)).sum();
    match mode {
        RegressionMode::Correl => {
            if sxx == 0.0 || syy == 0.0 {
                FormulaValue::Error("#DIV/0!".into())
            } else {
                FormulaValue::Number(sxy / (sxx * syy).sqrt())
            }
        }
        RegressionMode::Slope => {
            if sxx == 0.0 {
                FormulaValue::Error("#DIV/0!".into())
            } else {
                FormulaValue::Number(sxy / sxx)
            }
        }
        RegressionMode::Intercept => {
            if sxx == 0.0 {
                FormulaValue::Error("#DIV/0!".into())
            } else {
                let slope = sxy / sxx;
                FormulaValue::Number(my - slope * mx)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Text functions
// ---------------------------------------------------------------------------

fn fn_textjoin(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let delim = match arg_str(args, 0) {
        Ok(s) => s,
        Err(e) => return FormulaValue::Error(e),
    };
    let ignore_empty = match first_scalar(&args[1]).as_bool() {
        Ok(b) => b,
        Err(e) => return FormulaValue::Error(e),
    };
    let mut parts = Vec::new();
    for a in &args[2..] {
        for v in flatten_arg(a) {
            if let FormulaValue::Error(e) = v {
                return FormulaValue::Error(e);
            }
            let s = v.as_text();
            if ignore_empty && s.is_empty() {
                continue;
            }
            parts.push(s);
        }
    }
    FormulaValue::Text(parts.join(&delim))
}

fn to_proper_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut new_word = true;
    for ch in s.chars() {
        if !ch.is_alphanumeric() {
            out.push(ch);
            new_word = true;
        } else if new_word {
            out.extend(ch.to_uppercase());
            new_word = false;
        } else {
            out.extend(ch.to_lowercase());
        }
    }
    out
}

fn fn_left_right(args: &[FormulaValue], is_left: bool) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let n = if args.len() == 2 {
        match arg_num(args, 1) {
            Ok(v) if v < 0.0 => return FormulaValue::Error("#VALUE!".into()),
            Ok(v) => v.trunc() as usize,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        1
    };
    let chars: Vec<char> = s.chars().collect();
    if is_left {
        FormulaValue::Text(chars.into_iter().take(n).collect())
    } else {
        let skip = chars.len().saturating_sub(n);
        FormulaValue::Text(chars.into_iter().skip(skip).collect())
    }
}

fn fn_mid(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let start = match arg_num(args, 1) {
        Ok(v) if v < 1.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(v) => (v.trunc() as usize) - 1,
        Err(e) => return FormulaValue::Error(e),
    };
    let len = match arg_num(args, 2) {
        Ok(v) if v < 0.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(v) => v.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    FormulaValue::Text(s.chars().skip(start).take(len).collect())
}

fn fn_find_search(args: &[FormulaValue], case_sensitive: bool) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let needle = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let haystack = match arg_str(args, 1) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let start = if args.len() == 3 {
        match arg_num(args, 2) {
            Ok(v) if v < 1.0 => return FormulaValue::Error("#VALUE!".into()),
            Ok(v) => (v.trunc() as usize) - 1,
            Err(e) => return FormulaValue::Error(e),
        }
    } else {
        0
    };
    let h_chars: Vec<char> = haystack.chars().collect();
    if start > h_chars.len() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let sub: String = h_chars[start..].iter().collect();
    let found_byte = if case_sensitive {
        sub.find(&needle)
    } else {
        sub.to_ascii_lowercase()
            .find(&needle.to_ascii_lowercase())
    };
    match found_byte {
        Some(bidx) => {
            let char_off = sub[..bidx].chars().count();
            FormulaValue::Number((start + char_off + 1) as f64)
        }
        None => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_substitute(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let text = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let old = match arg_str(args, 1) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let new_str = match arg_str(args, 2) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    if old.is_empty() {
        return FormulaValue::Text(text);
    }
    if args.len() == 4 {
        let inst = match arg_num(args, 3) {
            Ok(v) if v < 1.0 => return FormulaValue::Error("#VALUE!".into()),
            Ok(v) => v.trunc() as usize,
            Err(e) => return FormulaValue::Error(e),
        };
        let mut out = String::new();
        let mut rest = text.as_str();
        let mut count = 0usize;
        while let Some(pos) = rest.find(&old) {
            count += 1;
            out.push_str(&rest[..pos]);
            if count == inst {
                out.push_str(&new_str);
                out.push_str(&rest[pos + old.len()..]);
                return FormulaValue::Text(out);
            } else {
                out.push_str(&old);
                rest = &rest[pos + old.len()..];
            }
        }
        out.push_str(rest);
        FormulaValue::Text(out)
    } else {
        FormulaValue::Text(text.replace(&old, &new_str))
    }
}

fn fn_replace(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let text = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let start = match arg_num(args, 1) {
        Ok(v) if v < 1.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(v) => (v.trunc() as usize) - 1,
        Err(e) => return FormulaValue::Error(e),
    };
    let num_chars = match arg_num(args, 2) {
        Ok(v) if v < 0.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(v) => v.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    let new_text = match arg_str(args, 3) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let chars: Vec<char> = text.chars().collect();
    let prefix: String = chars.iter().take(start).collect();
    let suffix: String = chars.iter().skip(start + num_chars).collect();
    FormulaValue::Text(format!("{prefix}{new_text}{suffix}"))
}

fn fn_text(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let fmt = match arg_str(args, 1) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    FormulaValue::Text(format_numfmt(first_scalar(&args[0]), &fmt))
}

fn fn_value(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let cleaned = s.trim().replace([',', '$', '¥'], "");
    if let Some(pct) = cleaned.strip_suffix('%') {
        if let Ok(n) = pct.trim().parse::<f64>() {
            return FormulaValue::Number(n / 100.0);
        }
    }
    match cleaned.parse::<f64>() {
        Ok(n) => FormulaValue::Number(n),
        Err(_) => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_fixed(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let n = match arg_num(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let dec = if args.len() >= 2 {
        arg_num(args, 1).unwrap_or(2.0).trunc() as i32
    } else {
        2
    };
    let no_commas = if args.len() == 3 {
        first_scalar(&args[2]).as_bool().unwrap_or(false)
    } else {
        false
    };
    let fmt = if no_commas {
        if dec > 0 {
            format!("0.{}", "0".repeat(dec as usize))
        } else {
            "0".to_string()
        }
    } else if dec > 0 {
        format!("#,##0.{}", "0".repeat(dec as usize))
    } else {
        "#,##0".to_string()
    };
    FormulaValue::Text(format_numfmt(&FormulaValue::Number(n), &fmt))
}

fn fn_rept(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let n = match arg_num(args, 1) {
        Ok(v) if !(0.0..=10_000.0).contains(&v) => return FormulaValue::Error("#VALUE!".into()),
        Ok(v) => v.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    FormulaValue::Text(s.repeat(n))
}

fn fn_split(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let text = match arg_str(args, 0) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let delim = match arg_str(args, 1) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let split_by_each = if args.len() >= 3 {
        first_scalar(&args[2]).as_bool().unwrap_or(true)
    } else {
        true
    };
    let remove_empty = if args.len() == 4 {
        first_scalar(&args[3]).as_bool().unwrap_or(true)
    } else {
        true
    };
    let parts: Vec<FormulaValue> = if split_by_each && !delim.is_empty() {
        let chars: Vec<char> = delim.chars().collect();
        text.split(chars.as_slice())
            .filter(|s| !remove_empty || !s.is_empty())
            .map(|s| FormulaValue::Text(s.to_string()))
            .collect()
    } else if delim.is_empty() {
        vec![FormulaValue::Text(text)]
    } else {
        text.split(&delim)
            .filter(|s| !remove_empty || !s.is_empty())
            .map(|s| FormulaValue::Text(s.to_string()))
            .collect()
    };
    FormulaValue::Array(vec![parts])
}

// ---------------------------------------------------------------------------
// Date & Time functions
// ---------------------------------------------------------------------------

fn fn_date(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(y), Ok(m), Ok(d)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let yi = y.trunc() as i32;
    let mi = m.trunc() as i32;
    let di = d.trunc() as i32;
    let total_months = yi * 12 + (mi - 1);
    let ny = total_months.div_euclid(12);
    let nm = (total_months.rem_euclid(12) + 1) as u32;
    let base = date_to_serial(ny, nm, 1, 0, 0, 0);
    FormulaValue::Number(base + (di - 1) as f64)
}

fn fn_time(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(h), Ok(m), Ok(s)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let frac = ((h * 3600.0 + m * 60.0 + s) / 86_400.0).rem_euclid(1.0);
    FormulaValue::Number(frac)
}

fn coerce_serial(v: &FormulaValue) -> Result<f64, String> {
    match first_scalar(v) {
        FormulaValue::Number(n) => Ok(*n),
        FormulaValue::Text(s) => parse_date_to_serial(s)
            .or_else(|| s.trim().parse::<f64>().ok())
            .ok_or_else(|| "#VALUE!".to_string()),
        FormulaValue::Error(e) => Err(e.clone()),
        _ => Err("#VALUE!".into()),
    }
}

fn fn_days(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    match (coerce_serial(&args[0]), coerce_serial(&args[1])) {
        (Ok(end), Ok(start)) => FormulaValue::Number((end.floor() - start.floor()).trunc()),
        (Err(e), _) | (_, Err(e)) => FormulaValue::Error(e),
    }
}

fn fn_datedif(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(s1), Ok(s2), Ok(unit)) = (
        coerce_serial(&args[0]),
        coerce_serial(&args[1]),
        arg_str(args, 2),
    ) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    if s1 > s2 {
        return FormulaValue::Error("#NUM!".into());
    }
    let (y1, m1, d1, _, _, _) = serial_to_datetime(s1);
    let (y2, m2, d2, _, _, _) = serial_to_datetime(s2);
    match unit.trim().to_ascii_uppercase().as_str() {
        "D" => FormulaValue::Number((s2.floor() - s1.floor()).trunc()),
        "M" => {
            let mut months = (y2 - y1) * 12 + (m2 as i32 - m1 as i32);
            if d2 < d1 {
                months -= 1;
            }
            FormulaValue::Number(months.max(0) as f64)
        }
        "Y" => {
            let mut years = y2 - y1;
            if m2 < m1 || (m2 == m1 && d2 < d1) {
                years -= 1;
            }
            FormulaValue::Number(years.max(0) as f64)
        }
        "YM" => {
            let mut months = (y2 - y1) * 12 + (m2 as i32 - m1 as i32);
            if d2 < d1 {
                months -= 1;
            }
            FormulaValue::Number((months.rem_euclid(12)) as f64)
        }
        _ => FormulaValue::Error("#NUM!".into()),
    }
}

fn fn_edate(args: &[FormulaValue], eomonth: bool) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(s), Ok(months)) = (coerce_serial(&args[0]), arg_num(args, 1)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let (y, m, d, _, _, _) = serial_to_datetime(s);
    let total = y * 12 + (m as i32 - 1) + (months.trunc() as i32);
    let ny = total.div_euclid(12);
    let nm = (total.rem_euclid(12) + 1) as u32;
    let max_d = days_in_month(ny, nm);
    let nd = if eomonth { max_d } else { d.min(max_d) };
    FormulaValue::Number(date_to_serial(ny, nm, nd, 0, 0, 0))
}

fn serial_dow_sun0(serial: f64) -> i64 {
    // 1899-12-30 was Saturday (6); 1899-12-31 was Sunday (0).
    ((serial.floor() as i64) + 6).rem_euclid(7)
}

fn fn_weekday(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match coerce_serial(&args[0]) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let rtype = if args.len() == 2 {
        arg_num(args, 1).unwrap_or(1.0).trunc() as i32
    } else {
        1
    };
    let sun0 = serial_dow_sun0(s); // 0=Sun..6=Sat
    let out = match rtype {
        1 => sun0 + 1,                      // 1=Sun..7=Sat
        2 => (sun0 + 6).rem_euclid(7) + 1,  // 1=Mon..7=Sun
        3 => (sun0 + 6).rem_euclid(7),      // 0=Mon..6=Sun
        _ => return FormulaValue::Error("#NUM!".into()),
    };
    FormulaValue::Number(out as f64)
}

fn fn_weeknum(args: &[FormulaValue], iso: bool) -> FormulaValue {
    if args.is_empty() || (iso && args.len() != 1) || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let s = match coerce_serial(&args[0]) {
        Ok(v) => v,
        Err(e) => return FormulaValue::Error(e),
    };
    let (y, _, _, _, _, _) = serial_to_datetime(s);
    let jan1 = date_to_serial(y, 1, 1, 0, 0, 0);
    let doy = (s.floor() - jan1.floor()) as i64;
    if iso {
        let dow = (serial_dow_sun0(s) + 6).rem_euclid(7) + 1; // 1=Mon..7=Sun
        let week = (doy + 1 - dow + 10) / 7;
        FormulaValue::Number(week.max(1) as f64)
    } else {
        let jan1_dow = serial_dow_sun0(jan1);
        FormulaValue::Number(((doy + jan1_dow) / 7 + 1) as f64)
    }
}

fn fn_workday(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut cur = match coerce_serial(&args[0]) {
        Ok(v) => v.floor(),
        Err(e) => return FormulaValue::Error(e),
    };
    let mut days = match arg_num(args, 1) {
        Ok(v) => v.trunc() as i64,
        Err(e) => return FormulaValue::Error(e),
    };
    let mut holidays: HashSet<i64> = HashSet::new();
    if args.len() == 3 {
        for v in flatten_arg(&args[2]) {
            if let Ok(hs) = coerce_serial(&v) {
                holidays.insert(hs.floor() as i64);
            }
        }
    }
    let step = if days >= 0 { 1.0 } else { -1.0 };
    days = days.abs();
    while days > 0 {
        cur += step;
        let dow = serial_dow_sun0(cur);
        if dow != 0 && dow != 6 && !holidays.contains(&(cur as i64)) {
            days -= 1;
        }
    }
    FormulaValue::Number(cur)
}

fn fn_networkdays(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let start = match coerce_serial(&args[0]) {
        Ok(v) => v.floor() as i64,
        Err(e) => return FormulaValue::Error(e),
    };
    let end = match coerce_serial(&args[1]) {
        Ok(v) => v.floor() as i64,
        Err(e) => return FormulaValue::Error(e),
    };
    let mut holidays: HashSet<i64> = HashSet::new();
    if args.len() == 3 {
        for v in flatten_arg(&args[2]) {
            if let Ok(hs) = coerce_serial(&v) {
                holidays.insert(hs.floor() as i64);
            }
        }
    }
    let sign = if end >= start { 1 } else { -1 };
    let (lo, hi) = (start.min(end), start.max(end));
    let mut count = 0i64;
    for d in lo..=hi {
        let dow = (d + 6).rem_euclid(7);
        if dow != 0 && dow != 6 && !holidays.contains(&d) {
            count += 1;
        }
    }
    FormulaValue::Number((count * sign) as f64)
}

fn fn_yearfrac(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(s1), Ok(s2)) = (coerce_serial(&args[0]), coerce_serial(&args[1])) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let basis = if args.len() == 3 {
        arg_num(args, 2).unwrap_or(0.0).trunc() as i32
    } else {
        0
    };
    let days = (s2 - s1).abs();
    let denom = match basis {
        0 | 4 => 360.0,
        2 => 360.0,
        3 => 365.0,
        _ => 365.25,
    };
    FormulaValue::Number(days / denom)
}

// ---------------------------------------------------------------------------
// Lookup & Reference
// ---------------------------------------------------------------------------

fn values_equal(a: &FormulaValue, b: &FormulaValue) -> bool {
    match (a, b) {
        (FormulaValue::Empty, FormulaValue::Empty) => true,
        (FormulaValue::Number(x), FormulaValue::Number(y)) => (x - y).abs() < 1e-12,
        (FormulaValue::Bool(x), FormulaValue::Bool(y)) => x == y,
        (FormulaValue::Text(x), FormulaValue::Text(y)) => x.eq_ignore_ascii_case(y),
        (FormulaValue::Error(x), FormulaValue::Error(y)) => x == y,
        _ => false,
    }
}

fn fn_vlookup(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let key = first_scalar(&args[0]);
    let table = to_2d_matrix(&args[1]);
    let col_idx = match arg_num(args, 2) {
        Ok(n) if n < 1.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(n) => n.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    let approx = if args.len() == 4 {
        first_scalar(&args[3]).as_bool().unwrap_or(true)
    } else {
        true
    };
    if table.is_empty() || col_idx > table[0].len() {
        return FormulaValue::Error("#REF!".into());
    }
    if !approx {
        for row in &table {
            if row.first().is_some_and(|c| values_equal(c, key)) {
                return row.get(col_idx - 1).cloned().unwrap_or(FormulaValue::Empty);
            }
        }
        return FormulaValue::Error("#N/A".into());
    }
    let mut best: Option<usize> = None;
    for (i, row) in table.iter().enumerate() {
        if let Some(c) = row.first() {
            if c.compare_for_sort(key) != std::cmp::Ordering::Greater {
                best = Some(i);
            }
        }
    }
    match best {
        Some(i) => table[i].get(col_idx - 1).cloned().unwrap_or(FormulaValue::Empty),
        None => FormulaValue::Error("#N/A".into()),
    }
}

fn fn_hlookup(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let key = first_scalar(&args[0]);
    let table = to_2d_matrix(&args[1]);
    let row_idx = match arg_num(args, 2) {
        Ok(n) if n < 1.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(n) => n.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    let approx = if args.len() == 4 {
        first_scalar(&args[3]).as_bool().unwrap_or(true)
    } else {
        true
    };
    if table.is_empty() || row_idx > table.len() {
        return FormulaValue::Error("#REF!".into());
    }
    let header = &table[0];
    if !approx {
        for (c, cell) in header.iter().enumerate() {
            if values_equal(cell, key) {
                return table[row_idx - 1]
                    .get(c)
                    .cloned()
                    .unwrap_or(FormulaValue::Empty);
            }
        }
        return FormulaValue::Error("#N/A".into());
    }
    let mut best: Option<usize> = None;
    for (c, cell) in header.iter().enumerate() {
        if cell.compare_for_sort(key) != std::cmp::Ordering::Greater {
            best = Some(c);
        }
    }
    match best {
        Some(c) => table[row_idx - 1]
            .get(c)
            .cloned()
            .unwrap_or(FormulaValue::Empty),
        None => FormulaValue::Error("#N/A".into()),
    }
}

fn fn_xlookup(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 6 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let key = first_scalar(&args[0]);
    let lookup_arr = flatten_arg(&args[1]);
    let return_mat = to_2d_matrix(&args[2]);
    let if_not_found = args.get(3).cloned();
    let match_mode = args
        .get(4)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n.trunc() as i32)
        .unwrap_or(0);
    let search_mode = args
        .get(5)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n.trunc() as i32)
        .unwrap_or(1);

    let indices: Vec<usize> = if search_mode == -1 {
        (0..lookup_arr.len()).rev().collect()
    } else {
        (0..lookup_arr.len()).collect()
    };

    let mut found: Option<usize> = None;
    for &i in &indices {
        let cell = &lookup_arr[i];
        let matched = if match_mode == 2 {
            wildcard_match(
                &key.as_text().to_ascii_lowercase(),
                &cell.as_text().to_ascii_lowercase(),
            )
        } else {
            values_equal(cell, key)
        };
        if matched {
            found = Some(i);
            break;
        }
    }

    if found.is_none() && (match_mode == -1 || match_mode == 1) {
        let mut best: Option<(usize, &FormulaValue)> = None;
        for (i, cell) in lookup_arr.iter().enumerate() {
            let ord = cell.compare_for_sort(key);
            if match_mode == -1 && ord == std::cmp::Ordering::Less {
                if best.is_none_or(|(_, b)| cell.compare_for_sort(b) == std::cmp::Ordering::Greater) {
                    best = Some((i, cell));
                }
            } else if match_mode == 1
                && ord == std::cmp::Ordering::Greater
                && best.is_none_or(|(_, b)| cell.compare_for_sort(b) == std::cmp::Ordering::Less)
            {
                best = Some((i, cell));
            }
        }
        found = best.map(|(i, _)| i);
    }

    match found {
        Some(idx) => {
            if return_mat.len() == 1 && return_mat[0].len() == lookup_arr.len() {
                return_mat[0].get(idx).cloned().unwrap_or(FormulaValue::Empty)
            } else if return_mat.len() > idx {
                if return_mat[idx].len() == 1 {
                    return_mat[idx][0].clone()
                } else {
                    FormulaValue::Array(vec![return_mat[idx].clone()])
                }
            } else {
                FormulaValue::Error("#REF!".into())
            }
        }
        None => if_not_found.unwrap_or_else(|| FormulaValue::Error("#N/A".into())),
    }
}

fn fn_index(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    let row = match arg_num(args, 1) {
        Ok(n) if n < 0.0 => return FormulaValue::Error("#VALUE!".into()),
        Ok(n) => n.trunc() as usize,
        Err(e) => return FormulaValue::Error(e),
    };
    let col = if args.len() == 3 {
        match arg_num(args, 2) {
            Ok(n) if n < 0.0 => return FormulaValue::Error("#VALUE!".into()),
            Ok(n) => n.trunc() as usize,
            Err(e) => return FormulaValue::Error(e),
        }
    } else if mat.len() == 1 && row > 0 {
        // 1D horizontal array: INDEX(A1:E1, 3)
        return mat[0].get(row - 1).cloned().unwrap_or_else(|| FormulaValue::Error("#REF!".into()));
    } else {
        1
    };

    if row == 0 {
        // Return whole column
        if col == 0 {
            return FormulaValue::Array(mat);
        }
        let col_vec: Vec<Vec<FormulaValue>> = mat
            .iter()
            .map(|r| vec![r.get(col - 1).cloned().unwrap_or(FormulaValue::Empty)])
            .collect();
        return FormulaValue::Array(col_vec);
    }
    if col == 0 {
        return mat
            .get(row - 1)
            .map(|r| FormulaValue::Array(vec![r.clone()]))
            .unwrap_or_else(|| FormulaValue::Error("#REF!".into()));
    }
    mat.get(row - 1)
        .and_then(|r| r.get(col - 1))
        .cloned()
        .unwrap_or_else(|| FormulaValue::Error("#REF!".into()))
}

fn fn_match(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let key = first_scalar(&args[0]);
    let arr = flatten_arg(&args[1]);
    let match_type = if args.len() == 3 {
        arg_num(args, 2).unwrap_or(1.0).trunc() as i32
    } else {
        1
    };
    if match_type == 0 {
        for (i, item) in arr.iter().enumerate() {
            if values_equal(item, key)
                || wildcard_match(
                    &key.as_text().to_ascii_lowercase(),
                    &item.as_text().to_ascii_lowercase(),
                )
            {
                return FormulaValue::Number((i + 1) as f64);
            }
        }
        return FormulaValue::Error("#N/A".into());
    }
    let mut best: Option<usize> = None;
    for (i, item) in arr.iter().enumerate() {
        let ord = item.compare_for_sort(key);
        if (match_type > 0 && ord != std::cmp::Ordering::Greater)
            || (match_type < 0 && ord != std::cmp::Ordering::Less)
        {
            best = Some(i);
        }
    }
    match best {
        Some(i) => FormulaValue::Number((i + 1) as f64),
        None => FormulaValue::Error("#N/A".into()),
    }
}

fn fn_xmatch(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let key = first_scalar(&args[0]);
    let arr = flatten_arg(&args[1]);
    let mode = args
        .get(2)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n.trunc() as i32)
        .unwrap_or(0);
    let search = args
        .get(3)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n.trunc() as i32)
        .unwrap_or(1);

    let indices: Vec<usize> = if search == -1 {
        (0..arr.len()).rev().collect()
    } else {
        (0..arr.len()).collect()
    };
    for &i in &indices {
        if mode == 2 {
            if wildcard_match(
                &key.as_text().to_ascii_lowercase(),
                &arr[i].as_text().to_ascii_lowercase(),
            ) {
                return FormulaValue::Number((i + 1) as f64);
            }
        } else if values_equal(&arr[i], key) {
            return FormulaValue::Number((i + 1) as f64);
        }
    }
    FormulaValue::Error("#N/A".into())
}

fn fn_choose(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let idx = match arg_num(args, 0) {
        Ok(n) => n.trunc() as isize,
        Err(e) => return FormulaValue::Error(e),
    };
    if idx < 1 || (idx as usize) >= args.len() {
        return FormulaValue::Error("#VALUE!".into());
    }
    args[idx as usize].clone()
}

fn fn_address(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let row = match arg_num(args, 0) {
        Ok(n) if n >= 1.0 => n.trunc() as usize,
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let col = match arg_num(args, 1) {
        Ok(n) if n >= 1.0 => n.trunc() as usize,
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let abs = if args.len() >= 3 {
        arg_num(args, 2).unwrap_or(1.0).trunc() as i32
    } else {
        1
    };
    let col_str = col_index_to_letters(col - 1);
    let addr = match abs {
        1 => format!("${col_str}${row}"),
        2 => format!("{col_str}${row}"),
        3 => format!("${col_str}{row}"),
        _ => format!("{col_str}{row}"),
    };
    if args.len() == 5 {
        if let Ok(sheet) = arg_str(args, 4) {
            if !sheet.is_empty() {
                return FormulaValue::Text(format!("{sheet}!{addr}"));
            }
        }
    }
    FormulaValue::Text(addr)
}

fn fn_transpose(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 1 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    if mat.is_empty() {
        return FormulaValue::Array(Vec::new());
    }
    let rows = mat.len();
    let cols = mat.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![vec![FormulaValue::Empty; rows]; cols];
    for (r, row) in mat.iter().enumerate() {
        for (c, val) in row.iter().enumerate() {
            out[c][r] = val.clone();
        }
    }
    FormulaValue::Array(out)
}

// ---------------------------------------------------------------------------
// Financial functions
// ---------------------------------------------------------------------------

fn fn_pmt(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(rate), Ok(nper), Ok(pv)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let fv = args.get(3).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let kind = args.get(4).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    if nper == 0.0 {
        return FormulaValue::Error("#NUM!".into());
    }
    if rate.abs() < 1e-12 {
        return FormulaValue::Number(-(pv + fv) / nper);
    }
    let pvif = (1.0 + rate).powf(nper);
    let mut pmt = rate / (pvif - 1.0) * -(pv * pvif + fv);
    if kind != 0.0 {
        pmt /= 1.0 + rate;
    }
    FormulaValue::Number(pmt)
}

fn fn_pv(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(rate), Ok(nper), Ok(pmt)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let fv = args.get(3).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let kind = args.get(4).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    if rate.abs() < 1e-12 {
        return FormulaValue::Number(-fv - pmt * nper);
    }
    let pvif = (1.0 + rate).powf(nper);
    let adj = if kind != 0.0 { 1.0 + rate } else { 1.0 };
    FormulaValue::Number((-fv - pmt * adj * ((pvif - 1.0) / rate)) / pvif)
}

fn fn_fv(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(rate), Ok(nper), Ok(pmt)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let pv = args.get(3).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let kind = args.get(4).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    if rate.abs() < 1e-12 {
        return FormulaValue::Number(-pv - pmt * nper);
    }
    let pvif = (1.0 + rate).powf(nper);
    let adj = if kind != 0.0 { 1.0 + rate } else { 1.0 };
    FormulaValue::Number(-pv * pvif - pmt * adj * ((pvif - 1.0) / rate))
}

fn fn_npv(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let rate = match arg_num(args, 0) {
        Ok(r) => r,
        Err(e) => return FormulaValue::Error(e),
    };
    let flows = match collect_numeric_values(&args[1..], false) {
        Ok(f) => f,
        Err(e) => return FormulaValue::Error(e),
    };
    let mut sum = 0.0;
    for (i, cf) in flows.iter().enumerate() {
        sum += cf / (1.0 + rate).powi((i + 1) as i32);
    }
    FormulaValue::Number(sum)
}

fn fn_irr(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let flows = match collect_numeric_values(&args[..1], false) {
        Ok(f) => f,
        Err(e) => return FormulaValue::Error(e),
    };
    if flows.is_empty() {
        return FormulaValue::Error("#NUM!".into());
    }
    let mut rate = args
        .get(1)
        .and_then(|v| first_scalar(v).as_number_strict())
        .unwrap_or(0.1);
    for _ in 0..100 {
        let mut npv = 0.0;
        let mut dnpv = 0.0;
        for (t, &cf) in flows.iter().enumerate() {
            let denom = (1.0 + rate).powi(t as i32);
            if denom.abs() < 1e-18 {
                return FormulaValue::Error("#NUM!".into());
            }
            npv += cf / denom;
            if t > 0 {
                dnpv -= (t as f64) * cf / (1.0 + rate).powi((t + 1) as i32);
            }
        }
        if npv.abs() < 1e-9 {
            return FormulaValue::Number(rate);
        }
        if dnpv.abs() < 1e-18 {
            return FormulaValue::Error("#NUM!".into());
        }
        rate -= npv / dnpv;
        if !rate.is_finite() {
            return FormulaValue::Error("#NUM!".into());
        }
    }
    FormulaValue::Error("#NUM!".into())
}

fn fn_nper(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(rate), Ok(pmt), Ok(pv)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let fv = args.get(3).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let kind = args.get(4).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    if rate.abs() < 1e-12 {
        if pmt == 0.0 {
            return FormulaValue::Error("#DIV/0!".into());
        }
        return FormulaValue::Number(-(pv + fv) / pmt);
    }
    let adj = if kind != 0.0 { 1.0 + rate } else { 1.0 };
    let num = pmt * adj - fv * rate;
    let den = pv * rate + pmt * adj;
    if num / den <= 0.0 {
        return FormulaValue::Error("#NUM!".into());
    }
    FormulaValue::Number((num / den).ln() / (1.0 + rate).ln())
}

fn fn_rate(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 3 || args.len() > 6 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(nper), Ok(pmt), Ok(pv)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let fv = args.get(3).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let kind = args.get(4).and_then(|v| first_scalar(v).as_number_strict()).unwrap_or(0.0);
    let mut r = args
        .get(5)
        .and_then(|v| first_scalar(v).as_number_strict())
        .unwrap_or(0.1);
    for _ in 0..100 {
        let y = if r.abs() < 1e-12 {
            pv + pmt * nper + fv
        } else {
            let f = (1.0 + r).powf(nper);
            let adj = if kind != 0.0 { 1.0 + r } else { 1.0 };
            pv * f + pmt * adj * ((f - 1.0) / r) + fv
        };
        if y.abs() < 1e-9 {
            return FormulaValue::Number(r);
        }
        let dr = 1e-6;
        let r2 = r + dr;
        let f2 = (1.0 + r2).powf(nper);
        let adj2 = if kind != 0.0 { 1.0 + r2 } else { 1.0 };
        let y2 = pv * f2 + pmt * adj2 * ((f2 - 1.0) / r2) + fv;
        let dy = (y2 - y) / dr;
        if dy.abs() < 1e-18 {
            return FormulaValue::Error("#NUM!".into());
        }
        r -= y / dy;
    }
    FormulaValue::Error("#NUM!".into())
}

fn fn_sln(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(cost), Ok(salvage), Ok(life)) = (arg_num(args, 0), arg_num(args, 1), arg_num(args, 2))
    else {
        return FormulaValue::Error("#VALUE!".into());
    };
    if life == 0.0 {
        FormulaValue::Error("#DIV/0!".into())
    } else {
        FormulaValue::Number((cost - salvage) / life)
    }
}

fn fn_db(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 4 || args.len() > 5 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(cost), Ok(salvage), Ok(life), Ok(period)) = (
        arg_num(args, 0),
        arg_num(args, 1),
        arg_num(args, 2),
        arg_num(args, 3),
    ) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    let month = args
        .get(4)
        .and_then(|v| first_scalar(v).as_number_strict())
        .unwrap_or(12.0);
    if cost <= 0.0 || life <= 0.0 || period < 1.0 {
        return FormulaValue::Error("#NUM!".into());
    }
    let rate = (1.0 - (salvage / cost).powf(1.0 / life)).max(0.0);
    let rate = (rate * 1000.0).round() / 1000.0;
    let mut total_dep = 0.0;
    let p = period.trunc() as usize;
    let mut cur = 0.0;
    for i in 1..=p {
        cur = if i == 1 {
            cost * rate * month / 12.0
        } else if (i as f64) > life {
            (cost - total_dep) * rate * (12.0 - month) / 12.0
        } else {
            (cost - total_dep) * rate
        };
        total_dep += cur;
    }
    FormulaValue::Number(cur)
}

// ---------------------------------------------------------------------------
// Dynamic arrays, Regex, QUERY
// ---------------------------------------------------------------------------

fn fn_filter(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    let conds = flatten_arg(&args[1]);
    if mat.len() != conds.len() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut out = Vec::new();
    for (row, cond) in mat.into_iter().zip(conds) {
        if cond.as_bool().unwrap_or(false) {
            out.push(row);
        }
    }
    if out.is_empty() {
        args.get(2)
            .cloned()
            .unwrap_or_else(|| FormulaValue::Error("#CALC!".into()))
    } else {
        FormulaValue::Array(out)
    }
}

fn fn_sort(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mut mat = to_2d_matrix(&args[0]);
    let sort_idx = args
        .get(1)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| (n.trunc() as usize).max(1) - 1)
        .unwrap_or(0);
    let asc = args
        .get(2)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n >= 0.0)
        .unwrap_or(true);
    mat.sort_by(|a, b| {
        let va = a.get(sort_idx).unwrap_or(&FormulaValue::Empty);
        let vb = b.get(sort_idx).unwrap_or(&FormulaValue::Empty);
        let ord = va.compare_for_sort(vb);
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
    FormulaValue::Array(mat)
}

fn fn_sortby(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    let by = flatten_arg(&args[1]);
    if mat.len() != by.len() {
        return FormulaValue::Error("#VALUE!".into());
    }
    let asc = args
        .get(2)
        .and_then(|v| first_scalar(v).as_number_strict())
        .map(|n| n >= 0.0)
        .unwrap_or(true);
    let mut paired: Vec<(usize, FormulaValue)> = by.into_iter().enumerate().collect();
    paired.sort_by(|(_, a), (_, b)| {
        let ord = a.compare_for_sort(b);
        if asc {
            ord
        } else {
            ord.reverse()
        }
    });
    let out = paired.into_iter().map(|(i, _)| mat[i].clone()).collect();
    FormulaValue::Array(out)
}

fn fn_unique(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    let mut seen: Vec<Vec<FormulaValue>> = Vec::new();
    for row in mat {
        let exists = seen.iter().any(|existing| {
            existing.len() == row.len()
                && existing
                    .iter()
                    .zip(row.iter())
                    .all(|(a, b)| values_equal(a, b))
        });
        if !exists {
            seen.push(row);
        }
    }
    FormulaValue::Array(seen)
}

fn fn_sequence(args: &[FormulaValue]) -> FormulaValue {
    if args.is_empty() || args.len() > 4 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let rows = match arg_num(args, 0) {
        Ok(n) if n >= 1.0 => n.trunc() as usize,
        _ => return FormulaValue::Error("#VALUE!".into()),
    };
    let cols = if args.len() >= 2 {
        arg_num(args, 1).unwrap_or(1.0).trunc().max(1.0) as usize
    } else {
        1
    };
    let start = if args.len() >= 3 {
        arg_num(args, 2).unwrap_or(1.0)
    } else {
        1.0
    };
    let step = if args.len() == 4 {
        arg_num(args, 3).unwrap_or(1.0)
    } else {
        1.0
    };
    let mut cur = start;
    let mut out = Vec::with_capacity(rows);
    for _ in 0..rows {
        let mut r = Vec::with_capacity(cols);
        for _ in 0..cols {
            r.push(FormulaValue::Number(cur));
            cur += step;
        }
        out.push(r);
    }
    FormulaValue::Array(out)
}

fn fn_flatten(args: &[FormulaValue]) -> FormulaValue {
    let mut out = Vec::new();
    for a in args {
        for v in flatten_arg(a) {
            out.push(vec![v]);
        }
    }
    FormulaValue::Array(out)
}

fn fn_regex_match(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(text), Ok(pat)) = (arg_str(args, 0), arg_str(args, 1)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    match RegexBuilder::new(&pat).size_limit(1 << 20).build() {
        Ok(re) => FormulaValue::Bool(re.is_match(&text)),
        Err(_) => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_regex_replace(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(text), Ok(pat), Ok(repl)) = (arg_str(args, 0), arg_str(args, 1), arg_str(args, 2))
    else {
        return FormulaValue::Error("#VALUE!".into());
    };
    match RegexBuilder::new(&pat).size_limit(1 << 20).build() {
        Ok(re) => FormulaValue::Text(re.replace_all(&text, repl.as_str()).into_owned()),
        Err(_) => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_regex_extract(args: &[FormulaValue]) -> FormulaValue {
    if args.len() != 2 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let (Ok(text), Ok(pat)) = (arg_str(args, 0), arg_str(args, 1)) else {
        return FormulaValue::Error("#VALUE!".into());
    };
    match RegexBuilder::new(&pat).size_limit(1 << 20).build() {
        Ok(re) => match re.captures(&text) {
            Some(caps) => {
                let val = caps.get(1).or_else(|| caps.get(0)).map(|m| m.as_str()).unwrap_or("");
                FormulaValue::Text(val.to_string())
            }
            None => FormulaValue::Error("#N/A".into()),
        },
        Err(_) => FormulaValue::Error("#VALUE!".into()),
    }
}

fn fn_query(args: &[FormulaValue]) -> FormulaValue {
    if args.len() < 2 || args.len() > 3 {
        return FormulaValue::Error("#VALUE!".into());
    }
    let mat = to_2d_matrix(&args[0]);
    let sql = match arg_str(args, 1) {
        Ok(s) => s,
        Err(e) => return FormulaValue::Error(e),
    };
    let headers = if args.len() == 3 {
        arg_num(args, 2).unwrap_or(1.0).max(0.0).trunc() as usize
    } else {
        1
    };
    match eval_query_sql(&mat, &sql, headers) {
        Ok(v) => v,
        Err(e) => FormulaValue::Error(e),
    }
}

// Keep CellKey import used for future expansion / type consistency
#[allow(dead_code)]
fn _keep_cell_key(_: CellKey) {}
