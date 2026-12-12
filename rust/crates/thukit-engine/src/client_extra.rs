//! Extended public SDK sub-clients wired onto [`Client`].
//!
//! Covers the 9 newly added domain adapters plus new sports-venue and graduate
//! full-plan endpoints while reusing [`Client`]'s underlying [`CampusRuntime`]
//! transport and established SSO sessions wherever applicable.
//!
//! ## Minimal wiring hooks required in existing modules
//! - `lib.rs`: add `pub mod client_extra;`
//! - `client.rs`: change `runtime: CampusRuntime` on `Client` to `pub(crate) runtime: CampusRuntime`
//! - `api/runtime.rs`: expose `pub(crate)` helpers on `CampusRuntime`:
//!   - `shared_transport(&self) -> CampusHttpTransport`
//!   - `learn_write_context(&self) -> Option<(LearnWriteAdapter, BoundCsrfToken)>`
//!   - `library_room_write_adapter(&self) -> Result<LibraryRoomWriteAdapter, LibraryRoomWriteError>`
//!   - `sports_adapter(&self) -> Option<&SportsAdapter>`
//!   - `program_adapter(&self) -> Option<&ProgramAdapter>`
//! - `sports_read.rs`: add `pub fn venue_token(&self) -> Option<&str>` on `SportsAdapter`

use reqwest::{StatusCode, Url};

use crate::{
    api::runtime::CampusRuntime,
    career_read::{CareerAdapter, CareerAdapterError, CareerJob, CareerJobQuery, CareerTalk},
    client::Client,
    cloud_read::{
        CLOUD_BASE_URL, CloudAdapter, CloudAdapterError, CloudAuth, CloudDirEntry, CloudLibrary,
        CloudSearchPage, CloudServerInfo, CloudShareLink,
    },
    discover_lib_read::{
        DISCOVER_LIB_BASE_URL, DiscoverLibAdapter, DiscoverLibError, DiscoverScope,
        DiscoverSearchOptions, DiscoverSearchPage, LibraryAccountCounters, LibraryFineRecord,
        LibraryHoldRecord, LibraryLoanPage, LibraryRenewResult,
    },
    error::{Error, ErrorCode, Service},
    hall_read::{
        HallAdapter, HallAdapterError, HallChannel, HallEventDetail, HallEventPage,
        HallEventSummary,
    },
    learn_write::{
        LearnAnnouncementReadReceipt, LearnCreateDiscussionRequest, LearnHomeworkSubmission,
        LearnReplyDiscussionRequest, LearnWriteAdapter, LearnWriteError, LearnWriteReceipt,
    },
    library_room_read::LibraryRoomAdapterConfig,
    library_room_write::{
        LibraryRoomBookReceipt, LibraryRoomBookRequest, LibraryRoomCancelReceipt,
        LibraryRoomCancelRequest, LibraryRoomWriteAdapter, LibraryRoomWriteError,
    },
    library_traffic_read::{
        LibraryBuildingSeats, LibraryOccupancySnapshot, LibraryTrafficAdapter, LibraryTrafficError,
    },
    mail_read::{
        MailAdapter, MailAdapterError, MailFolder, MailMessageDetail, MailMessageListPage,
        MailUserProfile,
    },
    program_read::{FullProgram, ProgramAdapterError},
    sports_read::{
        SportsAdapter, SportsAdapterError, VenueCreditRecord, VenueHistoryRecord, VenuePeriodSlot,
    },
    sports_write::{
        SportsWriteAdapter, SportsWriteAdapterError, VENUE_API_BASE_URL, VenueAddReserveReceipt,
        VenueAddReserveRequest, VenueCancelReserveReceipt,
    },
    yuketang_read::{
        YuketangActivityPage, YuketangAdapter, YuketangAdapterError, YuketangCardDetail,
        YuketangCourse, YuketangPresentationDetail, YuketangReplayInfo, YuketangUserInfo,
    },
};

// ---------------------------------------------------------------------------
// Client accessor methods
// ---------------------------------------------------------------------------

