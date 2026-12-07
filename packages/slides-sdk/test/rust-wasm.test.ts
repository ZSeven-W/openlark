import { describe, expect, it } from "vitest";
import { exportSlidesToPptxRust, parsePptxToSlidesRust, renderSlideSvgRust } from "../src/index.js";

describe("@zseven-w/slides-sdk Rust WASM bridge", () => {
  it("exports, parses, and renders slides SVG via Rust WASM", () => {
    const slide = { title: "Architecture", body: "Pure Rust", shapes: [] };
    expect(renderSlideSvgRust(slide)).toContain("<svg");
    const pptx = exportSlidesToPptxRust([slide]);
    const parsed = parsePptxToSlidesRust<{ pages: Array<{ title: string }> }>(pptx);
    expect(parsed.pages[0].title).toBe("Architecture");
  });
});
