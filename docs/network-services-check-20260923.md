# 网络自助与校园网定向检查（2026-09-23）

> 迁移说明（2026-10-02）：本篇仅保留历史检查与修复记录；其命令不是当前指引或当前服务证明，THYou 的 `.local` 报告和日志未迁移。本次用户范围明确排除网络自助 / SelfService，严禁把本文历史的网络自助命令加入本轮验收。其他当前验收规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

用户报告网络自助在账号密码/验证码提交后失败，当前在校内网络，希望自行输入凭证做 backend check。本轮只处理网络服务检查和 Rust 协议边界，保留工作区此前的其他修改。

## 真实复现

已运行一次用户手工输入的定向验收，报告为 `.local/backend-check/run-20260923T071319Z-6ab9c33305e646418f214aeea5618ea1/report.json`。一个进程、一个 Rust Runtime，结果为 3 通过、2 失败、3 依赖阻塞，共 24 次请求：

| 项目 | 本次结果 |
| --- | --- |
| Identity、共享门户 | 通过 |
| 网络自助登录 | `usereg_validation_content_type`；验证码图片及表单获取成功，校验 POST 返回 HTTP 200，响应头不符合旧的 JSON MIME 要求，未提交最终登录 |
| 网络自助账号、余额、设备 | 登录依赖失败，零业务请求，不作空成功 |
| 校园网请求出口 | `tunet_request_origin_online`，接口明确返回在线 |
| 校园网本机 IPv4 | `tunet_address_mismatch`，未证明本机在线或离线 |

只读取了 App 和此次 CLI 的脱敏日志，没有取得或保存账号、密码、验证码、Cookie、ticket、CSRF 和响应正文。路由诊断只记录分类，发现系统路由经过隧道并取得代理保留地址；没有修改 TUN/VPN、代理配置或校园网连接。用户选择保留 TUN/VPN，后续自行手工测试。

## 修复及新增覆盖

- `--network-only` 明确选择 USEREG 登录/账号/余额/设备、TUNet 出口/本机 IPv4 两种状态及必要 Identity/门户依赖，总计八项，不触发其他业务。
- 默认交互计划及显式选中的 USEREG 会询问独立网络账号、密码和图片验证码，不再因缺少 `--include-usereg` 静默不执行。`--skip-usereg` 明确保留未验证；环境变量模式不触发图片交互。`--include-usereg` 仍用于补入旧报告未选择的项目。
- USEREG App 登录入口先经过共享门户 bootstrap；已证明门户直接复用，已失败链使用原有去重边界。CLI 也明确依赖门户，不在多个读项中重复认证。
- 增加固定的 USEREG 分阶段原因码，区分 HTTP、图片/元数据、校验 Content-Type/JSON/布尔 success、最终登录、账号证明和业务布局。服务名称含“网络”不再把这些解析失败统归为网络故障。
- 对照参考 `network.ts` 中 `response.json()` 的校验语义，允许精确校验端点返回 `text/html` / `text/plain` 标记的 JSON。仍要求同源、同服务路径、成功 HTTP、有界正文、合法 JSON 和布尔 `success`；HTML 页面、其他路径、缺失或字符串型 success、过大正文仍失败。`success:true` 本身不证明登录，后续仍需绑定同一页面/验证码/密文并核对最终服务账号。
- 新增本机 IPv4 只读状态检查，严格拒绝其他地址和未知响应；与出口检查使用同一个 Runtime 的 transport，不自动 challenge、登录、退出、轮询或改网络设置。TUN/VPN 下的本机地址识别局限仍明确保留，不能因为出口在线就把本机项改成通过。

## 本地验证与交付边界

通过 `python3 tools/backend_regression.py --case ...` 执行新增/失败项。新增 Rust 回归覆盖计划依赖、两种网络环境、地址证明/失败不重放、共享 transport、失败项选择、门户失败去重、脱敏分类、非标准 MIME JSON 兼容、非法正文/路径拒绝，以及一个 Runtime 内的登录后账号/余额/设备完整读取。

旧 MIME 限制先由新 fixture 复现失败，再修复后通过。真实报告记录的是修复前的失败，不能用本地通过覆盖它，也不能宣称最终登录及三种业务读取已有修复后线上证明。历史已通过测试及此次已通过的真实业务不重跑。最终构建与新增回归计数见 `.local/network-services-20260923/verification.json`。

当前进程已经退出，内存会话不可复用；后续由用户在自己的终端手动执行，凭证只输入本机，失败不会自动重登或重发验证码。

## 手工命令

当前推荐仅复验 12:22 这轮未通过项及必要的新会话依赖：

```bash
cd /Volumes/Rc20/Projects/thyou
./backend-check.command --retry-failed .local/backend-check/run-20260923T122215Z-382c1720f5534f5bb70033af76a01625/report.json
```

通用网络专项入口（八项，第一次使用或明确需要新一轮时）：

```bash
./backend-check.command --network-only --plan
./backend-check.command --network-only
```

只检查网络自助时：

```bash
./backend-check.command --case usereg_account --case usereg_balance --case usereg_devices
```

只查看最近报告，不登录：

```bash
./backend-check.command --status
```

`--retry-failed` 从机器报告中排除已通过业务；新进程必要的认证依赖仍需重新证明，不使用旧报告作为会话。校园网连接/断开是改变连接状态的操作，不由这份只读检查自动执行。

