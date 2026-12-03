use std::collections::BTreeMap;

use jian_kit::prelude::*;
use jian_ui::prelude::*;

use openlark_core::model::NavModule;
use openlark_core::responsive::{LayoutMode, LayoutProfile};
use openlark_ooxml::{
    build_docx, export_slides_to_pptx, extract_text_for_index, inspect_image_info, parse_docx,
    parse_markdown, parse_pptx_to_slides, read_xlsx, write_xlsx, PptxSlide, SlideLayout, XlsxCell,
    XlsxScalar, XlsxSheet, XlsxWorkbook,
};

use crate::app_view::OpenLarkAppView;
use crate::i18n::{t, Locale};
use crate::icons;
use crate::theme::OpenLarkTheme;

// ─────────────────────────────────────────────────────────────────────────────
// Background Upload Queue State
// ─────────────────────────────────────────────────────────────────────────────

/// Lifecycle status of a single Drive upload task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadStatus {
    Queued,
    Uploading,
    Paused,
    Completed,
    Failed,
}

impl UploadStatus {
    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Queued => t(locale, "upload.status.queued"),
            Self::Uploading => t(locale, "upload.status.uploading"),
            Self::Paused => t(locale, "upload.status.paused"),
            Self::Completed => t(locale, "upload.status.completed"),
            Self::Failed => t(locale, "upload.status.failed"),
        }
    }
}

/// One file item in the Drive background chunked upload queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveUploadItem {
    pub id: u64,
    pub filename: String,
    pub format: RichFileFormat,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub chunk_size: u64,
    pub status: UploadStatus,
    pub error_message: Option<String>,
}

impl DriveUploadItem {
    pub fn progress_pct(&self) -> u8 {
        if self.total_bytes == 0 {
            return 100;
        }
        ((self.uploaded_bytes.saturating_mul(100)) / self.total_bytes).min(100) as u8
    }
}

/// Drive background chunked upload queue state.
#[derive(Debug, Clone)]
pub struct DriveUploadQueueState {
    pub items: Vec<DriveUploadItem>,
    pub next_id: u64,
    pub sample_cursor: usize,
}

impl Default for DriveUploadQueueState {
    fn default() -> Self {
        Self {
            items: vec![
                DriveUploadItem {
                    id: 1,
                    filename: "Q4_Enterprise_Report.docx".to_string(),
                    format: RichFileFormat::Docx,
                    total_bytes: 2_400_000,
                    uploaded_bytes: 2_400_000,
                    chunk_size: 512_000,
                    status: UploadStatus::Completed,
                    error_message: None,
                },
                DriveUploadItem {
                    id: 2,
                    filename: "Revenue_Forecast_2026.xlsx".to_string(),
                    format: RichFileFormat::Xlsx,
                    total_bytes: 1_600_000,
                    uploaded_bytes: 960_000,
                    chunk_size: 400_000,
                    status: UploadStatus::Uploading,
                    error_message: None,
                },
                DriveUploadItem {
                    id: 3,
                    filename: "Product_Keynote.pptx".to_string(),
                    format: RichFileFormat::Pptx,
                    total_bytes: 4_800_000,
                    uploaded_bytes: 0,
                    chunk_size: 1_200_000,
                    status: UploadStatus::Queued,
                    error_message: None,
                },
                DriveUploadItem {
                    id: 4,
                    filename: "Demo_Walkthrough.mp4".to_string(),
                    format: RichFileFormat::Video,
                    total_bytes: 12_000_000,
                    uploaded_bytes: 3_000_000,
                    chunk_size: 3_000_000,
                    status: UploadStatus::Failed,
                    error_message: Some("Chunk #2 network timeout — click Retry".to_string()),
                },
            ],
            next_id: 5,
            sample_cursor: 0,
        }
    }
}

impl DriveUploadQueueState {
    /// Count of items currently queued or actively uploading.
    pub fn active_count(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.status, UploadStatus::Queued | UploadStatus::Uploading))
            .count()
    }

    /// Overall completion percentage across all tracked queue items.
    pub fn overall_progress_pct(&self) -> u8 {
        let total: u64 = self.items.iter().map(|i| i.total_bytes).sum();
        if total == 0 {
            return 100;
        }
        let done: u64 = self.items.iter().map(|i| i.uploaded_bytes).sum();
        ((done.saturating_mul(100)) / total).min(100) as u8
    }

    /// Enqueue a new file into the background chunked upload queue.
    pub fn enqueue_file(
        &mut self,
        filename: impl Into<String>,
        format: RichFileFormat,
        total_bytes: u64,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let chunk_size = (total_bytes / 4).max(64 * 1024);
        self.items.push(DriveUploadItem {
            id,
            filename: filename.into(),
            format,
            total_bytes: total_bytes.max(1024),
            uploaded_bytes: 0,
            chunk_size,
            status: UploadStatus::Queued,
            error_message: None,
        });
        id
    }

    /// Enqueue the next curated multi-format sample file (for quick UI testing).
    pub fn enqueue_next_sample(&mut self) -> u64 {
        const SAMPLES: [(&str, RichFileFormat, u64); 5] = [
            ("Architecture_Spec.pdf", RichFileFormat::Pdf, 3_200_000),
            ("Design_Banner.png", RichFileFormat::Image, 1_450_000),
            ("Sync_Engine.rs", RichFileFormat::Code, 96_000),
            ("Weekly_Podcast.mp3", RichFileFormat::Audio, 6_400_000),
            ("Release_Notes.md", RichFileFormat::Markdown, 48_000),
        ];
        let (name, fmt, size) = SAMPLES[self.sample_cursor % SAMPLES.len()];
        self.sample_cursor += 1;
        self.enqueue_file(name, fmt, size)
    }

    /// Advance chunked upload pipeline by one tick across active/queued tasks.
    /// Returns filenames that transitioned to `Completed` during this tick.
    pub fn advance_upload_tick(&mut self) -> Vec<(String, RichFileFormat, u64)> {
        let mut completed = Vec::new();
        for item in &mut self.items {
            match item.status {
                UploadStatus::Queued => {
                    item.status = UploadStatus::Uploading;
                    item.uploaded_bytes = (item.uploaded_bytes + item.chunk_size).min(item.total_bytes);
                    if item.uploaded_bytes >= item.total_bytes {
                        item.status = UploadStatus::Completed;
                        completed.push((item.filename.clone(), item.format, item.total_bytes));
                    }
                }
                UploadStatus::Uploading => {
                    item.uploaded_bytes = (item.uploaded_bytes + item.chunk_size).min(item.total_bytes);
                    if item.uploaded_bytes >= item.total_bytes {
                        item.status = UploadStatus::Completed;
                        completed.push((item.filename.clone(), item.format, item.total_bytes));
                    }
                }
                _ => {}
            }
        }
        completed
    }

    pub fn pause_item(&mut self, id: u64) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            if matches!(it.status, UploadStatus::Uploading | UploadStatus::Queued) {
                it.status = UploadStatus::Paused;
            }
        }
    }

    pub fn resume_item(&mut self, id: u64) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            if it.status == UploadStatus::Paused {
                it.status = UploadStatus::Uploading;
            }
        }
    }

    pub fn fail_item(&mut self, id: u64, reason: impl Into<String>) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            it.status = UploadStatus::Failed;
            it.error_message = Some(reason.into());
        }
    }

    pub fn retry_item(&mut self, id: u64) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            if it.status == UploadStatus::Failed {
                it.status = UploadStatus::Uploading;
                it.error_message = None;
            }
        }
    }

    pub fn remove_item(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
    }

    pub fn clear_completed(&mut self) {
        self.items.retain(|i| i.status != UploadStatus::Completed);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// All-Format Rich File Preview State & Real OOXML Extraction
// ─────────────────────────────────────────────────────────────────────────────

/// Supported file preview categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RichFileFormat {
    Markdown,
    Text,
    Code,
    Docx,
    Xlsx,
    Pptx,
    Pdf,
    Image,
    Audio,
    Video,
}

impl RichFileFormat {
    pub const ALL: [RichFileFormat; 10] = [
        Self::Markdown,
        Self::Text,
        Self::Code,
        Self::Docx,
        Self::Xlsx,
        Self::Pptx,
        Self::Pdf,
        Self::Image,
        Self::Audio,
        Self::Video,
    ];

