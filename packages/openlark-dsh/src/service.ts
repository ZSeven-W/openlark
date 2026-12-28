import { createHash, randomUUID } from 'node:crypto'
import { Workspace, filename, checkedSource, type Files, type Policy } from './storage.js'
import type { Draft, Reply, Request, State, Proposal, Source, Recent, CheckResult, Constraint, Receipt } from './types.js'

import { checkedBrief, quoteTable, quoteText, syncQuote, linkedTable } from './quote.js'
import { activity, exclusive, remember } from './handoff.js'
import { Recents } from './recents.js'

// scripts/build.mjs emits the WASM-initializing runtime as dist/engine.js.
const runtime = () => import('./engine.js') as Promise<typeof import('./runtime.js')>

interface Pending {
  source?: Source
  proposal: Proposal
  revision: string
  next: Draft
  expires: number
}
export interface Scope {
  session: string
  policy: Policy
  fs: Files
  signal?: AbortSignal
}

/** Save decisions are serialized per file, including across two sessions in the same workspace. */
export class Office {
  readonly recents = new Recents()

  async recent(scope: Scope): Promise<Recent[]> {
    const workspace = new Workspace(scope.fs, scope.policy, scope.signal)
    const list = this.recents.list(scope.policy, scope.session)
    for (const {path,kind,at,sourcePath} of await activity(scope.policy)) {
      const existing=list.find(r=>r.path===path)
      if (!existing || existing.at<at) {
        if (existing) list.splice(list.indexOf(existing),1)
        list.push({path,kind,at,current:existing?.current??false,...(sourcePath?{sourcePath}:{})})
      }
    }
    list.sort((a,b)=>b.at-a.at)
    const present = await Promise.all(list.map(row => workspace.exists(row.path).catch(() => false)))
    return list.filter((_, i) => present[i]).slice(0,24)
  }

  // A reference always names a saved sheet, never a pending edit or a caller-supplied table.
  private async sourceValues(ws: Workspace, source: Source, path: string, constraints?: Constraint[]) {
    const ref = checkedSource(source)
    if (ref.path === path) throw new Error('文档不能引用自身')
    const sheet = await ws.load(ref.path)
    if (sheet.revision !== ref.revision) throw new Error('来源表已变动，请用 openlark_read 重新读取并更新建议')
    const { render, checkSource } = await runtime()
    const view = render(sheet.draft)
    if (view.kind !== 'sheet') throw new Error('来源须为已保存的表格')
    const fill = (markdown: string) => markdown.replace(/\{\{([A-Z])([1-9]\d{0,2})\}\}/g, (_, col, row) => {
      const value = view.display[Number(row) - 1]?.[col.charCodeAt(0) - 65]
      if (value === undefined || value === '') throw new Error('来源表中没有可引用的值 ' + col + row)
      return value
    })
    return { fill, view, review: constraints === undefined ? undefined : checkSource(sheet.draft, constraints) }
  }

  private proposals = new Map<string, Pending>()
  private decisions=new Map<string,{revision:string;decision:NonNullable<State['decision']>}>()
  lastDecision(scope:Scope,path:string) {
    return this.decisions.get(JSON.stringify([scope.policy.workspaceRoot,scope.session,path]))
  }
  private locks = new Map<string, Promise<void>>()

