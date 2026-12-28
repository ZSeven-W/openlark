import assert from 'node:assert/strict'
import test from 'node:test'
import { inflateRawSync } from 'node:zlib'
import { exportFile, normalizeDraft, preview, render } from '../dist/engine.js'

const sheet = (...rows) => ({ kind: 'sheet', rows })
const doc = markdown => ({ kind: 'doc', markdown })
const set = (a1, value) => ({ op: 'setCell', a1, value })
const replaceLine = (before, text) => ({ op: 'replaceLine', before, text })
const setLine = (line, before, text) => ({ op: 'setLine', line, before, text })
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
  assert.deepEqual(result.checks, [
    { a1: 'B5', label: '合计', expected: 30000, actual: 28000, passed: false, formula: '=SUM(B2:B4)' },
  ])
  assert.match(result.warnings[0], /B5.*30000.*28000/)
  assert.equal(render(budget).display[4][1], '30000')
  assert.equal(render(result.next).display[4][1], '28000')
  assert.equal(preview(budget, [...update, set('B4', 12000)], [{ a1: 'B5', equals: 30000 }]).blocked, false)
})

test('the spring quote shows both unchanged safeguards even when only B3 and B4 change', () => {
  const quote = sheet(['春季上新报价'], ['项目', '报价（元）'], ['视觉设计', 10000],
    ['前端开发', 16000], ['测试验收', 4000], ['合计', '=SUM(B3:B5)'])
  const result = preview(quote, [set('B3', 8000), set('B4', 18000)],
    [{ a1: 'b5', equals: 4000 }, { a1: 'B6', equals: 30000 }])
  assert.deepEqual(result.changes.map(change => change.target), ['B3', 'B4'])
  assert.deepEqual(result.checks, [
    { a1: 'B5', label: '测试验收', expected: 4000, actual: 4000, passed: true },
    { a1: 'B6', label: '合计', expected: 30000, actual: 30000, passed: true, formula: '=SUM(B3:B5)' },
  ])
  assert.equal(result.blocked, false)
  assert.deepEqual(result.warnings, [])
})