impl Client {
    /// Borrows the public Tsinghua Arts Education Center / New Tsinghua Xuetang
    /// event and schedule client.
    pub fn hall(&mut self) -> HallClient<'_> {
        HallClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
        }
    }

    /// Borrows the public Tsinghua Student Career Development Center client.
    pub fn career(&mut self) -> CareerClient<'_> {
        CareerClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
        }
    }

    /// Borrows the real-time Tsinghua Library headcount and seat-occupancy client.
    pub fn library_traffic(&mut self) -> LibraryTrafficClient<'_> {
        LibraryTrafficClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
        }
    }

    /// Borrows the Tsinghua Library ShuiMu Search / My Library (Primo) client.
    pub fn discover_lib(&mut self) -> DiscoverLibClient<'_> {
        let cache_scope = self.current_cache_scope();
        DiscoverLibClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            jwt: None,
        }
    }

    /// Borrows the Tsinghua Cloud Drive (Seafile Pro) read client.
    ///
    /// Defaults to [`CloudAuth::SessionCookie`] using the client's shared
    /// cookie-bearing transport; call [`CloudClient::with_token`],
    /// [`CloudClient::with_bearer`], or [`CloudClient::anonymous`] to override.
    pub fn cloud(&mut self) -> CloudClient<'_> {
        let cache_scope = self.current_cache_scope();
        CloudClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            auth: CloudAuth::SessionCookie,
        }
    }

    /// Borrows the Tsinghua Hetang Yuketang (`pro.yuketang.cn`) read client,
    /// reusing the client's shared cookie-bearing transport.
    pub fn yuketang(&mut self) -> YuketangClient<'_> {
        let cache_scope = self.current_cache_scope();
        YuketangClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
        }
    }

    /// Borrows the Tsinghua Student Mail (Coremail XT5) read client.
    ///
    /// Supply the Coremail session identifier via [`MailClient::with_sid`].
    pub fn mail(&mut self) -> MailClient<'_> {
        let cache_scope = self.current_cache_scope();
        MailClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            sid: None,
        }
    }

    /// Borrows the Web Learning (`learn.tsinghua.edu.cn`) write client, reusing
    /// the runtime's established Learn session and bound CSRF token.
    pub fn learn_write(&mut self) -> LearnWriteClient<'_> {
        let cache_scope = self.current_cache_scope();
        LearnWriteClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
        }
    }

    /// Borrows the CAB study-room booking and cancellation client.
    pub fn library_room_write(&mut self) -> LibraryRoomWriteClient<'_> {
        let cache_scope = self.current_cache_scope();
        LibraryRoomWriteClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            base_url_override: None,
        }
    }

    /// Borrows the new sports-venue (`venue/site`) period availability, credit,
    /// history, booking, and cancellation client.
    pub fn sports_venue(&mut self) -> SportsVenueClient<'_> {
        let cache_scope = self.current_cache_scope();
        SportsVenueClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            venue_token_override: None,
        }
    }

    /// Reads the graduate full degree plan (`yjs_grpyjhzd_grpyjhwcqk`) mapped
    /// into [`FullProgram`].
    ///
    /// Reuses the runtime's established [`crate::program_read::ProgramAdapter`],
    /// triggering the standard program session handoff first if needed.
    pub async fn graduate_full_plan(&mut self) -> Result<FullProgram, Error> {
        if self.runtime.program_adapter().is_none() {
            self.runtime
                .load_program_completion_result()
                .await
                .map_err(|_| Error::new(Service::Program, ErrorCode::SessionRequired))?;
        }
        let adapter = self
            .runtime
            .program_adapter()
            .ok_or_else(|| Error::new(Service::Program, ErrorCode::SessionRequired))?;
        let read = adapter
            .read_graduate_full_plan_with_proof()
            .await
            .map_err(map_program_error)?;
        Ok(read.value)
    }
}

// ---------------------------------------------------------------------------
// HallClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Arts Education Center / New Tsinghua Xuetang.
pub struct HallClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl HallClient<'_> {
    fn adapter(&self) -> HallAdapter {
        HallAdapter::new(self.runtime.shared_transport())
    }

    /// Fetches the top `top` recent events for `channel`.
    pub async fn recent_events(
        &mut self,
        channel: HallChannel,
        top: usize,
    ) -> Result<Vec<HallEventSummary>, Error> {
        self.adapter()
            .list_top_events(channel, top)
            .await
            .map_err(map_hall_error)
    }

    /// Fetches events for a `YYYY-MM` month.
    pub async fn calendar(&mut self, year_month: &str) -> Result<Vec<HallEventSummary>, Error> {
        self.adapter()
            .list_calendar_events(year_month)
            .await
            .map_err(map_hall_error)
    }

    /// Fetches one 1-indexed page of the full event schedule.
    pub async fn schedule(&mut self, page: u32) -> Result<HallEventPage, Error> {
        self.adapter()
            .list_events_page(page)
            .await
            .map_err(map_hall_error)
    }

    /// Fetches full details for a single event by ID.
    pub async fn event_detail(&mut self, event_id: u64) -> Result<HallEventDetail, Error> {
        self.adapter()
            .get_event_detail(event_id)
            .await
            .map_err(map_hall_error)
    }
}

// ---------------------------------------------------------------------------
// CareerClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Student Career Development Center.
pub struct CareerClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl CareerClient<'_> {
    fn adapter(&self) -> CareerAdapter {
        CareerAdapter::new(self.runtime.shared_transport())
    }

    /// Fetches the campus recruitment talk / job fair calendar index.
    pub async fn today_fairs(&mut self) -> Result<Vec<CareerTalk>, Error> {
        self.adapter()
            .list_talk_calendar()
            .await
            .map_err(map_career_error)
    }

    /// Fetches recruitment talks and events scheduled on `date` (`YYYY-MM-DD` or `YYYYMMDD`).
    pub async fn day_events(&mut self, date: &str) -> Result<Vec<CareerTalk>, Error> {
        self.adapter()
            .list_talks_by_date(date)
            .await
            .map_err(map_career_error)
    }

    /// Searches recruitment and internship job postings.
    pub async fn job_posts(&mut self, query: &CareerJobQuery) -> Result<Vec<CareerJob>, Error> {
        self.adapter()
            .search_jobs(query)
            .await
            .map_err(map_career_error)
    }

    /// Fetches one 1-indexed page of recent job postings with default filters.
    pub async fn job_posts_page(&mut self, page: u32) -> Result<Vec<CareerJob>, Error> {
        self.adapter()
            .list_jobs(page)
            .await
            .map_err(map_career_error)
    }
}