    pub fn badge(self) -> &'static str {
        match self {
            Self::Markdown => "MD",
            Self::Text => "TXT",
            Self::Code => "CODE",
            Self::Docx => "DOCX",
            Self::Xlsx => "XLSX",
            Self::Pptx => "PPTX",
            Self::Pdf => "PDF",
            Self::Image => "IMAGE",
            Self::Audio => "AUDIO",
            Self::Video => "VIDEO",
        }
    }

    pub fn from_filename(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".md") || lower.ends_with(".markdown") {
            Self::Markdown
        } else if lower.ends_with(".docx") {
            Self::Docx
        } else if lower.ends_with(".xlsx") {
            Self::Xlsx
        } else if lower.ends_with(".pptx") {
            Self::Pptx
        } else if lower.ends_with(".pdf") {
            Self::Pdf
        } else if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".gif")
            || lower.ends_with(".webp")
        {
            Self::Image
        } else if lower.ends_with(".mp3") || lower.ends_with(".wav") || lower.ends_with(".flac") {
            Self::Audio
        } else if lower.ends_with(".mp4") || lower.ends_with(".mov") || lower.ends_with(".webm") {
            Self::Video
        } else if lower.ends_with(".rs")
            || lower.ends_with(".ts")
            || lower.ends_with(".tsx")
            || lower.ends_with(".py")
            || lower.ends_with(".json")
            || lower.ends_with(".toml")
            || lower.ends_with(".sql")
        {
            Self::Code
        } else {
            Self::Text
        }
    }
}

/// Previewable Drive file entry.
#[derive(Debug, Clone)]
pub struct PreviewFileItem {
    pub id: u64,
    pub linked_doc_id: Option<u64>,
    pub name: String,
    pub format: RichFileFormat,
    pub size_label: String,
    pub owner: String,
    pub updated_at: String,
    pub text_source: Option<String>,
    pub raw_bytes: Option<Vec<u8>>,
}

/// Syntax-tinted line category for Code/Markdown/Text preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyntaxLineTone {
    Normal,
    Heading,
    Keyword,
    Comment,
    StringLit,
}

/// Parsed & structured preview payload ready for rendering.
#[derive(Debug, Clone, PartialEq)]
pub enum StructuredPreview {
    CodeLines {
        language: String,
        lines: Vec<(usize, String, SyntaxLineTone)>,
    },
    DocxDocument {
        title: String,
        blocks: Vec<(String, String)>, // (kind, text)
        extracted_chars: usize,
    },
    XlsxWorkbook {
        sheet_names: Vec<String>,
        rows: Vec<Vec<String>>,
        total_cells: usize,
    },
    PptxDeck {
        slides: Vec<(String, String, String)>, // (title, body, notes)
    },
    PdfSummary {
        page_count: usize,
        extracted_text: String,
    },
    ImageCanvas {
        mime: String,
        width: u32,
        height: u32,
    },
    MediaPlayer {
        is_video: bool,
        duration_label: String,
        codec_label: String,
    },
}

/// State of the Drive Rich File Preview modal and built-in multi-format file shelf.
#[derive(Debug, Clone)]
pub struct FilePreviewState {
    pub open: bool,
    pub files: Vec<PreviewFileItem>,
    pub next_file_id: u64,
    pub active_file_id: Option<u64>,
    pub parsed_preview: Option<StructuredPreview>,
    pub media_playing: bool,
    pub media_muted: bool,
    pub media_progress_pct: u8,
    pub media_speed: f32,
    pub image_zoom_pct: u16,
    pub last_action_notice: Option<String>,
    pub scroll_y: f32,
}

impl Default for FilePreviewState {
    fn default() -> Self {
        let files = vec![
            PreviewFileItem {
                id: 1,
                linked_doc_id: None,
                name: "Architecture_Spec.docx".to_string(),
                format: RichFileFormat::Docx,
                size_label: "2.4 MB".to_string(),
                owner: "Kay".to_string(),
                updated_at: "今天 14:10".to_string(),
                text_source: Some(
                    "# OpenLark Pure-Rust Architecture\n\n## Core Pillars\n\n- Zero-JS GPU-rendered UI powered by jian-ui.\n- Real-time CRDT sync over WebSocket with openlark-collab.\n- Enterprise governance: Audit Logs, DLP, SCIM 2.0, and Webhooks.\n"
                        .to_string(),
                ),
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 2,
                linked_doc_id: None,
                name: "Q4_Metrics.xlsx".to_string(),
                format: RichFileFormat::Xlsx,
                size_label: "1.6 MB".to_string(),
                owner: "林悦".to_string(),
                updated_at: "今天 13:45".to_string(),
                text_source: None,
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 3,
                linked_doc_id: None,
                name: "Launch_Deck.pptx".to_string(),
                format: RichFileFormat::Pptx,
                size_label: "4.8 MB".to_string(),
                owner: "陈明".to_string(),
                updated_at: "昨天 19:20".to_string(),
                text_source: None,
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 4,
                linked_doc_id: None,
                name: "Security_Whitepaper.pdf".to_string(),
                format: RichFileFormat::Pdf,
                size_label: "3.1 MB".to_string(),
                owner: "周琳".to_string(),
                updated_at: "昨天 16:05".to_string(),
                text_source: None,
                raw_bytes: Some(sample_pdf_bytes()),
            },
            PreviewFileItem {
                id: 5,
                linked_doc_id: None,
                name: "System_Topology.png".to_string(),
                format: RichFileFormat::Image,
                size_label: "860 KB".to_string(),
                owner: "Kay".to_string(),
                updated_at: "今天 11:30".to_string(),
                text_source: None,
                raw_bytes: Some(sample_png_header(1920, 1080)),
            },
            PreviewFileItem {
                id: 6,
                linked_doc_id: None,
                name: "sync_engine.rs".to_string(),
                format: RichFileFormat::Code,
                size_label: "18 KB".to_string(),
                owner: "陈明".to_string(),
                updated_at: "今天 10:12".to_string(),
                text_source: Some(
                    "// Pure-Rust CRDT delta merge helper\npub fn merge_remote_update(doc_id: u64, payload: &[u8]) -> Result<usize, &'static str> {\n    if payload.is_empty() {\n        return Err(\"empty payload\");\n    }\n    let applied = payload.len();\n    println!(\"merged {} bytes for doc {}\", applied, doc_id);\n    Ok(applied)\n}\n"
                        .to_string(),
                ),
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 7,
                linked_doc_id: None,
                name: "README.md".to_string(),
                format: RichFileFormat::Markdown,
                size_label: "12 KB".to_string(),
                owner: "Kay".to_string(),
                updated_at: "今天 09:05".to_string(),
                text_source: Some(
                    "# OpenLark Workspace\n\n> Pure-Rust collaborative Docs, Sheets, Base, Slides & Whiteboard.\n\n- Built with `jian-ui` + `openlark-ooxml` + `openlark-collab`\n- Bilingual `zh-CN` / `en-US` UI\n"
                        .to_string(),
                ),
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 8,
                linked_doc_id: None,
                name: "Release_Checklist.txt".to_string(),
                format: RichFileFormat::Text,
                size_label: "4 KB".to_string(),
                owner: "林悦".to_string(),
                updated_at: "昨天 18:00".to_string(),
                text_source: Some(
                    "OpenLark Release Checklist\n1. Verify cargo test -p openlark-ui\n2. Verify Audit Logs & DLP rules\n3. Verify OOXML DOCX/XLSX/PPTX preview\n"
                        .to_string(),
                ),
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 9,
                linked_doc_id: None,
                name: "Standup_Briefing.mp3".to_string(),
                format: RichFileFormat::Audio,
                size_label: "5.2 MB".to_string(),
                owner: "林悦".to_string(),
                updated_at: "今天 09:40".to_string(),
                text_source: None,
                raw_bytes: None,
            },
            PreviewFileItem {
                id: 10,
                linked_doc_id: None,
                name: "Product_Demo_4K.mp4".to_string(),
                format: RichFileFormat::Video,
                size_label: "28.4 MB".to_string(),
                owner: "Kay".to_string(),
                updated_at: "昨天 21:15".to_string(),
                text_source: None,
                raw_bytes: None,
            },
        ];

        Self {
            open: false,
            files,
            next_file_id: 11,
            active_file_id: None,
            parsed_preview: None,
            media_playing: false,
            media_muted: false,
            media_progress_pct: 25,
            media_speed: 1.0,
            image_zoom_pct: 100,
            last_action_notice: None,
            scroll_y: 0.0,
        }
    }
}

