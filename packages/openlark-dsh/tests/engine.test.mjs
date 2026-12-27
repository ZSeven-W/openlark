import assert from 'node:assert/strict'
import test from 'node:test'
import { inflateRawSync } from 'node:zlib'
import { exportFile, normalizeDraft, preview, render } from '../dist/engine.js'

const sheet = (...rows) => ({ kind: 'sheet', rows })
const doc = markdown => ({ kind: 'doc', markdown })
const set = (a1, value) => ({ op: 'setCell', a1, value })
const decode = bytes => new TextDecoder().decode(bytes)
const budget = sheet(['费用', '金额'], ['调研', 12000], ['样品', 8000], ['制作', 10000], ['合计', '=SUM(B2:B4)'])

// Read a local entry from the SDK's generated Office ZIP without a test dependency.
function readXml(bytes, path) {
  const data = Buffer.from(bytes)
  for (let pos = 0; data.readUInt32LE(pos) === 0x04034b50;) {
    const nameEnd = pos + 30 + data.readUInt16LE(pos + 26)
    const start = nameEnd + data.readUInt16LE(pos + 28)
    const end = start + data.readUInt32LE(pos + 18)
    if (data.toString('utf8', pos + 30, nameEnd) === path) {
      const body = data.subarray(start, end)
      return decode(data.readUInt16LE(pos + 8) === 8 ? inflateRawSync(body) : body)
    }
    pos = end
  }
  assert.fail('Missing Office XML ' + path)
}

test('preview reports direct and calculated changes without mutating the draft', () => {
  const update = [set('b3', 6000)]
  const result = preview(budget, update, [{ a1: 'B5', equals: 30000 }])
  assert.deepEqual(result.changes, [
    { target: 'B3', before: '8000', after: '6000' },
    { target: 'B5', before: '30000', after: '28000', derived: true },
  ])
  assert.equal(result.blocked, true)
  assert.match(result.warnings[0], /B5.*30000.*28000/)
  assert.equal(render(budget).display[4][1], '30000')
  assert.equal(render(result.next).display[4][1], '28000')
  assert.equal(preview(budget, [...update, set('B4', 12000)], [{ a1: 'B5', equals: 30000 }]).blocked, false)
})

test('broken, external, volatile and spilling formulas are blocked on preview, creation and export', async () => {
  const original = sheet([1, 2], [3, 4])
  for (const value of ['=A1', '=1/0', '=1+', '=Other!A1', '=Z201', '=RAND()', '=IF(TRUE,B1:B2)', '=HYPERLINK("file:x")']) {
    const result = preview(original, [set('A1', value)])
    assert.equal(result.blocked, true, value)
    assert.match(result.warnings[0], /A1/)
    assert.throws(() => normalizeDraft(result.next))
    await assert.rejects(exportFile(result.next, 'xlsx'))
  }
})

test('sheet edits are bounded, rectangular and atomic', () => {
  const original = sheet([7], [5, 6])
  const { next } = preview(original, [set('C3', '=A1+A2')])
  assert.deepEqual(next.rows, [[7, null, null], [5, 6, null], [null, null, '=A1+A2']])
  assert.equal(render(next).display[2][2], '12')
  for (const a1 of ['A0', 'B201', 'AA1', 'X1:X2', '$A1', 'A1 ']) {
    assert.throws(() => preview(original, [set('A1', 8), set(a1, 10)]))
  }
  assert.deepEqual(original, sheet([7], [5, 6]))
  assert.throws(() => preview(original, [{ op: 'append', text: 'x' }]))
  assert.throws(() => preview(original, [set('A1', 8)], [{ a1: 'A1', equals: NaN }]))
})

test('a type-only change is visible in review and affects the numeric total', () => {
  const { changes } = preview(budget, [set('B3', '8000')])
  assert.deepEqual(changes, [
    { target: 'B3', before: '8000', after: '"8000"' },
    { target: 'B5', before: '30000', after: '22000', derived: true },
  ])
})

test('input validation rejects oversized or unsafe values', () => {
  for (const input of [
    null, {}, sheet(), sheet(...Array(201).fill([])), sheet(Array(27).fill(0)),
    sheet([Infinity]), sheet([NaN]), sheet([Number.MAX_SAFE_INTEGER + 1]), sheet([{}]),
    sheet(['x'.repeat(2049)]), doc('x'.repeat(32769)), doc('a\u0000b'), doc('\ud800'),
  ]) assert.throws(() => normalizeDraft(input))
  assert.throws(() => preview(budget, []))
  assert.throws(() => preview(budget, Array(201).fill(set('A1', 'x'))))
})

test('CSV contains calculated values, protects formula-like text and preserves real negatives', async () => {
  const data = sheet(['0012', '123456789123456789', '@text', ' =5+1', '+cmd', '-cmd', -4, '=IF(1,"=cmd","")', 'a,b'])
  assert.deepEqual(render(data).display[0].slice(0, 2), data.rows[0].slice(0, 2))
  assert.equal(decode(await exportFile(data, 'csv')), `0012,123456789123456789,'@text,' =5+1,'+cmd,'-cmd,-4,'=cmd,"a,b"`)
  assert.match(decode(await exportFile(budget, 'csv')), /合计,30000/)
  await assert.rejects(exportFile(data, 'docx'))
})

test('XLSX carries editable formulas with cached results and keeps IDs as plain text', async () => {
  const xlsx = await exportFile(preview(budget, [set('A6', '0012')]).next, 'xlsx')
  const xml = readXml(xlsx, 'xl/worksheets/sheet1.xml')
  assert.ok(xml.includes('<f>SUM(B2:B4)</f><v>30000</v>'))
  assert.ok(xml.includes('<c r="A6" t="s">'))
  assert.match(readXml(xlsx, 'xl/sharedStrings.xml'), /0012/)
})

test('one-based edits preserve Markdown spacing, CRLF and UTF-8 on disk', async () => {
  const source = doc('# 验收 📎\r\n\r\n- [ ] 模板  \r\n')
  const result = preview(source, [{ op: 'setLine', line: 3, text: '- [x] 模板  ' }, { op: 'append', text: '结束' }])
  assert.equal(result.changes[0].target, 'L3')
  assert.equal(decode(await exportFile(result.next, 'md')), '# 验收 📎\r\n\r\n- [x] 模板  \r\n结束')
  assert.deepEqual(preview(source, [{ op: 'replaceMarkdown', markdown: '新文档' }]).next, doc('新文档'))
  const edit = preview(doc('正文'), [{ op: 'replaceMarkdown', markdown: '正文\n' }]).changes[0]
  assert.notEqual(edit.before, edit.after)
  assert.throws(() => preview(source, [{ op: 'setLine', line: 0, text: 'x' }]))
  assert.throws(() => preview(source, [{ op: 'setLine', line: 1, text: 'x\ny' }]))
  assert.throws(() => preview(source, [set('A1', 1)]))
  await assert.rejects(exportFile(source, 'xlsx'))
})

test('DOCX has a single heading and a visible task checkbox', async () => {
  const xml = readXml(await exportFile(doc('# 样品验收\n\n- [ ] 确认版本'), 'docx'), 'word/document.xml')
  assert.equal(xml.match(/样品验收/g)?.length, 1)
  assert.match(xml, /Heading1/)
  assert.match(xml, /☐.*确认版本/s)
})
