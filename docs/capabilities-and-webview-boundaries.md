# ThuKit 能力清单与 WebView 安全边界

本文档总结当前 `thukit`（Rust SDK）、`thukit_engine` 与 Flutter Dart 客户端（`ThuKitClient` / `CampusWebViewCatalog`）已接入的核心业务能力、Wave 1 新增接口以及高风险写操作的安全边界策略。

## 1. Wave 1 新增能力（53 个接口）

以下 53 个接口已在 `thukit_engine`、`thukit::Client`、FRB 桥接层与 Dart 客户端中完整打通（全部经统一身份认证与既有会话/传输层调度）：

| Dart 客户端 | Rust 模块 / 入口 | 新增数（总计） | 覆盖能力与方法 |
| :--- | :--- | :---: | :--- |
| `InfoPortalClient` | `client.info_portal()` | +38（共 99） | **资讯（6）**：`aiTranslateNews`、`newsDepartments`、`newsSubcategories`、`newsBanner`、`recentNews`、`newsMedia`<br>**活动（5）**：`eventWeekCalendar`、`eventAttachmentUrl`、`eventMedia`、`favoriteEventsByDay`、`favoriteEventsByMonth`<br>**门户应用（5）**：`recommendedApps`、`hotApps`、`deptHotApps`、`selfLikedApps`、`recordSearchHistory`<br>**服务大厅（3）**：`serviceSearchTips`、`serviceDepartments`、`serviceHallNotices`<br>**工作台（3）**：`setProfilePreference`、`setPortalLanguage`、`commonServicesList`<br>**院系子站（6）**：`departmentInfo`、`departmentRotations`、`departmentColumns`、`isDepartmentFavorite`、`addDepartmentFavorite`、`removeDepartmentFavorite`<br>**综合教务 / 毕业离校 ZHJW/BYLX（10）**：`allCompletedGrades`、`studentStatusInfo`、`studentPhotoBytes`、`openOfficeHours`、`cetTicketInfo`、`majorTrainingPlan`、`thesisReviewStatus`、`thesisDefenseInfo`、`graduationPreApplyStatus`、`graduationClearanceStatus` |
| `BankClient` | `client.bank()` | +7（共 9） | **严格只读 GET + 银行卡号自动脱敏**：`tuitionPaymentInfo`、`bankAccountInfo`、`dormFeeInfo`、`stipendAidQuery`、`graduateIncomeSummary`、`medicalInsuranceInfo`、`financeComprehensiveSummary`（原有 `ledger`、`graduateIncome`） |
| `ClassroomsClient` | `client.classrooms()` | +1（共 3） | `myApplications`（我的教室借用申请查询；原有 `buildings`、`availability`） |
| `AssessmentClient` | `client.assessment()` | +1（共 4） | `historyEvaluations`（历史教学评估记录；原有 `list`、`form`、`submit`） |
| `CareerClient` | `client.career()` | +2（共 5） | `jobPostTabs`、`jobPostDetail`（招聘岗位分类标签与详情；原有 `todayFairs`、`dayEvents`、`jobPosts`） |
| `CampusExtrasClient` | `client.campus_extras()` | +4（共 4） | `offCampusEresources`（校外电子资源入口）、`regulationsIndex`（规章制度索引）、`teachingBuildingRoomsOverview`（教学楼教室概览）、`archiveDestinationOverview`（人事档案去向概览） |

## 2. 安全与边界策略

- **高风险写操作严格保留为 WebView-only**：涉及资金支付、学费/住宿费结算、校园卡写操作/充值、统一身份认证密码修改、来访人员安全报备、集体户口办理、学籍/学位变更与申报以及各类人工审批流，均**不提供**原生 SDK 写入接口，统一通过 `CampusWebViewCatalog` 跳转到校方官方页面由用户本人确认操作。
- **财务查询严格只读与卡号脱敏**：`BankClient` 新增的 7 项财务/学费/住宿费/助学金/医保/银行账户查询均严格采用只读 `GET` 请求；涉及银行卡号或账号的字段在引擎层经 `mask_bank_card_number` 自动脱敏（保留前后少量字符用于识别，绝不存储或透传原始完整卡号）。
- **认证与本地存储边界**：统一身份（`Identity`）与网络自助（`SelfService`）保持双账号域隔离；校园网连接资料（`client.network.profiles`）仅作本机连接配置，不构成第三个 Auth 会话。

## 3. `CampusWebViewCatalog`（46 个规范 WebView-only 入口）

Dart 侧通过 `CampusWebViewCatalog.entries()` 与 `CampusWebViewCatalog.urlFor(flowKey)` 查询，底层由 `thukit_engine::service_catalog::CANONICAL_WEBVIEW_ENTRIES` 维护（原有 26 项 + Wave 2 新增 20 项）：

| # | Flow Key | 分类 | 名称 |
| :-: | :--- | :--- | :--- |
| 1 | `electricity_recharge` | Campus | 宿舍电费充值 |
| 2 | `campus_card_qr_topup` | CampusCard | 校园卡扫码充值 |
| 3 | `sports_online_payment` | Campus | 体育场馆在线支付 |
| 4 | `hospital_registration` | Campus | 校医院挂号 |
| 5 | `hospital_reimbursement` | Campus | 校医院公费医疗报销 |
| 6 | `logistics_93001_repair` | Campus | 后勤93001报修 |
| 7 | `logistics_93001_dining` | Campus | 后勤93001餐饮服务 |
| 8 | `logistics_93001_hotel_booking` | Campus | 后勤93001接待住宿预订 |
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
