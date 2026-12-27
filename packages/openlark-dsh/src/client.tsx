import { useEffect, useRef, useState } from 'react'
import { Mark, OfficePanel, refreshBus, shortName, type Send } from './client/panel.tsx'
import { styles } from './client/styles.ts'
import type { Draft, Reply, Request } from './types.ts'

export { OfficePanel }
export { pasteGrid, toOperations } from './client/sheet.tsx'
const ID = '@zseven-w/dsh-openlark'
const prefix = 'dsh-resource://openlark/session/'
const labels = {
  openlark_create: '新建原稿',
  openlark_read: '读取原稿',
  openlark_propose: '修改建议',
  openlark_export: '导出副本',
}
type Open = (session: string, path: string) => void
type Dispatch = (session: string, request: Request) => Promise<Reply>

export function draftPath(input: string) {
  const name = input.trim().replace(/\.openlark\.json$/i, '')
  if (!name || /^[.]/u.test(name) || /[\\/:\u0000-\u001f]/u.test(name))
    throw new Error('请填写工作区根目录里的文件名，不要带文件夹路径。')
  return name + '.openlark.json'
}

export function address(session: string, path: string) {
  return prefix + encodeURIComponent(session) + '/' + encodeURIComponent(path)
}

export function parseAddress(value: string) {
  if (!value?.startsWith(prefix)) return
  const keys = value.slice(prefix.length).split('/')
  if (keys.length !== 2 || !keys[0] || !keys[1]) return
  try {
    const session = decodeURIComponent(keys[0]), path = decodeURIComponent(keys[1])
    if (draftPath(path) === path) return {session, path}
  } catch { /* Ignore resources that do not belong to this plugin. */ }
}

