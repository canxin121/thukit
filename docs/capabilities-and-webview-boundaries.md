# ThuKit 能力清单与 WebView 安全边界

本文档总结 `thukit`（Rust SDK）、`thukit_engine` 与 Flutter Dart 客户端（`ThuKitClient` / `CampusWebViewCatalog`）已接入的核心原生业务能力、已知门户接口边界以及高风险写操作的 WebView 安全边界策略。

## 1. 核心原生能力模块

以下核心业务能力已在 `thukit_engine`、`thukit::Client`、FRB 桥接层与 Dart 客户端中完整打通（全部经统一身份认证与既有会话/传输层调度）：

| Dart 客户端 | Rust 模块 / 入口 | 覆盖能力与方法 |
| :--- | :--- | :--- |
| `InfoPortalClient` | `client.info_portal()` | **资讯**：`aiTranslateNews`、`newsDepartments`、`newsSubcategories`、`newsBanner`、`recentNews`、`newsMedia` 等<br>**活动**：`eventWeekCalendar`、`eventAttachmentUrl`、`eventMedia`、`favoriteEventsByDay`、`favoriteEventsByMonth` 等<br>**门户应用**：`recommendedApps`、`hotApps`、`deptHotApps`、`selfLikedApps`、`recordSearchHistory` 等<br>**服务大厅**：`serviceSearchTips`、`serviceDepartments`、`serviceHallNotices` 等<br>**工作台**：`setProfilePreference`、`setPortalLanguage`、`commonServicesList` 等<br>**院系子站**：`departmentInfo`、`departmentRotations`、`departmentColumns`、`isDepartmentFavorite`、`addDepartmentFavorite`、`removeDepartmentFavorite` 等<br>**综合教务 / 毕业离校 ZHJW/BYLX**：`allCompletedGrades`、`studentStatusInfo`、`studentPhotoBytes`、`openOfficeHours`、`cetTicketInfo`、`majorTrainingPlan`、`thesisReviewStatus`、`thesisDefenseInfo`、`graduationPreApplyStatus`、`graduationClearanceStatus` |
| `BankClient` | `client.bank()` | **严格只读 GET + 银行卡号自动脱敏**：`ledger`、`graduateIncome`、`tuitionPaymentInfo`、`bankAccountInfo`、`dormFeeInfo`、`stipendAidQuery`、`graduateIncomeSummary`、`medicalInsuranceInfo`、`financeComprehensiveSummary` |
| `ClassroomsClient` | `client.classrooms()` | `buildings`、`availability`、`myApplications`（教学楼、教室空闲状态与我的借用申请） |
| `AssessmentClient` | `client.assessment()` | `list`、`form`、`submit`、`historyEvaluations`（教学评估问卷、提交与历史记录） |
| `CareerClient` | `client.career()` | `todayFairs`、`dayEvents`、`jobPosts`、`jobPostTabs`、`jobPostDetail`（宣讲会与招聘岗位） |
| `CampusExtrasClient` | `client.campus_extras()` | `offCampusEresources`（校外电子资源入口）、`regulationsIndex`（规章制度索引）、`teachingBuildingRoomsOverview`（教学楼教室概览）、`archiveDestinationOverview`（人事档案去向概览） |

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
- **已知门户不提供原生 API 的排除项**：旧版静态频道目录接口（404）与旧版院系栏目接口 `getLmListByDwh`（普通账号 403）不予调用；INFO 门户不提供跨 300+ 下游业务系统的统一提交/审批写 API，也不暴露统一身份改密或师生主数据修改 JSON 接口；教职工/管理员专属路由按用户身份阶段裁剪，不对学生账号强行请求。
- **财务查询严格只读与卡号脱敏**：`BankClient` 所有财务/学费/住宿费/助学金/医保/银行账户查询均严格采用只读 `GET` 请求；涉及银行卡号或账号的字段在引擎层经 `mask_bank_card_number` 自动脱敏（保留前后少量字符用于识别，绝不存储或透传原始完整卡号）。
- **认证与本地存储边界**：统一身份（`Identity`）与网络自助（`SelfService`）保持双账号域隔离；校园网连接资料（`client.network.profiles`）仅作本机连接配置，不构成第三个 Auth 会话。
- **老旧 HTTP 入口白名单**：所有规范 WebView 入口默认强制通过 `validate_webview_target_url` 的清华域名 HTTPS 校验；仅 4 个校方尚未启用 HTTPS 的老旧系统显式列入校内主机 `http://` 白名单：`health_checkup_report`（`166.111.5.254`）、`archive_destination_query`（`dagdzkf.tsinghua.edu.cn`）、`student_social_practice`（`thshijian.tsinghua.edu.cn`）与 `party_member_management`（`dygl.cic.tsinghua.edu.cn`）。

## 3. `CampusWebViewCatalog`（78 个规范 WebView-only 入口）

Dart 侧通过 `CampusWebViewCatalog.entries()` 与 `CampusWebViewCatalog.urlFor(flowKey)` 查询，底层由 `thukit_engine::service_catalog::CANONICAL_WEBVIEW_ENTRIES` 维护：

