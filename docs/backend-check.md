# Rust 后端验收

`backend-check.command` 会先构建当前源码对应的 `thukit-check`，再直接启动真实账号的只读线上验收（不会回退到旧二进制）。账号与密码直接通过环境变量传入，仅在触发二次验证或图片验证码时在终端交互输入。

## 使用方式

```bash
export THUKIT_USERNAME="你的学号"
export THUKIT_PASSWORD="你的密码"

# 可选：网络自助账号密码与统一认证不同时再设置（默认复用上方账号密码）
# export THUKIT_USEREG_USERNAME="..."
# export THUKIT_USEREG_PASSWORD="..."

# 跑全量只读验收（默认包含网络自助）
./backend-check.command

# 定向跑指定用例（可重复，自动补齐前置依赖）
./backend-check.command --case learn_courses --case library_area_tree

# 校外网络模式（跳过校园网出口检查）
./backend-check.command --off-campus

# 查看帮助与可用参数
./backend-check.command --help
```

- 环境变量同时向后兼容 `THYOU_USERNAME` / `THYOU_PASSWORD`。
- 启动器会在编译前将凭证从构建环境中剥离，仅传递给最终的 Rust 验收程序；Rust 进程在启动日志和运行时之前读取并清除环境变量。
- 仅在需要二次认证（选择验证方式 / 输入验证码）或网络自助图片验证码时才会在终端交互提示；不会自动重发验证码，也不会执行预约、取消、支付、提交、断开等写操作。
- 构建缓存位于 `.local/backend-check-build/` 和 `rust/target/backend-check/`，脱敏报告位于 `.local/backend-check/run-*/`（均已加入 `.gitignore`）。

## 只读验收说明

- 当前不要选择 `sports_resources` 或 `sports_records`：体育场馆读取的映射外跳转目标尚未确认，保持阻断。
- 一轮真实验收只使用一个进程、一个 Rust Runtime 和共享 `CampusHttpTransport`，受统一 request gate 与服务器 `Retry-After` 管理。
- 没有真实样本、依赖失败、解析错误或服务拒绝都会保留为 `unverified`、`blocked` 或 `failed`，不会改写成空成功。
