# 登录后数据不可用：Rust 后端修复记录

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

> 注：文档前半部分保留 2026-09-13 的历史诊断结论；关于缓存优先、启动恢复和账号恢复元数据的当前行为，以文末 2026-09-20 增量记录为准。

本轮修复只改 Rust 后端、局部回归工具与本文档，不修改 Flutter 页面、Dart repository 或生成的桥接文件。修复源码位于 `/Volumes/Rc20/Projects/thyou`。

## 本轮完成结果

18 个命名为 `backend_repair_` 的后端回归全部通过，失败数为 0。最初三个失败复现用例在修复后通过，其余为本轮新增或变更契约的测试；未执行历史全量测试套件。每个用例的成功记录、尝试次数和源码摘要以 `.local/backend-regression/results.json` 为准。

仅原生 `thyou_core` CocoaPods target 的普通构建成功，新的 Rust framework 已替换到 `build/macos/Build/Products/Debug/thyou.app`。替换前已核对原有非 Rust 导出符号仍存在；替换后应用通过深层、严格签名校验。Flutter `App.framework` 和 `thyou.debug.dylib` 与替换前逐字节一致，Dart 源码和生成的桥接文件摘要均未变化。

本轮未重启应用、未重新登录、未进行真实校园业务请求，因此不能把上述回归与构建结果表述为所有线上功能恢复。先前登录会话未持久化的问题仍未实现。

`rust_builder/cargokit/build_pod.sh` 中无条件打印整个环境变量的 `env` 命令已移除；本轮构建日志中的环境变量行也已清理。此修改不改变业务逻辑，避免该脚本将测试凭证等环境变量写入日志。

## 已复现的问题

新增三个本地回归用例，在修复前均失败：网络学堂读取连接失败后丢失已认证会话；教务成绩读取连接失败后丢失教务会话；网络学堂独立会话可用时，概览仍因没有教务会话被判为不可用。旧版本的复现输出保存在 `.local/backend-repair-20260913/baseline-tests.log`。

这些是已通过本地用例复现的后端缺陷，不足以证明它们是某一次真实账号所有页面报错的唯一原因。真实服务的部署路径、账号权限和登录后返回内容仍需使用有效会话逐项验证。

## 修改范围

### 会话失效与普通读取失败分离

`error.rs` 增加带服务标识的 `ServiceError::SessionExpired`。`campus_live.rs` 保留 Learn、公告、Registrar 适配器明确的认证失效分类；网络、解析和业务错误不会被自动解释为 Cookie 失效。

`api/runtime.rs` 的课程、公告、成绩、考试、INFO 新闻、图书馆和校园卡读取失败会正常返回错误，但不再无条件清除已经证明的服务会话。明确登录失效仍会清理对应服务；校园卡账号不匹配仍清理卡会话。Identity 到下游服务的绑定增加 Identity 有效期检查。未经过服务证明的读取仍被拒绝。

### 概览按独立服务提供部分数据

网络学堂和教务至少有一个服务可用时，Rust 可返回带 `section_errors` 的真实部分概览。缺少教务证明时不向教务发课表请求，课表分区保留错误；缺少网络学堂证明时不向网络学堂发课程或作业请求。不会用 demo、猜测数据或假空列表掩盖错误。

已有完整概览继续复用原 resolver；部分概览沿用相同账号隔离的缓存边界。课程和课表均失败的结果仍按已有 facade 规则处理。服务目录中需要完整课表证明的能力没有因为部分概览可用而被放宽。

### Rust 请求入口统一限流

`request_gate.rs` 在同一进程内共享请求节流状态。真实网络请求的发起间隔至少 2 秒；独立适配器、克隆 transport 和重定向逐跳都经过同一入口。单次发起锁持有到响应头返回，不宣称对所有响应体下载提供全程互斥。精确 loopback 地址仅供本地 fixture 使用，不等待真实网络节流间隔。

`THYOU_REQUEST_INTERVAL_MS` 可将间隔调高，在 2000–60000 毫秒范围内生效；它不能将默认保护降到 2 秒以下。

429 的 `Retry-After` 支持秒数及 HTTP 日期；缺少有效值时默认冷却 60 秒。503 带有效 `Retry-After` 时同样推迟后续发起。限流响应本身不会被自动重放。不同进程不共享该内存闸门，因此真实账号测试只能由一个进程串行执行。

reqwest 自动重试被禁用；Identity continuation 的额外自动重试被取消。重定向仍遵守原有来源限制，逐跳读取同一个 Cookie jar，跨来源凭证转发被拒绝。原有教务 HTTPS 到 HTTP 的特定允许路径仍保留，降级时不转发显式 Authorization、Proxy-Authorization 和 Referer。

## 回归执行与去重

```bash
cd /Volumes/Rc20/Projects/thyou
python3 tools/backend_regression.py
python3 tools/backend_regression.py --status
```

本工具只选择命名包含 `::backend_repair_` 的 Rust 单元测试，不执行整个历史测试套件。先离线编译，再逐个执行新增或先前失败的用例。每个用例均使用本地 fixture，不读取真实账号数据。一次通过的用例持久记为 `passed`，后续运行直接跳过；变更已有通过用例的契约时，应使用新的、描述变更契约的用例名称，不偷偷清空旧结果。

结果位于 `.local/backend-regression/results.json`，包括状态、尝试次数、验证时源码摘要和日志文件名。构建失败不记为测试通过；没有实际执行任何用例也不记为通过；损坏的台账会停止执行而不是把已通过项当成新测试。`runner.lock` 防止两个回归进程同时运行。

该台账记录的是本轮本地后端回归，不是整个产品的全部历史通过记录，也不是线上业务功能通过记录。线上失败功能仍应建立独立记录，只进行只读、串行、按需请求；不要通过自动重新登录、反复发送验证码或遍历全部功能来验证一个局部修复。

## 真实登录会话与验证边界

本轮诊断时，先前已登录的应用进程不再可用；原后端未实现 Cookie 会话持久化，因此没有可供本轮复用的已保存登录凭证。本轮不读取浏览器密码、系统钥匙串中的无关凭证、旧临时文件里的账号信息，也不发起真实账号登录或校园业务请求。

当前修改不包含登录凭证持久化。后续会话保存需要在 Rust 中设计独立的安全存储和恢复验证，不能把认证标志或 fixture 状态伪造为真实登录，更不能把密码、Cookie、ticket、CSRF 或验证码写进测试报告、Git、Dart DTO。

### 2026-09-13 夜间：改用进程内真实会话验证

本机工具的敏感凭证保护不允许自动化助手创建或读取可复用的校园密码/Cookie 仓库，因此不再尝试让测试进程取得这些密钥材料。Debug macOS 构建改为在 Flutter 登录完成后的**同一个 Rust runtime** 中执行只读真实验证；密码、Cookie、ticket、CSRF 仍只留在已有 Rust 会话边界内。

验证开关是应用容器中的 `backend-live-validation.enabled` 空标记文件，不含任何凭证。结果写入同目录的 `backend-live-results.json`，只记录功能键、`passed`/`failed`、尝试次数、时间和 `network`/`session`/`response`/`unsupported`/`other` 分类，不保存用户名、课程、成绩、卡号、URL、响应正文或底层错误原文。

同一次登录内，每个基础服务 handoff 最多主动重试一次；若 Learn、Registrar、INFO 或校园卡会话建立失败，其余依赖该会话的检查直接记录同类失败，不重复认证。Library、教室和电费的 session 建立本身已经执行了对应的真实读取，因此成功后不立即重复同一个读请求。已持久记录为 `passed` 的功能在下一次登录中直接跳过。

当前自动验证覆盖：Identity 会话、网络学堂课程、网络学堂待办、教务课表、成绩、考试、INFO 新闻列表、图书馆区域树、教室楼栋、电费余额、校园卡账户和近 7 天交易。概览不额外重复请求，而是在课程、待办和课表三个真实输入均通过时记录 `overview_live_inputs=passed`；聚合逻辑继续由本地回归覆盖。USEREG 验证码流程、TUNet 独立登录以及需要从上一请求选取具体记录的公告详情/新闻详情/座位明细不自动触发，以避免额外登录、验证码或重复读取。

源码修改不等于现有 `.app` 已更新。只有完成新 Rust framework 构建、应用集成以及有效会话下的只读验证后，才能宣称对应线上功能恢复；本地回归通过不能替代该步骤。

## 可回溯材料

`.local/backend-repair-20260913/before/` 保存修改前 Rust 源码，`before-sha256.json` 同时保存后端与 Dart 文件的原始摘要，用于核对变更范围。`.local/` 已加入本机 `.git/info/exclude`，不作为项目源码提交。报告不包含账号、凭证或真实校园业务数据。

## 2026-09-19 后续定向复验

本节记录本轮修复后的新增验证，不覆盖前面的历史记录：

- 新增本地后端回归覆盖 INFO 失败 envelope 的固定结构码，以及嵌套 `.myTable` 不重复解析；回归台账当前失败数为 0。
- 电费历史解析改为只保留最外层同类 legacy 容器，再在多个独立容器之间执行原有冲突检查，避免 wrapper 和内层 table 被重复当成两张历史表。真实只读报告 `.local/backend-check/run-20260919T053251Z-d9a38b906d73456582392938478b3313/report.json` 中，`electricity_session` 和 `electricity_history` 均为 `passed`，历史记录样本数为 0 仍是有效的真实空结果，不代表伪造空列表。
- 教务真实只读报告 `.local/backend-check/run-20260919T053758Z-c2f4d4232cb34b49b624c44bfb466014/report.json` 中，统一认证、WebVPN、网络学堂通过；教务 handoff 仍为 `info_handoff_result_with_object`，只产生两个 INFO/WebVPN GET，没有发起教务日历请求。该固定码表示服务返回了失败结果和 `object` 外层，但没有可安全消费的非空 `object.roamingurl`；本轮没有尝试备用 selector、密码回退或验证码重发，因此教务课表/成绩/考试保持阻塞。
- 上述真实验证均为单进程串行、经过 `CampusHttpTransport` 的只读请求。密码、Cookie、ticket、CSRF、响应正文和业务记录没有写入报告；进程退出后会话不可复用。

### 2026-09-19 06:08 UTC：失败项定向复验与 INFO `msg` 契约

- `./backend-check.command --build-only` 已通过；构建阶段没有登录或发起真实请求。
- 新增本地回归 `backend_api_audit_tests::backend_repair_followup_info_result_msg_without_target_is_classified_as_message_failure`，仅验证 `result=error` 搭配 `msg` 且没有可消费目标时返回固定的 `ResultFailureWithMessage`，不会把消息正文写入错误或把响应当作成功。该用例新增通过，未重跑已通过的旧用例。
- 按上一份报告执行 `--retry-failed`，只复验未通过项及其必要依赖。新的脱敏报告为 `.local/backend-check/run-20260919T060807Z-ec53bc7b233447bda8b57de05f33e9ca/report.json`：统一认证、WebVPN、学堂均通过；教务仍失败于 `info_handoff_result_with_object`，仅发起 2 个教务 handoff 前置 GET，未发起课表、成绩或考试请求。
- 本次交互没有出现验证码发送或验证码输入提示；终端信任选项按用户确认执行。报告和日志仍未保存密码、Cookie、ticket、CSRF、URL 查询、响应正文或业务数据，进程退出后会话不可复用。
- 该固定失败码表明当前响应 envelope 含 `object` 形状但没有可安全消费的教务目标。响应正文未持久化，不能据此猜测 selector、目标地址或切换认证链；因此没有放宽 `result` 检查、猜测 URL、重放 handoff 或把教务失败标成通过。教务相关依赖继续保持 blocked，等待服务端返回可验证的 WebVPN 目标或新的明确证据。

### 2026-09-19 06:35 UTC：请求头对齐后的最新真实定向复验