impl FilePreviewState {
    /// Open Rich File Preview for an existing item in `self.files`.
    pub fn open_file(&mut self, file_id: u64) -> bool {
        let Some(item) = self.files.iter().find(|f| f.id == file_id).cloned() else {
            return false;
        };
        self.active_file_id = Some(file_id);
        self.parsed_preview = Some(build_structured_preview(&item));
        self.open = true;
        self.media_playing = false;
        self.image_zoom_pct = 100;
        self.scroll_y = 0.0;
        self.last_action_notice = None;
        true
    }

    /// Open Rich File Preview for a workspace `DocMeta` (mapping doc/sheet/slides/board to rich format).
    pub fn open_workspace_doc(
        &mut self,
        doc_id: u64,
        title: &str,
        kind: &str,
        markdown_body: Option<&str>,
    ) {
        let format = match kind {
            "sheet" => RichFileFormat::Xlsx,
            "slides" => RichFileFormat::Pptx,
            "doc" => RichFileFormat::Markdown,
            _ => RichFileFormat::Text,
        };
        let id = self.next_file_id;
        self.next_file_id += 1;
        let item = PreviewFileItem {
            id,
            linked_doc_id: Some(doc_id),
            name: title.to_string(),
            format,
            size_label: "Workspace".to_string(),
            owner: "Workspace".to_string(),
            updated_at: "刚刚".to_string(),
            text_source: markdown_body.map(str::to_string),
            raw_bytes: None,
        };
        self.active_file_id = Some(id);
        self.parsed_preview = Some(build_structured_preview(&item));
        self.files.push(item);
        self.open = true;
        self.scroll_y = 0.0;
        self.last_action_notice = None;
    }

    /// Register a newly completed upload into the Drive previewable files shelf.
    pub fn register_uploaded_file(
        &mut self,
        filename: String,
        format: RichFileFormat,
        total_bytes: u64,
    ) -> u64 {
        if let Some(existing) = self.files.iter().find(|f| f.name == filename) {
            return existing.id;
        }
        let id = self.next_file_id;
        self.next_file_id += 1;
        let size_label = if total_bytes >= 1_000_000 {
            format!("{:.1} MB", total_bytes as f64 / 1_000_000.0)
        } else {
            format!("{} KB", (total_bytes / 1024).max(1))
        };
        self.files.insert(
            0,
            PreviewFileItem {
                id,
                linked_doc_id: None,
                name: filename,
                format,
                size_label,
                owner: "Uploaded".to_string(),
                updated_at: "刚刚".to_string(),
                text_source: None,
                raw_bytes: None,
            },
        );
        id
    }

    pub fn active_file(&self) -> Option<&PreviewFileItem> {
        let id = self.active_file_id?;
        self.files.iter().find(|f| f.id == id)
    }

    pub fn toggle_media_play(&mut self) {
        self.media_playing = !self.media_playing;
        if self.media_playing && self.media_progress_pct >= 100 {
            self.media_progress_pct = 0;
        }
    }

    pub fn seek_media(&mut self, delta: i16) {
        self.media_progress_pct =
            (self.media_progress_pct as i16 + delta).clamp(0, 100) as u8;
    }

    pub fn cycle_media_speed(&mut self) {
        self.media_speed = if (self.media_speed - 1.0).abs() < 0.05 {
            1.25
        } else if (self.media_speed - 1.25).abs() < 0.05 {
            1.5
        } else if (self.media_speed - 1.5).abs() < 0.05 {
            2.0
        } else {
            1.0
        };
    }

    pub fn zoom_image(&mut self, delta: i16) {
        self.image_zoom_pct = (self.image_zoom_pct as i16 + delta).clamp(50, 200) as u16;
    }
}

/// Build a structured preview payload for any supported file format using `openlark-ooxml`
/// extractors for DOCX/XLSX/PPTX/PDF/Image and syntax classification for Code/Markdown/Text.
pub fn build_structured_preview(item: &PreviewFileItem) -> StructuredPreview {
    match item.format {
        RichFileFormat::Markdown | RichFileFormat::Text | RichFileFormat::Code => {
            let src = item
                .text_source
                .as_deref()
                .unwrap_or("// Preview content\nLine 1\nLine 2");
            let lang = if item.format == RichFileFormat::Markdown {
                "Markdown"
            } else if item.format == RichFileFormat::Text {
                "Plain Text"
            } else if item.name.ends_with(".rs") {
                "Rust"
            } else if item.name.ends_with(".ts") || item.name.ends_with(".tsx") {
                "TypeScript"
            } else {
                "Source Code"
            };
            let lines = src
                .lines()
                .enumerate()
                .map(|(idx, line)| {
                    let trimmed = line.trim_start();
                    let tone = if trimmed.starts_with("//")
                        || trimmed.starts_with('#') && item.format == RichFileFormat::Code
                    {
                        SyntaxLineTone::Comment
                    } else if trimmed.starts_with('#') && item.format == RichFileFormat::Markdown {
                        SyntaxLineTone::Heading
                    } else if trimmed.starts_with("pub ")
                        || trimmed.starts_with("fn ")
                        || trimmed.starts_with("let ")
                        || trimmed.starts_with("if ")
                        || trimmed.starts_with("return ")
                    {
                        SyntaxLineTone::Keyword
                    } else if trimmed.contains('"') {
                        SyntaxLineTone::StringLit
                    } else {
                        SyntaxLineTone::Normal
                    };
                    (idx + 1, line.to_string(), tone)
                })
                .collect();
            StructuredPreview::CodeLines {
                language: lang.to_string(),
                lines,
            }
        }
        RichFileFormat::Docx => {
            let bytes = item.raw_bytes.clone().unwrap_or_else(|| {
                let md = item
                    .text_source
                    .as_deref()
                    .unwrap_or("# OpenLark Document\n\nStructured OOXML WordprocessingML preview.");
                let blocks = parse_markdown(md);
                build_docx(&blocks).unwrap_or_default()
            });
            let extracted = extract_text_for_index(
                &item.name,
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                &bytes,
            )
            .unwrap_or_default();
            match parse_docx(&bytes) {
                Ok(parsed) => {
                    let blocks = parsed
                        .blocks
                        .into_iter()
                        .take(16)
                        .map(|b| (b.kind, b.text))
                        .collect();
                    StructuredPreview::DocxDocument {
                        title: parsed.title.unwrap_or_else(|| item.name.clone()),
                        blocks,
                        extracted_chars: extracted.chars().count(),
                    }
                }
                Err(_) => StructuredPreview::DocxDocument {
                    title: item.name.clone(),
                    blocks: vec![("paragraph".to_string(), extracted.clone())],
                    extracted_chars: extracted.chars().count(),
                },
            }
        }
        RichFileFormat::Xlsx => {
            let bytes = item.raw_bytes.clone().unwrap_or_else(sample_xlsx_bytes);
            match read_xlsx(&bytes) {
                Ok(parsed) => {
                    let sheet_names: Vec<String> =
                        parsed.workbook.sheets.iter().map(|s| s.name.clone()).collect();
                    let mut rows: Vec<Vec<String>> = Vec::new();
                    let mut total_cells = 0usize;
                    if let Some(sheet) = parsed.workbook.sheets.first() {
                        total_cells = sheet.cells.len();
                        let max_r = sheet.cells.iter().map(|c| c.row).max().unwrap_or(0).min(12);
                        let max_c = sheet.cells.iter().map(|c| c.col).max().unwrap_or(0).min(6);
                        for r in 0..=max_r {
                            let mut row_vals = Vec::new();
                            for c in 0..=max_c {
                                let txt = sheet
                                    .cells
                                    .iter()
                                    .find(|cell| cell.row == r && cell.col == c)
                                    .and_then(|cell| cell.value.as_ref())
                                    .map(|v| match v {
                                        XlsxScalar::String(s) => s.clone(),
                                        XlsxScalar::Number(n) => format!("{n}"),
                                        XlsxScalar::Boolean(b) => b.to_string(),
                                        XlsxScalar::Error(e) => e.error.clone(),
                                    })
                                    .unwrap_or_default();
                                row_vals.push(txt);
                            }
                            rows.push(row_vals);
                        }
                    }
                    StructuredPreview::XlsxWorkbook {
                        sheet_names,
                        rows,
                        total_cells,
                    }
                }
                Err(_) => StructuredPreview::XlsxWorkbook {
                    sheet_names: vec!["Sheet1".to_string()],
                    rows: vec![vec!["Metric".to_string(), "Value".to_string()]],
                    total_cells: 2,
                },
            }
        }
        RichFileFormat::Pptx => {
            let bytes = item.raw_bytes.clone().unwrap_or_else(sample_pptx_bytes);
            match parse_pptx_to_slides(&bytes) {
                Ok(parsed) => {
                    let slides = parsed
                        .pages
                        .into_iter()
                        .map(|p| (p.title, p.body, p.notes))
                        .collect();
                    StructuredPreview::PptxDeck { slides }
                }
                Err(_) => StructuredPreview::PptxDeck {
                    slides: vec![(
                        item.name.clone(),
                        "PresentationML preview".to_string(),
                        String::new(),
                    )],
                },
            }
        }
        RichFileFormat::Pdf => {
            let bytes = item.raw_bytes.clone().unwrap_or_else(sample_pdf_bytes);
            let extracted = extract_text_for_index(&item.name, "application/pdf", &bytes)
                .unwrap_or_else(|| "OpenLark Enterprise Security & Encryption Architecture Overview".to_string());
            let page_count = bytes
                .windows(6)
                .filter(|w| *w == b"/Page\n" || *w == b"/Page ")
                .count()
                .max(1);
            StructuredPreview::PdfSummary {
                page_count,
                extracted_text: extracted,
            }
        }
        RichFileFormat::Image => {
            let bytes = item
                .raw_bytes
                .clone()
                .unwrap_or_else(|| sample_png_header(1280, 720));
            let (mime, width, height) = inspect_image_info(&bytes)
                .unwrap_or(("image/png", 1280, 720));
            StructuredPreview::ImageCanvas {
                mime: mime.to_string(),
                width,
                height,
            }
        }
        RichFileFormat::Audio => StructuredPreview::MediaPlayer {
            is_video: false,
            duration_label: "04:18".to_string(),
            codec_label: "AAC / 48kHz Stereo".to_string(),
        },
        RichFileFormat::Video => StructuredPreview::MediaPlayer {
            is_video: true,
            duration_label: "08:42".to_string(),
            codec_label: "H.265 / 3840x2160 60fps".to_string(),
        },
    }
}

