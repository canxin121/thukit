# run-162336 后端真实只读验收审查（2026-09-24）

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

审查对象：`.local/backend-check/run-20260923T162336Z-badc4429657649228a429b51735244ad/report.json`、同轮脱敏日志、当前终端验收用例和 `../thu_reference/thu-info-app/packages/thu-info-lib/src/lib/news.ts`。本次审查未登录、未发起校园请求，也未改写原报告。

## 结果与唯一失败

原报告使用 Rust 源码摘要 `51babf0e7234f950ae0cf0c50c53583fef966f6866b0ea6ed4c15779e39a7905`；36 个目录项全部选中，`omitted_cases` 为空，35 项本轮通过、1 项失败，总计 104 次 HTTP，退出码 1。失败项只有 `info_detail`（首条真实新闻详情），原因为 `info_mapping_rejected`。

脱敏导航事件记录：hop 0 从 INFO 映射收到 302；hop 1 的 302 指向 `unknown_mapping`；hop 2 在派发前以 `info_news_mapping_unknown` 拒绝。因此没有访问被拒目标，也没有取得文章正文。该用例的 3 次 HTTP 和少量 Cookie 元信息不能证明新闻详情可用。日志不包含目标 URL 或映射标识，无法由此认定具体站点或文章。当前 Rust 新闻允许列表覆盖参考 `news.ts` 中出现的全部固定新闻映射，但不能据此推断未知映射安全；不能把整个 WebVPN 同源地址放行。

## 本轮实际覆盖与边界

| 范围 | 报告证据 | 尚未由本轮证明的情形 |
| --- | --- | --- |
| 网上服务大厅「待我处理」 | `thos_pending` 实时完整读取通过，8 次 HTTP，计数为 0 | 真实非空待办、退回事项的字段展示和 App 页面实际加载 |
| 网络学堂 | 9 门课程列表、首门课程 1 条公告通过；首门课程 3 个作业列表返回 0 | 其余课程、真实非空作业与作业详情 |
| 教务 | 课表会话证明、1 条成绩通过；当前学段考试读取返回 0 | 非空考试记录字段；其他学期/学段，课表在 App 中的展示 |
| INFO 新闻 | 第一页 10 条、固定关键词搜索 30 条通过；首条详情失败 | 任一文章详情成功、其他文章/来源/跳转及附件正文 |
| 图书馆和教室 | 首个可用区域的时段、座位和插座以及首栋楼当前周状态通过 | 其他区域、时间窗口、楼栋和操作类功能 |
| 电费、校园卡、网络自助 | 余额、账户和设备读取通过；电费历史返回 0；校园卡最近七天返回 50 条 | 非空电费历史的字段；七天外交易；网络自助设备断开等写操作 |
| 校园网和概览 | 请求出口与本机物理 IPv4 在本轮均为在线；概览输入证明通过 | 校园网连接/断开，身份与网络账号绑定；完整概览聚合请求和页面呈现 |

`thos_pending` 的 0 是服务响应、完整分页和合并规则通过校验后的空结果；这份报告没有同一时刻的官方服务大厅人工对照。若官方页面当时显示非零待办或退回事项，仍需把该差异视为未解决问题，不能因为验收项为 `passed` 就认定业务列表一致。

部分通过项显示 0 次 HTTP，是在同一 Runtime 复用前置业务证明（例如教务建立时已读取课表），不表示对应检查被遗漏。报告采用“首门课、首条文章、首个区域、首栋楼、校园卡近七天”的抽样策略；36/36 目录项入选只表示这份计划没有未选项，不能扩大为所有账户记录、所有 App 页面或所有认证分支都通过。终端使用全新短时会话，本轮没有验证长时间运行后的服务过期续接、缓存回退、账号切换或 App 容器会话恢复。主身份图形验证码的完整交互仍未实现；本次普通登录成功也没有触发二次认证分支。旧终端进程退出后，本轮内存会话不可恢复；审查时没有运行中的 THYou App 进程可做同 Runtime 页面验收。