## 07:24 手工复验后的修复

用户在保留 TUN/VPN 的校内网络上又运行了一次 `--network-only`。脱敏报告为 `.local/backend-check/run-20260923T072406Z-14ab8b3429e242478e4d36438e55e4ab/report.json`：Identity、WebVPN 和校园网请求出口通过；网络自助校验后的最终登录 POST 已发出，随后 302 跳转和 `/home` 读取未满足旧的首页全表证明，报 `usereg_session_unproven`，三项业务读取依赖阻塞；本机地址检查仍报 `tunet_address_mismatch`。报告不含网页正文，不能仅由这个原因码判断首页究竟缺了哪张表。用户浏览器能正常打开直接的 `/home`，属于另一个应用会话，不能当作这次 Rust 会话已登录的证明。

登录流程现在保留原有完整首页的证明路径；对于成功 HTML 登录跳转后的稀疏首页，用同一 Cookie jar 向精确 `/users` 路径发一次只读请求，核对页面账号与本次输入的独立网络账号完全一致后才建立会话。明确的登录表单、失败标记、跨来源/非白名单路径、账号不符与业务页面解析失败继续报错；最终登录 POST 不自动重放。网络自助设备、余额和账号各自验证自己需要的布局，不再要求无关表格和只供写操作使用的 CSRF 同时存在。参考依据为 `../thu_reference/thu-info-app/packages/thu-info-lib/src/lib/network.ts` 中分别读取 `/home` 与 `/users` 的实现。

本机 IPv4 现在只读枚举系统活动的 Wi-Fi/以太网接口，排除 `utun`、loopback、链路本地和 198.18/15 代理地址；没有唯一有效物理 IPv4 时明确保留未证明状态。选出的本机地址仍交给原有 TUNet `status(ip=...)` 严格核对返回的在线/离线地址，所有 HTTP 保持同一个 Runtime 的 `CampusHttpTransport` 节流；不改代理、VPN、路由，也不把出口在线视为本机在线。此前 UDP 按默认路由取源地址的方式会在全隧道下选到 `utun5`，正是这轮地址不符的直接原因。

新增定向本地回归先复现了稀疏首页被拒、单项读取被无关表格阻塞，修复后均通过；另验证了账号不符、明确登录表单不会绕过证明，活动隧道地址不会被选作物理 IPv4，多个物理地址也不会猜选。它们只使用 loopback fixture 和模拟网卡记录，不是新的真实账号通过记录。当前 Rust 进程已退出，线上结果仍须以上述命令由用户重新输入账号、密码和图片验证码确认。

最终新增 6 项 Rust 回归通过、0 失败；台账总数 914 包含历史通过记录，不能视为最终源码全量重测。`--retry-failed ... --plan` 只列出 07:24 的失败/阻塞项和新进程必要的 Identity、WebVPN 依赖，不重跑已通过的校园网出口项。终端 Rust 检查器及 macOS Debug App 构建、App 严格签名验证、Rust 格式和 `git diff --check` 通过。机器记录见 `.local/network-services-20260923/verification.json` 的 `second_live` 与 `followup_fix`；修复后真实账号结果仍待用户手工复验。

## 12:22 手工复验后的首页数据解析修复

用户保留 TUN/VPN 再次运行 `--network-only`，脱敏报告为 `.local/backend-check/run-20260923T122215Z-382c1720f5534f5bb70033af76a01625/report.json`：Identity、WebVPN、网络自助登录和账号绑定、校园网出口与本机物理 IPv4 均在本轮通过；余额和设备列表各自收到 HTTP 200 的 `/home` 响应后报 `usereg_balance_invalid` / `usereg_devices_invalid`。两次正文长度均为 24,744 字节。日志不保存 HTML 正文，所以不能从报告断言页面里某个字段的具体取值，也不能把修复后的本地 fixture 当作新的线上通过。

参考实现直接选择 `#w1-container table tbody tr` 与 `#w3-container table tbody tr`。原 Rust `element_body_by_id` 查找同类标签时会越过完整外层 `<div>`，因此无法找到嵌套在 Bootstrap 布局中的两个 widget。新 fixture 在外层连续包三层 `<div>` 后，设备和余额解析同时复现失败；改为逐个扫描开标签、只在命中目标 id 后匹配其闭标签，复现用例转为通过。脚本与注释里的伪造 widget 仍不会被当成真实数据，设备行、余额字段、来源/路径与会话的严格检查保持不变。

本轮最小复验计划已经由新构建的终端程序只读检查：仅列出新进程必要的 Identity、WebVPN 和 USEREG 登录依赖，以及失败的余额、设备两项；不重复此前本轮通过的账号绑定、校园网出口与本机状态。实际账号复验仍由用户在本机输入凭证和验证码，进程退出后不复用旧会话。

新增 2 项定向 Rust 回归通过、0 失败；本地台账累计 916 项包含历史通过记录，不代表最终源码全量重测。终端检查器、macOS Debug App 构建与严格签名检查通过，Rust 格式和补丁检查通过。脱敏机器记录见 `.local/network-services-20260923/verification.json` 的 `third_live` 与 `third_fix`。修复后的两项线上读取尚待用户按上面的最小命令验证。
