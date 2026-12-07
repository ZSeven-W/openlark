import { describe, expect, it } from "vitest";
import { exportCsvRust, importCsvRust, queryRecordsRust } from "../src/index.js";

describe("@zseven-w/base-sdk Rust WASM bridge", () => {
  it("imports/exports CSV and queries records via Rust WASM", () => {
    const snap = importCsvRust<{
      tables: Array<{ id: number }>;
      fields: Array<{ tableId: number }>;
      records: Array<{ tableId: number; values: Record<string, unknown> }>;
    }>("Name,Score\nAlice,95\nBob,80\n", "Students");
    const tableId = snap.tables[0].id;
    const csv = exportCsvRust(snap, tableId);
    expect(csv).toContain("Alice");

    const queried = queryRecordsRust<{ total: number }>(
      snap.fields,
      snap.records,
      { search: "Alice" },
    );
    expect(queried.total).toBe(1);
  });
});
