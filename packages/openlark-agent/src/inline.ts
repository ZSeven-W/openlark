import { randomUUID } from 'node:crypto'
import { budgetText, cardKind, resultCard, snapshot, type Outcome } from '../../openlark-dsh/src/cards.js'
import type { CloudCommand, CloudFile, CloudReply, Request, State } from '../../openlark-dsh/src/types.js'

type Intent = 'open' | 'save' | 'login' | 'logout' | 'status'
type FileAction = 'create' | 'import' | 'export' | 'propose' | 'report'
type CloudOK = Extract<CloudReply, {ok:true}>
type Entry = {
  items: State[]
  action: Intent | FileAction
  note?: string
  key?: string
  list?: CloudFile[]
  rows?: Outcome[]
  ids?: string[]
  busy?: boolean
  expires:number
}
function requireValue(ok: unknown, message='卡片已变化，请重新打开'): asserts ok {
  if (!ok) throw Error(message)
}

export function inlineCards(
  run:(r:Request)=>Promise<State>,
  remote:(cmd:CloudCommand)=>Promise<CloudOK>,
  updateOpened:(paths:string[])=>void,
  receipt:(s:State)=>Promise<string | undefined>,
) {
  // A reference is delivered only to the view, never in text, tool arguments
  // from the model, or a URL. Each reference authorizes a bounded snapshot.
  const entries = new Map<string,Entry>()
  let pairing: Entry | undefined
  function issue(action:Entry['action'], items:State[]) {
    for (const [id,c] of entries) if (c.expires<Date.now()&&!c.busy) entries.delete(id)
    if (entries.size>=32) {
      const oldest=[...entries].find(([,c])=>!c.busy)
      if(oldest) entries.delete(oldest[0])
      else throw Error('正在处理其他卡片')
    }
    const ref=randomUUID()
    const card={items,action,expires:Date.now()+30*60000}
    entries.set(ref,card)
    return {ref,view:describe(card)}
  }
  function describe(c:Entry) {
    if (c.rows) return resultCard(c.action==='save'?'保存到云端':'打开本地副本',c.rows)
    const kind=cardKind(c.action)
    if (kind==='cloud') return {kind,intent:c.action,names:c.items.map(s=>s.path.replace(/\.openlark\.json$/i,s.view.kind==='sheet'?'.xlsx':'.docx'))}
    const s=c.items[0]
    const item=snapshot(c.action as FileAction,s)
    const p=s.pending
    return {kind,item,details:p?.changes,checks:p?.checks,warnings:p?.warnings,budget:budgetText(item.budget),
      stale:s.source?.stale,undo:s.canUndo&&!p,note:c.note,view:!p?s.view:undefined}
  }

  async function accountView(c:Entry,load:boolean) {
    const {account}=await remote({op:'status'})
    const base=describe(c)
    if(!account) {c.key=undefined;c.list=undefined;return {...base,connected:false}}
    if(c.key!==account.key) c.list=undefined
    c.key=account.key
    const info={...base,connected:true,remembered:!!account.remembered,region:account.region,account:account.name}
    if(!load) return info
    const {usage}=await remote({op:'quota',key:c.key})
    if(c.action==='open') c.list=(await remote({op:'list',key:c.key})).files
    // Cloud ids and account keys remain with the worker.
    return {...info,usage,files:c.list?.map(({name,size,id})=>({name,size,hint:id.slice(0,6)}))}
  }

  async function transfer(c:Entry,selection:unknown,retry:boolean) {
    const save=c.action==='save'
    requireValue(c.key && (save||c.action==='open'))
    const key=c.key
    requireValue((await remote({op:'status'})).account?.key===key,'账号已变动，请重新选择')
    if(!retry) {
      requireValue(!c.rows && Array.isArray(selection) && selection.length && selection.length<=10,'请选择 1 至 10 份文件，勿重复提交')
      const chosen=[...new Set<number>(selection)]
      requireValue(chosen.every(i=>Number.isInteger(i)&&i>=0&&(save?c.items[i]:c.list?.[i])))
      if(save) c.items=chosen.map(i=>c.items[i])
      else c.ids=chosen.map(i=>c.list![i].id)
      c.rows=chosen.map((i,j)=>({name:save?c.items[j].path.replace(/\.openlark\.json$/i,c.items[j].view.kind==='sheet'?'.xlsx':'.docx'):c.list![i].name}))
    }
    requireValue(c.rows)
    const rows=c.rows
    const indexes=retry?resultCard('',rows).retry:rows.map((_,i)=>i)
    requireValue(indexes.length,'没有可安全重试的项目')
    for(const i of indexes) {
      const row=rows[i]
      try {
        if(save) {
          const item=c.items[i]
          const prior=await receipt(item)
          if(prior==='saved') {row.output='此版本已保存';continue}
          requireValue(prior!=='uncertain','请先核对云端，避免重复保存')
          const result=await remote({op:'save',key,path:item.path,revision:item.revision,native:false})
          requireValue(result.saved,'未收到保存回执')
          row.output=result.saved.name
        } else {
          const result=await remote({op:'open',key,id:c.ids![i]})
          requireValue(result.opened,'未返回本地副本')
          row.output=result.opened
        }
      } catch(e:any) {
        row.error=e.message
        if(save && await receipt(c.items[i]).catch(()=>'uncertain')==='uncertain') row.uncertain=true
      } finally {if(row.output) delete row.error}
    }
    if(!save) updateOpened(rows.flatMap(row=>row.output?[row.output]:[]))
    return describe(c)
  }
  async function interact({ref,op,selection,region}:any) {
    const c=entries.get(ref)
    requireValue(c && c.expires>Date.now(),'卡片已过期，请在对话中重新打开')
    requireValue(!c.busy,'正在处理，请勿重复提交')
    c.busy=true
    try {
      if(op==='refresh' && c.rows) return describe(c)
      if(op==='retry') return await transfer(c,undefined,true)
      requireValue(!c.rows)
      if(cardKind(c.action)!=='cloud') {
        const s=c.items[0]
        const {path,revision,pending}=s
        const now=await run({action:'read',path})
        requireValue(now.revision===revision && now.pending?.id===pending?.id,'此卡片已过期，请重新读取当前版本')
        if(op==='refresh') {c.items=[now];return describe(c)}
        if(op==='apply'||op==='discard') {
          requireValue(pending && c.action==='propose')
          c.items=[await run({action:op,path,revision,id:pending.id})]
          c.note=op==='apply'?'已应用 · 仅本地':'已放弃'
        } else {
          requireValue(!pending)
          if(op==='undo') {
            requireValue(s.canUndo)
            c.items=[await run({action:'undo',path,revision})]
            c.note='已撤销'
          } else if(op==='export') {
            requireValue(!s.exported,'此卡片已经导出')
            c.items=[await run({action:'export',path,revision,format:s.view.kind==='sheet'?'xlsx':'docx'})]
            c.note='已导出'
          } else if(op==='prepare') {
            requireValue(!now.source?.stale,'来源表格已更新，请先同步')
            c.action='save'
            return await accountView(c,true)
          } else throw Error('请使用当前卡片上的操作')
        }
        c.action=op==='export'?'export':'report'
        return describe(c)
      }
      if(op==='refresh'||op==='list') return await accountView(c,op==='list')
      if(op==='login') {
        const {url,wait}=await remote({op:'login',region})
        pairing=c
        return {...describe(c),url,wait}
      }
      if(op==='poll'||op==='cancel') {
        requireValue(pairing===c,'请在最新的登录卡片上继续')
        const {wait}=await remote({op})
        if(wait) return {...describe(c),wait}
        pairing=undefined
        return await accountView(c,op==='poll')
      }
      if(op==='logout' && c.action==='logout' && c.key) {
        await remote({op,key:c.key})
        updateOpened([])
        c.action='status'
        return {...describe(c),connected:false,note:'已退出'}
      }
      if(op==='transfer') return await transfer(c,selection,false)
      throw Error('请重新核对操作')
    } finally {c.busy=false}
  }
  return {issue,interact}
}