## 本次审查的代码与验证

终端 `info_detail` 已改为使用 `load_info_news_detail_result`，并要求 `source=live,status=ready`。这避免新鲜缓存被误记为本轮线上详情通过；不改变未知映射的放行策略。新增合成缓存、无网络的 `backend_repair_info_detail_terminal_rejects_fresh_cache_as_live_proof`，通过 `python3 tools/backend_regression.py --case api::runtime::cli_validation::tests::backend_repair_info_detail_terminal_rejects_fresh_cache_as_live_proof` 一次通过；没有重复执行历史通过项。`cargo fmt --check` 与 `git diff --check` 通过。测试 fixture 中此前沿用的真实账号编号已换为合成编号；没有记录或使用账号密码。

该次审查时 Rust 源码摘要是 `6b3b91c817fd0df1fe75813e0d81f11f4ee6abf90cdd82c4178e57321132e8f0`，与原报告不同。该次终端程序的只读 `./backend-check.command --case info_detail --plan` 已成功构建，计划仅含统一认证、WebVPN 门户、INFO 会话、新闻列表、新闻详情五项。**该次审查没有在新源码上重新登录或运行真实新闻详情验收**；原报告的 35 项通过只对原构建成立。后续取得可信目标来源/路径证据并完成定向修复时，只复验失败的详情及新进程必需的依赖，不重跑整套通过项。之后的定向真实复验仍失败，见 `docs/thos-service-catalog-20260924.md`。

## 后续定向验收与仍未覆盖的情形

- 新增全服务目录的独立真实报告 `run-20260923T171940Z-8859bf0b36d44ede80bf3e5ed406ce2d` 通过，读到 41 条。该项并不在 `run-162336` 的 36 项目录中。
- 新增四类事项的独立真实报告 `run-20260923T180145Z-ff17d572df964cfbbc6366a1eb2a213f` 中，已办 2 条、草稿 0 条、抄送待阅 0 条、阶段性事项 0 条，四项均通过严格分页读取。该轮新闻详情仍是映射拒绝，不能将该报告合并算作 `run-162336` 同一构建或同一会话的结果。
- 根据随后脱敏的精确站点映射证据和参考 `news.ts` 中的 `ghxt` 策略，仅新增该固定映射。`run-20260923T180613Z-268d7bdfa2614132bbe4932c96cf49cb` 的新闻目标已返回 HTTP 200，约 74 KiB 的文档被读取，但首条详情当时仍以 `info_detail_field` 失败。随后固定、无正文的原因分类定位了失败分支，最终修复与验收见文末。
- 返回 0 条的待我处理、网络学堂作业、当前学段考试和电费缴费记录，只证明当时服务端响应及完整性条件通过，尚无非空字段样本。四类新增事项中的后三类也没有非空样本。需要与官方服务大厅同账号、同时间人工对照待办数量，才能确认 App 与官方视图一致。
- CLI 验收不包含已登录 App 的页面渲染、刷新、进程重启后的账号恢复、长期会话过期续接、账号切换，也不证明未进入目录的参考能力（如 THOS 阶段步骤详情、新闻来源/栏目、图书馆馆藏/借阅等）。本次终端进程均已退出，任何内存会话不可继续复用。

## 新闻详情后续修复与定向证明

`run-20260923T182010Z-dd9b87a6da4b4b5e8ceebab2d07d7360` 将此前的泛化解析错误定位到 `info_detail_legacy_content`；随后 `run-20260923T182328Z-b049bb9be3874ff7873a69fd662eacfa` 进一步定位到旧字符串扫描器在参考选择器选中的正文中遇到未闭合标签。两轮均只执行失败项及新进程必需依赖，保持单进程、单 Rust Runtime、统一 transport，失败报告未改写。

