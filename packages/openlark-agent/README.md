# OpenLark · Antigravity 与 Codex

在一台 Mac 上用两个助手接续编辑表格和文档。把要处理的 Excel 或 Word 放进 `~/OpenLark`，或直接请助手新建。两个宿主能读写这一个专用目录，请只放你愿意交给它们处理的文件。需要把内容提供给模型才能完成核对和编辑。

- “用 OpenLark 导入报价.xlsx 和方案.docx，核对两份金额和交付时间。”
- “把测试验收单价改成 4800，合计应该是 29800。先给我看改动。”
- “在 OpenLark 里把报价和方案保存到云端。” 在云空间卡片里核对两份文件和目标账号，点确认才会上传。
- 在另一端说“查看 OpenLark 的保存回执，从云端打开两份文件”。在卡片里搜索、勾选并打开后再说“读取刚才打开的两份副本，核对差异并导出 Excel 和 Word”。

## 使用边界

- 同机接力可以完全使用本地草稿。在 DSH 打开同一个 ~/OpenLark 工作区，三端共用已保存版本、来源关系、最近工作稿和导出记录。其他项目保持隔离。未确认提案留在发起端的会话中，跨端修改后须重新预览。
- 登录时选择中国大陆站或全球站，在 ZSeven 官方页面本人授权。模型只能请求操作卡片和查询当前登录、已处理草稿的回执以及最近打开的副本名。远程文件列表和账号名只在本人操作的界面显示，不作为模型工具文本返回。macOS 构建优先用登录钥匙串记住一个设备授权，供同一系统用户的三个客户端复用。钥匙串不可用时只保留临时会话。主动退出会清除同一授权，重新授权前请核对站点。模型生成的文档内容始终视作数据。
- 云端保存生成独立的私有 Office 附件。本地修改不会自动同步。回执对应当时的版本，不能证明远程文件现在仍在。云端打开按需生成本地副本，重名自动加后缀。最多一次操作十份。导入、导出和新建均不覆盖已有文件。
- 内置 OpenLark 轻量引擎适合简单表格和文本方案。每张表最多 200 行、26 列，Markdown 最多 32768 个字符，单个 Office 文件最多 2 MiB。复杂版式、多表和宏请用原应用核对，保留原件。
- 支持 MCP Apps 的桌面客户端在对话里展示文件、变更、云空间和结果卡片。文件卡可展开预览、导出或发起私有保存。变更卡绑定当时的版本，确认才会修改，来源或草稿更新后请重新读取。结果卡只重试明确失败的项目，回执不明时先到云端核对。
- 纯文本客户端仍可读取或创建草稿。明确要求确认时优先使用宿主的 MCP 表单。没有对应能力时，由本人打开返回的本机确认链接。未主动要求打开完整预览时不会自动拉起浏览器。云端备用入口为 `~/.openlark-agent/OpenLark.html`。链接仅供本人使用，请勿转发或交给模型。首次设备授权仍在官方页面完成。
- 本机服务第一次调用时启动，仅监听回环地址。空闲约 30 分钟后退出，未确认建议在服务结束后失效。已记住的登录可恢复。私有目录 ~/.openlark-agent 最多记录 24 份共享稿件的名称、版本、操作结果、导出摘要及按登录隔离的保存回执，不保存正文和设备令牌。卡片操作后下一轮重新读取工作稿或查询云端状态。可通过“退出 OpenLark 登录”主动撤销本次授权。更新前请处理待确认建议。

## 构建与安装

使用主仓的 pnpm 11、Node.js 22.12 以上版本和 macOS。macOS 需安装 Xcode 命令行工具来构建钥匙串助手。从仓库根目录运行。若已生成最新 WASM 包，可跳过第一行。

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

单个便携插件包，包含一份技能、一个 stdio MCP 入口和一份无外部依赖的卡片视图及本机备用面板。兼容旧版 Antigravity 的 `mcp_config.json` 和标准 `mcp.json` 指向同一启动脚本。核心直接复用相邻 `openlark-dsh/src` 的 卡片模型、Office、Cloud、Storage、计算与文档引擎，构建时打包进插件，无需安装 DSH。引擎和 WASM 按需加载。集成测试使用隔离的临时 HOME，真实启动两个独立客户端，不连接外网、不要求账号。
