# 离线补丁验证与本地灰度演练

Web 和桌面版通过文件交换提案和结果。维护者在自己的机器上核对补丁，给候选版本跑开发集和留出集，再用独立监测样本演练放量或回滚。演练只切换本地目录中 100 个测试分桶的读取路径。它不会改动源仓库、推送提交、切换线上流量或上传数据。

## 先试一个完整案例

在 OpenLark 仓库根目录使用 macOS 或 Linux、Python 3.10+ 和系统 Git 2.29+。

```sh
python3 -I -B scripts/test-hub-experiment.py
```

测试在临时 Git 仓库提交合成数据，生成真实补丁，校验基线与候选文件内容，演练灰度、探测、放量和回滚。它还会验证留出集失败、成本超限、文件被替换、版本漂移、错误批准和恶意输入等分支。仓库随测试结束清理。

## 从一个替换稿准备提案

如果维护者已经审阅了统一补丁，可直接跳到「从 Web 或桌面版导出提案」。如果手头只有一份替换稿，先选定一个获准修改的文件，再执行 `prepare`。以下示例基于已提交的 `handoff.json`。目标提交必须与本地 `HEAD` 一致，索引里的改动和工作区的编辑不会进入草稿。

```sh
git -C /path/to/source rev-parse HEAD
target='填入审阅过的完整提交哈希'
draft=/path/to/private/draft-42
python3 -I -B scripts/hub-experiment.py prepare \
  --repo /path/to/source --target "$target" --task test-run-42 \
  --file handoff.json --replacement /path/to/revised.json --out "$draft"
```

`--file` 是相对仓库根目录的单个文件名。目标必须是 Git 已跟踪的普通非可执行文件，允许 `.json`、`.toml`、`.ini`、`.yaml`、`.yml`、`.conf`、`.md`、`.txt`、`.rst`。替换稿是本地 UTF-8 普通文件。两份文件各不超过 2 MiB，最终补丁不超过 1 MiB。脚本在临时裸仓库的独立索引里创建差异并检查能否应用，禁用 Git 钩子、外部差异工具和文本转换。原仓库不发生写入。

在仓库外选择一个不存在的私有目录。准备成功后，目录中有以下四个文件。

| 文件 | 审阅要点 |
| --- | --- |
| `candidate.diff` | 单文件统一补丁。逐行确认修改范围、兼容性和敏感信息 |
| `openlark-proposal.json` | 任务、目标版本及补丁摘要，和工作台导出格式相同 |
| `review.json` | 基线与候选的 SHA-256、字节数、增删行数、风险、目标、建议预算、停止条件、恢复路径和权限要求 |
| `plan.draft.json` | 一项开发断言建议、留出与监测断言的空位，以及待确认的预算 |

对于 JSON，脚本优先查找变更的标量值和路径。其他文本使用新增或删除的行作为断言候选。找不到合适的候选时保留空位。文件内容始终按数据处理。只有 JSON 会做结构解析，其余文件需要维护者另外核实格式和实际行为。

**草稿不能直接进入验证。** 请另存为 `plan.json`，核对开发断言，独立准备没有用于生成补丁的留出样本和监测条件，设置实际预算，删掉 `draft` 字段并核对最终摘要。仅删除标记仍会因空断言被拒绝。维护者还需在 `evaluate` 中单独指定任务、提交、补丁和计划的摘要。准备过程不会产生回执、批准或灰度流量。

## 从 Web 或桌面版导出提案

1. 在 Web 或桌面版的「隔离验证代码补丁」中填写不含个人信息的任务 ID，例如 `test-run-42`，再填完整的小写 Git 提交哈希。任务 ID 只能使用字母、数字及 `._-`，最多 96 个字符。
2. 点击「选择补丁」，在本机计算 SHA-256。点击「导出提案」，保留下载的 `openlark-proposal.json`。每次变更补丁、版本或测试计划都新建任务。
3. 维护者独立核对任务、代码版本、补丁原件和测试计划。只信任自己审阅过的本地文件。提案仅含 `schema`、`task`、`target`、`patchSha256` 四项，格式为 `openlark.experiment.v1`。补丁、计划及仓库需由维护者另行提供。

若使用 `prepare`，请在工作台填同一个任务与提交，选择刚生成的 `candidate.diff` 并导出提案，在当前工作区登记这次验证。核对两份提案的字段一致后，在后续示例中使用该补丁、登记的提案和已独立审阅的计划。给 `evaluate` 选择另一个新目录。

## 编写测试计划

以下 `plan.json` 对应自动化测试的样例。原始 `handoff.json` 包含 `{"normal":"old","unseen":"old","smoke":"ok"}`。批准的补丁把前两项都改成 `"new"`，保留 `smoke`。如果只改第一项，留出集会阻止灰度。如果改坏第三项，监测探针会触发回滚。

```json
{
  "files": ["handoff.json"],
  "training": [{"file":"handoff.json","kind":"json","path":["normal"],"equals":"new"}],
  "holdout": [{"file":"handoff.json","kind":"json","path":["unseen"],"equals":"new"}],
  "monitor": [{"file":"handoff.json","kind":"json","path":["smoke"],"equals":"ok"}],
  "maxElapsedMs": 30000,
  "maxCostUnits": 4096
}
```