Rust 现对该参考来源使用 HTML5 DOM 遍历生成限定标签的正文；跳过脚本、表单和嵌入内容，移除所有属性，转义文本并限制深度与输出大小。新增合成回归验证正文保留、危险属性和主动内容被去除。最终定向真实报告 `run-20260923T182743Z-061e4fb5bc5a4c03835e922ff8f2f96c` 的五项（Identity、WebVPN、INFO 会话、新闻第一页和首条真实详情）全部 `passed/verified`，退出码 0，新闻详情用 4 次 HTTP；该构建的 Rust 摘要为 `b3baa788c7be6dc146b4e5a7623d05df142e0de2e6de7b5cf1c0cd9373c9fb72`。进程退出后内存会话不可复用。

这份成功仅证明当时新闻第一页的首条文章详情。其他新闻来源、PDF/附件、已登录 App 里的页面显示，以及上文所列的空数据和长期会话路径仍未线上验证。当前 macOS Debug App 已重新构建并通过严格签名校验，但没有把 CLI 成功当作 App 页面成功。

## 2026-09-24：新闻筛选目录的后续实现与验收边界

按本地 THU Info `news.ts` 的两条只读目录路由，Rust 新增新闻来源与栏目读取，要求已证明的 INFO 会话、同账号 Cookie jar、固定来源/路径和 CSRF；任一目录返回登录页、重定向、失败信号或异常结构时整次读取失败，不返回伪空列表。Flutter 只显示服务器给出的选项；列表按来源/栏目 ID 筛选，搜索会清除列表筛选。初次列表失败后重试仍会加载目录，目录失败有独立错误和重试入口。

新增本地回归覆盖目录 JSON、两条固定路由及 CSRF、Runtime 账号证明、第二条目录失败、重定向/登录 HTML 拒绝和 CLI 定向依赖；新增两条 Flutter 页面测试覆盖窄屏筛选组合、搜索清除筛选、列表及目录错误重试。新增/失败项均已通过；`flutter analyze --no-pub` 定向检查、Rust 手写文件 rustfmt、`git diff --check`、`./backend-check.command --case info_catalog --plan`、macOS Debug 构建和严格签名校验通过。仓库级 `cargo fmt --all --check` 只报告生成文件 `rust/src/frb_generated.rs` 中的 import 顺序差异；生成文件没有手工编辑。

`info_catalog` 的终端计划仅含统一认证、WebVPN、INFO 会话与新闻目录；计划构建不登录、不发校园请求。随后两轮定向真实读取分别见 `run-20260923T190124Z-fe897aea940c455280e3072071998901` 与 `run-20260923T190607Z-9f2df69a453e4f8bb25b823902b96292`，两轮目录项都失败。第二轮固定字段脱敏日志确认来源目录返回 HTTP 200、栏目目录返回 HTTP 404。当前 Rust 仅在栏目路由明确 404 时保留已证明的来源，返回 `source=live,status=partial` 和明确 `channel_error`；Flutter 显示来源筛选及栏目错误。该部分结果仍需新 App 中的真实账号验收；完整 `info_catalog` 仍不能记为通过，也不能猜测新的栏目白名单。旧 Debug App 进程已退出，终端会话也不可恢复。原 `run-162336` 的待我处理为 0 条仍需与官网同账号同时间人工对照；目录工作不改变该结论。

## 2026-09-24：阶段步骤详情的新增覆盖

对照本地 THU Info `thos-services.ts`，Rust 为完整阶段性事项列表中的选中任务增加固定 `/fp/aggregation/getActWork` 只读 POST。页面展开时才按需读取，原始 `AGG_PROC_ID` 和工作项 URL 不出 Rust；Runtime 要求同账号 INFO/Identity 证明、共享 Cookie jar、60 秒内完整阶段列表及哈希任务选择器，刷新和账号重置清除选择器与步骤快照。格式、会话或业务失败明确返回错误。`backend-check` 新增 `thos_phase_steps`，依赖本轮 `thos_phases`；若阶段列表为 0，记为未验证且不向步骤端点发请求。

