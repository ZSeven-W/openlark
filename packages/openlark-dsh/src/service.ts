import { randomUUID } from 'node:crypto'
import { Workspace, filename, type Files, type Policy } from './storage.js'
import type { Draft, Reply, Request, State, Proposal } from './types.js'

interface Pending {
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
  private proposals = new Map<string, Pending>()
  private locks = new Map<string, Promise<void>>()

  async run(scope: Scope, request: Request): Promise<Reply> {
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
        const state = await this.dispatch(workspace, JSON.stringify([key, scope.session]), request)
        return { ok: true, state }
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

  private async dispatch(ws: Workspace, key: string, r: Request): Promise<State> {
    const { normalizeDraft, render, preview, exportFile } = await import('./engine.js')
    const { path } = r
    const now = Date.now()
    for (const [k, p] of this.proposals) if (p.expires <= now) this.proposals.delete(k)
    if (r.action === 'create') {
      const draft = normalizeDraft(r.draft)
      const revision = await ws.save(path, draft)
      this.proposals.delete(key)
      return { path, revision, canUndo: false, view: render(draft) }
    }
    const saved = await ws.load(path)
    saved.draft = normalizeDraft(saved.draft)
    const { draft, revision } = saved
    if (this.proposals.get(key)?.revision !== revision) this.proposals.delete(key)
    if (r.action !== 'read' && revision !== r.revision) throw new Error('原稿已修改，请刷新后重新预览')
    const pending = this.proposals.get(key)
    const state: State = { path, revision, canUndo: !!saved.previous, view: render(draft) }
    switch (r.action) {
      case 'read':
        break
      case 'propose': {
        const { next, changes, checks, warnings, blocked } = preview(draft, r.operations, r.constraints)
        const proposal = { id: randomUUID(), changes, checks, warnings, blocked }
        if (this.proposals.size >= 32 && !pending) throw new Error('待确认建议过多，请先处理已有建议')
        this.proposals.set(key, { proposal, revision, next, expires: now + 30 * 60_000 })
        break
      }
      case 'apply':
      case 'discard': {
        if (!pending || pending.proposal.id !== r.id) throw new Error('建议已失效，请重新预览')
        if (r.action === 'apply') {
          if (pending.proposal.blocked || !pending.proposal.changes.length)
            throw new Error('无法应用未通过检查或没有变化的建议')
          state.view = render(pending.next)
          state.revision = await ws.save(path, pending.next, saved)
          state.canUndo = true
        }
        this.proposals.delete(key)
        break
      }
      case 'undo': {
        if (!saved.previous) throw new Error('没有可撤销的修改')
        const previous = normalizeDraft(saved.previous)
        if (previous.kind !== draft.kind) throw new Error('草稿版本类型不一致')
        state.view = render(previous)
        state.revision = await ws.save(path, previous, saved, true)
        state.canUndo = false
        this.proposals.delete(key)
        break
      }
      case 'export': {
        if (!['md', 'docx', 'xlsx', 'csv'].includes(r.format)) throw new Error('不支持的导出格式')
        const bytes = await exportFile(draft, r.format)
        state.exported = await ws.export(path, r.format, bytes, r.output)
        break
      }
      default:
        throw new Error('未知操作')
    }
    const current = this.proposals.get(key)
    if (current) state.pending = current.proposal
    return state
  }
}
