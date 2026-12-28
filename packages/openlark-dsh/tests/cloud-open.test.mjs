import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {transform} from 'esbuild'

const file=new URL('../src/client/cloud-open.ts',import.meta.url)
const {code}=await transform(await readFile(file,'utf8'),{loader:'ts',format:'esm'})
const {openSelected}=await import('data:text/javascript;base64,'+Buffer.from(code).toString('base64'))
const items=['one','two','three'].map(id=>({id,name:'同名.xlsx'}))
test('selection uses file ids, runs sequentially, only failed downloads remain for retry',async()=>{
  const called=[]
  let inFlight=false
  const result=await openSelected([...items,items[0]],async id=>{
    assert.equal(inFlight,false)
    inFlight=true
    called.push(id)
    await Promise.resolve()
    inFlight=false
    return id==='two'?{ok:false,error:'文件已移走'}:{ok:true,opened:id+'.openlark.json'}
  },()=>{})
  assert.deepEqual(called,['one','two','three'])
  assert.deepEqual(result.opened,['one.openlark.json','three.openlark.json'])
  assert.deepEqual([...result.remaining],['two'])
  assert.match(result.error,/文件已移走/)
  assert.equal(result.outcomes.size,3)
  assert.equal(result.outcomes.get('two').error,'文件已移走')
  assert.equal(result.outcomes.get('one').output,'one.openlark.json')
})
test('device expiry and transport errors stop the queue without replaying completed files',async()=>{
  for(const reset of [true,false]){
    const result=await openSelected(items,async id=>{
      if(id==='one') return {ok:true,opened:'one'}
      assert.equal(id,'two')
      if(!reset) throw Error('network')
      return {ok:false,error:'请重新登录',reset}
    },()=>{})
    assert.equal(result.reset,reset)
    assert.equal(!!result.outcomes.get('two').uncertain,!reset)
    assert.equal(result.outcomes.get('three').error,'尚未尝试')
    assert.deepEqual(result.opened,['one'])
    assert.deepEqual([...result.remaining],['two','three'])
  }
})
