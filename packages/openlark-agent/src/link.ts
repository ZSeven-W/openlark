import { join } from 'node:path'
import { readFile } from 'node:fs/promises'
import { privateDir } from './local.js'

declare const BUILD_VERSION: string
export const version = BUILD_VERSION
export const descriptor = join(privateDir, 'session.json')
export const link = join(privateDir, 'OpenLark.html')
export async function current() {
  let data
  try {
    data = JSON.parse(await readFile(descriptor, 'utf8'))
  } catch (e: any) {
    if (e.code === 'ENOENT') return
    throw e
  }
  const { port, token } = data
  if (!Number.isSafeInteger(port) || port < 1024 || port > 65535 || !/^[0-9a-f]{64}$/.test(token))
    throw Error('本机会话异常')
  const base = 'http://127.0.0.1:' + port
  const request = async (path: string, input: unknown, timeout: number) => {
    const response = await fetch(base + path, {
      method: 'POST',
      redirect: 'error',
      headers: { 'X-OpenLark': token, 'content-type': 'application/json' },
      body: JSON.stringify(input),
      signal: AbortSignal.timeout(timeout),
    })
    if (!response.ok) throw Error('无法连接本机 OpenLark 会话')
    return response.json()
  }
  try {
    const info = await request('/ping', {}, 3000)
    if (info.version !== version) throw Error('已有其他版本的 OpenLark 会话，请等待空闲退出后重试')
  } catch (e: any) {
    if (e.cause?.code === 'ECONNREFUSED') return
    throw e
  }
  return (body: unknown) => request('/rpc', body, 45000)
}
