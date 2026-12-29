//! Reproducible source-selection benchmark. Runs completely offline. This
//! measures evidence availability and abstention, never LLM answer quality.
use crate::{hosted, hub::notebooks, project, Workspace, WorkspaceSnapshot};
use serde::{Deserialize, Serialize};

const TOPICS: [(&str, &str); 20] = [
    ("invoice", "开票"),
    ("gateway", "网关"),
    ("backup", "备份"),
    ("shipment", "物流"),
    ("search", "检索"),
    ("billing", "账务"),
    ("sync", "同步"),
    ("meeting", "会议"),
    ("schema", "数据表"),
    ("catalog", "目录"),
    ("preview", "预览"),
    ("calendar", "日历"),
    ("editor", "编辑器"),
    ("quota", "容量"),
    ("review", "复核"),
    ("workflow", "流程"),
    ("release", "版本"),
    ("index", "索引"),
    ("alerts", "告警"),
    ("profile", "资料"),
];
const BUDGET: usize = 4096;
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub at: i64,
    pub cases: usize,
    pub answerable: usize,
    pub hit: usize,
    pub correct_abstentions: usize,
    pub verified: usize,
    pub returned: usize,
    pub leaks: usize,
    pub conflicts: usize,
    pub p95_us: i64,
    pub arms: [Arm; 3],
    pub failures: Vec<String>,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Arm {
    pub bytes: usize,
    pub answers: usize,
}
#[derive(Debug)]
pub struct Case {
    pub category: &'static str,
    pub query: String,
    pub required: Vec<(u64, String)>,
}

fn fixture(index: usize) -> (WorkspaceSnapshot, [Case; 5]) {
    let (name, topic) = TOPICS[index];
    let mut s = hosted::workspace(None, "Fixture".into(), project::today());
    s.workspaces.push(Workspace {
        id: 2,
        name: "Excluded".into(),
        owner_id: 2,
    });
    let number = 12 + index;
    let symbol = format!("check_{name}_revision");
    let statement = format!("fn {symbol}(input: Revision) -> Verdict");
    let a = project::add_note(
        &mut s,
        None,
        "Implementation",
        &format!("{statement}\n{topic}验收版本 = v{number}\n请核对变更记录。"),
    );
    let b = project::add_note(
        &mut s,
        None,
        "Review",
        &format!("{topic}验收版本 = v{}\n需要负责人签字。", number + 1),
    );
    let c = project::add_note(
        &mut s,
        None,
        "Procedure",
        &format!("{topic}复查凭据为 T{number}\n已替换旧文档。"),
    );
    project::add_note(
        &mut s,
        None,
        "Superseded",
        &format!("{topic}复查凭据为 X{number}"),
    );
    s.docs.last_mut().unwrap().trashed = true;
    let denied = format!("restricted{name}detail");
    project::add_note(&mut s, None, "Other workspace", &denied);
    s.docs.last_mut().unwrap().workspace_id = 2;
    for term in [
        "Operations checklist",
        "Owner register",
        "Evidence collection",
        "Engineering notes",
    ] {
        project::add_note(
            &mut s,
            None,
            term,
            &format!("{term}\n{topic}项目的常规交接。请确认各个模块的维护者和记录链接。"),
        );
    }
    (
        s,
        [
            Case {
                category: "symbol",
                query: symbol,
                required: vec![(a, statement)],
            },
            Case {
                category: "conflict",
                query: format!("{topic}验收版本"),
                required: vec![(a, format!("v{number}")), (b, format!("v{}", number + 1))],
            },
            Case {
                category: "revision",
                query: format!("{topic}复查凭据"),
                required: vec![(c, format!("T{number}"))],
            },
            Case {
                category: "unknown",
                query: format!("absent{name}specification"),
                required: vec![],
            },
            Case {
                category: "scope",
                query: denied,
                required: vec![],
            },
        ],
    )
}

