import assert from 'node:assert/strict'
import {test} from 'node:test'
import {build} from 'esbuild'
import {mkdtemp,readFile,rm,realpath,writeFile} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import {join,resolve} from 'node:path'
import {randomUUID} from 'node:crypto'
import {pathToFileURL} from 'node:url'

async function setup(t) {
  const home=await realpath(await mkdtemp(join(tmpdir(),'ol-handoff-')))
  const prior=process.env.HOME
  process.env.HOME=home
  t.after(async()=>{process.env.HOME=prior;await rm(home,{recursive:true,force:true})})
  const outfile=join(home,'host.mjs')
  await build({stdin:{contents:`
    export {Cloud} from '../openlark-dsh/src/cloud.ts'
    export {Office} from '../openlark-dsh/src/service.ts'
    export {local} from './src/local.ts'
  `,resolveDir:process.cwd()},bundle:true,format:'esm',platform:'node',outfile,plugins:[{
    name:'built-engine',setup(b){b.onResolve({filter:/^\.\/engine\.js$/},()=>({
      path:pathToFileURL(resolve('dist/market/plugins/openlark/dist/engine.js')).href,external:true
    }))}
  }]})
  const {Cloud,Office,local}=await import(pathToFileURL(outfile))
  const {scope}=await local()
  const path='跨端报价.openlark.json'
  const grant={id:randomUUID(),name:'测试用户',bearer:'x'.repeat(43),account:'a'.repeat(64),region:'cn'}
  let value,failed=false,expired=false,sends=0
  const vault={read:async()=>value,add:async v=>{value=v},clear:async id=>{if(value?.id===id)value=undefined}}
  const fetch=async(url,init)=>{
    const u=new URL(url)
    const pair='p'.repeat(43)
    if (u.pathname.endsWith('/start')) return Response.json({pairing_id:pair,verification_uri:u.origin+'/login?device_pairing='+pair})
    if (u.pathname.endsWith('/poll')) return Response.json({status:'approved'})
    if (u.pathname.endsWith('/exchange')) return Response.json({device_token:grant.bearer})
    if (u.pathname.endsWith('/account')) return Response.json({id:randomUUID(),display_name:grant.name})
    if (u.pathname.endsWith('/logout')) return new Response(null,{status:204})
    if(expired) return new Response('private',{status:401})
    if(u.pathname.endsWith('/quota')) return Response.json({used:0,limit:1000000})
    if(u.pathname.endsWith('/files')&&init.method==='POST'){
      sends++
      if(failed)throw Error('network')
      return Response.json({id:randomUUID(),name:'跨端报价.xlsx',size:init.body.length})
    }
    throw Error('unexpected')
  }
  function host(session) {
    const office=new Office(), cloud=new Cloud(office,fetch,'test',vault)
    const context={...scope,session}
    const run=async action=>office.run(context,{path,...action})
    const cmd=(op,args={})=>cloud.run(context,{action:'cloud',tab:'b'.repeat(48),op,...args})
    return {run,cmd,close:()=>cloud.sweep(true),summary:()=>cloud.summary(context),
      recent:()=>office.recent(context),elsewhere:()=>office.recent({...context,policy:{...scope.policy,workspaceRoot:home}})}
  }
  return {home,path,host,grant,vault,expire:()=>expired=true,fail:()=>failed=true,sends:()=>sends}
}
const create={action:'create',draft:{kind:'sheet',rows:[['数量','单价','合计'],[3,200,'=A2*B2']]}}
const propose=(revision,value)=>({action:'propose',revision,operations:[{op:'setCell',a1:'B2',value}]})
const approve=s=>({action:'apply',revision:s.revision,id:s.pending.id})
test('two offices preserve shared revisions and export receipts without crossing the workspace',async t=>{
  const f=await setup(t),a=f.host('agent'),b=f.host('dsh')
  const first=(await a.run(create)).state
  assert.equal((await b.recent())[0].path,f.path)
  assert.deepEqual(await b.elsewhere(),[])
  const aa=(await a.run(propose(first.revision,180))).state
  const bb=(await b.run(propose(first.revision,160))).state
  const results=await Promise.all([a.run(approve(aa)),b.run(approve(bb))])
  assert.equal(results.filter(x=>x.ok).length,1)
  const current=(await b.run({action:'read'})).state
  assert.equal(current.decision,'applied')
  assert.ok(['480','540'].includes(current.view.display[1][2]))
  assert.ok((await b.run({action:'export',revision:current.revision,format:'xlsx'})).ok)
  const fresh=f.host('new')
  assert.equal((await fresh.run({action:'read'})).state.lastExport.file,'unchanged')
  const next=(await fresh.run(propose(current.revision,150))).state
  await fresh.run({...approve(next),action:'discard'})
  assert.equal((await b.run({action:'read'})).state.decision,'discarded')
  await b.run({action:'undo',revision:current.revision})
  const restored=(await fresh.run({action:'read'})).state
  assert.equal(restored.decision,'undone')
  assert.equal(restored.view.display[1][2],'600')
  assert.equal(restored.lastExport.matchesDraft,false)
})
test('restored owner grants rotate UI keys, share verified receipts and invalidate after logout',async t=>{
  const f=await setup(t),a=f.host('a')
  assert.match((await a.summary()).login,/未记住/)
  const {revision}= (await a.run(create)).state
  await a.cmd('login',{region:'cn'})
  const now=Date.now
  let owner
  try {Date.now=()=>now()+6000;owner=(await a.cmd('poll')).account} finally {Date.now=now}
  assert.equal(owner.remembered,true)
  assert.ok((await a.cmd('save',{key:owner.key,path:f.path,revision,native:false})).saved)
  a.close()
  const b=f.host('b')
  assert.equal((await b.summary()).files[0].state,'此版本已保存到云端')
  await b.cmd('observe')
  const account=(await b.cmd('status')).account
  assert.notEqual(account.key,owner.key)
  const summary=await b.summary()
  assert.equal(summary.files[0].state,'此版本已保存到云端')
  assert.ok(!JSON.stringify(summary).includes(f.grant.name))
  assert.ok(!JSON.stringify(summary).includes(f.grant.bearer))
  assert.equal((await b.cmd('quota',{key:owner.key})).ok,false)
  const c=f.host('c')
  await c.cmd('observe')
  assert.ok((await b.cmd('logout',{key:account.key})).ok)
  assert.equal((await c.summary()).login,'未登录')
  assert.deepEqual((await c.summary()).files,[])
  await f.vault.add({...f.grant,id:randomUUID()})
  assert.deepEqual((await c.summary()).files,[])
  const login=(await c.cmd('status')).account
  f.expire()
  assert.equal((await c.cmd('quota',{key:login.key})).reset,true)
  assert.equal(await f.vault.read(),undefined)
  const cache=await readFile(join(f.home,'.openlark-agent','activity.json'),'utf8')
  assert.ok(![f.grant.name,f.grant.bearer,'单价'].some(x=>cache.includes(x)))
})
test('lost upload response survives a restart and cannot be replayed automatically',async t=>{
  const f=await setup(t),a=f.host('a')
  await f.vault.add(f.grant)
  const {revision}=(await a.run(create)).state
  f.fail()
  for(const host of [a,f.host('b')]){
    await host.cmd('observe')
    const {key}=(await host.cmd('status')).account
    assert.equal((await host.cmd('save',{key,path:f.path,revision,native:false})).ok,false)
    assert.match((await host.summary()).files[0].state,/未确认/)
    host.close()
  }
  assert.equal(f.sends(),1)
})
test('model context only conveys completed facts and no account or cloud file names',async()=>{
  const page=await readFile('src/card.html','utf8')
  const payloads=[]
  const sync=new Function('rpc',page.slice(page.indexOf('function syncContext('),page.indexOf('async function action('))+';return syncContext')(
    async (method,data)=>{assert.equal(method,'ui/update-model-context');payloads.push(data.content[0].text)})
  sync('poll',{wait:5000,url:'secret'})
  assert.equal(payloads.length,0)
  sync('apply',{kind:'file',item:{path:'报价',revision:'rev'},view:'secret'})
  sync('transfer',{kind:'result',title:'保存到云端 · 1/2',rows:[{output:'secret'},{uncertain:true,error:'secret'}]})
  sync('poll',{connected:true,account:'secret',region:'cn'})
  assert.equal(payloads.length,3)
  assert.match(payloads[0],/applied/)
  assert.match(payloads[1],/"unknown":1/)
  assert.doesNotMatch(payloads.join(''),/secret/)
})
