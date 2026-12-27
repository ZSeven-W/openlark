//! WYSIWYG OpenLark-style Block Editor model, rich block codecs, Markdown round-trip codec,
//! inline shortcut parser, and Slash Command menu catalog.

use jian_ui::{Color, FocusHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Paragraph,
    Heading1,
    Heading2,
    Heading3,
    Todo,
    Bullet,
    Ordered,
    Callout,
    Quote,
    Code,
    Divider,
    // Rich Cloud Docs blocks (full Feishu / Lark parity)
    CollabTable,
    Columns,
    Math,
    Mermaid,
    Image,
    Audio,
    Video,
    FileAttachment,
    Poll,
    Countdown,
    Tabs,
    SyncedBlock,
    LinkPreview,
    SubpageToc,
    OpenPencil,
}

impl BlockKind {
    pub const ALL: [BlockKind; 26] = [
        Self::Paragraph,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Todo,
        Self::Bullet,
        Self::Ordered,
        Self::Callout,
        Self::Quote,
        Self::Code,
        Self::Divider,
        Self::CollabTable,
        Self::Columns,
        Self::Math,
        Self::Mermaid,
        Self::Image,
        Self::Audio,
        Self::Video,
        Self::FileAttachment,
        Self::Poll,
        Self::Countdown,
        Self::Tabs,
        Self::SyncedBlock,
        Self::LinkPreview,
        Self::SubpageToc,
        Self::OpenPencil,
    ];

    pub const RICH_KINDS: [BlockKind; 15] = [
        Self::CollabTable,
        Self::Columns,
        Self::Math,
        Self::Mermaid,
        Self::Image,
        Self::Audio,
        Self::Video,
        Self::FileAttachment,
        Self::Poll,
        Self::Countdown,
        Self::Tabs,
        Self::SyncedBlock,
        Self::LinkPreview,
        Self::SubpageToc,
        Self::OpenPencil,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Paragraph => "正文",
            Self::Heading1 => "标题 1",
            Self::Heading2 => "标题 2",
            Self::Heading3 => "标题 3",
            Self::Todo => "待办",
            Self::Bullet => "无序列表",
            Self::Ordered => "有序列表",
            Self::Callout => "高亮块",
            Self::Quote => "引用",
            Self::Code => "代码块",
            Self::Divider => "分割线",
            Self::CollabTable => "协同表格",
            Self::Columns => "分栏布局",
            Self::Math => "数学公式",
            Self::Mermaid => "Mermaid 图表",
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
            Self::FileAttachment => "文件附件",
            Self::Poll => "投票",
            Self::Countdown => "倒计时",
            Self::Tabs => "标签页",
            Self::SyncedBlock => "同步块",
            Self::LinkPreview => "链接预览卡片",
            Self::SubpageToc => "子页面目录",
            Self::OpenPencil => "OpenPencil 设计稿",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Paragraph => "正文",
            Self::Heading1 => "H1",
            Self::Heading2 => "H2",
            Self::Heading3 => "H3",
            Self::Todo => "待办",
            Self::Bullet => "无序",
            Self::Ordered => "有序",
            Self::Callout => "高亮",
            Self::Quote => "引用",
            Self::Code => "代码",
            Self::Divider => "分割线",
            Self::CollabTable => "表格",
            Self::Columns => "分栏",
            Self::Math => "公式",
            Self::Mermaid => "图表",
            Self::Image => "图片",
            Self::Audio => "音频",
            Self::Video => "视频",
            Self::FileAttachment => "附件",
            Self::Poll => "投票",
            Self::Countdown => "倒计时",
            Self::Tabs => "标签页",
            Self::SyncedBlock => "同步块",
            Self::LinkPreview => "书签",
            Self::SubpageToc => "目录",
            Self::OpenPencil => "设计稿",
        }
    }

    pub fn is_list(self) -> bool {
        matches!(self, Self::Todo | Self::Bullet | Self::Ordered)
    }

    pub fn is_heading(self) -> bool {
        matches!(self, Self::Heading1 | Self::Heading2 | Self::Heading3)
    }

    pub fn is_rich(self) -> bool {
        matches!(
            self,
            Self::CollabTable
                | Self::Columns
                | Self::Math
                | Self::Mermaid
                | Self::Image
                | Self::Audio
                | Self::Video
                | Self::FileAttachment
                | Self::Poll
                | Self::Countdown
                | Self::Tabs
                | Self::SyncedBlock
                | Self::LinkPreview
                | Self::SubpageToc
                | Self::OpenPencil
        )
    }

    /// Sensible default payload for rich blocks when freshly inserted via `/` slash menu.
    pub fn default_payload(self) -> &'static str {
        match self {
            Self::CollabTable => {
                "| 模块 | 负责人 | 状态 |\n| --- | --- | --- |\n| 云文档块引擎 | Kay | 进行中 |\n| 电子表格公式 | 林晨 | 已完成 |"
            }
            Self::Columns => "左侧分栏：核心目标与里程碑说明\n|||\n右侧分栏：关键指标与风险应对",
            Self::Math => r"\sum_{i=1}^{n} x_i = \frac{n(n+1)}{2}",
            Self::Mermaid => "flowchart LR\n  A[需求评审] --> B[架构设计]\n  B --> C[研发联调]\n  C --> D[灰度发布]",
            Self::Image => "系统架构图.png|https://cdn.openlark.local/arch.png|OpenLark 纯 Rust GPU 渲染架构示意|680",
            Self::Audio => "架构评审录音.m4a|https://cdn.openlark.local/review.m4a|04:32",
            Self::Video => "产品发布演示.mp4|https://cdn.openlark.local/demo.mp4|02:18|1080p",
            Self::FileAttachment => "Q4-架构评审报告.pdf|application/pdf|1420|https://cdn.openlark.local/q4-review.pdf",
            Self::Poll => "下周技术分享主题投票\nRust GPU 渲染管线优化::5\nCRDT 离线协同架构::8\n企业安全治理与 DLP::3",
            Self::Countdown => "OpenLark v2.0 正式发布|2026-12-31|28",
            Self::Tabs => "方案概览::采用纯 Rust GPU 渲染引擎，支持桌面端、Web WASM 与 HarmonyOS NEXT。\n|||\n性能指标::冷启动 < 180ms，内存占用较 Electron 降低 72%。\n|||\n回滚预案::保留增量版本快照与本地离线草稿箱。",
            Self::SyncedBlock => "sync-release-notice|OpenLark 产品路线图|本同步块在多个文档间共享，任意位置修改将实时同步到所有引用处。",
            Self::LinkPreview => "OpenLark 架构白皮书|https://openlark.dev/docs/architecture|openlark.dev|纯 Rust 驱动的协同文档、电子表格、多维表格与企业治理一体化套件。",
            Self::SubpageToc => "文档大纲与子页面导航",
            Self::OpenPencil => r##"{"version":"0.8.5","name":"UI Metric Card","variables":{"primary":{"type":"color","value":"#3370FF"},"canvas":{"type":"color","value":"#FFFFFF"},"border":{"type":"color","value":"#DEE0E3"},"text":{"type":"color","value":"#1F2329"},"text-secondary":{"type":"color","value":"#646A73"},"success":{"type":"color","value":"#00B42A"}},"children":[{"id":"card-root","type":"frame","name":"Metric Card","x":24,"y":24,"width":380,"height":200,"layout":"vertical","gap":12,"padding":24,"cornerRadius":12,"fill":[{"type":"solid","color":"$canvas"}],"stroke":{"thickness":1,"fill":[{"type":"solid","color":"$border"}]},"children":[{"id":"card-title","type":"text","name":"Card Title","content":"Active Workspaces","fontSize":15,"fontWeight":500,"fill":[{"type":"solid","color":"$text-secondary"}]},{"id":"card-value","type":"text","name":"Metric Value","content":"12,840","fontSize":34,"fontWeight":700,"fill":[{"type":"solid","color":"$text"}]},{"id":"card-cta","type":"frame","name":"Primary Button","width":148,"height":36,"layout":"horizontal","justifyContent":"center","alignItems":"center","cornerRadius":8,"padding":[8,16],"fill":[{"type":"solid","color":"$primary"}],"children":[{"id":"card-cta-label","type":"text","name":"CTA Label","content":"View Report","fontSize":13,"fontWeight":600,"fill":[{"type":"solid","color":"#FFFFFF"}]}]}]}]}"##,
            _ => "",
        }
    }
}

