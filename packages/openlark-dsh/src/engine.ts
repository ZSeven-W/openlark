import { Document, cellRichKey, parseInline, parseMarkdown, parseTableData, serializeTableRichSpans } from '@zseven-w/doc-sdk'
import { Workbook, evalScalarRaw, formatCsv, parseFormulaAst, writeXlsxAsync } from '@zseven-w/sheet-sdk'
import type { FormulaAst, XlsxCell } from '@zseven-w/sheet-sdk'
import type { Cell, Change, CheckResult, Constraint, Draft, Format, Operation, View } from './types.js'

const MAX_ROWS = 200
const MAX_COLS = 26
const MAX_MARKDOWN = 32_768
const MAX_SHEET = 65_536
const AGGREGATES = new Set([
  'SUM', 'AVERAGE', 'MIN', 'MAX', 'COUNT', 'COUNTA', 'SUMIF', 'COUNTIF', 'AVERAGEIF',
])
const FUNCTIONS = new Set([
  ...AGGREGATES,
  'ROUND', 'ROUNDUP', 'ROUNDDOWN', 'INT', 'ABS', 'MOD', 'IF', 'IFERROR', 'AND', 'OR', 'NOT',
])

function check(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(message)
}

function text(value: unknown, max: number): string {
  check(typeof value === 'string' && value.length <= max, `请输入不超过 ${max} 个字符的文本`)
  // Keep tabs and real line breaks, but reject values that cannot round-trip through OOXML.
  check(!/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ud800-\udfff\ufffe\uffff]/u.test(value), '文本含有无法导出的控制字符或无效字符')
  return value
}

function finite(n: unknown): n is number {
  return typeof n === 'number' && Number.isFinite(n) && Math.abs(n) <= Number.MAX_SAFE_INTEGER
}

function cell(value: unknown): Cell {
  if (typeof value === 'string') return text(value, value.startsWith('=') ? 512 : 2048)
  if (value === null || typeof value === 'boolean') return value
  check(finite(value), '单元格仅支持安全范围内的有限数值、布尔值、文本或 null')
  return value === 0 ? 0 : value
}

function address(r: number, c: number) {
  return String.fromCharCode(65 + c) + (r + 1)
}

function point(a1: string) {
  check(typeof a1 === 'string' && /^[a-z][1-9]\d{0,2}$/i.test(a1) && +a1.slice(1) <= MAX_ROWS, '单元格地址须在 A1 到 Z200 之间')
  return { r: +a1.slice(1) - 1, c: a1.toUpperCase().charCodeAt(0) - 65 }
}

function rectangular(rows: unknown): Cell[][] {
  check(Array.isArray(rows) && rows.length > 0 && rows.length <= MAX_ROWS, '表格须包含 1 至 200 行')
  let budget = MAX_SHEET
  let width = 1
  const result = Array.from(rows, row => {
    check(Array.isArray(row) && row.length <= MAX_COLS, '每行最多 26 格')
    width = Math.max(width, row.length)
    return Array.from(row, value => {
      const v = cell(value)
      budget -= String(v ?? '').length
      check(budget >= 0, '表格内容超过 65536 个字符')
      return v
    })
  })
  for (const row of result) while (row.length < width) row.push(null)
  return result
}

// Check the SDK's parsed expression before evaluation or Excel export. Keep v1 local,
// scalar and deterministic, excluding external references, volatile calls and spills.
function allowed(ast: FormulaAst | null, rangeAllowed = false): boolean {
  if (!ast) return false
  switch (ast.kind) {
    case 'number': return finite(ast.value)
    case 'string': case 'boolean': return true
    case 'cell': return ast.sheetName === undefined && ast.row < MAX_ROWS && ast.col < MAX_COLS
    case 'range':
      return rangeAllowed && ast.sheetName === undefined && ast.startRow >= 0 && ast.startCol >= 0
        && ast.endRow < MAX_ROWS && ast.endCol < MAX_COLS
    case 'call': return FUNCTIONS.has(ast.name) && ast.args.every(arg => allowed(arg, AGGREGATES.has(ast.name)))
    case 'binary': return ast.op !== '&' && allowed(ast.left) && allowed(ast.right)
    case 'unary': case 'percent': return allowed(ast.arg)
    default: return false
  }
}

