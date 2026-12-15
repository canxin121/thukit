# INFO 门户深度审计与能力缺口分析（Gap Audit）

本文档系统记录本轮对清华大学信息门户（`info.tsinghua.edu.cn`）、学生端 308 项门户应用及老门户入口的浏览器实测结果，涵盖发现的 P0/P1 协议缺陷、Wave 2 新增原生接口、确认门户无此功能/不可用的排雷项，以及 `CampusWebViewCatalog` 的 WebView-only 边界划分。

---

## 1. 浏览器实测发现的 P0 / P1 协议 Bug 与修复方案

| 级别 | 模块 | 问题现象与根因 | 修复方案（Wave 2） |
| :-: | :--- | :--- | :--- |
| **P0** | 院系子站 (`info_department.rs`) | 旧接口 `GET /b/xxfb_fg/bmsymbb/getLmListByDwh?dwh=...` 对普通学生/教职工会话返回 **HTTP 403**，导致院系栏目列表无法拉取。 | 切换至门户前端实际使用的 `POST /b/xxfb_fg/bmsymbb/getBmmbinfo?type=zs&code={code}` 解析模板中的栏目 `lmid`、轮播图 `#lunbo`、侧栏按钮 `.btn[id="<xxid>"]` 与二维码，并配套 `getZyHref`、`getDepartmentInfo` 与 `template/more?oType=bm`。 |
| **P0** | 应用漫游与在线跳转 (`info.rs` / `info_service_hall.rs` / `info_portal_apps.rs`) | 部分应用或办事事项在 `onlineAppRedirect` 中处于 `isOnline: "no"` 状态时仅返回 `nextUrl` 而无 `roamingurl`；此外返回链接常包含 `&amp;` HTML 实体，直接跳转会导致参数失效；`roamingToApp` 缺少可选 `&bz=` 透传。 | 新增 `OnlineAppRedirectInfo` 完整解析 `isOnline`、`roamingurl` 与 `nextUrl`，统一做 HTML 实体反转义；补齐 `build_roaming_to_app_path(yyfwid, bz)` 与 `build_online_app_redirect_query`。 |
| **P0** | 服务大厅检索 (`info_service_hall.rs`) | 原实现将检索词 `wd` 放在表单体或拒绝空 `wd`，与实测 `search.js` 行为不符（`wd` 需作为 URL query 传参，且空 `wd` 用于拉取热门搜索 `djcs` 与最近搜索 `zjss`）。 | 修正 `build_service_search_request` 将 `wd` 编码至 query string；放宽 `validate_search_tips_query` 允许空字符串；同步兼容办理步骤新旧字段（`bzbt`/`bznr` 与 `bzmc`/`bzsm` 及英文字段 `bzywbt`/`bzywnr`）并补齐 `/f/wj/openNewWindow?fileId={wjid}` 预览地址。 |
| **P1** | 门户热门应用 (`info_portal_apps.rs`) | `hotApps` / `deptHotApps` 的 `tjlxm` 参数区分学生（`"11"`）与教职工（`"10"`），原先未按受众显式区分；排序键与二级分类/负责部门过滤缺少结构化构造。 | 新增 `PORTAL_HOT_APP_TYPE_STUDENT ("11")` / `PORTAL_HOT_APP_TYPE_STAFF ("10")`、排序常量（`yuzhipaixu` / `rmpx` / `szmpx`）以及 `build_app_list_query_json_ext`、`build_app_filter_scope_json`。 |
| **P1** | 活动日程 (`info_events.rs`) | `hdrc_fg/index/*` 系列视图接口缺少默认 `cjf=-1` 参数及 `hdlxm`/`fbdwnm` 筛选条件；周视图边界与月视图扁平接口（`/b/hdrc_fg/index/month`）未统一；缺少编辑订阅条件入口。 | 引入 `InfoEventFilter`、`InfoEventViewKind`、`EVENTS_DEFAULT_CJF ("-1")` 与 `week_bounds_for_date`，新增月视图扁平解析、热门标签查询及 `POST /b/info/gxfw_fg/common/editSubscribeCondition`。 |
| **P1** | 校内资讯 (`info_news.rs`) | 资讯列表缺少 `xxflid` 子分类和 `oType`（`xs`/`js`/`bm`）筛选；详情页缺少 `preview=N` 选项及关联应用/关联链接/相关近期资讯解析；缺少 AI 翻译反馈与订阅字典联动接口。 | 扩展 `list_request_with_filter` / `detail_request_with_options`，补齐 `NewsRelatedApp`/`NewsRelatedLink`/`NewsRelatedRecentItem` 及首页办公通知、学术活动、论文答辩、栏目名查询与图片代理接口。 |
| **P1** | 工作台与全局检索 (`info_workbench.rs`) | 待办分组丢失 `icon_id`/`module_id`/`todo_type` 元数据；工作台偏好设置缺乏类型化键校验；全局检索仅能单域拉取，缺少跨模块计数聚合与分类/发布单位统计。 | 补齐 `InfoWorkbenchTodoGroup` 字段，新增强类型 `InfoProfilePreferenceKey` / `InfoHomepagePreference`、工作台收藏/订阅预览卡片接口，以及 `getSearchAllSumSize` 等 10 个全站检索聚合/分面统计接口。 |

