import assert from 'node:assert/strict'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import { build } from 'esbuild'

const { outputFiles } = await build({
  entryPoints: [fileURLToPath(new URL('../src/recents.ts', import.meta.url))],
  platform: 'node', format: 'esm', bundle: true, write: false,
})
const { Recents } = await import('data:text/javascript;base64,' + Buffer.from(outputFiles[0].contents).toString('base64'))

const policy = { workspaceRoot: '/one', mode: 'workspace-write' }
const path = '纪要.openlark.json'
const state = { path, revision: 'a'.repeat(64), view: { kind: 'doc', markdown: '私有正文' } }
const exported = { name: '预览.docx', revision: state.revision, digest: 'b'.repeat(64) }

async function mount(rows) {
  const cache = new Recents()
  const unit = {
    loadAll: async () => ({ tables: { workspaces: structuredClone(rows) } }),
    putRecord: async (table, key, entries) => {
      assert.equal(table, 'workspaces')
      rows[key] = structuredClone(entries)
    },
    close: async () => {},
  }
  let ready
  cache.mount({
    storage: { backend: { get: () => ({ kv: { open: async () => unit } }) } },
    effect(start) { ready = start() },
  })
  return { cache, close: await ready }
}

test('the latest receipt survives ordinary updates and restarts, scoped by workspace and draft', async () => {
  const rows = {}
  const { cache, close } = await mount(rows)
  const other = { ...policy, workspaceRoot: '/two' }
  await cache.touch(policy, 'first', state, exported)
  const latest = { name: '终稿.md', revision: 'c'.repeat(64), digest: 'd'.repeat(64) }
  await cache.touch(policy, 'first', { ...state, revision: latest.revision }, latest)
  await cache.touch(policy, 'second', { ...state, revision: 'e'.repeat(64) })
  assert.equal(cache.receipt(other, path), undefined)
  assert.equal(cache.receipt(policy, '其他.openlark.json'), undefined)
  assert.ok(!JSON.stringify(rows).includes(exported.digest))
  assert.ok(!JSON.stringify(rows).includes(exported.name))
  await cache.touch(other, 'first', state, exported)
  await close()
  const restarted = await mount(rows)
  assert.deepEqual(restarted.cache.receipt(policy, path), latest)
  assert.deepEqual(restarted.cache.receipt(other, path), exported)
  assert.equal(restarted.cache.list(policy, 'second')[0].current, true)
  await restarted.close()
})

test('receipt input and output are detached, and recent listings include no receipt or digest', async () => {
  const rows = {}
  const { cache, close } = await mount(rows)
  const input = { ...exported, body: '额外正文' }
  await cache.touch(policy, 'private-session', state, input)
  input.digest = '0'.repeat(64)
  cache.receipt(policy, path).name = 'changed.md'
  assert.deepEqual(cache.receipt(policy, path), exported)
  assert.deepEqual(Object.values(rows)[0][0].receipt, exported)
  assert.doesNotMatch(JSON.stringify(rows), /正文|private-session/)
  const [item] = cache.list(policy, 'new-session')
  assert.deepEqual(item, { path, kind: 'doc', current: false, at: item.at })
  await close()
})

test('missing or malformed receipt data never invalidates the recent file', async () => {
  const rows = {}
  const initial = await mount(rows)
  await initial.cache.touch(policy, 'one', state)
  await initial.close()
  const [key] = Object.keys(rows)
  const original = rows[key][0]
  const bad = [undefined, null, 0, {}, [], { ...exported, digest: 'B'.repeat(64) },
    { ...exported, revision: '1'.repeat(63) }, { ...exported, digest: ['a'.repeat(64)] },
    ...['../a.csv', 'dir/a.docx', 'dir\\a.xlsx', 'a.exe', '.hidden.md', 'nul.csv', 'a.md ']
      .map(name => ({ ...exported, name }))]
  rows[key] = bad.map((receipt, i) => ({ ...original, path: i + '.openlark.json', receipt }))
  const { cache, close } = await mount(rows)
  assert.equal(cache.list(policy, 'one').length, bad.length)
  for (const row of rows[key]) assert.equal(cache.receipt(policy, row.path), undefined)
  await cache.touch(policy, 'one', state, bad.at(-1))
  assert.ok(rows[key].every(row => !('receipt' in row)))
  await close()
})

test('all four export formats are accepted and evicted together with the recent item', async () => {
  const cache = new Recents()
  for (const ext of ['xlsx', 'csv', 'docx', 'md']) {
    const receipt = { ...exported, name: '副本.' + ext }
    await cache.touch(policy, 'session', state, receipt)
    assert.deepEqual(cache.receipt(policy, path), receipt)
  }
  for (let i = 0; i < 24; i++) await cache.touch(policy, 'session', { ...state, path: i + '.openlark.json' })
  assert.equal(cache.list(policy, 'session').length, 24)
  assert.equal(cache.receipt(policy, path), undefined)
})
