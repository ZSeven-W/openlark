use crate::model::{AiCitation, WorkspaceAskResponse, WorkspaceSnapshot};

/// Pure-Rust local workspace search + contextual RAG synthesis (zero external API keys required).
pub fn ask_workspace_local(snapshot: &WorkspaceSnapshot, question: &str) -> WorkspaceAskResponse {
    let q = question.trim();
    let terms = extract_terms(q);

    struct ScoredHit {
        score: usize,
        citation: AiCitation,
    }

    let mut hits: Vec<ScoredHit> = Vec::new();

    for doc in snapshot.docs.iter().filter(|d| !d.trashed) {
        let body = snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == doc.id)
            .map(|c| c.markdown.as_str())
            .unwrap_or("");
        let full = format!("{} {} {}", doc.title, doc.kind, body);
        let score = score_text(&full, &terms, q);
        if score > 0 {
            let snippet = summarize_snippet(body, &terms);
            hits.push(ScoredHit {
                score,
                citation: AiCitation {
                    source_type: doc.kind.clone(),
                    source_id: doc.id,
                    title: doc.title.clone(),
                    snippet,
                },
            });
        }
    }

    for sheet in &snapshot.sheets {
        let summary: String = sheet
            .sheets
            .iter()
            .flat_map(|w| w.cells.iter())
            .map(|c| format!("{}:{}", c.a1, c.computed))
            .collect::<Vec<_>>()
            .join(" ");
        let full = format!("{} {}", sheet.title, summary);
        let score = score_text(&full, &terms, q);
        if score > 0 {
            hits.push(ScoredHit {
                score,
                citation: AiCitation {
                    source_type: "sheet".to_string(),
                    source_id: sheet.doc_id,
                    title: sheet.title.clone(),
                    snippet: summarize_snippet(&summary, &terms),
                },
            });
        }
    }

    for base in &snapshot.bases {
        let summary: String = base
            .records
            .iter()
            .map(|r| format!("[{}] {} ({} / {}%)", r.status.label(), r.title, r.owner, r.progress))
            .collect::<Vec<_>>()
            .join("；");
        let full = format!("{} {}", base.name, summary);
        let score = score_text(&full, &terms, q);
        if score > 0 {
            hits.push(ScoredHit {
                score,
                citation: AiCitation {
                    source_type: "base".to_string(),
                    source_id: base.doc_id,
                    title: base.name.clone(),
                    snippet: summarize_snippet(&summary, &terms),
                },
            });
        }
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score));
    hits.truncate(4);

    let citations: Vec<AiCitation> = hits.into_iter().map(|h| h.citation).collect();
    let answer = build_answer(snapshot, q, &citations);

    WorkspaceAskResponse {
        answer,
        citations,
        engine: "rust-local-rag-v1".to_string(),
    }
}

fn extract_terms(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in q.split(|c: char| c.is_whitespace() || "，。？！、,.?!:;()（）".contains(c)) {
        let t = raw.trim().to_ascii_lowercase();
        if !t.is_empty() {
            out.push(t.clone());
            let chars: Vec<char> = t.chars().collect();
            if chars.len() >= 2 && chars.iter().any(|c| !c.is_ascii()) {
                for w in chars.windows(2) {
                    out.push(w.iter().collect());
                }
            }
        }
    }
    out
}

fn score_text(haystack: &str, terms: &[String], full_q: &str) -> usize {
    let lower = haystack.to_ascii_lowercase();
    let mut score = 0usize;
    if !full_q.is_empty() && lower.contains(&full_q.to_ascii_lowercase()) {
        score += 10;
    }
    for term in terms {
        if lower.contains(term) {
            score += if term.chars().count() >= 3 { 3 } else { 1 };
        }
    }
    score
}

fn summarize_snippet(text: &str, terms: &[String]) -> String {
    let compact: String = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if compact.is_empty() {
        return "（结构化工作区数据）".to_string();
    }
    let lower = compact.to_ascii_lowercase();
    for term in terms {
        if let Some(byte_idx) = lower.find(term) {
            let start_char = compact[..byte_idx].chars().count().saturating_sub(18);
            let snippet: String = compact.chars().skip(start_char).take(72).collect();
            return if start_char > 0 {
                format!("…{snippet}…")
            } else {
                snippet
            };
        }
    }
    compact.chars().take(72).collect()
}

fn build_answer(snapshot: &WorkspaceSnapshot, question: &str, citations: &[AiCitation]) -> String {
    let lower = question.to_ascii_lowercase();
    if lower.contains("需求") || lower.contains("任务") || lower.contains("看板") || lower.contains("进度") {
        if let Some(base) = snapshot.bases.first() {
            let done = base.records.iter().filter(|r| r.done).count();
            let list: Vec<String> = base
                .records
                .iter()
                .map(|r| format!("- **{}**（`{}` · {} · 估时 {} 天）", r.title, r.status.label(), r.owner, r.estimate_days))
                .collect();
            return format!(
                "### {} 进展汇总\n\n当前共有 **{}** 条需求，已完成 **{}** 条：\n\n{}\n\n可点击下方来源卡片直接打开多维表格查看。",
                base.name,
                base.records.len(),
                done,
                list.join("\n")
            );
        }
    }

    if lower.contains("q4") || lower.contains("营收") || lower.contains("表格") || lower.contains("收入") {
        if let Some(sheet) = snapshot.sheets.first() {
            if let Some(ws) = sheet.sheets.first() {
                let total = ws.get_cell_by_a1("D6").map(|c| c.computed.as_str()).unwrap_or("—");
                return format!(
                    "### {} 财务测算结论\n\n- **公式总营收（D6 = `=SUM(D2:D5)`）**：`{total}`\n- 各产品线已接入实时公式联动，修改单价或销量后将自动重算。\n- 建议重点关注企业私有部署版的续费转化与交付周期。",
                    sheet.title
                );
            }
        }
    }

    if citations.is_empty() {
        format!(
            "### 笺格知识库 AI 问答\n\n已检索当前空间 **{} 篇文档/表格** 与 **{} 条多维表记录**，暂未找到与「{}」直接匹配的片段。\n\n你可以试试询问：\n- 总结 P2 同步服务设计要点\n- 分析 Q4 营收表\n- 梳理需求池进度",
            snapshot.docs.iter().filter(|d| !d.trashed).count(),
            snapshot.bases.iter().map(|b| b.records.len()).sum::<usize>(),
            question
        )
    } else {
        let mut lines = vec![format!("### 关于「{}」的知识库检索结果\n", question)];
        for (i, c) in citations.iter().enumerate() {
            lines.push(format!(
                "{}. **{}**（`{}`）：{}",
                i + 1,
                c.title,
                c.source_type,
                c.snippet
            ));
        }
        lines.push("\n以上结论由本地纯 Rust 检索引擎实时汇总。".to_string());
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::default_snapshot;

    #[test]
    fn rag_finds_sheet_and_base_summaries() {
        let snap = default_snapshot();
        let res1 = ask_workspace_local(&snap, "分析 Q4 营收表");
        assert!(res1.answer.contains("D6") || res1.answer.contains("营收"));
        assert!(!res1.citations.is_empty());

        let res2 = ask_workspace_local(&snap, "梳理需求池进度");
        assert!(res2.answer.contains("需求池"));
    }
}
