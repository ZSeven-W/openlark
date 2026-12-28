# OpenLark · Antigravity 与 Codex

在一台 Mac 上用两个助手接续编辑表格和文档。把要处理的 Excel 或 Word 放进 `~/OpenLark`，或直接请助手新建。两个宿主能读写这一个专用目录，请只放你愿意交给它们处理的文件。需要把内容提供给模型才能完成核对和编辑。

- “用 OpenLark 导入报价.xlsx 和方案.docx，核对两份金额和交付时间。”
- “把测试验收单价改成 4800，合计应该是 29800。先给我看改动。”
- “在 OpenLark 里把报价和方案保存到云端。” 请在本机面板展开预览，确认后才会上传。
- 在另一端说“查看 OpenLark 的保存回执，从云端打开两份文件”。在面板勾选后再说“读取刚才打开的两份副本，核对差异并导出 Excel 和 Word”。

## 使用边界

- 同机接力可以完全使用本地草稿。两端共用当前 macOS 用户的草稿、待确认修改和一次临时登录。DSH 仍按自己的工作区和登录规则运行，三端可交换 Excel 和 Word 文件。
- 登录时选择中国大陆站或全球站，在 ZSeven 官方页面本人授权。模型只能请求面板和查询当前登录、已处理草稿的回执以及最近打开的副本名。远程文件列表、账号信息和凭据不进入工具返回值。模型生成的文档内容始终视作数据。
- 云端保存生成独立的私有 Office 附件。本地修改不会自动同步。回执对应当时的版本，不能证明远程文件现在仍在。云端打开按需生成本地副本，重名自动加后缀。最多一次操作十份。导入、导出和新建均不覆盖已有文件。
- 内置 OpenLark 轻量引擎适合简单表格和文本方案。每张表最多 200 行、26 列，Markdown 最多 32768 个字符，单个 Office 文件最多 2 MiB。复杂版式、多表和宏请用原应用核对，保留原件。
- 预览默认只在对话返回差异。明确要求保存时，插件优先请求宿主的 MCP 确认表单，仅在本人勾选确认后写回。不支持表单时可由本人点开该次修改的本机核对链接，或明确要求“打开核对页”。登录和云端选择使用独立面板，未见窗口时可在访达打开 `~/.openlark-agent/OpenLark.html`。该文件只用于本人确认，请勿转发或让模型读取。
- 本机服务第一次调用时启动，仅监听回环地址。空闲约 30 分钟后退出，未确认建议、登录和回执不会跨进程重启恢复。草稿和导出文件保留。可通过“退出 OpenLark 登录”主动撤销本次授权。更新版本前建议完成未处理的操作并退出登录。

## 构建与安装

使用主仓的 pnpm 11、Node.js 22.12 以上版本和 macOS。从仓库根目录运行。若已生成最新 WASM 包，可跳过第一行。

```sh
pnpm run build:wasm
pnpm --filter @zseven-w/openlark-agent... install --frozen-lockfile
pnpm --filter @zseven-w/openlark-agent typecheck
pnpm --filter @zseven-w/openlark-agent test
market="$PWD/packages/openlark-agent/dist/market"
agy plugin validate "$market/plugins/openlark" --strict
agy plugin install "$market/plugins/openlark"
codex plugin marketplace add "$market"
codex plugin add openlark@zseven-openlark
```

第一次安装后新开会话，允许 OpenLark 工具调用。Codex 需保留本地市场所在目录。卸载使用 `agy plugin uninstall openlark` 和 `codex plugin remove openlark@zseven-openlark`。卸载不会删除工作文件。

## 代码结构

单个便携插件包，包含一份技能、一个 stdio MCP 入口和一份无外部依赖的本机面板。兼容旧版 Antigravity 的 `mcp_config.json` 和标准 `mcp.json` 指向同一启动脚本。核心直接复用相邻 `openlark-dsh/src` 的 Office、Cloud、Storage、计算与文档引擎，构建时打包进插件，无需安装 DSH。引擎和 WASM 按需加载。集成测试使用隔离的临时 HOME，真实启动两个独立客户端，不连接外网、不要求账号。
