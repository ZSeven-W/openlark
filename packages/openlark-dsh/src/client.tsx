import { useEffect, useRef } from 'react'
import { Mark, OfficePanel, refreshBus, shortName } from './client/panel.tsx'
import { styles } from './client/styles.ts'
import type { Recent, Reply, Request } from './types.ts'

import { Home, draftPath } from './client/home.tsx'
export { OfficePanel, draftPath }
export { pasteGrid, toOperations } from './client/sheet.tsx'
const ID = '@zseven-w/dsh-openlark'
const prefix = 'dsh-resource://openlark/session/'
const labels = {
  openlark_create: '新建原稿',
  openlark_read: '读取原稿',
  openlark_import: '导入副本',
  openlark_report: '引用表格生成文档',
  openlark_recent: '最近文件',
  openlark_propose: '修改建议',
  openlark_export: '导出副本',
}
type Open = (session: string, path: string) => void
type Dispatch = (session: string, request: Request) => Promise<Reply>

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

async function requestHost(session: string, request: Request | { action: 'recent' }) {
  const res = await fetch('api/openlark/request', {
    method: 'POST', mode: 'same-origin', redirect: 'error',
    headers: {'content-type': 'application/json'}, body: JSON.stringify({sessionId: session, request}),
  })
  if (!res.ok) throw new Error('无法连接 OpenLark，请检查 DSH 会话和插件版本。')
  return res.json()
}

async function importCopy(dispatch: Dispatch, session: string, file: File) {
  if (!file.size || file.size > 2 * 1024 * 1024) throw new Error('请选择不超过 2 MiB 的非空文件')
  const path = draftPath(file.name.replace(/\.(xlsx|docx)$/i, ''))
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = () => reject(new Error('无法读取所选文件'))
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.readAsDataURL(file)
  })
  return dispatch(session, {action:'import', path, name:file.name, data})
}

function Tab({useTabInfo, dispatch, open}: {
  useTabInfo: () => {tab: {contentId: string; visible: boolean}}; dispatch: Dispatch; open: Open
}) {
  const {tab} = useTabInfo()
  const target = parseAddress(tab.contentId)
  const shown = useRef(tab.visible)
  useEffect(() => {
    if (!shown.current && tab.visible) refreshBus.dispatchEvent(new Event(tab.contentId))
    shown.current = tab.visible
  }, [tab.visible, tab.contentId])
  if (!target) return <p>无法打开此 OpenLark 文件。</p>
  return <OfficePanel resource={tab.contentId} path={target.path} send={req => dispatch(target.session, req)}
    onOpen={path => open(target.session, path)}
    onImport={async file => {
      const reply = await importCopy(dispatch, target.session, file)
      if (!reply.ok) throw new Error(reply.error)
      open(target.session, reply.state.path)
    }} />
}

function Guide({guideSession, sessionId, dispatch, open}: {
  guideSession: string; sessionId?: string; dispatch: Dispatch; open: Open
}) {
  const session = guideSession || sessionId
  if (!session) return <p>请先打开一个 DSH 会话。</p>
  return <Home key={session} session={session} open={open} send={r => dispatch(session, r)}
    importFile={file => importCopy(dispatch, session, file)}
    loadRecent={async (): Promise<Recent[]> => {
      const res = await requestHost(session, {action:'recent'})
      if (!res.ok || !Array.isArray(res.files)) throw new Error(res.error || '无法加载最近文件')
      return res.files
    }} />
}

function ToolCard({phase, block, sessionId, toolName, open}: {
  phase: string; block: any; sessionId: string; toolName: keyof typeof labels; open: Open
}) {
  const last = useRef(phase)
  const result = phase === 'result'
  const failed = result && block?.isError === true
  const state = block?.meta?.state ?? block?.result?.state
  const candidate = state?.path ?? block?.meta?.path ?? block?.input?.path ?? block?.result?.path
  const path = result && !failed && toolName !== 'openlark_recent' && typeof candidate === 'string' ? candidate : ''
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
      const reply = await requestHost(session, request)
      if (reply?.ok === true && reply.state?.view && reply.state.path === request.path) {
        refreshBus.dispatchEvent(new Event('openlark:recent'))
        if (reply.state.view.kind === 'sheet' && (request.action === 'apply' || request.action === 'undo'))
          refreshBus.dispatchEvent(new Event('openlark:sheet-saved'))
        return reply
      }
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
    name: tabSlot, key: ID, inject: () => ({dispatch, open}),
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
