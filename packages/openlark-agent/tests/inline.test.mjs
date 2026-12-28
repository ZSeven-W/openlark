import test from 'node:test'
import assert from 'node:assert/strict'
import { build } from 'esbuild'

const { outputFiles } = await build({
  entryPoints: ['src/inline.ts'],
  platform: 'node',
  format: 'esm',
  bundle: true,
  write: false,
})
const { inlineCards } = await import(
  'data:text/javascript;base64,' + Buffer.from(outputFiles[0].contents).toString('base64')
)

function fixture() {
  let key = 'mine',
    opened = []
  const calls = [],
    uncertain = new Set()
  const items = ['报价', '方案', '确认函'].map((name, i) => ({
    path: name + '.openlark.json',
    revision: name,
    view: { kind: i ? 'doc' : 'sheet' },
  }))
  const files = items.map((s, i) => ({ id: 'remote_' + i, name: '同名.docx', size: 20 }))
  async function remote(cmd) {
    if (cmd.op === 'status') return { account: { key, name: 'owner', region: 'cn' } }
    if (cmd.op === 'quota') return { usage: { used: 100, limit: 1024 } }
    if (cmd.op === 'list') return { files }
    const id = cmd.id ?? cmd.path
    calls.push(id)
    if (id === items[1].path) {
      uncertain.add(id)
      throw Error('未收到回执')
    }
    if ((id === 'remote_1' || id === items[2].path) && calls.filter((x) => x === id).length === 1)
      throw Error('未开始')
    if (cmd.op === 'save') return { saved: { name: id } }
    return { opened: id + '.openlark.json' }
  }
  const app = inlineCards(
    async () => assert.fail(),
    remote,
    (paths) => (opened = paths),
    async (s) => (uncertain.has(s.path) ? 'uncertain' : undefined),
  )
  return { items, calls, opened: () => opened, changeAccount: () => (key = 'other'), ...app }
}
test('one cloud card filters private data, binds the user selection, and retries only definite failures', async () => {
  const f = fixture()
  const { ref } = f.issue('open', [])
  const click = (op, selection) => f.interact({ ref, op, selection })
  const choices = await click('list')
  assert.equal(choices.files.length, 3)
  assert.ok(!JSON.stringify(choices).includes('mine'))
  assert.ok(!choices.files.some((row) => 'id' in row))
  await assert.rejects(click('transfer', [0, 99]))
  assert.deepEqual(f.calls, [])
  const first = await click('transfer', [0, 1, 0])
  assert.equal(first.kind, 'result')
  assert.deepEqual(first.retry, [1])
  assert.deepEqual(f.opened(), ['remote_0.openlark.json'])
  await assert.rejects(click('transfer', [0]))
  const final = await click('retry')
  assert.deepEqual(f.calls, ['remote_0', 'remote_1', 'remote_1'])
  assert.deepEqual(final.retry, [])
  assert.deepEqual(await click('refresh'), final)
  assert.equal(f.opened().length, 2)
  await assert.rejects(click('retry'))
})
test('account changes abort transfers and an uncertain save is never retried', async () => {
  const f = fixture()
  const { ref } = f.issue('save', f.items)
  const click = (op) => f.interact({ ref, op, selection: [0, 1, 2] })
  await click('refresh')
  f.changeAccount()
  await assert.rejects(click('transfer'), /账号/)
  assert.deepEqual(f.calls, [])
  await click('list')
  const result = await click('transfer')
  assert.equal(result.rows[1].uncertain, true)
  assert.deepEqual(result.retry, [2])
  await click('retry')
  assert.deepEqual(f.calls, [...f.items.map((s) => s.path), f.items[2].path])
  await assert.rejects(click('retry'))
})
