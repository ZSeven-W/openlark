import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { transform } from 'esbuild'

const source = await readFile(new URL('../src/office-turn.ts', import.meta.url), 'utf8')
const { code } = await transform(source, { loader: 'ts', format: 'esm' })
const { installOfficeTurns } = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'))

const sheet = { path: '海风书店-报价.openlark.json', kind: 'sheet', current: true }
const doc = { path: '海风书店-改版方案.openlark.json', kind: 'doc', current: true, sourcePath: sheet.path }
const read = ['openlark_read', 'openlark_recent']
const work = [...read, 'openlark_propose', 'openlark_import', 'openlark_report', 'openlark_export', 'present', 'ask_user_question']
const all = [...work, 'bash', 'read', 'write', 'run_code', 'grep']
const file = (name, bytes = 10) => ({ type: 'file', attachment: { name, bytes } })

function host(cloudActive=false) {
  const hooks = {}
  let dispose
  const mode = installOfficeTurns({
    on: (name, fn) => { hooks[name] = fn },
    effect: fn => { dispose = fn() },
  }, agent => agent.recent, ()=>cloudActive)
  function session(recent = [sheet, doc], names = all) {
    let visible = names
    const definitions = names.map(name => ({ name }))
    const agent = {
      recent, session: { id: 'same-id' }, ctx: { tools: {
        definitions: () => definitions,
        get: (name, target) => target === agent && definitions.find(d => d.name === name),
        restrict({ allow }) {
          visible = allow
          return () => { visible = names }
        },
      } },
    }
    return {
      agent, visible: () => visible, mode: () => mode(agent.session),
      send(text, attachments = [], turn = 1, kind = 'user') {
        const message = { source: { kind }, content: [{ type: 'text', text }, ...attachments] }
        hooks['agent/inbox/claimed']({ agent, message, turn })
      },
      event: type => hooks['session/event'](agent.session, { type }),
      close: () => hooks['session/disposed'](agent.session),
    }
  }
  return { session, dispose }
}

const prompts = [
  '客户想把视觉设计的单价降到 4500，数量不变。省下来的都补到前端，测试费别动。总价必须还是 29000，帮我校验一下，先把改动给我看。',
  '报价已经确认了。结合刚才的报价和这份需求，帮我写一份给海风书店的简短改版方案。写清交付范围、两个时间节点、各项费用和总价。别编联系人和付款条件，给我一份能继续编辑的文档。',
  '接着做海风书店的项目。客户让测试验收再加 500 元，其他不动。帮我在报价表里改好，算一下离 3 万预算还差多少。先给我看改动，等我点确认。',
  '报价我点确认了。按最新报价同步客户方案，验收费和总价都核对一下。活动页只写查找活动和预约到店，不承诺单独做详情页。其他内容保持原样，我看过再保存。',
  '方案改好了，帮我把最终报价导出成 Excel，方案导出成 Word，文件名都带上海风书店。',
  '海风书店这份方案，如果我明天又改了报价表，方案正文和今天导出的 Word 会跟着变吗？帮我核实一下，下次应该怎么操作？先别动文件。',
]

test('six office requests, including attachments and project continuation in a new session', () => {
  const { session } = host()
  const steps = [
    [[], [file('报价.xlsx')]], [[sheet], [file('需求.docx')]],
    [[{ ...sheet, current: false }, { ...doc, current: false }]], [[sheet, doc]], [[sheet, doc]], [[sheet, doc]],
  ]
  for (const [i, text] of prompts.entries()) {
    const [recent, attachments] = steps[i]
    const s = session(recent)
    s.send(text, attachments)
    assert.equal(s.mode(), i === 5 ? 'read' : 'work', text)
    assert.deepEqual(s.visible(), i === 5 ? read : work)
    s.event('turn/end')
    assert.deepEqual(s.visible(), all)
    assert.equal(s.mode(), undefined)
  }
})

