import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { transform } from 'esbuild'

// Exercise the adapter independently, without bundling another public plugin entry.
const source = await readFile(new URL('../src/attachments.ts', import.meta.url), 'utf8')
const { code } = await transform(source, { loader: 'ts', format: 'esm' })
const { attachOfficeFiles } = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'))

const ref = (name, bytes = 3) => ({ name, bytes, attachmentId: 'sha256:' + 'a'.repeat(64) })
const message = (...refs) => ({
  source: { kind: 'user' },
  content: refs.map(attachment => ({ type: 'file', attachment })),
})

function setup(readFileStream) {
  const events = {}
  let dispose
  const files = attachOfficeFiles({
    inject(keys, install) {
      assert.deepEqual(keys, ['attachments'])
      install({
        on: (key, fn) => { events[key] = fn },
        effect: fn => { dispose = fn() },
        attachments: { readFileStream },
      })
    },
  })
  async function enter(session, messages, turn = 1, decision = { kind: 'enter', messages }) {
    const step = { agent: { session }, messages, turn, signal: new AbortController().signal }
    const result = await events['agent/pre-step'](step, async () => decision)
    assert.equal(result, decision)
  }
  return { files, events, enter, dispose }
}

test('only accepted user uploads are readable by exact leaf name and session identity', async () => {
  const session = { id: 'one' }, other = { id: 'one' }
  const sheet = ref('设计.XLSX')
  const signal = new AbortController().signal
  let calls = 0
  const { files, enter, events } = setup(async function* (attachment, passed) {
    calls++
    assert.equal(attachment, sheet)
    assert.equal(passed, signal)
    yield Uint8Array.of(1)
    yield Uint8Array.of(2, 3)
  })
  const msg = message(sheet, ref('报价.docx'), ref('data.xlsm'), ref('../a.xlsx'), ref('C:\\b.xlsx'))
  msg.content.push({ type: 'image', attachment: ref('图.docx') })
  const otherSource = { ...message(ref('伪造.docx')), source: { kind: 'runtime-context' } }
  const ignored = message(ref('被移除.docx'))
  const decision = { kind: 'enter', messages: [msg, otherSource, message(ref('额外.docx'))] }
  await enter(session, [msg, otherSource, ignored], 1, decision)
  await enter(session, [])
  assert.deepEqual(files.names(session), [sheet.name, '报价.docx'])
  assert.deepEqual(files.names(other), [])
  await assert.rejects(files.read(other, sheet.name))
  for (const name of ['设计.xlsx', '../设计.XLSX', '/设计.XLSX', sheet.attachmentId, '伪造.docx'])
    await assert.rejects(files.read(session, name))
  assert.equal(calls, 0)
  assert.deepEqual(await files.read(session, sheet.name, signal), Uint8Array.of(1, 2, 3))
  events['session/event'](session, { type: 'turn/end' })
  await assert.rejects(files.read(session, sheet.name))
  assert.equal(calls, 1)
})

test('ambiguity, oversized and empty uploads fail closed without opening a stream', async () => {
  const session = {}
  let calls = 0
  const { files, enter, dispose, events } = setup(async function* () { calls++ })
  const n = 2 * 1024 * 1024
  const msg = message(ref('重复.xlsx'), ref('重复.xlsx'), ref('大.xlsx', n + 1), ref('空.xlsx', 0), ref('上限.docx', n))
  await enter(session, [msg], 1, { kind: 'reject' })
  assert.deepEqual(files.names(session), [])
  await enter(session, [msg])
  assert.deepEqual(files.names(session), ['上限.docx'])
  for (const name of ['重复.xlsx', '大.xlsx', '空.xlsx']) await assert.rejects(files.read(session, name))
  assert.equal(calls, 0)
  await enter(session, [message(ref('上限.docx', n + 1))])
  assert.deepEqual(files.names(session), [])
  await enter(session, [message(ref('新.docx'))], 2)
  assert.deepEqual(files.names(session), ['新.docx'])
  events['session/disposed'](session)
  assert.deepEqual(files.names(session), [])
  await enter(session, [msg], 3)
  dispose()
  assert.deepEqual(files.names(session), [])
})

test('rejects truncated, overlong, cancelled and stale in-flight streams', async () => {
  const session = {}
  const controller = new AbortController()
  const { files, enter, events } = setup(async function* (file) {
    if (file.name === '取消.xlsx') controller.abort()
    if (file.name === '过期.xlsx') events['session/event'](session, { type: 'turn/end' })
    yield Uint8Array.of(1, 2, 3)
  })
  await enter(session, [message(ref('短.xlsx', 4), ref('长.xlsx', 2), ref('取消.xlsx'), ref('过期.xlsx'))])
  await assert.rejects(files.read(session, '短.xlsx'))
  await assert.rejects(files.read(session, '长.xlsx'))
  await assert.rejects(files.read(session, '取消.xlsx', controller.signal), { name: 'AbortError' })
  await assert.rejects(files.read(session, '过期.xlsx'))
})
