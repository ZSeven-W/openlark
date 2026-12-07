import { describe, expect, it } from "vitest";
import { OpenPencilDocument, createOpenPencilTools, wcagContrast } from "../src/index.js";

describe("@zseven-w/openpencil-sdk", () => {
  it("renders SVG, runs WCAG lint, exports 4 targets, and dispatches AI tools", () => {
    const doc = OpenPencilDocument.createStarter("ui-card");
    expect(doc.computeLayout().length).toBeGreaterThan(0);
    expect(doc.renderSvg()).toContain("<svg");
    expect(doc.exportCode("html")).toContain("OpenPencil Export");
    expect(doc.exportCode("react")).toContain("export function");
    expect(doc.exportCode("css")).toContain(":root");
    expect(doc.exportCode("arkts")).toContain("@Component");
    expect(Array.isArray(doc.lint())).toBe(true);
    expect((wcagContrast("#1F2329", "#FFFFFF") ?? 0)).toBeGreaterThan(10);

    const parsed = OpenPencilDocument.fromMarkdown(doc.toMarkdownBlock());
    expect(parsed).toHaveLength(1);

    const kit = createOpenPencilTools(doc);
    const gen = kit.execute("op_generate", { prompt: "Add a green analytics dashboard badge" }) as {
      summary: string;
    };
    expect(gen.summary.length).toBeGreaterThan(0);
    const exported = kit.execute("op_export_code", { target: "react" }) as { code: string };
    expect(exported.code).toContain("export function");
  });
});