---

## 2. Wave 2 新增原生接口总览

Wave 2 在 Rust 引擎层（`thukit_engine`）围绕 INFO 门户七大子模块补齐了以下原生能力：

1. **应用漫游与会话桥接（`info.rs`）**
   - `parse_online_app_redirect_info` / `OnlineAppRedirectInfo`：完整解析 `isOnline`、`roamingurl`、`nextUrl` 及 HTML 实体反转义。
   - `build_roaming_to_app_path`：支持带可选 `bz` 参数的标准 `roamingToApp` 路径构造。
2. **校内资讯增强（`info_news.rs`）**
   - 筛选与详情增强：`list_request_with_filter`（`xxflid`/`oType`）、`detail_request_with_options`（`preview`）、关联应用/链接/近期相关资讯。
   - 首页与栏目字典：`LM_*` 高频栏目常量、`getLmmcByLmid`、今日办公通知、首页学术活动（`/b/hdrc_fg/api/xxfb/xshd`）、论文答辩（`/b/hdrc_fg/api/xxfb/lwdbhd`）、订阅联动字典（按栏目查部门 / 按部门查栏目）、校内头条图片压缩代理与 AI 翻译反馈（`/b/common/ai_translate_log/add`）。
3. **活动日程增强（`info_events.rs`）**
   - 统一筛选器 `InfoEventFilter`（`cjf` 默认 `"-1"`、`hdlxm`、`fbdwnm`）与 `InfoEventViewKind` 视图条件接口（`/b/hdrc_fg/index/{view}/condition/{hdlx,fbdw}`）。
   - 月视图扁平列表（`/b/hdrc_fg/index/month`）、周界计算 `week_bounds_for_date`、热门标签、订阅条件编辑（`/b/info/gxfw_fg/common/editSubscribeCondition`）及附件/双语字段扩展。
4. **门户应用目录增强（`info_portal_apps.rs`）**
   - 常用应用分类列表（`xsAll` 等）、应用总数查询（`/b/yyfw/vyyfwxx/info/portal_fg/common/getAppSize`）、应用详情页解析（`/f/info/portal_fg/teacher/yyfwxxappinfo`）、登录态校验（`checkLogin`）。
   - 受众区分的热门应用（学生 `"11"` / 教职工 `"10"`）、二级分类与负责部门联动过滤及排序参数支持。
5. **综合服务大厅增强（`info_service_hall.rs`）**
   - 附件在线预览（`/f/wj/openNewWindow?fileId={wjid}`）、服务事项用户反馈（`/b/service/Yzs_log_sxfk/add`）、详情访问埋点（`/b/service/yzs_sxb/addDetailLog`）、线上办理跳转（`onlineAppRedirect`）与窗口徽标/办理状态枚举解析。
6. **院系子站重构（`info_department.rs`）**
   - 基于 `getBmmbinfo?type=zs&code={code}` + `getZyHref` + `getDepartmentInfo` 重构院系模板、栏目文章、侧栏链接与轮播图解析。
   - 补齐院系分页新闻（`template/more?oType=bm`）、院系应用列表与总数（`getAppSize`）、院系月/日活动（`hdrc_fg/index/{month,day}`）与路由解析（`/f/info/route`）。
7. **工作台与全站检索（`info_workbench.rs`）**
   - 类型化个人偏好与首页偏好设置（`InfoProfilePreferenceKey`、`InfoHomepagePreference`）。
   - 工作台收藏/订阅资讯预览、收藏活动窗口计数与订阅活动预览。
   - 全站检索聚合与分面统计（`getSearchAllSumSize`、`getXnzxType`、`getXnzxFbdwType`、`getHdrcSearchType`、`getPersonalType`、`getPersonalFbdw`、`getByDwhWithYyfw` 等）。

---

## 3. 确认门户无此功能 / 不可用的排雷项

以下项目经浏览器抓包与接口实测确认，**门户本身不提供对应原生 API 或已下线/无权限**，在客户端与引擎中明确排除，避免后续重复投入：