function isFormula(value: Cell): value is string {
  return typeof value === 'string' && value.startsWith('=')
}

// The SDK parses raw text like "0012" as a number. Preserve explicitly typed
// strings in the calculation model and export them as ordinary text cells.
function sdkInput(value: Cell): Cell {
  if (typeof value !== 'string' || !value || value.startsWith('=')) return value
  return evalScalarRaw(value).kind === 'string' ? value : '="' + value.replaceAll('"', '""') + '"'
}

function calculate(rows: Cell[][]) {
  rows.forEach((row, r) => row.forEach((value, c) => {
    if (isFormula(value)) check(allowed(parseFormulaAst(value)), `${address(r, c)}: 公式有误或暂不支持`)
  }))
  const book = Workbook.create({ sheets: [{ name: 'Sheet1', rows: rows.length, cols: rows[0].length }] })
  const sheet = book.sheet(0).setRange('A1', rows.map(row => row.map(sdkInput)))
  const error = book.verify().find(item => item.severity === 'error')
  if (error) throw new Error(`${error.target}: ${error.message}`)
  let budget = MAX_SHEET * 2
  const values = rows.map((row, r) => row.map((_, c) => {
    const value = sheet.getValue(address(r, c))
    if (typeof value === 'number') check(finite(value), `${address(r, c)}: 公式结果超出安全数值范围`)
    budget -= String(value ?? '').length
    check(budget >= 0, '计算结果过长，请缩小表格')
    return value
  }))
  const display = rows.map((row, r) => row.map((_, c) => sheet.getFormatted(address(r, c))))
  return { values, display }
}

function parseDraft(input: unknown): Draft {
  check(typeof input === 'object' && input && 'kind' in input, '请提供文档或表格草稿')
  if (input.kind === 'doc' && 'markdown' in input) return { kind: 'doc', markdown: text(input.markdown, MAX_MARKDOWN) }
  check(input.kind === 'sheet' && 'rows' in input, '请提供 doc.markdown 或 sheet.rows')
  return { kind: 'sheet', rows: rectangular(input.rows) }
}

export function normalizeDraft(input: unknown): Draft {
  const draft = parseDraft(input)
  if (draft.kind === 'sheet') calculate(draft.rows)
  return draft
}

export function render(draft: Draft): View {
  const copy = parseDraft(draft)
  return copy.kind === 'doc' ? copy : { ...copy, display: calculate(copy.rows).display }
}

// Resolve every target on the same saved text. A replacement cannot create a new
// match for another operation, and appended lines are never eligible for editing.
function editLines(source: string, operations: Operation[], changes: Change[]) {
  const lines = source.split(/\r?\n/)
  const edits = new Map<number, string>()
  const retry = '请用 openlark_read 核对原文和行号后重试'
  for (const op of operations) {
    if (op?.op !== 'setLine' && op?.op !== 'replaceLine') continue
    check(typeof op.before === 'string' && !/[\r\n]/.test(op.before), `before 须提供整行原文。${retry}`)
    const before = text(op.before, MAX_MARKDOWN)
    const value = text(op.text, MAX_MARKDOWN)
    check(!/[\r\n]/.test(value), `${op.op} 仅支持单行文字`)
    let index: number
    if (op.op === 'setLine') {
      check(Number.isInteger(op.line) && op.line >= 1 && op.line <= lines.length, `行号超出文档范围。${retry}`)
      index = op.line - 1
      if (lines[index] !== before) {
        const first = Math.max(index - 1, 0)
        const nearby = lines.slice(first, index + 2).map((line, i) => [first + i + 1, line.slice(0, 90)])
        throw new Error('第 ' + op.line + ' 行与 before 不符。' + retry + '。附近原文 ' + JSON.stringify(nearby))
      }
    } else {
      index = lines.indexOf(before)
      check(index >= 0, `未找到与 before 完全匹配的整行。${retry}，保留首尾空格`)
      check(index === lines.lastIndexOf(before), `原文有重复行。${retry}，用 setLine 指定行号和 before`)
    }
    check(!edits.has(index), `第 ${index + 1} 行已指定修改，请合并为一次操作`)
    edits.set(index, value)
  }
  if (!edits.size) return source
  check(!operations.some(op => op?.op === 'replaceMarkdown'), '整篇替换与定位改行不能混用，请分开提交')
  return source.split('\n').map((raw, i) => {
    const value = edits.get(i)
    if (value === undefined || value === lines[i]) return raw
    changes.push({ target: `L${i + 1}`, before: lines[i], after: value })
    return value + raw.slice(lines[i].length) // Retain this line's original CRLF or LF.
  }).join('\n')
}