- `./backend-check.command --build-only` 在当前 Rust 后端版本上通过；新增本地回归 `backend_api_audit_tests::backend_repair_followup_info_roaming_uses_reference_wire_headers` 通过，确认 INFO `onlineAppRedirect` 使用参考实现的 Chrome User-Agent、`application/x-www-form-urlencoded` Content-Type、GET 参数位置和共享 Cookie transport。
- 对上一份失败报告只执行未通过的教务项及必要依赖，脱敏报告为 `.local/backend-check/run-20260919T063539Z-b8df6b60e8534828a26c3e46a7be800c/report.json`。统一认证、WebVPN、网络学堂均通过；教务仍为 `info_handoff_result_with_object`，请求数为 4。
- 本次教务链路先完成 INFO Cookie bootstrap（HTTP 200），随后 `onlineAppRedirect` 返回失败 envelope；只读直接课表探测得到 HTTP 302 并最终落到登录页，未建立教务证明。因此没有登记 Registrar session，也没有请求成绩或考试数据；HTTP 200、失败 envelope、空对象和登录页均未被当作成功。
- 本次报告配置为本科 selector（`graduate: false`）。账号实际学段未从现有脱敏证据确认，不能在不经用户确认的情况下自动改试研究生 selector、重放一次性 handoff、回退密码认证或发送验证码。待确认学段后，只复验相应配置的教务失败项；若仍无非空、可验证的 WebVPN 目标，则继续记录服务端/权限/部署响应阻塞。

### 2026-09-19 06:56 UTC：研究生 selector 真实只读验收通过

- 用户确认该账号属于研究生后，执行 `./backend-check.command --graduate --case registrar_session`，仅复验教务失败项及其必要依赖；没有重复其他已通过的业务检查。
- 脱敏报告为 `.local/backend-check/run-20260919T065614Z-136e736dca2d4bd7a01a0d7288bfe1db/report.json`，`graduate: true`。统一认证、WebVPN、网络学堂和教务票据与课表证明均为 `passed/verified`，教务请求 5 次、attempts 为 1，整轮退出码为 0。
- 这次验证确认正确的研究生 selector 能返回可验证的教务 handoff，并完成课表 JSONP 证明；此前本科配置下的 `info_handoff_result_with_object` 不再出现。修复保持严格的失败 envelope 校验，没有放宽 `result:error`、猜测 ticket 或把登录页当作成功。
- 本次仍为单进程串行、只读请求；密码、验证码、Cookie、票据和业务正文没有写入报告。进程退出后内存会话不可复用，设备信任也不等于所有后续请求永久免验证码。

### 2026-09-19 07:38 UTC：默认路径自动确认研究生学段

- 在不使用 `--graduate` 的默认配置下，执行 `./backend-check.command --case registrar_session`。统一认证、WebVPN 门户、网络学堂和教务票据与课表证明均为 `passed/verified`，退出码为 0；本次教务证明记录为 1 次尝试、9 个请求。
- 报告中的 `graduate` 已由成功解析的学段课表 JSONP 写回为 `true`，不再把“本科优先尝试”误报成最终学段。程序只在明确的 INFO 业务失败 envelope 下尝试另一套 selector；网络、登录页、来源、CSRF 或解析错误不会进入 selector 回退路径，且一次登录最多尝试两套不同 selector。
- 本次没有出现验证码流程。报告为 [report.json](/Volumes/Rc20/Projects/thyou/.local/backend-check/run-20260919T073800Z-2a8f16dc586d4977a83922b36df16105/report.json)，仍标记 `session_reusable_after_exit: false`；未写入账号密码、Cookie、ticket、CSRF 或业务正文。

### 2026-09-19：按 Reference 学号规则前置判断学段

- 详细核对 `thu_reference/thu-info-app/packages/thu-info-lib/src/index.ts` 后确认，Reference 没有从 `getUserInfo()` 返回本科/研究生字段；它在登录校验学号为纯数字后，用 `userId[4]`（第 5 位）判断：`2` 或 `3` 为研究生，其余数字为本科生。课表 `schedule.ts` 和成绩 `basics.ts` 都在发起请求前直接调用 `helper.graduate()` 选择对应 selector/路由。
- Rust 现在在自动模式收到已认证 `UserIdentity` 后立即应用同一规则，再建立 Learn/Registrar 数据源。符合数字学号规则的用户第一次 INFO handoff 就使用正确学段 selector，不再先按 CLI/Flutter 偏好发送另一套 selector；学号非纯数字或长度不足时才保留既有的、仅针对明确业务失败的单次反向探测。学段规则只负责选路，Registrar 仍必须解析对应课表 JSONP 才能登记服务证明。
- 新增 `backend_repair` 回归覆盖第 5 位 `2/3`、其他数字、非法/过短学号，以及“第一次请求即使用正确 selector”。`python3 tools/backend_regression.py` 本轮新增 3 项通过、失败 0；相关 Registrar fixture 14/14 通过。纯规则对应实现位于 `rust/src/api/runtime_registrar_auth.rs`，调用点位于 `rust/src/api/runtime.rs`。

### 2026-09-19 07:59 UTC：当前规则的真实只读复验

- 使用当前源码、不带 `--graduate`，只执行 `./backend-check.command --case registrar_session`。统一认证、WebVPN 门户、网络学堂和教务票据与课表证明均为 `passed/verified`，退出码为 0；教务证明 5 次请求、1 次尝试。
- 脱敏报告为 [report.json](/Volumes/Rc20/Projects/thyou/.local/backend-check/run-20260919T075753Z-7e62fcaa5327455fa94c00dcd6d8f606/report.json)，其中 `graduate: true`。这与 Reference 的第 5 位为 `2` 规则一致，并证明实际教务 handoff 使用了正确的研究生路径；本次没有出现验证码提示，也没有请求新增设备信任登记。
- 本轮仍是单进程串行、只读业务验证；密码、Cookie、ticket、CSRF、响应正文和业务记录没有持久化，进程退出后会话不可复用。

### 2026-09-19：登录页学段选择与最终 bridge 验证

- 登录页只在用户名去除空白后非空时显示“学段”选择；Rust bridge 通过 `infer_academic_stage` 使用 Reference 的纯数字学号规则返回 `true`（研究生）、`false`（本科生）或 `null`（不能安全判断）。因此 `2026000000` 的默认值为研究生；非法、过短或非数字用户名不会被 Flutter 静默猜成本科生，而是要求手动选择。
- 用户输入的新学号会清除旧学段选择并重新推断；异步推断带有 generation 校验，旧学号的返回值不能覆盖新学号。用户手动选择后，该选择优先传入 Rust 登录，Rust 不会因 INFO handoff 失败偷偷切换另一学段；对应学段仍必须完成真实课表 JSONP 证明。
- 登录页最终选择通过 `CampusRuntime.login(..., graduate: bool?)` 传递，学段选择不写入持久化会话。Rust 规则、认证、HTTP、Cookie、selector 和服务证明仍由后端负责，Flutter 不复制学段判断规则。
- 官方 `flutter_rust_bridge_codegen generate` 已重新生成 bridge；过期的内部电费模块生成物已清理，`build/**` 已从 Dart analyzer 排除。没有手工编辑生成 bridge 文件。
- 当前验证：`python3 tools/backend_regression.py` 新增/失败项 3 项通过、失败 0；bridge 推断 Rust 测试通过；`./backend-check.command --build-only` 通过且未登录；`flutter analyze` 无问题；登录页与 controller 定向测试 12 项全部通过。以上本地验证不替代新的真实账号线上登录，本轮没有重复发起已通过的真实业务请求。

### 2026-09-20：缓存优先、懒建立服务与账号恢复上下文

本次增量修复针对启动恢复和 Flutter 读取边界：

- Flutter 的课表、成绩和考试入口不再先调用 `establishServiceSession`。Rust 先校验账号、学段、学期和缓存；新鲜缓存直接返回，实时读取没有缓存时才按需建立 Registrar，会话和请求仍统一经过 `CampusHttpTransport`。
- 恢复 Cookie 会话时只重新验证共享 WebVPN 门户，不再在应用启动阶段无条件建立 INFO、Learn 和 Registrar。下游服务由实际页面读取按需建立；陈旧缓存可以在没有下游服务证明时明确以 `source=cache,status=stale` 展示。
- 新增私有的 `campus-account-v1.json` 账号恢复元数据，仅包含账号、已证明学段、设备指纹摘要、最近成功登录时间和用户是否明确选择保存凭证。Cookie 快照过期后不会丢失缓存/THYou 私有凭证库的账号定位，但该元数据本身永远不作为服务认证证明；显式 logout 会一并清理。
- 初次认证完成后主动清除 Runtime 内存中的主密码。后续只有适配器明确进入密码登录页时，才在同一 Rust Runtime 内最多读取一次用户主动保存的 THYou 私有凭证；未选择保存凭证、普通网络/解析/业务失败和结果不明确的一次性 handoff 都不会触发密码提交或验证码重发。
- 新增两个 `session_persistence::tests::backend_repair_` 回归，验证账号元数据不含敏感字段且 Cookie 过期后仍保留至显式 logout；最后一次台账运行新增通过 0、失败 0、已通过项跳过 511，台账累计通过 512、失败 0。未重复教务真实通过项，也未重新登录真实账号。

本次本地验证已完成：`cargo fmt --all -- --check`、`cargo check --offline --locked --lib`、定向 Flutter 边界测试、`flutter analyze` 以及 `flutter build macos --debug --no-pub`。最新应用已从 `build/macos/Build/Products/Debug/thyou.app` 启动；真实账号线上结果仍以既有脱敏报告为准，进程退出后的内存会话不宣称可复用。

### 2026-09-20：自动续接闸门覆盖后续独立过期周期

- 修复 `CampusRuntime` 中自动续接结果按进程永久保留的问题。服务明确过期后，失败结果仍保留并共享给同一 Runtime 内的后续读取，避免短时间重复 handoff；只有服务重新建立并通过账号绑定的服务证明后，才清理该服务的 `automatic_refresh_attempted` 和结果，使同一服务之后再次独立过期时可以重新进行一次有界自动续接。
- Registrar 依赖 Learn 时改用 Learn 自身的有界续接入口，成功后不会遗留 Learn 的旧成功闸门。Classroom 和 Electricity 与 INFO 共用服务证明，显式手动建立这两个子服务时会同步清理 INFO 的自动续接状态。
- 原有“成功结果永久阻塞下一次过期”的回归契约已保留为历史台账记录；新增 `api::runtime::service_repair_tests::backend_repair_nonacademic_refresh_releases_success_for_later_expiry` 覆盖成功后释放状态、下一轮重新占用闸门以及进行中边界，未触及真实网络。
- 本轮只执行该新增/失败回归，台账为 `total=520, passed=520, failed=0`；没有重复已经通过的真实教务验证。`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib`、`./backend-check.command --build-only` 和 `flutter build macos --debug --no-pub` 均通过。最新 Debug 应用已重启运行；线上会话仍按“进程退出后不可复用”的边界处理。

### 2026-09-20：自动恢复状态边界与最新运行结果

- 新增 `api::runtime::followup_tests::backend_repair_status_exposes_only_matching_saved_recovery_context` 和 `api::runtime::followup_tests::backend_repair_logout_clears_saved_recovery_status_and_account_context` 两个 Rust 回归，分别确认只有当前账号与已明确保存的系统凭证匹配时才暴露自动续接状态，显式退出后会清除账号恢复上下文；两项均通过，未触发真实网络请求。
- 本地后端台账当前为 `total=522, passed=522, failed=0`。本次没有重复已经通过的教务真实验证，也没有输出或保存密码、Cookie、ticket、CSRF 或业务正文。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、Flutter 定向测试（70 项）、`flutter analyze` 和 `flutter build macos --debug --no-pub` 均通过。最新 Debug 应用已经从 `build/macos/Build/Products/Debug/thyou.app` 启动；应用内新的真实登录仍需由用户主动完成，进程退出后的内存会话不宣称可复用。

### 2026-09-20：网络学堂公告来源感知缓存与 Debug 启动

