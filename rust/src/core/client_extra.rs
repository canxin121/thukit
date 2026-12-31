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

use std::path::Path;

use reqwest::{StatusCode, Url};

use crate::{
    api::runtime::{CampusRuntime, CloudFileDownloadResultDto},
    campus_bus_read::{
        CampusBusAdapter, CampusBusError, CampusBusSnapshot, OFFICIAL_CAMPUS_BUS_URL,
        OFFICIAL_SURROUNDING_TRANSIT_URL, ShuttleRoute, builtin_campus_bus_snapshot,
    },
    career_read::{CareerAdapter, CareerAdapterError, CareerJob, CareerJobQuery, CareerTalk},
    client::Client,
    cloud_read::{
        CLOUD_BASE_URL, CloudAdapter, CloudAdapterError, CloudAuth, CloudDirEntry, CloudLibrary,
        CloudSearchPage, CloudServerInfo, CloudShareLink, CloudSharePermissions,
    },
    cloud_sync::{
        CloudSyncDiffReport, CloudSyncTransferReport, inspect_cloud_sync_diff, pull_cloud_sync,
        push_cloud_sync,
    },
    cloud_write::{
        CloudUploadResult, CloudWriteAdapter, CloudWriteError,
        CloudWriteReceipt,
    },
    course_selection_read::{
        CourseCatalogEntry, CourseCatalogQuery, CourseSelectionAdapter,
        CourseSelectionError, CourseSelectionStage,
        SelectedCourseRecord,
    },
    discover_lib_read::{
        AlmaHoldingsReport, DISCOVER_LIB_BASE_URL, DiscoverLibAdapter, DiscoverLibError,
        DiscoverScope,
        DiscoverSearchOptions, DiscoverSearchPage, LibraryAccountCounters, LibraryFineRecord,
        LibraryHoldRecord, LibraryLoanPage, LibraryRenewResult,
    },
    AcademicStage,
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
    mail_write::{
        MailComposeRequest, MailComposeResult, MailMutationResult, MailWriteAdapter,
        MailWriteError,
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
        YuketangCourse, YuketangLoginStatus, YuketangPresentationDetail, YuketangQrLoginPollResult,
        YuketangQrLoginSession, YuketangReplayInfo, YuketangUserInfo,
    },
};

// ---------------------------------------------------------------------------
// Client accessor methods
// ---------------------------------------------------------------------------

