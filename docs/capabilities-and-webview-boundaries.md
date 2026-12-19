# ThuKit 能力清单与 WebView 安全边界

本文档总结 `thukit`（Rust SDK）与 Flutter Dart 客户端（`ThuKitClient` / `CampusWebViewCatalog`）已接入的完整原生业务能力、已知门户接口边界以及高风险写操作的 WebView 安全边界策略。

## 1. 原生业务能力全景

所有原生业务能力均在 Rust `thukit::Client`、FRB 桥接层（`rust/src/sdk_api.rs`）与 Dart 客户端（`lib/src/*.dart`）中完整打通，统一经由身份认证与共享会话/传输层调度：

| 业务域 | Dart 客户端 | 核心能力覆盖 |
| :--- | :--- | :--- |
| **认证与网络** | `IdentityAuthClient`、`SelfServiceClient`、`WebViewClient` | 统一身份登录/二次认证/受信设备、网络自助（USEREG）账号/设备/用量与显式 `DeviceRef` 下线、TUNet 校园网与本地连接资料、免登录安全 WebView 会话准备 |
| **概览与课表** | `OverviewClient`、`RegistrarClient`、`CalendarClient` | 今日校园概览、学期课表/自定义日程增删改与课程关联、成绩查询（本科/研究生/全部已修）、考试安排、校历与周次 |
| **学业与课程** | `LearnClient`、`YuketangClient`、`ProgramClient`、`CourseSelectionClient`、`AssessmentClient`、`CourseScoreClient` | 网络学堂（课程/公告/资料/作业/讨论/ICS）、雨课堂（课程/课件/公告/作业）、培养方案与培养环节、选课目录与已选课程、教学评估与历史记录、课程成绩统计 |
| **图书馆与水木搜索** | `DiscoverLibClient`、`LibraryClient`、`LibraryRoomClient`、`LibraryTrafficClient`、`ReservesClient`、`TeachingStudyRoomClient` | 水木搜索（中文馆藏地、索书号、在线全文/详情链接、Alma 实时复本与布局图、我的借阅续借/预约取消）、图书馆座位与预约、研读间预约、在馆人数与分馆座位、教参检索、教学楼研讨间 |
| **INFO 门户与办事** | `InfoPortalClient`、`NewsClient`、`ServiceHallClient` | 校内资讯（分类/部门/AI 翻译/订阅/搜索）、校园活动（月/周/日历与订阅）、门户应用目录/热门/推荐/收藏、综合服务大厅、院系子站、工作台与全站检索、综合教务/毕业离校（ZHJW/BYLX）、网上服务大厅（THOS） |
| **财务与校园生活** | `BankClient`、`InvoiceClient`、`CampusCardClient`、`ElectricityClient`、`WaterClient`、`LaundryClient`、`SportsClient`、`PhysicalExamClient`、`ClassroomsClient` | **财务严格只读 GET + 卡号脱敏**（代发台账/研究生收入/学费/住宿费/奖助/医保/银行账户）、电子发票与 PDF 下载、校园卡余额与流水、宿舍电费、宿舍订水、洗衣机状态、体育场馆与预约、体测成绩、空教室与借用申请 |
| **云盘、邮箱与公共服务** | `CloudClient`、`MailClient`、`CareerClient`、`HallClient`、`CampusBusClient`、`PublicCampusClient`、`CampusExtrasClient`、`ExperienceClient` | 清华云盘（资料库/文件/搜索/分享/同步）、清华邮箱（收件箱/详情/草稿/发信）、就业宣讲与招聘、新清华学堂演出、校园班车、电话黄页/校医院药品/后勤公告、校外电子资源/规章制度/档案去向 |

### INFO 门户引擎层协议约定

- **应用漫游与在线跳转（`info.rs`）**：通过 `OnlineAppRedirectInfo` 完整解析 `isOnline`、`roamingurl`、`nextUrl` 并做 HTML 实体反转义；`roamingToApp` 支持可选 `bz` 参数。
- **校内资讯（`info_news.rs`）**：支持 `xxflid` / `oType` 过滤、`preview` 详情选项、关联应用/链接/近期相关资讯解析、首页办公通知/学术活动/论文答辩卡片、订阅联动字典、图片压缩代理与 AI 翻译反馈。
- **活动日程（`info_events.rs`）**：统一 `InfoEventFilter`（默认 `cjf=-1`）与各视图筛选条件接口，支持月视图扁平列表、周界计算、热门标签与订阅条件编辑（`editSubscribeCondition`）。
- **门户应用（`info_portal_apps.rs`）**：区分学生（`"11"`）/教职工（`"10"`）热门应用受众类型，支持常用应用分类列表、总数查询、应用详情页解析、登录校验与二级分类/负责部门过滤。
- **服务大厅（`info_service_hall.rs`）**：检索词 `wd` 通过 query string 传参（空词用于热搜提示），兼容新旧办理步骤与双语字段，支持附件在线预览（`openNewWindow`）、服务反馈与详情访问日志。
- **院系子站（`info_department.rs`）**：使用 `getBmmbinfo` 模板解析 + `getZyHref` 侧栏链接（普通账号访问旧版 `getLmListByDwh` 会返回 HTTP 403），支持院系分页新闻、院系应用列表/总数及院系月/日活动。
- **工作台与全站检索（`info_workbench.rs`）**：支持待办分组元数据、强类型个人/首页偏好设置、工作台收藏/订阅预览卡片，以及跨模块全站检索总数与分面计数接口。

