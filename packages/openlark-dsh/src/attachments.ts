// DSH 0.2.2: the session controller resolves upload receipts before agent/pre-step.
// Keep the host-owned FileAttachmentRef, never a path, receipt or model-provided ID.
const maxBytes = 2 * 1024 * 1024
type Ref = { attachmentId: string; name: string; bytes: number }
type Message = { source: { kind: string }; content: { type: string; attachment?: Ref }[] }
type Step = { agent: { session: object }; messages: Message[]; turn: number; signal: AbortSignal }
type Decision = { kind: 'reject' } | { kind: 'enter'; messages: Message[] }
type Store = { readFileStream(ref: Ref, signal?: AbortSignal): AsyncIterable<Uint8Array> }
type Turn = { number: number; store: Store; files: Map<string, Ref | null> }

function officeName(name: string) {
  return typeof name === 'string' && !/[\\/:\u0000-\u001f\u007f]/.test(name) && /\.(docx|xlsx)$/i.test(name)
}

export function attachOfficeFiles(ctx: any) {
  let active = new WeakMap<object, Turn>()

  ctx.inject(['attachments'], (scope: any) => {
    const store: Store = scope.attachments
    scope.effect(() => () => { active = new WeakMap() }, 'openlark: release attachment references')
    scope.on('session/disposed', (session: object) => { active.delete(session) })
    scope.on('session/event', (session: object, event: { type: string }) => {
      if (event.type === 'turn/start' || event.type === 'turn/end') active.delete(session)
    })
    scope.on('agent/pre-step', async (step: Step, next: () => Promise<Decision>) => {
      const decision = await next()
      if (decision.kind !== 'enter' || step.signal.aborted) return decision
      const session = step.agent.session
      let turn = active.get(session)
      if (turn?.number !== step.turn) {
        turn = { number: step.turn, store, files: new Map() }
        active.set(session, turn)
      }
      // Only the original, accepted user input. A tool follow-up can have no new messages.
      for (const message of step.messages) {
        if (message.source.kind !== 'user' || !decision.messages.includes(message)) continue
        for (const part of message.content) {
          const ref = part.attachment
          if (part.type !== 'file' || !ref || !officeName(ref.name)) continue
          // A duplicate stays ambiguous even if one copy is too large.
          const valid = !turn.files.has(ref.name) && typeof ref.attachmentId === 'string' && ref.attachmentId &&
            Number.isSafeInteger(ref.bytes) && ref.bytes > 0 && ref.bytes <= maxBytes
          turn.files.set(ref.name, valid ? ref : null)
        }
      }
      return decision
    })
  })

  return {
    names(session: object): string[] {
      const files = active.get(session)?.files
      return files ? [...files].filter(([, ref]) => ref).map(([name]) => name) : []
    },
    async read(session: object, name: string, signal?: AbortSignal): Promise<Uint8Array> {
      signal?.throwIfAborted()
      const turn = active.get(session)
      const ref = turn?.files.get(name)
      if (ref === null) throw new Error('附件同名或大小不符合要求，请重新上传单个不超过 2 MiB 的非空文件')
      if (!turn || !ref || ref.name !== name) throw new Error('请在本轮对话中上传该 .xlsx 或 .docx 附件')
      const data = new Uint8Array(ref.bytes)
      let offset = 0
      try {
        for await (const chunk of turn.store.readFileStream(ref, signal)) {
          signal?.throwIfAborted()
          if (chunk.byteLength > data.length - offset) throw new Error()
          data.set(chunk, offset)
          offset += chunk.byteLength
        }
      } catch {
        signal?.throwIfAborted()
        throw new Error('无法完整读取附件，请重新上传')
      }
      signal?.throwIfAborted()
      if (offset !== data.length || active.get(session) !== turn || turn.files.get(name) !== ref)
        throw new Error('附件不完整或已失效，请重新上传')
      return data
    },
  }
}
