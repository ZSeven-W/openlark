# DSH OpenLark

在 DeepSeek Harness 的右侧栏做报价表、写会议纪要。可以直接编辑，也可以让模型提出修改。复用主仓的表格和文档 SDK，首次操作时才加载共用的 WASM。插件无需单独启动 OpenLark 服务。

## 用本地包试用

本版为主仓内的开发预览包，已在 DSH Web 0.2.2-rc.1 测试。请使用符合宿主要求的 Node.js（该版本需要 24.9 或更高版本）和 pnpm。关闭正在使用该配置的 DSH 后，在安装包所在目录运行以下命令。建议先选独立测试工作区。

```sh
dsh plugin --profile web add "$PWD/zseven-w-dsh-openlark-0.1.0-rc.2.tgz"
dsh web
```

在会话右侧栏的「开始」里选 **OpenLark**，输入工作区内的文件名，选择「新建表格」「新建文档」或「打开」。文件名自动补上 `.openlark.json`。打开现有文件时使用原名。卸载可用 `dsh plugin --profile web remove @zseven-w/dsh-openlark`，已有草稿和导出文件会保留。

## 试一张报价表

1. 新建「网站报价」，选中 A1，在编辑框粘贴下方用制表符分列的数据。
2. 点「预览修改」和「确认应用」。B5 应为 30000。
3. 把 B2 改为 8000，再预览。预览列出 B2 的变化和 B5 重算后的 28000，原稿仍保留 30000。
4. 可以放弃建议，或确认后撤销一次。把 B2、B3 一起改为 8000、18000 并确认，总价仍为 30000。Excel 导出保留公式，CSV 导出当前值。

```tsv
项目	金额	备注
视觉设计	10000	首页与内页
前端开发	16000	响应式
测试验收	4000	两轮
总价	=SUM(B2:B4)	含税
```

有可用模型时可以说「把网站报价的设计费降到 8000，差额补给前端开发，用 B5 等于 30000 做校验，先给我看改动」。只有建议明确带了数值约束才检查目标金额。即使合计未变，侧栏也会列出校验目标、计算值、公式和通过状态。未通过时不能确认。普通编辑会显示重算结果。

文档使用 Markdown。输入 `- [ ] 周五交付首页样稿`，展开「待办事项」即可勾选。逐行修改时优先按完整原文匹配，重复行须同时指明行号。与原文不符时会拒绝修改。先对照修改前后的文字，再决定是否保存。可导出 Markdown 源文或 Word 副本。

## 使用边界

- 一个草稿对应一张表（A1 至 Z200），或一篇最多 32,768 个 UTF-16 代码单元的文档。每次最多改 200 格。支持普通矩形制表符文本粘贴，不解析单元格内换行或带引号的复杂数据。
- 公式支持表内引用、基本运算以及 SUM、AVERAGE、IF、ROUND 等常用函数。外部引用、易变函数、溢出数组和计算错误会被拦截。金额用数字，长编号和带前导零的编号用文本。CSV 会对可能执行为公式的文本加单引号。
- 仅打开工作区根目录的插件草稿。XLSX、CSV、DOCX、Markdown 是导出格式。暂不导入 Office 原件，不接云端协作、外链分享或发布。
- 读取和导出以已保存版本为准。新建和导出不覆盖已有文件。已保存的草稿保留上一版供一次撤销，分享前请使用导出副本。待确认建议按会话和文件隔离，保留最新一份，30 分钟后或宿主重启后失效。原稿已改变时须刷新并重新预览。
- 插件不自行请求网络。侧栏操作使用宿主认证连接，不产生聊天命令。宿主仍可能记录模型工具所读写的正文、单元格与差异。升级不会删除旧会话中的历史数据。使用模型时按宿主配置处理对话和工具内容。只读工作区禁止保存和导出。二进制导出需要本地工作区。

## 开发与验证

使用主仓完整检出、pnpm 11、Rust 的 `wasm32-unknown-unknown` 目标及与 `Cargo.lock` 对应的 wasm-bindgen CLI。从仓库根目录执行以下命令。已生成最新的 `packages/openlark-wasm/pkg` 时可跳过第一步。

```sh
pnpm run build:wasm
pnpm --filter @zseven-w/dsh-openlark... install --frozen-lockfile
pnpm --filter @zseven-w/dsh-openlark typecheck
pnpm --filter @zseven-w/dsh-openlark test
cd packages/openlark-dsh
npm pack
```

服务端注册 `openlark_create`、`openlark_read`、`openlark_propose`、`openlark_export` 四个工具。建议工具接收最新的 `revision`、操作列表和可选的 `constraints`，如 `[{"a1":"B5","equals":30000}]`。确认、放弃和撤销通过 DSH Web 的 Connection 认证接口 发起，限宿主所有者操作。宿主提供 React、工具注册、会话、文件系统和工作区权限。安装包已包含引擎与 WASM。

基于 [OpenLark SDK](https://github.com/ZSeven-W/openlark)（Copyright © 2026 ZSeven-W）开发。许可条款见 [LICENSE](LICENSE)。
