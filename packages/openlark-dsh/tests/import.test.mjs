import assert from 'node:assert/strict'
import test from 'node:test'
import { crc32 } from 'node:zlib'
import { exportFile, importOffice, render } from '../dist/engine.js'

// Tiny STORE archive for independent OOXML fixtures the normal exporter would
// never emit (uncached, invalid or external formulas and multiple sheets).
function archive(parts) {
  const files = [], directory = []
  let offset = 0
  for (const [name, text] of Object.entries(parts)) {
    const data = Buffer.from(text)
    const local = Buffer.alloc(30 + name.length)
    local.writeUInt32LE(0x04034b50)
    local.writeUInt16LE(20, 4)
    local.writeUInt32LE(crc32(data), 14)
    local.writeUInt32LE(data.length, 18)
    local.writeUInt32LE(data.length, 22)
    local.writeUInt16LE(name.length, 26)
    local.write(name, 30)
    const central = Buffer.alloc(46 + name.length)
    central.writeUInt32LE(0x02014b50)
    local.copy(central, 6, 4, 30)
    central.writeUInt32LE(offset, 42)
    central.write(name, 46)
    files.push(local, data)
    directory.push(central)
    offset += local.length + data.length
  }
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50)
  end.writeUInt16LE(directory.length, 8)
  end.writeUInt16LE(directory.length, 10)
  end.writeUInt32LE(Buffer.concat(directory).length, 12)
  end.writeUInt32LE(offset, 16)
  return Buffer.concat([...files, ...directory, end])
}

function spreadsheet(cell, extraSheet = '') {
  const ns = 'http://schemas.openxmlformats.org'
  const main = ns + '/spreadsheetml/2006/main'
  const rel = ns + '/officeDocument/2006/relationships'
  const links = (type, target) => `<Relationships xmlns="${ns}/package/2006/relationships">
    <Relationship Id="r1" Type="${rel}/${type}" Target="${target}"/></Relationships>`
  return archive({
    '[Content_Types].xml': `<Types xmlns="${ns}/package/2006/content-types">
      <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>`,
    '_rels/.rels': links('officeDocument', 'xl/workbook.xml'),
    'xl/workbook.xml': `<workbook xmlns="${main}" xmlns:r="${rel}"><sheets>
      <sheet name="报价" sheetId="1" r:id="r1"/>${extraSheet}</sheets></workbook>`,
    'xl/_rels/workbook.xml.rels': links('worksheet', '/xl/worksheets/sheet1.xml'),
    'xl/worksheets/sheet1.xml': `<worksheet xmlns="${main}"><sheetData>
      <row r="1"><c r="A1" t="inlineStr"><is><t>打样</t></is></c><c r="B1" t="n"><v>800.5</v></c></row>
      <row r="2">${cell}</row></sheetData></worksheet>`,
  })
}

test('openpyxl-style inline strings, numeric amounts and formulas with an empty cache survive import', async () => {
  const bytes = spreadsheet('<c r="B2"><f>SUM(B1:B1)</f><v></v></c>')
  const original = Buffer.from(bytes)
  const draft = await importOffice('报价.XLSX', bytes)
  assert.deepEqual(draft.rows, [['打样', 800.5], [null, '=SUM(B1:B1)']])
  assert.equal(render(draft).display[1][1], '800.5')
  assert.deepEqual(bytes, original)
  assert.deepEqual(await importOffice('再次导入.xlsx', await exportFile(draft, 'xlsx')), draft)
})

test('Word headings, paragraphs, list items and table text survive SDK export and import', async () => {
  const markdown = '# 需求说明\n\n基本目标\n\n- 交付样稿\n- [ ] 验收\n\n| 项目 | 单价 |\n| --- | --- |\n| 打样 | 800 |'
  const bytes = await exportFile({ kind: 'doc', markdown }, 'docx')
  const draft = await importOffice('需求.docx', bytes)
  assert.equal(draft.kind, 'doc')
  assert.match(draft.markdown, /# 需求说明.*基本目标.*- 交付样稿.*- \[ \] 验收.*项目.*单价.*打样.*800/s)
  await assert.rejects(importOffice('伪装.xlsx', bytes))
})

test('unsupported spreadsheets fail explicitly instead of importing partial or executable data', async () => {
  await assert.rejects(importOffice('多表.xlsx', spreadsheet('', '<sheet name="二" sheetId="2" r:id="r2"/>')), /单个工作表/)
  for (const cell of [
    '<c r="B2"><f>[Other.xlsx]Other!A1</f><v>0</v></c>',
    '<c r="B2" t="inlineStr"><is><t>=1+2</t></is></c>',
    '<c r="AA2"><v>1</v></c>',
    '<c r="B2" t="e"><v>#REF!</v></c>',
  ]) await assert.rejects(importOffice('测试.xlsx', spreadsheet(cell)))
})

test('corruption, oversized archives, macros and invalid extensions are rejected', async () => {
  const bytes = spreadsheet('')
  bytes[bytes.indexOf('800.5')] ^= 1
  await assert.rejects(importOffice('残缺.xlsx', bytes))
  await assert.rejects(importOffice('损坏.docx', Buffer.from('corrupt')))
  await assert.rejects(importOffice('过大.xlsx', new Uint8Array(2 ** 21 + 1)), /2 MiB/)
  await assert.rejects(importOffice('宏.docx', archive({ 'word/vbaProject.bin': 'data' })), /宏/)
  await assert.rejects(importOffice('宏.xlsm', bytes), /宏/)
  const expanded = spreadsheet('')
  expanded.writeUInt32LE(5 * 1024 * 1024, expanded.indexOf(Buffer.from('PK\x01\x02')) + 24)
  await assert.rejects(importOffice('过大.xlsx', expanded), /解压/)
})
