// Exercise the shipped client loader shape, not live DSH or a model.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'

function plugin(fetch) {
  let client
  const window = {
    __ModuleLoader__: {
      load({ id, factory }) {
        assert.equal(id, '@zseven-w/dsh-openlark')
        client = factory((name) => {
          assert.ok(['react', 'react/jsx-runtime'].includes(name), name)
          return {}
        })
      },
    },
  }
  runInNewContext(readFileSync(new URL('../dist/client.js', import.meta.url), 'utf8'), {
    window,
    fetch,
    EventTarget,
    Event,
    URL,
  })
  return client
}

test('sidebar resource addresses round-trip Unicode and reject unrelated paths', () => {
  const { address, parseAddress, draftPath } = plugin()
  const path = draftPath('五月 报价')
  assert.equal(path, '五月 报价.openlark.json')
  assert.equal(draftPath(path), path)
  const uri = address('s/1', path)
  assert.equal(parseAddress(uri).path, path)
  assert.equal(parseAddress(uri).session, 's/1')
  for (const bad of ['../outside', 'a/b', '.hidden', '  ', 'C:\\docs']) {
    assert.throws(() => draftPath(bad))
    assert.equal(parseAddress(address('s', bad)), undefined)
  }
  assert.equal(parseAddress(uri + '/extra'), undefined)
  assert.equal(parseAddress('dsh-resource://openlark/session/s/%GG'), undefined)
})

test('DSH registration exposes the guide, document tab, OpenLark cards and authenticated Fetch without chat commands', async () => {
  const { apply, address } = plugin(async (route, options) => {
    assert.equal(route, 'api/openlark/request')
    assert.equal(options.mode, 'same-origin')
    assert.equal(options.method, 'POST')
    assert.deepEqual(JSON.parse(options.body), {sessionId: 'abc', request})
    return {ok: true, json: async () => result}
  })
  const tabs = [],
    slots = new Map(),
    path = '讲义.openlark.json'
  const request = { action: 'read', path }
  let result = { ok: true, state: { path, view: { kind: 'doc', markdown: '今天' } } }
  apply({
    uiConversation: {events:{register(def){assert.equal(def.kind,'openlark-results')}}},
    effect: (fn) => fn(),
    slots: {
      inject: (_, fn) => fn(),
      register: (config, body) => {
        assert.equal(typeof body, 'function')
        slots.set(config.key??config.name, config)
      },
    },
    sidebarRightTabs: { register: (tab) => tabs.push(tab) },
  })
  assert.equal(slots.get('openlark').name, 'conversation.chat.commandview')
  assert.equal(slots.get('conversation.chat.turnTail').id,'@zseven-w/dsh-openlark')
  assert.equal(tabs.length, 2)
  const tab = tabs.find((t) => t.canOpen)
  assert.equal(tab.title(address('abc', path)), '讲义')
  assert.ok(tabs.find((t) => t.guide)?.guide.length)
  for (const action of ['create', 'read', 'propose', 'export', 'report', 'import', 'recent', 'cloud']) {
    assert.ok(slots.has('openlark_' + action))
  }
  const { dispatch } = slots.get(tab.id).inject()
  assert.equal((await dispatch('abc', request)).state.view.markdown, '今天')
  result.state.path = 'other.openlark.json'
  assert.equal((await dispatch('abc', request)).ok, false)
  result = { ok: false, error: 'expired' }
  assert.equal((await dispatch('abc', request)).error, 'expired')
})

test('tab-separated paste is atomic, preserves identifiers and uses the selected origin', () => {
  const { pasteGrid, toOperations } = plugin()
  const initial = { A1: '保留', B2: '旧内容' }
  const data = '项目\t金额\r\n0012\t800\r\n合计\t=SUM(C3:C3)\r\n'
  const result = pasteGrid(data, 1, 1, [], initial)
  assert.equal(result.rows, 4)
  assert.equal(result.cols, 3)
  const cells = Object.fromEntries(toOperations(result.edits).map((op) => [op.a1, op.value]))
  assert.deepEqual(cells, {
    A1: '保留',
    B2: '项目',
    C2: '金额',
    B3: '0012',
    C3: 800,
    B4: '合计',
    C4: '=SUM(C3:C3)',
  })
  for (const [text, row, col] of [
    ['a\tb', 0, 25],
    ['a\nb', 199, 0],
    ['1\t2\n3', 0, 0],
    ['"a\tb"\tc', 0, 0],
    ['1\t2\n'.repeat(101), 0, 0],
  ]) {
    assert.throws(() => pasteGrid(text, row, col, [], initial))
  }
  assert.equal(initial.B2, '旧内容')
})

test('closed-turn cards use matched append events, coalesce files and ignore failed or read-only tools', () => {
  let def
  plugin().apply({
    uiConversation:{events:{register(value){def=value}}},
    effect:fn=>fn(), slots:{inject:(_,fn)=>fn(),register(){}}, sidebarRightTabs:{register(){}},
  })
  const turn=7, start={type:'turn/start',data:{turn}}
  let state=def.start(null,{event:start})
  let n=0
  const data=()=>def.buildLocationData({state},'turn')
  const send=(name,meta,isError=false,linked=true)=>{
    const callId=String(++n)
    const call={type:'tool/call',data:{turn,callId,name:'openlark_'+name}}
    const result={type:'tool/result',surfaceOp:'append',data:{turn,meta,message:{isError,source:{callId:linked?callId:'x'}}}}
    assert.ok(def.match(call))
    assert.equal(def.match({...result,surfaceOp:'replace'}),null)
    state=def.update({state},{event:call})
    state=def.update({state},{event:result})
  }
  const path='报价.openlark.json', revision='a'.repeat(64), kind='sheet'
  const card={path,revision,kind,action:'import'}
  send('recent',{})
  send('read',{card})
  send('import',{card},true)
  send('import',{card},false,false)
  send('import',{card:{...card,path:'../报价.openlark.json'}})
  send('propose',{card:{...card,action:'propose'}})
  assert.equal(data(),null)
  send('import',{card})
  send('propose',{card:{...card,action:'propose',stamp:'a'}})
  assert.equal(data().value.length,1)
  assert.equal(data().value[0].stamp,'a')
  const brief={...card,path:'需求.openlark.json',kind:'doc'}
  send('import',{card:brief})
  const report={...brief,action:'report',path:'方案.openlark.json',briefPath:brief.path}
  send('report',{card:report})
  assert.deepEqual(Array.from(data().value,c=>c.action),['propose','report'])
  send('cloud',{...card,intent:'save'})
  send('cloud',{...card,intent:'save'})
  send('cloud',{...report,intent:'save'})
  assert.deepEqual(Array.from(data().value,c=>c.action),['save','save'])
  assert.equal(def.buildLocationData({state},'session'),null)
  send('cloud',{intent:'open'})
  send('cloud',{intent:'open'})
  assert.equal(data().value.length,3)
})

test('shipped UI follows DSH surfaces, foregrounds and interaction colors', () => {
  const bundle = readFileSync(new URL('../dist/client.js', import.meta.url), 'utf8')
  for (const token of ['button-primary-fill', 'button-primary-hover', 'label-primary-foreground',
    'interactive-bg-active', 'interactive-bg-hover', 'link']) {
    assert.ok(bundle.includes('var(--dsw-alias-' + token + ','), token)
  }
  assert.ok(!/--dsw-alias-interactive-primary|#116b5d|#147161/i.test(bundle))
})
