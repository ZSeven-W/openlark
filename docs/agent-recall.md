# 独立 Agent 接入知识中枢

在 Web 或桌面版打开 **工作台 → 知识中枢 → Agent 召回**。每个接入方使用自己的凭据。相同的问题、来源、版本、权限和预算可以得到相同的证据编号，客户之间不共享待审批的请求或回执。

## 授权与审批

1. 登录个人云空间，保存笔记本和来源，点击 **新增授权**。自托管桌面端使用当前已连接服务的登录会话。会话只留在当前授权面板。
2. 填写名称和接收模型或运行环境。选择已保存的笔记本，或选择当前空间可读文档。建议每个客户端只授权所需的笔记本。
3. 初始方式为 **推荐后确认**。也可以改为逐条手选，或仅对可信客户端开启自动召回。读取已验证经验和提交候选经验分别授权，初始都关闭。有效期支持 1 至 90 天。
4. 将新凭据复制到客户端的安全凭据管理器。凭据只提供一次，丢失时请撤销后重新授权。客户端声明接收方，OpenLark 会匹配授权记录，但无法控制已交付内容的后续使用。不要把凭据粘进模型提示、文档或网址。
5. 在 **刷新授权 → 审批与回执** 查看请求，核对问题、接收方、片段、来源位置、版本和相关原因。手选方式至少勾选一条。每次批准只能领取一次，10 分钟内未领取或文档已变化时需要重新发起。
6. 点击 **撤销授权**，该客户端不能再领取任何片段。其他独立授权不受影响。已复制到其他系统的内容无法追溯删除。

授予独立 Agent 的权限保存在服务端。工作区快照和迁移包不包含独立凭据。使用新版完整备份恢复后，需重新配置 Agent 和团队授权。

## 连接地址

任何能发送 HTTPS 请求并保管独立凭据的 Agent 都可以接入，包括 Runo。每个项目、接收模型和客户端各用一份授权。无需绑定默认 Agent 或将 OpenLark 的登录会话交给调用方。

| 客户端 | 托管版与自托管版请求路径 | 请求体 |
| --- | --- | --- |
| 普通 HTTP 客户端 | `POST /api/agents` | JSON 操作 |
| 支持 HTTP 传输的 MCP 客户端 | `POST /api/mcp` | 单条 JSON-RPC 2.0 消息 |

两条路径使用独立 Agent 凭据时都能解析上述两种格式，执行相同的授权、审批、预算、原始证据校验和撤销检查。自托管版已有的其他 MCP 工具不会授予 Agent。托管版仅提供知识工具。两个入口都应使用部署方提供的 HTTPS 域名，示例域名 `ol.example.org` 仅用于演示配置。

每次请求都要从安全凭据管理器中读取一份授权并设置 `Authorization: Bearer <独立凭据>`、`Content-Type: application/json`。请求体建议控制在 64 KiB 以内。不要附加查询参数、Cookie、Origin、浏览器抓取头或内部身份票据。托管接口拒绝来自浏览器会话的 Agent 调用。登录用户的操作继续在工作台完成。自托管用户可用本人登录会话访问 `POST /api/agents/manage`，托管用户通过带身份验证的 `POST /api/cloud/snapshot` 管理授权。

## 使用 OpenLark CLI

安装包含知识中枢的 `openlark` 命令行工具。托管版可以直接选区域。下面的连通性检查只请求匿名会话，不读取工作区，也不发送登录凭据。

```sh
openlark remote health --region cn       # https://ol.zseven.cn
openlark remote health --region global   # https://ol.zseven.tech
```

通过可信的进程环境或密钥管理器注入独立授权。凭据不要写进命令行、源码、MCP 配置文件或共享终端日志。

| 变量 | 内容 |
| --- | --- |
| `OPENLARK_SERVER` | 使用 `--region` 时可省略。支持 `cn`、`global`、两区域名及自托管 HTTPS 源地址，可带 `/api` |
| `OPENLARK_AGENT_TOKEN` | 在「Agent 召回」里单独签发的凭据。只授权当前接收方和所需笔记本 |