// ---------------------------------------------------------------------------
// Structured rich-block payload codecs (stored losslessly inside `DocBlock.text`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollabTableData {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl CollabTableData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::CollabTable.default_payload()
        } else {
            raw
        };
        let mut parsed_rows: Vec<Vec<String>> = Vec::new();
        for line in src.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            let cells: Vec<String> = t
                .trim_matches('|')
                .split('|')
                .map(|c| c.trim().to_string())
                .collect();
            let is_sep = !cells.is_empty()
                && cells
                    .iter()
                    .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')));
            if is_sep {
                continue;
            }
            if !cells.is_empty() {
                parsed_rows.push(cells);
            }
        }
        if parsed_rows.is_empty() {
            return Self {
                headers: vec!["列 1".into(), "列 2".into(), "列 3".into()],
                rows: vec![vec!["".into(), "".into(), "".into()]],
            };
        }
        let col_count = parsed_rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(2)
            .max(1);
        let mut headers = parsed_rows.remove(0);
        headers.resize_with(col_count, || format!("列 {}", col_count));
        let mut rows = parsed_rows;
        if rows.is_empty() {
            rows.push(vec![String::new(); col_count]);
        } else {
            for r in &mut rows {
                r.resize(col_count, String::new());
            }
        }
        Self { headers, rows }
    }

    pub fn to_markdown(&self) -> String {
        let cols = self.headers.len().max(1);
        let mut lines = Vec::with_capacity(self.rows.len() + 2);
        lines.push(format!("| {} |", self.headers.join(" | ")));
        lines.push(format!("| {} |", vec!["---"; cols].join(" | ")));
        for row in &self.rows {
            let mut padded = row.clone();
            padded.resize(cols, String::new());
            lines.push(format!("| {} |", padded.join(" | ")));
        }
        lines.join("\n")
    }

    pub fn add_row(&mut self) {
        let cols = self.headers.len().max(1);
        self.rows.push(vec![String::new(); cols]);
    }

    pub fn add_column(&mut self) {
        let idx = self.headers.len() + 1;
        self.headers.push(format!("列 {idx}"));
        for row in &mut self.rows {
            row.push(String::new());
        }
    }

    pub fn set_cell(&mut self, row: usize, col: usize, val: impl Into<String>) {
        if row == 0 {
            if let Some(h) = self.headers.get_mut(col) {
                *h = val.into();
            }
        } else if let Some(r) = self.rows.get_mut(row - 1) {
            if let Some(c) = r.get_mut(col) {
                *c = val.into();
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnsData {
    pub columns: Vec<String>,
}

impl ColumnsData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::Columns.default_payload()
        } else {
            raw
        };
        let mut cols: Vec<String> = src
            .split("\n|||\n")
            .map(|s| s.trim().to_string())
            .collect();
        if cols.len() < 2 {
            cols = src.split("|||").map(|s| s.trim().to_string()).collect();
        }
        while cols.len() < 2 {
            cols.push(format!("第 {} 栏内容", cols.len() + 1));
        }
        cols.truncate(3);
        Self { columns: cols }
    }

    pub fn serialize(&self) -> String {
        self.columns.join("\n|||\n")
    }

    pub fn set_column_count(&mut self, count: usize) {
        let target = count.clamp(2, 3);
        while self.columns.len() < target {
            self.columns.push(format!("第 {} 栏内容", self.columns.len() + 1));
        }
        self.columns.truncate(target);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollOption {
    pub label: String,
    pub votes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollData {
    pub question: String,
    pub options: Vec<PollOption>,
}

impl PollData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::Poll.default_payload()
        } else {
            raw
        };
        let mut lines = src.lines().map(str::trim).filter(|l| !l.is_empty());
        let question = lines.next().unwrap_or("发起投票").to_string();
        let mut options = Vec::new();
        for line in lines {
            if let Some((label, count_str)) = line.rsplit_once("::") {
                let votes = count_str.trim().parse::<u32>().unwrap_or(0);
                options.push(PollOption {
                    label: label.trim().to_string(),
                    votes,
                });
            } else {
                options.push(PollOption {
                    label: line.to_string(),
                    votes: 0,
                });
            }
        }
        if options.is_empty() {
            options.push(PollOption {
                label: "选项 A".to_string(),
                votes: 1,
            });
            options.push(PollOption {
                label: "选项 B".to_string(),
                votes: 0,
            });
        }
        Self { question, options }
    }

    pub fn serialize(&self) -> String {
        let mut lines = Vec::with_capacity(self.options.len() + 1);
        lines.push(self.question.clone());
        for opt in &self.options {
            lines.push(format!("{}::{}", opt.label, opt.votes));
        }
        lines.join("\n")
    }

    pub fn total_votes(&self) -> u32 {
        self.options.iter().map(|o| o.votes).sum()
    }

    pub fn vote(&mut self, idx: usize) {
        if let Some(opt) = self.options.get_mut(idx) {
            opt.votes = opt.votes.saturating_add(1);
        }
    }

    pub fn add_option(&mut self, label: impl Into<String>) {
        self.options.push(PollOption {
            label: label.into(),
            votes: 0,
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabsData {
    pub tabs: Vec<(String, String)>,
}

impl TabsData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::Tabs.default_payload()
        } else {
            raw
        };
        let mut tabs = Vec::new();
        for (i, part) in src.split("|||").enumerate() {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((title, body)) = trimmed.split_once("::") {
                tabs.push((title.trim().to_string(), body.trim().to_string()));
            } else {
                tabs.push((format!("标签 {}", i + 1), trimmed.to_string()));
            }
        }
        if tabs.is_empty() {
            tabs.push(("标签 1".into(), "在此输入内容".into()));
            tabs.push(("标签 2".into(), "在此输入内容".into()));
        }
        Self { tabs }
    }

    pub fn serialize(&self) -> String {
        self.tabs
            .iter()
            .map(|(t, b)| format!("{t}::{b}"))
            .collect::<Vec<_>>()
            .join("\n|||\n")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountdownData {
    pub title: String,
    pub target_date: String,
    pub days_remaining: i32,
}

impl CountdownData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::Countdown.default_payload()
        } else {
            raw
        };
        let parts: Vec<&str> = src.split('|').map(str::trim).collect();
        let title = parts
            .first()
            .filter(|s| !s.is_empty())
            .copied()
            .unwrap_or("里程碑倒计时")
            .to_string();
        let target_date = parts
            .get(1)
            .filter(|s| !s.is_empty())
            .copied()
            .unwrap_or("2026-12-31")
            .to_string();
        let days_remaining = parts
            .get(2)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(14);
        Self {
            title,
            target_date,
            days_remaining,
        }
    }

    pub fn serialize(&self) -> String {
        format!("{}|{}|{}", self.title, self.target_date, self.days_remaining)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaCardData {
    pub title: String,
    pub url: String,
    pub meta_a: String,
    pub meta_b: String,
}

impl MediaCardData {
    pub fn parse(kind: BlockKind, raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            kind.default_payload()
        } else {
            raw
        };
        let parts: Vec<&str> = src.split('|').map(str::trim).collect();
        Self {
            title: parts.first().copied().unwrap_or("未命名媒体").to_string(),
            url: parts.get(1).copied().unwrap_or("").to_string(),
            meta_a: parts.get(2).copied().unwrap_or("").to_string(),
            meta_b: parts.get(3).copied().unwrap_or("").to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncedBlockData {
    pub sync_id: String,
    pub source_doc: String,
    pub body: String,
}

impl SyncedBlockData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::SyncedBlock.default_payload()
        } else {
            raw
        };
        let parts: Vec<&str> = src.splitn(3, '|').map(str::trim).collect();
        match parts.as_slice() {
            [id, source, body] => Self {
                sync_id: (*id).to_string(),
                source_doc: (*source).to_string(),
                body: (*body).to_string(),
            },
            [id, body] => Self {
                sync_id: (*id).to_string(),
                source_doc: "当前文档".to_string(),
                body: (*body).to_string(),
            },
            _ => Self {
                sync_id: "sync-block-1".to_string(),
                source_doc: "当前文档".to_string(),
                body: src.to_string(),
            },
        }
    }

    pub fn serialize(&self) -> String {
        format!("{}|{}|{}", self.sync_id, self.source_doc, self.body)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPreviewData {
    pub title: String,
    pub url: String,
    pub domain: String,
    pub excerpt: String,
}

impl LinkPreviewData {
    pub fn parse(raw: &str) -> Self {
        let src = if raw.trim().is_empty() {
            BlockKind::LinkPreview.default_payload()
        } else {
            raw
        };
        let parts: Vec<&str> = src.splitn(4, '|').map(str::trim).collect();
        let title = parts.first().copied().unwrap_or("网页书签").to_string();
        let url = parts
            .get(1)
            .copied()
            .unwrap_or("https://openlark.dev")
            .to_string();
        let domain = parts
            .get(2)
            .filter(|s| !s.is_empty())
            .copied()
            .unwrap_or("openlark.dev")
            .to_string();
        let excerpt = parts.get(3).copied().unwrap_or("").to_string();
        Self {
            title,
            url,
            domain,
            excerpt,
        }
    }
}

/// Format LaTeX into a clean styled Unicode preview string for the Math block renderer.
pub fn format_latex_preview(latex: &str) -> String {
    let src = if latex.trim().is_empty() {
        BlockKind::Math.default_payload()
    } else {
        latex.trim()
    };
    let mut out = src.to_string();
    let replacements = [
        (r"\sum", "∑"),
        (r"\prod", "∏"),
        (r"\int", "∫"),
        (r"\infty", "∞"),
        (r"\sqrt", "√"),
        (r"\alpha", "α"),
        (r"\beta", "β"),
        (r"\gamma", "γ"),
        (r"\delta", "δ"),
        (r"\lambda", "λ"),
        (r"\pi", "π"),
        (r"\sigma", "σ"),
        (r"\theta", "θ"),
        (r"\omega", "ω"),
        (r"\pm", "±"),
        (r"\times", "×"),
        (r"\cdot", "·"),
        (r"\leq", "≤"),
        (r"\geq", "≥"),
        (r"\neq", "≠"),
        (r"\approx", "≈"),
        (r"\rightarrow", "→"),
        (r"\Rightarrow", "⇒"),
        (r"\in", "∈"),
        (r"\forall", "∀"),
        (r"\exists", "∃"),
    ];
    for (k, v) in replacements {
        out = out.replace(k, v);
    }
    // Simplify simple \frac{a}{b} -> (a)/(b)
    while let Some(pos) = out.find(r"\frac{") {
        let rest = &out[pos + 6..];
        let Some(end_a) = rest.find('}') else { break };
        let num = &rest[..end_a];
        let after_a = &rest[end_a + 1..];
        let Some(after_open_b) = after_a.strip_prefix('{') else {
            break;
        };
        let Some(end_b) = after_open_b.find('}') else {
            break;
        };
        let den = &after_open_b[..end_b];
        let total_len = 6 + end_a + 1 + 1 + end_b + 1;
        let replacement = format!("({num}) / ({den})");
        out.replace_range(pos..pos + total_len, &replacement);
    }
    out.replace(['{', '}'], "")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalloutTone {
    Blue,
    Green,
    Yellow,
    Red,
    Gray,
}

#[derive(Debug, Clone, Copy)]
pub struct CalloutPalette {
    pub bg: Color,
    pub border: Color,
    pub accent: Color,
}

impl CalloutTone {
    pub const ALL: [CalloutTone; 5] = [
        Self::Blue,
        Self::Green,
        Self::Yellow,
        Self::Red,
        Self::Gray,
    ];

    pub fn palette(self, dark: bool) -> CalloutPalette {
        match (self, dark) {
            (Self::Blue, false) => CalloutPalette {
                bg: Color::rgb_u8(238, 244, 255),     // #EEF4FF
                border: Color::rgb_u8(199, 216, 255), // #C7D8FF
                accent: Color::rgb_u8(51, 112, 255),  // #3370FF
            },
            (Self::Blue, true) => CalloutPalette {
                bg: Color::rgb_u8(25, 42, 74),
                border: Color::rgb_u8(48, 79, 138),
                accent: Color::rgb_u8(94, 148, 255),
            },
            (Self::Green, false) => CalloutPalette {
                bg: Color::rgb_u8(232, 247, 238),     // #E8F7EE
                border: Color::rgb_u8(183, 232, 202), // #B7E8CA
                accent: Color::rgb_u8(0, 180, 42),    // #00B42A
            },
            (Self::Green, true) => CalloutPalette {
                bg: Color::rgb_u8(22, 54, 34),
                border: Color::rgb_u8(38, 96, 59),
                accent: Color::rgb_u8(54, 211, 96),
            },
            (Self::Yellow, false) => CalloutPalette {
                bg: Color::rgb_u8(255, 247, 230),     // #FFF7E6
                border: Color::rgb_u8(255, 224, 163), // #FFE0A3
                accent: Color::rgb_u8(255, 136, 0),   // #FF8800
            },
            (Self::Yellow, true) => CalloutPalette {
                bg: Color::rgb_u8(59, 44, 20),
                border: Color::rgb_u8(105, 76, 30),
                accent: Color::rgb_u8(255, 169, 64),
            },
            (Self::Red, false) => CalloutPalette {
                bg: Color::rgb_u8(255, 236, 232),     // #FFECE8
                border: Color::rgb_u8(255, 204, 194), // #FFCCC2
                accent: Color::rgb_u8(245, 74, 69),   // #F54A45
            },
            (Self::Red, true) => CalloutPalette {
                bg: Color::rgb_u8(64, 28, 28),
                border: Color::rgb_u8(112, 46, 46),
                accent: Color::rgb_u8(255, 108, 102),
            },
            (Self::Gray, false) => CalloutPalette {
                bg: Color::rgb_u8(242, 243, 245),     // #F2F3F5
                border: Color::rgb_u8(222, 224, 227), // #DEE0E3
                accent: Color::rgb_u8(100, 106, 115), // #646A73
            },
            (Self::Gray, true) => CalloutPalette {
                bg: Color::rgb_u8(38, 41, 46),
                border: Color::rgb_u8(68, 73, 82),
                accent: Color::rgb_u8(154, 160, 170),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct DocBlock {
    pub id: u64,
    pub kind: BlockKind,
    pub checked: bool,
    pub callout_tone: CalloutTone,
    pub code_lang: String,
    pub text: String,
    pub caret: usize,
    pub focus_handle: FocusHandle,
}

impl DocBlock {
    pub fn new(id: u64, kind: BlockKind, text: impl Into<String>) -> Self {
        let mut text = text.into();
        if text.is_empty() && kind.is_rich() {
            text = kind.default_payload().to_string();
        }
        let caret = text.len();
        Self {
            id,
            kind,
            checked: false,
            callout_tone: CalloutTone::Blue,
            code_lang: if kind == BlockKind::Code {
                "rust".to_string()
            } else if kind == BlockKind::Mermaid {
                "mermaid".to_string()
            } else if kind == BlockKind::OpenPencil {
                "openpencil".to_string()
            } else {
                String::new()
            },
            text,
            caret,
            focus_handle: FocusHandle::new(),
        }
    }

    pub fn clamp_caret(&mut self) {
        let mut idx = self.caret.min(self.text.len());
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        self.caret = idx;
    }

    pub fn insert_str(&mut self, s: &str) {
        self.clamp_caret();
        self.text.insert_str(self.caret, s);
        self.caret += s.len();
    }

    /// Delete one scalar character before the caret. Returns `false` if already at offset 0.
    pub fn backspace(&mut self) -> bool {
        self.clamp_caret();
        if self.caret == 0 {
            return false;
        }
        if let Some((prev_idx, _)) = self.text[..self.caret].char_indices().next_back() {
            self.text.replace_range(prev_idx..self.caret, "");
            self.caret = prev_idx;
        }
        true
    }

    /// Delete trailing whitespace and the preceding word/run before the caret (`Option+Backspace`).
    pub fn backspace_word(&mut self) -> bool {
        self.clamp_caret();
        if self.caret == 0 {
            return false;
        }
        let mut cut = self.caret;
        while cut > 0 {
            let Some((prev_idx, ch)) = self.text[..cut].char_indices().next_back() else {
                break;
            };
            if ch.is_whitespace() {
                cut = prev_idx;
            } else {
                break;
            }
        }
        while cut > 0 {
            let Some((prev_idx, ch)) = self.text[..cut].char_indices().next_back() else {
                break;
            };
            if ch.is_whitespace() {
                break;
            }
            cut = prev_idx;
        }
        if cut == self.caret {
            return self.backspace();
        }
        self.text.replace_range(cut..self.caret, "");
        self.caret = cut;
        true
    }

    /// Delete from the start of the block up to the caret (`Cmd+Backspace`).
    pub fn delete_to_line_start(&mut self) -> bool {
        self.clamp_caret();
        if self.caret == 0 {
            return false;
        }
        self.text.replace_range(0..self.caret, "");
        self.caret = 0;
        true
    }

    pub fn delete_forward(&mut self) {
        self.clamp_caret();
        if self.caret >= self.text.len() {
            return;
        }
        if let Some(ch) = self.text[self.caret..].chars().next() {
            let end = self.caret + ch.len_utf8();
            self.text.replace_range(self.caret..end, "");
        }
    }

    pub fn move_left(&mut self) {
        self.clamp_caret();
        if self.caret > 0 {
            if let Some((prev_idx, _)) = self.text[..self.caret].char_indices().next_back() {
                self.caret = prev_idx;
            }
        }
    }

    pub fn move_right(&mut self) {
        self.clamp_caret();
        if self.caret < self.text.len() {
            if let Some(ch) = self.text[self.caret..].chars().next() {
                self.caret += ch.len_utf8();
            }
        }
    }

    pub fn move_home(&mut self) {
        self.caret = 0;
    }

    pub fn move_end(&mut self) {
        self.caret = self.text.len();
    }

    pub fn text_before_caret(&self) -> &str {
        let mut idx = self.caret.min(self.text.len());
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        &self.text[..idx]
    }

    pub fn text_after_caret(&self) -> &str {
        let mut idx = self.caret.min(self.text.len());
        while idx > 0 && !self.text.is_char_boundary(idx) {
            idx -= 1;
        }
        &self.text[idx..]
    }

    /// Split this block's text at the caret and return the tail substring.
    pub fn split_at_caret(&mut self) -> String {
        self.clamp_caret();
        let tail = self.text[self.caret..].to_string();
        self.text.truncate(self.caret);
        tail
    }

    /// Trigger OpenLark-style Markdown auto-formatting when Space is pressed on a prefix.
    pub fn try_markdown_shortcut(&mut self) -> Option<BlockKind> {
        if self.kind != BlockKind::Paragraph {
            return None;
        }
        let trimmed = self.text.as_str();
        let mut mark_checked = false;
        let matched = match trimmed {
            "#" => Some(BlockKind::Heading1),
            "##" => Some(BlockKind::Heading2),
            "###" => Some(BlockKind::Heading3),
            "-" | "*" => Some(BlockKind::Bullet),
            "1." => Some(BlockKind::Ordered),
            "[]" | "[ ]" => Some(BlockKind::Todo),
            "[x]" | "[X]" => {
                mark_checked = true;
                Some(BlockKind::Todo)
            }
            "!" => Some(BlockKind::Callout),
            ">" => Some(BlockKind::Quote),
            "---" | "***" => Some(BlockKind::Divider),
            "```" => Some(BlockKind::Code),
            "```mermaid" => Some(BlockKind::Mermaid),
            "```openpencil" | "```op" => Some(BlockKind::OpenPencil),
            "$$" => Some(BlockKind::Math),
            _ => None,
        }?;

        self.kind = matched;
        self.checked = mark_checked;
        if matched.is_rich() {
            self.text = matched.default_payload().to_string();
            self.caret = self.text.len();
        } else {
            self.text.clear();
            self.caret = 0;
        }
        if matched == BlockKind::Code && self.code_lang.is_empty() {
            self.code_lang = "rust".to_string();
        } else if matched == BlockKind::Mermaid {
            self.code_lang = "mermaid".to_string();
        } else if matched == BlockKind::OpenPencil {
            self.code_lang = "openpencil".to_string();
        }
        Some(matched)
    }

    /// Extract active slash-command query (text after leading `/`).
    pub fn slash_query(&self) -> Option<&str> {
        self.text.strip_prefix('/')
    }
}

fn alloc_id(next_id: &mut u64) -> u64 {
    let id = (*next_id).max(1);
    *next_id = id + 1;
    id
}

fn parse_container_block(lines: &[&str], start: usize) -> (String, usize) {
    let mut body = Vec::new();
    let mut i = start;
    while i < lines.len() {
        if lines[i].trim() == ":::" {
            i += 1;
            break;
        }
        body.push(lines[i]);
        i += 1;
    }
    (body.join("\n"), i)
}

/// Parse persisted Markdown (+ optional document callout banner) into WYSIWYG `DocBlock`s.
pub fn parse_doc_to_blocks(
    markdown: &str,
    callout: Option<&str>,
    next_id: &mut u64,
) -> Vec<DocBlock> {
    let mut blocks = Vec::new();
    // A frontmatter header is one source block. Parsing each line as normal
    // Markdown would turn YAML lists into bullets and discard indentation.
    let fields = openlark_core::knowledge::properties::Properties::parse(markdown);
    let markdown = if fields.body != 0 && !fields.fields.is_empty() {
        let raw = markdown[..fields.body].trim_end_matches(['\r', '\n']);
        blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Paragraph, raw));
        &markdown[fields.body..]
    } else {
        markdown
    };
    if let Some(c) = callout {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, trimmed);
            b.callout_tone = CalloutTone::Blue;
            blocks.push(b);
        }
    }

    let lines: Vec<&str> = markdown.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        // Fenced code or Mermaid block
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_string();
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                if lines[i].trim().starts_with("```") {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            if lang.eq_ignore_ascii_case("mermaid") {
                let b = DocBlock::new(
                    alloc_id(next_id),
                    BlockKind::Mermaid,
                    code_lines.join("\n"),
                );
                blocks.push(b);
            } else if lang.eq_ignore_ascii_case("openpencil") || lang.eq_ignore_ascii_case("op") {
                let b = DocBlock::new(
                    alloc_id(next_id),
                    BlockKind::OpenPencil,
                    code_lines.join("\n"),
                );
                blocks.push(b);
            } else {
                let mut b =
                    DocBlock::new(alloc_id(next_id), BlockKind::Code, code_lines.join("\n"));
                b.code_lang = if lang.is_empty() {
                    "text".to_string()
                } else {
                    lang
                };
                blocks.push(b);
            }
            continue;
        }

        // Display LaTeX math block: $$ ... $$
        if trimmed == "$$" {
            let mut math_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                if lines[i].trim() == "$$" {
                    i += 1;
                    break;
                }
                math_lines.push(lines[i]);
                i += 1;
            }
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Math,
                math_lines.join("\n"),
            ));
            continue;
        }
        if let Some(inner) = trimmed
            .strip_prefix("$$")
            .and_then(|s| s.strip_suffix("$$"))
        {
            if !inner.trim().is_empty() {
                blocks.push(DocBlock::new(
                    alloc_id(next_id),
                    BlockKind::Math,
                    inner.trim(),
                ));
                i += 1;
                continue;
            }
        }

        // Container directives: :::columns, :::poll, :::tabs, :::synced
        if trimmed == ":::columns" {
            let (body, next_i) = parse_container_block(&lines, i + 1);
            blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Columns, body));
            i = next_i;
            continue;
        }
        if trimmed == ":::poll" {
            let (body, next_i) = parse_container_block(&lines, i + 1);
            blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Poll, body));
            i = next_i;
            continue;
        }
        if trimmed == ":::tabs" {
            let (body, next_i) = parse_container_block(&lines, i + 1);
            blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Tabs, body));
            i = next_i;
            continue;
        }
        if trimmed == ":::synced" {
            let (body, next_i) = parse_container_block(&lines, i + 1);
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::SyncedBlock,
                body,
            ));
            i = next_i;
            continue;
        }

        // Markdown pipe table -> CollabTable
        if trimmed.starts_with('|')
            && trimmed.ends_with('|')
            && i + 1 < lines.len()
            && lines[i + 1].trim().starts_with('|')
            && lines[i + 1].contains("---")
        {
            let mut tbl_lines = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('|') {
                tbl_lines.push(lines[i].trim());
                i += 1;
            }
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::CollabTable,
                tbl_lines.join("\n"),
            ));
            continue;
        }

        i += 1;
        if trimmed.is_empty() {
            continue;
        }

        // Single-line rich directives
        if let Some(rest) = trimmed
            .strip_prefix(":::audio ")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Audio,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix(":::video ")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Video,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix(":::file ")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::FileAttachment,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix(":::countdown ")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Countdown,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix(":::bookmark ")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::LinkPreview,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix(":::toc")
            .and_then(|s| s.strip_suffix(":::"))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::SubpageToc,
                rest.trim(),
            ));
            continue;
        }

        // Markdown image syntax: ![alt](url "caption")
        if let Some(after_bang) = trimmed.strip_prefix("![") {
            if let Some((alt, rest)) = after_bang.split_once("](") {
                if let Some(inside) = rest.strip_suffix(')') {
                    let (url, caption) = if let Some((u, cap)) = inside.split_once(" \"") {
                        (u.trim(), cap.trim_end_matches('"'))
                    } else {
                        (inside.trim(), "")
                    };
                    let payload = format!("{alt}|{url}|{caption}|680");
                    blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Image, payload));
                    continue;
                }
            }
        }

        if trimmed == "---" || trimmed == "***" {
            blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Divider, ""));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Heading3,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Heading2,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Heading1,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Todo, rest.trim());
            b.checked = true;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Todo,
                rest.trim(),
            ));
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Bullet,
                rest.trim(),
            ));
            continue;
        }
        if let Some((num, rest)) = trimmed.split_once(". ") {
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                blocks.push(DocBlock::new(
                    alloc_id(next_id),
                    BlockKind::Ordered,
                    rest.trim(),
                ));
                continue;
            }
        }
        if let Some(rest) = trimmed.strip_prefix("> [!NOTE] ") {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, rest.trim());
            b.callout_tone = CalloutTone::Blue;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> [!TIP] ") {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, rest.trim());
            b.callout_tone = CalloutTone::Green;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> [!WARNING] ") {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, rest.trim());
            b.callout_tone = CalloutTone::Yellow;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> [!CAUTION] ") {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, rest.trim());
            b.callout_tone = CalloutTone::Red;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("> [!GRAY] ")
            .or_else(|| trimmed.strip_prefix("> [!INFO] "))
        {
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Callout, rest.trim());
            b.callout_tone = CalloutTone::Gray;
            blocks.push(b);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(DocBlock::new(
                alloc_id(next_id),
                BlockKind::Quote,
                rest.trim(),
            ));
            continue;
        }

        blocks.push(DocBlock::new(
            alloc_id(next_id),
            BlockKind::Paragraph,
            trimmed,
        ));
    }

    if blocks.is_empty() {
        blocks.push(DocBlock::new(alloc_id(next_id), BlockKind::Paragraph, ""));
    }
    blocks
}

