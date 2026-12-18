<div align="center">

# ThuKit

**面向清华大学校园服务的跨平台 Rust SDK 与 Flutter FFI 插件**

[![Rustdoc](https://img.shields.io/badge/docs-Rustdoc%20Pages-660874?logo=rust&logoColor=white)](https://canxin121.github.io/thukit/)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Android%20%7C%20iOS%20%7C%20macOS%20%7C%20Windows%20%7C%20Linux-lightgrey)](#快速开始)

</div>

ThuKit 是跨平台校园应用 [THUdo](https://github.com/canxin121/thudo) 的核心底层引擎，也可以作为独立的 Rust SDK 直接接入各类命令行工具、桌面端或移动应用。它将清华大学常用校园服务的登录认证、网络请求、数据解析与本地缓存统一封装在单一的 Rust 客户端中，提供类型安全、跨五端一致的调用体验。

## 功能一览

| 模块 | 覆盖能力 |
| :--- | :--- |
| **身份与网络** | 统一身份认证（含二次验证）、校园网自助服务（在线设备与用量）、TUNet 准入观察与本地配置 |
| **教学与学业** | 网络学堂（课程、公告、作业、课件与讨论）、教务课表/成绩/考试、选课信息、培养方案、教学评估（含历史评教 `historyEvaluations`）、校历、雨课堂只读、体测成绩 |
| **信息门户（InfoPortal）** | 99 个接口覆盖门户资讯与 AI 翻译、校内活动与周/月历订阅、门户应用（热门/推荐/收藏）、师生综合服务大厅、工作台偏好与待办、院系子站、综合教务/毕业离校（成绩、学籍、照片、四六级、培养方案、论文评审与答辩、预申请与离校状态） |
| **校园与场馆** | 网上服务大厅、图书馆选座/流量/研读间、水木搜索与馆藏、空教室与教室借用申请（`myApplications`）、体育场馆预约、教参书目、校车时刻、校园扩展查询（校外电子资源、规章制度索引、教学楼概览、人事档案去向） |
| **财务与生活** | 校园一卡通（余额、流水与卡片查询）、宿舍电费与缴费记录、银行财务（9 项严格只读 GET 查询：代发、研究生收入汇总、学费/住宿费、绑定银行卡号自动脱敏、助学金、医保与综合汇总）与发票、宿舍洗衣房、订水查询 |
| **资讯与工具** | 清华学生邮箱、清华云盘、新清华学堂演出、职业发展宣讲会与招聘岗位分类/详情（`jobPostTabs` / `jobPostDetail`）、每日学业概览、公共校园接口 |

## 安全与 WebView 边界

ThuKit 明确区分只读查询与高风险变更：

- **26 个规范 WebView-only 入口（`CampusWebViewCatalog`）**：所有高风险写操作与审批流程——包括支付与学费/住宿费缴纳、校园卡写操作与扫码充值、统一身份认证密码修改、来访人员安全报备、集体户口服务、学籍/学位变更申报以及各类审批与预约流——均严格保留为 WebView-only，不提供原生写接口。
- **财务查询严格只读与脱敏**：`BankClient` 的财务与账户信息查询全部采用只读 `GET` 请求，且银行卡号在引擎层自动脱敏，不存储原始卡号。

完整接口清单与 26 项 WebView 入口见 [能力清单与 WebView 安全边界](docs/capabilities-and-webview-boundaries.md)。

## 快速开始

### 在 Rust 中使用

在 `Cargo.toml` 中引入 `thukit`：

```toml
[dependencies]
thukit = { git = "https://github.com/canxin121/thukit", package = "thukit" }
```

创建客户端并访问校园服务：

```rust
use thukit::{Client, auth::IdentityLoginRequest};

async fn demo() -> thukit::Result<()> {
    let mut client = Client::builder().build()?;
    client.auth().identity().login(IdentityLoginRequest::new("学号", "密码")).await?;

    let courses = client.learn().courses().await?;
    println!("当前课程数: {}", courses.data().courses().len());
    Ok(())
}
```

### 在 Flutter 中使用

在 `pubspec.yaml` 中通过 GitHub 仓库引用插件：

```yaml
dependencies:
  thukit:
    git:
      url: https://github.com/canxin121/thukit.git
      ref: main
```

```dart
import 'package:thukit/thukit.dart';

final client = await ThuKit.createClient();
final auth = await client.auth.status();
final schedule = await client.registrar.semesterSchedule();
final webviewFlows = await CampusWebViewCatalog.entries();
```

## 文档

完整的模块架构、类型说明、缓存策略、存储与安全边界以及示例代码均通过 `cargo doc` 生成并部署在 GitHub Pages：

👉 **[查看在线 Rustdoc API 文档](https://canxin121.github.io/thukit/)**

- [能力清单与 WebView 安全边界](docs/capabilities-and-webview-boundaries.md)
- [双账号 Auth 与本地校园网连接设计](docs/auth-account-network-design.md)
- [Rust 库说明](rust/README.md)

本地预览 Rustdoc：

```bash
cargo doc --manifest-path rust/Cargo.toml --no-deps --open
```

## 仓库结构

- `rust/`（单库 crate `thukit`） — 面向外部调用者的公开 Rust SDK、核心协议/会话与缓存引擎及 `flutter_rust_bridge` FFI 桥接层
  - `rust/src/{core,auth,runtime,services}/` — 核心基础层、认证会话、运行时调度与校园业务服务模块
  - `rust/tests/` — 集成测试与 FFI 契约测试（在 `rust/` 下通过 `cargo test --tests` 运行；单元测试通过 `cargo test --lib` 运行）
  - `rust/examples/thukit_check/` — 终端真实验收工具（通过 `cargo build --example thukit_check` 构建）
- `lib/` — Flutter Dart 公共封装与 `CampusWebViewCatalog`
- `android/`、`ios/`、`macos/`、`windows/`、`linux/` — Flutter 五端插件胶水代码

## 相关项目与许可

- 前端应用：[THUdo](https://github.com/canxin121/thudo)
- 开源许可：采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可协议