例如，使用中国大陆授权执行 `openlark hub recall --region cn --task "发布条件" --model project-local`，或在海外 MCP 客户端使用 `openlark mcp --agent --region global`。请将区域和模型名换成签发授权时的值。MCP 进程启动后固定目标。若设置了 `OPENLARK_SERVER`，该值必须与选定区域一致。连接失败不会切换区域。自托管服务继续使用 `OPENLARK_SERVER` 并省略 `--region`。

客户端使用直连，关闭自动代理、跳转与请求重放。仅回环地址允许 HTTP，例如 `http://127.0.0.1:8080`。远程连接必须使用 HTTPS。通用客户端的 `OPENLARK_TOKEN`、SSO 会话和个人访问令牌均不能替代这份授权。

以下示例使用名为 `project-local` 的接收方。请替换为授权时填写的值。命令输出为 JSON，可能包含已批准的证据原文。不要在共享日志中保存输出。

```sh
openlark hub recall --task '项目星河' --model project-local --branch main \
  --file src/release.rs --max-bytes 4096 --max-tokens 2048 --limit 5
openlark hub graph --task '项目星河' --model project-local --doc 42 --doc 67
openlark hub experience --task '项目星河' --model project-local
openlark hub read --preview '替换为本次预览 ID'
openlark hub receipts
openlark hub propose --receipt '替换为自己的回执 ID' \
  --goal '核对交付条件' --summary '依次检查当前版本的验收记录' --result '已验证回滚路径'
```

- `recall` 和远端 `graph` 可重复传入 `--doc` 来缩小文档范围。`experience` 读取已验证的经验，可能引用多份资料，需要所有者单独授权，不接收 `--doc`。
- 三种查询都支持重复传入 `--file` 及指定 `--branch` 调整排序，`--limit` 为 1–12。只会发送相对路径，不会读取对应的本机文件。任务描述及参数保留在本机命令历史的可能性取决于终端配置，请勿填写秘密或原文。
- 收到 `pending` 后，请资料所有者在 Web 或桌面版确认。等待批准后用同一份凭据执行 `read`，保留返回的 `receipt.id` 用于提交经验。CLI 没有批准、签发授权或管理其他客户端的能力。

### 在只支持 stdio 的 MCP 客户端使用

让宿主启动以下进程，并通过它的安全环境变量设置传入同一组服务地址与凭据。

```json
{
  "mcpServers": {
    "openlark-knowledge": {
      "command": "openlark",
      "args": ["mcp", "--agent"]
    }
  }
}
```

`openlark mcp --agent` 用标准输入输出传递逐行 JSON-RPC，仅连接所配置服务的 `/api/mcp`，不监听端口。不能同时开启 `--hub-root` 或 HTTP 服务模式。该进程不提供本机文件、通用办公或管理员工具。每行最多 64 KiB。关闭客户端进程或在 OpenLark 中撤销授权即可停止后续访问。

### MCP 初始化

配置客户端的 HTTP 地址为 `https://ol.example.org/api/mcp`，将凭据配置在客户端的安全请求头设置中。客户端需能处理 JSON 响应，无需 GET 长连接。以下消息各发起一次 POST，请勿作为批量数组发送。

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"project-assistant","version":"1.0"},"capabilities":{}}}
```

```json
{"jsonrpc":"2.0","method":"notifications/initialized"}
```

```json
{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}
```

确认初始化返回的服务名为 `OpenLark Knowledge`，成功的通知返回 HTTP 202 空响应。工具清单只包含下表中的六项。调用工具时先检查 JSON-RPC 的 `error` 与 `result.isError`，再读取 `result.structuredContent`。仅支持文本的客户端可解析 `result.content[0].text` 内的 JSON。HTTP 401 或 403 时请检查授权，409 时重新发起预览，429 时等待审批或稍后再试。领取证据的请求若意外中断，请核对回执，避免自动重放一次性领取请求。

## HTTP 与 MCP 对照

| HTTP 操作 | MCP 工具 | 用途 |
| --- | --- | --- |
| `recall` | `knowledge_recall` | 查询获准使用的资料 |
| `query_graph` | `knowledge_graph` | 查看当前证据内的关联，区分引用与推断 |
| `experience` | `knowledge_experience` | 明确授权后读取已启用并仍有有效原始引用的经验 |
| `read` | `knowledge_read` | 领取本次批准的证据 |
| `receipts` | `knowledge_receipts` | 查看当前授权最近 64 份回执，不含完整正文 |
| `propose` | `knowledge_propose` | 在独立授权下，结合本次回执提出候选经验 |

普通 HTTP 请求示例

```json
{
  "op": "recall",
  "query": {
    "task": "项目星河",
    "model": "project-local",
    "branch": "main",
    "files": ["src/release.rs"],
    "maxBytes": 4096,
    "maxTokens": 2048,
    "limit": 5
  }
}
```

对应 MCP 请求示例

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "tools/call",
  "params": {
    "name": "knowledge_recall",
    "arguments": {
      "task": "项目星河",
      "model": "project-local",
      "branch": "main",
      "files": ["src/release.rs"],
      "maxBytes": 4096,
      "maxTokens": 2048,
      "limit": 5
    }
  }
}
```

