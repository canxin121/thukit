# 2026-09-19 后续修复：教务与电费

> 迁移说明（2026-10-02）：本篇保留的运行命令与结果均为当时历史记录，不是当前可执行指引或当前服务证明；THYou 的 `.local` 报告、日志与设备数据未迁移。当前工具、case 和验证规则见 [TsinghuaKit 后端验收指南](backend-check.md)。

本次针对真实验收 `run-20260919T035936Z-320828c32b9e405aa375d46462a45477`，不是前一轮 `025737Z`。

## 已核验的现场信息

该报告构建摘要为 `727922b1aac6c1ea8ec357798104c675fbe44ffc98d3f0700448b01dd22ced0f`，与前次交付一致。结果为 22 passed、2 failed、6 blocked、4 skipped。设备信任登记、教室周状态和请求出口观察已经实际通过，本次不重跑这些已通过业务项。

教务的三次 HTTP 分发为 Learn 票据 POST 200、票据消费 GET 302、落地 GET 200，随后失败；日历请求尚未发出。底层返回的 `registrar_session_expired` 未进入日志闭合词表，导致具体原因被隐藏成 `session`。这不是新增密码或验证码失败，也不能仅凭 HTTP 200 断言教务业务可用。

电费的三次请求为余额页、目标身份页面、一次身份凭证提交。提交返回 HTTP 200，随后日志明确记为 `electricity_callback_uri_rejected`，最后却被上层改成 `electricity_identity_rejected`。因此已确认的是客户端回调 URI 校验拒绝，不应提示成密码失败。现场回调原文没有保存；不能声称已看到具体 URL、ticket 或查询参数。

## 教务改用参考 WebVPN 流程

前次运行把 `thu-learn-lib` 的直连 ALL_ZHJW 交换方案用于 WebVPN。它确实是该库的真实协议，但与 `thu-info-app` 的 WebVPN 日历方案不同。后者通过已有 INFO 会话调用 onlineAppRedirect，使用本科 `287C0C6D90ABB364CD5FDF1495199962` 或研究生 `BEABB32641DC4EC3510B048BAF42471A`，再进入固定教务映射并读取日历。

本次 WebVPN runtime 接入这两个参考选择器，以 INFO 漫游为唯一选定的教务建会话路径；不先消费失败的 ALL_ZHJW 票据，也不在错误后自动切换另一条认证链。独立 `RegistrarSessionOrchestrator` 的直连协议保持不变。

`runtime_registrar_auth.rs` 在请求前检查用户绑定、INFO/Identity/Registrar 的同一个 Cookie transport 和固定教务映射；跳转成功之后仍要求正确 endpoint、JSONP callback、日期范围与记录解析。合法空日历可证明会话，普通 HTML 或失败页面不可。随后沿用既有成绩、考试与概览源码，不伪造数据。

同一登录上下文对这条认证链的失败会合并保存。未知消费结果或取消后的依赖调用不能重放票据；只有新的显式登录/重置才清除该状态。失败只清理 Registrar，不清除已证明的 Learn、INFO 或统一认证会话。

安全日志增加 `registrar_info_roaming` 与 `registrar_calendar_proof` 两个固定阶段；修复 `registrar_session_expired` 和相关网络错误码被吞掉的问题，不记录返回页、URL 查询或凭证。

同时区分真正的请求失败与响应解码失败，后者使用 `registrar_response_decode`，不再把所有 transport 包装错误都叫作网络故障。

参考代码已实际在合成 I/O 环境执行：`thu-info-lib/src/lib/schedule.ts::getPrimary`、`core.ts::roam`、`parseUrl`。结果和源码摘要见审计目录的 `reference-oracle.json`。

## 电费回调：路径不再被误当作来源

对一个已通过固定来源验证的绝对 URL，`//default.aspx` 可以是它的路径。但把这段路径重新交给 `Url::join` 或当作裸 broker URI，会把它误解成网络地址。原实现直接拒绝这类情况；该缺陷在本机测试中复现为与现场相同的 `electricity_callback_uri_rejected`。

