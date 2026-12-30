import { CloudBox } from './cloud.tsx'
import { useEffect, useRef, useState, type DragEvent } from 'react'
import type { Change, Format, Operation, Proposal, Reply, Request, State } from '../types.ts'
import { SheetEditor, toOperations, type Edits } from './sheet.tsx'
import { styles } from './styles.ts'

export type Send = (request: Request) => Promise<Reply>
type Props = {
  session?:string
  path: string
  send: Send
  resource?: string
  onOpen?: (path: string) => void
  onImport?: (file: File) => Promise<void>
}

// A refreshed tool card should notify only the matching session and file.
export const refreshBus = new EventTarget()

export function Mark({ sheet = false, size = 17 }: { sheet?: boolean; size?: number }) {
  return <svg className={sheet ? 'ol-sheet-icon' : undefined} width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.6"
    strokeLinecap="round" strokeLinejoin="round" viewBox="0 0 24 24" aria-hidden="true">
    {sheet ? <><rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 9h18M3 14h18M10 9v11"/></>
      : <><path d="M5 3h10l4 4v14H5zM14 3v5h5M9 12h6M9 16h4"/></>}
  </svg>
}

export function shortName(path: string) {
  return path.replace(/\.openlark\.json$/i, '')
}

// Accept only file drops. Leave ordinary text drags in the editor alone.
export function useOfficeDrop(onImport: Props['onImport'], blocked: string, report: (message: string) => void) {
  const depth = useRef(0)
  const [dragging, setDragging] = useState(false)
  function accept(files: FileList) {
    if (!onImport) return
    if (blocked) return report(blocked)
    if (files.length !== 1) return report('请一次导入一个 Excel 或 Word 文件。')
    const file = files[0]
    if (!/\.(xlsx|docx)$/i.test(file.name)) return report('仅支持 .xlsx 或 .docx 文件。')
    if (!file.size || file.size > 2 * 1024 * 1024) return report('请选择一个非空文件，大小不超过 2 MiB。')
    void onImport(file).catch(e => report(e instanceof Error ? e.message : String(e)))
  }
  function capture(e: DragEvent) {
    if (!e.dataTransfer.types.includes('Files') && !e.dataTransfer.files.length) return false
    e.preventDefault()
    e.stopPropagation()
    return true
  }
  const handlers = onImport ? {
    onDragEnterCapture(e: DragEvent) {
      if (capture(e) && ++depth.current === 1) setDragging(true)
    },
    onDragOverCapture(e: DragEvent) {
      if (capture(e)) e.dataTransfer.dropEffect = 'copy'
    },
    onDragLeaveCapture() {
      depth.current = Math.max(0, depth.current - 1)
      if (!depth.current) setDragging(false)
    },
    onDropCapture(e: DragEvent) {
      depth.current = 0
      setDragging(false)
      if (capture(e)) accept(e.dataTransfer.files)
    },
  } : {}
  const hint = dragging && <div className="ol-drop-hint" role="status">
    {blocked || '松开以导入可编辑副本 · .xlsx / .docx · ≤ 2 MiB'}
  </div>
  return { handlers, hint, accept }
}

function Checklist({ markdown, update, locked }: {
  markdown: string; update: (next: string) => void; locked: boolean
}) {
  const lines = markdown.split('\n')
  const tasks = lines.flatMap((line, i) => {
    const hit = /^(\s*[-*+]\s+\[)([ xX])\]\s+(.+)/.exec(line)
    if (!hit) return []
    return [<label key={i}><input type="checkbox" checked={hit[2] !== ' '} disabled={locked}
      onChange={event => {
        const pos = hit[1].length
        lines[i] = line.slice(0,pos) + (event.target.checked ? 'x' : ' ') + line.slice(pos + 1)
        update(lines.join('\n'))
      }} />{hit[3]}</label>]
  })
  return tasks.length ? <details className="ol-card"><summary>待办事项 · {tasks.length}</summary>{tasks}</details> : null
}

