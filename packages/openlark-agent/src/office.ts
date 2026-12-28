import { createServer } from 'node:http'
import { randomBytes } from 'node:crypto'
import { readFile, writeFile, rename, unlink, stat } from 'node:fs/promises'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { join } from 'node:path'
import { desk, type Panel } from './desk.js'
import { privateDir, directory } from './local.js'
import { current, descriptor, link, version } from './link.js'

process.umask(0o077)
await directory(privateDir, true)
const page = await readFile(join(import.meta.dirname, 'panel.html'))
const random = () => randomBytes(32).toString('hex')
const token = random()
const panels = new Map<string, Panel>()
let origin = '',
  last = Date.now(),
  active = 0
async function replace(path: string, data: string) {
  const tmp = path + '.' + random()
  await writeFile(tmp, data, { mode: 0o600, flag: 'wx' })
  await rename(tmp, path)
}
const app = await desk(async (panel) => {
  const id = random()
  panels.set(id, panel)
  if (panels.size > 12) {
    const first = panels.keys().next().value!
    const old = panels.get(first)?.file
    panels.delete(first)
    if (old) await unlink(old).catch(() => {})
  }
  const url = origin + '/#' + id
  const file =
    panel.intent === 'preview' ? join(privateDir, 'Review-' + random().slice(0, 16) + '.html') : link
  panel.file = file
  await replace(
    file,
    '<!doctype html><meta charset="utf-8"><meta http-equiv="refresh" content="0;url=' +
      url +
      '"><title>OpenLark</title>',
  )
  if (panel.intent === 'preview' && !panel.interactive) return file
  if (panel.interactive && process.env.OPENLARK_NO_BROWSER !== '1') {
    try {
      await promisify(execFile)(process.platform === 'darwin' ? '/usr/bin/open' : 'xdg-open', [url], {
        timeout: 5000,
      })
      return '已请求打开本机面板，等待本人确认。未见窗口时在本机打开 ' + file
    } catch {}
  }
  return '等待本人确认。请用户在本机打开 ' + file + '，不要代为操作'
})
function sweep() {
  if (active === 0 && Date.now() - last >= 30 * 60_000) shutdown()
}
const server = createServer(async (req, res) => {
  res.setHeader('Cache-Control', 'no-store')
  res.setHeader('X-Content-Type-Options', 'nosniff')
  res.setHeader('Referrer-Policy', 'no-referrer')
  res.setHeader(
    'Content-Security-Policy',
    "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
  )
  const deny = () => {
    res.writeHead(403).end()
  }
  if ('http://' + req.headers.host !== origin) return deny()
  if (req.method === 'GET' && req.url === '/') {
    res.setHeader('Content-Type', 'text/html; charset=utf-8')
    res.end(page)
    return
  }
  const auth = req.headers['x-openlark']
  if (req.method !== 'POST' || typeof auth !== 'string' || req.headers['content-type'] !== 'application/json')
    return deny()
  const panel = panels.get(auth)
  if (
    panel
      ? req.url !== '/ui' || req.headers.origin !== origin
      : req.headers.origin || auth !== token || !['/rpc', '/ping'].includes(req.url!)
  )
    return deny()
  res.setHeader('Content-Type', 'application/json')
  if (req.url === '/ping') {
    res.end(JSON.stringify({ version }))
    return
  }
  active++
  try {
    let body = ''
    req.setEncoding('utf8')
    for await (const chunk of req) {
      body += chunk
      if (body.length > 1_048_576) throw Error('请求过大')
    }
    const request = JSON.parse(body)
    let result
    if (panel) result = await app.review(panel, request)
    else if (request.card) result = await app.interact(request.card)
    else if (request.native) {
      const { path, revision, id } = request.native
      result = await app.native(path, revision, id)
      for (const p of panels.values())
        if (p.intent === 'preview' && p.items[0].pending?.id === id) p.applied = 'apply'
    } else result = await app.call(request)
    res.end(JSON.stringify({ result }))
  } catch (e: any) {
    const error =
      e.code === 'EEXIST' ? '文件已存在，请换一个文件名' : e.code ? '无法访问该文件或本机服务' : e.message
    res.end(JSON.stringify({ error }))
  } finally {
    active--
    last = Date.now()
  }
})
let closing = false
function shutdown() {
  if (closing) return
  closing = true
  server.close(async () => {
    app.close()
    if (
      await readFile(descriptor, 'utf8').then(
        (s) => s.includes(token),
        () => false,
      )
    ) {
      for (const p of panels.values()) if (p.file && p.file !== link) await unlink(p.file).catch(() => {})
      await unlink(link).catch(() => {})
      await unlink(descriptor).catch(() => {})
    }
    process.exitCode = 0
  })
}
for (const signal of ['SIGINT', 'SIGTERM'] as const) process.once(signal, shutdown)
server.listen(0, '127.0.0.1', async () => {
  const addr = server.address()
  if (!addr || typeof addr === 'string') throw Error('无本机端口')
  origin = 'http://127.0.0.1:' + addr.port
  // Only one worker publishes a descriptor when two hosts start concurrently.
  const guard = join(privateDir, 'starting')
  // A crash before publishing the port should not disable future starts.
  const old = await stat(guard).catch(() => undefined)
  if (old && Date.now() - old.mtimeMs > 30000) {
    const pid = Number(await readFile(guard, 'utf8').catch(() => ''))
    try {
      if (!Number.isSafeInteger(pid) || pid <= 0) throw Error('incomplete')
      process.kill(pid, 0)
    } catch (e: any) {
      if (e.code === 'ESRCH' || e.message === 'incomplete') await unlink(guard).catch(() => {})
    }
  }
  try {
    await writeFile(guard, String(process.pid), { flag: 'wx', mode: 0o600 })
  } catch (e: any) {
    if (e.code === 'EEXIST') return shutdown()
    throw e
  }
  try {
    if (await current()) return shutdown()
    await replace(descriptor, JSON.stringify({ port: addr.port, token, pid: process.pid }))
  } finally {
    await unlink(guard)
  }
  setInterval(sweep, 30000).unref()
})
