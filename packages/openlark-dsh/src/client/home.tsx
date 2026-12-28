import { CloudBox } from './cloud.tsx'
import { useEffect, useRef, useState } from 'react'
import { Mark, refreshBus, shortName, useOfficeDrop, type Send } from './panel.tsx'
import { styles } from './styles.ts'
import type { Draft, Recent, Reply } from '../types.ts'

type Props = {
  session: string
  send: Send
  open: (session: string, path: string) => void
  loadRecent: () => Promise<Recent[]>
  importFile: (file: File) => Promise<Reply>
}

export function draftPath(input: string) {
  const name = input.trim().replace(/\.openlark\.json$/i, '')
  if (!name || /^[.]/u.test(name) || /[\\/:\u0000-\u001f]/u.test(name))
    throw new Error('请填写工作区根目录里的文件名，不要带文件夹路径。')
  return name + '.openlark.json'
}

function when(at: number) {
  const date = new Date(at)
  const now = new Date()
  if (!Number.isFinite(date.getTime())) return ''
  if (date.toDateString() === now.toDateString())
    return date.toLocaleTimeString('zh-CN', {hour: '2-digit', minute: '2-digit', hour12: false})
  const prefix = date.getFullYear() === now.getFullYear() ? '' : date.getFullYear() + '/'
  return prefix + (date.getMonth() + 1) + '/' + date.getDate()
}

function RecentFiles({session, open, loadRecent, busy}: Pick<Props, 'session' | 'open' | 'loadRecent'> & {busy: boolean}) {
  const [items, setItems] = useState<Recent[]>([])
  const [error, setError] = useState('')
  const [loading, setLoading] = useState(true)
  const seq = useRef(0)
  const latest = useRef(loadRecent)
  latest.current = loadRecent
  async function reload() {
    const turn = ++seq.current
    setLoading(true)
    setError('')
    try {
      const entries = await latest.current()
      if (turn === seq.current) setItems([...entries].sort((a,b) => b.at - a.at))
    } catch (e) {
      if (turn === seq.current) setError(e instanceof Error ? e.message : String(e))
    } finally {
      if (turn === seq.current) setLoading(false)
    }
  }
  useEffect(() => {
    setItems([])
    void reload()
    refreshBus.addEventListener('openlark:recent', reload)
    return () => {
      seq.current++
      refreshBus.removeEventListener('openlark:recent', reload)
    }
  }, [session])
  return <section className="ol-section" aria-label="最近文件" aria-busy={loading}>
    <div className="ol-row">
      <b className="ol-grow">最近文件</b>
      <button className="ol-refresh" onClick={reload} disabled={loading}>刷新</button>
    </div>
    <small className="ol-muted">跨端续做时，在 DSH 打开 ~/OpenLark 工作区，再刷新最近文件。</small>
    {error && <div role="alert" className="ol-error">{error}</div>}
    {!items.length && !error && <div className="ol-muted">{loading ? '正在读取…' : '打开过的表格和文档会显示在这里。'}</div>}
    {[true, false].map(current => {
      const group = items.filter(item => item.current === current)
      const title = current ? '当前会话' : '工作区其他会话'
      return group.length ? <div key={title} className="ol-group" role="group" aria-label={title}>
        <div className="ol-muted">{title}</div>
        {group.map(item => <button key={item.path} className="ol-file ol-row"
          disabled={busy} title={item.path} onClick={() => open(session, item.path)}>
          <span className="ol-chip"><Mark sheet={item.kind === 'sheet'} /></span>
          <span className="ol-grow">
            <span className="ol-truncate">{shortName(item.path)}</span>
            {item.sourcePath && <span className="ol-muted ol-truncate">来自 {shortName(item.sourcePath)}</span>}
          </span>
          <span className="ol-muted">{when(item.at)}</span>
        </button>)}
      </div> : null
    })}
  </section>
}

export function Home({session, send, open, loadRecent, importFile}: Props) {
  const [name, setName] = useState('')
  const [error, setError] = useState('')
  const [progress, setProgress] = useState('')
  const picker = useRef<HTMLInputElement>(null)
  const busy = !!progress
  async function start(kind: Draft['kind'] | 'open' | File) {
    setError('')
    setProgress(typeof kind === 'string' ? '正在打开…' : '正在导入可编辑副本…')
    try {
      let reply: Reply
      if (typeof kind !== 'string') reply = await importFile(kind)
      else {
        const path = draftPath(name)
        const draft: Draft = kind === 'sheet' ? {kind, rows:[[null]]}
          : {kind:'doc', markdown:'# ' + shortName(path) + '\n\n'}
        reply = await send(kind === 'open' ? {action:'read', path} : {action:'create', path, draft})
      }
      if (reply.ok) open(session, reply.state.path)
      else setError(reply.error)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally { setProgress('') }
  }
  const drop = useOfficeDrop(start, progress, setError)
  return <div className="ol-office ol-panel" aria-busy={busy} {...drop.handlers}>
    <style>{styles}</style>
    {drop.hint}
    <div className="ol-row"><b className="ol-name">OpenLark</b><span className="ol-muted">工作区</span></div>
    <CloudBox home session={session} disabled={busy} open={p=>{refreshBus.dispatchEvent(new Event('openlark:recent'));open(session,p)}} />
    <section className="ol-import" aria-label="导入 Office 文件">
      <div className="ol-row">
        <span className="ol-chip"><Mark sheet size={21} /></span>
        <span className="ol-chip"><Mark size={21} /></span>
      </div>
      <b>拖入 Excel 或 Word 文件</b>
      <span className="ol-muted">一次一个 .xlsx 或 .docx，最大 2 MiB</span>
      <input ref={picker} type="file" accept=".xlsx,.docx" hidden disabled={busy} onChange={event => {
        const input = event.currentTarget
        if (input.files?.length) drop.accept(input.files)
        input.value = ''
      }} />
      <button className="ol-primary" disabled={busy} onClick={() => picker.current?.click()}>选择文件</button>
      <span>生成可编辑副本，不覆盖同名文件。</span>
    </section>
    {progress && <div role="status" className="ol-note">{progress}</div>}
    {error && <div role="alert" className="ol-error">{error}</div>}
    <div className="ol-create">
      <div className="ol-row"><b>新建或打开</b><span className="ol-muted">自动补齐 .openlark.json</span></div>
      <input aria-label="工作区文件名" placeholder="输入文件名，例如「样品报价」" value={name} disabled={busy}
        onChange={e => setName(e.target.value)} />
      <div className="ol-bar">
        <button className="ol-grow" disabled={busy} onClick={() => start('sheet')}>新建表格</button>
        <button className="ol-grow" disabled={busy} onClick={() => start('doc')}>新建文档</button>
        <button disabled={busy} onClick={() => start('open')}>打开</button>
      </div>
    </div>
    <RecentFiles key={session} session={session} open={open} loadRecent={loadRecent} busy={busy} />
  </div>
}
