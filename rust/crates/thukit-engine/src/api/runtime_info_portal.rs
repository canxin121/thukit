//! Runtime orchestration for INFO Portal (`gxfw_fg`, `hdrc_fg`, `portal_fg`,
//! `xjgfwcx`) workbench, campus events, portal apps, department guide, news
//! enhancements, and `zhjw` graduate read-only views.
//!
//! All HTTP traffic is routed strictly through [`InfoSessionAdapter`] and
//! [`CampusHttpTransport`]. State-changing operations use single-shot
//! `post_portal_write` (`execute_once_exclusive`) without retries.

use super::*;
use crate::{
    info_events::{
        EVENTS_ADD_FAVORITE_PREFIX, EVENTS_ALL_PATH, EVENTS_DEL_FAVORITE_PREFIX,
        EVENTS_DETAIL_PATH, EVENTS_FAVORITE_FUTURE_PATH, EVENTS_FAVORITE_PAST_PATH,
        EVENTS_FILTER_CATEGORY_PATH, EVENTS_FILTER_DEPARTMENT_PATH, EVENTS_SEARCH_PATH,
        InfoEventCategoryOption, InfoEventDepartmentOption, InfoEventDetail, InfoEventItem,
        InfoEventPage, build_events_search_payload, export_event_to_ics, parse_event_categories,
        parse_event_departments, parse_event_detail_html, parse_event_write_result,
        parse_events_page,
    },
    info_extras_read::{
        CampusHeadlineItem, GraduateProgressOverview, InfoStudentNewsChannel, NEWS_CAROUSEL_PATH,
        NEWS_STUDENT_CHANNELS_PATH, SelfPrintApplication, ZHJW_GRAD_PROGRESS_PATH,
        ZHJW_SELF_PRINT_ENROLLMENT_JSON_PATH, ZHJW_SELF_PRINT_TRANSCRIPT_JSON_PATH,
        news_add_like_path, news_del_like_path, parse_campus_headlines,
        parse_graduate_progress_html, parse_self_print_applications, parse_student_news_channels,
    },
    info_portal_apps::{
        DEPT_GUIDE_LEFT_PATH, DEPT_GUIDE_PHONEBOOK_PATH, DepartmentGuideUnit,
        DepartmentPhoneEntry, PORTAL_APP_ALL_STUDENT_PATH, PORTAL_APP_FILTERS_PATH,
        PORTAL_APP_SEARCH_PATH, PORTAL_SEARCH_SUGGEST_HISTORY_PATH, PORTAL_SEARCH_TAG_SUGGEST_PATH,
        PortalAppCategoryGroup, PortalAppEntry, PortalAppFilters, PortalSearchSuggestions,
        build_add_favorite_path, build_app_search_payload, build_del_favorite_path,
        parse_department_guide_units, parse_department_phonebook, parse_portal_app_filters,
        parse_portal_apps_grouped, parse_portal_apps_list, parse_portal_write_result,
        parse_search_suggestions, parse_tag_suggestions,
    },
    info_session::InfoSessionError,
    info_workbench::{
        InfoLoginLogEntry, InfoPortalMessageDetail, InfoPortalMessagePage, InfoWorkbenchApp,
        InfoWorkbenchSummary, WORKBENCH_CALENDAR_PATH, WORKBENCH_DEADLINE_LIST_PATH,
        WORKBENCH_FAVORITE_APPS_PATH, WORKBENCH_FREQUENT_APPS_PATH, WORKBENCH_LAST_LOGIN_PATH,
        WORKBENCH_LOGIN_LOG_PATH, WORKBENCH_MSG_MARK_READ_PATH, WORKBENCH_MSG_PAGE_LIST_PATH,
        WORKBENCH_MSG_UNREAD_COUNT_PATH, WORKBENCH_MSG_UNREAD_FIVE_PATH, WORKBENCH_TODO_LIST_PATH,
        favorite_apps_query, mark_message_read_params, message_page_query, message_view_path,
        parse_academic_calendar_state, parse_last_login_time, parse_login_log_html,
        parse_message_detail_html, parse_message_page, parse_unread_message_count,
        parse_unread_messages_five, parse_workbench_apps, parse_workbench_deadlines,
        parse_workbench_todo_groups, parse_write_result,
    },
};

