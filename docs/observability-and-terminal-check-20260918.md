# 后端结构化日志与终端一键真实验收

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

项目：`/Volumes/Rc20/Projects/thyou`。

2026-09-19 更新：终端已增加稳定设备标识、显式设备信任、失败项复验计划，并修正教室布局及教务/电费判断。详见 `docs/backend-check-repair-20260919.md`。下文“2026-09-18 工程验证”保留当时结果，不代表本次重新执行了全部旧测试。

随后针对 `035936Z` 的 22 项通过报告继续修复教务与电费，详见 `docs/backend-check-followup-20260919.md`。WebVPN 教务现在采用参考 INFO 教学日历漫游；直连 ALL_ZHJW 模块保留，但不在 WebVPN 上失败后重复尝试。

## 直接使用

在自己的交互终端执行：

```bash
cd /Volumes/Rc20/Projects/thyou
./backend-check.command
```

也可在 Finder 中打开项目根目录的 `backend-check.command`。脚本检查并构建当前源码的 Rust 程序，然后直接继承终端交互；默认交互模式下 Python 不接收密码；显式环境变量模式只向 Rust 验收进程传递本轮凭证，不传给构建工具，也不持久化。构建失败不会运行旧二进制。

程序先确认开始新一轮验收，再由用户输入校园账号和密码。账号、密码、验证码均不回显，不接受命令行密码参数、管道 stdin 或旧 App Cookie 文件；环境变量只在显式 `--credentials-env --yes` 模式使用。读取账户之前已建立私有日志和报告目录；输出不可用时停止。

默认依次完成整个可执行计划；需要二次认证时展示服务实际提供的方法。短信/企业微信发送必须额外确认一次，也可以选择不发送、填写已经收到的代码。TOTP 不调用发送接口。未知方法、取消或未确认结果不会自动重试。

登录前会询问是否信任此终端设备，默认不自动同意。同一项目使用 `.local/backend-check-device/.thyou-device-fingerprint` 中的随机标识，与本轮报告目录和 `--output` 无关；不会保存密码、验证码或 Cookie。学校确认登记后才显示成功，设备已满、拒绝和结果不明分别提示，不自动删除其他设备或重复登记。文件损坏、权限过宽或符号链接会在登录前停止，不悄悄换新标识。学校策略或独立服务仍可能要求再次验证。

### 常用命令

```bash
# 只查看完整计划，不登录、不请求校园接口
./backend-check.command --plan

# 查看指定历史报告的未通过项及本轮必要依赖，不登录
./backend-check.command --plan --retry-failed \
  .local/backend-check/run-20260919T035936Z-320828c32b9e405aa375d46462a45477/report.json

# 真实复验这些未通过项；不重复无关的已通过业务项
./backend-check.command --retry-failed \
  .local/backend-check/run-20260919T035936Z-320828c32b9e405aa375d46462a45477/report.json

# 仅检查网络自助及校园网：人工输入账号、密码和图片验证码
./backend-check.command --network-only

# 显式不做网络自助交互；对应项目保留未验证状态
./backend-check.command --skip-usereg

# 研究生偏好；有效学号仍按账号规则绑定学段，考试读取研究生教学日历
./backend-check.command --graduate

# 只检查目标及其必要依赖，不执行其他服务
./backend-check.command --case library_seats

# 明确日志级别：总级别 + 单模块覆盖
./backend-check.command --log 'debug,http=trace,auth=debug'

# 查看默认目录中最近一轮脱敏结果，不登录
./backend-check.command --status

# 只构建本地验收程序，不运行
./backend-check.command --build-only
```

`--case` 可重复指定。未知 case 会在开始前被拒绝。`--output` 可指定另一个私有目录，但不会绕过同一验收程序的互斥锁。

`--retry-failed` 读取同目录的机器报告 `report.json`，不是 Markdown。它选择非通过项，包括旧 `skipped` 和新 `unverified`，不会导入旧会话，必要依赖在新进程中重新证明。旧报告不被修改，不重跑此前通过的业务项，也不会因空选择展开为全量重测。它不能与 `--case` 或 `--status` 混用。历史 USEREG 跳过项保留为待交互；交互模式下选中的 USEREG 会正常询问凭证及图片验证码，不再要求额外开关。`--include-usereg` 仍可补入旧报告未列出的 USEREG 项；`--skip-usereg` 显式保持未验证，环境变量模式不触发该独立交互。计划仅剩无法验证的项目时，在登录前以 3 退出。新报告通过 `omitted_cases` 保留所有未执行目录项，区分历史通过未重跑与未选择。