function Checks({ checks, changes, isSheet }: Proposal & { isSheet: boolean }) {
  if (!checks?.length) return null
  // Changes include derived cells, so a matching target alone does not imply an unchanged value.
  const changed = new Set(changes.map(item => item.target))
  return <section className="ol-checks" aria-label="数值校验">
    {!isSheet && <b>来源表数值校验</b>}
    {checks.map(({a1, label, expected, actual, passed, formula}, i) => {
      const value = actual === null ? (formula ? '无法计算' : '（空）') : JSON.stringify(actual)
      return <div key={i} className={passed ? 'ol-check' : 'ol-check ol-failed'}>
        <div className="ol-row">
          <b className="ol-grow">{label}{isSheet && passed && !changed.has(a1) && '未变'}
            {label !== a1 && <span className="ol-muted"> · {a1}</span>}</b>
          <b className={passed ? 'ol-pass' : 'ol-error'}>{passed ? '校验通过' : '校验未通过'}</b>
        </div>
        <div className="ol-bar"><span>实际 <b>{value}</b></span><span>期望 {expected}</span></div>
        {formula && <div className="ol-mono">{formula}</div>}
      </div>
    })}
  </section>
}

// Show only changed cells when a generated quote row can be parsed without
// ambiguity. Escaped pipes and structural edits keep the exact text diff.
function quoteDiff(original:string,target:string,before:string,after:string) {
  if (!/^L\d+$/.test(target)) return
  const lines=original.split(/\r?\n/)
  const index=Number(target.slice(1))-1
  if (lines[index]!==before || !before.startsWith('|')) return
  let start=index
  while (start>0 && lines[start-1].startsWith('|')) start--
  if (index<start+2 || ![lines[start],before,after].every(s=>s.startsWith('|') && s.endsWith('|') && !s.includes('\\'))) return
  const [fields,left,right]=[lines[start],before,after].map(s=>s.slice(1,-1).split('|').map(cell=>cell.trim()))
  if (!left[0] || left[0]!==right[0] || left.length!==right.length || fields.length!==left.length) return
  const diff=left.flatMap((s,i)=>s===right[i]?[]:[{name:fields[i]||'第 '+(i+1)+' 列',before:s,after:right[i]}])
  if (diff.length) return {label:left[0],diff}
}

function TextChange({target, before, after, original}: Change & {original?:string}) {
  const quote=original && quoteDiff(original,target,before,after)
  if (quote) return <div className="ol-diff"><div className="ol-new">
    <b>{quote.label}</b>{quote.diff.map((c,i)=><div className="ol-row" key={i}><span className="ol-grow">{c.name}</span>
      <span className="ol-values">{c.before||'（空）'} → <b>{c.after||'（空）'}</b></span></div>)}
  </div></div>
  const location=target.replace(/^L(\d+)$/,'第 $1 行')
  return <div className="ol-diff">
    {before && <div>
      <div className="ol-muted">{after ? '修改前' : '删除'} · {location}</div>
      <div>{before}</div>
    </div>}
    {after && <div className="ol-new">
      <div className="ol-muted">{before ? '修改后' : `新增 · ${location}`}</div>
      <div>{after}</div>
    </div>}
  </div>
}

export function Review({ pending, isSheet, busy, decide, original }: {
  original?:string
  pending: Proposal; isSheet: boolean; busy: boolean; decide: (action: 'apply' | 'discard') => void
}) {
  const syncing=original!==undefined
  const visible=syncing ? pending.changes.filter(c=>c.target!=='来源版本') : pending.changes
  return <section className="ol-card" aria-label={syncing?'同步预览':'修改预览'}>
    <div className="ol-row"><b className="ol-grow">{syncing?'仅更新报价区':'修改预览'}</b><span className="ol-muted">{syncing && !visible.length?'仅更新来源版本':visible.length+(syncing?' 行变化':' 处变化')}</span></div>
    <Checks {...pending} isSheet={isSheet} />
    <div className={isSheet ? 'ol-changes' : 'ol-changes ol-doc-changes'}>
      {visible.map((item, i) => isSheet ? <div key={i}>
        <div className="ol-muted">{item.target}{item.derived ? ' · 公式重算' : ''}</div>
        <del>{item.before || '（空）'}</del> → <ins>{item.after || '（空）'}</ins>
      </div> : <TextChange key={i} original={original} {...item} />)}
    </div>
    {pending.warnings.map((warning, i) => <div key={i} className="ol-error">{warning}</div>)}
    {pending.blocked && <div className="ol-error">检查未通过，请放弃建议后调整。</div>}
    <div className="ol-bar">
      <button disabled={busy} onClick={() => decide('discard')}>{syncing?'暂不':'放弃建议'}</button>
      <button className="ol-primary ol-grow" disabled={busy || pending.blocked || !pending.changes.length}
        onClick={() => decide('apply')}>{syncing?'确认同步':'确认应用'}</button>
    </div>
  </section>
}