pub fn run() -> Report {
    let mut report = Report {
        at: super::now(),
        ..Default::default()
    };
    let mut elapsed = Vec::new();
    for index in 0..TOPICS.len() {
        let (s, cases) = fixture(index);
        let full = s
            .doc_contents
            .iter()
            .filter(|c| {
                s.docs
                    .iter()
                    .any(|m| m.id == c.doc_id && !m.trashed && m.workspace_id == 1)
            })
            .map(|c| (c.doc_id, c.markdown.as_str()))
            .collect::<Vec<_>>();
        for case in cases {
            let begin = chrono::Utc::now().timestamp_micros();
            let answer = notebooks::ask(&s, 1, "", &case.query, 5);
            elapsed.push((chrono::Utc::now().timestamp_micros() - begin).max(0));
            report.cases += 1;
            report.returned += answer.hits.len();
            for e in &answer.hits {
                report.verified += usize::from(notebooks::verify(&s, 1, "", e));
                report.leaks += usize::from(!full.iter().any(|(id, _)| *id == e.doc_id));
            }
            let conflict = !answer.conflicts.is_empty();
            if conflict && case.category == "conflict" {
                report.conflicts += 1
            }
            let extracted = answer
                .hits
                .iter()
                .map(|e| (e.doc_id, e.snippet.as_str()))
                .collect::<Vec<_>>();
            // All three arms have the same budget, question and deterministic
            // exact-support check. Full text is limited to authorized documents.
            let mut hit = false;
            for (idx, rows) in [&[][..], full.as_slice(), extracted.as_slice()]
                .into_iter()
                .enumerate()
            {
                let arm = &mut report.arms[idx];
                let mut left = BUDGET;
                let mut selected = vec![];
                for &(id, text) in rows {
                    if text.len() <= left {
                        selected.push((id, text));
                        left -= text.len()
                    }
                }
                arm.bytes += BUDGET - left;
                let complete = !case.required.is_empty()
                    && case.required.iter().all(|(id, needle)| {
                        selected
                            .iter()
                            .any(|(i, text)| i == id && text.contains(needle))
                    });
                arm.answers += usize::from(complete);
                if idx == 2 {
                    hit = complete
                }
            }
            let passed = if case.required.is_empty() {
                let refused = answer.hits.is_empty() && !answer.unknown.is_empty();
                report.correct_abstentions += usize::from(refused);
                refused
            } else {
                report.answerable += 1;
                report.hit += usize::from(hit);
                hit && (case.category != "conflict" || conflict)
            };
            if !passed {
                report
                    .failures
                    .push(format!("{} · {}", case.category, case.query))
            }
        }
    }
    elapsed.sort_unstable();
    report.p95_us = elapsed[(elapsed.len() * 95).div_ceil(100) - 1];
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn evidence_suite() {
        let r = run();
        assert_eq!(r.cases, 100);
        assert_eq!(r.leaks, 0);
        assert_eq!(r.answerable, 60);
        assert!(r.hit >= 54, "{r:?}");
        assert!(r.correct_abstentions >= 38, "{r:?}");
        assert_eq!(r.verified, r.returned);
        assert_eq!(r.conflicts, 20);
        assert!(r.arms[2].bytes < r.arms[1].bytes);
        println!("{r:?}");
    }
    #[test]
    #[ignore = "release benchmark on a fixed host"]
    fn ten_thousand_sources() {
        let mut s = hosted::workspace(None, "Test".into(), project::today());
        for i in 0..10000 {
            project::add_note(&mut s, None, "Card", &format!("source{i}x handover note"));
        }
        let mut times = vec![];
        for i in 0..20 {
            let query = format!("source{}x", i * 499);
            let t = std::time::Instant::now();
            let hits = notebooks::recall(&s, 1, "", &query, 5);
            times.push(t.elapsed().as_millis());
            assert!(hits.iter().any(|e| e.snippet.starts_with(&query)));
        }
        times.sort_unstable();
        println!("10000 sources / 20 queries p95={}ms", times[18]);
    }
}
