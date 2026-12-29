//! Simple paged, searchable PDF. Unicode strings are emitted as hex codes,
//! never as PDF syntax. No annotations, scripts, links, or file embeds.
use super::Projection;
use std::fmt::Write;

struct Page {
    body: String,
    y: usize,
}
impl Page {
    fn new(index: usize) -> Self {
        Self {
            body: format!("1 1 1 rg 0 0 595 842 re f\n0.86 0.89 0.94 rg 44 777 507 1 re f\n0.10 0.29 0.84 rg 44 792 21 5 re f\nBT /F1 11 Tf 0.14 0.22 0.37 rg 74 791 Td (OpenLark     /     Studio) Tj ET\nBT /F1 10 Tf 0.31 0.4 0.55 rg 522 791 Td ({index:02}) Tj ET\n"),
            y:754,
        }
    }
    fn line(&mut self, value: &str, size: usize, color: &str) {
        let mut codes = String::new();
        for c in value.chars() {
            let n = match c as u32 {
                0..=31 => 32,
                0x10000.. => 0x25A1,
                u => u,
            };
            let _ = write!(codes, "{n:04X}");
        }
        let _ = writeln!(
            self.body,
            "BT /F2 {size} Tf {color} rg 44 {} Td <{codes}> Tj ET",
            self.y
        );
        self.y = self.y.saturating_sub(size + 8);
    }
}

fn lines(pages: &mut Vec<Page>, data: &str, size: usize, color: &str) {
    for part in data.lines() {
        let mut line = String::new();
        let mut used = 0;
        for c in part.chars().chain(['\n']) {
            let width = if c.is_ascii() {
                size * 3 / 4 + 1
            } else {
                size + 1
            };
            if used + width > 480 || c == '\n' {
                if pages.last().is_none_or(|page| page.y < 56) {
                    pages.push(Page::new(pages.len() + 1));
                }
                pages.last_mut().unwrap().line(&line, size, color);
                line.clear();
                used = 0;
            }
            if c != '\n' {
                line.push(c);
                used += width;
            }
        }
    }
}
fn stream(text: &str) -> String {
    format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len())
}

pub(super) fn report(p: &Projection) -> Vec<u8> {
    let mut pages = vec![Page::new(1)];
    lines(&mut pages, &p.title, 22, "0.05 0.15 0.33");
    for (i, row) in p.rows.iter().enumerate() {
        if pages.last().unwrap().y < 128 {
            pages.push(Page::new(pages.len() + 1))
        }
        let page = pages.last_mut().unwrap();
        page.y = page.y.saturating_sub(12);
        lines(
            &mut pages,
            &format!("{:02}    {}", i + 1, row.heading),
            15,
            "0.08 0.28 0.78",
        );
        lines(&mut pages, &row.text, 12, "0.12 0.18 0.26");
        lines(&mut pages, &row.citation, 10, "0.32 0.4 0.54");
    }
    let kids = (0..pages.len())
        .map(|i| format!("{} 0 R", i * 2 + 8))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objs=vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        format!("<< /Type /Pages /Count {} /Kids [{kids}] >>",pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        "<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H /DescendantFonts [5 0 R] /ToUnicode 7 0 R >>".into(),
        "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> /FontDescriptor 6 0 R /DW 1000 /W [1 95 500] >>".into(),
        "<< /Type /FontDescriptor /FontName /STSong-Light /Flags 6 /FontBBox [-250 -200 1100 900] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 >>".into(),
        stream("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /OL-Text def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n2 beginbfrange\n<0000> <D7FF> <0000>\n<E000> <FFFF> <E000>\nendbfrange\nendcmap\nCMapName currentdict /CMap defineresource pop\nend end")
    ];
    for p in pages {
        let id = objs.len() + 2;
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {id} 0 R >>"));
        objs.push(stream(&p.body));
    }
    let mut dst = String::from("%PDF-1.7\n");
    let mut offsets = vec![];
    for (i, obj) in objs.iter().enumerate() {
        offsets.push(dst.len());
        let _ = writeln!(dst, "{} 0 obj\n{obj}\nendobj", i + 1);
    }
    let xref = dst.len();
    let _ = writeln!(dst, "xref\n0 {}\n0000000000 65535 f ", objs.len() + 1);
    for off in offsets {
        let _ = writeln!(dst, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        dst,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
        objs.len() + 1
    );
    dst.into_bytes()
}
