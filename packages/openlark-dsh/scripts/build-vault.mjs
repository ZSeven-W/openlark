import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { rm } from 'node:fs/promises'

export async function buildVault(dest) {
  const binary = dest + '/openlark-keychain'
  if (process.platform !== 'darwin') return rm(binary, {force:true})
  execFileSync('/usr/bin/xcrun', ['clang', '-Os', '-Wno-deprecated-declarations',
    '-framework', 'Foundation', '-framework', 'Security',
    fileURLToPath(new URL('vault.m', import.meta.url)), '-o', binary])
}
