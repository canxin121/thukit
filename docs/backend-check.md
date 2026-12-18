# Rust 后端全量真实验收

`backend-check.command` 会先通过 `cargo build --example thukit_check` 构建当前源码对应的 `thukit_check` 示例程序（位于 `rust/examples/thukit_check/`），再直接启动真实账号的线上全量验收（不会回退到旧二进制）。全量验收覆盖 **132 项**（全部只读业务模块 + 隔离自清理的安全写操作闭环）。账号与密码直接通过环境变量传入，仅在触发二次验证或图片验证码时在终端交互输入。

## 使用方式

```bash
export THUKIT_USERNAME="你的学号"
export THUKIT_PASSWORD="你的密码"

# 网络自助账号（非学号）与密码，验证网络自助用例时单独设置
# export THUKIT_USEREG_USERNAME="..."
# export THUKIT_USEREG_PASSWORD="..."

# 跑全量验收（默认包含全部只读项 + 隔离自清理写闭环 + 网络自助）
./backend-check.command

# 查看全部分组与验收项（无需账号密码）
./backend-check.command --list-cases

# 按业务域分组验收（可重复，自动补齐前置依赖）
./backend-check.command --group public        # 全部公开接口（无需账号密码）
./backend-check.command --group cloud         # 清华云盘只读 + 隔离增删改查闭环
./backend-check.command --group mail          # 清华邮箱漫游 + 只读 + 草稿/自发信自清理闭环
./backend-check.command --group info          # INFO 门户全量接口 + 点赞可逆闭环
./backend-check.command --group safe_writes   # 仅跑隔离自清理写闭环

# 仅跑只读项（跳过隔离写闭环）
./backend-check.command --read-only

# 定向跑指定用例（可重复，自动补齐前置依赖）
./backend-check.command --case cloud_crud_sandbox --case info_workbench_summary

# 校外网络模式（跳过校园网出口检查）
./backend-check.command --off-campus

# 仅复验上次报告中的未通过项
./backend-check.command --retry-failed .local/backend-check/run-.../report.json

# 查看帮助与可用参数
./backend-check.command --help
```

- 环境变量同时向后兼容 `THYOU_USERNAME` / `THYOU_PASSWORD`；运行纯公开分组（`--group public`）时无需设置账号密码。
- 启动器会在编译前将凭证从构建环境中剥离，仅传递给最终的 Rust 验收程序；Rust 进程在启动日志和运行时之前读取并清除环境变量。
- 仅在需要二次认证（选择验证方式 / 输入验证码）或网络自助图片验证码时才会在终端交互提示；不会自动重发验证码。
- 构建缓存位于 `.local/backend-check-build/` 和 `rust/target/backend-check/`，脱敏报告位于 `.local/backend-check/run-*/`（均已加入 `.gitignore`）。

## 隔离自清理写验收说明

默认全量验收包含以下 **3 项不碰用户原有数据、自动清理/恢复原状** 的写操作真实验收（如需跳过可加 `--read-only`）：

1. **`cloud_crud_sandbox`（清华云盘完整增删改查）**：在可写非加密资料库根目录创建唯一临时目录 `/__thukit_check_<uuid>` → 上传小文本 → 下载并校验字节一致 → 重命名 → 创建分享链接并校验 → 删除分享链接 → 删除文件 → 删除临时目录并校验已清除；任意中间步骤失败也会执行收尾清理。
2. **`mail_write_sandbox`（清华邮箱草稿/标星/自发测试信）**：保存带唯一标识的测试草稿 → 读回校验 → 标星/取消标星/标已读 → 永久删除草稿；若确认本人清华邮箱地址，则向自己发送一封带唯一标识的测试邮件，随后自动删除发件副本与收件箱副本。
3. **`info_like_toggle_sandbox`（INFO 新闻点赞可逆闭环）**：查询首条新闻当前点赞状态 → 切换一次并验证生效 → 无条件立即恢复原始状态。

高风险不可逆写操作（图书馆/研读间/体育场馆预约取消、校园卡挂失/限额、宿舍改密、网络学堂交作业等）仍严格禁止线上自动执行，由 Rust 协议单测覆盖。

## 验收原则

- 一轮真实验收只使用一个进程、一个 Rust Runtime 和共享 `CampusHttpTransport`，受统一 request gate 与服务器 `Retry-After` 管理。
- 没有真实样本、依赖失败、解析错误或服务拒绝都会保留为 `unverified`、`blocked`、`skipped` 或 `failed`，不会改写成空成功。

## 验收规模与分组说明（最新）

- 当前注册验收用例总数：**174 项**（含本轮新增 8 个只读用例与 `safe_writes` 隔离自清理安全写闭环 **13 项**）。
- 新增 `--sdk-smoke` 模式：直接通过 `ClientHandle` FFI 桥接层复用持久会话执行 8 项真机端到端冒烟校验（`auth_status`、`overview_day`、`learn_courses`、`learn_homework_grades`、`info_user_profile_json`、`info_workbench_summary_json`、`cloud_server_info_json`、`campus_bus_live_or_fallback_json`）。
- 启用 `reqs=0` 硬性防线：所有需要实网验收的用例强制使用 `Refresh` 策略且校验真实 HTTP 请求数 > 0，消除空 `Passed(None)` 与本地缓存假通过。
- 新增 8 个只读用例：`learn_homework_grades`、`info_workbench_previews`、`info_search_facets`、`info_student_news_extras`、`info_events_wave2`、`info_portal_apps_wave2`、`info_xjg_and_meeting_rooms`、`academic_graduate_personal_plan`。
- 严禁在线上测试 `library_set_socket_state`（修改公共座位物理电源开关状态）；详细接口覆盖矩阵及未在线上实测接口的排除/跳过原因见 [`docs/testing-coverage.md`](./testing-coverage.md)。
- 离线单元测试位于单库 `thukit` crate 的 `rust/src/{core,auth,runtime,services}/`（在 `rust/` 目录下通过 `cargo test --lib` 运行），另含 `rust/tests/` 下的集成与 FFI 契约测试（通过 `cargo test --tests` 运行）。
