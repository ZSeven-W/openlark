import { cellAlignKey, cellFillKey, cellRichKey, cellTableWrites, serializeTableRichSpans, tableCellAlign, tableCellFill, tableCellRich, tableDataOf, type TableCellMarks, type TableHorizontalAlign, type TableRichSpan, type TableVerticalAlign } from "./table-cells.js";
import { exportableTableMerges, exportableTableWidths, type TableMerge } from "./docx-tables.js";
/**
 * Word (.docx) import and export for Jiange documents, entirely client side.
 *
 * Export builds a minimal but valid WordprocessingML package (STORE zip) from
 * the collaborative doc view. Import unzips a .docx, walks word/document.xml
 * and produces the same `MdBlock` seeds the Markdown importer uses, so both
 * formats share one insertion path.
 */
import { CALLOUT_COLORS } from "./block-styles.js";
import { markdownTableRows, type MdBlock, type MdSpan } from "./markdown.js";
import { createZip, createZipAsync, listZip, readZipEntry, ZipError, type ZipEntry, type ZipEntryInput } from "./zip.js";
import { child, children, escapeXml, XmlError, type XmlElement } from "./xml.js";
import { parseDocxXml } from "./docx-xml.js";

export const DOCX_MAX_BYTES = 10 * 1024 * 1024;
/** Upper bound for any single inflated part we read from the archive. */
const PART_LIMIT = 64 * 1024 * 1024;
export const DOCX_MIME = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

// ---------------------------------------------------------------- shared

const NS_W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const NS_A = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_PIC = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const REL_DOC = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL_BASE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const TODO_UNCHECKED = "☐";
const TODO_CHECKED = "☑";
const MONO_FONT = "Consolas";
const LIST_INDENT = 420; // twips per indent level
// The exported page is A4, with 1440-twip left/right margins. One twip is
// 635 EMUs and one CSS pixel at 96 dpi is 9525 EMUs.
const DOCX_BODY_WIDTH_EMU = (11906 - 1440 * 2) * 635;
const EMUS_PER_PX = 9525;

/** Only these link schemes are written to or read from Word documents. */
export function safeDocxLink(url: string | undefined): string | undefined {
  if (!url) return undefined;
  try {
    const parsed = new URL(url);
    return parsed.protocol === "http:" || parsed.protocol === "https:" || parsed.protocol === "mailto:" ? url : undefined;
  } catch { return undefined; }
}

// ---------------------------------------------------------------- export

export interface DocxExportBlock {
  id?: string;
  parent?: string;
  type: string;
  props: Record<string, string>;
  spans: MdSpan[];
}

export interface DocxImage {
  data: Uint8Array;
  contentType: "image/png" | "image/jpeg" | "image/gif";
  width: number;
  height: number;
}

export interface DocxExportComment {
  id?: string | number;
  author: string;
  date?: string;
  body: string;
  blockId?: string;
  quote?: string;
  resolved?: boolean;
  replies?: { author: string; date?: string; body: string }[];
}

export interface DocxExportOptions {
  /** Tighter paragraph and heading spacing for short reports. Default styles are unchanged. */
  compactSpacing?: boolean;
  title?: string;
  /** Embedded image bytes keyed by the image block's fileId. */
  images?: Map<string, DocxImage>;
  /** Origin used to turn in-app links (files, `#/doc/…`) into absolute URLs. */
  origin?: string;
  now?: Date;
  /** Optional document comments exported as native Word comments (word/comments.xml). */
  comments?: DocxExportComment[];
  /** Optional running header text (word/header1.xml). */
  headerText?: string;
  /** Optional running footer text (word/footer1.xml). */
  footerText?: string;
  /** Include native Word dynamic PAGE / NUMPAGES fields in footer. */
  includePageNumbers?: boolean;
}

/** Identify PNG/JPEG/GIF bytes and read their pixel size from the header. */
export function imageInfo(data: Uint8Array): Omit<DocxImage, "data"> | null {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
  if (data.length >= 24 && view.getUint32(0) === 0x89504e47 && view.getUint32(4) === 0x0d0a1a0a && view.getUint32(12) === 0x49484452) {
    return { contentType: "image/png", width: view.getUint32(16), height: view.getUint32(20) };
  }
  if (data.length >= 10 && data[0] === 0x47 && data[1] === 0x49 && data[2] === 0x46) {
    return { contentType: "image/gif", width: view.getUint16(6, true), height: view.getUint16(8, true) };
  }
  if (data.length >= 4 && data[0] === 0xff && data[1] === 0xd8) {
    let p = 2;
    while (p + 9 < data.length) {
      if (data[p] !== 0xff) { p++; continue; }
      const marker = data[p + 1];
      if (marker === 0xd8 || marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7) || marker === 0xff) { p += marker === 0xff ? 1 : 2; continue; }
      const length = view.getUint16(p + 2);
      if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
        return { contentType: "image/jpeg", width: view.getUint16(p + 7), height: view.getUint16(p + 5) };
      }
      p += 2 + length;
    }
  }
  return null;
}

const TEXT_TYPES = new Set(["paragraph", "h1", "h2", "h3", "h4", "h5", "h6", "h7", "h8", "h9", "quote", "bullet", "ordered", "todo", "callout"]);
const SOURCE_TYPES = new Set(["code", "math", "diagram"]);
const DOCX_MARKS = new Set(["bold", "italic", "underline", "strike", "code", "link", "linkKind", "color", "bg"]);
const UNPAIRED_SURROGATE = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;

function absoluteLink(url: string | undefined, origin: string | undefined): string | undefined {
  if (!url) return undefined;
  if (url.startsWith("#/") && origin) return `${origin}/${url}`;
  return safeDocxLink(url);
}

