import { createHash, randomBytes, randomUUID } from 'node:crypto'
import { deviceVault, type Vault } from './vault.js'
import { activity, exclusive, remember } from './handoff.js'
import { filename, Workspace } from './storage.js'
import type { Office, Scope } from './service.js'
import type { CloudAction, CloudAccount, CloudFile, CloudReply, Region, Draft } from './types.js'

const max = 2 * 1024 * 1024
const uuid = /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i
const token = /^[a-zA-Z0-9_-]{43}$/
const issuer = (r: Region) => 'https://sso.zseven.' + r
const api = (r: Region) => 'https://ol.zseven.' + r + '/api/cloud/'
const login = (r: Region) => issuer(r) + '/api/v1/device/login/'
const hash = (value:string) => createHash('sha256').update(value)
const runtime = () => import('./engine.js') as Promise<typeof import('./runtime.js')>
const post = (body: unknown) => ({method:'POST', headers:{'content-type':'application/json'}, body:JSON.stringify(body)})
const invalid = '云端返回的数据无效，请刷新后重试'
class Notice extends Error {}
class Expired extends Notice {}
class RateLimit extends Notice {
  readonly delay:number
  constructor(after:string|null) {
    super('云端请求过于频繁，请稍后重试')
    const ms=after && /^\d+$/.test(after) ? Number(after)*1000 : Date.parse(after||'')-Date.now()
    this.delay=Number.isFinite(ms) && ms>0 ? ms : 60_000
  }
}
function check(value: unknown, message = invalid): asserts value {
  if (!value) throw new Notice(message)
}

async function bytes(response: Response, limit: number) {
  check(response.body && Number(response.headers.get('content-length') || 0) <= limit, '云端数据过大')
  const reader = response.body.getReader()
  const chunks: Uint8Array[] = []
  let length = 0
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      length += value.length
      check(length <= limit, '云端文件超过插件限制')
      chunks.push(value)
    }
    return Buffer.concat(chunks)
  } finally { await reader.cancel().catch(() => {}) }
}

function validFile(f: CloudFile): boolean {
  return !!f && typeof f.id === 'string' && uuid.test(f.id) && typeof f.name === 'string' &&
    /\.(?:docx|xlsx|openlark\.json)$/i.test(f.name) && !/[\x00-\x1f\x7f\\/]/.test(f.name) &&
    Number.isSafeInteger(f.size) && f.size > 0
}
type Pair = { id:string; verifier:string; expires:number; next:number; wait:number; region:Region }
type Connected = { public:CloudAccount; bearer:string; account:string; device?:string }
type Slot = { pair?:Pair; auth?:Connected; busy?:boolean; touched:number }

type FileState = {
  saved?: { revision:string; format:string }
  uncertain?: string
  sending?: string
}
type Conversation = { tab:string; files:Map<string,FileState> }
const scopeKey=(scope:Scope)=>JSON.stringify([scope.policy.workspaceRoot,scope.session])

