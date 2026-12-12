# 2026-09-19：终端设备信任与历史失败项修复

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

工作目录：`/Volumes/Rc20/Projects/thyou`。

## 状态与真实验收边界

本次实际修改了 Rust 源码和终端验收入口，不只是提供候选补丁。未修改 Flutter/Dart、生成桥接、系统代理/VPN/网络设置或参考项目；未读取保存的密码、Cookie、浏览器或系统钥匙串会话。

本次验证只使用本机合成响应和公开参考源码，没有校园 API 请求。**本地回归通过不等于真实账号全部接口已通过**。旧报告原样保留，不把失败、阻塞或跳过改成 passed。终端构建与最新测试结果记录在 `.local/backend-repair-20260919-trust/`。

输入报告为 `.local/backend-check/run-20260919T025737Z-bfa035e8cddb47708d481da2e2f712a0/report.md`，同目录的 `report.json` 用于机器选择。该轮 34 项中：20 项通过、4 项直接失败、6 项依赖阻塞、4 项可选 USEREG 跳过。报告构建摘要与修改前当前源码一致：`eeece680ea525a96f5904a5f7e398a71f2e8824c62b7b91eabf680ae618ff792`。

## 设备信任：修复了两处断点

原终端登录把 `trust_device` 写死为 false；同时把设备指纹放在每次新建的运行目录中，新一轮会使用不同标识。这与参考 App 持续复用同一 fingerprint、在用户同意且验证码成功后登记设备的流程不一致。

现在 `thyou_check.rs` 使用项目固定目录 `.local/backend-check-device/`，`terminal_device.rs` 仅保存 `.thyou-device-fingerprint` 随机标识。目录 0700、文件 0600；拒绝损坏、权限过宽、符号链接及多重硬链接文件。无法安全保留原标识就停止，不静默生成新设备。改变 `--output` 不会改变设备身份。

`cli_validation.rs` 在登录前明确询问是否信任；同意才把 true 传给已有的 Rust 认证流程。主认证和下游服务使用同一 fingerprint。已有认证上下文的登记去重逻辑继续生效，成功、达到上限、拒绝、结果不明分别显示，不自动重发验证码或删除其他可信设备。

这不是保存/重放验证码，也不是导入 App 登录态。密码和 Cookie 仍只在本轮内存中使用，进程结束后不恢复。第一次、信任失效、学校风控或独立服务仍可能要求验证码，不能承诺所有服务永远只验证一次。

参考来源：`thu-info-app/packages/thu-info-lib/src/lib/core.ts` 的 twoFactorAuth、saveFinger、checkSingle 续接，以及其 App 的 fingerprint 恢复逻辑。

## 四个直接失败点

### 教室周状态：参考 DOM 子节点不是三列数据

参考 `basics.ts::getClassroomState` 用 Cheerio 的原始 children，包含换行文本；`children[1]` 是第一个单元格，`slice(3)` 不是跳过三个单元格。旧 Rust 要求 45 格，拒绝参考正常接受的“教室名一格 + 42 个时段”43 格布局。

现在按明确布局解析：43 格取第 1 格教室名和后续 42 格；45 格保留原有兼容。缺少/额外列、空教室名、合并时段列仍拒绝；未知状态仍是 Unknown，不变成空闲。

实际执行参考函数的合成 Oracle 位于审计目录 `reference-oracle.cjs` 和 `reference-oracle.json`，不是手写一个近似参考算法。它确认相同 43 格输入得到正确教室名与 42 个时段。现场原 HTML 未保存，不能把合成证据说成已重新验证了真实教室页面。

### 教务：不要把 WebVPN 注入脚本当登录失效

旧判断只要响应源码含 `webvpn` 就当作登录页。有效教务页面的代理脚本引用也会命中；这是一处可复现误判。历史日志显示票据消费后到达 HTTP 200 页面、尚未查询日历即失败，与该阶段一致，但没有原始 HTML，不能断言它是当时唯一原因。

现在检查实际密码输入、认证表单、登录页标题和可见的失效提示，不把脚本字符串或代理资源链接当作认证失败。允许页面继续后，仍必须通过同源/映射校验与实际 JSONP 日历解析，才标记教务会话可用。空且有效的日历是合法证明，普通 HTML 占位页不是。

新增本机端到端合成合同覆盖：一次 Learn 票据请求、一次票据消费、Cookie 重定向、带 WebVPN 脚本的落地页、日历证明；失败不重放票据、不清除已证明的 Learn 会话。错误代码区分来源、HTTP、票据、JSONP、内容类型及会话绑定，不再全部归为 registrar_unavailable。

参考来源：`thu-learn-lib/src/index.ts` 和 `urls.ts` 的 ALL_ZHJW → j_acegi_login → 日历读取。

### 电费：统一回调选择与跳转校验

历史日志显示验证码提交后成功提取目标，但随即本地拒绝，未实际发出 broker 请求。旧实现的“可选择”与“可发送”条件不一致，且把嵌套的业务 uri 参数与 broker 自己的 uri 字段混淆。

