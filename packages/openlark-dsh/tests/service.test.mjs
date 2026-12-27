import test from 'node:test'
import assert from 'node:assert/strict'
import { lstat, mkdtemp, readFile, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve, dirname } from 'node:path'
import { Office, apply } from '../dist/index.js'

const path = '报价.openlark.json'
const draft = { kind: 'doc', markdown: '原稿' }
const create = { action: 'create', path, draft }
const read = { action: 'read', path }
const propose = (revision, text = '新稿') => ({
  action: 'propose',
  path,
  revision,
  operations: [{ op: 'replaceMarkdown', markdown: text }],
})
const approve = (state) => ({ action: 'apply', path, revision: state.revision, id: state.pending.id })

async function setup(t) {
  const root = await realpath(await mkdtemp(join(tmpdir(), 'openlark-test-')))
  t.after(() => rm(root, { recursive: true, force: true }))
  const policy = { workspaceRoot: root, mode: 'workspace-write' }
  const file = join(root, path)
  // Small local adapter for tests. Production uses the DSH version and policy services.
  async function stat(target) {
    const info = await lstat(target).catch((e) => {
      if (e.code !== 'ENOENT') throw e
    })
    if (!info) return
    return { type: info.isFile() ? 'file' : 'other', size: info.size, version: info.mtimeMs }
  }
  const fs = {
    resolve: (name, { cwd }) => resolve(cwd, name),
    lstat: (name, { cwd }) => stat(join(cwd, name)),
    contains: (root, p) => dirname(p) === root,
    processPath: (p) => p,
    stat,
    readBytes: (p) => readFile(p),
    async writeText(target, value, intent, signal, context) {
      assert.equal(context, policy)
      if (intent.kind === 'replaceIfVersion') assert.equal((await stat(target)).version, intent.version)
      await writeFile(target, value, { flag: intent.kind === 'createIfAbsent' ? 'wx' : 'w', signal })
      return { after: value }
    },
  }
  const scope = { session: 'local', fs, policy }
  const office = new Office()
  async function run(req, session = scope.session, service = office) {
    const reply = await service.run({ ...scope, session }, req)
    assert.equal(reply.ok, true, reply.error)
    return reply.state
  }
  return { scope, run, root, file, office }
}

test('only the visible proposal can apply, and undo survives a restart without reusing a revision', async (t) => {
  const { scope, run, file, office } = await setup(t)
  const { revision } = await run(create)
  const first = await run(propose(revision))
  const latest = await run(propose(revision, '定稿'))
  assert.equal((await office.run(scope, approve(first))).ok, false)
  assert.equal((await run(read, 'other')).pending, undefined)
  assert.equal((await office.run({ ...scope, session: 'other' }, approve(latest))).ok, false)
  assert.equal(JSON.parse(await readFile(file)).draft.markdown, '原稿')
  const saved = await run(approve(latest))
  assert.equal(saved.view.markdown, '定稿')
  const restarted = new Office()
  const undo = await run({ action: 'undo', path, revision: saved.revision }, scope.session, restarted)
  assert.equal(undo.view.markdown, '原稿')
  assert.notEqual(undo.revision, revision)
  assert.equal(undo.canUndo, false)
  assert.equal((await restarted.run(scope, propose(revision))).ok, false)
})

test('concurrent sessions cannot overwrite one another or apply across an external edit', async (t) => {
  const { scope, run, file, office } = await setup(t)
  const { revision } = await run(create)
  const a = await run(propose(revision))
  const b = await run(propose(revision, '其他'), 'other')
  const results = await Promise.all([
    office.run(scope, approve(a)),
    office.run({ ...scope, session: 'other' }, approve(b)),
  ])
  assert.equal(results.filter((r) => r.ok).length, 1)
  const pending = await run(propose((await run(read)).revision, '再改'))
  const external = JSON.parse(await readFile(file))
  external.draft.markdown = '外部编辑'
  await writeFile(file, JSON.stringify(external))
  assert.equal((await office.run(scope, approve(pending))).ok, false)
  const fresh = await run(read)
  assert.equal(fresh.view.markdown, '外部编辑')
  assert.equal(fresh.pending, undefined)
})

