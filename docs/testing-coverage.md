# ThuKit 测试覆盖率与线上实测边界说明

本文档统计 ThuKit Rust 后端对外接口（`rust/src/sdk_api.rs`）的测试覆盖情况，包括 `thukit-check` 线上真实验收覆盖、Rust `cargo test` 离线单元测试覆盖，以及每一个未在线上实测接口的精确排除/跳过原因。

## 1. 覆盖率总览

| 维度 | 数量 | 说明 |
|---|---:|---|
| `rust/src/sdk_api.rs` 对外接口总数 | 400 | 全部 FFI / SDK 公开导出函数 |
| `thukit-check` 注册验收用例总数 | 180 | 覆盖全部只读业务域（本轮新增 6 个只读用例，并收紧 P0/P1/P2 假绿防线）与 13 个隔离自清理安全写闭环；启用 `reqs=0` 硬性防线防止静默缓存假通过 |
| `safe_writes` 隔离自清理安全写用例数 | 13 | 原 3 个（云盘 CRUD、邮箱草稿/自发信、INFO 新闻点赞切换）+ 10 个可逆/预约立即取消闭环（已升级新版体育场馆 UUID API 与研读间多房多时段探测） |
| `thukit_engine` Rust 离线单元测试数 | 425 | `cargo test -p thukit_engine --lib` 覆盖全部解析器、协议构造、高危写接口离线校验、边界错误与状态机（本轮 +20） |
| `sdk_api_contract` 契约测试数 | 11 | `cargo test --test sdk_api_contract` 覆盖 `ClientHandle` 构造边界、纯目录/静态方法契约、未登录错误码映射与参数校验（本轮 +6）；另配 `--sdk-smoke` 真机端到端桥接冒烟（16 项，本轮 +8） |
| Dart 包装层离线单元测试数 | 8 | `flutter test --no-pub`（`test/thukit_wrapper_test.dart`）覆盖 `PlatformInt64`、二次认证枚举双向映射、黄页单位类型解码（含 `PhonebookCompanyType::Other` 纯字符串及旧格式兼容）与校医院药房分类 |

## 2. `thukit-check` 线上已覆盖业务域

- **统一身份与基础会话**：`identity`、`webvpn`、`info_session`、`learn_session`、`registrar_session`、`library_session`、`electricity_session`、`campus_card_session`、`mail_session`、`cloud_libraries`。
- **网络学堂（Learn）**：学期日历、课程列表、公告、资料元数据/分类/流式下载校验、讨论列表、作业列表（含成绩字段）与作业详情、ICS 日程导出。
- **教务与研究生培养（Registrar / Program）**：课表与完整学期课表、成绩与全部已修成绩汇总、研究生英文成绩单、考试安排与单门课程考试、学籍信息、培养方案完成情况、完整培养方案、专业培养方案、培养环节与学位申请清单、论文评审/答辩与毕业预申请状态、自助打印申请记录与已完成 PDF 下载、学生证件照与校园卡照片、选课已选课程与目录检索、教学评估问卷与历史记录。
- **图书馆与电子资源（Library / Ecollection / Discover）**：区域树、楼层与当日分区、开放时段、座位查询、插座只读查询、本人座位/研读间预约记录、研读间目录、教参馆藏检索与详情、实时在馆人数与分馆座位总览、电子期刊/数据库导航与分类学科工具/详情计数、水木搜索检索范围与公开馆藏检索。
- **INFO 门户全量只读**：个人档案、工作台汇总/应用/更多待办/已办/收藏部门/消息中心与详情、登录日志、校园活动列表/月历/周历/当日/收藏/订阅/详情/摘要/点赞态与 ICS、门户应用筛选/目录/推荐/热门/收藏/点赞/菜单与全站联搜、新闻分页/来源/订阅/收藏/搜索/详情/学生频道/部门/子分类/轮播/摘要、服务大厅计数/列表/初始化/常用/收藏/搜索/详情与部门页全量只读、网上服务大厅（THOS）待办/目录/已办/草稿/抄送/阶段性事项与检索。
- **财务、校园卡、电费与体育（Finance / Card / Electricity / Sports）**：电费余额与缴费记录、校园卡账户与近七天交易、电子发票列表与只读 PDF 校验、银行代发到款台账（校内/基金会）、研究生收入对账单与收入汇总、综合财务汇总（学费/银行卡/住宿费/奖助/医保）、旧版场地资源表与本人预约、新版体育场馆信用分/历史预约与时段可用性查询。
- **云盘、邮箱与公开校园服务（Cloud / Mail / Public）**：云盘服务端信息/资料库/目录/搜索/分享/本地同步差异检测；邮箱资料/文件夹/收件箱与详情；校历、新清华学堂、就业中心宣讲与招聘、校园班车、电话黄页（一级/下级/单位检索）、校医院药品目录、后勤门户公告、校外电子资源指南、规章制度、教室楼栋与状态、档案去向、洗衣楼栋与房间。
- **隔离自清理安全写闭环（`safe_writes`，共 13 项）**：云盘隔离 CRUD、邮箱草稿/标星/自发信、INFO 新闻点赞可逆切换、INFO 工作台偏好/活动收藏/应用收藏/服务大厅收藏/部门收藏可逆切换、图书馆座位/研读间与体育场馆远期（>= 3h）预约+立即取消+二次核验等。

