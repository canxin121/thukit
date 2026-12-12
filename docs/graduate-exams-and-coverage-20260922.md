# 2026-09-22 研究生考试与验收完整性修复

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

## 当前结论

用户已确认账号为研究生、当前处于校外普通网络。原先 `registrar_exams` 因研究生身份直接跳过，是尚未实现的能力缺口，不是账号不适用；旧终端把这类跳过与校外网络未验证一并容许为退出码 0，也过于宽松。

本轮已实现研究生考试读取并收紧验收状态。新增本地回归通过、终端构建完成，但**没有新的真实账号线上结果**。上一轮终端已经退出，内存会话不可复用；旧报告不能证明本轮新增的研究生路径已对该账号在线通过。

## 参考依据与读取边界

实际参考目录为 `../thu_reference`。本轮按行为参考下列文件，没有复刻其前端网络层或宽松异常处理：

- `thu-info-app/packages/thu-info-lib/src/lib/schedule.ts`：`getPrimary` 按学期窗口请求；研究生选择 `JXRL_YJS_PREFIX`，`getSchedule` 使用学校日历确认学期起止。
- `src/constants/strings.ts`：研究生入口为 `jxmh_out.do?m=yjs_jxrl_all&p_start_date=...&p_end_date=...&jsoncallback=...`。
- `src/models/schedule/schedule.ts`：服务器字段 `nr/nq/kssj/jssj/dd/fl` 分别提供标题、日期、开始时间、结束时间、地点、类别。
- `src/index.ts`：教学日历包含考试安排；并没有证据支持把本科考试表格接口直接改成研究生路径。
- `src/lib/network.ts`：网络自助 USEREG 是独立验证码登录流程，不等于校园网出口 `auth4` 的状态接口，也不能因校外环境将二者一起跳过。

Rust `load_exams` 现在根据已确认账号学段选路。本科仍走原有考试页；研究生通过现有 Registrar 会话、白名单和 `CampusHttpTransport` 读取完整当前学期的教学日历，沿用 Rust 已有的 28 天分窗。参考库使用 21 天窗口；本实现保留已有的有界 transport 窗口，并以回归确认窗口连续、无缺口且包含学期后段考试。

只投影服务器明确标注的考试类别：`考试`、`期中考试`、`期末考试`、`补考`、`研究生考试`、`exam`、`examination`。不从课程名包含“考试”推断类型。该能力覆盖的是**当前学期教学日历中明确标为考试的记录**，不宣称日历之外的通知、其他考试系统也已覆盖。

约束如下：

- 需要匹配的学段、学期和完整起止日期；未确认时返回错误，不猜学期、不改查当天。
- JSONP、HTTP、日期或分类缺失等失败不转成空成功；只有完整有效日历确无考试条目时才返回空结果。
- 保留服务器实际日期与起止时间，例如 `2026-09-02 09:00–11:00`。当前 DTO 无法无损表达的跨日或秒级时间会明确拒绝，不静默截断。
- 不编造课程号、课序号或地点。未知字段保留空字符串；Flutter 省略未知课程标识，缺地点显示“地点未提供”。非空异常字段仍拒绝。
- 新研究生缓存使用独立 service 标识，绑定账号、学段、学期和日历窗口；验证日期、类别、去重和有限 fresh/stale 时间边界。本科旧缓存仍可按原 schema 读取。
- 缓存可用于明确的展示回退，但终端和 App 内考试验收都要求 `source=live,status=ready`；缓存不能记录为本次线上通过。
- 认证提交、一次性导航与失败后最多一次共享续接的边界不变。没有新增 Runtime、绕过 transport、固定 2/3 秒等待或关闭服务器退避。

公开 DTO 的字段和方法签名没有改变，本轮没有手工修改或重新生成桥接文件。

## 哪些情况不再算“跳过就完成”

| 情况 | 当前行为 |
| --- | --- |
| 研究生考试原先未实现 | 实际读取完整当前学期日历，失败即失败，不按学段跳过 |
| 校外 `tunet_status` | `unverified/off_campus_network_unverified`，不发请求，不证明 auth4 已修复或本机在线/离线 |
| USEREG 未选独立登录 | `unverified/optional_login_not_selected`；需显式 `--include-usereg` 和用户本机交互 |
| 没有课程、文章、开放时段等真实样本 | 下游样本检查为 `unverified`，不编造选择器、不记通过 |
| 依赖检查失败 | 后续为 `blocked`，不由多个业务重复触发同一认证链 |
| 旧报告的 `skipped` | 仍视为未完成，进入 `--retry-failed` 计划 |
| 目录项本轮未选 | `omitted_cases` 明列“未选择，未验证”或“历史通过，本轮未重跑”，不填入当前通过数 |

