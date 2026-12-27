/** Only data crosses the DSH tool / sidebar boundary. Formula strings include "=". */
export type Cell = string | number | boolean | null
export type Draft = { kind: 'doc'; markdown: string } | { kind: 'sheet'; rows: Cell[][] }
export type Operation =
  | { op: 'setCell'; a1: string; value: Cell }
  | { op: 'setLine'; line: number; text: string } // one-based
  | { op: 'append'; text: string }
  | { op: 'replaceMarkdown'; markdown: string }
export type Constraint = { a1: string; equals: number }
export type Change = { target: string; before: string; after: string; derived?: boolean }
export type View = { kind: 'doc'; markdown: string } | { kind: 'sheet'; rows: Cell[][]; display: string[][] }
export type Format = 'md' | 'docx' | 'csv' | 'xlsx'
export type Proposal = { id: string; changes: Change[]; warnings: string[]; blocked: boolean }
export type State = {
  path: string
  revision: string
  canUndo: boolean
  view: View
  pending?: Proposal
  exported?: string
}
export type Request =
  | { action: 'create'; path: string; draft: Draft }
  | { action: 'read'; path: string }
  | { action: 'propose'; path: string; revision: string; operations: Operation[]; constraints?: Constraint[] }
  | { action: 'apply' | 'discard'; path: string; revision: string; id: string }
  | { action: 'undo'; path: string; revision: string }
  | { action: 'export'; path: string; revision: string; format: Format; output?: string }
export type Reply = { ok: true; state: State } | { ok: false; error: string }
