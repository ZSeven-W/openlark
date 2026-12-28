import test from 'node:test'
import assert from 'node:assert/strict'
import { mkdtemp, readFile, symlink, rm } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { execFile } from 'node:child_process'
import { setTimeout as wait } from 'node:timers/promises'

const plugin = resolve('dist/market/plugins/openlark')
const sheet = '报价.openlark.json'
const doc = '方案.openlark.json'

async function harness(t) {
  const home = await mkdtemp(join(tmpdir(), 'ol-agent-'))
  const dir = join(home, '.openlark-agent')
  const files = join(home, 'OpenLark')
  const session = async () => JSON.parse(await readFile(join(dir, 'session.json'), 'utf8'))
  t.after(async () => {
    const state = await session().catch(() => null)
    if (state) process.kill(state.pid, 'SIGTERM')
    for (let i = 0; i < 40 && (await session().catch(() => null)); i++) await wait(50)
    await rm(home, { recursive: true, force: true })
  })
  async function request(method, params) {
    const proc = execFile(join(plugin, 'scripts/launch'), [], {
      env: { HOME: home, PATH: process.env.PATH, OPENLARK_NO_BROWSER: '1' },
      timeout: 10000,
    })
    const output = new Promise((res, rej) => {
      let data = '',
        err = ''
      proc.stdout.on('data', (chunk) => (data += chunk))
      proc.stderr.on('data', (chunk) => (err += chunk))
      proc.on('error', rej)
      proc.on('close', (code) => (code ? rej(Error(err)) : res(data)))
    })
    proc.stdin.end(JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) + '\n')
    return JSON.parse(await output).result
  }
  async function call(name, args) {
    const res = await request('tools/call', { name: 'openlark_' + name, arguments: args })
    if (res.isError) throw Error(res.content[0].text)
    return JSON.parse(res.content[0].text)
  }
  async function panel(file) {
    const html = await readFile(file || join(dir, 'OpenLark.html'), 'utf8')
    const [, origin, secret] = html.match(/(http:\/\/127\.0\.0\.1:\d+)\/#([a-f0-9]{64})/)
    return (op, headers = {}, url = '/ui') =>
      fetch(origin + url, {
        method: 'POST',
        headers: {
          'x-openlark': secret,
          'content-type': 'application/json',
          origin,
          ...headers,
        },
        body: JSON.stringify(typeof op === 'string' ? { op } : op),
      })
  }
  return { home, session, files, call, request, panel }
}
test('two fresh hosts, a single workspace, user review and linked draft', async (t) => {
  const { call, session, request, panel } = await harness(t)
  const defs = await request('tools/list')
  assert.equal(defs.tools.length, 4)
  await assert.rejects(session(), { code: 'ENOENT' })
  const first = await Promise.all([call('cloud', { action: 'status' }), call('files', { action: 'list' })])
  assert.equal(first[0].login, '未登录')
  assert.deepEqual(first[1].files, [])
  const original = await call('create', { path: sheet, rows_json: '[[4700,2,"=A1*B1"]]' })
  assert.equal(original.view.display[0][2], '9400')
  const document = await call('create', {
    path: doc,
    source_path: sheet,
    source_revision: original.revision,
    markdown: '报价 {{C1}} 元',
  })
  assert.equal(document.view.markdown, '报价 9400 元')
  const edit = {
    path: sheet,
    revision: original.revision,
    edits_json: '[{"op":"setCell","a1":"A1","value":4800}]',
  }
  const preview = await call('preview', edit)
  assert.ok(preview.pending.changes.some((c) => c.after === '9600'))
  assert.ok(!preview.pending.id && !preview.pending.stamp)
  assert.equal(preview.reviewMode, 'manual')
  assert.equal(preview.ticket, undefined)
  const ui = await panel(preview.panel)
  assert.equal((await ui('apply', { origin: 'https://example.org' })).status, 403)
  assert.equal((await ui('apply', { 'x-openlark': (await session()).token })).status, 403)
  await assert.rejects(call('files', { action: 'apply', path: sheet }))
  await assert.rejects(call('preview', edit), /待确认/)
  await assert.rejects(call('cloud', { action: 'save', paths: [sheet] }), /确认/)
  const read = () => call('files', { action: 'read', path: sheet })
  assert.equal((await read()).revision, original.revision)
  assert.equal((await (await ui('apply')).json()).result.saved, sheet)
  // Another already-open browser window must not write again.
  const after = await read()
  assert.equal((await (await ui('apply')).json()).result.saved, sheet)
  assert.equal((await read()).revision, after.revision)
  assert.equal((await read()).view.display[0][2], '9600')
  await assert.rejects(call('preview', edit), /已修改/)
  assert.ok((await call('files', { action: 'read', path: doc })).source.stale)
  await assert.rejects(
    call('files', { action: 'export', path: doc, revision: document.revision, format: 'docx' }),
    /来源表/,
  )
  const state = await read()
  await call('preview', {
    ...edit,
    revision: state.revision,
    edits_json: '[{"op":"setCell","a1":"A1","value":5000}]',
    checks_json: '[{"a1":"C1","equals":9999}]',
  })
  const blocked = await read()
  const again = await call('preview', { path: sheet, revision: blocked.revision })
  assert.ok((await (await (await panel(again.panel))('apply')).json()).error)
  assert.equal((await read()).revision, state.revision)
})
test('Office roundtrip, path boundaries, cloud isolation', async (t) => {
  const { files, call, panel } = await harness(t)
  for (const [path, format, data] of [
    [sheet, 'xlsx', { rows_json: '[[1,2,"=A1+B1"]]' }],
    [doc, 'docx', { markdown: '# 书店\n\n交付日期待定' }],
  ]) {
    const { revision } = await call('create', { path, ...data })
    await assert.rejects(call('create', { path, ...data }))
    const { exported } = await call('files', {
      action: 'export',
      format,
      path,
      revision,
      name: '副本' + format + '.' + format,
    })
    await assert.rejects(call('files', { action: 'export', format, path, revision, name: exported }))
    const copy = await call('files', { action: 'import', path: exported })
    assert.ok(
      format === 'xlsx' ? copy.view.display[0][2] === '3' : copy.view.markdown.includes('交付日期待定'),
    )
  }
  await symlink(join(files, sheet), join(files, '链接.openlark.json'))
  for (const path of ['../' + sheet, '/' + doc, '链接.openlark.json'])
    await assert.rejects(call('files', { action: 'read', path }))
  await assert.rejects(call('files', { action: 'import', name: '../副本xlsx.xlsx' }))
  await assert.rejects(call('cloud', { action: 'list' }))
  const state = await call('cloud', { action: 'save', paths: [sheet, doc] })
  assert.equal(state.login, '未登录')
  assert.deepEqual(state.filesToSave, [sheet, doc])
  assert.ok(!JSON.stringify(state).includes('127.0.0.1'))
  const ui = await panel()
  const send = async () => (await ui({ op: 'save', path: sheet })).json()
  assert.match((await send()).error, /登录/)
  assert.match((await send()).error, /已提交/)
  assert.ok((await (await ui('open')).json()).error)
  assert.ok((await (await ui('apply')).json()).error)
})

