# Changelog

## 0.5.4

- Web、桌面新增[工作台](docs/workbench.md)，支持私人目录预览、选区提取、日记、命令搜索和分屏布局。
- 新增双链补全和块嵌入、未链接提及、关系图、属性视图、动态查询与常用 Bases / Canvas 互通。
- 关联表格数据、文档、白板和演示稿，预览影响范围并按文件采纳、冻结或撤销。
- 从选中资料生成四类项目草稿，按项目限制模型去向。发送前检查片段，提交前复核来源版本。
- 会议待办、排期、周报、模板与行动收件箱。按客户发布固定版本，支持定位批注、退回、任务跟进与撤销。
- 新增批量文件交换、重复和版本预检、可重试导入、项目离线包、桌面加密定时备份、选择性恢复及[自建迁回云端](deploy/cloud-migration.md)。
- 工作台按需加载独立的 WASM 模块。托管服务升级前请阅读[存储说明](deploy/web-store/README.md)。

## 0.5.3

- 修复 Web 彩色表情渲染，居中排列文末反应。云端链接分享从右上角按钮展开，编辑区宽度保持不变。

- Web 和桌面端按变更保存，自动合并不同文档的编辑，同文档冲突保留副本。断网重试并保护临时草稿。
- 云端分享支持只读、云文档 Markdown 编辑、可选访问密码、到期和撤销。
- 全文搜索覆盖文档、表格、多维表格、演示文稿、画板和已有提取文本的附件。最近访问按打开时间排序。
- 新增专注写作、字数统计和编辑器保存状态，改进小屏布局。
- 知识库根据实际资料生成建议，引用可定位至文档段落或单元格，移除示例财务答案。
- WASM 按路由拆成十个模块，云工作区快照容量提升至 64 MiB。升级自管 Web 存储服务前请阅读[部署说明](deploy/web-store/README.md)。

## 0.5.2

- 在「设置 → 问题反馈」里报告问题、提建议或吐槽。云托管用户可直接私下提交，发送失败时保留草稿。自建版提供公开的 GitHub Issues 入口。
- 网页版可拖放或批量上传附件，在首页和编辑器中都能选择 18 种界面语言。
- 修复自建服务在表格协作连接刚建立时可能漏收首条更新的问题。

## 0.5.1

- 桌面设置支持 18 种语言，优化账号、云存储用量和版本检查的布局。
- 支持从桌面或网页导出完整迁移包。桌面和自建服务端都能校验迁移包并导入到新目录，详见[迁移指南](deploy/cloud-migration.md)。
- 桌面版自动检查稳定版本，校验下载内容并在重启安装前请求确认。「设置 → 通用」可手动检查更新。macOS 还会核对开发团队、应用标识和公证状态。
- 网页设置集中显示同步状态、云空间用量、文件管理、退出和打开桌面版。尝试打开后如未能跳转，会显示下载入口。
- 知识库默认只检索。可以在设置中启用自选的 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages 服务。

- 桌面版默认通过 ZSeven SSO 登录，可选中国大陆或海外服务。未登录或连接失败时停留在登录页。
- 桌面版和网页版共享工作区、附件及 1 GB 免费额度。自动保存会检查云端版本，发生冲突时可先导出副本。
- 账号页显示 SSO 头像与空间用量，支持管理账号和退出当前设备。
- macOS 两种架构的版本标签构建增加 Developer ID 签名、Apple 公证、票据装订和 Gatekeeper 检查。

## 0.5.0

### Web 云空间
- 登录后直接显示目录。搜索、筛选、收藏、管理附件、查看账号和退出登录均无需启动完整编辑器。
- WebAssembly 拆分为共享核心和七个按需加载的功能模块。打开文档时无需加载表格、画板和幻灯片的视图代码。
- 账号与安全页面显示 ZSeven SSO 头像、连接状态和空间用量。退出前先保存，尚未同步的更改会提示确认。
- 云托管版通过 ZSeven SSO 登录，每个账号的文档和附件共享 1 GB 免费空间，支持冲突保护和跨区读取。部署说明见 [Web 云存储](deploy/web-store/README.md)。

### 渲染与桌面
- 更新到 Jian 0.2.1，使用上游字体回退和表情符号渲染修复，移除内置的旧版 jian-text 副本。
- 改进浏览器中文字体和 WebGL2 初始化。Linux 桌面包与命令行工具改在 Ubuntu 22.04 系列运行环境构建。

## 0.4.0

### 桌面版
- 发布流程新增桌面程序，macOS、Windows 与 Linux 均提供 x86_64 和 ARM 两种架构，发布前会在对应的机器上启动并渲染页面
- `openlark` CLI 与 `openlark-server` 新增 Linux ARM 与 macOS Intel 构建
- 修复 macOS 上 `⌘`、`✓`、`▾` 等符号显示成方框的问题

