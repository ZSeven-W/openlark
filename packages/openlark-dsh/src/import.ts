import { children, listZip, parseDocx, parseXml, readZipEntry, toMarkdown, XmlError, ZipError } from '@zseven-w/doc-sdk'
import { readXlsx, XlsxError } from '@zseven-w/sheet-sdk'
import { normalizeDraft } from './engine.js'
import type { Cell, Draft } from './types.js'

const MiB = 1024 * 1024
const maxInput = 2 * MiB
const maxPart = 4 * MiB

// Check even parts that the text-only readers skip. CRC and actual inflated size
// are verified by the SDK. Nothing is extracted to disk or fetched via a link.
async function inspectPackage(bytes: Uint8Array, sheet: boolean) {
  const entries = listZip(bytes, { maxEntries: 256 })
  const seen = new Set<string>()
  const decoder = new TextDecoder('utf-8', { fatal: true })
  let total = 0
  for (const entry of entries) {
    const name = entry.name.toLowerCase()
    if (!name || seen.has(name) || /(^|\/)\.{1,2}(\/|$)|^\/|[\\\x00\ufffd]/.test(name))
      throw new Error('Office 文件内有重复或非法路径')
    seen.add(name)
    total += entry.size
    if (entry.size > maxPart || total > 12 * MiB) throw new Error('Office 文件解压后过大')
    if (entry.flags & 1) throw new Error('不支持加密的 Office 文件')
    if (/\.bin$|(?:^|\/)(?:activex|embeddings|macrosheets|externallinks)\//.test(name))
      throw new Error('不支持宏、嵌入对象或外部工作簿')
  }
  const main = sheet ? 'xl/workbook.xml' : 'word/document.xml'
  if (!seen.has('[content_types].xml') || !seen.has('_rels/.rels') || !seen.has(main))
    throw new Error('Office 文件与扩展名不符或缺少必要内容')
  for (const entry of entries) {
    const data = await readZipEntry(bytes, entry, entry.size)
    const manifest = entry.name.toLowerCase() === '[content_types].xml'
    if (!manifest && !entry.name.toLowerCase().endsWith('.rels')) continue
    const root = parseXml(decoder.decode(data), { maxNodes: 4096 })
    const parts = children(root)
    for (const { attrs } of parts) {
      if (/macroEnabled|vbaProject|macroSheet|activeX|oleObject|externalLink/i.test((attrs.ContentType ?? '') + (attrs.Type ?? '')))
        throw new Error('不支持宏、嵌入对象或外部工作簿')
    }
    if (manifest && !sheet && !parts.some(({ attrs }) => attrs.PartName === '/' + main &&
        attrs.ContentType === 'application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml'))
      throw new Error('无效的 Word 文件内容类型')
  }
}

async function importSheet(bytes: Uint8Array): Promise<Draft> {
  const { workbook } = await readXlsx(bytes, {
    limits: { maxSheets: 1, maxCells: 5200, maxFileBytes: maxPart, maxXmlBytes: 6 * MiB },
  })
  const rows: Cell[][] = []
  for (const { row, col, formula, value } of workbook.sheets[0].cells) {
    const raw = formula ?? value
    if (raw === undefined) continue // style-only cell
    if (row >= 200 || col >= 26) throw new Error('仅支持 A1 到 Z200 范围内的数据')
    // Do not promote a literal Excel string to an executable formula in a draft.
    if (!formula && typeof value === 'string' && value.startsWith('=')) throw new Error('不支持以等号开头的纯文本单元格')
    if (typeof raw === 'object') throw new Error('请先修复 Excel 中的错误单元格')
    while (rows.length <= row) rows.push([])
    while (rows[row].length <= col) rows[row].push(null)
    rows[row][col] = raw
  }
  if (!rows.length) throw new Error('工作表中没有可导入的数据')
  // Validate formulas against the editor's allowlist and recompute without trusting caches.
  return normalizeDraft({ kind: 'sheet', rows })
}

async function importDoc(bytes: Uint8Array): Promise<Draft> {
  const { title, blocks, warnings } = await parseDocx(bytes, { images: false })
  if (warnings.some(w => /未导入|已跳过/.test(w))) throw new Error('文档含无法导入的特殊内容，请另存为仅含文字和表格的副本')
  const markdown = (title ? '# ' + title + '\n\n' : '') + toMarkdown(blocks)
  if (!markdown.trim()) throw new Error('文档没有可导入的正文')
  return normalizeDraft({ kind: 'doc', markdown })
}

export async function importOffice(name: string, bytes: Uint8Array): Promise<Draft> {
  if (typeof name !== 'string' || !/\.(xlsx|docx)$/i.test(name)) throw new Error('仅支持不含宏的 .xlsx 或 .docx 文件')
  if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > maxInput) throw new Error('请选择非空且不超过 2 MiB 的 Office 文件')
  const sheet = /\.xlsx$/i.test(name)
  try {
    await inspectPackage(bytes, sheet)
    return await (sheet ? importSheet(bytes) : importDoc(bytes))
  } catch (error) {
    const message = error instanceof Error ? error.message : ''
    if (message.includes('number of worksheets')) throw new Error('仅支持单个工作表，请先另存为单表文件')
    if (/too many|exceeds.*limit/i.test(message)) throw new Error('Office 文件内容超限，请缩小后重试')
    if (error instanceof XlsxError || error instanceof ZipError || error instanceof XmlError ||
        error instanceof TypeError || error instanceof RangeError)
      throw new Error('Office 文件已损坏或含不支持的内容，请检查格式和公式后重试')
    throw error
  }
}
