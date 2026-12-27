# Web 编辑器的 Cloudflare Pages 加速

默认执行 `bash scripts/build-web.sh` 时，编辑器从本站获取资源。自托管无需 Cloudflare 账号。要启用加速，请为公开的编译产物单独创建一个 Pages 直接上传项目，并使用新的 ZIP 路径。

```bash
OPENLARK_PAGES_PROJECT=your-pages-project \
OPENLARK_PAGES_ZIP="$PWD/target/edge-assets.zip" \
bash scripts/build-web.sh target/openlark-web
node --test scripts/test-web-cdn.mjs
```

1. 将 `target/edge-assets.zip` 上传至对应的 Pages 项目。压缩包只含 10 个 WASM 模块和 4 个字体的 gzip 数据、字体许可、缓存规则、索引页和 404 页。发布前确认目标项目只用于 OpenLark 资源。
2. 验证 `https://your-pages-project.pages.dev/assets/<sha256>.bin` 返回 200，内容摘要与文件名相符，允许跨域读取。若本站有严格的内容安全策略，给 `connect-src` 添加此项目的精确 HTTPS 来源。
3. 将 `target/openlark-web` 作为完整的原站版本发布。保留旧版本的 `assets/<bundle-id>`，让已打开的页面仍能回源。不要将原站目录上传到 Pages。

首页、脚本、登录、文档、附件、分享和管理后台继续由原站及原有服务提供。浏览器只在需要编辑器资源时向 Pages 请求按内容寻址的静态文件，不发送 Cookie 或 Referer。Pages 能看到请求的 IP、Origin 和静态文件标识。

编辑器先校验压缩包内每个资源的长度和 SHA-256，再解压交给 WASM 编译器或字体解析器。若 1.5 秒内没有收到首批数据、传输中断超过 3.5 秒、超过下载时限或校验失败，会改用同版本原站资源。当前页面随后 60 秒内直接请求原站。

要关闭加速，切回上一个完整原站版本，或去掉这两个环境变量重新构建并发布原站。发布新的 Pages 版本时，旧标签页请求过期资源收到 404 后也会回源。