运行前不要同时开启另一份终端验收或 App 中的旧自动真实验证。新终端流程拥有自己的 Rust runtime；不会导入 App 会话，也不会声称进程退出后该内存会话还能复用。

## 输出文件

默认每次用户确认开始后创建新目录：

```text
.local/backend-check/
  run-<UTC时间>-<随机ID>/
    report.json
    report.md
    logs/
      session-<随机ID>/
        events.000001.jsonl
        errors.000001.jsonl
        .active
```

实际目录在运行开始时输出。`report.json` 为机器可读原子检查点；`report.md` 为最终人工摘要。报告中的 `run_id` 与该轮 JSONL 日志一致。构建启动器对 Rust 源文件及 Cargo 文件求摘要，编译进 `build_revision`，用于确认执行的是哪一版代码；不能把它误当成 Git commit。

报告只含固定检查标识、状态、原因代码、耗时、HTTP 请求次数和必要的记录数量；不保存姓名、课程名、成绩、交易明细、正文、账号、密码、Cookie、ticket、CSRF 或验证码。

`logging_complete=true` 表示正常刷新日志队列后未检测到写入错误，不表示所有日志级别均已开启。`false` 表示文件写入失败；`null` 表示未完成完整性确认。日志故障不会被业务通过记录掩盖，终端退出码会体现诊断未完成。

## 日志库与分层

采用固定 Cargo.lock 中的 `tracing 0.1.44`、`tracing-subscriber 0.3.23`、`tracing-appender 0.2.5`。`tracing` 的 span/event 用于关联异步操作；subscriber 使用 Registry + 自定义安全 Layer；appender 提供有界后台写入队列。为了严格控制字段、文件权限及大小，JSON 格式和文件轮转由项目的安全 writer 层控制，不启用可能输出第三方 HTTP 内部数据的通用格式化器。

终端隐藏输入使用 `rpassword 7.5.4`，另有在显示提示前关闭回显的 Unix guard，防止提示刚出现时立即粘贴的竞争。`zeroize` 用于清理直接输入的临时缓冲；现有 runtime 中的所有字符串副本并没有因此获得“全内存抹除”的保证。`fs2` 用于互斥和活动日志锁。

官方设计依据：

- https://docs.rs/tracing/latest/tracing/
- https://docs.rs/tracing-subscriber/latest/tracing_subscriber/
- https://docs.rs/tracing-appender/latest/tracing_appender/non_blocking/struct.NonBlockingBuilder.html
- https://docs.rs/rpassword/latest/rpassword/fn.prompt_password.html

### 级别

| 级别 | 用途 |
|---|---|
| ERROR | 验收无法继续、输出或执行环境出现不可恢复问题；不包含原始 panic/请求数据 |
| WARN | 单次 API/HTTP 失败、非法会话转换、拒绝重定向、限流冷却、取消或其他可明确处理的失败 |
| INFO | API 开始/结束、会话转换、检查项开始/结束、整轮验收状态 |
| DEBUG | 请求排队与响应头元信息、认证页面分类、票据/CSRF 等证据是否存在、缓存读写 |
| TRACE | 实际请求分发、限流等待、受控重定向跳数等细节 |
| OFF | 关闭事件输出，不改变认证/业务行为和请求计数 |

默认 App 总级别为 INFO；终端验收默认为 `debug,http=trace,auth=debug`。WARN 级事件仍保留安全的上层操作 span，不因隐藏 INFO 而丢失调用归属。

### 模块

| 模块 | 记录边界 |
|---|---|
| `api` | 34 个公开异步 runtime 操作：起止、成功/失败/取消、耗时和 operation_id |
| `auth` | 统一认证、服务验证码、回调分类、handoff 及票据/CSRF/表单存在性；不输出证据内容 |
| `http` | HTTP 方法、逻辑服务类别、request_id、状态码、长度元信息、等待、耗时及跳转 |
| `session` | 服务状态 from/to、被拒绝的转换；不写用户对象和凭证 |
| `security` | 来源/映射边界阻止的跳转等拒绝事件 |
| `storage` | 缓存读写命中/失败/大小及会话恢复诊断；不写载荷和文件中凭证 |
| `validation` | 测试计划执行、每项结果、整轮终止或完成 |

日志配置只接受这些模块和规定的级别，不转交任意 `RUST_LOG` 过滤器，不开启 reqwest/hyper 等第三方内部 trace。原有 identity 的三处原始控制台诊断已迁入统一安全 Layer。

