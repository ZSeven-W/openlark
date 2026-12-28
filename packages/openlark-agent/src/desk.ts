import { randomBytes } from 'node:crypto'
import { Office } from '../../openlark-dsh/src/service.js'
import { Cloud } from '../../openlark-dsh/src/cloud.js'
import type { CloudCommand, Request, State } from '../../openlark-dsh/src/types.js'
import { filename } from '../../openlark-dsh/src/storage.js'
import { local } from './local.js'
import { inlineCards } from './inline.js'
import type { Call } from './tools.js'

type Panel = {
  applied?: 'apply' | 'discard'
  interactive?: boolean
  file?: string
  transfers?: Set<string>
  intent: 'preview' | 'login' | 'logout' | 'save' | 'open'
  items: State[]
}
function check(value: unknown, message: string): asserts value {
  if (!value) throw Error(message)
}
function array(text: unknown) {
  if (typeof text === 'string') {
    try {
      const v = JSON.parse(text)
      if (Array.isArray(v)) return v
    } catch {}
  }
  throw Error('需要有效的 JSON 数组字符串')
}
function publicState(s: State) {
  const p = s.pending
  return {
    ...s,
    pending: p && { changes: p.changes, checks: p.checks, warnings: p.warnings, blocked: p.blocked },
  }
}

