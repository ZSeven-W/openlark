//! Conservative, extractive disagreement checks. A match requires the same
//! field or the same subject, relation and scope around an explicit change.
use super::{Conflict, Evidence};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, PartialEq)]
struct Claim {
    key: String,
    value: String,
}

fn claim(text: &str) -> Option<Claim> {
    static UNCERTAIN: OnceLock<Regex> = OnceLock::new();
    static POLICY: OnceLock<Regex> = OnceLock::new();
    let s = text
        .trim_matches(|c: char| c.is_whitespace() || "-*#。.！!".contains(c))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if s.is_empty() || s.contains("://") || s.contains(['?', '？']) || UNCERTAIN.get_or_init(|| Regex::new(
        r"(?:是否|或许|可能|如果|假如|建议|暂定|计划中|尚未确定|不一定|未必|不禁止|不反对|不代表|\b(?:if|maybe|might|could|possibly|proposed|perhaps|unless|whether|tbd|either|or)\b)"
    ).unwrap()).is_match(&s) {
        return None;
    }

    // A clock time (09:30) or a qualified code name is not a field separator.
    if let Some((lhs, rhs)) = s.split_once([':', '：', '=']) {
        let key = lhs.trim();
        let value = rhs.trim();
        if key.is_empty() || value.is_empty() || value.starts_with([':', '=']) {
            return None;
        }
        if !(key.ends_with(|c: char| c.is_ascii_digit())
            && value.starts_with(|c: char| c.is_ascii_digit()))
            && key.chars().count() <= 64
            && key.chars().any(char::is_alphabetic)
        {
            return Some(Claim {
                key: key.to_owned(),
                value: value.replace(' ', ""),
            });
        }
    }
    // A quantity can occur inside a policy, as in "审核需要 5 天".
    // Compare that measurement while retaining the policy words as scope.
    if let Some(c) = measurement(&s) {
        return Some(c);
    }
    let policy = POLICY.get_or_init(|| Regex::new(concat!(
        r"(?P<deny>不允许|不能|不可以|不可|禁止|不得|不支持|不需要|无需|未启用|已禁用|不通过|未通过|未完成|未批准|不开放|未开放|不包含|不提供|",
        r"\b(?:cannot|can't|can not|may not|must not|are not allowed to|is not allowed to|is prohibited from|are prohibited from|is disabled|is not enabled|is not approved|is rejected|does not support|do not support)\b)",
        r"|(?P<allow>允许|可以|支持|需要|已启用|已通过|已完成|已批准|已开放|包含|提供|",
        r"\b(?:can|may|is allowed to|are allowed to|is enabled|is approved|supports|support)\b)"
    )).unwrap());
    if let Some(m) = policy.captures(&s) {
        let span = m.get(0)?;
        let left = s[..span.start()].trim();
        let right = s[span.end()..].trim();
        if policy.is_match(right) || left.ends_with(['非', '未', '不']) || left.ends_with(" not")
        {
            return None;
        }
        let verb =
            match span.as_str() {
                "支持" | "不支持" | "supports" | "support" | "does not support"
                | "do not support" => "support",
                "需要" | "不需要" | "无需" => "需要",
                "已禁用" | "未启用" | "已启用" | "is enabled" | "is disabled"
                | "is not enabled" => "enabled",
                "未通过" | "不通过" | "已通过" => "通过",
                "未完成" | "已完成" => "完成",
                "未批准" | "已批准" | "is approved" | "is rejected" | "is not approved" => {
                    "approved"
                }
                "已开放" | "未开放" | "不开放" => "开放",
                "包含" | "不包含" => "包含",
                "提供" | "不提供" => "提供",
                _ => "许可",
            };
        if left.is_empty() && right.is_empty() {
            return None;
        }
        let key = if right.is_empty() {
            format!("{left} · {verb}")
        } else {
            format!("{left} · {verb} · {right}")
        };
        return Some(Claim {
            key: key.trim_start_matches(" · ").to_owned(),
            value: if m.name("deny").is_some() { "−" } else { "+" }.into(),
        });
    }

    None
}