test('exports use only the saved version, reject invalid destinations, and never overwrite', async (t) => {
  const { scope, root, run, office } = await setup(t)
  const { revision } = await run(create)
  await run(propose(revision))
  const md = { action: 'export', path, revision, format: 'md', output: 'copy.md' }
  await run(md)
  assert.equal(await readFile(join(root, 'copy.md'), 'utf8'), '原稿')
  const binary = { ...md, format: 'docx', output: 'copy.docx' }
  await run(binary)
  for (const bad of [
    create,
    md,
    binary,
    { ...md, output: '../a.md' },
    { ...md, format: 'js', output: 'a.js' },
    { ...md, format: 'xlsx', output: 'a.xlsx' },
    { ...read, path: 'a/b.openlark.json' },
  ]) {
    assert.equal((await office.run(scope, bad)).ok, false)
  }
  scope.policy.mode = 'read-only'
  assert.deepEqual((await run(read)).view, draft)
  for (const req of [{ ...binary, output: 'new.docx' }, approve(await run(read))]) {
    assert.equal((await office.run(scope, req)).ok, false)
  }
})

test(
  'symlinks and canceled requests do not reach writes',
  { skip: process.platform === 'win32' },
  async (t) => {
    const { scope, office, run, root, file } = await setup(t)
    assert.equal((await office.run({ ...scope, signal: AbortSignal.abort() }, create)).ok, false)
    await run(create)
    const alias = 'linked.openlark.json'
    await symlink(file, join(root, alias))
    assert.equal((await office.run(scope, { ...read, path: alias })).ok, false)
  },
)

test('model tools cannot request approval through extra arguments and emit only JSON metadata', async (t) => {
  const { scope } = await setup(t)
  const tools = new Map()
  let route
  apply({
    fs: scope.fs,
    sandboxPolicy: { resolve: () => scope.policy },
    tools: { register: (def) => tools.set(def.name, def) },
    inject: (required, fn) => {
      assert.deepEqual(required, ['connection', 'sessionController'])
      fn({
        effect: (fn) => fn(),
        connection: { fetch: { register(def) { route = def } } },
        sessionController: {
          resolveAgent: async (id) => id === scope.session ? { agent: { session: { id } } } : { error: 'missing' },
        },
      })
    },
  })
  assert.deepEqual(
    [...tools.keys()],
    ['openlark_create', 'openlark_read', 'openlark_propose', 'openlark_export'],
  )
  const exec = { agent: { session: { id: scope.session } } }
  const { revision } = await tools.get('openlark_create').execute(create, exec)
  const tool = tools.get('openlark_propose')
  const result = await tool.execute(propose(revision), exec)
  assert.ok(result.pending && !('id' in result.pending))
  const meta = tool.output.presentationMeta({}, result)
  assert.deepEqual(meta, JSON.parse(JSON.stringify(meta)))
  assert.equal(route.path, '/api/openlark/request')
  assert.deepEqual(route.methods, ['POST'])
  assert.equal(route.requestBody, 'buffered')
  const cmd = async (request, sessionId = scope.session, mime = 'application/json') => {
    const response = await route.fetch(new Request('http://localhost' + route.path, {
      method: 'POST', headers: { 'content-type': mime }, body: JSON.stringify({ sessionId, request }),
    }))
    assert.equal(response.headers.get('cache-control'), 'no-store')
    return response.json()
  }
  const pending = (await cmd(read)).state
  assert.equal((await cmd(read, 'missing')).ok, false)
  assert.equal((await cmd(approve(pending), scope.session, 'text/plain')).ok, false)
  const reader = tools.get('openlark_read')
  const masked = await reader.execute(approve(pending), exec)
  assert.deepEqual(masked.view, draft)
  assert.deepEqual(JSON.parse(reader.output.render({}, masked)[0].text).view.numberedLines, [[1, '原稿']])
  assert.equal((await cmd(approve(pending))).state.view.markdown, '新稿')

  const sheet = '表格.openlark.json'
  const saved = await tools.get('openlark_create').execute({
    path: sheet, draft: { kind: 'sheet', rows: [['设计', 10], ['开发', 20], ['总额', '=SUM(B1:B2)']] },
  }, exec)
  const suggest = (equals) => tool.execute({
    path: sheet, revision: saved.revision,
    operations: [{ op: 'setCell', a1: 'B1', value: 8 }, { op: 'setCell', a1: 'B2', value: 22 }],
    constraints: [{ a1: 'B3', equals }],
  }, exec)
  const review = async () => (await cmd({ action: 'read', path: sheet })).state
  const fail = await suggest(31)
  assert.equal(fail.pending.blocked, true)
  const blocked = await review()
  assert.equal((await cmd({ ...approve(blocked), path: sheet })).ok, false)
  const ok = await suggest(30)
  assert.deepEqual((await review()).pending.checks, ok.pending.checks)
  assert.deepEqual(ok.pending.checks, [
    { a1: 'B3', label: '总额', expected: 30, actual: 30, passed: true, formula: '=SUM(B1:B2)' },
  ])
})