test('hypothetical changes and existing exports are questions, not instructions to edit', () => {
  const s = host().session()
  s.send('如果明天改了海风书店报价，方案正文和今天导出的 Word 会跟着变吗？帮我核实一下')
  assert.deepEqual(s.visible(), read)
  s.send('看一下这份文档是否关联最新报价', [], 2)
  assert.deepEqual(s.visible(), read)
  s.send('如果把报价改成 3500，会自动同步到方案正文吗？', [], 3)
  assert.deepEqual(s.visible(), read)
  s.send('把这张表的设计费改为 600 元', [], 4)
  assert.deepEqual(s.visible(), work)
})

test('previews and separate copies preserve the original but still need office operations', () => {
  for (const text of [
    '不要改内容、另存一份', '先不要保存，给我看改动',
    '报价表不要改内容，另存一份', '请核对报价再改为 600，先不要保存，给我看改动。',
    '文档不要改内容，导出为 Word',
  ]) {
    const s = host().session([text.includes('文档') ? doc : sheet])
    s.send(text)
    assert.deepEqual(s.visible(), work, text)
  }
  const s = host().session()
  s.send('核对报价表，不要另存一份，也不要导出')
  assert.deepEqual(s.visible(), read)
  s.send('先不要保存，给我看改动', [], 2)
  assert.deepEqual(s.visible(), all)
})

test('unrelated, mixed, code, unsupported uploads and ungrounded requests retain host tools', () => {
  for (const [text, files, recent] of [
    ['给报价表写单元测试'], ['检查导出 Word 的代码，再更新报价表'],
    ['核实一下报价，再用 Python 算一下总价'], ['请给这个项目写一份部署方案'],
    ['今天有什么新闻？', [file('报价.xlsx')]], ['打开附件看看', [file('需求.pdf')]],
    ['请导入这张表', [file('报价.xlsx', 2 ** 21 + 1)]], ['帮我检查报价表', [file('a.xlsx'), file('b.zip')]],
    ['看看海风书店的报价', [], []], ['把这张表改为 200', [], [doc]],
    ['把报价降到 700', [], [{ ...sheet, current: false }]], ['核实一下当前时间'],
    ['请检查 Excel 是否支持自动保存'], ['看看 Word 的版本'], ['看看今天的股票报价'],
    ['检查报价的组件并修改样式'], ['核实一下这份文档是否支持多人在线编辑'], ['这份方案如何？'], ['请帮我写一份旅行方案'], ['核实一下 Word 版本，看看安装目录'],
  ]) {
    const s = host().session(recent)
    s.send(text, files)
    assert.deepEqual(s.visible(), all, text)
    assert.equal(s.mode(), undefined, text)
  }
})

test('only explicit user messages, isolated by session identity, with steering and disposal cleanup', () => {
  const { session, dispose } = host()
  const a = session(), b = session(), child = session()
  child.agent.session.header = { origin: 'subagent' }
  child.send(prompts[5])
  assert.deepEqual(child.visible(), all)
  a.send(prompts[5], [], 1, 'runtime-context')
  assert.deepEqual(a.visible(), all)
  a.send(prompts[5])
  b.send(prompts[4])
  assert.deepEqual(a.visible(), read)
  assert.deepEqual(b.visible(), work)
  a.send('顺便帮我改一下代码')
  a.send(prompts[5])
  assert.deepEqual(a.visible(), all)
  assert.deepEqual(b.visible(), work)
  a.send(prompts[5], [], 2)
  a.close()
  assert.deepEqual(a.visible(), all)
  b.event('turn/start')
  assert.deepEqual(b.visible(), all)
  b.send(prompts[4], [], 2)
  dispose()
  assert.deepEqual(b.visible(), all)
})

