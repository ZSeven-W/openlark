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
    ['openlark_recent','openlark_cloud','openlark_create', 'openlark_read', 'openlark_propose', 'openlark_report', 'openlark_import', 'openlark_export'],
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
  assert.equal(meta.card.stamp,pending.pending.stamp)
  assert.notEqual(meta.card.stamp,pending.pending.id)
  assert.ok(!JSON.stringify(meta).includes(pending.pending.id))
  assert.ok(!tool.output.render({},result)[0].text.includes(meta.card.stamp))
  assert.equal((await cmd({action:'inspect',path})).state.pending.stamp,meta.card.stamp)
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
    constraints: [{ a1: 'B3', equals }], budget:{a1:'B3',limit:28},
  }, exec)
  const review = async () => (await cmd({ action: 'read', path: sheet })).state
  const fail = await suggest(31)
  assert.equal(fail.pending.blocked, true)
  const failedCard=tool.output.presentationMeta({},fail).card
  assert.deepEqual(failedCard.budget,{limit:28,actual:30})
  assert.equal(failedCard.blocked,true)
  assert.equal(failedCard.rows.length,2)
  assert.equal(failedCard.rows[0].label,'设计')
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
  for(const rewrite of [saved.view.markdown.replace('## 报价明细','## 报价'),saved.view.markdown.replaceAll('100','101')]){
    const rejected=await office.run(scope,propose(saved.revision,rewrite),'model')
    assert.equal(rejected.ok,false)
    assert.match(rejected.error,/保留「报价明细」/)
  }
  assert.equal((await run(read)).pending,undefined)
  const revised=await office.run(scope,propose(saved.revision,saved.view.markdown.replace('付款方式','付款时间')),'model')
  assert.ok(revised.ok && revised.state.pending)
  await run({...approve(revised.state),action:'discard'})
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

