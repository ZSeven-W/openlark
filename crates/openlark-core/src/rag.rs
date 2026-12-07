use openlark_ooxml::extract::extract_text_for_index;

use crate::model::{AiCitation, WorkspaceAskResponse, WorkspaceSnapshot};

/// Extract searchable plain text from an uploaded attachment using `openlark-ooxml`.
pub fn extract_attachment_text(bytes: &[u8], mime: &str, filename: &str) -> String {
    extract_text_for_index(filename, mime, bytes).unwrap_or_default()
}

/// Compute a deterministic 128-dimensional L2-normalized lexical + character-bigram embedding.
pub fn embed_text_128(text: &str) -> [f32; 128] {
    let mut vec = [0.0f32; 128];
    let lower = text.to_ascii_lowercase();
    for raw in lower.split(|c: char| c.is_whitespace() || "，。？！、,.?!:;()（）[]{}".contains(c))
    {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        hash_add(&mut vec, tok, 2.0);
        let chars: Vec<char> = tok.chars().collect();
        if chars.len() >= 2 {
            for w in chars.windows(2) {
                let bg: String = w.iter().collect();
                hash_add(&mut vec, &bg, 1.0);
            }
        }
        if chars.len() >= 3 {
            for w in chars.windows(3) {
                let tg: String = w.iter().collect();
                hash_add(&mut vec, &tg, 0.75);
            }
        }
    }
    let norm = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-6 {
        for x in &mut vec {
            *x /= norm;
        }
    }
    vec
}

fn hash_add(vec: &mut [f32; 128], token: &str, weight: f32) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in token.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let idx = (h as usize) & 127;
    let sign = if ((h >> 7) & 1) == 0 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}

/// Cosine similarity in `[0.0, 1.0]` between two texts using 128-dim lexical/bigram embeddings.
pub fn embedding_score(a: &str, b: &str) -> f32 {
    let va = embed_text_128(a);
    let vb = embed_text_128(b);
    let dot: f32 = va.iter().zip(vb.iter()).map(|(x, y)| x * y).sum();
    dot.clamp(0.0, 1.0)
}