- 新增 Rust `load_learn_announcement_list` 来源感知接口。公告列表现在携带 `source/status/generated_at/error`，新鲜缓存不建立 Learn handoff；过期缓存只在实时会话不可用或实时读取失败时以 `cache/stale` 明确返回，网络、解析和业务失败不会变成实时空成功。
- 公告缓存按账号、学期、学段和真实课程 ID 隔离；课程 ID 必须来自已确认的 Learn 课程上下文。实时成功只持久化规范化公告元数据，正文 `content` 不写入普通缓存文件；缓存详情页明确提示需要建立 Learn 会话刷新正文，不再误报为“服务没有正文”。
- 新增 5 条本地 loopback 回归，覆盖新鲜公告缓存跳过 handoff、无 Learn 证明时的过期缓存、实时成功写入元数据、实时失败回退过期缓存以及账号/学期/学段/课程上下文漂移拒绝复用；5/5 通过。后端台账当前为 `total=527, passed=527, failed=0`。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib`、Learn 公告及运行时边界 Flutter 定向测试（23 项）、`flutter analyze` 均通过；`flutter build macos --debug --no-pub` 已完成，最新 Debug 应用已重启运行。没有重复已通过的真实教务认证链；当前进程内仍需用户主动登录，退出后不宣称内存会话可复用。

### 2026-09-20：过期 Identity 下的账号绑定缓存读取

- 新增 Rust `cache_user_for_read` 账号上下文边界：过期但仍保留用户的 Identity snapshot，或独立的 `ResumeAccountMetadata`，只能用于选择和校验账号哈希缓存，不能作为 Identity、服务会话、Cookie、CSRF 或网络请求证明；两者账号不一致时直接拒绝读取。处于交互登录/二次认证中的临时用户名不会单独解锁缓存。
- 课表读取现在先检查账号、学段、学期绑定的缓存；新鲜缓存不要求在线 Identity、不会读取 THYou 私有凭证库、不会建立 Registrar，也不会发出 HTTP。没有缓存时才进入在线 Identity 证明和按需 Registrar handoff；过期缓存且当前 Identity 不在线时明确返回 `source=cache,status=stale`。
- 同一缓存读取边界已应用到概览、Learn 课程/公告、Registrar 成绩/考试、INFO 新闻/详情、图书馆区域/时段、教室楼栋、电费历史和校园卡交易；实时余额、座位、插座、课堂矩阵等高变化数据仍保持实时读取，不伪造缓存成功。
- 新增 3 条本地回归，覆盖过期 Identity + 匹配账号元数据的新鲜/过期课表、账号上下文漂移 fail-closed；`python3 tools/backend_regression.py` 本轮 `newly passed=3, failed=0`，台账当前 `total=552, passed=552, failed=0`。没有重复真实账号认证链。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib`、`flutter_rust_bridge_codegen generate`、`flutter analyze`、`flutter build macos --debug --no-pub` 和 `./backend-check.command --build-only` 均通过。新 Debug 实例已启动，已有旧实例未被结束；真实账号线上结果仍按既有会话边界处理。

### 2026-09-20：服务目录广告缓存能力与读取前懒 handoff

- Rust `service_catalog` 现在会按账号绑定、学段、学期、查询参数和缓存格式校验可安全读取的缓存能力，覆盖网络学堂课程/课表、教务成绩/考试、INFO 新闻、图书馆区域、电费历史和校园卡交易。缓存能力显示为 `degraded`，只代表可以读取本地缓存，不代表已经建立 authenticated/live service proof。
- Flutter 服务工作区不再因为目录显示“需要建立服务会话”就预先调用 `establishServiceSession`。因此课表、课程、成绩、考试等入口能够先让 Rust reader 读取新鲜缓存；只有缓存缺失后，Rust 才按需建立对应服务会话并通过 `CampusHttpTransport` 发起真实读取。过期缓存也会以明确的 `source=cache,status=stale` 返回，不能把网络、解析或 handoff 失败伪装成成功的空结果。
- `CampusRuntime::service_catalog()` 使用 `cache_user_for_read()` 获取账号上下文。Identity 与 `ResumeAccountMetadata` 不一致、学段/学期不匹配或缓存绑定不完整时，服务目录不广告另一账号的缓存能力，也不发起网络请求，保持为需要建立服务会话的状态。
- 新增 `api::runtime::tests::backend_repair_service_catalog_exposes_cache_reads_without_handoff` 和 `api::runtime::tests::backend_repair_service_catalog_rejects_mismatched_cache_context` 两条本地回归；本轮台账最终为 `total=554, passed=554, failed=0`。本轮没有重复研究生教务真实认证链，既有研究生 selector、课表证明和学号第 5 位自动判断规则保持有效。
- 本地构建/检查继续通过：Rust 格式检查、离线锁定编译、Flutter 分析、Debug macOS 构建和 `./backend-check.command --build-only`。真实线上验证仍为 `blocked_no_persisted_authenticated_session`；本轮没有重新输出或使用密码、Cookie、ticket、CSRF。

### 2026-09-20：公告能力独立绑定与 INFO 搜索 cache-first

- 修正服务目录的 Learn 公告 capability：公告缓存不再复用课程缓存的证明。目录现在只有在发现经过账号、学段、学期、课程 ID、缓存 envelope 和过期窗口校验的公告缓存时，才广告 `read_announcements`；公告缓存单独存在时也可以被目录发现，课程缓存不存在不会误删或误读其他类型的缓存文件。
- 修正 `search_info_news` 的认证边界：先使用匹配的 Identity snapshot/恢复元数据读取搜索缓存；过期 Identity 下的新鲜缓存可以直接返回，有限过期缓存可以明确返回 `cache/stale`，只有缓存缺失才进入实时 Identity 边界。该路径不会把过期账号上下文当作网络授权，也不会自动发送验证码或重复一次性 handoff。
- 新增 4 条本地 `backend_repair` 回归，覆盖 INFO 搜索新鲜/过期缓存与过期 Identity、公告缓存独立于课程缓存仍可由读入口恢复、以及“仅有公告缓存时的服务目录广告”；本轮台账为 `total=558, passed=558, failed=0`。这些测试均为 loopback fixture，没有真实账号请求。
- `flutter_rust_bridge_codegen generate`、`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib`、`flutter analyze`、`./backend-check.command --build-only` 和 `flutter build macos --debug --no-pub` 均通过。最新 Debug 应用位于 `build/macos/Build/Products/Debug/thyou.app`。
- 最新脱敏 backend-check 报告中的统一认证、WebVPN、网络学堂和“教务票据与课表证明”均为 `passed/verified`；当前没有重新执行这条已通过的真实认证链，也没有声称进程退出后会话仍可复用。

### 2026-09-20：live-only 读取入口按服务证明执行有界自动续接

- 修复图书馆座位/插座、教室矩阵、电费余额/缴费记录和校园卡账户在“服务曾经建立、随后明确过期”时的读取边界：现在会分别复用已有的 Library、CampusCard 或共享 INFO 自动续接闸门；网络、解析、业务失败和首次未建立服务不会进入自动认证链。
- 教室和电费继续共享 INFO/WebVPN 证明，但重建子服务前先通过 INFO 的一次性闸门；二次读取仍明确区分“自动续接后仍过期”和普通业务读取失败，不把登录页或空对象当作成功。首次读取没有服务上下文时，仍返回明确的“会话未建立”提示。
- 新增 3 条本地合成回归：`backend_repair_live_only_readers_use_existing_expiry_gates`、`backend_repair_shared_info_child_read_uses_parent_expiry_gate` 和 `backend_repair_first_live_only_read_keeps_explicit_missing_session_error`，覆盖图书馆/校园卡目标闸门、教室/电费共享 INFO 闸门以及首次读取不触发续接；均未发起真实校园网请求。
- 本轮台账为 `passed=567, failed=0`。`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib`、`./backend-check.command --build-only`、`flutter analyze` 和 `flutter build macos --debug --no-pub` 均通过。已有 Debug 进程未被强制结束，也没有为同一账号再启动新的内存会话；真实教务票据与课表证明沿用既有 `passed/verified` 脱敏报告，本轮没有重复认证请求。

### 2026-09-20：有效 Identity 下的 stale 懒刷新与本轮运行

- 概览、完整学期课表和网络学堂公告的 Rust 读取边界已收紧：没有有效 Identity 证明时，经过账号/学段绑定和时间窗口校验的 stale 缓存可以直接以 source=cache,status=stale 返回；已有有效 Identity 时，读取会在 Rust 内对对应 Learn/Registrar 服务进行一次懒建立尝试，实时成功则更新缓存，handoff、网络或解析失败则保留明确的 stale 回退，不把失败 envelope 或空对象转换成成功。
- 手动选择学段时，Learn 的学期和课程缓存允许使用当前显式的账号+学段上下文写入/读取；Registrar 仍必须通过真实对应 selector 的课表 JSONP 才能把 stage_detected 设为已证明。自动学段规则、研究生/本科 selector 隔离和用户手动覆盖语义未放宽。
- 定向 Rust 回归串行通过：课表相关 8 项、公告缓存相关 3 项、部分概览 1 项均为 passed。python3 tools/backend_regression.py 本轮新增/失败项 3 passed, 0 failed；台账当前为 570/570 passed, 0 failed。
- cargo fmt --manifest-path rust/Cargo.toml --all -- --check、cargo check --offline --locked --manifest-path rust/Cargo.toml --lib、./backend-check.command --build-only、flutter analyze 和 flutter build macos --debug --no-pub 均通过；Debug 应用产物位于 build/macos/Build/Products/Debug/thyou.app。构建阶段未登录、未发起真实校园请求。
- 本轮没有重新使用真实账号、没有发送验证码或重复教务 handoff；线上验证状态继续为 blocked_no_persisted_authenticated_session。既有研究生教务 passed/verified 只作为历史脱敏记录，不冒充本轮线上验证。

### 2026-09-20：WebVPN 身份映射登录边界与教务真实复验

- 修复 INFO/WebVPN 资源首次返回 302 时的登录边界判断。当前 `CampusHttpTransport` 仍会在跨 WebVPN 映射处停住，避免把业务请求或凭证盲目转发到兄弟映射；INFO 资源解析器现在只把 WebVPN 根入口、登录入口以及 `portal_resume` 已有的身份映射登录表单/回调/check 路由归类为 `portal_resource_webvpn_login`，再进入已有的一次性门户续接流程。普通其他映射、503、外部来源和未知路由仍不会触发重登或重放。
- 新增本地回归 `info_session::tests::backend_repair_mapped_portal_webvpn_gateway_redirect_is_a_login_boundary`，覆盖 WebVPN 根、登录页和受限身份映射三种 Location；本次 `python3 tools/backend_regression.py` 仅新增执行 1 项，结果为 `572/572 passed, 0 failed`，历史通过项均跳过。
- 修复后的真实只读报告为 `.local/backend-check/run-20260920T042350Z-841f865446174ea384b25585d934d0cf/report.json`：`graduate: true`，统一认证、WebVPN 门户票据与业务证明、网络学堂会话与 CSRF、教务票据与课表证明均为 `passed/verified`；总请求 34 次，教务请求 5 次，进程退出后 `session_reusable_after_exit: false`。此前 `portal_resource_http` 阻塞的报告只保留为失败诊断，不冒充本次通过。
- 本次真实验收仍为单进程串行、只读并经过 Rust `CampusHttpTransport`；没有发送验证码或重放结果不明确的一次性请求，密码、Cookie、ticket、CSRF、URL 查询和业务正文没有写入报告或日志。

### 2026-09-20：恢复会话的当前设备与 live Identity 证明边界

