//! English demo workspace (`en-US`).
//!
//! A faithful English rendition of [`crate::seed::default_snapshot`]: the same OpenLark
//! product team (Kay, Alice, Bob), the same documents, ids and numbers. Useful for
//! international users and reviewers who want to try the suite without Chinese demo text.

use crate::model::*;
use crate::seed::default_snapshot;

fn s(v: &str) -> String {
    v.to_string()
}

fn when(v: &str) -> String {
    v.replace("删除于 ", "Deleted ")
        .replace("今天", "Today")
        .replace("昨天", "Yesterday")
        .replace("刚刚", "Just now")
        .replace(" 分钟前", " min ago")
}

/// English demo snapshot. Select it with `OPENLARK_DEMO_LOCALE=en`
/// (see [`crate::seed::default_snapshot_from_env`]).
pub fn english_snapshot() -> WorkspaceSnapshot {
    let mut snap = default_snapshot();

    snap.user.title = s("Client & Architecture Lead");
    snap.user.department = s("Core Collaboration Suite");

    snap.workspaces[0].name = s("Kay's Space");
    snap.workspaces[1].name = s("OpenLark Open Source Space");

    for (c, role) in snap
        .collaborators
        .iter_mut()
        .zip(["Owner", "Can edit", "Can view"])
    {
        c.role = s(role);
    }

    let wiki = [
        (
            "Product Planning Wiki",
            "Sync service, block editor, permissions and multi-platform architecture notes",
        ),
        (
            "Rust SDK & Server Handbook",
            "jian-ui, jian-kit, Axum API and WebGPU rendering guidelines",
        ),
    ];
    for (w, (name, desc)) in snap.wiki_spaces.iter_mut().zip(wiki) {
        w.name = s(name);
        w.description = s(desc);
        w.updated_at = when(&w.updated_at);
    }

    let org = [
        ("Core Collaboration Suite", "Architecture Lead"),
        ("Rust Backend & Sync", "Backend Engineer"),
        ("Cross-Platform Client Experience", "Client Engineer"),
    ];
    for (m, (dept, title)) in snap.org_members.iter_mut().zip(org) {
        m.department = s(dept);
        m.title = s(title);
    }

    if let Some(ch) = snap.channels.first_mut() {
        ch.name = s("OpenLark Core Dev");
        ch.topic = s("Pure-Rust client + Axum API joint push");
        ch.last_message_preview =
            s("Alice: Axum server load test passed 42k QPS, synced to the P2 doc");
    }
    if let Some(m) = snap.messages.first_mut() {
        m.content =
            s("The Rust Axum backend now covers every OpenLark REST / WebSocket / MCP endpoint.");
    }
    if let Some(n) = snap.notifications.first_mut() {
        n.title = s("P2 Sync Service Design was updated");
        n.body = s("Kay updated the CRDT watermark garbage-collection section");
    }

    let titles: &[(u64, &str)] = &[
        (1, "Product Planning"),
        (10, "P2 Sync Service Design"),
        (11, "Collaboration Core Spec"),
        (12, "P3 Block Editor Design"),
        (20, "Q4 Revenue Forecast"),
        (30, "Backlog"),
        (40, "OpenLark 2.0 Launch Deck"),
        (50, "Full-Stack Collaboration Architecture Board"),
        (91, "Weekly Report"),
        (92, "Meeting Notes 11-03"),
        (93, "Legacy Sync Plan"),
    ];
    for d in snap.docs.iter_mut() {
        if let Some((_, t)) = titles.iter().find(|(id, _)| *id == d.id) {
            d.title = s(t);
        }
        d.location = if d.location == "产品规划" {
            s("Product Planning")
        } else {
            s("Kay's Space")
        };
        d.updated_at = when(&d.updated_at);
        d.deleted_at = d.deleted_at.as_deref().map(when);
    }

    for c in snap.doc_contents.iter_mut() {
        match c.doc_id {
            10 => {
                c.markdown = s("## Goals\n\nThe server only authenticates, assigns sequence numbers, persists and broadcasts; it never transforms operations.\n\nOn reconnect a client sends its lastSeq and the server replays the missing ops; if the gap is too large it sends a snapshot instead.\n\nSnapshots collect tombstones by watermark: deletions older than the sequence every client has acknowledged can be safely purged.\n\n## Pure-Rust multi-platform architecture\n- **Desktop (macOS / Windows / Linux)**: winit + wgpu native GPU rendering\n- **Mobile (iOS / Android / HarmonyOS)**: C-ABI FFI + CAMetalLayer / ANativeWindow\n- **Web (WebGPU / WebGL2)**: wasm32-unknown-unknown + `<canvas>`\n- **Pure-Rust backend (`openlark-server`)**: Axum 0.8 REST + WebSocket + MCP JSON-RPC 2.0");
                c.callout = Some(s(
                    "Every operation applies locally first, then syncs asynchronously.",
                ));
                let bodies = [
                    "The server now fully covers /api/docs, /api/sheets and /api/mcp.",
                    "Mobile verified SafeAreaInsets and 44px touch targets.",
                ];
                for (cm, body) in c.comments.iter_mut().zip(bodies) {
                    cm.body = s(body);
                }
            }
            11 => {
                c.markdown = s("## Collaboration Core Spec\n\n- RGA/Fugue CRDT converges concurrent inserts with zero conflicts\n- Offline edits keep a local op log and merge into the main sequence on reconnect\n- `jian-ui` + `jian-kit` render the same views on all three platforms");
                c.callout = Some(s(
                    "All changes pass a deterministic state-machine check before they are persisted.",
                ));
            }
            12 => {
                c.markdown = s("## Goals\n\nA fully in-house block editor: **bold**, `inline code` and consistent layout on every platform.\n\n- Slash menu with pinyin abbreviations\n- IME composition for Chinese input\n- Undo only reverts your own operations\n\n```rust\ndoc.format(block, 0, 4, \"bold\", \"true\");\n```");
                c.callout = Some(s(
                    "Every block-level operation is addressed precisely by block ID.",
                ));
            }
            _ => {}
        }
    }

    let sheet_text = [
        ("产品线", "Product line"),
        ("席位/单数", "Seats / orders"),
        ("客单价(¥)", "Unit price (¥)"),
        ("小计(公式)", "Subtotal (formula)"),
        ("负责人", "Owner"),
        ("OpenLark 云协同专业版", "OpenLark Cloud Pro"),
        ("企业私有部署套件", "Enterprise self-hosted suite"),
        ("AI 知识库增值包", "AI knowledge add-on"),
        ("多端 SDK 商业授权", "Multi-platform SDK license"),
        ("合计营收", "Total revenue"),
        ("自动重算", "Auto recalculated"),
        ("资源项", "Resource"),
        ("节点数", "Nodes"),
        ("月均(¥)", "Monthly avg (¥)"),
        ("月度总额", "Monthly total"),
        ("Rust API 集群", "Rust API cluster"),
        ("PostgreSQL 高可用", "PostgreSQL HA"),
        ("对象存储与 CDN", "Object storage & CDN"),
        ("月度总成本", "Total monthly cost"),
    ];
    if let Some(wb) = snap.sheets.first_mut() {
        wb.title = s("Q4 Revenue Forecast");
        for (ws, title) in wb
            .sheets
            .iter_mut()
            .zip(["Q4 Revenue", "R&D Cost Estimate"])
        {
            ws.title = s(title);
            for cell in ws.cells.iter_mut() {
                if let Some((_, en)) = sheet_text.iter().find(|(zh, _)| *zh == cell.raw) {
                    cell.raw = s(en);
                    cell.computed = s(en);
                }
            }
        }
    }

    if let Some(base) = snap.bases.first_mut() {
        base.name = s("Backlog");
        let rows = [
            ("Block editor drag & drop", "Editor"),
            ("Share links", "Collaboration"),
            ("Base views", "Base"),
            ("Import & export", "Drive"),
            ("Replace all APIs with Rust Axum", "Backend"),
            ("WebGPU + mobile touch support", "Cross-platform"),
        ];
        for (r, (title, tag)) in base.records.iter_mut().zip(rows) {
            r.title = s(title);
            r.module_tag = s(tag);
        }
    }

    if let Some(deck) = snap.slides.first_mut() {
        deck.title = s("OpenLark 2.0 Launch Deck");
        let pages = [
            (
                "OpenLark × Jian UI: a full-stack pure-Rust collaboration suite",
                "One codebase for Desktop · iOS · Android · WebGPU",
                [
                    "No Electron, no JS runtime: pure-Rust wgpu native rendering",
                    "25+ accessible jian-kit components + the OpenLark design language",
                    "Pure-Rust Axum REST + WebSocket + MCP JSON-RPC backend",
                ],
                "Opening: introduce the pure-Rust multi-platform approach.",
            ),
            (
                "Core collaboration capabilities",
                "Docs · Sheets · Base · Slides · Whiteboard · Workspace AI",
                [
                    "Live formula engine with SUM / AVERAGE / cross-cell arithmetic",
                    "Base switches between grid, kanban and dashboard in one click",
                    "Built-in local RAG Q&A with document citations",
                ],
                "Product overview.",
            ),
            (
                "Adaptive layouts and touch standards",
                "SizeClass drives desktop / tablet / phone layouts in real time",
                [
                    "Desktop >= 1024px: OpenLark sidebar + clean white canvas",
                    "Tablet 600~1024px: drawer navigation + full document reading",
                    "Phone < 600px: bottom navigation + >=44px touch targets",
                ],
                "Multi-platform layouts.",
            ),
        ];
        for (p, (title, subtitle, bullets, notes)) in deck.pages.iter_mut().zip(pages) {
            p.title = s(title);
            p.subtitle = s(subtitle);
            p.bullets = bullets.iter().map(|b| s(b)).collect();
            p.notes = s(notes);
        }
    }

    if let Some(board) = snap.boards.first_mut() {
        board.title = s("Full-Stack Collaboration Architecture Board");
    }

    if let Some(turn) = snap.ai_turns.first_mut() {
        turn.content = s("Hi Kay! I'm the **OpenLark Workspace AI assistant** (pure-Rust RAG + Noema memory).\n\nI've indexed *P2 Sync Service Design*, *P3 Block Editor Design*, *Q4 Revenue Forecast*, *Backlog* and the Noema cortex memories. Pick a suggested question below or ask your own.");
    }

    let memories: [(&str, &[&str], &[&str]); 6] = [
        ("The P2 sync service only authenticates, assigns sequence numbers, persists and broadcasts; it never runs OT/CRDT transforms on the server. Every operation applies locally first, then syncs asynchronously.", &["P2 Sync Service", "CRDT", "OpenLark"], &["Sync protocol", "Architecture decision"]),
        ("On reconnect a client sends its lastSeq; the server replays missing ops or sends a snapshot when the gap is large. Snapshots collect tombstones by watermark, so deletions older than every client's acknowledged sequence can be purged.", &["P2 Sync Service", "CRDT", "Axum"], &["Reconnect", "Tombstone GC"]),
        ("All four clients use the pure-Rust Jian UI and native WebGPU pipeline (desktop winit+wgpu, web wasm32+WebGPU/WebGL2); no JS/TS bridge layer is allowed.", &["Jian UI", "WebGPU", "WASM", "OpenLark"], &["Pure Rust", "Rendering architecture"]),
        ("The P3 block editor must support 26 block types and lossless Markdown round-tripping; embedded OpenPencil design blocks are reused across boards and docs.", &["P3 Block Editor", "OpenPencil"], &["Block editor", "Markdown"]),
        ("The Q4 revenue forecast headline is D6 = SUM(D2:D5), updated live; focus on renewals and delivery time for the enterprise self-hosted edition.", &["Q4 revenue", "OpenLark"], &["Commercial", "Financial metrics"]),
        ("The Axum 0.8 server integrates SQLite WAL persistence and an MCP JSON-RPC 2.0 endpoint; load tests exceed 42k QPS.", &["Axum", "SQLite", "MCP"], &["Performance", "Backend"]),
    ];
    for (m, (body, entities, tags)) in snap.noema.memories.iter_mut().zip(memories) {
        m.body = s(body);
        m.entities = entities.iter().map(|e| s(e)).collect();
        m.tags = tags.iter().map(|t| s(t)).collect();
        m.created_at = when(&m.created_at);
        m.updated_at = when(&m.updated_at);
        m.last_used_at = m.last_used_at.as_deref().map(when);
        if let Some(id) = m.source_doc_id {
            m.source_doc_title = titles.iter().find(|(d, _)| *d == id).map(|(_, t)| s(t));
        }
    }
    let candidates: [(&str, &[&str], &[&str]); 3] = [
        ("Keep the OpenLark knowledge base write policy on Hippocampus review by default; confidential content must never be auto-accepted.", &["Noema", "Knowledge base", "Hippocampus"], &["Security policy"]),
        ("Before releasing OpenLark 2.0, desktop, mobile and wasm32 web must pass screenshot regression and a zero-warning Clippy gate.", &["OpenLark", "WASM"], &["Release gate"]),
        ("Let the P2 sync service try real-time OT transforms on the server instead of only broadcasting and assigning sequence numbers.", &["P2 Sync Service", "CRDT"], &["Architecture change"]),
    ];
    for (c, (body, entities, tags)) in snap.noema.candidates.iter_mut().zip(candidates) {
        c.body = s(body);
        c.entities = entities.iter().map(|e| s(e)).collect();
        c.tags = tags.iter().map(|t| s(t)).collect();
        c.created_at = when(&c.created_at);
        if let Some(id) = c.source_doc_id {
            c.source_doc_title = titles.iter().find(|(d, _)| *d == id).map(|(_, t)| s(t));
        }
    }
    for a in snap.noema.audit_log.iter_mut() {
        a.created_at = when(&a.created_at);
    }

    snap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_snapshot_keeps_structure_and_has_no_chinese_text() {
        let base = default_snapshot();
        let en = english_snapshot();
        assert_eq!(
            base.docs.iter().map(|d| d.id).collect::<Vec<_>>(),
            en.docs.iter().map(|d| d.id).collect::<Vec<_>>()
        );
        assert_eq!(base.bases[0].records.len(), en.bases[0].records.len());

        let json = serde_json::to_string(&en).expect("serialize");
        let is_han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        let leftovers: Vec<&str> = json
            .split('"')
            .filter(|chunk| chunk.chars().any(is_han))
            // `BaseStatus` serializes to fixed Chinese wire values; those are protocol, not demo text.
            .filter(|chunk| !BaseStatus::ALL.iter().any(|st| st.label() == *chunk))
            .collect();
        assert!(
            leftovers.is_empty(),
            "Chinese text left in English demo: {leftovers:?}"
        );
    }

    #[test]
    fn english_revenue_formulas_still_compute() {
        let base = default_snapshot();
        let en = english_snapshot();
        let total = |snap: &WorkspaceSnapshot| {
            snap.sheets[0].sheets[0]
                .cells
                .iter()
                .find(|c| c.a1 == "D6")
                .map(|c| c.computed.clone())
        };
        assert_eq!(total(&base), total(&en));
    }
}