## 日志字段与关联

每行是完整 JSON，对应一个事件：`schema`、程序版本、UTC 时间、随机 `run_id`、单调序号、进程 ID、级别、模块、`fields` 和父级 `spans`。

API `operation_id` 串联一次操作；HTTP `request_id` 区分每次实际分发。HTTP 日志可以通过 `spans` 回到调用它的 API 和验收项。

记录的 HTTP 耗时明确是排队到收到响应头的时间；不是下载并解析完整正文的独立计时。API/检查项的耗时则覆盖整个 await 过程，终端检查也可能包含用户输入/验证码等待。`bytes` 是可取得的长度元信息，不是正文内容。

字段名和值均采用闭合白名单：未知字符串、任意 message/Debug、URL、header、用户名、密码和正文不写出，只增加 `redacted_fields` 数量。即使把一个秘密放进看似允许的 `operation` 字段，未在源码词表中的值也会被拒绝。新增诊断字段应更新 `telemetry_labels.rs` 和对应测试，不能通过降低级别绕开脱敏。

## 文件权限、队列与轮转

新日志/报告目录为 `0700`，文件为 `0600`；最终路径为符号链接、非普通文件或权限过宽时拒绝使用，不随意 chmod 用户原有目录。

默认单文件约 4 MiB，上限触发下一序号；每个 stream 保留 4 个文件。`events` 保存当前过滤级别允许的事件，`errors` 额外保存 WARN/ERROR。日志根目录默认保留最近 5 个会话目录，活动锁存在的会话不被删除；多个活动进程可能使数量临时超过该值。

终端每次运行有独立日志根，所以历史终端报告不自动删除。单轮正常上限约为两种 stream × 4 文件 × 4 MiB；异常超长单事件不通过裁剪 JSON 伪造成完整行。日志字段长度和词表已限制，正常事件远小于单文件上限。

队列有界，使用非丢弃模式：繁忙时施加背压，而不是静默丢日志。正常终端退出显式刷新 worker；文件写入错误置失败状态并产生安全提示。断电、SIGKILL 或宿主强退仍可能丢失最后的队列内容，不能保证强制终止后的完整刷新。

### App 的日志

App 的 `create_runtime` 初始化一次后端日志。macOS 默认使用该进程 HOME 下的 `Library/Logs/THYou`；沙盒运行时 HOME 通常是应用容器，而不一定是登录用户的普通主目录。

可在自己启动 App 时覆盖目录/级别，例如：

```bash
cd /Volumes/Rc20/Projects/thyou
THYOU_LOG='info,http=debug,auth=debug' \
THYOU_LOG_DIR="$PWD/.local/app-logs" \
./build/macos/Build/Products/Debug/thyou.app/Contents/MacOS/thyou
```

这条命令会真正启动 App，可能按已有登录状态读取校园数据；本轮没有替用户执行它。App 日志初始化失败只报告固定安全提示，不伪造业务成功或更改既有认证判断。

## 查看日志

```bash
# 将实际 session 目录填入；仅解析本项目的 events.*.jsonl
python3 tools/log_view.py <session目录> --module http --tail 50
python3 tools/log_view.py <session目录> --service library --level WARN
python3 tools/log_view.py <session目录> --operation-id 17
```

查看器只读，支持模块、服务、精确级别、操作 ID 和末尾条数过滤；不访问账号仓库、浏览器或其他系统日志。

## 真实验收计划与范围

当前检查目录包含服务建立、真实读取和明确的证明复用；检查项不等于独立 HTTP endpoint，也不代表用户所有记录的全量扫描。

