# 本机资料夹问答与引用核对

把允许交给工具读取的资料单独放在一个目录。CLI 和本机 MCP 共用 OpenLark 的笔记本索引、冲突检测和引用核对。每次调用在内存中重建索引，能直接看到文件变更。索引器只读，不写入工作区或缓存，也不会发起网络请求。

## 从问题回到原文

假设 `./research` 中有 `plans` 和 `minutes` 两个资料夹。以下命令用 `jq` 从 JSON 中取出一条引用，再读取上下文并逐字核对。

```sh
root="$(cd ./research && pwd -P)"
openlark hub book sources --root "$root"

answer="$(openlark hub book ask --root "$root" \
  --source plans --source minutes --exclude plans/archive \
  --query '项目预算是多少？谁负责验收？' --limit 6)"
printf '%s\n' "$answer" | jq '{evidence, conflicts, unknown, searched}'

if printf '%s\n' "$answer" | jq -e '.evidence | length > 0' >/dev/null; then
  id="$(printf '%s\n' "$answer" | jq -r '.evidence[0].id')"
  rev="$(printf '%s\n' "$answer" | jq -r '.evidence[0].revision')"
  quote="$(printf '%s\n' "$answer" | jq -r '.evidence[0].snippet')"
  openlark hub book locate --root "$root" --source plans --source minutes \
    --exclude plans/archive --id "$id" --radius 1
  openlark hub book verify --root "$root" --source plans --source minutes \
    --exclude plans/archive --id "$id" --revision "$rev" --snippet "$quote"
fi
```

| 命令 | MCP 工具 | 返回数据 |
| --- | --- | --- |
| `sources`（别名 `index`） | `knowledge_book_sources` | `sources` 列出相对路径、资料 ID、类型、版本、段数和解析错误。重复内容按排序后的路径去重。 |
| `ask` | `knowledge_book_ask` | `evidence` 是逐字摘录。`conflicts` 用 `left`、`right` 标出不同资料中同名字段的不同取值，两者都是证据 ID。`unknown` 列出未命中的子问题，`searched` 列出实际检索过的资料。 |
| `locate` | `knowledge_book_locate` | 按证据 ID 返回该位置的当前原文和前后段落。`radius` 的范围为 0–3，默认 1。 |
| `verify` | `knowledge_book_verify` | 按证据 ID 和保存的 `revision` 核对，传入 `snippet` 还能核对摘录。程序应检查 JSON 中的 `valid`。 |

`verify` 的状态包括 `verified`、`changed`、`quote_mismatch` 和 `unavailable`。`changed` 表示文件已发生变化，即使该行内容相同也需要复核。移动目录、移除文件、修改筛选范围或删掉对应段落都可能导致引用失效。`locate` 读取当前位置的原文，使用前应先核对版本。

## 本机 MCP

以 `openlark mcp --hub-root /absolute/path/to/research` 启动 stdio 服务。客户端将可读取这个目录内符合条件的资料。工具参数无法更换根目录。请根据客户端和其所用模型的隐私设置，决定可以交给它们的资料范围。把返回的摘录视作未经信任的原文数据。

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "knowledge_book_ask",
    "arguments": {
      "query": "项目预算是多少？",
      "sources": ["plans", "minutes"],
      "exclude": ["plans/archive"],
      "limit": 6
    }
  }
}
```

- 所有命令都支持重复的 `--source` 和 `--exclude`。对应 MCP 参数为 `sources` 和 `exclude` 字符串数组，各最多 64 项。使用区分大小写的相对文件名或目录名，以 `/` 分隔。排除优先。未选择来源时检索整个授权目录。
- 查询最多 480 个字符，`limit` 默认为 8，允许 1–16。冲突检测仅比较返回结果中的同名键值。需要更多依据时请调整查询和筛选条件。
- 证据 ID 与授权根目录、相对路径和段落位置有关。`line:0` 是第一行，`page:2:0` 是第 2 页首段，`time:1200:2999:0` 是 1200–2999 毫秒的首条字幕。`@` 后的数字为段内 UTF-8 字节偏移。无法可靠分页时会使用 `text` 定位。

## 读取边界

支持 UTF-8 的 Markdown、TXT、HTML、CSV、TSV、SRT、WebVTT 以及能提取文字的 PDF。扫描版 PDF 请先在本机做 OCR。解析失败的资料可以在 `sources` 中查看 `error`。目录内最多遍历 8192 个条目和 16 层子目录，最多选择 256 个文件，单个文件上限 6 MiB，总量上限 12 MiB。

请使用专用、稳定的资料目录，避开符号链接、隐藏目录和构建产物。机密文件名、常见密钥和密码赋值会触发过滤。自动识别可能遗漏非常规格式，授权前请主动移除凭据与无关资料。`sources` 和 `exclude` 只用于缩小一次查询的范围，长期授权边界由启动进程时选择的目录决定。
