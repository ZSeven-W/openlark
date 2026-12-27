import { Office, type Scope } from './service.js'
import type { Reply, Request, State } from './types.js'

export const name = 'dsh-openlark'
export const inject = ['tools', 'fs', 'sandboxPolicy']
export { Office }

interface Execution {
  agent: { session: { id: string } }
  signal?: AbortSignal
}
interface Host {
  fs: Scope['fs']
  sandboxPolicy: { resolve(query: { session: Execution['agent']['session'] }): Scope['policy'] }
  tools: { register(tool: Record<string, unknown>): void }
  inject(
    services: string[],
    fn: (ctx: { commands: { register(cmd: Record<string, unknown>): void } }) => void,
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
      'Preview changes without saving. Use a numeric constraint to keep a total fixed. Ask the user to review and confirm in the OpenLark sidebar.',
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
              object({ op: { const: 'setLine' }, line: { type: 'integer', minimum: 1 }, text: str }),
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
  const { changes, warnings, blocked } = pending
  return { ...saved, pending: { changes, warnings, blocked } }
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
          { type: 'text', text: JSON.stringify(value) },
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

  ctx.inject(['commands'], (child) => {
    child.commands.register({
      name: 'openlark',
      description: 'OpenLark 表格与文档 · 请从右侧栏打开',
      recordInput: false,
      input: { hint: '由 OpenLark 面板调用' },
      async handler(exec: Execution & { rawInput: string }) {
        const input = exec.rawInput.trim()
        if (!input) return { kind: 'success', text: '请在右侧栏选择 OpenLark，新建或打开表格与文档。' }
        try {
          const request = JSON.parse(decodeURIComponent(input))
          const reply = await run(exec, request)
          return { kind: 'success', text: JSON.stringify(reply) }
        } catch {
          return { kind: 'error', text: 'OpenLark 请求无效，请从侧栏重新打开文件。' }
        }
      },
    })
  })
}
