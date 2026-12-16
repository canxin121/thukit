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
        EVENTS_ADD_FAVORITE_PREFIX, EVENTS_ADD_LIKE_PREFIX, EVENTS_ADD_SUBSCRIBE_PATH,
        EVENTS_DEL_FAVORITE_PREFIX, EVENTS_DEL_LIKE_PREFIX,
        EVENTS_DEL_SUBSCRIBE_PREFIX, EVENTS_DETAIL_PATH, EVENTS_MODULE_ID, EVENTS_SEARCH_PATH,
        EVENTS_SUBSCRIBE_RULES_PATH, InfoEventCategoryOption, InfoEventDepartmentOption,
        InfoEventDetail, InfoEventItem, InfoEventMonthDay, InfoEventPage,
        InfoEventSubscriptionRule, InfoEventWriteResult, build_event_subscription_dygz,
        build_events_search_payload, export_event_to_ics, parse_event_detail_html, parse_event_subscription_rules,
        parse_event_write_result, parse_events_page,
    },
    info_extras_read::{
        CampusHeadlineItem, GraduateProgressOverview, InfoDownloadedFile, InfoHomeNewsItem,
        InfoStudentNewsChannel, NEWS_CAROUSEL_PATH, NEWS_HOME_SECTION_PATH,
        NEWS_STUDENT_CHANNELS_PATH, SelfPrintApplication, ZHJW_ENGLISH_TRANSCRIPT_PATH,
        ZHJW_GRAD_PROGRESS_PATH, ZHJW_SELF_PRINT_ENROLLMENT_JSON_PATH,
        ZHJW_SELF_PRINT_TRANSCRIPT_JSON_PATH, news_add_like_path, news_attachment_download_path,
        news_del_like_path, news_is_like_path, normalize_home_news_channel_id,
        parse_campus_headlines,
        parse_graduate_english_transcript_html, parse_graduate_progress_html,
        parse_home_news_section, parse_news_is_like, parse_self_print_applications,
        parse_student_news_channels, self_print_pdf_download_path, validate_pdf_bytes,
    },
    info_portal_apps::{
        DepartmentGuideUnit, DepartmentPhoneEntry, DepartmentServiceItem,
        PORTAL_APP_ALL_STUDENT_PATH, PORTAL_APP_FILTERS_PATH, PORTAL_APP_LIST_PATH,
        PORTAL_APP_SEARCH_PATH, PORTAL_APP_SELF_FAVORITES_PATH, PORTAL_APP_SUGGEST_PATH,
        PORTAL_SEARCH_SUGGEST_HISTORY_PATH, PORTAL_SEARCH_TAG_SUGGEST_PATH,
        PORTAL_SEARCH_TYPE_SUM_PATH, PORTAL_SEARCH_UNIFIED_PATH, PortalAppCategoryGroup,
        PortalAppEntry, PortalAppFilters, PortalSearchSuggestions, PortalUnifiedSearchCounts,
        PortalUnifiedSearchPage, build_add_favorite_path, build_add_like_path,
        build_app_list_query_json, build_app_search_payload, build_del_favorite_path,
        build_del_like_path, parse_portal_app_filters,
        parse_portal_apps_grouped, parse_portal_apps_list, parse_portal_write_result,
        parse_search_suggestions, parse_self_favorite_app_ids, parse_tag_suggestions,
        parse_unified_search_counts, parse_unified_search_page,
    },
    info_service_hall::{
        InfoPortalAppDescription, InfoPortalFilterTree, InfoPortalSearchHistory,
        InfoServiceHallCount, InfoServiceHallInitCodes, InfoServiceHallItem, InfoServiceHallPage,
        InfoServiceHallQuery, PORTAL_APP_DESCRIPTION_PATH, PORTAL_APP_FILTER_TREE_PATH,
        PORTAL_SEARCH_HISTORY_PATH, SERVICE_HALL_COMMON_LIST_PATH, SERVICE_HALL_COUNT_PATH,
        SERVICE_HALL_FAVORITES_LIST_PATH, SERVICE_HALL_INIT_CODE_PATH, SERVICE_HALL_LIST_PATH,
        build_app_description_query, build_filter_tree_query, build_service_list_form,
        parse_portal_app_description, parse_portal_filter_tree, parse_portal_search_history,
        parse_service_count, parse_service_init_codes, parse_service_items_list,
        parse_service_list,
    },
    info_session::{InfoSessionError, InfoUserProfile},
    info_workbench::{
        InfoFavoriteDepartment, InfoLoginLogEntry, InfoPortalMessageDetail, InfoPortalMessagePage,
        InfoWorkbenchApp, InfoWorkbenchDonePage, InfoWorkbenchSummary, InfoWorkbenchTodoGroup,
        WORKBENCH_CALENDAR_PATH, WORKBENCH_DEADLINE_LIST_PATH, WORKBENCH_FAVORITE_APPS_PATH,
        WORKBENCH_FAVORITE_DEPS_PATH, WORKBENCH_FREQUENT_APPS_PATH, WORKBENCH_LAST_LOGIN_PATH,
        WORKBENCH_LOGIN_LOG_PATH, WORKBENCH_MSG_MARK_READ_PATH, WORKBENCH_MSG_PAGE_LIST_PATH,
        WORKBENCH_MSG_UNREAD_COUNT_PATH, WORKBENCH_MSG_UNREAD_FIVE_PATH,
        WORKBENCH_TODO_CLEAR_CACHE_PATH, WORKBENCH_TODO_DONE_PATH, WORKBENCH_TODO_LIST_PATH,
        WORKBENCH_TODO_MORE_PATH, WORKBENCH_UPDATE_FAVORITE_SORT_PATH, done_todo_page_query,
        favorite_apps_query, mark_message_read_params, message_page_query, message_view_path,
        parse_academic_calendar_state, parse_favorite_departments, parse_last_login_time,
        parse_login_log_html, parse_message_detail_html, parse_message_page,
        parse_unread_message_count, parse_unread_messages_five, parse_workbench_apps,
        parse_workbench_deadlines, parse_workbench_done_page, parse_workbench_todo_groups,
        parse_write_result, update_favorite_sort_params, validate_favorite_sort_ids,
    },
    registrar_academic::RegistrarGradeReport,
};

const MAX_INFO_ATTACHMENT_DOWNLOAD_BYTES: usize = 32 * 1024 * 1024;
const MAX_ZHJW_PDF_DOWNLOAD_BYTES: usize = 16 * 1024 * 1024;

fn summarize_json_shape(body: &str) -> String {
    fn shape(v: &serde_json::Value, depth: usize) -> String {
        if depth > 3 {
            return "...".to_owned();
        }
        match v {
            serde_json::Value::Null => "null".to_owned(),
            serde_json::Value::Bool(_) => "bool".to_owned(),
            serde_json::Value::Number(_) => "num".to_owned(),
            serde_json::Value::String(s) => format!("str(len={})", s.len()),
            serde_json::Value::Array(arr) => {
                if let Some(first) = arr.first() {
                    format!("[len={}; {}]", arr.len(), shape(first, depth + 1))
                } else {
                    "[]".to_owned()
                }
            }
            serde_json::Value::Object(map) => {
                let parts: Vec<String> = map
                    .iter()
                    .take(15)
                    .map(|(k, val)| format!("{k}:{}", shape(val, depth + 1)))
                    .collect();
                format!("{{{}}}", parts.join(", "))
            }
        }
    }
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(v) => shape(&v, 0),
        Err(_) => format!("non-json(len={})", body.len()),
    }
}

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

fn validate_non_empty_keyword(field: &str, value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 256 || trimmed.chars().any(char::is_control)
    {
        return Err(format!("invalid {field}"));
    }
    Ok(trimmed.to_owned())
}

fn validate_iso_date(date: &str) -> Result<String, String> {
    let trimmed = date.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return Err("date must use YYYY-MM-DD format".to_owned());
    }
    let month: u32 = trimmed[5..7].parse().unwrap_or(0);
    let day: u32 = trimmed[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err("date has out-of-range month or day".to_owned());
    }
    Ok(trimmed.to_owned())
}

#[cfg_attr(feature = "ffi-bridge", frb(ignore))]
impl CampusRuntime {
    /// Ensures a live, proven INFO session is available on this runtime and
    /// returns the authenticated [`UserIdentity`].
    async fn ensure_info_portal_session(&mut self) -> Result<UserIdentity, String> {
        self.allow_live_operation()?;
        self.clear_info_failure_code();
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_reader_session(&user).await?;
        if self.info_adapter.is_none() {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        }
        Ok(user)
    }

    fn is_recoverable_info_portal_error(error: &InfoSessionError) -> bool {
        matches!(
            error,
            InfoSessionError::LoginRequired
                | InfoSessionError::MissingCookieCsrf
                | InfoSessionError::SessionProofMissing
                | InfoSessionError::IdentityNotAuthenticated
        )
    }

    async fn refresh_info_portal_session_for_retry(
        &mut self,
        operation: &'static str,
    ) -> Result<(), String> {
        self.invalidate_service_session(ServiceId::Info);
        self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
            .await
            .map_err(|_| {
                self.record_business_failure("info", operation, "info_session_expired")
            })?;
        if self.info_adapter.is_none() {
            return Err(self.record_error("INFO 服务会话续接后尚未建立"));
        }
        Ok(())
    }

    fn format_info_portal_error_message(base_msg: String, error: &InfoSessionError) -> String {
        if let InfoSessionError::NewsHttpStatus { status } = error {
            format!("{base_msg} [HTTP {status}]")
        } else {
            base_msg
        }
    }