现在这类绝对路径使用参考 `parseUrl` 的固定 WebVPN 映射转换，保留双斜杠与票据转义，不作为新 hostname 解析。裸 broker 中的 `uri=//其他地址` 仍拒绝；来源、映射、默认端口、控制字符和编码检查不放宽。

另一类可复现问题是内层业务查询使用 scheme/host/port 字段。现在仅接受仍指向 myhome、标准协议/端口且不重复的提示，并把整个业务 URI 编码为单个外层值。外层路由参数不得重复，不能由内层字段覆盖请求来源。外部 host、未知端口、矛盾提示和控制字符继续拒绝。

这两类修复都有合成复现，但原日志没有 URL 正文，不能断言现场一定是哪一类。新增的 checked callback 选择接口将保留具体拒绝原因，而不是再把本地 URI 拒绝误写为身份认证失败。

只有实际余额读取与解析成功才建立电费业务证明；单纯身份成功页、映射跳转或 HTTP 200 都不算通过。未新增自动验证码发送、重复身份提交或支付操作。

## 失败复验

用最新报告选择，而不是重新运行不带参数的全量计划：

```bash
cd /Volumes/Rc20/Projects/thyou
./backend-check.command --retry-failed \
  .local/backend-check/run-20260919T035936Z-320828c32b9e405aa375d46462a45477/report.json
```

加上 `--plan` 可只预览而不登录。该报告对应 14 个检查项：两个失败服务、被阻塞的业务读取及本轮必要依赖；不会重测教室、TUNet、图书馆、校园卡、INFO 新闻或已通过的课程公告。必要的登录与服务证明仍需在新进程建立，历史 passed 不能充当 Cookie 或当前服务证明。

四个 USEREG 跳过项仍不自动加入。设备指纹与信任功能保持前次实现，本次没有读取或替换已登记设备标识。

## 验证范围与证据

本次最终结果：19 项新增专项回归均为 passed，累计保留台账为 467 passed、0 failed；原有 448 条记录逐项比较未改变，没有重复执行。专项用例按新增/失败筛选分批完成，各次源码摘要与失败历史保留在台账，累计数字不是本次执行了 467 项测试。

实际终端 `--build-only` 和使用最新报告的 `--plan --retry-failed` 均退出 0；计划包含 14 项，排除本次真实报告已经通过的教室、TUNet、图书馆和校园卡。构建摘要与当前 Rust 源码一致：`02f9f76ff2e0b2fd32f573fd5b843def67c370e5d452a5e9ec24b468ba1770a1`。构建成功不等于新的真实账号验收，原 report.json/report.md 没有被修改。

本次先加入四个新复现用例，修复前均失败。后续仅执行本次新增或失败用例；历史 448 条 passed 台账保持不变。测试包括 INFO 漫游两种学籍、完整教务证明、成绩与考试读取、错误/账号/来源/transport 隔离、失败去重，以及电费完整回调、余额证明和外层参数安全。

中间曾因新增测试夹具的 `String`/`&str` 类型不匹配而编译失败，未把该次编译记为测试通过。后续 18 项中 17 项通过，一项组合测试报告本地 handoff transport 失败；失败记录保留，补充固定诊断及合成请求定位后仅复验失败项，并新增响应解码分类测试。最终状态以实际台账为准，不删除中间失败记录。

组合测试复验通过；先前那一次本机 handoff 失败的具体原因没有得到独立确认，不把它描述成一个已定位、已修复的线上网络故障。

审计目录：`.local/backend-repair-20260919-followup/`。包含修改前源码、原报告 SHA-256、历史回归台账备份、参考 Oracle、baseline.log、专项验证和终端构建日志、最终 source-changes.patch 与 verification-summary.json。

这里的本地测试不等于新的真实校园验收；没有替用户登录或发送验证码，没有改变网络设置、Flutter 或生成桥接，也没有重打包/启动 App。最终测试数量、构建退出码和旧文件完整性以 `verification-summary.json` 的实际记录为准。
