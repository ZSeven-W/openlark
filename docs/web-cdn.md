# Web 首页与编辑器的 Cloudflare Pages 加速

默认执行 `bash scripts/build-web.sh` 时，Web 版从本站加载所有资源。自托管无需开通 Cloudflare。要启用加速，请为公开资源单独创建一个 Pages 直接上传项目，并使用新的 ZIP 路径。

```bash
OPENLARK_PAGES_PROJECT=your-pages-project \
OPENLARK_PAGES_ZIP="$PWD/target/edge-assets.zip" \
bash scripts/build-web.sh target/openlark-web
node --test scripts/test-web-cdn.mjs
cat target/edge-assets.zip.csp
```

## 发布顺序

1. 把 `target/edge-assets.zip` 上传至对应的 Pages 项目。压缩包包含首页模块、17 个按需加载的语言包、11 个 WASM 模块和 4 个字体的 gzip 数据，以及字体许可、缓存规则、索引页和 404 页。请勿上传原站目录或部署配置。
2. 验证 `/home/<sha256>.js`、`/home/<sha256>.json` 与 `/assets/<sha256>.bin` 均允许跨域读取，内容摘要与文件名一致。JS 必须返回 JavaScript 类型。不要让中间服务重写这些文件。
3. 若原站设置了 CSP，先把 `edge-assets.zip.csp` 中的两个带引号哈希加入首页的 `script-src`，保留 `'self'` 和 `'wasm-unsafe-eval'`。首个摘要对应入口中的启动脚本，第二个对应带完整性属性的首页模块。每次构建后都应检查新值，切换期间保留上一版摘要。不要放开任意内联脚本或整个第三方脚本域。仅当 `connect-src` 尚未允许该来源时，添加项目的精确 HTTPS 来源。首页样式沿用原站的内联样式策略。
4. 原子切换原站的 `target/openlark-web`。保留旧版本的 `assets/<bundle-id>`，让已打开的页面仍能回源。只对纯静态入口使用浏览器私有短缓存。登录、会话、云文档、附件、分享内容和管理后台都不走 Pages。
5. 分别在正常网络以及屏蔽 Pages 的条件下打开首页、切换语言并进入编辑器。确认登录只发起一次，分享页不请求账号会话。关闭加速时，可切回上一个原站版本和配套 CSP，或去掉两个环境变量重新构建并发布原站。

## 加载方式

原域名负责 DNS、TLS 和小型 HTML 入口。浏览器并行请求原站会话和 Pages 上的首页模板、脚本与样式合包。分享页跳过会话预取。首页模块使用 SRI 校验，跨域请求省略凭据和 Referer。Pages 可以看到 IP、站点 Origin 和公共静态资源标识。

若入口首字节在 250 毫秒内到达，浏览器会在 180 毫秒后尝试本地副本，否则最多等 1.2 秒。资源损坏或请求直接失败时立即回源。两份代码使用相同摘要，先通过校验的一份负责启动。翻译文件使用独立摘要，原站副本启动时也从原站读取翻译。

登录后的首页完成首屏绘制后，浏览器在后台预加载编辑器的公共资源，优先准备核心模块、组织架构和云盘。其余模块最多同时加载两个，点击时可复用正在进行的请求。预加载不会额外读取文档正文或附件。后台标签页会等到可见时再启动，开启节省流量模式的用户仍然按需加载。

浏览器校验压缩内容长度和 SHA-256，随后解压交给 WASM 编译器或字体解析器。若 1.5 秒内未收到首批数据、传输中断超过 3.5 秒、超过下载时限或校验失败，改用同版本原站文件。当前页面随后 60 秒内直接请求原站编辑器资源。