| 服务 | 自动读取边界 |
|---|---|
| Identity / WebVPN | 用户交互登录、实际二次认证、门户目标和业务证明 |
| Learn | 会话/CSRF、当前学期课程；首门真实课程的公告及三类作业 |
| 教务 | WebVPN 的 INFO 教学日历漫游和当日课表证明、成绩、已接入的本科考试；不混用直连 ALL_ZHJW 链路 |
| INFO | 第一页新闻、固定关键词搜索、首篇实际返回文章的详情 |
| THOS 网上服务大厅 | `--case thos_pending`：完整有界待办分页及需要本人操作的在办/退回事项；只有实时完整结果通过 |
| 图书馆 | 区域树、首个真实可用区域、真实开放时段、座位和插座 |
| 教室 | 楼栋目录和首个有当前周次的楼栋状态 |
| 电费 | 余额和缴费记录 |
| 校园卡 | 账户信息和最近 7 天的完整有界分页交易读取 |
| USEREG | 默认交互计划会验证统一身份/门户依赖，人工完成网络账号和图片验证码，再读取账户、余额及设备列表；不踢设备 |
| TUNet | 分别读取请求出口状态与绑定本机 IPv4 的状态；本机项严格拒绝其他地址，不证明主认证账号在线，不执行校园网登录或断开 |
| 培养方案 / 体测 | 培养方案完成情况的课程分组，以及体测成绩报告；不支持的层级和「无成绩」是两个不同的答案 |
| 教学评估 | 问卷列表，以及首份未评估问卷的字段形状；**只读**，不提交任何问卷 |
| 电子发票 | 有界分页的第一页，以及首张发票的 PDF 字节数（正文不落盘） |
| 银行到款 | 主表与基金会两张到款台账 |
| 研究生收入 | 最近 364 天的收入对账单，窗口是固定偏移 |
| 课程成绩 | 首门本轮已读课程的课程成绩；课程号取自课程列表，学号由 Rust 内部派生，脚本不接受调用方传入 |
| 体育场馆 | 场地资源与本人预约记录；**只读**，不下单、不支付、不退订、不改手机号 |
| 图书馆（扩展） | 馆藏教参检索与书目详情、研读间房间目录与本人预约、本人座位预约记录；全文阅读在 SDK 里不存在 |
| 洗衣 | 三家第三方厂商的楼栋目录与首个真实楼栋的洗衣机房间；这一读**不需要校园账号**，也不带任何账号 Cookie |
| 订水 | 显式未验证：查询需要一个只有本人知道的送水编号，而终端可接受的提示标签是封闭集合，因此记为未验证而不是猜一个编号 |
| 概览输入 | 汇总本轮已成功的课程/待办/课表输入证据，不重复调用概览 facade 或读旧缓存 |

教务建立过程中本来就执行当日 calendar 读取，因此 `registrar_schedule` 显式复用该证明而不重复发送同一请求。`overview_live_inputs` 只是已完成输入检查的汇总，不应报告为额外执行了 `load_overview`。未验证的写能力、附件下载、贷款/罚款等未接入能力，不在此计划中冒充通过。

校园网 `tunet_status` 自 2026-09-19 起与参考 `tunet-helper::flux` 一样，不把 UDP 推测的本地地址传给 HTTP 状态查询。成功原因明确为 `tunet_request_origin_online` 或 `tunet_request_origin_offline`；这只是接口对当前请求出口的观察，不是本机地址绑定证明，也不证明该出口账号等于主认证账号。原有指定 IP 的 status、登录和退出验证仍严格拒绝其他地址。代理、NAT 或隧道导致的真实本机地址不匹配不会因此被伪造成已解决；程序不修改网络设置。

选择器只来自该轮真实响应，不编造课程、文章、区域、楼栋或时段。没有合适样本时记录 `unverified`，不是成功；依赖项没有通过仍阻塞后续读取。研究生考试读取已确认学期范围内的 `yjs_jxrl_all` 教学日历，仅投影明确的考试分类，时间取校园本地日期/时段，缺少的课程号或课序号不编造。完整有效日历没有考试时可返回已证明的空记录，网络、分类缺失和解析失败不能变成空成功。

检查项串行执行，真实 HTTP 分发经过原有 `CampusHttpTransport` 和统一 gate，终端策略至少间隔 3 秒，并遵守更长的限流冷却。Loopback 合成测试豁免。遇到 429 不自动重发同一请求。

## 状态、依赖、退出码

每项在任何业务请求前把 `running` 检查点原子写盘；结束后写状态、固定原因代码、耗时、实际分发请求数和可选数量。

| 状态 | 含义 |
|---|---|
| passed | 本项真实返回或明确依赖证明已验证 |
| failed | 实际请求/认证/解析或本地前置检查未通过 |
| blocked | 前置服务未通过，未再次触发同一认证链 |
| unverified | 环境未满足、没有合适样本或独立交互未选择；验收未完整 |
| skipped | 兼容旧报告；仍视为未完成，不自动排除复验 |
| interrupted / running / pending | 本轮未完成，绝不能计为通过；强杀后可能保留最后检查点 |

同一轮每项最多一次；完成的项目不可覆写。依赖失败阻断下游，但其他独立项目继续。每次用户重新运行并确认开始，是新一轮独立验收，不读取旧报告制造本次成功。旧通过记录不能证明新的账号或部署仍可用。