新增的协议解析、Runtime 绑定/缓存/错误、终端空样本及 Flutter 展开/失败重试定向 fixture 均通过；代码生成器已更新桥接。定向 Flutter analyze、Rust lib check、`git diff --check`、`thos_phase_steps --plan`、macOS Debug 构建和严格签名校验通过，构建与计划不登录。此前真实 `thos_phases` 返回 0 条，因此**目前没有可用于线上阶段步骤的真实选择器**，本次代码没有真实账号通过报告，也没有已登录新 App 页面的证明。历史通过的待办、列表与新闻详情不据此重复运行或冒充当前源码验证。

## 当前验收目录与剩余验证（2026-09-24）

学期时间线接入前，`cli_validation.rs` 有 49 项，比原 `run-162336` 的 36 项新增 13 项。逐项比对当时的终端报告后，其中 46 项至少在某次构建中有真实账号 `passed` 记录；这是**跨构建、跨会话的覆盖并集**，不是一次 46/49 通过。新增的 `thos_services` 有独立真实报告，完整读取 41 条；`thos_completed`、`thos_drafts`、`thos_unread`、`thos_phases` 分别读取 2、0、0、0 条。原报告唯一失败的 `info_detail` 已在后续**另一构建、另一会话**的定向真实报告中通过，不能回写原报告。`run-20260923T212556Z-97f9c30a861f4c149ebb89ffb625c5d5` 新证明首门课程资料 4 条、新闻订阅规则 0 条、收藏新闻 0 条的完整读取。`run-20260923T213821Z-a76dc52e3a064ecdae5ae93a18e73a3b` 新证明后续课程的一条真实作业详情可读、附件为 0；该次六项均通过，退出码 0。此前三轮作业详情失败报告保持原样。

尚无真实通过记录的三项如下：`info_catalog` 的最新定向真实报告仍失败，来源端点 HTTP 200、栏目端点 HTTP 404，已证明的来源 `partial` 结果不能算完整目录通过；`info_subscription_feed` 在真实订阅规则 0 条时记为 `unverified/no_subscription_selector`、0 次 HTTP，不能把空依赖当成通过；`thos_phase_steps` 尚无终端真实报告，前置阶段列表上次读取为 0，暂时没有真实步骤选择器。当前账号的个人新闻非空字段、后续课程作业附件及不同状态作业详情仍缺真实样本。

原 `run-162336` 的 `thos_pending` 为服务端完整分页证明后的 0 条，仍缺同账号、同时刻官方服务大厅人工数量对照和新 App 页面展示；`learn_todos`、`registrar_exams`、`electricity_history` 也各为 0 条，非空字段尚未由该轮证明。已办事项的两条真实记录、首条新闻详情、服务目录等属于后续定向报告，不代表原报告的同一构建。终端没有覆盖 App 页面渲染、登录后长期过期续接、账号切换、进程重启恢复，以及参考库中尚未实现的功能。

`.local/backend-regression/results.json` 当前累计记录 986 个本地 fixture 通过、0 失败，记录跨多个源码摘要，不能替代真实账号与 App 页面验证。当前 Rust 源码与最终作业详情真实通过报告的摘要同为 `87d4af0155f903d7c9104e52125d0318bf8b23c1d3fd02fc869aea802e2698bd`；macOS Debug App 已重建并通过严格签名校验，但尚未在已登录 App 中确认页面。核查时无正在运行的 THYou App；此前应用容器内的 `backend-live-results.json` 最后更新于 2026-09-14，不是本轮 App 验收。原终端登录会话均已退出，不能复用。接下来应优先在新版已登录 App 的同一 Runtime 核对待办数量和页面，并寻找有证据的新栏目路由；阶段步骤与订阅读页须等非空真实样本。更多功能差距见 `docs/reference-feature-gap-20260924.md`。

## 2026-09-24：栏目 404 后的有限筛选与剩余验收