fn sample_xlsx_bytes() -> Vec<u8> {
    let wb = XlsxWorkbook {
        sheets: vec![XlsxSheet {
            name: "Q4 Revenue".to_string(),
            cells: vec![
                XlsxCell::string(0, 0, "Product Line"),
                XlsxCell::string(0, 1, "Q3 (USD)"),
                XlsxCell::string(0, 2, "Q4 (USD)"),
                XlsxCell::string(0, 3, "YoY"),
                XlsxCell::string(1, 0, "OpenLark Docs"),
                XlsxCell::number(1, 1, 420_000.0),
                XlsxCell::number(1, 2, 580_000.0),
                XlsxCell::string(1, 3, "+38%"),
                XlsxCell::string(2, 0, "OpenLark Base"),
                XlsxCell::number(2, 1, 310_000.0),
                XlsxCell::number(2, 2, 465_000.0),
                XlsxCell::string(2, 3, "+50%"),
                XlsxCell::string(3, 0, "Enterprise IAM"),
                XlsxCell::number(3, 1, 280_000.0),
                XlsxCell::number(3, 2, 390_000.0),
                XlsxCell::string(3, 3, "+39%"),
            ],
            merges: Vec::new(),
            frozen: None,
            col_widths: BTreeMap::new(),
            row_heights: BTreeMap::new(),
            hyperlinks: Vec::new(),
            comments: Vec::new(),
        }],
        defined_names: Vec::new(),
    };
    write_xlsx(&wb).unwrap_or_default()
}

fn sample_pptx_bytes() -> Vec<u8> {
    let slides = vec![
        PptxSlide {
            title: "OpenLark 2.0 Launch Keynote".to_string(),
            body: "Pure-Rust multi-platform collaborative workspace on jian-ui.".to_string(),
            background: "#FFFFFF".to_string(),
            layout: SlideLayout::Title,
            notes: "Welcome stakeholders and highlight Rust performance.".to_string(),
            hidden: false,
            shapes: Vec::new(),
        },
        PptxSlide {
            title: "Enterprise Governance & Security".to_string(),
            body: "Audit Logs, DLP Engine, SCIM 2.0, Webhooks, and Bilingual i18n.".to_string(),
            background: "#F5F6F7".to_string(),
            layout: SlideLayout::Default,
            notes: "Walk through live admin console and compliance reports.".to_string(),
            hidden: false,
            shapes: Vec::new(),
        },
    ];
    export_slides_to_pptx(&slides).unwrap_or_default()
}

fn sample_pdf_bytes() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<< /Type /Page >>\nendobj\n2 0 obj\n<< /Length 74 >>\nstream\nBT /F1 12 Tf (OpenLark Security Whitepaper: Zero-Trust MFA, DLP, and E2E Audit) Tj ET\nendstream\nendobj\n%%EOF\n".to_vec()
}

fn sample_png_header(width: u32, height: u32) -> Vec<u8> {
    let mut buf = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    buf.extend_from_slice(&13u32.to_be_bytes());
    buf.extend_from_slice(b"IHDR");
    buf.extend_from_slice(&width.to_be_bytes());
    buf.extend_from_slice(&height.to_be_bytes());
    buf.extend_from_slice(&[8, 6, 0, 0, 0]);
    buf
}

// ─────────────────────────────────────────────────────────────────────────────
// Drive & Wiki View Renderer
// ─────────────────────────────────────────────────────────────────────────────

