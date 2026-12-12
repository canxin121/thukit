# 2026-09-21 07:27:14Z 真实验收失败修复

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

## 本轮证据与范围

原始报告：`.local/backend-check/run-20260921T072714Z-24a18f27ecd342b2b714815063bebdc9/report.json`。

原始构建摘要：`1dbaf22722c4c8b6ca248683f0636dde341f2429504412439d32b5bb02848e75`；日志完整性 `true`。本轮记录 23 passed、3 failed、3 blocked、5 skipped。没有修改这份报告，也没有自动再次登录或重放原来通过的真实检查。

失败项：成绩 `registrar_grades`、图书馆开放时段 `library_day_segments`、校园卡服务建立 `campus_card_session`。图书馆座位、校园卡账户及流水是依赖阻塞，不能把它们当成三个额外独立错误。研究生考试尚未接入以及未选择 USEREG 属于原计划的明确跳过。

参考仓库只读：`/Volumes/Rc20/Projects/thu_reference/thu-info-app/packages/thu-info-lib/src`。

## 修复

### 成绩：区分原始 DOM 节点下标、表格列及成绩菜单证明

`lib/basics.ts` 的 `getReport` 使用 `utils/cheerio.ts` 的 `getCheerioText(element, index)`，下标针对含换行空白节点的 `element.children`。此前 Rust 先提取 td/th 后仍使用这些原始下标，导致六/七列真实结构被当成十二/十四列。

现在实际 td/th 列索引为：本科课程名/学分/成绩/绩点/学期 `1/2/3/4/5`，研究生 `1/2/4/5/6`；按固定列数与表头验证后采用。保留原宽表头布局的严格兼容分支，不通过猜测数字位置或忽略解析失败来拼出成绩。

报告的外层布局表不应遮住内部成绩表，已改为平衡嵌套表扫描；多个相互冲突的报告、未闭合表和不符合表头的内容仍失败。正常 WebVPN 注入脚本、脚本中的错误提示和课程名中的 SSO 不再被误判成认证失效。密码表单、明确登录页和可见权限失败仍按错误处理。

另外，参考的成绩菜单与课表菜单不是同一个 `yyfwid`：研究生成绩为 `E35232808C08C8C5F199F13BF6B7F5D0`，本科成绩为 `B7EF0ADF9406335AD7905B30CD7B49B1`。运行态现在先读取原报告，仅在明确登录/权限边界或未进入报告页时走一次对应成绩菜单的 INFO 漫游，再读同一个报告；不重放失败的 handoff、不因坏数字/坏表头/503 重登，也不切到未验证的 ALL_ZHJW 路径。

本次真实日志未保存成绩正文或原始表头，因此不能将其中某个解析分支宣称为该真实响应的唯一原因。新增固定诊断会明确区分表头、列数、数字、内容类型、权限及 handoff 错误，不再只归并成 `registrar_unavailable`，也不输出课程、成绩、HTML 或凭证。

实现：`rust/src/registrar_academic.rs`、`rust/src/registrar_client.rs`、`rust/src/api/runtime_registrar_auth.rs`、`rust/src/info_session.rs`。

### 图书馆：保留已验证的楼层和座位区域来源

参考 `lib/library.ts` 的目录链是：图书馆 -> 楼层 -> 指定日期的座位区域 -> `areadays/{section}`。原 CLI 虽已通过 adapter 取得实际区域，却只把选择保存到验收局部变量，没同步 Rust Runtime 的允许区域集合；后续公共时段读取被本地校验拒绝，所以日志请求数为 0。

现在目录发现由 Runtime 内部方法执行，并把实际返回的有效楼层/区域登记到同一 Runtime。仍拒绝未通过目录证明的任意编号；不会通过删除安全校验来绕过问题。发现过程有限制请求预算，并能越过没有可用座位区的楼层。时段样本只选择今天尚未关闭的窗口，座位起始时间与参考一致，不早于当前校园时间。

实现：`rust/src/api/runtime.rs`、`rust/src/api/cli_validation.rs`。