  async run(scope: Scope, request: Request, access: 'user'|'model'|'inspect' = 'user'): Promise<Reply> {
    try {
      if (!scope.session || !request || typeof request !== 'object') throw new Error('无效的会话或请求')
      const path = filename(request.path)
      const workspace = new Workspace(scope.fs, scope.policy, scope.signal)
      const key = JSON.stringify([scope.policy.workspaceRoot, path])
      const last = this.locks.get(key)
      let release!: () => void
      const gate = new Promise<void>((resolve) => {
        release = resolve
      })
      this.locks.set(key, gate)
      try {
        if (last) await last
        scope.signal?.throwIfAborted()
        const action=request.action
        const execute=async ():Promise<Reply>=>{
          const decisionKey=JSON.stringify([scope.policy.workspaceRoot,scope.session,path])
          let receipt: Receipt | undefined
          const state = await this.dispatch(workspace, JSON.stringify([key, scope.session]), request, value => { receipt = value }, access==='model')
          if (request.action === 'read') {
            const row=(await activity(scope.policy)).find(r=>r.path===path)
            const current=this.decisions.get(decisionKey)
            const decision=row?.revision===state.revision ? row.decision :
              current?.revision===state.revision ? current.decision : undefined
            if (decision && !state.pending) state.decision=decision
            const last = row?.exported ?? this.recents.receipt(scope.policy, path)
            if (last) state.lastExport = {
              name: last.name, matchesDraft: last.revision === state.revision, file: await workspace.exportStatus(last),
            }
          }
          if (action!=='read' && action!=='propose') {
            const decision=action==='apply'?'applied':action==='discard'?'discarded':action==='undo'?'undone':undefined
            if (decision) {
              state.decision=decision
              this.decisions.delete(decisionKey)
              this.decisions.set(decisionKey,{revision:state.revision,decision})
              if (this.decisions.size>64) this.decisions.delete(this.decisions.keys().next().value!)
            }
            await remember(scope.policy,state,{...(decision?{decision}:{}),...(receipt?{exported:receipt}:{})}).catch(()=>{})
          }
          if (access!=='inspect' || request.action !== 'read') await this.recents.touch(scope.policy, scope.session, state, receipt)
          return { ok: true, state }
        }
        return await (action==='read'||action==='propose'?execute():exclusive(scope.policy,execute))
      } finally {
        release()
        if (this.locks.get(key) === gate) this.locks.delete(key)
      }
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      const root = scope.policy?.workspaceRoot
      const detail = root ? message.replaceAll(root, '工作区') : message
      return { ok: false, error: detail.slice(0, 500) }
    }
  }