/** Describe what the Word export cannot faithfully keep, without exposing document content. */
export function docxExportLosses(view: { blocks: DocxExportBlock[] }, options: { images?: Map<string, DocxImage>; origin?: string } = {}): string[] {
  const losses = new Set<string>();
  for (const block of view.blocks) {
    const text = block.spans.map((span) => span.text).join("");
    const rows = block.type === "table" ? markdownTableRows(tableDataOf(block.props)) : null;
    if (UNPAIRED_SURROGATE.test(text) || Object.values(block.props).some((value) => UNPAIRED_SURROGATE.test(value)) || rows?.some((row) => row.some((cell) => UNPAIRED_SURROGATE.test(cell)))) {
      losses.add("存在无效的 Unicode 字符，导出时会被替换");
    }
    if (block.type === "title") continue;
    if (block.type === "columns") losses.add("分栏布局会被展开为普通段落");
    else if (block.type === "table") {
      if (!rows) losses.add("表格数据格式异常，原始数据会作为文本导出");
      if (rows && exportableTableMerges(block.props.tableMerges, rows).loss) losses.add("部分合并区域无法无损导出，将拆分并保留单元格内容");
      if (rows && exportableTableMerges(block.props.tableMerges, rows).merges.length && Object.entries(block.props).some(([key, value]) => key.startsWith("tbl.fill.") && value)) losses.add("合并单元格中隐藏的背景色可能无法保留");
      if (rows && exportableTableMerges(block.props.tableMerges, rows).merges.length && Object.entries(block.props).some(([key, value]) => (key.startsWith("tbl.halign.") || key.startsWith("tbl.valign.")) && value)) losses.add("合并单元格中隐藏的对齐方式可能无法保留");
      const widths = rows ? exportableTableWidths(block.props.tableWidths, rows) : null;
      if (widths?.approximate) losses.add("部分表格列宽为自动或无效值，Word 中可能不同");
      if (widths?.oversized) losses.add("表格宽于 Word 正文，列宽可能缩放");
      if (text || Object.entries(block.props).some(([key, value]) => !["tableData", "tableMerges", "tableWidths", "tableHeader", "tableHeaderColumn"].includes(key) && !key.startsWith("tbl.") && value)
        || ![undefined, "", "row", "none"].includes(block.props.tableHeader) || ![undefined, "", "column", "none"].includes(block.props.tableHeaderColumn)) losses.add("表格的额外内容或设置无法完整保留");
    } else if (block.type === "image") {
      if (!block.props.fileId || !options.images?.has(block.props.fileId)) losses.add("部分图片无法读取或格式不受支持（仅支持 PNG/JPEG/GIF），只导出图片名称");
      const width = block.props.imageWidth;
      if (width && (!Number.isFinite(Number(width)) || Number(width) < 10 || Number(width) > 100)) losses.add("部分图片宽度异常，导出时会使用受限的宽度或原始大小");
    } else if (block.type === "file") losses.add("附件只导出为链接，不包含文件本身");
    else if (block.type === "bookmark" || block.type === "video") losses.add("网页卡片或视频只导出为链接");
    else if (block.type === "math" || block.type === "diagram") losses.add("公式和图表以源码文本导出，Word 中不会渲染");
    else if (block.type === "code" && block.props.lang) losses.add("代码块的语言设置不会保留");
    else if (block.type !== "divider" && !TEXT_TYPES.has(block.type) && !SOURCE_TYPES.has(block.type)) losses.add("部分特殊内容块无法完整导出");
    if (TEXT_TYPES.has(block.type)) {
      if (block.spans.some((span) => Object.entries(span.marks).some(([key, value]) => value && !DOCX_MARKS.has(key)))) losses.add("提及、行内公式等特殊文字样式以纯文本导出");
      if (block.spans.some((span) => span.marks.linkKind !== "text" && (span.marks.link?.startsWith("#/doc/") || /^#\/(s|p)\/[A-Za-z0-9_-]{1,256}$/.test(span.marks.link ?? "")))) losses.add("文档引用将作为普通超链接导出，重新导入后不会保留引用关系");
      if (block.spans.some((span) => span.marks.link && !absoluteLink(span.marks.link, options.origin))) losses.add("部分链接协议不受支持，已导出为普通文字");
    }
  }
  return [...losses];
}

function hexColor(value: string | undefined): string | undefined {
  if (!value) return undefined;
  const match = value.trim().match(/^#?([0-9a-fA-F]{6}|[0-9a-fA-F]{3})$/);
  if (!match) return undefined;
  const hex = match[1].length === 3 ? [...match[1]].map((c) => c + c).join("") : match[1];
  return hex.toUpperCase();
}

interface AssignedComment {
  cid: number;
  comment: DocxExportComment;
  placed: boolean;
}

class DocxWriter {
  rels: { id: string; type: string; target: string; external?: boolean }[] = [];
  media: { name: string; data: Uint8Array; ext: string }[] = [];
  nums: number[] = []; // extra numIds for ordered lists (restart numbering)
  comments: AssignedComment[] = [];
  private commentsByBlock = new Map<string, AssignedComment[]>();
  headerRelId?: string;
  footerRelId?: string;
  docPrId = 1;
  private nextRel = 1;
  constructor(readonly options: DocxExportOptions) {
    this.rel(`${REL_BASE}/styles`, "styles.xml");
    this.rel(`${REL_BASE}/numbering`, "numbering.xml");
    this.rel(`${REL_BASE}/settings`, "settings.xml");
    if (options.comments?.length) {
      let cid = 0;
      for (const c of options.comments) {
        const hasContent = !!c.body?.trim() || !!c.replies?.some((r) => r.body?.trim());
        if (!hasContent) continue;
        const entry: AssignedComment = { cid: cid++, comment: c, placed: false };
        this.comments.push(entry);
        if (c.blockId) {
          const list = this.commentsByBlock.get(c.blockId) ?? [];
          list.push(entry);
          this.commentsByBlock.set(c.blockId, list);
        }
      }
      if (this.comments.length) {
        this.rel(`${REL_BASE}/comments`, "comments.xml");
      }
    }
    if (options.headerText?.trim()) {
      this.headerRelId = this.rel(`${REL_BASE}/header`, "header1.xml");
    }
    if (options.footerText?.trim() || options.includePageNumbers) {
      this.footerRelId = this.rel(`${REL_BASE}/footer`, "footer1.xml");
    }
  }
  takeBlockComments(blockId: string | undefined): AssignedComment[] {
    if (!blockId) return [];
    const list = this.commentsByBlock.get(blockId);
    if (!list || !list.length) return [];
    const fresh = list.filter((c) => !c.placed);
    for (const c of fresh) c.placed = true;
    return fresh;
  }
  takeUnplacedComments(): AssignedComment[] {
    const rest = this.comments.filter((c) => !c.placed);
    for (const c of rest) c.placed = true;
    return rest;
  }
  rel(type: string, target: string, external = false): string {
    const id = `rId${this.nextRel++}`;
    this.rels.push({ id, type, target, external });
    return id;
  }
  hyperlink(url: string): string { return this.rel(`${REL_BASE}/hyperlink`, url, true); }

  runs(spans: MdSpan[], extraRPr = ""): string {
    let out = "";
    let i = 0;
    while (i < spans.length) {
      const link = absoluteLink(spans[i].marks.link, this.options.origin);
      if (!link) { out += this.run(spans[i].text, spans[i].marks, extraRPr); i++; continue; }
      let inner = "";
      while (i < spans.length && absoluteLink(spans[i].marks.link, this.options.origin) === link) {
        inner += this.run(spans[i].text, spans[i].marks, extraRPr, true);
        i++;
      }
      out += `<w:hyperlink r:id="${this.hyperlink(link)}" w:history="1">${inner}</w:hyperlink>`;
    }
    return out;
  }

  run(text: string, marks: Record<string, string>, extraRPr = "", link = false): string {
    let rPr = "";
    if (marks.code) rPr += `<w:rStyle w:val="JiangeInlineCode"/>`;
    else if (link) rPr += `<w:rStyle w:val="Hyperlink"/>`;
    if (marks.code) rPr += `<w:rFonts w:ascii="${MONO_FONT}" w:hAnsi="${MONO_FONT}" w:cs="${MONO_FONT}"/>`;
    if (marks.bold) rPr += "<w:b/><w:bCs/>";
    if (marks.italic) rPr += "<w:i/><w:iCs/>";
    if (marks.strike) rPr += "<w:strike/>";
    const color = hexColor(marks.color);
    if (color) rPr += `<w:color w:val="${color}"/>`;
    if (marks.underline) rPr += `<w:u w:val="single"/>`;
    const bg = hexColor(marks.bg);
    if (bg) rPr += `<w:shd w:val="clear" w:color="auto" w:fill="${bg}"/>`;
    rPr += extraRPr;
    return `<w:r>${rPr ? `<w:rPr>${rPr}</w:rPr>` : ""}${textContentXml(text)}</w:r>`;
  }

  image(image: DocxImage, name: string, widthPercent: number | undefined): string {
    const ext = image.contentType === "image/png" ? "png" : image.contentType === "image/gif" ? "gif" : "jpeg";
    const file = `image${this.media.length + 1}.${ext}`;
    this.media.push({ name: file, data: image.data, ext });
    const rid = this.rel(`${REL_BASE}/image`, `media/${file}`);
    const natural = Math.max(1, image.width);
    const cx = Math.max(1, Math.round(widthPercent === undefined
      ? Math.min(DOCX_BODY_WIDTH_EMU, natural * EMUS_PER_PX)
      : DOCX_BODY_WIDTH_EMU * widthPercent / 100));
    const cy = Math.max(1, Math.round(cx * Math.max(1, image.height) / natural));
    const id = this.docPrId++;
    return `<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="${cx}" cy="${cy}"/><wp:docPr id="${id}" name="图片 ${id}" descr="${escapeXml(name)}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri="${NS_PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="${id}" name="${file}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="${rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="${cx}" cy="${cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>`;
  }
}

function textContentXml(text: string): string {
  let out = "";
  const parts = text.split(/(\n|\t)/);
  for (const part of parts) {
    if (part === "\n") out += "<w:br/>";
    else if (part === "\t") out += "<w:tab/>";
    else if (part) out += `<w:t xml:space="preserve">${escapeXml(part)}</w:t>`;
  }
  return out;
}

function wrapCommentRuns(content: string, comments: AssignedComment[]): string {
  if (!comments.length) return content;
  const starts = comments.map((c) => `<w:commentRangeStart w:id="${c.cid}"/>`).join("");
  const ends = comments.map((c) => `<w:commentRangeEnd w:id="${c.cid}"/><w:r><w:commentReference w:id="${c.cid}"/></w:r>`).join("");
  return `${starts}${content}${ends}`;
}

function paragraph(pPr: string, content: string, comments: AssignedComment[] = []): string {
  return `<w:p>${pPr ? `<w:pPr>${pPr}</w:pPr>` : ""}${wrapCommentRuns(content, comments)}</w:p>`;
}

function alignXml(props: Record<string, string>): string {
  return props.align === "center" ? `<w:jc w:val="center"/>` : props.align === "right" ? `<w:jc w:val="right"/>` : "";
}

function indentLevel(props: Record<string, string>): number {
  const n = Number(props.indent ?? 0);
  return Number.isFinite(n) ? Math.max(0, Math.min(8, Math.floor(n))) : 0;
}

function splitRichLines(spans: readonly TableRichSpan[]): TableRichSpan[][] {
  const lines: TableRichSpan[][] = [[]];
  for (const span of spans) {
    const parts = span.text.split("\n");
    for (let i = 0; i < parts.length; i++) {
      if (i > 0) lines.push([]);
      if (parts[i]) lines[lines.length - 1].push(span.marks ? { text: parts[i], marks: span.marks } : { text: parts[i] });
    }
  }
  return lines;
}

function tableCellRunsXml(spans: readonly TableRichSpan[], heading: boolean): string {
  return spans.map((span) => {
    const m = span.marks;
    const rPr: string[] = [];
    if (heading || m?.bold) rPr.push("<w:b/><w:bCs/>");
    if (m?.italic) rPr.push("<w:i/><w:iCs/>");
    if (m?.underline) rPr.push('<w:u w:val="single"/>');
    if (m?.strike) rPr.push("<w:strike/>");
    if (m?.code) rPr.push('<w:rFonts w:ascii="Courier New" w:hAnsi="Courier New" w:cs="Courier New"/><w:shd w:val="clear" w:color="auto" w:fill="F2F3F5"/>');
    if (m?.color) rPr.push(`<w:color w:val="${m.color.slice(1)}"/>`);
    return `<w:r>${rPr.length ? `<w:rPr>${rPr.join("")}</w:rPr>` : ""}${textContentXml(span.text)}</w:r>`;
  }).join("");
}

function tableXml(rows: string[][], props: Record<string, string>): string {
  const cols = rows[0].length;
  const fixed = exportableTableWidths(props.tableWidths, rows).twips;
  const widths = fixed ?? Array.from({ length: cols }, () => Math.max(600, Math.floor(9026 / cols)));
  const grid = widths.map((width) => `<w:gridCol w:w="${width}"/>`).join("");
  const header = props.tableHeader !== "none", headerColumn = props.tableHeaderColumn === "column";
  const look = (0x400 | (header ? 0x20 : 0) | (headerColumn ? 0x80 : 0)).toString(16).padStart(4, "0").toUpperCase();
  const covers = new Map<string, TableMerge>();
  for (const merge of exportableTableMerges(props.tableMerges, rows).merges) {
    const [r, c, rs, cs] = merge;
    for (let y = r; y < r + rs; y++) for (let x = c; x < c + cs; x++) covers.set(`${y}:${x}`, merge);
  }
  const body = rows.map((row, r) => `<w:tr>${r === 0 && header ? "<w:trPr><w:tblHeader/></w:trPr>" : ""}${row.map((cell, c) => {
    const merge = covers.get(`${r}:${c}`);
    if (merge && c !== merge[1]) return "";
    const span = merge?.[3] ?? 1, vertical = merge && merge[2] > 1 ? (r === merge[0] ? '<w:vMerge w:val="restart"/>' : '<w:vMerge/>') : "";
    const heading = (header && r === 0) || (headerColumn && c === 0);
    const anchorRow = merge?.[0] ?? r;
    const horizontal = tableCellAlign(props, anchorRow, c, "horizontal"), vAlign = tableCellAlign(props, anchorRow, c, "vertical");
    const richLines = splitRichLines(tableCellRich(props, anchorRow, c, cell));
    const paras = richLines.map((lineSpans) => paragraph(horizontal === "left" ? "" : `<w:jc w:val="${horizontal}"/>`, lineSpans.length ? tableCellRunsXml(lineSpans, heading) : "")).join("");
    const width = widths.slice(c, c + span).reduce((sum, n) => sum + n, 0);
    const fill = tableCellFill(props, anchorRow, c).slice(1) || (heading ? "F5F6F7" : "");
    return `<w:tc><w:tcPr><w:tcW w:w="${width}" w:type="dxa"/>${span > 1 ? `<w:gridSpan w:val="${span}"/>` : ""}${vertical}${fill ? `<w:shd w:val="clear" w:color="auto" w:fill="${fill}"/>` : ""}${vAlign === "top" ? "" : `<w:vAlign w:val="${vAlign === "middle" ? "center" : "bottom"}"/>`}</w:tcPr>${paras}</w:tc>`;
  }).join("")}</w:tr>`).join("");
  const layout = fixed ? `<w:tblW w:w="${widths.reduce((sum, n) => sum + n, 0)}" w:type="dxa"/><w:tblLayout w:type="fixed"/>` : `<w:tblW w:w="0" w:type="auto"/>`;
  return `<w:tbl><w:tblPr><w:tblStyle w:val="JiangeTable"/>${layout}<w:tblLook w:val="${look}" w:firstRow="${header ? 1 : 0}" w:lastRow="0" w:firstColumn="${headerColumn ? 1 : 0}" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid>${grid}</w:tblGrid>${body}</w:tbl>`;
}

function columnsTableXml(colBlock: DocxExportBlock, allBlocks: DocxExportBlock[], consumed: Set<string>, w: DocxWriter): string {
  if (!colBlock.id) return "";
  const directCols = allBlocks.filter((b) => b.id && b.parent === colBlock.id);
  if (directCols.length === 0) return "";
  const collectSubtree = (root: DocxExportBlock): DocxExportBlock[] => {
    const res: DocxExportBlock[] = [root];
    consumed.add(root.id!);
    for (const candidate of allBlocks) {
      if (candidate.id && candidate.parent === root.id && !consumed.has(candidate.id)) {
        res.push(...collectSubtree(candidate));
      }
    }
    return res;
  };
  const totalWidth = 9026;
  const colWidth = Math.max(600, Math.floor(totalWidth / directCols.length));
  const grid = directCols.map(() => `<w:gridCol w:w="${colWidth}"/>`).join("");
  const cells = directCols.map((col) => {
    const subtree = collectSubtree(col);
    const inner = bodyXml(subtree, w) || "<w:p/>";
    return `<w:tc><w:tcPr><w:tcW w:w="${colWidth}" w:type="dxa"/><w:tcMar><w:left w:w="120" w:type="dxa"/><w:right w:w="120" w:type="dxa"/></w:tcMar></w:tcPr>${inner}</w:tc>`;
  }).join("");
  const noBorders = `<w:tblBorders><w:top w:val="none" w:sz="0" w:space="0" w:color="auto"/><w:left w:val="none" w:sz="0" w:space="0" w:color="auto"/><w:bottom w:val="none" w:sz="0" w:space="0" w:color="auto"/><w:right w:val="none" w:sz="0" w:space="0" w:color="auto"/><w:insideH w:val="none" w:sz="0" w:space="0" w:color="auto"/><w:insideV w:val="none" w:sz="0" w:space="0" w:color="auto"/></w:tblBorders>`;
  return `<w:tbl><w:tblPr><w:tblW w:w="${totalWidth}" w:type="dxa"/><w:tblLayout w:type="fixed"/>${noBorders}</w:tblPr><w:tblGrid>${grid}</w:tblGrid><w:tr>${cells}</w:tr></w:tbl>`;
}

function bodyXml(blocks: DocxExportBlock[], w: DocxWriter): string {
  const out: string[] = [];
  const consumed = new Set<string>();
  let orderedNum = 0;
  let inList = false;
  for (const block of blocks) {
    if (block.id && consumed.has(block.id)) continue;
    const spans = block.spans.filter((span) => span.text);
    const text = spans.map((span) => span.text).join("");
    const blockComments = w.takeBlockComments(block.id);
    const isList = block.type === "bullet" || block.type === "ordered" || block.type === "todo";
    if (!isList) { inList = false; orderedNum = 0; }
    switch (block.type) {
      case "title":
        if (text.trim()) out.push(paragraph(`<w:pStyle w:val="Title"/>`, w.runs(spans), blockComments));
        break;
      case "h1": case "h2": case "h3": case "h4": case "h5": case "h6": case "h7": case "h8": case "h9":
        out.push(paragraph(`<w:pStyle w:val="Heading${block.type[1]}"/>${alignXml(block.props)}`, w.runs(spans), blockComments));
        break;
      case "bullet":
        out.push(paragraph(`<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="${indentLevel(block.props)}"/><w:numId w:val="1"/></w:numPr>${alignXml(block.props)}`, w.runs(spans), blockComments));
        break;
      case "ordered":
        if (!inList || !orderedNum) { w.nums.push(w.nums.length + 2); orderedNum = w.nums.at(-1)!; }
        out.push(paragraph(`<w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="${indentLevel(block.props)}"/><w:numId w:val="${orderedNum}"/></w:numPr>${alignXml(block.props)}`, w.runs(spans), blockComments));
        break;
      case "todo": {
        const level = indentLevel(block.props);
        const box = block.props.checked === "true" ? TODO_CHECKED : TODO_UNCHECKED;
        out.push(paragraph(`<w:pStyle w:val="JiangeTodo"/><w:ind w:left="${LIST_INDENT * (level + 1)}" w:hanging="${LIST_INDENT}"/>${alignXml(block.props)}`, w.run(`${box} `, {}) + w.runs(spans), blockComments));
        break;
      }
      case "quote":
        out.push(paragraph(`<w:pStyle w:val="Quote"/>${alignXml(block.props)}`, w.runs(spans), blockComments));
        break;
      case "callout": {
        const [fill, border] = CALLOUT_COLORS[Number(block.props.color ?? 0)] ?? CALLOUT_COLORS[0];
        const b = `w:val="single" w:sz="6" w:space="4" w:color="${border.slice(1)}"`;
        const icon = block.props.emoji ? w.run(`${block.props.emoji} `, {}, `<w:rStyle w:val="JiangeCalloutIcon"/>`) : "";
        out.push(paragraph(`<w:pStyle w:val="JiangeCallout"/><w:pBdr><w:top ${b}/><w:left ${b}/><w:bottom ${b}/><w:right ${b}/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="${fill.slice(1)}"/>${alignXml(block.props)}`, icon + w.runs(spans), blockComments));
        break;
      }
      case "code":
        out.push(paragraph(`<w:pStyle w:val="JiangeCode"/>`, text ? `<w:r><w:rPr><w:rFonts w:ascii="${MONO_FONT}" w:hAnsi="${MONO_FONT}" w:cs="${MONO_FONT}"/></w:rPr>${textContentXml(text)}</w:r>` : "", blockComments));
        break;
      case "math":
      case "diagram":
        out.push(paragraph(`<w:pStyle w:val="${block.type === "math" ? "JiangeMath" : "JiangeDiagram"}"/>`, text ? `<w:r><w:rPr><w:rFonts w:ascii="${MONO_FONT}" w:hAnsi="${MONO_FONT}" w:cs="${MONO_FONT}"/></w:rPr>${textContentXml(text)}</w:r>` : "", blockComments));
        break;
      case "divider":
        out.push(paragraph(`<w:pStyle w:val="JiangeDivider"/><w:pBdr><w:bottom w:val="single" w:sz="6" w:space="1" w:color="DEE0E3"/></w:pBdr>`, "", blockComments));
        break;
      case "table": {
        const rows = markdownTableRows(tableDataOf(block.props));
        if (rows) { out.push(tableXml(rows, block.props)); out.push(paragraph("", "", blockComments)); }
        else out.push(paragraph(`<w:pStyle w:val="JiangeCode"/>`, w.run(tableDataOf(block.props), { code: "true" }), blockComments));
        break;
      }
      case "image": {
        const image = block.props.fileId ? w.options.images?.get(block.props.fileId) : undefined;
        const name = block.props.name || "图片";
        const rawWidth = Number(block.props.imageWidth);
        const width = Number.isFinite(rawWidth) && rawWidth > 0 ? Math.max(10, Math.min(100, rawWidth)) : undefined;
        // Images default to centered in Jiange; normal Word paragraphs default left.
        const imageAlignment = block.props.align === "left" || block.props.align === "right" ? block.props.align : "center";
        const alignment = alignXml({ align: imageAlignment });
        if (image) out.push(paragraph(alignment, w.image(image, name, width), blockComments));
        else out.push(paragraph(alignment, w.run(`[图片：${name}]`, {}), blockComments));
        if (block.props.caption) out.push(paragraph(`<w:pStyle w:val="Caption"/>${alignment}`, w.run(block.props.caption, {})));
        break;
      }
      case "file": {
        const name = block.props.name || text || "附件";
        const url = block.props.fileId && w.options.origin ? `${w.options.origin}/api/files/${encodeURIComponent(block.props.fileId)}` : block.props.url;
        out.push(paragraph("", w.runs([{ text: `📎 ${name}`, marks: url ? { link: url } : {} }]), blockComments));
        break;
      }
      case "bookmark":
      case "video": {
        const url = block.props.url;
        const label = block.props.title || url || text || (block.type === "video" ? "视频" : "网页");
        out.push(paragraph("", w.runs([{ text: label, marks: url ? { link: url } : {} }]), blockComments));
        break;
      }
      case "embed": {
        const kindLabel = block.props.resourceKind === "sheet" ? "电子表格" : block.props.resourceKind === "base" ? "多维表格" : block.props.resourceKind === "survey" ? "问卷" : block.props.resourceKind === "slides" ? "幻灯片" : "资源";
        const route = block.props.resourceKind === "sheet" || block.props.resourceKind === "base" || block.props.resourceKind === "survey" || block.props.resourceKind === "slides" ? block.props.resourceKind : "doc";
        const title = block.props.title || (block.props.resourceId ? `#${block.props.resourceId}` : kindLabel);
        const url = block.props.resourceId ? `#/${route}/${block.props.resourceId}` : undefined;
        out.push(paragraph("", w.runs([{ text: `嵌入${kindLabel}：${title}`, marks: url ? { link: url } : {} }]), blockComments));
        break;
      }
      case "reminder": {
        const box = block.props.done === "true" ? TODO_CHECKED : TODO_UNCHECKED;
        const when = [block.props.date, block.props.time].filter(Boolean).join(" ");
        const body = [when, block.props.label].filter(Boolean).join(" ").trim() || "日期提醒";
        out.push(paragraph(`<w:pStyle w:val="JiangeTodo"/>`, w.run(`${box} ⏰ ${body}`, {}), blockComments));
        break;
      }
      case "columns": {
        const tbl = columnsTableXml(block, blocks, consumed, w);
        if (tbl) out.push(tbl);
        if (blockComments.length) out.push(paragraph("", "", blockComments));
        break;
      }
      default:
        out.push(paragraph(alignXml(block.props), w.runs(spans), blockComments));
    }
    if (isList) inList = true;
  }
  return out.join("");
}

function stylesXml(compact: boolean) {
  const heading = (n: number, size: number) => `<w:style w:type="paragraph" w:styleId="Heading${n}"><w:name w:val="heading ${n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="${compact ? 160 : n <= 2 ? 360 : 240}" w:after="${compact ? 80 : 120}"/><w:outlineLvl w:val="${n - 1}"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="${size}"/><w:szCs w:val="${size}"/></w:rPr></w:style>`;
  const mono = `<w:rFonts w:ascii="${MONO_FONT}" w:hAnsi="${MONO_FONT}" w:cs="${MONO_FONT}"/>`;
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="${NS_W}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:eastAsia="Microsoft YaHei" w:hAnsi="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="${compact ? 60 : 120}" w:line="${compact ? 260 : 300}" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:semiHidden/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="240"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="52"/><w:szCs w:val="52"/></w:rPr></w:style>
${heading(1, 40)}${heading(2, 32)}${heading(3, 28)}${heading(4, 26)}${heading(5, 24)}${heading(6, 22)}${heading(7, 22)}${heading(8, 20)}${heading(9, 20)}
<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="BBBFC4"/></w:pBdr><w:ind w:left="240"/></w:pPr><w:rPr><w:color w:val="646A73"/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:contextualSpacing/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeTodo"><w:name w:val="Jiange Todo"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="60"/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeCode"><w:name w:val="Jiange Code"/><w:basedOn w:val="Normal"/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F5F6F7"/><w:spacing w:after="120" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr>${mono}<w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeMath"><w:name w:val="Jiange Math"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr>${mono}</w:rPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeDiagram"><w:name w:val="Jiange Diagram"/><w:basedOn w:val="JiangeCode"/></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeCallout"><w:name w:val="Jiange Callout"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="120" w:right="120"/></w:pPr></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="JiangeDivider"><w:name w:val="Jiange Divider"/><w:basedOn w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style>
<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="245BDB"/><w:u w:val="single"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="JiangeInlineCode"><w:name w:val="Jiange Inline Code"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr>${mono}<w:shd w:val="clear" w:color="auto" w:fill="EFF0F1"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="JiangeCalloutIcon"><w:name w:val="Jiange Callout Icon"/><w:basedOn w:val="DefaultParagraphFont"/></w:style>
<w:style w:type="table" w:customStyle="1" w:styleId="JiangeTable"><w:name w:val="Jiange Table"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:left w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:right w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="DEE0E3"/></w:tblBorders></w:tblPr></w:style>
</w:styles>`;
}

function numberingXml(orderedNums: number[]): string {
  const bulletChars = ["•", "◦", "▪"];
  const orderedFormats = ["decimal", "lowerLetter", "lowerRoman"];
  const level = (l: number, format: string, text: string, font = "") => `<w:lvl w:ilvl="${l}"><w:start w:val="1"/><w:numFmt w:val="${format}"/><w:lvlText w:val="${escapeXml(text)}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="${LIST_INDENT * (l + 1)}" w:hanging="${LIST_INDENT}"/></w:pPr>${font}</w:lvl>`;
  const bullets = Array.from({ length: 9 }, (_, l) => level(l, "bullet", bulletChars[l % 3])).join("");
  const ordered = Array.from({ length: 9 }, (_, l) => level(l, orderedFormats[l % 3], `%${l + 1}.`)).join("");
  const restart = Array.from({ length: 9 }, (_, l) => `<w:lvlOverride w:ilvl="${l}"><w:startOverride w:val="1"/></w:lvlOverride>`).join("");
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="${NS_W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>${bullets}</w:abstractNum><w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>${ordered}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>${orderedNums.map((id) => `<w:num w:numId="${id}"><w:abstractNumId w:val="1"/>${restart}</w:num>`).join("")}</w:numbering>`;
}

function commentsXml(comments: AssignedComment[], fallbackDate: string): string {
  const items = comments.map(({ cid, comment }) => {
    const author = comment.author?.trim() || "协作者";
    const initials = [...author].slice(0, 2).join("");
    const date = comment.date && !Number.isNaN(Date.parse(comment.date)) ? new Date(comment.date).toISOString().replace(/\.\d+Z$/, "Z") : fallbackDate;
    const paras: string[] = [];
    const mainLines = (comment.body || "").split(/\r?\n/);
    const statusPrefix = comment.resolved ? "[已解决] " : "";
    for (let i = 0; i < mainLines.length; i++) {
      const line = i === 0 ? statusPrefix + mainLines[i] : mainLines[i];
      paras.push(`<w:p><w:r>${textContentXml(line)}</w:r></w:p>`);
    }
    if (comment.replies?.length) {
      for (const reply of comment.replies) {
        if (!reply.body?.trim()) continue;
        const rAuthor = reply.author?.trim() || "协作者";
        paras.push(`<w:p><w:r><w:rPr><w:color w:val="646A73"/></w:rPr>${textContentXml(`↳ ${rAuthor}：${reply.body}`)}</w:r></w:p>`);
      }
    }
    return `<w:comment w:id="${cid}" w:author="${escapeXml(author)}" w:date="${escapeXml(date)}" w:initials="${escapeXml(initials)}">${paras.join("")}</w:comment>`;
  }).join("");
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<w:comments xmlns:w="${NS_W}">${items}</w:comments>`;
}

function headerXml(text: string): string {
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:hdr xmlns:w="${NS_W}"><w:p><w:pPr><w:jc w:val="right"/><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="4" w:color="E5E6EB"/></w:pBdr></w:pPr><w:r><w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr>${textContentXml(text.trim())}</w:r></w:p></w:hdr>`;
}

function footerXml(text: string | undefined, includePageNumbers: boolean): string {
  const runs: string[] = [];
  const muted = `<w:rPr><w:color w:val="8F959E"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr>`;
  if (text?.trim()) {
    runs.push(`<w:r>${muted}${textContentXml(text.trim())}</w:r>`);
  }
  if (includePageNumbers) {
    if (runs.length) runs.push(`<w:r>${muted}${textContentXml("  ·  ")}</w:r>`);
    runs.push(`<w:r>${muted}${textContentXml("第 ")}</w:r>`);
    runs.push(`<w:fldSimple w:instr=" PAGE "><w:r>${muted}<w:t>1</w:t></w:r></w:fldSimple>`);
    runs.push(`<w:r>${muted}${textContentXml(" 页 / 共 ")}</w:r>`);
    runs.push(`<w:fldSimple w:instr=" NUMPAGES "><w:r>${muted}<w:t>1</w:t></w:r></w:fldSimple>`);
    runs.push(`<w:r>${muted}${textContentXml(" 页")}</w:r>`);
  }
  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:ftr xmlns:w="${NS_W}"><w:p><w:pPr><w:jc w:val="center"/><w:pBdr><w:top w:val="single" w:sz="4" w:space="4" w:color="E5E6EB"/></w:pBdr></w:pPr>${runs.join("")}</w:p></w:ftr>`;
}

function buildDocxEntries(view: { blocks: DocxExportBlock[] }, options: DocxExportOptions = {}): ZipEntryInput[] {
  const w = new DocxWriter(options);
  const blocks = view.blocks.some((b) => b.type === "title") || !options.title
    ? view.blocks
    : [{ type: "title", props: {}, spans: [{ text: options.title, marks: {} }] }, ...view.blocks];
  let body = bodyXml(blocks, w);
  const unplaced = w.takeUnplacedComments();
  if (unplaced.length) {
    body += paragraph("", "", unplaced);
  }
  const sectRefs = `${w.headerRelId ? `<w:headerReference w:type="default" r:id="${w.headerRelId}"/>` : ""}${w.footerRelId ? `<w:footerReference w:type="default" r:id="${w.footerRelId}"/>` : ""}`;
  const document = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="${NS_W}" xmlns:r="${NS_R}" xmlns:wp="${NS_WP}" xmlns:a="${NS_A}" xmlns:pic="${NS_PIC}"><w:body>${body}<w:sectPr>${sectRefs}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="851" w:footer="992" w:gutter="0"/></w:sectPr></w:body></w:document>`;
  const encoder = new TextEncoder();
  const title = options.title ?? blocks.find((b) => b.type === "title")?.spans.map((s) => s.text).join("") ?? "";
  const now = (options.now ?? new Date()).toISOString().replace(/\.\d+Z$/, "Z");
  const mediaTypes = [...new Set(w.media.map((m) => m.ext))].map((ext) => `<Default Extension="${ext}" ContentType="image/${ext}"/>`).join("");
  const extraOverrides = [
    w.comments.length ? `<Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>` : "",
    w.headerRelId ? `<Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/>` : "",
    w.footerRelId ? `<Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/>` : "",
  ].join("");
  const contentTypes = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>${mediaTypes}<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>${extraOverrides}<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>`;
  const rootRels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="${REL_DOC}" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="${REL_BASE}/extended-properties" Target="docProps/app.xml"/></Relationships>`;
  const docRels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${w.rels.map((r) => `<Relationship Id="${r.id}" Type="${r.type}" Target="${escapeXml(r.target)}"${r.external ? ` TargetMode="External"` : ""}/>`).join("")}</Relationships>`;
  const core = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>${escapeXml(title)}</dc:title><dc:creator>Jiange</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">${now}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">${now}</dcterms:modified></cp:coreProperties>`;
  const app = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Jiange</Application></Properties>`;
  const settings = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="${NS_W}"><w:defaultTabStop w:val="420"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>`;
  return [
    { name: "[Content_Types].xml", data: encoder.encode(contentTypes) },
    { name: "_rels/.rels", data: encoder.encode(rootRels) },
    { name: "docProps/core.xml", data: encoder.encode(core) },
    { name: "docProps/app.xml", data: encoder.encode(app) },
    { name: "word/document.xml", data: encoder.encode(document) },
    { name: "word/styles.xml", data: encoder.encode(stylesXml(options.compactSpacing === true)) },
    { name: "word/numbering.xml", data: encoder.encode(numberingXml(w.nums)) },
    { name: "word/settings.xml", data: encoder.encode(settings) },
    { name: "word/_rels/document.xml.rels", data: encoder.encode(docRels) },
    ...(w.comments.length ? [{ name: "word/comments.xml", data: encoder.encode(commentsXml(w.comments, now)) }] : []),
    ...(w.headerRelId ? [{ name: "word/header1.xml", data: encoder.encode(headerXml(options.headerText!)) }] : []),
    ...(w.footerRelId ? [{ name: "word/footer1.xml", data: encoder.encode(footerXml(options.footerText, !!options.includePageNumbers)) }] : []),
    ...w.media.map((m) => ({ name: `word/media/${m.name}`, data: m.data })),
  ];
}

/** Build a .docx package synchronously (STORE ZIP). */
export function buildDocx(view: { blocks: DocxExportBlock[] }, options: DocxExportOptions = {}): Uint8Array {
  return createZip(buildDocxEntries(view, options), options.now);
}

/** Build a DEFLATE-compressed .docx package asynchronously. */
export async function buildDocxAsync(view: { blocks: DocxExportBlock[] }, options: DocxExportOptions = {}): Promise<Uint8Array> {
  return createZipAsync(buildDocxEntries(view, options), { modified: options.now, compression: "deflate" });
}

// ---------------------------------------------------------------- import

export class DocxImportError extends Error {}

export interface DocxImportedComment {
  id: string;
  author: string;
  date?: string;
  text: string;
  quote?: string;
  /** Zero-based index into result.blocks where this comment was anchored, if known. */
  blockIndex?: number;
}

export interface DocxImportedFootnote {
  id: string;
  kind: "footnote" | "endnote";
  text: string;
}

export interface DocxImportResult {
  blocks: MdBlock[];
  /** Text of the first Title-styled paragraph, if any (not included in blocks). */
  title?: string;
  warnings: string[];
  /** Embedded image parts, referenced by importImageId until uploaded. */
  images?: Map<string, DocxImage>;
  /** Parsed Word comments (word/comments.xml) with anchored block indices & quotes. */
  comments?: DocxImportedComment[];
  /** Parsed Word footnotes & endnotes (also appended as readable blocks at the end). */
  footnotes?: DocxImportedFootnote[];
  /** Extracted running header text (word/header*.xml), if any. */
  headerText?: string;
  /** Extracted running footer text (word/footer*.xml), if any. */
  footerText?: string;
}

type InlineOutput = {
  spans: MdSpan[];
  icon: string;
  image: boolean;
  images: { at: number; id: string; name: string; width?: number }[];
  textBoxes: string[];
  commentRefs: string[];
};

interface RawDocxComment {
  id: string;
  author: string;
  date?: string;
  text: string;
}

function extractPlainXmlText(root: XmlElement, skipPageFields = false): string {
  const lines: string[] = [];
  const walkPara = (p: XmlElement) => {
    let line = "";
    let inInstr = false;
    const walk = (node: XmlElement) => {
      for (const c of node.children) {
        if (typeof c === "string") continue;
        if (c.name === "w:fldSimple") {
          const instr = (c.attrs["w:instr"] ?? "").trim().toUpperCase();
          if (skipPageFields && (/^(PAGE|NUMPAGES)\b/.test(instr))) continue;
          walk(c);
          continue;
        }
        if (c.name === "w:fldChar") {
          const t = c.attrs["w:fldCharType"];
          if (t === "begin") inInstr = true;
          else if (t === "separate" || t === "end") inInstr = false;
          continue;
        }
        if (c.name === "w:instrText" || c.name === "w:del" || c.name === "w:moveFrom") continue;
        if (c.name === "w:t" && !inInstr) {
          line += c.children.filter((x): x is string => typeof x === "string").join("");
        } else if ((c.name === "w:br" || c.name === "w:cr") && !inInstr) {
          line += "\n";
        } else if (c.name === "w:tab" && !inInstr) {
          line += " ";
        } else {
          walk(c);
        }
      }
    };
    walk(p);
    const trimmed = line.replace(/\s+/g, " ").trim();
    if (trimmed) lines.push(trimmed);
  };
  const findParas = (node: XmlElement) => {
    for (const c of children(node)) {
      if (c.name === "w:p") walkPara(c);
      else findParas(c);
    }
  };
  findParas(root);
  return lines.join("\n").trim();
}

function parseNotesPart(xml: XmlElement | undefined, tag: "w:footnote" | "w:endnote"): Map<string, string> {
  const map = new Map<string, string>();
  if (!xml) return map;
  for (const el of children(xml, tag)) {
    const type = el.attrs["w:type"];
    if (type === "separator" || type === "continuationSeparator" || type === "continuationNotice") continue;
    const id = el.attrs["w:id"];
    if (!id || Number(id) <= 0) continue;
    const text = extractPlainXmlText(el);
    if (text) map.set(id, text);
  }
  return map;
}

function parseCommentsPart(xml: XmlElement | undefined): Map<string, RawDocxComment> {
  const map = new Map<string, RawDocxComment>();
  if (!xml) return map;
  for (const el of children(xml, "w:comment")) {
    const id = el.attrs["w:id"];
    if (id === undefined || id === "") continue;
    const text = extractPlainXmlText(el);
    if (!text) continue;
    map.set(id, {
      id,
      author: el.attrs["w:author"] || "Word 批注",
      date: el.attrs["w:date"] || undefined,
      text,
    });
  }
  return map;
}

function collectTextBoxContents(node: XmlElement): string[] {
  const out: string[] = [];
  const walk = (el: XmlElement) => {
    if (el.name === "w:txbxContent") {
      const text = extractPlainXmlText(el);
      if (text) out.push(text);
      return;
    }
    for (const c of children(el)) walk(c);
  };
  walk(node);
  return out;
}

function findNonTextBoxBlip(node: XmlElement): XmlElement | undefined {
  if (node.name === "w:txbxContent") return undefined;
  if (node.name === "a:blip") return node;
  for (const c of children(node)) {
    const hit = findNonTextBoxBlip(c);
    if (hit) return hit;
  }
  return undefined;
}

function selectAlternateBranch(node: XmlElement): XmlElement | undefined {
  const choice = child(node, "mc:Choice");
  const fallback = child(node, "mc:Fallback");
  const hasUseful = (el: XmlElement | undefined): boolean => {
    if (!el) return false;
    if (el.name === "w:txbxContent" || el.name === "a:blip" || el.name === "w:t" || el.name === "w:drawing" || el.name === "w:p" || el.name === "w:tbl") return true;
    return children(el).some(hasUseful);
  };
  if (hasUseful(choice)) return choice;
  if (hasUseful(fallback)) return fallback;
  return undefined;
}

/** The body width for a single, ordinary Word section, in EMUs. */
function wordBodyWidth(body: XmlElement | undefined): { width?: number; complex: boolean } {
  if (!body) return { complex: true };
  const countSections = (node: XmlElement): number => (node.name === "w:sectPr" ? 1 : 0) + children(node).reduce((sum, c) => sum + countSections(c), 0);
  const section = child(body, "w:sectPr");
  const size = child(section, "w:pgSz"), margin = child(section, "w:pgMar");
  const page = size?.attrs["w:w"], left = margin?.attrs["w:left"], right = margin?.attrs["w:right"];
  const gutter = margin?.attrs["w:gutter"] ?? "0";
  const cols = child(section, "w:cols");
  const complex = countSections(body) !== 1 || Number(cols?.attrs["w:num"] ?? "1") !== 1 || children(cols, "w:col").length > 1;
  if (![page, left, right, gutter].every((v) => typeof v === "string" && /^\d+$/.test(v))) return { complex };
  const twips = Number(page) - Number(left) - Number(right) - Number(gutter);
  if (!Number.isSafeInteger(twips) || twips < 1 || twips > 100_000) return { complex };
  return { width: twips * 635, complex };
}

interface StyleInfo {
  id: string;
  name: string;
  basedOn?: string;
  pPr?: XmlElement;
  rPr?: XmlElement;
}

interface NumberingInfo {
  /** numId → ilvl → numFmt */
  formats: Map<string, Map<number, string>>;
}

const HIGHLIGHT: Record<string, string> = {
  yellow: "#FFF67A", green: "#B7EDB1", cyan: "#BACEFD", magenta: "#F8DEF8", blue: "#4E83FD", red: "#F76964",
  darkBlue: "#245BDB", darkCyan: "#4E83FD", darkGreen: "#62D256", darkMagenta: "#935AF6", darkRed: "#D83931",
  darkYellow: "#FFA53D", darkGray: "#BBBFC4", lightGray: "#DEE0E3", black: "#1F2329",
};

const MONO = /^(consolas|courier|courier new|menlo|monaco|source code pro|fira code|jetbrains mono|sf mono|lucida console|monospace)$/i;

function on(element: XmlElement): boolean {
  const value = element.attrs["w:val"];
  return value === undefined || !/^(0|false|off|none)$/i.test(value);
}

function relTarget(base: string, target: string): string {
  if (target.startsWith("/")) return target.slice(1);
  const parts = base.split("/").slice(0, -1);
  for (const segment of target.split("/")) {
    if (segment === "..") parts.pop();
    else if (segment && segment !== ".") parts.push(segment);
  }
  return parts.join("/");
}

function parseRels(xml: XmlElement | undefined): Map<string, { type: string; target: string; external: boolean }> {
  const map = new Map<string, { type: string; target: string; external: boolean }>();
  for (const rel of children(xml, "Relationship")) {
    if (rel.attrs.Id) map.set(rel.attrs.Id, { type: rel.attrs.Type ?? "", target: rel.attrs.Target ?? "", external: rel.attrs.TargetMode === "External" });
  }
  return map;
}

function parseStyles(xml: XmlElement | undefined): Map<string, StyleInfo> {
  const map = new Map<string, StyleInfo>();
  for (const style of children(xml, "w:style")) {
    const id = style.attrs["w:styleId"];
    if (!id) continue;
    map.set(id, {
      id,
      name: (child(style, "w:name")?.attrs["w:val"] ?? "").toLowerCase(),
      basedOn: child(style, "w:basedOn")?.attrs["w:val"],
      pPr: child(style, "w:pPr"),
      rPr: child(style, "w:rPr"),
    });
  }
  return map;
}

function styleChain(styles: Map<string, StyleInfo>, id: string | undefined): StyleInfo[] {
  const chain: StyleInfo[] = [];
  const seen = new Set<string>();
  while (id && !seen.has(id) && chain.length < 16) {
    seen.add(id);
    const style = styles.get(id);
    if (!style) break;
    chain.push(style);
    id = style.basedOn;
  }
  return chain;
}

function parseNumbering(xml: XmlElement | undefined): NumberingInfo {
  const abstract = new Map<string, Map<number, string>>();
  for (const a of children(xml, "w:abstractNum")) {
    const levels = new Map<number, string>();
    for (const lvl of children(a, "w:lvl")) levels.set(Number(lvl.attrs["w:ilvl"] ?? 0), child(lvl, "w:numFmt")?.attrs["w:val"] ?? "decimal");
    abstract.set(a.attrs["w:abstractNumId"] ?? "", levels);
  }
  const formats = new Map<string, Map<number, string>>();
  for (const num of children(xml, "w:num")) {
    const levels = new Map(abstract.get(child(num, "w:abstractNumId")?.attrs["w:val"] ?? "") ?? []);
    for (const override of children(num, "w:lvlOverride")) {
      const fmt = child(child(override, "w:lvl"), "w:numFmt")?.attrs["w:val"];
      if (fmt) levels.set(Number(override.attrs["w:ilvl"] ?? 0), fmt);
    }
    formats.set(num.attrs["w:numId"] ?? "", levels);
  }
  return { formats };
}

type ParaKind = "paragraph" | "title" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "h7" | "h8" | "h9" | "quote" | "code" | "jcode" | "math" | "diagram" | "callout" | "divider" | "todo" | "bullet" | "ordered";

function styleKind(style: StyleInfo): ParaKind | undefined {
  const byId: Record<string, ParaKind> = { JiangeCode: "jcode", JiangeMath: "math", JiangeDiagram: "diagram", JiangeCallout: "callout", JiangeDivider: "divider", JiangeTodo: "todo" };
  if (byId[style.id]) return byId[style.id];
  const heading = style.name.match(/^heading ([1-9])$/) ?? style.id.match(/^Heading([1-9])$/);
  if (heading) return `h${Math.min(9, Number(heading[1]))}` as ParaKind;
  if (style.name === "title" || style.id === "Title") return "title";
  if (style.name === "quote" || style.name === "intense quote") return "quote";
  if (style.name === "html preformatted" || /\bcode\b/.test(style.name)) return "code";
  if (/^list bullet/.test(style.name)) return "bullet";
  if (/^list number/.test(style.name)) return "ordered";
  return undefined;
}

class DocxReader {
  warnings = new Set<string>();
  title?: string;
  usedFootnotes: DocxImportedFootnote[] = [];
  private usedFootnoteKeys = new Map<string, number>();
  private activeComments = new Map<string, string>();
  private commentQuotes = new Map<string, string>();
  private commentBlocks = new Map<string, number>();
  private referencedCommentIds: string[] = [];
  private field: { instr: string; phase: "instr" | "result"; link?: string }[] = [];
  constructor(
    private styles: Map<string, StyleInfo>,
    private numbering: NumberingInfo,
    private rels: Map<string, { type: string; target: string; external: boolean }>,
    private images: Map<string, DocxImage>,
    private layout: { width?: number; complex: boolean },
    private footnotesMap: Map<string, string>,
    private endnotesMap: Map<string, string>,
    private commentsMap: Map<string, RawDocxComment>,
  ) {}

  buildImportedComments(): DocxImportedComment[] {
    const out: DocxImportedComment[] = [];
    const seen = new Set<string>();
    const add = (id: string) => {
      if (seen.has(id)) return;
      const raw = this.commentsMap.get(id)!;
      seen.add(id);
      const quote = this.commentQuotes.get(id)?.trim() || undefined;
      const blockIndex = this.commentBlocks.get(id);
      out.push({
        id: raw.id,
        author: raw.author,
        ...(raw.date ? { date: raw.date } : {}),
        text: raw.text,
        ...(quote ? { quote } : {}),
        ...(blockIndex !== undefined ? { blockIndex } : {}),
      });
    };
    for (const id of this.referencedCommentIds) add(id);
    for (const id of this.commentsMap.keys()) add(id);
    return out;
  }

  paragraphKind(pPr: XmlElement | undefined): { kind: ParaKind; numbered?: { numId: string; ilvl: number } } {
    const chain = styleChain(this.styles, child(pPr, "w:pStyle")?.attrs["w:val"]);
    let kind: ParaKind | undefined;
    for (const style of chain) { kind = styleKind(style); if (kind) break; }
    const direct = child(pPr, "w:outlineLvl")?.attrs["w:val"];
    const outline = direct ?? chain.map((s) => child(s.pPr, "w:outlineLvl")?.attrs["w:val"]).find((v) => v !== undefined);
    if (!kind && outline !== undefined && Number(outline) >= 0 && Number(outline) <= 8) kind = `h${Number(outline) + 1}` as ParaKind;
    const numPr = child(pPr, "w:numPr") ?? chain.map((s) => child(s.pPr, "w:numPr")).find(Boolean);
    const numId = child(numPr, "w:numId")?.attrs["w:val"];
    const ilvl = Number(child(numPr, "w:ilvl")?.attrs["w:val"] ?? 0) || 0;
    return { kind: kind ?? "paragraph", numbered: numId && numId !== "0" ? { numId, ilvl } : undefined };
  }

  runMarks(rPr: XmlElement | undefined): { marks: Record<string, string>; hidden: boolean; icon: boolean } {
    const marks: Record<string, string> = {};
    const styleId = child(rPr, "w:rStyle")?.attrs["w:val"];
    const chain = styleChain(this.styles, styleId);
    const icon = styleId === "JiangeCalloutIcon";
    if (styleId === "JiangeInlineCode" || chain.some((s) => /\bcode\b/.test(s.name) || s.name === "html code")) marks.code = "true";
    const props = [...chain.map((s) => s.rPr).reverse(), rPr];
    let hidden = false;
    for (const p of props) {
      if (!p) continue;
      for (const [tag, key] of [["w:b", "bold"], ["w:i", "italic"], ["w:strike", "strike"], ["w:dstrike", "strike"]] as const) {
        const el = child(p, tag);
        if (el) { if (on(el)) marks[key] = "true"; else delete marks[key]; }
      }
      const u = child(p, "w:u");
      if (u) { if (on(u)) marks.underline = "true"; else delete marks.underline; }
      const vanish = child(p, "w:vanish");
      if (vanish) hidden = on(vanish);
      const fonts = child(p, "w:rFonts");
      if (fonts && MONO.test(fonts.attrs["w:ascii"] ?? fonts.attrs["w:hAnsi"] ?? "")) marks.code = "true";
      const color = child(p, "w:color")?.attrs["w:val"];
      if (color) { const hex = hexColor(color); if (hex && hex !== "000000") marks.color = `#${hex}`; else delete marks.color; }
      const shd = child(p, "w:shd")?.attrs["w:fill"];
      if (shd) { const hex = hexColor(shd); if (hex && hex !== "FFFFFF") marks.bg = `#${hex}`; else delete marks.bg; }
      const highlight = child(p, "w:highlight")?.attrs["w:val"];
      if (highlight) { if (HIGHLIGHT[highlight]) marks.bg = HIGHLIGHT[highlight]; else if (highlight === "none") delete marks.bg; }
    }
    // Styles of hyperlinks/inline code are presentation, not user formatting.
    if (styleId === "Hyperlink" || styleId === "JiangeInlineCode") { delete marks.color; delete marks.underline; delete marks.bg; }
    return { marks, hidden, icon };
  }

  private linkFor(rid: string | undefined): string | undefined {
    const rel = rid ? this.rels.get(rid) : undefined;
    return rel?.external ? safeDocxLink(rel.target) : undefined;
  }

  private fieldLink(): string | undefined {
    for (let i = this.field.length - 1; i >= 0; i--) if (this.field[i].phase === "result" && this.field[i].link) return this.field[i].link;
    return undefined;
  }

  /** Collect spans of a paragraph-like container. */
  inline(node: XmlElement, out: InlineOutput, link?: string): void {
    for (const c of node.children) {
      if (typeof c === "string") continue;
      switch (c.name) {
        case "w:r": this.runInto(c, out, link); break;
        case "w:hyperlink": this.inline(c, out, this.linkFor(c.attrs["r:id"]) ?? link); break;
        case "w:fldSimple": {
          const m = (c.attrs["w:instr"] ?? "").match(/^\s*HYPERLINK\s+"([^"]+)"/i);
          this.inline(c, out, (m && safeDocxLink(m[1])) || link);
          break;
        }
        case "w:sdt": this.inline(child(c, "w:sdtContent") ?? c, out, link); break;
        case "w:ins": case "w:moveTo": case "w:smartTag": case "w:customXml": case "w:sdtContent": case "w:dir": case "w:bdo":
          this.inline(c, out, link); break;
        case "w:del": case "w:moveFrom": this.warnings.add("修订中被删除的内容未导入，插入的修订按已接受处理"); break;
        case "w:commentRangeStart": {
          const cid = c.attrs["w:id"];
          if (cid !== undefined && cid !== "") this.activeComments.set(cid, "");
          break;
        }
        case "w:commentRangeEnd": {
          const cid = c.attrs["w:id"];
          if (cid !== undefined && cid !== "") {
            const captured = this.activeComments.get(cid);
            if (captured) this.commentQuotes.set(cid, captured);
            this.activeComments.delete(cid);
            if (this.commentsMap.has(cid)) out.commentRefs.push(cid);
          }
          break;
        }
        case "mc:AlternateContent": {
          const branch = selectAlternateBranch(c);
          if (branch) this.inline(branch, out, link);
          else out.image = true;
          break;
        }
        default: break;
      }
    }
  }

  private runInto(r: XmlElement, out: InlineOutput, link?: string): void {
    const { marks, hidden, icon } = this.runMarks(child(r, "w:rPr"));
    const push = (text: string) => {
      if (!text || hidden) return;
      if (this.field.some((f) => f.phase === "instr")) return;
      if (icon) { out.icon += text; return; }
      if (this.activeComments.size > 0) {
        for (const [cid, existing] of this.activeComments) {
          if (existing.length < 180) this.activeComments.set(cid, (existing + text).slice(0, 180));
        }
      }
      const href = link ?? this.fieldLink();
      const m = href ? { ...marks, link: href } : { ...marks };
      const prev = out.spans.at(-1);
      if (prev && out.images.at(-1)?.at !== out.spans.length && JSON.stringify(prev.marks) === JSON.stringify(m)) prev.text += text;
      else out.spans.push({ text, marks: m });
    };
    for (const c of r.children) {
      if (typeof c === "string") continue;
      switch (c.name) {
        case "w:t": push(c.children.filter((x): x is string => typeof x === "string").join("")); break;
        case "w:tab": case "w:ptab": push("\t"); break;
        case "w:br": if (!c.attrs["w:type"] || c.attrs["w:type"] === "textWrapping") push("\n"); break;
        case "w:cr": push("\n"); break;
        case "w:noBreakHyphen": push("-"); break;
        case "w:sym": {
          const code = Number.parseInt(c.attrs["w:char"] ?? "", 16);
          if (Number.isFinite(code) && code >= 0x20 && !(code >= 0xf000 && code <= 0xf0ff)) push(String.fromCodePoint(code));
          break;
        }
        case "w:fldChar": {
          const type = c.attrs["w:fldCharType"];
          if (type === "begin") this.field.push({ instr: "", phase: "instr" });
          else if (type === "separate" && this.field.length) {
            const f = this.field[this.field.length - 1];
            f.phase = "result";
            const m = f.instr.match(/^\s*HYPERLINK\s+"([^"]+)"/i);
            if (m && !/\\l\b/.test(f.instr.slice(0, m.index))) f.link = safeDocxLink(m[1]);
          } else if (type === "end") this.field.pop();
          break;
        }
        case "w:instrText": {
          const f = this.field.at(-1);
          if (f && f.phase === "instr") f.instr += c.children.filter((x): x is string => typeof x === "string").join("");
          break;
        }
        case "w:drawing": {
          if (hidden || this.field.some((f) => f.phase === "instr")) break;
          const find = (node: XmlElement, name: string): XmlElement | undefined => node.name === name ? node : children(node).map((c) => find(c, name)).find(Boolean);
          const countBlips = (node: XmlElement): number => (node.name === "a:blip" ? 1 : 0) + children(node).reduce((sum, c) => sum + countBlips(c), 0);
          const tbTexts = hasTextBox(c) ? collectTextBoxContents(c) : [];
          if (tbTexts.length) {
            out.textBoxes.push(...tbTexts);
          }
          const blip = findNonTextBoxBlip(c);
          const rid = blip?.attrs["r:embed"];
          if (rid && this.images.has(rid)) {
            if (countBlips(c) > 1) this.warnings.add("组合图形只导入了第一张图片");
            const name = find(c, "wp:docPr")?.attrs.descr || "图片";
            const extent = find(c, "wp:extent");
            const cx = Number(extent?.attrs.cx), cy = Number(extent?.attrs.cy);
            let width: number | undefined;
            if (this.layout.width && Number.isSafeInteger(cx) && cx > 0) {
              const percent = cx / this.layout.width * 100;
              width = Math.max(10, Math.min(100, Math.round(percent)));
              if (percent < 10 || percent > 100 || this.layout.complex) this.warnings.add("部分图片宽度超出可表示范围或所在分节较复杂，已近似处理");
            } else this.warnings.add("部分图片的页面宽度或尺寸无法确定，已使用原始大小");
            const image = this.images.get(rid)!;
            const distorted = Number.isSafeInteger(cy) && cy > 0 && Math.abs((cx / cy) / (image.width / image.height) - 1) > 0.01;
            const transform = find(c, "a:xfrm")?.attrs;
            if (find(c, "wp:anchor") || find(c, "a:srcRect") || Number(transform?.rot ?? 0) !== 0 || transform?.flipH === "1" || transform?.flipV === "1" || distorted) this.warnings.add("图片裁剪、旋转、变形或文字环绕设置无法完整保留");
            out.images.push({ at: out.spans.length, id: rid, name: name.slice(0, 200), width });
          } else if (!tbTexts.length) {
            out.image = true;
          }
          break;
        }
        case "w:pict": {
          if (hidden || this.field.some((f) => f.phase === "instr")) break;
          const tbTexts = hasTextBox(c) ? collectTextBoxContents(c) : [];
          if (tbTexts.length) out.textBoxes.push(...tbTexts);
          else out.image = true;
          break;
        }
        case "w:object": out.image = true; break;
        case "mc:AlternateContent": {
          const branch = selectAlternateBranch(c);
          if (branch) {
            for (const bc of children(branch)) {
              if (bc.name === "w:drawing" || bc.name === "w:pict") {
                const subRun: XmlElement = { name: "w:r", attrs: {}, children: [bc] };
                this.runInto(subRun, out, link);
              } else if (bc.name === "w:r") {
                this.runInto(bc, out, link);
              } else {
                this.inline(bc, out, link);
              }
            }
          } else out.image = true;
          break;
        }
        case "w:footnoteReference":
        case "w:endnoteReference": {
          const kind = c.name === "w:footnoteReference" ? "footnote" : "endnote";
          const noteId = c.attrs["w:id"] ?? "";
          const noteText = kind === "footnote" ? this.footnotesMap.get(noteId) : this.endnotesMap.get(noteId);
          if (noteText) {
            const key = `${kind}:${noteId}`;
            let num = this.usedFootnoteKeys.get(key);
            if (!num) {
              this.usedFootnotes.push({ id: noteId, kind, text: noteText });
              num = this.usedFootnotes.length;
              this.usedFootnoteKeys.set(key, num);
            }
            push(kind === "footnote" ? `[注${num}]` : `[尾注${num}]`);
          } else {
            this.warnings.add("脚注和尾注未导入");
          }
          break;
        }
        case "w:commentReference": {
          const cid = c.attrs["w:id"] ?? "";
          if (cid && this.commentsMap.has(cid)) {
            out.commentRefs.push(cid);
          } else {
            this.warnings.add("Word 批注未导入");
          }
          break;
        }
        default: break;
      }
    }
  }

  paragraph(p: XmlElement, blocks: MdBlock[], state: { lastCode: boolean }): void {
    const out: InlineOutput = { spans: [], icon: "", image: false, images: [], textBoxes: [], commentRefs: [] };
    this.inline(p, out);
    const startIndex = blocks.length;
    if (out.image) this.warnings.add(hasTextBox(p) ? "文本框中的内容未导入" : "部分图片无法导入，已跳过");
    if (out.images.length) {
      if (out.spans.length) this.warnings.add("行内图片已拆分为独立图片块");
      const pPr = child(p, "w:pPr");
      const chain = styleChain(this.styles, child(pPr, "w:pStyle")?.attrs["w:val"]);
      const jc = child(pPr, "w:jc")?.attrs["w:val"] ?? chain.map((style) => child(style.pPr, "w:jc")?.attrs["w:val"]).find(Boolean);
      const align = jc === "center" ? "center" : jc === "right" || jc === "end" ? "right" : "left";
      if (child(pPr, "w:ind")) this.warnings.add("图片所在段落的缩进未保留");
      let at = 0;
      for (const image of out.images) {
        if (image.at > at) this.paragraphText(p, blocks, state, out.spans.slice(at, image.at), out.icon);
        blocks.push({ type: "image", text: "", props: { importImageId: image.id, name: image.name, align, ...(image.width === undefined ? {} : { imageWidth: String(image.width) }) }, spans: [] });
        state.lastCode = false;
        at = image.at;
      }
      if (at < out.spans.length) this.paragraphText(p, blocks, state, out.spans.slice(at), out.icon);
    } else {
      this.paragraphText(p, blocks, state, out.spans, out.icon, out.image);
    }
    if (out.commentRefs.length) {
      const targetIndex = blocks.length > startIndex ? startIndex : Math.max(0, blocks.length - 1);
      for (const cid of out.commentRefs) {
        this.referencedCommentIds.push(cid);
        if (!this.commentBlocks.has(cid) && blocks.length > 0) this.commentBlocks.set(cid, targetIndex);
      }
    }
    if (out.textBoxes.length) {
      this.warnings.add("文本框内容已转换为高亮块导入");
      for (const tb of out.textBoxes) {
        blocks.push({ type: "callout", text: tb, props: { emoji: "📝" }, spans: [{ text: tb, marks: {} }] });
        state.lastCode = false;
      }
    }
  }

  private paragraphText(p: XmlElement, blocks: MdBlock[], state: { lastCode: boolean }, initialSpans: MdSpan[], icon: string, hasImage = false): void {
    const pPr = child(p, "w:pPr");
    let { kind, numbered } = this.paragraphKind(pPr);
    let spans = initialSpans;
    const text = spans.map((s) => s.text).join("");
    const props: Record<string, string> = {};
    const jc = child(pPr, "w:jc")?.attrs["w:val"];
    if (jc === "center") props.align = "center";
    else if (jc === "right" || jc === "end") props.align = "right";
    const wasCode = state.lastCode;
    state.lastCode = false;

    if (kind === "divider") { blocks.push({ type: "divider", text: "", props: {}, spans: [] }); return; }
    if (!text.trim()) {
      if (kind === "paragraph" && !numbered && child(child(pPr, "w:pBdr"), "w:bottom") && !hasImage) blocks.push({ type: "divider", text: "", props: {}, spans: [] });
      return;
    }
    if (kind === "title") {
      if (this.title === undefined) { this.title = text.trim(); return; }
      kind = "h1";
    }
    if (kind === "code" || kind === "jcode" || kind === "math" || kind === "diagram") {
      const plain = text;
      // Generic Word code styles write one paragraph per line; merge them.
      if (kind === "code" && wasCode && blocks.at(-1)?.type === "code") {
        const prev = blocks.at(-1)!;
        prev.text += "\n" + plain;
      } else blocks.push({ type: kind === "jcode" ? "code" : kind, text: plain, props: {}, spans: [] });
      state.lastCode = kind === "code";
      return;
    }
    // A leading checkbox glyph marks a to-do item (our export writes "☐ " / "☑ ").
    const box = text.match(/^\s*([☐☑☒])\s?/u);
    if (kind === "todo" || box) {
      if (box) spans = dropPrefix(spans, box[0].length);
      const left = Number(child(pPr, "w:ind")?.attrs["w:left"] ?? child(pPr, "w:ind")?.attrs["w:start"] ?? NaN);
      const level = numbered ? numbered.ilvl : Number.isFinite(left) ? Math.round(left / LIST_INDENT) - 1 : 0;
      props.indent = String(Math.max(0, Math.min(4, level)));
      props.checked = box && box[1] !== "☐" ? "true" : "";
      blocks.push(textBlock("todo", spans, props));
      return;
    }
    if (kind === "callout") {
      const fill = hexColor(child(pPr, "w:shd")?.attrs["w:fill"]);
      const index = CALLOUT_COLORS.findIndex(([bg]) => bg.slice(1).toUpperCase() === fill);
      if (index > 0) props.color = String(index);
      const emoji = icon.trim();
      if (emoji) props.emoji = emoji;
      blocks.push(textBlock("callout", spans, props));
      return;
    }
    if (numbered && !/^h[1-6]$/.test(kind)) {
      const format = this.numbering.formats.get(numbered.numId)?.get(numbered.ilvl);
      const type = kind === "bullet" || kind === "ordered" ? (format ? (format === "bullet" ? "bullet" : "ordered") : kind) : format === undefined || format === "bullet" ? "bullet" : "ordered";
      props.indent = String(Math.max(0, Math.min(4, numbered.ilvl)));
      blocks.push(textBlock(type, spans, props));
      return;
    }
    if (kind === "bullet" || kind === "ordered") props.indent = "0";
    blocks.push(textBlock(kind, spans, props));
  }

  cellText(tc: XmlElement, header = false): {
    text: string;
    richSpans: TableRichSpan[];
    styled: boolean;
    images: { id: string; name: string; width?: number }[];
    commentRefs: string[];
  } {
    const lines: string[] = [];
    const richLines: TableRichSpan[][] = [];
    const cellImages: { id: string; name: string; width?: number }[] = [];
    const commentRefs: string[] = [];
    let styled = false;
    const walk = (node: XmlElement) => {
      for (const c of children(node)) {
        if (c.name === "w:p") {
          const out: InlineOutput = { spans: [], icon: "", image: false, images: [], textBoxes: [], commentRefs: [] };
          this.inline(c, out);
          if (out.commentRefs.length) commentRefs.push(...out.commentRefs);
          if (out.images.length) {
            for (const img of out.images) cellImages.push({ id: img.id, name: img.name, width: img.width });
          } else if (out.image) {
            this.warnings.add("表格单元格中的图片暂不支持导入，已跳过");
          }
          const lineRich: TableRichSpan[] = [];
          if (out.icon) lineRich.push({ text: out.icon });
          for (const s of out.spans) {
            const marks: TableCellMarks = {};
            for (const [k, v] of Object.entries(s.marks)) {
              if (k === "bold") { if (!header) marks.bold = true; }
              else if (k === "italic") marks.italic = true;
              else if (k === "underline") marks.underline = true;
              else if (k === "strike") marks.strike = true;
              else if (k === "code") marks.code = true;
              else if (k === "color" && /^#[0-9a-f]{6}$/i.test(v)) marks.color = v.toUpperCase();
              else if (k === "bg" && s.marks.code && v.toUpperCase() === "#F2F3F5") { /* presentation fill of table inline code */ }
              else styled = true;
            }
            if (s.text) lineRich.push(Object.keys(marks).length ? { text: s.text, marks } : { text: s.text });
          }
          let plainLine = out.icon + out.spans.map((s) => s.text).join("");
          if (out.textBoxes.length) {
            const tbText = out.textBoxes.join("\n");
            plainLine = plainLine ? `${plainLine}\n${tbText}` : tbText;
            lineRich.push({ text: (lineRich.length ? "\n" : "") + tbText });
          }
          if (out.images.length) {
            const markers = out.images.map((img) => `[图片：${img.name}]`).join(" ");
            if (plainLine) {
              plainLine += "\n" + markers;
              lineRich.push({ text: "\n" + markers });
            } else {
              plainLine = markers;
              lineRich.push({ text: markers });
            }
          }
          lines.push(plainLine);
          richLines.push(lineRich);
        } else if (c.name === "w:tbl") { this.warnings.add("嵌套表格已展开为单元格文字"); walk(c); }
        else if (c.name === "w:tr" || c.name === "w:tc" || c.name === "w:sdt" || c.name === "w:sdtContent" || c.name === "w:customXml") walk(c);
      }
    };
    walk(tc);
    while (lines.length > 1 && lines.at(-1) === "") { lines.pop(); richLines.pop(); }
    const richSpans: TableRichSpan[] = [];
    for (let i = 0; i < richLines.length; i++) {
      if (i > 0) richSpans.push({ text: "\n" });
      richSpans.push(...richLines[i]);
    }
    return { text: lines.join("\n"), richSpans, styled, images: cellImages, commentRefs };
  }

  table(tbl: XmlElement, blocks: MdBlock[]): void {
    const rows: string[][] = [];
    let styled = false, unsupportedMerge = false;
    const merges: TableMerge[] = [];
    let active = new Map<number, TableMerge>();
    const finish = (merge: TableMerge) => { if (merge[2] > 1 || merge[3] > 1) merges.push(merge); };
    const tablePr = child(tbl, "w:tblPr"), look = child(tablePr, "w:tblLook");
    const layout = child(tablePr, "w:tblLayout")?.attrs["w:type"];
    const gridNodes = children(child(tbl, "w:tblGrid"), "w:gridCol");
    const gridTwips = gridNodes.map((col) => Number(col.attrs["w:w"]));
    const cellWidths: { column: number; span: number; width: XmlElement }[] = [];
    const fills: { row: number; col: number; span: number; fill: string }[] = [];
    const aligns: { row: number; col: number; span: number; horizontal: TableHorizontalAlign; vertical: TableVerticalAlign }[] = [];
    const richCells: { row: number; col: number; serialized: string }[] = [];
    const tableImages: { row: number; col: number; id: string; name: string; width?: number }[] = [];
    const tableCommentRefs: string[] = [];
    // Only infer first-column semantics from our own style. In third-party Word
    // documents tblLook is conditional styling, not an unambiguous title column.
    const ownTable = child(tablePr, "w:tblStyle")?.attrs["w:val"] === "JiangeTable";
    const headerColumn = ownTable && look?.attrs["w:firstColumn"] === "1";
    const rowEls: XmlElement[] = [];
    const collect = (node: XmlElement) => {
      for (const c of children(node)) {
        if (c.name === "w:tr") rowEls.push(c);
        else if (c.name === "w:sdt" || c.name === "w:sdtContent" || c.name === "w:customXml") collect(c);
      }
    };
    collect(tbl);
    const headerNode = child(child(rowEls[0], "w:trPr"), "w:tblHeader");
    const header = !!headerNode && !["0", "false", "off"].includes(headerNode.attrs["w:val"] ?? "1");
    if (rowEls.slice(1).some((tr) => { const node = child(child(tr, "w:trPr"), "w:tblHeader"); return node && !["0", "false", "off"].includes(node.attrs["w:val"] ?? "1"); })) this.warnings.add("多行表头仅保留首行");
    for (const [rowIndex, tr] of rowEls.entries()) {
      const row: string[] = [];
      const nextActive = new Map<number, TableMerge>();
      const cells: XmlElement[] = [];
      const gather = (node: XmlElement) => {
        for (const c of children(node)) {
          if (c.name === "w:tc") cells.push(c);
          else if (c.name === "w:sdt" || c.name === "w:sdtContent" || c.name === "w:customXml") gather(c);
        }
      };
      gather(tr);
      const before = Number(child(child(tr, "w:trPr"), "w:gridBefore")?.attrs["w:val"] ?? 0) || 0;
      for (let k = 0; k < Math.min(before, 64); k++) row.push("");
      for (const tc of cells) {
        const tcPr = child(tc, "w:tcPr");
        const rawSpan = Number(child(tcPr, "w:gridSpan")?.attrs["w:val"] ?? 1);
        const span = Number.isSafeInteger(rawSpan) && rawSpan >= 1 && rawSpan <= 64 ? rawSpan : 1;
        if (span !== rawSpan) unsupportedMerge = true;
        const vMerge = child(tcPr, "w:vMerge");
        const vValue = vMerge?.attrs["w:val"];
        const validVertical = !!vMerge && (vValue === undefined || vValue === "restart" || vValue === "continue");
        if (vMerge && !validVertical) unsupportedMerge = true;
        const continued = validVertical && vValue !== "restart";
        const column = row.length;
        const cellVAlign = child(tcPr, "w:vAlign")?.attrs["w:val"];
        const vertical: TableVerticalAlign = cellVAlign === "center" ? "middle" : cellVAlign === "bottom" ? "bottom" : "top";
        if (cellVAlign && !["top", "center", "bottom"].includes(cellVAlign)) this.warnings.add("部分表格单元格垂直对齐方式未保留");
        const paragraphAlignments = children(tc, "w:p").map(p => child(child(p, "w:pPr"), "w:jc")?.attrs["w:val"] ?? "left");
        const alignValues = new Set(paragraphAlignments.map(value => value === "start" ? "left" : value === "end" ? "right" : value));
        const firstAlign = [...alignValues][0] ?? "left";
        const horizontal: TableHorizontalAlign = firstAlign === "center" || firstAlign === "right" ? firstAlign : "left";
        if (alignValues.size > 1 || [...alignValues].some(value => !["left", "center", "right"].includes(value))) this.warnings.add("部分表格单元格段落对齐方式未完整保留");
        if (horizontal !== "left" || vertical !== "top") aligns.push({ row: rowIndex, col: column, span, horizontal, vertical });
        const shading = child(tcPr, "w:shd"), color = shading?.attrs["w:fill"], pattern = shading?.attrs["w:val"];
        if (shading && (shading.attrs["w:themeFill"] || (pattern && pattern !== "clear" && pattern !== "nil"))) this.warnings.add("部分表格背景样式无法完整导入");
        else if (pattern !== "nil" && color && /^[0-9a-f]{6}$/i.test(color) && !(ownTable && ((header && rowIndex === 0) || (headerColumn && column === 0)) && color.toUpperCase() === "F5F6F7")) fills.push({ row: rowIndex, col: column, span, fill: `#${color.toUpperCase()}` });
        const preferredWidth = child(tcPr, "w:tcW");
        if (preferredWidth) cellWidths.push({ column, span, width: preferredWidth });
        const cell = this.cellText(tc, (header && rowIndex === 0) || (headerColumn && column === 0));
        styled ||= cell.styled;
        if (cell.commentRefs.length) tableCommentRefs.push(...cell.commentRefs);
        if (cell.images.length) {
          for (const img of cell.images) tableImages.push({ row: rowIndex, col: column, ...img });
        }
        const serializedRich = serializeTableRichSpans(cell.richSpans);
        if (serializedRich) richCells.push({ row: rowIndex, col: column, serialized: serializedRich });
        if (child(tcPr, "w:hMerge")) unsupportedMerge = true;
        if (continued) {
          const prior = active.get(column);
          if (prior && prior[3] === span && !cell.text) { prior[2]++; nextActive.set(column, prior); }
          else { unsupportedMerge = true; if (span > 1) finish([rowIndex, column, 1, span]); }
        } else if (validVertical) nextActive.set(column, [rowIndex, column, 1, span]);
        else if (span > 1) finish([rowIndex, column, 1, span]);
        row.push(cell.text);
        for (let k = 1; k < span; k++) row.push("");
      }
      for (const [column, merge] of active) if (nextActive.get(column) !== merge) finish(merge);
      active = nextActive;
      rows.push(row);
    }
    for (const merge of active.values()) finish(merge);
    // Word rows can omit trailing empty grid cells via gridAfter. Keep the
    // declared grid columns so those cells and their widths do not disappear.
    if (gridNodes.length > 1024) this.warnings.add("表格网格列数过多，已按实际单元格导入");
    const width = rows.reduce((max, row) => Math.max(max, row.length), gridNodes.length <= 1024 ? gridNodes.length : 0);
    if (!rows.length || !width) return;
    for (const row of rows) while (row.length < width) row.push("");
    if (styled) this.warnings.add("表格单元格中的部分扩展样式（如链接或底色）未保留");
    if (unsupportedMerge) this.warnings.add("部分合并单元格无法无损导入，已拆分并保留内容");
    const props: Record<string, string> = { tableData: JSON.stringify(rows) };
    if (fills.length || aligns.length || richCells.length) {
      Object.assign(props, cellTableWrites(props, rows, 0));
      for (const fill of fills) for (let col = fill.col; col < fill.col + fill.span && col < width; col++) props[cellFillKey(`r${fill.row}`, `c${col}`)] = fill.fill;
      for (const align of aligns) for (let col = align.col; col < align.col + align.span && col < width; col++) {
        if (align.horizontal !== "left") props[cellAlignKey(`r${align.row}`, `c${col}`, "horizontal")] = align.horizontal;
        if (align.vertical !== "top") props[cellAlignKey(`r${align.row}`, `c${col}`, "vertical")] = align.vertical;
      }
      for (const rc of richCells) {
        props[cellRichKey(`r${rc.row}`, `c${rc.col}`)] = rc.serialized;
      }
    }
    if (!header) props.tableHeader = "none";
    if (headerColumn) props.tableHeaderColumn = "column";
    if (merges.length) props.tableMerges = JSON.stringify(merges);
    // Auto-fit grids are hints that Word can change based on the text, not
    // stable column widths. Preserve only fixed grids with bounded values.
    if (layout === "fixed") {
      if (gridTwips.length === width && gridTwips.every((n) => Number.isSafeInteger(n) && n > 0 && n <= 150000)) {
        const pixels = gridTwips.map((n) => Math.round(n / 15 * 1000) / 1000);
        props.tableWidths = JSON.stringify(pixels);
        const total = gridTwips.reduce((sum, n) => sum + n, 0), tableWidth = child(tablePr, "w:tblW");
        const tableType = tableWidth?.attrs["w:type"], tableAmount = Number(tableWidth?.attrs["w:w"]);
        const conflicting = cellWidths.some(({ column, span, width: preferred }) => {
          const kind = preferred.attrs["w:type"];
          if (!kind || kind === "auto" || kind === "nil") return false;
          const value = Number(preferred.attrs["w:w"]), expected = gridTwips.slice(column, column + span).reduce((sum, n) => sum + n, 0);
          return kind !== "dxa" || !Number.isFinite(value) || Math.abs(value - expected) > 2;
        });
        if (pixels.some((px) => px < 100) || conflicting || (tableWidth && tableType !== "auto" && tableType !== "nil" && (tableType !== "dxa" || !Number.isFinite(tableAmount) || Math.abs(tableAmount - total) > 2))) this.warnings.add("表格列宽与网格不一致或小于最小宽度，显示可能不同");
      } else this.warnings.add("表格固定列宽无法识别，已使用默认列宽");
    } else if (!ownTable && gridNodes.length) this.warnings.add("Word 表格使用自动布局，列宽可能不同");
    const tableBlockIndex = blocks.length;
    blocks.push({ type: "table", text: "", props, spans: [] });
    for (const cid of tableCommentRefs) {
      this.referencedCommentIds.push(cid);
      if (!this.commentBlocks.has(cid)) this.commentBlocks.set(cid, tableBlockIndex);
    }
    if (tableImages.length) {
      this.warnings.add("表格单元格中的图片已提取为表格下方独立图片块");
      for (const img of tableImages) {
        blocks.push({
          type: "image",
          text: "",
          props: {
            importImageId: img.id,
            name: img.name,
            align: "center",
            caption: `表格第 ${img.row + 1} 行第 ${img.col + 1} 列：${img.name}`,
            ...(img.width === undefined ? {} : { imageWidth: String(img.width) }),
          },
          spans: [],
        });
      }
    }
  }

  body(node: XmlElement, blocks: MdBlock[], state: { lastCode: boolean }): void {
    for (const c of children(node)) {
      if (c.name === "w:p") {
        const last = blocks.at(-1);
        const styleId = child(child(c, "w:pPr"), "w:pStyle")?.attrs["w:val"];
        const isCaption = /^caption$/i.test(styleId ?? "") || styleChain(this.styles, styleId).some((style) => style.name === "caption");
        if (last?.type === "image" && isCaption) {
          const previousField = this.field.map((field) => ({ ...field }));
          const out: InlineOutput = { spans: [], icon: "", image: false, images: [], textBoxes: [], commentRefs: [] };
          this.inline(c, out);
          const text = out.icon + out.spans.map((span) => span.text).join("");
          if (!out.image && !out.images.length && !out.textBoxes.length && text) {
            last.props.caption = text;
            if (out.spans.some((span) => Object.keys(span.marks).length > 0)) this.warnings.add("图片说明中的文字样式未保留");
            state.lastCode = false;
            continue;
          }
          this.field = previousField;
        }
        this.paragraph(c, blocks, state);
      }
      else if (c.name === "w:tbl") { state.lastCode = false; this.table(c, blocks); }
      else if (c.name === "w:sdt") this.body(child(c, "w:sdtContent") ?? c, blocks, state);
      else if (c.name === "w:customXml" || c.name === "w:ins" || c.name === "w:moveTo") this.body(c, blocks, state);
      else if (c.name === "mc:AlternateContent") {
        const branch = selectAlternateBranch(c);
        if (branch) this.body(branch, blocks, state);
        else this.warnings.add("部分特殊内容未导入");
      }
    }
  }
}

function hasTextBox(node: XmlElement): boolean {
  if (node.name === "w:txbxContent") return true;
  return children(node).some(hasTextBox);
}

function dropPrefix(spans: MdSpan[], length: number): MdSpan[] {
  const out: MdSpan[] = [];
  let skip = length;
  for (const span of spans) {
    if (skip >= span.text.length) { skip -= span.text.length; continue; }
    out.push({ text: span.text.slice(skip), marks: span.marks });
    skip = 0;
  }
  return out;
}

function textBlock(type: string, spans: MdSpan[], props: Record<string, string>): MdBlock {
  return { type, text: spans.map((s) => s.text).join(""), props, spans };
}

const NOT_DOCX = "文件不是有效的 Word（.docx）文档。";

/** Parse .docx bytes into import seeds. Throws DocxImportError with a user-facing Chinese message. */
export async function parseDocx(bytes: Uint8Array, options: { images?: boolean } = {}): Promise<DocxImportResult> {
  if (bytes.length > DOCX_MAX_BYTES) throw new DocxImportError("Word 文件不能超过 10 MB。");
  if (bytes.length >= 4 && bytes[0] === 0xd0 && bytes[1] === 0xcf && bytes[2] === 0x11 && bytes[3] === 0xe0) {
    throw new DocxImportError("暂不支持旧版 .doc 或已加密的 Word 文件，请在 Word 中另存为 .docx 后重试。");
  }
  if (bytes.length < 4 || bytes[0] !== 0x50 || bytes[1] !== 0x4b) throw new DocxImportError(NOT_DOCX);
  let entries: ZipEntry[];
  try { entries = listZip(bytes); } catch { throw new DocxImportError(NOT_DOCX); }
  const byName = new Map(entries.map((e) => [e.name.replace(/^\/+/, ""), e]));
  const read = async (name: string): Promise<XmlElement | undefined> => {
    const entry = byName.get(name);
    if (!entry) return undefined;
    try {
      const data = await readZipEntry(bytes, entry, PART_LIMIT);
      return parseDocxXml(new TextDecoder("utf-8", { fatal: true }).decode(data));
    } catch (error) {
      if (error instanceof ZipError && /encrypted/.test(error.message)) throw new DocxImportError("Word 文件已加密，无法导入。");
      if (error instanceof ZipError || error instanceof XmlError || error instanceof TypeError) throw new DocxImportError("Word 文档已损坏，无法解析。");
      throw error;
    }
  };
  let main = "word/document.xml";
  const rootRels = parseRels(await read("_rels/.rels"));
  for (const rel of rootRels.values()) if (rel.type === REL_DOC || rel.type.endsWith("/officeDocument")) main = relTarget("", rel.target);
  const document = await read(main);
  if (!document || document.name !== "w:document") throw new DocxImportError(NOT_DOCX);
  const dir = main.includes("/") ? main.slice(0, main.lastIndexOf("/") + 1) : "";
  const docRels = parseRels(await read(`${dir}_rels/${main.slice(dir.length)}.rels`));
  let stylesPath = `${dir}styles.xml`, numberingPath = `${dir}numbering.xml`;
  let footnotesPath = `${dir}footnotes.xml`, endnotesPath = `${dir}endnotes.xml`, commentsPath = `${dir}comments.xml`;
  for (const rel of docRels.values()) {
    if (rel.type.endsWith("/styles")) stylesPath = relTarget(main, rel.target);
    else if (rel.type.endsWith("/numbering")) numberingPath = relTarget(main, rel.target);
    else if (rel.type.endsWith("/footnotes")) footnotesPath = relTarget(main, rel.target);
    else if (rel.type.endsWith("/endnotes")) endnotesPath = relTarget(main, rel.target);
    else if (rel.type.endsWith("/comments")) commentsPath = relTarget(main, rel.target);
  }
  const images = new Map<string, DocxImage>();
  if (options.images) {
    let total = 0;
    for (const [id, rel] of docRels) {
      if (rel.external || rel.type !== `${REL_BASE}/image` || images.size >= 100) continue;
      const entry = byName.get(relTarget(main, rel.target));
      if (!entry || entry.size > 10 * 1024 * 1024 || total + entry.size > 30 * 1024 * 1024) continue;
      try {
        const data = await readZipEntry(bytes, entry, 10 * 1024 * 1024);
        const info = imageInfo(data);
        if (!info || !info.width || !info.height || info.width > 16384 || info.height > 16384 || info.width * info.height > 100_000_000) continue;
        total += data.length;
        images.set(id, { ...info, data });
      } catch { /* Report the skipped image at its position. */ }
    }
  }
  const body = child(document, "w:body");
  const footnotesMap = parseNotesPart(await read(footnotesPath), "w:footnote");
  const endnotesMap = parseNotesPart(await read(endnotesPath), "w:endnote");
  const commentsMap = parseCommentsPart(await read(commentsPath));
  const reader = new DocxReader(
    parseStyles(await read(stylesPath)),
    parseNumbering(await read(numberingPath)),
    docRels,
    images,
    wordBodyWidth(body),
    footnotesMap,
    endnotesMap,
    commentsMap,
  );
  const blocks: MdBlock[] = [];
  if (body) reader.body(body, blocks, { lastCode: false });

  // Append referenced footnotes & endnotes cleanly as a structured section at the end.
  if (reader.usedFootnotes.length > 0) {
    blocks.push({ type: "divider", text: "", props: {}, spans: [] });
    blocks.push(textBlock("h4", [{ text: "脚注与尾注", marks: {} }], {}));
    for (let i = 0; i < reader.usedFootnotes.length; i++) {
      const fn = reader.usedFootnotes[i];
      const prefix = fn.kind === "footnote" ? `[注${i + 1}] ` : `[尾注${i + 1}] `;
      blocks.push(textBlock("paragraph", [{ text: prefix, marks: { bold: "true" } }, { text: fn.text, marks: {} }], {}));
    }
  }

  // Extract running header / footer text from default section references (or word/header*.xml / footer*.xml).
  const readSectionHeaderFooter = async (refTag: "w:headerReference" | "w:footerReference", fallbackRe: RegExp): Promise<string | undefined> => {
    const sectPr = child(body, "w:sectPr");
    const refs = children(sectPr, refTag);
    const chosen = refs.find((r) => (r.attrs["w:type"] ?? "default") === "default") ?? refs[0];
    const rel = chosen ? docRels.get(chosen.attrs["r:id"] ?? "") : undefined;
    const candidatePath = rel && !rel.external ? relTarget(main, rel.target) : [...byName.keys()].find((n) => fallbackRe.test(n));
    if (!candidatePath) return undefined;
    const xml = await read(candidatePath);
    if (!xml) return undefined;
    const cleaned = extractPlainXmlText(xml, true)
      .replace(/第\s*页\s*\/\s*共\s*页/g, "")
      .replace(/\bPage\s+of\b/gi, "")
      .replace(/(?:\s+|^)\/(?:\s+|$)/g, " ")
      .replace(/\s*[·|/-]\s*$/g, "")
      .replace(/^\s*[·|/-]\s*/g, "")
      .replace(/\s{2,}/g, " ")
      .trim();
    return cleaned || undefined;
  };
  const headerText = await readSectionHeaderFooter("w:headerReference", /^word\/header\d*\.xml$/);
  const footerText = await readSectionHeaderFooter("w:footerReference", /^word\/footer\d*\.xml$/);
  const importedComments = reader.buildImportedComments();

  if (!blocks.length) throw new DocxImportError("文件没有可导入的内容。");
  return {
    blocks,
    title: reader.title,
    warnings: [...reader.warnings],
    ...(images.size ? { images } : {}),
    ...(importedComments.length ? { comments: importedComments } : {}),
    ...(reader.usedFootnotes.length ? { footnotes: reader.usedFootnotes } : {}),
    ...(headerText ? { headerText } : {}),
    ...(footerText ? { footerText } : {}),
  };
}

/** Read a picked File (size-checked before loading it into memory). */
export async function readDocxFile(file: { readonly size: number; arrayBuffer(): Promise<ArrayBuffer> }, options: { images?: boolean } = {}): Promise<DocxImportResult> {
  if (file.size > DOCX_MAX_BYTES) throw new DocxImportError("Word 文件不能超过 10 MB。");
  let buffer: ArrayBuffer;
  try { buffer = await file.arrayBuffer(); } catch { throw new DocxImportError("读取文件失败，请重试。"); }
  return parseDocx(new Uint8Array(buffer), options);
}

export function docxImportErrorMessage(error: unknown): string {
  return error instanceof DocxImportError ? error.message : "Word 文档解析失败，未导入任何内容。";
}

export function isDocxFile(file: { name: string; type?: string }): boolean {
  return /\.docx$/i.test(file.name) || file.type === DOCX_MIME;
}
