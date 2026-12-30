import { useEffect, useRef, useState } from 'react'
import { linkedPrice, type Card } from '../cards.ts'
import type { Reply, Request, State, Recent } from '../types.ts'
import { Mark, Review, refreshBus, shortName } from './panel.tsx'
import { CloudBox, changes, stored } from './cloud.tsx'
import { cardKey, decisionFor, receipt } from './turn.ts'
import { styles } from './styles.ts'

type Props = {
  sessionId:string
  open:(session:string,path:string)=>void
  dispatch:(session:string,request:Request|{action:'inspect';path:string})=>Promise<Reply>
  recent:(session:string)=>Promise<Recent[]>
  turn:{turn:number;status:string;data:{get:(key:string)=>Card[]|undefined}}
}
type FileProps=Props & {item:Card}
const amount=(n:number)=>n.toLocaleString('zh-CN',{maximumFractionDigits:8})
const display=(s:string)=>/^-?[1-9]\d{3,11}$/.test(s)?amount(Number(s)):s||'（空）'
const prose=(s:string)=>s.replace(/^#{1,6}\s+/gm,'').replace(/\n+/g,' ').trim()||'（空）'
const kind=(item:Card)=>item.kind==='sheet'?'表格':'文档'
const captions:Record<Card['action'],string>={create:'已创建',report:'方案已生成',import:'已导入',export:'已导出',propose:'修改预览',save:'待保存',login:'登录',open:'打开'}
function Header({item,status,warn}:{item:Card;status:string;warn?:boolean}) {
  return <div className="ol-row">
    <span className="ol-chip"><Mark sheet={item.kind==='sheet'} size={20}/></span>
    <div className="ol-grow"><b className="ol-truncate" title={item.path}>{shortName(item.path)}</b>
      <div className="ol-muted">{kind(item)} · {item.exported||'本地工作稿'}</div></div>
    <span className={'ol-badge'+(warn?' ol-warn':'')}>{status}</span>
  </div>
}

function Snapshot({item,expanded}:{item:Card;expanded:boolean}) {
  if (!item.rows) return item.lines?.length?<div className="ol-glance">{item.lines.map((line,i)=><div key={i}>{line}</div>)}</div>:null
  const rows=item.rows
  const budget=item.budget
  return <>
    {!expanded && rows.length>0 && <div className="ol-highlights">{rows.map(({target,label,before,after,derived})=>
      <div className={'ol-highlight'+(derived?' ol-derived':'')} key={target}>
        <span title={target}>{label}</span><div><span>{item.kind==='doc'?prose(before):display(before)}</span> → <b>{item.kind==='doc'?prose(after):display(after)}</b></div>
      </div>)}</div>}
    {budget && <div className={budget.actual>budget.limit?'ol-error':undefined}>
      预算 {amount(budget.limit)} · {budget.actual>budget.limit?'超出 ':'余 '}{amount(Math.abs(budget.actual-budget.limit))}</div>}
    {item.note && <div className="ol-error">{item.note}</div>}
  </>
}

// Reading a card must not add an old file back to the model's current context.
function useFile({sessionId,dispatch,item}:FileProps) {
  const [file,setFile]=useState<State>()
  const [error,fail]=useState('')
  const [busy,working]=useState(false)
  const [checking,check]=useState(0)
  const [saved,setSaved]=useState(false)
  const ref=useRef<HTMLElement>(null)
  const send=useRef(dispatch)
  send.current=dispatch
  const path=item.path
  useEffect(()=>{
    let stop=false,active=false,ticket=0
    const refresh=async()=>{
      if (!active) return
      const n=++ticket
      const reply=await send.current(sessionId,{action:'inspect',path})
      if (stop||n!==ticket) return
      if (reply.ok) {setFile(reply.state);setSaved(stored(sessionId,reply.state.revision))}
      else {setFile(undefined);fail(reply.error)}
    }
    const observe=new IntersectionObserver(([entry])=>{
      active=entry.isIntersecting
      if (active) void refresh()
    },{rootMargin:'150px'})
    if (ref.current) observe.observe(ref.current)
    const signal='ol:file:'+path
    const events=[signal,...(item.kind==='doc'?['openlark:sheet-saved']:[])]
    for(const event of events) refreshBus.addEventListener(event,refresh)
    return ()=>{stop=true;observe.disconnect();for(const event of events) refreshBus.removeEventListener(event,refresh)}
  },[path,sessionId,checking,item.kind])
  useEffect(()=>{
    const changed=()=>setSaved(!!file && stored(sessionId,file.revision))
    changes.addEventListener('receipt',changed)
    return ()=>changes.removeEventListener('receipt',changed)
  },[file?.revision,sessionId])
  async function run(request:Request) {
    if(busy) return
    working(true);fail('')
    try {
      const reply=await send.current(sessionId,request)
      if (!reply.ok) {fail(reply.error);check(n=>n+1)}
      else {setFile(reply.state);setSaved(stored(sessionId,reply.state.revision))}
    } finally {working(false)}
  }
  return {ref,file,busy,error,run,saved,retry:()=>{fail('');check(n=>n+1)}}
}

// A linked quotation can be refreshed deterministically from its original
// range. Other documents need a new suggestion from the user/model.
function Impact({sessionId,open,dispatch,recent,file}:Props & {file:State}) {
  const [linked,setLinked]=useState<State[]>([])
  const [preview,show]=useState<State>()
  const [synced,confirm]=useState<State>()
  const review=useRef<HTMLDivElement>(null)
  useEffect(()=>{if(preview?.pending) review.current?.scrollIntoView({block:'nearest'})},[preview])
  const [error,fail]=useState('')
  const [busy,working]=useState(false)
  useEffect(()=>{
    let stop=false
    async function load(){
      const rows=await recent(sessionId)
      const links=rows.filter(row=>row.current && row.sourcePath===file.path).slice(0,4)
      const replies=await Promise.all(links.map(({path})=>dispatch(sessionId,{action:'inspect',path})))
      if(!stop) setLinked(replies.flatMap(r=>r.ok && r.state.source?.path===file.path && r.state.source.stale?[r.state]:[]))
    }
    void load().catch(()=>{})
    const changed=()=>{void load().catch(()=>{})}
    refreshBus.addEventListener('ol:document',changed)
    return ()=>{stop=true;refreshBus.removeEventListener('ol:document',changed)}
  },[sessionId,file.path,file.revision])
  async function update(doc:State,action:'propose'|'discard'|'apply'){
    if (busy) return
    working(true);fail('')
    const {path,revision}=doc
    try {
      const reply=await dispatch(sessionId,action==='propose'
        ? {action,path,revision,operations:[],source:{path:file.path,revision:file.revision},unlessPending:true}
        : {action,path,revision,id:doc.pending!.id})
      if (!reply.ok) {fail(reply.error);show(undefined);return}
      show(action==='propose'?reply.state:undefined)
      if(action==='apply') confirm(reply.state)
    } finally {working(false)}
  }
  return <>
    {linked.map(doc=>{
      const price=linkedPrice(doc)
      const editing=preview?.path===doc.path && !!preview.pending
      return <div key={doc.path} className="ol-link-section">
        <div className="ol-linked">
          <button className="ol-linked-file" onClick={()=>open(sessionId,doc.path)} title={shortName(doc.path)}>
            <Mark size={17}/>
            <span className="ol-linked-label"><span className="ol-linked-name">
              <span className="ol-truncate">{shortName(doc.path)}</span>
              <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true"><path d="m6 3 5 5-5 5"/></svg>
            </span>
            <span className="ol-link-reason">{doc.pending && !editing?'有待确认的修改，打开文档处理':
              price?'仍引用旧版报价 · 合计 '+price:'仍引用旧版报价'}</span></span>
          </button>
          {doc.brief && !doc.pending && !preview?.pending &&
            <button className="ol-preview-action" disabled={busy} onClick={()=>update(doc,'propose')}>预览同步</button>}
        </div>
        {editing && preview?.pending && <div ref={review} className="ol-sync"><Review pending={preview.pending} busy={busy} isSheet={false}
          original={doc.view.kind==='doc'?doc.view.markdown:undefined} decide={a=>update(preview,a)}/></div>}
      </div>
    })}
    {synced && !linked.some(row=>row.path===synced.path) && <div className="ol-linked ol-link-section">
      <button className="ol-linked-file" onClick={()=>open(sessionId,synced.path)} title={shortName(synced.path)}>
        <Mark size={17}/><span className="ol-linked-label"><span className="ol-truncate">{shortName(synced.path)}</span>
        <span className="ol-pass ol-done">已同步报价</span></span>
      </button>
      {synced.exported ? <span className="ol-pass">已导出 Word</span> :
        <button disabled={busy} onClick={async()=>{
          working(true);fail('')
          try {
            const reply=await dispatch(sessionId,{action:'export',path:synced.path,revision:synced.revision,format:'docx'})
            if(reply.ok) confirm(reply.state)
            else fail(reply.error)
          } finally {working(false)}
        }}>导出 Word</button>}
    </div>}
    {error && <div role="alert" className="ol-error">{error}</div>}
  </>
}

function FileResult(props:FileProps) {
  const {sessionId,open,item}=props
  const {file,busy,error,ref,retry,run,saved}=useFile(props)
  const [expanded,expand]=useState(false)
  const decision=item.stamp?receipt(item.stamp):undefined
  const mode=file?decisionFor(item,file,decision):undefined
  const pending=mode==='review'?file?.pending:undefined
  const stale=file?.source?.stale
  const ready=file && (mode==='apply'||mode==='current'||mode==='undo'||mode==='discard') && !file.pending
  const path=item.path
  const details=pending && ((item.count??0)>(item.rows?.length??0) && pending.changes.some(c=>!c.derived&&!item.rows?.some(row=>row.target===c.target)) ||
    pending.changes.some(c=>c.before.length>90||c.after.length>90||
      (item.kind==='doc' && /(^#|\n|^\|)/.test(c.before+c.after))))
  const title=!mode?(error?'无法核对':'核对中…'):mode==='past'?'历史记录':pending?(pending.blocked?'校验未通过':'待确认'):
    mode==='discard'?'已放弃':mode==='undo'?'已撤销':stale?'来源已变动':saved?'此版已存云端':mode==='apply'?'已应用':captions[item.action]
  const overBudget=!!item.budget && item.budget.actual>item.budget.limit
  const savedExport=file?.exported||file?.lastExport?.name
  const okExport=savedExport && (file?.exported || (file?.lastExport?.matchesDraft && file.lastExport.file==='unchanged'))
  return <section ref={ref} className="ol-result" aria-label={shortName(path)+' · '+title}>
    <Header item={item} status={title} warn={!!pending?.blocked||!!stale||!!error||overBudget}/>
    <Snapshot item={item} expanded={!!pending&&expanded}/>
    {file && pending && <>
      <div className="ol-bar">
        <button className="ol-refresh" onClick={()=>expand(!expanded)}>{expanded?'收起明细':'全部修改 · '+pending.changes.length}</button>
        {!expanded && pending.checks.length>0 && !pending.blocked && !overBudget && <span className="ol-pass">数值校验通过</span>}
        {!expanded && <div className="ol-bar ol-end">
          <button disabled={busy} onClick={()=>run({action:'discard',path,revision:file.revision,id:pending.id})}>放弃</button>
          <button className="ol-primary" disabled={busy||pending.blocked||!pending.changes.length} onClick={()=>details?expand(true):run({action:'apply',path,revision:file.revision,id:pending.id})}>{details?'查看完整修改':overBudget?'确认超预算修改':'确认修改'}</button>
        </div>}
      </div>
      {expanded && <Review pending={pending} busy={busy} isSheet={item.kind==='sheet'} decide={action=>run({action,path,revision:file.revision,id:pending.id})}/>}
    </>}
    {file && ready && <>
      {mode==='apply' && file.view.kind==='sheet' && <Impact {...props} file={file}/>}
      {stale && <div className="ol-source ol-stale">来源表有更新，请核对后再导出或保存到云端。</div>}
      {item.action!=='save' && okExport && <div className="ol-pass">已导出 · {savedExport}</div>}
      {file.lastExport && !okExport && <div className="ol-muted">{
        file.lastExport.file==='missing'?'上次导出件已移走或删除':
        file.lastExport.file==='changed'?'上次导出件在外部修改过':
        file.lastExport.file==='unverified'?'暂时无法核对上次导出件':
        '上次导出的是较早版本，内容可能相同。'}</div>}
    </>}
    {mode==='past' && <div className="ol-muted">这是当时的记录，原稿或建议已变化。</div>}
    {error && <div role="alert" className="ol-error">{error} <button onClick={retry}>重新核对</button></div>}
    <div className="ol-bar ol-foot">
      <button className="ol-refresh" onClick={()=>open(sessionId,path)}>{mode==='past'?'打开最新原稿':'打开'+kind(item)}</button>
      {file && ready && <>
        {mode==='apply' && file.canUndo && <button disabled={busy} onClick={()=>run({action:'undo',path,revision:file.revision})}>撤销修改</button>}
        {!stale && item.action!=='save' && !okExport && <button disabled={busy} onClick={()=>run({action:'export',path,revision:file.revision,format:item.kind==='sheet'?'xlsx':'docx'})}>导出 {item.kind==='sheet'?'Excel':'Word'}</button>}
        {!stale && <CloudBox session={sessionId} draft={{path,revision:file.revision,kind:item.kind}} disabled={busy}
          open={p=>open(sessionId,p)}/>}
      </>}
    </div>
    {ready && file.view.kind==='sheet' && mode==='apply' && !saved &&
      <span className="ol-muted ol-local-receipt">已更新本地工作稿，未自动回传云端。</span>}
  </section>
}

export function Results(props:Props) {
  const {turn,sessionId,open}=props
  const cards=turn.data.get(cardKey)
  const [,tick]=useState(0)
  useEffect(()=>{
    if(!cards) return
    const changed=()=>tick(n=>n+1)
    changes.addEventListener('receipt',changed)
    return ()=>changes.removeEventListener('receipt',changed)
  },[cards])
  useEffect(()=>{
    if (turn.status!=='closed' || !cards?.length) return
    // Older proposals must retire even if the host never mounted its collapsed tool view.
    for (const item of cards) if(item.path) refreshBus.dispatchEvent(new Event('ol:file:'+item.path))
  },[turn.status,cards])
  if (!sessionId||turn.status!=='closed'||!cards?.length) return null
  const saves=cards.filter(c=>c.action==='save')
  return <div className="ol-office ol-results" role="group" aria-label="OpenLark 本轮结果">
    <style>{styles}</style>
    {saves.length>1 && <div className="ol-row ol-batch"><b className="ol-grow">私有云附件 · {saves.length} 份</b>
      <span className="ol-muted">已保存 {saves.filter(c=>stored(sessionId,c.revision)).length}/{saves.length}</span></div>}
    {cards.map(item=>item.path?
      <FileResult key={JSON.stringify([sessionId,turn.turn,item.path,item.stamp,item.revision])} item={item} {...props}/>:
      <section className="ol-result" key={item.action}><b>OpenLark 云空间</b>
        <CloudBox session={sessionId} loginOnly={item.action==='login'} open={p=>{refreshBus.dispatchEvent(new Event('openlark:recent'));open(sessionId,p)}}/>
      </section>)}
  </div>
}