- `CampusRuntime` 不再把持久化 Cookie snapshot 中携带的设备指纹当作当前设备指纹。持久化 runtime 现在从当前设备私有文件解析设备绑定；snapshot 和 `ResumeAccountMetadata` 必须同时与当前设备匹配，否则 fail closed。fixture-only runtime 仍保留测试用 fallback，不改变真实运行时的绑定规则。
- snapshot 与账号恢复 metadata 的账号不一致时，会清除 Cookie snapshot，但保留当前设备上已经验证过的 metadata，以便后续明确的私有凭证恢复使用；如果 metadata 来自其他设备或没有有效设备绑定，则 metadata 与共存 snapshot 都拒绝，不能让 snapshot 暴露另一个账号。
- `clear()` 会独立清理 session snapshot 和账号 metadata，即使其中一项删除失败也不会跳过另一项。`persist_resume_state` 只有在当前 Identity 已通过服务证明、且传入身份与 Identity registry 用户一致时才允许写入恢复状态。
- 恢复 Cookie 只代表可以继续显示受限的可恢复 shell 或读取账号绑定缓存，不代表当前 Identity 已经 live-proven。门户重新验证成功、账号匹配并完成 CSRF/身份证明之前，`service_session_is_proven(ServiceId::Identity)` 保持为 false；live handoff/read 不会把恢复 Cookie 直接当作认证证明，失败的门户恢复也不会刷新 snapshot 生命周期。
- 新增并通过以下 3 条本地回归：`backend_repair_restored_cookie_is_not_live_identity_proof_before_portal_revalidation`、`backend_repair_resume_account_mismatch_keeps_only_current_device_metadata`、`backend_repair_resume_snapshot_from_another_device_is_rejected_before_identity_restore`。回归台账当前为 `575/575 passed, 0 failed`；`--status` 显示线上验证状态为 `blocked_no_persisted_authenticated_session`。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --lib` 和 `./backend-check.command --build-only` 均通过。构建阶段没有登录、发送验证码或发起真实校园请求。本轮没有重复已通过的真实“教务票据与课表证明”链，也没有输出或持久化密码、Cookie、ticket、CSRF 或业务正文；进程退出后的内存会话仍不可复用。

### 2026-09-20：默认安全续接与过期账号的缓存工作台

- 对齐 Reference 的账号恢复行为：登录页现在默认勾选“允许自动续接（THYou 私有凭证库）”。主密码只由 Rust 写入应用私有的加密凭证文件，Flutter 不读取密码；用户仍可手动取消，取消会清理该账号的私有凭证记录。Rust 的恢复仍受账号匹配、设备绑定、实际凭证边界和每次过期周期的一次性闸门约束，不会把可信设备指纹当密码，也不会自动发送验证码或重放结果不明确的一次性请求。
- 私有凭证库独立于 Cookie/普通缓存目录中的 JSON 业务数据：`credentials/` 目录与凭证文件分别要求 owner-only `0700/0600` 权限，记录采用 Rust `ring` 的 ChaCha20-Poly1305 加密并以账号哈希命名，另有 owner-only 随机 vault key、原子临时文件提交和跨进程锁。记录同时绑定账号与当前设备指纹；损坏记录 fail closed 并清除，跨设备记录拒绝读取。该方案的安全边界是 THYou 应用私有目录，不能抵抗本机管理员、调试器或同时取得 vault key 与凭证文件的本地程序。
- 当 Cookie snapshot 已过期或不存在、但当前设备上的 `ResumeAccountMetadata` 仍通过校验时，Rust status 返回 `expired` 并保留脱敏账号名。这不是 authenticated/live proof：Identity、服务会话、CSRF 和网络请求仍然必须重新证明；它只让 Flutter 知道可以打开账号绑定的缓存工作台。显式 logout 仍会清理恢复元数据和缓存恢复上下文。
- Flutter 对 `expired + username` 进入明确的“缓存模式”工作台。概览、课表、课程、成绩、考试、公告、INFO、图书馆区域、电费历史和校园卡交易等入口继续由 Rust 校验并返回 `source=cache,status=ready/stale`；座位、插座、实时教室矩阵、当前余额和网络在线设备等 live-only 入口不会被上次结果伪装成实时成功。需要在线认证的操作会进入登录页而不是停留在不可操作的过期壳中。
- 新增 Rust `backend_repair_metadata_only_resume_is_expired_cache_shell_not_identity_proof` 和 `backend_repair_resume_account_mismatch_keeps_metadata_as_expired_cache_shell`，以及 Flutter 的默认续接和缓存模式 UI 定向覆盖。当前本地台账为 `577/577 passed, 0 failed`；`flutter test` 定向认证/概览/服务目录用例、`flutter analyze`、Rust 离线锁定编译和 `./backend-check.command --build-only` 均通过。
- 本轮没有重复最新已通过的真实“教务票据与课表证明”链，也没有启动真实账号认证。线上验证仍以既有脱敏报告为准，`live_account_validation` 仍是 `blocked_no_persisted_authenticated_session`；密码、Cookie、ticket、CSRF 和业务正文没有写入报告、普通文件、日志或 Flutter DTO。

### 2026-09-20：Debug App 启动兼容性与旧设备标识迁移

- 修复生产 `CampusRuntime` 对旧版本设备标识文件的兼容边界：私有应用数据目录内、内容为合法设备标识且权限恰为旧版本 `0644` 的普通文件，只在生产入口启动时原子收紧为 owner-only `0600`；严格校验入口仍拒绝不安全权限，符号链接、非普通文件、异常内容和其他权限不会被迁移。
- 持久化 Debug App 已重新构建并启动。启动前设备标识为 `0644`，启动后已验证为 `0600`，应用进程仍在运行；因此此前在真正登录前被泛化为“校园服务暂时不可用”的 Runtime 初始化阻断已经解除。
- 新增并通过 `backend_repair_sep20_app_device_marker_migration_preserves_strict_validation` 回归；本地 backend regression 台账为 `584/584 passed, 0 failed`。本次只验证启动兼容性，没有读取或持久化密码、Cookie、ticket、CSRF，也没有重复真实账号认证链。
- Flutter 仍通过统一认证错误分类向界面暴露设备元数据不可用等明确原因；本次 Debug 构建完成后由用户在已启动的应用内主动输入账号、密码并提交登录。`live_account_validation` 继续保持 `blocked_no_persisted_authenticated_session`，不把本地启动成功或历史线上报告当作当前线上登录成功。

### 2026-09-20：课表状态区域移除与非学术服务续接递归修复

- 按 UI 要求移除课表顶部蓝色“实时已确认/已验证缓存”状态区域；课表仍由 Rust 返回真实的来源与状态数据，Flutter 不用隐藏状态来伪装后端成功。`test/schedule/semester_schedule_page_test.dart` 的 5 项定向测试通过，并确认 stale cache 场景也不再渲染该区域。
- 修复 `CampusRuntime` 的 Library 过期续接调用环：将首次建立 INFO + Library 的逻辑抽为 `establish_info_and_library_fresh`，`refresh_nonacademic_service_after_expiry_inner(ServiceId::Library)` 不再回调 reader dispatcher，消除 async future 递归编译错误，同时保留 INFO/Library 共享的一次性续接闸门。
- `runtime_service_repair_tests` 的通用 runtime fixture 改用唯一临时缓存路径，避免应用默认缓存污染过期闸门断言；不读取、覆盖或删除用户的真实缓存。
- 直接受影响的 Rust 回归 9 项全部通过；`cargo check --offline --locked --manifest-path rust/Cargo.toml --tests` 通过。`python3 tools/backend_regression.py` 本轮新增执行 2 项、失败 0，台账为 `589/589 passed, 0 failed`；`live_account_validation` 仍为 `blocked_no_persisted_authenticated_session`。
- 本轮没有重新登录真实账号、发送验证码、重放一次性 handoff 或持久化密码、Cookie、ticket、CSRF 和业务正文。

### 2026-09-20：凭证恢复寿命、学段来源持久化与 Runtime 级回归补齐

- 已保存的私有凭证不再被账号恢复 metadata 的固定 365 天 TTL 截断。选择“允许自动续接”的账号，其 metadata 只在显式退出、明确撤销或明确无效凭证时失效；未保存凭证的普通账号缓存上下文仍有界保留。Cookie snapshot 仍保持独立的较短生命周期，并且过期后必须重新完成门户/账号证明。
- Rust 私有凭证记录和账号恢复 metadata 都保存手动学段选择的 provenance。自动恢复同时校验两份记录的账号、设备和学段；发现学段不一致时在密码提交前 fail closed，不猜测另一条 Registrar 路径。恢复仍使用 Reference 的学号规则作为默认路径，但已保存的用户覆盖不会被自动推断改回。
- 明确的 `InvalidCredentials` 才会清理私有凭证并同步撤销 metadata 的恢复定位；验证码、网络、解析、门户失败和结果不明确的一次性 handoff 继续保留已有凭证边界，避免把暂时性故障升级为不可逆的数据删除。
- 恢复 Cookie 通过当前门户账号/CSRF 证明后才会把 Identity 从 `restored_session` 提升为当前 Runtime 的 live proof；恢复前的 Cookie、账号 metadata 和缓存都不单独授权网络请求。新增 Runtime 级 loopback 回归覆盖门户证明提升、手动学段跨 Runtime 保留以及凭证/metadata 学段冲突在登录前拒绝。
- 本轮只新增执行上述本地 fixture 回归，backend regression 台账为 `600/600 passed, 0 failed`；台账范围仍是 `local_backend_fixtures_only`，不代表当前真实账号线上验证。没有重复已通过的真实教务认证链，没有发送验证码或重放一次性 handoff，也没有把密码、Cookie、ticket、CSRF 或业务正文写入报告、日志、台账或 Flutter DTO。

### 2026-09-20：概览会话过期分类、课程缓存上限与蓝色状态区域移除

- Learn 课程列表缓存的 fresh 窗口仍为 6 小时，但 stale fallback 新增 30 天硬上限。超过上限的课程缓存不会再作为旧数据返回，服务目录也不会广告 `read_courses`；29 天边界仍可明确以 `source=cache,status=stale` 回退。此前唯一失败的课程缓存回归是旧的英文错误文案断言，已改为稳定的公开错误契约并通过。
- `CampusOverviewSections` 在 Rust 内部保留 typed recovery hint。Learn/Registrar 适配器只有明确返回 `ServiceError::SessionExpired` 时才设置对应 hint；概览 Facade 将 hint 传回 Runtime 但不写入 Flutter DTO。Runtime 会先失效对应服务证明，再分别消费已有的一次性续接闸门；只重读实际恢复成功的服务，网络、解析、业务失败不会触发登录链，也不会把失败 envelope 转成空成功。
- 新增 loopback 回归覆盖：概览 Facade 不泄漏 typed expiry、Learn 401 与 503 的分类差异、两服务过期后的有界续接失败与 stale 概览回退、普通概览网络故障不打开续接闸门。当前本地台账为 `607/607 passed, 0 failed`，范围仍为 `local_backend_fixtures_only`。
- 继续确认成绩、考试、公告、课程、课表、电费流水和校园卡流水的合法空结果只在 parser 明确确认成功后才进入 ready/cache；失败 envelope、HTTP/网络/解析/业务失败仍保持错误或明确 stale 回退。没有新增真实业务请求。
- 按 UI 要求，概览与课表顶部的蓝色缓存/实时状态整块区域均已移除；Rust 仍保留真实 `source/status/error` 语义，Flutter 不用隐藏区域伪装后端结果。`test/overview_page_test.dart` 与 `test/schedule/semester_schedule_page_test.dart` 定向测试通过，`flutter analyze` 无问题。
- 本轮验证：`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --tests`、`./backend-check.command --build-only` 和 `flutter build macos --debug --no-pub` 均通过；当前 Debug 进程仍在运行。线上真实会话继续按进程边界处理，`live_account_validation=blocked_no_persisted_authenticated_session`，没有重新使用或输出密码、Cookie、ticket、CSRF，也没有重复已通过的“教务票据与课表证明”认证链。

### 2026-09-21：Cookie-first Identity 恢复证明复用与安全错误展示

- 新增 `backend_repair_cookie_first_identity_refresh_reuses_portal_proof_for_dependent_service` 请求级 loopback 回归：Identity 已过期时先用现有 Cookie 完成门户 CSRF/账号证明，依赖服务复用同一次 `CurrentRecoveryPortalProof::CookieRevalidated`，不再重复请求门户，也不读取私有凭证、不提交密码或验证码；该用例确认门户只收到一次 Cookie 校验和一次账号证明请求，且没有 Identity 主认证请求。
- Flutter 登录界面对 Rust 恢复链错误使用固定的安全映射，覆盖门户 Cookie/免密码续接、WebVPN 交互认证、会话过期、私有凭证不可用、恢复元数据/会话保存失败和“登录状态已恢复但门户续接未验证”等边界；未知错误不会把 URL、ticket、响应正文或其他底层敏感字段直接展示给用户。
- 概览与课表顶部蓝色缓存/实时状态整块区域继续保持移除；Rust 的 `source/status/error` 仅用于来源校验、stale 回退和明确错误，不因隐藏 UI 而把失败结果伪装成成功。课表周次选择和事件色块仍是正常交互/数据标识，未被删除。
- 本轮新增 Rust 请求级回归、Flutter 恢复错误展示定向测试均通过；backend regression 台账当前为 `620/620 passed, 0 failed`，范围为本地 loopback/fixture，`live_account_validation=blocked_no_persisted_authenticated_session`。
- 本轮未重新使用真实密码、未发送验证码、未重复真实 handoff；未把密码、Cookie、ticket、CSRF 或业务正文写入报告、日志、台账或 Flutter DTO。进程退出后的内存会话仍不可声称可复用。

### 2026-09-21：公告缓存目录扫描的私有权限与文件名边界

- 修复 `find_learn_announcement_cache` 的手动目录扫描：现在先要求候选项属于当前 cache base 生成的 `stem-<40 位小写 SHA-1>.<extension>` 文件名族，再复用 Rust 统一的 owner-only 缓存文件权限校验；目录中的普通 JSON、外部命名缓存、symlink、非普通文件和超限文件不会进入公告缓存候选。
- 保留旧版本缓存的兼容行为：合法但权限为 `0644` 的公告缓存会在读取前原子流程内收紧为 `0600`，不会因为权限迁移而丢失已验证的公告能力；账号、学段、学期、课程、schema、service 和时间窗口校验仍全部执行。
- 新增并通过 `backend_repair_service_catalog_announcement_scan_ignores_foreign_filename` 与 `backend_repair_service_catalog_announcement_scan_tightens_legacy_permissions`；`python3 tools/backend_regression.py` 只执行新增项，失败数为 0。当前台账为 `624/624 passed, 0 failed`，范围仍是本地 fixture，`live_account_validation=blocked_no_persisted_authenticated_session`。
- 本轮没有重新登录真实账号、读取或写入密码/Cookie/ticket/CSRF，也没有发起真实校园业务请求；既有缓存仍由 Rust 负责来源、账号绑定和 stale 回退，Flutter DTO 不变。

### 2026-09-21：通用 JSON 缓存的跨进程一致性

- 修复 `JsonFileCache` 只有原子 rename、没有读写锁的问题。现在同一路径的读取、写入、清理和损坏文件删除都经过 Rust owner-only sibling lock；锁文件本身拒绝 symlink/非普通文件并收紧为 `0600`，缓存目录继续要求 `0700`。
- 这样两个 Runtime 同时刷新同一账号/学期缓存时，读者不会在 rename 或损坏文件清理之间看到不一致状态，旧读者也不会在新写入完成后删除新文件；原子临时文件、大小上限、schema/service/账号绑定和 fail-closed 规则保持不变。
- 新增 `cache::tests::backend_repair_cache_lock_is_private_and_rejects_lock_symlinks` 与 `backend_repair_cache_reader_waits_for_writer_lock`，验证锁文件边界和读写串行；本轮只运行新增缓存锁回归，3 项通过（含既有受影响权限测试），未重复真实账号认证链。
- 本次没有读取、输出或持久化密码、Cookie、ticket、CSRF 或业务正文；线上真实账号状态仍不能由本地缓存回归推断。

- 公告目录扫描不再直接 `fs::read` 候选文件；新增的通用 envelope 探针在同一路径锁内读取，并且只负责权限、大小和 JSON envelope 形状，不会因为发现别的服务缓存而删除它。对应 `backend_repair_untyped_envelope_probe_keeps_foreign_cache_intact` 已通过。
- 本轮 `python3 tools/backend_regression.py` 只执行新增项，最终台账为 `627/627 passed, 0 failed`；`live_account_validation=blocked_no_persisted_authenticated_session` 仍表示没有可复用的已认证线上会话。

### 2026-09-21：课表按学期缓存扫描与 INFO 详情跨 Runtime 恢复

- 修复课表按学期缓存的文件族扫描边界。新路径在账号哈希后带有 `-semester-schedule` 后缀，旧扫描器只接受恰好 40 位哈希，导致重启后 fresh 课表缓存被误判为 miss，随后错误进入 Identity/Registrar handoff。现在扫描器先接受受限的哈希加后缀文件族，再对 envelope、账号、学段、学期、路径和 payload 做严格的 Rust 生成路径校验；不相关文件仍不会被读取或删除。
- 由于该文件族探针也被 Learn 公告目录扫描复用，公告读取另外增加了 `learn_announcement_cache_path(...)` 的精确路径比较；带课表后缀或其他服务 envelope 的文件即使内容形状相似，也不会被当作公告缓存。
- 课表回归 `backend_repair_schedule_cache_keeps_multiple_semesters_and_auto_index`、`backend_repair_schedule_fresh_cache_skips_registrar_handoff` 和 `backend_repair_schedule_fresh_cache_uses_expired_identity_context_without_private_credential_read` 均通过。课表定向组共 10 项通过，确认同一账号/学段可保留多个学期，`auto` 服从最近验证索引，fresh cache 不建立 Registrar，也不读取私有凭证。
- 新增 INFO 详情跨 Runtime 回归 `backend_repair_info_detail_fresh_cache_is_discovered_after_runtime_restart` 和 `backend_repair_info_detail_stale_cache_is_discovered_after_runtime_restart`：重启后没有 `info_news_links` 时，fresh detail cache 零 handoff、零网络直接返回；stale cache 只使用已验证的 `bound_link` 做一次 live 读取，loopback 失败后明确返回 `source=cache,status=stale`。账号、article id、link 和生成路径不匹配时仍 fail closed。
- 本轮 `python3 tools/backend_regression.py` 先运行 3 个新增项，结果为 `newly passed=3, failed=0, skipped already-passed=620`；随后为公告目录路径边界补充并运行 `backend_repair_service_catalog_announcement_scan_rejects_schedule_filename_suffix`，结果为 `newly passed=1, failed=0, skipped already-passed=623`。台账当前为 `631/631 passed, 0 failed`，范围仍是 `local_backend_fixtures_only`。`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --tests` 以及概览/课表 Flutter 定向测试（14 项）均通过。
- 概览与课表顶部蓝色缓存/实时状态整块区域继续保持移除；Flutter 测试明确确认课表不渲染 cache status banner，Rust 仍保留来源和 stale 语义用于边界校验。没有手工编辑生成 bridge 文件。
- 本轮没有重新使用真实账号、没有发送验证码或重放一次性 handoff；`live_account_validation=blocked_no_persisted_authenticated_session` 仍表示不存在可复用的已认证线上会话。没有把密码、Cookie、ticket、CSRF 或业务正文写入报告、日志、台账或 Flutter DTO。

### 2026-09-21：实时读取后的 Cookie snapshot 刷新与教室目录漂移保护

- 对齐 Reference 的 Cookie 生命周期：图书馆区域/时段、座位、插座，教室楼栋/周矩阵，电费余额/缴费历史，校园网状态，校园卡账户/流水以及 USEREG 账户/设备/余额等成功的实时读取现在都会通过 Rust 统一 transport 后刷新私有 Cookie snapshot。没有主 Identity 用户（例如独立的 TUNet/USEREG 账户）时只跳过主账号 snapshot 写入，不会把独立业务读取错误当成失败；网络、解析或业务失败也不会刷新快照。
- 教室楼栋缓存只保存展示名和周次，不保存服务器真实 `search_name`。实时矩阵请求前必须确认当前实时目录与已展示/缓存目录的数量、顺序、展示名和周次完全一致；目录漂移或缺少目录上下文会 fail closed，禁止用旧 index 访问新楼栋。匹配时仍只使用当前 live adapter 提供的真实搜索值。
- 新增并通过 `backend_repair_live_read_refreshes_cookie_snapshot_for_next_runtime`、`backend_repair_classroom_matrix_rejects_cached_directory_drift_before_dispatch` 和 `backend_repair_classroom_matrix_allows_matching_cached_directory`。修复了测试构造器的 crate 内可见性后，`python3 tools/backend_regression.py` 结果为 `newly passed=3, failed=0, skipped already-passed=624`；当前台账为 `634/634 passed, 0 failed`，范围仍是 `local_backend_fixtures_only`。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` 与 `cargo check --offline --locked --manifest-path rust/Cargo.toml --tests` 均通过。`live_account_validation` 仍为 `blocked_no_persisted_authenticated_session`；没有重新登录真实账号、发送验证码或重放一次性 handoff，也没有把密码、Cookie、ticket、CSRF 或业务正文写入报告、日志、台账或 Flutter DTO。

