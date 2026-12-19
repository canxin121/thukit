# Rust 后端全量真实验收

`backend-check.command` 会先通过 `cargo build --example thukit_check` 构建当前源码对应的 `thukit_check` 示例程序（位于 `rust/examples/thukit_check/`），再直接启动真实账号的线上全量验收（不会回退到旧二进制）。全量验收覆盖全部只读业务模块与隔离自清理的安全写操作闭环（具体清单可通过 `--list-cases` 实时查看）。账号与密码直接通过环境变量传入，仅在触发二次验证或图片验证码时在终端交互输入。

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

默认全量验收包含一组不碰用户原有数据、自动清理/恢复原状的安全写闭环（`--group safe_writes`，如需跳过可加 `--read-only`），代表性用例包括：

1. **`cloud_crud_sandbox`（清华云盘完整增删改查）**：在可写非加密资料库根目录创建唯一临时目录 `/__thukit_check_<uuid>` → 上传小文本 → 下载并校验字节一致 → 重命名 → 创建分享链接并校验 → 删除分享链接 → 删除文件 → 删除临时目录并校验已清除；任意中间步骤失败也会执行收尾清理。
2. **`mail_write_sandbox`（清华邮箱草稿/标星/自发测试信）**：保存带唯一标识的测试草稿 → 读回校验 → 标星/取消标星/标已读 → 永久删除草稿；若确认本人清华邮箱地址，则向自己发送一封带唯一标识的测试邮件，随后自动删除发件副本与收件箱副本。
3. **`info_like_toggle_sandbox`（INFO 门户点赞/收藏可逆闭环）**：查询原始状态 → 切换一次并验证生效 → 无条件立即恢复原始状态。

高风险不可逆写操作（校园卡挂失/限额、宿舍改密、网络学堂交作业、公共座位物理电源开关 `library_set_socket_state` 等）严格禁止线上自动执行，由 Rust 离线单测覆盖。

## 验收原则与测试入口

- 一轮真实验收只使用一个进程、一个 Rust Runtime 和共享 `CampusHttpTransport`，受统一 request gate 与服务器 `Retry-After` 管理。
- 没有真实样本、依赖失败、解析错误或服务拒绝都会保留为 `unverified`、`blocked`、`skipped` 或 `failed`，不会改写成空成功。
- 启用 `reqs=0` 硬性防线：所有需要实网验收的用例强制使用 `Refresh` 策略且校验真实 HTTP 请求数 > 0，消除空 `Passed(None)` 与本地缓存假通过。
- 支持 `--sdk-smoke` 模式：直接通过 `ClientHandle` FFI 桥接层复用持久会话执行真机端到端冒烟校验。
- 离线单元测试位于 `rust/src/{core,auth,runtime,services}/`（在 `rust/` 目录下通过 `cargo test --lib` 运行），集成与 FFI 契约测试位于 `rust/tests/`（`cargo test --tests`），Dart 包装层测试位于 `test/`（`flutter test`）。