// ---------------------------------------------------------------------------
// LibraryTrafficClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Library real-time headcount and seat occupancy.
pub struct LibraryTrafficClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl LibraryTrafficClient<'_> {
    fn adapter(&self) -> LibraryTrafficAdapter {
        LibraryTrafficAdapter::new(self.runtime.shared_transport())
    }

    /// Fetches `(used_seats, total_seats)` from the library seat-summary endpoint.
    pub async fn realtime_count(&mut self) -> Result<(u32, u32), Error> {
        self.adapter()
            .fetch_seat_summary()
            .await
            .map_err(map_library_traffic_error)
    }

    /// Fetches the current in-library headcount.
    pub async fn inside_count(&mut self) -> Result<u32, Error> {
        self.adapter()
            .fetch_in_library_count()
            .await
            .map_err(map_library_traffic_error)
    }

    /// Fetches per-building seat availability from the seat reservation overview.
    pub async fn seat_overview(&mut self) -> Result<Vec<LibraryBuildingSeats>, Error> {
        self.adapter()
            .fetch_building_seats()
            .await
            .map_err(map_library_traffic_error)
    }

    /// Fetches a combined real-time occupancy snapshot across both endpoints.
    pub async fn snapshot(&mut self) -> Result<LibraryOccupancySnapshot, Error> {
        self.adapter()
            .fetch_occupancy_snapshot()
            .await
            .map_err(map_library_traffic_error)
    }
}

// ---------------------------------------------------------------------------
// DiscoverLibClient
// ---------------------------------------------------------------------------

/// Client for Tsinghua Library ShuiMu Search and My Library (Primo).
pub struct DiscoverLibClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
    jwt: Option<String>,
}