function Home({session, send, open}: {session: string; send: Send; open: Open}) {
  const [name, setName] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function start(kind: Draft['kind'] | 'open') {
    setError('')
    setBusy(true)
    try {
      const path = draftPath(name)
      const draft: Draft = kind === 'sheet' ? {kind, rows:[[null]]}
        : {kind:'doc', markdown:'# ' + shortName(path) + '\n\n'}
      const reply = await send(kind === 'open' ? {action:'read', path} : {action:'create', path, draft})
      if (reply.ok) open(session, reply.state.path)
      else setError(reply.error)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally { setBusy(false) }
  }
  return <div className="ol-office ol-panel">
    <style>{styles}</style>
    <div className="ol-bar"><span className="ol-chip"><Mark /></span><b>OpenLark</b></div>
    <div className="ol-card">
      <b>工作区文件名</b>
      <input aria-label="工作区文件名" placeholder="例如，网站报价" value={name} disabled={busy}
        onChange={e => setName(e.target.value)} />
      <div className="ol-path">保存在当前工作区，自动补齐 .openlark.json</div>
      <div className="ol-bar">
        <button className="ol-grow ol-primary" disabled={busy} onClick={() => start('sheet')}>新建表格</button>
        <button className="ol-grow" disabled={busy} onClick={() => start('doc')}>新建文档</button>
        <button disabled={busy} onClick={() => start('open')}>打开</button>
      </div>
      {error && <div className="ol-error" role="alert">{error}</div>}
    </div>
    <div className="ol-muted">也可以直接对 DSH 说</div>
    <div className="ol-note">用 OpenLark 做一张三万元的网站报价表，用公式计算总价。</div>
    <div className="ol-note">将这次讨论整理成 OpenLark 会议纪要，列出待办事项。</div>
  </div>
}

function Tab({useTabInfo, dispatch}: {useTabInfo: () => {tab: {contentId: string}}; dispatch: Dispatch}) {
  const {tab} = useTabInfo()
  const target = parseAddress(tab.contentId)
  if (!target) return <p>无法打开此 OpenLark 文件。</p>
  return <OfficePanel resource={tab.contentId} path={target.path} send={req => dispatch(target.session, req)} />
}

function Guide({guideSession, sessionId, dispatch, open}: {
  guideSession: string; sessionId?: string; dispatch: Dispatch; open: Open
}) {
  const session = guideSession || sessionId
  if (!session) return <p>请先打开一个 DSH 会话。</p>
  return <Home key={session} session={session} open={open} send={r => dispatch(session, r)} />
}

function ToolCard({phase, block, sessionId, toolName, open}: {
  phase: string; block: any; sessionId: string; toolName: keyof typeof labels; open: Open
}) {
  const last = useRef(phase)
  const result = phase === 'result'
  const failed = result && block?.isError === true
  const state = block?.meta?.state ?? block?.result?.state
  const candidate = state?.path ?? block?.meta?.path ?? block?.input?.path ?? block?.result?.path
  const path = result && !failed && typeof candidate === 'string' ? candidate : ''
  useEffect(() => {
    // History replay must not open the editor or replace a user's in-flight edits.
    const completed = last.current !== 'result' && phase === 'result'
    last.current = phase
    if (completed && sessionId && path) {
      refreshBus.dispatchEvent(new Event(address(sessionId, path)))
      if (toolName !== 'openlark_read') open(sessionId, path)
    }
  }, [phase, sessionId, path, open, toolName])
  const detail = failed ? block.content?.find?.((item: any) => item.type === 'text')?.text : ''
  const output = state?.exported ?? block?.meta?.exported
  return <div className="ol-office" data-tool={toolName}>
    <style>{styles}</style>
    <div className="ol-row">
      <span className="ol-chip"><Mark sheet={state?.view?.kind === 'sheet' || block?.meta?.kind === 'sheet'} /></span>
      <div className="ol-grow">
        <b>{path ? shortName(path) : 'OpenLark'}</b>
        <div className="ol-muted">{labels[toolName]}{failed ? '失败' : !result ? '…' : ''}
          {typeof output === 'string' && ' · ' + output}</div>
      </div>
      {path && sessionId && <button onClick={() => open(sessionId, path)}>打开</button>}
    </div>
    {failed && <div className="ol-error">{String(detail || '操作未完成').slice(0, 240)}</div>}
  </div>
}

export const inject = ['slots', 'sidebarRight', 'sidebarRightTabs']
export function apply(ctx: any): void {
  const open: Open = (session, path) => ctx.sidebarRight.openResource(address(session, path))
  const dispatch: Dispatch = async (session, request) => {
    try {
      const res = await fetch('api/openlark/request', {
        method: 'POST', mode: 'same-origin', redirect: 'error',
        headers: {'content-type': 'application/json'}, body: JSON.stringify({sessionId: session, request}),
      })
      if (!res.ok) return {ok:false, error: '无法连接 OpenLark，请检查 DSH 会话和插件版本。'}
      const reply = await res.json()
      if (reply?.ok === true && reply.state?.view && reply.state.path === request.path) return reply
      return {ok:false, error: reply?.error || '工作区返回了无效的原稿'}
    } catch { return {ok:false, error: 'OpenLark 连接中断，请刷新并检查原稿状态。'} }
  }
  // Suppress raw command payloads on replay of older sessions.
  ctx.slots.inject('conversation.chat.commandview', () => ctx.slots.register({
    name: 'conversation.chat.commandview', key: 'openlark',
  }, () => null))
  const tabSlot = 'sidebar.right.pane.tab'
  ctx.effect(() => ctx.sidebarRightTabs.register({
    id: ID, kind: 'openlark', keepMounted: true, patterns: ['dsh-resource://openlark/**'], priority:'extension',
    canOpen: (value: string) => !!parseAddress(value),
    title: (value: string) => shortName(parseAddress(value)?.path ?? 'OpenLark'),
  }), 'openlark: file tab')
  ctx.effect(() => ctx.slots.inject(tabSlot, () => ctx.slots.register({
    name: tabSlot, key: ID, inject: () => ({dispatch}),
  }, Tab)), 'openlark: file editor')

  ctx.effect(() => ctx.sidebarRightTabs.register({
    id: ID + '/home', kind: 'openlark-home', title: () => 'OpenLark',
    guide: [{id: 'home', order: 61, title: () => 'OpenLark', description: () => '新建或打开表格与文档', icon: Mark}],
  }), 'openlark: guide')
  ctx.effect(() => ctx.slots.inject(tabSlot, () => ctx.slots.register({
    name: tabSlot, key: ID + '/home',
    inject: (sid: unknown) => ({dispatch, open, guideSession: typeof sid === 'string' ? sid : ''}),
  }, Guide)), 'openlark: home')
  for (const tool of Object.keys(labels)) {
    ctx.slots.inject('tool.call.toolview', () => ctx.slots.register({
      name: 'tool.call.toolview', key: tool, inject: () => ({open}),
    }, ToolCard))
  }
}
