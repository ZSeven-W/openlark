import { build } from 'esbuild'
import { cp, mkdir, readFile, writeFile, chmod } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
process.chdir(fileURLToPath(new URL('..', import.meta.url)))
const root = 'dist/market/plugins/openlark'
const dest = root + '/dist'
await mkdir(dest, { recursive: true })
await cp('plugin', root, { recursive: true })
await chmod(root + '/scripts/launch', 0o755)
for (const file of ['LICENSE', 'README.md']) await cp(file, root + '/' + file)
const { version } = JSON.parse(await readFile('package.json', 'utf8'))
if (JSON.parse(await readFile(root + '/plugin.json', 'utf8')).version !== version)
  throw Error('Manifest version mismatch')
const config = { bundle: true, platform: 'node', target: 'node22', format: 'esm', charset: 'utf8' }
await build({
  ...config,
  entryPoints: ['../openlark-dsh/src/runtime.ts'],
  outfile: dest + '/engine.js',
  minify: true,
})
await cp('../openlark-wasm/pkg/openlark_wasm_bg.wasm', dest + '/openlark_wasm_bg.wasm')
await build({
  ...config,
  entryPoints: ['src/server.ts', 'src/office.ts'],
  outdir: dest,
  external: ['./engine.js'],
  define: { BUILD_VERSION: JSON.stringify(version) },
})
await cp('src/card.html',dest+'/card.html')
await cp('src/panel.html', dest + '/panel.html')
await writeFile(dest + '/package.json', '{"type":"module"}\n')
await mkdir('dist/market/.agents/plugins', { recursive: true })
await cp('marketplace.json', 'dist/market/.agents/plugins/marketplace.json')
import { buildVault } from '../../openlark-dsh/scripts/build-vault.mjs'
await buildVault(dest)
