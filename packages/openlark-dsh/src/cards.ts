import type { Change, Proposal, State, View } from './types.js'

export type Card = {
  action: 'create'|'import'|'propose'|'report'|'export'|'save'|'login'|'open'
  path: string
  revision: string
  kind: 'sheet'|'doc'
  briefPath?: string
  stamp?: string
  lines?: string[]
  rows?: (Change & { label:string })[]
  count?: number
  exported?: string
  note?: string
  budget?: {limit:number; actual:number}
  blocked?: boolean
}

const clip=(s:string,n=90)=>s.length>n?s.slice(0,n)+'…':s
const formatTotal=(s:string)=>/^-?[1-9]\d{3,11}$/.test(s)?Number(s).toLocaleString('zh-CN'):s
const total=/^(?:合计|总计|总价|总额|报价合计|费用合计|total|grand total)(?:[（(].*?[）)])?$/i
// A price in the reminder must come from the linked document itself.
// Only trust an unambiguous total from the generated quote section.
export function linkedPrice(doc:Pick<State,'brief'|'view'>) {
  if (!doc.brief || doc.view.kind!=='doc') return
  const lines=doc.view.markdown.split(/\r?\n/)
  const marker='## 报价明细', at=lines.indexOf(marker)
  if(at<0 || at!==lines.lastIndexOf(marker)) return
  let i=at+1
  while(i<lines.length && !lines[i].trim()) i++
  const prices:string[]=[]
  for(;i<lines.length && lines[i].startsWith('|');i++){
    const cells=lines[i].slice(1,-1).split('|').map(c=>c.trim())
    if(!total.test(cells[0])) continue
    if(!lines[i].endsWith('|') || lines[i].includes('\\')) return
    const values=cells.slice(1).filter(Boolean)
    if(values.length!==1 || !/^-?(0|[1-9]\d{0,11})(\.\d{1,4})?$/.test(values[0])) return
    prices.push(formatTotal(values[0]))
  }
  if(prices.length===1) return prices[0]
}

export function label(view:View, target:string) {
  const match=/^([A-Z])(\d+)$/.exec(target)
  if (view.kind==='doc') return /^L\d+$/.test(target) ? '第 '+target.slice(1)+' 行' : target
  if (!match) return target
  const row=view.display[Number(match[2])-1]
  const col=match[1].charCodeAt(0)-65
  const name=col && row?.[0]
  if (!name) return target
  if (total.test(name.trim())) return name.trim()
  const header=view.display[0]?.[col]
  return header && row!==view.display[0] && !Number.isFinite(Number(header)) ? name+' · '+header : name
}

export function summary(view:View):string[] {
  if (view.kind==='sheet') {
    const last=view.display.findLast(row=>total.test(row[0]?.trim()))
    const value=last?.slice(1).findLast(x=>x.trim()!=='')
    return [view.display.length+' 行 × '+(view.display[0]?.length??0)+' 列',...(last&&value?[clip(last[0]+'  '+formatTotal(value))]:[])]
  }
  const lines=view.markdown.split(/\r?\n/).map(s=>s.trim()).filter(Boolean)
  const text=lines.filter(s=>!s.startsWith('|') && !s.startsWith('#')).map(s=>clip(s,94))
  const amount=lines.findLast(s=>/^\|\s*(?:合计|总计|总价)\s*\|/.test(s))?.split('|').map(s=>s.trim()).filter(Boolean).at(-1)
  const content=[...text.slice(0,amount?2:3),...(amount?['合计  '+clip(formatTotal(amount),40)]:[])]
  return content.length ? content : lines.slice(0,1).map(s=>clip(s))
}

// Keep a small, immutable display snapshot. No approval handle or full draft in metadata.
export function snapshot(action:Card['action'], state:Pick<State,'path'|'view'|'revision'|'exported'|'brief'> & {pending?:Omit<Proposal,'id'>}):Card {
  const {path,revision,view,pending:p}=state
  const result: Card={action,path,revision,kind:view.kind}
  if (action==='report' && state.brief) result.briefPath=state.brief.path
  if (action==='propose' && p) {
    const changes=p.changes.map(c=>({...c,label:clip(label(view,c.target),50),before:clip(c.before),after:clip(c.after)}))
    const main=changes.filter(c=>!c.derived||total.test(c.label))
    const highlights=main.length?main:changes
    const rows=highlights.length<=4?highlights:[...highlights.slice(0,3),highlights.at(-1)!]
    const budget=p.budget
    return {...result,rows,stamp:p.stamp,count:changes.length,blocked:p.blocked,
      ...(budget?{budget}:{}),...(p.warnings.length?{note:clip(p.warnings[0])}:{})}
  }
  return {...result,lines:summary(view),...(state.exported?{exported:state.exported}:{})}
}

// Hosts own the controls. The same small, serializable model drives both renderers.
export type Outcome = {name:string; output?:string; error?:string; uncertain?:boolean}
export function cardKind(action:Card['action']|'status'|'logout'|'result') {
  if (action==='result') return 'result'
  if (action==='propose') return 'change'
  if (['save','open','login','logout','status'].includes(action)) return 'cloud'
  return 'file'
}
export function resultCard(verb:string, rows:Outcome[]) {
  const done=rows.filter(r=>r.output).length
  const retry=rows.flatMap((r,i)=>r.error&&!r.uncertain&&!r.output?[i]:[])
  return {kind:cardKind('result'),title:verb+' · '+done+'/'+rows.length,rows,retry}
}
export function budgetText(budget:Card['budget']) {
  if (!budget) return ''
  const {actual,limit}=budget
  const amount=(v:number)=>v.toLocaleString('zh-CN',{maximumFractionDigits:8})
  return '预算 '+amount(limit)+(actual>limit?' · 超出 ':' · 余 ')+amount(Math.abs(actual-limit))
}
