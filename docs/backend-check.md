# Rust 后端验收

TsinghuaKit owns the backend-check workflow. `backend-check.command` builds the current Rust verifier offline and locked, then passes its arguments to `tsinghua-kit-check`; it never falls back to an older binary after a failed build. Runtime checks use the Rust runtime and shared `CampusHttpTransport`.

## 保留的验收入口

当前仅保留使用真实账号、密码和验证码进行真实请求的只读验收。Rust、Dart、Python 的离线测试、测试夹具、本地回归和性能回归脚本已移除；历史文档中的离线测试命令及通过数量仅作历史记录。

```bash
# 仅构建当前源码，不登录、不请求校园接口
./backend-check.command --build-only

# 预览计划，不登录、不请求校园接口
./backend-check.command --plan --skip-usereg --case physical_exam_result

# 在自己的交互终端输入账号、密码和需要的验证码
./backend-check.command
```

构建文件位于忽略的 `.local/backend-check-build/` 和 `rust/target/backend-check/`；真实验收的脱敏报告位于 `.local/backend-check/`。不要将它们提交到 Git，或用历史通过记录替代当前源码和真实服务的验收结果。源码摘要覆盖 Rust verifier、examples、`rust/crates/**` 及 Cargo manifests/lockfile。

`tools/backend_live.py` 和 `rust/examples/` 中的真实登录示例也予以保留；常规完整验收统一使用 `backend-check.command`。

## 只读线上验收

银行到款年表没有任何 `<option>` 时，Reference 返回空列表；当前解析器按此显示为空账单。图书馆座位样本先选择今日的有效区域，今日没有时再读取明日区域；日期窗口中优先选择今天仍开放的时段，否则选择明日有效时段。上述筛选只用于只读样本选择，不会触发预约。

先预览计划，不登录、不请求校园接口：

```bash
./backend-check.command --plan --skip-usereg \
  --case library_area_tree \
  --case program_completion \
  --case physical_exam_result \
  --case assessment_list --case assessment_form \
  --case invoice_list --case invoice_document \
  --case bank_payment_ledger --case bank_foundation_ledger \
  --case reserves_search --case reserves_detail \
  --case library_room_catalog --case library_room_records \
  --case library_reservations \
  --case library_day_segments --case library_seats --case library_socket_status
```

确认计划只含这些目标及必要依赖后，可在交互终端运行同一命令并去掉 `--plan`。若运行环境没有 TTY，可从本地 secret manager 将 `THYOU_USERNAME` 和 `THYOU_PASSWORD` 注入当前进程环境，并在命令上额外指定 `--credentials-env --yes`；不要把实际值写入命令行、`.env` 文件、仓库或报告。这个显式模式绕过 TTY 检查，只把凭证交给最终 Rust verifier，不传给 Cargo；Rust 在 logger/runtime 启动前读取并移除凭证。若缺少任一变量，验收会在登录前停止。`--yes` 只确认开始本轮验收，不代表同意发送验证码、信任设备或执行网络自助服务。不要加 `--network-only` 或 `--include-usereg`；`--skip-usereg` 明确排除 SelfService/USEREG 交互。`--case` 可重复指定，Rust 会自动补入 Identity、门户和 INFO 等必要依赖。

当前不要选择 `sports_resources` 或 `sports_records`：体育读取的映射外 redirect destination 尚未被确认，直到目的地建立证据前保持阻断。

一轮真实验收只使用一个进程、一个 Rust Runtime 和共享 transport；读请求受统一 request gate 与服务器 `Retry-After` 管理。每个验收项由 runner 调用一次。对 Reference `default` 策略的只读业务读取，首个读取失败后 Rust 最多经 allowlisted INFO roaming 建立目标 session 并重试该读取一次；fallback 也通过同一 transport 和 request gate，handoff 本身只执行一次，结果不明确时不重放。不会自动重登主 Identity 账号或重发验证码；下文三类目标 Identity app 恢复按各自受限路径执行。业务操作保持只读；`library_reservations` 仅读取当前账号已有的预约记录，不调用预约或取消接口。不要选择预约创建、取消、支付、提交、断开或其他写操作。没有真实样本、依赖失败、解析错误或服务拒绝都必须保留为 `unverified`、`blocked` 或 `failed`，不能改写成空成功。

教参、图书馆本人预约记录和 CAB 研读间使用参考库 `thu-info-lib` 固定版本 `1dd651b331d2401caa016e141ad12d00ca5375e6` 的 Identity 目标恢复路径；它们不是 INFO roaming selector。教参和图书馆预约记录使用各自固定的 Identity login payload，并只在各自业务读被分类为需要身份恢复时启动一次 handoff。CAB 先读取 `/ic-web/auth/address`，只接受精确 CAB 主机或本身 CAB WebVPN mapping 下的地址；CAB 主机返回的路径在重基到固定 mapping 前会校验长度、转义和路径逃逸。响应链只允许固定 CAB mapping、安全解析的 WebVPN mapping、配置 Identity origin 下 `/do/off/ui/auth/` 路径及 allowlisted OAuth route；最终 login-form 还须通过有界 app id 校验。CAB 账户探针要求恢复或 `userInfo.pid` 不匹配时也会走这条恢复路径，登录后必须再次确认 `pid` 等于当前 Identity 用户。CAB catalog/records 读若报告可恢复的身份问题，最多恢复并重读一次。目标 handoff 可在安全 WebVPN mapping 或配置好的 `/login` shell 页面结束导航，但导航结果本身不证明目标服务会话；只有目标读取和账号绑定证明成功后，才清除该目标的一次性 handoff / retained-credential 标记。使用留存凭证仍要求此前明确启用；不信任设备，不自动发送验证码。

自动重定向默认必须留在同一 WebVPN mapping。唯一窄例外是教学评估 mapping 的路径前缀从 `/https/<mapping>/…` 转到 `/http/<mapping>/…`：原始请求必须是 GET 或 HEAD，token 必须完全匹配，源路径和目标路径都必须经解码校验后仍位于该 mapping 内。此例外不授权 POST、其他 mapping、跨源跳转或路径逃逸；体育场馆离开其 mapping 的跳转仍会被阻止。

交互模式仅在终端输入账号、密码及用户主动选择的验证码；环境变量模式仅使用进程级 `THYOU_USERNAME` / `THYOU_PASSWORD`。不要将凭证贴入聊天、命令参数、环境文件、仓库、日志或报告。环境变量仍会短暂存在于进程环境中，应由本机 secret manager 提供，并在运行后清除；不要启用设备信任或目标密码选项，除非另有明确授权。验收报告为脱敏数据，保存在 `.local/backend-check/run-*/`；本次进程退出后，内存会话不可复用。旧报告只作为历史证据，不证明当前源码或当前服务状态。

## 迁移说明

2026-10-02 起，后端验收工具和其文档归 TsinghuaKit。复制过来的历史文档保留当时的报告摘要和 THYou 路径作为来源记录；用户指定的脱敏 Markdown 报告已迁入 TsinghuaKit `.local/backend-check/`，未指定的原 App `.local` 原始报告、日志和设备标识未迁移，也不作为当前验收证据。当前命令以本文为准。本次清理范围为 TsinghuaKit，THUdo App 仓库的测试不在此范围。
