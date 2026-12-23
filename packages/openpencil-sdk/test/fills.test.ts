import { expect, it } from "vitest";
import { OpenPencilDocument } from "../src/index.js";

it("keeps radial gradient settings and draws them", () => {
  const fill = [
    {
      type: "radial_gradient",
      cx: 0.25,
      cy: 0.5,
      radius: 0.75,
      stops: [
        { offset: 0, color: "#ff0000" },
        { offset: 1, color: "#0000ff" },
      ],
    },
  ];
  const doc = OpenPencilDocument.fromJson({
    version: "1.0.0",
    name: "Gradient",
    pages: [
      {
        id: "page",
        name: "Page",
        children: [{ id: "box", type: "rectangle", x: 0, y: 0, width: 100, height: 100, fill }],
      },
    ],
  });
  expect(doc.renderSvg()).toContain("<radialGradient");
  const [reread] = OpenPencilDocument.fromMarkdown(doc.toMarkdownBlock());
  expect(reread.toJson().pages[0].children).toMatchObject([{ fill }]);
});
