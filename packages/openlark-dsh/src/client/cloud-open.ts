import type { CloudFile, CloudReply } from '../types.ts'

// The authenticated device accepts one operation at a time. Keep failed items
// selected, including unattempted items after a disconnect, for an explicit retry.
export async function openSelected(files:CloudFile[], load:(id:string)=>Promise<CloudReply>, progress:(n:number)=>void) {
  const opened:string[]=[], remaining=new Set(files.map(f=>f.id))
  let error='',reset=false
  for (const f of files) {
    if(!remaining.has(f.id)) continue
    progress(opened.length)
    let reply:CloudReply
    try { reply=await load(f.id) }
    catch { error='连接中断，先检查已打开的文件再重试';break }
    if(!reply.ok) {
      error ||= f.name+' · '+reply.error
      if(reply.reset) {reset=true;break}
      continue
    }
    if(!reply.opened) {error ||= f.name+' · 未返回本地副本';continue}
    remaining.delete(f.id)
    opened.push(reply.opened)
  }
  return {opened,remaining,error,reset}
}