## 2. 安全与边界策略

- **高风险写操作严格保留为 WebView-only**：涉及资金支付、学费/住宿费结算、校园卡写操作/充值、统一身份认证密码修改、来访人员安全报备、集体户口办理、学籍/学位变更与申报以及各类人工审批流，均**不提供**原生 SDK 写入接口，统一通过 `CampusWebViewCatalog` 跳转到校方官方页面由用户本人确认操作。
- **已知门户不提供原生 API 的排除项**：旧版静态频道目录接口（404）与旧版院系栏目接口 `getLmListByDwh`（普通账号 403）不予调用；INFO 门户不提供跨下游业务系统的统一提交/审批写 API，也不暴露统一身份改密或师生主数据修改 JSON 接口；教职工/管理员专属路由按用户身份阶段裁剪，不对学生账号强行请求。
- **财务查询严格只读与卡号脱敏**：`BankClient` 所有财务/学费/住宿费/助学金/医保/银行账户查询均严格采用只读 `GET` 请求；涉及银行卡号或账号的字段在 Rust 层经 `mask_bank_card_number` 自动脱敏（保留前后少量字符用于识别，绝不存储或透传原始完整卡号）。
- **认证与本地存储边界**：统一身份（`Identity`）与网络自助（`SelfService`）保持双账号域隔离；校园网连接资料（`client.network.profiles`）仅作本机连接配置，不构成第三个 Auth 会话。
- **老旧 HTTP 入口白名单**：所有规范 WebView 入口默认强制通过 `validate_webview_target_url` 的清华域名 HTTPS 校验；仅 4 个校方尚未启用 HTTPS 的老旧系统显式列入校内主机 `http://` 白名单：`health_checkup_report`（`166.111.5.254`）、`archive_destination_query`（`dagdzkf.tsinghua.edu.cn`）、`student_social_practice`（`thshijian.tsinghua.edu.cn`）与 `party_member_management`（`dygl.cic.tsinghua.edu.cn`）。

## 3. `CampusWebViewCatalog`（74 个规范 WebView-only 入口）

Dart 侧通过 `CampusWebViewCatalog.entries()` 与 `CampusWebViewCatalog.urlFor(flowKey)` 查询，底层由 `thukit::core::service_catalog::CANONICAL_WEBVIEW_ENTRIES` 维护：

