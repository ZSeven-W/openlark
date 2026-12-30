import { useRef, useState } from 'react'
import type { Cell, Operation, View } from '../types.ts'

type Sheet = Extract<View, { kind: 'sheet' }>
export type Edits = Record<string, string>

function address(row: number, col: number) {
  return String.fromCharCode(65 + col) + (row + 1)
}

// Keep identifiers such as 001234 and long integer strings intact.
function parseCell(text: string): Cell {
  if (text === '') return null
  if (/^-?(?:0|[1-9]\d*)(?:\.\d+)?$/.test(text) && text.replace(/\D/g, '').length <= 15) {
    return Number(text)
  }
  return text
}

export function toOperations(edits: Edits): Operation[] {
  return Object.entries(edits).map(([a1, value]) => ({ op: 'setCell', a1, value: parseCell(value) }))
}

// A plain rectangular clipboard selection from a spreadsheet. Refuse ambiguous
// quoted/multiline cells rather than quietly shifting the rest of the table.
export function pasteGrid(text: string, row: number, col: number, source: Cell[][], edits: Edits) {
  if (text.length > 65536) throw new Error('粘贴内容过长，请分批粘贴。')
  const lines = text.replace(/\r\n?/g, '\n').replace(/\n$/, '').split('\n')
  if (lines.length + row > 200) throw new Error('粘贴超出第 200 行。')
  if (/(^|[\t\r\n])"/.test(text)) throw new Error('仅支持普通制表符分列，请检查引号和单元格内换行。')
  const width = lines[0].split('\t').length
  if (width + col > 26) throw new Error('粘贴超出 Z 列。')
  if (width * lines.length > 200) throw new Error('一次最多粘贴 200 格。')
  const next = {...edits}
  lines.forEach((line, i) => {
    const fields = line.split('\t')
    if (fields.length !== width) throw new Error('每行列数不同，请复制完整的矩形区域。')
    fields.forEach((value,j) => {
      const key = address(row+i, col+j)
      if (value === String(source[row+i]?.[col+j] ?? '')) delete next[key]
      else next[key] = value
    })
  })
  if (Object.keys(next).length > 200) throw new Error('累计修改已超过 200 格，请先处理当前编辑。')
  return {edits:next,rows:row+lines.length,cols:col+width}
}

export function SheetEditor({ view, edits, change, locked }: {
  view: Sheet; edits: Edits; change: (next: Edits) => void; locked: boolean
}) {
  const [row, setRow] = useState(0)
  const [col, setCol] = useState(0)
  const [size, setSize] = useState({ rows: 0, cols: 0 })
  const [pasteError, setPasteError] = useState('')
  const editor = useRef<HTMLInputElement>(null)
  const rows = Math.min(200, Math.max(5, view.rows.length + 1, size.rows))
  const cols = Math.min(26, Math.max(3, ...view.rows.map(line => line.length + 1), size.cols))
  const a1 = address(row, col)
  const original = (r: number, c: number) => String(view.rows[r]?.[c] ?? '')
  const value = edits[a1] ?? original(row, col)
  const count = Object.keys(edits).length
  const atLimit = count >= 200 && !(a1 in edits)
  function update(text: string) {
    setPasteError('')
    const next = { ...edits }
    if (text === original(row, col)) delete next[a1]
    else next[a1] = text
    change(next)
  }
  function select(r: number, c: number) {
    setPasteError('')
    setRow(r)
    setCol(c)
    if (!locked) requestAnimationFrame(() => { editor.current?.focus(); editor.current?.select() })
  }
  return <>
    <label>
      <b className="ol-mono">{a1}</b>
      <input className="ol-grow" ref={editor} aria-label={a1 + ' 内容或公式'} readOnly={locked || atLimit}
        placeholder="输入内容或 =SUM(B2:B4)" value={value}
        onChange={e => update(e.target.value)}
        onPaste={e => {
          const text = e.clipboardData?.getData('text/plain') ?? ''
          if (locked || atLimit || !/[\t\r\n]/.test(text)) return
          e.preventDefault()
          try {
            const grid=pasteGrid(text,row,col,view.rows,edits)
            setSize({rows:Math.max(rows,grid.rows),cols:Math.max(cols,grid.cols)})
            setPasteError('')
            change(grid.edits)
          } catch(error) {
            setPasteError(error instanceof Error ? error.message : '无法粘贴。')
          }
        }}
        onKeyDown={e => {
          if (e.nativeEvent.isComposing || locked) return
          if (e.key === 'Enter' && row + 1 < rows) { e.preventDefault(); select(row + 1, col) }
          if (e.key === 'Escape') update(original(row, col))
        }} />
    </label>
    {pasteError && !locked && <div className="ol-error" role="alert">{pasteError}</div>}
    <div className="ol-scroll">
      <table aria-label="工作表" style={{minWidth: 30 + 83 * cols}}>
        <thead><tr><th style={{width:30}} />{Array.from({length:cols}, (_,c) =>
          <th key={c} scope="col">{String.fromCharCode(65+c)}</th>)}</tr></thead>
        <tbody>{Array.from({length:rows}, (_, r) => <tr key={r}>
          <th scope="row">{r+1}</th>
          {Array.from({length:cols}, (_, c) => {
            const key = address(r,c), raw = edits[key] ?? original(r,c)
            const text = edits[key] ?? view.display[r]?.[c] ?? raw
            return <td key={key} className={key in edits ? 'ol-dirty' : ''}>
              <button type="button" aria-label={key + ' ' + text} title={key + ' · ' + raw}
                aria-pressed={key === a1} onClick={() => select(r,c)}
                style={{textAlign:/^-?\d|^=/.test(raw) ? 'right' : 'left'}}>{text}</button>
            </td>
          })}
        </tr>)}</tbody>
      </table>
    </div>
    <div className="ol-bar">
      <button disabled={locked || rows >= 200} onClick={() => setSize({rows: rows + 1, cols})}>＋ 行</button>
      <button disabled={locked || cols >= 26} onClick={() => setSize({rows, cols: cols + 1})}>＋ 列</button>
      <span className="ol-muted">{atLimit ? '每次最多修改 200 格，请先预览' :
        count ? '预览时重新计算公式' : '选中单元格，可编辑或粘贴表格'}</span>
    </div>
  </>
}