export async function desk(show: (p: Panel) => Promise<string>) {
  const { scope, list, input } = await local()
  const office = new Office()
  const cloud = new Cloud(office, globalThis.fetch, 'OpenLark Agent')
  const tab = randomBytes(24).toString('hex')
  let opened: string[] = []
  let accountKey:string|undefined
  async function remote(cmd: CloudCommand) {
    const res = await cloud.run(scope, { ...cmd, tab, action: 'cloud' })
    if (!res.ok) {
      if (res.reset) opened=[]
      throw Error(res.error)
    }
    if (cmd.op==='status' || (cmd.op==='poll' && res.account)) {
      if (accountKey!==res.account?.key) opened=[]
      accountKey=res.account?.key
    }
    return res
  }
  await remote({ op: 'observe' })
  async function run(req: Request) {
    const res = await office.run(scope, req, 'model')
    if (!res.ok) throw Error(res.error)
    return res.state
  }
  const read = (path: string) => run({ action: 'read', path: filename(path) })
  const cards = inlineCards(run,remote,paths=>{opened=paths},async s=>{
    const record=cloud.plan(scope,s.path)
    return record?.uncertain===s.revision?'uncertain':record?.saved?.revision===s.revision?'saved':undefined
  })
  async function call({ name, arguments: a, inline }: Call) {
    function file(action:'import'|'create'|'export'|'report',s:State) {
      return {...publicState(s),...(inline?{card:cards.issue(s.pending?'propose':action,[s])}:{})}
    }
    if (name === 'openlark_cloud') {
      const intent = a.action
      const status=await remote({op:'status'})
      const summary = { ...(await cloud.summary(scope)), opened,
        ...(status.account?{remembered:!!status.account.remembered}:{}) }
      if (intent === 'status') return {...summary,...(inline?{card:cards.issue('status',[])}:{})}
      check(['login', 'logout', 'open', 'save'].includes(intent), '未知的云端操作')
      const items: State[] = []
      if (intent === 'save') {
        check(Array.isArray(a.paths) && a.paths.length > 0 && a.paths.length <= 10, '请选择 1 至 10 份草稿')
        for (const path of new Set<string>(a.paths)) {
          const state = await read(path)
          check(!state.pending && !state.source?.stale, '请先确认修改或同步来源表格，再保存到云端')
          items.push(state)
        }
      }
      if (inline) return {...summary,requested:intent,reviewMode:'inline',filesToSave:items.map(s=>s.path),card:cards.issue(intent,items)}
      const panel = await show({ intent, items })
      return { ...summary, panel, requested: intent, filesToSave: items.map((s) => s.path) }
    }
    if (name === 'openlark_files' && a.action === 'list') {
      const recent=await office.recent(scope)
      return {folder:'~/OpenLark',files:await list(),recent:recent.slice(0,8).map(r=>r.path)}
    }
    if (name === 'openlark_files' && a.action === 'import') {
      const name = a.name ?? a.path
      check(
        typeof name === 'string' && /\.(docx|xlsx)$/i.test(name),
        '请用 action=import 和 name=原文件.xlsx 或 .docx，path 可省略',
      )
      const path = filename(
        !a.path || a.path === name ? name.replace(/\.(docx|xlsx)$/i, '.openlark.json') : a.path,
      )
      return file('import',await run({ action: 'import', path, name, data: await input(name) }))
    }
    const path = filename(a.path)
    const revision = a.revision
    const source =
      a.source_path || a.source_revision
        ? { path: filename(a.source_path), revision: a.source_revision }
        : undefined
    if (name === 'openlark_files') {
      if (inline && a.action === 'show') return file('report',await read(path))
      if (a.action === 'read') return publicState(await read(path))
      if (a.action === 'export') {
        check(!(await read(path)).pending, '请先处理待确认的修改')
        return file('export',await run({ action: 'export', path, revision, format: a.format, output: a.name }))
      }
    } else if (name === 'openlark_create') {
      check((typeof a.markdown === 'string') !== (typeof a.rows_json === 'string'), '请选择表格或文档')
      return file('create',
        await run({
          action: 'create',
          path,
          source,
          draft:
            typeof a.markdown === 'string'
              ? { kind: 'doc', markdown: a.markdown }
              : { kind: 'sheet', rows: array(a.rows_json) },
        }),
      )
    } else if (name === 'openlark_preview') {
      const s =
        a.edits_json === undefined
          ? await read(path)
          : await run({
              action: 'propose',
              path,
              revision,
              operations: array(a.edits_json),
              constraints: a.checks_json === undefined ? undefined : array(a.checks_json),
              source,
              unlessPending: true,
              budget:typeof a.budget_limit==='number' && typeof a.budget_cell==='string'?{a1:a.budget_cell,limit:a.budget_limit}:undefined,
            })
      check(s.pending && s.revision === revision, '没有此版本的待确认修改，请重新读取')
      if(inline) return {...publicState(s),reviewMode:'inline',card:cards.issue('propose',[s])}
      return {
        ...publicState(s),
        panel: await show({ intent: 'preview', items: [s], interactive: a.review === 'panel' }),
        ticket: s.pending.id,
      }
    }
    throw Error('不支持该操作')
  }
  // The stdio bridge supplies the private proposal id only after a native
  // client response. A model tool call has no approval operation.
  async function native(path: string, revision: string, id: string) {
    const state = await run({ action: 'apply', path: filename(path), revision, id })
    return { ...publicState(state), confirmed: true }
  }
  // Same confirmation URL might be open twice. Do not replay a transfer,
  // even if the first request had an uncertain outcome.
  function claim(panel: Panel, id: string) {
    const transfers = (panel.transfers ??= new Set())
    check(!transfers.has(id), '该操作已提交，请先核对结果。如需重试，请重新打开面板。')
    transfers.add(id)
  }
  // Never forward model-supplied requests to this owner-only handler.
  async function review(panel: Panel, req: any) {
    const { items, intent } = panel
    const { op, key } = req
    if (op === 'init') {
      const account = intent === 'preview' ? undefined : (await remote({ op: 'status' })).account
      return { intent, items: items.map(publicState), account, applied: panel.applied }
    }
    if (intent === 'preview') {
      const { path, revision, pending } = items[0]
      check(pending && (op === 'apply' || op === 'discard'), '请选择确认或放弃')
      if (panel.applied === op) return { saved: path, alreadyHandled: true }
      check(!panel.applied, '这份建议已在其他窗口处理，请重新核对当前版本')
      await run({ action: op, path, revision, id: pending.id })
      panel.applied = op
      return { saved: path }
    }
    if (op === 'login') return remote({ op, region: req.region })
    if (op === 'poll' || op === 'cancel') return remote({ op })
    if (op === 'quota') return remote({ op, key })
    if (intent === 'logout' && op === 'logout') {
      const result = await remote({ op, key })
      opened = []
      return result
    }
    if (intent === 'save' && op === 'save') {
      const s = items.find((s) => s.path === req.path)
      check(s, '请重新选择要保存的文件')
      claim(panel, s.path)
      return remote({ op, key, path: s.path, revision: s.revision, native: false })
    }
    if (intent === 'open') {
      if (op === 'list') return remote({ op, key })
      if (op === 'open') {
        check(
          Array.isArray(req.ids) && req.ids.length > 0 && req.ids.length <= 10,
          '每次可打开 1 至 10 份文件',
        )
        claim(panel, 'open')
        const results = []
        opened = []
        for (const id of new Set<string>(req.ids)) {
          try {
            const { opened: path } = await remote({ op, key, id })
            if (path) opened.push(path)
            results.push({ id, path })
          } catch (e: any) {
            results.push({ id, error: e.message })
          }
        }
        return { results }
      }
    }
    throw Error('请从对话重新打开该操作')
  }
  return { call, review, native, interact:cards.interact, close: () => cloud.sweep(true) }
}
export type { Panel }
