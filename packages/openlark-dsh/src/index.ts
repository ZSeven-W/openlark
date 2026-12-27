import { Office, type Scope } from './service.js'
import type { Reply, Request, State } from './types.js'

export const name = 'dsh-openlark'
export const inject = ['tools', 'fs', 'sandboxPolicy']
export { Office }

interface Execution {
  agent: { session: { id: string } }
  signal?: AbortSignal
}
interface Web {
  effect(setup: () => () => Promise<void>, label: string): void
  connection: { fetch: { register(route: {
    path: string
    methods: ['POST']
    requestBody: 'buffered'
    fetch(request: globalThis.Request): Promise<Response>
  }): () => Promise<void> } }
  sessionController: { resolveAgent(id: string): Promise<{ agent: Execution['agent'] } | { error: unknown }> }
}
interface Host {
  fs: Scope['fs']
  sandboxPolicy: { resolve(query: { session: Execution['agent']['session'] }): Scope['policy'] }
  tools: { register(tool: Record<string, unknown>): void }
  inject(
    services: string[],
    fn: (ctx: Web) => void,
  ): void
}

const path = { type: 'string', description: 'Workspace root filename ending in .openlark.json, no directories' }
const revision = { type: 'string', description: 'Exact revision returned by the latest read or create' }
const object = (properties: Record<string, unknown>, required = Object.keys(properties)) => ({
  type: 'object',
  properties,
  required,
  additionalProperties: false,
})
const str = { type: 'string' }
const cell = {
  type: ['string', 'number', 'boolean', 'null'],
  description: 'Use JSON numbers for amounts. Strings starting with = are formulas.',
}
const address = { type: 'string', description: 'Cell address A1 through Z200' }
const tools = {
  create: {
    description:
      'Create a NEW OpenLark spreadsheet or Markdown draft in this workspace. Never overwrites. Open it in the right sidebar.',
    parameters: object({
      path,
      draft: {
        oneOf: [
          object({ kind: { const: 'sheet' }, rows: { type: 'array', items: { type: 'array', items: cell } } }),
          object({ kind: { const: 'doc' }, markdown: str }),
        ],
      },
    }),
  },
  read: {
    description:
      'Read the saved OpenLark draft, its revision, calculated values and any pending review for this session.',
    parameters: object({ path }),
  },
  propose: {
    description:
      'Preview without saving. Use constraints for all fixed amounts including totals. For a doc, use replaceLine with the exact original Markdown line (including list and checkbox markers). Use replaceMarkdown for a short rewrite or setLine with before for repeated lines. On mismatch use openlark_read. After a valid preview stop and wait for sidebar confirmation.',
    parameters: object(
      {
        path,
        revision,
        operations: {
          type: 'array',
          minItems: 1,
          items: {
            oneOf: [
              object({ op: { const: 'setCell' }, a1: address, value: cell }),
              object({ op: { const: 'replaceLine' }, before: str, text: str }),
              object({ op: { const: 'setLine' }, line: { type: 'integer', minimum: 1 }, before: str, text: str }),
              object({ op: { const: 'append' }, text: str }),
              object({ op: { const: 'replaceMarkdown' }, markdown: str }),
            ],
          },
        },
        constraints: { type: 'array', items: object({ a1: address, equals: { type: 'number' } }) },
      },
      ['path', 'revision', 'operations'],
    ),
  },
  export: {
    description:
      'Export the saved revision only, ignoring pending changes. For a sheet use xlsx or csv, for a document use docx or md. Creates a new file.',
    parameters: object(
      {
        path,
        revision,
        format: { type: 'string', enum: ['xlsx', 'csv', 'docx', 'md'] },
        output: { type: 'string', description: 'Optional new filename with matching extension' },
      },
      ['path', 'revision', 'format'],
    ),
  },
}

// Do not expose review handles or mutation commands as model tools.
function forModel(state: State) {
  const { pending, ...saved } = state
  if (!pending) return saved
  const { changes, checks, warnings, blocked } = pending
  return { ...saved, pending: { changes, checks, warnings, blocked } }
}

// Keep the saved Markdown intact. Send line numbers on explicit reads only,
// without duplicating the entire document in the model context.
function modelText(action: string, value: ReturnType<typeof forModel>) {
  if (action !== 'read' || value.view.kind !== 'doc') return JSON.stringify(value)
  const lines = value.view.markdown.split(/\r?\n/)
  if (lines.length > 1000) return JSON.stringify(value)
  const numberedLines = lines.map((text, i) => [i + 1, text])
  return JSON.stringify({ ...value, view: { kind: 'doc', numberedLines } })
}

export function apply(ctx: Host) {
  const office = new Office()
  function run({ agent, signal }: Execution, request: Request): Promise<Reply> {
    const policy = ctx.sandboxPolicy.resolve({ session: agent.session })
    return office.run({ session: agent.session.id, policy, fs: ctx.fs, signal }, request)
  }

  for (const [action, definition] of Object.entries(tools)) {
    ctx.tools.register({
      name: 'openlark_' + action,
      ...definition,
      output: {
        schema: { type: 'object' },
        render: (_: unknown, value: ReturnType<typeof forModel>) => [
          { type: 'text', text: modelText(action, value) },
        ],
        presentationMeta: (_: unknown, value: ReturnType<typeof forModel>) => ({
          path: value.path,
          kind: value.view.kind,
          ...(value.exported ? { exported: value.exported } : {}),
        }),
      },
      async execute(args: Record<string, unknown>, exec: Execution) {
        const reply = await run(exec, { ...args, action } as Request)
        if (!reply.ok) throw new Error(reply.error)
        return forModel(reply.state)
      },
    })
  }

  // DSH Connection admits authenticated owner peers only on exact Fetch routes.
  // Sidebar reads and review actions must never turn into transcript commands.
  ctx.inject(['connection', 'sessionController'], (child) => {
    child.effect(() => child.connection.fetch.register({
      path: '/api/openlark/request',
      methods: ['POST'],
      requestBody: 'buffered',
      async fetch(req) {
        const reply = (value: Reply) => Response.json(value, { headers: { 'cache-control': 'no-store' } })
        if (req.headers.get('content-type')?.split(';')[0].trim() !== 'application/json')
          return reply({ ok: false, error: '请使用 JSON 请求' })
        const body = await req.json().catch(() => null)
        const { sessionId, request } = (body ?? {}) as { sessionId?: string; request?: Request }
        if (typeof sessionId !== 'string' || !sessionId || !request)
          return reply({ ok: false, error: '无效的 OpenLark 请求' })
        const resolved = await child.sessionController.resolveAgent(sessionId)
        if (!('agent' in resolved) || resolved.agent.session.id !== sessionId)
          return reply({ ok: false, error: '无法打开此会话，请重新打开工作区' })
        return reply(await run({ agent: resolved.agent, signal: req.signal }, request))
      },
    }), 'openlark: sidebar requests')
  })
}