  private async dispatch(ws: Workspace, key: string, r: Request, record: (receipt: Receipt) => void, fromModel: boolean): Promise<State> {
    const { normalizeDraft, render, preview, exportFile, importOffice } = await runtime()
    const { path } = r
    const now = Date.now()
    for (const [k, p] of this.proposals) if (p.expires <= now) this.proposals.delete(k)
    if (r.action === 'create' || r.action === 'import') {
      if (await ws.exists(path)) throw new Error('同名草稿已存在，请打开已有文件或换个文件名')
      let draft: Draft
      let source: Source | undefined
      const brief = r.action === 'create' && r.brief ? checkedBrief(r.brief) : undefined
      if (brief && (r.action !== 'create' || !r.source)) throw new Error('需求方案必须同时提供来源表格')
      if (r.action === 'import') {
        if (typeof r.data !== 'string' || r.data.length > 2796204 || !/^[a-zA-Z0-9+/]+={0,2}$/.test(r.data))
          throw new Error('文件为空、过大或编码无效')
        draft = await importOffice(r.name, Buffer.from(r.data, 'base64'))
      } else {
        draft = normalizeDraft(r.draft)
        if (r.source !== undefined) {
          if (draft.kind !== 'doc') throw new Error('仅文档可引用来源表')
          source = checkedSource(r.source)
          const { fill, view } = await this.sourceValues(ws, source, path)
          let markdown: string
          if (brief) {
            const doc = await ws.load(brief.path)
            if (doc.revision !== brief.revision || doc.draft.kind !== 'doc')
              throw new Error('需求版本已变化或类型不符，请重新读取需求文档')
            markdown = quoteText(doc.draft.markdown, brief, quoteTable(view, brief))
          } else {
            markdown = fill(draft.markdown)
          }
          draft = normalizeDraft({ kind: 'doc', markdown })
        }
      }
      const revision = await ws.save(path, draft, undefined, false, source, brief)
      this.proposals.delete(key)
      return { path, revision, canUndo: false, view: render(draft),
        ...(brief ? { brief } : {}),
        ...(source ? { source: { ...source, stale: false } } : {}) }
    }
    const saved = await ws.load(path)
    saved.draft = normalizeDraft(saved.draft)
    const { draft, revision } = saved
    if (this.proposals.get(key)?.revision !== revision) this.proposals.delete(key)
    if (r.action !== 'read' && revision !== r.revision) throw new Error('原稿已修改，请刷新后重新预览')
    const pending = this.proposals.get(key)
    const state: State = { path, revision, canUndo: !!saved.previous, view: render(draft) }
    if (saved.brief) state.brief = checkedBrief(saved.brief)
    let link = saved.source
    const stale = async (source: Source) => {
      try { return (await ws.load(source.path)).revision !== source.revision }
      catch { return true }
    }
    switch (r.action) {
      case 'read':
        break
      case 'propose': {
        if (pending && r.unlessPending) throw new Error('已有待确认建议，请先处理后再同步')
        const source = r.source === undefined ? undefined : checkedSource(r.source)
        let operations = r.operations
        let review: { checks: CheckResult[]; warnings: string[]; blocked: boolean } | undefined
        if (source) {
          if (draft.kind !== 'doc') throw new Error('仅文档可引用来源表')
          if (link && link.path !== source.path) throw new Error('不能直接更换文档的来源表')
          const linked = await this.sourceValues(ws, source, path, r.constraints)
          const { fill } = linked
          review = linked.review
          if (state.brief && source.revision !== link?.revision) {
            // Scope is an excerpt, independent of price updates. Free-form edits
            // can be proposed separately with an explicit, visible diff.
            operations = syncQuote(draft.markdown, quoteTable(linked.view, state.brief))
          } else {
            operations = operations.map(op => op.op === 'replaceMarkdown' ? { ...op, markdown: fill(op.markdown) }
              : 'text' in op ? { ...op, text: fill(op.text) } : op)
          }
        }
        const result = preview(draft, operations, source ? undefined : r.constraints)
        const { next, changes } = result
        if (fromModel && state.brief && draft.kind==='doc' && next.kind==='doc' &&
            (!source || source.revision===link?.revision)) {
          const table=linkedTable(draft.markdown)
          if (!table || table!==linkedTable(next.markdown))
            throw new Error('保留「报价明细」标题和表格原文。金额请改来源表后同步，正文仅改用户指定的段落。')
        }
        const { checks, warnings, blocked } = review ?? result
        if (source && source.revision !== link?.revision)
          changes.push({ target: '来源版本', before: link ? '此前保存的表格版本' : '', after: '同步到「' + source.path.replace(/\.openlark\.json$/, '') + '」当前版本' })
        const check = r.budget && draft.kind==='sheet' ? checks.find(c=>c.a1===r.budget?.a1) : undefined
        const budget = r.budget && Number.isFinite(r.budget.limit) && r.budget.limit>0 && typeof check?.actual==='number'
          ? {limit:r.budget.limit,actual:check.actual} : undefined
        const proposal = { id: randomUUID(), stamp:randomUUID(), changes, checks, warnings, blocked, ...(budget?{budget}:{}) }
        if (this.proposals.size >= 32 && !pending) throw new Error('待确认建议过多，请先处理已有建议')
        this.proposals.set(key, { proposal, revision, next, source, expires: now + 30 * 60_000 })
        break
      }
      case 'apply':
      case 'discard': {
        if (!pending || pending.proposal.id !== r.id) throw new Error('建议已失效，请重新预览')
        if (r.action === 'apply') {
          if (pending.proposal.blocked || !pending.proposal.changes.length)
            throw new Error('无法应用未通过检查或没有变化的建议')
          if (pending.source) {
            await this.sourceValues(ws, pending.source, path)
            link = pending.source
          }
          state.view = render(pending.next)
          state.revision = await ws.save(path, pending.next, saved, false, link)
          state.canUndo = true
        }
        this.proposals.delete(key)
        break
      }
      case 'undo': {
        if (!saved.previous) throw new Error('没有可撤销的修改')
        const previous = normalizeDraft(saved.previous)
        if (previous.kind !== draft.kind) throw new Error('草稿版本类型不一致')
        link = saved.previousSource
        state.view = render(previous)
        state.revision = await ws.save(path, previous, saved, true)
        state.canUndo = false
        this.proposals.delete(key)
        break
      }
      case 'export': {
        if (!['md', 'docx', 'xlsx', 'csv'].includes(r.format)) throw new Error('不支持的导出格式')
        if (link && await stale(link)) throw new Error('来源表有更新或已移除，请核对并同步文档后再导出')
        const bytes = await exportFile(draft, r.format)
        state.exported = await ws.export(path, r.format, bytes, r.output)
        record({ name: state.exported, revision, digest: createHash('sha256').update(bytes).digest('hex') })
        break
      }
      default:
        throw new Error('未知操作')
    }
    if (link) state.source = { ...link, stale: await stale(link) }
    const current = this.proposals.get(key)
    if (current) state.pending = current.proposal
    return state
  }
}