    fn map_info_portal_error(&mut self, operation: &'static str, error: InfoSessionError) -> String {
        if Self::is_recoverable_info_portal_error(&error) {
            self.invalidate_service_session(ServiceId::Info);
        }
        let base = self.record_business_failure("info", operation, info_failure_code(&error));
        Self::format_info_portal_error_message(base, &error)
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
        let mut res = adapter
            .post_portal_form(&self.coordinator, path, form, query)
            .await;
        if let Ok(ref body) = res {
            if crate::info_workbench::looks_like_workbench_login_response(body) {
                res = Err(InfoSessionError::LoginRequired);
            }
        }
        if matches!(&res, Err(err) if Self::is_recoverable_info_portal_error(err)) {
            self.refresh_info_portal_session_for_retry(operation).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话续接后尚未建立"));
            };
            res = adapter
                .post_portal_form(&self.coordinator, path, form, query)
                .await;
            if let Ok(ref body) = res
                && crate::info_workbench::looks_like_workbench_login_response(body)
            {
                res = Err(InfoSessionError::LoginRequired);
            }
        }
        match res {
            Ok(body) => {
                self.finish_business_recovery("info");
                self.clear_info_failure_code();
                Ok(body)
            }
            Err(err) => Err(self.map_info_portal_error(operation, err)),
        }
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
        let mut res = adapter
            .post_portal_json(&self.coordinator, path, json_body)
            .await;
        if let Ok(ref body) = res
            && crate::info_workbench::looks_like_workbench_login_response(body)
        {
            res = Err(InfoSessionError::LoginRequired);
        }
        if matches!(&res, Err(err) if Self::is_recoverable_info_portal_error(err)) {
            self.refresh_info_portal_session_for_retry(operation).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话续接后尚未建立"));
            };
            res = adapter
                .post_portal_json(&self.coordinator, path, json_body)
                .await;
            if let Ok(ref body) = res
                && crate::info_workbench::looks_like_workbench_login_response(body)
            {
                res = Err(InfoSessionError::LoginRequired);
            }
        }
        match res {
            Ok(body) => {
                self.finish_business_recovery("info");
                self.clear_info_failure_code();
                Ok(body)
            }
            Err(err) => Err(self.map_info_portal_error(operation, err)),
        }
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
        let mut res = adapter
            .get_portal_page(&self.coordinator, path, query)
            .await;
        if let Ok(ref body) = res
            && crate::info_workbench::looks_like_workbench_login_response(body)
        {
            res = Err(InfoSessionError::LoginRequired);
        }
        if matches!(&res, Err(err) if Self::is_recoverable_info_portal_error(err)) {
            self.refresh_info_portal_session_for_retry(operation).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话续接后尚未建立"));
            };
            res = adapter
                .get_portal_page(&self.coordinator, path, query)
                .await;
            if let Ok(ref body) = res
                && crate::info_workbench::looks_like_workbench_login_response(body)
            {
                res = Err(InfoSessionError::LoginRequired);
            }
        }
        match res {
            Ok(body) => {
                self.finish_business_recovery("info");
                self.clear_info_failure_code();
                Ok(body)
            }
            Err(err) => Err(self.map_info_portal_error(operation, err)),
        }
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
        let mut res = adapter
            .post_portal_write(&self.coordinator, path, form, query)
            .await;
        if matches!(&res, Err(err) if Self::is_recoverable_info_portal_error(err)) {
            self.refresh_info_portal_session_for_retry(operation).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话续接后尚未建立"));
            };
            res = adapter
                .post_portal_write(&self.coordinator, path, form, query)
                .await;
        }
        match res {
            Ok(body) => {
                self.finish_business_recovery("info");
                self.clear_info_failure_code();
                Ok(body)
            }
            Err(err) => Err(self.map_info_portal_error(operation, err)),
        }
    }

    async fn info_get_bytes(
        &mut self,
        operation: &'static str,
        path: &str,
        query: &[(&str, &str)],
        max_bytes: usize,
    ) -> Result<InfoDownloadedFile, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        let mut res = adapter
            .get_portal_bytes(&self.coordinator, path, query, max_bytes)
            .await;
        if matches!(&res, Err(err) if Self::is_recoverable_info_portal_error(err)) {
            self.refresh_info_portal_session_for_retry(operation).await?;
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话续接后尚未建立"));
            };
            res = adapter
                .get_portal_bytes(&self.coordinator, path, query, max_bytes)
                .await;
        }
        match res {
            Ok(file) => {
                self.finish_business_recovery("info");
                self.clear_info_failure_code();
                Ok(file)
            }
            Err(err) => Err(self.map_info_portal_error(operation, err)),
        }
    }

    async fn zhjw_get_bytes(
        &mut self,
        operation: &'static str,
        relative_path: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_reader_session(&user).await?;

        if !self.service_session_is_proven(ServiceId::Registrar) {
            if self.learn_source.is_some() {
                self.establish_registrar_runtime(&user).await?;
            } else {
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
        crate::telemetry::timing::read_bounded_bytes(response, max_bytes)
            .await
            .map_err(|err| self.record_error(format!("{operation}: {err:?}")))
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
        parse_login_log_html(&body).map_err(|err| {
            self.record_error(format!("login logs parse: {err}"))
        })
    }

    /// Loads the expanded pending todos list (`/b/info/gxfw_fg/common/todo/xtList/more`).
    pub async fn load_info_workbench_todos_more(
        &mut self,
    ) -> Result<Vec<InfoWorkbenchTodoGroup>, String> {
        let body = self
            .info_post_form("info_workbench_todos_more", WORKBENCH_TODO_MORE_PATH, &[], &[])
            .await?;
        parse_workbench_todo_groups(&body)
            .map_err(|err| self.record_error(format!("workbench todos more: {err}")))
    }

    /// Loads one page of completed todos (`/b/info/gxfw_fg/common/todo/pageList?status=1`).
    pub async fn load_info_workbench_todos_done(
        &mut self,
        page: u32,
    ) -> Result<InfoWorkbenchDonePage, String> {
        let query_owned = done_todo_page_query(page)
            .map_err(|err| self.record_error(format!("workbench done todos query: {err}")))?;
        let query_refs: Vec<(&str, &str)> = query_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_form(
                "info_workbench_todos_done",
                WORKBENCH_TODO_DONE_PATH,
                &[],
                &query_refs,
            )
            .await?;
        parse_workbench_done_page(&body)
            .map_err(|err| self.record_error(format!("workbench done todos parse: {err}")))
    }

    /// Loads the user's favorite departments (`/b/info/gxfw_fg/common/queryFavoriteDepInfo`).
    pub async fn load_info_workbench_favorite_departments(
        &mut self,
    ) -> Result<Vec<InfoFavoriteDepartment>, String> {
        let body = self
            .info_post_form(
                "info_workbench_favorite_deps",
                WORKBENCH_FAVORITE_DEPS_PATH,
                &[],
                &[],
            )
            .await?;
        parse_favorite_departments(&body)
            .map_err(|err| self.record_error(format!("workbench favorite departments: {err}")))
    }

    /// Clears the server-side INFO workbench todo cache (single-shot write, no retries).
    pub async fn clear_info_workbench_todo_cache(&mut self) -> Result<(), String> {
        let body = self
            .info_post_write(
                "info_workbench_todo_clear_cache",
                WORKBENCH_TODO_CLEAR_CACHE_PATH,
                &[],
                &[],
            )
            .await?;
        parse_write_result(&body)
            .map_err(|err| self.record_error(format!("clear todo cache parse: {err}")))
    }

    /// Updates the display order of favorited workbench apps (`scids`, single-shot write).
    pub async fn update_info_workbench_favorite_sort(
        &mut self,
        scids: &[&str],
    ) -> Result<(), String> {
        let joined = validate_favorite_sort_ids(scids)
            .map_err(|err| self.record_error(format!("favorite sort scids: {err}")))?;
        let form_owned = update_favorite_sort_params(&joined)
            .map_err(|err| self.record_error(format!("favorite sort params: {err}")))?;
        let form_refs: Vec<(&str, &str)> = form_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_write(
                "info_workbench_favorite_sort",
                WORKBENCH_UPDATE_FAVORITE_SORT_PATH,
                &form_refs,
                &[],
            )
            .await?;
        parse_write_result(&body)
            .map_err(|err| self.record_error(format!("favorite sort parse: {err}")))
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
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        let filter = crate::info_events::InfoEventFilter {
            cjf: None,
            category_code: category
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            department_code: department
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        };
        crate::info_events::fetch_events_all(adapter, &self.coordinator, page, &filter)
            .await
            .map_err(|err| self.record_error(format!("events parse: {err}")))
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
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        let filters = crate::info_events::fetch_view_event_filters(
            adapter,
            &self.coordinator,
            crate::info_events::InfoEventViewKind::All,
        )
        .await
        .map_err(|err| self.record_error(format!("event filters: {err}")))?;
        Ok((filters.categories, filters.departments))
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
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_favorite_events_page(adapter, &self.coordinator, past, page)
            .await
            .map_err(|err| self.record_error(format!("favorite events: {err}")))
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

    /// Loads monthly calendar day counts/dots (`/b/hdrc_fg/index/month/calendar`).
    pub async fn load_info_events_month_calendar(
        &mut self,
        year: u32,
        month: u32,
    ) -> Result<Vec<InfoEventMonthDay>, String> {
        if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) {
            return Err(self.record_error("invalid year or month for events calendar"));
        }
        let ym = format!("{year:04}-{month:02}");
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_events_month_calendar(
            adapter,
            &self.coordinator,
            &ym,
            &crate::info_events::InfoEventFilter::default(),
        )
        .await
        .map_err(|err| self.record_error(format!("events month calendar: {err}")))
    }

    /// Loads campus events scheduled on a specific day (`YYYY-MM-DD`, `/b/hdrc_fg/index/day`).
    pub async fn load_info_events_day(
        &mut self,
        date: &str,
    ) -> Result<Vec<InfoEventItem>, String> {
        let clean = validate_iso_date(date).map_err(|err| self.record_error(err))?;
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_events_day(
            adapter,
            &self.coordinator,
            &clean,
            &crate::info_events::InfoEventFilter::default(),
        )
        .await
        .map_err(|err| self.record_error(format!("events day: {err}")))
    }

    /// Loads paginated subscribed campus events (upcoming when `past == false`, past when `true`).
    pub async fn load_info_subscribed_events(
        &mut self,
        past: bool,
        page: u32,
    ) -> Result<InfoEventPage, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_subscribed_events_page(
            adapter,
            &self.coordinator,
            past,
            page,
            None,
        )
        .await
        .map_err(|err| self.record_error(format!("subscribed events: {err}")))
    }

    /// Loads saved campus-event subscription rules (`querySubscribeConditionNameList/HDRC`).
    pub async fn load_info_event_subscription_rules(
        &mut self,
    ) -> Result<Vec<InfoEventSubscriptionRule>, String> {
        let body = self
            .info_post_form(
                "info_event_subscription_rules",
                EVENTS_SUBSCRIBE_RULES_PATH,
                &[],
                &[],
            )
            .await?;
        parse_event_subscription_rules(&body)
            .map_err(|err| self.record_error(format!("event subscription rules parse: {err}")))
    }

    /// Adds a campus-event subscription rule (`addSubscribeCondition`, single-shot write).
    pub async fn add_info_event_subscription(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<InfoEventWriteResult, String> {
        let dygz = build_event_subscription_dygz(category_code, department_code, keyword)
            .map_err(|err| self.record_error(format!("event subscription dygz: {err}")))?;
        let body = self
            .info_post_write(
                "info_event_subscription_add",
                EVENTS_ADD_SUBSCRIBE_PATH,
                &[("mkid", EVENTS_MODULE_ID), ("dygz", dygz.as_str())],
                &[],
            )
            .await?;
        let outcome = parse_event_write_result(&body)
            .map_err(|err| self.record_error(format!("event subscription add parse: {err}")))?;
        if !outcome.accepted {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "event subscription add was not accepted".to_owned()),
            ));
        }
        Ok(outcome)
    }

    /// Deletes a campus-event subscription rule (`deleteSubscribeCondition/{rule_id}/HDRC`,
    /// single-shot write).
    pub async fn delete_info_event_subscription(&mut self, rule_id: &str) -> Result<(), String> {
        let id = validate_safe_path_segment("rule_id", rule_id)?;
        let path = format!("{EVENTS_DEL_SUBSCRIBE_PREFIX}/{id}/{EVENTS_MODULE_ID}");
        let body = self
            .info_post_write("info_event_subscription_delete", &path, &[], &[])
            .await?;
        let outcome = parse_event_write_result(&body)
            .map_err(|err| self.record_error(format!("event subscription delete parse: {err}")))?;
        if !outcome.accepted {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "event subscription delete was not accepted".to_owned()),
            ));
        }
        Ok(())
    }

    /// Likes or unlikes a campus event (`{addLike,delLike}/HDRC/{event_id}`, single-shot write).
    pub async fn set_info_event_like(
        &mut self,
        event_id: &str,
        liked: bool,
    ) -> Result<(), String> {
        let id = validate_safe_path_segment("event_id", event_id)?;
        let prefix = if liked {
            EVENTS_ADD_LIKE_PREFIX
        } else {
            EVENTS_DEL_LIKE_PREFIX
        };
        let path = format!("{prefix}/{id}");
        let body = self
            .info_post_write("info_event_like_write", &path, &[], &[])
            .await?;
        let outcome = parse_event_write_result(&body)
            .map_err(|err| self.record_error(format!("event like parse: {err}")))?;
        if !outcome.accepted {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "event like update was not accepted".to_owned()),
            ));
        }
        Ok(())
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

    /// Loads the department service guide (`xjgfwcx`) left navigation units from
    /// `https://xjgfwxx.tsinghua.edu.cn/b/xjgfwcx/index/left`.
    pub async fn load_department_guide_units(&mut self) -> Result<Vec<DepartmentGuideUnit>, String> {
        self.allow_live_operation()?;
        let adapter = self.xjgfwxx_adapter();
        let summaries = adapter
            .list_departments()
            .await
            .map_err(|err| self.record_error(format!("department guide units: {err}")))?;
        Ok(xjg_departments_to_guide_units(summaries))
    }

    /// Loads the department phonebook entries for a given unit code (`dwbh`) from
    /// `https://xjgfwxx.tsinghua.edu.cn/b/xjgfwcx/index/right_txl`.
    pub async fn load_department_phonebook(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<DepartmentPhoneEntry>, String> {
        self.allow_live_operation()?;
        let code = validate_safe_path_segment("unit_code", unit_code)?;
        let adapter = self.xjgfwxx_adapter();
        let dir = adapter
            .fetch_department_directory(&code)
            .await
            .map_err(|err| self.record_error(format!("department phonebook: {err}")))?;
        Ok(xjg_directory_to_phonebook(dir))
    }

    /// Loads filtered and paginated portal apps (`/b/yyfw/vyyfwxx/info/portal_fg/common/getAppList`).
    pub async fn load_info_portal_apps(
        &mut self,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<PortalAppEntry>, String> {
        let payload =
            build_app_list_query_json(category_code, department_code, keyword, page, page_size)
                .map_err(|err| self.record_error(format!("portal apps query: {err}")))?;
        let body = self
            .info_post_json("info_portal_apps_list", PORTAL_APP_LIST_PATH, &payload)
            .await?;
        parse_portal_apps_list(&body)
            .map_err(|err| self.record_error(format!("portal apps list parse: {err}")))
    }

    /// Loads recommended/suggested portal apps (`getSuggestAppList`).
    pub async fn load_info_portal_suggested_apps(&mut self) -> Result<Vec<PortalAppEntry>, String> {
        let body = self
            .info_post_form("info_portal_suggest_apps", PORTAL_APP_SUGGEST_PATH, &[], &[])
            .await?;
        parse_portal_apps_list(&body)
            .map_err(|err| self.record_error(format!("portal suggested apps parse: {err}")))
    }

    /// Loads the current user's favorited portal app IDs (`querySelfFocuseAppList`).
    pub async fn load_info_portal_self_favorite_app_ids(&mut self) -> Result<Vec<String>, String> {
        let body = self
            .info_post_form(
                "info_portal_self_favorite_apps",
                PORTAL_APP_SELF_FAVORITES_PATH,
                &[],
                &[],
            )
            .await?;
        parse_self_favorite_app_ids(&body)
            .map_err(|err| self.record_error(format!("portal self favorite apps parse: {err}")))
    }

    /// Likes or unlikes a portal app (`{addLike,delLike}/YYFW/{yyfw_id}`, single-shot write).
    pub async fn set_info_portal_app_like(
        &mut self,
        yyfw_id: &str,
        liked: bool,
    ) -> Result<(), String> {
        let path = if liked {
            build_add_like_path(yyfw_id)
        } else {
            build_del_like_path(yyfw_id)
        }
        .map_err(|err| self.record_error(format!("portal app like path: {err}")))?;
        let body = self
            .info_post_write("info_portal_app_like_write", &path, &[], &[])
            .await?;
        let outcome = parse_portal_write_result(&body)
            .map_err(|err| self.record_error(format!("portal app like parse: {err}")))?;
        if !outcome.success {
            return Err(self.record_error(
                outcome
                    .message
                    .unwrap_or_else(|| "portal app like update was not accepted".to_owned()),
            ));
        }
        Ok(())
    }

    /// Loads aggregated unified search tab totals (`getTypeSumSize`).
    pub async fn load_info_unified_search_counts(
        &mut self,
        keyword: &str,
    ) -> Result<PortalUnifiedSearchCounts, String> {
        self.load_info_unified_search_counts_filtered(keyword, None, None, None, None, None)
            .await
    }

    /// Loads aggregated unified search tab totals (`getTypeSumSize`) with optional
    /// filter overrides (`fbdw`, `searchType`, `matchExact`, `dwnm`, `date_type`).
    pub async fn load_info_unified_search_counts_filtered(
        &mut self,
        keyword: &str,
        fbdw: Option<&str>,
        search_type: Option<&str>,
        match_exact: Option<bool>,
        dwnm: Option<&str>,
        date_type: Option<&str>,
    ) -> Result<PortalUnifiedSearchCounts, String> {
        let kw = validate_non_empty_keyword("keyword", keyword)?;
        let fbdw_val = fbdw.map(str::trim).unwrap_or("");
        let search_type_val = search_type.map(str::trim).unwrap_or("");
        let match_exact_val = match match_exact {
            Some(true) => "true",
            Some(false) => "false",
            None => "",
        };
        let dwnm_val = dwnm.map(str::trim).unwrap_or("");
        let date_type_val = date_type
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("ALL");
        let body = self
            .info_post_form(
                "info_portal_unified_search_counts",
                PORTAL_SEARCH_TYPE_SUM_PATH,
                &[
                    ("searchParam", kw.as_str()),
                    ("fbdw", fbdw_val),
                    ("searchType", search_type_val),
                    ("matchExact", match_exact_val),
                    ("dwnm", dwnm_val),
                    ("esDate_currentDateType", date_type_val),
                ],
                &[],
            )
            .await?;
        parse_unified_search_counts(&body)
            .map_err(|err| self.record_error(format!("unified search counts parse: {err}")))
    }

    /// Searches across both campus news and campus events (`getXnzxAndHdrcPageList`)
    /// using the `esParamClass=<JSON>` form encoding.
    pub async fn search_info_unified(
        &mut self,
        keyword: &str,
        page: u32,
        page_size: u32,
    ) -> Result<PortalUnifiedSearchPage, String> {
        if page == 0 || page_size == 0 {
            return Err(self.record_error("page and page_size must be at least 1"));
        }
        let kw = validate_non_empty_keyword("keyword", keyword)?;
        let mut query = crate::info_workbench::InfoSearchQuery::new(kw);
        query.current_page = page;
        let form_owned = crate::info_workbench::build_es_param_class_form(&query)
            .map_err(|err| self.record_error(format!("unified search form: {err}")))?;
        let form_refs: Vec<(&str, &str)> = form_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_form(
                "info_portal_unified_search",
                PORTAL_SEARCH_UNIFIED_PATH,
                &form_refs,
                &[],
            )
            .await?;
        parse_unified_search_page(&body)
            .map_err(|err| self.record_error(format!("unified search parse: {err}")))
    }

    /// Loads department service guide items for a unit code (`xjgfwcx/index/right`)
    /// from `https://xjgfwxx.tsinghua.edu.cn`.
    pub async fn load_department_service_items(
        &mut self,
        unit_code: &str,
    ) -> Result<Vec<DepartmentServiceItem>, String> {
        self.allow_live_operation()?;
        let code = validate_safe_path_segment("unit_code", unit_code)?;
        let adapter = self.xjgfwxx_adapter();
        let detail = adapter
            .fetch_department_detail(&code)
            .await
            .map_err(|err| self.record_error(format!("department service items: {err}")))?;
        Ok(xjg_detail_to_service_items(detail))
    }

    /// Searches department service guide items by keyword (`xjgfwcx/index/query_sx`)
    /// from `https://xjgfwxx.tsinghua.edu.cn`.
    pub async fn search_department_service_items(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<DepartmentServiceItem>, String> {
        self.allow_live_operation()?;
        let kw = validate_non_empty_keyword("keyword", keyword)?;
        let adapter = self.xjgfwxx_adapter();
        let result = adapter
            .search_services(&kw)
            .await
            .map_err(|err| self.record_error(format!("department service search: {err}")))?;
        Ok(xjg_search_to_service_items(result))
    }

    // -----------------------------------------------------------------------
    // 4. News Enhancements & Graduate / `zhjw` Read-Only Views
    // -----------------------------------------------------------------------

    /// Loads campus headline carousel items (`XueXiaoXinWen/json`).
    pub async fn load_campus_headlines(&mut self) -> Result<Vec<CampusHeadlineItem>, String> {
        let body = self
            .info_post_form("info_campus_headlines", NEWS_CAROUSEL_PATH, &[], &[])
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

    /// Loads home news section items (including pinned `zdList`) from
    /// `/b/info/xxfb_fg/xnzx/getindex`.
    pub async fn load_info_home_news(
        &mut self,
        channel_id: &str,
    ) -> Result<Vec<InfoHomeNewsItem>, String> {
        let normalized = normalize_home_news_channel_id(channel_id);
        let lmid = validate_safe_path_segment("channel_id", &normalized)?;
        let body = self
            .info_get_page(
                "info_home_news",
                NEWS_HOME_SECTION_PATH,
                &[("lmid", lmid.as_str()), ("preview", "N")],
            )
            .await?;
        parse_home_news_section(&body)
            .map_err(|err| self.record_error(format!("home news section parse: {err}")))
    }

    /// Checks whether the authenticated user has liked an INFO news article
    /// (`/b/info/gxfw_fg/common/isLike/XXFB/{xxid}`).
    pub async fn check_info_news_is_like(&mut self, xxid: &str) -> Result<bool, String> {
        let path = news_is_like_path(xxid)
            .map_err(|err| self.record_error(format!("news isLike path: {err}")))?;
        let body = self
            .info_post_form("info_news_is_like", &path, &[], &[])
            .await?;
        parse_news_is_like(&body)
            .map_err(|err| self.record_error(format!("news isLike parse: {err}")))
    }

    /// Downloads a general (non-PDF or PDF) INFO news attachment via
    /// `/f/wj/openNewWindow?fileId={wjid}` returning bytes, filename, and content-type.
    pub async fn download_info_news_attachment(
        &mut self,
        file_id: &str,
    ) -> Result<InfoDownloadedFile, String> {
        let _validated = news_attachment_download_path(file_id)
            .map_err(|err| self.record_error(format!("news attachment path: {err}")))?;
        let clean = file_id.trim();
        let direct_path = format!(
            "{}/{clean}",
            crate::info_service_hall::SERVICE_HALL_FILE_DOWNLOAD_PREFIX
        );
        if let Ok(file) = self
            .info_get_bytes(
                "info_news_attachment_download_direct",
                &direct_path,
                &[],
                MAX_INFO_ATTACHMENT_DOWNLOAD_BYTES,
            )
            .await
        {
            if !file.bytes.is_empty() && !looks_like_html_document_bytes(&file.bytes) {
                return Ok(file);
            }
        }
        self.info_get_bytes(
            "info_news_attachment_download",
            crate::info_extras_read::NEWS_ATTACHMENT_DOWNLOAD_PATH,
            &[("fileId", clean)],
            MAX_INFO_ATTACHMENT_DOWNLOAD_BYTES,
        )
        .await
    }

    /// Downloads a free graduate electronic transcript PDF from `zhjw`
    /// (`/cjddyb.v_zzfw_zzdy_yjsdysq_yjs.do?cm=download_yjsdzcjd_mf&sqid={sqid}`).
    pub async fn download_self_print_transcript_pdf(
        &mut self,
        sqid: &str,
    ) -> Result<Vec<u8>, String> {
        let path = self_print_pdf_download_path(sqid)
            .map_err(|err| self.record_error(format!("self-print pdf path: {err}")))?;
        let bytes = self
            .zhjw_get_bytes(
                "zhjw_self_print_transcript_pdf",
                &path,
                MAX_ZHJW_PDF_DOWNLOAD_BYTES,
            )
            .await?;
        validate_pdf_bytes(&bytes)
            .map_err(|err| self.record_error(format!("self-print transcript pdf: {err}")))?;
        Ok(bytes)
    }

    /// Loads and parses the graduate English transcript from `zhjw`
    /// (`/cj.cjCjbAll.do?m=yjs_cjdcx&cjdlx=yw`).
    pub async fn load_graduate_english_transcript(
        &mut self,
    ) -> Result<RegistrarGradeReport, String> {
        let body = self
            .zhjw_get_page(
                "zhjw_graduate_english_transcript",
                ZHJW_ENGLISH_TRANSCRIPT_PATH,
            )
            .await?;
        parse_graduate_english_transcript_html(&body)
            .map_err(|err| self.record_error(format!("graduate english transcript: {err}")))
    }

    // -----------------------------------------------------------------------
    // 5. INFO Session Profile & App Redirect Resolver
    // -----------------------------------------------------------------------

    /// Loads the authenticated user's INFO portal profile (`/b/info/gxfw_fg/common/grjbxx`),
    /// enriched best-effort with the IC card portrait, AUTHWEB account settings, and any
    /// verified Tsinghua Mail address observed in this session.
    pub async fn load_info_user_profile(&mut self) -> Result<InfoUserProfile, String> {
        self.ensure_info_portal_session().await?;
        let login_username = self
            .coordinator
            .registry()
            .snapshot_for(ServiceId::Identity)
            .user
            .map(|u| u.username);

        let mut profile = {
            let Some(adapter) = self.info_adapter.as_ref() else {
                return Err(self.record_error("INFO 服务会话尚未建立"));
            };
            adapter
                .fetch_user_profile(&self.coordinator)
                .await
                .map_err(|err| self.map_info_portal_error("info_user_profile", err))?
        };

        let mut raw_phone: Option<String> = None;
        if let Some(adapter) = self.info_adapter.as_ref() {
            if let Ok(avatar) = adapter.fetch_ic_card_picture(&self.coordinator).await {
                profile.avatar_base64 = Some(avatar.base64);
                profile.avatar_content_type = Some(avatar.content_type);
            }
            if let Ok(authweb) = adapter
                .fetch_authweb_account_settings(&self.coordinator)
                .await
            {
                if profile.username.is_none() {
                    profile.username = authweb.username;
                }
                if profile.name.is_none() {
                    profile.name = authweb.name;
                }
                if profile.unit_name.is_none() {
                    profile.unit_name = authweb.unit_name;
                }
                if profile.masked_phone.is_none() {
                    profile.masked_phone = authweb.masked_phone;
                }
                raw_phone = authweb.raw_phone;
            }
        }

        if profile.email.is_none() {
            if let Some(login) = login_username.as_deref() {
                if let Some(mail_addr) = self.cached_mail_email_for(login) {
                    profile.email = Some(mail_addr.to_owned());
                }
            }
        }

        if profile.academic_stage.is_none() {
            profile.academic_stage = crate::info_profile_enrichment::infer_academic_stage_label(
                &profile.user_id,
                profile.identity_type.as_deref(),
            );
        }

        if let Some(login) = login_username.as_deref() {
            self.record_info_user_profile(login, &profile, raw_phone);
        }

        Ok(profile)
    }

    /// Resolves a portal app `yyfwid` or `roamingToApp?yyfwid=...` link into a
    /// fresh WebVPN-mapped target URL via `onlineAppRedirect` for WebView handoff.
    pub async fn resolve_info_app_redirect_url(
        &mut self,
        yyfw_id_or_roaming_url: &str,
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        adapter
            .resolve_app_redirect_url(yyfw_id_or_roaming_url)
            .await
            .map_err(|err| self.map_info_portal_error("info_app_redirect", err))
    }

    // -----------------------------------------------------------------------
    // 6. 师生综合服务大厅 (/b/service/yzs_sxb/*) & Search History / Filter Tree
    // -----------------------------------------------------------------------

    /// Loads aggregate service hall counts (`xsSum`, `xmSum`, `fwlSum`).
    pub async fn load_info_service_hall_count(&mut self) -> Result<InfoServiceHallCount, String> {
        let body = self
            .info_post_form("info_service_hall_count", SERVICE_HALL_COUNT_PATH, &[], &[])
            .await?;
        parse_service_count(&body)
            .map_err(|err| self.record_error(format!("info service hall count: {err}")))
    }

    /// Loads a paginated & filtered page of 师生综合服务大厅 items.
    pub async fn load_info_service_hall_list(
        &mut self,
        query: &InfoServiceHallQuery,
    ) -> Result<InfoServiceHallPage, String> {
        let form_owned = build_service_list_form(query)
            .map_err(|err| self.record_error(format!("info service hall list query: {err}")))?;
        let form_refs: Vec<(&str, &str)> = form_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_post_form(
                "info_service_hall_list",
                SERVICE_HALL_LIST_PATH,
                &form_refs,
                &[],
            )
            .await?;
        parse_service_list(&body)
            .map_err(|err| self.record_error(format!("info service hall list: {err}")))
    }

    /// Loads filter dictionary codes (roles, business types, handling modes, departments).
    pub async fn load_info_service_hall_init_codes(
        &mut self,
    ) -> Result<InfoServiceHallInitCodes, String> {
        let body = self
            .info_post_form(
                "info_service_hall_init_codes",
                SERVICE_HALL_INIT_CODE_PATH,
                &[],
                &[],
            )
            .await?;
        parse_service_init_codes(&body)
            .map_err(|err| self.record_error(format!("info service hall init codes: {err}")))
    }

    /// Loads common/frequently used service hall items.
    pub async fn load_info_service_hall_common_list(
        &mut self,
    ) -> Result<Vec<InfoServiceHallItem>, String> {
        let body = self
            .info_post_form(
                "info_service_hall_common_list",
                SERVICE_HALL_COMMON_LIST_PATH,
                &[],
                &[],
            )
            .await?;
        parse_service_items_list(&body)
            .map_err(|err| self.record_error(format!("info service hall common list: {err}")))
    }

    /// Loads the authenticated user's favorited service hall items.
    pub async fn load_info_service_hall_favorites_list(
        &mut self,
    ) -> Result<Vec<InfoServiceHallItem>, String> {
        let body = self
            .info_post_form(
                "info_service_hall_favorites_list",
                SERVICE_HALL_FAVORITES_LIST_PATH,
                &[],
                &[],
            )
            .await?;
        parse_service_items_list(&body)
            .map_err(|err| self.record_error(format!("info service hall favorites list: {err}")))
    }

    /// Loads the description for a portal application (`getYyfwjs?yyfwid=...`).
    pub async fn load_info_portal_app_description(
        &mut self,
        yyfw_id: &str,
    ) -> Result<InfoPortalAppDescription, String> {
        let query_owned = build_app_description_query(yyfw_id)
            .map_err(|err| self.record_error(format!("info portal app description query: {err}")))?;
        let query_refs: Vec<(&str, &str)> = query_owned
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = self
            .info_get_page(
                "info_portal_app_description",
                PORTAL_APP_DESCRIPTION_PATH,
                &query_refs,
            )
            .await?;
        parse_portal_app_description(yyfw_id, &body)
            .map_err(|err| self.record_error(format!("info portal app description: {err}")))
    }

    /// Loads the user's recent portal search history (`getSearchData`).
    pub async fn load_info_portal_search_history(
        &mut self,
    ) -> Result<InfoPortalSearchHistory, String> {
        let body = self
            .info_get_page(
                "info_portal_search_history",
                PORTAL_SEARCH_HISTORY_PATH,
                &[],
            )
            .await?;
        parse_portal_search_history(&body)
            .map_err(|err| self.record_error(format!("info portal search history: {err}")))
    }

    /// Loads the portal app category & responsible department filter tree (`getYwlbAndFzbm?sbsp=p`).
    pub async fn load_info_portal_filter_tree(&mut self) -> Result<InfoPortalFilterTree, String> {
        let query = build_filter_tree_query();
        let body = self
            .info_post_form(
                "info_portal_filter_tree",
                PORTAL_APP_FILTER_TREE_PATH,
                &[],
                &query,
            )
            .await?;
        parse_portal_filter_tree(&body)
            .map_err(|err| self.record_error(format!("info portal filter tree: {err}")))
    }

    // -----------------------------------------------------------------------
    // 7. Wave 1 Extended INFO Portal, Department, and ZHJW Extras
    // -----------------------------------------------------------------------

    pub(super) async fn ensure_zhjw_base_url(&mut self) -> Result<Url, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_reader_session(&user).await?;

        if !self.service_session_is_proven(ServiceId::Registrar) {
            if self.learn_source.is_some() {
                self.establish_registrar_runtime(&user).await?;
            } else {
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
        Ok(base_url)
    }

    // --- info_news extended ---

    pub async fn load_info_news_ai_translate(
        &mut self,
        xxid: &str,
    ) -> Result<crate::info_news::NewsTranslation, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::ai_translate_news_stream(adapter, &self.coordinator, xxid)
            .await
            .map_err(|err| self.record_error(format!("info news ai translate: {err}")))
    }

    pub async fn load_info_news_departments(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsDepartmentOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_departments(adapter, &self.coordinator, lmid)
            .await
            .map_err(|err| self.record_error(format!("info news departments: {err}")))
    }

    pub async fn load_info_news_subcategories(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsSubcategoryOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_subcategories(adapter, &self.coordinator, lmid)
            .await
            .map_err(|err| self.record_error(format!("info news subcategories: {err}")))
    }

    pub async fn load_info_news_banner(
        &mut self,
        lmid: Option<&str>,
    ) -> Result<Vec<crate::info_news::NewsBannerItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_banner(adapter, &self.coordinator, lmid)
            .await
            .map_err(|err| self.record_error(format!("info news banner: {err}")))
    }

    pub async fn load_info_recent_news(
        &mut self,
        o_type: &str,
        page: u32,
        page_size: u32,
    ) -> Result<crate::info_news::NewsPage, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_recent_news(adapter, &self.coordinator, o_type, page, page_size)
            .await
            .map_err(|err| self.record_error(format!("info recent news: {err}")))
    }

    pub async fn load_info_news_media(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<crate::info_news::NewsMediaItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_media(adapter, &self.coordinator, xxids)
            .await
            .map_err(|err| self.record_error(format!("info news media: {err}")))
    }

    // --- info_events extended ---

    pub async fn load_info_event_week_calendar(
        &mut self,
        date_str: &str,
    ) -> Result<Vec<crate::info_events::InfoEventWeekDay>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_week_calendar(adapter, &self.coordinator, date_str)
            .await
            .map_err(|err| self.record_error(format!("info event week calendar: {err}")))
    }

    pub async fn load_info_event_attachment_url(
        &mut self,
        wjid: &str,
    ) -> Result<crate::info_events::InfoEventAttachmentUrl, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_event_attachment_url(adapter, &self.coordinator, wjid)
            .await
            .map_err(|err| self.record_error(format!("info event attachment url: {err}")))
    }

    pub async fn load_info_event_media(
        &mut self,
        hdrc_ids: &[&str],
    ) -> Result<Vec<crate::info_events::InfoEventMediaItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_event_media(adapter, &self.coordinator, hdrc_ids)
            .await
            .map_err(|err| self.record_error(format!("info event media: {err}")))
    }

    pub async fn load_info_favorite_events_by_day(
        &mut self,
        day: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_favorite_events_by_day(adapter, &self.coordinator, day)
            .await
            .map_err(|err| self.record_error(format!("info favorite events by day: {err}")))
    }

    pub async fn load_info_favorite_events_by_month(
        &mut self,
        month: &str,
    ) -> Result<Vec<crate::info_events::InfoEventItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_favorite_events_by_month(adapter, &self.coordinator, month)
            .await
            .map_err(|err| self.record_error(format!("info favorite events by month: {err}")))
    }

    // --- info_portal_apps extended ---

    pub async fn load_info_recommended_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_recommended_apps(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info recommended apps: {err}")))
    }

    pub async fn load_info_hot_apps(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_hot_apps(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info hot apps: {err}")))
    }

    pub async fn load_info_dept_hot_apps(
        &mut self,
        dwnm: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_dept_hot_apps(adapter, &self.coordinator, dwnm)
            .await
            .map_err(|err| self.record_error(format!("info dept hot apps: {err}")))
    }

    pub async fn load_info_self_liked_apps(&mut self) -> Result<Vec<String>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_self_liked_apps(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info self liked apps: {err}")))
    }

    pub async fn record_info_search_history(
        &mut self,
        keyword: &str,
    ) -> Result<crate::info_portal_apps::PortalWriteResult, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::record_search_history(adapter, &self.coordinator, keyword)
            .await
            .map_err(|err| self.record_error(format!("info record search history: {err}")))
    }

    // --- info_service_hall extended ---

    pub async fn load_info_service_search_tips(
        &mut self,
        query: &str,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceSearchTip>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_search_tips(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info service search tips: {err}")))
    }

    pub async fn load_info_service_departments(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceDepartment>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_departments(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info service departments: {err}")))
    }

    pub async fn load_info_service_hall_notices(
        &mut self,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceHallNotice>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_hall_notices(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info service hall notices: {err}")))
    }

    // --- info_workbench extended ---

    pub async fn set_info_profile_preference(
        &mut self,
        key: &str,
        value: &str,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::set_profile_preference(adapter, &self.coordinator, key, value)
            .await
            .map_err(|err| self.record_error(format!("info set profile preference: {err}")))
    }

    pub async fn set_info_portal_language(&mut self, lang: &str) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::set_portal_language(adapter, &self.coordinator, lang)
            .await
            .map_err(|err| self.record_error(format!("info set portal language: {err}")))
    }

    pub async fn load_info_common_services_list(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchApp>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_common_services_list(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info common services list: {err}")))
    }

    // --- info_department ---

    pub async fn load_info_department_info(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentInfo, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_info(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info department info: {err}")))
    }

    pub async fn load_info_department_rotations(
        &mut self,
        code: &str,
    ) -> Result<Vec<crate::info_department::DepartmentRotationItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_rotations(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info department rotations: {err}")))
    }

    pub async fn load_info_department_columns(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumn>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_columns(adapter, &self.coordinator, dwh)
            .await
            .map_err(|err| self.record_error(format!("info department columns: {err}")))
    }

    pub async fn load_info_department_is_favorite(
        &mut self,
        code: &str,
    ) -> Result<bool, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::is_department_favorite(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info department is favorite: {err}")))
    }

    pub async fn add_info_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::add_department_favorite(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info add department favorite: {err}")))
    }

    pub async fn remove_info_department_favorite(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentWriteResult, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::remove_department_favorite(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info remove department favorite: {err}")))
    }

    // --- info_extras_read (ZHJW extended) ---

    pub async fn load_all_completed_grades(
        &mut self,
    ) -> Result<crate::info_extras_read::CompletedGradesReport, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_all_completed_grades(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("all completed grades: {err}")))
    }

    pub async fn load_student_status_info(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentStatusInfo, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_student_status_info(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("student status info: {err}")))
    }

    pub async fn load_student_photo_bytes(
        &mut self,
    ) -> Result<crate::info_extras_read::StudentPhotoBytes, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_student_photo_bytes(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("student photo bytes: {err}")))
    }

    pub async fn load_open_office_hours(
        &mut self,
    ) -> Result<crate::info_extras_read::OpenOfficeHoursPage, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_open_office_hours(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("open office hours: {err}")))
    }

    pub async fn load_cet_ticket_info(
        &mut self,
    ) -> Result<crate::info_extras_read::CetTicketInfo, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_cet_ticket_info(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("cet ticket info: {err}")))
    }

    pub async fn load_major_training_plan(
        &mut self,
    ) -> Result<crate::info_extras_read::MajorTrainingPlan, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_major_training_plan(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("major training plan: {err}")))
    }

    pub async fn load_thesis_review_status(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisReviewStatus, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_thesis_review_status(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("thesis review status: {err}")))
    }

    pub async fn load_thesis_defense_info(
        &mut self,
    ) -> Result<crate::info_extras_read::ThesisDefenseInfo, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_thesis_defense_info(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("thesis defense info: {err}")))
    }

    pub async fn load_graduation_pre_apply_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationPreApplyStatus, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_graduation_pre_apply_status(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("graduation pre apply status: {err}")))
    }

    pub async fn load_graduation_clearance_status(
        &mut self,
    ) -> Result<crate::info_extras_read::GraduationClearanceStatus, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_graduation_clearance_status(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("graduation clearance status: {err}")))
    }

    pub async fn load_degree_application_checklist(
        &mut self,
    ) -> Result<crate::info_extras_read::DegreeApplicationChecklist, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::info_extras_read::fetch_degree_application_checklist(&transport, &base_url)
            .await
            .map_err(|err| self.record_error(format!("degree application checklist: {err}")))
    }

    // --- Wave 2 INFO Portal P1 additions ---

    pub async fn load_info_service_hall_detail(
        &mut self,
        sxid: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallDetail, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_hall_detail(adapter, &self.coordinator, sxid)
            .await
            .map_err(|err| self.record_error(format!("info service hall detail: {err}")))
    }

    pub async fn search_info_service_hall(
        &mut self,
        keyword: &str,
        page: u32,
        rows: u32,
    ) -> Result<crate::info_service_hall::InfoServiceHallPage, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::search_service_hall(adapter, &self.coordinator, keyword, page, rows)
            .await
            .map_err(|err| self.record_error(format!("info service hall search: {err}")))
    }

    pub async fn set_info_service_hall_favorite(
        &mut self,
        sxid: &str,
        favorite: bool,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::set_service_hall_favorite(adapter, &self.coordinator, sxid, favorite)
            .await
            .map_err(|err| self.record_error(format!("info service hall favorite: {err}")))
    }

    pub async fn download_info_service_hall_file(
        &mut self,
        wjid: &str,
    ) -> Result<Vec<u8>, String> {
        let clean = validate_safe_path_segment("wjid", wjid)?;
        let primary_err = match self
            .info_get_bytes(
                "info_service_hall_file_download",
                crate::info_service_hall::SERVICE_HALL_FILE_PREVIEW_PATH,
                &[("fileId", clean.as_str())],
                MAX_INFO_ATTACHMENT_DOWNLOAD_BYTES,
            )
            .await
        {
            Ok(file) if !file.bytes.is_empty() && !looks_like_html_document_bytes(&file.bytes) => {
                return Ok(file.bytes);
            }
            Ok(_) => "primary preview route returned empty or HTML document".to_owned(),
            Err(err) => err,
        };

        let direct_path = format!(
            "{}/{clean}",
            crate::info_service_hall::SERVICE_HALL_FILE_DOWNLOAD_PREFIX
        );
        match self
            .info_get_bytes(
                "info_service_hall_file_download_direct",
                &direct_path,
                &[],
                MAX_INFO_ATTACHMENT_DOWNLOAD_BYTES,
            )
            .await
        {
            Ok(file) if !file.bytes.is_empty() && !looks_like_html_document_bytes(&file.bytes) => {
                Ok(file.bytes)
            }
            Ok(_) => Err(self.record_error(format!(
                "info service hall file: returned empty or HTML document ({primary_err})"
            ))),
            Err(err) => Err(err),
        }
    }

    pub async fn load_info_service_department_name(
        &mut self,
        dwh: &str,
    ) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_department_name(adapter, &self.coordinator, dwh)
            .await
            .map_err(|err| self.record_error(format!("info service department name: {err}")))
    }

    pub async fn load_info_service_departments_filtered(
        &mut self,
        query: &crate::info_service_hall::InfoServiceHallQuery,
    ) -> Result<Vec<crate::info_service_hall::InfoServiceDepartment>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::fetch_service_departments_filtered(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info service departments filtered: {err}")))
    }

    pub async fn edit_info_subscribe_condition(
        &mut self,
        rule_id: &str,
        module_id: &str,
        dygz: &str,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::edit_subscribe_condition(adapter, &self.coordinator, rule_id, module_id, dygz)
            .await
            .map_err(|err| self.record_error(format!("info edit subscribe condition: {err}")))
    }

    pub async fn load_info_ic_card_picture_bytes(&mut self) -> Result<Vec<u8>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_ic_card_picture_bytes(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info ic card picture: {err}")))
    }

    pub async fn load_info_favorite_apps_grouped(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchApp>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_favorite_apps_grouped(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info favorite apps grouped: {err}")))
    }

    pub async fn check_info_event_is_like(&mut self, event_id: &str) -> Result<bool, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::check_event_is_like(adapter, &self.coordinator, event_id)
            .await
            .map_err(|err| self.record_error(format!("info event is like: {err}")))
    }

    pub async fn load_info_event_ai_translate(&mut self, event_id: &str) -> Result<String, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::ai_translate_event(adapter, &self.coordinator, event_id)
            .await
            .map_err(|err| self.record_error(format!("info event ai translate: {err}")))
    }

    pub async fn load_info_event_summaries(
        &mut self,
        event_ids: &[String],
    ) -> Result<std::collections::BTreeMap<String, String>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_event_summaries(adapter, &self.coordinator, event_ids)
            .await
            .map_err(|err| self.record_error(format!("info event summaries: {err}")))
    }

    pub async fn load_info_news_subcategory_children(
        &mut self,
        parent_id: &str,
    ) -> Result<Vec<crate::info_news::NewsSubcategoryOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_subcategory_children(adapter, &self.coordinator, parent_id)
            .await
            .map_err(|err| self.record_error(format!("info news subcategory children: {err}")))
    }

    pub async fn load_info_news_focus_status(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, bool)>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_focus_status(adapter, &self.coordinator, xxids)
            .await
            .map_err(|err| self.record_error(format!("info news focus status: {err}")))
    }

    pub async fn load_info_news_top_status(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, bool)>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_top_status(adapter, &self.coordinator, xxids)
            .await
            .map_err(|err| self.record_error(format!("info news top status: {err}")))
    }

    pub async fn load_info_news_summaries(
        &mut self,
        xxids: &[&str],
    ) -> Result<Vec<(String, String)>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_news_summaries(adapter, &self.coordinator, xxids)
            .await
            .map_err(|err| self.record_error(format!("info news summaries: {err}")))
    }

    pub async fn load_info_portal_app_subcategories(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_portal_app_subcategories(adapter, &self.coordinator, category_code)
            .await
            .map_err(|err| self.record_error(format!("info portal app subcategories: {err}")))
    }

    pub async fn load_info_portal_app_departments_by_category(
        &mut self,
        category_code: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_portal_app_departments_by_category(adapter, &self.coordinator, category_code)
            .await
            .map_err(|err| self.record_error(format!("info portal app depts by category: {err}")))
    }

    pub async fn load_info_portal_app_menu_list(
        &mut self,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_portal_app_menu_list(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info portal app menu list: {err}")))
    }

    pub async fn search_info_personal_apps(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppEntry>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::search_personal_apps(adapter, &self.coordinator, keyword)
            .await
            .map_err(|err| self.record_error(format!("info personal apps search: {err}")))
    }

    pub async fn search_info_personal_favorite_departments(
        &mut self,
        keyword: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppDepartmentOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::search_personal_favorite_departments(adapter, &self.coordinator, keyword)
            .await
            .map_err(|err| self.record_error(format!("info personal fav depts search: {err}")))
    }

    pub async fn load_info_department_directory(
        &mut self,
    ) -> Result<Vec<crate::info_department::DepartmentDirectoryEntry>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_directory(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info department directory: {err}")))
    }

    // --- classroom_read / assessment_read / bank_read extended ---

    pub async fn load_my_classroom_applications(
        &mut self,
    ) -> Result<crate::classroom_read::ClassroomApplicationList, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_classroom_reader_session(&user).await?;
        let Some(adapter) = self.classroom_adapter.as_ref() else {
            return Err(self.record_error("教室借用服务会话尚未建立"));
        };
        adapter
            .fetch_my_classroom_applications()
            .await
            .map_err(|err| self.record_error(format!("my classroom applications: {err}")))
    }

    pub async fn load_history_evaluations(
        &mut self,
    ) -> Result<crate::assessment_read::HistoryEvaluationList, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_assessment_reader_session(&user).await?;
        let Some(adapter) = self.assessment_adapter.as_ref() else {
            return Err(self.record_error("教学评估服务会话尚未建立"));
        };
        adapter
            .fetch_history_evaluations()
            .await
            .map_err(|err| self.record_error(format!("history evaluations: {err}")))
    }

    fn rewrite_finance_url(resolved_base: Option<&Url>, canonical: &str) -> String {
        let Some(base) = resolved_base else {
            return canonical.to_owned();
        };
        let Ok(orig) = Url::parse(canonical) else {
            return canonical.to_owned();
        };
        let is_jxxxfw = orig
            .host_str()
            .is_some_and(|h| h.eq_ignore_ascii_case("jxxxfw.cic.tsinghua.edu.cn"));
        if !is_jxxxfw {
            if base
                .host_str()
                .is_some_and(|h| h.eq_ignore_ascii_case("webvpn.tsinghua.edu.cn"))
            {
                let mut origin = base.clone();
                origin.set_path("");
                origin.set_query(None);
                origin.set_fragment(None);
                if let Ok(mapped) = crate::webview_session::map_tsinghua_url_to_webvpn(&orig, &origin) {
                    return mapped.to_string();
                }
            }
            return canonical.to_owned();
        }
        let mut out = base.clone();
        let base_path = out.path().trim_end_matches('/');
        let orig_path = orig.path();
        out.set_path(&format!("{base_path}{orig_path}"));
        out.set_query(orig.query());
        out.to_string()
    }

    fn is_finance_info_retryable_error(err: &str, raw: Option<&str>) -> bool {
        let lower = err.to_ascii_lowercase();
        let raw_lower = raw.map(|r| r.to_ascii_lowercase()).unwrap_or_default();
        lower.contains("session")
            || lower.contains("expired")
            || lower.contains("500")
            || lower.contains("401")
            || lower.contains("403")
            || err.contains("会话")
            || err.contains("登录")
            || raw_lower.contains("session")
            || raw_lower.contains("expired")
            || raw_lower.contains("500")
            || raw_lower.contains("401")
            || raw_lower.contains("403")
            || raw_lower.contains("login")
    }

    fn is_finance_query_retryable(err: &crate::bank_read::FinanceQueryError) -> bool {
        err.is_session_expired()
            || matches!(
                err,
                crate::bank_read::FinanceQueryError::HttpStatus { status }
                    if status.as_u16() == 500 || status.as_u16() == 401 || status.as_u16() == 403
            )
    }

    async fn ensure_info_session_for_finance(&mut self, user: &UserIdentity) -> Result<(), String> {
        if let Err(err) = self.ensure_info_reader_session(user).await {
            if Self::is_finance_info_retryable_error(&err, self.last_raw_error()) {
                self.refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await?;
                self.ensure_info_reader_session(user).await?;
            } else {
                return Err(err);
            }
        }
        Ok(())
    }

    async fn ensure_finance_query_transport(
        &mut self,
    ) -> Result<(crate::CampusHttpTransport, Option<Url>), String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_session_for_finance(&user).await?;
        // Roam to jxxxfw.cic.tsinghua.edu.cn via INFO portal's 交费信息 app so
        // the WebVPN jxxxfw session cookie is established with a valid ticket.
        let mut settled = None;
        for attempt in 0..2 {
            let roam_entry = self
                .info_adapter
                .as_ref()
                .and_then(|adapter| {
                    adapter
                        .config()
                        .target_url("/f/info/portal_fg/teacher/roamingToApp")
                        .ok()
                        .map(|mut u| {
                            u.set_query(Some("yyfwid=FEB9E1CD3E0E364BC1566E6E179F5748"));
                            u
                        })
                })
                .map(|u| u.to_string())
                .unwrap_or_else(|| crate::bank_read::TUITION_PAYMENT_INFO_URL.to_owned());
            settled = self
                .bootstrap_tsinghua_sso_url(&roam_entry)
                .await
                .map(|mut u| {
                    u.set_query(None);
                    u.set_fragment(None);
                    if let Some(idx) = u.path().find("/search.do2") {
                        let prefix = u.path()[..idx].to_owned();
                        u.set_path(&prefix);
                    } else if let Some(idx) = u.path().find("/admin/") {
                        let prefix = u.path()[..idx].to_owned();
                        u.set_path(&prefix);
                    } else {
                        u.set_path("");
                    }
                    u
                });
            if settled.is_some() || attempt == 1 {
                break;
            }
            if !self.service_session_is_proven(ServiceId::Info) {
                let _ = self
                    .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                    .await;
            } else {
                break;
            }
        }
        Ok((self.identity.transport().clone(), settled))
    }

    pub async fn load_tuition_payment_info(
        &mut self,
    ) -> Result<crate::bank_read::TuitionPaymentInfo, String> {
        let (transport, base) = self.ensure_finance_query_transport().await?;
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::TUITION_PAYMENT_INFO_URL);
        crate::bank_read::fetch_tuition_payment_info_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("tuition payment info: {err}")))
    }

    pub async fn load_bank_account_info(
        &mut self,
    ) -> Result<crate::bank_read::BankAccountInfo, String> {
        let (transport, base) = self.ensure_finance_query_transport().await?;
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::BANK_ACCOUNT_INFO_URL);
        crate::bank_read::fetch_bank_account_info_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("bank account info: {err}")))
    }

    pub async fn load_dorm_fee_info(&mut self) -> Result<crate::bank_read::DormFeeInfo, String> {
        let (transport, base) = self.ensure_finance_query_transport().await?;
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::DORM_FEE_INFO_URL);
        crate::bank_read::fetch_dorm_fee_info_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("dorm fee info: {err}")))
    }

    pub async fn load_stipend_aid_query(
        &mut self,
    ) -> Result<crate::bank_read::StipendAidInfo, String> {
        let (transport, base) = self.ensure_finance_query_transport().await?;
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::STIPEND_AID_QUERY_URL);
        crate::bank_read::fetch_stipend_aid_query_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("stipend aid query: {err}")))
    }

    pub async fn load_graduate_income_summary(
        &mut self,
    ) -> Result<crate::bank_read::GraduateIncomeSummary, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_graduate_income_reader_session(&user).await?;
        let (transport, base) = match self.graduate_income_adapter.as_ref() {
            Some(adapter) => (adapter.transport().clone(), Some(adapter.base_url().clone())),
            None => (self.identity.transport().clone(), None),
        };
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::GRADUATE_INCOME_SUMMARY_URL);
        crate::bank_read::fetch_graduate_income_summary_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("graduate income summary: {err}")))
    }

    pub async fn load_medical_insurance_info(
        &mut self,
    ) -> Result<crate::bank_read::MedicalInsuranceInfo, String> {
        let (transport, base) = self.ensure_finance_query_transport().await?;
        let url = Self::rewrite_finance_url(base.as_ref(), crate::bank_read::MEDICAL_INSURANCE_INFO_URL);
        crate::bank_read::fetch_medical_insurance_info_from_url(&transport, &url)
            .await
            .map_err(|err| self.record_error(format!("medical insurance info: {err}")))
    }

    pub async fn load_finance_comprehensive_summary(
        &mut self,
    ) -> Result<crate::bank_read::FinanceComprehensiveSummary, String> {
        self.allow_live_operation()?;
        let user = self.ensure_identity_user_for_live_read().await?;
        self.ensure_info_session_for_finance(&user).await?;
        let mut last_err: Option<crate::bank_read::FinanceQueryError> = None;
        let mut fallback_summary: Option<crate::bank_read::FinanceComprehensiveSummary> = None;
        for attempt in 0..2 {
            let roam_entry = self
                .info_adapter
                .as_ref()
                .and_then(|adapter| {
                    adapter
                        .config()
                        .target_url("/f/info/portal_fg/teacher/roamingToApp")
                        .ok()
                        .map(|mut u| {
                            u.set_query(Some("yyfwid=4E316FC5EDBC7161F39108B20D98588D"));
                            u
                        })
                })
                .map(|u| u.to_string())
                .unwrap_or_else(|| crate::bank_read::FINANCE_COMPREHENSIVE_SUMMARY_URL.to_owned());
            if let Some((settled_url, settled_body)) =
                self.bootstrap_tsinghua_sso_url_with_body(&roam_entry).await
            {
                if !settled_body.trim().is_empty() {
                    if let Ok(summary) = crate::bank_read::parse_finance_comprehensive_summary_body(
                        &settled_body,
                        Some(settled_url.as_str()),
                    ) {
                        if summary.has_meaningful_data() {
                            return Ok(summary);
                        }
                        fallback_summary = Some(summary);
                    }
                }
                let transport = self.identity.transport().clone();
                match crate::bank_read::fetch_finance_comprehensive_summary_from_url(
                    &transport,
                    settled_url.as_str(),
                )
                .await
                {
                    Ok(summary) if summary.has_meaningful_data() => return Ok(summary),
                    Ok(summary) => {
                        if fallback_summary.is_none() {
                            fallback_summary = Some(summary);
                        }
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            let transport = self.identity.transport().clone();
            let direct_urls = [
                crate::bank_read::FINANCE_COMPREHENSIVE_SUMMARY_URL,
                "https://cwcx.tsinghua.edu.cn/api/user/tsinghuaLogin",
            ];
            for url in direct_urls {
                match crate::bank_read::fetch_finance_comprehensive_summary_from_url(
                    &transport, url,
                )
                .await
                {
                    Ok(summary) if summary.has_meaningful_data() => return Ok(summary),
                    Ok(summary) => {
                        if fallback_summary.is_none() {
                            fallback_summary = Some(summary);
                        }
                    }
                    Err(err) => last_err = Some(err),
                }
            }
            if fallback_summary.is_some() {
                break;
            }
            let should_retry = attempt == 0
                && last_err
                    .as_ref()
                    .is_none_or(Self::is_finance_query_retryable);
            if !should_retry {
                break;
            }
            let _ = self
                .refresh_nonacademic_service_after_expiry(ServiceId::Info)
                .await;
        }
        if let Some(summary) = fallback_summary {
            return Ok(summary);
        }
        Err(self.record_error(format!(
            "finance comprehensive summary: {}",
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "empty response".to_owned())
        )))
    }

    // -----------------------------------------------------------------------
    // 8. Wave 2 Additions (XJG Guide, Meeting Rooms, Grad Plan, Official Calendar,
    //    Portal Apps, Service Hall, Events, News, Workbench/Facets, Department)
    // -----------------------------------------------------------------------

    fn xjgfwxx_adapter(&self) -> crate::xjgfwxx_read::XjgfwxxAdapter {
        let base_url = if crate::webview_session::jar_has_webvpn_session(
            self.identity.transport().cookie_jar(),
        ) {
            let direct = Url::parse(XJGFWXX_HTTPS_BASE_URL).expect("static xjgfwxx base url");
            let webvpn_origin =
                Url::parse("https://webvpn.tsinghua.edu.cn/").expect("static webvpn origin");
            crate::webview_session::map_tsinghua_url_to_webvpn(&direct, &webvpn_origin)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| XJGFWXX_HTTPS_BASE_URL.to_owned())
        } else {
            XJGFWXX_HTTPS_BASE_URL.to_owned()
        };
        crate::xjgfwxx_read::XjgfwxxAdapter::with_base_url(
            self.identity.transport().clone(),
            base_url,
        )
    }

    // --- xjgfwxx_read (校机关服务导引与通讯录) ---

    pub async fn load_xjg_departments(
        &mut self,
    ) -> Result<Vec<crate::xjgfwxx_read::XjgDepartmentSummary>, String> {
        self.allow_live_operation()?;
        let adapter = self.xjgfwxx_adapter();
        adapter
            .list_departments()
            .await
            .map_err(|err| self.record_error(format!("xjg departments: {err}")))
    }

    pub async fn load_xjg_department_detail(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDetail, String> {
        self.allow_live_operation()?;
        let adapter = self.xjgfwxx_adapter();
        adapter
            .fetch_department_detail(dwbh)
            .await
            .map_err(|err| self.record_error(format!("xjg department detail: {err}")))
    }

    pub async fn load_xjg_department_directory(
        &mut self,
        dwbh: &str,
    ) -> Result<crate::xjgfwxx_read::XjgDepartmentDirectory, String> {
        self.allow_live_operation()?;
        let adapter = self.xjgfwxx_adapter();
        adapter
            .fetch_department_directory(dwbh)
            .await
            .map_err(|err| self.record_error(format!("xjg department directory: {err}")))
    }

    pub async fn search_xjg_services(
        &mut self,
        condition: &str,
    ) -> Result<crate::xjgfwxx_read::XjgServiceSearchResult, String> {
        self.allow_live_operation()?;
        let adapter = self.xjgfwxx_adapter();
        adapter
            .search_services(condition)
            .await
            .map_err(|err| self.record_error(format!("xjg service search: {err}")))
    }

    // --- info_meeting_room_read (INFO 会议室只读) ---

    pub async fn load_info_meeting_rooms(
        &mut self,
    ) -> Result<crate::info_meeting_room_read::InfoMeetingRoomList, String> {
        self.load_info_meeting_rooms_with_query(&[]).await
    }

    pub async fn load_info_meeting_rooms_with_query(
        &mut self,
        query: &[(&str, &str)],
    ) -> Result<crate::info_meeting_room_read::InfoMeetingRoomList, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_meeting_room_read::fetch_info_meeting_rooms_with_query(
            adapter.client(),
            adapter.transport(),
            query,
        )
        .await
        .map_err(|err| self.record_error(format!("info meeting rooms: {err}")))
    }

    // --- program_read (研究生个人培养计划课程清单) ---

    pub async fn load_graduate_personal_plan(
        &mut self,
    ) -> Result<crate::program_read::GraduatePersonalPlan, String> {
        let base_url = self.ensure_zhjw_base_url().await?;
        let transport = self.identity.transport().clone();
        crate::program_read::fetch_graduate_personal_plan(transport, base_url)
            .await
            .map_err(|err| self.record_error(format!("graduate personal plan: {err}")))
    }

    // --- Cloud & CourseSelection SDK adapter helpers ---

    pub(crate) async fn ensure_cloud_read_adapter(
        &mut self,
        force_refresh: bool,
    ) -> Result<crate::cloud_read::CloudAdapter, String> {
        self.allow_live_operation()?;
        let _ = self.ensure_identity_user_for_live_read().await;
        if force_refresh || !self.has_cloud_session_cookie() {
            self.try_bootstrap_cloud_sso_session().await;
        }
        self.build_cloud_read_adapter()
    }

    pub(crate) async fn ensure_cloud_write_adapter(
        &mut self,
        force_refresh: bool,
    ) -> Result<crate::cloud_write::CloudWriteAdapter, String> {
        self.allow_live_operation()?;
        let _ = self.ensure_identity_user_for_live_read().await;
        if force_refresh || !self.has_cloud_session_cookie() {
            self.try_bootstrap_cloud_sso_session().await;
        } else {
            self.ensure_cloud_csrf_cookie().await;
        }
        self.build_cloud_write_adapter()
    }

    pub(crate) async fn ensure_course_selection_adapter(
        &mut self,
        stage: crate::course_selection_read::CourseSelectionStage,
    ) -> Result<crate::course_selection_read::CourseSelectionAdapter, String> {
        let base_url = match self.ensure_zhjw_base_url().await {
            Ok(url) => url,
            Err(_) => {
                let config = match stage {
                    crate::course_selection_read::CourseSelectionStage::Undergraduate => {
                        crate::course_selection_read::CourseSelectionAdapterConfig::undergraduate_default()
                    }
                    crate::course_selection_read::CourseSelectionStage::Graduate => {
                        crate::course_selection_read::CourseSelectionAdapterConfig::graduate_default()
                    }
                }
                .map_err(|e| format!("选课适配器初始化失败: {e}"))?;
                config.base_url().clone()
            }
        };
        crate::course_selection_read::CourseSelectionAdapter::with_transport(
            base_url,
            stage,
            self.identity.transport().clone(),
        )
        .map_err(|e| format!("选课适配器初始化失败: {e}"))
    }

    // --- school_calendar (官方 INFO 校历 via P_XSSY_YSJ_XL) ---

    pub async fn load_official_info_school_calendar(
        &mut self,
    ) -> Result<crate::school_calendar::OfficialSchoolCalendarInfo, String> {
        self.ensure_info_portal_session().await?;
        let base_url = self
            .info_adapter
            .as_ref()
            .map(|adapter| adapter.client().config().base_url.to_string())
            .ok_or_else(|| self.record_error("INFO 服务会话尚未建立"))?;

        let mut xxid: Option<String> = None;
        let mut fallback_url: Option<String> = None;
        let mut lmid = crate::school_calendar::INFO_SCHOOL_CALENDAR_COLUMN_ID.to_owned();

        if let Ok(card_body) = self
            .info_post_form(
                "info_official_school_calendar_card",
                crate::info_news::NEWS_STU_RIGHT_SECTIONS_PATH,
                &[("lmid", crate::school_calendar::INFO_SCHOOL_CALENDAR_CARD_ID)],
                &[],
            )
            .await
        {
            if let Ok(items) = crate::info_news::parse_student_right_sections(&card_body) {
                if let Some(first) = items.first() {
            if let Some(ch) = first
                .channel_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                lmid = ch.to_owned();
            }
            fallback_url = first
                .url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .map(str::to_owned);
            let direct_id = first.id.trim();
            if !direct_id.is_empty() {
                xxid = Some(direct_id.to_owned());
            } else if let Some(url) = fallback_url.as_deref() {
                xxid = extract_xxid_from_url(url);
            }
                }
            }
        }

        if xxid.is_none() {
            if let Ok(home_items) = self
                .load_info_home_news(crate::school_calendar::INFO_SCHOOL_CALENDAR_COLUMN_ID)
                .await
            {
                if let Some(first) = home_items.first() {
            let direct_id = first.id.trim();
            if !direct_id.is_empty() {
                xxid = Some(direct_id.to_owned());
            } else {
                let url = first.url.trim();
                if !url.is_empty() {
                    xxid = extract_xxid_from_url(url);
                    if fallback_url.is_none() {
                        fallback_url = Some(url.to_owned());
                    }
                }
            }
                }
            }
        }

        let body = if let Some(xxid) = xxid.as_deref() {
            self.info_get_page(
                "info_official_school_calendar_detail",
                crate::school_calendar::INFO_SCHOOL_CALENDAR_DETAIL_PATH,
                &[("xxid", xxid), ("preview", "N")],
            )
            .await?
        } else if let Some(url) = fallback_url.as_deref() {
            self.info_get_page("info_official_school_calendar_page", url, &[])
                .await?
        } else {
            self.info_get_page(
                "info_official_school_calendar_detail",
                crate::school_calendar::INFO_SCHOOL_CALENDAR_DETAIL_PATH,
                &[("lmid", lmid.as_str()), ("preview", "N")],
            )
            .await?
        };

        let normalized = normalize_official_school_calendar_detail_body(&body);
        crate::school_calendar::parse_official_school_calendar_json(
            &normalized,
            Some(base_url.as_str()),
        )
        .or_else(|_| {
            crate::school_calendar::parse_official_school_calendar_json(&body, Some(base_url.as_str()))
        })
        .or_else(|_| {
            crate::school_calendar::parse_official_school_calendar_html(
                &body,
                Some(base_url.as_str()),
            )
        })
        .map_err(|err| {
            self.record_error(format!(
                "official school calendar parse: {}",
                err.diagnostic_code()
            ))
        })
    }

    // --- info_portal_apps Wave 2 ---

    pub async fn load_info_portal_app_size(
        &mut self,
        query: &crate::info_portal_apps::PortalAppListQuery,
    ) -> Result<usize, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_portal_app_size(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info portal app size: {err}")))
    }

    pub async fn load_info_portal_app_detail_info(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_portal_apps::PortalAppDetailInfo, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_portal_app_detail_info(adapter, &self.coordinator, yyfw_id)
            .await
            .map_err(|err| self.record_error(format!("info portal app detail info: {err}")))
    }

    pub async fn check_info_portal_login(&mut self) -> Result<bool, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::check_portal_login(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info portal check login: {err}")))
    }

    pub async fn load_info_common_apps_by_category(
        &mut self,
        ywlbm: &str,
    ) -> Result<Vec<crate::info_portal_apps::PortalAppCategoryGroup>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_portal_apps::fetch_common_apps_by_category(adapter, &self.coordinator, ywlbm)
            .await
            .map_err(|err| self.record_error(format!("info common apps by category: {err}")))
    }

    // --- info_service_hall Wave 2 ---

    pub async fn submit_info_service_hall_feedback(
        &mut self,
        sxid: &str,
        rating: crate::info_service_hall::ServiceHallFeedbackRating,
        comment: Option<&str>,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::submit_service_hall_feedback(
            adapter,
            &self.coordinator,
            sxid,
            rating,
            comment,
        )
        .await
        .map_err(|err| self.record_error(format!("info service hall feedback: {err}")))
    }

    pub async fn record_info_service_hall_detail_log(
        &mut self,
        sxid: &str,
        url: Option<&str>,
        reqtype: Option<&str>,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::record_service_hall_detail_log(
            adapter,
            &self.coordinator,
            sxid,
            url,
            reqtype,
        )
        .await
        .map_err(|err| self.record_error(format!("info service hall detail log: {err}")))
    }

    pub async fn resolve_info_service_hall_online_launch(
        &mut self,
        yyfw_id: &str,
    ) -> Result<crate::info_service_hall::InfoServiceHallOnlineLaunch, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_service_hall::resolve_service_hall_online_launch(
            adapter,
            &self.coordinator,
            yyfw_id,
        )
        .await
        .map_err(|err| self.record_error(format!("info service hall online launch: {err}")))
    }

    // --- info_events Wave 2 ---

    pub async fn load_info_events_month_flat(
        &mut self,
        month: &str,
        filter: &crate::info_events::InfoEventFilter,
    ) -> Result<Vec<InfoEventItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_events_month_flat(adapter, &self.coordinator, month, filter)
            .await
            .map_err(|err| self.record_error(format!("info events month flat: {err}")))
    }

    pub async fn load_info_subscribe_event_types(
        &mut self,
        department_code: Option<&str>,
    ) -> Result<Vec<InfoEventCategoryOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_subscribe_event_types(
            adapter,
            &self.coordinator,
            department_code,
        )
        .await
        .map_err(|err| self.record_error(format!("info subscribe event types: {err}")))
    }

    pub async fn load_info_subscribe_event_units(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<InfoEventDepartmentOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_subscribe_event_units(adapter, &self.coordinator, category_code)
            .await
            .map_err(|err| self.record_error(format!("info subscribe event units: {err}")))
    }

    pub async fn load_info_event_hot_tags(
        &mut self,
        category_code: Option<&str>,
    ) -> Result<Vec<String>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::fetch_event_hot_tags(adapter, &self.coordinator, category_code)
            .await
            .map_err(|err| self.record_error(format!("info event hot tags: {err}")))
    }

    pub async fn edit_info_event_subscription(
        &mut self,
        dyid: &str,
        category_code: Option<&str>,
        department_code: Option<&str>,
        keyword: Option<&str>,
    ) -> Result<InfoEventWriteResult, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_events::edit_event_subscription(
            adapter,
            &self.coordinator,
            dyid,
            category_code,
            department_code,
            keyword,
        )
        .await
        .map_err(|err| self.record_error(format!("info edit event subscription: {err}")))
    }

    // --- info_news Wave 2 ---

    pub async fn load_info_student_main_columns(
        &mut self,
        lmids: &[&str],
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_student_main_columns(adapter, &self.coordinator, lmids)
            .await
            .map_err(|err| self.record_error(format!("info student main columns: {err}")))
    }

    pub async fn load_info_student_right_sections(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsStudentRightItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_student_right_sections(adapter, &self.coordinator, lmid)
            .await
            .map_err(|err| self.record_error(format!("info student right sections: {err}")))
    }

    pub async fn load_info_subscribe_departments_by_column(
        &mut self,
        lmid: &str,
    ) -> Result<Vec<crate::info_news::NewsDepartmentOption>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_subscribe_departments_by_column(adapter, &self.coordinator, lmid)
            .await
            .map_err(|err| self.record_error(format!("info subscribe depts by column: {err}")))
    }

    pub async fn load_info_subscribe_columns_by_department(
        &mut self,
        dwh: &str,
    ) -> Result<Vec<crate::info_news::NewsColumnItem>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_subscribe_columns_by_department(adapter, &self.coordinator, dwh)
            .await
            .map_err(|err| self.record_error(format!("info subscribe columns by dept: {err}")))
    }

    pub async fn load_info_today_office_notices(
        &mut self,
    ) -> Result<Vec<crate::info_news::NewsTodayOfficeNotice>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::fetch_today_office_notices(adapter, &self.coordinator)
            .await
            .map_err(|err| self.record_error(format!("info today office notices: {err}")))
    }

    pub async fn submit_info_ai_translate_feedback(
        &mut self,
        ywid: &str,
        results: &str,
        suggestion: Option<&str>,
    ) -> Result<crate::info_news::NewsWriteOutcome, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_news::submit_ai_translate_feedback(
            adapter,
            &self.coordinator,
            ywid,
            results,
            suggestion,
        )
        .await
        .map_err(|err| self.record_error(format!("info ai translate feedback: {err}")))
    }

    // --- info_workbench & Search Facets Wave 2 ---

    pub async fn load_info_workbench_favorite_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, String> {
        let body = self
            .info_post_form(
                "info_workbench_fav_news_preview",
                crate::info_workbench::WORKBENCH_FAVORITE_NEWS_PREVIEW_PATH,
                &[],
                &[],
            )
            .await?;
        crate::info_workbench::parse_workbench_favorite_news_preview(&body)
            .map_err(|err| self.record_error(format!("info workbench fav news preview: {err}")))
    }

    pub async fn load_info_workbench_subscribed_news_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchNewsPreviewItem>, String> {
        let body = self
            .info_post_form(
                "info_workbench_sub_news_preview",
                crate::info_workbench::WORKBENCH_SUBSCRIBED_NEWS_PREVIEW_PATH,
                &[],
                &[],
            )
            .await?;
        crate::info_workbench::parse_workbench_subscribed_news_preview(&body)
            .map_err(|err| self.record_error(format!("info workbench sub news preview: {err}")))
    }

    pub async fn load_info_workbench_favorite_event_count(
        &mut self,
        window: crate::info_workbench::InfoFavoriteEventWindow,
    ) -> Result<usize, String> {
        let path = crate::info_workbench::favorite_event_count_path(window);
        let body = self
            .info_post_form("info_workbench_fav_event_count", &path, &[], &[])
            .await?;
        crate::info_workbench::parse_workbench_favorite_event_count(&body)
            .map_err(|err| self.record_error(format!("info workbench fav event count: {err}")))
    }

    pub async fn load_info_workbench_subscribed_events_preview(
        &mut self,
    ) -> Result<Vec<crate::info_workbench::InfoWorkbenchEventPreviewItem>, String> {
        let body = self
            .info_post_form(
                "info_workbench_sub_events_preview",
                crate::info_workbench::WORKBENCH_SUBSCRIBED_EVENTS_PREVIEW_PATH,
                &[],
                &[],
            )
            .await?;
        crate::info_workbench::parse_workbench_subscribed_events_preview(&body)
            .map_err(|err| self.record_error(format!("info workbench sub events preview: {err}")))
    }

    pub async fn load_info_search_all_sum_size(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<crate::info_workbench::InfoSearchAllSumSize, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_all_sum_size(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info search all sum size: {err}")))
    }

    pub async fn load_info_search_facets_xnzx_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_xnzx_type_facets(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info search xnzx type facets: {err}")))
    }

    pub async fn load_info_search_facets_xnzx_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_xnzx_department_facets(
            adapter,
            &self.coordinator,
            query,
        )
        .await
        .map_err(|err| self.record_error(format!("info search xnzx dept facets: {err}")))
    }

    pub async fn load_info_search_facets_hdrc_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_hdrc_type_facets(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info search hdrc type facets: {err}")))
    }

    pub async fn load_info_search_facets_hdrc_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_hdrc_department_facets(
            adapter,
            &self.coordinator,
            query,
        )
        .await
        .map_err(|err| self.record_error(format!("info search hdrc dept facets: {err}")))
    }

    pub async fn load_info_search_facets_yyfw_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_yyfw_type_facets(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info search yyfw type facets: {err}")))
    }

    pub async fn load_info_search_facets_yyfw_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_yyfw_department_facets(
            adapter,
            &self.coordinator,
            query,
        )
        .await
        .map_err(|err| self.record_error(format!("info search yyfw dept facets: {err}")))
    }

    pub async fn load_info_search_facets_personal_types(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_personal_type_facets(adapter, &self.coordinator, query)
            .await
            .map_err(|err| self.record_error(format!("info search personal type facets: {err}")))
    }

    pub async fn load_info_search_facets_personal_departments(
        &mut self,
        query: &crate::info_workbench::InfoSearchQuery,
    ) -> Result<Vec<crate::info_workbench::InfoSearchFacetBucket>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::fetch_search_personal_department_facets(
            adapter,
            &self.coordinator,
            query,
        )
        .await
        .map_err(|err| self.record_error(format!("info search personal dept facets: {err}")))
    }

    pub async fn set_info_homepage_preference(
        &mut self,
        homepage: &crate::info_workbench::InfoHomepagePreference,
    ) -> Result<(), String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_workbench::set_homepage_preference(adapter, &self.coordinator, homepage)
            .await
            .map_err(|err| self.record_error(format!("info set homepage preference: {err}")))
    }

    // --- info_department Wave 2 ---

    pub async fn resolve_info_department_route(
        &mut self,
        route_id_or_url: &str,
    ) -> Result<crate::info_department::DepartmentRouteResolution, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::resolve_department_route(
            adapter,
            &self.coordinator,
            route_id_or_url,
        )
        .await
        .map_err(|err| self.record_error(format!("info department route: {err}")))
    }

    pub async fn load_info_department_template(
        &mut self,
        code: &str,
    ) -> Result<crate::info_department::DepartmentTemplate, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_template(adapter, &self.coordinator, code)
            .await
            .map_err(|err| self.record_error(format!("info department template: {err}")))
    }

    pub async fn load_info_department_sidebar_links(
        &mut self,
        xxids: &[String],
    ) -> Result<Vec<crate::info_department::DepartmentSidebarLink>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_sidebar_links(adapter, &self.coordinator, xxids)
            .await
            .map_err(|err| self.record_error(format!("info department sidebar links: {err}")))
    }

    pub async fn load_info_department_column_articles(
        &mut self,
        code: &str,
        lmid: &str,
        lmmc: &str,
        dwh: &str,
    ) -> Result<Vec<crate::info_department::DepartmentColumnArticle>, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_column_articles(
            adapter,
            &self.coordinator,
            code,
            lmid,
            lmmc,
            dwh,
        )
        .await
        .map_err(|err| self.record_error(format!("info department column articles: {err}")))
    }

    pub async fn load_info_department_news_page(
        &mut self,
        code: &str,
        lmid: Option<&str>,
        current_page: u32,
        length: u32,
        xxflid: Option<&str>,
    ) -> Result<crate::info_department::DepartmentNewsPage, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_news_page(
            adapter,
            &self.coordinator,
            code,
            lmid,
            current_page,
            length,
            xxflid,
        )
        .await
        .map_err(|err| self.record_error(format!("info department news page: {err}")))
    }

    pub async fn load_info_department_apps_page(
        &mut self,
        code: &str,
        current_page: u32,
    ) -> Result<crate::info_department::DepartmentAppsPage, String> {
        self.ensure_info_portal_session().await?;
        let Some(adapter) = self.info_adapter.as_ref() else {
            return Err(self.record_error("INFO 服务会话尚未建立"));
        };
        crate::info_department::fetch_department_apps_page(
            adapter,
            &self.coordinator,
            code,
            current_page,
        )
        .await
        .map_err(|err| self.record_error(format!("info department apps page: {err}")))
    }
}