- 开发集、留出集和探测集各需 1–128 项。相同文件的同一 JSON 路径或同一段文本不能重复使用。维护者应独立准备留出样本，避免按已知答案编写补丁。
- `json` 的路径是对象键或从 0 开始的数组下标，目标值可为字符串、整数、布尔值或 `null`。文本检查支持 `{"file":"notes.md","kind":"contains","text":"approved"}` 和 `excludes`。所有检查都只读取数据。脚本不会运行仓库程序、测试脚本、提案命令或用户反馈。运行时行为仍需项目自己的 CI 验证。
- `files` 仅列已跟踪的普通 UTF-8 文件，最多 64 个，单个文件不超过 2 MiB，每份快照合计不超过 16 MiB。请用简单的 ASCII 相对路径，不含隐藏目录、密钥、链接或子模块。只允许修改清单内的已有文件。补丁最大 1 MiB，计划最大 256 KiB。
- `elapsedMs` 记录执行断言的耗时，`costUnits` 累加每条断言读取的文件字节数。两个值用于比较相同计划的本地开销，不代表模型账单或应用响应速度。上限分别为 60,000 毫秒和 2,147,483,648 个单位。开发集与留出集合并计算，监测单独计算。

## 在隔离目录中验证

使用可信的本地 Git 检出目录，要求其中有完整的 `.git/objects`，且 `HEAD` 等于目标提交。脚本仅读取已提交内容。输出目录的父目录应为当前维护者独占，输出目录本身必须在仓库外且尚不存在。先独立核对提交和两个文件的原始字节摘要，确认后再填写以下变量。

```sh
git -C /path/to/source rev-parse HEAD
shasum -a 256 /path/to/candidate.diff /path/to/plan.json

tool=scripts/hub-experiment.py
out=/path/to/private/test-run-42
target='填入完整目标提交'
patch_sha='填入已批准补丁的 SHA-256'
plan_sha='填入已批准计划的 SHA-256'

python3 -I -B "$tool" evaluate \
  --proposal /path/to/openlark-proposal.json --repo /path/to/source \
  --patch /path/to/candidate.diff --plan /path/to/plan.json --out "$out" \
  --task test-run-42 --target "$target" \
  --patch-sha256 "$patch_sha" --plan-sha256 "$plan_sha"
```

脚本在临时裸仓库的独立索引上执行 `git apply --cached --check`，通过后才应用补丁并导出只读的 `baseline/` 和 `candidate/` 两份快照。执行完毕后检查 `receipt.json` 中的 `decision`。命令退出码 0 代表成功生成结果，可能包含拒绝或回滚决定。输入无效或本地操作失败时返回非零退出码。

| 决定 | 原因 | 候选占比 |
| --- | --- | --- |
| `tested` | `verified`，两组断言全部通过且符合预算 | 0% |
| `rejected` | `training_failed`、`holdout_failed` 或 `budget_exceeded` | 0% |
| `canary` | `staged` | 1–25% |
| `promoted` | `promoted` | 100% |
| `reverted` | `manual_revert` 或 `probe_failed` | 0% |

## 复核、分桶和回滚

核对 `baseline` 与 `candidateMetrics` 的通过数、耗时和成本。`candidate` 是 Git 树 ID。`approval` 关联任务、版本、补丁、计划、快照和测量结果，是一致性指纹，没有签名或部署权限。只有维护者确认本次 `tested` 结果后才继续。

```sh
approved='填入本次已核对的 64 位 approval 指纹'
python3 -I -B "$tool" canary --out "$out" --approve "$approved" --percent 5
python3 -I -B "$tool" route --out "$out" --bucket 0
python3 -I -B "$tool" route --out "$out" --bucket 99
python3 -I -B "$tool" probe --out "$out" --bucket 0
```

`route` 返回所选分桶的 `directory`。在 5% 灰度下，0–4 读取 `$out/candidate`，5–99 读取 `$out/baseline`。本地测试程序可按这个字段读取对应的文件。每次 `probe` 都会执行监测集，候选探测失败或候选快照损坏会触发回滚。脚本没有后台监测进程，需要维护者主动执行探测。

只有候选分桶通过探测，且维护者再次确认后，才能将所有测试分桶切至候选。

```sh
python3 -I -B "$tool" promote --out "$out" --approve "$approved"
```

灰度或全量演练期间，维护者可随时恢复基线。回滚后该实验结束。

```sh
python3 -I -B "$tool" revert --out "$out" --approve "$approved"
python3 -I -B "$tool" route --out "$out" --bucket 0
```

## 把回执带回 OpenLark

每个阶段更新同一份 `receipt.json`。需要保留阶段记录时，在下一步前使用对应任务卡片的「导入回执」导入当前文件。回执格式为 `openlark.experiment.receipt.v1`，只包含任务 ID、版本和摘要、两组汇总指标、阶段及原因。应用将其记录为待人工复核的结果。请勿分享 `state.json`、计划或快照目录，它们属于本地实验环境。
