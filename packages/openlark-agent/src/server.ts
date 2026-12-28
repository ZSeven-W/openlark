import { createInterface } from 'node:readline'
import { join } from 'node:path'
import { randomUUID } from 'node:crypto'
import { spawn } from 'node:child_process'
import { setTimeout as wait } from 'node:timers/promises'
import { tools, type Call } from './tools.js'
import { current, version } from './link.js'
import { privateDir, directory } from './local.js'

async function invoke(call: Call) {
  await directory(privateDir, true)
  let send = await current()
  if (!send) {
    const child = spawn(process.execPath, [join(import.meta.dirname, 'office.js')], {
      detached: true,
      stdio: 'ignore',
      cwd: privateDir,
      env: Object.fromEntries(
        ['HOME', 'PATH', 'LANG', 'TMPDIR', 'NODE_EXTRA_CA_CERTS', 'OPENLARK_NO_BROWSER'].map((k) => [
          k,
          process.env[k],
        ]),
      ),
    })
    child.unref()
    for (let tries = 0; tries < 60 && !send; tries++) {
      await wait(80)
      send = await current()
    }
  }
  if (!send) throw Error('无法启动 OpenLark，请检查 Node.js 版本和本机目录权限')
  return send(call)
}
const response = (id: unknown, data: object) =>
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, ...data }) + '\n')
let forms = false
const pending = new Map<string, { requestId: unknown; resolve: (yes: boolean) => void }>()
function confirm(requestId: unknown, message: string) {
  const id = randomUUID()
  return new Promise<boolean>((resolve) => {
    const timer = setTimeout(() => done(false), 90000)
    function done(accepted: boolean) {
      clearTimeout(timer)
      pending.delete(id)
      resolve(accepted)
    }
    pending.set(id, { requestId, resolve: done })
    response(id, {
      method: 'elicitation/create',
      params: {
        message,
        requestedSchema: {
          type: 'object',
          properties: { approve: { type: 'boolean', title: '确认这次修改并保存到本机', default: false } },
          required: ['approve'],
        },
      },
    })
  })
}
async function runTool(id: unknown, params: any) {
  try {
    if (!tools.some((t) => t.name === params?.name)) throw Error('未知工具')
    const args = params.arguments || {}
    // Forward only model arguments. Never accept a native action from a tool.
    let data = await invoke({ name: params.name, arguments: args })
    if (data.result?.ticket) {
      const s = data.result
      const ticket = s.ticket
      delete s.ticket
      const p = s.pending
      s.reviewMode = args.review === 'panel' ? 'panel' : forms ? 'native_available' : 'manual'
      if (args.review === 'confirm' && forms && !p.blocked && p.changes.length) {
        const message = [
          s.path,
          ...p.changes.map(
            (c: any) => c.target + '  ' + JSON.stringify(c.before) + ' → ' + JSON.stringify(c.after),
          ),
          ...p.warnings,
          '仅修改本机草稿，不上传。',
        ].join('\n')
        if (message.length <= 1600 && pending.size === 0) {
          if (await confirm(id, message)) {
            const send = await current()
            if (!send) throw Error('会话已结束，请重新核对')
            data = await send({ native: { id: ticket, path: s.path, revision: s.revision } })
          } else s.reviewMode = 'not_confirmed'
        } else s.reviewMode = 'manual'
      }
    }
    response(id, {
      result: {
        content: [{ type: 'text', text: data.error || JSON.stringify(data.result) }],
        isError: !!data.error,
      },
    })
  } catch (e: any) {
    response(id, { result: { isError: true, content: [{ type: 'text', text: e.message }] } })
  }
}
const lines = createInterface({ input: process.stdin, crlfDelay: Infinity })
for await (const line of lines) {
  let msg
  try {
    msg = JSON.parse(line)
  } catch {
    response(null, { error: { code: -32700, message: 'Invalid JSON' } })
    continue
  }
  if (msg?.method === 'notifications/cancelled') {
    for (const p of pending.values()) if (p.requestId === msg.params?.requestId) p.resolve(false)
  }
  if (!msg || msg.id === undefined) continue
  if (!msg.method) {
    pending.get(msg.id)?.resolve(msg.result?.action === 'accept' && msg.result?.content?.approve === true)
    continue
  }
  const { id, method, params } = msg
  let result: unknown
  if (method === 'initialize') {
    const elicitation = params?.capabilities?.elicitation
    forms = !!elicitation && (Object.keys(elicitation).length === 0 || !!elicitation.form)
    const supported = ['2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05']
    result = {
      protocolVersion: supported.includes(params?.protocolVersion) ? params.protocolVersion : supported[0],
      capabilities: { tools: {} },
      serverInfo: { name: 'openlark', version },
    }
  } else if (method === 'ping') result = {}
  else if (method === 'tools/list') result = { tools }
  else if (method === 'tools/call') {
    void runTool(id, params)
    continue
  } else {
    response(id, { error: { code: -32601, message: 'Method not found' } })
    continue
  }
  response(id, { result })
}

for (const p of pending.values()) p.resolve(false)
