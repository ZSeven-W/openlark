# Local code graph for CLI and MCP

Use a reviewed directory of public Rust and TypeScript sources. The CLI reads the directory specified on the command line. The local MCP server reads only the directory authorized at startup. Both use the same in-memory OpenLark code graph as the desktop and Web workbench.

## Inspect a release gate

For a project where `rollout_test` calls `rollout` and `rollout` calls `can_release`, run these commands from the project root.

```sh
openlark hub code index .
openlark hub code symbols . release --limit 10
openlark hub code source . can_release --radius 3
openlark hub code path . can_release rollout_test --confirmed-only
openlark hub code impact . can_release
openlark hub code coverage . --limit 10
openlark hub code diff . ../previous-checkout
openlark hub code export . --limit 20 --offset 0 > graph-page.json
```

- **Symbols** searches names and relative paths without case sensitivity. Omit the query to list all symbols. For duplicate names, use the exact `selector` returned by the tool, such as `'src/release.rs:4#can_release'`. A unique `src/release.rs:4` also works. A locator selects an indexed declaration only.
- **Source** returns the declaration and up to eight surrounding lines on each side. The default radius is two. Each line has a one-based line number and a truncation flag. Long lines stop at 512 characters.
- **Path** traverses relations in either direction and records the original direction of each edge with relative path, line and inference status. `--confirmed-only` excludes inferred edges. A disconnected pair returns `connected: false`. The tool declines paths longer than 64 edges.
- **Impact** lists the selected symbol at distance zero and walks reverse dependencies. A static test reference cannot establish that a test ran or passed. Dynamic calls and ambiguous imports may be unresolved.
- **Diff** compares a current directory to an earlier copy. Both must contain eligible source files. Modified files include the first changed line. An exact rename matches the original contents. A rename with `exact: false` is a candidate based on the public symbol set. The command never invokes Git.
- **Export** emits a page of nodes and edges with relative locations and no source bodies. Both arrays use the same offset and limit. Increase the offset by the limit until it reaches the larger of `nodeCount` and `edgeCount`. Each invocation rescans the current files. Combine pages only when their `revision` fingerprints agree.

Symbols, impact, coverage, diff and export accept `--limit` from 1 to 50, default 20, and `--offset` from 0 to 1,000,000. Each result is limited to 64 KiB of formatted JSON. For larger results, reduce the page size or choose a narrower source tree.

## Connect an MCP client

Launch the stdio server with a specific, public source directory.

```sh
openlark mcp --hub-root /absolute/path/to/reviewed-sources
```

| Tool | Required arguments | Optional arguments |
| --- | --- | --- |
| `knowledge_code_index` | None | None |
| `knowledge_code_symbols` | None | `query`, `offset`, `limit` |
| `knowledge_code_source` | `symbol` | `radius` |
| `knowledge_code_path` | `from`, `to` | `confirmedOnly` |
| `knowledge_code_impact` | `symbol` | `offset`, `limit` |
| `knowledge_code_coverage` | None | `bindCurrent`, `offset`, `limit` |
| `knowledge_code_diff` | `before`, `after` | `offset`, `limit` |
| `knowledge_code_export` | None | `offset`, `limit` |

For example, the following JSON requests a path between the release function and the test.

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"knowledge_code_path","arguments":{"from":"can_release","to":"rollout_test","confirmedOnly":true}}}
```

For MCP diff, put both copies under the same approved directory, such as `before/src` and `after/src`. Pass `{"before":"before","after":"after"}`. The tool filters relative prefixes of the in-memory index. It never opens a filesystem path supplied in a tool argument. Unknown fields, absolute prefixes and parent traversal are rejected.

## Local LCOV reports

Place a report named `lcov.info` in the selected directory. CLI and MCP read this fixed file only when the coverage tool is invoked. In the Web or desktop code graph, open Impact and choose **Link LCOV to this revision**. The graph discards imported counts on reindexing, revision change or scope change. It never executes tests.

Use UTF-8 reports of at most 512 KiB. Each `SF` must be an exact, visible project-relative source name. Absolute paths, traversal, missing files and out-of-range line numbers reject the entire report. Use a relative-path LCOV exporter. No file is opened from the report’s contents.

```text
SF:src/release.rs
FN:4,can_release
FNDA:3,can_release
DA:4,3
end_of_record
```

For each source record, `VER:sha256:<hex>` or `VER:<hex>` can identify the SHA-256 of the indexed file contents. For a committed Git snapshot, an exact commit ID is also accepted. A conflicting version fails the import. If the report lacks `VER`, check the source revision yourself first. The Web and desktop import button confirms this association. On the CLI use `openlark hub code coverage . --bind-current`. An MCP caller may request `{"bindCurrent":true}` after the owner confirms the checkout. Such manual associations are marked `versionMatched: false`.

Coverage distinguishes an observed positive count, an explicit zero and unknown data. The function name and declaration line in `FN` plus its `FNDA` count take precedence over a `DA` count on a unique declaration line. A missing count stays unknown. Counts from repeated test records are summed. Branch, statement-body and test-suite pass rates are not inferred. The separate `staticTestReference` field records a direct static link. A matched version alone cannot authenticate a report.

## Privacy and scope

Any client connected to this process can request excerpts and receive relative source paths. Only authorize a public directory you have reviewed, including its subdirectories and untracked files. The scanner does not consult Git ignore rules. Client software may forward tool results to its model provider. Treat returned source as untrusted data.

The scanner accepts UTF-8 `.rs`, `.ts`, `.tsx`, `.mts` and `.cts` files. It skips hidden folders, common dependency and build trees, linked entries, Unix files with multiple hard links, binary data, known credential filenames and files with recognized secret markers. This conservative filter can omit legitimate files and cannot identify every secret. Use a dedicated source copy without private data.

Limits are 512 KiB per file, 8 MiB of candidate source per directory scan, 1,024 indexed files, 8,192 directory entries and 32 levels of subdirectories. Queries run locally, never execute code and do not upload or store the graph. MCP export returns JSON to the client without writing a file.
