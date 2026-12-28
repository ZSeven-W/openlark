const str = (description: string) => ({ type: 'string', description })
const choice = (...values: string[]) => ({ type: 'string', enum: values })
const path = str('Single draft filename inside ~/OpenLark, including .openlark.json. No directories.')
const revision = str('Exact revision from the last read. Required for preview and export.')
const source = {
  source_path: str('Linked .openlark.json sheet, with {{D5}} style references in document text.'),
  source_revision: str('Exact revision read from the source sheet.'),
}
const tool = (name: string, description: string, properties: object, required: string[]) => ({
  name: 'openlark_' + name,
  description,
  inputSchema: { type: 'object', additionalProperties: false, properties, required },
})
export const tools = [
  tool(
    'files',
    'List the shared OpenLark folder, read a draft, import one Office file or export the saved revision. Never overwrite. Import example: {"action":"import","name":"quote.xlsx"}. New path defaults to quote.openlark.json. For export give path, revision and format.',
    {
      action: choice('list', 'read', 'import', 'export'),
      path,
      revision,
      name: str(
        'For import give this original .xlsx or .docx filename, or optional new output filename for export.',
      ),
      format: choice('xlsx', 'docx', 'md', 'csv'),
    },
    ['action'],
  ),
  tool(
    'create',
    'Create one new draft. Supply exactly one of rows_json or markdown. Preserve user text. For documents optionally link an exact source sheet revision.',
    {
      path,
      rows_json: str(
        'JSON matrix string. Use numbers and Excel formulas like "=SUM(B2:B4)", null for blank.',
      ),
      markdown: str('Exact document text (Markdown).'),
      ...source,
    },
    ['path'],
  ),
  tool(
    'preview',
    'Preview edits in chat, no browser by default. Set review=confirm only to request native human confirmation of a requested change. For an existing proposal omit edits_json. Use review=panel only when explicitly asked to open the full editor.',
    {
      path,
      revision,
      review: choice('preview', 'confirm', 'panel'),
      edits_json: str(
        'JSON array string e.g. [{"op":"setCell","a1":"B4","value":4800}] or [{"op":"replaceLine","before":"exact old line","text":"new line"}].',
      ),
      checks_json: str('Optional JSON array of checks, e.g. [{"a1":"D5","equals":29800}].'),
      ...source,
    },
    ['path', 'revision'],
  ),
  tool(
    'cloud',
    'Check login, private upload receipts and last opened drafts. Other actions only display a panel. Only a person can log in, save selected drafts, select cloud files or log out. Never claim success until status confirms.',
    {
      action: choice('status', 'login', 'save', 'open', 'logout'),
      paths: { type: 'array', items: path, description: 'For save only. List 1–10 exact draft filenames.' },
    },
    ['action'],
  ),
]
export type Call = { name: string; arguments: Record<string, any> }