1. **旧版频道目录接口（已退役 HTTP 404）**：历史遗留的静态频道目录接口已在门户后端下线，频道列表统一从实时资讯接口与已验证 `LM_*` 栏目常量派生。
2. **旧版院系栏目接口 `getLmListByDwh`（普通账号 HTTP 403）**：仅后台/特定管理角色可访问，普通学生与教职工会话稳定返回 403，已永久替换为 `getBmmbinfo` 模板解析路径。
3. **跨业务系统的门户层写操作**：INFO 门户作为聚合入口，对校内 300+ 独立业务系统（教务审批、财务报销、住宿申请、场馆/研读间预约、科研/资产管理等）仅提供 OAuth/OIDC/漫游跳转，**门户本身不提供统一提交或审批写入 API**。
4. **身份安全与主数据修改接口**：统一身份密码修改、全量登录日志审计、师生个人主数据维护位于独立 `AUTHWEB` 及人事/学籍主数据系统，INFO 门户不暴露对应的 JSON 写入接口。
5. **非授权角色专属工作台接口**：部分面向教职工/部门管理员的门户内部管理路由对学生账号返回空集或无权限提示，客户端按用户身份阶段裁剪展示，不对学生端强行请求教职工专属写接口。

---

## 4. WebView-only 边界划分（本轮新增 32 项，总计 78 项）

### 4.1 边界判定原则

满足以下任一条件的校园业务均保持 **WebView-only**，统一收录在 `thukit_engine::service_catalog::CANONICAL_WEBVIEW_ENTRIES`（Dart 侧 `CampusWebViewCatalog`）中，由用户本人在校方官方页面确认完成：

- **资金与支付类**：涉及学费/住宿费缴纳、电费/校园卡充值、财务报销/差旅/采购/票据下载等。
- **身份安全与主数据类**：统一身份密码修改、全量登录日志、个人信息维护、门禁数据授权等。
- **审批流与学籍学位类**：选课、成绩单/在读证明打印申请、缓考、学籍异动、学位申报、荣誉奖励、海外学习、住宿申请及补助等。
- **独立复杂 SPA / OAuth 漫游 / 老旧 HTTP 系统**：独立第三方或校内重交互平台（Git、Overleaf、录音转写、会议室/研读间/场馆预约、TUNA 镜像、IPTV、问卷、信箱等）。

### 4.2 本轮新增的 32 个高频 WebView-only 入口（#47–#78）

- **研发与 AI 工具（4 项）**：`thu_git_hosting`（清华 Git）、`thu_overleaf_latex`（清华 Overleaf）、`audio_transcription_assistant`（录音转文本及摘要助手）、`tuna_mirrors`（TUNA 开源软件镜像站）。
- **网络与 IT（2 项）**：`it_fault_repair`（信息化业务咨询和故障报修）、`eduroam_guest`（eduroam 访客系统）。
- **教务与学业审批（9 项）**：`transcript_print_apply`（打印成绩单申请）、`enrollment_cert_print_apply`（打印在读证明申请）、`deferred_exam_apply`（缓考申请）、`library_study_room_booking`（图书馆研读间/研讨间预约）、`library_borrowing_permission`（图书馆借书权限开通）、`student_honor_award_apply`（学生荣誉奖励申请系统）、`student_social_practice`（研究生社会实践）、`ideological_practice_platform`（思政实践课程平台）、`overseas_short_term_study`（学生海外学习短期项目申请）。
- **校园生活与场馆（8 项）**：`dorm_housing_apply`（国内学生住宿申请及调整）、`graduate_off_campus_subsidy`（研究生不住宿专项补助申请）、`campus_card_access_auth`（校园卡门禁数据授权申请）、`info_meeting_room_booking`（会议室预定）、`mabei_sports_competition`（马杯体育竞赛系统）、`history_museum_booking`（校史馆预约服务）、`campus_group_visit_booking`（校园参观团队预约）、`thu_iptv`（清华 IPTV 电视观看）。
- **财务、科研与公共（9 项）**：`finance_comprehensive_portal`（财务综合服务平台）、`lab_reagent_management`（试剂材料信息管理系统）、`state_assets_management`（国有资产管理系统）、`party_member_management`（党员管理）、`thu_survey_platform`（清华调查问卷系统）、`president_mailbox`（校领导信箱）、`banshi_service_search`（清华办事检索）、`personal_info_maintenance`（个人信息维护）、`authweb_full_login_log`（统一身份全量登录日志）。

> **老旧 HTTP 入口白名单说明**：在全部 78 个规范入口中，74 项强制通过 `validate_webview_target_url` 的清华域名 HTTPS 校验；仅 4 个校方尚未启用 HTTPS 的老旧系统在单元测试中被显式列入 `http://` 白名单并限定校内主机：`health_checkup_report`（`166.111.5.254`）、`archive_destination_query`（`dagdzkf.tsinghua.edu.cn`）、`student_social_practice`（`thshijian.tsinghua.edu.cn`）与 `party_member_management`（`dygl.cic.tsinghua.edu.cn`）。