// Only the owner sidebar calls this service. The browser gets a random session handle,
// never a bearer, verifier, account digest, email or provider response.
export class Cloud {
  private slots = new Map<string,Slot>()
  // The tool has no tab argument. Bind it only from the owner's active conversation.
  // Do not infer a login from some other open conversation or the last global account.
  private sessions = new Map<string,Conversation>()
  private bind(scope:Scope,tab:string) {
    const key=scopeKey(scope)
    const prev=this.sessions.get(key)
    const entry:Conversation=prev?.tab===tab ? prev : {tab,files:new Map()}
    this.sessions.delete(key)
    this.sessions.set(key,entry)
    if(this.sessions.size>64) this.sessions.delete(this.sessions.keys().next().value!)
    return entry
  }
  private clearTab(tab:string) {
    for (const entry of this.sessions.values()) if (entry.tab===tab) entry.files.clear()
  }
  plan(scope:Scope,path:string) {
    const files=this.sessions.get(scopeKey(scope))?.files
    if (!files) return
    const item=files.get(path)??{}
    files.delete(path)
    files.set(path,item)
    if(files.size>12) files.delete(files.keys().next().value!)
    return item
  }
  active(scope:Scope) {
    const entry=this.sessions.get(scopeKey(scope))
    return !!entry && (!!entry.files.size || this.slots.has(entry.tab))
  }
  loginState(scope:Scope) {
    this.sweep()
    const entry=this.sessions.get(scopeKey(scope))
    if (!entry) return '无法确认'
    const slot=this.slots.get(entry.tab)
    if (slot?.auth) return slot.auth.public.region==='cn'?'已登录中国大陆站':'已登录全球站'
    return slot?.pair && slot.pair.expires>Date.now()?'等待本人确认登录':'未登录'
  }
  // Only local drafts already handled in this chat. Never list remote files for the model.
  async summary(scope:Scope) {
    const owner=this.sessions.get(scopeKey(scope))?.tab
    if (this.vault && owner) {
      const status=await this.run(scope,{action:'cloud',op:'status',tab:owner})
      if (!status.ok) return {login:'无法确认',files:[]}
    }
    if (this.vault && !owner) {
      try {
        const grant=await this.vault.read()
        if (!grant) return {login:'本机未记住登录，未连接操作卡片',files:[]}
        // Headless DSH has no owner tab. Only expose local receipt summaries,
        // never create an authorization slot or list any remote files here.
        const rows=new Map<string,FileState>()
        for (const {path,cloud} of await activity(scope.policy)) {
          if (cloud?.device===grant.id) rows.set(path,cloud.uncertain?{uncertain:cloud.revision}:
            {saved:{revision:cloud.revision,format:cloud.format}})
          if(rows.size===12) break
        }
        const files=await this.describeFiles(scope,rows)
        if ((await this.vault.read())?.id!==grant.id) return {login:'无法确认',files:[]}
        return {login:grant.region==='cn'?'已登录中国大陆站':'已登录全球站',files}
      } catch {return {login:'无法确认',files:[]}}
    }
    const login=this.loginState(scope)
    const entry=this.sessions.get(scopeKey(scope))
    if (!entry) return {login,files:[]}
    const slot=this.slots.get(entry.tab), auth=slot?.auth
    const files=await this.describeFiles(scope,entry.files)
    if (entry!==this.sessions.get(scopeKey(scope)) || auth!==this.slots.get(entry.tab)?.auth)
      return {login:'无法确认',files:[]}
    return {login,files}
  }
  private describeFiles(scope:Scope,rows:Map<string,FileState>) {
    return Promise.all(Array.from(rows,async ([path,row])=>{
      const label=path.replace(/\.openlark\.json$/i,'')
      const r=await this.office.run(scope,{action:'read',path},'inspect')
      if(!r.ok) return {file:label,state:'无法核对本地版本'}
      const {revision,pending,source}=r.state
      const state=row.sending===revision?'正在保存，尚未收到回执':
        row.uncertain===revision?'保存结果未确认，请先在云端核对，勿重复上传':
        row.saved?.revision===revision?'此版本已保存到云端':
        row.saved?'旧版已保存，本地新版未回传':'尚未收到保存成功回执'
      return {file:label,state,...(row.saved?{lastFormat:row.saved.format}:{}),
        ...(pending?{preview:'另有未确认的本地修改，未上传'}:{}),
        ...(source?.stale?{source:'关联表已更新，方案尚未同步'}:{})}
    }))
  }
  constructor(private office: Office, private transport: typeof fetch = globalThis.fetch,
    private deviceName = 'DSH OpenLark', private vault:Vault|undefined=deviceVault()) {}

