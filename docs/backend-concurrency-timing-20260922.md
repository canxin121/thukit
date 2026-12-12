# 与 Flutter 对齐的后端验收调度和耗时测量

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

更新：run-040846 证实原固定 2/3 秒请求间隔占据绝大部分时间。当前已改为默认无固定间隔、有界读取派发和服务器反馈退避，并修复首屏等待；详见 `latency-repair-run040846-20260922.md`。下文的测量字段仍保留，旧版本耗时不作为新版速度承诺。

## 使用

```sh
# 默认：App 模型，最多 4 个就绪任务同时提交
./backend-check.command

# 只查看依赖计划和实际并发边界，不登录
./backend-check.command --plan --mode app --concurrency 4

# 指定本轮样本；必要的前置依赖自动加入
./backend-check.command --mode app --concurrency 4 --case library_seats

# 单任务比较基线；不会在一轮中自动重复接口做 A/B 测试
./backend-check.command --mode serial

```

真实验收保留 `--credentials-env --yes`、`--retry-failed FILE`。构建进程仍收不到登录环境变量；`--plan`、`--status` 也不会得到它们。离线生命周期和性能回归入口已随测试清理移除。

## “与 App 一样并发”的准确含义

Flutter 的 `RuntimeOperationLifecycle` 允许页面并发提交高层请求，但共享一个可变 Rust Runtime，按交互、前台读取和预加载优先级互斥执行；Rust 内部独立数据源使用自身有界并发。`CampusHttpTransport` 的统一门禁仍控制真实请求派发。

终端并发提交依赖已通过的就绪任务；关键认证完成后，已就绪的课程和余额优先于无关服务连接。默认同时入队 4 项，可选 1–8。Runtime 同时执行仍最多为 1，登录、验证码、Cookie、账号上下文和证据对象不会被多个任务并发修改。普通 HTTP 采用最多 4 路有界派发、无默认固定间隔；认证/一次性导航仍独占，服务器退避不可绕过。

终端明确报告 `configured_concurrency`、`max_submitted`、`max_runtime_executing` 和 `runtime_parallelism_limit`；不会把 4 个排队任务写成 4 个同时联网请求。`--mode serial` 使用同样测量框架、单任务入队，作为人工选择的比较模式。不同模式不会在同一运行中暗中重复真实接口。

未完成的依赖继续等待，只有失败/跳过/阻塞的依赖才使后续检查阻塞。发生验证码时不让排队任务自动发码；中断会丢弃未执行 Future，正在执行且结果不明的请求不会重放。报告先检查点保存再派发，已结束结果保持不可改写。

## 每轮产物

每轮仍位于 `.local/backend-check/run-.../`：

| 文件 | 内容 |
| --- | --- |
| `report.json` | 原有状态、请求数、样本数量，以及调度参数、首项完成时间、每项精细阶段统计。 |
| `report.md` | 状态表和测速表，便于定位排队、人工交互或后端耗时。 |
| `timings.csv` | 固定检查 ID、状态和数值，可导入表格分析。 |
| `logs/session-.../events.*.jsonl` | 带单调时间偏移、操作关联、HTTP 请求关联和阶段耗时的完整脱敏日志。 |
| `logs/session-.../errors.*.jsonl` | 警告/失败事件的独立视图。 |

编译时间使用 Python `perf_counter_ns` 单独测量，保存在 `.local/backend-check-build/build-result.json` 的 `build_duration_us`，不混进接口响应速度。

## 测量边界

所有耗时使用单调时钟，数值主要保存为整数微秒，展示转换成毫秒或秒。原 `duration_ms` 保留兼容；不到 1 ms 的缓存读取可从精细字段看到，而不全被压成 0 ms。

每个检查记录：依赖满足时刻、入队时刻、实际开始/结束时刻、依赖等待、调度器等待、Runtime 排队、执行、人工交互、扣除交互后的执行，以及从可执行到完成的端到端耗时。跳过/阻塞且未执行的项没有虚构测速，`measured=false`。

