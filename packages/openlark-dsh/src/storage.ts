import { createHash, randomUUID } from 'node:crypto'
import { open, realpath } from 'node:fs/promises'
import { isAbsolute, join } from 'node:path'
import type { Brief, Draft, Format, Receipt, Source, State } from './types.js'

// Narrow structural types keep all DSH runtime packages supplied by the host.
export interface Policy {
  mode: string
  workspaceRoot: string
}
interface FileInfo {
  type: string
  size?: number
  version: unknown
}
export interface Files {
  resolve(path: string, opts: { cwd: string; signal?: AbortSignal }): Promise<unknown>
  lstat(path: string, opts: { cwd: string }, signal?: AbortSignal): Promise<FileInfo | undefined>
  processPath(target: unknown): string
  contains(root: unknown, file: unknown): boolean
  stat(target: unknown, signal?: AbortSignal): Promise<FileInfo | undefined>
  readBytes(target: unknown, signal: AbortSignal | undefined, maxBytes: number): Promise<Uint8Array>
  writeText(
    target: unknown,
    value: string,
    intent: { kind: 'createIfAbsent' } | { kind: 'replaceIfVersion'; version: unknown },
    signal: AbortSignal | undefined,
    policy: Policy,
  ): Promise<{ after: string }>
}

const MAX_FILE = 1024 * 1024
const suffix = '.openlark.json'
export function filename(value: unknown, ext = suffix): string {
  if (
    typeof value !== 'string' ||
    !value.endsWith(ext) ||
    value.length <= ext.length ||
    Buffer.byteLength(value) > 220 ||
    value !== value.trim() ||
    /^[.~]/.test(value) ||
    /[\\/<>:"|?*\u0000-\u001f\u007f]/.test(value) ||
    /^(?:CON|PRN|AUX|NUL|COM\d|LPT\d)(?:\.|$)/i.test(value)
  ) {
    throw new Error('请使用工作区内的单个文件名，后缀为 ' + ext)
  }
  return value
}

export const revisionOf = (data: string) => createHash('sha256').update(data).digest('hex')
export function checkedSource(raw: Source): Source {
  const path = filename(raw.path)
  if (typeof raw.revision !== 'string' || !/^[0-9a-f]{64}$/.test(raw.revision))
    throw new Error('请重新读取来源表格的已保存版本')
  return { path, revision: raw.revision }
}
export interface Stored {
  draft: Draft
  previous?: Draft
  source?: Source
  brief?: Brief
  previousSource?: Source
  revision: string
  version: unknown
}

/** Fixed session root, no arbitrary directories. All draft writes use DSH's version guard. */
export class Workspace {
  constructor(
    private fs: Files,
    private policy: Policy,
    private signal?: AbortSignal,
  ) {
    if (!policy || !isAbsolute(policy.workspaceRoot)) throw new Error('无法确定工作区')
  }
  private writable() {
    if (!['workspace-write', 'danger-full-access'].includes(this.policy.mode))
      throw new Error('工作区为只读，无法保存或导出')
    this.signal?.throwIfAborted()
  }
  private async target(name: string) {
    const cwd = this.policy.workspaceRoot
    const entry = await this.fs.lstat(name, { cwd }, this.signal)
    if (entry && entry.type !== 'file') throw new Error('拒绝打开链接或非普通文件')
    const root = await this.fs.resolve('.', { cwd, signal: this.signal })
    const target = await this.fs.resolve(name, { cwd, signal: this.signal })
    if (
      !this.fs.contains(root, target) ||
      this.fs.processPath(target) !== join(this.fs.processPath(root), name)
    ) {
      throw new Error('文件必须直接位于工作区内')
    }
    return target
  }
  // DSH Desktop may provide an @file workspace reference instead of an upload.
  // Use the host filesystem with the same single filename boundary as drafts.
  async officeInput(name: string) {
    const ext=typeof name==='string' && /\.(xlsx|docx)$/i.exec(name)?.[0]
    if (!ext) throw new Error('请选择工作区内的 .xlsx 或 .docx 文件')
    const target=await this.target(filename(name,ext))
    const info=await this.fs.stat(target,this.signal)
    const limit=2*1024*1024
    if (!info || info.type!=='file' || !info.size || info.size>limit)
      throw new Error('工作区根目录中没有该文件，或文件为空、超过 2 MiB')
    const bytes=await this.fs.readBytes(target,this.signal,limit)
    if(bytes.length!==info.size || bytes.length>limit) throw new Error('文件有变化，请重新读取')
    return bytes
  }
  async exists(name: string) {
    const info = await this.fs.lstat(filename(name), { cwd: this.policy.workspaceRoot }, this.signal)
    return info?.type === 'file'
  }
  async load(name: string): Promise<Stored> {
    const target = await this.target(filename(name))
    const info = await this.fs.stat(target, this.signal)
    if (!info || info.type !== 'file') throw new Error('未找到草稿 ' + name)
    if ((info.size ?? 0) > MAX_FILE) throw new Error('草稿过大')
    const data = new TextDecoder('utf-8', { fatal: true }).decode(
      await this.fs.readBytes(target, this.signal, MAX_FILE),
    )
    let record
    try {
      record = JSON.parse(data)
    } catch {
      throw new Error('无法读取草稿，请检查文件格式')
    }
    if (record?.schema !== 'openlark.dsh/1' || !record.draft) throw new Error('无法识别此版本的草稿')
    return {
      draft: record.draft, previous: record.previous, revision: revisionOf(data), version: info.version,
      source: record.source ? checkedSource(record.source) : undefined,
      brief: record.brief,
      previousSource: record.previousSource ? checkedSource(record.previousSource) : undefined,
    }
  }
  async save(name: string, draft: Draft, base?: Stored, undo = false, source = undo ? base?.previousSource : base?.source, brief = base?.brief) {
    this.writable()
    const target = await this.target(filename(name))
    const data =
      JSON.stringify({
        schema: 'openlark.dsh/1',
        id: randomUUID(),
        draft,
        ...(source ? { source } : {}),
        ...(brief ? { brief } : {}),
        ...(base && !undo ? { previous: base.draft } : {}),
        ...(base?.source && !undo ? { previousSource: base.source } : {}),
      }) + '\n'
    if (Buffer.byteLength(data) > MAX_FILE) throw new Error('草稿过大')
    const intent = base
      ? { kind: 'replaceIfVersion' as const, version: base.version }
      : { kind: 'createIfAbsent' as const }
    const saved = await this.fs.writeText(target, data, intent, this.signal, this.policy)
    return revisionOf(saved.after)
  }
  async exportStatus(receipt: Receipt): Promise<NonNullable<State['lastExport']>['file']> {
    try {
      const target = await this.target(receipt.name)
      const info = await this.fs.stat(target, this.signal)
      if (!info) return 'missing'
      if (info.type !== 'file' || (info.size ?? 0) > 2 * MAX_FILE) return 'unverified'
      const data = await this.fs.readBytes(target, this.signal, 2 * MAX_FILE)
      return createHash('sha256').update(data).digest('hex') === receipt.digest ? 'unchanged' : 'changed'
    } catch {
      this.signal?.throwIfAborted()
      return 'unverified'
    }
  }
  async export(name: string, format: Format, bytes: Uint8Array, output?: string) {
    this.writable()
    const path = filename(
      output ?? name.slice(0, -suffix.length) + '-' + randomUUID().slice(0, 8) + '.' + format,
      '.' + format,
    )
    const target = await this.target(path)
    if (format === 'md' || format === 'csv') {
      await this.fs.writeText(
        target,
        new TextDecoder().decode(bytes),
        { kind: 'createIfAbsent' },
        this.signal,
        this.policy,
      )
    } else {
      // DSH 0.2 only offers writeText. Binary exports require a verified local root
      // and an exclusive create, never a replacement or a supplied directory.
      const root = await realpath(this.policy.workspaceRoot)
      const local = this.fs.processPath(target)
      if (local !== join(root, path)) throw new Error('Office 导出需要本地工作区')
      this.writable()
      const file = await open(local, 'wx', 0o600)
      try {
        await file.writeFile(bytes, { signal: this.signal })
      } finally {
        await file.close()
      }
    }
    return path
  }
}