### 2026-09-21：transport 层 Cookie snapshot 及时刷新

- 对齐 Reference 的 Cookie 生命周期：`CampusHttpTransport` 在收到响应并由共享 Cookie jar 处理 `Set-Cookie` 后，立即对当前已完成 live Identity 证明的账号做 best-effort 私有 snapshot 刷新。普通请求、显式安全 redirect hop 以及 Identity 使用的 no-redirect `execute_once` 都经过同一个钩子；transport clone 共享同一 writer 状态，因此下游适配器不会回到业务成功回调之后才保存。
- writer 只由 Rust `persist_resume_state` 在账号/设备绑定的 Identity 证明后启用；恢复中的未证明 Cookie、显式 logout/新登录 reset、Identity 过期或失效都会停用。写入失败不会把已发出的业务请求改判为成功或失败，只产生固定的 `storage_io` 脱敏 telemetry，不记录 Cookie、URL、响应正文或账号凭证。
- 新增 loopback 回归 `api::runtime::session_reuse_tests::backend_repair_transport_refreshes_cookie_snapshot_before_business_parse_succeeds`：电费历史响应先设置新 Cookie，再返回故意无法确认的业务 HTML；业务入口保持失败，第二个 Runtime 的 transport probe 仍能看到 Cookie header，证明刷新发生在业务 parser 之前。首次目标架构 fixture 出现一次瞬时 loopback 网络失败后，仅按台账规则重跑该失败项并通过，没有重跑其他已通过项。
- 本轮台账最终为 `total=635, passed=635, failed=0`，范围仍是 `local_backend_fixtures_only`；`live_account_validation` 仍为 `blocked_no_persisted_authenticated_session`。未重新使用真实账号、未发送验证码或重放一次性认证请求，也没有把密码、Cookie、ticket、CSRF 或业务正文写入聊天、日志、Git、测试台账或 Flutter DTO。概览/课表顶部蓝色状态区域继续保持移除。
- 最终检查均通过：`python3 tools/backend_regression.py --status`、`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`、`cargo check --offline --locked --manifest-path rust/Cargo.toml --tests`、`./backend-check.command --build-only`、概览/课表定向 Flutter 测试（14 项）以及 `flutter build macos --debug --no-pub`；可运行产物为 `build/macos/Build/Products/Debug/thyou.app`。

### 2026-09-21：Cookie checkpoint 与恢复状态双文件提交边界

- 修复 `CampusHttpTransport` 的 response-level Cookie snapshot 刷新：刷新会继续保留当前 Runtime 传入的 `portal_bootstrap_completed` 导航 checkpoint。该字段仍只是非敏感历史元数据，不能作为当前 Identity、CSRF 或任何服务证明；恢复启动仍必须重新完成门户/账号证明。
- 登录成功后的加密 Cookie snapshot 与账号恢复 metadata 现在通过 Rust session-store 的同一 owner-only lock 提交。任一文件提交失败都会清除新会话 snapshot，并停用当前 transport 的 response-level writer，避免进程重启或后续响应留下半完成的恢复组合；账号、设备和学段绑定校验保持 fail closed。
- 已增加并通过 `transport::backend_repair_tests::backend_repair_cookie_snapshot_refresh_preserves_portal_checkpoint`、`session_persistence::tests::backend_repair_resume_state_clears_snapshot_when_metadata_commit_fails`、`session_persistence::tests::backend_repair_resume_state_commits_snapshot_and_metadata_together` 以及 `api::runtime::tests::backend_repair_completed_live_batch_resume_is_status_only`。当前 backend regression 台账为 `639/639 passed, 0 failed`，范围仍为 `local_backend_fixtures_only`。
- `resume_restored_session` 在同一 Runtime 的受控 Debug 后端验证批次已结束时只返回状态，不再把内部“暂停自动请求”错误抛给 Flutter runtime provider；普通业务自动读取仍继续被验证批次闸门阻断，显式登录才会清除该闸门。Flutter 登录、学段推断/手动覆盖、课表页面定向测试均通过，macOS Debug 构建成功。
- 本轮没有使用或输出真实密码、Cookie、ticket、CSRF 或业务正文，没有发送验证码或重放一次性 handoff；`live_account_validation=blocked_no_persisted_authenticated_session` 仍明确表示当前没有可复用的已认证线上会话。蓝色课表状态区域的移除继续保留，Rust 的来源/状态语义未被删除或伪装。