/// Serialize live WYSIWYG blocks back to clean Markdown for persistence & search indexing.
pub fn serialize_blocks_to_markdown(blocks: &[DocBlock]) -> String {
    let mut out = Vec::with_capacity(blocks.len());
    let mut ordered_num = 0usize;

    for block in blocks {
        if block.kind != BlockKind::Ordered {
            ordered_num = 0;
        }
        let line = match block.kind {
            BlockKind::Paragraph => block.text.clone(),
            BlockKind::Heading1 => format!("# {}", block.text),
            BlockKind::Heading2 => format!("## {}", block.text),
            BlockKind::Heading3 => format!("### {}", block.text),
            BlockKind::Todo => {
                if block.checked {
                    format!("- [x] {}", block.text)
                } else {
                    format!("- [ ] {}", block.text)
                }
            }
            BlockKind::Bullet => format!("- {}", block.text),
            BlockKind::Ordered => {
                ordered_num += 1;
                format!("{ordered_num}. {}", block.text)
            }
            BlockKind::Callout => {
                let tag = match block.callout_tone {
                    CalloutTone::Green => "[!TIP]",
                    CalloutTone::Yellow => "[!WARNING]",
                    CalloutTone::Red => "[!CAUTION]",
                    CalloutTone::Gray => "[!GRAY]",
                    CalloutTone::Blue => "[!NOTE]",
                };
                format!("> {tag} {}", block.text)
            }
            BlockKind::Quote => format!("> {}", block.text),
            BlockKind::Code => {
                let lang = if block.code_lang.trim().is_empty() {
                    "text"
                } else {
                    block.code_lang.trim()
                };
                format!("```{lang}\n{}\n```", block.text)
            }
            BlockKind::Divider => "---".to_string(),
            BlockKind::CollabTable => CollabTableData::parse(&block.text).to_markdown(),
            BlockKind::Columns => format!(":::columns\n{}\n:::", block.text),
            BlockKind::Math => format!("$$\n{}\n$$", block.text),
            BlockKind::Mermaid => format!("```mermaid\n{}\n```", block.text),
            BlockKind::Image => {
                let m = MediaCardData::parse(BlockKind::Image, &block.text);
                if m.meta_a.is_empty() {
                    format!("![{}]({})", m.title, m.url)
                } else {
                    format!("![{}]({} \"{}\")", m.title, m.url, m.meta_a)
                }
            }
            BlockKind::Audio => format!(":::audio {} :::", block.text),
            BlockKind::Video => format!(":::video {} :::", block.text),
            BlockKind::FileAttachment => format!(":::file {} :::", block.text),
            BlockKind::Poll => format!(":::poll\n{}\n:::", block.text),
            BlockKind::Countdown => format!(":::countdown {} :::", block.text),
            BlockKind::Tabs => format!(":::tabs\n{}\n:::", block.text),
            BlockKind::SyncedBlock => format!(":::synced\n{}\n:::", block.text),
            BlockKind::LinkPreview => format!(":::bookmark {} :::", block.text),
            BlockKind::SubpageToc => format!(":::toc {} :::", block.text),
            BlockKind::OpenPencil => format!("```openpencil\n{}\n```", block.text),
        };
        out.push(line);
    }

    out.join("\n\n")
}