| # | Flow Key | 分类 | 名称 |
| :-: | :--- | :--- | :--- |
| 1 | `electricity_recharge` | Campus | 宿舍电费充值 |
| 2 | `campus_card_qr_topup` | CampusCard | 校园卡扫码充值 |
| 3 | `sports_online_payment` | Campus | 体育场馆在线支付 |
| 4 | `hospital_registration` | Campus | 校医院挂号 |
| 5 | `hospital_reimbursement` | Campus | 校医院公费医疗报销 |
| 9 | `tuition_and_dorm_payment` | Campus | 学费与住宿费缴纳 |
| 10 | `account_password_change` | Identity | 统一身份认证密码修改 |
| 11 | `electronic_fee_hall` | Campus | 电子收费大厅 |
| 12 | `tuition_invoice_portal` | Campus | 学费与住宿费电子发票 |
| 13 | `visitor_temporary_report` | Campus | 临时来访报备 |
| 14 | `visitor_relatives_report` | Campus | 亲友来访人员报备 |
| 15 | `hukou_service` | Campus | 集体户口服务 |
| 16 | `campus_complaint_portal` | Campus | 校园接诉即办 |
| 17 | `learning_consult_booking` | Learning | 学习发展中心咨询预约 |
| 18 | `learning_workshop_booking` | Learning | 学习发展中心工作坊预约 |
| 19 | `teaching_building_study_room` | Learning | 教学楼研讨间预约 |
| 20 | `health_checkup_report` | Campus | 校医院健康体检查询 |
| 21 | `campus_regulations_search` | Information | 清华大学规章制度检索 |
| 22 | `personal_data_archive` | Information | 师生个人数据档案系统 |
| 23 | `its_user_service` | Network | 信息化用户服务与软件资源 |
| 24 | `archive_destination_query` | Campus | 人事档案去向查询 |
| 25 | `career_procedures` | Campus | 个人就业手续办理 |
| 26 | `degree_application` | Academic | 研究生学位申报 |
| 27 | `info_ai_assistant` | AI & Compute | INFO 门户 AI 助手 |
| 28 | `service_hall_offline_map` | Service Hall | 综合服务大厅线下导览图 |
| 29 | `graduate_course_selection` | Academic | 研究生选课系统 |
| 30 | `graduate_status_change` | Academic | 研究生学籍异动申报 |
| 31 | `scholarship_aid_apply` | Finance | 奖助学金申请 |
| 32 | `finance_reimbursement` | Finance | 财务自助报销系统 |
| 33 | `finance_travel_platform` | Finance | 清华差旅服务平台 |
| 34 | `finance_approval_system` | Finance | 财务审批系统 |
| 35 | `procurement_platform` | Finance | 采购与招投标平台 |
| 36 | `research_management_system` | Research | 科研管理系统 |
| 37 | `tech_transfer_system` | Research | 成果转化与知识产权系统 |
| 38 | `lab_safety_system` | Research | 实验室安全管理系统 |
| 39 | `equipment_sharing_platform` | Research | 仪器设备共享平台 |
| 40 | `campus_facility_booking` | Campus Life | 会议室与校园场地预约 |
| 41 | `foreign_affairs_system` | Campus Life | 因公出国境与外事系统 |
| 42 | `deepseek_campus_service` | AI & Compute | 校园 DeepSeek 大模型服务 |
| 43 | `campus_compute_platform` | AI & Compute | 校级高性能计算平台 |
| 44 | `student_activity_apply` | Campus Life | 学生活动与社团审批 |
| 45 | `second_transcript_portal` | Academic | 第二成绩单系统 |
| 46 | `electronic_bill_download` | Finance | 电子票据与发票下载 |
| 47 | `thu_git_hosting` | Learning | 代码托管服务/清华 Git |
| 48 | `thu_overleaf_latex` | Learning | 在线协作 LaTeX/清华 Overleaf |
| 49 | `audio_transcription_assistant` | Learning | 录音转文本及摘要助手 |
| 50 | `tuna_mirrors` | Network | 开源软件下载 TUNA 镜像站 |
| 51 | `it_fault_repair` | Network | 信息化业务咨询和故障报修 |
| 52 | `eduroam_guest` | Network | eduroam 访客系统 |
| 53 | `transcript_print_apply` | Academic | 打印成绩单申请 |
| 54 | `enrollment_cert_print_apply` | Academic | 打印在读证明申请 |
| 55 | `deferred_exam_apply` | Academic | 缓考申请 |
| 56 | `library_study_room_booking` | Library | 图书馆研读间/研讨间预约 |
| 57 | `library_borrowing_permission` | Library | 图书馆借书权限开通 |
| 58 | `student_honor_award_apply` | Academic | 学生荣誉奖励申请系统 |
| 59 | `student_social_practice` | Academic | 研究生社会实践 |
| 60 | `ideological_practice_platform` | Learning | 思政实践课程平台 |
| 61 | `overseas_short_term_study` | Academic | 学生海外学习短期项目申请 |
| 62 | `dorm_housing_apply` | Campus | 国内学生住宿申请及调整 |
| 63 | `graduate_off_campus_subsidy` | Campus | 研究生不住宿专项补助申请 |
| 64 | `campus_card_access_auth` | CampusCard | 校园卡门禁数据授权申请 |
| 65 | `info_meeting_room_booking` | Campus | 会议室预定 |
| 66 | `mabei_sports_competition` | Campus | 马杯体育竞赛系统 |
| 67 | `history_museum_booking` | Campus | 校史馆预约服务 |
| 68 | `campus_group_visit_booking` | Campus | 校园参观团队预约 |
| 69 | `thu_iptv` | Campus | 清华 IPTV 电视观看 |
| 70 | `finance_comprehensive_portal` | Campus | 财务综合服务平台 |
| 71 | `lab_reagent_management` | Academic | 试剂材料信息管理系统 |
| 72 | `state_assets_management` | Campus | 国有资产管理系统 |
| 73 | `party_member_management` | Campus | 党员管理 |
| 74 | `thu_survey_platform` | Information | 清华调查问卷系统 |
| 75 | `president_mailbox` | Information | 校领导信箱 |
| 76 | `banshi_service_search` | Information | 清华办事检索 |
| 77 | `personal_info_maintenance` | Identity | 个人信息维护 |
| 78 | `authweb_full_login_log` | Identity | 统一身份全量登录日志 |
