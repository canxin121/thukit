# 2026-09-22 校外普通网络定向验收

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

> 这是 run-062655 的历史证据，不能作为后续研究生考试代码的线上通过证明。该轮 25 项通过仍有效于所记构建；“2 跳过、退出码 0”暴露的覆盖问题已在后续实现中收紧：未验证项返回 3，研究生考试不再因学段跳过。当前进展见 `docs/graduate-exams-and-coverage-20260922.md`。

## 结论与证据

在用户明确的校外普通网络环境下，当前 Rust 终端完成了一次授权的真实账号只读定向验收：**25 项通过、2 项明确跳过、0 项失败、0 项依赖阻塞，进程退出码 0**。这不是全量功能或所有网络环境的通过声明。

实际执行的命令如下；本次已经执行完成，不需要重跑这些已通过项目：

```sh
./backend-check.command --off-campus --retry-failed \
  .local/backend-check/run-20260922T055042Z-de4c6196383f43a091854cc45a643b5c/report.json
```

- 当前报告：`.local/backend-check/run-20260922T062655Z-bfa3d6462c1b4c8f984724a94f533a57/report.json`，同目录有 `report.md` 和 `timings.csv`。
- 报告结束时间：`2026-09-22T06:28:13.132696Z`（新加坡时间 14:28:13）。
- 报告 SHA-256：`4adf1568246dc70f9689bd0db2c9b56dc2a237dbef60a2add05432de9da35404`。
- 报告、终端构建记录与验收后 Rust 源码指纹一致：`de94db4168a1f448736573978da4af4d08a8408ee58eaf452e8d684240b50071`。本次收尾仅更新文档和脱敏台账，没有再修改生产代码。
- 原失败报告保持不变，SHA-256 仍为 `84b65a3e8c03a5a25cf23f8712d508bd98ef736ee064074c6250849de4328c4d`。
- 68 次 HTTP 请求，`logging_complete=true`；脱敏事件中只有一个进程，派发及收到响应头均为 68 次。

## 当前真实覆盖

25 项包含当前会话依赖和业务读取，不是 25 个互相独立的接口。部分读取复用同一 Runtime 在本批前置请求中刚取得的数据，因此单项请求数可以为 0。

| 范围 | 本次通过项 |
| --- | --- |
| 身份与门户 | `identity_session`、`portal_bootstrap` |
| INFO | `info_session`、`info_news`、`info_detail`、`info_search` |
| 网络学堂 | `learn_session`、`learn_courses`、`learn_announcements`、`learn_todos` |
| 教务 | `registrar_session`、`registrar_grades`、`registrar_schedule` |
| 图书馆 | `library_session`、`library_area_tree`、`library_day_segments`、`library_seats`、`library_socket_status` |
| 教室 | `classroom_session`、`classroom_buildings`、`classroom_state` |
| 电费 | `electricity_session`、`electricity_remainder`、`electricity_history` |
| 概览输入 | `overview_live_inputs` |

此前失败的门户链和 INFO 详情现在有当前源码下的真实通过证据。门户本次线上路径复用本次登录建立的 WebVPN Cookie，然后执行一次 INFO `checkSingle`；没有走到 WebVPN 与 INFO 各提交一次的双阶段分支。双阶段分支由修复前失败复现及新增 7 项本地回归覆盖，不能将其描述为本次线上直接覆盖。

明确不计为通过的范围：

- `tunet_status`：`skipped/off_campus_not_applicable`，尝试 0、请求 0；仅根据用户在派发前声明的环境确定不适用，没有证明校园网在线、离线或 `auth4` 已恢复可达。
- `registrar_exams`：`skipped/graduate_exam_not_implemented`，请求 0；当前账号为研究生，现有考试验收未实现研究生路径。
- 校园卡账户、流水及会话在原报告已通过，依照不重复已通过业务项的规则，本次没有选择它们。新进程只建立一次必要的主身份依赖，不能复用原进程已结束的内存会话。
- USEREG 可选登录未选择，本报告不能作为其新鲜通过证据。
- 裸命令仍保留校园网状态检查；本次成功结论对应上述带 `--off-campus` 的定向命令，不代表默认模式在当前网络下会全部通过。

## 性能与并发的实际测量

- 验收总墙钟时间：77.129 秒；其中凭据输入及交互等待 27.803 秒，扣除后为 **49.326 秒**。
- 固定请求间隔：0 ms；所有观测到的限流等待合计为 0。未通过绕过 transport、关闭服务端退避或并发重登提速。
- 调度队列配置与实际最大入队数均为 4；共享可变 Runtime 的执行上限与实际峰值均为 1。普通 HTTP 等待响应头的派发上限为 4，不等于 4 个 Runtime 同时执行，也不声称本次 HTTP 并发峰值实际达到 4。
- 认证提交与一次性导航仍独占门禁；429/503 和 `Retry-After` 的退避保留。启动器不隐式设置 `THYOU_REQUEST_INTERVAL_MS`。
- 报告的首次数据检查点为运行开始后 48.559 秒，包含输入等待；它不是 Flutter 首屏渲染时间。检查点写入 72 次，共 0.447 秒；各阶段统计不可直接相加为墙钟耗时。
- 早期带固定间隔的报告与本次范围、网络和会话不同，不作为严格 A/B 提速基准。本次证据说明没有固定 2/3 秒人工等待，不能保证所有网络下“秒开”。

## 本地验证与会话边界

本次两项修复新增 7 项门户 Rust 回归、3 项校外范围 Rust 回归及 3 项实际二进制检查，均已通过；没有重复已通过项。累计 Rust 台账为 842 通过、0 失败，性能专项记录为 39 项 Rust、12 项 Python 通过。这些含历史结果，不是最终源码全量重跑，不能代替上面的当前真实报告。

本次仅一个进程、一个共享 Runtime、一次主身份登录，没有自动发验证码或重放结果不明的认证请求；未登记新的可信设备。没有为自动化建立助手可读取的密码、Cookie、ticket 或 CSRF 仓库，报告和台账仅记录脱敏元数据。

终端进程已退出，`session_reusable_after_exit=false`，不得声称这次内存会话还能复用。没有重启用户正在运行的旧 App，也不声称其已装载磁盘上新构建的 framework；本报告是当前终端后端验收，不是 App 首屏性能验收。

机器可读收尾记录：`.local/backend-check-off-campus-acceptance-20260922/verification.json`。本地回归台账的 `.cases` 历史保持不变，真实结果单独通过 `live_account_evidence` 引用；此前的“缺少会话，尚待线上验证”只描述先前阶段，不再代表本次完成后的验证状态。