#[derive(Debug, Clone, Copy)]
pub struct SlashMenuItem {
    pub kind: BlockKind,
    pub group: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
    pub keywords: &'static str,
}

const CORE_SLASH_CATALOG: [SlashMenuItem; 11] = [
    SlashMenuItem {
        kind: BlockKind::Paragraph,
        group: "基础块",
        label: "正文",
        shortcut: "",
        keywords: "p text paragraph zw zhengwen",
    },
    SlashMenuItem {
        kind: BlockKind::Heading1,
        group: "基础块",
        label: "标题 1",
        shortcut: "#",
        keywords: "h1 heading1 biaoti",
    },
    SlashMenuItem {
        kind: BlockKind::Heading2,
        group: "基础块",
        label: "标题 2",
        shortcut: "##",
        keywords: "h2 heading2 biaoti",
    },
    SlashMenuItem {
        kind: BlockKind::Heading3,
        group: "基础块",
        label: "标题 3",
        shortcut: "###",
        keywords: "h3 heading3 biaoti",
    },
    SlashMenuItem {
        kind: BlockKind::Todo,
        group: "基础块",
        label: "待办",
        shortcut: "[]",
        keywords: "todo task check daiban",
    },
    SlashMenuItem {
        kind: BlockKind::Bullet,
        group: "基础块",
        label: "无序列表",
        shortcut: "-",
        keywords: "ul bullet list wuxu",
    },
    SlashMenuItem {
        kind: BlockKind::Ordered,
        group: "基础块",
        label: "有序列表",
        shortcut: "1.",
        keywords: "ol ordered list youxu",
    },
    SlashMenuItem {
        kind: BlockKind::Callout,
        group: "常用组件",
        label: "高亮块",
        shortcut: "!",
        keywords: "callout note tip gaoliang",
    },
    SlashMenuItem {
        kind: BlockKind::Quote,
        group: "常用组件",
        label: "引用",
        shortcut: ">",
        keywords: "quote blockquote yinyong",
    },
    SlashMenuItem {
        kind: BlockKind::Code,
        group: "常用组件",
        label: "代码块",
        shortcut: "```",
        keywords: "code snippet daima",
    },
    SlashMenuItem {
        kind: BlockKind::Divider,
        group: "常用组件",
        label: "分割线",
        shortcut: "---",
        keywords: "hr divider line fengexian",
    },
];