test('native MCP confirmation is opt-in, fails closed and applies only the reviewed revision', async (t) => {
  const { home, call } = await harness(t)
  const { createInterface } = await import('node:readline')
  const original = await call('create', { path: doc, markdown: '4 月 15 日验收' })
  const client = execFile(join(plugin, 'scripts/launch'), [], {
    env: { HOME: home, PATH: process.env.PATH, OPENLARK_NO_BROWSER: '1' },
    timeout: 10000,
  })
  t.after(() => client.kill())
  const input = createInterface({ input: client.stdout })[Symbol.asyncIterator]()
  const next = async () => JSON.parse((await input.next()).value)
  const send = (msg) => client.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...msg }) + '\n')
  send({
    id: 1,
    method: 'initialize',
    params: { protocolVersion: '2025-11-25', capabilities: { elicitation: { form: {} } } },
  })
  assert.equal((await next()).result.serverInfo.name, 'openlark')
  const draft = { path: doc, revision: original.revision }
  const review = (id, args) =>
    send({ id, method: 'tools/call', params: { name: 'openlark_preview', arguments: { ...draft, ...args } } })
  review(2, {
    edits_json: JSON.stringify([{ op: 'replaceLine', before: '4 月 15 日验收', text: '4 月 16 日验收' }]),
  })
  const data = JSON.parse((await next()).result.content[0].text)
  assert.equal(data.reviewMode, 'native_available')
  assert.equal(data.ticket, undefined)
  for (const [i, answer] of [
    { action: 'decline' },
    { action: 'accept', content: { approve: false } },
    { action: 'accept', content: { approve: true } },
  ].entries()) {
    review(3 + i, { review: 'confirm' })
    const question = await next()
    assert.equal(question.method, 'elicitation/create')
    assert.match(question.params.message, /15 日验收.*16 日验收/)
    send({ id: question.id, result: answer })
    const result = JSON.parse((await next()).result.content[0].text)
    assert.equal(result.confirmed === true, i === 2)
    const state = await call('files', { action: 'read', path: doc })
    assert.equal(state.view.markdown, i === 2 ? '4 月 16 日验收' : '4 月 15 日验收')
  }
  client.stdin.end()
})