### Windows
- 数据默认保存到用户目录下的 `.openlark`；此前 Windows 上找不到用户目录，关闭程序后数据会丢失
- 修复“库”“页”“设”等简体字显示成方框的问题
- 启动时不再弹出控制台窗口，程序、标题栏与任务栏显示 OpenLark 图标
- `Ctrl+1` 至 `Ctrl+8` 切换模块，`Ctrl+Backspace` 删除一个词，`Ctrl+Enter` 离开代码块
- `openlark` CLI 在 Windows 上可以记住登录状态

### 协同编辑
- 云文档改为三方合并：只重放自己真正改动的部分，别人同时插入、移动、改格式或编辑同一段文字、同一张表格的不同单元格时，双方内容都会保留；HTTP 保存、导入、MCP 与版本恢复也走同一套合并
- 收到远端更新时保留光标、焦点、空段落和尚未发出的输入，不再显示多余的反斜杠
- 撤销与重做只作用于自己的改动，不会覆盖别人之后的修改，也不会跨文档；电子表格与多维表格的撤销会同步给其他人
- 断网期间的单元格、工作表与记录改动会排队，重新连接后按顺序补发；重连或切换文件后自动补齐漏掉的变更
- 服务端回收历史时不再丢弃离线用户仍会引用的内容，已损坏的快照会从操作日志自动修复
- 修复幻灯片排序时丢失他人新页面、单元格写入错误的工作表、旧响应覆盖新内容等问题
- 服务端断开文档连接前会先正常关闭，“历史已变更”“只读”等提示不再丢失
- 旧文档顶部的提示横幅会在首次打开时并入正文，可以共同编辑
- 按键同步不再触发整个工作区写盘，长文档连续追加段落产生的数据量大幅减小
- 在很长的段落中间输入不再每次重建整段的字符顺序（Rust 引擎与 `@zseven-w/collab`），耗时大幅降低

### 代码分析
- `openlark wiki reverse` / `wiki graph` 改用词法解析，不再靠正则匹配：注释、字符串和测试代码不会被当成真实符号，模块、crate 依赖、CLI 命令、HTTP 路由和数据表的识别更准确，生成也更快

### 知识图谱
- 重做图谱界面：分层布局、按类型筛选、搜索、悬停高亮、关系详情面板，适配深色主题与手机屏幕
- 桌面端新增 `--graph-file` 与 `--graph-node`，可直接打开生成的 `knowledge-graph.json`

### OpenPencil Studio
- 画布改用与 OP Studio 相同的布局引擎和字体测量，支持渐变、图片、阴影、模糊、旋转、裁剪、富文本折行、图标与表单控件
- 图层叠放顺序与 `.op` 规范一致：排在前面的图层显示在上层，点选也按此判断
- 修复部分 `.op` 文件无法打开，以及保存后丢失径向渐变、网格渐变、shader 与图片填充参数的问题
- SVG 导出与画布使用同一套绘制规则，不会引用外部图片

### TypeScript SDK
- 16 个 `@zseven-w/*` 包同步升级到 0.4.0，包含上面的代码分析、SVG 导出与长段落输入改进
- `@zseven-w/sheet-sdk` 导入 XLSX 时接受 OpenPyXL 写出的空白带样式单元格
- `@zseven-w/sheet-sdk` 读写 XLSX 的单元格上限从 5 万提高到 20 万

### 依赖
- jian UI 工具链升级到 0.2.0，改为从 crates.io 获取

## 0.3.1

### 修复
- Docker 镜像构建缺少新增的 `openlark-wasm` crate，导致 GHCR 镜像发布失败
- `openlark version`、`/healthz`、OpenAPI 与 MCP 服务信息改为读取 crate 版本，不再硬编码旧版本号

## 0.3.0

项目更名为 **OpenLark**，并以 100% 纯 Rust 重写全栈（服务端、客户端、CLI 与 SDK 引擎），移除 Go 与 TypeScript 应用实现。

### 全栈纯 Rust
- 自研二进制 CRDT（Fugue/RGA 文本、LWW 块树、Peritext 富文本 Marks）与 4 个实时协同 Hub（云文档、电子表格、幻灯片、多维表格）
- Axum 服务端：SQLite WAL + Blob 存储、企业 IAM、S3 / 集群高可用、后台任务、OCR、AI SSE 流式输出
- 基于 jian GPU UI 的原生客户端：macOS / Windows / Linux 桌面、iOS / Android / HarmonyOS NEXT、WebAssembly + WebGPU/WebGL2

### 办公套件
- 云文档、电子表格、多维表格（8 种视图）、幻灯片、画板与脑图的完整界面，账户安全、企业管理后台、问卷、云盘上传与预览，中英文 i18n

