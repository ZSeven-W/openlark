/** Only data crosses the DSH tool / sidebar boundary. Formula strings include "=". */
export type Cell = string | number | boolean | null
export type Draft = { kind: 'doc'; markdown: string } | { kind: 'sheet'; rows: Cell[][] }
export type Operation =
  | { op: 'setCell'; a1: string; value: Cell }
  | { op: 'replaceLine'; before: string; text: string }
  | { op: 'setLine'; line: number; before: string; text: string } // one-based, checked against original
  | { op: 'append'; text: string }
  | { op: 'replaceMarkdown'; markdown: string }
export type Constraint = { a1: string; equals: number }
export type CheckResult = { a1: string; label: string; expected: number; actual: Cell; passed: boolean; formula?: string }
export type Change = { target: string; before: string; after: string; derived?: boolean }
export type View = { kind: 'doc'; markdown: string } | { kind: 'sheet'; rows: Cell[][]; display: string[][] }
export type Format = 'md' | 'docx' | 'csv' | 'xlsx'
export type Source = { path: string; revision: string }
export type Brief = Source & { lines: number[]; range: string }
export type Receipt = { name: string; revision: string; digest: string }
export type Recent = { path: string; kind: Draft['kind']; current: boolean; at: number; sourcePath?: string }
export type Proposal = { id: string; stamp:string; budget?:{limit:number;actual:number}; changes: Change[]; checks: CheckResult[]; warnings: string[]; blocked: boolean }
export type State = {
  path: string
  revision: string
  canUndo: boolean
  decision?: 'applied'|'discarded'|'undone'
  view: View
  pending?: Proposal
  exported?: string
  lastExport?: { name: string; matchesDraft: boolean; file: 'unchanged' | 'changed' | 'missing' | 'unverified' }
  brief?: Brief
  source?: Source & { stale: boolean }
}
export type Request =
  | { action: 'create'; path: string; draft: Draft; source?: Source; brief?: Brief }
  | { action: 'import'; path: string; name: string; data: string }
  | { action: 'read'; path: string }
  | { action: 'propose'; path: string; revision: string; operations: Operation[]; unlessPending?:boolean; budget?:{a1:string;limit:number}; constraints?: Constraint[]; source?: Source }
  | { action: 'apply' | 'discard'; path: string; revision: string; id: string }
  | { action: 'undo'; path: string; revision: string }
  | { action: 'export'; path: string; revision: string; format: Format; output?: string }
export type Reply = { ok: true; state: State } | { ok: false; error: string }

export type Region = 'cn' | 'tech'
export type CloudAccount = {region: Region; name: string; key: string; remembered?:boolean}
export type CloudFile = {id:string;name:string;size:number}
export type CloudCommand =
  | {op:'status'|'observe'|'cancel'|'poll'}
  | {op:'login';region:Region}
  | {op:'quota'|'logout'|'list';key:string}
  | {op:'open';key:string;id:string}
  | {op:'save';key:string;path:string;revision:string;native:boolean}
export type CloudAction = CloudCommand & {action:'cloud';tab:string}
export type CloudReply = {ok:false;error:string;reset?:boolean} | {ok:true;account?:CloudAccount;url?:string;wait?:number;confirmed?:string[]
  usage?:{used:number;limit:number};files?:CloudFile[];saved?:CloudFile;opened?:string}