真实验收退出码：`0` 为本次选定项全部通过，不代表目录中未选择项或历史项在当前源码通过；`1` 为检查失败、中断或执行未完成；`2` 为配置/启动/输出/日志完整性错误；`3` 为仍有依赖阻塞、`unverified` 或旧 `skipped`。`--plan` 成功只代表计划可读取，没有接口被验证。用户 Ctrl-C 通过启动器结束为 `130`。取消最初确认不执行计划，也不产生一份“已通过”报告。

中断期间已实际分发的请求会在可正常收尾时计入报告。强杀场景只能保证已落盘检查点；不能根据过时的 `requests=0` 推断服务器一定没收到请求。

启动器在 Ctrl-C 后等待 Rust 收尾；输入阶段若被同步 TTY 读取阻塞，启动器会终止子进程并恢复终端回显，不留下后台登录进程。这时报告可能保留 `running` 和 `logging_complete=null`，含义是中断前的未知状态，不是继续执行。测试已覆盖此情况。

## 独立登录与敏感数据边界

真实测试包含必要的登录/验证码提交，因此“只读”指校园业务数据不被修改，并非完全没有 HTTP POST。不会进行支付、充值、预约、选退课、作业提交、挂失、密码修改或设备断开。

网络自助图形验证码仅在用户确认后写入本轮私有临时图片并交给系统图片查看器；正常完成和清理时删除，不进入 JSONL 或报告。系统查看器自己的缓存不受本程序控制，强杀也可能遗留私有临时图片。账号、密码、Cookie、ticket、CSRF 和输入验证码不写文件。

不从系统钥匙串、旧 App、浏览器或历史报告中提取真实凭证；显式环境变量模式只消费用户提供的 `THYOU_USERNAME` 和 `THYOU_PASSWORD`。THYou 的私有凭证文件也只由 Rust 在用户明确选择自动续接后管理。用户应只在自己的终端输入，不把密码或验证码发到聊天中。

## 2026-09-18 工程验证（历史记录）

新增 21 项本地 Rust 回归通过；原有 269 条 passed 台账完全保留且未重跑，累计台账 290 passed。本地回归覆盖秘密字段/值拒绝、第三方日志拒绝、模块分级、关联 span、取消、轮转、文件权限、活动日志保留、磁盘错误、原子报告、依赖顺序、非法计划、验证码单次提交和中断请求计数。

实际 TTY 合成测试使用空账号保证 `runtime.login` 不被调用，验证提示前关闭回显、立即粘贴不泄露、JSONL/报告无合成秘密、run_id 一致及当前构建摘要。另经真实启动器测试 Ctrl-C、子进程退出、终端回显恢复和未完成状态不算通过。全部校园请求为零。

开发过程中发现并修复了大型调试 future 栈溢出（改为堆上持有异步状态，不单纯增大线程栈）和提示/关闭回显之间的竞争。中间编译修补错误保留在日志中，不计为产品通过证据。

`cargo check --offline --locked --all-targets --features terminal-check` 和 Python 语法检查通过；仍有未使用代码警告，未宣称零警告或全套旧测试重新通过。CLI 当前二进制已实际构建，启动器默认按当前源码检查，不会在构建失败后继续执行旧版本。

## App 集成与审计文件

日志后端已更新到现有功能版 macOS App，Flutter/Dart 和生成桥接未修改：

```text
/Volumes/Rc20/Projects/thyou/build/macos/Build/Products/Debug/thyou.app
```

保留原生 3,713 个非 Rust 导出，FRB 内容哈希 `-189388060` 一致，完整 App 的 deep/strict 签名检查通过；现有 Flutter kernel、Dart 动态库和 Flutter 引擎二进制摘要均保持不变。

原生构建仅 `thyou_core`，沿用本机 `MACOSX_DEPLOYMENT_TARGET=12.0` 命令行覆盖，未修改工程部署设置或全局 Xcode。初次外层构建超时后，确认编译进程退出再完成构建，最终退出码 0。既有 CoreDevice/CoreSimulator 警告未隐藏，也没有通过改系统组件绕过。

审计目录：`.local/observability-terminal-20260918/`。包括修改前备份、精确源码补丁、逐项测试记录、合成终端检查、构建版本、原生框架备份、ABI/签名检查和最终汇总。

本轮没有替用户运行真实账号验收，也没有自动启动 App。真实结果由用户执行开头的一键命令后产生，不能把这里的合成测试结果当成校园 API 已在线通过。


## 显式环境变量登录（2026-09-21）