### OpenPencil 设计稿
- `.op` 引擎：自动布局、无障碍 Lint、SVG 渲染，导出 HTML+Tailwind / React / CSS 变量 / ArkTS
- 云文档内嵌设计块与 OpenPencil Studio 双向同步，内置 AI Harness，服务端设计稿 API 与 MCP 工具

### 知识库与 AI
- Noema 长期记忆：Cortex、Hippocampus 审核队列、PageIndex 目录、BM25 + PageIndex + 图谱 RRF 召回
- 代码库反向生成 LLM-Wiki 与代码知识图谱（`openlark wiki reverse` / `wiki graph`）

### CLI 与 SDK
- `openlark` 单二进制 CLI 覆盖全部客户端能力：auth、workspace、drive、wiki、noema、ai、chat、collab、admin，以及 MCP Server
- 新增 `openlark-wasm` crate；16 个 `@zseven-w/*` TypeScript 包（新增 `openlark-wasm`、`openpencil-sdk`、`wiki-sdk`）由 Rust WASM 驱动

### 其他
- 新品牌标识、9 种语言 README 与产品截图、许可协议 v1.1、Issue / PR 模板
- jian 与 noema 改为固定提交的 git 依赖，GitHub 可独立构建

## 0.2.0

完整飞书协作套件能力、AI 原生工作区、政企安全合规与 13 包零依赖 SDK 体系落地。

### 云文档与知识库
- 原生 CRDT 媒体与交互块：`audio` / `video` / `poll` 实时投票 / `countdown` 倒计时 / `tabs` 标签页，支持公开只读态安全投影
- **行内修订模式（Track Changes）**：锚定块下方红删绿增 diff 对比与一键接受/拒绝
- 跟随阅读模式（Follow Mode）、文档底部表情回应云端持久化、Markdown 含图导入与 DOCX 双向导入导出
- 独立知识库空间、跨空间移动（个人 / 共享 / 跨工作空间）与全格式在线预览（PDF、音视频、代码/Markdown/CSV、`.docx` / `.xlsx` / `.pptx`，登录态与公开只读态均支持）

### 电子表格
- WebGPU/WebGL2 百万行虚拟网格与 **148 个内置公式函数**（新增 `LET` / `LAMBDA` / `ARRAYFORMULA` / `QUERY` / `REGEXMATCH` / `REGEXREPLACE` / `REGEXEXTRACT` / `IMAGE`）
- 行内 SVG 迷你图（`line` / `bar` / `winloss`）、行列折叠分组、单元格图片、浮动图表、数据透视表
- 云端命名区域、工作簿版本历史、单元格变更历史、打印与 PDF 导出、XLSX/CSV 双向与表格 AI 公式助手

### 多维表格
- 扩展至 **23 种字段类型**（新增 `currency` / `progress` / `autonumber` / `button` / `location`）与 **7 种视图**（新增层级树视图 `hierarchy`）
- 最多 3 级嵌套分组、甘特图依赖连线、条件分支公开表单、云端列宽与汇总统计、多步自动化工作流
- 多角色细粒度行/列 RBAC、XLSX/CSV 导入导出与 AI 按列批量填充

### 幻灯片与画板/脑图
- 幻灯片母版与品牌套件（Master Brand Kit）、`video`/`audio` 媒体形状、图片裁剪、交互式表格/图表、元素逐项动画、批注评论与版本历史
- 演讲者激光笔/画笔批注与基于 WebSocket 的观众实时跟随放映
- 画板头脑风暴便签、荧光笔、圆点投票、小地图、倒计时与分组框架；脑图外框、概要、徽章与大纲双向同步

### 政企安全、开放生态与深度离线
- OIDC / OAuth2 单点登录（SSO）、TOTP MFA 二步验证与恢复码、全套件防泄密水印、公开分享密码
- 企业安全审计日志与 CSV 导出、**企业 DLP 敏感词/正则防泄漏拦截与数据保留策略**
- **PAT 个人访问令牌**、空间事件 HMAC-SHA256 Webhook、外部通知渠道（SMTP 邮件 / 飞书 / 钉钉 / 企业微信 / Slack 机器人）
- **SCIM 2.0 身份供应接口（`/scim/v2/*`）**与 **OpenAPI 3.1 开放接口规范（`/api/openapi.json`）**及组织架构开发者调试台
- 多工作空间新建与侧栏切换、全空间 AI 知识库 RAG 问答（带权限隔离与原文引用）、移动端响应式与 **PWA + IndexedDB 深度离线缓存与队列重放**

### SDK 与 CLI
- 13 个零第三方依赖 TypeScript Headless & WebGPU/WebGL2 UI SDK 包（`0.2.0`）、零依赖 Go 1.23 后端 SDK + PostgreSQL 适配器、单静态二进制 Go CLI & MCP Server

---

## 0.1.0

首个可用版本：自研 CRDT 块编辑器、基础多维表格（6 视图 / 18 字段）、全文搜索、通知中心、中英国际化与 Docker 自部署。
