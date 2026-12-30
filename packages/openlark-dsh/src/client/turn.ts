import type { Card } from '../cards.ts'
import type { Request, State } from '../types.ts'
import { draftPath } from './home.tsx'

export const cardKey = 'openlark-results'
type Turn = { turn:number; calls:Map<string,string>; cards:Card[] }
type EventData = { turn:number; name?:string; callId?:string; message?:{source?:{callId?:string};isError?:boolean}; meta?:any }
type Match = {event:{type:string; data:EventData;surfaceOp?:string}}
const revision=/^[a-f0-9]{64}$/
function choose(tool:string,meta:any):Card | undefined {
  if (!meta || !tool.startsWith('openlark_')) return
  const action=tool.slice(9)
  if (action==='cloud' && ['login','open'].includes(meta.intent))
    return {action:meta.intent,kind:'doc',path:'',revision:''}
  if (action==='cloud' && meta.intent!=='save') return
  const item=action==='cloud' ? {action:'save',path:meta.path,kind:meta.kind,revision:meta.revision} : meta.card
  if (!item || (action!=='cloud' && (item.action!==action || !['create','import','report','propose','export'].includes(action)))) return
  if (!['sheet','doc'].includes(item.kind) || !revision.test(item.revision) || typeof item.path!=='string') return
  try { if (draftPath(item.path)!==item.path) return } catch {return}
  if (item.action==='propose' && (typeof item.stamp!=='string' || !item.stamp)) return
  return item
}

// The host replays these events when restoring a conversation. Never run a
// command here. Collapsed tool views may not have mounted at all.
export const cardEvents = {
  kind:cardKey,
  match(event:Match['event']) {
    if (event.type==='turn/start') return {id:String(event.data.turn),role:'start'}
    if ((event.type==='tool/call' && event.data.name?.startsWith('openlark_')) ||
      (event.type==='tool/result' && event.surfaceOp==='append' && event.data.meta))
      return {id:String(event.data.turn),role:'update'}
    return null
  },
  start(_:unknown,{event}:Match):Turn {return {turn:event.data.turn,calls:new Map(),cards:[]}},
  update({state}:{state:Turn},{event:{type,data}}:Match):Turn {
    if (type==='tool/call') return {...state,calls:new Map(state.calls).set(String(data.callId),data.name!)}
    if (data.message?.isError) return state
    const tool=state.calls.get(String(data.message?.source?.callId))
    const item=tool && choose(tool,data.meta)
    if (!item) return state
    // The final action for a path is the useful one (e.g. import, then propose).
    const cards=state.cards.filter(c=>c.path!==item.path &&
      !(item.action==='report' && c.action==='import' && item.briefPath===c.path))
    return {...state,cards:[...cards,item]}
  },
  buildLocationData({state}:{state:Turn},scope:string,previous?:{value:Card[]}) {
    if (scope!=='turn' || !state?.cards.length) return null
    if (previous?.value===state.cards) return previous
    return {kind:'turn',turn:state.turn,key:cardKey,value:state.cards}
  },
}

// Receipts are local to this browser tab. They never grant permission to write.
// The server still checks the proposal ID, revision, workspace and session.
export type Decision={action:'apply'|'discard'|'undo';revision:string}
const reviewKeys = new Map<string,string>()
export function remember(state:State) {
  if (!state.pending) return
  if (reviewKeys.size>=128) reviewKeys.delete(reviewKeys.keys().next().value!)
  reviewKeys.set(state.pending.id,state.pending.stamp)
}
export function receipt(stamp:string):Decision|undefined {
  try {return JSON.parse(sessionStorage.getItem('ol.review.'+stamp)??'null')??undefined} catch {return}
}
export function record(req:Request,state:State) {
  if (req.action!=='apply' && req.action!=='discard' && req.action!=='undo') return
  try {
    const stamp=req.action==='undo'?sessionStorage.getItem('ol.undo.'+req.revision):reviewKeys.get(req.id)
    if (!stamp) return
    sessionStorage.setItem('ol.review.'+stamp,JSON.stringify({action:req.action,revision:state.revision}))
    if (req.action==='apply') sessionStorage.setItem('ol.undo.'+state.revision,stamp)
  } catch { /* storage is optional */ }
}
export function decisionFor(card:Card,live:State,decision?:Decision) {
  if (live.path!==card.path) return 'past'
  if (card.action!=='propose') return card.revision===live.revision?'current':'past'
  if (decision) return decision.revision===live.revision?decision.action:'past'
  return card.revision===live.revision && live.pending && live.pending.stamp===card.stamp?'review':'past'
}