impl DiscoverLibClient<'_> {
    /// Attaches a Primo JWT (guest or authenticated user token) to this client.
    pub fn with_jwt(mut self, jwt: impl Into<String>) -> Self {
        let token = jwt.into();
        self.jwt = if token.trim().is_empty() {
            None
        } else {
            Some(token)
        };
        self
    }

    fn adapter(&self) -> Result<DiscoverLibAdapter, Error> {
        let adapter = DiscoverLibAdapter::with_transport(
            self.runtime.shared_transport(),
            DISCOVER_LIB_BASE_URL,
        )
        .map_err(map_discover_lib_error)?;
        if let Some(token) = &self.jwt {
            adapter.set_jwt(token.clone());
        }
        Ok(adapter)
    }

    /// Obtains a guest Primo JWT and caches it on this client handle.
    pub async fn fetch_guest_jwt(&mut self) -> Result<String, Error> {
        let adapter = self.adapter()?;
        let token = adapter
            .fetch_guest_jwt()
            .await
            .map_err(map_discover_lib_error)?;
        self.jwt = Some(token.clone());
        Ok(token)
    }

    /// Lists available Primo search scopes.
    pub async fn scopes(&mut self) -> Result<Vec<DiscoverScope>, Error> {
        self.adapter()?
            .list_scopes()
            .await
            .map_err(map_discover_lib_error)
    }

    /// Searches the library catalog.
    pub async fn search(
        &mut self,
        keyword: &str,
        options: &DiscoverSearchOptions,
    ) -> Result<DiscoverSearchPage, Error> {
        self.adapter()?
            .search_catalog(keyword, options)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Fetches authenticated My Library account counters (loans, requests, fines).
    pub async fn counters(&mut self, lang: &str) -> Result<LibraryAccountCounters, Error> {
        self.adapter()?
            .account_counters(lang)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Fetches a page of current active loans.
    pub async fn loans(&mut self, offset: u32, bulk: u32) -> Result<LibraryLoanPage, Error> {
        self.adapter()?
            .current_loans(offset, bulk)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Fetches a page of historical loans.
    pub async fn loan_history(&mut self, offset: u32, bulk: u32) -> Result<LibraryLoanPage, Error> {
        self.adapter()?
            .loan_history(offset, bulk)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Renews the selected loan IDs.
    pub async fn renew_selected(
        &mut self,
        loan_ids: &[String],
    ) -> Result<LibraryRenewResult, Error> {
        self.adapter()?
            .renew_selected_loans(loan_ids)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Renews all specified loans via the bulk-renewal endpoint.
    pub async fn renew_all(&mut self, loan_ids: &[String]) -> Result<LibraryRenewResult, Error> {
        self.adapter()?
            .renew_all_loans(loan_ids)
            .await
            .map_err(map_discover_lib_error)
    }

    /// Lists active hold / booking requests.
    pub async fn requests(&mut self) -> Result<Vec<LibraryHoldRecord>, Error> {
        self.adapter()?
            .holds()
            .await
            .map_err(map_discover_lib_error)
    }

    /// Cancels one or more hold / booking requests by request ID.
    pub async fn cancel_requests(&mut self, request_ids: &[String]) -> Result<(), Error> {
        if request_ids.is_empty() {
            return Err(Error::new(Service::Library, ErrorCode::InvalidInput));
        }
        let adapter = self.adapter()?;
        for request_id in request_ids {
            adapter
                .cancel_hold(request_id)
                .await
                .map_err(map_discover_lib_error)?;
        }
        Ok(())
    }

    /// Lists fines and fees on the authenticated library account.
    pub async fn fines(&mut self) -> Result<Vec<LibraryFineRecord>, Error> {
        self.adapter()?
            .fines()
            .await
            .map_err(map_discover_lib_error)
    }
}

// ---------------------------------------------------------------------------
// CloudClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Cloud Drive (Seafile Pro Web API).
pub struct CloudClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
    auth: CloudAuth,
}

impl CloudClient<'_> {
    /// Configures an explicit [`CloudAuth`] mode.
    pub fn with_auth(mut self, auth: CloudAuth) -> Self {
        self.auth = auth;
        self
    }

    /// Configures a Seafile API token (`Authorization: Token <token>`).
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.auth = CloudAuth::Token(token.into());
        self
    }

    /// Configures a bearer token (`Authorization: Bearer <token>`).
    pub fn with_bearer(mut self, token: impl Into<String>) -> Self {
        self.auth = CloudAuth::Bearer(token.into());
        self
    }

    /// Switches this client handle to unauthenticated mode (e.g. for `server_info`).
    pub fn anonymous(mut self) -> Self {
        self.auth = CloudAuth::Anonymous;
        self
    }

    fn adapter(&self) -> Result<CloudAdapter, Error> {
        CloudAdapter::with_transport(
            self.runtime.shared_transport(),
            CLOUD_BASE_URL,
            self.auth.clone(),
        )
        .map_err(map_cloud_error)
    }

    /// Fetches public Seafile server metadata (`GET /api2/server-info/`).
    pub async fn server_info(&mut self) -> Result<CloudServerInfo, Error> {
        self.adapter()?.server_info().await.map_err(map_cloud_error)
    }

    /// Lists accessible libraries (`GET /api2/repos/`).
    pub async fn repos(&mut self) -> Result<Vec<CloudLibrary>, Error> {
        self.adapter()?
            .list_libraries()
            .await
            .map_err(map_cloud_error)
    }

    /// Lists entries inside `path` of library `repo_id`.
    pub async fn list_dir(
        &mut self,
        repo_id: &str,
        path: &str,
    ) -> Result<Vec<CloudDirEntry>, Error> {
        self.adapter()?
            .list_directory(repo_id, path)
            .await
            .map_err(map_cloud_error)
    }

    /// Searches files across all libraries or within `repo_id`.
    pub async fn search_files(
        &mut self,
        query: &str,
        repo_id: Option<&str>,
        page: Option<u32>,
        per_page: Option<u32>,
    ) -> Result<CloudSearchPage, Error> {
        self.adapter()?
            .search_files(query, repo_id, page, per_page)
            .await
            .map_err(map_cloud_error)
    }

    /// Resolves a temporary direct download URL for a file.
    pub async fn download_link(
        &mut self,
        repo_id: &str,
        path: &str,
        reuse: bool,
    ) -> Result<String, Error> {
        self.adapter()?
            .file_download_link(repo_id, path, reuse)
            .await
            .map_err(map_cloud_error)
    }

    /// Lists share links, optionally filtered by `repo_id` and `path`.
    pub async fn share_links(
        &mut self,
        repo_id: Option<&str>,
        path: Option<&str>,
    ) -> Result<Vec<CloudShareLink>, Error> {
        self.adapter()?
            .list_share_links(repo_id, path)
            .await
            .map_err(map_cloud_error)
    }
}

// ---------------------------------------------------------------------------
// YuketangClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Hetang Yuketang (`pro.yuketang.cn`).
pub struct YuketangClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
}

impl YuketangClient<'_> {
    fn adapter(&self) -> Result<YuketangAdapter, Error> {
        YuketangAdapter::new(self.runtime.shared_transport()).map_err(map_yuketang_error)
    }

    /// Fetches authenticated user info via `/v2/api/web/userinfo`.
    pub async fn user_info(&mut self) -> Result<YuketangUserInfo, Error> {
        self.adapter()?
            .user_info()
            .await
            .map_err(map_yuketang_error)
    }

    /// Lists enrolled student classrooms.
    pub async fn courses(&mut self) -> Result<Vec<YuketangCourse>, Error> {
        self.adapter()?
            .list_courses()
            .await
            .map_err(map_yuketang_error)
    }

    /// Fetches paginated learning-activity logs for one classroom.
    pub async fn learn_logs(
        &mut self,
        classroom_id: u64,
        page: u32,
        offset: u32,
    ) -> Result<YuketangActivityPage, Error> {
        self.adapter()?
            .list_activities(classroom_id, page, offset)
            .await
            .map_err(map_yuketang_error)
    }

    /// Fetches slide/card details for a classroom card.
    pub async fn card_detail(
        &mut self,
        classroom_id: u64,
        card_id: u64,
    ) -> Result<YuketangCardDetail, Error> {
        self.adapter()?
            .card_detail(classroom_id, card_id)
            .await
            .map_err(map_yuketang_error)
    }

    /// Fetches presentation slides by presentation ID.
    pub async fn presentation(
        &mut self,
        presentation_id: u64,
    ) -> Result<YuketangPresentationDetail, Error> {
        self.adapter()?
            .presentation_detail(presentation_id)
            .await
            .map_err(map_yuketang_error)
    }

    /// Fetches recorded lesson replay metadata by lesson ID.
    pub async fn replay_info(&mut self, lesson_id: u64) -> Result<YuketangReplayInfo, Error> {
        self.adapter()?
            .replay_info(lesson_id)
            .await
            .map_err(map_yuketang_error)
    }
}

