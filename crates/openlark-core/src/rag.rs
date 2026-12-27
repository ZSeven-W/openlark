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
    let mut citations: Vec<_> = crate::discovery::search(snapshot, q, true, 5)
        .into_iter()
        .map(|h| h.citation())
        .collect();
    let mut noema_pack = crate::noema::fusion_recall(&snapshot.noema, q, 1200, 4);
    noema_pack.hits.retain(|h| {
        !h.memory
            .source_doc_id
            .is_some_and(|id| snapshot.docs.iter().any(|d| d.id == id && d.trashed))
    });
    for hit in &noema_pack.hits {
        let mut explain = hit.sources.clone();
        explain.extend(hit.explanation.iter().take(2).cloned());
        citations.push(AiCitation {
            source_type: "memory".to_string(),
            source_id: hit.memory.source_doc_id.unwrap_or(0),
            title: format!(
                "[Noema · {}] {}",
                hit.memory.kind.label_zh(),
                hit.memory.source_doc_title.as_deref().unwrap_or(
                    hit.memory
                        .entities
                        .first()
                        .map(String::as_str)
                        .unwrap_or("长期记忆")
                )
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

fn build_answer(_snapshot: &WorkspaceSnapshot, question: &str, citations: &[AiCitation]) -> String {
    if citations.is_empty() {
        return format!("没有找到能回答「{question}」的原文。请换个关键词，或先添加相关资料。");
    }
    let mut lines = vec![format!("### 关于「{question}」的原文依据")];
    for (i, c) in citations.iter().enumerate() {
        lines.push(format!("{}. **{}** · {}", i + 1, c.title, c.snippet));
    }
    lines.join("\n\n")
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
    fn unrelated_sheet_must_not_supply_a_fixed_financial_answer() {
        let mut s = default_snapshot();
        s.noema = Default::default();
        for doc in &mut s.docs {
            doc.trashed = true;
        }
        let res = ask_workspace_local(&s, "分析 Q4 营收表");
        assert!(res.citations.is_empty());
        assert!(!res.answer.contains("D6"));
        assert!(res.answer.contains("没有找到"));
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
        assert!(res
            .citations
            .iter()
            .any(|c| c.source_type == "attachment" && c.source_id == 99));
    }
}