/// Drive & Wiki view matching `apps/web/src/pages/drive-page.tsx` and `wiki-spaces-page.tsx`.
pub fn render_drive_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
    cx: &mut Context<OpenLarkAppView>,
) -> Div {
    let is_wiki = view.active_module == NavModule::Wiki;
    let locale = view.admin_extras.locale;
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };

    if is_wiki {
        return render_wiki_view(view, profile, theme, entity, window);
    }

    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 120.0);

    let e_new = entity.clone();
    let e_upload = entity.clone();
    let e_upload_pill = entity.clone();
    let e_folder = entity.clone();
    let e_tpl = entity.clone();
    let e_mine = entity.clone();
    let e_shared = entity.clone();
    let e_list_btn = entity.clone();
    let e_grid_btn = entity.clone();
    let e_root_crumb = entity.clone();
    let e_scroll = entity.clone();
    let new_title_focus = view.new_title_input.clone();
    let filter_q = cx
        .read_entity(&view.drive_filter_input)
        .value()
        .trim()
        .to_ascii_lowercase();

    let active_uploads = view.admin_extras.upload_queue.active_count();
    let overall_pct = view.admin_extras.upload_queue.overall_progress_pct();

    let header = h_flex()
        .w_full()
        .h(64.0)
        .pl(extra_pl)
        .pr(extra_pr)
        .items_center()
        .justify_between()
        .gap(8.0)
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .when_some(
                    super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                    |d, btn| d.child(btn),
                )
                .child(
                    div().id("drive-page-title").child(
                        text(t(locale, "drive.title"))
                            .size(20.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                ),
        )
        .child(
            h_flex()
                .gap(8.0)
                .items_center()
                .child(
                    h_flex()
                        .id("dr-upload-queue-pill")
                        .h(30.0)
                        .px(10.0)
                        .gap(6.0)
                        .items_center()
                        .rounded(6.0)
                        .bg(theme.callout_bg)
                        .border_1()
                        .border_color(theme.callout_border)
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_upload_pill.update(app, |this, tcx| {
                                this.admin_extras.upload_drawer_open = true;
                                tcx.notify();
                            });
                        })
                        .child(icons::upload_glyph(14.0))
                        .child(
                            text(format!(
                                "{} ({active_uploads} · {overall_pct}%)",
                                t(locale, "shell.uploads_short")
                            ))
                            .size(12.0)
                            .weight(600)
                            .color(theme.kit.accent),
                        ),
                )
                .child(
                    div().w(if compact { 140.0 } else { 220.0 }).child(
                        Input::new("drive-filter-input", view.drive_filter_input.clone())
                            .theme(theme.kit),
                    ),
                ),
        );

    let action_cards = h_flex()
        .w_full()
        .pl(extra_pl)
        .pr(extra_pr)
        .gap(12.0)
        .flex_wrap()
        .child(drive_card(
            "dr-new",
            icons::new_doc_glyph(24.0),
            t(locale, "drive.new"),
            t(locale, "drive.new_desc"),
            compact,
            theme,
            move |win, app| {
                let fh = new_title_focus.read(app).focus_handle().clone();
                e_new.update(app, |this, tcx| {
                    this.create_dialog_open = true;
                    tcx.notify();
                });
                win.focus(&fh);
            },
        ))
        .child(drive_card(
            "dr-sync",
            icons::upload_glyph(24.0),
            t(locale, "drive.upload"),
            t(locale, "drive.upload_desc"),
            compact,
            theme,
            move |_, app| {
                e_upload.update(app, |this, tcx| {
                    this.admin_extras.upload_drawer_open = true;
                    tcx.notify();
                });
            },
        ))
        .child(drive_card(
            "dr-folder",
            icons::folder_color(24.0),
            t(locale, "drive.new_folder"),
            t(locale, "drive.new_folder_desc"),
            compact,
            theme,
            move |_, app| {
                e_folder.update(app, |this, tcx| {
                    this.create_new_item("未命名文件夹", "folder", tcx);
                    tcx.notify();
                });
            },
        ))
        .child(drive_card(
            "dr-tpl",
            icons::template_glyph(24.0),
            t(locale, "drive.templates"),
            t(locale, "drive.templates_desc"),
            compact,
            theme,
            move |_, app| {
                e_tpl.update(app, |this, tcx| {
                    this.template_dialog_open = true;
                    tcx.notify();
                });
            },
        ));

    let scope_bar = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_end()
                .flex_wrap()
                .gap(10.0)
                .child(
                    h_flex()
                        .gap(18.0)
                        .items_center()
                        .child(
                            v_flex()
                                .id("dr-scope-mine")
                                .px(4.0)
                                .pt(4.0)
                                .gap(6.0)
                                .items_center()
                                .rounded(4.0)
                                .when(view.drive_shared_scope, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_mine.update(app, |this, tcx| {
                                        this.drive_shared_scope = false;
                                        this.active_drive_folder_id = None;
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(t(locale, "drive.my_folders"))
                                        .size(14.0)
                                        .weight(if !view.drive_shared_scope { 600 } else { 400 })
                                        .color(if !view.drive_shared_scope {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.text_secondary
                                        }),
                                )
                                .child(div().w_full().h(2.0).bg(if !view.drive_shared_scope {
                                    theme.kit.accent
                                } else {
                                    Color::TRANSPARENT
                                })),
                        )
                        .child(
                            v_flex()
                                .id("dr-scope-shared")
                                .px(4.0)
                                .pt(4.0)
                                .gap(6.0)
                                .items_center()
                                .rounded(4.0)
                                .when(!view.drive_shared_scope, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_shared.update(app, |this, tcx| {
                                        this.drive_shared_scope = true;
                                        this.active_drive_folder_id = None;
                                        tcx.notify();
                                    });
                                })
                                .child(
                                    text(t(locale, "drive.shared_folders"))
                                        .size(14.0)
                                        .weight(if view.drive_shared_scope { 600 } else { 400 })
                                        .color(if view.drive_shared_scope {
                                            theme.kit.accent
                                        } else {
                                            theme.kit.text_secondary
                                        }),
                                )
                                .child(div().w_full().h(2.0).bg(if view.drive_shared_scope {
                                    theme.kit.accent
                                } else {
                                    Color::TRANSPARENT
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .id("dr-view-toggle")
                        .p(2.0)
                        .gap(2.0)
                        .rounded(6.0)
                        .bg(theme.sidebar_bg)
                        .child(
                            h_flex()
                                .id("dr-view-list")
                                .w(28.0)
                                .h(26.0)
                                .items_center()
                                .justify_center()
                                .rounded(5.0)
                                .cursor_pointer()
                                .when(!view.drive_grid_mode, |d| d.bg(theme.canvas_bg))
                                .when(view.drive_grid_mode, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .on_click(move |_, _, app| {
                                    e_list_btn.update(app, |this, tcx| {
                                        this.drive_grid_mode = false;
                                        tcx.notify();
                                    });
                                })
                                .child(icons::list_view(
                                    14.0,
                                    if !view.drive_grid_mode {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .id("dr-view-grid")
                                .w(28.0)
                                .h(26.0)
                                .items_center()
                                .justify_center()
                                .rounded(5.0)
                                .cursor_pointer()
                                .when(view.drive_grid_mode, |d| d.bg(theme.canvas_bg))
                                .when(!view.drive_grid_mode, |d| {
                                    d.hover(|s| s.bg(theme.hover_bg))
                                })
                                .on_click(move |_, _, app| {
                                    e_grid_btn.update(app, |this, tcx| {
                                        this.drive_grid_mode = true;
                                        tcx.notify();
                                    });
                                })
                                .child(icons::grid_view(
                                    14.0,
                                    if view.drive_grid_mode {
                                        theme.kit.accent
                                    } else {
                                        theme.kit.text_muted
                                    },
                                )),
                        ),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut content = v_flex()
        .id("drive-scroll-inner")
        .w_full()
        .px(pad)
        .pt(view.titlebar_inset + 4.0)
        .pb(48.0)
        .gap(16.0)
        .child(header)
        .child(action_cards)
        .child(scope_bar);

    if let Some(fid) = view.active_drive_folder_id {
        let mut chain: Vec<(u64, String)> = Vec::new();
        let mut cursor = Some(fid);
        let mut guard = 0;
        while let Some(cur_id) = cursor {
            if guard > 16 {
                break;
            }
            guard += 1;
            if let Some(d) = view.snapshot.docs.iter().find(|d| d.id == cur_id) {
                chain.push((d.id, d.title.clone()));
                cursor = d.parent_id;
            } else {
                break;
            }
        }
        chain.reverse();

        let mut crumbs = h_flex().gap(4.0).items_center().flex_wrap().child(
            div()
                .id("dr-crumb-root")
                .px(6.0)
                .py(2.0)
                .rounded(4.0)
                .hover(|s| s.bg(theme.hover_bg))
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_root_crumb.update(app, |this, tcx| {
                        this.active_drive_folder_id = None;
                        tcx.notify();
                    });
                })
                .child(
                    text(if view.drive_shared_scope {
                        t(locale, "drive.shared_folders")
                    } else {
                        t(locale, "drive.my_folders")
                    })
                    .size(13.0)
                    .color(theme.kit.accent),
                ),
        );

        let last_idx = chain.len().saturating_sub(1);
        for (ci, (cid, cname)) in chain.into_iter().enumerate() {
            let is_last = ci == last_idx;
            crumbs = crumbs.child(icons::chevron_right(12.0, theme.kit.text_muted));
            if is_last {
                crumbs = crumbs.child(
                    div().px(4.0).py(2.0).child(
                        text(cname)
                            .size(13.0)
                            .weight(600)
                            .color(theme.kit.text_primary),
                    ),
                );
            } else {
                let e_crumb = entity.clone();
                crumbs = crumbs.child(
                    div()
                        .id(("dr-crumb", ci))
                        .px(6.0)
                        .py(2.0)
                        .rounded(4.0)
                        .hover(|s| s.bg(theme.hover_bg))
                        .cursor_pointer()
                        .on_click(move |_, _, app| {
                            e_crumb.update(app, |this, tcx| {
                                this.active_drive_folder_id = Some(cid);
                                tcx.notify();
                            });
                        })
                        .child(text(cname).size(13.0).color(theme.kit.accent)),
                );
            }
        }
        content = content.child(crumbs);
    }

    // Folders Grid
    let folders: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind == "folder" && d.parent_id == view.active_drive_folder_id)
        .filter(|d| {
            view.active_drive_folder_id.is_some()
                || !view.drive_shared_scope
                || d.creator_name != view.snapshot.user.name
        })
        .filter(|d| filter_q.is_empty() || d.title.to_ascii_lowercase().contains(&filter_q))
        .collect();

    if !folders.is_empty() {
        let mut f_grid = h_flex().w_full().gap(10.0).flex_wrap();
        for (idx, f) in folders.iter().enumerate() {
            let fid = f.id;
            let e_open_f = entity.clone();
            let e_ren_f = entity.clone();
            let e_trash_f = entity.clone();
            let ren_focus = view.rename_input.clone();
            f_grid = f_grid.child(
                h_flex()
                    .id(("dr-folder-card", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(232.0))
                    .h(56.0)
                    .px(12.0)
                    .gap(6.0)
                    .items_center()
                    .justify_between()
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0)
                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                    .child(
                        h_flex()
                            .id(("dr-f-open", idx))
                            .flex_1()
                            .gap(8.0)
                            .items_center()
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open_f.update(app, |this, tcx| {
                                    this.active_drive_folder_id = Some(fid);
                                    tcx.notify();
                                });
                            })
                            .child(icons::folder_color(18.0))
                            .child(
                                text(f.title.clone())
                                    .size(13.0)
                                    .weight(500)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(2.0)
                            .items_center()
                            .child(icons::icon_button(
                                ("dr-f-ren", idx),
                                icons::edit(13.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, win, app| {
                                    let fh = ren_focus.read(app).focus_handle().clone();
                                    e_ren_f.update(app, |this, tcx| {
                                        this.open_rename_dialog(fid, tcx);
                                        tcx.notify();
                                    });
                                    win.focus(&fh);
                                },
                            ))
                            .child(icons::icon_button(
                                ("dr-f-del", idx),
                                icons::trash(13.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_trash_f.update(app, |this, tcx| {
                                        this.trash_doc(fid, tcx);
                                        tcx.notify();
                                    });
                                },
                            )),
                    ),
            );
        }
        content = content.child(f_grid);
    }

    // Multi-Format Rich Preview File Shelf (PDF/DOCX/XLSX/PPTX/Image/Audio/Video/Code/Markdown)
    let rich_files: Vec<_> = view
        .admin_extras
        .file_preview
        .files
        .iter()
        .filter(|f| filter_q.is_empty() || f.name.to_ascii_lowercase().contains(&filter_q))
        .collect();
    if !rich_files.is_empty() {
        let mut rich_grid = h_flex()
            .id("dr-rich-files-grid")
            .w_full()
            .gap(10.0)
            .flex_wrap();
        for (idx, rf) in rich_files.iter().take(10).enumerate() {
            let rf_id = rf.id;
            let e_prev = entity.clone();
            rich_grid = rich_grid.child(
                h_flex()
                    .id(("dr-rich-file", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(232.0))
                    .h(58.0)
                    .px(10.0)
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .rounded(8.0)
                    .bg(theme.sidebar_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                    .cursor_pointer()
                    .on_click(move |_, _, app| {
                        e_prev.update(app, |this, tcx| {
                            this.admin_extras.file_preview.open_file(rf_id);
                            tcx.notify();
                        });
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(rf.name.clone())
                                    .size(12.5)
                                    .weight(600)
                                    .color(theme.kit.text_primary),
                            )
                            .child(
                                text(format!("{} · {}", rf.size_label, rf.owner))
                                    .size(11.0)
                                    .color(theme.kit.text_muted),
                            ),
                    )
                    .child(
                        Badge::new(("dr-rich-fmt", idx), rf.format.badge())
                            .variant(BadgeVariant::Accent)
                            .theme(theme.kit),
                    ),
            );
        }
        content = content
            .child(
                text(format!(
                    "{} ({})",
                    t(locale, "drive.rich_files_heading"),
                    rich_files.len()
                ))
                .size(14.5)
                .weight(600)
                .color(theme.kit.text_primary),
            )
            .child(rich_grid);
    }

    // Documents inside current directory / scope
    let files: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .filter(|d| {
            if let Some(fid) = view.active_drive_folder_id {
                d.parent_id == Some(fid)
            } else if view.drive_shared_scope {
                d.creator_name != view.snapshot.user.name
            } else {
                true
            }
        })
        .filter(|d| filter_q.is_empty() || d.title.to_ascii_lowercase().contains(&filter_q))
        .collect();

    content = content.child(
        text(format!("{} ({})", t(locale, "drive.docs_heading"), files.len()))
            .size(15.0)
            .weight(600)
            .color(theme.kit.text_primary),
    );

    if files.is_empty() {
        let filter_inp = view.drive_filter_input.clone();
        let e_clear = entity.clone();
        content = content.child(
            v_flex()
                .w_full()
                .p(36.0)
                .gap(10.0)
                .items_center()
                .justify_center()
                .child(
                    text(if filter_q.is_empty() {
                        t(locale, "drive.empty")
                    } else {
                        t(locale, "drive.no_match")
                    })
                    .size(13.0)
                    .color(theme.kit.text_muted),
                )
                .when(!filter_q.is_empty(), |d| {
                    d.child(
                        Button::new("dr-clear-filter", t(locale, "drive.clear_filter"))
                            .secondary()
                            .size(ButtonSize::Sm)
                            .theme(theme.kit)
                            .on_click(move |_, app| {
                                filter_inp.update(app, |inp, icx| {
                                    inp.set_value("");
                                    icx.notify();
                                });
                                e_clear.update(app, |_, tcx| tcx.notify());
                            }),
                    )
                }),
        );
    } else if view.drive_grid_mode {
        let mut grid = h_flex().id("dr-file-grid").w_full().gap(12.0).flex_wrap();
        for (idx, doc) in files.iter().enumerate() {
            let did = doc.id;
            let dtitle = doc.title.clone();
            let dkind = doc.kind.clone();
            let e_open = entity.clone();
            let e_open_t = entity.clone();
            let e_prev = entity.clone();
            let e_star = entity.clone();
            let e_ren = entity.clone();
            let e_dup = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();
            grid = grid.child(
                v_flex()
                    .id(("dr-grid-card", idx))
                    .when(compact, |d| d.w_full())
                    .when(!compact, |d| d.w(248.0))
                    .bg(theme.canvas_bg)
                    .border_1()
                    .border_color(theme.kit.border)
                    .rounded(8.0)
                    .hover(|s| s.border_color(theme.kit.accent))
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .id(("dr-g-preview", idx))
                            .w_full()
                            .h(88.0)
                            .items_center()
                            .justify_center()
                            .bg(theme.sidebar_bg)
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open.update(app, |this, tcx| {
                                    this.open_doc(did, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(icons::file_kind(&doc.kind, 32.0)),
                    )
                    .child(div().w_full().h(1.0).bg(theme.kit.border))
                    .child(
                        v_flex()
                            .w_full()
                            .p(12.0)
                            .gap(6.0)
                            .child(
                                v_flex()
                                    .id(("dr-g-title", idx))
                                    .w_full()
                                    .gap(2.0)
                                    .cursor_pointer()
                                    .on_click(move |_, _, app| {
                                        e_open_t.update(app, |this, tcx| {
                                            this.open_doc(did, tcx);
                                            tcx.notify();
                                        });
                                    })
                                    .child(
                                        text(doc.title.clone())
                                            .size(13.5)
                                            .weight(600)
                                            .color(theme.kit.text_primary),
                                    )
                                    .child(
                                        text(format!(
                                            "{} · {} · {}",
                                            doc.location, doc.creator_name, doc.updated_at
                                        ))
                                        .size(11.0)
                                        .color(theme.kit.text_muted),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(2.0)
                                    .flex_wrap()
                                    .items_center()
                                    .child(icons::icon_button(
                                        ("dr-g-star", idx),
                                        icons::star(doc.starred, 15.0, theme.kit.text_muted),
                                        26.0,
                                        theme.hover_bg,
                                        move |_, _, app| {
                                            e_star.update(app, |this, tcx| {
                                                this.toggle_star(did, tcx);
                                                tcx.notify();
                                            });
                                        },
                                    ))
                                    .child(
                                        Button::new(("dr-g-rich", idx), t(locale, "common.preview"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                let ttl = dtitle.clone();
                                                let kd = dkind.clone();
                                                e_prev.update(app, |this, tcx| {
                                                    let body = this
                                                        .snapshot
                                                        .doc_contents
                                                        .iter()
                                                        .find(|c| c.doc_id == did)
                                                        .map(|c| c.markdown.clone());
                                                    this.admin_extras
                                                        .file_preview
                                                        .open_workspace_doc(
                                                            did,
                                                            &ttl,
                                                            &kd,
                                                            body.as_deref(),
                                                        );
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-g-ren", idx), t(locale, "common.rename"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |win, app| {
                                                let fh = ren_focus.read(app).focus_handle().clone();
                                                e_ren.update(app, |this, tcx| {
                                                    this.open_rename_dialog(did, tcx);
                                                    tcx.notify();
                                                });
                                                win.focus(&fh);
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-g-dup", idx), t(locale, "common.duplicate"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_dup.update(app, |this, tcx| {
                                                    this.duplicate_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-g-share", idx), t(locale, "common.share"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_share.update(app, |this, tcx| {
                                                    this.open_doc(did, tcx);
                                                    this.share_drawer_open = true;
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-g-del", idx), t(locale, "common.delete"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_trash.update(app, |this, tcx| {
                                                    this.trash_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    ),
                            ),
                    ),
            );
        }
        content = content.child(grid);
    } else {
        let mut table = v_flex().id("dr-file-table").w_full();
        table = table
            .child(
                h_flex()
                    .w_full()
                    .h(36.0)
                    .px(8.0)
                    .gap(10.0)
                    .items_center()
                    .justify_between()
                    .child(
                        div().flex_1().child(
                            text(t(locale, "drive.col.title"))
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                    )
                    .when(!compact, |d| {
                        d.child(
                            div().w(96.0).child(
                                text(t(locale, "drive.col.owner"))
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                        .child(
                            div().w(96.0).child(
                                text(t(locale, "drive.col.updated"))
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                            ),
                        )
                    })
                    .child(
                        div().w(if compact { 128.0 } else { 292.0 }).child(
                            text(t(locale, "drive.col.actions"))
                                .size(12.0)
                                .color(theme.kit.text_muted),
                        ),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));

        for (idx, doc) in files.iter().enumerate() {
            let did = doc.id;
            let dtitle = doc.title.clone();
            let dkind = doc.kind.clone();
            let e_open = entity.clone();
            let e_prev = entity.clone();
            let e_star = entity.clone();
            let e_ren = entity.clone();
            let e_dup = entity.clone();
            let e_share = entity.clone();
            let e_trash = entity.clone();
            let ren_focus = view.rename_input.clone();

            table = table
                .child(
                    h_flex()
                        .id(("dr-file-row", idx))
                        .w_full()
                        .h(52.0)
                        .px(8.0)
                        .gap(10.0)
                        .items_center()
                        .justify_between()
                        .hover(|s| s.bg(theme.hover_bg))
                        .child(
                            h_flex()
                                .id(("dr-file-open", idx))
                                .flex_1()
                                .gap(10.0)
                                .items_center()
                                .cursor_pointer()
                                .on_click(move |_, _, app| {
                                    e_open.update(app, |this, tcx| {
                                        this.open_doc(did, tcx);
                                        tcx.notify();
                                    });
                                })
                                .child(icons::file_kind(&doc.kind, 18.0))
                                .child(
                                    v_flex()
                                        .gap(1.0)
                                        .child(
                                            text(doc.title.clone())
                                                .size(13.5)
                                                .weight(500)
                                                .color(theme.kit.text_primary),
                                        )
                                        .child(
                                            text(doc.location.clone())
                                                .size(11.0)
                                                .color(theme.kit.text_muted),
                                        ),
                                ),
                        )
                        .when(!compact, |d| {
                            d.child(
                                div().w(96.0).child(
                                    text(doc.creator_name.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_secondary),
                                ),
                            )
                            .child(
                                div().w(96.0).child(
                                    text(doc.updated_at.clone())
                                        .size(12.5)
                                        .color(theme.kit.text_muted),
                                ),
                            )
                        })
                        .child(
                            h_flex()
                                .w(if compact { 128.0 } else { 292.0 })
                                .gap(2.0)
                                .items_center()
                                .child(icons::icon_button(
                                    ("dr-star", idx),
                                    icons::star(doc.starred, 15.0, theme.kit.text_muted),
                                    26.0,
                                    theme.hover_bg,
                                    move |_, _, app| {
                                        e_star.update(app, |this, tcx| {
                                            this.toggle_star(did, tcx);
                                            tcx.notify();
                                        });
                                    },
                                ))
                                .child(
                                    Button::new(("dr-prev", idx), t(locale, "common.preview"))
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            let ttl = dtitle.clone();
                                            let kd = dkind.clone();
                                            e_prev.update(app, |this, tcx| {
                                                let body = this
                                                    .snapshot
                                                    .doc_contents
                                                    .iter()
                                                    .find(|c| c.doc_id == did)
                                                    .map(|c| c.markdown.clone());
                                                this.admin_extras.file_preview.open_workspace_doc(
                                                    did,
                                                    &ttl,
                                                    &kd,
                                                    body.as_deref(),
                                                );
                                                tcx.notify();
                                            });
                                        }),
                                )
                                .when(!compact, |d| {
                                    d.child(
                                        Button::new(("dr-ren", idx), t(locale, "common.rename"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |win, app| {
                                                let fh = ren_focus.read(app).focus_handle().clone();
                                                e_ren.update(app, |this, tcx| {
                                                    this.open_rename_dialog(did, tcx);
                                                    tcx.notify();
                                                });
                                                win.focus(&fh);
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-dup", idx), t(locale, "common.duplicate"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_dup.update(app, |this, tcx| {
                                                    this.duplicate_doc(did, tcx);
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        Button::new(("dr-share", idx), t(locale, "common.share"))
                                            .ghost()
                                            .size(ButtonSize::Sm)
                                            .theme(theme.kit)
                                            .on_click(move |_, app| {
                                                e_share.update(app, |this, tcx| {
                                                    this.open_doc(did, tcx);
                                                    this.share_drawer_open = true;
                                                    tcx.notify();
                                                });
                                            }),
                                    )
                                })
                                .child(
                                    Button::new(("dr-del", idx), t(locale, "common.delete"))
                                        .ghost()
                                        .size(ButtonSize::Sm)
                                        .theme(theme.kit)
                                        .on_click(move |_, app| {
                                            e_trash.update(app, |this, tcx| {
                                                this.trash_doc(did, tcx);
                                                tcx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .child(div().w_full().h(1.0).bg(theme.kit.border));
        }
        content = content.child(table);
    }

    div().size_full().child(
        VScroll::new("drive-view", view.main_scroll_y, content)
            .bg(theme.canvas_bg)
            .theme(theme.kit)
            .on_scroll(move |dy, max_s, _, app| {
                e_scroll.update(app, |this, tcx| {
                    this.scroll_main_clamped(dy, max_s);
                    tcx.notify();
                });
            }),
    )
}

fn render_wiki_view(
    view: &OpenLarkAppView,
    profile: LayoutProfile,
    theme: OpenLarkTheme,
    entity: Entity<OpenLarkAppView>,
    window: &Window,
) -> Div {
    let locale = view.admin_extras.locale;
    let compact = profile.mode == LayoutMode::Compact;
    let pad = if compact { 16.0 } else { 28.0 };
    let (extra_pl, extra_pr) =
        super::top_band_extra_insets(window, profile.mode != LayoutMode::Expanded, 110.0);
    let e_new_wiki = entity.clone();
    let e_new_page = entity.clone();
    let e_scroll = entity.clone();
    let wiki_name_focus = view.wiki_name_input.clone();

    let active_space = view
        .active_wiki_space_id
        .and_then(|sid| view.snapshot.wiki_spaces.iter().find(|s| s.id == sid))
        .or_else(|| view.snapshot.wiki_spaces.first());
    let active_space_id = active_space.map(|s| s.id);
    let active_space_name = active_space
        .map(|s| s.name.clone())
        .unwrap_or_else(|| t(locale, "wiki.title").to_string());
    let active_space_desc = active_space
        .map(|s| s.description.clone())
        .unwrap_or_default();

    let header = v_flex()
        .w_full()
        .child(
            h_flex()
                .w_full()
                .pl(pad + extra_pl)
                .pr(pad + extra_pr)
                .pt(view.titlebar_inset + 14.0)
                .pb(14.0)
                .justify_between()
                .items_center()
                .gap(10.0)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(0.0)
                        .gap(10.0)
                        .items_center()
                        .when_some(
                            super::collapsed_sidebar_button(view, profile, theme, entity.clone()),
                            |d, btn| d.child(btn),
                        )
                        .child(
                            h_flex()
                                .w(36.0)
                                .h(36.0)
                                .flex_shrink_0()
                                .rounded(8.0)
                                .bg(theme.callout_bg)
                                .items_center()
                                .justify_center()
                                .child(icons::wiki(18.0, theme.kit.accent)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(2.0)
                                .child(
                                    text(t(locale, "wiki.title"))
                                        .size(18.0)
                                        .weight(600)
                                        .color(theme.kit.text_primary),
                                )
                                .child(
                                    text(match locale {
                                        Locale::ZhCn => format!(
                                            "独立知识空间与结构化目录树 · 共 {} 个知识库",
                                            view.snapshot.wiki_spaces.len()
                                        ),
                                        Locale::EnUs => format!(
                                            "Structured knowledge spaces · {} spaces",
                                            view.snapshot.wiki_spaces.len()
                                        ),
                                    })
                                    .size(12.0)
                                    .color(theme.kit.text_muted),
                                ),
                        ),
                )
                .child(
                    Button::new("wiki-new-btn", t(locale, "wiki.new_space"))
                        .primary()
                        .size(ButtonSize::Sm)
                        .theme(theme.kit)
                        .on_click(move |win, app| {
                            let fh = wiki_name_focus.read(app).focus_handle().clone();
                            e_new_wiki.update(app, |this, tcx| {
                                this.wiki_create_open = true;
                                tcx.notify();
                            });
                            win.focus(&fh);
                        }),
                ),
        )
        .child(div().w_full().h(1.0).bg(theme.kit.border));

    let mut spaces_grid = h_flex().w_full().gap(12.0).flex_wrap();
    for (idx, sp) in view.snapshot.wiki_spaces.iter().enumerate() {
        let active = active_space_id == Some(sp.id);
        let sid = sp.id;
        let e_sel = entity.clone();
        spaces_grid = spaces_grid.child(
            v_flex()
                .id(("wiki-space-card", idx))
                .when(compact, |d| d.w_full())
                .when(!compact, |d| d.flex_1().min_w(240.0))
                .p(16.0)
                .gap(8.0)
                .overflow_hidden()
                .bg(if active {
                    theme.callout_bg
                } else {
                    theme.canvas_bg
                })
                .border_1()
                .border_color(if active {
                    theme.kit.accent
                } else {
                    theme.kit.border
                })
                .rounded(10.0)
                .when(!active, |d| {
                    d.hover(|s| s.bg(theme.hover_bg).border_color(theme.kit.accent))
                })
                .cursor_pointer()
                .on_click(move |_, _, app| {
                    e_sel.update(app, |this, tcx| {
                        this.active_wiki_space_id = Some(sid);
                        tcx.notify();
                    });
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap(8.0)
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w(0.0)
                                .overflow_hidden()
                                .gap(8.0)
                                .items_center()
                                .child(icons::wiki(16.0, theme.kit.accent))
                                .child(
                                    text(sp.name.clone())
                                        .size(15.0)
                                        .weight(700)
                                        .color(theme.kit.text_primary),
                                ),
                        )
                        .when(active, |d| {
                            d.child(
                                Badge::new(("wiki-sp-active", idx), t(locale, "common.current"))
                                    .variant(BadgeVariant::Accent)
                                    .theme(theme.kit),
                            )
                        }),
                )
                .child(
                    text(sp.description.clone())
                        .size(12.5)
                        .color(theme.kit.text_secondary),
                )
                .child(
                    text(format!(
                        "{} docs · {} members · {}",
                        sp.doc_count, sp.member_count, sp.updated_at
                    ))
                    .size(11.5)
                    .color(theme.kit.text_muted),
                ),
        );
    }

    let wiki_docs: Vec<_> = view
        .snapshot
        .docs
        .iter()
        .filter(|d| !d.trashed && d.kind != "folder")
        .collect();

    let space_section_hdr = h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .flex_wrap()
        .gap(8.0)
        .child(
            v_flex()
                .gap(2.0)
                .child(
                    text(format!("{} ({})", active_space_name, wiki_docs.len()))
                        .size(14.5)
                        .weight(600)
                        .color(theme.kit.text_primary),
                )
                .when(!active_space_desc.is_empty(), |d| {
                    d.child(
                        text(active_space_desc)
                            .size(12.0)
                            .color(theme.kit.text_muted),
                    )
                }),
        )
        .child(
            Button::new("wiki-new-page-btn", t(locale, "wiki.new_page"))
                .secondary()
                .size(ButtonSize::Sm)
                .theme(theme.kit)
                .on_click(move |_, app| {
                    e_new_page.update(app, |this, tcx| {
                        this.create_new_item("未命名知识库页面", "doc", tcx);
                        if let Some(sid) = this.active_wiki_space_id {
                            if let Some(sp) = this
                                .snapshot
                                .wiki_spaces
                                .iter_mut()
                                .find(|s| s.id == sid)
                            {
                                sp.doc_count += 1;
                                sp.updated_at = "刚刚".to_string();
                            }
                        }
                        tcx.notify();
                    });
                }),
        );

    let mut docs_list = v_flex().w_full();
    docs_list = docs_list.child(div().w_full().h(1.0).bg(theme.kit.border));
    for (idx, doc) in wiki_docs.into_iter().enumerate() {
        let did = doc.id;
        let e_open = entity.clone();
        let e_star = entity.clone();
        let e_ren = entity.clone();
        let ren_focus = view.rename_input.clone();
        docs_list = docs_list
            .child(
                h_flex()
                    .id(("wiki-doc-row", idx))
                    .w_full()
                    .h(48.0)
                    .px(10.0)
                    .gap(10.0)
                    .justify_between()
                    .items_center()
                    .hover(|s| s.bg(theme.hover_bg))
                    .child(
                        h_flex()
                            .id(("wiki-doc-open", idx))
                            .flex_1()
                            .gap(10.0)
                            .items_center()
                            .cursor_pointer()
                            .on_click(move |_, _, app| {
                                e_open.update(app, |this, tcx| {
                                    this.open_doc(did, tcx);
                                    tcx.notify();
                                });
                            })
                            .child(icons::file_kind(&doc.kind, 18.0))
                            .child(
                                text(doc.title.clone())
                                    .size(13.5)
                                    .weight(500)
                                    .color(theme.kit.text_primary),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(6.0)
                            .items_center()
                            .when(!compact, |d| {
                                d.child(
                                    text(format!("{} · {}", doc.location, doc.updated_at))
                                        .size(12.0)
                                        .color(theme.kit.text_muted),
                                )
                            })
                            .child(icons::icon_button(
                                ("wiki-doc-star", idx),
                                icons::star(doc.starred, 14.0, theme.kit.text_muted),
                                24.0,
                                theme.hover_bg,
                                move |_, _, app| {
                                    e_star.update(app, |this, tcx| {
                                        this.toggle_star(did, tcx);
                                        tcx.notify();
                                    });
                                },
                            ))
                            .when(!compact, |d| {
                                d.child(icons::icon_button(
                                    ("wiki-doc-ren", idx),
                                    icons::edit(13.0, theme.kit.text_muted),
                                    24.0,
                                    theme.hover_bg,
                                    move |_, win, app| {
                                        let fh = ren_focus.read(app).focus_handle().clone();
                                        e_ren.update(app, |this, tcx| {
                                            this.open_rename_dialog(did, tcx);
                                            tcx.notify();
                                        });
                                        win.focus(&fh);
                                    },
                                ))
                            }),
                    ),
            )
            .child(div().w_full().h(1.0).bg(theme.kit.border));
    }

    v_flex()
        .id("wiki-view")
        .size_full()
        .bg(theme.canvas_bg)
        .overflow_hidden()
        .child(header)
        .child(
            div().w_full().flex_1().min_h(0.0).child(
                VScroll::new(
                    "wiki-scroll-viewport",
                    view.main_scroll_y,
                    v_flex()
                        .w_full()
                        .px(pad)
                        .py(20.0)
                        .gap(18.0)
                        .child(spaces_grid)
                        .child(space_section_hdr)
                        .child(docs_list),
                )
                .bg(theme.canvas_bg)
                .theme(theme.kit)
                .on_scroll(move |dy, max_s, _, app| {
                    e_scroll.update(app, |this, tcx| {
                        this.scroll_main_clamped(dy, max_s);
                        tcx.notify();
                    });
                }),
            ),
        )
}

fn drive_card(
    id: &'static str,
    icon: icons::SvgIcon,
    title: &'static str,
    desc: &'static str,
    compact: bool,
    theme: OpenLarkTheme,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    h_flex()
        .id(id)
        .when(compact, |d| d.w_full())
        .when(!compact, |d| d.flex_1().min_w(190.0))
        .h(64.0)
        .px(14.0)
        .gap(10.0)
        .items_center()
        .rounded(8.0)
        .overflow_hidden()
        .bg(theme.canvas_bg)
        .border_1()
        .border_color(theme.kit.border)
        .hover(|s| s.bg(theme.hover_bg))
        .cursor_pointer()
        .on_click(move |_, win, app| on_press(win, app))
        .child(
            h_flex()
                .w(32.0)
                .h(32.0)
                .flex_shrink_0()
                .rounded(7.0)
                .bg(theme.sidebar_bg)
                .items_center()
                .justify_center()
                .child(icon),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(0.0)
                .overflow_hidden()
                .gap(2.0)
                .child(
                    text(title)
                        .size(14.0)
                        .weight(500)
                        .color(theme.kit.text_primary),
                )
                .child(text(desc).size(11.5).color(theme.kit.text_muted)),
        )
}