栏目目录返回明确 HTTP 404 时，当前 Rust 在**同一已证明的 INFO 会话**里读取最新新闻第一页（最多 30 条），仅把这页真实出现、符合筛选 ID 约束的栏目放入结果；参考库的固定栏目名称只用于标注已出现的 ID，未知 ID 保留原值，不生成未出现的选项。若新闻页为空，提示未发现栏目；若候选读取发生网络或解析失败，保留已证明的来源并提示候选读取失败；若会话过期则拒绝结果。所有这类结果仍为 `source=live,status=partial`，App 显示错误提示且允许选择已观察栏目；终端 `info_catalog` 仍要求完整来源与栏目目录，**不会把部分筛选记为通过**。

新增/变更的 4 条 Rust loopback 回归和 1 条 Flutter widget 回归已通过；`flutter analyze --no-pub`、手写 Rust 文件格式检查、`git diff --check`、`./backend-check.command --case info_catalog --plan`、macOS Debug 构建和严格签名校验通过。当前本地 fixture 台账为 990 通过、0 失败，其中 4 条是当前 Rust 源码摘要下的通过记录，986 条是历史源码通过记录；台账不能替代线上验收。未再次登录或发送真实校园请求，线上栏目 404 是否变化及新版 App 页面能否正常筛选仍无本轮真实证明。上文较早的“仅可按来源筛选”、986 条台账和源码摘要描述其对应时点，不代表这次改动后的当前状态。

## 2026-09-24：学期时间线与最新覆盖核对

参考 `thu-info-lib/src/lib/basics.ts` 的学期日历读取后，当前 Rust 在已证明的网络学堂会话中读取同一固定路由的当前学期和有界后续学期列表，校验 CSRF、学期 ID、日期、重复项和教学周范围；Flutter 增加只显示实时结果的学期时间线入口。新增 7 条 Rust 定向 fixture 与 Flutter 页面测试通过；`./backend-check.command --case learn_calendar --plan`、Rust lib check、定向 Flutter analyze 和 macOS Debug 构建此前通过。本次再次运行的严格 `codesign --verify --deep --strict` 与 `git diff --check` 均通过，未重跑已通过的 fixture。

定向真实只读报告 `.local/backend-check/run-20260923T222735Z-9c1c948313c4418b975a49aed2c37d4f/report.json` 的 Identity、WebVPN、Learn 会话及 `learn_calendar` 四项全部 `passed/verified`，退出码 0；日历本身 1 次 HTTP，`count=1`，代表只读到当前学期，**没有后续学期的非空样本**。该报告的 Rust 构建摘要 `8572935fc5acf8d4f678c0851b8bd7e6773a46a58858dec1b4a29d27b4134210` 与核对时的 Rust 源码一致。终端进程已退出，内存会话不可复用。此前一次交互输入错误产生的报告 `run-20260923T222409Z-4c99899e6bb04325829612ff7c924b73` 为 0 次 HTTP，未提交登录，不是校园接口失败。

现有终端验收目录为 50 项。逐项合并 89 份历史/定向报告，47 项至少有一次真实 `passed`，其余 3 项没有完整通过记录：`info_catalog` 的栏目固定路由此前返回 404，改为保留有来源证明的部分结果后尚无新 App 实测；`info_subscription_feed` 因订阅规则为 0 条而 `unverified/no_subscription_selector`；`thos_phase_steps` 因阶段事项为 0 条而缺真实步骤选择器。47/50 是跨构建覆盖并集，**不是当前构建的一轮 47 项通过**。本地 `.local/backend-regression/results.json` 记录 997 条 fixture 通过、0 失败，也不替代真实账号结果。

与“待我处理”最相关的剩余验证是：当官网有非空待办或退回事项时，同一账号、同一时刻核对 THYou 的计数和字段，并在新 Debug App 已登录的同一 Rust Runtime 中查看页面加载、空态和刷新。原 `thos_pending` 的 `count=0` 只证明当次完整读取后的空结果；它不能证明非空列表或 App 页面。首门课程作业、当前学段考试、电费缴费记录也各为 0，缺非空字段样本；新闻订阅规则、收藏新闻、THOS 草稿/抄送待阅/阶段事项均为空样本。CLI 不覆盖 App 页面、长时间会话过期续接、账号切换、进程重启恢复或需要写入的操作。核对时没有运行中的 THYou App 进程，故这些 App 行为未被补记为通过。

