import { describe, expect, it } from "vitest";
import {
  NoemaMemory,
  createWikiTools,
  extractWikilinks,
  normalizeSlug,
  reverseEngineerCodebase,
} from "../src/index.js";

describe("@zseven-w/wiki-sdk", () => {
  it("reverse-engineers a codebase into LLM-Wiki + Knowledge Graph + Noema memories", () => {
    const bundle = reverseEngineerCodebase(
      [
        {
          relPath: "Cargo.toml",
          content: '[package]\nname = "openlark-demo"\nversion = "0.1.0"',
        },
        {
          relPath: "crates/server/routes.rs",
          content: 'pub fn routes() { app.route("/api/wiki/spaces", get(list)); }\npub struct WikiService;',
        },
      ],
      { name: "Demo Wiki", autoAcceptMemories: true },
    );
    expect(bundle.outcome.graphNodes).toBeGreaterThan(0);
    expect(bundle.mermaid).toContain("flowchart");
    expect(bundle.session.lint().totalPages).toBeGreaterThan(0);
    expect(bundle.session.query("WikiService").matchedPages.length).toBeGreaterThan(0);

    expect(extractWikilinks("See [[architecture]] and [[modules/server]]")).toEqual([
      "architecture",
      "modules/server",
    ]);
    expect(normalizeSlug("Modules/Server")).toBe("modules/server");

    expect(NoemaMemory.containsSecretMaterial("ghp_1234567890abcdef1234567890abcdef1234")).toBe(true);
    const noema = new NoemaMemory();
    const blocked = noema.submitCandidate({ text: "OPENAI_API_KEY=sk-proj-secretvalue1234567890" });
    expect(blocked.route).toBe("rejected_secret");

    const kit = createWikiTools(bundle.session);
    const recalled = kit.execute("noema_recall", { query: "WikiService" }) as { hits: unknown[] };
    expect(recalled.hits).toBeDefined();
  });
});