## 3. 未在线上实测的接口及精确排除/跳过原因

| 接口 / 能力 | 排除或跳过原因 | 离线覆盖情况 |
|---|---|---|
| `library_set_socket_state` | 修改公共设施物理状态（图书馆电源插座开关），严禁线上自动化测试 | Rust `cargo test` 离线覆盖 |
| `usereg_login / usereg_logout / usereg_logout_ip / usereg_get_balance / usereg_get_devices / usereg_get_traffic / usereg_get_captcha` | 需要网络自助图形验证码（交互输入）或涉及踢下线写操作 | Rust `cargo test` 离线覆盖 |
| `tunet_login / tunet_logout / tunet_status / tunet_flux` | 需处于校内校园网环境（`--off-campus` 校外模式跳过）；登录/下线会中断当前网络 | Rust `cargo test` 离线覆盖 |
| `campus_card_freeze / campus_card_unfreeze / campus_card_recharge / electricity_recharge` | 资金交易与校园卡挂失/解挂高危不可逆写操作 | Rust `cargo test` 离线覆盖 |
| `course_selection_add / course_selection_drop / course_selection_update_priority` | 选课/退课/志愿调整属不可逆教务高危写操作 | Rust `cargo test` 离线覆盖 |
| `assessment_submit` | 教学评估提交后不可撤销 | Rust `cargo test` 离线覆盖 |
| `self_print_submit / self_print_cancel` | 自助打印申请涉及费用/配额与教务正式记录 | Rust `cargo test` 离线覆盖 |
| `learn_submit_homework / learn_post_discussion / learn_reply_discussion` | 网络学堂提交作业/公开讨论区发帖属不可逆学术与社交写入 | Rust `cargo test` 离线覆盖 |
| `mail_send (外部收件人) / mail_delete_permanent` | 仅对自身隔离测试信执行闭环，禁止向外部收件人发信或永久删除非测试邮件 | Rust `cargo test` 离线覆盖 |
| `cloud_delete_repo / cloud_share_public_write` | 仅在隔离临时目录执行 CRUD 闭环并全量清理，禁止操作用户原有资料库 | Rust `cargo test` 离线覆盖 |
| `sports_book_venue (付费/近场) / sports_pay_order` | 涉及场馆扣费或违约风险；安全写闭环仅允许距开场 >= 3h 免费/免支付时段并立即取消 | Rust `cargo test` 离线覆盖 |
| `library_seat_reserve (近场) / library_room_book (近场)` | 安全写闭环严格限制距开场 >= 3h 且无条件清理立即取消并二次核验 | Rust `cargo test` 离线覆盖 |
| `yuketang_* (荷塘雨课堂)` | 需独立微信扫码登录态（`yuketang_session_not_present` 时优雅 Skip） | Rust `cargo test` 离线覆盖 |
| `discover_lib_personal_* (水木搜索个人借阅/预约/欠费)` | 需独立水木搜索用户 JWT（`discover_lib_user_jwt_not_present` 时优雅 Skip） | Rust `cargo test` 离线覆盖 |
| `water_user_info / water_order_*` | 需真实送水号 `THUKIT_WATER_DELIVERY_NO`；下单涉及真实配送与计费 | Rust `cargo test` 离线覆盖 |
| `logistics_authenticated_* / logistics_repair_submit` | 认证接口需后勤独立凭据/Token；报修提交属不可逆后勤工单写入 | Rust `cargo test` 离线覆盖 |
| `physical_exam_result / open_office_hours / cet_ticket_info / course_selection_wish_list` | 本科生专属教务服务，研究生账号自动识别并优雅 Skip (`undergraduate_only_service`) | Rust `cargo test` 离线覆盖 |
| `info_service_hall_submit_feedback / info_department_feedback` | 向校内职能部门提交公开反馈/工单，禁止自动化写入 | Rust `cargo test` 离线覆盖 |
| `info_events_search / info_portal_apps_search / info_recent_news (teacher 路由)` | INFO 门户 `/teacher/` 路由在学生账号下返回服务端业务拒绝，已由离线单元测试覆盖解析器与请求构造 | Rust `cargo test` 离线覆盖 |

## 4. 严格安全红线

1. 绝不在线上测试 `library_set_socket_state`（防止误操作公共座位电源）。
2. 所有预约 + 立即取消闭环强制要求距开场 **>= 3 小时**（优先明天或 >= 4 小时），并在无条件清理路径中立即取消且二次核验。
3. 所有脱敏日志与测试报告严禁写入账号、密码、Cookie、Token 及个人敏感正文。