test('missing services and unavailable tools leave ordinary chat untouched', () => {
  assert.equal(installOfficeTurns({}, () => [])({}), undefined)
  const s = host().session([sheet], ['bash', 'openlark_recent'])
  s.send(prompts[0])
  assert.deepEqual(s.visible(), ['bash', 'openlark_recent'])
  const b = host().session()
  b.agent.ctx.tools.restrict = () => { throw new Error('unavailable') }
  b.send(prompts[5])
  assert.equal(b.mode(), undefined)
  assert.deepEqual(b.visible(), all)
})

test('cloud actions and a natural brief request stay in Office without a shell',()=>{
  for (const text of ['从云端打开报价表','请把这份方案保存到 OpenLark 云端','登录 OpenLark','按这份需求做一份能继续编辑的改版方案']) {
    const s=host().session([])
    s.send(text,text.includes('需求')?[file('需求.docx')]:[])
    assert.equal(s.mode(),'work',text)
    assert.equal(s.visible().includes('bash'),false)
  }
})

test('questions about already opened copies restrict to reads, including cross-file checks',()=>{
  for (const text of ['刚从云端打开的两份副本，报价表和方案里的单项、合计、需求和交付日期能对上吗？帮我核对一下，别修改文件。',
    '我确认改动了。帮我检查这份报价的新总价，再和刚打开的方案对比，云端那份会跟着变吗？先别改方案。']) {
    const s=host().session()
    s.send(text)
    assert.deepEqual(s.visible(),read,text)
  }
})

test('quote previews followed by plain-language adjustments stay in Office',()=>{
  for (const [text,files] of [
    ['海风书店的报价要改，视觉设计单价降到 4500，省下来的全部补给前端，测试验收在原价上加 500。总预算 3 万，先给我看看调整后还剩多少，别直接改。',[file('报价.xlsx')]],
    ['测试验收再加 200，其他费用不动。预算还是 3 万，先给我看看。'],
    ['测试验收的费用再增加 200 元，还是 3 万元预算，预览一下。'],
    ['等等，刚才那条先不要确认。测试验收改为 5100 元，其他不变，总预算 3 万，重新给我预览。'],
  ]) {
    const s=host().session()
    s.send(text,files)
    assert.deepEqual(s.visible(),work,text)
  }
})
test('cloud receipt questions are restricted to status while unrelated or new transfers stay separate',()=>{
  const enabled=[...all,'openlark_cloud']
  for (const text of ['我现在登录 OpenLark 了吗？','刚才两份都传上去了吗？','哪份还没保存？','我刚才是不是已经登录成功，两份文件都传上去了？告诉我现在怎么核实，先别再上传。']){
    const s=host(true).session([],enabled)
    s.send(text)
    assert.deepEqual(s.visible(),['openlark_cloud'],text)
  }
  for (const text of ['帮我登录 OpenLark','帮我把方案保存到云端','已经登录了，从云端打开两个文件','帮我调试登录接口成功了吗？']){
    const s=host(true).session([],enabled)
    s.send(text)
    assert.notEqual(s.mode(),'status',text)
  }
  const other=host().session([],enabled)
  other.send('我现在登录了吗？')
  assert.equal(other.mode(),undefined)
})

test('fresh shared workspace uses only OpenLark for cross-host checks, no glob or shell',()=>{
  const names=[...all,'glob']
  const s=host().session([],names)
  s.send('在 OpenLark 接着做松屿1229的项目，核对一下 Excel 和 Word 有没有跟当前稿对上，方案引用的表还有效吗？说清金额和交付时间，不修改。')
  assert.deepEqual(s.visible(),read)
  s.send('接着在 OpenLark 里导出 Excel 和 Word，不修改内容。',[],2)
  assert.deepEqual(s.visible(),work)
  s.send('检查 Antigravity 上次导出的 Excel 和 Word 用了哪段代码',[],3)
  assert.deepEqual(s.visible(),names)
  s.send('继续核对 OpenLark 导出的 Excel 和 Word，只读，不要重新导出。',[],4)
  assert.deepEqual(s.visible(),read)
})
