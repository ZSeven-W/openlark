import { build } from 'esbuild'
import { access, copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
process.chdir(fileURLToPath(new URL('..', import.meta.url)))
const wasm = '../openlark-wasm/pkg/openlark_wasm_bg.wasm'
await access(wasm).catch(() => {
  throw new Error('Missing OpenLark WASM. Run pnpm run build:wasm in the repository root first.')
})
const { name } = JSON.parse(await readFile('package.json', 'utf8'))
await mkdir('dist', { recursive: true })
const node = { bundle: true, platform: 'node', target: 'node22', format: 'esm', charset: 'utf8' }
await build({ ...node, entryPoints: ['src/runtime.ts'], outfile: 'dist/engine.js', minify: true })
await copyFile(wasm, 'dist/openlark_wasm_bg.wasm')
await build({ ...node, entryPoints: ['src/index.ts'], outfile: 'dist/index.js', external: ['./engine.js'] })
const client = await build({
  entryPoints: ['src/client.tsx'],
  platform: 'browser',
  target: 'es2022',
  format: 'cjs',
  jsx: 'automatic',
  external: ['react', 'react/jsx-runtime', 'react-dom'],
  bundle: true,
  write: false,
  charset: 'utf8',
})
await writeFile(
  'dist/client.js',
  [
    'window.__ModuleLoader__.load({ id: ' + JSON.stringify(name) + ', factory: (require) => {',
    'var module = { exports: {} }; var exports = module.exports;',
    client.outputFiles[0].text,
    'return module.exports; } });',
    '',
  ].join('\n'),
)
import { buildVault } from './build-vault.mjs'
await buildVault('dist')
