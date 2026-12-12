# run-123904：学期表头兼容与显式环境变量验收

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

## 已有真实证据

原报告：`.local/backend-check/run-20260921T123904Z-cbb6ce57f34e4c59af9f7b9cf56b919a/report.json`。

原结果 28 通过、1 失败、5 跳过；唯一失败是 `registrar_grades`，原报告保持不变。结构日志给出 `actual_columns=8`、`row_count=2`、`header_fields=5`、`header_mask=31`。位图表示课程号、课程名、学分、成绩及绩点已识别，缺少学期字段识别。没有在日志中保存原始表头文字、成绩正文或账号，因此不能仅凭位图确认实际上游使用了哪一个学期标签。

## 学期标签处理

`rust/src/registrar_grade_grid.rs` 在原严格语义表头绑定之外增加明确的学期同义标签：学年学期、学年度学期、选课学期、课程学期，以及限定的开课/选课/修读学年学期形式。只对这种学年与学期标签之间的顿号、逗号、斜线进行规范化；不改变真实成绩值，也不把学年、日期或任意包含“学期”的未知字段当作已确认学期。

仍拒绝重复/歧义学期字段，完整执行现有账号、学段、表头、跨度和数据行校验。新增 `header_term_kind` 只输出 source-owned 类别（如 `academic_year_term`），不输出原始表头或成绩。

以上是对明确静态缺口的兼容修复，不是本次真实账号已经通过的声明。需要用下述环境变量命令取得新的真实报告。

## 环境变量入口

明确设置 `THYOU_USERNAME`、`THYOU_PASSWORD` 后：

```bash
cd /Volumes/Rc20/Projects/thyou
REPORT="$PWD/.local/backend-check/run-20260921T123904Z-cbb6ce57f34e4c59af9f7b9cf56b919a/report.json"

# 不读取凭证认证，只看计划
./backend-check.command --credentials-env --plan --retry-failed "$REPORT"

# 明确授权本轮计划与一次主登录，不需要交互终端
./backend-check.command --credentials-env --yes --retry-failed "$REPORT"
```

凭证变量由用户当前 shell、IDE 或 CI 注入；无需修改源码或创建 `.env` 文件。用完可在调用者 shell 执行 `unset THYOU_USERNAME THYOU_PASSWORD`。不要将真实值写入可共享脚本、Git、报告或命令历史。

复验只包含 Identity、门户、学堂会话、教务会话和成绩，共五项。不会重跑图书馆、校园卡、作业、新闻、电费等已通过业务。

### 授权和退出规则

- 默认交互模式保持不变，仍拒绝管道密码或命令行密码参数。
- 环境变量必须与 `--credentials-env --yes` 配合；缺失、超长或带非法控制字符的输入在登录之前失败，不回显。
- Python 启动器先从自身环境剥离两个变量，使 Cargo、rustc 和其他构建子进程不继承凭证；只向最终 Rust 验收进程提供本次变量。
- Rust 同步启动阶段读取并移除变量，再初始化日志和运行时。凭证分别按次消费，内存包装使用 zeroize；不保存密码、Cookie 或一次性票据用于下一轮登录。
- `--yes` 不是“同意所有提示”，不授权发送/提交验证码。学校实际要求二次认证或图片验证码时，环境变量模式明确停止该认证流程，不反复重登。
- `--trust-device` 单独授权设备登记，默认仍复用稳定设备标识但不重新登记。它不会绕过学校验证要求。
- `--allow-target-password` 单独允许校园卡的当前目标密码表单消费一次凭证；不是任意提示都能索取密码。
- USEREG 图片验证码流程仍需默认交互模式；环境变量模式不接受 `--include-usereg`。

实现：`rust/src/bin/terminal_check/env_auth.rs`、`rust/src/bin/thyou_check.rs`、`tools/backend_check.py`。

## 本轮验证范围

已执行 3 项 grade parser 回归、4 项 Rust 环境凭证用例、3 项 Python 构建环境剥离用例、6 项不发网络请求的可执行程序 smoke 用例，共 16 项。未重跑历史已通过项。构建和最终结果保存在 `.local/backend-fix-run123904/`。

远程执行通道拒绝直接提交聊天中的凭证，且当前远程进程没有用户预设的两个环境变量，因此本轮**没有进行真实登录或真实成绩请求**。没有把凭证写到本地文件作为替代，也没有从其他应用或浏览器获取会话。后续真实结果需要用户在自己的环境中运行上述命令。


## 最终构建

最终 Rust 格式检查、终端程序构建、五项环境变量复验计划、macOS Debug 构建和 deep/strict 应用签名检查均通过；构建前后源码指纹一致，原真实报告未改写。16 项本地新检查通过。真实账号登录未执行，不能将这些结果当成真实成绩通过。最终摘要见 `.local/backend-fix-run123904/completion-summary.json`。
