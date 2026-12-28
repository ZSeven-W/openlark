import { filename, revisionOf, type Policy } from './storage.js'
import type { Recent, State } from './types.js'

type Entry = Omit<Recent, 'current'> & { sessions: string[] }
interface Unit {
  loadAll(): Promise<{ tables: Record<string, Record<string, unknown>> }>
  putRecord(table: string, key: string, rows: Entry[]): Promise<void>
  close(): Promise<void>
}
interface StorageHost {
  storage: { backend: { get(name: string): { kv: {
    open(spec: {name:string;version:number;tables:string[];hasGlobal:boolean}): Promise<Unit>
  } } } }
  effect(start: () => Promise<() => Promise<void>>, name: string): void
}

function valid(row: any): row is Entry {
  try {
    return filename(row.path) === row.path && ['sheet','doc'].includes(row.kind) &&
      Number.isFinite(row.at) && Array.isArray(row.sessions) && row.sessions.every((s: unknown) => typeof s === 'string') &&
      (!row.sourcePath || filename(row.sourcePath) === row.sourcePath)
  } catch { return false }
}

// Only names, types, timestamps and opaque scope hashes. The workspace never
// needs a manifest or a directory scan. A cache failure cannot undo a save.
export class Recents {
  private groups = new Map<string, Entry[]>()
  private unit?: Unit
  private queue = Promise.resolve()

  mount(ctx: StorageHost) {
    ctx.effect(async () => {
      const unit = await ctx.storage.backend.get('json').kv.open({
        name: 'openlark_recent', version: 1, tables: ['workspaces'], hasGlobal: false,
      })
      try {
        const { tables } = await unit.loadAll()
        for (const [key, rows] of Object.entries(tables.workspaces ?? {})) {
          if (Array.isArray(rows) && !this.groups.has(key)) this.groups.set(key, rows.filter(valid).slice(0, 24))
        }
        this.unit = unit
      } catch {
        await unit.close()
        return async () => {}
      }
      return async () => {
        this.unit = undefined
        await this.queue
        await unit.close()
      }
    }, 'openlark: recent files')
  }

  list(policy: Policy, session: string): Recent[] {
    const id = revisionOf(session)
    return (this.groups.get(revisionOf(policy.workspaceRoot)) ?? []).map(({ sessions, path, kind, at, sourcePath }) =>
      ({ path, kind, at, current: sessions.includes(id), ...(sourcePath ? { sourcePath } : {}) }))
  }

  async touch(policy: Policy, session: string, state: State) {
    const group = revisionOf(policy.workspaceRoot)
    const id = revisionOf(session)
    const rows = this.groups.get(group) ?? []
    const prev = rows.find(row => row.path === state.path)
    const entry: Entry = {
      path: state.path, kind: state.view.kind, at: Date.now(),
      sessions: [id, ...(prev?.sessions ?? []).filter(s => s !== id)].slice(0, 12),
      ...(state.source ? { sourcePath: state.source.path } : {}),
    }
    const next = [entry, ...rows.filter(row => row !== prev)].slice(0, 24)
    this.groups.set(group, next)
    const unit = this.unit
    if (!unit) return
    this.queue = this.queue.then(() => unit.putRecord('workspaces', group, next)).catch(() => {})
    await this.queue
  }
}
