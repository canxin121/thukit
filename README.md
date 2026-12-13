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
| **教学与学业** | 网络学堂（课程、公告、作业、课件与讨论）、教务课表/成绩/考试、培养方案、教学评估、校历、雨课堂只读、体测成绩 |
| **校园与场馆** | 网上服务大厅、图书馆选座与研读间、水木搜索与馆藏、空教室查询、体育场馆预约、教参书目、校车时刻 |
| **财务与生活** | 校园一卡通（余额、流水与卡片管理）、宿舍电费与缴费记录、银行财务与发票、宿舍洗衣房、订水查询 |
| **资讯与工具** | 信息门户资讯与收藏、清华学生邮箱、清华云盘、新清华学堂演出、职业发展宣讲会、每日学业概览 |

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
```

## 文档

完整的模块架构、类型说明、缓存策略、存储与安全边界以及示例代码均通过 `cargo doc` 生成并部署在 GitHub Pages：

👉 **[查看在线 Rustdoc API 文档](https://canxin121.github.io/thukit/)**

本地预览文档：

```bash
cargo doc --manifest-path rust/Cargo.toml -p thukit --no-deps --open
```

## 仓库结构

- `rust/crates/thukit/` — 面向外部调用者的公开 Rust SDK
- `rust/crates/thukit-engine/` — 核心协议适配、会话与缓存引擎
- `rust/crates/thukit-app-bridge/` — `flutter_rust_bridge` FFI 桥接层
- `android/`、`ios/`、`macos/`、`windows/`、`linux/` — Flutter 五端插件胶水代码

## 相关项目与许可

- 前端应用：[THUdo](https://github.com/canxin121/thudo)
- 开源许可：采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可协议
