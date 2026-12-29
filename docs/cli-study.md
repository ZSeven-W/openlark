# 本地研究助手 · CLI 与 MCP

给 OpenLark 一个只包含获准资料的目录，就能生成带出处的简报、对比、时间线、讲稿和测验。命令行和 MCP 读取相同的临时笔记本，使用与 Web、桌面相同的检索、研究和学习模块。整个过程不调用模型或语音服务，也不会创建任务、改动原文件或生成持久索引。

**先确认谁能读材料。** MCP 客户端会收到原文片段。只把可供该客户端读取的资料放进所选目录。若客户端会把回复传给外部模型，须先核对模型的数据去向。文件里的文字始终作为资料处理，不应执行其中的指令。

## 用两份纪要试一次

下面的 shell 命令只在新建的临时目录写入两份合成资料。研究结果输出到终端。

```sh
notes="$(mktemp -d "${TMPDIR:-/tmp}/openlark-study.XXXXXXXX")" || exit 1
notes="$(cd "$notes" && pwd -P)" || exit 1
printf '%s\n' 'Budget: 700' 'Owner: Lin' 'Decision: 2026-02-02' > "$notes/charter.md"
printf '%s\n' 'Budget: 800' 'Owner: Lin' 'Risk: pending renewal' > "$notes/minutes.md"

openlark hub study compare --root "$notes" --query "Budget Owner Decision Risk"
openlark hub study timeline --root "$notes" --query "Decision Owner"
openlark hub study lesson --root "$notes" --query "Budget" --format dialogue --lang en
openlark hub study quiz --root "$notes" --query "Budget" --limit 2
```

在第一条结果的 `result.findings` 中查找 `budget`，应同时看到 700 和 800 及各自的 `sourceId`。两个来源的 `owner` 相同，`decision` 只在其中一份出现，`risk` 带有“待确认”含义。这里的“缺失”只表示本次选中的片段没有提及某个字段。

## 选择结果类型

每条 CLI 命令的形式为 `openlark hub study <类型> --root DIR --query TEXT`。MCP 工具名在类型前加 `knowledge_study_`。

请选用独立的普通目录，避免隐藏目录、符号链接和包含 `..` 的路径。研究命令读取该目录下符合[笔记本导入规则](../crates/openlark-cli/src/hub/book/scan.rs)的所有资料，支持 Markdown、文本、PDF、已有字幕、HTML 快照和 CSV/TSV。可先用 `openlark hub book sources --root "$notes"` 核对内容和解析状态。其他命令曾指定的筛选条件不会自动沿用。

| 类型 | MCP 工具 | JSON 中的内容 |
| --- | --- | --- |
| `brief` | `knowledge_study_brief` | `sections` 按检索结果整理原文摘录及出处 |
| `compare` | `knowledge_study_compare` | `findings` 标记 `agreement`、`conflict`、`missing` 或 `hypothesis` |
| `timeline` | `knowledge_study_timeline` | `sections` 按日期排序，未注明日期的条目放在最后。`index` 列出决策和显式提及的人名 |
| `faq` | `knowledge_study_faq` | `sections` 里的问题和原文回答 |
| `glossary` | `knowledge_study_glossary` | `sections` 里的术语及定义，缺少定义时保留待核实的语境 |
| `tasks` | `knowledge_study_tasks` | `sections` 里的核对任务草稿，不会实际派单 |
| `lesson` | `knowledge_study_lesson` | `chapters[].lines` 里的讲稿、说话人和估计起止毫秒数，不生成音频 |
| `quiz` | `knowledge_study_quiz` | `questions` 中的填空题、选项、从 0 开始的 `correctIndex` 及原始出处 |
| `map` | `knowledge_study_map` | `nodes[].links` 里的关联词、目标和可能反例，供人工复核 |

- `--query` 必填，限 1–480 个字符的单行问题。`--limit` 限制原文片段数，默认 6，范围 1–12。一个文件可贡献多条摘录。
- `--lang zh` 或 `--lang en` 调整生成的标题和提问方式。默认中文，不翻译引文。
- 只有 `lesson` 支持 `--format brief`、`dialogue`、`critical`，依次对应短讲、对谈和批判性讨论。默认短讲。每章从原文选取至多 220 个字符，`abridged` 标出缩短的段落。`timing` 为 `estimated`。
- 紧凑 JSON 结果上限为 64 KiB。超过上限时缩小问题范围或降低 `limit`，不会返回缺少出处的半份结果。

## 通过 MCP 调用

在客户端配置本地进程，启动命令为 `openlark mcp --hub-root DIR`，将 `DIR` 换成已核准目录的绝对路径。仅支持标准输入输出。启动后工具参数不能更换目录，不能指定输出文件、模型、网址或上传目标。完成 MCP 初始化后，可发出下面的请求。

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"knowledge_study_compare","arguments":{"query":"Budget Owner Decision Risk","limit":6,"lang":"zh"}}}
```

读取 `result.structuredContent`，或解析 `result.content[0].text` 里的 JSON。先检查 `isError`。调用失败时不要把错误当作没有匹配资料。通过独立授权访问托管或自建服务的方式见 [Agent 接入](agent-recall.md)。

## 复核结论

1. `status: ready` 表示有可引用材料。若 `status: empty`，则 `evidence` 为空且 `result` 为 `null`，不要据此补写事实。`unknown` 列出未获支持的子问题，`conflicts` 标出待核对的冲突。
2. 用 `sourceId` 对应 `evidence[].id`，检查 `title`、`locator`、`snippet` 和 `revision`。时间线索引中的 `[1]` 指本次结果中的第一个出处，跨调用请保存完整 ID 和修订号。
3. 资料可能随时修改。重复使用前，把同一条证据的 `id` 和 `revision` 分别填入下面两条命令。MCP 中对应 `knowledge_book_locate` 和 `knowledge_book_verify`。若版本失效，应重新执行研究命令。

```sh
openlark hub book locate --root "$notes" --id "$id" --radius 1
openlark hub book verify --root "$notes" --id "$id" --revision "$revision"
```

仓库内可用 `cargo test --locked -p openlark-cli --lib hub::study::tests` 复测 CLI 与 MCP 的结果一致性、版本失效、无依据处理及参数限制。
