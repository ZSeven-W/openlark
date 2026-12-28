import { useEffect, useRef, useState } from 'react'
import type { CloudAccount, CloudCommand, CloudFile, CloudReply, Region } from '../types.ts'

import { resultCard, type Outcome } from '../cards.ts'
import { openSelected } from './cloud-open.ts'

type Props = {
  session:string
  open:(path:string)=>void
  draft?:{path:string; revision:string; kind:'sheet'|'doc'}
  disabled?:boolean
  home?:boolean
  loginOnly?:boolean
}
export const changes = new EventTarget()
const receipts=new Map<string,Set<string>>()
let generation=0
export const stored=(session:string,rev:string)=>receipts.get(session)?.has(rev)??false
function update(session:string,revisions:string[]) {
  generation++
  receipts.set(session,new Set(revisions))
  if (receipts.size>64) receipts.delete(receipts.keys().next().value!)
  changes.dispatchEvent(new Event('receipt'))
}
changes.addEventListener('account',()=>{
  generation++
  receipts.clear()
  changes.dispatchEvent(new Event('receipt'))
})

// No background access to OpenLark. On conversation activation, register the
// browser tab with the local DSH service, restoring only its local receipts.
export function CloudObserver({sessionId}:{sessionId?:string}) {
  useEffect(()=>{
    if(!sessionId) return
    let stale=false
    const observe=()=>{
      if(document.hidden) return
      const version=generation
      void request(sessionId,{op:'observe'}).then(r=>{
        if(!stale && generation===version && r.ok) update(sessionId,r.confirmed??[])
      }).catch(()=>{})
    }
    observe()
    window.addEventListener('focus',observe)
    document.addEventListener('visibilitychange',observe)
    return ()=>{stale=true;window.removeEventListener('focus',observe);document.removeEventListener('visibilitychange',observe)}
  },[sessionId])
  return null
}
function handle() {
  const name='openlark.cloud.tab'
  let value=sessionStorage.getItem(name)
  if (!value) {
    value=Array.from(crypto.getRandomValues(new Uint8Array(24)),n=>n.toString(16).padStart(2,'0')).join('')
    sessionStorage.setItem(name,value)
  }
  return value
}
function size(value:number) {
  if (value<1024) return value+' B'
  if (value<1048576) return (value/1024).toFixed(1)+' KB'
  return (value/1048576).toFixed(1)+' MiB'
}
async function request(sessionId:string,cmd:CloudCommand) {
  const res=await fetch('api/openlark/request',{method:'POST',mode:'same-origin',redirect:'error',
    headers:{'content-type':'application/json'},body:JSON.stringify({sessionId,request:{...cmd,action:'cloud',tab:handle()}})})
  if (!res.ok) throw new Error()
  return await res.json() as CloudReply
}