fn validate_safe_path_segment(field: &str, value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.chars().any(char::is_control)
        || trimmed.contains(['/', '\\', '?', '#', '&', ' '])
        || trimmed.contains("..")
    {
        return Err(format!("invalid {field}"));
    }
    Ok(trimmed.to_owned())
}

#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
impl CampusRuntime {
    /// Ensures a live, proven INFO session is available on this runtime and
    /// returns the authenticated [`UserIdentity`].
    async fn ensure_info_portal_session(&mut self) -> Result<UserIdentity, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_reader_session(&user).await?;
        if self.info_adapter.is_none() {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }
        Ok(user)
    }

    fn map_info_portal_error(&mut self, operation: &'static str, error: InfoSessionError) -> String {
        if matches!(error, InfoSessionError::LoginRequired) {
            self.invalidate_service_session(ServiceId::Info);
        }
        self.record_business_failure("info", operation, info_failure_code(&error))
    }

    async fn info_post_form(
        &mut self,
        operation: &'static str,
        path: &str,
        form: &[(&str, &str)],
        query: &[(&str, &str)],
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        adapter
            .post_portal_form(&self.coordinator, path, form, query)
            .await
            .map_err(|err| self.map_info_portal_error(operation, err))
    }

    async fn info_post_json(
        &mut self,
        operation: &'static str,
        path: &str,
        json_body: &str,
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        adapter
            .post_portal_json(&self.coordinator, path, json_body)
            .await
            .map_err(|err| self.map_info_portal_error(operation, err))
    }

    async fn info_get_page(
        &mut self,
        operation: &'static str,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        adapter
            .get_portal_page(&self.coordinator, path, query)
            .await
            .map_err(|err| self.map_info_portal_error(operation, err))
    }

    async fn info_post_write(
        &mut self,
        operation: &'static str,
        path: &str,
        form: &[(&str, &str)],
        query: &[(&str, &str)],
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        adapter
            .post_portal_write(&self.coordinator, path, form, query)
            .await
            .map_err(|err| self.map_info_portal_error(operation, err))
    }

    /// Fetches a `zhjw` page over WebVPN using the shared authenticated
    /// transport, establishing the Registrar session if needed.
    async fn zhjw_get_page(
        &mut self,
        operation: &'static str,
        relative_path: &str,
    ) -> Result<String, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_reader_session(&user).await?;

        if !self.service_session_is_proven(ServiceId::Registrar) {
            if self.learn_source.is_some() {
                self.establish_registrar_runtime(&user).await?;
            } else {
                // Establish a registrar roaming session directly via INFO when
                // Learn has not yet been initialized.
                let selector = registrar_auth::calendar_selector(self.stage);
                if let Some(info) = self.info_adapter.as_ref() {
                    let _ = info.additional_roaming(selector).await;
                }
            }
        }

        let mut base_url = self
            .info_adapter
            .as_ref()
            .map(|info| info.config().webvpn_base_url.clone())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;
        let mapping = Url::parse(REGISTRAR_WEBVPN_BASE_URL).expect("static zhjw mapping");
        base_url.set_path(mapping.path());
        base_url.set_query(None);
        base_url.set_fragment(None);

        let target = base_url
            .join(relative_path.trim_start_matches('/'))
            .map_err(|err| self.record_error(format!("{operation}: {err}")))?;

        let transport = self.identity.transport().clone();
        let request = transport
            .client()
            .get(target)
            .build()
            .map_err(|err| self.record_error(format!("{operation}: {err}")))?;
        let response = transport
            .execute_once(transport.client(), request)
            .await
            .map_err(|err| self.record_error(format!("{operation}: {err}")))?;
        let status = response.status();
        if !status.is_success() {
            return Err(self.record_error(format!("{operation}: HTTP {status}")));
        }
        let body = crate::telemetry::timing::read_text(response)
            .await
            .map_err(|err| self.record_error(format!("{operation}: {err}")))?;
        Ok(body)
    }

    // -----------------------------------------------------------------------
    // 1. Workbench
    // -----------------------------------------------------------------------

    /// Loads the aggregated INFO workbench snapshot (`xl`, `todo/xtList`,
    /// `deadline/list`, `msg/unReadCount`, `msg/unReadlist/five`, `zjdlsj`).
    pub async fn load_info_workbench_summary(&mut self) -> Result<InfoWorkbenchSummary, String> {
        self.ensure_info_portal_session().await?;

        let cal_body = self
            .info_post_form("info_workbench_calendar", WORKBENCH_CALENDAR_PATH, &[], &[])
            .await?;
        let calendar = parse_academic_calendar_state(&cal_body).ok();

        let todo_body = self
            .info_post_form("info_workbench_todos", WORKBENCH_TODO_LIST_PATH, &[], &[])
            .await?;
        let todo_groups = parse_workbench_todo_groups(&todo_body)
            .map_err(|err| self.record_error(format!("workbench todos: {err}")))?;

        let deadline_body = self
            .info_post_form(
                "info_workbench_deadlines",
                WORKBENCH_DEADLINE_LIST_PATH,
                &[],
                &[],
            )
            .await?;
        let deadlines = parse_workbench_deadlines(&deadline_body)
            .map_err(|err| self.record_error(format!("workbench deadlines: {err}")))?;

        let unread_count_body = self
            .info_post_form(
                "info_workbench_unread_count",
                WORKBENCH_MSG_UNREAD_COUNT_PATH,
                &[],
                &[],
            )
            .await?;
        let unread_message_count = parse_unread_message_count(&unread_count_body)
            .map_err(|err| self.record_error(format!("workbench unread count: {err}")))?;

        let unread_five_body = self
            .info_post_form(
                "info_workbench_unread_five",
                WORKBENCH_MSG_UNREAD_FIVE_PATH,
                &[],
                &[],
            )
            .await?;
        let recent_unread_messages = parse_unread_messages_five(&unread_five_body)
            .map_err(|err| self.record_error(format!("workbench unread five: {err}")))?;

        let last_login_body = self
            .info_post_form(
                "info_workbench_last_login",
                WORKBENCH_LAST_LOGIN_PATH,
                &[],
                &[],
            )
            .await?;
        let last_login_time = parse_last_login_time(&last_login_body).ok().flatten();

        self.clear_info_failure_code();
        self.last_error = None;
        Ok(InfoWorkbenchSummary::from_parts(
            calendar,
            todo_groups,
            deadlines,
            unread_message_count,
            recent_unread_messages,
            last_login_time,
        ))
    }

    /// Loads one page of INFO portal messages (`status=0` unread when
    /// `read_only_flag == false`, `status=1` read when `true`).
    pub async fn load_info_portal_messages(
        &mut self,
        read_only_flag: bool,
        page: u32,
    ) -> Result<InfoPortalMessagePage, String> {
        let query_owned = message_page_query(read_only_flag, page)
            .map_err(|err| self.record_error(format!("portal messages query: {err}")))?;
        let query_refs: Vec<(&str, &str)> = query_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_form(
                "info_portal_messages",
                WORKBENCH_MSG_PAGE_LIST_PATH,
                &[],
                &query_refs,
            )
            .await?;
        parse_message_page(&body, read_only_flag)
            .map_err(|err| self.record_error(format!("portal messages parse: {err}")))
    }

    /// Loads the detail HTML page of one INFO portal message.
    pub async fn load_info_portal_message_detail(
        &mut self,
        msg_id: &str,
    ) -> Result<InfoPortalMessageDetail, String> {
        let path = message_view_path(msg_id)
            .map_err(|err| self.record_error(format!("portal message id: {err}")))?;
        let body = self
            .info_get_page("info_portal_message_detail", &path, &[])
            .await?;
        parse_message_detail_html(msg_id, &body)
            .map_err(|err| self.record_error(format!("portal message detail parse: {err}")))
    }

    /// Marks one INFO portal message as read (single-shot write, no retries).
    pub async fn mark_info_portal_message_read(&mut self, msg_id: &str) -> Result<(), String> {
        let form_owned = mark_message_read_params(msg_id)
            .map_err(|err| self.record_error(format!("mark message read: {err}")))?;
        let form_refs: Vec<(&str, &str)> = form_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_write(
                "info_portal_message_mark_read",
                WORKBENCH_MSG_MARK_READ_PATH,
                &form_refs,
                &[],
            )
            .await?;
        parse_write_result(&body)
            .map_err(|err| self.record_error(format!("mark message read parse: {err}")))
    }

    /// Loads both frequent (`cyfw`) and favorite (`queryFavoriteAppList`)
    /// workbench apps.
    pub async fn load_info_workbench_apps(
        &mut self,
    ) -> Result<(Vec<InfoWorkbenchApp>, Vec<InfoWorkbenchApp>), String> {
        let freq_body = self
            .info_post_form(
                "info_workbench_frequent_apps",
                WORKBENCH_FREQUENT_APPS_PATH,
                &[],
                &[],
            )
            .await?;
        let frequent = parse_workbench_apps(&freq_body)
            .map_err(|err| self.record_error(format!("workbench frequent apps: {err}")))?;

        let fav_query_owned = favorite_apps_query();
        let fav_query_refs: Vec<(&str, &str)> = fav_query_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let fav_body = self
            .info_post_form(
                "info_workbench_favorite_apps",
                WORKBENCH_FAVORITE_APPS_PATH,
                &[],
                &fav_query_refs,
            )
            .await?;
        let favorite = parse_workbench_apps(&fav_body)
            .map_err(|err| self.record_error(format!("workbench favorite apps: {err}")))?;

        Ok((frequent, favorite))
    }

    /// Loads the user's INFO login audit log table.
    pub async fn load_info_login_logs(&mut self) -> Result<Vec<InfoLoginLogEntry>, String> {
        let body = self
            .info_get_page("info_login_logs", WORKBENCH_LOGIN_LOG_PATH, &[])
            .await?;
        parse_login_log_html(&body)
            .map_err(|err| self.record_error(format!("login logs parse: {err}")))
    }

    // -----------------------------------------------------------------------
    // 2. Campus Events (`hdrc_fg`)
    // -----------------------------------------------------------------------

    /// Loads paginated campus events optionally filtered by category (`hdlxm`)
    /// and/or publishing department (`fbdwnm`).
    pub async fn load_info_events(
        &mut self,
        category: Option<&str>,
        department: Option<&str>,
        page: u32,
    ) -> Result<InfoEventPage, String> {
        if page == 0 {
            return Err(self.record_error("page number must be at least 1"));
        }
        let page_str = page.to_string();
        let mut form: Vec<(&str, &str)> = vec![("page", page_str.as_str())];
        if let Some(cat) = category.map(str::trim).filter(|s| !s.is_empty()) {
            form.push(("hdlxm", cat));
        }
        if let Some(dept) = department.map(str::trim).filter(|s| !s.is_empty()) {
            form.push(("fbdwnm", dept));
        }
        let body = self
            .info_post_form("info_events_list", EVENTS_ALL_PATH, &form, &[])
            .await?;
        parse_events_page(&body).map_err(|err| self.record_error(format!("events parse: {err}")))
    }

    /// Searches campus events via the Elasticsearch-backed `getHdrcSearchPageList`
    /// endpoint.
    pub async fn search_info_events(
        &mut self,
        keyword: &str,
        scope: &str,
        page: u32,
    ) -> Result<InfoEventPage, String> {
        let payload = build_events_search_payload(keyword, scope, page)
            .map_err(|err| self.record_error(format!("events search payload: {err}")))?;
        let body = self
            .info_post_json("info_events_search", EVENTS_SEARCH_PATH, &payload)
            .await?;
        parse_events_page(&body)
            .map_err(|err| self.record_error(format!("events search parse: {err}")))
    }

    /// Loads event category and department filter options.
    pub async fn load_info_event_filters(
        &mut self,
    ) -> Result<(Vec<InfoEventCategoryOption>, Vec<InfoEventDepartmentOption>), String> {
        let cat_body = self
            .info_post_form(
                "info_event_categories",
                EVENTS_FILTER_CATEGORY_PATH,
                &[],
                &[],
            )
            .await?;
        let categories = parse_event_categories(&cat_body)
            .map_err(|err| self.record_error(format!("event categories: {err}")))?;

        let dept_body = self
            .info_post_form(
                "info_event_departments",
                EVENTS_FILTER_DEPARTMENT_PATH,
                &[],
                &[],
            )
            .await?;
        let departments = parse_event_departments(&dept_body)
            .map_err(|err| self.record_error(format!("event departments: {err}")))?;

        Ok((categories, departments))
    }

    /// Loads the SSR HTML detail page of a campus event.
    pub async fn load_info_event_detail(
        &mut self,
        event_id: &str,
    ) -> Result<InfoEventDetail, String> {
        let id = validate_safe_path_segment("event_id", event_id)?;
        let body = self
            .info_get_page("info_event_detail", EVENTS_DETAIL_PATH, &[("hdrc_id", &id)])
            .await?;
        parse_event_detail_html(&id, &body)
            .map_err(|err| self.record_error(format!("event detail parse: {err}")))
    }

    /// Loads paginated favorited events (upcoming when `past == false`, past when `true`).
    pub async fn load_info_favorite_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<InfoEventPage, String> {
        if page == 0 {
            return Err(self.record_error("page number must be at least 1"));
        }
        let path = if past {
            EVENTS_FAVORITE_PAST_PATH
        } else {
            EVENTS_FAVORITE_FUTURE_PATH
        };
        let page_str = page.to_string();
        let body = self
            .info_post_form("info_favorite_events", path, &[("page", page_str.as_str())], &[])
            .await?;
        parse_events_page(&body)
            .map_err(|err| self.record_error(format!("favorite events parse: {err}")))
    }

    /// Adds or removes a campus event favorite (single-shot write, no retries).
    pub async fn set_info_event_favorite(
        &mut self,
        event_id: &str,
        favorited: bool,
    ) -> Result<(), String> {
        let id = validate_safe_path_segment("event_id", event_id)?;
        let prefix = if favorited {
            EVENTS_ADD_FAVORITE_PREFIX
        } else {
            EVENTS_DEL_FAVORITE_PREFIX
        };
        let path = format!("{prefix}/{id}");
        let body = self
            .info_post_write("info_event_favorite_write", &path, &[], &[])
            .await?;
        let outcome = parse_event_write_result(&body)
            .map_err(|err| self.record_error(format!("event favorite parse: {err}")))?;
        if !outcome.accepted {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "event favorite update was not accepted".to_owned()),
            ));
        }
        Ok(())
    }

    /// Pure RFC 5545 `.ics` calendar export for an [`InfoEventItem`].
    pub fn export_info_event_ics(&self, event: &InfoEventItem) -> String {
        export_event_to_ics(event)
    }

    // -----------------------------------------------------------------------
    // 3. Portal Apps, Unified Search & Department Guide
    // -----------------------------------------------------------------------

    /// Loads portal app category and department filter options.
    pub async fn load_info_portal_app_filters(&mut self) -> Result<PortalAppFilters, String> {
        let body = self
            .info_post_form("info_portal_app_filters", PORTAL_APP_FILTERS_PATH, &[], &[])
            .await?;
        parse_portal_app_filters(&body)
            .map_err(|err| self.record_error(format!("portal app filters: {err}")))
    }

    /// Loads the full grouped student portal app directory.
    pub async fn load_info_portal_apps_all(&mut self) -> Result<Vec<PortalAppCategoryGroup>, String> {
        let body = self
            .info_post_form(
                "info_portal_apps_all",
                PORTAL_APP_ALL_STUDENT_PATH,
                &[],
                &[],
            )
            .await?;
        parse_portal_apps_grouped(&body)
            .map_err(|err| self.record_error(format!("portal apps all: {err}")))
    }

    /// Searches portal apps by keyword.
    pub async fn search_info_portal_apps(
        &mut self,
        keyword: &str,
        page: u32,
    ) -> Result<Vec<PortalAppEntry>, String> {
        let form_owned = build_app_search_payload(keyword, page)
            .map_err(|err| self.record_error(format!("portal apps search payload: {err}")))?;
        let form_refs: Vec<(&str, &str)> = form_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_form("info_portal_apps_search", PORTAL_APP_SEARCH_PATH, &form_refs, &[])
            .await?;
        parse_portal_apps_list(&body)
            .map_err(|err| self.record_error(format!("portal apps search parse: {err}")))
    }

    /// Adds or removes a portal app favorite (single-shot write, no retries).
    pub async fn set_info_portal_app_favorite(
        &mut self,
        yyfw_id: &str,
        favorited: bool,
    ) -> Result<(), String> {
        let path = if favorited {
            build_add_favorite_path(yyfw_id)
        } else {
            build_del_favorite_path(yyfw_id)
        }
        .map_err(|err| self.record_error(format!("portal app favorite path: {err}")))?;
        let body = self
            .info_post_write("info_portal_app_favorite_write", &path, &[], &[])
            .await?;
        let outcome = parse_portal_write_result(&body)
            .map_err(|err| self.record_error(format!("portal app favorite parse: {err}")))?;
        if !outcome.success {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "portal app favorite update was not accepted".to_owned()),
            ));
        }
        Ok(())
    }

    /// Loads portal search suggestions (recent/popular queries, frequent apps,
    /// and optional tag autocomplete when `query` is non-empty).
    pub async fn load_info_search_suggestions(
        &mut self,
        query: Option<&str>,
    ) -> Result<PortalSearchSuggestions, String> {
        let body = self
            .info_post_form(
                "info_search_suggestions",
                PORTAL_SEARCH_SUGGEST_HISTORY_PATH,
                &[],
                &[],
            )
            .await?;
        let mut suggestions = parse_search_suggestions(&body)
            .map_err(|err| self.record_error(format!("search suggestions: {err}")))?;

        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(tag_body) = self
                .info_post_form(
                    "info_search_tag_suggest",
                    PORTAL_SEARCH_TAG_SUGGEST_PATH,
                    &[("keyword", q)],
                    &[],
                )
                .await
            {
                if let Ok(tags) = parse_tag_suggestions(&tag_body) {
                    for tag in tags.into_iter().rev() {
                        if !suggestions.popular_queries.contains(&tag) {
                            suggestions.popular_queries.insert(0, tag);
                        }
                    }
                }
            }
        }
        Ok(suggestions)
    }

    /// Loads the department service guide (`xjgfwcx`) left navigation units.
    pub async fn load_department_guide_units(&mut self) -> Result<Vec<DepartmentGuideUnit>, String> {
        let body = self
            .info_post_form("info_dept_guide_units", DEPT_GUIDE_LEFT_PATH, &[], &[])
            .await?;
        parse_department_guide_units(&body)
            .map_err(|err| self.record_error(format!("department guide units: {err}")))
    }

    /// Loads the department phonebook entries for a given unit code (`dwh`).
    pub async fn load_department_phonebook(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<DepartmentPhoneEntry>, String> {
        let code = validate_safe_path_segment("unit_code", unit_code)?;
        let body = self
            .info_post_form(
                "info_dept_phonebook",
                DEPT_GUIDE_PHONEBOOK_PATH,
                &[("dwh", &code)],
                &[],
            )
            .await?;
        parse_department_phonebook(&body)
            .map_err(|err| self.record_error(format!("department phonebook: {err}")))
    }

    // -----------------------------------------------------------------------
    // 4. News Enhancements & Graduate / `zhjw` Read-Only Views
    // -----------------------------------------------------------------------

    /// Loads campus headline carousel items (`XueXiaoXinWen/json`).
    pub async fn load_campus_headlines(&mut self) -> Result<Vec<CampusHeadlineItem>, String> {
        let body = self
            .info_get_page("info_campus_headlines", NEWS_CAROUSEL_PATH, &[])
            .await?;
        parse_campus_headlines(&body)
            .map_err(|err| self.record_error(format!("campus headlines: {err}")))
    }

    /// Loads student news channels (`getLmlistByGkfw`).
    pub async fn load_student_news_channels(
        &mut self,
    ) -> Result<Vec<InfoStudentNewsChannel>, String> {
        let body = self
            .info_post_form(
                "info_student_news_channels",
                NEWS_STUDENT_CHANNELS_PATH,
                &[("oType", "xs"), ("lmid", "all")],
                &[],
            )
            .await?;
        parse_student_news_channels(&body)
            .map_err(|err| self.record_error(format!("student news channels: {err}")))
    }

    /// Likes or unlikes an INFO news article (single-shot write, no retries).
    pub async fn set_info_news_like(&mut self, xxid: &str, liked: bool) -> Result<(), String> {
        let path = if liked {
            news_add_like_path(xxid)
        } else {
            news_del_like_path(xxid)
        }
        .map_err(|err| self.record_error(format!("news like path: {err}")))?;
        let body = self
            .info_post_write("info_news_like_write", &path, &[], &[])
            .await?;
        let outcome = parse_portal_write_result(&body)
            .map_err(|err| self.record_error(format!("news like parse: {err}")))?;
        if !outcome.success {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "news like update was not accepted".to_owned()),
            ));
        }
        Ok(())
    }

    /// Loads the read-only graduate academic progress overview from `zhjw`.
    pub async fn load_graduate_progress_overview(
        &mut self,
    ) -> Result<GraduateProgressOverview, String> {
        let body = self
            .zhjw_get_page("zhjw_graduate_progress", ZHJW_GRAD_PROGRESS_PATH)
            .await?;
        parse_graduate_progress_html(&body)
            .map_err(|err| self.record_error(format!("graduate progress: {err}")))
    }

    /// Loads graduate self-print applications (`"transcript"` or `"enrollment"`)
    /// from `zhjw`.
    pub async fn load_self_print_applications(
        &mut self,
        kind: &str,
    ) -> Result<Vec<SelfPrintApplication>, String> {
        let normalized = kind.trim().to_ascii_lowercase();
        let (path, canonical_kind) = match normalized.as_str() {
            "transcript" | "cjd" => (ZHJW_SELF_PRINT_TRANSCRIPT_JSON_PATH, "transcript"),
            "enrollment" | "zdzm" => (ZHJW_SELF_PRINT_ENROLLMENT_JSON_PATH, "enrollment"),
            _ => {
                return Err(self.record_error(
                    "self-print kind must be `transcript` or `enrollment`",
                ));
            }
        };
        let body = self.zhjw_get_page("zhjw_self_print", path).await?;
        parse_self_print_applications(&body, canonical_kind)
            .map_err(|err| self.record_error(format!("self-print applications: {err}")))
    }
}
