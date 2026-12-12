# 校外普通网络的终端验收范围

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

> 后续修订：本文件以下记录的是最初的校外跳过策略及历史 run-062655。当前实现已将校园网项改为 `unverified/off_campus_network_unverified`，包含未验证项时不能以 0 结束；旧跳过项保留在复验中。研究生考试现已实现。以 `docs/graduate-exams-and-coverage-20260922.md` 的新语义为准，历史报告不改写。

用户已明确当前使用校外普通网络。`auth4` 的校园网出口状态与 WebVPN 业务不是同一个网络前提；它的超时不应被用于判断学堂、教务、INFO 等业务是否可用，也不能被改写为已经证明离线。

新增显式选项：

```sh
./backend-check.command --off-campus
```

默认行为未更改；不加该参数时，仍会实际检查 `tunet_status`，超时或无法确认响应仍失败。校外模式不依据失败自动触发，而是在请求开始前由用户声明环境。

`--off-campus` 只将 `tunet_status` 记为 `skipped/off_campus_not_applicable`，请求数和尝试次数均为 0，耗时保持未测量；JSON 另存 `network_environment=off_campus`，Markdown 明确说明未证明校园网在线或离线。其余被选择的 WebVPN/业务服务、账号绑定和服务证明照常验证，失败继续影响退出码。

开始执行或得到失败结果后，不能再修改报告的网络环境以把失败改成跳过。旧报告原样保留；旧 schema-1 报告未带此字段时按 `unspecified` 处理，不能推断成校外。重试会排除已经明确跳过的项目；若旧报告仅剩校园网状态且选择校外模式，命令在登录前退出 3，明确没有任何接口通过，避免无意义地建立新会话。

`--off-campus` 不能和显式 `--case tunet_status` 或只读的 `--status` 合用；主动探测出口时省略校外参数。模式不修改系统 DNS、代理或路由，也不改变 App 内的 TUNet 在线/离线判断。

针对 run-055042 已实际完成的校外定向复验命令如下：

```sh
./backend-check.command --off-campus --retry-failed \
  .local/backend-check/run-20260922T055042Z-de4c6196383f43a091854cc45a643b5c/report.json
```

该计划保留失败/阻塞的业务与本次必要认证依赖，不重跑原报告已通过的校园卡业务；`tunet_status` 明确不适用。加 `--plan` 可在不登录、不访问校园服务器的情况下核对。

本轮新增 3 项 Rust 回归、3 项实际终端二进制检查全部通过。Rust 使用 `tools/backend_regression.py --case ...`，二进制检查由 `./backend-check.command --perf-tests --python-only` 的去重台账执行；没有重跑历史已通过项。验证覆盖真实调度器在派发前跳过、其他业务失败仍失败、已尝试结果不可改写、旧报告兼容、显式选项冲突、仅剩不适用项不登录也不宣称通过，以及 Markdown 的未验证说明。

累计 Rust 台账为 842 项通过、0 项失败，含历史结果；不代表当前源码全量重跑或真实账号验收。终端构建、Rust 格式和补丁检查通过，最终构建指纹为 `de94db4168a1f448736573978da4af4d08a8408ee58eaf452e8d684240b50071`。

上述本地修复阶段没有进行账号登录、发送验证码或再请求 `auth4`。随后使用同一最终构建进行了一次授权的真实账号验收：25 项通过、2 项明确跳过、0 项失败/阻塞，退出码 0，68 次 HTTP 请求，扣除输入等待后 49.326 秒。门户和 INFO 详情已获得当前真实通过证据，校园网状态没有请求也没有被标成通过。

跳过项为校园网出口不适用与研究生考试路径未实现；原报告已通过的校园卡业务未重复，可选 USEREG 未选择。实际报告位于 `.local/backend-check/run-20260922T062655Z-bfa3d6462c1b4c8f984724a94f533a57/report.json`；完整范围、性能和门户分支覆盖说明见 `docs/backend-check-off-campus-acceptance-20260922.md`。

此前已经构建的 Debug App 包含门户修复，本轮没有重启用户运行中的 App。真实验收终端现已退出，其内存会话不能继续复用；没有建立助手可读取的凭证仓库。
