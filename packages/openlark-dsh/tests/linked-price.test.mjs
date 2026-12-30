import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { transform } from 'esbuild'

const source=await readFile(new URL('../src/cards.ts',import.meta.url),'utf8')
const {code}=await transform(source,{loader:'ts',format:'esm'})
const {linkedPrice}=await import('data:text/javascript;base64,'+Buffer.from(code).toString('base64'))
const body='## 报价明细\n\n| 交付项 | 金额 |\n| --- | --- |\n| 设计 | 9000 |\n| 合计 | 29500 |'
const doc=markdown=>({brief:{range:'A1:B3'},view:{kind:'doc',markdown}})

test('linked price comes from the saved quotation, never a paragraph or a second table',()=>{
  assert.equal(linkedPrice(doc('预算 30000\n'+body+'\n\n| 合计 | 28000 |')),'29,500')
  assert.equal(linkedPrice(doc(body.replace('29500','0'))),'0')
  assert.equal(linkedPrice(doc(body.replace('29500','600.50'))),'600.50')
})

test('the reminder omits ambiguous, missing, unlinked or nonnumeric totals',()=>{
  for(const s of ['| 合计 | 100 |',body+'\n'+body,body+'\n| 总计 | 59000 |',body.replace('29500','待定'),body.replace('29500','1 | 2'),body.replace('合计','数量')])
    assert.equal(linkedPrice(doc(s)),undefined)
  assert.equal(linkedPrice({view:doc(body).view}),undefined)
})