// ---------------------------------------------------------------------------
// MailClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Student Mail (Coremail XT5).
pub struct MailClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
    sid: Option<String>,
}

impl MailClient<'_> {
    /// Sets the Coremail session ID (`sid`) required by Coremail JSON-RPC calls.
    pub fn with_sid(mut self, sid: impl Into<String>) -> Self {
        let sid = sid.into();
        self.sid = if sid.trim().is_empty() {
            None
        } else {
            Some(sid)
        };
        self
    }

    fn adapter(&self) -> Result<MailAdapter, Error> {
        let sid = self
            .sid
            .as_deref()
            .ok_or_else(|| Error::new(Service::ServiceHall, ErrorCode::SessionRequired))?;
        MailAdapter::new(self.runtime.shared_transport(), sid).map_err(map_mail_error)
    }

    /// Lists all mailbox folders.
    pub async fn folders(&mut self) -> Result<Vec<MailFolder>, Error> {
        self.adapter()?.list_folders().await.map_err(map_mail_error)
    }

    /// Lists messages in `folder_id` starting at `start` with page size `limit`.
    pub async fn messages(
        &mut self,
        folder_id: i64,
        start: u32,
        limit: u32,
    ) -> Result<MailMessageListPage, Error> {
        self.adapter()?
            .list_messages(folder_id, start, limit)
            .await
            .map_err(map_mail_error)
    }

    /// Reads a single message by ID, optionally marking it as read.
    pub async fn read_message(
        &mut self,
        message_id: &str,
        mark_read: bool,
    ) -> Result<MailMessageDetail, Error> {
        self.adapter()?
            .read_message(message_id, mark_read)
            .await
            .map_err(map_mail_error)
    }

    /// Fetches user mailbox attributes (`user:getAttrs`).
    pub async fn user_attrs(&mut self) -> Result<MailUserProfile, Error> {
        self.adapter()?.user_profile().await.map_err(map_mail_error)
    }
}

// ---------------------------------------------------------------------------
// LearnWriteClient
// ---------------------------------------------------------------------------

/// Write client for Web Learning (`learn.tsinghua.edu.cn`).
///
/// Reuses the runtime's established Learn session and bound CSRF token.
pub struct LearnWriteClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
}

impl LearnWriteClient<'_> {
    async fn resolve_context(
        &mut self,
    ) -> Result<(LearnWriteAdapter, crate::session::BoundCsrfToken), Error> {
        if let Some(ctx) = self.runtime.learn_write_context() {
            return Ok(ctx);
        }
        self.runtime
            .establish_service_session("learn".to_owned())
            .await
            .map_err(|_| Error::new(Service::Learn, ErrorCode::SessionRequired))?;
        self.runtime
            .learn_write_context()
            .ok_or_else(|| Error::new(Service::Learn, ErrorCode::SessionRequired))
    }

    /// Submits a student homework assignment (with optional file attachment).
    pub async fn submit_homework(
        &mut self,
        submission: &LearnHomeworkSubmission,
    ) -> Result<LearnWriteReceipt, Error> {
        let (adapter, csrf) = self.resolve_context().await?;
        adapter
            .submit_homework(&csrf, submission)
            .await
            .map_err(map_learn_write_error)
    }

    /// Creates a new course discussion post.
    pub async fn create_discussion_post(
        &mut self,
        post: &LearnCreateDiscussionRequest,
    ) -> Result<LearnWriteReceipt, Error> {
        let (adapter, csrf) = self.resolve_context().await?;
        adapter
            .create_discussion_post(&csrf, post)
            .await
            .map_err(map_learn_write_error)
    }

    /// Replies to an existing course discussion topic.
    pub async fn reply_discussion(
        &mut self,
        reply: &LearnReplyDiscussionRequest,
    ) -> Result<LearnWriteReceipt, Error> {
        let (adapter, csrf) = self.resolve_context().await?;
        adapter
            .reply_discussion(&csrf, reply)
            .await
            .map_err(map_learn_write_error)
    }

    /// Marks a course announcement as read.
    pub async fn mark_announcement_read(
        &mut self,
        course_id: &str,
        announcement_id: &str,
    ) -> Result<LearnAnnouncementReadReceipt, Error> {
        let (adapter, csrf) = self.resolve_context().await?;
        adapter
            .mark_announcement_read(&csrf, course_id, announcement_id)
            .await
            .map_err(map_learn_write_error)
    }
}

// ---------------------------------------------------------------------------
// LibraryRoomWriteClient
// ---------------------------------------------------------------------------

/// Write client for CAB study-room reservations and cancellations.
pub struct LibraryRoomWriteClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
    base_url_override: Option<String>,
}

