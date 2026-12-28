import { randomUUID } from 'node:crypto'
import { lstat, mkdir, readFile, realpath, rename, rmdir, unlink, writeFile } from 'node:fs/promises'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { filename, type Policy } from './storage.js'
import type { Recent, Receipt, State } from './types.js'

type Row = Omit<Recent,'current'> & {
  revision:string
  decision?:State['decision']
  exported?:Receipt
  cloud?:{device:string;revision:string;format:string;uncertain:boolean}
}
const folder=join(homedir(),'OpenLark')
const cache=join(homedir(),'.openlark-agent')
const log=join(cache,'activity.json')
export const shared=(policy:Policy)=>policy.workspaceRoot===folder
async function ready() {
  const owner=process.getuid?.()
  const s=await lstat(folder)
  if (!s.isDirectory() || s.uid!==owner || await realpath(folder)!==folder) throw Error('共享目录不可用')
  await mkdir(cache,{mode:0o700,recursive:true})
  const info=await lstat(cache)
  if (!info.isDirectory() || info.uid!==owner || info.mode&0o077) throw Error('请检查 OpenLark 私有目录权限')
}

// All three processes use this short exclusive section for shared draft writes.
// Never replace an existing lock while its owner might still be writing.
async function recover(lock:string) {
  // Serialize stale-owner checks. Never unlink an active or just-created lock.
  const guard=lock+'.recover'
  try {await mkdir(guard,{mode:0o700})} catch {return}
  try {
    const info=await lstat(lock)
    if (!info.isFile() || info.size>24) return
    const pid=Number(await readFile(lock,'utf8'))
    if (Number.isSafeInteger(pid) && pid>0) {
      try {process.kill(pid,0);return} catch (e:any) {if (e.code!=='ESRCH') return}
    } else if (Date.now()-info.mtimeMs<30000) return
    await unlink(lock)
  } catch {} finally {await rmdir(guard).catch(()=>{})}
}
export async function exclusive<T>(policy:Policy, task:()=>Promise<T>):Promise<T> {
  if (!shared(policy)) return task()
  await ready()
  const lock=join(cache,'activity.lock')
  for (let i=0;;i++) {
    try {await writeFile(lock,String(process.pid),{flag:'wx',mode:0o600});break}
    catch(e:any) {
      if (e.code!=='EEXIST' || i>=60) throw Error('其他窗口正在更新 OpenLark，请稍后刷新')
      if (i===3) await recover(lock)
      await wait(25)
    }
  }
  try {return await task()} finally {await unlink(lock).catch(()=>{})}
}
const digest=(s:unknown)=>typeof s==='string' && /^[0-9a-f]{64}$/.test(s)
export async function activity(policy:Policy):Promise<Row[]> {
  if (!shared(policy)) return []
  try {
    await ready()
    const info=await lstat(log)
    if(!info.isFile() || info.nlink!==1 || info.size>131072) return []
    const rows=JSON.parse(await readFile(log,'utf8'))
    if (!Array.isArray(rows)) return []
    return rows.slice(0,24).filter((r:Row)=>{
      try {
        return filename(r.path)===r.path && ['sheet','doc'].includes(r.kind) &&
          digest(r.revision) && Number.isFinite(r.at) &&
          (!r.decision || ['applied','discarded','undone'].includes(r.decision)) &&
          (!r.sourcePath || filename(r.sourcePath)===r.sourcePath) &&
          (!r.exported || (digest(r.exported.digest) && digest(r.exported.revision) &&
            filename(r.exported.name,/\.(?:xlsx|docx|csv|md)$/.exec(r.exported.name)?.[0]??'.invalid')===r.exported.name)) &&
          (!r.cloud || (digest(r.cloud.revision) && typeof r.cloud.uncertain==='boolean' &&
            ['docx','xlsx','openlark.json'].includes(r.cloud.format)))
      } catch {return false}
    })
  } catch {return []}
}

// Only inside exclusive(). An unavailable history must never invalidate a saved edit.
export async function remember(policy:Policy,state:State,patch:Partial<Pick<Row,'cloud'|'exported'|'decision'>>={}) {
  if(!shared(policy)) return
  const rows=await activity(policy)
  const old=rows.find(r=>r.path===state.path)
  const next:Row={path:state.path,kind:state.view.kind,at:Date.now(),revision:state.revision,
    sourcePath:state.source?.path,decision:old?.revision===state.revision?old.decision:undefined,
    exported:old?.exported,cloud:old?.cloud,...patch}
  if (patch.cloud && old && old.revision!==state.revision) Object.assign(next,old,{cloud:patch.cloud})
  const tmp=log+'.'+randomUUID()
  await writeFile(tmp,JSON.stringify([next,...rows.filter(r=>r!==old)].slice(0,24)),{flag:'wx',mode:0o600})
  try {await rename(tmp,log)} finally {await unlink(tmp).catch(()=>{})}
}