const RICH_SLASH_CATALOG: [SlashMenuItem; 15] = [
    SlashMenuItem {
        kind: BlockKind::CollabTable,
        group: "布局与数据",
        label: "协同表格",
        shortcut: "|",
        keywords: "table grid collab biaoge",
    },
    SlashMenuItem {
        kind: BlockKind::Columns,
        group: "布局与数据",
        label: "分栏布局",
        shortcut: "2col",
        keywords: "columns col layout multi fenlan",
    },
    SlashMenuItem {
        kind: BlockKind::Tabs,
        group: "布局与数据",
        label: "标签页",
        shortcut: "tabs",
        keywords: "tabs switcher panel biaoqianye",
    },
    SlashMenuItem {
        kind: BlockKind::SubpageToc,
        group: "布局与数据",
        label: "子页面目录",
        shortcut: "toc",
        keywords: "toc outline subpage mulu",
    },
    SlashMenuItem {
        kind: BlockKind::Math,
        group: "公式与图表",
        label: "数学公式",
        shortcut: "$$",
        keywords: "math latex formula equation gongshi",
    },
    SlashMenuItem {
        kind: BlockKind::Mermaid,
        group: "公式与图表",
        label: "Mermaid 图表",
        shortcut: "mermaid",
        keywords: "mermaid diagram flowchart whiteboard tubiao",
    },
    SlashMenuItem {
        kind: BlockKind::OpenPencil,
        group: "公式与图表",
        label: "OpenPencil 设计稿",
        shortcut: "op",
        keywords: "openpencil op design 设计 sheji vector prototype",
    },
    SlashMenuItem {
        kind: BlockKind::Image,
        group: "媒体与文件",
        label: "图片",
        shortcut: "img",
        keywords: "image img photo picture tupian",
    },
    SlashMenuItem {
        kind: BlockKind::Audio,
        group: "媒体与文件",
        label: "音频",
        shortcut: "audio",
        keywords: "audio sound voice mp3 yinpin",
    },
    SlashMenuItem {
        kind: BlockKind::Video,
        group: "媒体与文件",
        label: "视频",
        shortcut: "video",
        keywords: "video movie mp4 shipin",
    },
    SlashMenuItem {
        kind: BlockKind::FileAttachment,
        group: "媒体与文件",
        label: "文件附件",
        shortcut: "file",
        keywords: "file attachment pdf upload fujian",
    },
    SlashMenuItem {
        kind: BlockKind::Poll,
        group: "互动与协同",
        label: "投票",
        shortcut: "poll",
        keywords: "poll vote ballot toupiao",
    },
    SlashMenuItem {
        kind: BlockKind::Countdown,
        group: "互动与协同",
        label: "倒计时",
        shortcut: "timer",
        keywords: "countdown timer deadline daojishi",
    },
    SlashMenuItem {
        kind: BlockKind::SyncedBlock,
        group: "互动与协同",
        label: "同步块",
        shortcut: "sync",
        keywords: "synced sync reusable tongbukuai",
    },
    SlashMenuItem {
        kind: BlockKind::LinkPreview,
        group: "互动与协同",
        label: "链接预览卡片",
        shortcut: "link",
        keywords: "link bookmark preview url lianjie shuqian",
    },
];

/// Full catalog of all 26 slash-command items (11 core + 15 rich blocks).
pub fn all_slash_menu_items(query: &str) -> Vec<SlashMenuItem> {
    let q = query.trim().to_ascii_lowercase();
    let iter = CORE_SLASH_CATALOG
        .iter()
        .chain(RICH_SLASH_CATALOG.iter())
        .copied();
    if q.is_empty() {
        return iter.collect();
    }
    iter.filter(|it| {
        it.label.to_ascii_lowercase().contains(&q)
            || it.keywords.contains(&q)
            || it.shortcut.contains(&q)
    })
    .collect()
}

/// Slash-menu lookup across all 26 core + rich block kinds.
pub fn slash_menu_items(query: &str) -> Vec<SlashMenuItem> {
    all_slash_menu_items(query)
}
