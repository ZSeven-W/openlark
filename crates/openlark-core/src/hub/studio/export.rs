use super::*;
use openlark_ooxml::{export_slides_to_pptx, PptxSlide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    Markdown,
    Pdf,
    Pptx,
}
impl FileFormat {
    pub const ALL: [Self; 3] = [Self::Markdown, Self::Pdf, Self::Pptx];
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Pdf => "pdf",
            Self::Pptx => "pptx",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Pdf => "PDF",
            Self::Pptx => "PPTX",
        }
    }
}
pub struct Export {
    pub format: FileFormat,
    pub bytes: Vec<u8>,
}

pub(super) fn chunks(value: &str, max: usize) -> Vec<String> {
    let mut lines = vec![];
    let mut line = String::new();
    let mut n = 0;
    for ch in value.chars() {
        let len = if ch.is_ascii() { 1 } else { 2 };
        if n + len > max || (ch == '\n' && n > max / 2) {
            lines.push(std::mem::take(&mut line));
            n = 0;
        }
        line.push(ch);
        n += len;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// A quote from an imported file must not turn into an active HTML fragment,
/// image fetch, embed, heading, or another notebook directive when saved.
fn plain(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace("](", "] (")
        .replace("[[", "[ [")
        .replace("![", "! [")
        .replace("```", "` ` `")
        .replace("~~~", "~ ~ ~")
        .replace(['\n', '\r', '\t'], " ")
}
impl Projection {
    pub fn markdown(&self) -> String {
        let mut md = format!("# {}\n\n", plain(&self.title));
        for (i, r) in self.rows.iter().enumerate() {
            md.push_str(&format!("## {}. {}\n\n", i + 1, plain(&r.heading)));
            let prefix = if self.kind == Kind::Tasks {
                "- [ ] "
            } else {
                ""
            };
            md.push_str(prefix);
            md.push_str(&plain(&r.text));
            md.push_str("\n\n↳ ");
            md.push_str(&plain(&r.citation));
            md.push_str("\n\n");
        }
        md
    }
    pub fn warnings(&self, en: bool) -> Vec<&'static str> {
        let mut out = vec![];
        if self.rows.iter().any(|r| {
            r.text.contains('\n')
                || r.text.contains('<')
                || r.text.contains("](")
                || r.text.contains("[[")
        }) {
            out.push(if en {
                "Markdown flattens line breaks and escapes active links and markup."
            } else {
                "Markdown 会合并段内换行，链接和标记按静态文本处理。"
            });
        }
        if self.rows.iter().any(|r| {
            [&r.text, &r.heading, &r.citation]
                .iter()
                .any(|s| s.chars().any(|ch| ch as u32 > 0xffff))
        }) {
            out.push(if en {
                "PDF substitutes unsupported supplementary characters with a square."
            } else {
                "PDF 中部分表情和扩展字符将显示为方框。"
            });
        }
        if self.rows.iter().any(|r| chunks(&r.text, 280).len() > 1) {
            out.push(if en {
                "Long paragraphs continue on additional slides."
            } else {
                "较长段落会拆成多页幻灯片。"
            });
        }
        out.push(if en {
            "Static citations keep their labels. Live links, media and attachments are omitted."
        } else {
            "出处保留为文字，不包含实时链接、原附件和媒体文件。"
        });
        out
    }
    pub fn export(&self, format: FileFormat) -> Result<Export> {
        if self.rows.is_empty()
            || self.rows.len() > 96
            || serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > 192 * 1024
        {
            return Err("Unexpected report size".into());
        }
        let bytes = match format {
            FileFormat::Markdown => self.markdown().into_bytes(),
            FileFormat::Pdf => pdf::report(self),
            FileFormat::Pptx => {
                let mut pages = vec![];
                for row in &self.rows {
                    for part in chunks(&row.text, 280) {
                        pages.push(PptxSlide {
                            title: row.heading.clone(),
                            body: format!("{}\n\n{}", part.trim(), row.citation),
                            background: "#FFFFFF".into(),
                            ..Default::default()
                        })
                    }
                }
                export_slides_to_pptx(&pages).map_err(|e| e.to_string())?
            }
        };
        Ok(Export { format, bytes })
    }
}
