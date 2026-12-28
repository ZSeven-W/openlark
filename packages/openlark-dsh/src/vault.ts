import { execFile } from 'node:child_process'
import { homedir, userInfo } from 'node:os'
import { join } from 'node:path'
import type { Region } from './types.js'

export type Grant = { id:string; region:Region; bearer:string; account:string; name:string }
export interface Vault {
  read():Promise<Grant | undefined>
  add(value:Grant):Promise<void>
  clear(id:string):Promise<void>
}

// Do not query a real login keychain from isolated homes or test workers.
export function deviceVault(): Vault | undefined {
  if (process.platform !== 'darwin' || process.env.NODE_TEST_CONTEXT || homedir()!==userInfo().homedir) return
  const helper=join(import.meta.dirname,'openlark-keychain')
  function run(op:string, data?:object) {
    return new Promise<string>((resolve,reject)=>{
      const proc=execFile(helper,[op,'device'],{timeout:4000,maxBuffer:4096,encoding:'utf8'},(error,output)=>{
        if (error) reject(Error(error.code===2?'occupied':'unavailable'))
        else resolve(output)
      })
      proc.stdin?.on('error',()=>{}).end(data?JSON.stringify(data):'')
    })
  }
  return {
    async read() {
      const value=await run('read')
      if (!value) return
      const v=JSON.parse(value)
      if (!v || !['cn','tech'].includes(v.region) || typeof v.bearer!=='string' ||
          !/^[a-zA-Z0-9_-]{43}$/.test(v.bearer) || typeof v.name!=='string' || v.name.length>70 ||
          typeof v.account!=='string' || !/^[a-f0-9]{64}$/.test(v.account) ||
          typeof v.id!=='string' || !/^[a-f0-9-]{36}$/.test(v.id)) throw Error('invalid')
      return v as Grant
    },
    async add(value) { await run('add',value) },
    async clear(id) { await run('clear',{id}) },
  }
}