/// Pure-Rust local workspace search + contextual RAG synthesis (zero external API keys required).
pub fn ask_workspace_local(snapshot: &WorkspaceSnapshot, question: &str) -> WorkspaceAskResponse {
    let q = question.trim();
    let terms = extract_terms(q);
    let q_emb = embed_text_128(q);

    struct ScoredHit {
        score: f32,
        citation: AiCitation,
    }

    let mut hits: Vec<ScoredHit> = Vec::new();

    let mut push_hit = |source_type: String, source_id: u64, title: String, body: &str, full: &str| {
        let lex = score_text(full, &terms, q) as f32;
        let doc_emb = embed_text_128(full);
        let cos: f32 = q_emb.iter().zip(doc_emb.iter()).map(|(a, b)| a * b).sum::<f32>().max(0.0);
        let combined = lex + cos * 12.0;
        if lex > 0.0 || cos >= 0.18 {
            hits.push(ScoredHit {
                score: combined,
                citation: AiCitation {
                    source_type,
                    source_id,
                    title,
                    snippet: summarize_snippet(body, &terms),
                    score: Some(combined),
                    memory_id: None,
                    explain: Vec::new(),
                },
            });
        }
    };

    for doc in snapshot.docs.iter().filter(|d| !d.trashed) {
        let body = snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == doc.id)
            .map(|c| c.markdown.as_str())
            .unwrap_or("");
        let att_text: String = snapshot
            .attachments
            .iter()
            .filter(|a| a.doc_id == doc.id)
            .filter_map(|a| a.extracted_text.as_deref())
            .collect::<Vec<_>>()
            .join(" ");
        let full = format!("{} {} {} {}", doc.title, doc.kind, body, att_text);
        let snippet_src = if !body.trim().is_empty() {
            body
        } else {
            att_text.as_str()
        };
        push_hit(doc.kind.clone(), doc.id, doc.title.clone(), snippet_src, &full);
    }

    for att in &snapshot.attachments {
        if let Some(text) = att.extracted_text.as_deref().filter(|s| !s.trim().is_empty()) {
            let full = format!("{} {} {}", att.name, att.mime, text);
            push_hit("attachment".to_string(), att.id, att.name.clone(), text, &full);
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
        push_hit("sheet".to_string(), sheet.doc_id, sheet.title.clone(), &summary, &full);
    }

    for base in &snapshot.bases {
        let summary: String = base
            .records
            .iter()
            .map(|r| format!("[{}] {} ({} / {}%)", r.status.label(), r.title, r.owner, r.progress))
            .collect::<Vec<_>>()
            .join("；");
        let full = format!("{} {}", base.name, summary);
        push_hit("base".to_string(), base.doc_id, base.name.clone(), &summary, &full);
    }

    for deck in &snapshot.slides {
        let summary: String = deck
            .pages
            .iter()
            .map(|p| format!("{} {} {}", p.title, p.subtitle, p.bullets.join(" ")))
            .collect::<Vec<_>>()
            .join(" ");
        let full = format!("{} {}", deck.title, summary);
        push_hit("slides".to_string(), deck.doc_id, deck.title.clone(), &summary, &full);
    }

    for board in &snapshot.boards {
        let summary: String = board
            .nodes
            .iter()
            .map(|n| n.label.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let full = format!("{} {}", board.title, summary);
        push_hit("whiteboard".to_string(), board.doc_id, board.title.clone(), &summary, &full);
    }

    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(4);

    let mut citations: Vec<AiCitation> = hits.into_iter().map(|h| h.citation).collect();
    let noema_pack = crate::noema::fusion_recall(&snapshot.noema, q, 1200, 4);
    for hit in &noema_pack.hits {
        let mut explain = hit.sources.clone();
        explain.extend(hit.explanation.iter().take(2).cloned());
        citations.push(AiCitation {
            source_type: "memory".to_string(),
            source_id: hit.memory.source_doc_id.unwrap_or(0),
            title: format!(
                "[Noema · {}] {}",
                hit.memory.kind.label_zh(),
                hit.memory
                    .source_doc_title
                    .as_deref()
                    .unwrap_or(hit.memory.entities.first().map(String::as_str).unwrap_or("长期记忆"))
            ),
            snippet: hit.memory.body.chars().take(120).collect(),
            score: Some(hit.score),
            memory_id: Some(hit.memory.id.clone()),
            explain,
        });
    }

    let mut answer = build_answer(snapshot, q, &citations);
    if !noema_pack.hits.is_empty() && !answer.contains("Noema 记忆召回") {
        let mut mem_lines = vec!["\n### Noema 记忆召回".to_string()];
        for hit in &noema_pack.hits {
            let src = if hit.sources.is_empty() {
                "RRF".to_string()
            } else {
                hit.sources.join("+")
            };
            mem_lines.push(format!(
                "- **[{} · {}]** {}（`{src}` · {:.3}）",
                hit.memory.kind.label_zh(),
                hit.memory.scope.label_zh(),
                hit.memory.body,
                hit.score
            ));
        }
        answer.push_str(&mem_lines.join("\n"));
    }

    WorkspaceAskResponse {
        answer,
        citations,
        engine: "rust-local-rag+noema-rrf".to_string(),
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
            "### OpenLark知识库 AI 问答\n\n已检索当前空间 **{} 篇文档/表格** 与 **{} 条多维表记录**，暂未找到与「{}」直接匹配的片段。\n\n你可以试试询问：\n- 总结 P2 同步服务设计要点\n- 分析 Q4 营收表\n- 梳理需求池进度",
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
    use crate::model::AttachmentMeta;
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

    #[test]
    fn rag_scores_embeddings_and_attachment_text() {
        let s_same = embedding_score("rust crdt sync engine", "rust crdt sync protocol");
        let s_diff = embedding_score("rust crdt sync engine", "banana smoothie recipe");
        assert!(s_same > s_diff);

        let mut snap = default_snapshot();
        snap.attachments.push(AttachmentMeta {
            id: 99,
            doc_id: 1,
            name: "architecture-budget.txt".into(),
            mime: "text/plain".into(),
            size: 64,
            url: "/api/files/99".into(),
            extracted_text: Some("Kubernetes GPU inference cluster budget is 48000 USD".into()),
            created_at: "2026-12-03".into(),
        });
        let res = ask_workspace_local(&snap, "Kubernetes GPU inference cluster budget");
        assert!(res.citations.iter().any(|c| c.source_type == "attachment" && c.source_id == 99));
    }
}
