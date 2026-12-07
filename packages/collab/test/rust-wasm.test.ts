import { describe, expect, it } from "vitest";
import { Doc, ROOT, Tx, encodeOps, encodeClientMsg, decodeClientMsg } from "../src/index.js";
import {
  WasmDoc,
  decodeClientMsgRust,
  decodeOpsRust,
  encodeClientMsgRust,
  encodeOpsRust,
  keyBetweenRust,
} from "../src/rust-wasm.js";

describe("@zseven-w/collab Rust WASM binary parity", () => {
  it("encodes identical ops and protocol frames across TS and Rust WASM", () => {
    const doc = new Doc(1);
    const tx = new Tx(doc);
    const b = tx.create("paragraph", null, ROOT);
    tx.insert(b, 0, "Bit parity");

    const tsBytes = encodeOps(tx.ops);
    const rustBytes = encodeOpsRust(tx.ops);
    expect(Buffer.from(tsBytes).equals(Buffer.from(rustBytes))).toBe(true);

    const decoded = decodeOpsRust<Array<{ t: string }>>(tsBytes);
    expect(decoded.length).toBe(tx.ops.length);

    const wdoc = new WasmDoc(2);
    expect(wdoc.apply_ops_bytes(tsBytes)).toBe(tx.ops.length);
    const createdKey = `${b.client}:${b.clock}`;
    expect(wdoc.text(createdKey)).toBe("Bit parity");
    wdoc.free();

    const hello = { type: "hello" as const, docId: 9, clientId: 1, lastSeq: 0, historyEpoch: 2 };
    const tsFrame = encodeClientMsg(hello);
    const rustFrame = encodeClientMsgRust(hello);
    expect(Buffer.from(tsFrame).equals(Buffer.from(rustFrame))).toBe(true);
    expect(decodeClientMsgRust(tsFrame)).toEqual(decodeClientMsg(rustFrame));
    expect(keyBetweenRust("", "")).toBeTruthy();
  });
});