export function CloudBox({session,open,draft,disabled,home,loginOnly}:Props) {
  const [authOnly,justLogin]=useState(false)
  const [expanded,expand]=useState(false)
  const [account,setAccount]=useState<CloudAccount>()
  const [region,setRegion]=useState<Region>('cn')
  const [usage,setUsage]=useState<{used:number;limit:number}>()
  const [files,setFiles]=useState<CloudFile[]>()
  const [filter,setFilter]=useState('')
  const [selected,select]=useState(new Set<string>())
  const [history,record]=useState(new Map<string,Outcome>())
  const summary=resultCard('打开本地副本',[...history.values()])
  const [progress,setProgress]=useState('')
  const [url,setUrl]=useState('')
  const [busy,working]=useState(false)
  const [message,say]=useState('')
  const [error,fail]=useState('')
  const [native,choose]=useState(false)
  const timer=useRef<number>(0)
  const alive=useRef(true)
  const [connected,setConnected]=useState(false)
  const accountLabel=connected?'OpenLark 账号 · 已连接':'登录 OpenLark'
  const label=draft?'保存到云端':loginOnly?accountLabel:'从云端打开'
  const ext=native?'openlark.json':draft?.kind==='sheet'?'xlsx':'docx'
  const name=draft?.path.replace(/\.openlark\.json$/i,'')+'.'+ext
  function reset(a?:CloudAccount) {
    window.clearTimeout(timer.current)
    setUrl('');setFiles(undefined);setUsage(undefined);setAccount(a);setFilter('')
    select(new Set());setProgress('');record(new Map())
  }
  async function call(cmd:CloudCommand) {
    const res=await request(session,cmd)
    if (!res.ok) {
      if (res.reset) changes.dispatchEvent(new Event('account'))
      throw new Error(res.error)
    }
    return res
  }
  async function perform(fn:()=>Promise<void>) {
    working(true);fail('');say('')
    try { await fn() } catch(e) {
      fail(e instanceof Error && e.message && !(e instanceof TypeError) ? e.message : '连接中断，请刷新后核对结果。')
    } finally {working(false)}
  }
  async function details(a:CloudAccount,only=authOnly) {
    const res=await call({op:'quota',key:a.key})
    setUsage(res.usage)
    if (!draft&&!loginOnly&&!only) setFiles((await call({op:'list',key:a.key})).files)
  }
  function show(only=authOnly) {
    justLogin(only)
    expand(true)
    void perform(async()=>{
      const {account:a}=await call({op:'status'})
      reset(a);setConnected(!!a)
      if (a) await details(a,only)
    })
  }
  async function poll(wait:number) {
    window.clearTimeout(timer.current)
    timer.current=window.setTimeout(async()=>{
      try {
        const res=await call({op:'poll'})
        if (!alive.current) return
        if (res.wait) return void poll(res.wait)
        if (res.account) {
          changes.dispatchEvent(new Event('account'))
          reset(res.account);expand(true)
          await details(res.account)
        }
      } catch(e) {setUrl('');fail(e instanceof Error && !(e instanceof TypeError)?e.message:'请检查连接后重试')}
    },wait+100)
  }
  useEffect(()=>{
    alive.current=true
    // Local status only. Listing files and checking quota require a click.
    let version=0
    const syncLabel=()=>{
      if (!home && !loginOnly) return
      const current=++version
      void request(session,{op:'status'}).then(r=>{
        if (current===version) setConnected(r.ok && !!r.account)
      }).catch(()=>{})
    }
    const change=()=>{reset();expand(false);say('');fail('');syncLabel()}
    syncLabel()
    changes.addEventListener('account',change)
    return ()=>{version++;alive.current=false;window.clearTimeout(timer.current);changes.removeEventListener('account',change)}
  },[session,home,loginOnly])
  useEffect(()=>{say('');fail('');expand(false)},[draft?.revision])
  async function begin() {
    const result=await call({op:'login',region})
    if (result.url && result.wait) {setUrl(result.url);void poll(result.wait)}
  }
  function close() {
    if (url) void request(session,{op:'cancel'}).catch(()=>{})
    window.clearTimeout(timer.current)
    expand(false);setUrl('');setFiles(undefined);fail('');select(new Set())
  }
  function toggle(id:string) {
    select(prev=>{
      const next=new Set(prev)
      if(next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }
  function openFiles(items:CloudFile[],retry=false) {
    if (!account || busy || !items.length || items.length>10) return
    void perform(async()=>{
      const result=await openSelected(items,id=>request(session,{op:'open',key:account.key,id}),
        n=>setProgress('正在打开 · '+n+'/'+items.length))
      setProgress('')
      const batch=retry?new Map([...history,...result.outcomes]):result.outcomes
      record(batch)
      if(result.reset) changes.dispatchEvent(new Event('account'))
      else if(result.remaining.size) {
        select(new Set([...result.remaining].filter(id=>!result.outcomes.get(id)?.uncertain)))
        setFilter('')
        fail('已打开 '+result.opened.length+'/'+items.length+'。'+result.error)
      } else {
        close()
        say('')
      }
      for(const path of result.opened) await open(path)
    })
  }
  const matches=files?.filter(f=>f.name.toLowerCase().includes(filter.trim().toLowerCase()))
  return <div className="ol-cloud">
    {!!history.size && <section className="ol-card" data-kind={summary.kind} role="status">
      <div className="ol-row"><b className="ol-grow">{summary.title}</b>
        <button disabled={busy} onClick={()=>record(new Map())}>收起</button></div>
      {summary.rows.map((row,i)=><div key={i} className="ol-row">
        <span className="ol-grow ol-truncate" title={row.name}>{row.name}</span>
        {row.output?<button disabled={busy} onClick={()=>open(row.output!)}>查看副本</button>:
          <span className="ol-error">{row.error}</span>}
      </div>)}
      {!!summary.retry.length && account && files && <button disabled={busy} className="ol-primary" onClick={()=>{
        const ids=[...history.keys()]
        openFiles(summary.retry.map(i=>files.find(f=>f.id===ids[i])!).filter(Boolean),true)
      }}>仅重试失败项 · {summary.retry.length}</button>}
    </section>}
    {!expanded && <div className="ol-bar">
      {home && <button type="button" onClick={()=>show(true)} disabled={disabled}>{accountLabel}</button>}
      <button type="button" onClick={()=>show(false)} disabled={disabled}>{draft && message.startsWith('已保存到云端')?'再存一份':label}</button>
      {message && <span role="status" className="ol-muted">{message}</span>}
    </div>}
    {expanded && <section className="ol-card" aria-label="OpenLark 云空间">
      <div className="ol-row"><b className="ol-grow">{account ? account.name+' · '+(account.region==='cn'?'中国大陆':'全球') : '登录 OpenLark'}</b>
        {account && <button disabled={busy} onClick={()=>perform(async()=>{
          await call({op:'logout',key:account.key});changes.dispatchEvent(new Event('account'));say('已退出')
        })}>{account.remembered?'本机三端退出':'退出登录'}</button>}
        <button disabled={busy} onClick={close}>{url?'取消登录':'关闭'}</button>
      </div>
      {!account && !url && <>
        <div className="ol-row"><select aria-label="服务区域" disabled={busy} value={region} onChange={e=>setRegion(e.target.value as Region)}>
          <option value="cn">中国大陆</option><option value="tech">全球其他地区</option>
        </select><button className="ol-primary ol-grow" disabled={busy} onClick={()=>perform(begin)}>使用 ZSeven 账号登录</button></div>
        <span className="ol-muted">优先用本机钥匙串记住登录，三端共用。</span>
      </>}
      {url && <><a className="ol-auth-link" href={url} target="_blank" rel="noopener noreferrer" referrerPolicy="no-referrer">打开官方页面确认登录 ↗</a>
        <span role="status" className="ol-muted">请在 5 分钟内确认 DSH OpenLark 设备，完成后自动连接。若官方页面报错，可取消登录后重试。</span></>}
      {account && <div className="ol-row"><span className="ol-muted ol-grow">{usage ? '已用 '+size(usage.used)+' / '+size(usage.limit) : '私有云附件'}</span>
        <button disabled={busy} onClick={()=>show()}>刷新云空间</button></div>}
      {account && <small className="ol-muted">{account.remembered?'已记住登录 · 本机三端共用':'仅本次会话可用'}</small>}
      {account && authOnly && <button onClick={()=>show(false)} disabled={busy}>从云端打开</button>}
      {account && draft && <>
        <div className="ol-row"><b className="ol-grow">{name}</b><select aria-label="云端保存格式" value={native?'draft':'office'} disabled={busy} onChange={e=>choose(e.target.value==='draft')}>
          <option value="office">{draft.kind==='sheet'?'Excel':'Word'}</option><option value="draft">DSH 工作稿</option></select></div>
        <div className="ol-muted">仅上传当前已保存内容到私有附件。另存一份，保留同名旧版。副本不含编辑历史和来源关联。</div>
        <button disabled={busy||disabled||!usage} className="ol-primary" onClick={()=>perform(async()=>{
          const {saved}=await call({op:'save',key:account.key,path:draft.path,revision:draft.revision,native})
          if (saved) {
            update(session,[...(receipts.get(session)??[]),draft.revision])
            say('已保存到云端 · '+saved.name+' · '+size(saved.size));expand(false)
          }
        })}>确认保存到云端</button>
      </>}
      {account && files && <>
        <input placeholder="搜索云端文件" aria-label="搜索云端文件" disabled={busy} value={filter} onChange={e=>setFilter(e.target.value)} />
        <span className="ol-muted">点文件名直接打开，也可勾选多份。每份最多 2 MiB，本地修改不会自动回传。</span>
        <div className="ol-cloud-list">
          {!matches?.length && <span className="ol-muted">{filter?'没有匹配的文件':'暂无可打开的文件'}</span>}
          {matches?.map(f=>{
            const locked=busy||disabled||f.size>2097152
            return <div className="ol-row ol-cloud-file" key={f.id} data-checked={selected.has(f.id)}>
              <input type="checkbox" checked={selected.has(f.id)} disabled={locked} aria-label={'选择 '+f.name}
                onChange={()=>toggle(f.id)}/>
              <button className="ol-row ol-grow" disabled={locked} title={f.size>2097152?'文件超过 2 MiB':f.name}
                onClick={()=>selected.size?toggle(f.id):openFiles([f])}>
                <span className="ol-grow ol-truncate">{f.name}</span>
                <span className="ol-muted">{size(f.size)} · {f.id.slice(0,6)}</span>
              </button>
            </div>
          })}
        </div>
        {selected.size>0 && <div className="ol-bar">
          <span className="ol-grow ol-muted">已选 {selected.size} 份{filter && matches?.filter(f=>selected.has(f.id)).length!==selected.size?'（含其他搜索结果）':''}</span>
          <button disabled={busy} className="ol-refresh" onClick={()=>select(new Set())}>清空选择</button>
          <button className="ol-primary" disabled={busy||disabled||selected.size>10} onClick={()=>openFiles(files.filter(f=>selected.has(f.id)))}>{selected.size>10?'每次最多 10 份':'打开所选'}</button>
        </div>}
      </>}
      {busy && <span role="status" className="ol-muted">{progress||'正在连接云空间…'}</span>}
      {error && <div role="alert" className="ol-error">{error}</div>}
    </section>}
  </div>
}
