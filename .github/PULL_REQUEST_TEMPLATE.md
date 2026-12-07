## 变更说明 / Summary

<!-- 这个 PR 做了什么、为什么要做？/ What does this PR change, and why? -->

关联 Issue / Related issue: Closes #

## 变更类型 / Type of change

- [ ] 🐛 修复 / Bug fix (`fix`)
- [ ] ✨ 新功能 / New feature (`feat`)
- [ ] ♻️ 重构，无行为变化 / Refactor, no behavior change (`refactor`)
- [ ] ⚡ 性能 / Performance (`perf`)
- [ ] 📝 文档 / Documentation (`docs`)
- [ ] 🔧 构建、CI 或依赖 / Build, CI or dependencies (`build` / `ci` / `chore`)
- [ ] 💥 破坏性变更（协议、存储格式或公开 API）/ Breaking change (protocol, storage format or public API)

## 影响范围 / Affected areas

<!-- 例如 / e.g. openlark-ui, openlark-server, @zseven-w/sheet-sdk -->

## 截图或录屏 / Screenshots or recordings

<!-- 界面改动请附上前后对比；可用 `openlark-desktop --screenshot out.png --module <module>` 生成。
     For UI changes, include before/after images; `openlark-desktop --screenshot out.png --module <module>` can capture them. -->

## 测试 / Testing

<!-- 说明你如何验证，并贴出关键命令。/ Describe how you verified the change and list the key commands. -->

## 检查清单 / Checklist

- [ ] 提交信息与 PR 标题符合 [Conventional Commits](https://www.conventionalcommits.org/)，如 `feat(openlark-ui): ...` / Commit messages and PR title follow Conventional Commits
- [ ] `cargo fmt --all` 与 `cargo clippy --workspace --all-targets -- -D warnings` 通过 / pass
- [ ] `cargo test` 相关 crate 通过；改动 SDK 时 `pnpm test` 通过 / Relevant `cargo test` passes; `pnpm test` passes when SDKs change
- [ ] 新增或修改的界面文本已补齐中英文 i18n / New or changed UI text has Chinese and English i18n entries
- [ ] 单个文件不超过 800 行 / No file exceeds 800 lines
- [ ] 协议或存储格式变更已更新 `spec/` 与兼容说明 / Protocol or storage changes update `spec/` and compatibility notes
- [ ] 我同意按 [LICENSE](../LICENSE) 第四条授权本次贡献 / I agree to license this contribution under Section 4 of the LICENSE