impl Client {
    /// Borrows the public Tsinghua Arts Education Center / New Tsinghua Xuetang
    /// event and schedule client.
    pub fn hall(&mut self) -> HallClient<'_> {
        HallClient::from_transport(self.runtime.shared_transport(), &self.service_cache)
    }

    /// Borrows the public Tsinghua Student Career Development Center client.
    pub fn career(&mut self) -> CareerClient<'_> {
        CareerClient::from_transport(self.runtime.shared_transport(), &self.service_cache)
    }

    /// Borrows the real-time Tsinghua Library headcount and seat-occupancy client.
    pub fn library_traffic(&mut self) -> LibraryTrafficClient<'_> {
        LibraryTrafficClient::from_transport(self.runtime.shared_transport(), &self.service_cache)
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
            csrf_token: None,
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
    /// Teaching building study room reservation (`jxlytj.tsinghua.edu.cn`, `/site`).
    pub fn teaching_study_room(&mut self) -> TeachingStudyRoomClient<'_> {
        TeachingStudyRoomClient {
            runtime: &mut self.runtime,
        }
    }

    pub fn sports_venue(&mut self) -> SportsVenueClient<'_> {
        let cache_scope = self.current_cache_scope();
        SportsVenueClient {
            runtime: &mut self.runtime,
            service_cache: &self.service_cache,
            cache_scope,
            venue_token_override: None,
        }
    }

    /// Borrows the campus shuttle timetable and surrounding transit client.
    pub fn campus_bus(&mut self) -> CampusBusClient<'_> {
        CampusBusClient::from_transport(self.runtime.shared_transport(), &self.service_cache)
    }

    /// Borrows the course selection and catalog reader client (`zhjwxk` / `yjsy`).
    /// Accesses read-only campus extras (off-campus e-resources, regulations, study rooms, archives).
    pub fn campus_extras(&mut self) -> CampusExtrasClient<'_> {
        CampusExtrasClient {
            runtime: &mut self.runtime,
        }
    }

    pub fn course_selection(&mut self) -> CourseSelectionClient<'_> {
        let default_stage = match self.runtime.resolved_academic_stage() {
            Some(AcademicStage::Graduate) => CourseSelectionStage::Graduate,
            _ => CourseSelectionStage::Undergraduate,
        };
        CourseSelectionClient {
            runtime: &mut self.runtime,
            stage: default_stage,
        }
    }

    /// Reads the graduate full degree plan (`yjs_grpyjhzd_grpyjhwcqk`) mapped
    /// into [`FullProgram`].
    ///
    /// Reuses the runtime's established [`crate::program_read::ProgramAdapter`],
    /// triggering the standard program session handoff first if needed.
    pub async fn graduate_full_plan(&mut self) -> Result<FullProgram, Error> {
        self.runtime
            .ensure_student_audience(
                "graduate_full_plan",
                crate::capabilities::StudentAudience::GraduateOnly,
            )
            .map_err(|_| Error::new(Service::Program, ErrorCode::AudienceNotSupported))?;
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
    transport: crate::CampusHttpTransport,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl<'client> HallClient<'client> {
    pub(crate) fn from_transport(
        transport: crate::CampusHttpTransport,
        service_cache: &'client crate::service_cache::ServiceCache,
    ) -> Self {
        Self {
            transport,
            service_cache,
        }
    }

    fn adapter(&self) -> HallAdapter {
        HallAdapter::new(self.transport.clone())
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
    transport: crate::CampusHttpTransport,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl<'client> CareerClient<'client> {
    pub(crate) fn from_transport(
        transport: crate::CampusHttpTransport,
        service_cache: &'client crate::service_cache::ServiceCache,
    ) -> Self {
        Self {
            transport,
            service_cache,
        }
    }

    fn adapter(&self) -> CareerAdapter {
        CareerAdapter::new(self.transport.clone())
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

    /// Fetches career job post category tabs (`fetch_job_post_tabs`).
    pub async fn job_post_tabs(
        &mut self,
    ) -> Result<Vec<crate::career_read::CareerJobTabItem>, Error> {
        self.adapter()
            .fetch_job_post_tabs()
            .await
            .map_err(map_career_error)
    }

    /// Fetches a single career job post detail (`fetch_job_post_detail`).
    pub async fn job_post_detail(
        &mut self,
        zpxxid: &str,
    ) -> Result<crate::career_read::CareerJobDetail, Error> {
        self.adapter()
            .fetch_job_post_detail(zpxxid)
            .await
            .map_err(map_career_error)
    }
}

// ---------------------------------------------------------------------------
// LibraryTrafficClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua Library real-time headcount and seat occupancy.
pub struct LibraryTrafficClient<'client> {
    transport: crate::CampusHttpTransport,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl<'client> LibraryTrafficClient<'client> {
    pub(crate) fn from_transport(
        transport: crate::CampusHttpTransport,
        service_cache: &'client crate::service_cache::ServiceCache,
    ) -> Self {
        Self {
            transport,
            service_cache,
        }
    }

    fn adapter(&self) -> LibraryTrafficAdapter {
        LibraryTrafficAdapter::new(self.transport.clone())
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

    /// Fetches real-time physical copy counts, Chinese shelf locations, and layout map URLs
    /// from Alma's public `getit` OpenURL resolver.
    pub async fn alma_holdings(&mut self, mms_id_or_url: &str) -> Result<AlmaHoldingsReport, Error> {
        self.adapter()?
            .alma_holdings(mms_id_or_url)
            .await
            .map_err(map_discover_lib_error)
    }

    async fn authenticated_adapter(
        &mut self,
        force_refresh: bool,
    ) -> Result<DiscoverLibAdapter, Error> {
        if !force_refresh {
            if let Some(token) = &self.jwt {
                let adapter = self.adapter()?;
                adapter.set_jwt(token.clone());
                return Ok(adapter);
            }
        } else {
            self.jwt = None;
        }
        self.runtime
            .ensure_discover_lib_authenticated_adapter(force_refresh)
            .await
            .map_err(|_| Error::new(Service::Library, ErrorCode::SessionExpired))
    }

    /// Fetches authenticated My Library account counters (loans, requests, fines).
    pub async fn counters(&mut self, lang: &str) -> Result<LibraryAccountCounters, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.account_counters(lang).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .account_counters(lang)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Fetches a page of current active loans.
    pub async fn loans(&mut self, offset: u32, bulk: u32) -> Result<LibraryLoanPage, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.current_loans(offset, bulk).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .current_loans(offset, bulk)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Fetches a page of historical loans.
    pub async fn loan_history(&mut self, offset: u32, bulk: u32) -> Result<LibraryLoanPage, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.loan_history(offset, bulk).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .loan_history(offset, bulk)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Renews the selected loan IDs.
    pub async fn renew_selected(
        &mut self,
        loan_ids: &[String],
    ) -> Result<LibraryRenewResult, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.renew_selected_loans(loan_ids).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .renew_selected_loans(loan_ids)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Renews all specified loans via the bulk-renewal endpoint.
    pub async fn renew_all(&mut self, loan_ids: &[String]) -> Result<LibraryRenewResult, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.renew_all_loans(loan_ids).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .renew_all_loans(loan_ids)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Lists active hold / booking requests.
    pub async fn requests(&mut self) -> Result<Vec<LibraryHoldRecord>, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.holds().await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed.holds().await.map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Cancels one or more hold / booking requests by request ID.
    pub async fn cancel_requests(&mut self, request_ids: &[String]) -> Result<(), Error> {
        if request_ids.is_empty() {
            return Err(Error::new(Service::Library, ErrorCode::InvalidInput));
        }
        let mut adapter = self.authenticated_adapter(false).await?;
        for request_id in request_ids {
            match adapter.cancel_hold(request_id).await {
                Err(ref e) if e.is_session_expired() => {
                    adapter = self.authenticated_adapter(true).await?;
                    adapter
                        .cancel_hold(request_id)
                        .await
                        .map_err(map_discover_lib_error)?;
                }
                other => other.map_err(map_discover_lib_error)?,
            }
        }
        Ok(())
    }

    /// Cancels a single hold request by `request_id`.
    pub async fn cancel_hold(&mut self, request_id: &str) -> Result<(), Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.cancel_hold(request_id).await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed
                    .cancel_hold(request_id)
                    .await
                    .map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
    }

    /// Lists fines and fees on the authenticated library account.
    pub async fn fines(&mut self) -> Result<Vec<LibraryFineRecord>, Error> {
        let adapter = self.authenticated_adapter(false).await?;
        match adapter.fines().await {
            Err(ref e) if e.is_session_expired() => {
                let refreshed = self.authenticated_adapter(true).await?;
                refreshed.fines().await.map_err(map_discover_lib_error)
            }
            other => other.map_err(map_discover_lib_error),
        }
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
    csrf_token: Option<String>,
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

    async fn read_adapter(&mut self, force_refresh: bool) -> Result<CloudAdapter, Error> {
        if matches!(self.auth, CloudAuth::SessionCookie) {
            self.runtime
                .ensure_cloud_read_adapter(force_refresh)
                .await
                .map_err(|_| Error::new(Service::ServiceHall, ErrorCode::SessionExpired))
        } else {
            self.adapter()
        }
    }

    /// Fetches public Seafile server metadata (`GET /api2/server-info/`).
    pub async fn server_info(&mut self) -> Result<CloudServerInfo, Error> {
        self.adapter()?.server_info().await.map_err(map_cloud_error)
    }

    /// Lists accessible libraries (`GET /api2/repos/`).
    pub async fn repos(&mut self) -> Result<Vec<CloudLibrary>, Error> {
        let adapter = self.read_adapter(false).await?;
        let mut res = adapter.list_libraries().await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(e) if e.is_unauthorized())
        {
            let refreshed = self.read_adapter(true).await?;
            res = refreshed.list_libraries().await;
        }
        res.map_err(map_cloud_error)
    }

    /// Lists entries inside `path` of library `repo_id`.
    pub async fn list_dir(
        &mut self,
        repo_id: &str,
        path: &str,
    ) -> Result<Vec<CloudDirEntry>, Error> {
        let adapter = self.read_adapter(false).await?;
        let mut res = adapter.list_directory(repo_id, path).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(e) if e.is_unauthorized())
        {
            let refreshed = self.read_adapter(true).await?;
            res = refreshed.list_directory(repo_id, path).await;
        }
        res.map_err(map_cloud_error)
    }

    /// Searches files across all libraries or within `repo_id`.
    pub async fn search_files(
        &mut self,
        query: &str,
        repo_id: Option<&str>,
        page: Option<u32>,
        per_page: Option<u32>,
    ) -> Result<CloudSearchPage, Error> {
        let adapter = self.read_adapter(false).await?;
        let mut res = adapter.search_files(query, repo_id, page, per_page).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(e) if e.is_unauthorized())
        {
            let refreshed = self.read_adapter(true).await?;
            res = refreshed.search_files(query, repo_id, page, per_page).await;
        }
        res.map_err(map_cloud_error)
    }

    /// Resolves a temporary direct download URL for a file.
    pub async fn download_link(
        &mut self,
        repo_id: &str,
        path: &str,
        reuse: bool,
    ) -> Result<String, Error> {
        let adapter = self.read_adapter(false).await?;
        let mut res = adapter.file_download_link(repo_id, path, reuse).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(e) if e.is_unauthorized())
        {
            let refreshed = self.read_adapter(true).await?;
            res = refreshed.file_download_link(repo_id, path, reuse).await;
        }
        res.map_err(map_cloud_error)
    }

    /// Downloads a file from Tsinghua Cloud Drive directly to `save_path` on local disk.
    pub async fn download_file(
        &mut self,
        repo_id: &str,
        path: &str,
        save_path: &str,
    ) -> Result<CloudFileDownloadResultDto, Error> {
        if repo_id.trim().is_empty() || path.trim().is_empty() || save_path.trim().is_empty() {
            return Err(Error::new(Service::ServiceHall, ErrorCode::InvalidInput));
        }
        match self
            .runtime
            .download_cloud_file(
                repo_id.to_owned(),
                path.to_owned(),
                save_path.to_owned(),
            )
            .await
        {
            Ok(result) => Ok(result),
            Err(msg) => {
                let mapped = map_cloud_download_error(&msg);
                if mapped.code() == ErrorCode::InvalidInput {
                    return Err(mapped);
                }
                let state = self.runtime.auth_status().identity().state();
                if state != crate::auth::AccountAuthState::Authenticated {
                    let code = match state {
                        crate::auth::AccountAuthState::SignedOut
                        | crate::auth::AccountAuthState::RestoredUnverified => {
                            ErrorCode::SessionRequired
                        }
                        crate::auth::AccountAuthState::Expired => ErrorCode::SessionExpired,
                        crate::auth::AccountAuthState::NeedsInteraction => {
                            ErrorCode::InteractionRequired
                        }
                        crate::auth::AccountAuthState::Authenticating => {
                            ErrorCode::InteractionInProgress
                        }
                        crate::auth::AccountAuthState::Authenticated => unreachable!(),
                    };
                    return Err(Error::new(Service::ServiceHall, code));
                }
                if self.runtime.has_pending_service_second_factor_for(None) {
                    return Err(Error::new(
                        Service::ServiceHall,
                        ErrorCode::InteractionRequired,
                    ));
                }
                Err(mapped)
            }
        }
    }

    /// Configures a CSRF token (`X-CSRFToken`) for session-cookie Seafile write calls.
    pub fn with_csrf_token(mut self, csrf_token: impl Into<String>) -> Self {
        let token = csrf_token.into();
        self.csrf_token = if token.trim().is_empty() {
            None
        } else {
            Some(token)
        };
        self
    }

    async fn write_adapter(&mut self, force_refresh: bool) -> Result<CloudWriteAdapter, Error> {
        let adapter = if matches!(self.auth, CloudAuth::SessionCookie) {
            self.runtime
                .ensure_cloud_write_adapter(force_refresh)
                .await
                .map_err(|_| Error::new(Service::ServiceHall, ErrorCode::SessionExpired))?
        } else {
            CloudWriteAdapter::with_transport(
                self.runtime.shared_transport(),
                CLOUD_BASE_URL,
                self.auth.clone(),
            )
            .map_err(map_cloud_write_error)?
        };
        if let Some(csrf) = &self.csrf_token {
            adapter
                .with_csrf_token(csrf.clone())
                .map_err(map_cloud_write_error)
        } else {
            Ok(adapter)
        }
    }

    /// Lists share links, optionally filtered by `repo_id` and `path`.
    pub async fn share_links(
        &mut self,
        repo_id: Option<&str>,
        path: Option<&str>,
    ) -> Result<Vec<CloudShareLink>, Error> {
        let adapter = self.read_adapter(false).await?;
        let mut res = adapter.list_share_links(repo_id, path).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(e) if e.is_unauthorized())
        {
            let refreshed = self.read_adapter(true).await?;
            res = refreshed.list_share_links(repo_id, path).await;
        }
        res.map_err(map_cloud_error)
    }

    /// Creates a new directory at `path` inside library `repo_id`.
    pub async fn create_dir(
        &mut self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, Error> {
        self.write_adapter(false)
            .await?
            .create_dir(repo_id, path)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Deletes a directory at `path` inside library `repo_id`.
    pub async fn delete_dir(
        &mut self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, Error> {
        self.write_adapter(false)
            .await?
            .delete_dir(repo_id, path)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Deletes a file at `path` inside library `repo_id`.
    pub async fn delete_file(
        &mut self,
        repo_id: &str,
        path: &str,
    ) -> Result<CloudWriteReceipt, Error> {
        self.write_adapter(false)
            .await?
            .delete_file(repo_id, path)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Renames a file or directory at `path` inside library `repo_id`.
    pub async fn rename_entry(
        &mut self,
        repo_id: &str,
        path: &str,
        new_name: &str,
        is_dir: bool,
    ) -> Result<CloudWriteReceipt, Error> {
        self.write_adapter(false)
            .await?
            .rename_entry(repo_id, path, new_name, is_dir)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Obtains a temporary Seafile upload link for `parent_dir` in `repo_id`.
    pub async fn get_upload_link(
        &mut self,
        repo_id: &str,
        parent_dir: &str,
    ) -> Result<String, Error> {
        self.write_adapter(false)
            .await?
            .get_upload_link(repo_id, parent_dir)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Uploads raw file bytes to an upload URL obtained from [`Self::get_upload_link`].
    pub async fn upload_file_bytes(
        &mut self,
        upload_link: &str,
        parent_dir: &str,
        filename: &str,
        bytes: &[u8],
        replace: bool,
    ) -> Result<CloudUploadResult, Error> {
        self.write_adapter(false)
            .await?
            .upload_file_bytes(upload_link, parent_dir, filename, bytes, replace)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Creates a share link for a file or directory in `repo_id`.
    pub async fn create_share_link(
        &mut self,
        repo_id: &str,
        path: &str,
        password: Option<&str>,
        expire_days: Option<u32>,
        permissions: Option<&CloudSharePermissions>,
    ) -> Result<CloudShareLink, Error> {
        self.write_adapter(false)
            .await?
            .create_share_link(repo_id, path, password, expire_days, permissions)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Deletes an existing share link by `token`.
    pub async fn delete_share_link(&mut self, token: &str) -> Result<CloudWriteReceipt, Error> {
        self.write_adapter(false)
            .await?
            .delete_share_link(token)
            .await
            .map_err(map_cloud_write_error)
    }

    /// Compares local files in `local_sync_dir` against the remote Cloud sync repository.
    pub async fn inspect_sync_diff(
        &mut self,
        local_sync_dir: impl AsRef<Path>,
        repo_id_override: Option<&str>,
    ) -> Result<CloudSyncDiffReport, Error> {
        let local_sync_dir = local_sync_dir.as_ref();
        let read_adapter = self.read_adapter(false).await?;
        let mut res = inspect_cloud_sync_diff(&read_adapter, local_sync_dir, repo_id_override).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(msg) if is_cloud_sync_unauthorized(msg))
        {
            let refreshed = self.read_adapter(true).await?;
            res = inspect_cloud_sync_diff(&refreshed, local_sync_dir, repo_id_override).await;
        }
        res.map_err(|msg| map_cloud_sync_error(&msg))
    }

    /// Pushes selected (or all modified) local files from `local_sync_dir` to Cloud sync.
    pub async fn push_sync(
        &mut self,
        local_sync_dir: impl AsRef<Path>,
        repo_id_override: Option<&str>,
        relative_paths: &[String],
    ) -> Result<CloudSyncTransferReport, Error> {
        let local_sync_dir = local_sync_dir.as_ref();
        let read_adapter = self.read_adapter(false).await?;
        let write_adapter = self.write_adapter(false).await?;
        let mut res = push_cloud_sync(
            &read_adapter,
            &write_adapter,
            local_sync_dir,
            repo_id_override,
            relative_paths,
        )
        .await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(msg) if is_cloud_sync_unauthorized(msg))
        {
            let refreshed_read = self.read_adapter(true).await?;
            let refreshed_write = self.write_adapter(true).await?;
            res = push_cloud_sync(
                &refreshed_read,
                &refreshed_write,
                local_sync_dir,
                repo_id_override,
                relative_paths,
            )
            .await;
        }
        res.map_err(|msg| map_cloud_sync_error(&msg))
    }

    /// Pulls selected (or all remote-newer) files from Cloud sync into `local_sync_dir`.
    pub async fn pull_sync(
        &mut self,
        local_sync_dir: impl AsRef<Path>,
        repo_id_override: Option<&str>,
        relative_paths: &[String],
    ) -> Result<CloudSyncTransferReport, Error> {
        let local_sync_dir = local_sync_dir.as_ref();
        let read_adapter = self.read_adapter(false).await?;
        let mut res = pull_cloud_sync(&read_adapter, local_sync_dir, repo_id_override, relative_paths).await;
        if matches!(self.auth, CloudAuth::SessionCookie)
            && matches!(&res, Err(msg) if is_cloud_sync_unauthorized(msg))
        {
            let refreshed = self.read_adapter(true).await?;
            res = pull_cloud_sync(&refreshed, local_sync_dir, repo_id_override, relative_paths).await;
        }
        res.map_err(|msg| map_cloud_sync_error(&msg))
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
    async fn adapter(&mut self, force_refresh: bool) -> Result<YuketangAdapter, Error> {
        self.runtime
            .ensure_yuketang_read_adapter(force_refresh)
            .await
            .map_err(|_| Error::new(Service::Yuketang, ErrorCode::SessionExpired))
    }

    /// Fetches authenticated user info via `/v2/api/web/userinfo`.
    pub async fn user_info(&mut self) -> Result<YuketangUserInfo, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.user_info().await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed.user_info().await.map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Lists enrolled student classrooms.
    pub async fn courses(&mut self) -> Result<Vec<YuketangCourse>, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.list_courses().await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed.list_courses().await.map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches paginated learning-activity logs for one classroom.
    pub async fn learn_logs(
        &mut self,
        classroom_id: u64,
        page: u32,
        offset: u32,
    ) -> Result<YuketangActivityPage, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.list_activities(classroom_id, page, offset).await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .list_activities(classroom_id, page, offset)
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches slide/card details for a classroom card.
    pub async fn card_detail(
        &mut self,
        classroom_id: u64,
        card_id: u64,
    ) -> Result<YuketangCardDetail, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.card_detail(classroom_id, card_id).await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .card_detail(classroom_id, card_id)
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches presentation slides by presentation ID.
    pub async fn presentation(
        &mut self,
        presentation_id: u64,
    ) -> Result<YuketangPresentationDetail, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.presentation_detail(presentation_id).await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .presentation_detail(presentation_id)
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches basic user info via `/v2/api/web/userinfo/basic`.
    pub async fn basic_user_info(&mut self) -> Result<YuketangUserInfo, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.basic_user_info().await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .basic_user_info()
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches v2 lesson presentation slides by presentation ID.
    pub async fn lesson_presentation(
        &mut self,
        presentation_id: u64,
    ) -> Result<YuketangPresentationDetail, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.lesson_presentation_detail(presentation_id).await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .lesson_presentation_detail(presentation_id)
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Fetches recorded lesson replay metadata by lesson ID.
    pub async fn replay_info(&mut self, lesson_id: u64) -> Result<YuketangReplayInfo, Error> {
        let adapter = self.adapter(false).await?;
        let result = match adapter.replay_info(lesson_id).await {
            Err(YuketangAdapterError::SessionExpired) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .replay_info(lesson_id)
                    .await
                    .map_err(map_yuketang_error)
            }
            other => other.map_err(map_yuketang_error),
        };
        if result.is_ok() {
            self.runtime.persist_yuketang_session_if_present();
        }
        result
    }

    /// Starts a WeChat / Yuketang app QR code login session on `pro.yuketang.cn`.
    pub async fn start_qr_login(&mut self) -> Result<YuketangQrLoginSession, Error> {
        let adapter = YuketangAdapter::new(self.runtime.shared_transport())
            .map_err(map_yuketang_error)?;
        adapter.start_qr_login().await.map_err(map_yuketang_error)
    }

    /// Polls QR login confirmation for `token` with a bounded wait duration.
    ///
    /// On confirmation, exchanges `UserID`+`Auth` via `/pc/web_login` so the
    /// `sessionid` cookie is stored in the shared transport jar and persisted
    /// to private disk storage for future restarts.
    pub async fn poll_qr_login(
        &mut self,
        token: &str,
        timeout: std::time::Duration,
    ) -> Result<YuketangQrLoginPollResult, Error> {
        let adapter = YuketangAdapter::new(self.runtime.shared_transport())
            .map_err(map_yuketang_error)?;
        let result = adapter
            .poll_qr_login(token, timeout)
            .await
            .map_err(map_yuketang_error)?;
        if matches!(
            result,
            YuketangQrLoginPollResult::Authenticated {
                has_session_cookie: true,
                ..
            }
        ) {
            self.runtime.persist_yuketang_session_if_present();
        }
        Ok(result)
    }

    /// Checks whether the shared transport holds an active Yuketang session
    /// and persists any rotated `Set-Cookie` values back to private storage.
    pub async fn check_login_status(&mut self) -> Result<YuketangLoginStatus, Error> {
        let adapter = YuketangAdapter::new(self.runtime.shared_transport())
            .map_err(map_yuketang_error)?;
        let status = adapter
            .check_login_status()
            .await
            .map_err(map_yuketang_error)?;
        if status.authenticated {
            self.runtime.persist_yuketang_session_if_present();
        }
        Ok(status)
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

    async fn adapter(&mut self, force_refresh: bool) -> Result<MailAdapter, Error> {
        if !force_refresh {
            if let Some(sid) = self.sid.as_deref() {
                return MailAdapter::new(self.runtime.shared_transport(), sid)
                    .map_err(map_mail_error);
            }
        } else {
            self.sid = None;
        }
        let adapter = self
            .runtime
            .ensure_mail_read_adapter(force_refresh)
            .await
            .map_err(|_| Error::new(Service::ServiceHall, ErrorCode::SessionRequired))?;
        self.sid = Some(adapter.sid().to_owned());
        Ok(adapter)
    }

    /// Lists all mailbox folders.
    pub async fn folders(&mut self) -> Result<Vec<MailFolder>, Error> {
        let adapter = self.adapter(false).await?;
        match adapter.list_folders().await {
            Err(MailAdapterError::SessionExpired | MailAdapterError::MissingSessionId) => {
                let refreshed = self.adapter(true).await?;
                refreshed.list_folders().await.map_err(map_mail_error)
            }
            other => other.map_err(map_mail_error),
        }
    }

    /// Lists messages in `folder_id` starting at `start` with page size `limit`.
    pub async fn messages(
        &mut self,
        folder_id: i64,
        start: u32,
        limit: u32,
    ) -> Result<MailMessageListPage, Error> {
        let adapter = self.adapter(false).await?;
        match adapter.list_messages(folder_id, start, limit).await {
            Err(MailAdapterError::SessionExpired | MailAdapterError::MissingSessionId) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .list_messages(folder_id, start, limit)
                    .await
                    .map_err(map_mail_error)
            }
            other => other.map_err(map_mail_error),
        }
    }

    /// Reads a single message by ID, optionally marking it as read.
    pub async fn read_message(
        &mut self,
        message_id: &str,
        mark_read: bool,
    ) -> Result<MailMessageDetail, Error> {
        let adapter = self.adapter(false).await?;
        match adapter.read_message(message_id, mark_read).await {
            Err(MailAdapterError::SessionExpired | MailAdapterError::MissingSessionId) => {
                let refreshed = self.adapter(true).await?;
                refreshed
                    .read_message(message_id, mark_read)
                    .await
                    .map_err(map_mail_error)
            }
            other => other.map_err(map_mail_error),
        }
    }

    async fn write_adapter(&mut self, force_refresh: bool) -> Result<MailWriteAdapter, Error> {
        let read_adapter = self.adapter(force_refresh).await?;
        MailWriteAdapter::with_base_url(
            self.runtime.shared_transport(),
            read_adapter.base_url().clone(),
            read_adapter.sid().to_owned(),
        )
        .map_err(map_mail_write_error)
    }

    /// Fetches user mailbox attributes (`user:getAttrs`).
    pub async fn user_attrs(&mut self) -> Result<MailUserProfile, Error> {
        let adapter = self.adapter(false).await?;
        match adapter.user_profile().await {
            Err(MailAdapterError::SessionExpired | MailAdapterError::MissingSessionId) => {
                let refreshed = self.adapter(true).await?;
                refreshed.user_profile().await.map_err(map_mail_error)
            }
            other => other.map_err(map_mail_error),
        }
    }

    /// Composes and sends a new email message (`mbox:compose` with `deliver`).
    pub async fn compose_and_send(
        &mut self,
        req: &MailComposeRequest,
    ) -> Result<MailComposeResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.compose_and_send(req).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed
                    .compose_and_send(req)
                    .await
                    .map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
    }

    /// Saves a composed email as a draft (`mbox:compose` with `save`).
    pub async fn save_draft(
        &mut self,
        req: &MailComposeRequest,
    ) -> Result<MailComposeResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.save_draft(req).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed.save_draft(req).await.map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
    }

    /// Marks one or more messages as read or unread.
    pub async fn mark_read(
        &mut self,
        mids: &[String],
        read: bool,
    ) -> Result<MailMutationResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.mark_read(mids, read).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed
                    .mark_read(mids, read)
                    .await
                    .map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
    }

    /// Marks one or more messages as flagged (starred) or unflagged.
    pub async fn mark_flagged(
        &mut self,
        mids: &[String],
        flagged: bool,
    ) -> Result<MailMutationResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.mark_flagged(mids, flagged).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed
                    .mark_flagged(mids, flagged)
                    .await
                    .map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
    }

    /// Moves one or more messages to `target_fid`.
    pub async fn move_messages(
        &mut self,
        mids: &[String],
        target_fid: i64,
    ) -> Result<MailMutationResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.move_messages(mids, target_fid).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed
                    .move_messages(mids, target_fid)
                    .await
                    .map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
    }

    /// Deletes one or more messages (moving to Trash or permanently deleting).
    pub async fn delete_messages(
        &mut self,
        mids: &[String],
        permanent: bool,
    ) -> Result<MailMutationResult, Error> {
        let adapter = self.write_adapter(false).await?;
        match adapter.delete_messages(mids, permanent).await {
            Err(MailWriteError::SessionExpired | MailWriteError::MissingSessionId) => {
                let refreshed = self.write_adapter(true).await?;
                refreshed
                    .delete_messages(mids, permanent)
                    .await
                    .map_err(map_mail_write_error)
            }
            other => other.map_err(map_mail_write_error),
        }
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

    /// Favorites or unfavorites a course announcement.
    pub async fn set_announcement_favorite(
        &mut self,
        announcement_id: &str,
        favorited: bool,
    ) -> Result<bool, Error> {
        let (adapter, csrf) = self.resolve_context().await?;
        adapter
            .set_announcement_favorite(&csrf, announcement_id, favorited)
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
        self.runtime.ensure_sports_venue_ready().await?;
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
        self.runtime.ensure_sports_venue_ready().await?;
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
        self.runtime.ensure_sports_venue_ready().await?;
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
// CampusBusClient
// ---------------------------------------------------------------------------

/// Client for campus shuttle timetables and surrounding public transit.
pub struct CampusBusClient<'client> {
    transport: crate::CampusHttpTransport,
    pub(crate) service_cache: &'client crate::service_cache::ServiceCache,
}

impl<'client> CampusBusClient<'client> {
    pub(crate) fn from_transport(
        transport: crate::CampusHttpTransport,
        service_cache: &'client crate::service_cache::ServiceCache,
    ) -> Self {
        Self {
            transport,
            service_cache,
        }
    }

    fn adapter(&self) -> Result<CampusBusAdapter, Error> {
        CampusBusAdapter::with_transport(
            OFFICIAL_CAMPUS_BUS_URL,
            OFFICIAL_SURROUNDING_TRANSIT_URL,
            self.transport.clone(),
        )
        .map_err(map_campus_bus_error)
    }

    /// Fetches live campus shuttle and surrounding transit info from official pages
    /// (cached via [`crate::service_cache::ServiceCache`] with the 12-hour `LongPersistent` tier).
    pub async fn live_info(&mut self) -> Result<CampusBusSnapshot, Error> {
        let adapter = self.adapter()?;
        self.service_cache
            .read_with_policy(
                &crate::service_cache::CacheScope::Public,
                "campus_bus:info",
                crate::client_cached::cache_tiers::CAMPUS_BUS,
                crate::read::ReadPolicy::Refresh,
                || async move {
                    adapter
                        .fetch_live_info()
                        .await
                        .map_err(map_campus_bus_error)
                },
            )
            .await
            .map(|result| result.into_parts().0)
            .map_err(|err| match err {
                crate::service_cache::CacheReadError::Live(e) => e,
                crate::service_cache::CacheReadError::CacheMiss => {
                    Error::new(Service::ServiceHall, ErrorCode::Internal)
                }
            })
    }

    /// Fetches live campus shuttle info, falling back to the built-in snapshot if
    /// the network request fails.
    pub async fn live_or_fallback(&mut self) -> CampusBusSnapshot {
        match self.live_info().await {
            Ok(snapshot) => snapshot,
            Err(_) => builtin_campus_bus_snapshot(),
        }
    }

    /// Fetches and parses a custom shuttle timetable from `url`.
    pub async fn custom_timetable(&mut self, url: &str) -> Result<Vec<ShuttleRoute>, Error> {
        self.adapter()?
            .fetch_custom_timetable(url)
            .await
            .map_err(map_campus_bus_error)
    }

    /// Returns the built-in offline campus shuttle timetable snapshot.
    pub fn builtin_snapshot(&self) -> CampusBusSnapshot {
        builtin_campus_bus_snapshot()
    }
}

// ---------------------------------------------------------------------------
// CourseSelectionClient
// ---------------------------------------------------------------------------

/// Read-only client for Tsinghua course selection (`zhjwxk` / `yjsy`).
pub struct CourseSelectionClient<'client> {
    runtime: &'client mut CampusRuntime,
    stage: CourseSelectionStage,
}

impl CourseSelectionClient<'_> {
    /// Overrides the academic stage (undergraduate vs. graduate) for subsequent queries.
    pub fn with_stage(mut self, stage: CourseSelectionStage) -> Self {
        self.stage = stage;
        self
    }

    async fn adapter(&mut self) -> Result<CourseSelectionAdapter, Error> {
        self.runtime
            .ensure_course_selection_adapter(self.stage)
            .await
            .map_err(|_| Error::new(Service::Registrar, ErrorCode::SessionExpired))
    }

    /// Reads the student's selected courses for `term` (e.g. `"2025-2026-2"`).
    pub async fn selected_courses(
        &mut self,
        term: &str,
    ) -> Result<Vec<SelectedCourseRecord>, Error> {
        self.adapter()
            .await?
            .read_selected_courses(term)
            .await
            .map_err(map_course_selection_error)
    }

    /// Reads the undergraduate course-selection wish list for `term`.
    pub async fn wish_list(&mut self, term: &str) -> Result<Vec<SelectedCourseRecord>, Error> {
        self.runtime
            .ensure_student_audience(
                "course_selection_wish_list_json",
                crate::capabilities::StudentAudience::UndergraduateOnly,
            )
            .map_err(|_| Error::new(Service::Registrar, ErrorCode::AudienceNotSupported))?;
        self.adapter()
            .await?
            .read_wish_list(term)
            .await
            .map_err(map_course_selection_error)
    }

    /// Searches the course catalog using structured `query` filters.
    pub async fn search_catalog(
        &mut self,
        query: &CourseCatalogQuery,
    ) -> Result<Vec<CourseCatalogEntry>, Error> {
        self.adapter()
            .await?
            .search_course_catalog(query)
            .await
            .map_err(map_course_selection_error)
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

fn is_cloud_sync_unauthorized(message: &str) -> bool {
    message.contains("清华云盘会话未建立或已过期")
        || message.contains("鉴权已失效")
        || message.contains("登录已失效")
}

fn map_cloud_sync_error(message: &str) -> Error {
    let lower = message.to_ascii_lowercase();
    let code = if is_cloud_sync_unauthorized(message) {
        ErrorCode::SessionExpired
    } else if message.contains("未找到可写的清华云盘资料库")
        || message.contains("未找到指定的清华云盘资料库")
    {
        ErrorCode::NotAvailable
    } else if message.contains("本地同步路径不是有效目录")
        || message.contains("相对路径")
        || message.contains("非法")
    {
        ErrorCode::InvalidInput
    } else if message.contains("写入临时文件")
        || message.contains("创建本地目录")
        || message.contains("读取本地同步目录")
        || message.contains("遍历本地同步目录")
    {
        ErrorCode::StorageUnavailable
    } else if message.contains("网络连接")
        || message.contains("超时")
        || message.contains("请求失败")
        || lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("transport")
    {
        ErrorCode::NetworkUnavailable
    } else {
        ErrorCode::InvalidResponse
    };
    Error::new(Service::ServiceHall, code)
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

fn map_cloud_download_error(message: &str) -> Error {
    let code = if message.contains("二次认证") {
        ErrorCode::InteractionRequired
    } else if message.contains("域名异常") || message.contains("必须使用 HTTPS") {
        ErrorCode::RedirectRefused
    } else if message.contains("下载链接格式无效") || message.contains("超过单次直下上限") {
        ErrorCode::InvalidResponse
    } else if message.contains("鉴权已失效") || message.contains("已过期") {
        ErrorCode::SessionExpired
    } else if message.contains("请先完成统一认证")
        || message.contains("未登录")
        || message.contains("请先登录")
        || message.contains("登录已失效")
        || message.contains("会话")
    {
        ErrorCode::SessionRequired
    } else if message.contains("无效")
        || message.contains("不能为空")
        || message.contains("已存在")
        || message.contains("无法写入")
        || message.contains("缺少父目录")
    {
        ErrorCode::InvalidInput
    } else if message.contains("创建本地临时文件失败")
        || message.contains("写入本地文件失败")
        || message.contains("刷盘保存")
        || message.contains("保存云盘文件失败")
    {
        ErrorCode::StorageUnavailable
    } else if message.contains("流中断") {
        ErrorCode::NetworkUnavailable
    } else {
        ErrorCode::ServiceUnavailable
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
    Error::new(Service::Yuketang, code)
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

pub(crate) fn map_learn_write_error(error: LearnWriteError) -> Error {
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

pub(crate) fn map_library_room_write_error(error: LibraryRoomWriteError) -> Error {
    let code = match error {
        LibraryRoomWriteError::InvalidBaseUrl => ErrorCode::Internal,
        LibraryRoomWriteError::InvalidInput { .. } => ErrorCode::InvalidInput,
        LibraryRoomWriteError::Transport(_) => ErrorCode::NetworkUnavailable,
        LibraryRoomWriteError::HttpStatus { status } => map_http_status_code(status),
        LibraryRoomWriteError::UnexpectedOrigin | LibraryRoomWriteError::UnexpectedPath => {
            ErrorCode::RedirectRefused
        }
        LibraryRoomWriteError::UnexpectedContentType => ErrorCode::InvalidResponse,
        LibraryRoomWriteError::ServiceRejected { code: svc_code, ref message } => {
            tracing::warn!(
                service = "library_room",
                svc_code,
                svc_message = message.as_deref().unwrap_or(""),
                "library_room write rejected by CAB service"
            );
            ErrorCode::InvalidResponse
        }
        LibraryRoomWriteError::SessionExpired => ErrorCode::SessionExpired,
        LibraryRoomWriteError::Unconfirmed => ErrorCode::OutcomeUnconfirmed,
    };
    Error::new(Service::LibraryRoom, code)
}

pub(crate) fn map_sports_read_error(error: SportsAdapterError) -> Error {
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

pub(crate) fn map_sports_write_error(error: SportsWriteAdapterError) -> Error {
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

fn map_cloud_write_error(error: CloudWriteError) -> Error {
    let code = match error {
        CloudWriteError::InvalidBaseUrl(_) => ErrorCode::Internal,
        CloudWriteError::InvalidInput(_) => ErrorCode::InvalidInput,
        CloudWriteError::Transport(_) => ErrorCode::NetworkUnavailable,
        CloudWriteError::Unauthorized => ErrorCode::SessionExpired,
        CloudWriteError::NotFound { .. } => ErrorCode::NotAvailable,
        CloudWriteError::HttpStatus { status, .. } => map_http_status_code(status),
        CloudWriteError::Parse(_) | CloudWriteError::ResponseTooLarge => {
            ErrorCode::InvalidResponse
        }
    };
    Error::new(Service::ServiceHall, code)
}

fn map_mail_write_error(error: MailWriteError) -> Error {
    let code = match error {
        MailWriteError::InvalidBaseUrl(_) => ErrorCode::Internal,
        MailWriteError::MissingSessionId => ErrorCode::SessionRequired,
        MailWriteError::InvalidInput(_) => ErrorCode::InvalidInput,
        MailWriteError::SessionExpired => ErrorCode::SessionExpired,
        MailWriteError::UnexpectedOrigin => ErrorCode::RedirectRefused,
        MailWriteError::Transport(_) => ErrorCode::NetworkUnavailable,
        MailWriteError::HttpStatus { status } => map_http_status_code(status),
        MailWriteError::ApiError { .. }
        | MailWriteError::Parse(_)
        | MailWriteError::UnexpectedResponse => ErrorCode::InvalidResponse,
    };
    Error::new(Service::ServiceHall, code)
}

fn map_campus_bus_error(error: CampusBusError) -> Error {
    let code = match error {
        CampusBusError::InvalidUrl => ErrorCode::InvalidInput,
        CampusBusError::Transport(_) => ErrorCode::NetworkUnavailable,
        CampusBusError::HttpStatus { status } => map_http_status_code(status),
        CampusBusError::ResponseTooLarge | CampusBusError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::ServiceHall, code)
}

fn map_course_selection_error(error: CourseSelectionError) -> Error {
    let code = match error {
        CourseSelectionError::InvalidBaseUrl => ErrorCode::Internal,
        CourseSelectionError::InvalidQuery(_) => ErrorCode::InvalidInput,
        CourseSelectionError::UnsupportedGraduateWishList => ErrorCode::Unsupported,
        CourseSelectionError::Transport(_) => ErrorCode::NetworkUnavailable,
        CourseSelectionError::HttpStatus { status } => map_http_status_code(status),
        CourseSelectionError::UnexpectedOrigin => ErrorCode::RedirectRefused,
        CourseSelectionError::SessionExpired => ErrorCode::SessionExpired,
        CourseSelectionError::ResponseTooLarge | CourseSelectionError::Parse(_) => {
            ErrorCode::InvalidResponse
        }
    };
    Error::new(Service::Registrar, code)
}

// ---------------------------------------------------------------------------
// CampusExtrasClient
// ---------------------------------------------------------------------------

fn map_campus_extras_error(error: crate::campus_extras_read::CampusExtrasError) -> Error {
    let code = match error {
        crate::campus_extras_read::CampusExtrasError::Transport(_) => ErrorCode::NetworkUnavailable,
        crate::campus_extras_read::CampusExtrasError::Json(_)
        | crate::campus_extras_read::CampusExtrasError::Parse(_) => ErrorCode::InvalidResponse,
    };
    Error::new(Service::ServiceHall, code)
}

/// Read-only campus extras client (off-campus e-resources, regulations, teaching building rooms, archive destination).
pub struct CampusExtrasClient<'client> {
    runtime: &'client mut CampusRuntime,
}

impl CampusExtrasClient<'_> {
    fn adapter(&self) -> crate::campus_extras_read::CampusExtrasAdapter {
        crate::campus_extras_read::CampusExtrasAdapter::new(self.runtime.shared_transport())
    }

    /// Fetches the off-campus library e-resources navigation overview.
    pub async fn off_campus_eresources(
        &mut self,
    ) -> Result<crate::campus_extras_read::OffCampusEResourcesOverview, Error> {
        self.adapter()
            .fetch_off_campus_eresources()
            .await
            .map_err(map_campus_extras_error)
    }

    /// Fetches the campus regulations search index overview.
    pub async fn regulations_index(
        &mut self,
    ) -> Result<crate::campus_extras_read::RegulationsIndex, Error> {
        let settled = self
            .runtime
            .bootstrap_tsinghua_sso_url(crate::campus_extras_read::REGULATIONS_INDEX_URL)
            .await;
        let url = settled
            .as_ref()
            .map(|u| u.as_str())
            .unwrap_or(crate::campus_extras_read::REGULATIONS_INDEX_URL);
        self.adapter()
            .fetch_regulations_index_from(url)
            .await
            .map_err(map_campus_extras_error)
    }

    /// Fetches the teaching building study rooms overview.
    pub async fn teaching_building_rooms_overview(
        &mut self,
    ) -> Result<crate::campus_extras_read::TeachingBuildingRoomsOverview, Error> {
        let settled = self
            .runtime
            .bootstrap_tsinghua_sso_url(crate::campus_extras_read::TEACHING_BUILDING_ROOMS_URL)
            .await;
        let url = settled
            .as_ref()
            .map(|u| u.as_str())
            .unwrap_or(crate::campus_extras_read::TEACHING_BUILDING_ROOMS_URL);
        self.adapter()
            .fetch_teaching_building_rooms_overview_from(url)
            .await
            .map_err(map_campus_extras_error)
    }

    /// Fetches the graduate archive destination query overview.
    pub async fn archive_destination_overview(
        &mut self,
    ) -> Result<crate::campus_extras_read::ArchiveDestinationOverview, Error> {
        self.adapter()
            .fetch_archive_destination_overview()
            .await
            .map_err(map_campus_extras_error)
    }
}

/// Native client for Tsinghua Teaching Building Study Room Reservation (`jxlytj.tsinghua.edu.cn`).
pub struct TeachingStudyRoomClient<'a> {
    runtime: &'a mut CampusRuntime,
}

fn map_teaching_study_room_error(
    error: crate::teaching_study_room::TeachingStudyRoomError,
) -> Error {
    use crate::teaching_study_room::TeachingStudyRoomError as E;
    let code = match error {
        E::InvalidInput(_) => ErrorCode::InvalidInput,
        E::SessionExpired => ErrorCode::SessionExpired,
        E::Transport(_) => ErrorCode::NetworkUnavailable,
        E::HttpStatus { .. } => ErrorCode::ServiceUnavailable,
        E::InvalidBaseUrl | E::InvalidResponse(_) => ErrorCode::InvalidResponse,
        E::UpstreamRefused(_) => ErrorCode::ServiceUnavailable,
    };
    Error::new(Service::LibraryRoom, code)
}

impl TeachingStudyRoomClient<'_> {
    pub async fn scenes(
        &mut self,
    ) -> Result<Vec<crate::teaching_study_room::TeachingStudyRoomScene>, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let first = {
            let adapter = self
                .runtime
                .teaching_study_room_adapter()
                .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
            adapter.read_scenes().await
        };
        match first {
            Ok(v) => Ok(v),
            Err(e) if e.is_session_expired() => {
                self.runtime.refresh_teaching_study_room_token().await?;
                let adapter = self
                    .runtime
                    .teaching_study_room_adapter()
                    .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
                adapter
                    .read_scenes()
                    .await
                    .map_err(map_teaching_study_room_error)
            }
            Err(e) => Err(map_teaching_study_room_error(e)),
        }
    }

    pub async fn choose_sites(
        &mut self,
        scene_uuid: &str,
    ) -> Result<Vec<crate::teaching_study_room::TeachingStudyRoomItem>, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let first = {
            let adapter = self
                .runtime
                .teaching_study_room_adapter()
                .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
            adapter.read_choose_sites(scene_uuid).await
        };
        match first {
            Ok(v) => Ok(v),
            Err(e) if e.is_session_expired() => {
                self.runtime.refresh_teaching_study_room_token().await?;
                let adapter = self
                    .runtime
                    .teaching_study_room_adapter()
                    .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
                adapter
                    .read_choose_sites(scene_uuid)
                    .await
                    .map_err(map_teaching_study_room_error)
            }
            Err(e) => Err(map_teaching_study_room_error(e)),
        }
    }

    pub async fn availability(
        &mut self,
        scene_uuid: &str,
        date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<crate::teaching_study_room::TeachingStudyRoomItem>, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let first = {
            let adapter = self
                .runtime
                .teaching_study_room_adapter()
                .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
            adapter
                .read_availability(scene_uuid, date, page_num, page_size)
                .await
        };
        match first {
            Ok(v) => Ok(v),
            Err(e) if e.is_session_expired() => {
                self.runtime.refresh_teaching_study_room_token().await?;
                let adapter = self
                    .runtime
                    .teaching_study_room_adapter()
                    .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
                adapter
                    .read_availability(scene_uuid, date, page_num, page_size)
                    .await
                    .map_err(map_teaching_study_room_error)
            }
            Err(e) => Err(map_teaching_study_room_error(e)),
        }
    }

    pub async fn my_reservations(
        &mut self,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<crate::teaching_study_room::TeachingStudyRoomReservation>, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let first = {
            let adapter = self
                .runtime
                .teaching_study_room_adapter()
                .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
            adapter.read_my_reservations(page_num, page_size).await
        };
        match first {
            Ok(v) => Ok(v),
            Err(e) if e.is_session_expired() => {
                self.runtime.refresh_teaching_study_room_token().await?;
                let adapter = self
                    .runtime
                    .teaching_study_room_adapter()
                    .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
                adapter
                    .read_my_reservations(page_num, page_size)
                    .await
                    .map_err(map_teaching_study_room_error)
            }
            Err(e) => Err(map_teaching_study_room_error(e)),
        }
    }

    pub async fn history_reservations(
        &mut self,
        year: &str,
        start_date: &str,
        end_date: &str,
        page_num: u32,
        page_size: u32,
    ) -> Result<Vec<crate::teaching_study_room::TeachingStudyRoomReservation>, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let first = {
            let adapter = self
                .runtime
                .teaching_study_room_adapter()
                .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
            adapter
                .read_history_reservations(year, start_date, end_date, page_num, page_size)
                .await
        };
        match first {
            Ok(v) => Ok(v),
            Err(e) if e.is_session_expired() => {
                self.runtime.refresh_teaching_study_room_token().await?;
                let adapter = self
                    .runtime
                    .teaching_study_room_adapter()
                    .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
                adapter
                    .read_history_reservations(year, start_date, end_date, page_num, page_size)
                    .await
                    .map_err(map_teaching_study_room_error)
            }
            Err(e) => Err(map_teaching_study_room_error(e)),
        }
    }

    pub async fn add_reserve(
        &mut self,
        req: &crate::teaching_study_room::TeachingStudyRoomAddReserveRequest,
    ) -> Result<crate::teaching_study_room::TeachingStudyRoomWriteReceipt, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let adapter = self
            .runtime
            .teaching_study_room_adapter()
            .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
        adapter
            .add_reserve(req)
            .await
            .map_err(map_teaching_study_room_error)
    }

    pub async fn cancel_reserve(
        &mut self,
        reserve_uuid: &str,
        reason: Option<&str>,
    ) -> Result<crate::teaching_study_room::TeachingStudyRoomWriteReceipt, Error> {
        self.runtime.ensure_teaching_study_room_ready().await?;
        let adapter = self
            .runtime
            .teaching_study_room_adapter()
            .ok_or_else(|| Error::new(Service::LibraryRoom, ErrorCode::SessionRequired))?;
        adapter
            .cancel_reserve(reserve_uuid, reason)
            .await
            .map_err(map_teaching_study_room_error)
    }
}

#[cfg(test)]
mod cloud_sync_error_tests {
    use super::*;

    #[test]
    fn maps_cloud_sync_errors_to_accurate_codes() {
        assert_eq!(
            map_cloud_sync_error("清华云盘会话未建立或已过期，请先完成清华云盘登录后重试").code(),
            ErrorCode::SessionExpired
        );
        assert_eq!(
            map_cloud_sync_error("未找到可写的清华云盘资料库").code(),
            ErrorCode::NotAvailable
        );
        assert_eq!(
            map_cloud_sync_error("本地同步路径不是有效目录").code(),
            ErrorCode::InvalidInput
        );
        assert_eq!(
            map_cloud_sync_error("创建本地目录 /tmp/x 失败: permission denied").code(),
            ErrorCode::StorageUnavailable
        );
        assert_eq!(
            map_cloud_sync_error("清华云盘请求失败: transport error").code(),
            ErrorCode::NetworkUnavailable
        );
        assert_eq!(
            map_cloud_sync_error("unexpected json payload").code(),
            ErrorCode::InvalidResponse
        );
    }
}
