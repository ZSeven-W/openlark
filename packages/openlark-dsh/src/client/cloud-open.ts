import type { Outcome } from '../cards.ts'
import type { CloudFile, CloudReply } from '../types.ts'

// The authenticated device accepts one operation at a time. Keep failed items
// selected, including unattempted items after a disconnect, for an explicit retry.
export async function openSelected(files:CloudFile[], load:(id:string)=>Promise<CloudReply>, progress:(n:number)=>void) {
  const opened:string[]=[], remaining=new Set(files.map(f=>f.id))
  const outcomes=new Map<string,Outcome>()
  for(const f of files) outcomes.set(f.id,{name:f.name,error:'尚未尝试'})
  const attempted=new Set<string>()
  let error='',reset=false
  for (const f of files) {
    if(attempted.has(f.id)) continue
    attempted.add(f.id)
    const row=outcomes.get(f.id)!
    progress(opened.length)
    let reply:CloudReply
    try { reply=await load(f.id) }
    catch { error='连接中断，先检查已打开的文件再重试';row.error=error;row.uncertain=true;break }
    if(!reply.ok) {
      row.error=reply.error
      error ||= f.name+' · '+reply.error
      if(reply.reset) {reset=true;break}
      continue
    }
    if(!reply.opened) {row.error='未返回本地副本';error ||= f.name+' · 未返回本地副本';continue}
    delete row.error;row.output=reply.opened
    remaining.delete(f.id)
    opened.push(reply.opened)
  }
  return {opened,remaining,error,reset,outcomes}
}