test('checks preserve zero, return null for missing or broken values, and never omit failed rules', () => {
  const result = preview(sheet(['余额', 5]), [set('B1', 0), set('C1', '=1/0')], [
    { a1: 'B1', equals: 0 }, { a1: 'C1', equals: 0 }, { a1: 'A5', equals: 0 },
  ])
  assert.deepEqual(result.checks, [
    { a1: 'B1', label: '余额', expected: 0, actual: 0, passed: true },
    { a1: 'C1', label: '余额', expected: 0, actual: null, passed: false, formula: '=1/0' },
    { a1: 'A5', label: 'A5', expected: 0, actual: null, passed: false },
  ])
  assert.equal(result.blocked, true)
  assert.deepEqual(preview(budget, [set('B2', 3000)]).checks, [])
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

test('XLSX includes usable row heights and CJK column widths in the DSH preview', async () => {
  const data = sheet(['交付项', '每项报价（元）'], ['设计', 4500], [null, '=B2'])
  const xml = readXml(await exportFile(data, 'xlsx'), 'xl/worksheets/sheet1.xml')
  assert.equal(xml.match(/ht="21" customHeight="1"/g)?.length, 3)
  assert.match(xml, /<col min="2" max="2" width="17"/)
  assert.match(xml, /<f>B2<\/f><v>4500<\/v>/)
})

test('one-based edits preserve Markdown spacing, CRLF and UTF-8 on disk', async () => {
  const source = doc('# 验收 📎\r\n\r\n- [ ] 模板  \r\n')
  const result = preview(source, [setLine(3, '- [ ] 模板  ', '- [x] 模板  '), { op: 'append', text: '结束' }])
  assert.equal(result.changes[0].target, 'L3')
  assert.equal(decode(await exportFile(result.next, 'md')), '# 验收 📎\r\n\r\n- [x] 模板  \r\n结束')
  assert.deepEqual(preview(source, [{ op: 'replaceMarkdown', markdown: '新文档' }]).next, doc('新文档'))
  const edit = preview(doc('正文'), [{ op: 'replaceMarkdown', markdown: '正文\n' }]).changes[0]
  assert.notEqual(edit.before, edit.after)
  assert.throws(() => preview(source, [setLine(0, '', 'x')]))
  assert.throws(() => preview(source, [setLine(1, '# 验收 📎', 'x\ny')]))
  assert.throws(() => preview(source, [set('A1', 1)]))
  await assert.rejects(exportFile(source, 'xlsx'))
})

test('spring meeting regression rejects edits at lines 9 and 10 instead of displacing the two tasks', () => {
  const prefix = '# 春季上新纪要\n\n## 决定\n\n- 上新上线时间：4 月 10 日\n- 预算：3 万元\n\n## 待办\n\n'
  const first = '- [ ] 春禾：周三交付首页样稿（尚未完成）', second = '- [ ] 南舟：周五验收（尚未完成）'
  const done = '- [x] 春禾：周三交付首页样稿', next = '- [ ] 南舟：下周一验收'
  const source = doc(prefix + first + '\n' + second + '\n')
  assert.throws(() => preview(source, [
    { op: 'setLine', line: 9, text: done }, { op: 'setLine', line: 10, text: next },
  ]), /before.*openlark_read/)
  assert.throws(() => preview(source, [setLine(9, first, done), setLine(10, second, next)]), /9.*before.*openlark_read.*春禾/)
  const result = preview(source, [replaceLine(first, done), replaceLine(second, next)])
  assert.deepEqual(result.next, doc(prefix + done + '\n' + next + '\n'))
  assert.deepEqual(result.changes, [
    { target: 'L10', before: first, after: done }, { target: 'L11', before: second, after: next },
  ])
  assert.deepEqual(result.checks, [])
  assert.deepEqual(preview(source, [setLine(10, first, done), setLine(11, second, next)]), result)
  assert.equal(source.markdown, prefix + first + '\n' + second + '\n')
})

test('replaceLine requires an exact unique whole line, retaining spaces and mixed line endings', () => {
  const source = doc('同名\r\n  标题  \n\r\n同名\r\n')
  assert.throws(() => preview(source, [replaceLine('同名', '新')]), /重复.*setLine/)
  assert.throws(() => preview(source, [replaceLine('标题', '新')]), /未找到.*openlark_read/)
  assert.throws(() => preview(source, [replaceLine('  标题  ', '两\n行')]))
  const result = preview(source, [setLine(4, '同名', '尾'), replaceLine('  标题  ', '  新  ')])
  assert.equal(result.next.markdown, '同名\r\n  新  \n\r\n尾\r\n')
  assert.deepEqual(result.changes.map(change => change.target), ['L2', 'L4'])
})

test('batch targets resolve only in the saved original and cannot overlap whole-document replacement', () => {
  const source = doc('甲\n乙')
  const first = replaceLine('甲', '乙')
  assert.equal(preview(source, [first, replaceLine('乙', '丙')]).next.markdown, '乙\n丙')
  assert.throws(() => preview(source, [replaceLine('乙', '丙'), replaceLine('丙', '丁')]), /未找到/)
  assert.throws(() => preview(source, [first, setLine(1, '甲', '丙')]), /合并/)
  assert.throws(() => preview(source, [{ op: 'append', text: '丙' }, replaceLine('丙', '丁')]), /未找到/)
  const whole = { op: 'replaceMarkdown', markdown: '新稿' }
  assert.throws(() => preview(source, [whole, first]), /不能混用/)
  assert.throws(() => preview(source, [setLine(1, '甲', '丁'), whole]), /不能混用/)
})

test('DOCX has a single heading and a visible task checkbox', async () => {
  const xml = readXml(await exportFile(doc('# 样品验收\n\n- [ ] 确认版本'), 'docx'), 'word/document.xml')
  assert.equal(xml.match(/样品验收/g)?.length, 1)
  assert.match(xml, /Heading1/)
  assert.match(xml, /☐.*确认版本/s)
})

test('Word tables render emphasized totals as formatted runs without changing the Markdown draft', async () => {
  const input = doc('| 项目 | 价格 |\n| --- | ---: |\n| SKU_A_01 | 14000 |\n| **合计** | **29500** 元 |')
  const xml = readXml(await exportFile(input, 'docx'), 'word/document.xml')
  assert.doesNotMatch(xml, /\*\*/)
  assert.match(xml, /SKU_A_01/)
  const runs = xml.match(/<w:r>.*?<\/w:r>/gs) || []
  for (const value of ['合计', '29500']) {
    assert.ok(runs.some(run => run.includes(value) && /<w:b[ />]/.test(run)))
  }
  assert.equal(decode(await exportFile(input, 'md')), input.markdown)
})