const XJGFWXX_HTTPS_BASE_URL: &str = "https://xjgfwxx.tsinghua.edu.cn";

fn xjg_departments_to_guide_units(
    summaries: Vec<crate::xjgfwxx_read::XjgDepartmentSummary>,
) -> Vec<DepartmentGuideUnit> {
    summaries
        .into_iter()
        .filter(|s| !s.dwbh.trim().is_empty() && !s.dwmc.trim().is_empty())
        .map(|s| DepartmentGuideUnit {
            code: s.dwbh,
            name: s.dwmc,
        })
        .collect()
}

fn xjg_directory_to_phonebook(
    dir: crate::xjgfwxx_read::XjgDepartmentDirectory,
) -> Vec<DepartmentPhoneEntry> {
    let dept_name = dir
        .department
        .as_ref()
        .map(|d| d.dwmc.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let dept_location = dir.department.as_ref().and_then(|d| d.bgdd.clone());
    dir.contacts
        .into_iter()
        .map(|c| {
            let office_name = match c.zw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(zw) if !c.xm.trim().is_empty() => format!("{} ({zw})", c.xm.trim()),
                Some(zw) => zw.to_owned(),
                None => c.xm.trim().to_owned(),
            };
            DepartmentPhoneEntry {
                department_name: dept_name.clone(),
                office_name,
                phone: c.bgdh.unwrap_or_default(),
                location: dept_location.clone(),
                duty: c.fgnr,
            }
        })
        .collect()
}