### 校园卡：允许已有 Cookie 续接，密码仅在用户确认的当前表单边界使用

参考 `lib/card.ts` 的有效性探测返回拒绝后会进入校园卡专属的 Identity 目标。此前 Rust 把“能否尝试该目标的 Cookie/可信续接”与“是否保存密码”混在一起。CLI 刚登录后会删除内存主密码，且不保存凭证，因此只做一次 `getUserInfoFromToken` 就返回失败。

现在探测明确拒绝后，可以尝试一次现有 Cookie 的目标 SSO；网络故障、账户错配、未知响应不会自动触发该登录链。

若当前校园卡目标页真的要求密码，非持久化的交互终端 Runtime 暂存的只有当前账号、公钥、目标来源和短时效边界，随后由终端询问用户是否为这次目标认证输入一次密码。默认拒绝，留空可取消；该输入不写文件、不放入 DTO、不作为主密码长期保存，不重新登录主身份。提交前消费边界并校验账号/来源/时效；过期或换账号的边界不能提交，未知结果不能自动再次提交。目标需要验证码时沿用真实挑战的显式交互，不自动发送。

这一步使用已取得的目标页公钥，不因为重新询问密码就重取目标表单或重新执行整个探测链。

实现：`rust/src/api/runtime_card_auth.rs`、`rust/src/api/runtime.rs`、`rust/src/api/cli_validation.rs`。

## 验证与结果文件

先用三个新增 fixture 在未改生产实现上复现失败；修复后的第一批 13 项定向回归已通过。另有 WebVPN/嵌套表、模糊表拒绝、HTTP 包装及过期/异账号密码边界的新增回归。最终结果以 `.local/backend-fix-run072714/verification-summary.json` 为准，不将未执行或正在编译的用例计为通过。

所有新测试使用合成账号、页面和 loopback HTTP，沿用 `tools/backend_regression.py` 的每项隔离与跳过历史通过策略。本次不运行全部历史通过测试，不改变真实报告的状态。

源代码备份和本次变更记录：`.local/backend-fix-run072714/`。真实报告摘要与校验值：`source-report-summary.json`。构建结果及前后源码摘要：`build-validation.json`。最终 App 保持原路径，但不替用户启动或终止当前实例。

## 用户复验

```bash
cd /Volumes/Rc20/Projects/thyou
REPORT="$PWD/.local/backend-check/run-20260921T072714Z-24a18f27ecd342b2b714815063bebdc9/report.json"

# 只看修复后复验计划，不登录
./backend-check.command --plan --retry-failed "$REPORT"

# 用户确认后，在自己的终端登录，仅复验未通过项及必要依赖
./backend-check.command --retry-failed "$REPORT"
```

该计划有 13 项：Identity、门户、学堂会话、教务会话、成绩、INFO 会话、图书馆会话、目录、时段、座位、校园卡会话、账户、流水。其余已通过的公告、新闻正文、教室、电费、网络状态等不在复验中。因原终端进程已结束，必要认证依赖需要在新的 Runtime 中重新证明，这不代表沿用或伪造旧会话。

没有新增网络自助登录，不复验明确未接入的研究生考试。校园卡若弹出额外一次密码确认，是当前目标页真实要求，不是程序保存或重放了第一次输入的密码。


## 最终交付验证

新增 17 项定向回归分批全部通过，其中 3 项先在修复前复现失败。最终终端程序构建、原报告的 13 项复验计划、macOS Debug 构建及应用 deep/strict 签名检查均通过；构建前后源码摘要一致，原报告校验值不变。完整全目标静态检查因并行编译资源竞争被中止，没有将其中断计为通过；随后采用单编译任务完成实际交付程序构建。

最终机器摘要：`.local/backend-fix-run072714/completion-summary.json`。本轮没有进行真实账号复验，也没有启动或重启用户的 App。新的终端验收会读取当前源码构建；已有运行中的 App 需要正常退出并打开新构建才会使用这些 Rust 改动。
