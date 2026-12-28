import { constants } from 'node:fs'
import { lstat, mkdir, open, readdir, realpath, rename, unlink, writeFile } from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import { homedir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { filename, type Files } from '../../openlark-dsh/src/storage.js'

export const privateDir = join(homedir(), '.openlark-agent')
export async function directory(path: string, privateOnly = false) {
  await mkdir(path, { recursive: true, mode: 0o700 })
  const s = await lstat(path)
  if (!s.isDirectory() || s.uid !== process.getuid?.() || (privateOnly && s.mode & 0o077))
    throw Error('请使用本人所有的本机目录，且不要共享会话目录')
  return realpath(path)
}
export async function local() {
  const root = await directory(join(homedir(), 'OpenLark'))
  function file(path: unknown) {
    if (typeof path !== 'string' || dirname(path) !== root || resolve(path) !== path)
      throw Error('文件不在 OpenLark 目录')
    return path
  }
  async function stat(path: unknown) {
    try {
      const s = await lstat(file(path), { bigint: true })
      return {
        type: s.isFile() && s.nlink === 1n ? 'file' : 'other',
        size: Number(s.size),
        version: [s.dev, s.ino, s.ctimeNs, s.size].join('/'),
      }
    } catch (e: any) {
      if (e.code !== 'ENOENT') throw e
    }
  }
  const fs: Files = {
    resolve: async (path) => resolve(root, path),
    processPath: String,
    contains: (_, path) => dirname(String(path)) === root,
    stat,
    lstat: (name) => stat(resolve(root, name)),
    async readBytes(target, signal, max) {
      const fd = await open(file(target), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
      try {
        const s = await fd.stat()
        if (!s.isFile() || s.nlink !== 1 || s.size > max) throw Error('只接受大小限制内的普通文件')
        signal?.throwIfAborted()
        const data = await fd.readFile()
        if (data.length > max) throw Error('文件过大')
        return data
      } finally {
        await fd.close()
      }
    },
    async writeText(target, value, intent) {
      const path = file(target)
      const options = { flag: 'wx', mode: 0o600 }
      if (intent.kind === 'createIfAbsent') await writeFile(path, value, options)
      else {
        const temp = join(root, '.' + randomUUID())
        await writeFile(temp, value, options)
        try {
          if ((await stat(path))?.version !== intent.version) throw Error('原稿已修改，请重新核对')
          await rename(temp, path)
        } finally {
          await unlink(temp).catch(() => {})
        }
      }
      return { after: value }
    },
  }
  return {
    scope: { session: 'personal', fs, policy: { workspaceRoot: root, mode: 'workspace-write' } },
    async list() {
      const files = await readdir(root, { withFileTypes: true })
      return files
        .filter((f) => f.isFile() && !/^[.~]/.test(f.name) && /\.(openlark\.json|xlsx|docx)$/i.test(f.name))
        .map((f) => f.name)
        .sort()
    },
    async input(name: string) {
      const suffix = /\.(xlsx|docx)$/i.exec(name)?.[0]
      if (!suffix) throw Error('仅可导入 .xlsx 和 .docx')
      return Buffer.from(
        await fs.readBytes(join(root, filename(name, suffix)), undefined, 2 * 1024 * 1024),
      ).toString('base64')
    },
  }
}