function editText(source: string, operations: Operation[]) {
  const changes: Change[] = []
  const base = editLines(source, operations, changes)
  let markdown = base
  for (const op of operations) {
    switch (op?.op) {
      case 'replaceLine': case 'setLine': break
      case 'replaceMarkdown':
        markdown = text(op.markdown, MAX_MARKDOWN)
        break
      case 'append': {
        const eol = markdown.includes('\r\n') ? '\r\n' : '\n'
        if (markdown && !markdown.endsWith('\n')) markdown += eol
        markdown += text(op.text, MAX_MARKDOWN)
        break
      }
      default: throw new Error('文档仅支持 replaceLine、setLine、append 或 replaceMarkdown')
    }
    check(markdown.length <= MAX_MARKDOWN, '文档超过 32768 个字符')
  }
  // For an append or a whole-document replacement, isolate the changed span.
  const a = base.split('\n'), b = markdown.split('\n')
  let first = 0, lastA = a.length, lastB = b.length
  while (first < lastA && first < lastB && a[first] === b[first]) first++
  while (lastA > first && lastB > first && a[lastA - 1] === b[lastB - 1]) { lastA--; lastB-- }
  if (base !== markdown) changes.push({
    target: `L${first + 1}`,
    before: a.slice(first, lastA).join('\n') || (first < lastA ? '（空行）' : ''),
    after: b.slice(first, lastB).join('\n') || (first < lastB ? '（空行）' : ''),
  })
  return { next: { kind: 'doc' as const, markdown }, changes, checks: [], warnings: [], blocked: false }
}

export function preview(draft: Draft, operations: Operation[], constraints: Constraint[] = []) {
  check(Array.isArray(operations) && operations.length > 0 && operations.length <= 200, '每次请提交 1 至 200 项修改')
  check(Array.isArray(constraints) && constraints.length <= 32, '每次最多检查 32 个数值')
  const current = parseDraft(draft)
  if (current.kind === 'doc') {
    check(!constraints.length, '仅表格支持检查单元格数值')
    return editText(current.markdown, operations)
  }
  const rows = current.rows.map(row => row.slice())
  for (const op of operations) {
    check(op?.op === 'setCell', '表格仅支持 setCell')
    const { r, c } = point(op.a1)
    while (rows.length <= r) rows.push([])
    while (rows[r].length <= c) rows[r].push(null)
    rows[r][c] = cell(op.value)
  }
  const next = { kind: 'sheet' as const, rows: rectangular(rows) }
  const before = calculate(current.rows)
  const changes: Change[] = [], warnings: string[] = []
  let after: ReturnType<typeof calculate> | undefined
  try {
    after = calculate(next.rows)
  } catch (error) {
    warnings.push(error instanceof Error ? error.message : '公式计算失败')
  }
  next.rows.forEach((row, r) => row.forEach((value, c) => {
    const original = current.rows[r]?.[c] ?? null
    const target = address(r, c)
    if (original !== value) {
      const from = String(original ?? ''), to = String(value ?? '')
      // A text-to-number conversion can affect totals without changing visible digits.
      changes.push(from === to
        ? { target, before: JSON.stringify(original), after: JSON.stringify(value) }
        : { target, before: from, after: to })
    } else if (after && isFormula(value) && before.values[r][c] !== after.values[r][c]) {
      changes.push({ target, before: before.display[r][c], after: after.display[r][c], derived: true })
    }
  }))
  const checks = checkValues(next.rows, after, constraints, warnings)
  return { next, changes, checks, warnings, blocked: warnings.length > 0 }
}

export function checkSource(draft: Draft, constraints: Constraint[]) {
  if (draft.kind !== 'sheet') throw new Error('仅表格可作为数值校验来源')
  check(Array.isArray(constraints) && constraints.length <= 32, '每次最多检查 32 个数值')
  const rows = rectangular(draft.rows)
  const warnings: string[] = []
  const checks = checkValues(rows, calculate(rows), constraints, warnings)
  return { checks, warnings, blocked: warnings.length > 0 }
}