  // A grant is local to this OS user. Each UI gets a fresh, non-portable
  // account key. Do not resume a transfer when the remembered login changes.
  private async restore(scope:Scope,tab:string) {
    const slot=this.slots.get(tab)
    if (!this.vault || slot?.busy || slot?.pair || (slot?.auth && !slot.auth.device)) return
    const grant=await this.vault.read()
    if (slot?.busy || this.slots.get(tab)!==slot) return
    if (slot?.auth && slot.auth.device!==grant?.id) {
      slot.auth=undefined
      this.clearTab(tab)
    }
    if (!grant) return
    if (!slot && this.slots.size>=32) throw new Notice('登录窗口过多，请稍后再试')
    const target=slot??{touched:Date.now()}
    if (!target.auth) {
      target.auth={bearer:grant.bearer,account:grant.account,device:grant.id,
        public:{region:grant.region,name:grant.name,key:randomUUID(),remembered:true}}
      this.slots.set(tab,target)
    }
    const entry=this.sessions.get(scopeKey(scope))
    if (entry?.tab!==tab) return
    for (const row of (await activity(scope.policy)).reverse()) {
      const c=row.cloud
      if (c?.device!==grant.id || target.auth?.device!==grant.id) continue
      const item=this.plan(scope,row.path)
      if (!item || item.sending) continue
      if(c.uncertain) item.uncertain=c.revision
      else {item.saved={revision:c.revision,format:c.format};item.uncertain=undefined}
    }
  }
  private async send(url:string, init:RequestInit = {}) {
    const res = await this.transport(url, {...init, credentials:'omit', redirect:'error', signal:AbortSignal.timeout(25_000)})
    if (res.ok) return res
    await res.body?.cancel().catch(() => {})
    if (res.status === 401 || res.status === 403) throw new Expired('登录失效或权限不足，请重新登录')
    if (res.status === 429) throw new RateLimit(res.headers.get('retry-after'))
    if (res.status === 413 || res.status === 507) throw new Notice('文件过大或云空间不足')
    if (res.status === 404) throw new Notice('云端文件或登录请求已失效，请刷新')
    throw new Notice('云端请求未完成（' + res.status + '），请稍后重试')
  }
  private async json(url:string, init?:RequestInit) {
    return JSON.parse((await bytes(await this.send(url, init), max)).toString('utf8'))
  }
  private async revoke(auth:Connected) {
    const res = await this.send(issuer(auth.public.region)+'/api/v1/auth/logout',
      {...post({}), headers:{...post({}).headers, authorization:'Bearer '+auth.bearer}})
    await res.body?.cancel()
  }
  private drop(slot:Slot) {
    const auth = slot.auth
    slot.pair = slot.auth = undefined
    if (auth && !auth.device) void this.revoke(auth).catch(() => {})
  }
  sweep(all = false) {
    for (const [key,slot] of this.slots) {
      if (all || (!slot.busy && Date.now()-slot.touched > (slot.auth ? 8*3600_000 : 6*60_000))) {
        this.drop(slot)
        this.clearTab(key)
        this.slots.delete(key)
      }
    }
  }
  async run(scope:Scope, req:CloudAction):Promise<CloudReply> {
    this.sweep()
    if (typeof req.tab !== 'string' || !/^[a-f0-9]{48}$/.test(req.tab)) return {ok:false,error:'请重新打开侧栏'}
    if (this.vault && !['cancel','poll'].includes(req.op)) {
      try {await this.restore(scope,req.tab)}
      catch {
        if(this.slots.get(req.tab)?.auth?.device) return {ok:false,error:'钥匙串暂不可用，请解锁后重试'}
      }
    }
    let slot = this.slots.get(req.tab)
    if (req.op!=='status') {
      const view=this.bind(scope,req.tab)
      if (req.op==='observe') {
        const confirmed=slot?.auth ? [...view.files.values()].flatMap(f=>f.saved?[f.saved.revision]:[]) : []
        return {ok:true,confirmed}
      }
    }
    if (!slot) {
      if (req.op==='status') return {ok:true}
      if (req.op!=='login') return {ok:false,error:'请先登录 OpenLark',reset:true}
      if (this.slots.size >= 32) return {ok:false,error:'登录窗口过多，请稍后再试'}
      slot = {touched:Date.now()}
      this.slots.set(req.tab,slot)
    }
    if (req.op==='status') return slot.auth ? {ok:true,account:slot.auth.public} : {ok:true}
    if (slot.busy) return {ok:false,error:'正在处理上一项云端操作，请稍后再试'}
    slot.busy = true
    slot.touched = Date.now()
    try {
      return {ok:true,...await this.dispatch(scope,req,slot)}
    } catch (e) {
      const reset = e instanceof Expired
      if (reset) {
        if (slot.auth?.device) await this.vault?.clear(slot.auth.device).catch(()=>{})
        this.drop(slot);this.clearTab(req.tab)
      }
      const error = e instanceof Notice ? e.message : req.op==='save'
        ? '未能确认保存结果，请先刷新云端列表，避免重复保存。' : '暂时无法连接 OpenLark，请检查网络或重新登录'
      return {ok:false,error,...(reset?{reset:true}:{})}
    } finally { slot.busy = false }
  }
  private async dispatch(scope:Scope,r:CloudAction,s:Slot):Promise<Omit<Extract<CloudReply,{ok:true}>, 'ok'>> {
    if (r.op==='status') return s.auth ? {account:s.auth.public} : {}
    if (r.op==='login') {
      const region = r.region
      check(!s.auth && (region==='cn'||region==='tech'),'请先退出当前账号')
      s.pair = undefined
      const verifier = randomBytes(32).toString('base64url')
      const platform = process.platform === 'darwin' ? 'desktop_macos' : process.platform==='win32' ? 'desktop_windows' : 'desktop_linux'
      const p = await this.json(login(region)+'start',post({device_name:this.deviceName,platform,
        challenge:hash(verifier).digest('base64url'),challenge_method:'S256'}))
      const id = p.pairing_id
      check(typeof id==='string' && token.test(id) && p.verification_uri===issuer(region)+'/login?device_pairing='+id)
      const wait = Math.max(5,Math.min(300,Number(p.poll_interval_seconds)||5))*1000
      s.pair = {id,verifier,region,wait,next:Date.now()+wait,expires:Date.now()+300_000}
      return {url:p.verification_uri,wait}
    }
    if (r.op==='cancel') { s.pair=undefined;return {} }
    if (r.op==='poll') {
      const p=s.pair
      check(p && p.expires>Date.now(),'登录请求已过期，请重新登录')
      if (Date.now()<p.next) return {wait:p.next-Date.now()}
      p.next=Date.now()+p.wait
      // Retry only the idempotent device status check. Never replay a grant or upload.
      let answer
      try {
        answer=await this.json(login(p.region)+'poll?pairing_id='+p.id)
      } catch (e) {
        if (!(e instanceof RateLimit)) throw e
        const now=Date.now()
        p.next=Math.min(p.expires,now+Math.max(e.delay,p.wait))
        check(p.next>now,'登录请求已过期，请重新登录')
        return {wait:p.next-now}
      }
      if (answer.status==='pending') return {wait:p.wait}
      s.pair=undefined
      check(answer.status==='approved',answer.status==='denied'?'已拒绝设备登录':'登录请求已过期')
      const grant=await this.json(login(p.region)+'exchange',post({pairing_id:p.id,verifier:p.verifier}))
      const bearer=grant.device_token
      check(typeof bearer==='string' && token.test(bearer))
      const auth:Connected={bearer,account:'',public:{region:p.region,name:'',key:randomUUID()}}
      try {
        const profile=await this.json(issuer(p.region)+'/api/v1/account',{headers:{authorization:'Bearer '+bearer}})
        check(typeof profile.id==='string' && uuid.test(profile.id) && !/^0{8}-0{4}-0{4}-0{4}-0{12}$/.test(profile.id))
        auth.account=hash('openlark-web/v1/'+profile.id.toLowerCase()).digest('hex')
        auth.public.name=String(profile.display_name||profile.username||'OpenLark').slice(0,70)
        check(this.slots.get(r.tab)===s,'登录已取消')
        if (this.vault) {
          const id=randomUUID()
          try {
            await this.vault.add({id,bearer,region:p.region,account:auth.account,name:auth.public.name})
            auth.device=id
            auth.public.remembered=true
          } catch (e) {
            if (e instanceof Error && e.message==='occupied') throw new Notice('本机已有登录，请刷新并核对账号')
          }
        }
        s.auth=auth
        return {account:auth.public}
      } catch (e) { void this.revoke(auth).catch(()=>{});throw e }
    }
    const auth=s.auth
    check(auth && 'key' in r && auth.public.key===r.key,'账号已切换，请重新打开云空间')
    if (r.op==='logout') {
      if(auth.device) {
        try {await this.vault!.clear(auth.device)}
        catch {throw new Notice('无法清除钥匙串，请解锁后重试退出')}
      }
      s.auth=undefined
      this.clearTab(r.tab)
      try { await this.revoke(auth) } catch (err) {
        if (!(err instanceof Expired)) throw new Expired('本机已退出，云端撤销未确认，请在账号设备管理中检查')
      }
      return {}
    }
    const root=api(auth.public.region)
    const headers={'X-OpenLark-Client':'desktop','X-OpenLark-Account':auth.account,authorization:'Bearer '+auth.bearer}
    const quota=async () => {
      const {used,limit}=await this.json(root+'quota',{headers})
      check(Number.isSafeInteger(used)&&used>=0&&Number.isSafeInteger(limit)&&limit>0)
      return {used,limit}
    }
    if (r.op==='quota') return {usage:await quota()}
    const list=async ():Promise<CloudFile[]>=>{
      const files=await this.json(root+'files',{headers})
      check(Array.isArray(files))
      return files.filter(validFile).map(({id,name,size})=>({id,name,size}))
    }
    if (r.op==='list') return {files:await list()}
    if (r.op==='save') {
      check(['workspace-write','danger-full-access'].includes(scope.policy.mode),'只读工作区不能上传')
      check(typeof r.native==='boolean','请选择保存格式')
      const q=await quota()
      const result=await this.office.run(scope,{action:'read',path:r.path})
      if (!result.ok) throw new Notice(result.error)
      const {view,source,pending,revision}=result.state
      check(!pending && !source?.stale && revision===r.revision,'草稿或来源有变化，请先核对、保存并刷新')
      const draft:Draft=view.kind==='doc'?{kind:'doc',markdown:view.markdown}:{kind:'sheet',rows:view.rows}
      const ext=r.native?'openlark.json':draft.kind==='sheet'?'xlsx':'docx'
      const data=r.native ? Buffer.from(JSON.stringify({schema:'openlark.copy/1',draft}))
        : await (await runtime()).exportFile(draft,draft.kind==='sheet'?'xlsx':'docx')
      check(data.length>0 && data.length<=max && q.used+data.length<=q.limit,'文件过大或云端剩余空间不足')
      const name=r.path.replace(/\.openlark\.json$/i,'')+'.'+ext
      scope.signal?.throwIfAborted()
      check(this.sessions.get(scopeKey(scope))?.tab===r.tab,'当前会话的登录窗口已变动，请重新确认')
      const row=this.plan(scope,r.path)!
      row.sending=revision
      const device=auth.device
      const log=async (uncertain:boolean)=>{
        if (!device) return
        await exclusive(scope.policy,async()=>{
          if (uncertain) {
            const now=await this.office.run(scope,{action:'read',path:r.path},'inspect')
            check(now.ok && now.state.revision===revision && !now.state.pending && !now.state.source?.stale,'原稿已变化，请重新确认')
            check((await this.vault?.read())?.id===device,'本机登录已变化，请重新确认')
          }
          const previous=(await activity(scope.policy)).find(x=>x.path===r.path)?.cloud
          if (uncertain && previous?.device===device && previous.revision===revision && previous.uncertain)
            throw new Notice('上次保存结果未确认，请先核对云端')
          await remember(scope.policy,result.state,{cloud:{device,revision,format:ext,uncertain}})
        })
      }
      let submitted=false
      try {
        // Mark unknown before the request so a lost response or restart cannot cause an automatic retry.
        await log(true)
        scope.signal?.throwIfAborted()
        submitted=true
        const resultFile=await this.json(root+'files',{method:'POST',body:Buffer.from(data),headers:{...headers,
          'content-type':'application/octet-stream','X-OpenLark-Name':encodeURIComponent(name)}})
        check(validFile(resultFile) && resultFile.size===data.length && resultFile.name===name,'未能确认保存结果，请查看云端列表')
        row.saved={revision,format:ext}
        row.uncertain=undefined
        await log(false).catch(()=>{})
        return {saved:{id:resultFile.id,name,size:data.length}}
      } catch (err) {
        if(submitted) row.uncertain=revision
        throw err
      } finally {row.sending=undefined}
    }
    check(r.op==='open','不支持此云端操作')
    const file=(await list()).find(f=>f.id===r.id)
    check(file && file.size<=max,'找不到该文件，或文件超过 2 MiB')
    const data=await bytes(await this.send(root+'files/'+file.id,{headers}),max)
    check(data.length===file.size,'文件不完整，请重试')
    const ws=new Workspace(scope.fs,scope.policy,scope.signal)
    let base=file.name.replace(/\.(?:openlark\.json|xlsx|docx)$/i,'').replace(/[<>:"|?*]/g,'_').replace(/^[. ~]+/,'')
    while (Buffer.byteLength(base)>180) base=base.slice(0,-1)
    if (!base || /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(base)) base='云端文件'
    let path=filename(base+'.openlark.json')
    for (let i=1;await ws.exists(path);i++) {
      check(i<=100,'本地同名副本太多，请整理后重试')
      path=filename(base+' (云端'+(i>1?' '+i:'')+').openlark.json')
    }
    let result
    if (file.name.toLowerCase().endsWith('.openlark.json')) {
      const raw=JSON.parse(data.toString('utf8'))
      check(raw?.schema==='openlark.copy/1','不支持此工作稿版本')
      result=await this.office.run(scope,{action:'create',path,draft:raw.draft})
    } else result=await this.office.run(scope,{action:'import',path,name:file.name,data:data.toString('base64')})
    if (!result.ok) throw new Notice(result.error)
    return {opened:path}
  }
}
