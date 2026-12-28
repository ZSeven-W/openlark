// Loaded only on first office request. The document and spreadsheet SDKs share this one WASM asset.
import { readFileSync } from 'node:fs'
import { initOpenLarkWasmSync } from '@zseven-w/openlark-wasm'
initOpenLarkWasmSync(readFileSync(new URL('./openlark_wasm_bg.wasm', import.meta.url)))
export * from './engine.js'
export * from './import.js'