### 2026-09-21：移除课表蓝色周次面板

- 根据界面要求进一步移除课表下方整条浅蓝色“周次·快速切换”面板，而不是只隐藏其中的状态文字。课表标题区的上一周/下一周、“回到本周”和整周左右滑动继续保留，切换周次仍只使用已经加载的 Rust 课表数据，不会产生新的网络请求。
- 删除了该面板专用的周次卡片、滚动控制器和占用预览逻辑；Rust 返回的课表来源、状态、错误和事件颜色未被改动，课程事件的颜色仍是数据标识而非状态伪装。
- 更新并通过 `test/schedule/semester_schedule_page_test.dart` 5 项定向测试，新增断言确认 `schedule-week-strip` 与“快速切换”均不再渲染，且下一周箭头仍能在本地切换课程；重新生成的桌面/移动端预览已核对，macOS Debug 构建继续作为启动产物。

### 2026-09-21：概览缓存窗口与恢复存储错误可见性

- 收紧概览缓存的 stale 窗口：正好 7 天的已验证缓存仍可在有限离线窗口内使用，超过 7 天、时间戳在未来或无法解析的条目一律拒绝；失败不会被映射为空概览或实时成功。新增 `api::runtime::tests::backend_repair_overview_cache_stale_window_is_finite_and_rejects_future_entries` 覆盖边界。
- 恢复 metadata/snapshot 的本地锁或存储错误不再被静默降级为“没有登录”。Runtime 会保留安全的 status 错误，Flutter 可以显示明确的恢复失败并等待用户重试；不完整的双文件会话不会被继续使用。新增 `api::runtime::session_reuse_tests::backend_repair_resume_store_lock_error_is_visible_in_status` 覆盖该边界。
- 本轮通过 `python3 tools/backend_regression.py` 仅执行这 2 项新增 Rust 回归，失败数为 0；本地台账更新为 `641/641 passed, 0 failed`，范围仍为 `local_backend_fixtures_only`。`live_account_validation` 仍为 `blocked_no_persisted_authenticated_session`，不能据此声称当前真实账号线上验证通过。
- 本轮没有重新使用真实密码、发送验证码、重放一次性认证请求或写入密码、Cookie、ticket、CSRF 和业务正文；课表蓝色状态/周次面板的移除保持不变，Rust 的来源、状态和错误语义仍然保留。

### 2026-09-21：cache miss 接入统一 Identity 自动续接边界

- 修复一个会让“凭证明明已经保存、但新进程第一次读取没有缓存”仍直接提示未认证的缺口。此前 cache-first 入口在 cache miss 后调用 `ensure_identity_user_for_live_read` 时只检查当前 Identity 状态，没有进入已有的 Rust `try_restore_identity_for_cache_refresh` 闸门；启动阶段主动恢复可以成功，但首次 cache miss 不能触发同一恢复链。
- 现在所有经过 `ensure_identity_user_for_live_read` 的 live-read 入口，在尚未取得 Identity 证明时都会先尝试一次共享恢复边界：优先验证恢复 Cookie，只有明确进入登录边界才读取当前设备、当前账号和学段绑定的私有凭证；临时凭证库/存储错误释放本地重试闸门，网络、解析、账号不匹配和结果不明确不会变成密码重放权限。
- 新增 `api::runtime::session_reuse_tests::backend_repair_cache_miss_retries_transient_vault_failure_and_reuses_one_recovery`：第一次 cache miss 遇到临时凭证库错误时不发出认证请求，凭证库恢复后第二次读取只执行一次受控恢复，后续读取复用已证明 Identity，不重复 WebVPN、OAuth 或主登录请求。测试使用 loopback fixture，不含真实凭证。
- `python3 tools/backend_regression.py` 只执行该新增回归，结果为 `642/642 passed, 0 failed`；`cargo fmt --manifest-path rust/Cargo.toml --all -- --check` 通过。线上状态仍为 `live_account_validation=blocked_no_persisted_authenticated_session`，不能把本地 fixture 结果当作当前真实账号验证。
- 本轮没有重新使用真实账号、发送验证码、重放一次性 handoff 或输出/持久化密码、Cookie、ticket、CSRF 和业务正文。

### 2026-09-21：cache miss 恢复 Cookie 的门户失败边界

