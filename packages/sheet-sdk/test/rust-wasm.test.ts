import { describe, expect, it } from "vitest";
import { calculateSheet, evalSheetRust, readXlsxRust, writeXlsxRust } from "../src/index.js";

describe("@zseven-w/sheet-sdk Rust WASM bridge", () => {
  it("matches TS formula evaluation and XLSX roundtrip via Rust WASM", () => {
    const cells = { "0:0": "10", "1:0": "20", "2:0": "=SUM(A1:A2)" };
    expect(calculateSheet(cells)["2:0"]).toBe(30);
    expect(evalSheetRust(cells)["2:0"]).toBe(30);

    const xlsx = writeXlsxRust({
      sheets: [{ name: "Sales", cells: [{ row: 0, col: 0, value: "OpenLark" }] }],
    });
    const parsed = readXlsxRust<{ workbook: { sheets: Array<{ cells: Array<{ value: string }> }> } }>(xlsx);
    expect(parsed.workbook.sheets[0].cells[0].value).toBe("OpenLark");
  });
});