export function OfficePanel(props: Props) {
  return <Editor key={props.resource || props.path} {...props} />
}

function Editor({path, send, resource, onOpen, onImport, session}: Props) {
  const [state, setState] = useState<State>()
  const [text, setText] = useState<string>()
  const [edits, setEdits] = useState<Edits>({})
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const [external, setExternal] = useState(false)
  const [checkSource, setCheckSource] = useState(false)
  const seq = useRef(0)
  const currentSend = useRef(send)
  currentSend.current = send
  const dirty = text !== undefined || Object.keys(edits).length > 0
  const dropBlock = dirty || state?.pending ? '请先确认或放弃当前修改，再导入文件。'
    : busy || !state ? '正在处理当前文件，请稍后再导入。'
    : external ? '请先刷新当前文件，再导入。' : ''
  const drop = useOfficeDrop(onImport && (async file => {
    setBusy(true)
    setError('')
    setNotice('正在导入可编辑副本…')
    try { await onImport(file) } finally { setBusy(false); setNotice('') }
  }), dropBlock, setError)
  const onRefresh = useRef<() => void>(() => {})
  onRefresh.current = () => {
    if (dirty || busy) { setExternal(true); return }
    void run({action:'read',path})
  }
  useEffect(() => {
    const changed = () => onRefresh.current()
    if (resource) refreshBus.addEventListener(resource, changed)
    void run({action:'read',path})
    return () => {
      seq.current++
      if (resource) refreshBus.removeEventListener(resource, changed)
    }
  }, [path, resource])

  const sourcePath = state?.view.kind === 'doc' && state.source?.path
  useEffect(() => {
    if (!sourcePath) return
    const queue = () => setCheckSource(true)
    refreshBus.addEventListener('openlark:sheet-saved', queue)
    return () => refreshBus.removeEventListener('openlark:sheet-saved', queue)
  }, [sourcePath])
  // Multiple sheets can be saved while typing. Recheck once the user's edits are safe.
  useEffect(() => {
    if (!checkSource || dirty || busy) return
    setCheckSource(false)
    if (sourcePath) onRefresh.current()
  }, [checkSource, sourcePath, dirty, busy])

  function clear() { setText(undefined); setEdits({}) }
  async function run(request: Request) {
    const turn = ++seq.current
    setBusy(true)
    setError('')
    setNotice('')
    if (request.action === 'read') setExternal(false)
    try {
      const reply = await currentSend.current(request)
      if (turn !== seq.current) return
      if (!reply.ok) throw new Error(reply.error)
      setState(reply.state)
      clear()
      if (request.action === 'apply') setNotice('已保存到工作区')
      if (request.action === 'undo') setNotice('已撤销上一次修改')
      if (request.action === 'discard') setNotice('已放弃建议，原稿未改动')
    } catch (e) {
      if (turn === seq.current) setError(e instanceof Error ? e.message : String(e))
    } finally {
      if (turn === seq.current) setBusy(false)
    }
  }

  const refresh = <button disabled={busy || dirty} onClick={() => run({action:'read',path})}>刷新</button>
  const feedback = <>
    {error && <div role="alert" className="ol-error">{error}</div>}
    {external && <div role="status" className="ol-note">{dirty
      ? '工作区可能已有新版本。请先保留本地文字，放弃未提交编辑后刷新。'
      : '工作区有新的操作，请刷新后继续。'}</div>}
    {notice && !dirty && <div role="status" className="ol-note">{notice}</div>}
  </>
  if (!state) return <div className="ol-office ol-panel" {...drop.handlers}><style>{styles}</style>{drop.hint}{feedback}
    {busy ? '正在打开…' : refresh}</div>

  const {revision, view, pending, exported, source} = state
  const isSheet = view.kind === 'sheet'
  const locked = busy || !!pending || external
  const sendProposal = () => {
    const operations: Operation[] = text !== undefined
      ? [{op:'replaceMarkdown', markdown:text}] : toOperations(edits)
    void run({action:'propose',path,revision,operations})
  }
  function download(format: Format, title: string) {
    return <button disabled={locked || dirty || external || source?.stale || checkSource}
      title={source?.stale ? '请先重新同步金额' : undefined}
      onClick={() => run({action:'export',path,revision,format})}>{title}</button>
  }
  return <div className="ol-office ol-panel" aria-busy={busy} {...drop.handlers}>
    <style>{styles}</style>
    {drop.hint}
    <div className="ol-bar">
      <span className="ol-chip"><Mark sheet={isSheet} /></span>
      <div className="ol-name" title={path}>{shortName(path)}</div>
      <button disabled={locked || dirty || !state.canUndo || external}
        onClick={() => run({action:'undo',path,revision})}>撤销</button>
      {refresh}
    </div>
    <div className="ol-path">{path}{dirty ? ' · 尚未保存' : ''}</div>
    {!isSheet && source && <div className={source.stale ? 'ol-source ol-stale' : 'ol-source'}>
      <div className="ol-row">
        <Mark sheet size={15} />
        <span className="ol-grow ol-truncate" title={source.path}>来源表 · {shortName(source.path)}</span>
        {onOpen && <button disabled={busy || dirty} onClick={() => onOpen(source.path)}>打开来源表</button>}
      </div>
      {state.brief && <span>需求摘自「{shortName(state.brief.path)}」，同步仅更新报价区 {state.brief.range}。</span>}
      {source.stale ? <b role="alert">来源表已变动，请同步并确认后再导出。</b>
        : <span>已引用保存时的金额。改表后需确认同步，正文不会自动改写。</span>}
      {!source.stale && checkSource && dirty && <span role="status">处理当前修改后会重新核对来源表。</span>}
    </div>}
    {feedback}
    {pending && <Review pending={pending} isSheet={isSheet} busy={busy || external}
      decide={action => run({action,path,revision,id:pending.id})} />}
    {view.kind === 'sheet' ? <SheetEditor view={view} edits={edits} change={setEdits} locked={locked} />
      : <>
        <textarea aria-label="Markdown 文档" className="ol-edit" placeholder="写下正文，或用 - [ ] 添加待办"
          readOnly={locked} value={text ?? view.markdown}
          onChange={e => {
            const value = view.markdown.includes('\r\n') ? e.target.value.replace(/\n/g, '\r\n') : e.target.value
            setText(value === view.markdown ? undefined : value)
          }} />
        <Checklist markdown={text ?? view.markdown} locked={locked}
          update={value => setText(value === view.markdown ? undefined : value)} />
      </>}
    {dirty ? <div className="ol-bar ol-section">
      <button disabled={busy} onClick={clear}>放弃编辑</button>
      <button className="ol-primary ol-grow" disabled={locked || external} onClick={sendProposal}>预览修改</button>
    </div> : !pending && <div className="ol-bar ol-section">
      <span className="ol-muted ol-grow">{busy ? '处理中…' : '导出副本'}</span>
      {isSheet ? <>{download('csv','CSV 数值')}{download('xlsx','Excel')}</>
        : <>{download('md','Markdown')}{download('docx','Word')}</>}
    </div>}
    {session && onOpen && !pending && <CloudBox session={session} open={onOpen}
      draft={{path,revision,kind:view.kind}} disabled={locked||dirty||source?.stale||checkSource} />}
    {exported && !dirty && <div className="ol-note" role="status">已导出到工作区<br/>{exported}</div>}
  </div>
}
