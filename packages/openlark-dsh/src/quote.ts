import { checkedSource } from './storage.js'
import type { Brief, View } from './types.js'

export function checkedBrief(value: Brief): Brief {
  const { lines, range } = value
  if (!Array.isArray(lines) || !lines.length || lines.length > 80 ||
      lines.some(n => !Number.isInteger(n) || n < 1) || typeof range !== 'string' ||
      !/^[A-Z][1-9]\d{0,2}:[A-Z][1-9]\d{0,2}$/.test(range))
    throw new Error('请选择需求原文行号和包含标题行的报价范围，例如 A1:D5')
  return { ...checkedSource(value), lines: [...new Set(lines)].sort((a,b) => a-b), range }
}

const costs = '## 报价明细'

// This path accepts references, never generated sales copy. A selected paragraph
// keeps its qualifications, negation, dates and unknowns. Don't interpolate its text.
export function quoteText(markdown: string, brief: Brief, table: string) {
  const lines = markdown.split(/\r?\n/)
  const title = lines[0].match(/^#\s+(.+)$/)?.[1]
  const selected = brief.lines.flatMap(n => {
    const line = lines[n - 1]?.trim()
    if (!line) throw new Error('需求行号为空或越界，请根据 openlark_read 的 numberedLines 重新选择')
    if (n === 1 && title) return []
    if (line.startsWith('|') || line === costs) throw new Error('请选用完整的文字需求段落，避免截断表格')
    return [line]
  })
  if (!selected.length) throw new Error('请选择标题以外的需求原文')
  const heading = title ? title.replace(/(?:需求说明|需求书|需求)$/, '') : ''
  return ['# ' + (heading ? heading.replace(/方案$/, '') + '方案' : '项目方案'),
    '## 项目需求', ...selected, costs, table].join('\n\n')
}

function escapeCell(s: string) {
  return s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('\\','\\\\')
    .replaceAll('|','\\|').replace(/\r?\n/g,'<br>')
}

export function quoteTable(view: Extract<View, { kind: 'sheet' }>, brief: Brief) {
  const [a,b] = brief.range.split(':')
  const left = a.charCodeAt(0) - 65, right = b.charCodeAt(0) - 65
  const top = Number(a.slice(1)) - 1, bottom = Number(b.slice(1)) - 1
  if (top >= bottom || left > right || right >= view.display[0].length || bottom >= view.display.length)
    throw new Error('报价范围须包含表头和明细，且不能超出当前表格')
  const row = (cells: string[]) => '| ' + cells.join(' | ') + ' |'
  const data = view.display.slice(top, bottom + 1).map(r => row(r.slice(left,right + 1).map(escapeCell)))
  data.splice(1, 0, row(Array(right - left + 1).fill('---')))
  return data.join('\n')
}

// Model-proposed prose edits must leave the linked section usable. Only a
// verified source sync may replace its data. Manual editing remains available.
export function linkedTable(markdown:string) {
  const lines=markdown.split(/\r?\n/)
  const header=lines.indexOf(costs)
  if(header<0 || header!==lines.lastIndexOf(costs)) return
  let first=header+1
  while(first<lines.length && !lines[first].trim()) first++
  let end=first
  while(lines[end]?.startsWith('|')) end++
  return end>first ? lines.slice(first,end).join('\n') : undefined
}

// Keep unrelated edits intact. Don't overwrite a table the user has reorganized.
export function syncQuote(markdown: string, table: string) {
  const lines = markdown.split(/\r?\n/)
  const header = lines.indexOf(costs)
  let start = header + 1
  while (start < lines.length && !lines[start].trim()) start++
  const rows = table.split('\n')
  if (header < 0 || header !== lines.lastIndexOf(costs) || lines[start] !== rows[0] ||
      lines[start + rows.length]?.startsWith('|') ||
      rows.some((_, i) => !lines[start + i]?.startsWith('|')))
    throw new Error('报价区结构已变化，请先核对表头、范围及行数')
  return rows.map((text,i) => ({ op: 'setLine' as const, line: start+i+1, before: lines[start+i], text }))
}