fn xjg_service_item_to_portal_item(
    item: crate::xjgfwxx_read::XjgServiceItem,
    fallback_dept_name: Option<&str>,
) -> DepartmentServiceItem {
    let first_contact = item.contacts.first();
    let location = item
        .bldd
        .clone()
        .or_else(|| first_contact.and_then(|c| c.bgdd.clone()));
    let phone = first_contact.and_then(|c| c.bgdh.clone().or_else(|| c.lxfs.clone()));
    let department_name = item
        .dwmc
        .or_else(|| item.ksmc.clone())
        .or_else(|| fallback_dept_name.map(str::to_owned));
    DepartmentServiceItem {
        id: item.sxbh,
        title: item.sxmc,
        department_name,
        location,
        phone,
        online_url: item.fwlj,
        description: item.sxnr,
    }
}

fn xjg_detail_to_service_items(
    detail: crate::xjgfwxx_read::XjgDepartmentDetail,
) -> Vec<DepartmentServiceItem> {
    let dept_name = detail
        .department
        .as_ref()
        .map(|d| d.dwmc.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    detail
        .service_items
        .into_iter()
        .map(|item| xjg_service_item_to_portal_item(item, dept_name.as_deref()))
        .collect()
}

fn xjg_search_to_service_items(
    result: crate::xjgfwxx_read::XjgServiceSearchResult,
) -> Vec<DepartmentServiceItem> {
    result
        .items
        .into_iter()
        .map(|item| xjg_service_item_to_portal_item(item, None))
        .collect()
}

fn looks_like_html_document_bytes(bytes: &[u8]) -> bool {
    let prefix = std::str::from_utf8(&bytes[..bytes.len().min(512)])
        .unwrap_or("")
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    prefix.starts_with("<!doctype html")
        || prefix.starts_with("<html")
        || prefix.starts_with("<head")
        || prefix.starts_with("<script")
}

fn extract_xxid_from_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = Url::parse(trimmed)
        .or_else(|_| Url::parse(&format!("https://info.tsinghua.edu.cn/{}", trimmed.trim_start_matches('/'))))
        .ok()?;
    parsed.query_pairs().find_map(|(k, v)| {
        let key = k.trim();
        let val = v.trim();
        if (key.eq_ignore_ascii_case("xxid") || key.eq_ignore_ascii_case("id")) && !val.is_empty() {
            Some(val.to_owned())
        } else {
            None
        }
    })
}

