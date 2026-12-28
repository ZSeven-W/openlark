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
    'List recent shared drafts, read current content and owner decision after card actions, import one Office file or export the saved revision. Never overwrite. Import example: {"action":"import","name":"quote.xlsx"}. New path defaults to quote.openlark.json. For export give path, revision and format.',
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
      budget_limit:{type:'number',description:'Only a budget explicitly given by the user. Pair with a checked cell.'},
      budget_cell:str('Total cell in checks_json, only with budget_limit.'),
      checks_json: str('Optional JSON array of checks, e.g. [{"a1":"D5","equals":29800}].'),
      ...source,
    },
    ['path', 'revision'],
  ),
  tool(
    'cloud',
    'Check login, private upload receipts and last opened drafts. Other actions only display a confirmation card or manual panel. Only a person can log in, save selected drafts, select cloud files or log out. Never claim success until status confirms.',
    {
      action: choice('status', 'login', 'save', 'open', 'logout'),
      paths: { type: 'array', items: path, description: 'For save only. List 1–10 exact draft filenames.' },
    },
    ['action'],
  ),
]
export type Call = { inline?:boolean; name: string; arguments: Record<string, any> }

export const uri='ui://openlark/office-v2.html'
export const mimeType='text/html;profile=mcp-app'
export const resource={uri,mimeType,name:'OpenLark',description:'文件、变更、私有云和处理结果'}
const meta={ui:{resourceUri:uri},'openai/outputTemplate':uri,'openai/widgetAccessible':true}
const [files,...others]=tools
export const cardTools=[
  tool('files','List drafts shared with DSH and recent paths or read the latest revision and owner decision. Always read again after card actions. For an interactive card use openlark_file.',{action:choice('list','read'),path},['action']),
  {...tool('file','Display a file card. Use show for existing drafts, import for a new Office file, export with exact revision and format.',{...files.inputSchema.properties,action:choice('show','import','export')},['action']),_meta:meta},
  ...others.map(t=>({...t,_meta:meta})),
  {...tool('card','Internal OpenLark view controls only.',{
    ref:str('View reference'),op:choice('refresh','apply','discard','undo','export','prepare','list','login','cancel','poll','logout','transfer','retry'),
    selection:{type:'array',items:{type:'integer'}},region:choice('cn','tech'),
  },['ref','op']),_meta:{ui:{visibility:['app']},'openai/visibility':'private','openai/widgetAccessible':true}},
]
