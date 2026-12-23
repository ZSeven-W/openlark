import { describe, expect, it } from "vitest";
import { Doc } from "../src/doc";
import type { Op } from "../src/ops";

/** Small deterministic PRNG (mulberry32). */
function rng(seed: number): (n: number) => number {
  let a = seed;
  return (n) => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return Math.floor((((t ^ (t >>> 14)) >>> 0) / 4294967296) * n);
  };
}

/**
 * Reading after every op keeps the char order up to date step by step; reading
 * once at the end builds it from scratch. Both must agree.
 */
describe("cached char order", () => {
  it("matches a full traversal under concurrent edits", () => {
    for (let seed = 0; seed < 60; seed++) {
      const below = rng(seed);
      const docs = [1, 2, 3, 4].map((c) => new Doc(c));
      const create = docs[0].createBlock("paragraph");
      const log: Op[] = [create];
      for (const d of docs.slice(1)) d.apply(create);
      let next = 0x4e00;
      for (let round = 0; round < 25; round++) {
        // Everybody edits the same version, so that many chars are siblings.
        const ops: Op[] = [];
        for (const d of docs) {
          for (let k = below(4); k > 0; k--) {
            const at = below(d.text(create.id).length + 1);
            if (below(100) < 30) ops.push(...d.deleteText(create.id, at, 1 + below(3)));
            else {
              const text = Array.from({ length: 1 + below(3) }, () => String.fromCharCode(next++)).join("");
              ops.push(d.insertText(create.id, at, text)!);
            }
          }
        }
        for (const d of docs) {
          for (const op of ops) {
            d.apply(op);
            if (below(100) < 70) d.text(create.id);
          }
        }
        log.push(...ops);
      }
      const fresh = new Doc(9);
      for (const op of log) fresh.apply(op);
      const expected = fresh.visibleIds(create.id);
      for (const d of docs) expect(d.visibleIds(create.id), `seed ${seed}`).toEqual(expected);
    }
  });

  it("rejects positions outside the text", () => {
    const doc = new Doc(1);
    const block = doc.createBlock("paragraph").id;
    doc.insertText(block, 0, "abc");
    doc.deleteText(block, 1, 1);
    expect(() => doc.insertText(block, 3, "x")).toThrow(RangeError);
    expect(() => doc.insertText(block, -1, "x")).toThrow(RangeError);
    doc.insertText(block, 2, "x");
    expect(doc.text(block)).toBe("acx");
  });
});