fn normalize_official_school_calendar_detail_body(body: &str) -> String {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return body.to_owned();
    };
    let Some(root_obj) = root.as_object_mut() else {
        return body.to_owned();
    };
    let Some(obj) = root_obj.get_mut("object").and_then(serde_json::Value::as_object_mut) else {
        return body.to_owned();
    };
    let Some(mut dto) = obj.get("xxDto").and_then(serde_json::Value::as_object).cloned() else {
        return body.to_owned();
    };
    for key in ["fjList", "attachments", "files"] {
        if !dto.contains_key(key)
            && let Some(val) = obj.get(key)
        {
            dto.insert(key.to_owned(), val.clone());
        }
    }
    root_obj.insert("object".to_owned(), serde_json::Value::Object(dto));
    serde_json::to_string(&root).unwrap_or_else(|_| body.to_owned())
}

#[cfg(test)]
mod runtime_info_portal_tests {
    use super::*;
    use crate::xjgfwxx_read::{
        XjgDepartmentDetail, XjgDepartmentDirectory, XjgDepartmentSummary, XjgServiceContact,
        XjgServiceItem, XjgServiceSearchResult, XjgStaffContact,
    };

    #[test]
    fn official_school_calendar_helpers_unwrap_xxdto_and_extract_xxid() {
        assert_eq!(
            extract_xxid_from_url("/f/info/xxfb_fg/xnzx/template/detail?xxid=CAL2026&lmid=LM_XL"),
            Some("CAL2026".to_owned())
        );
        assert_eq!(extract_xxid_from_url("/f/info/no_id"), None);

        let wrapped = r#"{
            "result": "success",
            "object": {
                "xxDto": {
                    "xxid": "CAL2026",
                    "lmid": "LM_XL",
                    "bt": "2025-2026学年校历",
                    "nr": "<p><img src=\"/b/ckeditor/downloadFiles?wjid=IMG01&amp;dxid=LM_XL\"/></p>"
                }
            }
        }"#;
        let normalized = normalize_official_school_calendar_detail_body(wrapped);
        let parsed = crate::school_calendar::parse_official_school_calendar_json(
            &normalized,
            Some("https://info2021.tsinghua.edu.cn"),
        )
        .expect("should parse unwrapped xxDto calendar detail");
        assert_eq!(parsed.xxid.as_deref(), Some("CAL2026"));
        assert_eq!(parsed.title, "2025-2026学年校历");
        assert_eq!(
            parsed.calendar_image_urls,
            vec!["https://info2021.tsinghua.edu.cn/b/ckeditor/downloadFiles?wjid=IMG01&dxid=LM_XL"]
        );
        assert!(looks_like_html_document_bytes(b"<!DOCTYPE html><html><body>login</body></html>"));
        assert!(!looks_like_html_document_bytes(b"%PDF-1.7\n..."));
    }

    #[test]
    fn format_info_portal_error_preserves_http_status_code() {
        let msg = CampusRuntime::format_info_portal_error_message(
            "INFO 服务返回异常状态（info_news_http）".to_owned(),
            &InfoSessionError::NewsHttpStatus { status: reqwest::StatusCode::NOT_FOUND },
        );
        assert!(msg.contains("404"));
        assert!(msg.contains("info_news_http"));

        let other = CampusRuntime::format_info_portal_error_message(
            "INFO 会话已失效".to_owned(),
            &InfoSessionError::LoginRequired,
        );
        assert_eq!(other, "INFO 会话已失效");
    }

    #[test]
    fn xjg_adapters_convert_departments_phonebook_and_services_cleanly() {
        let units = xjg_departments_to_guide_units(vec![
            XjgDepartmentSummary {
                dwbh: "010".to_owned(),
                dwmc: "研究生院".to_owned(),
                px: Some(1),
                bgdd: Some("李兆基科技大楼".to_owned()),
                bgdh: None,
                bgyx: None,
                bgcz: None,
                zxfs: None,
                wz: None,
            },
            XjgDepartmentSummary {
                dwbh: " ".to_owned(),
                dwmc: "无效单位".to_owned(),
                px: None,
                bgdd: None,
                bgdh: None,
                bgyx: None,
                bgcz: None,
                zxfs: None,
                wz: None,
            },
        ]);
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].code, "010");
        assert_eq!(units[0].name, "研究生院");

        let phonebook = xjg_directory_to_phonebook(XjgDepartmentDirectory {
            department: Some(XjgDepartmentSummary {
                dwbh: "010".to_owned(),
                dwmc: "研究生院".to_owned(),
                px: None,
                bgdd: Some("二教".to_owned()),
                bgdh: None,
                bgyx: None,
                bgcz: None,
                zxfs: None,
                wz: None,
            }),
            contacts: vec![XjgStaffContact {
                id: Some("1".to_owned()),
                dwbh: Some("010".to_owned()),
                xm: "张老师".to_owned(),
                zw: Some("科长".to_owned()),
                fgnr: Some("培养方案".to_owned()),
                bgdh: Some("62780000".to_owned()),
                yx: None,
                px: None,
            }],
        });
        assert_eq!(phonebook.len(), 1);
        assert_eq!(phonebook[0].department_name.as_deref(), Some("研究生院"));
        assert_eq!(phonebook[0].office_name, "张老师 (科长)");
        assert_eq!(phonebook[0].phone, "62780000");

        let item = XjgServiceItem {
            sxbh: Some("SX01".to_owned()),
            dwbh: Some("010".to_owned()),
            dwmc: None,
            ksbh: None,
            ksmc: Some("培养办".to_owned()),
            sxmc: "成绩单办理".to_owned(),
            sxnr: Some("自助打印".to_owned()),
            blsj: None,
            bldd: None,
            bllx: None,
            fwlj: Some("https://info.tsinghua.edu.cn/svc".to_owned()),
            px: None,
            contacts: vec![XjgServiceContact {
                id: None,
                sxbh: None,
                ksbh: None,
                ksmc: None,
                lxfs: None,
                bgdd: Some("服务大厅".to_owned()),
                bgdh: Some("62781111".to_owned()),
                bgyx: None,
                wz: None,
                map_url: None,
            }],
        };
        let detail_items = xjg_detail_to_service_items(XjgDepartmentDetail {
            department: None,
            leaders: Vec::new(),
            offices: Vec::new(),
            service_items: vec![item.clone()],
            has_directory: true,
        });
        assert_eq!(detail_items.len(), 1);
        assert_eq!(detail_items[0].title, "成绩单办理");
        assert_eq!(detail_items[0].location.as_deref(), Some("服务大厅"));
        assert_eq!(detail_items[0].phone.as_deref(), Some("62781111"));

        let search_items = xjg_search_to_service_items(XjgServiceSearchResult {
            condition: "成绩".to_owned(),
            items: vec![item],
            departments: Vec::new(),
            offices: Vec::new(),
        });
        assert_eq!(search_items.len(), 1);
        assert_eq!(search_items[0].id.as_deref(), Some("SX01"));
    }
}