impl LibraryRoomWriteClient<'_> {
    /// Overrides the CAB/WebVPN base URL instead of reusing the runtime's
    /// established `library_room` adapter mapping.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        let url = base_url.into();
        self.base_url_override = if url.trim().is_empty() {
            None
        } else {
            Some(url)
        };
        self
    }

    fn adapter(&self) -> Result<LibraryRoomWriteAdapter, Error> {
        if let Some(base_url) = &self.base_url_override {
            let config = LibraryRoomAdapterConfig::new(base_url)
                .map_err(|_| Error::new(Service::LibraryRoom, ErrorCode::InvalidInput))?;
            return LibraryRoomWriteAdapter::try_with_transport(
                config,
                self.runtime.shared_transport(),
            )
            .map_err(map_library_room_write_error);
        }
        self.runtime
            .library_room_write_adapter()
            .map_err(map_library_room_write_error)
    }

    /// Submits a one-shot study-room reservation (`POST /ic-web/reserve`).
    pub async fn reserve_room(
        &mut self,
        request: &LibraryRoomBookRequest,
    ) -> Result<LibraryRoomBookReceipt, Error> {
        self.adapter()?
            .book_room(request)
            .await
            .map_err(map_library_room_write_error)
    }

    /// Cancels an existing study-room reservation (`POST /ic-web/reserve/delete`).
    pub async fn cancel_reservation(
        &mut self,
        request: &LibraryRoomCancelRequest,
    ) -> Result<LibraryRoomCancelReceipt, Error> {
        self.adapter()?
            .cancel_room_reservation(request)
            .await
            .map_err(map_library_room_write_error)
    }
}

// ---------------------------------------------------------------------------
// SportsVenueClient
// ---------------------------------------------------------------------------

/// Client for the new Tsinghua sports-venue (`/venue/site`) API.
///
/// Reuses the runtime's established [`SportsAdapter`] and its venue token when
/// present, or accepts an explicit token via [`SportsVenueClient::with_venue_token`].
pub struct SportsVenueClient<'client> {
    runtime: &'client mut CampusRuntime,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
    pub(crate) cache_scope: crate::service_cache::CacheScope,
    venue_token_override: Option<String>,
}