async function cloudTest(t, throttle) {
  const {scope,root}=await setup(t)
  const tools=new Map(), files=[], calls=[]
  let route, challenge, limit=1048576, authOK=true, spoof=false, denied=false
  const pair='p'.repeat(43),secret='S'.repeat(43),owner='12345678-1234-1234-1234-123456789012'
  const {createHash,randomUUID}=await import('node:crypto')
  const h=(s,enc)=>createHash('sha256').update(s).digest(enc)
  const send=async (input,init)=>{
    const u=new URL(input), path=u.pathname
    calls.push(path)
    assert.ok(['ol.zseven.cn','sso.zseven.cn','ol.zseven.tech','sso.zseven.tech'].includes(u.hostname))
    assert.equal(init.redirect,'error')
    assert.equal(init.credentials,'omit')
    const headers=new Headers(init.headers)
    if (path.endsWith('/start')) {
      const body=JSON.parse(init.body)
      challenge=body.challenge
      assert.equal(body.challenge_method,'S256')
      assert.equal(headers.has('authorization'),false)
      return Response.json({pairing_id:pair,verification_uri:(spoof?'https://example.com':u.origin)+'/login?device_pairing='+pair,poll_interval_seconds:3})
    }
    if (throttle && path.endsWith(throttle.path) && !throttle.used) {
      throttle.used=true
      return new Response(null,{status:429,headers:throttle.headers})
    }
    if (path.endsWith('/poll')) return Response.json({status:denied?'denied':'approved'})
    if (path.endsWith('/exchange')) {
      assert.equal(h(JSON.parse(init.body).verifier,'base64url'),challenge)
      return Response.json({device_token:secret})
    }
    assert.equal(headers.get('authorization'),'Bearer '+secret)
    if (path.endsWith('/account')) return Response.json({id:owner,username:'测试账号'})
    if (path.endsWith('/logout')) return new Response(null,{status:204})
    assert.equal(headers.get('x-openlark-account'),h('openlark-web/v1/'+owner,'hex'))
    if (!authOK) return new Response('private error '+secret,{status:401})
    if (path.endsWith('/quota')) return Response.json({used:0,limit})
    if (path.endsWith('/files')) {
      if (init.method==='POST') {
        const meta={id:randomUUID(),name:decodeURIComponent(headers.get('x-openlark-name')),size:init.body.length}
        files.push({meta,data:init.body});return Response.json(meta)
      }
      return Response.json(files.map(f=>f.meta))
    }
    const obj=files.find(f=>path.endsWith('/'+f.meta.id))
    if (obj) return new Response(obj.data)
    throw Error('unexpected network path')
  }
  const dispose=[]
  const real=globalThis.fetch
  try {
    globalThis.fetch=send
    apply({fs:scope.fs,sandboxPolicy:{resolve:()=>scope.policy},tools:{register:def=>tools.set(def.name,def)},
      inject:(services,fn)=>{if(services.includes('connection'))fn({
        effect:fn=>dispose.push(fn()),connection:{fetch:{register:def=>{route=def;return async()=>{}}}},
        sessionController:{resolveAgent:async id=>({agent:{session:{id}}})},
      })}})
  } finally {globalThis.fetch=real}
  t.after(async()=>{for (const fn of dispose) await fn()})
  const tab='a'.repeat(48)
  let key
  const cmd=async (command,sessionId='local')=>{
    const request=command.action?command:{...command,action:'cloud',tab:command.tab||tab,key:command.key||key}
    const res=await route.fetch(new Request('https://localhost/api/openlark/request',{method:'POST',
      headers:{'content-type':'application/json'},body:JSON.stringify({sessionId,request})}))
    const text=await res.text()
    assert.ok(!text.includes(secret)&&!text.includes(owner)&&!text.includes('private error'))
    return JSON.parse(text)
  }
  async function connect(region='cn') {
    const result=await cmd({op:'login',region})
    assert.equal(result.ok,true,result.error)
    assert.equal(result.url,'https://sso.zseven.'+region+'/login?device_pairing='+pair)
    assert.ok((await cmd({op:'poll'})).wait>0)
    const now=Date.now
    try {
      Date.now=()=>now()+5000
      const reply=await cmd({op:'poll'})
      key=reply.account?.key
      return reply
    } finally {Date.now=now}
  }
  return {scope,root,cmd,connect,tools,calls,files,expire:()=>authOK=false,full:()=>limit=2,spoof:()=>spoof=true,deny:()=>denied=true}
}
test('model cloud card only prepares an action, scoped SSO and logout never return a bearer',async t=>{
  const {cmd,connect,tools,calls,expire}=await cloudTest(t)
  const state=(await cmd(create)).state
  const tool=tools.get('openlark_cloud')
  const exec={agent:{session:{id:'local'}}}
  assert.deepEqual(await tool.execute({intent:'save',path},exec),{path,revision:state.revision,intent:'save',kind:'doc'})
  assert.deepEqual(await tool.execute({intent:'open',op:'login'},exec),{intent:'open'})
  const guide=JSON.parse(tool.output.render({},{intent:'open'})[0].text)
  assert.match(guide.status,/只有一个.*勾选多份.*不自动回传/)
  assert.equal(calls.length,0)
  assert.equal((await connect()).account.region,'cn')
  assert.equal((await cmd({op:'list',tab:'b'.repeat(48)})).ok,false)
  assert.equal((await cmd({op:'quota',key:'old-login'})).ok,false)
  assert.equal((await cmd({op:'logout'})).ok,true)
  assert.equal((await cmd({op:'list'})).ok,false)
  assert.equal((await connect('tech')).account.region,'tech')
  expire()
  assert.equal((await cmd({op:'list'})).reset,true)
  assert.equal((await cmd({op:'status'})).account,undefined)
})
test('device status backs off after 429 and resumes the same approval without starting over',async t=>{
  for(const [headers,delay] of [[{'retry-after':'19'},19000],[{},60000],[{'retry-after':'invalid'},60000]]) {
    const {cmd,connect,calls}=await cloudTest(t,{path:'/poll',headers})
    const real=Date.now
    let time=real()
    try {
      Date.now=()=>time
      const reply=await connect()
      assert.deepEqual(reply,{ok:true,wait:delay})
      time+=5000+delay-100
      assert.deepEqual(await cmd({op:'poll'}),{ok:true,wait:100})
      assert.equal(calls.filter(path=>path.endsWith('/poll')).length,1)
      time+=100
      assert.equal((await cmd({op:'poll'})).account.region,'cn')
      assert.equal(calls.filter(path=>path.endsWith('/start')).length,1)
      assert.equal(calls.filter(path=>path.endsWith('/exchange')).length,1)
    } finally {Date.now=real}
  }
})
test('a throttle longer than the remaining device lifetime expires without a second poll',async t=>{
  const {cmd,connect,calls}=await cloudTest(t,{path:'/poll',headers:{'retry-after':'900'}})
  const real=Date.now, time=real()
  try {
    Date.now=()=>time
    assert.deepEqual(await connect(),{ok:true,wait:295000})
    Date.now=()=>time+300000
    assert.match((await cmd({op:'poll'})).error,/过期/)
    assert.equal(calls.filter(path=>path.endsWith('/poll')).length,1)
  } finally {Date.now=real}
})
test('a throttled exchange is never repeated by the device polling loop',async t=>{
  const {cmd,connect,calls}=await cloudTest(t,{path:'/exchange'})
  assert.equal((await connect()).ok,false)
  assert.equal((await cmd({op:'poll'})).ok,false)
  assert.equal(calls.filter(path=>path.endsWith('/exchange')).length,1)
})
test('denied and misdirected login requests stay disconnected',async t=>{
  const x=await cloudTest(t)
  x.deny()
  assert.equal((await x.connect()).ok,false)
  x.spoof()
  assert.equal((await x.cmd({op:'login',region:'cn'})).ok,false)
  assert.equal((await x.cmd({op:'status'})).account,undefined)
  assert.ok(!x.calls.some(x=>x.endsWith('exchange')))
})
test('cloud copies round trip actual XLSX, DOCX and draft bytes without overwriting or importing history',async t=>{
  const {cmd,connect,files,root}=await cloudTest(t)
  await connect()
  for(const [i,draft] of [{kind:'sheet',rows:[['金额','两倍'],[500,'=A2*2']]},{kind:'doc',markdown:'# 需求\n\n只做两页'}, {kind:'doc',markdown:'保留\n\n\n原文'}].entries()){
    const path='云样例'+i+'.openlark.json'
    const state=(await cmd({action:'create',path,draft})).state
    const original=await readFile(join(root,path))
    const {saved}=await cmd({op:'save',native:i===2,path,revision:state.revision})
    assert.equal(saved.name,'云样例'+i+['.xlsx','.docx','.openlark.json'][i])
    assert.equal((await cmd({op:'list'})).files.length,i+1)
    const opened=await cmd({op:'open',id:saved.id},'another-session')
    assert.equal(opened.opened,'云样例'+i+' (云端).openlark.json',opened.error)
    const copy=JSON.parse(await readFile(join(root,opened.opened)))
    assert.deepEqual(await readFile(join(root,path)),original)
    assert.ok(!copy.source && !copy.previous)
    if (i===1) assert.ok(copy.draft.markdown.includes('只做两页'))
    else assert.deepEqual(copy.draft,draft)
  }
  assert.deepEqual(Object.keys(JSON.parse(files[2].data)),['schema','draft'])
  files[0].meta.name='../bad.xlsx'
  assert.equal((await cmd({op:'open',id:files[0].meta.id})).ok,false)
  files[1].meta.size++
  assert.equal((await cmd({op:'open',id:files[1].meta.id})).ok,false)
})
test('pending, out-of-date, read-only and over-quota saves send no files',async t=>{
  const {cmd,connect,scope,files,full}=await cloudTest(t)
  await connect()
  const state=(await cmd(create)).state
  const save={op:'save',path,native:true,revision:state.revision}
  assert.equal((await cmd({...save,revision:'old'})).ok,false)
  scope.policy.mode='read-only'
  assert.equal((await cmd(save)).ok,false)
  scope.policy.mode='workspace-write'
  const pending=(await cmd(propose(state.revision))).state
  assert.equal((await cmd(save)).ok,false)
  await cmd({...approve(pending),action:'discard'})
  full()
  assert.equal((await cmd(save)).ok,false)
  assert.equal(files.length,0)
})