已有 `THYOU_USERNAME` 和 `THYOU_PASSWORD` 环境变量时，可以无终端交互执行：

```bash
./backend-check.command --credentials-env --yes --case registrar_grades
```

也可与 `--retry-failed report.json` 组合；`--plan`、`--status` 和构建模式不会读取它们来认证。`--yes` 只授权本次计划和主登录，不授权发送验证码。启动器会先从构建环境剥离这两个变量，编译完成后只传入 Rust 验收进程；Rust 在启动线程之前取得并移除变量，按次消费内存值。没有 `.env` 文件、命令行密码参数或凭证报告。

默认复用当前稳定设备标识，但不重新登记设备；需要额外授权登记时使用 `--trust-device`。校园卡的当前目标页确实要求密码、且明确允许该一次提交时使用 `--allow-target-password`。这两个选项都不绕过学校的二次认证。

遇到验证码或图片验证码时，环境变量模式返回 `environment_auth_interaction_required`，不自动发码、不重复提交。网络自助的交互图片验证码流程仍使用默认交互模式，不能与环境变量模式的 `--include-usereg` 混用。

用完后在调用者的终端清除变量：`unset THYOU_USERNAME THYOU_PASSWORD`。不要把真实变量值写入脚本、Git、报告或可共享的命令历史。

### 2026-09-23 网络服务专项

`--network-only` 含八项：Identity、共享门户、USEREG 登录/账号/余额/设备，以及 TUNet 请求出口/本机 IPv4 状态。它不选择其他业务；不能与 `--case`、`--retry-failed` 或 `--status` 混用。失败后用新报告的 `--retry-failed FILE` 只复验未通过项及新进程必要依赖。

网络自助故障日志记录固定的 `business_stage` 和 `usereg_*` 原因码，区分验证码元数据/图片、校验响应类型/JSON/schema、HTTP 拒绝、最终登录、账号证明与数据布局。只记录源代码定义的类别，不保存服务器错误正文和认证材料。`tunet_local_status` 只读取一次本机 IPv4 状态，未知结果、地址不符及超时均保持失败，不轮询、不自动连接或断开。

### 2026-09-30 新域只读验收怎么自己跑

新增的十个域（培养方案/体测/教学评估/发票/银行到款/研究生收入/课程成绩/体育场馆/图书馆扩展/洗衣/订水）都**没有**在本机对过真实账号，线上可用性一律未验证。自己跑的办法和旧域完全一样，用同一个入口、同一个交互式终端，不要另建脚本：

```bash
cd /Volumes/Rc20/Projects/thyou
./backend-check.command --plan                       # 先看计划，不登录、不请求
./backend-check.command --case program_completion --case physical_exam_result
./backend-check.command --case assessment_list        # 自动带上 identity/portal/info 依赖
```

几点说明：

- `--case` 会自动补齐依赖（`assessment_form` 会自己先跑 `assessment_list`，`invoice_document` 会先跑 `invoice_list`）。想一次跑完新域就逐条 `--case` 全部列上，或者直接跑默认全量。
- 构建之前脚本会用 `tools/tsinghua_kit_source.py` 找到 `/Volumes/Rc20/Projects/TsinghuaKit` 并 `cargo build --offline --locked`。本地 checkout 必须是干净、可解析到该远程的独立仓库；构建失败**不会**回退到旧二进制。
- 一次运行只在一个交互式终端里做，不要在跑它的时候同时开 App 里的旧自动真实验证：两边各有一份 Rust runtime，互不共享会话。
- 有些项天然可能报“未验证”而不是“通过”，那是设计而不是失败：`assessment_form` / `invoice_document` / `reserves_detail` 需要上一条读真的返回了句柄；`water_user` 需要一个只有本人知道的送水编号，终端可接受的提示标签是封闭集合，所以这一项**不会**读；`sports_resources` 只在一个固定场地表里挑，全部失败才报失败。空结果**不算**通过。
- 报告落在 `.local/backend-check/run-<时间>-<随机ID>/`（`report.json` / `report.md` / `logs/`），随时用 `./backend-check.command --status` 看最近一轮，不用再登录。`--retry-failed FILE` 只复验未通过项。
- `laundry_buildings` / `laundry_rooms` 是第三方公网服务，不需要校园账号，也就没有校园会话可复用；它们仍然走同一套请求门禁与节流。
- 全程只读：这些 `--case` 里没有任何下单、支付、退订、挂失、改密、预约、提交或订阅动作，那些写操作按仓库约定不进入只读验收。
