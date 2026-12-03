//! Pure-Rust, WASM-safe OOXML, ZIP/XML, CSV/TSV, XLSX, DOCX, Markdown, HTML,
//! PPTX, Mermaid, XMind, SVG codecs, and attachment text extractor.

use thiserror::Error;

pub mod board;
pub mod csv;
pub mod docx;
pub mod extract;
pub mod markdown;
pub mod pptx;
pub mod xlsx;
pub mod xml;
pub mod zip;

/// Unified error type returned by all `openlark-ooxml` codecs.
#[derive(Debug, Error)]
pub enum CodecError {
    #[error("ZIP error: {0}")]
    Zip(String),
    #[error("XML error: {0}")]
    Xml(String),
    #[error("CSV error: {0}")]
    Csv(String),
    #[error("XLSX error: {0}")]
    Xlsx(String),
    #[error("DOCX error: {0}")]
    Docx(String),
    #[error("Markdown/HTML error: {0}")]
    Markdown(String),
    #[error("PPTX error: {0}")]
    Pptx(String),
    #[error("Board/XMind error: {0}")]
    Board(String),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("UTF-8 decode error: {0}")]
    Utf8(#[from] std::str::Utf8Error),
}

pub type Result<T> = std::result::Result<T, CodecError>;

pub use board::{
    auto_layout, export_mindmap_to_xmind, export_mindmap_to_xmind_with_options, from_mermaid,
    parse_xmind_to_mindmap, render_board_svg, to_mermaid, BoardSvgOptions, FlowAlign, FlowArrow,
    FlowDirection, FlowEdge, FlowEdgeKind, FlowGraph, FlowNode, FlowPort, FlowShape, FlowStroke,
    FromMermaidOptions, MindDescriptionStyle, MindPaint, MindStyle, MindTextFormat, MindTopic,
    Point2D, XmindExportOptions, XmindImportOptions, XmindImportResult,
};
pub use csv::{
    format_csv, format_csv_with_options, format_tsv, infer_column_types, infer_value_type,
    parse_csv, parse_csv_with_options, parse_tsv, ColumnType, CsvOptions, LineEnding,
};
pub use docx::{
    build_docx, build_docx_with_options, inspect_image_info, parse_docx, parse_docx_with_options,
    safe_docx_link, DocxExportComment, DocxExportOptions, DocxImage, DocxImportOptions,
    DocxImportResult, DocxImportedComment, DocxImportedFootnote, DOCX_MAX_BYTES, DOCX_MIME,
};
pub use extract::{extract_text_for_index, MAX_EXTRACTED_ATTACHMENT_BYTES};
pub use markdown::{
    blocks_to_html, markdown_table_rows, parse_html, parse_inline, parse_markdown,
    serialize_inline, to_markdown, MdBlock, MdSpan,
};
pub use pptx::{
    export_slides_to_pptx, export_slides_to_pptx_with_options, parse_pptx_to_slides,
    render_deck_svg, render_slide_svg, ExportPptxOptions, PptxImportResult, PptxSlide,
    SlideChartData, SlideChartSeries, SlideChartType, SlideImageCrop, SlideLayout, SlideMediaAsset,
    SlideShape, SlideShapeKind, SlideSvgOptions, SlideTableData, SlideTextAlign,
    SlideTextParagraph, SlideTextRun, SlideTheme,
};
pub use xlsx::{
    column_name, parse_cell_ref, read_xlsx, read_xlsx_with_options, write_xlsx,
    write_xlsx_with_options, HorizontalAlign, ReadXlsxOptions, VerticalAlign, WriteXlsxOptions,
    XlsxBorder, XlsxCell, XlsxCellError, XlsxComment, XlsxDefinedName, XlsxFrozen, XlsxHyperlink,
    XlsxImportResult, XlsxLimits, XlsxMerge, XlsxScalar, XlsxSheet, XlsxStyle, XlsxWorkbook,
};
pub use xml::{
    attr, canonicalize_namespaces, child, children, escape_xml, parse_xml, parse_xml_with_options,
    text_content, XmlElement, XmlNode, XmlParseOptions, XML_DEFAULT_MAX_NODES, XML_MAX_DEPTH,
};
pub use zip::{
    crc32, create_zip, create_zip_with_options, deflate_raw, inflate_raw, list_zip,
    list_zip_with_limit, read_zip_entry, CompressionMode, ZipCreateOptions, ZipEntry,
    ZipEntryInput, ZIP_DEFAULT_MAX_ENTRIES,
};