| # | Flow Key | 分类 | 名称 |
| :-: | :--- | :--- | :--- |
| 1 | `electricity_recharge` | Campus | 宿舍电费充值 |
| 2 | `campus_card_qr_topup` | CampusCard | 校园卡扫码充值 |
| 3 | `sports_online_payment` | Campus | 体育场馆在线支付 |
| 4 | `hospital_registration` | Campus | 校医院挂号 |
| 5 | `hospital_reimbursement` | Campus | 校医院公费医疗报销 |
| 6 | `tuition_and_dorm_payment` | Campus | 学费与住宿费缴纳 |
| 7 | `account_password_change` | Identity | 统一身份认证密码修改 |
| 8 | `electronic_fee_hall` | Campus | 电子收费大厅 |
| 9 | `tuition_invoice_portal` | Campus | 学费与住宿费电子发票 |
| 10 | `visitor_temporary_report` | Campus | 临时来访报备 |
| 11 | `visitor_relatives_report` | Campus | 亲友来访人员报备 |
| 12 | `hukou_service` | Campus | 集体户口服务 |
| 13 | `campus_complaint_portal` | Campus | 校园接诉即办 |
| 14 | `learning_consult_booking` | Learning | 学习发展中心咨询预约 |
| 15 | `learning_workshop_booking` | Learning | 学习发展中心工作坊预约 |
| 16 | `teaching_building_study_room` | Learning | 教学楼研讨间预约 |
| 17 | `health_checkup_report` | Campus | 校医院健康体检查询 |
| 18 | `campus_regulations_search` | Information | 清华大学规章制度检索 |
| 19 | `personal_data_archive` | Information | 师生个人数据档案系统 |
| 20 | `its_user_service` | Network | 信息化用户服务与软件资源 |
| 21 | `archive_destination_query` | Campus | 人事档案去向查询 |
| 22 | `career_procedures` | Campus | 个人就业手续办理 |
| 23 | `degree_application` | Academic | 研究生学位申报 |
| 24 | `info_ai_assistant` | Information | 清小搭 AI 问答 |
| 25 | `service_hall_offline_map` | Campus | 师生综合服务大厅线下导览 |
| 26 | `graduate_course_selection` | Academic | 研究生选课 |
| 27 | `graduate_status_change` | Academic | 研究生学籍异动与登记表 |
| 28 | `scholarship_aid_apply` | Academic | 奖助学金申请 |
| 29 | `finance_reimbursement` | Campus | 自助报账系统 |
| 30 | `finance_travel_platform` | Campus | 差旅服务平台 |
| 31 | `finance_approval_system` | Campus | 财务审批系统 |
| 32 | `procurement_platform` | Campus | 校内采购服务平台 |
| 33 | `research_management_system` | Academic | 科研信息管理系统 |
| 34 | `tech_transfer_system` | Academic | 技术转移管理系统 |
| 35 | `lab_safety_system` | Campus | 实验室安全管理 |
| 36 | `equipment_sharing_platform` | Academic | 大型仪器共享服务平台 |
| 37 | `campus_facility_booking` | Campus | 校园通用预约服务 |
| 38 | `foreign_affairs_system` | Campus | 外事项目管理系统 |
| 39 | `deepseek_campus_service` | Learning | 清华 DeepSeek 服务 |
| 40 | `campus_compute_platform` | Learning | 校内算力平台 |
| 41 | `student_activity_apply` | Campus | 学生活动申请 |
| 42 | `second_transcript_portal` | Academic | 第二成绩单系统 |
| 43 | `electronic_bill_download` | Campus | 电子票据下载 |
| 44 | `thu_git_hosting` | Learning | 代码托管服务/清华 Git |
| 45 | `thu_overleaf_latex` | Learning | 在线协作 LaTeX/清华 Overleaf |
| 46 | `audio_transcription_assistant` | Learning | 录音转文本及摘要助手 |
| 47 | `tuna_mirrors` | Network | 开源软件下载 TUNA 镜像站 |
| 48 | `it_fault_repair` | Network | 信息化业务咨询和故障报修 |
| 49 | `eduroam_guest` | Network | eduroam 访客系统 |
| 50 | `transcript_print_apply` | Academic | 打印成绩单申请 |
| 51 | `enrollment_cert_print_apply` | Academic | 打印在读证明申请 |
| 52 | `deferred_exam_apply` | Academic | 缓考申请 |
| 53 | `library_study_room_booking` | Library | 图书馆研读间/研讨间预约 |
| 54 | `library_borrowing_permission` | Library | 图书馆借书权限开通 |
| 55 | `student_honor_award_apply` | Academic | 学生荣誉奖励申请系统 |
| 56 | `student_social_practice` | Academic | 研究生社会实践 |
| 57 | `ideological_practice_platform` | Learning | 思政实践课程平台 |
| 58 | `overseas_short_term_study` | Academic | 学生海外学习短期项目申请 |
| 59 | `dorm_housing_apply` | Campus | 国内学生住宿申请及调整 |
| 60 | `graduate_off_campus_subsidy` | Campus | 研究生不住宿专项补助申请 |
| 61 | `campus_card_access_auth` | CampusCard | 校园卡门禁数据授权申请 |
| 62 | `mabei_sports_competition` | Campus | 马杯体育竞赛系统 |
| 63 | `history_museum_booking` | Campus | 校史馆预约服务 |
| 64 | `campus_group_visit_booking` | Campus | 校园参观团队预约 |
| 65 | `thu_iptv` | Campus | 清华 IPTV 电视观看 |
| 66 | `finance_comprehensive_portal` | Campus | 财务综合服务平台 |
| 67 | `lab_reagent_management` | Academic | 试剂材料信息管理系统 |
| 68 | `state_assets_management` | Campus | 国有资产管理系统 |
| 69 | `party_member_management` | Campus | 党员管理 |
| 70 | `thu_survey_platform` | Information | 清华调查问卷系统 |
| 71 | `president_mailbox` | Information | 校领导信箱 |
| 72 | `banshi_service_search` | Information | 清华办事检索 |
| 73 | `personal_info_maintenance` | Identity | 个人信息维护 |
| 74 | `authweb_full_login_log` | Identity | 统一身份全量登录日志 |