test('card inspection does not change recents and a sync cannot replace pending edits',async t=>{
  const {scope,office,run}=await setup(t)
  const {revision}=await run(create)
  const first=await run(propose(revision))
  const before=office.recents.list(scope.policy,scope.session)
  const other=await office.run({...scope,session:'history'},read,'inspect')
  assert.equal(other.ok,true)
  assert.equal(other.state.pending,undefined)
  assert.deepEqual(office.recents.list(scope.policy,scope.session),before)
  const refused=await office.run(scope,{...propose(revision,'覆盖'),unlessPending:true})
  assert.equal(refused.ok,false)
  assert.match(refused.error,/待确认/)
  assert.equal((await run(read)).pending.stamp,first.pending.stamp)
  const newer=await run(propose(revision,'另一个预览'))
  assert.notEqual(newer.pending.stamp,first.pending.stamp)
  assert.equal((await office.run(scope,approve(first))).ok,false)
  assert.equal((await run(read)).view.markdown,'原稿')
})

test('model reads scoped receipts without account data, remote listing, transfers or a new card',async t=>{
  const {cmd,connect,calls,tools,files,expire}=await cloudTest(t)
  const tool=tools.get('openlark_cloud')
  const execute=(args,id='local')=>tool.execute(args,{agent:{session:{id}}})
  const query=async (id='local')=>{
    const count=calls.length
    const result=await execute({intent:'status'},id)
    assert.equal(calls.length,count)
    assert.deepEqual(tool.output.presentationMeta({},result),{})
    assert.doesNotMatch(JSON.stringify(result),/测试账号|openlark\.json|Bearer|secret|revision|sessionId|device|原稿|12345678-/)
    return result
  }
  assert.equal((await query()).login,'无法确认')
  await cmd({op:'observe'})
  assert.equal((await query()).login,'未登录')
  await cmd({op:'login',region:'cn'})
  assert.match((await query()).login,/等待/)
  await cmd({op:'cancel'})
  assert.equal((await query()).login,'未登录')
  await connect()
  assert.equal((await execute({intent:'login'})).login,'已登录中国大陆站')
  const state=(await cmd(create)).state
  const second={action:'create',path:'费用.openlark.json',draft:{kind:'sheet',rows:[[100]]}}
  await cmd(second)
  for (const name of [path,second.path]) await execute({intent:'save',path:name})
  assert.ok((await query()).files.every(f=>f.state.includes('尚未')))
  const save={op:'save',path,native:false,revision:state.revision}
  assert.ok((await cmd(save)).saved)
  assert.equal(files.length,1)
  const result=await query()
  assert.equal(result.files.length,2)
  assert.deepEqual(result.files.find(f=>f.file==='报价'),{file:'报价',state:'此版本已保存到云端',lastFormat:'docx'})
  assert.deepEqual((await cmd({op:'observe'})).confirmed,[state.revision])
  assert.equal((await query('other')).login,'无法确认')
  await cmd({op:'observe'},'other')
  assert.deepEqual(await query('other'),{intent:'status',login:'已登录中国大陆站',files:[]})
  const pending=(await cmd(propose(state.revision))).state
  assert.match((await query()).files.find(f=>f.file==='报价').preview,/未确认/)
  await cmd(approve(pending))
  assert.match((await query()).files.find(f=>f.file==='报价').state,/旧版.*未回传/)
  await cmd({op:'logout'})
  assert.deepEqual(await query(),{intent:'status',login:'未登录',files:[]})
  await connect('tech')
  assert.deepEqual(await query(),{intent:'status',login:'已登录全球站',files:[]})
  expire()
  await cmd({op:'quota'})
  assert.equal((await query()).login,'未登录')
})
test('status does not trust a different tab or assume an interrupted save succeeded',async t=>{
  const {cmd,connect,tools}=await cloudTest(t,{path:'/files'})
  const query=()=>tools.get('openlark_cloud').execute({intent:'status'},{agent:{session:{id:'local'}}})
  await connect()
  const state=(await cmd(create)).state
  assert.equal((await cmd({op:'save',native:false,path,revision:state.revision})).ok,false)
  assert.match((await query()).files[0].state,/结果未确认/)
  await cmd({op:'observe',tab:'b'.repeat(48)})
  assert.deepEqual(await query(),{intent:'status',login:'未登录',files:[]})
})

test('desktop workspace import is explicit, leaves the original alone and rejects links or directories',async t=>{
  const {scope,root,run}=await setup(t)
  const tools=new Map()
  apply({fs:scope.fs,sandboxPolicy:{resolve:()=>scope.policy},tools:{register:d=>tools.set(d.name,d)},inject(){}})
  const exec={agent:{session:{id:scope.session}}}
  const original=await run(create)
  const name='原文.docx'
  await run({action:'export',path,format:'docx',revision:original.revision,output:name})
  const bytes=await readFile(join(root,name))
  const imp=args=>tools.get('openlark_import').execute(args,exec)
  await assert.rejects(imp({name}),/上传/)
  assert.equal((await imp({name,workspace:true})).view.markdown.trim(),'原稿')
  assert.deepEqual(await readFile(join(root,name)),bytes)
  await symlink(join(root,name),join(root,'链接.docx'))
  for(const bad of ['../原文.docx','链接.docx','file.pdf','/tmp/原文.docx','缺失.xlsx'])
    await assert.rejects(imp({name:bad,workspace:true}))
})