- 修复 cache-first live-read 在新 Runtime 中恢复门户时使用硬编码 INFO/WebVPN 地址的问题。门户恢复、INFO 适配器和当前 `WebVpnIdentityConfig` 现在共用经过校验的 WebVPN/Identity 来源；不会让恢复 Cookie 先在一个来源上探测、再在另一个来源上重放 handoff。
- 修复一次性门户恢复的凭证边界状态泄漏：前置响应曾被归类为登录边界后，如果 trusted-device/SSO 续接随后返回网络、503、限流、路由、解析、二次认证或未确认结果，Rust 会重新关闭私有凭证回退。只有当前结果明确呈现密码边界或明确的认证拒绝，才允许进入一次私有凭证边界；不会因旧标记把网络故障变成密码重放。
- 新增并通过 `backend_repair_cache_miss_does_not_reprobe_failed_restored_cookie`、`backend_repair_restored_login_boundary_followed_by_network_failure_does_not_read_private_vault`；同时更新恢复 loopback fixture，覆盖动态 WebVPN 登录 bootstrap 后的 CSRF/账号门户证明。`python3 tools/backend_regression.py` 本轮只执行新增/受影响项，结果为 `644/644 passed, 0 failed`；范围仍为 `local_backend_fixtures_only`。
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` 已通过。线上状态仍为 `live_account_validation=blocked_no_persisted_authenticated_session`，本地 fixture 不能替代当前真实账号验证；本轮没有重新登录、发送验证码或重放已通过的真实教务 handoff，也没有输出/持久化密码、Cookie、ticket、CSRF 或业务正文。

### 2026-09-21：移除课表标题区残留蓝色标签

- 按界面要求移除课表标题区残留的蓝色“学期课表”标签；学期标题、研究生/本科生信息、周次切换、刷新入口和课程事件色块保持不变。
- 该改动仅影响 Flutter 展示，不改变 Rust 返回的课表来源、状态、错误、缓存和事件数据，也没有把任何失败结果隐藏为成功。
- `test/schedule/semester_schedule_page_test.dart` 5 项定向测试和对应的 `flutter analyze` 均通过；桌面/移动端课表预览已重新生成并确认蓝色标签不再渲染。

### 2026-09-21：成绩、考试与网络学堂缓存的跨 Runtime 学期恢复

- 为 Registrar 增加账号/学段绑定的 `registrar-current-semester-v1` 当前学期指针。成绩或考试实时读取成功且缓存原子写入后才更新该指针；指针只提供本地学期上下文，不代表在线认证，业务缓存和 live service proof 仍分别校验。
- `semester=auto` 的成绩和考试读取现在按“显式学期 → Registrar 当前学期指针 → 严格校验的成绩/考试缓存扫描 → Learn 学期缓存 → Learn 课程缓存扫描”的顺序恢复。扫描只接受当前 cache base 生成的文件族、当前账号哈希、当前学段、合法学期、正确 schema/service、有效 payload 和有限 stale 时间窗。
- Learn 课程读取也支持在重启后从受限的课程缓存文件族恢复 `auto` 学期；不会因为缺失单独的 Learn 学期索引而误进入 Identity/Registrar handoff。所有目录扫描统一受 `MAX_ACCOUNT_CACHE_SCAN_CANDIDATES = 4096` 限制，避免异常膨胀的缓存目录造成无界扫描。
- 成绩缓存额外确认每门课程的 `course.semester` 与 envelope 学期一致，跨学期或漂移数据 fail closed；缓存账号、学段、学期、schema、service 和 payload 绑定规则不变。
- 新增并通过以下本地 loopback/fixture 回归：`api::runtime::tests::backend_repair_grades_auto_semester_discovers_report_without_learn_cache`、`api::runtime::tests::backend_repair_exams_auto_semester_discovers_report_without_learn_cache`、`api::runtime::tests::backend_repair_registrar_current_semester_pointer_is_account_stage_bound`、`api::runtime::tests::backend_repair_learn_auto_semester_discovers_course_cache_without_semester_cache`、`api::runtime::schedule_cache_tests::backend_repair_grades_cache_rejects_course_semester_drift`。结果均为 `PASS`。
- 当前 backend regression 台账为 `658/658 passed, 0 failed`，范围仍为 `local_backend_fixtures_only`；`live_account_validation=blocked_no_persisted_authenticated_session` 仍表示没有可复用的已认证线上会话，不能把本地通过记录当作真实账号线上验证。
- 本轮没有重新使用真实账号、发送验证码或重放一次性 handoff，也没有输出或持久化密码、Cookie、ticket、CSRF 和业务正文；Flutter 继续只显示 Rust 已确认的数据和错误语义。课表顶部蓝色状态区、蓝色周次面板及残留蓝色标题标签保持移除，课表事件颜色仍仅表示事件类型。

### 2026-09-21：凭证生命周期统一修复与专项入口

- 修复登录后保存凭证兜底不可达、多个读取重复或绕过续接闸门、恢复后再次过期的证明清理，以及电费预取余额错误清空服务证明。校园卡、电费目标认证纳入账号、设备和学段绑定的保存凭证边界；只有公钥但无密码表单的页面不能触发凭证读取或提交。
- 新增持久授权世代与撤销标记。显式退出先结束内存会话并撤销恢复资格，再清理文件；清理失败保留警告，旧 Runtime 的 Cookie 写回和重复退出不能复活或覆盖新登录。
- Flutter 业务操作发布 Rust 本地状态，处理过期回受限主界面、二次认证导航、账号切换和退出后的晚返回结果；不在前端复制认证或自动发送验证码。
- 新增 `./backend-check.command --lifecycle`，默认只运行新增或失败的离线 Rust/Flutter 项；`--status` 区分当前源码与历史通过，`--current` 仅用于显式的本地源码变更重验。
- 本轮分批新增 Rust 29、Flutter 14、工具 7 项契约通过（共 50 项，失败 0）。这不是整个历史套件在同一最终指纹下重跑，也不是当前真实账号线上验证。没有读取真实凭证、发送验证码或重复真实认证。
- 完整说明：`docs/credential-lifecycle-repair-20260921.md`；实际构建结果和源码指纹：`.local/credential-lifecycle-repair-20260921/release-validation.json`。本轮不重启用户正在运行的 App。

### 2026-09-21：真实验收 run-072714 的成绩、图书馆时段与校园卡修复

- 保留 `run-20260921T072714Z-24a18f27ecd342b2b714815063bebdc9` 原始报告：23 通过、3 失败、3 阻塞、5 跳过。本轮没有重登真实账号、复用已退出的内存会话或重跑原先通过的真实业务项。
- 对照本地 `thu_reference/thu-info-app/packages/thu-info-lib`，修复成绩的原始 DOM 子节点下标与实际 td/th 列号混用；补齐成绩菜单独立漫游、嵌套布局表及正常 WebVPN 注入脚本兼容；坏表头、无效数字、登录页与权限失败仍严格区分并返回固定脱敏原因。
- 图书馆真实发现的楼层/座位区域现在登记到 Runtime 的允许集合，时段读取不再被自己的目录校验拦截；保留未知编号拒绝、请求预算及当天时间窗口限制。
- 校园卡明确探测拒绝后允许使用现有 Cookie 的目标 SSO，不再依赖“已保存密码”这个不相关的前置条件。终端在当前目标密码表单边界可请用户确认并输入一次密码，不保存、不重登主身份、不重取已完成目标表单，也不自动重放未知结果。
- 新增 17 项本地定向回归分批通过，其中 3 项先在旧实现中复现失败；未重跑历史通过项。实际结果在 `.local/backend-fix-run072714/verification-summary.json`，最终构建/签名结果在同目录 `build-validation.json`。
- 说明与原报告的 13 项最小复验计划见 `docs/backend-check-run072714-repair-20260921.md`。真实服务器仍由用户在自己的新终端 Runtime 中复验，不能把本地通过当成当前账号线上通过。

### 2026-09-21：run-113847 的课程证据、验收隔离与成绩结构修复

- 原报告保持不变：26 通过、2 失败、1 阻塞、5 跳过。图书馆、校园卡等本轮真实通过项没有重复验收；没有重新登录或搜寻已退出进程的凭证。
- 终端工厂将稳定设备标识与本轮业务缓存/凭证根目录分离。每个 Runtime 使用新建私有工作目录，退出只清理自身目录，不读取上一轮业务缓存，也不因终端取消保存或退出去清理 App 的真实凭证。
- 课程验收明确读取 live 列表并保存账号、学期、学段和 Cookie jar 绑定的独立证据。公告或缓存展示不再清掉作业输入。只选作业的同 Runtime 调试复验也会取得一次当前课程证据；本批课程已失败时不重复探测。
- 成绩由有限语义表头绑定字段，受限展开 rowspan/colspan，支持前置标题、上下文列、多行表头及合法空记录/汇总。坏行、字段歧义、缺列、无效跨度不能被当作成功或静默丢弃；普通课程数据不得反过来补齐缺失表头。增加仅含结构计数/字段位图的脱敏诊断，不记录成绩正文。
- 本轮新增 33 项定向回归分批通过，其中 6 项先复现失败；未重跑历史已通过项。结果在 `.local/backend-fix-run113847/verification-summary.json`，源码备份及本轮独立补丁位于同目录。
- 原报告的最小真实复验计划为九项，命令及验证边界见 `docs/backend-check-run113847-repair-20260921.md`。实际交付构建结果以 `.local/backend-fix-run113847/build-validation.json` 为准；离线通过不能替代用户成绩页的真实复验。

### 2026-09-21：run-123904 学期字段与环境变量验收

- 原报告保持 28 通过、1 失败、5 跳过；成绩结构为八列、已识别字段位图 31，缺少学期角色。增加严格的学年学期/选课学期等标签及限定分隔符兼容，不猜位置、不把年份或日期冒充学期；固定 `header_term_kind` 诊断不输出原始表头和成绩。
- 按用户明确要求加入 `--credentials-env --yes`，通过 `THYOU_USERNAME` / `THYOU_PASSWORD` 运行一次授权验收。凭证从编译环境剥离，仅交给 Rust 的一次性输入包装，不写源码/报告；验证码不会因 `--yes` 自动发送。设备登记和校园卡目标密码另外显式授权。
- 本轮 16 项新检查通过：3 项 grade parser、4 项 Rust 环境策略、3 项 Python 环境剥离和 6 项可执行程序启动边界。完整构建结果以 `.local/backend-fix-run123904/final-build.json` 为准。
- 远程工具拒绝直接注入聊天凭证，且没有预设用户环境变量，本轮没有真正登录或发起成绩请求；不能把本地通过当成原真实失败已经消失。用户五项定向复验命令见 `docs/backend-check-run123904-env-repair-20260921.md`。

### 2026-09-22：run-055042 WebVPN 与 INFO 两段续接隔离

- 最新真实报告为 4 通过、2 失败、24 依赖阻塞、4 跳过。通过脱敏导航事件和本地三服务 fixture，复现 `portal_resume_trusted_unconfirmed`：WebVPN 动态应用的成功续接误占用了 INFO 固定应用的首次提交标记。
- Rust 仅在明确确认前段导航并到达干净 WebVPN 首页后开放 INFO 段；跨阶段保存已提交应用集合，禁止同一应用、路径别名及结果不明的提交重放。最终 CSRF/账号证明和认证互斥仍执行。新增 7 项回归分批通过，累计本地台账 839/839；已通过项未重复跑。
- 终端和 macOS Debug App 构建、App 严格签名、格式与补丁检查均通过。匿名 `tunet_status` 失败项单独复验仍在 1 次 GET 后超时，限流等待 0；当前 DNS 返回代理常用保留地址，网络路径尚待确认，未更改系统网络配置。
- 当前没有门户修复后的真实账号通过证据，没有重启正在运行的旧 App 或读取其凭证。完整说明和后续最小复验计划见 `docs/portal-boundary-repair-run055042-20260922.md`，精确构建指纹与验证状态见 `.local/portal-boundary-repair-run055042/verification.json`。目标尚未全部完成。

### 2026-09-22：用户确认校外普通网络，增加显式验收环境

- 新增 `--off-campus`：派发前将校园网出口项标为 `skipped/off_campus_not_applicable`，不发起请求、不宣称在线或离线；其余业务真实验收。默认模式保留原严格检查，已尝试或失败的结果不能通过修改环境改为跳过。
- JSON/Markdown 保存明确的环境与未验证说明；支持失败项复验，排除已跳过项，仅剩不适用项时在登录前退出 3。旧报告没有环境字段时保持 `unspecified`。新增 3 Rust + 3 实际二进制检查通过，累计本地 Rust 台账 842/842。
- 当前终端构建、格式和补丁检查通过；本轮无真实请求、无账号登录。门户修复仍待真实账号验证，不以校外模式冒充目标完成。使用说明与定向命令见 `docs/off-campus-validation-20260922.md`。

### 2026-09-22：当前源码的校外真实定向验收完成

- 用户确认校外普通网络后，使用 `./backend-check.command --off-campus --retry-failed .local/backend-check/run-20260922T055042Z-de4c6196383f43a091854cc45a643b5c/report.json` 完成一次授权的真实账号只读验收。结果为 25 通过、2 明确跳过、0 失败、0 依赖阻塞，退出码 0；25 项包括本次必要会话依赖，不是 25 个独立接口。
- 当前报告为 `.local/backend-check/run-20260922T062655Z-bfa3d6462c1b4c8f984724a94f533a57/report.json`，`logging_complete=true`；其构建指纹与当前 Rust 源码及构建记录一致，均为 `de94db4168a1f448736573978da4af4d08a8408ee58eaf452e8d684240b50071`。原失败报告保持不变，没有改写失败或借用历史通过填充本次结果。
- 门户、INFO 新闻/详情/搜索、学堂、成绩/课表、图书馆、教室、电费及概览输入本次通过。门户实际走本次 WebVPN Cookie 后一次 INFO `checkSingle` 的路径；WebVPN 与 INFO 双阶段各一次提交分支由修复前失败复现及 7 项新增本地回归直接覆盖，不声称本次线上覆盖该分支。
- `tunet_status` 为 `skipped/off_campus_not_applicable`，尝试 0、请求 0，不证明校园网在线或离线；`registrar_exams` 为 `skipped/graduate_exam_not_implemented`，请求 0。原报告已通过的校园卡业务未重复，可选 USEREG 未选择。裸命令默认仍检查校园网出口，本次成功只对应已声明的校外定向范围。
- 本次 68 次 HTTP 请求，总耗时 77.129 秒，输入/交互等待 27.803 秒，扣除后 49.326 秒；固定请求间隔和实际限流等待均为 0。入队上限/峰值 4，共享可变 Runtime 执行上限/峰值 1，普通 HTTP 等待响应头上限 4；保留认证独占、429/503 与 `Retry-After` 退避。没有把入队数当作 Runtime 并行度，也没有把首次数据检查点当作 Flutter 首屏时间。
- 本地 Rust 台账保持 842 通过、0 失败；性能专项 39 项 Rust、12 项 Python 有通过记录，收尾仅查看状态，未重跑已通过项。台账 `.cases` 仍为历史本地 fixture 记录；单独的 `live_account_evidence` 引用本次真实报告，将此前待验证状态更新为 `passed_selected_off_campus_cases`。
- 一个进程、一个共享 Runtime、一次主身份登录，没有自动发码、重复登录或重放未知认证结果，没有登记新可信设备或建立助手凭证仓库。终端现已退出，内存会话不可复用；没有重启旧 App 或宣称其装载了新 framework。完整验收及边界见 `docs/backend-check-off-campus-acceptance-20260922.md`，机器记录见 `.local/backend-check-off-campus-acceptance-20260922/verification.json`。

### 2026-09-22：研究生考试实现与“跳过即完成”判定修正

- 用户明确账号是研究生。对照 `../thu_reference/thu-info-app/packages/thu-info-lib` 的 `schedule.ts`、日历模型与 URL 常量，实现 Rust 当前完整学期的 `yjs_jxrl_all` 考试投影；不套用本科考试页、不按学段跳过、不猜课程标识和考场、不将请求或解析失败转为空成功。学期窗口有界分段，所有请求仍经过共享 `CampusHttpTransport`。
- 研究生考试缓存独立绑定账号/学段/学期/日历窗口，保留有限 stale 回退；课程分类缺失、来源学期不一致或无法无损表达的时间明确报错。Flutter 仅接入真实返回结果，缺地点显示“地点未提供”，空结果明确限定为当前学期教学日历没有考试条目。终端与 App 内考试验收均要求 `source=live,status=ready`，缓存不是本轮线上证明。没有手工改桥接生成物。
- 终端引入 `unverified`，校外 auth4、USEREG 未选择独立交互及缺少真实样本均不得计为通过；有未验证/旧跳过/依赖阻塞时退出 3，另有失败则退出 1。`--retry-failed` 保留旧 `skipped`；显式 `--include-usereg` 能补入旧部分报告未列出的 USEREG 项。报告新增 `omitted_cases`，明确区分历史通过未重跑和未选择，不借历史记录填充本次通过数。
- 本轮仅执行新增或失败项：新增 Rust 17、Flutter 5、实际二进制 Python 3 项分批通过。Rust 台账 859 passed / 0 failed 包含历史证据，不是最终源码全量重测；最终指纹下新执行 3 项，其余通过保留各自源码记录。定向静态分析、Rust 格式和补丁检查通过。
- 终端、macOS Debug App 构建及 App 严格签名校验通过。最终 Rust 源码指纹为 `9901e5eafc75a52e851a5ca8010ac1d4e20c201fc15e2e5981be1d37f490c44b`。没有重启既有 App；`thyou_core` 的 Swift Package Manager 迁移提示仍在，不影响本次 CocoaPods 构建。
- 原 run-062655 与 run-055042 报告哈希未变。台账旧 `live_account_evidence` 已明确标为历史；当前 `live_account_validation=pending_graduate_and_usereg_live_validation`，本轮没有新真实请求。缺少新版已登录 Runtime 和 USEREG 本机验证码交互时不搜寻凭证、不复用已退出进程的内存会话，也不宣布全部线上验证完成。
- 已对最终二进制做只读 `--plan`：仅含研究生考试、USEREG 四项、四项必要新会话依赖与校外未验证网络一项，共 10 项；此前通过的业务不重跑。详细实现、最小补验命令和线上边界见 `docs/graduate-exams-and-coverage-20260922.md`，脱敏机器记录见 `.local/graduate-exams-and-coverage-20260922/verification.json`。

### 2026-09-22：参考实现全面核对与验证码生命周期修复

- 用户澄清没有实际遇到验证码故障，希望全面检查。按 `../thu_reference` 的最新 THU Info、学堂 SDK 和 tunet-rust 核对当前 App 已开放范围；9 类服务、18 个工作区入口均有明确路由。没有将参考库额外的选退课、充值/挂失、预约等写功能算作 THYou 已实现。
- USEREG 改为参考中的刷新图片、再取当前登录表单顺序；Rust 待登录上下文绑定主身份、Cookie jar、服务状态及有限本地有效期。错误验证码消费旧图片，密码拒绝/过期要求重新输入，未知提交结果不能重放。补上明确的本地状态与取消入口，终端查看器/输入取消也清理临时图片和未完成凭证。
- Flutter 提取可测试的网络自助页面：密码交给后端后清空，图片变化清掉旧答案，刷新失败撤下旧图，显式重新输入/取消，防止同时打开多个竞争登录页。移除没有参考发送流程的可选网络自助短信字段；二次验证页面另有即时防重复锁、方法切换清码和 TOTP 不发码约束。业务/HTTP/认证继续在 Rust，桥接由生成器更新。
- Rust 图片边界加入 PNG/JPEG/GIF/WebP 头部、类型、体积及像素上限；Flutter 只验证实际可渲染性，不能显示时禁止提交。验证码刷新及 srun challenge/登录/退出这些可变 GET 纳入统一独占派发；普通读取仍最多 4 个响应头等待，不恢复固定休眠，不去除 Retry-After 退避。
- 统一认证主登录的图形验证码仍缺完整获取/续接协议；参考库也只识别后报错。本轮新增已知活动挑战检测，bootstrap 阶段遇到时不继续空验证码密码 POST、不自动重试，并释放临时主密码；没有把此防护宣称为已经支持图形验证码登录。用户未实际触发，不能推断该账号当前因它无法登录。
- 本轮仅新增/失败项分批执行：Rust 17、Flutter 17 项通过；累计 Rust 台账 876 passed / 0 failed，含历史证据，不是最终源码全量重跑。最终 Rust 指纹 `01f03cf7e350d8c51a229ef044a8f7519eb1f9b3907fb39c95265f7e8a7159fc` 下保留 1 项新增执行证据，其余新增项保留各自较早源码记录。静态分析、格式、补丁检查通过；终端与 macOS Debug 构建、App 严格签名校验通过，没有重启旧 App。
- 没有本轮真实登录或校园请求。旧 run-062655 报告哈希不变，仍仅是旧构建历史证据；当前研究生考试、USEREG 独立验证码及读取待新版同 Runtime 人工补验，校外 auth4 为未验证。最终二进制 `--plan` 仍仅选择原先 10 项最小范围，不重跑历史通过业务。详细对照、风险边界与补验命令见 `docs/reference-captcha-audit-20260922.md`；机器记录见 `.local/reference-captcha-audit-20260922/verification.json`。

### 2026-09-23：网上服务大厅「待我处理」接入修复

- 用户明确目标为 THU Info 的 THOS 待我处理。原入口接的是网络学堂作业，完整页又复用 5 条概览摘要；现由独立 Rust reader 读取大厅计数、待办全分页及需要本人操作的在办/退回事项，首页和完整页均使用 THOS 数据。
- 按 `../thu_reference/thu-info-app` 的 `thos-services.ts`、共享 roaming 和 THOS 页面核对 selector、固定 WebVPN 映射、JSON 请求、字段别名与合并规则。保留账号及 Cookie jar 绑定、目标业务证明、单次续接、逐跳路径检查、统一 transport 门禁和明确失败；网络/解析错误不返回空成功。桥接由生成器更新。
- 本轮新增 Rust 15、Flutter 8 项分批通过，只执行新增/失败项。累计 Rust 台账 893 passed / 0 failed 包含历史证据；最终源码 `ce28450d092745c4206eab50afc6f91dcec473a5f8a62359d1b3227d2cd7d3e6` 下新增执行 1 项，其余记录保留各自源码。定向静态分析、格式/补丁检查、macOS Debug 构建和严格签名校验通过。
- 当前唯一运行的 App 仍为修复前旧进程，没有重启或复制 Runtime；已有线上报告无 THOS 项。本次没有主动真实登录或校园验证请求，当前 THOS 线上验证明确阻塞于缺少已载入新构建的登录 Runtime，不能用历史通过替代。App 内只读验证已支持 `thos_pending`。详情见 `docs/thos-pending-repair-20260923.md`，机器记录见 `.local/thos-repair-20260923/verification.json`。


### 2026-09-23：网络自助与校园网检查补齐

- 新增 `--network-only` 八项定向入口；默认交互验收提示 USEREG 独立账号/密码/图片验证码，增加严格的本机 IPv4 状态项，与请求出口状态分开。网络自助入口和 CLI 均复用共享门户依赖，HTTP 仍由统一 transport 门禁控制。
- 一次真实手工验收复现 `usereg_validation_content_type`：校验 POST 收到 HTTP 200，但旧实现在非 JSON MIME 处拒绝；未发最终登录。参考响应 JSON 语义修复有界文本 MIME JSON 兼容，保留来源/路径、布尔 success、一次性提交与账号证明。新增固定脱敏原因码，避免把所有 USEREG 故障归为“network”。
- 真实报告 `run-20260923T071319Z-6ab9c33305e646418f214aeea5618ea1` 为 3 通过、2 失败、3 阻塞；出口在线，本机状态地址不符。路由分类显示 TUN/代理保留地址；用户保留 TUN/VPN 并选择自行手工复验，没有改网络配置或把地址不符改为通过。
- 新增 Rust 回归及 CLI 参数检查通过记录、最终构建见 `.local/network-services-20260923/verification.json`；修复后真实验收仍待用户执行，不重复此前已通过业务。完整说明、精确复验命令和真实/本地证据边界见 `docs/network-services-check-20260923.md`。

### 2026-09-23：第二轮网络自助与 TUN 状态修复

- 用户保留 TUN/VPN 再次手工验收：网络自助校验与最终 POST 已完成，旧代码因 `/home` 未满足同时具备 CSRF、设备表和余额表的过严证明而报 `usereg_session_unproven`；校园网出口在线，但按默认路由取得的 `utun` 地址造成本机状态 `tunet_address_mismatch`。这份报告是修复前的失败证据，进程退出后会话不可复用。
- Rust 现在允许在同一 Cookie jar 上以 `/users` 只读页面精确核对独立网络账号证明稀疏首页登录；各项 `/home` 业务读取分别严格解析自己的数据，缺表仍报错。明确登录表单、账号不符和未知路由不能成为成功；不重放最终 POST。
- 本机 IPv4 改为只读枚举活动物理网卡并排除 `utun`，仍由统一 transport 向 TUNet 查询该精确 IP 的在线/离线证明。多个候选不猜选，出口在线不冒充本机在线；没有关闭 VPN 或改网络设置。
- 新增 6 项本地回归通过、0 失败；终端与 macOS Debug 构建和签名检查通过。最终真实账号验收仍待用户使用 `--retry-failed` 手工输入凭证；精确命令和脱敏证据见 `docs/network-services-check-20260923.md` 及 `.local/network-services-20260923/verification.json`。

### 2026-09-23：第三轮网络自助首页数据解析修复

- 用户在保留 TUN/VPN 的校内网络手工复验，Identity、WebVPN、网络自助登录/账号绑定、校园网出口与本机物理 IPv4 全部通过；余额和设备列表各收到 HTTP 200 的 `/home` 后分别报 `usereg_balance_invalid`、`usereg_devices_invalid`。失败报告没有保存 HTML 正文，不能从中猜测具体字段。
- Rust 首页 widget 的 id 查找会跳过外层同名 `<div>` 内的嵌套节点。新增 fixture 用三层布局同时复现两项失败，修复后余额和设备解析通过；脚本/注释伪造节点不被接受。严格业务字段、路径、账号证明和统一 transport 不变。
- 新版 `--retry-failed` 计划只选择余额、设备和新进程的必要会话依赖，不重跑本轮已通过的账号与校园网项目。真实账号最终结果仍待用户再次手工复验；细节和命令见 `docs/network-services-check-20260923.md`。

### 2026-09-24：THOS 待我处理真实定向验收通过

- 用户提供的失败报告中，Identity、WebVPN、INFO 已通过，THOS 首次计数 POST 因 HTTP 302 被判为未允许地址。固定类别日志确认服务器跳向已知 WebVPN 身份认证映射中的动态登录表单；Rust 只将严格形态的表单路径识别为目标会话失效，执行当前 Runtime 的一次固定 THOS selector 续接，不跟随或重发原 POST。续接后仍须通过 `allNum` 和完整分页证明。
- 7 项新增离线 Rust 定向回归通过，未重跑已通过项。真实只读报告 `.local/backend-check/run-20260923T161614Z-b5841a3339064c9daea1c33cb5d879da/report.json` 的四项依赖和 `thos_pending` 全部 `passed/verified`，THOS 完整读取后计数为 0，命令退出码 0；进程退出后会话不可复用。报告构建摘要与最终 Rust 源码一致。
- 新 macOS Debug App 已构建、通过严格签名校验并成功启动。App 进程尚未完成登录后的页面验收；终端线上通过不能冒充该进程的已登录验证。详见 `docs/thos-pending-repair-20260923.md`。

### 2026-09-24：网络学堂课程资料下载

- Rust 以课程和账号绑定的不透明选择器重新核对真实资料列表，再经共享 Learn 会话与统一 transport 流式下载；Flutter 系统保存面板选择路径，Rust 私有临时文件校验完成后无覆盖提交。macOS 沙盒增补用户选定文件读写权限。
- 新增 6 条 Rust fixture 和 4 条 Flutter 定向测试通过，macOS Debug 构建及严格签名通过。真实只读报告 `.local/backend-check/run-20260924T001018Z-a7d58564a87b4581998e5558af57a151/report.json` 的五项依赖与新下载项 5/5 `passed/verified`、退出码 0；下载响应正文丢弃、不落盘。报告 Rust 摘要 `f145b26d960a2bfb2d5e0678f64729a139ed7aec0a21cc44bb6ca811aef24183` 与验收后源码一致。
- 终端目录现为 53 项；该通过只证明首门课程首份资料的真实响应，不证明 App 中实际保存、其他文件类型或非空 THOS 待办。详情见 `docs/learn-file-download-20260924.md`。

### 2026-09-24：网络学堂课程讨论列表

- Rust 按当前真实课程和账号证明读取固定学生/教师讨论列表，保留来源/CSRF 校验和统一 transport；Flutter 增加课程卡片列表入口与明确的空、错、刷新状态。新增定向 Rust 与 Flutter 回归已通过。
- 真实只读报告 `.local/backend-check/run-20260924T003346Z-39fc4566d178427e9d3ef192cf3a321c/report.json` 的必要依赖和新讨论项共 5/5 `passed/verified`、退出码 0；首门课程返回 0 条。报告 Rust 摘要 `fb777993a0932caeba14e7fe4203e6a47bda88fb994b2e6a63d5ebf62dbe07f2` 与本次源码一致。此次通过只证明该课程完整空列表，不能证明非空字段、详情或 App 已登录页面。详情见 `docs/learn-course-discussions-20260924.md`。

### 2026-09-24：图书馆座位和校园网 App 跟进

- 图书馆座位页改用图书馆、楼层、所选日期分区、时段的逐级选择。Rust 将座位请求绑定到同一 Runtime 中已确认的分区和时段；查询今天时，按校园时区把开始时间推进到当前分钟，已结束或跨天过期的时段在发出座位请求前明确拒绝。对应新增定向回归通过，本地 Rust 台账为 1032 项通过、0 失败，历史通过项未重跑。
- Tsinghua-Secure 的系统 Wi-Fi 认证与 TUNet 网页门户分开；无 SRun 登录也可只读查询当前物理 IPv4 的门户状态，退出门户只作用于经账号证明的 SRun 会话。App 的登录、状态和退出文案明确限定为 TUNet 门户，不把门户状态冒充 Wi-Fi 802.1X 认证结果。
- 最新 macOS Debug App 构建与严格签名检查通过，单个进程恢复统一认证会话。该进程的脱敏日志记录了图书馆区域树、楼层、日期分区、时段及座位请求依次成功，座位正文经 Rust 解析；日志不保存座位内容和空位数。TUNet 只读状态在先前同日 App 进程中两次请求成功；最新进程尚无该页面的新增读取记录，不能将先前请求算作最新构建的线上通过。
