//! WYSIWYG OpenLark-style Block Editor model, Markdown round-trip codec,
//! inline shortcut parser, and Slash Command menu catalog.

use jian_ui::{Color, FocusHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

impl BlockKind {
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
        }
    }

    pub fn is_list(self) -> bool {
        matches!(self, Self::Todo | Self::Bullet | Self::Ordered)
    }

    pub fn is_heading(self) -> bool {
        matches!(self, Self::Heading1 | Self::Heading2 | Self::Heading3)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        let text = text.into();
        let caret = text.len();
        Self {
            id,
            kind,
            checked: false,
            callout_tone: CalloutTone::Blue,
            code_lang: if kind == BlockKind::Code {
                "rust".to_string()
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
            _ => None,
        }?;

        self.kind = matched;
        self.checked = mark_checked;
        self.text.clear();
        self.caret = 0;
        if matched == BlockKind::Code && self.code_lang.is_empty() {
            self.code_lang = "rust".to_string();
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

/// Parse persisted Markdown (+ optional document callout banner) into WYSIWYG `DocBlock`s.
pub fn parse_doc_to_blocks(
    markdown: &str,
    callout: Option<&str>,
    next_id: &mut u64,
) -> Vec<DocBlock> {
    let mut blocks = Vec::new();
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
            let mut b = DocBlock::new(alloc_id(next_id), BlockKind::Code, code_lines.join("\n"));
            b.code_lang = if lang.is_empty() {
                "text".to_string()
            } else {
                lang
            };
            blocks.push(b);
            continue;
        }

        i += 1;
        if trimmed.is_empty() {
            continue;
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

const SLASH_CATALOG: [SlashMenuItem; 11] = [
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

pub fn slash_menu_items(query: &str) -> Vec<SlashMenuItem> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return SLASH_CATALOG.to_vec();
    }
    SLASH_CATALOG
        .iter()
        .copied()
        .filter(|it| {
            it.label.to_ascii_lowercase().contains(&q)
                || it.keywords.contains(&q)
                || it.shortcut.contains(&q)
        })
        .collect()
}