退出码 0 只代表本次选定项全部通过；存在 `unverified`、旧 `skipped` 或依赖阻塞时返回 3，另有失败/中断则返回 1。`--plan` 的 0 仅代表计划生成成功，不代表接口已验证。

`--include-usereg --retry-failed FILE` 能把旧部分报告完全没列出的 USEREG 项加入计划，同时不重跑旧报告及其明确历史省略项中已通过的业务项。独立登录未选择且只剩无法执行的项目时，在登录前以 3 结束。

## 本轮本地验证

所有真实请求/认证路径仅以隔离的 loopback 或合成响应验证，本轮没有真实账号登录：

- 新增 Rust 回归 **17 项通过**：11 项研究生读取、缓存、学期与时间精度、终端/App 实际验收；5 项报告/计划/调度覆盖；1 项脱敏遥测状态白名单。
- 新增 Flutter **5 项通过**：空字段、错误 envelope、真实时间与缺地点展示、空日历范围说明、异常可选字段拒绝。前 4 项和新增的第 5 项分批运行，不重复已通过项。
- 新增实际终端二进制 Python 检查 **3 项通过**：旧跳过留在计划、补入旧报告未选 USEREG、仅剩待交互项时登录前退出 3。
- 定向 `flutter analyze`、Rust 格式检查、`git diff --check` 通过。
- 本地 Rust 总台账 **859 passed / 0 failed**，包含历史记录，不是 859 项在最终源码全量重跑。新增项分批对应各自源码指纹，详见 `.local/backend-regression/results.json`。
- 终端最终构建成功，Rust 源码指纹为 `9901e5eafc75a52e851a5ca8010ac1d4e20c201fc15e2e5981be1d37f490c44b`。

`flutter build macos --debug --no-pub` 与 `codesign --verify --deep --strict` 均已通过，产物为 `build/macos/Build/Products/Debug/thyou.app`。构建仍提示 `thyou_core` 尚未迁移 Swift Package Manager，但不影响本次 CocoaPods 构建。精确产物哈希和验证记录在 `.local/graduate-exams-and-coverage-20260922/verification.json`。没有重启用户已有 App，不声称旧进程已加载新的 Rust framework。

## 尚需用户交互的真实定向验收

保留未修改的历史报告：

- `run-20260922T062655Z-bfa3d6462c1b4c8f984724a94f533a57/report.json`：旧代码 25 passed、2 skipped；SHA-256 `4adf1568246dc70f9689bd0db2c9b56dc2a237dbef60a2add05432de9da35404`。
- 该结果只证明其记录的旧构建；本轮不将它标为当前 graduate/coverage 实现的线上成功。

macOS Debug 优先在新版 App 已登录的同一个 Rust Runtime 内使用 `backend-live-validation.enabled` 和受限的 `THYOU_BACKEND_LIVE_CASES=registrar_exams` 做考试补验；只保存脱敏的 `backend-live-results.json`。若已有考试展示缓存，该验收会明确拒绝把缓存当 live 证明，不清空用户缓存强造通过。

由于本轮没有可复用的新版已登录 Runtime，且 USEREG 需要独立图片验证码，终端备用补验需要用户在本机交互终端执行一次：

```sh
./backend-check.command --off-campus --include-usereg --retry-failed \
  .local/backend-check/run-20260922T062655Z-bfa3d6462c1b4c8f984724a94f533a57/report.json
```

本轮已对最终二进制运行同一命令的 `--plan`，确认只选择 10 项：

1. `identity_session`、`portal_bootstrap`、`learn_session`、`registrar_session`：新进程不可省略的当前会话依赖。
2. `registrar_exams`：新研究生实现的实际业务读取。
3. `usereg_session`、`usereg_account`、`usereg_balance`、`usereg_devices`：此前未验证的独立登录和只读项目。
4. `tunet_status`：保留校外未验证记录，不发出 auth4 请求。

没有选择旧报告已经通过的成绩、新闻、作业、图书馆、教室、电费或概览业务，校园卡也不重复跑。即便其他 9 项全部通过，校外网络缺口仍保留，因此该定向验收预期是 3 而非“全部完成”的 0；校园网出口只能在适合网络中另作定向验证。

用户应自行完成密码及验证码输入，不在聊天或台账中提供凭证。本轮没有搜索、复制或建立助手可读取的密码、Cookie、ticket、CSRF 仓库，没有自动发送验证码、重复登录、登记新可信设备或重放结果不明的一次性请求。