fn measurement(s: &str) -> Option<Claim> {
    static MEASURE: OnceLock<Regex> = OnceLock::new();
    // Keep units and surrounding words in the comparison key. A 2-day target
    // and a 48-hour target, for example, cannot be called contradictory here.
    let measure = MEASURE.get_or_init(|| Regex::new(concat!(
        r"(?P<date>\d{4}[-/]\d{1,2}[-/]\d{1,2}|(?:\d{4}年)?\d{1,2}月\d{1,2}[日号]|\d{1,2}:\d{2}|",
        r"(?:星期|周)[一二三四五六日天]|\b(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday)\b)",
        r"|(?P<number>\d+(?:\.\d+)?) *(?P<unit>万元|亿元|万|亿|元|人|项|个月|个|天|周|小时|分钟|毫秒|秒|次|份|台|条|%|％|",
        r"(?:days?|weeks?|months?|hours?|minutes?|seconds?|ms|gb|mb|kb|users?|seats?|items?|usd|rmb|dollars?)\b)"
    )).unwrap());
    let caps = measure.captures(s)?;
    let span = caps.get(0)?;
    let left = s[..span.start()].trim();
    let right = s[span.end()..].trim();
    if !left.chars().chain(right.chars()).any(char::is_alphabetic)
        || left.ends_with(['-', '.', ',', '/'])
        || measure.is_match(right)
        || s[..span.start()].ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let value = if let Some(number) = caps.name("number") {
        let value = number.as_str().parse::<f64>().ok()?;
        if !value.is_finite() {
            return None;
        }
        value.to_string()
    } else {
        let raw = caps.name("date")?.as_str();
        raw.replace(['年', '月', '/'], "-")
            .trim_end_matches(['日', '号'])
            .split(['-', ':'])
            .map(|v| {
                v.parse::<u32>()
                    .map_or_else(|_| v.to_owned(), |n| n.to_string())
            })
            .collect::<Vec<_>>()
            .join(if raw.contains(':') { ":" } else { "-" })
    };
    let unit = caps
        .name("unit")
        .map_or("", |u| u.as_str())
        .replace('％', "%");
    let key = format!("{left} …{unit} {right}").trim().to_owned();
    Some(Claim { key, value })
}

pub(super) fn conflicts(hits: &[Evidence]) -> Vec<Conflict> {
    let claims = hits.iter().map(|e| claim(&e.snippet)).collect::<Vec<_>>();
    let mut out = vec![];
    for (i, current) in claims.iter().enumerate() {
        let Some(c) = current else { continue };
        let h = &hits[i];
        if let Some(other) = (0..i).find(|&j| {
            let previous = &hits[j];
            (previous.doc_id != h.doc_id || previous.title != h.title)
                && claims[j]
                    .as_ref()
                    .is_some_and(|v| v.key == c.key && v.value != c.value)
        }) {
            out.push(Conflict {
                key: c.key.clone(),
                left: other,
                right: i,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn differs(a: &str, b: &str) -> bool {
        let hit = |doc_id, text: &str| Evidence {
            doc_id,
            snippet: text.into(),
            ..Default::default()
        };
        !conflicts(&[hit(1, a), hit(2, b)]).is_empty()
    }

    #[test]
    fn aligned_policies_times_and_measures_preserve_original_hit_indices() {
        for (a, b) in [
            (
                "验收门槛：3 项检查全部通过。",
                "验收门槛：2 项检查全部通过。",
            ),
            ("访客可以编辑文档。", "访客不得编辑文档。"),
            ("访客允许下载附件。", "访客不允许下载附件。"),
            ("文件支持离线保存。", "文件不支持离线保存。"),
            (
                "Guests can edit documents.",
                "Guests cannot edit documents.",
            ),
            ("The release is approved.", "The release is not approved."),
            (
                "迁移截止日期为2026年5月2日。",
                "迁移截止日期为2026年5月10日。",
            ),
            ("上线时间为周三。", "上线时间为周五。"),
            ("Review is due on Monday.", "Review is due on Tuesday."),
            ("备份保留 30 天。", "备份保留 60 天。"),
            ("审核需要 5 天。", "审核需要 3 天。"),
            ("项目预算为 5 万元。", "项目预算为 3 万元。"),
            ("Approval takes 4 days.", "Approval takes 5 days."),
            ("评审会定在 09:30。", "评审会定在 10:30。"),
        ] {
            assert!(differs(a, b), "{a} / {b}");
            assert!(differs(b, a), "{b} / {a}");
        }
    }

    #[test]
    fn changed_scope_units_uncertainty_and_equivalent_values_are_not_disagreements() {
        for (a, b) in [
            ("访客可以编辑文档。", "管理员不能编辑文档。"),
            ("访客可以编辑文档。", "访客不能导出附件。"),
            ("访客可以编辑文档。", "访客允许编辑文档。"),
            ("访客可以编辑文档吗？", "访客不可以编辑文档。"),
            ("访客不可以编辑文档。", "访客禁止编辑文档。"),
            ("访客不一定可以编辑文档。", "访客不能编辑文档。"),
            ("Retention lasts 48 hours.", "Retention lasts 2 days."),
            ("截止时间为 09:30", "截止时间为 9:30"),
            ("完成时间为2026年05月01日", "完成时间为2026-5-1"),
            ("额度为 3.0 GB", "额度为3 GB"),
            ("版本 v2.0", "版本 v3.0"),
            ("验收门槛：3 项检查", "验收门槛：3项检查。"),
            ("https://example.org", "https://example.net"),
        ] {
            assert!(!differs(a, b), "{a} / {b}");
        }
        let a = Evidence {
            doc_id: 1,
            snippet: "访客可以下载".into(),
            ..Default::default()
        };
        let b = Evidence {
            snippet: "访客不能下载".into(),
            ..a.clone()
        };
        assert!(conflicts(&[a, b]).is_empty());
    }
}