impl SportsVenueClient<'_> {
    /// Supplies an explicit sports-venue bearer token instead of relying on
    /// the runtime's established `SportsAdapter` venue token.
    pub fn with_venue_token(mut self, token: impl Into<String>) -> Self {
        let token = token.into();
        self.venue_token_override = if token.trim().is_empty() {
            None
        } else {
            Some(token)
        };
        self
    }

    fn build_read_adapter_with_token(&self, token: String) -> Result<SportsAdapter, Error> {
        let base_url = Url::parse(VENUE_API_BASE_URL)
            .map_err(|_| Error::new(Service::Sports, ErrorCode::Internal))?;
        let mut adapter =
            SportsAdapter::try_with_transport(base_url, self.runtime.shared_transport())
                .map_err(map_sports_read_error)?;
        adapter.set_venue_token(token);
        Ok(adapter)
    }

    fn resolve_write_adapter_and_token(&self) -> Result<(SportsWriteAdapter, String), Error> {
        let token = self
            .venue_token_override
            .clone()
            .or_else(|| {
                self.runtime
                    .sports_adapter()
                    .and_then(|adapter| adapter.venue_token().map(str::to_owned))
            })
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;

        let write_adapter = if let Some(adapter) = self.runtime.sports_adapter() {
            adapter.write_adapter().map_err(map_sports_write_error)?
        } else {
            let base_url = Url::parse(VENUE_API_BASE_URL)
                .map_err(|_| Error::new(Service::Sports, ErrorCode::Internal))?;
            SportsWriteAdapter::try_with_transport(base_url, self.runtime.shared_transport())
                .map_err(map_sports_write_error)?
        };
        Ok((write_adapter, token))
    }

    /// Reads period availability (`/api/reserve/current/period`).
    #[allow(clippy::too_many_arguments)]
    pub async fn period_availability(
        &mut self,
        scene_uuid: &str,
        site_uuid: &str,
        site_type: &str,
        start_date: &str,
        end_date: &str,
        start_time: &str,
        end_time: &str,
    ) -> Result<Vec<VenuePeriodSlot>, Error> {
        if let Some(token) = self.venue_token_override.clone() {
            let adapter = self.build_read_adapter_with_token(token)?;
            return adapter
                .read_venue_period_availability(
                    scene_uuid, site_uuid, site_type, start_date, end_date, start_time, end_time,
                )
                .await
                .map_err(map_sports_read_error);
        }
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_period_availability(
                scene_uuid, site_uuid, site_type, start_date, end_date, start_time, end_time,
            )
            .await
            .map_err(map_sports_read_error)
    }

    /// Reads personal venue credit-score records (`/api/user/getUserCredit`).
    pub async fn user_credit(
        &mut self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<VenueCreditRecord>, Error> {
        if let Some(token) = self.venue_token_override.clone() {
            let adapter = self.build_read_adapter_with_token(token)?;
            return adapter
                .read_venue_user_credit(page_num, page_size)
                .await
                .map_err(map_sports_read_error);
        }
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_user_credit(page_num, page_size)
            .await
            .map_err(map_sports_read_error)
    }

    /// Reads historical venue reservations (`/api/reserve/historyRecord`).
    pub async fn history_records(
        &mut self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<VenueHistoryRecord>, Error> {
        if let Some(token) = self.venue_token_override.clone() {
            let adapter = self.build_read_adapter_with_token(token)?;
            return adapter
                .read_venue_history_records(year, start_date, end_date, page_num, page_size)
                .await
                .map_err(map_sports_read_error);
        }
        let adapter = self
            .runtime
            .sports_adapter()
            .ok_or_else(|| Error::new(Service::Sports, ErrorCode::SessionRequired))?;
        adapter
            .read_venue_history_records(year, start_date, end_date, page_num, page_size)
            .await
            .map_err(map_sports_read_error)
    }

    /// Submits a one-shot venue reservation (`POST /api/reserve/addReserve`).
    pub async fn add_reserve(
        &mut self,
        req: &VenueAddReserveRequest,
    ) -> Result<VenueAddReserveReceipt, Error> {
        let (adapter, token) = self.resolve_write_adapter_and_token()?;
        adapter
            .venue_add_reserve(&token, req)
            .await
            .map_err(map_sports_write_error)
    }

    /// Cancels a venue reservation (`POST /api/reserve/cancelReserve`).
    pub async fn cancel_reserve(
        &mut self,
        resv_uuid: &str,
    ) -> Result<VenueCancelReserveReceipt, Error> {
        let (adapter, token) = self.resolve_write_adapter_and_token()?;
        adapter
            .venue_cancel_reserve(&token, resv_uuid)
            .await
            .map_err(map_sports_write_error)
    }
}

// ---------------------------------------------------------------------------
// Error mapping helpers
// ---------------------------------------------------------------------------

fn map_http_status_code(status: StatusCode) -> ErrorCode {
    match status.as_u16() {
        401 | 403 => ErrorCode::SessionExpired,
        404 => ErrorCode::NotAvailable,
        429 => ErrorCode::RateLimited,
        500..=599 => ErrorCode::ServiceUnavailable,
        _ => ErrorCode::InvalidResponse,
    }
}

fn map_hall_error(error: HallAdapterError) -> Error {
    let code = match error {
        HallAdapterError::InvalidInput(_) => ErrorCode::InvalidInput,
        HallAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        HallAdapterError::Json(_)
        | HallAdapterError::UnexpectedResponseCode { .. }
        | HallAdapterError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::News, code)
}

fn map_career_error(error: CareerAdapterError) -> Error {
    let code = match error {
        CareerAdapterError::InvalidInput(_) => ErrorCode::InvalidInput,
        CareerAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        CareerAdapterError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::News, code)
}

fn map_library_traffic_error(error: LibraryTrafficError) -> Error {
    let code = match error {
        LibraryTrafficError::Transport(_) => ErrorCode::NetworkUnavailable,
        LibraryTrafficError::Json(_) | LibraryTrafficError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::Library, code)
}

fn map_discover_lib_error(error: DiscoverLibError) -> Error {
    let code = match error {
        DiscoverLibError::InvalidBaseUrl(_) => ErrorCode::Internal,
        DiscoverLibError::InvalidInput(_) => ErrorCode::InvalidInput,
        DiscoverLibError::Transport(_) => ErrorCode::NetworkUnavailable,
        DiscoverLibError::HttpStatus { status } => map_http_status_code(status),
        DiscoverLibError::SessionExpired => ErrorCode::SessionExpired,
        DiscoverLibError::ApiError { .. }
        | DiscoverLibError::ResponseTooLarge
        | DiscoverLibError::Decompress(_)
        | DiscoverLibError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::Library, code)
}

fn map_cloud_error(error: CloudAdapterError) -> Error {
    let code = match error {
        CloudAdapterError::InvalidBaseUrl(_) => ErrorCode::Internal,
        CloudAdapterError::InvalidInput(_) => ErrorCode::InvalidInput,
        CloudAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        CloudAdapterError::Unauthorized => ErrorCode::SessionExpired,
        CloudAdapterError::NotFound { .. } => ErrorCode::NotAvailable,
        CloudAdapterError::HttpStatus { status, .. } => map_http_status_code(status),
        CloudAdapterError::ResponseTooLarge | CloudAdapterError::Parse(_) => {
            ErrorCode::InvalidResponse
        }
    };
    Error::new(Service::ServiceHall, code)
}

fn map_yuketang_error(error: YuketangAdapterError) -> Error {
    let code = match error {
        YuketangAdapterError::InvalidBaseUrl(_) => ErrorCode::Internal,
        YuketangAdapterError::SessionExpired => ErrorCode::SessionExpired,
        YuketangAdapterError::UnexpectedOrigin => ErrorCode::RedirectRefused,
        YuketangAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        YuketangAdapterError::HttpStatus { status } => map_http_status_code(status),
        YuketangAdapterError::ApiError { .. }
        | YuketangAdapterError::Parse(_)
        | YuketangAdapterError::UnexpectedResponse => ErrorCode::InvalidResponse,
    };
    Error::new(Service::Learn, code)
}

fn map_mail_error(error: MailAdapterError) -> Error {
    let code = match error {
        MailAdapterError::InvalidBaseUrl(_) => ErrorCode::Internal,
        MailAdapterError::MissingSessionId => ErrorCode::SessionRequired,
        MailAdapterError::SessionExpired => ErrorCode::SessionExpired,
        MailAdapterError::UnexpectedOrigin => ErrorCode::RedirectRefused,
        MailAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        MailAdapterError::HttpStatus { status } => map_http_status_code(status),
        MailAdapterError::ApiError { .. }
        | MailAdapterError::Parse(_)
        | MailAdapterError::UnexpectedResponse => ErrorCode::InvalidResponse,
    };
    Error::new(Service::ServiceHall, code)
}

fn map_learn_write_error(error: LearnWriteError) -> Error {
    let code = match error {
        LearnWriteError::SessionExpired => ErrorCode::SessionExpired,
        LearnWriteError::UnsupportedRole => ErrorCode::Unsupported,
        LearnWriteError::InvalidCsrf => ErrorCode::SessionExpired,
        LearnWriteError::InvalidInput { .. } => ErrorCode::InvalidInput,
        LearnWriteError::RouteRejected => ErrorCode::RedirectRefused,
        LearnWriteError::Network => ErrorCode::NetworkUnavailable,
        LearnWriteError::HttpStatus(status) => StatusCode::from_u16(status)
            .map(map_http_status_code)
            .unwrap_or(ErrorCode::InvalidResponse),
        LearnWriteError::ServiceRejected { .. } => ErrorCode::InvalidResponse,
        LearnWriteError::Unconfirmed => ErrorCode::OutcomeUnconfirmed,
    };
    Error::new(Service::Learn, code)
}

fn map_library_room_write_error(error: LibraryRoomWriteError) -> Error {
    let code = match error {
        LibraryRoomWriteError::InvalidBaseUrl => ErrorCode::Internal,
        LibraryRoomWriteError::InvalidInput { .. } => ErrorCode::InvalidInput,
        LibraryRoomWriteError::Transport(_) => ErrorCode::NetworkUnavailable,
        LibraryRoomWriteError::HttpStatus { status } => map_http_status_code(status),
        LibraryRoomWriteError::UnexpectedOrigin | LibraryRoomWriteError::UnexpectedPath => {
            ErrorCode::RedirectRefused
        }
        LibraryRoomWriteError::UnexpectedContentType
        | LibraryRoomWriteError::ServiceRejected { .. } => ErrorCode::InvalidResponse,
        LibraryRoomWriteError::SessionExpired => ErrorCode::SessionExpired,
        LibraryRoomWriteError::Unconfirmed => ErrorCode::OutcomeUnconfirmed,
    };
    Error::new(Service::LibraryRoom, code)
}

fn map_sports_read_error(error: SportsAdapterError) -> Error {
    let code = if error.is_session_expired() {
        ErrorCode::SessionExpired
    } else {
        match error {
            SportsAdapterError::InvalidBaseUrl => ErrorCode::Internal,
            SportsAdapterError::InvalidInput => ErrorCode::InvalidInput,
            SportsAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
            SportsAdapterError::HttpStatus { status } => map_http_status_code(status),
            SportsAdapterError::UnexpectedOrigin | SportsAdapterError::UnexpectedPath => {
                ErrorCode::RedirectRefused
            }
            SportsAdapterError::SessionExpired => ErrorCode::SessionExpired,
            SportsAdapterError::UnexpectedDeployment | SportsAdapterError::Parse(_) => {
                ErrorCode::InvalidResponse
            }
        }
    };
    Error::new(Service::Sports, code)
}

fn map_sports_write_error(error: SportsWriteAdapterError) -> Error {
    let code = match error {
        SportsWriteAdapterError::InvalidBaseUrl => ErrorCode::Internal,
        SportsWriteAdapterError::WriteOperation => ErrorCode::InvalidInput,
        SportsWriteAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
        SportsWriteAdapterError::HttpStatus { status } => map_http_status_code(status),
        SportsWriteAdapterError::UnexpectedOrigin | SportsWriteAdapterError::UnexpectedPath => {
            ErrorCode::RedirectRefused
        }
        SportsWriteAdapterError::UnexpectedDeployment
        | SportsWriteAdapterError::UnexpectedContentType => ErrorCode::InvalidResponse,
        SportsWriteAdapterError::SessionExpired => ErrorCode::SessionExpired,
    };
    Error::new(Service::Sports, code)
}

fn map_program_error(error: ProgramAdapterError) -> Error {
    let code = if error.is_session_expired() {
        ErrorCode::SessionExpired
    } else {
        match error {
            ProgramAdapterError::InvalidBaseUrl | ProgramAdapterError::InvalidPlan => {
                ErrorCode::Internal
            }
            ProgramAdapterError::Transport(_) => ErrorCode::NetworkUnavailable,
            ProgramAdapterError::HttpStatus { status } => map_http_status_code(status),
            ProgramAdapterError::UnexpectedOrigin | ProgramAdapterError::UnexpectedPath => {
                ErrorCode::RedirectRefused
            }
            ProgramAdapterError::SessionExpired => ErrorCode::SessionExpired,
            ProgramAdapterError::UnexpectedContentType
            | ProgramAdapterError::UnexpectedDeployment
            | ProgramAdapterError::Parse(_) => ErrorCode::InvalidResponse,
        }
    };
    Error::new(Service::Program, code)
}
