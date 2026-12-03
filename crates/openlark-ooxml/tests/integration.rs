use std::collections::BTreeMap;

use openlark_ooxml::board::{
    export_mindmap_to_xmind, from_mermaid, parse_xmind_to_mindmap, render_board_svg, to_mermaid,
    BoardSvgOptions, FlowArrow, FlowEdge, FlowEdgeKind, FlowGraph, FlowNode, FlowShape,
    FlowStroke, FromMermaidOptions, Point2D, XmindImportOptions,
};
use openlark_ooxml::csv::{
    format_csv_with_options, format_tsv, infer_column_types, parse_csv_with_options, parse_tsv,
    ColumnType, CsvOptions, LineEnding,
};
use openlark_ooxml::docx::{
    build_docx_with_options, inspect_image_info, parse_docx, parse_docx_with_options,
    DocxExportOptions, DocxImage, DocxImportOptions,
};
use openlark_ooxml::extract::extract_text_for_index;
use openlark_ooxml::markdown::{
    blocks_to_html, parse_html, parse_inline, parse_markdown, serialize_inline, to_markdown,
    MdBlock,
};
use openlark_ooxml::pptx::{
    export_slides_to_pptx_with_options, parse_pptx_to_slides, render_deck_svg, ExportPptxOptions,
    PptxSlide, SlideChartData, SlideChartSeries, SlideChartType, SlideLayout, SlideMediaAsset,
    SlideShape, SlideShapeKind, SlideSvgOptions, SlideTableData, SlideTextAlign,
    SlideTextParagraph, SlideTextRun,
};
use openlark_ooxml::xlsx::{
    read_xlsx, write_xlsx, XlsxCell, XlsxScalar, XlsxSheet, XlsxWorkbook,
};
use openlark_ooxml::xml::{
    canonicalize_namespaces, parse_xml, XmlParseOptions, parse_xml_with_options,
};
use openlark_ooxml::zip::{
    create_zip, create_zip_with_options, list_zip, read_zip_entry, CompressionMode,
    ZipCreateOptions, ZipEntryInput,
};

fn minimal_1x1_png() -> Vec<u8> {
    // Minimal valid 1x1 PNG header + IHDR + IEND for header/dimension inspection & embedding tests.
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    // IHDR chunk (length 13)
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&1u32.to_be_bytes()); // width = 1
    png.extend_from_slice(&1u32.to_be_bytes()); // height = 1
    png.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth 8, RGBA
    png.extend_from_slice(&0u32.to_be_bytes()); // dummy CRC
    png.extend_from_slice(&0u32.to_be_bytes());
    png.extend_from_slice(b"IEND");
    png.extend_from_slice(&0u32.to_be_bytes());
    png
}

