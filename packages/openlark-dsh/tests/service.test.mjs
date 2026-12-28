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
      if (!required.includes('connection')) return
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
    ['openlark_recent','openlark_create', 'openlark_read', 'openlark_propose', 'openlark_report', 'openlark_import', 'openlark_export'],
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

test('linked reports bind exact sheet versions, block stale export and recheck proposals on apply', async (t) => {
  const { scope, run, office } = await setup(t)
  const quote = '客户报价.openlark.json'
  const original = await run({ action:'create', path:quote, draft:{kind:'sheet', rows:[['金额',100],['合计','=SUM(B1:B1)']]} })
  const source = { path:quote, revision:original.revision }
  const make = { ...create, source, draft:{kind:'doc', markdown:'合计 {{B2}} 元'} }
  const report = await run(make)
  assert.equal(report.view.markdown,'合计 100 元')
  assert.equal(report.source.stale,false)
  const change = async (rev, value) => {
    const pending = await run({ action:'propose', path:quote, revision:rev, operations:[{op:'setCell',a1:'B1',value}] })
    return run({...approve(pending),path:quote})
  }
  const revised = await change(original.revision, 200)
  assert.equal((await run(read)).source.stale,true)
  assert.equal((await office.run(scope, {...make, path:'过期.openlark.json'})).ok,false)
  const exp = {action:'export', path, revision:report.revision, format:'md'}
  assert.equal((await office.run(scope,exp)).ok,false)
  const sync = revision => run({...propose(report.revision, '合计 {{B2}} 元'), source:{path:quote, revision}})
  const checked = equals => run({...propose(report.revision, '合计 {{B2}} 元'), source:{path:quote, revision:revised.revision},
    constraints:[{a1:'B2', equals}]})
  const mismatch = await checked(199)
  assert.equal(mismatch.pending.blocked, true)
  assert.equal((await office.run(scope,approve(mismatch))).ok,false)
  const pending = await checked(200)
  assert.equal(pending.pending.checks[0].actual,200)
  assert.equal(pending.pending.blocked,false)
  const latest = await change(revised.revision, 300)
  assert.equal((await office.run(scope,approve(pending))).ok,false)
  const updated = await run(approve(await sync(latest.revision)))
  assert.equal(updated.view.markdown,'合计 300 元')
  assert.equal(updated.source.stale,false)
  await run({...exp, revision:updated.revision})
  const undone = await run({action:'undo',path,revision:updated.revision})
  assert.equal(undone.source.stale,true)
  assert.equal(undone.source.revision,original.revision)
})

test('recent files are scoped, persist across host restarts and disappear when no longer present', async (t) => {
  const { scope, run, office, file } = await setup(t)
  const rows = {}
  const unit = {loadAll: async () => ({tables:{workspaces:rows}}), putRecord: async (_, id, entries) => {rows[id]=entries}, close:async()=>{}}
  const mount = async o => {
    let ready
    o.recents.mount({storage:{backend:{get:()=>({kv:{open:async()=>unit}})}},effect:f=>{ready=f()}})
    return await ready
  }
  const close = await mount(office)
  await run(create)
  assert.equal((await office.recent(scope))[0].current, true)
  assert.equal((await office.recent({...scope, session:'new'}))[0].current, false)
  assert.deepEqual(await office.recent({...scope, policy:{...scope.policy,workspaceRoot:'/other'}}), [])
  assert.ok(!JSON.stringify(rows).includes('原稿'))
  await close()
  const restarted = new Office()
  await mount(restarted)
  assert.equal((await restarted.recent(scope))[0].path,path)
  await rm(file)
  assert.deepEqual(await restarted.recent(scope),[])
})

test('import creates a separate checked copy and cannot replace an existing draft', async (t) => {
  const { scope, run, root, office } = await setup(t)
  const { revision } = await run(create)
  const out = await run({ action:'export', path, revision, format:'docx' })
  const data = (await readFile(join(root, out.exported))).toString('base64')
  const copy = {action:'import', name:out.exported, path:'副本.openlark.json', data}
  assert.match((await run(copy)).view.markdown, /原稿/)
  assert.equal((await office.run(scope, copy)).ok,false)
  assert.equal((await office.run(scope, {...copy,path:'其他.openlark.json',data:'broken'})).ok,false)
  assert.equal((await run(read)).revision, revision)
})

test('a client quote is built only from whole brief lines and an explicit sheet range; repricing cannot expand scope', async t => {
  const { run, office, scope } = await setup(t)
  const req = '新需求.openlark.json', quote = '项目报价.openlark.json'
  const sourceDoc = await run({ ...create, path: req, draft: { kind: 'doc',
    markdown: '# 新项目需求\n内部成本保密。\n只交付首页和活动页，不含购买。\n付款方式待确认。{{B2}}' } })
  const original = await run({ action:'create', path:quote,
    draft:{kind:'sheet', rows:[['项目','价格','内部底价'],['设计',100,50],['合计','=SUM(B2:B2)',null]]} })
  const brief = { path:req, revision:sourceDoc.revision, lines:[4,3,3], range:'A1:B3' }
  const request = { ...create, draft:{kind:'doc',markdown:'新增详情页面，首付五成。'},
    brief, source:{path:quote,revision:original.revision} }
  for (const v of [{lines:[]},{lines:[1]},{lines:[2,7]},{range:'A1:D5'},{revision:original.revision}]) {
    assert.equal((await office.run(scope,{...request,brief:{ ...brief,...v }})).ok,false)
  }
  const saved=await run(request)
  assert.deepEqual(saved.brief.lines,[3,4])
  assert.match(saved.view.markdown,/只交付首页和活动页，不含购买。\n\n付款方式待确认。{{B2}}/)
  assert.doesNotMatch(saved.view.markdown,/内部|详情|首付/)
  assert.match(saved.view.markdown,/\| 合计 \| 100 \|/)
  const p = await run({ action:'propose', path:quote, revision:original.revision,
    operations:[{op:'setCell',a1:'B2',value:125}] })
  const changed = await run({...approve(p),path:quote})
  const sync = { ...propose(saved.revision, '新增一个详情页'), source:{path:quote,revision:changed.revision} }
  const updated = await run(approve(await run(sync)))
  assert.equal(updated.view.markdown,saved.view.markdown.replaceAll('100','125'))
  assert.deepEqual(updated.brief,saved.brief)
  const restored = await run({action:'undo',path,revision:updated.revision})
  assert.equal(restored.view.markdown,saved.view.markdown)
  assert.equal(restored.source.stale,true)
  const syncAgain = { ...sync, revision:restored.revision, operations:[] }
  assert.equal((await run(approve(await run(syncAgain)))).view.markdown, updated.view.markdown)
})

test('read verifies a local static export separately from its saved draft, including missing and replaced files', async t => {
  const { run, root } = await setup(t)
  const {revision} = await run(create)
  const output='外发.docx'
  await run({action:'export',path,format:'docx',output,revision})
  assert.deepEqual((await run(read)).lastExport,{name:output,matchesDraft:true,file:'unchanged'})
  await run(approve(await run(propose(revision))))
  assert.deepEqual((await run(read,'another')).lastExport,{name:output,matchesDraft:false,file:'unchanged'})
  await writeFile(join(root,output),'manually edited')
  assert.equal((await run(read)).lastExport.file,'changed')
  await rm(join(root,output))
  assert.equal((await run(read)).lastExport.file,'missing')
  await symlink(join(root,path),join(root,output))
  assert.equal((await run(read)).lastExport.file,'unverified')
})