function checkValues(rows: Cell[][], after: ReturnType<typeof calculate> | undefined, constraints: Constraint[], warnings: string[]) {
  const checks: CheckResult[] = []
  for (const rule of constraints) {
    check(finite(rule?.equals), '请提供有效的目标数值')
    const { r, c } = point(rule.a1)
    const a1 = address(r, c)
    const row = rows[r] ?? []
    const raw = row[c] ?? null
    const label = row.slice(0, c).reverse().find((v): v is string =>
      typeof v === 'string' && !!v.trim() && !v.startsWith('=')) ?? a1
    const result = after ? after.values[r]?.[c] : isFormula(raw) ? null : raw
    const actual = result === '' ? null : result ?? null
    const passed = actual === rule.equals
    checks.push({ a1, label, expected: rule.equals, actual, passed, ...(isFormula(raw) ? { formula: raw } : {}) })
    if (!passed) warnings.push(`${a1}: 目标为 ${rule.equals}，实际为 ${actual ?? (after ? '空' : '无法计算')}`)
  }
  return checks
}

// The SDK parses Markdown paragraphs into spans, but leaves table cells as raw strings.
// Convert explicit emphasis only for the Word copy, preserving literal codes and the draft.
function wordDocument(markdown: string) {
  const blocks = parseMarkdown(markdown)
  for (const block of blocks) {
    if (block.type !== 'table') continue
    const rows = parseTableData(block.props.tableData)
    rows.forEach((row, r) => row.forEach((value, c) => {
      if (!value.includes('**') && !value.includes('~~') && !value.includes('`')) return
      const spans = parseInline(value).map(({ text, marks }) => ({
        text, marks: { bold: !!marks.bold, italic: !!marks.italic, strike: !!marks.strike, code: !!marks.code },
      }))
      const rich = serializeTableRichSpans(spans)
      if (!rich) return
      rows[r][c] = spans.map(span => span.text).join('')
      block.props[cellRichKey('r' + r, 'c' + c)] = rich
    }))
    block.props.tableData = JSON.stringify(rows)
  }
  return Document.create({ blocks })
}

export async function exportFile(draft: Draft, format: Format): Promise<Uint8Array> {
  const copy = parseDraft(draft)
  const utf8 = new TextEncoder()
  if (copy.kind === 'doc') {
    if (format === 'md') return utf8.encode(copy.markdown)
    check(format === 'docx', '文档仅支持 md 或 docx 导出')
    return wordDocument(copy.markdown).toDocxAsync({ title: '', compactSpacing: true })
  }
  const { values } = calculate(copy.rows)
  if (format === 'csv') {
    // Protect text, including formula-produced strings, from execution on CSV open.
    const fields = values.map(row => row.map(v =>
      typeof v === 'string' && /^\s*[=+\-@＝＋－＠]/u.test(v) ? "'" + v : String(v ?? '')))
    return utf8.encode(formatCsv(fields))
  }
  check(format === 'xlsx', '表格仅支持 csv 或 xlsx 导出')
  const cells: XlsxCell[] = []
  copy.rows.forEach((line, row) => line.forEach((raw, col) => {
    if (raw === null) return
    const value = values[row][col] ?? ''
    // Also write the current value, for viewers that cannot recalculate formulas.
    if (isFormula(raw)) cells.push({ row, col, formula: raw, value })
    else cells.push({ row, col, value })
  }))
  // DSH's native XLSX preview can collapse rows without an explicit height.
  // Leave room for CJK headers and numeric totals in both DSH and Excel.
  const rowHeights = Object.fromEntries(copy.rows.map((_, r) => [r, 21]))
  const colWidths = Object.fromEntries(copy.rows[0].map((_, c) => {
    let width = 12
    for (const row of values) {
      const chars = String(row[c] ?? '').replace(/[^\x00-\x7f]/gu, 'xx').length
      width = Math.max(width, Math.min(42, chars + 3))
    }
    return [c, width]
  }))
  return writeXlsxAsync({ sheets: [{ name: 'Sheet1', cells, rowHeights, colWidths }] })
}