## 2026-09-24：学校校历读取与最新计数

对照参考 `basics.ts` 的 `getSchoolCalendarYear` 和 `getCalendarImageUrl`，Rust 增加固定 `app.cs.tsinghua.edu.cn` 来源的年份 JSON 与 JPEG 读取；年份、学期、语言和图片大小/格式均校验，重定向不跟随，全部请求经过共享 `CampusHttpTransport`。图片字节通过生成的桥接交给 Flutter，App 不直接请求图片 URL。网络学堂工作区增加“学校校历”，可切换年份、春秋学期和中英文；该入口仅在当前 Learn 服务证明下广告。当前入口还未在已登录 App 中实测。

新增 7 项 Rust 定向 fixture 均通过；Flutter 学校校历页面和服务路由定向测试通过。`./backend-check.command --case school_calendar --plan` 只列 Identity、WebVPN、Learn 会话与该新增项。真实只读报告 `.local/backend-check/run-20260923T225735Z-de82a724dd5047da83aa2b0b343bf7ad/report.json` 的四项全部 `passed/verified`，退出码 0；校历自身 2 次 HTTP，验证的是当前已发布年份的**秋季中文**图片。报告构建摘要与核对时 Rust 源码一致；终端进程退出后会话不可恢复。macOS Debug App 随后构建成功并通过严格签名校验，定向 Flutter analyze 与 `git diff --check` 通过。Debug App 进程已启动并保持运行，但本次未在其登录 Runtime 中打开校历页面，不把启动当作页面验收。

终端验收目录现为 51 项。90 份报告的跨构建覆盖并集为 48 项至少一次真实通过，未完整通过的仍是 `info_catalog`、`info_subscription_feed`、`thos_phase_steps` 三项；这**不是**当前构建一次性 48/51 通过。本地 fixture 台账为 1004 项历史/当前源码通过、0 失败，也不能代替 App 页面结果。校历的春季、英文、往年图片尚无真实请求证明；官网非空待办与新 App 页面核对仍是原问题最重要的未验收边界。

## 2026-09-24：网络学堂课程资料分类

参考本地 `thu-learn-lib` 的课程资料分类接口，Rust 增加学生/教师固定分类路径的独立读取；原始分类 ID 不跨桥，文件与分类用相同的课程绑定不透明选择器供 App 筛选。分类失败在 App 中单独显示及重试，已读资料列表仍保持可见。新增的 6 条 Rust fixture、定向 Flutter 测试、定向 analyze、macOS Debug 构建、严格签名和 `git diff --check` 均通过；生成桥接由官方生成器更新。

真实只读报告 `.local/backend-check/run-20260923T232243Z-a857859f87074d57bc00f29a2a79a7de/report.json` 的五项全部 `passed/verified`、退出码 0，首门真实课程的资料分类为 1 条，分类请求 1 次 HTTP。报告 Rust 摘要 `481d12328b88f0837203ad2bc7b730eaa346f1c418ab7a907d6c7af5f9311059` 与核对时源码一致。终端验收目录现为 52 项；91 份报告的跨构建覆盖并集为 49 项至少一次真实通过，未完整通过的仍是 `info_catalog`、`info_subscription_feed`、`thos_phase_steps`。本地 fixture 台账为 1010 项历史/当前源码通过、0 失败，不能当作当前源码全量重测。当前 Debug App 已构建并签名，但该轮终端验证进程退出后会话不可复用，也未在新 App 中点击分类筛选。非空 THOS 待办及 App 页面的验证缺口不因此改变。实现细节见 `docs/learn-file-categories-20260924.md`。