test('desktop apps negotiate an isolated view, with revision-checked approval, undo and private cloud controls', async (t) => {
  const { home, call } = await harness(t)
  const { createInterface } = await import('node:readline')
  const proc = execFile(join(plugin, 'scripts/launch'), [], {
    env: { HOME: home, PATH: process.env.PATH },
    timeout: 20000,
  })
  t.after(() => proc.kill())
  const input = createInterface({ input: proc.stdout })[Symbol.asyncIterator]()
  let id = 0
  const request = async (method, params = {}) => {
    proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) + '\n')
    const message = JSON.parse((await input.next()).value)
    assert.equal(message.id, id)
    return message.result
  }
  const use = (name, args) => request('tools/call', { name: 'openlark_' + name, arguments: args })
  const click = (ref, op, extra = {}) => use('card', { ref, op, ...extra })
  const { capabilities } = await request('initialize', {
    capabilities: { extensions: { 'io.modelcontextprotocol/ui': {} } },
  })
  assert.ok(capabilities.resources)
  const { tools } = await request('tools/list')
  assert.deepEqual(tools.find((t) => t.name === 'openlark_card')._meta.ui.visibility, ['app'])
  const uri = tools.find((t) => t.name === 'openlark_preview')._meta.ui.resourceUri
  const {
    contents: [page],
  } = await request('resources/read', { uri })
  assert.equal(page.mimeType, 'text/html;profile=mcp-app')
  assert.match(page.text, /ui\/initialize/)
  assert.doesNotThrow(() => new Function(page.text.split('<script>')[1].split('</script>')[0]))
  const created = await use('create', { path: sheet, rows_json: '[["单价",4700],["合计","=B1*2"]]' })
  const original = JSON.parse(created.content[0].text)
  const first = created._meta.openlark
  assert.equal(first.view.kind, 'file')
  assert.ok(!JSON.stringify(created.content).includes(first.ref))
  const changes = await use('preview', {
    path: sheet,
    revision: original.revision,
    edits_json: '[{"op":"setCell","a1":"B1","value":4900}]',
    checks_json: '[{"a1":"B2","equals":9800}]',
    budget_cell: 'B2',
    budget_limit: 10000,
  })
  const { ref, view } = changes._meta.openlark
  assert.equal(view.kind, 'change')
  assert.match(view.budget, /余 200/)
  assert.ok(!changes.content[0].text.includes(ref))
  assert.ok(!changes.content[0].text.includes('ticket'))
  assert.ok((await click('made-up', 'apply')).isError)
  assert.ok((await click(first.ref, 'apply')).isError)
  assert.ok((await click(first.ref, 'export')).isError)
  assert.equal((await click(ref, 'apply'))._meta.openlark.view.kind, 'file')
  assert.ok((await click(ref, 'apply')).isError)
  assert.equal((await call('files', { action: 'read', path: sheet })).view.display[1][1], '9800')
  assert.equal((await click(ref, 'undo'))._meta.openlark.view.view.display[1][1], '9400')
  assert.ok((await click(ref, 'undo')).isError)
  const cloud = await use('cloud', { action: 'save', paths: [sheet, sheet] })
  const card = cloud._meta.openlark
  assert.equal(card.view.kind, 'cloud')
  assert.deepEqual(card.view.names, ['报价.xlsx'])
  assert.equal((await click(card.ref, 'refresh'))._meta.openlark.view.connected, false)
  assert.ok((await click(card.ref, 'transfer', { selection: [0] })).isError)
  assert.ok((await click(card.ref, 'apply')).isError)
  assert.ok(!cloud.content[0].text.includes('panel'))
  assert.ok(!cloud.content[0].text.includes('http'))
  await assert.rejects(call('card', { ref, op: 'apply' }), /未知工具/)
  proc.stdin.end()
})