HTTP 拆分为：等待统一门禁锁、实际限流休眠、派发至收到响应头，以及收到响应头之后的正文读取。前两项不再被当作服务器响应慢。响应头耗时包含连接建立与服务端等待，不声称单独测得 DNS、TCP、TLS 或首字节。文本正文计时包含 reqwest 的字符集解码；`decoded_text_bytes` 是解码后文本长度，`binary_body_bytes` 是读取的二进制体长度，不伪装成网络线路吞吐量。

业务解析（课表、成绩、课程、公告、作业、图书馆、电费、校园卡、资讯）、缓存读写、凭据存储、认证入口发现、服务 handoff 和身份恢复都具有阶段记录。App 的后端根操作同样输出 `operation_timing`，不只终端有耗时信息。

阶段统计含 count/total/min/max/mean/P50/P95/P99。百分位使用 nearest-rank，最多保留 4096 个样本；超限时总数、总量和 min/max 继续准确累计，百分位明确标记 `samples_truncated`，不把有限样本当作全集。无 HTTP 请求的项不伪造响应百分位。

阶段可能嵌套或并发，例如恢复包含认证和 HTTP，两个独立数据源的时间也可能重叠。因此报告明确 `phase_totals_are_additive=false`，不能把所有阶段累计相加当作墙钟耗时。人工等待单独列出；首个数据检查完成时间不是实测屏幕首帧或全部数据可见时间。

## 并发计数与隐私

每项通过 Tokio task-local 收集器归属自己的请求和阶段，内部 join 的 Future 继承同一上下文，不再用全局请求计数相减估算单项请求。不同并发任务的数字不会互相污染；取消会保留已测的部分计数并标为中断，不算成功。

日志仍使用源代码内封闭词汇和字段白名单。新增的只有时间、数量、字节数、阶段名称和关联 ID。密码、验证码、Cookie、票据、URL 查询、账号、文件路径和课程/成绩/交易正文不会写入测速事件。日志轮转和写入失败检查仍保留。

## 历史验证结果

以下为 2026-09-22 的历史记录。所述离线测试、脚本和回归台账现已删除；当前仅保留真实请求验收及其计时与脱敏能力。

新增 Rust 回归 **15 项通过、0 项失败**，新增 Python/实际命令行二进制检查 **7 项通过、0 项失败**，共 22 项。用例分批执行，只运行新增或失败项；没有重复历史成功项，也没有把历史凭据恢复结果替代本轮的计时覆盖。

覆盖真实调度器的依赖失败传播、并发入队而 Runtime 互斥、每任务计数隔离、锁等待与限流等待拆分、响应头与延迟正文分离、缓存命中/丢失/失败、分位数及截断、中断的部分计数、日志秘密拒绝、人工交互分离、只读参数验证，以及保存凭据恢复在新增计时后仍遵守冷却期且不重复认证。

实际执行 `./backend-check.command --perf-tests` 确认全部已通过时不会重新执行用例；`--perf-tests --status` 的本轮状态快照保存在 `.local/backend-performance-regression/status.json`。Rust 详细台账保持在 `.local/backend-regression/results.json`，Python 详细台账位于 `.local/backend-performance-regression/results.json`。

`dart analyze lib test`、`cargo fmt --check`、`git diff --check` 均通过。macOS Debug App 构建成功，并通过 `codesign --verify --deep --strict`。本轮没有启动 App、读取实际账号凭据或访问校园服务器，不能把本地 fixture 的毫秒值当作校园线上性能。

最终终端验收程序与 macOS Debug App 均已成功构建，构建记录与最终 Rust 源码指纹一致。构建耗时单独记录，不是接口或校园网测速。终端产物记录在 `.local/backend-check-build/build-result.json`；App 产物为 `build/macos/Build/Products/Debug/thyou.app`。完整本轮验证汇总为 `.local/backend-performance-regression/verification.json`。