现在选择和发送共用同一校验。简单票据保持参考 `getWebVPNUrl` 的原始编码；含多个参数或内层 uri 时，把完整路径与查询编码成单个外层 uri 值，保留票据原有转义。外层重复 scheme/host/port/uri（包括大小写及百分号编码变体）拒绝，固定 myhome 来源、默认端口及 WebVPN 映射边界不放宽。只有成功读取并解析余额才证明电费服务，重定向或 HTTP 200 本身不是成功。

**历史回调原文不在日志中，因此“当时确实含内层 uri”不是已证实事实。**本次修复的是可复现兼容性缺陷、统一校验和细分错误码；真实电费及其余额/缴费历史仍需交互复验。

参考来源：`thu-info-lib/src/lib/core.ts::getWebVPNUrl` 和 `dorm.ts::getEleRemainder`。

### TUNet：明确请求出口观察与本机地址证明的区别

历史 `tunet_address_mismatch` 表示响应中的在线地址与传入地址不一致，不是 MFA 失败。旧终端把 UDP 推测的本机地址当成 HTTP 请求的地址；代理、NAT 或隧道下二者可能不同。

终端现在使用独立的 `status_for_request_origin`，参考 `tunet-rust/tunet-helper/src/auth.rs::flux` 不传推测 IP。报告明确写“请求出口状态（不证明本机 IP 在线）”，并以 `tunet_request_origin_online/offline` 区分结果。未知、畸形或自相矛盾响应仍失败。

**这是检查范围和诊断语义的修正，不是宣称真实本机 IP 不匹配已解决。**原有明确指定 IP 的 status/登录/退出验证没有放宽，其他设备地址仍不能证明本机在线或离线；观察结果也不会认证 runtime 的校园网会话，不修改代理/VPN/网络设置。

## 阻塞与可选项

教务课表、成绩、考试以及概览输入属于上游教务失败后的依赖阻塞；电费余额、缴费历史属于电费认证失败后的阻塞。旧报告未实际完成这些检查，不能把它们算作六个已复现的下游解析错误，也不能因上游本地测试通过就把下游记为真实通过。

四个 USEREG 项因用户未选择独立登录而跳过，不是四个接口已失败。原图形验证码登录仍是单独流程，不复用统一认证动态码，不自动纳入失败复验。确需覆盖它们时可单独运行 `--include-usereg --case usereg_account --case usereg_balance --case usereg_devices`。

## 复验命令

先查看计划（不登录、不请求校园接口）：

```bash
cd /Volumes/Rc20/Projects/thyou
./backend-check.command --plan --retry-failed \
  .local/backend-check/run-20260919T025737Z-bfa035e8cddb47708d481da2e2f712a0/report.json
```

在自己的终端真实复验：

```bash
./backend-check.command --retry-failed \
  .local/backend-check/run-20260919T025737Z-bfa035e8cddb47708d481da2e2f712a0/report.json
```

新参数只选择旧报告未通过项和本轮必要依赖；不会导入旧 passed 作为当前会话证明，不改写旧报告。必要的身份/门户/Learn 等依赖仍要在新进程证明，无关的新闻、图书馆、校园卡读取不会再次全量执行。空的失败集不会错误展开为全量重测；模式沿用旧报告，冲突选项在登录前拒绝。

请只在自己的交互终端输入账号、密码和验证码，不发送到聊天。在确认是可信私人设备后同意设备信任；服务器实际确认登记才显示成功。

## 审计文件

### 本次实际完成的验证

修复前新增的四个复现用例全部失败；修复后首次运行 19 项新增用例，18 项通过，1 项发现外层重复路由字段的边界问题。补齐该边界并新增用例后，最终只执行剩余失败用例和新用例，两项均通过。**本次共新增 20 项专项回归，现均为 passed；台账累计 448 项 passed、0 failed。**累计数字包含保留的 428 项历史记录，不表示本次重跑了全部 448 项。

实际执行 `./backend-check.command --build-only`、针对指定旧报告的 `--plan --retry-failed` 及 `--help` 均成功，完整验证进程退出码为 0。复验计划为 18 项，包含必要的新会话依赖，排除无关已通过服务。Rust 构建仍有未使用代码等警告，未宣称零警告。

对原 `report.md` 和 `report.json` 的 SHA-256 检查一致；未改写历史结果。计划/构建没有创建真实终端设备目录、没有触发身份登录或校园请求，也没有重新打包或启动 App。

`.local/backend-repair-20260919-trust/` 保存修改前源码备份与 SHA-256、修复前四个失败用例的 baseline.log、首次 18/19 结果的 verification.log、后续精确回归 verification-final.log、参考 Oracle、终端构建与复验计划、最终源码差异。中间失败保留，不冒充通过证据。

最终测试和构建汇总以同目录的 `verification-summary.json` 为准。已通过旧回归的记录保持不可变，只运行本次新增或仍失败的用例；没有执行整套旧用例，也没有重新打包或启动 macOS App。