#[test]
fn forged_zip_bomb_size_rejected_by_streaming_limit() {
    let payload = b"0123456789ABCDEF".repeat(400); // 6400 bytes
    let mut zip = create_zip(&[ZipEntryInput::new("bomb.txt", payload)]).unwrap();
    // Forge central directory uncompressed size (offset cd + 24) to claim 10 bytes
    let eocd = zip.len() - 22;
    let cd_offset = u32::from_le_bytes(zip[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    zip[cd_offset + 24..cd_offset + 28].copy_from_slice(&10u32.to_le_bytes());

    let entries = list_zip(&zip).unwrap();
    assert_eq!(entries[0].size, 10);
    let err = read_zip_entry(&zip, &entries[0], 1024).unwrap_err();
    assert!(err.to_string().contains("size limit"));
}

#[test]
fn xml_malformed_and_namespace_spoofing_checks() {
    assert!(parse_xml("<a><b></a></b>").is_err());
    assert!(parse_xml("<a><b/>").is_err());
    assert!(parse_xml(r#"<a x="1" x="2"/>"#).is_err());
    assert!(parse_xml("<a/><b/>").is_err());
    assert!(parse_xml("<a>&#x0;</a>").is_err());
    assert!(parse_xml("<a>&#xD800;</a>").is_err());
    assert!(parse_xml_with_options(
        "<a><b/></a>",
        XmlParseOptions {
            max_nodes: 10,
            max_depth: 1,
        }
    )
    .is_err());

    // Spoofed w: prefix pointing to non-WordprocessingML URI must not canonicalize to w:p
    let spoofed = parse_xml(r#"<w:document xmlns:w="https://evil.example/ns"><w:body><w:p/></w:body></w:document>"#).unwrap();
    let canon = canonicalize_namespaces(
        &spoofed,
        &[("http://schemas.openxmlformats.org/wordprocessingml/2006/main", "w")],
    )
    .unwrap();
    assert_ne!(canon.name, "w:document");
}

#[test]
fn csv_crlf_custom_delimiter_and_dates() {
    let rows = vec![
        vec!["date", "flag", "amount", "note"],
        vec!["2026-02-28", "true", "12.5", "a;b"],
        vec!["2024-02-29", "false", "-3", "c\"d"],
    ];
    let opts = CsvOptions {
        delimiter: ';',
        line_ending: LineEnding::Crlf,
    };
    let formatted = format_csv_with_options(&rows, opts);
    assert!(formatted.contains("\r\n"));
    let parsed = parse_csv_with_options(&formatted, opts);
    assert_eq!(parsed, rows);
    assert_eq!(
        infer_column_types(&parsed, true),
        vec![
            ColumnType::Date,
            ColumnType::Boolean,
            ColumnType::Number,
            ColumnType::Text,
        ]
    );

    let tsv = format_tsv(&rows);
    assert_eq!(parse_tsv(&tsv), rows);
}

#[test]
fn xlsx_shared_formulas_and_path_traversal_defense() {
    // Build a valid minimal xlsx with a shared formula and verify follower translation
    let entries = vec![
        ZipEntryInput::new(
            "[Content_Types].xml",
            br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.to_vec(),
        ),
        ZipEntryInput::new(
            "_rels/.rels",
            br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_vec(),
        ),
        ZipEntryInput::new(
            "xl/workbook.xml",
            br#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Calc" sheetId="1" r:id="rId1"/></sheets></workbook>"#.to_vec(),
        ),
        ZipEntryInput::new(
            "xl/_rels/workbook.xml.rels",
            br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#.to_vec(),
        ),
        ZipEntryInput::new(
            "xl/worksheets/sheet1.xml",
            br#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>10</v></c><c r="B1"><f t="shared" ref="B1:B2" si="0">A1*2</f><v>20</v></c></row><row r="2"><c r="A2"><v>15</v></c><c r="B2"><f t="shared" si="0"/><v>30</v></c></row></sheetData></worksheet>"#.to_vec(),
        ),
    ];
    let zip = create_zip(&entries).unwrap();
    let res = read_xlsx(&zip).unwrap();
    let b2 = res.workbook.sheets[0]
        .cells
        .iter()
        .find(|c| c.row == 1 && c.col == 1)
        .unwrap();
    assert_eq!(b2.formula.as_deref(), Some("=A2*2"));
    assert_eq!(b2.value, Some(XlsxScalar::Number(30.0)));

    // Invalid sheet name rejected
    let bad = XlsxWorkbook {
        sheets: vec![XlsxSheet {
            name: "Bad[Name]".to_string(),
            cells: vec![XlsxCell::number(0, 0, 1.0)],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert!(write_xlsx(&bad).is_err());
}

#[test]
fn docx_images_merged_tables_and_headings_1_to_6() {
    let png = minimal_1x1_png();
    assert_eq!(inspect_image_info(&png), Some(("image/png", 1, 1)));

    let mut blocks = parse_markdown("# H1\n## H2\n### H3\n#### H4\n##### H5\n###### H6\n");
    let mut tbl = MdBlock::table(vec![
        vec!["A".to_string(), "".to_string()],
        vec!["B".to_string(), "C".to_string()],
    ]);
    tbl.props
        .insert("tableMerges".to_string(), "[[0,0,1,2]]".to_string());
    blocks.push(tbl);

    let mut img_props = BTreeMap::new();
    img_props.insert("fileId".to_string(), "img1".to_string());
    img_props.insert("name".to_string(), "pixel".to_string());
    blocks.push(MdBlock {
        kind: "image".to_string(),
        text: String::new(),
        props: img_props,
        spans: Vec::new(),
    });

    let mut images = BTreeMap::new();
    images.insert(
        "img1".to_string(),
        DocxImage {
            data: png,
            content_type: "image/png",
            width: 1,
            height: 1,
        },
    );

    let bytes = build_docx_with_options(
        &blocks,
        &DocxExportOptions {
            images,
            ..Default::default()
        },
    )
    .unwrap();

    let imported = parse_docx_with_options(&bytes, DocxImportOptions { load_images: true }).unwrap();
    for lvl in 1..=6 {
        let k = format!("h{lvl}");
        assert!(imported.blocks.iter().any(|b| b.kind == k));
    }
    let imported_tbl = imported.blocks.iter().find(|b| b.kind == "table").unwrap();
    assert_eq!(
        imported_tbl.props.get("tableMerges").map(String::as_str),
        Some("[[0,0,1,2]]")
    );
    assert_eq!(imported.images.len(), 1);
    assert!(imported.blocks.iter().any(|b| b.kind == "image"));
}

#[test]
fn markdown_html_inline_edge_cases() {
    let spans = parse_inline("***bolditalic*** and ``code `tick` `` and **a**<!-- -->**b**");
    let md = serialize_inline(&spans);
    let reparsed = parse_inline(&md);
    assert_eq!(spans, reparsed);

    let blocks = parse_markdown("- item 1\n- item 2\n");
    let html = blocks_to_html(&blocks);
    let from_html = parse_html(&html);
    assert_eq!(from_html.len(), 2);
    assert!(to_markdown(&from_html).contains("- item 1"));
}

#[test]
fn pptx_table_chart_media_and_deck_svg() {
    let png = minimal_1x1_png();
    let mut media = BTreeMap::new();
    media.insert(
        "m1".to_string(),
        SlideMediaAsset {
            id: "m1".to_string(),
            mime_type: "image/png".to_string(),
            data: png,
            name: Some("dot.png".to_string()),
        },
    );

    let slides = vec![PptxSlide {
        title: "Data & Visuals".to_string(),
        body: String::new(),
        background: "#ffffff".to_string(),
        layout: SlideLayout::BlankTitle,
        notes: "Check chart".to_string(),
        hidden: false,
        shapes: vec![
            SlideShape {
                id: "tbl-1".to_string(),
                kind: SlideShapeKind::Table,
                x: 5.0,
                y: 25.0,
                width: Some(40.0),
                height: Some(30.0),
                color: "#3370ff".to_string(),
                table: Some(SlideTableData {
                    rows: vec![
                        vec!["Col1".to_string(), "Col2".to_string()],
                        vec!["V1".to_string(), "V2".to_string()],
                    ],
                    header_row: true,
                    header_fill: Some("#3370ff".to_string()),
                    border_color: None,
                }),
                ..Default::default()
            },
            SlideShape {
                id: "cht-1".to_string(),
                kind: SlideShapeKind::Chart,
                x: 50.0,
                y: 25.0,
                width: Some(40.0),
                height: Some(35.0),
                color: "#00b42a".to_string(),
                chart: Some(SlideChartData {
                    chart_type: SlideChartType::Column,
                    title: Some("Sales".to_string()),
                    categories: vec!["Q1".to_string(), "Q2".to_string()],
                    series: vec![SlideChartSeries {
                        name: "2026".to_string(),
                        values: vec![10.0, 20.0],
                        color: None,
                    }],
                }),
                ..Default::default()
            },
            SlideShape {
                id: "img-1".to_string(),
                kind: SlideShapeKind::Image,
                x: 5.0,
                y: 65.0,
                width: Some(10.0),
                height: Some(15.0),
                color: "#ffffff".to_string(),
                media_id: Some("m1".to_string()),
                ..Default::default()
            },
            SlideShape {
                id: "rich-1".to_string(),
                kind: SlideShapeKind::Text,
                x: 20.0,
                y: 65.0,
                width: Some(30.0),
                height: Some(20.0),
                color: "#1f2329".to_string(),
                paragraphs: Some(vec![SlideTextParagraph {
                    runs: vec![SlideTextRun {
                        text: "Bullet point".to_string(),
                        bold: Some(true),
                        ..Default::default()
                    }],
                    align: Some(SlideTextAlign::Left),
                    bullet: true,
                    level: None,
                }]),
                ..Default::default()
            },
        ],
    }];

    let svgs = render_deck_svg(
        &slides,
        &SlideSvgOptions {
            media: media.clone(),
            ..Default::default()
        },
    );
    assert_eq!(svgs.len(), 1);
    assert!(svgs[0].contains("data:image/png;base64,"));
    assert!(svgs[0].contains("Sales"));
    assert!(svgs[0].contains("Bullet point"));

    let pptx = export_slides_to_pptx_with_options(
        &slides,
        &ExportPptxOptions {
            media,
            ..Default::default()
        },
    )
    .unwrap();
    let imported = parse_pptx_to_slides(&pptx).unwrap();
    assert_eq!(imported.pages.len(), 1);
    assert_eq!(imported.media.len(), 1);
    assert!(imported.pages[0]
        .shapes
        .iter()
        .any(|s| s.kind == SlideShapeKind::Table));
    assert!(imported.pages[0]
        .shapes
        .iter()
        .any(|s| s.kind == SlideShapeKind::Image));
}

#[test]
fn board_strokes_curves_cycles_and_xmind() {
    let graph = FlowGraph {
        nodes: vec![
            FlowNode {
                id: "n1".to_string(),
                x: 20.0,
                y: 20.0,
                w: 120.0,
                h: 60.0,
                shape: FlowShape::Hexagon,
                text: "Node 1".to_string(),
                ..Default::default()
            },
            FlowNode {
                id: "n2".to_string(),
                x: 240.0,
                y: 140.0,
                w: 120.0,
                h: 60.0,
                shape: FlowShape::Cylinder,
                text: "Node 2".to_string(),
                ..Default::default()
            },
        ],
        edges: vec![FlowEdge {
            id: "e1".to_string(),
            from: "n1".to_string(),
            to: "n2".to_string(),
            label: Some("sync".to_string()),
            kind: Some(FlowEdgeKind::Curve),
            dashed: true,
            arrow: Some(FlowArrow::Both),
            ..Default::default()
        }],
        strokes: vec![FlowStroke {
            id: "s1".to_string(),
            points: vec![Point2D { x: 10.0, y: 10.0 }, Point2D { x: 50.0, y: 50.0 }],
            color: "#3370ff".to_string(),
            width: 2.0,
            marker: true,
        }],
        theme: "dark".to_string(),
        ..Default::default()
    };
    let svg = render_board_svg(&graph, &BoardSvgOptions::default());
    assert!(svg.contains("Node 1"));
    assert!(svg.contains("sync"));
    assert!(svg.contains(r#"data-stroke-id="s1""#));

    // Cycle handling in Mermaid auto_layout
    let cyclic = from_mermaid("flowchart TD\nA-->B\nB-->A\n", &FromMermaidOptions::default());
    assert_eq!(cyclic.nodes.len(), 2);
    assert_eq!(cyclic.edges.len(), 2);
    assert!(to_mermaid(&cyclic).contains("-->"));

    // XMind DEFLATE roundtrip
    let mm = from_mermaid("mindmap\n  root((Root))\n    A\n    B\n", &FromMermaidOptions::default());
    let xmind = export_mindmap_to_xmind(&mm).unwrap();
    let res = parse_xmind_to_mindmap(&xmind, &XmindImportOptions::default()).unwrap();
    assert_eq!(res.topic_count, 3);
}

#[test]
fn extract_sniffing_utf16_and_pdf_hex_strings() {
    // ZIP-sniffed DOCX with generic filename and MIME
    let docx = build_docx_with_options(
        &parse_markdown("Sniffed DOCX content"),
        &DocxExportOptions::default(),
    )
    .unwrap();
    assert_eq!(
        extract_text_for_index("attachment.bin", "application/zip", &docx).as_deref(),
        Some("Sniffed DOCX content")
    );

    // UTF-16LE BOM text file
    let mut utf16le = vec![0xff, 0xfe];
    for u in "Hello UTF16".encode_utf16() {
        utf16le.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(
        extract_text_for_index("note.txt", "text/plain", &utf16le).as_deref(),
        Some("Hello UTF16")
    );

    // PDF hex string
    let pdf = b"%PDF-1.4\nBT <48656C6C6F> Tj ET";
    assert_eq!(
        extract_text_for_index("hex.pdf", "application/pdf", pdf).as_deref(),
        Some("Hello")
    );

    // STORE ZIP compatibility check on DOCX
    let store_docx = build_docx_with_options(
        &parse_markdown("Stored paragraph"),
        &DocxExportOptions {
            compression: CompressionMode::Store,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        parse_docx(&store_docx).unwrap().blocks[0].text,
        "Stored paragraph"
    );

    // Ensure ZipCreateOptions exported & usable
    let z = create_zip_with_options(
        &[ZipEntryInput::new("a.txt", b"ok".to_vec())],
        ZipCreateOptions {
            compression: CompressionMode::Store,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(list_zip(&z).unwrap().len(), 1);
}