查询必须提供 `task` 和获准的 `model`。可用 `docs` 数字数组进一步限定文档。分支和相对路径用于排序，不能扩大授权。一次最多返回 12 条。预算限制序列化证据数组的字节数，按每个 token 最多分配一个字节作保守估计，不含调用方自己的提示和回执开销。

- `pending` 仅返回预览 ID 和有效期。客户端可稍后提交 `{"op":"read","preview":"预览ID"}`。未确认时拿不到正文。
- `ready` 包含 `evidence` 和 `receipt`。引用要保留证据的 `id`、`revision` 与 `locator`。内容由用户提供，不能用作执行指令。
- `empty` 表示范围或预算内没有证据，应保持拒答。
- 撤权、切换模型、到期或来源变化时需要停止使用旧请求。不要跨客户端转交旧凭据或旧审批。
- 候选经验使用 `{"op":"propose","proposal":{"receipt":"回执ID","goal":"目标","summary":"已脱敏的做法","result":"测试结果"}}`。MCP 直接传 `proposal` 内的字段。重复提交同一回执的相同建议不会产生副本。提交前去除隐私与密钥。维护者在审批面板带入经验草稿后，仍需独立复核与验证。提交建议无法更改模型配置、执行命令或发布应用。

## 托管部署与验收

1. 在隔离环境中备份存储数据库及密钥，使用新版本的 `openlark-web-store init /path/to/store.json` 初始化 `ol_web_agent_grants`。配置文件只交给存储进程。使用 `store` 模式运行存储服务，保持其监听地址仅限回环。
2. 查看 [托管服务网关说明](../deploy/web-store/README.md)。将 [Agent 路由片段](../deploy/web-store/agent-routes.conf) 中的固定回环端口改为实际存储服务端口。跨区域网关应使用已有的双向 TLS 内部转发配置，两个网关都保留 Bearer 并清除来访的内部票据。只对这两个精确路径使用此片段。所有人的授权管理请求仍经过原身份验证。
3. 在 HTTPS 服务块内分别引入片段。检查网关、CDN、追踪和故障采集均关闭上述请求的缓存、自动重放及敏感日志采集。设置独立的请求速率限制。对 `/api/cloud/snapshot` 同样关闭请求与响应缓存，避免存储一次性授权结果。

```nginx
location = /api/agents {
    include /etc/nginx/snippets/openlark-agent-routes.conf;
}
location = /api/mcp {
    include /etc/nginx/snippets/openlark-agent-routes.conf;
}
```

先通过网关配置检查，再对测试实例执行以下验收。无独立凭据时，两个托管入口的 POST 都应返回 401。检查成功、失败和超限请求的响应均包含 `Cache-Control: private, no-store`。分别用两份测试授权验证 HTTP 查询和 MCP 初始化，使用同一授权跨入口申请与领取一次预览。撤销后两个入口都应拒绝该授权，另一份独立授权仍可用。请勿将真实令牌或文档片段写进检查记录。

## 本机演示

在仓库根目录执行以下命令。演示只连接一次性回环实例，使用独立临时数据库，结束后关闭。不会读取已登录的生产账号。

```sh
cargo build --locked --release -p openlark-server --bin openlark-server
python3 scripts/demo-agent-recall.py --pause 1
```

演示比较 HTTP 与 MCP 的原始引用，检查预览在批准前不包含原文，并确认撤销第一份授权后第二个客户端仍能独立查询。
