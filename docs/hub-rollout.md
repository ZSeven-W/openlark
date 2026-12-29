# 在自托管服务中按批准策略读取文件

`scripts/hub-rollout.py` 是由部署方主动调用的本机适配器。自托管服务可以读取经过验证的配置或文档字节，并用自己的观测数据决定是否继续灰度。程序不会监听端口、启动服务、发送通知、执行文件内容或改写 Git 仓库。它只更新现有试验目录中的 `service-rollout.json`，将路由状态与通知事件一起原子保存。

## 1. 独立批准

先按[离线验证指南](hub-experiment.md)生成通过开发集和留出集检查的试验。确认 `receipt.json` 中的任务、目标提交、文件差异、测量结果和 `approval` 指纹。部署审批人另行决定可以使用的文件、分桶、阈值和依赖对象。工作台中的审批和知识读取凭据都不能直接启用服务。

下例将试验放在 `/srv/ol/trial-42`，策略放在独立目录 `/srv/ol/approval`。使用同一受控服务账号运行脚本，两个目录均由该账号独占，权限为 `0700`。策略是目录外置、该账号所有的 `0400` 单链接普通文件。不要把策略放到试验目录内。禁止使用符号链接作为策略或状态文件。部署方通过自己的权限系统保护审批过程、脚本和目录，防止应用用户替换策略。摘要用于比对审批内容，不提供签名或操作系统级身份认证。

将以下策略另存为 `policy.json`，将示例中的 64 个零替换为这次试验的实际 `approval`。`file` 必须已经列在验证计划中，且为受支持的配置或文档文件。

```json
{
  "schema": "openlark.rollout.v1",
  "task": "test-run-42",
  "approval": "0000000000000000000000000000000000000000000000000000000000000000",
  "file": "handoff.json",
  "maxPercent": 3,
  "buckets": [42, 15, 9],
  "dependents": ["project:release", "report:daily"],
  "minSamples": 50,
  "thresholds": {
    "errorIncreaseBps": 100,
    "latencyIncreaseMs": 20,
    "passDropBps": 200,
    "negativeIncreaseBps": 100
  }
}
```

每个编号从 0 到 99 的分桶占一个百分点。`maxPercent` 取 1–100，`buckets` 按批准顺序列出恰好这么多个不重复的编号。实际比例取决于部署方是否均匀分桶。初次灰度最多 25%。部署审批人核对策略内容及文件原始字节的 SHA-256，使用独立渠道交付批准的摘要。不要在启动脚本中自动读取当前文件摘要作为批准。

```sh
tool=scripts/hub-rollout.py
out=/srv/ol/trial-42
policy=/srv/ol/approval/policy.json
approved='部署审批人确认的策略文件 SHA-256'
python3 -I -B "$tool" activate --out "$out" --policy "$policy" --approve-policy "$approved" --percent 1
```

## 2. 按固定分桶读取真实内容

由可信服务在内部稳定分配分桶，例如根据匿名用户分组计算 0–99 的整数。服务端应固定脚本、文件、试验和策略路径，只把分桶作为受控参数。禁止将命令行直接暴露给外部请求。

```sh
python3 -I -B "$tool" read --out "$out" --policy "$policy" --file handoff.json --bucket 42
python3 -I -B "$tool" read --out "$out" --policy "$policy" --file handoff.json --bucket 15
```

1% 时，42 号桶读取候选，15 号桶读取基线。`read` 的标准输出是完整原始文件字节，不额外增加换行。服务应检查退出码、严格解析数据、避免缓存候选内容，不将文件送入 shell 或动态程序。策略更换、越权路径、基线损坏或无效状态均返回非零退出码且不输出文件。候选损坏、候选监测失败或原试验已撤回时，下次读取会切回已验证的基线。未收到数据时拒绝继续使用旧候选。

## 3. 比较实际指标

部署方主动采集同口径的基线与候选汇总数，使用当前服务账号所有、权限 `0600` 或 `0400` 的本地普通文件。不要写入用户原话、账号、IP 或凭据。`window` 从 1 递增，`percent` 与当前灰度一致。将下面的示例指纹同步替换。

```json
{
  "schema": "openlark.metrics.v1",
  "approval": "0000000000000000000000000000000000000000000000000000000000000000",
  "window": 1,
  "percent": 1,
  "baseline": {"requests": 100, "errors": 0, "passed": 95, "latencyTotalMs": 5000, "negative": 1},
  "candidate": {"requests": 100, "errors": 1, "passed": 94, "latencyTotalMs": 5500, "negative": 2}
}
```

```sh
python3 -I -B "$tool" observe --out "$out" --policy "$policy" --metrics /srv/ol/approval/window-1.json
```

`requests` 为总样本数，`errors` 为失败数，`passed` 为成功完成任务的数量，两者不可重叠。`negative` 为带负面反馈的样本数。错误率增幅、通过率降幅和负面反馈率增幅以基点计算，100 基点为 1 个百分点。延迟增量按各组总毫秒数除以样本数后相减。任一指标严格超过上限，或任一组不足 `minSamples`，立即记录 `regression` 并将候选比例归零。缺失或格式不合法的汇总会拒绝处理。服务需要定时送入观测窗口并处理异常，脚本本身没有定时器。

只有最新一次比较为 `healthy`，部署方才能再次明确批准扩量。达到 100% 时仍须准备可比的独立基线，例如同一时段的离线对照。重复提交同一窗口不会重复写入。状态最多保存 512 条事件，达到容量保护线后会在下一次观测或扩量时回滚。每次独立试验使用新目录。

```sh
python3 -I -B "$tool" advance --out "$out" --policy "$policy" --approve-policy "$approved" --percent 3
python3 -I -B "$tool" rollback --out "$out" --policy "$policy" --approve-policy "$approved"
```

## 4. 读取依赖通知

```sh
python3 -I -B "$tool" notifications --out "$out" --policy "$policy" --dependency project:release
python3 -I -B "$tool" notifications --out "$out" --policy "$policy" --dependency report:daily
```

每次返回该登记对象的完整事件列表。每个事件的 `id` 按策略、依赖对象和事件序号稳定生成。消费方按此 ID 去重，保存处理进度。回滚事件包含 `suspendExperience: true` 及原因。部署方据此停用相关经验、刷新报告或通知项目负责人。适配器只提供持久化事件，实际处理由部署方完成。依赖名称只用于筛选，调用权限由本机账号控制。回滚后无法在该试验中重新开放候选。

运行 `python3 -I -B scripts/test-hub-rollout.py` 可使用临时 Git 仓库和合成观测值验证全部流程，不会连接实际服务。
